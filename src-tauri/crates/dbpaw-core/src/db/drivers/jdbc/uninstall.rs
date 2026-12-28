use super::{
    downloads::maven_path,
    manager::{io_error, read_profile},
    repository::Repository,
    AppError,
};
use std::{
    fs,
    path::Path,
    sync::{Mutex, MutexGuard},
};

// Serialize profile publication, cache writes and deletion. Never hold across HTTP.
static STORAGE: Mutex<()> = Mutex::new(());
pub(super) fn lock() -> Result<MutexGuard<'static, ()>, AppError> {
    STORAGE
        .lock()
        .map_err(|_| AppError::internal("JDBC storage lock unavailable"))
}

pub(super) fn remove(root: &Path, coordinate: &str, mirror: &str) -> Result<(), AppError> {
    let _guard = lock()?;
    let repo = Repository::load(root)?;
    if repo.base != mirror {
        return Err(AppError::validation(
            "Maven repository changed. Refresh the driver list.",
        ));
    }
    let relative = format!("{}/{}", repo.directory, maven_path(coordinate)?);
    // Accept only regular files inside the managed repository, never a path from the UI.
    let mut path = root.to_owned();
    for component in Path::new(&relative) {
        path.push(component);
        if path.symlink_metadata().map_err(io_error)?.is_symlink() {
            return Err(AppError::validation("Cannot uninstall linked JDBC files"));
        }
    }
    let receipt = path.with_extension("jar.sha1");
    if !path.is_file()
        || !receipt
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() == 40)
    {
        return Err(AppError::validation(
            "Missing JDBC cache receipt. Verify the driver before uninstalling.",
        ));
    }
    let target = path.canonicalize().map_err(io_error)?;
    for entry in fs::read_dir(root).map_err(io_error)? {
        let file = entry.map_err(io_error)?.path();
        if file
            .extension()
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("json"))
        {
            continue;
        }
        let profile = read_profile(&file).ok_or_else(|| {
            AppError::validation(
                "Cannot check all JDBC profiles. Repair unreadable profiles first.",
            )
        })?;
        for jar in &profile.jars {
            let jar = root.join(jar);
            if jar == path || jar.canonicalize().is_ok_and(|p| p == target) {
                return Err(AppError::validation(
                    "This driver version is still used by a JDBC profile",
                ));
            }
        }
    }
    fs::remove_file(path).map_err(io_error)?;
    fs::remove_file(receipt).map_err(io_error)
}

#[cfg(test)]
mod tests {
    use super::super::{manager::store, Profile};
    use super::*;

    #[test]
    fn uninstall_only_unused_managed_versions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let coord = "org.example:driver:1";
        let repo = Repository::load(root).unwrap();
        let path = root.join("maven").join(maven_path(coord).unwrap());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"fixture").unwrap();
        let receipt = path.with_extension("jar.sha1");
        assert!(remove(root, coord, &repo.base).is_err());
        fs::write(&receipt, b"0".repeat(40)).unwrap();
        assert!(remove(root, "../bad:driver:1", &repo.base).is_err());
        assert!(remove(root, coord, "https://other.example/").is_err());
        let local = root.join("local.jar");
        fs::write(&local, b"local").unwrap();
        let mut profile = Profile {
            class: "example.Driver".into(),
            url: "jdbc:example:test".into(),
            properties: Default::default(),
            jars: vec![path.to_string_lossy().into_owned()],
        };
        store(root, "one", profile.clone(), false).unwrap();
        profile.jars = vec![path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .into_owned()];
        store(root, "two", profile.clone(), false).unwrap();
        profile.jars = vec!["local.jar".into()];
        store(root, "one", profile.clone(), true).unwrap();
        assert!(remove(root, coord, &repo.base).is_err());
        store(root, "two", profile, true).unwrap();
        fs::write(root.join("broken.json"), b"bad").unwrap();
        assert!(remove(root, coord, &repo.base).is_err());
        fs::remove_file(root.join("broken.json")).unwrap();
        remove(root, coord, &repo.base).unwrap();
        assert!(!path.exists() && !receipt.exists() && local.is_file());
    }

    #[cfg(unix)]
    #[test]
    fn never_follow_links_for_uninstall() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let coord = "org.example:driver:1";
        let repo = Repository::load(root).unwrap();
        let path = root.join("outside").join(maven_path(coord).unwrap());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"local").unwrap();
        fs::write(path.with_extension("jar.sha1"), b"0".repeat(40)).unwrap();
        std::os::unix::fs::symlink(root.join("outside"), root.join("maven")).unwrap();
        assert!(remove(root, coord, &repo.base).is_err());
        assert!(path.exists());
    }
}
