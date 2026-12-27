use super::{AppError, ConnectionForm, Profile};
use crate::network::{start_network_tunnel, tunnel_enabled, NetworkTunnel};

fn unsupported() -> AppError {
    AppError::unsupported("JDBC forwarding requires a supported single-host URL with an explicit TCP port and no endpoint overrides")
}

// Driver-specific routing options (including discovery and socket factories) may
// ignore the URL authority. Only forward known URL grammars and inert options.
fn option(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "ssl"
            | "sslmode"
            | "usessl"
            | "requiressl"
            | "encrypt"
            | "trustservercertificate"
            | "hostnameincertificate"
            | "connecttimeout"
            | "sockettimeout"
            | "logintimeout"
            | "applicationname"
            | "characterencoding"
            | "useunicode"
            | "servertimezone"
            | "currentschema"
            | "schema"
            | "databasename"
            | "allowpublickeyretrieval"
    )
}

fn endpoint(profile: &Profile) -> Result<(&str, &str, u16, &str), AppError> {
    let prefix = match profile.class.as_str() {
        "org.postgresql.Driver" => "jdbc:postgresql://",
        "com.mysql.cj.jdbc.Driver" => "jdbc:mysql://",
        "org.mariadb.jdbc.Driver" => "jdbc:mariadb://",
        "oracle.jdbc.OracleDriver" => "jdbc:oracle:thin:@//",
        "com.microsoft.sqlserver.jdbc.SQLServerDriver" => "jdbc:sqlserver://",
        "com.ibm.db2.jcc.DB2Driver" => "jdbc:db2://",
        "dm.jdbc.driver.DmDriver" => "jdbc:dm://",
        "com.kingbase8.Driver" => "jdbc:kingbase8://",
        "com.oceanbase.jdbc.Driver" => "jdbc:oceanbase://",
        "org.opengauss.Driver" => "jdbc:opengauss://",
        _ => return Err(unsupported()),
    };
    let rest = profile.url.strip_prefix(prefix).ok_or_else(unsupported)?;
    let (addr, suffix) = rest.split_at(rest.find(['/', '?', ';']).unwrap_or(rest.len()));
    let (host, port) = addr.rsplit_once(':').ok_or_else(unsupported)?;
    let host = if let Some(ip) = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        ip.parse::<std::net::Ipv6Addr>()
            .map_err(|_| unsupported())?;
        ip
    } else if !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
    {
        host
    } else {
        return Err(unsupported());
    };
    let port = port
        .parse::<u16>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(unsupported)?;
    let mut parts = suffix.split(['?', ';', '&']);
    let path = parts.next().unwrap_or_default();
    if (!path.is_empty() && !path.starts_with('/'))
        || !path
            .trim_start_matches('/')
            .chars()
            .all(|c| c.is_alphanumeric() || "._ $-".contains(c))
        || path.starts_with("//")
        || profile.properties.keys().any(|k| !option(k))
    {
        return Err(unsupported());
    }
    for field in parts {
        let (key, value) = field.split_once('=').ok_or_else(unsupported)?;
        if !option(key)
            || value.contains(['\r', '\n', '\0', '/', '\\', ',', '@', '#', '=', '{', '}'])
        {
            return Err(unsupported());
        }
    }
    Ok((prefix, host, port, suffix))
}

pub(super) async fn forward(
    form: &ConnectionForm,
    profile: &mut Profile,
) -> Result<Option<NetworkTunnel>, AppError> {
    if !tunnel_enabled(form) {
        return Ok(None);
    }
    let (prefix, host, port, suffix) = endpoint(profile)?;
    let mut target = form.clone();
    target.host = Some(host.to_owned());
    target.port = Some(i64::from(port));
    let tunnel = start_network_tunnel(&target).await?;
    profile.url = format!("{prefix}127.0.0.1:{}{suffix}", tunnel.local_port);
    Ok(Some(tunnel))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn ssh_rewrites_only_the_runtime_url_and_releases_listener() {
        let form = ConnectionForm {
            driver: "jdbc".into(),
            host: Some("profile".into()),
            ssh_enabled: Some(true),
            ssh_host: Some("127.0.0.1".into()),
            ssh_username: Some("tester".into()),
            ssh_password: Some("test".into()),
            ..Default::default()
        };
        let mut profile = Profile {
            class: "com.microsoft.sqlserver.jdbc.SQLServerDriver".into(),
            url: "jdbc:sqlserver://db.invalid:1433;databaseName=mydb;encrypt=true".into(),
            properties: Default::default(),
            jars: vec![],
        };
        let tunnel = forward(&form, &mut profile).await.unwrap().unwrap();
        let port = tunnel.local_port;
        assert_eq!(form.host.as_deref(), Some("profile"));
        assert_eq!(
            profile.url,
            format!("jdbc:sqlserver://127.0.0.1:{port};databaseName=mydb;encrypt=true")
        );
        drop(tunnel);
        for _ in 0..100 {
            if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("JDBC SSH listener survived disconnect");
    }

    #[test]
    fn accepts_all_network_presets() {
        let json = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../src/lib/jdbc-presets.json"
        ));
        for preset in serde_json::from_str::<Vec<serde_json::Value>>(json).unwrap() {
            let url = preset["url"].as_str().unwrap();
            if !url.contains("//") {
                continue;
            }
            let profile = Profile {
                class: preset["driver"].as_str().unwrap().to_string(),
                url: url.to_string(),
                jars: vec![],
                properties: Default::default(),
            };
            assert_eq!(endpoint(&profile).unwrap().1, "localhost");
        }
    }

    #[test]
    fn single_endpoint_only() {
        let mut profile = Profile {
            class: "org.postgresql.Driver".into(),
            url: "jdbc:postgresql://[::1]:5432/app?sslmode=require".into(),
            jars: vec![],
            properties: Default::default(),
        };
        assert_eq!(
            endpoint(&profile).unwrap(),
            ("jdbc:postgresql://", "::1", 5432, "/app?sslmode=require")
        );
        for rest in [
            "one,two:123/db",
            "one:123,two:456/db",
            "one:0/db",
            "one/db",
            "one:123/db?host=other",
            "one:123/db?socketFactory=unsafe",
            "one:123/db;failoverPartner=two",
        ] {
            profile.url = format!("jdbc:postgresql://{rest}");
            assert!(endpoint(&profile).is_err());
        }
        profile.url = "jdbc:postgresql://one:123/db".into();
        profile.properties.insert("PGHOST".into(), "two".into());
        assert!(endpoint(&profile).is_err());
    }
}
