pub use super::transport::Progress;
use super::{cache, downloads, properties, repository::Repository, Profile};
use crate::error::AppError;
use serde::Serialize;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

pub fn root() -> Result<PathBuf, AppError> {
    dirs::home_dir()
        .map(|p| p.join(".dbpaw/jdbc"))
        .ok_or_else(|| AppError::internal("Home directory unavailable"))
}

pub(super) fn validate_id(id: &str) -> Result<(), AppError> {
    if id.is_empty()
        || id.len() > 80
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(AppError::validation(
            "Invalid JDBC profile ID (use letters, digits, - or _)",
        ));
    }
    Ok(())
}

pub(super) fn jar_paths(root: &Path, profile: &Profile) -> Result<Vec<PathBuf>, AppError> {
    let jars: Vec<_> = profile.jars.iter().map(|p| root.join(p)).collect();
    if jars.is_empty()
        || jars
            .iter()
            .any(|p| p.extension().is_none_or(|s| s != "jar") || !p.is_file())
    {
        return Err(super::Problem::Driver.error("Missing JDBC driver JAR"));
    }
    Ok(jars)
}

pub(super) fn managed_java(root: &Path) -> PathBuf {
    root.join("temurin-21").join(if cfg!(windows) {
        "bin/java.exe"
    } else {
        "bin/java"
    })
}

pub(super) fn java_path(root: &Path) -> PathBuf {
    let managed = managed_java(root);
    if managed.is_file() {
        return managed;
    }
    std::env::var_os("JAVA_HOME")
        .map(|h| Path::new(&h).join("bin/java"))
        .unwrap_or_else(|| "java".into())
}

pub(super) async fn version(java: &Path) -> Option<String> {
    let output = tokio::time::timeout(
        Duration::from_secs(6),
        tokio::process::Command::new(java)
            .arg("-version")
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let value = stderr
        .lines()
        .find_map(|s| s.split_once("version \""))?
        .1
        .split('"')
        .next()?;
    let major = value.split(['.', '-', '+']).next()?.parse::<u32>().ok()?;
    (major >= 17).then(|| value.to_owned())
}

#[derive(Serialize)]
pub struct Entry {
    id: String,
    profile: Profile,
    ready: bool,
}
#[derive(Serialize)]
pub struct Inventory {
    mirror: String,
    #[serde(rename = "cachedJar")]
    cached_jar: Option<String>,
    cache: Vec<cache::Artifact>,
    profiles: Vec<Entry>,
    invalid: Vec<String>,
    java: Option<String>,
    managed: bool,
}

fn credential_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("password=")
        || lower.contains("pwd=")
        || lower.contains("accesstoken=")
        || lower
            .split_once("//")
            .is_some_and(|(_, s)| s.split('/').next().is_some_and(|a| a.contains('@')))
        || lower
            .strip_prefix("jdbc:oracle:thin:")
            .is_some_and(|s| s.split_once('@').is_some_and(|(u, _)| u.contains('/')))
}

pub(super) fn read_profile(path: &Path) -> Option<Profile> {
    let info = path.symlink_metadata().ok()?;
    if !info.is_file() || info.len() > 128 * 1024 {
        return None;
    }
    let profile: Profile = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (!credential_url(&profile.url) && properties::validate(&profile.properties).is_ok())
        .then_some(profile)
}

pub async fn inventory(coordinate: Option<&str>) -> Result<Inventory, AppError> {
    let root = root()?;
    let mut profiles = vec![];
    let mut invalid = vec![];
    if root.exists() {
        for entry in fs::read_dir(&root).map_err(io_error)? {
            let path = entry.map_err(io_error)?.path();
            if path.extension().is_none_or(|s| s != "json") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if validate_id(id).is_err() {
                continue;
            }
            if let Some(profile) = read_profile(&path) {
                profiles.push(Entry {
                    id: id.into(),
                    ready: jar_paths(&root, &profile).is_ok(),
                    profile,
                });
            } else {
                invalid.push(id.to_string());
            }
        }
    }
    profiles.sort_by(|a, b| a.id.cmp(&b.id));
    // The preset form only needs one verified JAR. The manager lists all
    // versions without hashing every driver each time the dialog opens.
    let repo = Repository::load(&root)?;
    let mirror = repo.base.clone();
    let cache_root = root.clone();
    let coordinate = coordinate.map(str::to_owned);
    let (cached_jar, cache) = tokio::task::spawn_blocking(move || match coordinate {
        Some(coord) => {
            downloads::cached_in(&cache_root, &coord, &repo).map(|jar| (jar, Vec::new()))
        }
        None => {
            let mut artifacts = cache::list(&cache_root.join(&repo.directory));
            for item in &mut artifacts {
                item.jar = format!("{}/{}", repo.directory, item.jar);
            }
            Ok((None, artifacts))
        }
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))??;
    Ok(Inventory {
        mirror,
        cached_jar,
        cache,
        profiles,
        invalid,
        java: version(&java_path(&root)).await,
        managed: managed_java(&root).is_file(),
    })
}

pub(super) fn io_error(e: std::io::Error) -> AppError {
    AppError::internal(format!("JDBC storage: {e}"))
}

pub fn save(id: &str, profile: Profile, replace: bool) -> Result<(), AppError> {
    store(&root()?, id, profile, replace)
}

pub(super) fn store(
    root: &Path,
    id: &str,
    profile: Profile,
    replace: bool,
) -> Result<(), AppError> {
    validate_id(id)?;
    let _guard = super::uninstall::lock()?;
    if !profile.url.starts_with("jdbc:")
        || profile.url.len() < 7
        || credential_url(&profile.url)
        || profile.url.contains(['\n', '\r'])
        || profile.class.trim().is_empty()
        || !profile
            .class
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'$'))
    {
        return Err(AppError::validation(
            "Use a driver class and a JDBC URL without credentials",
        ));
    }
    properties::validate(&profile.properties)?;
    let jars = jar_paths(root, &profile)?;
    std::env::join_paths(jars).map_err(|_| AppError::validation("Invalid JDBC classpath"))?;
    let data =
        serde_json::to_vec_pretty(&profile).map_err(|e| AppError::internal(e.to_string()))?;
    if data.len() > 128 * 1024 {
        return Err(AppError::validation("JDBC profile too large"));
    }
    fs::create_dir_all(root).map_err(io_error)?;
    let path = root.join(format!("{id}.json"));
    let mut temp = tempfile::NamedTempFile::new_in(root).map_err(io_error)?;
    temp.write_all(&data).map_err(io_error)?;
    temp.as_file().sync_all().map_err(io_error)?;
    if replace {
        if read_profile(&path).is_none() {
            return Err(AppError::validation("Profile missing or protected"));
        }
        temp.persist(path).map_err(|e| io_error(e.error))?;
    } else {
        temp.persist_noclobber(path).map_err(|e| {
            if e.error.kind() == std::io::ErrorKind::AlreadyExists {
                AppError::already_exists("JDBC profile already exists")
            } else {
                io_error(e.error)
            }
        })?;
    }
    Ok(())
}

pub fn remove(id: &str) -> Result<(), AppError> {
    validate_id(id)?;
    let path = root()?.join(format!("{id}.json"));
    if read_profile(&path).is_none() {
        return Err(AppError::validation("Profile missing or protected"));
    }
    fs::remove_file(path).map_err(io_error)
}

pub fn uninstall(coordinate: &str, mirror: &str) -> Result<(), AppError> {
    super::uninstall::remove(&root()?, coordinate, mirror)
}

pub fn set_mirror(url: &str) -> Result<(), AppError> {
    let _guard = super::uninstall::lock()?;
    Repository::save(&root()?, url)
}

pub async fn download(
    coordinate: &str,
    report: impl Fn(Progress) + Send + Sync,
) -> Result<String, AppError> {
    downloads::maven(&root()?, coordinate, &report).await
}
pub async fn install(report: impl Fn(Progress) + Send + Sync) -> Result<(), AppError> {
    downloads::install(&root()?, &report).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_profiles_are_atomic_and_cannot_overwrite_by_accident() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("test.jar"), []).unwrap();
        let mut p = Profile {
            properties: Default::default(),
            class: "org.h2.Driver".into(),
            url: "jdbc:h2:mem:demo".into(),
            jars: vec!["test.jar".into()],
        };
        assert!(store(root, "../escape", p.clone(), false).is_err());
        store(root, "demo", p.clone(), false).unwrap();
        assert!(store(root, "demo", p.clone(), false).is_err());
        p.url = "jdbc:h2:mem:demo;PASSWORD=secret".into();
        assert!(store(root, "demo", p.clone(), true).is_err());
        assert_eq!(
            read_profile(&root.join("demo.json")).unwrap().url,
            "jdbc:h2:mem:demo"
        );
        p.url = "jdbc:h2:mem:updated".into();
        store(root, "demo", p, true).unwrap();
        assert_eq!(
            read_profile(&root.join("demo.json")).unwrap().url,
            "jdbc:h2:mem:updated"
        );
    }
}
