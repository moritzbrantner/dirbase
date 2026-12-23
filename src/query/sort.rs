use std::cmp::Ordering;

use axum::http::StatusCode;
use serde_json::{Number, Value};

use crate::error::AppError;

use super::{
    evaluator::{get_value_at_path, value_to_filter_string},
    types::SortColumn,
};

#[allow(dead_code)]
pub fn sort_collection_data(data: Value, sort_columns: &[SortColumn]) -> Result<Value, AppError> {
    let items = data
        .as_array()
        .ok_or_else(|| AppError::new(StatusCode::BAD_REQUEST, "Resource is not a JSON array"))?;
    let mut sorted = items.iter().collect::<Vec<_>>();
    sort_collection_refs(sorted.as_mut_slice(), sort_columns);
    Ok(Value::Array(sorted.into_iter().cloned().collect()))
}

pub fn sort_collection_refs(items: &mut [&Value], sort_columns: &[SortColumn]) {
    items.sort_by(|a, b| compare_items_by_columns(a, b, sort_columns));
}

fn compare_items_by_columns(left: &Value, right: &Value, sort_columns: &[SortColumn]) -> Ordering {
    for column in sort_columns {
        let mut cmp = compare_optional_values(
            get_value_at_path(left, &column.field_path),
            get_value_at_path(right, &column.field_path),
        );
        if column.descending {
            cmp = cmp.reverse();
        }
        if cmp != Ordering::Equal {
            return cmp;
        }
    }
    Ordering::Equal
}
fn compare_optional_values(left: Option<&Value>, right: Option<&Value>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => compare_json_values(left, right),
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => Ordering::Equal,
    }
}
/// Orders values of one type by value and different types as null, booleans, numbers, strings,
/// then arrays and objects. `sort_by` may panic if this is not a total order.
fn compare_json_values(left: &Value, right: &Value) -> Ordering {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => compare_numbers(left, right),
        (Value::Bool(left), Value::Bool(right)) => left.cmp(right),
        (Value::String(left), Value::String(right)) => left.cmp(right),
        (Value::Null, Value::Null) => Ordering::Equal,
        _ => type_rank(left)
            .cmp(&type_rank(right))
            .then_with(|| value_to_filter_string(left).cmp(&value_to_filter_string(right))),
    }
}

/// JSON numbers are finite, so the `f64` comparison is total. Integers that share one `f64` are
/// then ordered exactly, after the float of the same value.
fn compare_numbers(left: &Number, right: &Number) -> Ordering {
    const EXACT_INTEGERS: f64 = (1_u64 << f64::MANTISSA_DIGITS) as f64;
    let [left_float, right_float] = [left, right].map(|number| number.as_f64().unwrap_or_default());
    let ordering = left_float.partial_cmp(&right_float).unwrap_or(Ordering::Equal);
    if ordering.is_ne() || left_float.abs() < EXACT_INTEGERS {
        return ordering;
    }
    left.as_i128().cmp(&right.as_i128())
}

fn type_rank(value: &Value) -> u8 {
    match value {
        Value::Null => 0,
        Value::Bool(_) => 1,
        Value::Number(_) => 2,
        Value::String(_) => 3,
        Value::Array(_) | Value::Object(_) => 4,
    }
}
