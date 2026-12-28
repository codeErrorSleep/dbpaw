// Listing is intentionally metadata-only. Reuse always goes through downloads::maven,
// which verifies the receipt and JAR before returning a path to the profile.
use super::downloads::maven_path;
use serde::Serialize;
use std::{fs, path::Path};

#[derive(Serialize)]
pub(super) struct Artifact {
    coordinate: String,
    pub(super) jar: String,
    bytes: u64,
}

fn artifact(relative: &Path, bytes: u64) -> Option<Artifact> {
    if relative.extension()? != "jar" {
        return None;
    }
    let parts = relative
        .iter()
        .map(|s| s.to_str())
        .collect::<Option<Vec<_>>>()?;
    let [group @ .., artifact, version, _] = parts.as_slice() else {
        return None;
    };
    let coordinate = format!("{}:{artifact}:{version}", group.join("."));
    let expected = maven_path(&coordinate).ok()?;
    (relative == Path::new(&expected)).then_some(Artifact {
        coordinate,
        bytes,
        jar: expected,
    })
}

pub(super) fn list(base: &Path) -> Vec<Artifact> {
    let mut result = Vec::new();
    let mut directories = vec![base.to_owned()];
    while let Some(dir) = directories.pop() {
        // Do not follow symlinks into user libraries or recurse into a loop.
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(info) = entry.metadata() else { continue };
            if info.is_dir() {
                directories.push(path);
            } else if info.is_file() {
                if let Some(item) = path
                    .strip_prefix(base)
                    .ok()
                    .and_then(|p| artifact(p, info.len()))
                {
                    result.push(item);
                }
            }
        }
    }
    result.sort_by(|a, b| a.coordinate.cmp(&b.coordinate));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_canonical_maven_artifacts_are_listed() {
        let root = tempfile::tempdir().unwrap();
        assert!(list(root.path()).is_empty());
        let base = root.path().join("maven");
        for name in [
            "org/example/driver/1/driver-1.jar",
            "org/example/driver/1/other.jar",
            "org/example/driver/1/driver-1.jar.sha1",
            "com/acme/db.client/2.1/db.client-2.1.jar",
            "invalid.group/driver/1/driver-1.jar",
            "loose.jar",
        ] {
            let file = base.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, b"fixture").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&base, base.join("cycle")).unwrap();
        let cache = list(&base);
        assert_eq!(cache.len(), 2);
        assert_eq!(cache[0].coordinate, "com.acme:db.client:2.1");
        assert_eq!(cache[1].coordinate, "org.example:driver:1");
        assert_eq!(cache[0].bytes, 7);
    }
}
