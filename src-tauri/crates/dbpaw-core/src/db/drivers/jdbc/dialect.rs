use super::Profile;
use crate::sql::dialect::SqlDialect;

impl Profile {
    // This table also defines the URL grammars the tunnel can safely rewrite.
    // H2 memory and file URLs have no network authority.
    pub(super) fn network_dialect(&self) -> Option<(SqlDialect, &'static str)> {
        use SqlDialect::*;
        Some(match self.class.as_str() {
            "org.postgresql.Driver" => (Postgres, "jdbc:postgresql://"),
            "com.mysql.cj.jdbc.Driver" => (MySql, "jdbc:mysql://"),
            "org.mariadb.jdbc.Driver" => (MySql, "jdbc:mariadb://"),
            "oracle.jdbc.OracleDriver" => (Oracle, "jdbc:oracle:thin:@//"),
            "com.microsoft.sqlserver.jdbc.SQLServerDriver" => (SqlServer, "jdbc:sqlserver://"),
            "com.ibm.db2.jcc.DB2Driver" => (Db2, "jdbc:db2://"),
            "dm.jdbc.driver.DmDriver" => (Dameng, "jdbc:dm://"),
            "com.kingbase8.Driver" => (Kingbase, "jdbc:kingbase8://"),
            "com.oceanbase.jdbc.Driver" => (OceanBase, "jdbc:oceanbase://"),
            "org.opengauss.Driver" => (OpenGauss, "jdbc:opengauss://"),
            _ => return None,
        })
    }

    pub(super) fn sql_dialect(&self) -> SqlDialect {
        if self.class == "org.h2.Driver" && self.url.starts_with("jdbc:h2:") {
            return SqlDialect::H2;
        }
        self.network_dialect()
            .filter(|(_, prefix)| self.url.starts_with(prefix))
            .map(|(dialect, _)| dialect)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_profiles_agree_with_driver_families() {
        let presets = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../src/lib/jdbc-presets.json"
        ));
        for item in serde_json::from_str::<Vec<serde_json::Value>>(presets).unwrap() {
            let name = item["name"].as_str().unwrap();
            let profile = Profile {
                class: item["driver"].as_str().unwrap().into(),
                url: item["url"].as_str().unwrap().into(),
                jars: vec![],
                properties: Default::default(),
            };
            let expected = match name {
                "IBM Db2" => SqlDialect::Db2,
                "SQL Server" => SqlDialect::SqlServer,
                "custom" => SqlDialect::Generic,
                other => SqlDialect::from_driver(other),
            };
            assert_eq!(profile.sql_dialect(), expected, "{name}");
            if name != "custom" {
                assert_ne!(expected, SqlDialect::Generic, "{name}");
            }
        }
    }

    #[test]
    fn do_not_guess_from_url_or_class_alone() {
        let mut profile = Profile {
            class: "custom.Driver".into(),
            url: "jdbc:postgresql://db:5432/orders".into(),
            jars: vec![],
            properties: Default::default(),
        };
        assert_eq!(profile.sql_dialect(), SqlDialect::Generic);
        profile.class = "com.mysql.cj.jdbc.Driver".into();
        assert_eq!(profile.sql_dialect(), SqlDialect::Generic);
    }
}
