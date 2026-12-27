use super::AppError;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Insert,
    Update,
    Delete,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableEdit {
    op: Operation,
    keys: BTreeMap<String, String>,
    values: BTreeMap<String, Option<String>>,
}

pub(super) fn encode(
    schema: &str,
    table: &str,
    edits: &[TableEdit],
) -> Result<Vec<String>, AppError> {
    if table.is_empty() || edits.is_empty() || edits.len() > 10000 {
        return Err(AppError::validation(
            "Expected a table and 1–10000 JDBC edits",
        ));
    }
    let mut fields = vec!["edits".to_owned(), schema.into(), table.into()];
    for edit in edits {
        let op = match edit.op {
            Operation::Insert if edit.keys.is_empty() && !edit.values.is_empty() => "insert",
            Operation::Update if !edit.keys.is_empty() && !edit.values.is_empty() => "update",
            Operation::Delete if !edit.keys.is_empty() && edit.values.is_empty() => "delete",
            _ => {
                return Err(AppError::validation(
                    "Missing JDBC edit values or primary keys",
                ))
            }
        };
        fields.push(op.into());
        fields.push(edit.keys.len().to_string());
        for (name, value) in &edit.keys {
            fields.extend([name.clone(), value.clone()]);
        }
        fields.push(edit.values.len().to_string());
        for (name, value) in &edit.values {
            fields.extend([
                name.clone(),
                value.is_none().to_string(),
                value.clone().unwrap_or_default(),
            ]);
        }
    }
    if fields.iter().map(String::len).sum::<usize>() > 16 * 1024 * 1024 {
        return Err(AppError::validation("JDBC edits exceed 16 MiB"));
    }
    Ok(fields)
}
