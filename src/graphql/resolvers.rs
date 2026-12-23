use std::{collections::BTreeSet, sync::Arc};

use async_graphql::{Error as GraphqlError, dynamic::FieldValue};
use axum::http::StatusCode;
use serde_json::{Map as JsonMap, Value as JsonValue};

use crate::{
    app::AppState, error::AppError, query::filters::value_to_filter_string,
    schema::ManyToManyRelation, storage::load_resource,
};

use super::{
    types::{ColumnIndex, GraphqlRelationCache},
    values::{app_error_to_graphql, typed_object_value},
};

pub(crate) async fn resolve_graphql_related_row(
    state: &AppState,
    cache: &GraphqlRelationCache,
    resource: &str,
    source_object: &JsonMap<String, JsonValue>,
    source_column: &str,
) -> Result<Option<JsonValue>, AppError> {
    let table = state.schema_table(resource).ok_or_else(|| {
        AppError::new(
            StatusCode::BAD_REQUEST,
            "Relation lookup requires schema metadata with foreign key definitions",
        )
    })?;
    let fk = table.foreign_keys.get(source_column).ok_or_else(|| {
        AppError::new(
            StatusCode::BAD_REQUEST,
            format!("Cannot resolve relation '{source_column}' for resource '{resource}'"),
        )
    })?;
    let Some(source_value) =
        source_object.get(source_column).filter(|value| !value.is_null() && !value.is_object())
    else {
        return Ok(None);
    };
    let target_resource = load_cached_graphql_resource(cache, state, &fk.target_table).await?;
    let target_items = target_resource.as_array().ok_or_else(|| {
        AppError::new(
            StatusCode::BAD_REQUEST,
            format!("Embedded resource '{}' is not a JSON array", fk.target_table),
        )
    })?;
    let index = column_index(cache, &fk.target_table, &fk.target_column, target_items).await;
    let position =
        index.get(&value_to_filter_string(source_value)).and_then(|positions| positions.last());
    Ok(position.map(|position| target_items[*position].clone()))
}

/// Row positions of `items` by the text form of `column`, built once per request.
async fn column_index(
    cache: &GraphqlRelationCache,
    resource: &str,
    column: &str,
    items: &[JsonValue],
) -> Arc<ColumnIndex> {
    let mut indexes = cache.indexes.lock().await;
    let index = indexes.entry((resource.to_string(), column.to_string())).or_insert_with(|| {
        let mut index = ColumnIndex::new();
        for (position, item) in items.iter().enumerate() {
            if let Some(value) = item.as_object().and_then(|object| object.get(column)) {
                index.entry(value_to_filter_string(value)).or_default().push(position);
            }
        }
        Arc::new(index)
    });
    index.clone()
}

fn is_reference(value: &JsonValue) -> bool {
    !value.is_null() && !value.is_object() && !value.is_array()
}

pub(crate) async fn load_cached_graphql_resource(
    cache: &GraphqlRelationCache,
    state: &AppState,
    resource: &str,
) -> Result<Arc<JsonValue>, AppError> {
    if let Some(value) = cache.resources.lock().await.get(resource).cloned() {
        return Ok(value);
    }

    let value = load_resource(state, resource).await?;
    cache.resources.lock().await.insert(resource.to_string(), value.clone());
    Ok(value)
}

pub(crate) async fn resolve_graphql_many_to_many_rows(
    state: &AppState,
    cache: &GraphqlRelationCache,
    parent: &JsonMap<String, JsonValue>,
    relation: &ManyToManyRelation,
    target_type_name: &str,
) -> Result<Vec<FieldValue<'static>>, GraphqlError> {
    let source_value = match parent.get(&relation.source_target_column) {
        Some(value) if value.is_null() || value.is_object() || value.is_array() => {
            return Ok(Vec::new());
        }
        Some(value) => value_to_filter_string(value),
        None => return Ok(Vec::new()),
    };

    let through_resource = load_cached_graphql_resource(cache, state, &relation.through_table)
        .await
        .map_err(app_error_to_graphql)?;
    let through_items = through_resource.as_array().ok_or_else(|| {
        GraphqlError::new(format!("Resource '{}' is not a JSON array", relation.through_table))
    })?;

    let through_index =
        column_index(cache, &relation.through_table, &relation.source_column, through_items).await;
    let target_ids = through_index
        .get(&source_value)
        .into_iter()
        .flatten()
        .filter_map(|position| through_items[*position].as_object())
        .filter(|row| row.get(&relation.source_column).is_some_and(is_reference))
        .filter_map(|row| row.get(&relation.through_target_column))
        .filter(|target| is_reference(target))
        .map(value_to_filter_string)
        .collect::<BTreeSet<_>>();

    if target_ids.is_empty() {
        return Ok(Vec::new());
    }

    let target_resource = load_cached_graphql_resource(cache, state, &relation.target_table)
        .await
        .map_err(app_error_to_graphql)?;
    let target_items = target_resource.as_array().ok_or_else(|| {
        GraphqlError::new(format!("Resource '{}' is not a JSON array", relation.target_table))
    })?;

    let target_index =
        column_index(cache, &relation.target_table, &relation.target_column, target_items).await;
    let mut positions = target_ids
        .iter()
        .filter_map(|id| target_index.get(id))
        .flatten()
        .copied()
        .collect::<Vec<_>>();
    positions.sort_unstable();
    Ok(positions
        .into_iter()
        .filter_map(|position| target_items[position].as_object())
        .filter(|row| row.get(&relation.target_column).is_some_and(is_reference))
        .map(|row| typed_object_value(target_type_name, row.clone()))
        .collect())
}
