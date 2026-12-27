//! Restrict grid input to column predicates and sort keys. Never forward raw
//! expressions or AST display strings to a driver.
use crate::error::AppError;
use sqlparser::{
    ast::{BinaryOperator as Op, Expr, InTarget, OrderBySort, UnaryOperator, Value},
    dialect::GenericDialect,
    keywords::Keyword,
    parser::Parser,
    tokenizer::{Token, Tokenizer, Whitespace},
};

#[derive(Debug, PartialEq)]
pub(crate) enum Part {
    Sql(&'static str),
    Column(String),
    Parameter(String),
}

fn invalid() -> AppError {
    AppError::validation("Use column comparisons, LIKE, IN, BETWEEN, IS NULL and AND/OR in filters, or column names with ASC/DESC in sorting")
}

fn parser(input: &str) -> Result<Parser<'static>, AppError> {
    if input.len() > 16384 || input.contains('\0') {
        return Err(invalid());
    }
    let tokens = Tokenizer::new(&GenericDialect, input)
        .tokenize()
        .map_err(|_| invalid())?;
    if tokens.len() > 512
        || tokens.iter().any(|token| {
            matches!(
                token,
                Token::SemiColon
                    | Token::Whitespace(
                        Whitespace::SingleLineComment { .. } | Whitespace::MultiLineComment(_)
                    )
            )
        })
    {
        return Err(invalid());
    }
    Ok(Parser::new(&GenericDialect)
        .with_recursion_limit(24)
        .with_tokens(tokens))
}

fn column(expr: &Expr) -> Result<String, AppError> {
    match expr {
        Expr::Identifier(id) if !id.value.is_empty() => Ok(id.value.clone()),
        _ => Err(invalid()),
    }
}

fn parameter(expr: &Expr) -> Result<Part, AppError> {
    let value = match expr {
        Expr::Value(v) => match &v.value {
            Value::SingleQuotedString(s) | Value::Number(s, false) => s.clone(),
            Value::Boolean(b) => b.to_string(),
            _ => return Err(invalid()),
        },
        Expr::UnaryOp {
            op: UnaryOperator::Minus,
            expr,
        } => match expr.as_ref() {
            Expr::Value(v) => match &v.value {
                Value::Number(n, false) => format!("-{n}"),
                _ => return Err(invalid()),
            },
            _ => return Err(invalid()),
        },
        _ => return Err(invalid()),
    };
    Ok(Part::Parameter(value))
}

fn emit(expr: &Expr, out: &mut Vec<Part>, depth: u8) -> Result<(), AppError> {
    use Part::{Column, Sql};
    if depth > 24 {
        return Err(invalid());
    }
    match expr {
        Expr::Nested(child) => emit(child, out, depth + 1)?,
        Expr::BinaryOp {
            left,
            op: op @ (Op::And | Op::Or),
            right,
        } => {
            out.push(Sql("("));
            emit(left, out, depth + 1)?;
            out.push(Sql(if *op == Op::And { " AND " } else { " OR " }));
            emit(right, out, depth + 1)?;
            out.push(Sql(")"));
        }
        Expr::BinaryOp { left, op, right } => {
            let op = match op {
                Op::Eq => " = ",
                Op::NotEq => " <> ",
                Op::Lt => " < ",
                Op::LtEq => " <= ",
                Op::Gt => " > ",
                Op::GtEq => " >= ",
                _ => return Err(invalid()),
            };
            out.extend([Column(column(left)?), Sql(op), parameter(right)?]);
        }
        Expr::IsNull(col) | Expr::IsNotNull(col) => {
            out.extend([
                Column(column(col)?),
                Sql(if matches!(expr, Expr::IsNull(_)) {
                    " IS NULL"
                } else {
                    " IS NOT NULL"
                }),
            ]);
        }
        Expr::Like {
            negated,
            expr,
            pattern,
            any: false,
            escape_char: None,
        } => {
            out.extend([
                Column(column(expr)?),
                Sql(if *negated { " NOT LIKE " } else { " LIKE " }),
                parameter(pattern)?,
            ]);
        }
        Expr::Between {
            expr,
            low,
            high,
            negated,
        } => {
            out.extend([
                Column(column(expr)?),
                Sql(if *negated {
                    " NOT BETWEEN "
                } else {
                    " BETWEEN "
                }),
                parameter(low)?,
                Sql(" AND "),
                parameter(high)?,
            ]);
        }
        Expr::In {
            expr,
            target: InTarget::List(list),
            negated,
            global: false,
        } if !list.is_empty() => {
            out.extend([
                Column(column(expr)?),
                Sql(if *negated { " NOT IN (" } else { " IN (" }),
            ]);
            for (i, v) in list.iter().enumerate() {
                if i > 0 {
                    out.push(Sql(", "));
                }
                out.push(parameter(v)?);
            }
            out.push(Sql(")"));
        }
        _ => return Err(invalid()),
    }
    Ok(())
}

pub(crate) fn filter(input: &str) -> Result<Vec<Part>, AppError> {
    if input.trim().is_empty() {
        return Ok(vec![]);
    }
    let mut parser = parser(input)?;
    let _ = parser.parse_keyword(Keyword::WHERE);
    let expr = parser.parse_expr().map_err(|_| invalid())?;
    if parser.peek_token().token != Token::EOF {
        return Err(invalid());
    }
    let mut parts = vec![];
    emit(&expr, &mut parts, 0)?;
    Ok(parts)
}

pub(crate) fn ordering(
    input: &str,
    sort_column: &str,
    direction: &str,
) -> Result<Vec<(String, bool)>, AppError> {
    if input.trim().is_empty() {
        if sort_column.is_empty() {
            return Ok(vec![]);
        }
        let desc = match direction.to_ascii_lowercase().as_str() {
            "" | "asc" => false,
            "desc" => true,
            _ => return Err(invalid()),
        };
        return Ok(vec![(sort_column.to_owned(), desc)]);
    }
    let mut parser = parser(input)?;
    let _ = parser.parse_keywords(&[Keyword::ORDER, Keyword::BY]);
    let mut keys = Vec::new();
    loop {
        let term = parser.parse_order_by_expr().map_err(|_| invalid())?;
        if term.with_fill.is_some() || term.options.nulls_first.is_some() || keys.len() >= 32 {
            return Err(invalid());
        }
        let desc = match term.options.sort {
            None | Some(OrderBySort::Asc) => false,
            Some(OrderBySort::Desc) => true,
            _ => return Err(invalid()),
        };
        keys.push((column(&term.expr)?, desc));
        if !parser.consume_token(&Token::Comma) {
            break;
        }
    }
    if parser.peek_token().token != Token::EOF {
        return Err(invalid());
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_parameters_and_preserves_grouping() {
        let parts =
            filter("WHERE (a BETWEEN -2 AND 3 OR b IS NULL) AND c IN ('O''Reilly', 'x;--')")
                .unwrap();
        assert_eq!(
            parts
                .iter()
                .filter_map(|p| if let Part::Parameter(s) = p {
                    Some(s.as_str())
                } else {
                    None
                })
                .collect::<Vec<_>>(),
            ["-2", "3", "O'Reilly", "x;--"]
        );
        assert!(filter("flag = TRUE AND name NOT LIKE 'x%'").is_ok());
    }
    #[test]
    fn rejects_non_grid_sql() {
        for s in [
            "a = 2; DELETE FROM t",
            "a = 1 --x",
            "a = 1 /*x*/",
            "a IN (SELECT b FROM t)",
            "x = f()",
            "x = ?",
            "a = 1 OR 1 = 1",
            "a = 1 LIMIT 9",
            "a=1 ORDER BY b",
        ] {
            assert!(filter(s).is_err(), "{s}");
        }
        for s in [
            "a desc;",
            "lower(a)",
            "a ASC LIMIT 1",
            "1",
            "a nulls first",
            "x,",
        ] {
            assert!(ordering(s, "", "").is_err(), "{s}");
        }
    }
    #[test]
    fn explicit_order_takes_precedence() {
        assert_eq!(
            ordering("ORDER BY \"a,b\" DESC, name asc", "id", "asc").unwrap(),
            [("a,b".into(), true), ("name".into(), false)]
        );
        assert_eq!(ordering("", "a,b", "DESC").unwrap(), [("a,b".into(), true)]);
    }
}
