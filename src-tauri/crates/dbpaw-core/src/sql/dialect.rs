//! SQL fragments for driver-generated statements. Never parse or rewrite user SQL here.
use crate::error::AppError;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum SqlDialect {
    #[default]
    Generic,
    MySql,
    Postgres,
    Sqlite,
    DuckDb,
    ClickHouse,
    SqlServer,
    Oracle,
    Db2,
    H2,
    Dameng,
    Kingbase,
    OceanBase,
    OpenGauss,
}

/// Validated one-based pagination. Bound queries can use the same offset
/// calculation without interpolating placeholders into an SQL string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageWindow {
    limit: i64,
    offset: i64,
}

impl PageWindow {
    pub fn new(page: i64, limit: i64) -> Result<Self, AppError> {
        if page < 1 || limit < 1 {
            return Err(AppError::validation("Page and limit must be positive"));
        }
        let offset = (page - 1)
            .checked_mul(limit)
            .ok_or_else(|| AppError::validation("Page offset exceeds the supported range"))?;
        Ok(Self { limit, offset })
    }

    pub fn offset(self) -> i64 {
        self.offset
    }
    pub fn limit(self) -> i64 {
        self.limit
    }
}

impl SqlDialect {
    /// JDBC is a transport. Its driver resolves the dialect from the profile.
    pub fn from_driver(driver: &str) -> Self {
        match driver.to_ascii_lowercase().as_str() {
            "mysql" | "mariadb" | "tidb" | "starrocks" | "doris" => Self::MySql,
            "postgres" | "postgresql" => Self::Postgres,
            "sqlite" => Self::Sqlite,
            "duckdb" => Self::DuckDb,
            "clickhouse" => Self::ClickHouse,
            "mssql" | "sqlserver" => Self::SqlServer,
            "oracle" => Self::Oracle,
            "db2" => Self::Db2,
            "h2" => Self::H2,
            "dm" | "dameng" => Self::Dameng,
            "kingbase" | "kingbase8" | "kingbasees" => Self::Kingbase,
            "oceanbase" => Self::OceanBase,
            "opengauss" => Self::OpenGauss,
            _ => Self::Generic,
        }
    }

    /// Quote one identifier verbatim. A dot inside the name is data.
    /// The driver still owns name validation and case normalization.
    pub fn quote_identifier(self, name: &str) -> String {
        match self {
            Self::MySql | Self::ClickHouse => format!("`{}`", name.replace('`', "``")),
            Self::SqlServer => format!("[{}]", name.replace(']', "]]")),
            _ => format!("\"{}\"", name.replace('"', "\"\"")),
        }
    }

    pub fn qualified_table(self, schema: Option<&str>, table: &str) -> String {
        let table = self.quote_identifier(table);
        match schema {
            Some(name) => format!("{}.{table}", self.quote_identifier(name)),
            None => table,
        }
    }

    /// Render only the suffix of an application-built SELECT, without a leading
    /// space. SQL Server OFFSET/FETCH requires ORDER BY and version 2012+.
    pub fn page_clause(self, window: PageWindow, ordered: bool) -> Result<String, AppError> {
        let PageWindow { limit, offset } = window;
        match self {
            Self::MySql
            | Self::Postgres
            | Self::Sqlite
            | Self::DuckDb
            | Self::ClickHouse
            | Self::H2
            | Self::OpenGauss => Ok(format!("LIMIT {limit} OFFSET {offset}")),
            Self::SqlServer if !ordered => Err(AppError::validation(
                "SQL Server pagination requires ORDER BY",
            )),
            Self::Oracle | Self::Db2 | Self::SqlServer => {
                Ok(format!("OFFSET {offset} ROWS FETCH NEXT {limit} ROWS ONLY"))
            }
            // A vendor name alone does not establish the server compatibility mode.
            Self::Generic | Self::Dameng | Self::Kingbase | Self::OceanBase => Err(
                AppError::unsupported("No verified SQL pagination syntax for this dialect"),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PageWindow, SqlDialect::*};

    #[test]
    fn identifier_components_are_escaped_independently() {
        assert_eq!(MySql.qualified_table(Some("a`b"), "t.x"), "`a``b`.`t.x`");
        assert_eq!(
            Postgres.qualified_table(Some("schema"), "x\"y"),
            "\"schema\".\"x\"\"y\""
        );
        assert_eq!(SqlServer.qualified_table(None, "t]est"), "[t]]est]");
        assert_eq!(Sqlite.qualified_table(None, "中文 表"), "\"中文 表\"");
        assert_eq!(ClickHouse.quote_identifier("a`b"), "`a``b`");
    }

    #[test]
    fn pages_validate_ranges_and_preserve_parameter_order() {
        assert_eq!(PageWindow::new(1, 25).unwrap().offset(), 0);
        for (page, limit) in [(0, 1), (1, 0), (i64::MIN, 1), (i64::MAX, 2)] {
            assert!(PageWindow::new(page, limit).is_err());
        }
        let page = PageWindow::new(3, 25).unwrap();
        for dialect in [MySql, Postgres, Sqlite, DuckDb, ClickHouse, H2, OpenGauss] {
            assert_eq!(
                dialect.page_clause(page, false).unwrap(),
                "LIMIT 25 OFFSET 50"
            );
        }
        for dialect in [Oracle, Db2, SqlServer] {
            assert_eq!(
                dialect.page_clause(page, true).unwrap(),
                "OFFSET 50 ROWS FETCH NEXT 25 ROWS ONLY"
            );
        }
        for dialect in [SqlServer, Generic, OceanBase, Kingbase, Dameng] {
            assert!(dialect.page_clause(page, false).is_err());
        }
    }

    #[test]
    fn transport_and_unknown_drivers_do_not_guess_a_dialect() {
        for driver in ["jdbc", "unknown", "redis"] {
            assert_eq!(super::SqlDialect::from_driver(driver), Generic);
        }
        for driver in ["MySQL", "MariaDB", "tidb", "starrocks", "doris"] {
            assert_eq!(super::SqlDialect::from_driver(driver), MySql);
        }
    }
}
