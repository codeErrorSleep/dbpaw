use super::{downloads::atomic_write, manager::io_error, transport::CENTRAL};
use crate::error::AppError;
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

const CONFIG: &str = "maven-repository.txt";

pub(super) struct Repository {
    pub base: String,
    pub directory: String,
}

impl Repository {
    fn parse(input: &str) -> Result<Self, AppError> {
        let input = input.trim();
        let invalid = || {
            AppError::validation(
                "Use an HTTPS Maven base URL without credentials, query or fragment",
            )
        };
        let base = if input.is_empty() {
            CENTRAL.to_owned()
        } else {
            if input.len() > 2048
                || input.contains(['\\', '?', '#', '@'])
                || input.chars().any(char::is_whitespace)
                || !input.starts_with("https://")
            {
                return Err(invalid());
            }
            let url = reqwest::Url::parse(input).map_err(|_| invalid())?;
            if url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
                return Err(invalid());
            }
            format!("{}/", url.as_str().trim_end_matches('/'))
        };
        // The transport only alternates between official Central hosts for
        // Central paths. Reject a nested Central URL as a custom repository.
        if base.len() > 2048 || (base != CENTRAL && base.starts_with(CENTRAL)) {
            return Err(invalid());
        }
        let directory = if base == CENTRAL {
            "maven".into()
        } else {
            format!("mirrors/{:x}", Sha256::digest(base.as_bytes()))
        };
        Ok(Self { base, directory })
    }

    pub fn load(root: &Path) -> Result<Self, AppError> {
        match fs::read_to_string(root.join(CONFIG)) {
            Ok(value) => Self::parse(&value),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::parse(""),
            Err(e) => Err(io_error(e)),
        }
    }

    pub fn save(root: &Path, input: &str) -> Result<(), AppError> {
        let repo = Self::parse(input)?;
        atomic_write(&root.join(CONFIG), repo.base.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repository_settings_are_persistent_scoped_and_validated() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        assert_eq!(Repository::load(root).unwrap().directory, "maven");
        Repository::save(root, "https://EXAMPLE.com/repository/releases").unwrap();
        let repo = Repository::load(root).unwrap();
        assert_eq!(repo.base, "https://example.com/repository/releases/");
        assert!(repo.directory.starts_with("mirrors/"));
        assert_ne!(
            repo.directory,
            Repository::parse("https://example.com/other")
                .unwrap()
                .directory
        );
        for invalid in [
            "http://host",
            "file:///tmp",
            "https://user:p@host",
            "https://host/?secret",
            "https://host/#frag",
            "https://",
            "https://a b",
        ] {
            assert!(Repository::save(root, invalid).is_err());
        }
        assert_eq!(Repository::load(root).unwrap().base, repo.base);
        Repository::save(root, "").unwrap();
        assert_eq!(Repository::load(root).unwrap().base, CENTRAL);
    }
}
