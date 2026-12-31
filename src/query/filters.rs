#[allow(unused_imports)]
pub use super::evaluator::{
    filter_collection_data, filter_collection_refs, get_value_at_path, resource_has_field,
    value_to_filter_string,
};
#[allow(unused_imports)]
pub use super::pagination::{
    paginate_collection_data, paginate_collection_refs, pagination_window,
};
pub use super::parser::parse_collection_query_params;
#[allow(unused_imports)]
pub use super::sort::{sort_collection_data, sort_collection_refs};
#[allow(unused_imports)]
pub use super::types::{
    FilterCondition, FilterOperator, FilterParam, Pagination, PaginationWindow,
    ParsedCollectionQuery, SortColumn,
};

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{Value, json};

    use crate::schema::{ColumnSchema, ColumnType, TableKind, TableSchema};

    use super::*;

    /// The filters of a query on a resource that has none of the `field_op` keys as fields.
    fn suffix_filters(parsed: ParsedCollectionQuery) -> Vec<FilterCondition> {
        parsed.filters.into_iter().map(|filter| filter.resolve(|_| false)).collect()
    }

    fn parse_one(key: &str, value: &str) -> FilterParam {
        parse_collection_query_params(vec![(key.to_string(), value.to_string())])
            .expect("parse")
            .filters
            .remove(0)
    }

    #[test]
    fn field_named_like_an_operator_suffix_wins_over_the_operator() {
        // The resource has no `checked_in`: `in` on `checked`.
        let operator = parse_one("checked_in", "true").resolve(|_| false);
        assert_eq!(operator.field_path, "checked");
        assert_eq!(operator.operator, FilterOperator::In);

        // The resource has `checked_in`: equality on it, whether or not `checked` exists too.
        for fields in [vec!["checked_in"], vec!["checked", "checked_in"]] {
            let field = parse_one("checked_in", "true")
                .resolve(|path| fields.iter().any(|field| *field == path));
            assert_eq!(field.field_path, "checked_in", "fields: {fields:?}");
            assert_eq!(field.operator, FilterOperator::Eq, "fields: {fields:?}");
            assert_eq!(field.value, "true", "fields: {fields:?}");
        }

        // Only the full key is looked up, and only for the `field_op` form.
        let asked = std::cell::RefCell::new(Vec::new());
        let has_field = |path: &str| {
            asked.borrow_mut().push(path.to_string());
            true
        };
        let explicit = parse_one("checked:in", "true").resolve(has_field);
        assert_eq!(
            (explicit.field_path.as_str(), explicit.operator),
            ("checked", FilterOperator::In)
        );
        let plain = parse_one("checked_out", "true").resolve(has_field);
        assert_eq!(
            (plain.field_path.as_str(), plain.operator),
            ("checked_out", FilterOperator::Eq)
        );
        assert!(asked.borrow().is_empty(), "{asked:?}");
        let suffixed = parse_one("profile.opt_in", "true").resolve(has_field);
        assert_eq!(
            (suffixed.field_path.as_str(), suffixed.operator),
            ("profile.opt_in", FilterOperator::Eq)
        );
        assert_eq!(*asked.borrow(), ["profile.opt_in"]);
    }

    #[test]
    fn resource_has_field_reads_schema_columns_then_stored_rows() {
        let rows = json!([
            {"id": 1, "checked_in": true, "profile": {"opt_in": true}},
            {"id": 2, "logged_in": false}
        ]);
        let rows = rows.as_array().expect("array");
        let table = TableSchema {
            kind: TableKind::Unknown,
            primary_key: Some("id".to_string()),
            columns: BTreeMap::from([
                ("id".to_string(), ColumnSchema::new(ColumnType::Integer, false)),
                ("opt_in".to_string(), ColumnSchema::new(ColumnType::Boolean, true)),
            ]),
            foreign_keys: BTreeMap::new(),
            many_to_many: BTreeMap::new(),
        };
        let no_columns = TableSchema { columns: BTreeMap::new(), ..table.clone() };

        // Known columns decide, also for a declared column that no row has yet.
        assert!(resource_has_field(rows, Some(&table), "opt_in"));
        assert!(!resource_has_field(rows, Some(&table), "checked_in"));
        // The schema does not list nested fields: the rows do.
        assert!(resource_has_field(rows, Some(&table), "profile.opt_in"));
        assert!(!resource_has_field(rows, Some(&table), "profile.logged_in"));
        // Without known columns the rows decide; a field in any row counts.
        for table in [None, Some(&no_columns)] {
            assert!(resource_has_field(rows, table, "checked_in"));
            assert!(resource_has_field(rows, table, "logged_in"));
            assert!(!resource_has_field(rows, table, "checked"));
        }
    }

    #[test]
    fn parses_where_like_json_server_cases() {
        let parsed = parse_collection_query_params(vec![
            ("views:gt".to_string(), "100".to_string()),
            ("title:eq".to_string(), "a".to_string()),
            ("views_lt".to_string(), "300".to_string()),
            ("first_name_eq".to_string(), "Alice".to_string()),
            ("author.first_name_ne".to_string(), "Bob".to_string()),
            ("title".to_string(), "hello".to_string()),
            ("id:in".to_string(), "1,3".to_string()),
            ("title:contains".to_string(), "ell".to_string()),
            ("title:startsWith".to_string(), "he".to_string()),
            ("title:endsWith".to_string(), "lo".to_string()),
        ])
        .expect("parse");
        let filters = suffix_filters(parsed);

        let by_field = |name: &str| filters.iter().find(|f| f.field_path == name).unwrap();
        let view_operators = filters
            .iter()
            .filter(|f| f.field_path == "views")
            .map(|f| f.operator)
            .collect::<Vec<_>>();
        assert!(view_operators.contains(&FilterOperator::Gt));
        assert!(view_operators.contains(&FilterOperator::Lt));
        assert_eq!(by_field("title").operator, FilterOperator::Eq);
        assert_eq!(by_field("first_name").operator, FilterOperator::Eq);
        assert_eq!(by_field("author.first_name").operator, FilterOperator::Ne);
        assert_eq!(by_field("id").operator, FilterOperator::In);
    }

    #[test]
    fn ignores_unknown_underscore_suffix_as_plain_field() {
        let parsed = parse_collection_query_params(vec![
            ("views_foo".to_string(), "100".to_string()),
            ("title_eq".to_string(), "a".to_string()),
        ])
        .expect("parse");
        let filters = suffix_filters(parsed);

        assert_eq!(filters[0].field_path, "views_foo");
        assert_eq!(filters[0].operator, FilterOperator::Eq);
        assert_eq!(filters[1].field_path, "title");
        assert_eq!(filters[1].operator, FilterOperator::Eq);
    }

    #[test]
    fn matches_where_like_operators() {
        let obj = json!({"a": 10, "b": 20, "c": "x", "nested": {"a": 10, "b": 20}});

        let cases = [
            (vec![("a:eq", "10")], true),
            (vec![("a:eq", "11")], false),
            (vec![("c:ne", "y")], true),
            (vec![("c:ne", "x")], false),
            (vec![("a:lt", "11")], true),
            (vec![("a:lt", "10")], false),
            (vec![("a:lte", "10")], true),
            (vec![("a:lte", "9")], false),
            (vec![("b:gt", "19")], true),
            (vec![("b:gt", "20")], false),
            (vec![("b:gte", "20")], true),
            (vec![("b:gte", "21")], false),
            (vec![("nested.a:eq", "10")], true),
            (vec![("nested.b:lt", "20")], false),
            (vec![("a:in", "10,11")], true),
            (vec![("a:in", "1,2")], false),
            (vec![("c:contains", "X")], true),
            (vec![("c:startsWith", "X")], true),
            (vec![("c:endsWith", "X")], true),
        ];

        for (filters, expected) in cases {
            let parsed = parse_collection_query_params(
                filters.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>(),
            )
            .expect("parse");
            let matches =
                filter_collection_data(json!([obj.clone()]), &suffix_filters(parsed), None)
                    .expect("filter")
                    .as_array()
                    .expect("array")
                    .len()
                    == 1;
            assert_eq!(matches, expected, "filters: {filters:?}");
        }
    }

    #[test]
    fn operator_matrix_covers_nested_missing_null_and_string_cases() {
        let data = json!([
            {
                "id": 1,
                "name": "Ada Lovelace",
                "views": 10,
                "active": true,
                "deleted_at": null,
                "profile": {"city": "London"}
            },
            {
                "id": 2,
                "name": "Grace Hopper",
                "views": 20,
                "active": false,
                "profile": {"city": "Arlington"}
            },
            {
                "id": 3,
                "name": "Linus Torvalds",
                "views": "30",
                "active": "true",
                "deleted_at": "2026-01-01",
                "profile": {}
            }
        ]);

        let cases = [
            (vec![("id:eq", "1")], vec![1]),
            (vec![("id:ne", "1")], vec![2, 3]),
            (vec![("views:lt", "20")], vec![1]),
            (vec![("views:lte", "20")], vec![1, 2]),
            (vec![("views:gt", "20")], vec![3]),
            (vec![("views:gte", "20")], vec![2, 3]),
            (vec![("id:in", "1, 3")], vec![1, 3]),
            (vec![("name:contains", "HOP")], vec![2]),
            (vec![("name:startsWith", "ada")], vec![1]),
            (vec![("name:endsWith", "VALDS")], vec![3]),
            (vec![("deleted_at:isNull", "true")], vec![1, 2]),
            (vec![("deleted_at:isNotNull", "true")], vec![3]),
            (vec![("profile.city:eq", "London")], vec![1]),
            (vec![("profile.city:isNull", "true")], vec![3]),
            (vec![("active:eq", "true")], vec![1, 3]),
        ];

        for (filters, expected_ids) in cases {
            let parsed = parse_collection_query_params(
                filters.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            )
            .expect("parse filters");
            let filtered = filter_collection_data(data.clone(), &suffix_filters(parsed), None)
                .expect("filter data");
            let actual_ids = filtered
                .as_array()
                .expect("array")
                .iter()
                .map(|item| item["id"].as_i64().expect("id"))
                .collect::<Vec<_>>();
            assert_eq!(actual_ids, expected_ids, "filters: {filters:?}");
        }
    }

    #[test]
    fn schema_aware_filtering_coerces_expected_values_by_column_type() {
        let data = json!([
            {"id": "1", "age": "10", "active": "true", "code": "010", "amount": "12.50"},
            {"id": "2", "age": "20", "active": "false", "code": "20", "amount": "100.25"}
        ]);
        let table = TableSchema {
            kind: TableKind::Unknown,
            primary_key: Some("id".to_string()),
            columns: BTreeMap::from([
                ("age".to_string(), ColumnSchema::new(ColumnType::Integer, false)),
                ("active".to_string(), ColumnSchema::new(ColumnType::Boolean, false)),
                ("code".to_string(), ColumnSchema::new(ColumnType::String, false)),
                ("amount".to_string(), ColumnSchema::new(ColumnType::Decimal, false)),
            ]),
            foreign_keys: BTreeMap::new(),
            many_to_many: BTreeMap::new(),
        };

        let parsed = parse_collection_query_params(vec![
            ("age:gte".to_string(), "10".to_string()),
            ("age:lt".to_string(), "20".to_string()),
            ("active:eq".to_string(), "true".to_string()),
            ("code:eq".to_string(), "010".to_string()),
            ("amount:lt".to_string(), "20".to_string()),
        ])
        .expect("parse filters");

        let filtered = filter_collection_data(data, &suffix_filters(parsed), Some(&table))
            .expect("filter data");
        assert_eq!(
            filtered,
            json!([{"id": "1", "age": "10", "active": "true", "code": "010", "amount": "12.50"}])
        );
    }

    fn matching_ids(data: &Value, filters: &[(&str, &str)], table: Option<&TableSchema>) -> Value {
        let parsed = parse_collection_query_params(
            filters.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        )
        .expect("parse filters");
        filter_collection_refs(data.as_array().expect("array"), &suffix_filters(parsed), table)
            .into_iter()
            .map(|item| item["id"].clone())
            .collect()
    }

    #[test]
    fn in_filter_compares_each_value_for_typed_columns() {
        let data = json!([{"id": 1, "name": "Ada"}, {"id": 2, "name": "Bo"}, {"id": 3}]);
        let table = TableSchema {
            kind: TableKind::Unknown,
            primary_key: Some("id".to_string()),
            columns: BTreeMap::from([
                ("id".to_string(), ColumnSchema::new(ColumnType::Integer, false)),
                ("name".to_string(), ColumnSchema::new(ColumnType::String, true)),
            ]),
            foreign_keys: BTreeMap::new(),
            many_to_many: BTreeMap::new(),
        };
        assert_eq!(matching_ids(&data, &[("id:in", "1, 3")], Some(&table)), json!([1, 3]));
        assert_eq!(matching_ids(&data, &[("name:in", "Bo,Cy")], Some(&table)), json!([2]));
    }

    #[test]
    fn not_equal_matches_values_of_another_type() {
        let data = json!([
            {"id": 1, "zip": "SW1A 1AA"},
            {"id": 2, "zip": "12345"},
            {"id": 3, "zip": null}
        ]);
        assert_eq!(matching_ids(&data, &[("zip:ne", "12345")], None), json!([1]));
        assert_eq!(matching_ids(&data, &[("zip:ne", "null")], None), json!([1, 2]));
    }

    #[test]
    fn names_that_spell_float_specials_compare_as_text() {
        let data = json!([{"id": 1, "name": "Nan"}, {"id": 2, "name": "Inf"}, {"id": 3, "name": "Infinity"}]);
        assert_eq!(matching_ids(&data, &[("name", "Nan")], None), json!([1]));
        assert_eq!(matching_ids(&data, &[("name", "Inf")], None), json!([2]));
    }

    #[test]
    fn integers_beyond_f64_precision_compare_exactly() {
        let data = json!([{"id": 9007199254740993_i64}, {"id": 9007199254740992_i64}]);
        assert_eq!(
            matching_ids(&data, &[("id", "9007199254740993")], None),
            json!([9007199254740993_i64])
        );
        let sorted = sort_collection_data(
            data,
            &[SortColumn { field_path: "id".to_string(), descending: false }],
        )
        .expect("sort");
        assert_eq!(sorted[0]["id"], json!(9007199254740992_i64));
    }

    #[test]
    fn sorting_mixed_types_is_a_total_order() {
        // 9 < 10 as numbers, "10" < "5" < "9" as text: comparing mixed pairs as text is a cycle,
        // and `sort_by` panics on such an order.
        let rows = (0..200)
            .map(|n| match n % 4 {
                0 => json!({"v": (n * 37) % 100}),
                1 => json!({"v": ((n * 53) % 100).to_string()}),
                2 => json!({"v": null}),
                _ => json!({"v": n % 8 == 3}),
            })
            .collect::<Vec<_>>();
        let sorted = sort_collection_data(
            Value::Array(rows),
            &[SortColumn { field_path: "v".to_string(), descending: false }],
        )
        .expect("sort");
        let kinds = sorted
            .as_array()
            .expect("array")
            .iter()
            .map(|row| match &row["v"] {
                Value::Null => 0,
                Value::Bool(_) => 1,
                Value::Number(_) => 2,
                _ => 3,
            })
            .collect::<Vec<_>>();
        assert!(kinds.is_sorted(), "{kinds:?}");
    }

    #[test]
    fn paginates_like_json_server_boundaries() {
        let p1 =
            paginate_collection_data(json!([1, 2, 3, 4, 5]), Pagination { page: 1, per_page: 2 })
                .expect("paginate");
        assert_eq!(p1["first"], 1);
        assert_eq!(p1["prev"], Value::Null);
        assert_eq!(p1["next"], 2);
        assert_eq!(p1["last"], 3);
        assert_eq!(p1["pages"], 3);
        assert_eq!(p1["items"], 5);
        assert_eq!(p1["data"], json!([1, 2]));

        let p2 =
            paginate_collection_data(json!([1, 2, 3, 4, 5]), Pagination { page: 2, per_page: 2 })
                .expect("paginate");
        assert_eq!(p2["prev"], 1);
        assert_eq!(p2["next"], 3);
        assert_eq!(p2["data"], json!([3, 4]));

        let plast =
            paginate_collection_data(json!([1, 2, 3, 4, 5]), Pagination { page: 9, per_page: 2 })
                .expect("paginate");
        assert_eq!(plast["prev"], 2);
        assert_eq!(plast["next"], Value::Null);
        assert_eq!(plast["data"], json!([5]));

        let p0 = paginate_collection_data(json!([1, 2, 3]), Pagination { page: 0, per_page: 2 })
            .expect("paginate");
        assert_eq!(p0["page"], 1);
        assert_eq!(p0["data"], json!([1, 2]));
    }
}
