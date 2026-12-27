use crate::error::AppError;
use std::collections::{BTreeMap, HashSet};

pub(super) fn validate(properties: &BTreeMap<String, String>) -> Result<(), AppError> {
    let mut seen = HashSet::new();
    if properties.len() > 64 {
        return Err(AppError::validation(
            "At most 64 JDBC properties are supported",
        ));
    }
    for (key, value) in properties {
        let lower = key.to_ascii_lowercase();
        let normalized = lower.replace(['-', '_', '.'], "");
        if key.is_empty()
            || key.len() > 128
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            || value.len() > 4096
            || value.contains(['\r', '\n', '\0'])
            || !seen.insert(lower)
            || matches!(
                normalized.as_str(),
                "user"
                    | "username"
                    | "uid"
                    | "pass"
                    | "apikey"
                    | "privatekey"
                    | "constructor"
                    | "proto"
                    | "prototype"
            )
            || ["password", "passwd", "pwd", "token", "secret", "credential"]
                .iter()
                .any(|s| normalized.contains(s))
        {
            return Err(AppError::validation("Invalid, duplicate or sensitive JDBC property. Use the login fields for credentials."));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_secrets_and_duplicates_without_echoing_values() {
        for key in [
            "user",
            "USERNAME",
            "Pwd",
            "sslPassword",
            "access_token",
            "client-secret",
            "a=b",
            "",
        ] {
            let err =
                validate(&BTreeMap::from([(key.into(), "private-value".into())])).unwrap_err();
            assert!(!err.to_string().contains("private-value"));
        }
        assert!(validate(&BTreeMap::from([
            ("ssl".into(), "true".into()),
            ("SSL".into(), "false".into())
        ]))
        .is_err());
        assert!(validate(&BTreeMap::from([(
            "ApplicationName".into(),
            "测试=a".into()
        )]))
        .is_ok());
    }
}
