use super::manager::{io_error, managed_java, version};
use super::repository::Repository;
use super::transport::{client, get, Phase, Progress, Report};
use crate::error::AppError;
use sha2::{Digest, Sha256};
use std::{fs, io::Cursor, path::Path};

pub(super) fn maven_path(coordinate: &str) -> Result<String, AppError> {
    let parts: Vec<_> = coordinate.split(':').collect();
    let [group, artifact, version] = parts.as_slice() else {
        return Err(AppError::validation("Expected group:artifact:version"));
    };
    if parts.iter().any(|s| {
        s.is_empty()
            || s.len() > 128
            || s.starts_with('.')
            || s.ends_with('.')
            || s.contains("..")
            || !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    }) {
        return Err(AppError::validation("Invalid Maven coordinate"));
    }
    Ok(format!(
        "{}/{artifact}/{version}/{artifact}-{version}.jar",
        group.replace('.', "/")
    ))
}

// Only reuse complete artifacts checked against the selected repository during download.
// A missing receipt (including older installations) triggers a fresh verification.
#[cfg(test)]
pub(super) fn cached(root: &Path, coordinate: &str) -> Result<Option<String>, AppError> {
    cached_in(root, coordinate, &Repository::load(root)?)
}

pub(super) fn cached_in(
    root: &Path,
    coordinate: &str,
    repo: &Repository,
) -> Result<Option<String>, AppError> {
    let name = format!("{}/{}", repo.directory, maven_path(coordinate)?);
    let file = root.join(&name);
    let receipt = file.with_extension("jar.sha1");
    if !receipt.is_file()
        || receipt.metadata().map_err(io_error)?.len() != 40
        || !file.is_file()
        || file.metadata().map_err(io_error)?.len() > 128 * 1024 * 1024
    {
        return Ok(None);
    }
    let expected = fs::read(receipt).map_err(io_error)?;
    let data = fs::read(file).map_err(io_error)?;
    Ok((data.starts_with(b"PK\x03\x04")
        && format!("{:x}", sha1::Sha1::digest(&data)).as_bytes() == expected)
        .then_some(name))
}

pub(super) fn atomic_write(path: &Path, data: &[u8]) -> Result<(), AppError> {
    let parent = path.parent().unwrap();
    fs::create_dir_all(parent).map_err(io_error)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
    std::io::Write::write_all(&mut temp, data).map_err(io_error)?;
    temp.persist(path).map_err(|e| io_error(e.error))?;
    Ok(())
}

pub(super) async fn maven(
    root: &Path,
    coordinate: &str,
    report: Report<'_>,
) -> Result<String, AppError> {
    let repo = Repository::load(root)?;
    if let Some(name) = cached_in(root, coordinate, &repo)? {
        return Ok(name);
    }
    let path = maven_path(coordinate)?;
    let url = format!("{}{path}", repo.base);
    let client = client()?;
    // Maven Central publishes SHA-1 sidecars even for artifacts without SHA-256.
    // HTTPS authenticates the repository. The sidecar detects incomplete files.
    let checksum = get(
        &client,
        &format!("{url}.sha1"),
        512,
        Phase::Metadata,
        report,
    )
    .await?;
    let expected = String::from_utf8_lossy(&checksum)
        .trim()
        .to_ascii_lowercase();
    if expected.len() != 40 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AppError::validation("Invalid Maven checksum"));
    }
    let name = format!("{}/{path}", repo.directory);
    let target = root.join(&name);
    {
        let _guard = super::uninstall::lock()?;
        if target.is_file() && target.metadata().map_err(io_error)?.len() <= 128 * 1024 * 1024 {
            let cached = fs::read(&target).map_err(io_error)?;
            if cached.starts_with(b"PK\x03\x04")
                && format!("{:x}", sha1::Sha1::digest(&cached)) == expected
            {
                atomic_write(&target.with_extension("jar.sha1"), expected.as_bytes())?;
                return Ok(name);
            }
        }
    }
    let data = get(&client, &url, 128 * 1024 * 1024, Phase::Download, report).await?;
    report(Progress::stage(Phase::Verify));
    if format!("{:x}", sha1::Sha1::digest(&data)) != expected || !data.starts_with(b"PK\x03\x04") {
        return Err(AppError::validation(
            "Invalid Maven JAR or checksum mismatch",
        ));
    }
    let _guard = super::uninstall::lock()?;
    atomic_write(&target, &data)?;
    atomic_write(&target.with_extension("jar.sha1"), expected.as_bytes())?;
    Ok(name)
}

fn unpack(bytes: Vec<u8>, dest: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|_| AppError::validation("Invalid runtime archive"))?;
        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|_| AppError::validation("Invalid runtime entry"))?;
            let rel = entry
                .enclosed_name()
                .ok_or_else(|| AppError::validation("Invalid archive path"))?;
            if entry.is_symlink() {
                return Err(AppError::validation("Invalid runtime link"));
            }
            let path = dest.join(rel);
            if entry.is_dir() {
                fs::create_dir_all(path).map_err(io_error)?;
                continue;
            }
            fs::create_dir_all(path.parent().unwrap()).map_err(io_error)?;
            std::io::copy(&mut entry, &mut fs::File::create(path).map_err(io_error)?)
                .map_err(io_error)?;
        }
    }
    #[cfg(not(windows))]
    tar::Archive::new(flate2::read::GzDecoder::new(Cursor::new(bytes)))
        .unpack(dest)
        .map_err(io_error)?;
    Ok(())
}

static INSTALL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(super) async fn install(root: &Path, report: Report<'_>) -> Result<(), AppError> {
    let _guard = INSTALL.lock().await;
    let target = root.join("temurin-21");
    if version(&managed_java(root)).await.is_some() {
        return Ok(());
    }
    if target.exists() {
        return Err(AppError::validation(
            "Existing temurin-21 directory is invalid. Move it aside before retrying.",
        ));
    }
    let os = match std::env::consts::OS {
        "macos" => "mac",
        "linux" => "linux",
        "windows" => "windows",
        _ => return Err(AppError::unsupported("Unsupported Java platform")),
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "aarch64",
        _ => return Err(AppError::unsupported("Unsupported Java architecture")),
    };
    let api=format!("https://api.adoptium.net/v3/assets/latest/21/hotspot?architecture={arch}&image_type=jre&os={os}&vendor=eclipse");
    let client = client()?;
    let json: serde_json::Value =
        serde_json::from_slice(&get(&client, &api, 1024 * 1024, Phase::Metadata, report).await?)
            .map_err(|_| AppError::internal("Invalid Adoptium metadata"))?;
    let package = &json[0]["binary"]["package"];
    let link = package["link"]
        .as_str()
        .filter(|l| {
            l.starts_with("https://github.com/adoptium/temurin21-binaries/releases/download/")
                && l.ends_with(if cfg!(windows) { ".zip" } else { ".tar.gz" })
        })
        .ok_or_else(|| AppError::unsupported("No matching Temurin 21 JRE"))?;
    let data = get(&client, link, 128 * 1024 * 1024, Phase::Download, report).await?;
    report(Progress::stage(Phase::Verify));
    if package["checksum"].as_str() != Some(&format!("{:x}", Sha256::digest(&data))) {
        return Err(AppError::validation("Temurin SHA-256 mismatch"));
    }
    fs::create_dir_all(root).map_err(io_error)?;
    report(Progress::stage(Phase::Unpack));
    let staging = tempfile::tempdir_in(root).map_err(io_error)?;
    let dir = staging.path().to_owned();
    tokio::task::spawn_blocking(move || unpack(data, &dir))
        .await
        .map_err(|e| AppError::internal(e.to_string()))??;
    let mut home = fs::read_dir(staging.path())
        .map_err(io_error)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| {
            p.is_dir()
                && p.file_name()
                    .is_some_and(|s| s.to_string_lossy().starts_with("jdk-"))
        })
        .ok_or_else(|| AppError::validation("Temurin home not found"))?;
    if cfg!(target_os = "macos") {
        home = home.join("Contents/Home");
    }
    let java = home.join(if cfg!(windows) {
        "bin/java.exe"
    } else {
        "bin/java"
    });
    if !version(&java).await.is_some_and(|v| v.starts_with("21.")) {
        return Err(AppError::validation("Temurin runtime check failed"));
    }
    fs::rename(home, target).map_err(io_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maven_coordinates_cannot_escape_repository() {
        assert_eq!(
            maven_path("com.h2database:h2:2.3.232").unwrap(),
            "com/h2database/h2/2.3.232/h2-2.3.232.jar"
        );
        for value in [
            "a:b",
            "a:b:..",
            "a..b:c:d",
            "a:b:1/x",
            "a:b:1?x",
            "a:b:1:other",
        ] {
            assert!(maven_path(value).is_err());
        }
    }

    #[test]
    fn offline_cache_requires_matching_receipt() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let coord = "com.example:driver:1";
        let path = root.join("maven").join(maven_path(coord).unwrap());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let bytes = b"PK\x03\x04test";
        fs::write(&path, bytes).unwrap();
        assert!(cached(root, coord).unwrap().is_none());
        fs::write(
            path.with_extension("jar.sha1"),
            format!("{:x}", sha1::Sha1::digest(bytes)),
        )
        .unwrap();
        assert_eq!(
            cached(root, coord).unwrap().unwrap(),
            "maven/com/example/driver/1/driver-1.jar"
        );
        fs::write(path, b"PK\x03\x04changed").unwrap();
        assert!(cached(root, coord).unwrap().is_none());
        assert!(cached(root, "../escape:a:b").is_err());
    }

    #[tokio::test]
    async fn explicitly_downloading_a_verified_jar_works_offline() {
        let dir = tempfile::tempdir().unwrap();
        let coord = "com.example:offline:1";
        let name = format!("maven/{}", maven_path(coord).unwrap());
        let path = dir.path().join(&name);
        let bytes = b"PK\x03\x04test";
        atomic_write(&path, bytes).unwrap();
        atomic_write(
            &path.with_extension("jar.sha1"),
            format!("{:x}", sha1::Sha1::digest(bytes)).as_bytes(),
        )
        .unwrap();
        let result = maven(dir.path(), coord, &|_| panic!("cache hit must not fetch"))
            .await
            .unwrap();
        assert_eq!(result, name);
    }

    #[tokio::test]
    #[ignore = "Downloads H2 from a separate HTTPS Maven repository"]
    async fn custom_mirror_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let coord = "com.h2database:h2:2.3.232";
        Repository::save(root, "https://repo1.maven.org/maven2").unwrap();
        let jar = maven(root, coord, &|_| {}).await.unwrap();
        assert!(jar.starts_with("mirrors/"));
        assert_eq!(cached(root, coord).unwrap(), Some(jar.clone()));
        Repository::save(root, "").unwrap();
        assert_eq!(cached(root, coord).unwrap(), None);
        assert!(root.join(jar).is_file());
    }

    #[tokio::test]
    #[ignore = "Downloads a JRE and H2 to a temporary directory"]
    async fn managed_runtime_and_maven_roundtrip() {
        use super::super::JdbcDriver;
        use crate::{db::drivers::DatabaseDriver, models::ConnectionForm};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let jar = maven(root, "com.h2database:h2:2.3.232", &|_| {})
            .await
            .unwrap();
        install(root, &|_| {}).await.unwrap();
        assert!(managed_java(root).is_file());
        let config =
            serde_json::json!({"url":"jdbc:h2:mem:test","class":"org.h2.Driver","jars":[jar]});
        fs::write(root.join("test.json"), config.to_string()).unwrap();
        let driver = JdbcDriver::open(
            &ConnectionForm {
                driver: "jdbc".into(),
                host: Some("test".into()),
                ..Default::default()
            },
            root,
        )
        .await
        .unwrap();
        assert_eq!(
            driver
                .execute_query("SELECT 'ready' AS STATE".into())
                .await
                .unwrap()
                .data[0]["STATE"],
            "ready"
        );
        driver.close().await;
    }
}
