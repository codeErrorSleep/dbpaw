use super::{conn_failed_error, AppError};
use crate::error::codes;

#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Problem {
    Driver,
    Java,
    Dns,
    Timeout,
    Network,
    Auth,
    Certificate,
    Tls,
    Profile,
    Lost,
    Unknown,
}

impl Problem {
    pub(super) fn error(self, detail: &str) -> AppError {
        let (number, title, advice) = match self {
            Self::Driver => (codes::JDBC_DRIVER, "JDBC driver unavailable", "Check the driver class and all required JARs in Driver Manager. Reinstall missing files."),
            Self::Java => (codes::JDBC_JAVA, "JDBC Java runtime unavailable or incompatible", "Install JRE 21 in Driver Manager or check JAVA_HOME, execute permissions and the driver’s Java requirement."),
            Self::Dns => (codes::JDBC_DNS, "JDBC hostname resolution failed", "Verify the database hostname, DNS and VPN connection."),
            Self::Timeout => (codes::JDBC_TIMEOUT, "JDBC connection timed out", "Check server availability, firewall, proxy and SSH tunnel settings."),
            Self::Network => (codes::JDBC_NETWORK, "JDBC connection failed", "Check the host, port, database service, firewall, proxy and SSH tunnel."),
            Self::Auth => (codes::JDBC_AUTH, "JDBC authentication failed", "Verify the username, password and account login permissions."),
            Self::Certificate => (codes::JDBC_CERTIFICATE, "JDBC TLS certificate validation failed", "Check the server hostname, certificate chain and trusted CA in the Java trust store."),
            Self::Tls => (codes::JDBC_TLS, "JDBC TLS negotiation failed", "Check TLS settings and compatible protocol versions on the driver and server."),
            Self::Profile => (codes::JDBC_PROFILE, "JDBC profile unavailable or incomplete", "Open Driver Manager and save a profile with a JDBC URL, driver class and JAR."),
            Self::Lost => (codes::JDBC_SESSION_LOST, "JDBC session lost. Request not sent.", "Check transaction status and restore session settings before retrying. The next request opens a new connection."),
            Self::Unknown => (codes::JDBC_UNKNOWN, "JDBC initialization failed", "Check the JDBC URL, driver compatibility and database server logs."),
        };
        let message = if detail.is_empty() {
            title.to_owned()
        } else {
            format!("{title}: {detail}")
        };
        let mut error = conn_failed_error(&message);
        if let AppError::ConnectionFailed { code, hint, .. } = &mut error {
            *code = number;
            *hint = Some(advice.into());
        }
        error
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::drivers::jdbc::JdbcDriver;
    use crate::models::ConnectionForm;

    #[tokio::test]
    #[ignore = "Requires Java 17+ and H2_JAR"]
    async fn jdbc_h2_opening_diagnostics() {
        let dir = tempfile::tempdir().unwrap();
        let jar = std::fs::canonicalize(std::env::var("H2_JAR").unwrap()).unwrap();
        let form = ConnectionForm {
            driver: "jdbc".into(),
            host: Some("probe".into()),
            username: Some("private-user".into()),
            password: Some("private-password".into()),
            ..Default::default()
        };
        let profile = dir.path().join("probe.json");
        let save = |class: &str, url: &str| {
            std::fs::write(
                &profile,
                serde_json::json!({"url":url,"class":class,"jars":[jar]}).to_string(),
            )
            .unwrap();
        };
        let check = |err: AppError, code| {
            assert_eq!(err.code(), code, "{err}");
            assert!(err.hint().is_some());
            assert!(!serde_json::to_string(&err).unwrap().contains("private-"));
        };
        check(
            JdbcDriver::open(&form, dir.path()).await.err().unwrap(),
            codes::JDBC_PROFILE,
        );
        save("private-missing.Driver", "jdbc:h2:mem:private-db");
        check(
            JdbcDriver::open(&form, dir.path()).await.err().unwrap(),
            codes::JDBC_DRIVER,
        );
        save("org.h2.Driver", "jdbc:h2:mem:private-db");
        let java = super::super::manager::managed_java(dir.path());
        std::fs::create_dir_all(java.parent().unwrap()).unwrap();
        std::fs::write(&java, b"invalid runtime").unwrap();
        check(
            JdbcDriver::open(&form, dir.path()).await.err().unwrap(),
            codes::JDBC_JAVA,
        );
        std::fs::remove_file(java).unwrap();
        let url = format!("jdbc:h2:file:{}/private-db", dir.path().display());
        save("org.h2.Driver", &url);
        let db = JdbcDriver::open(&form, dir.path()).await.unwrap();
        use crate::db::drivers::DatabaseDriver;
        db.close().await;
        let wrong = ConnectionForm {
            password: Some("private-wrong".into()),
            ..form
        };
        check(
            JdbcDriver::open(&wrong, dir.path()).await.err().unwrap(),
            codes::JDBC_AUTH,
        );
        save("org.h2.Driver", "jdbc:h2:tcp://127.0.0.1:0/private-db");
        check(
            JdbcDriver::open(&wrong, dir.path()).await.err().unwrap(),
            codes::JDBC_NETWORK,
        );
    }
}
