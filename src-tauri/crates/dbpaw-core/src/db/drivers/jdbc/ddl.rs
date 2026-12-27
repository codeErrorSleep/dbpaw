//! Metadata-derived DDL is a preview. Never execute it as part of discovery.
use crate::{
    error::AppError,
    models::{ColumnInfo, ForeignKeyInfo, IndexInfo},
    sql::dialect::SqlDialect,
};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct ForeignColumn {
    sequence: usize,
    #[serde(flatten)]
    key: ForeignKeyInfo,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Definition {
    native: Option<String>,
    kind: Option<String>,
    quote: String,
    columns: Vec<ColumnInfo>,
    primary_keys: Vec<String>,
    foreign_keys: Vec<ForeignColumn>,
    indexes: Vec<IndexInfo>,
    incomplete_indexes: Vec<String>,
}

impl Definition {
    pub(super) fn render(
        self,
        schema: &str,
        table: &str,
        dialect: SqlDialect,
    ) -> Result<String, AppError> {
        if let Some(sql) = self.native {
            return Ok(sql);
        }
        if self.kind.is_some() {
            return Err(AppError::unsupported(
                "JDBC can only reconstruct base table DDL",
            ));
        }
        if self.columns.is_empty() {
            return Err(AppError::not_found("No JDBC table definition available"));
        }
        if self.quote.is_empty() {
            return Err(AppError::unsupported(
                "JDBC driver does not provide identifier quoting",
            ));
        }
        let quote = |name: &str| {
            let end = if self.quote == "[" { "]" } else { &self.quote };
            format!("{}{}{end}", self.quote, name.replace(end, &end.repeat(2)))
        };
        let qualify = |schema: &str, table: &str| {
            if schema.is_empty() {
                quote(table)
            } else {
                format!("{}.{}", quote(schema), quote(table))
            }
        };
        let names = |cols: &[String]| cols.iter().map(|n| quote(n)).collect::<Vec<_>>().join(", ");
        let target = qualify(schema, table);
        let mut lines = vec![];
        for col in &self.columns {
            let mut line = format!("{} {}", quote(&col.name), col.r#type);
            if let Some(value) = &col.default_value {
                line.push_str(&format!(" DEFAULT {value}"));
            }
            if !col.nullable {
                line.push_str(" NOT NULL");
            }
            lines.push(line);
        }
        if !self.primary_keys.is_empty() {
            lines.push(format!("PRIMARY KEY ({})", names(&self.primary_keys)));
        }
        let mut groups = BTreeMap::new();
        for part in &self.foreign_keys {
            let key = &part.key;
            groups
                .entry((&key.name, &key.referenced_schema, &key.referenced_table))
                .or_insert_with(Vec::new)
                .push(part);
        }
        for ((name, schema, table), mut parts) in groups {
            parts.sort_by_key(|p| p.sequence);
            // Unnamed constraints may be indistinguishable. Never merge them by guesswork.
            if parts.iter().enumerate().any(|(i, p)| p.sequence != i + 1) {
                continue;
            }
            let first = &parts[0].key;
            let local = parts
                .iter()
                .map(|p| quote(&p.key.column))
                .collect::<Vec<_>>()
                .join(", ");
            let remote = parts
                .iter()
                .map(|p| quote(&p.key.referenced_column))
                .collect::<Vec<_>>()
                .join(", ");
            let parent = qualify(schema.as_deref().unwrap_or_default(), table);
            let mut line = if name.is_empty() {
                String::new()
            } else {
                format!("CONSTRAINT {} ", quote(name))
            };
            line.push_str(&format!(
                "FOREIGN KEY ({local}) REFERENCES {parent} ({remote})"
            ));
            for (event, rule) in [("DELETE", &first.on_delete), ("UPDATE", &first.on_update)] {
                if let Some(action) = rule {
                    if action != "NO ACTION"
                        && !(dialect == SqlDialect::Oracle && event == "UPDATE")
                    {
                        line.push_str(&format!(" ON {event} {action}"));
                    }
                }
            }
            lines.push(line);
        }
        let mut sql = format!(
            "-- JDBC metadata preview. Review before use.\nCREATE TABLE {target} (\n  {}\n);",
            lines.join(",\n  ")
        );
        for idx in self.indexes {
            if idx.columns.is_empty()
                || self.incomplete_indexes.contains(&idx.name)
                || (idx.unique && idx.columns == self.primary_keys)
            {
                continue;
            }
            let unique = if idx.unique { "UNIQUE " } else { "" };
            sql.push_str(&format!(
                "\nCREATE {unique}INDEX {} ON {target} ({});",
                quote(&idx.name),
                names(&idx.columns)
            ));
        }
        if matches!(
            dialect,
            SqlDialect::H2
                | SqlDialect::Postgres
                | SqlDialect::Oracle
                | SqlDialect::Db2
                | SqlDialect::OpenGauss
        ) {
            for col in self.columns {
                if let Some(comment) = col.comment.filter(|v| !v.is_empty()) {
                    sql.push_str(&format!(
                        "\nCOMMENT ON COLUMN {target}.{} IS '{}';",
                        quote(&col.name),
                        comment.replace('\'', "''")
                    ));
                }
            }
        }
        Ok(sql)
    }
}
