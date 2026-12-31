#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterOperator {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
    In,
    Contains,
    StartsWith,
    EndsWith,
    IsNull,
    IsNotNull,
}

#[derive(Debug, Clone)]
pub struct FilterCondition {
    pub field_path: String,
    pub(super) field_segments: Vec<String>,
    pub operator: FilterOperator,
    pub value: String,
    pub(super) value_lower: String,
    pub(super) prepared_value: ComparableValue,
    /// The values of an `IN` filter, as written and prepared.
    pub(super) in_values: Vec<(String, ComparableValue)>,
}

impl FilterCondition {
    pub fn new(field_path: String, operator: FilterOperator, value: String) -> Self {
        Self {
            field_segments: field_path.split('.').map(str::to_string).collect(),
            field_path,
            operator,
            value_lower: value.to_lowercase(),
            prepared_value: prepare_expected_value(&value),
            in_values: split_in_values(&value).map(prepare_in_value).collect(),
            value,
        }
    }

    /// An `IN` filter whose values are already separate and may contain commas.
    pub fn new_in(field_path: String, values: Vec<String>) -> Self {
        let mut condition = Self::new(field_path, FilterOperator::In, String::new());
        condition.in_values = values.into_iter().map(prepare_in_value).collect();
        condition
    }
}

#[derive(Debug, Clone)]
pub struct SortColumn {
    pub field_path: String,
    pub descending: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Pagination {
    pub page: usize,
    pub per_page: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct PaginationWindow {
    pub first: usize,
    pub prev: Option<usize>,
    pub next: Option<usize>,
    pub last: usize,
    pub page: usize,
    pub pages: usize,
    pub items: usize,
    pub start: usize,
    pub end: usize,
}

impl FilterCondition {
    /// The same condition on another field.
    pub fn with_field_path(mut self, field_path: String) -> Self {
        self.field_segments = field_path.split('.').map(str::to_string).collect();
        self.field_path = field_path;
        self
    }
}

/// A filter as written in the query string, before it is known which fields the resource has.
#[derive(Debug, Clone)]
pub struct FilterParam {
    condition: FilterCondition,
    /// For `field_op=value`: the same parameter read as equality on a field named `field_op`.
    whole_key: Option<FilterCondition>,
}

impl FilterParam {
    /// `field=value` or `field:op=value`, which have one meaning.
    pub(super) fn exact(condition: FilterCondition) -> Self {
        Self { condition, whole_key: None }
    }

    /// `field_op=value`, which is `op` on `field` or equality on a field named `field_op`.
    pub(super) fn suffixed(condition: FilterCondition, whole_key: FilterCondition) -> Self {
        Self { condition, whole_key: Some(whole_key) }
    }

    /// The condition to apply. `has_field` says whether the resource has a field under a path:
    /// a field with the full name of a `field_op` key wins over the operator suffix.
    pub fn resolve(self, has_field: impl Fn(&str) -> bool) -> FilterCondition {
        match self.whole_key {
            Some(whole_key) if has_field(&whole_key.field_path) => whole_key,
            _ => self.condition,
        }
    }
}

#[derive(Debug, Default)]
pub struct ParsedCollectionQuery {
    pub filters: Vec<FilterParam>,
    pub sort_columns: Vec<SortColumn>,
    pub pagination: Option<Pagination>,
    pub embeds: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum ComparableValue {
    Null,
    Integer(i128),
    Number(f64),
    Bool(bool),
    String(String),
}

/// Reads a number, exactly if it is an integer. Text such as "Nan" or "Infinity" is not a number.
pub(super) fn parse_number(text: &str) -> Option<ComparableValue> {
    if let Ok(integer) = text.parse::<i128>() {
        return Some(ComparableValue::Integer(integer));
    }
    text.parse::<f64>().ok().filter(|number| number.is_finite()).map(ComparableValue::Number)
}

fn prepare_expected_value(expected: &str) -> ComparableValue {
    if expected.eq_ignore_ascii_case("null") {
        return ComparableValue::Null;
    }
    if let Some(number) = parse_number(expected) {
        return number;
    }
    if let Ok(boolean) = expected.parse::<bool>() {
        return ComparableValue::Bool(boolean);
    }
    ComparableValue::String(expected.to_string())
}

fn split_in_values(value: &str) -> impl Iterator<Item = String> + '_ {
    value.split(',').map(str::trim).filter(|v| !v.is_empty()).map(str::to_string)
}

fn prepare_in_value(value: String) -> (String, ComparableValue) {
    let prepared = prepare_expected_value(&value);
    (value, prepared)
}
