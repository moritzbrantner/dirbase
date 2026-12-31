use std::collections::HashMap;

use axum::{Json, http::StatusCode};
use serde_json::{Map, Value};
use sqlparser::{ast::Statement, dialect::GenericDialect, parser::Parser as SqlParser};

use crate::{
    app::AppState,
    error::AppError,
    query::filters::{
        FilterCondition, SortColumn, filter_collection_refs, get_value_at_path,
        sort_collection_refs,
    },
    storage::load_resource,
};

use super::{
    parser::parse_sql_query,
    types::{ParsedSqlJoin, ParsedSqlProjection, ParsedSqlQuery},
};

pub(crate) async fn run_sql_query(state: AppState, query: String) -> Result<Json<Value>, AppError> {
    let mut parsed = parse_sql_query(&query, &state).await?;
    let lock_resources = sql_lock_resources(&parsed);
    let _guards = state.read_locks_for_resources(&lock_resources).await;
    let base = load_resource(&state, &parsed.resource).await?;
    let joined;
    let rows = if parsed.joins.is_empty() {
        // Without joins the stored rows are read in place, so qualified columns lose their prefix.
        unqualify_columns(&mut parsed);
        object_rows(&base)?
    } else {
        // A joined row holds one object per table alias, so every column gets its alias.
        qualify_columns(&mut parsed);
        joined = materialize_joined_rows(&state, &parsed, &base).await?;
        joined.as_slice()
    };
    let scanned_rows = rows.len();
    if scanned_rows > state.config.max_sql_scan_rows {
        return Err(AppError::payload_too_large(format!(
            "Query exceeds scan guard: {scanned_rows} rows scanned (max {})",
            state.config.max_sql_scan_rows
        ))
        .with_code(crate::error::ERROR_CODE_UNSUPPORTED_FEATURE));
    }

    let mut selected = filter_collection_refs(rows, &parsed.filters, None);
    if !parsed.sort_columns.is_empty() {
        sort_collection_refs(&mut selected, &parsed.sort_columns);
    }
    if let Some(pagination) = parsed.pagination {
        let offset = parse_exact_sql_offset(&query)?;
        selected = selected.into_iter().skip(offset).take(pagination.per_page).collect();
    }

    let row_count = selected.len();
    if row_count > state.config.max_sql_selected_rows {
        return Err(AppError::bad_request(
            format!(
                "Query returned {row_count} rows; maximum allowed is {}. Use LIMIT to reduce the result set",
                state.config.max_sql_selected_rows
            ),
        )
        .with_code(crate::error::ERROR_CODE_UNSUPPORTED_FEATURE));
    }
    let rows = selected.into_iter().map(|row| output_row(row, &parsed)).collect::<Vec<_>>();

    Ok(Json(
        serde_json::json!({ "dialect": "generic", "query": query, "row_count": row_count, "rows": rows }),
    ))
}

fn object_rows(resource: &Value) -> Result<&[Value], AppError> {
    let rows = resource
        .as_array()
        .ok_or_else(|| AppError::new(StatusCode::BAD_REQUEST, "Resource is not a JSON array"))?;
    if rows.iter().any(|row| !row.is_object()) {
        return Err(AppError::new(StatusCode::BAD_REQUEST, "Resource row is not a JSON object"));
    }
    Ok(rows)
}

/// `g.name` and `guests.name` become `name`, the key in a stored row.
fn unqualify_columns(parsed: &mut ParsedSqlQuery) {
    let (resource, alias) = (parsed.resource.clone(), parsed.resource_alias.clone());
    rewrite_columns(parsed, |path| {
        path.split_once('.')
            .filter(|(prefix, _)| *prefix == resource || *prefix == alias)
            .map(|(_, column)| column.to_string())
    });
}

/// `name` and `guests.name` become `g.name`, the path in a joined row. A column without a table
/// belongs to the FROM table; a table name stands for its alias.
fn qualify_columns(parsed: &mut ParsedSqlQuery) {
    let tables = std::iter::once((parsed.resource_alias.clone(), parsed.resource.clone()))
        .chain(parsed.joins.iter().map(|join| (join.alias.clone(), join.resource.clone())))
        .collect::<Vec<_>>();
    let base_alias = parsed.resource_alias.clone();
    rewrite_columns(parsed, |path| {
        let Some((prefix, column)) = path.split_once('.') else {
            return Some(format!("{base_alias}.{path}"));
        };
        if tables.iter().any(|(alias, _)| alias == prefix) {
            return None;
        }
        let (alias, _) = tables.iter().find(|(_, resource)| resource == prefix)?;
        Some(format!("{alias}.{column}"))
    });
}

/// Replaces each column reference of the query for which `rewrite` returns a new path.
fn rewrite_columns(parsed: &mut ParsedSqlQuery, rewrite: impl Fn(&str) -> Option<String>) {
    parsed.filters = std::mem::take(&mut parsed.filters)
        .into_iter()
        .map(|filter| match rewrite(&filter.field_path) {
            Some(column) => filter.with_field_path(column),
            None => filter,
        })
        .collect();
    for sort in &mut parsed.sort_columns {
        if let Some(column) = rewrite(&sort.field_path) {
            sort.field_path = column;
        }
    }
    for projection in parsed.selected_columns.iter_mut().flatten() {
        if let Some(column) = rewrite(&projection.source) {
            projection.source = column;
        }
    }
}

fn output_row(row: &Value, parsed: &ParsedSqlQuery) -> Value {
    match &parsed.selected_columns {
        Some(columns) => Value::Object(
            columns
                .iter()
                .map(|column| {
                    let value = get_value_at_path(row, &column.source).cloned();
                    (column.output.clone(), value.unwrap_or(Value::Null))
                })
                .collect(),
        ),
        // `SELECT *`: the stored row, or with joins one object per table alias.
        None => row.clone(),
    }
}

fn parse_exact_sql_offset(query: &str) -> Result<usize, AppError> {
    // `parse_sql_query` has already validated the statement and its LIMIT/OFFSET
    // literals. Re-reading the AST here preserves the exact SQL row offset
    // instead of rounding it down into page-number pagination.
    let statements = SqlParser::parse_sql(&GenericDialect {}, query).map_err(|err| {
        AppError::new(StatusCode::BAD_REQUEST, format!("Invalid SQL query: {err}"))
            .with_code(crate::error::ERROR_CODE_INVALID_SQL)
    })?;
    let Some(Statement::Query(query)) = statements.into_iter().next() else {
        return Ok(0);
    };
    let Some(offset) = super::parser::sql_query_limit_offset(&query).1 else {
        return Ok(0);
    };
    offset.to_string().parse::<usize>().map_err(|_| {
        AppError::new(StatusCode::BAD_REQUEST, "OFFSET must be a non-negative integer")
            .with_code(crate::error::ERROR_CODE_INVALID_SQL)
    })
}

fn sql_lock_resources(parsed: &ParsedSqlQuery) -> Vec<String> {
    let mut resources = vec![parsed.resource.clone()];
    for join in &parsed.joins {
        if !resources.contains(&join.resource) {
            resources.push(join.resource.clone());
        }
    }
    resources
}

async fn materialize_joined_rows(
    state: &AppState,
    parsed: &ParsedSqlQuery,
    base: &Value,
) -> Result<Vec<Value>, AppError> {
    let mut joined_rows = object_rows(base)?
        .iter()
        .filter_map(Value::as_object)
        .map(|row| extend_joined_row(&Value::Null, &parsed.resource_alias, row.clone()))
        .collect::<Vec<_>>();

    let mut join_data = HashMap::<String, Vec<Map<String, Value>>>::new();
    for join in &parsed.joins {
        if join_data.contains_key(&join.alias) {
            continue;
        }
        let resource = load_resource(state, &join.resource).await?;
        let data = resource.as_ref().clone();
        let rows = data
            .as_array()
            .ok_or_else(|| AppError::new(StatusCode::BAD_REQUEST, "Resource is not a JSON array"))?
            .iter()
            .map(|row| {
                row.as_object().cloned().ok_or_else(|| {
                    AppError::new(StatusCode::BAD_REQUEST, "Resource row is not a JSON object")
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        join_data.insert(join.alias.clone(), rows);
    }

    for join in &parsed.joins {
        let Some(target_rows) = join_data.get(&join.alias) else {
            continue;
        };
        let lookup: HashMap<String, Vec<Map<String, Value>>> =
            target_rows.iter().fold(HashMap::new(), |mut acc, row| {
                // NULL equals nothing in a join, not even another NULL.
                if let Some(value) = row.get(&join.right_column).filter(|value| !value.is_null()) {
                    acc.entry(value_to_lookup_key(value)).or_default().push(row.clone());
                }
                acc
            });
        let mut next_rows = Vec::new();
        for row in &joined_rows {
            let Some(actual) =
                get_value_at_path(row, &format!("{}.{}", join.left_alias, join.left_column))
            else {
                continue;
            };
            if let Some(matches) = lookup.get(&value_to_lookup_key(actual)) {
                for matched in matches {
                    next_rows.push(extend_joined_row(row, &join.alias, matched.clone()));
                }
            }
        }
        joined_rows = next_rows;
    }

    Ok(joined_rows)
}

fn extend_joined_row(row: &Value, alias: &str, object: Map<String, Value>) -> Value {
    let mut root = row.as_object().cloned().unwrap_or_default();
    root.insert(alias.to_string(), Value::Object(object));
    Value::Object(root)
}

fn value_to_lookup_key(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(boolean) => boolean.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        _ => serde_json::to_string(value).unwrap_or_else(|_| "null".to_string()),
    }
}

pub(crate) fn validate_sql_query_fields(
    state: &AppState,
    resource: &str,
    resource_alias: &str,
    joins: &[ParsedSqlJoin],
    selected_columns: Option<&[ParsedSqlProjection]>,
    filters: &[FilterCondition],
    sort_columns: &[SortColumn],
) -> Result<(), AppError> {
    if let Some(selected_columns) = selected_columns {
        for column in selected_columns {
            validate_sql_field(
                state,
                resource,
                resource_alias,
                joins,
                &column.source,
                "SELECT projection",
            )?;
        }
    }

    for filter in filters {
        validate_sql_field(
            state,
            resource,
            resource_alias,
            joins,
            &filter.field_path,
            "WHERE clause",
        )?;
    }

    for sort in sort_columns {
        validate_sql_field(
            state,
            resource,
            resource_alias,
            joins,
            &sort.field_path,
            "ORDER BY clause",
        )?;
    }

    Ok(())
}

fn validate_sql_field(
    state: &AppState,
    resource: &str,
    resource_alias: &str,
    joins: &[ParsedSqlJoin],
    field: &str,
    context: &str,
) -> Result<(), AppError> {
    let (target_resource, column_name) =
        resolve_sql_field_target(resource, resource_alias, joins, field)?;
    let Some(table) = state.schema_table(&target_resource) else {
        return Ok(());
    };
    if !table.columns.is_empty() && !table.columns.contains_key(&column_name) {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            format!("Unknown column '{field}' in {context}"),
        ));
    }
    Ok(())
}

fn resolve_sql_field_target(
    resource: &str,
    resource_alias: &str,
    joins: &[ParsedSqlJoin],
    field: &str,
) -> Result<(String, String), AppError> {
    if let Some((prefix, column)) = field.split_once('.') {
        let mut aliases = HashMap::from([(resource_alias.to_string(), resource.to_string())]);
        aliases.insert(resource.to_string(), resource.to_string());
        for join in joins {
            aliases.insert(join.alias.clone(), join.resource.clone());
            aliases.insert(join.resource.clone(), join.resource.clone());
        }
        let Some(target_resource) = aliases.get(prefix) else {
            return Err(AppError::new(
                StatusCode::BAD_REQUEST,
                format!("Unknown table alias '{prefix}' in column reference '{field}'"),
            ));
        };
        return Ok((target_resource.clone(), column.to_string()));
    }
    Ok((resource.to_string(), field.to_string()))
}
