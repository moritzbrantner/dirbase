#[path = "../test_support/mod.rs"]
mod support;

use support::{
    http_get, http_post_json, parse_http_body, spawn_folder_server, spawn_folder_server_with_args,
};

#[test]
fn sql_get_works_in_readonly_mode() {
    let temp = tempfile::tempdir().expect("create temp directory");
    let users_path = temp.path().join("users.json");

    let users = serde_json::json!([
        {"id": 1, "name": "Ada", "role": "admin", "age": 30},
        {"id": 2, "name": "Bob", "role": "member", "age": 20},
        {"id": 3, "name": "Cara", "role": "admin", "age": 25}
    ]);

    std::fs::write(users_path, serde_json::to_string_pretty(&users).expect("serialize users"))
        .expect("write users json");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), true);

    let response = http_get(
        &bind_addr,
        "/sql?q=SELECT%20id,name%20FROM%20users%20WHERE%20role%20=%20'admin'%20ORDER%20BY%20id%20DESC%20LIMIT%201",
    );

    assert!(response.contains("200 OK"), "{response}");
    let body = parse_http_body(&response);
    let payload: serde_json::Value = serde_json::from_str(body).expect("json payload");

    assert_eq!(payload["dialect"], "generic");
    assert_eq!(payload["row_count"], 1);
    assert_eq!(payload["rows"][0]["id"], 3);
    assert_eq!(payload["rows"][0]["name"], "Cara");
}

#[test]
fn sql_post_rejects_non_select_and_unsupported_constructs() {
    let temp = tempfile::tempdir().expect("create temp directory");
    let users_path = temp.path().join("users.json");
    let teams_path = temp.path().join("teams.json");

    let users = serde_json::json!([
        {"id": 1, "name": "Ada", "role": "admin"}
    ]);
    let teams = serde_json::json!([
        {"id": 1, "user_id": 1, "name": "Core"}
    ]);

    std::fs::write(users_path, serde_json::to_string_pretty(&users).expect("serialize users"))
        .expect("write users json");
    std::fs::write(teams_path, serde_json::to_string_pretty(&teams).expect("serialize teams"))
        .expect("write teams json");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    let delete_response =
        http_post_json(&bind_addr, "/sql", serde_json::json!({"query": "DELETE FROM users"}));
    assert!(delete_response.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{delete_response}");
    let delete_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&delete_response)).expect("delete error json");
    assert_eq!(delete_payload["code"], "unsupported_feature");

    let join_response = http_post_json(
        &bind_addr,
        "/sql",
        serde_json::json!({"query": "SELECT * FROM users u LEFT JOIN teams t ON u.id=t.user_id"}),
    );
    assert!(join_response.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{join_response}");
    let join_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&join_response)).expect("join error json");
    assert_eq!(join_payload["code"], "unsupported_feature");
}

#[test]
fn sql_supports_is_null_and_projection_and_coercion() {
    let temp = tempfile::tempdir().expect("create temp directory");
    let users_path = temp.path().join("users.json");
    let schema_path = temp.path().join("schema.dbml");

    let users = serde_json::json!([
        {"id": 1, "name": "Ada", "age": 30, "nickname": null},
        {"id": 2, "name": "Bob", "age": 20, "nickname": "B"}
    ]);

    std::fs::write(users_path, serde_json::to_string_pretty(&users).expect("serialize users"))
        .expect("write users json");

    std::fs::write(
        schema_path,
        r#"
        Table users {
          id int [pk]
          name varchar [not null]
          age int
          nickname varchar
        }
        "#,
    )
    .expect("write schema");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    let response = http_get(
        &bind_addr,
        "/sql?q=SELECT%20id,name%20FROM%20users%20WHERE%20age%20%3E%2025%20AND%20nickname%20IS%20NULL",
    );

    assert!(response.contains("200 OK"), "{response}");
    let body = parse_http_body(&response);
    let payload: serde_json::Value = serde_json::from_str(body).expect("json payload");
    assert_eq!(payload["row_count"], 1);
    assert_eq!(payload["rows"][0], serde_json::json!({"id": 1, "name": "Ada"}));

    let alias_response = http_get(
        &bind_addr,
        "/sql?q=SELECT%20id%20AS%20user_id,name%20AS%20display_name%20FROM%20users%20WHERE%20age%20%3E%2025%20LIMIT%201",
    );
    assert!(alias_response.contains("200 OK"), "{alias_response}");
    let alias_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&alias_response)).expect("alias json payload");
    assert_eq!(alias_payload["rows"][0], serde_json::json!({"user_id": 1, "display_name": "Ada"}));
}

#[test]
fn sql_supports_in_and_simple_like_filters() {
    let temp = tempfile::tempdir().expect("create temp directory");
    let users = serde_json::json!([
        {"id": 1, "name": "Ada Lovelace", "role": "admin"},
        {"id": 2, "name": "Grace Hopper", "role": "owner"},
        {"id": 3, "name": "Linus Torvalds", "role": "member"},
        {"id": 4, "name": "Margaret Hamilton", "role": "admin"}
    ]);
    std::fs::write(
        temp.path().join("users.json"),
        serde_json::to_string_pretty(&users).expect("serialize users"),
    )
    .expect("write users json");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    let in_response = http_post_json(
        &bind_addr,
        "/sql",
        serde_json::json!({
            "query": "SELECT id,name FROM users WHERE role IN ('admin', 'owner') ORDER BY id ASC LIMIT 4"
        }),
    );
    assert!(in_response.starts_with("HTTP/1.1 200 OK\r\n"), "{in_response}");
    let in_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&in_response)).expect("in payload");
    assert_eq!(
        in_payload["rows"],
        serde_json::json!([
            {"id": 1, "name": "Ada Lovelace"},
            {"id": 2, "name": "Grace Hopper"},
            {"id": 4, "name": "Margaret Hamilton"}
        ])
    );

    let like_response = http_post_json(
        &bind_addr,
        "/sql",
        serde_json::json!({
            "query": "SELECT id,name FROM users WHERE name LIKE '%ace' ORDER BY id ASC LIMIT 4"
        }),
    );
    assert!(like_response.starts_with("HTTP/1.1 200 OK\r\n"), "{like_response}");
    let like_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&like_response)).expect("like payload");
    assert_eq!(like_payload["rows"], serde_json::json!([{"id": 1, "name": "Ada Lovelace"}]));

    let contains_response = http_post_json(
        &bind_addr,
        "/sql",
        serde_json::json!({
            "query": "SELECT id,name FROM users WHERE name LIKE '%ham%' ORDER BY id ASC LIMIT 4"
        }),
    );
    assert!(contains_response.starts_with("HTTP/1.1 200 OK\r\n"), "{contains_response}");
    let contains_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&contains_response)).expect("contains payload");
    assert_eq!(
        contains_payload["rows"],
        serde_json::json!([{"id": 4, "name": "Margaret Hamilton"}])
    );

    let unsupported_like = http_post_json(
        &bind_addr,
        "/sql",
        serde_json::json!({"query": "SELECT id FROM users WHERE name LIKE 'A%a' LIMIT 4"}),
    );
    assert!(unsupported_like.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{unsupported_like}");
    let unsupported_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&unsupported_like)).expect("unsupported payload");
    assert_eq!(unsupported_payload["code"], "unsupported_feature");
}

#[test]
fn sql_joins_do_not_match_null_keys_and_like_accepts_a_lone_wildcard() {
    let temp = tempfile::tempdir().expect("create temp directory");
    std::fs::write(
        temp.path().join("users.json"),
        r#"[{"id":1,"name":"Ada","email":"ada@example.com"},{"id":2,"name":"Bo","email":null}]"#,
    )
    .expect("write users");
    std::fs::write(
        temp.path().join("posts.json"),
        r#"[{"id":10,"author":"ada@example.com"},{"id":11,"author":null}]"#,
    )
    .expect("write posts");
    std::fs::write(
        temp.path().join("schema.dbml"),
        "Table users {\n  id int [pk]\n  name varchar\n  email varchar\n}\n\nTable posts {\n  id int [pk]\n  author varchar [ref: > users.email]\n}\n",
    )
    .expect("write schema");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);
    for (query, expected) in [
        (
            "SELECT p.id FROM posts p JOIN users u ON p.author = u.email",
            serde_json::json!([{"p.id": 10}]),
        ),
        ("SELECT id FROM users WHERE name LIKE '%' LIMIT 1", serde_json::json!([{"id": 1}])),
    ] {
        let response = http_post_json(&bind_addr, "/sql", serde_json::json!({"query": query}));
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        let payload: serde_json::Value =
            serde_json::from_str(parse_http_body(&response)).expect("payload");
        assert_eq!(payload["rows"], expected, "{query}");
    }
}

#[test]
fn sql_supports_between_filters() {
    let temp = tempfile::tempdir().expect("create temp directory");
    let users = serde_json::json!([
        {"id": 1, "name": "Ada", "age": 30, "score": "9.50"},
        {"id": 2, "name": "Bob", "age": 20, "score": "8.75"},
        {"id": 3, "name": "Cara", "age": 25, "score": "9.25"},
        {"id": 4, "name": "Drew", "age": 40, "score": "7.00"}
    ]);
    std::fs::write(
        temp.path().join("users.json"),
        serde_json::to_string_pretty(&users).expect("serialize users"),
    )
    .expect("write users json");
    std::fs::write(
        temp.path().join("schema.dbml"),
        r#"
        Table users {
          id int [pk]
          name varchar
          age int
          score decimal
        }
        "#,
    )
    .expect("write schema");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    let numeric_response = http_post_json(
        &bind_addr,
        "/sql",
        serde_json::json!({
            "query": "SELECT id,name FROM users WHERE age BETWEEN 25 AND 35 ORDER BY id ASC LIMIT 4"
        }),
    );
    assert!(numeric_response.starts_with("HTTP/1.1 200 OK\r\n"), "{numeric_response}");
    let numeric_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&numeric_response)).expect("numeric payload");
    assert_eq!(
        numeric_payload["rows"],
        serde_json::json!([{"id": 1, "name": "Ada"}, {"id": 3, "name": "Cara"}])
    );

    let decimal_response = http_post_json(
        &bind_addr,
        "/sql",
        serde_json::json!({
            "query": "SELECT id,name FROM users WHERE score BETWEEN 9 AND 10 ORDER BY id ASC LIMIT 4"
        }),
    );
    assert!(decimal_response.starts_with("HTTP/1.1 200 OK\r\n"), "{decimal_response}");
    let decimal_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&decimal_response)).expect("decimal payload");
    assert_eq!(
        decimal_payload["rows"],
        serde_json::json!([{"id": 1, "name": "Ada"}, {"id": 3, "name": "Cara"}])
    );

    let unsupported_between = http_post_json(
        &bind_addr,
        "/sql",
        serde_json::json!({"query": "SELECT id FROM users WHERE age NOT BETWEEN 25 AND 35 LIMIT 4"}),
    );
    assert!(
        unsupported_between.starts_with("HTTP/1.1 400 Bad Request\r\n"),
        "{unsupported_between}"
    );
    let unsupported_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&unsupported_between)).expect("unsupported payload");
    assert_eq!(unsupported_payload["code"], "unsupported_feature");
}

#[test]
fn sql_rejects_ambiguous_null_and_invalid_identifiers() {
    let temp = tempfile::tempdir().expect("create temp directory");
    let users_path = temp.path().join("users.json");

    std::fs::write(users_path, r#"[{"id":1,"name":"Ada"}]"#).expect("write users");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    let null_cmp =
        http_get(&bind_addr, "/sql?q=SELECT%20*%20FROM%20users%20WHERE%20name%20=%20NULL");
    assert!(null_cmp.contains("400 Bad Request"), "{null_cmp}");

    let bad_identifier = http_get(&bind_addr, "/sql?q=SELECT%20*%20FROM%20users$");
    assert!(bad_identifier.contains("400 Bad Request"), "{bad_identifier}");
}

#[test]
fn sql_rejects_quoted_identifiers_explicitly() {
    let temp = tempfile::tempdir().expect("create temp directory");
    std::fs::write(temp.path().join("users.json"), r#"[{"id":1,"name":"Ada"}]"#)
        .expect("write users");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    for query in [
        r#"SELECT "id" FROM users LIMIT 1"#,
        r#"SELECT id FROM "users" LIMIT 1"#,
        r#"SELECT id AS "user_id" FROM users LIMIT 1"#,
        r#"SELECT u."name" FROM users u LIMIT 1"#,
        r#"SELECT id FROM users WHERE "name" = 'Ada' LIMIT 1"#,
        r#"SELECT id FROM users ORDER BY "name" LIMIT 1"#,
    ] {
        let response = http_post_json(&bind_addr, "/sql", serde_json::json!({ "query": query }));
        assert!(response.starts_with("HTTP/1.1 400 Bad Request\r\n"), "query: {query}\n{response}");
        let payload: serde_json::Value =
            serde_json::from_str(parse_http_body(&response)).expect("quoted identifier payload");
        assert_eq!(payload["code"], "invalid_sql", "query: {query}\n{response}");
        let error = payload["error"].as_str().expect("error");
        assert!(
            error.contains("Quoted") && error.contains("identifiers are not supported"),
            "query: {query}\n{response}"
        );
    }
}

#[test]
fn sql_returns_structured_codes_for_invalid_and_unknown_table() {
    let temp = tempfile::tempdir().expect("create temp directory");
    std::fs::write(temp.path().join("users.json"), r#"[{"id":1,"name":"Ada"}]"#)
        .expect("write users");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    let invalid_sql = http_get(&bind_addr, "/sql?q=SELECT%20FROM");
    assert!(invalid_sql.contains("400 Bad Request"), "{invalid_sql}");
    let invalid_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&invalid_sql)).expect("invalid sql payload");
    assert_eq!(invalid_payload["code"], "invalid_sql");

    let unknown_table = http_get(&bind_addr, "/sql?q=SELECT%20*%20FROM%20missing");
    assert!(unknown_table.contains("404 Not Found"), "{unknown_table}");
    let unknown_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&unknown_table)).expect("unknown table payload");
    assert_eq!(unknown_payload["code"], "unknown_table");
}

#[test]
fn sql_rejects_statement_and_limit_edge_cases() {
    let temp = tempfile::tempdir().expect("create temp directory");
    std::fs::write(temp.path().join("users.json"), r#"[{"id":1,"name":"Ada"}]"#)
        .expect("write users");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    assert_sql_error(
        &bind_addr,
        "SELECT * FROM users LIMIT 1; SELECT * FROM users LIMIT 1",
        "unsupported_feature",
        "Only a single SQL statement is supported",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT * FROM users OFFSET 1",
        "invalid_sql",
        "OFFSET requires LIMIT",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT * FROM users LIMIT -1",
        "",
        "LIMIT must be a non-negative integer",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT * FROM users LIMIT 1 OFFSET -1",
        "",
        "OFFSET must be a non-negative integer",
    );

    let long_query = format!("SELECT * FROM users WHERE name = '{}'", "a".repeat(17_000));
    assert_sql_error(&bind_addr, &long_query, "invalid_sql", "SQL query length exceeds");
}

#[test]
fn sql_rejects_unsupported_projection_where_and_order_expressions() {
    let temp = tempfile::tempdir().expect("create temp directory");
    std::fs::write(
        temp.path().join("users.json"),
        r#"[{"id":1,"name":"Ada","age":30},{"id":2,"name":"Bob","age":20}]"#,
    )
    .expect("write users");
    std::fs::write(
        temp.path().join("schema.dbml"),
        r#"
        Table users {
          id int [pk]
          name varchar
          age int
        }
        "#,
    )
    .expect("write schema");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    assert_sql_error(
        &bind_addr,
        "SELECT COUNT(*) FROM users LIMIT 1",
        "unsupported_feature",
        "Unsupported SELECT projection",
    );
    let alias_response = http_post_json(
        &bind_addr,
        "/sql",
        serde_json::json!({"query": "SELECT id AS user_id FROM users LIMIT 1"}),
    );
    assert!(alias_response.starts_with("HTTP/1.1 200 OK\r\n"), "{alias_response}");
    let alias_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&alias_response)).expect("alias payload");
    assert_eq!(alias_payload["rows"], serde_json::json!([{"user_id": 1}]));
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users WHERE age + 1 > 30 LIMIT 1",
        "",
        "Expected a column identifier",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users WHERE name = lower('ada') LIMIT 1",
        "",
        "Expected a literal value",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users WHERE name = 'Ada' OR age = 20 LIMIT 1",
        "",
        "Expected a column identifier",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users ORDER BY age + 1 LIMIT 1",
        "",
        "Expected a column identifier",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users WHERE missing = 1 LIMIT 1",
        "",
        "Unknown column 'missing' in WHERE clause",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users ORDER BY missing LIMIT 1",
        "",
        "Unknown column 'missing' in ORDER BY clause",
    );
}

#[test]
fn sql_rejects_unsupported_where_operator_variants() {
    let temp = tempfile::tempdir().expect("create temp directory");
    std::fs::write(temp.path().join("users.json"), r#"[{"id":1,"name":"Ada","age":30}]"#)
        .expect("write users");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users WHERE id NOT IN (1, 2) LIMIT 1",
        "unsupported_feature",
        "NOT IN is not supported",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users WHERE age NOT BETWEEN 20 AND 40 LIMIT 1",
        "unsupported_feature",
        "NOT BETWEEN is not supported",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users WHERE name NOT LIKE 'A%' LIMIT 1",
        "unsupported_feature",
        "NOT LIKE is not supported",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users WHERE name LIKE 'A_a' LIMIT 1",
        "unsupported_feature",
        "LIKE '_' wildcards are not supported",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users WHERE name LIKE 'A\\_%' ESCAPE '\\' LIMIT 1",
        "unsupported_feature",
        "LIKE ESCAPE is not supported",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users WHERE id IN (SELECT id FROM users) LIMIT 1",
        "",
        "Unsupported WHERE clause",
    );
}

#[test]
fn sql_rejects_unsupported_select_shapes_and_join_edges() {
    let temp = tempfile::tempdir().expect("create temp directory");
    std::fs::write(temp.path().join("users.json"), r#"[{"id":1,"name":"Ada"}]"#)
        .expect("write users");
    std::fs::write(temp.path().join("teams.json"), r#"[{"id":10,"user_id":1,"name":"Core"}]"#)
        .expect("write teams");
    std::fs::write(
        temp.path().join("schema.dbml"),
        r#"
        Table users {
          id int [pk]
          name varchar
        }

        Table teams {
          id int [pk]
          user_id int [ref: > users.id]
          name varchar
        }
        "#,
    )
    .expect("write schema");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    assert_sql_error(&bind_addr, "SELECT 1", "invalid_sql", "Exactly one table/resource");
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users GROUP BY id LIMIT 1",
        "unsupported_feature",
        "GROUP BY is not supported",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT id FROM users HAVING COUNT(*) > 0 LIMIT 1",
        "unsupported_feature",
        "HAVING is not supported",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT * FROM users, teams LIMIT 1",
        "invalid_sql",
        "Exactly one table/resource in FROM is required",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT * FROM users u JOIN teams u ON u.id = u.user_id LIMIT 1",
        "invalid_sql",
        "Duplicate table alias 'u'",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT * FROM users u JOIN missing m ON u.id = m.user_id LIMIT 1",
        "unknown_table",
        "Unknown table/resource 'missing'",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT * FROM users u JOIN teams t LIMIT 1",
        "unsupported_feature",
        "INNER JOIN requires an ON clause",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT * FROM users u JOIN teams t ON u.id > t.user_id LIMIT 1",
        "unsupported_feature",
        "JOIN ON only supports equality",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT * FROM users u JOIN teams t ON id = t.user_id LIMIT 1",
        "invalid_sql",
        "JOIN columns must use qualified references",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT * FROM users u JOIN teams t ON x.id = t.user_id LIMIT 1",
        "invalid_sql",
        "JOIN references unknown alias 'x'",
    );
}

#[test]
fn sql_rejects_non_array_and_non_object_rows() {
    let temp = tempfile::tempdir().expect("create temp directory");
    std::fs::write(temp.path().join("profile.json"), r#"{"id":1,"name":"Ada"}"#)
        .expect("write profile");
    std::fs::write(temp.path().join("values.json"), r#"[1,2,3]"#).expect("write values");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    assert_sql_error(
        &bind_addr,
        "SELECT * FROM profile LIMIT 1",
        "",
        "Resource is not a JSON array",
    );
    assert_sql_error(
        &bind_addr,
        "SELECT * FROM values LIMIT 1",
        "",
        "Resource row is not a JSON object",
    );
}

#[test]
fn sql_enforces_limit_guards() {
    let temp = tempfile::tempdir().expect("create temp directory");
    let users_path = temp.path().join("users.json");

    let users = serde_json::json!(
        (1..=1005)
            .map(|id| serde_json::json!({"id": id, "name": format!("user-{id}")}))
            .collect::<Vec<_>>()
    );
    std::fs::write(users_path, serde_json::to_string_pretty(&users).expect("serialize users"))
        .expect("write users json");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    let over_limit = http_get(&bind_addr, "/sql?q=SELECT%20*%20FROM%20users%20LIMIT%201001");
    assert!(over_limit.contains("400 Bad Request"), "{over_limit}");
    let over_limit_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&over_limit)).expect("over limit payload");
    assert_eq!(over_limit_payload["code"], "unsupported_feature");

    let no_limit = http_get(&bind_addr, "/sql?q=SELECT%20*%20FROM%20users");
    assert!(no_limit.contains("400 Bad Request"), "{no_limit}");
    let no_limit_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&no_limit)).expect("row count guard payload");
    assert_eq!(no_limit_payload["code"], "unsupported_feature");
}

#[test]
fn sql_custom_limit_guards_apply_to_get_and_post() {
    let temp = tempfile::tempdir().expect("create temp directory");
    let users = serde_json::json!([
        {"id": 1, "name": "Ada"},
        {"id": 2, "name": "Grace"},
        {"id": 3, "name": "Linus"}
    ]);
    std::fs::write(
        temp.path().join("users.json"),
        serde_json::to_string_pretty(&users).expect("serialize users"),
    )
    .expect("write users");

    let (_child, scan_addr) =
        spawn_folder_server_with_args(temp.path(), &["--max-sql-scan-rows", "2"]);
    let scan_guard = http_get(&scan_addr, "/sql?q=SELECT%20*%20FROM%20users%20LIMIT%201");
    assert!(scan_guard.starts_with("HTTP/1.1 413 Payload Too Large\r\n"), "{scan_guard}");
    let scan_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&scan_guard)).expect("scan guard payload");
    assert_eq!(scan_payload["code"], "unsupported_feature");

    let (_child, selected_addr) = spawn_folder_server_with_args(
        temp.path(),
        &["--max-sql-scan-rows", "10", "--max-sql-selected-rows", "1"],
    );
    let selected_guard = http_post_json(
        &selected_addr,
        "/sql",
        serde_json::json!({"query": "SELECT * FROM users LIMIT 2"}),
    );
    assert!(selected_guard.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{selected_guard}");
    let selected_payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&selected_guard)).expect("selected guard payload");
    assert_eq!(selected_payload["code"], "unsupported_feature");
    assert!(
        selected_payload["error"]
            .as_str()
            .expect("error")
            .contains("LIMIT exceeds max selected rows (1)"),
        "{selected_guard}"
    );
}

fn assert_sql_error(bind_addr: &str, query: &str, expected_code: &str, expected_message: &str) {
    let response = http_post_json(bind_addr, "/sql", serde_json::json!({ "query": query }));
    assert!(
        response.starts_with("HTTP/1.1 400 Bad Request\r\n")
            || response.starts_with("HTTP/1.1 404 Not Found\r\n"),
        "query: {query}\n{response}"
    );
    let payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&response)).expect("error payload");
    if !expected_code.is_empty() {
        assert_eq!(payload["code"], expected_code, "query: {query}\n{response}");
    }
    assert!(
        payload["error"].as_str().expect("error").contains(expected_message),
        "query: {query}\n{response}"
    );
}

fn sql_rows(bind_addr: &str, query: &str) -> serde_json::Value {
    let response = http_post_json(bind_addr, "/sql", serde_json::json!({ "query": query }));
    assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "query: {query}\n{response}");
    let payload: serde_json::Value =
        serde_json::from_str(parse_http_body(&response)).expect("sql payload");
    payload["rows"].clone()
}

#[test]
fn sql_select_star_returns_only_stored_columns() {
    let temp = tempfile::tempdir().expect("create temp directory");
    std::fs::write(
        temp.path().join("guests.json"),
        r#"[{"id": 1, "name": "Ada", "checked_in": true}, {"id": 2, "name": "Bo", "checked_in": false}]"#,
    )
    .expect("write guests");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    let ada = serde_json::json!([{"checked_in": true, "id": 1, "name": "Ada"}]);
    assert_eq!(sql_rows(&bind_addr, "SELECT * FROM guests g LIMIT 1"), ada);
    assert_eq!(sql_rows(&bind_addr, "SELECT * FROM guests LIMIT 1"), ada);
    assert_eq!(sql_rows(&bind_addr, "SELECT * FROM guests g WHERE g.name = 'Ada'"), ada);

    // The alias and the table name still qualify columns everywhere.
    assert_eq!(
        sql_rows(
            &bind_addr,
            "SELECT g.name, guests.id FROM guests g WHERE guests.id > 0 AND g.name <> 'Cy' ORDER BY g.id DESC",
        ),
        serde_json::json!([{"g.name": "Bo", "guests.id": 2}, {"g.name": "Ada", "guests.id": 1}])
    );

    assert_sql_error(
        &bind_addr,
        "SELECT g.* FROM guests g",
        "unsupported_feature",
        "Unsupported SELECT projection",
    );
}

#[test]
fn sql_select_star_keeps_a_column_named_like_the_table() {
    let temp = tempfile::tempdir().expect("create temp directory");
    std::fs::write(
        temp.path().join("guests.json"),
        r#"[{"id": 1, "name": "Ada", "guests": 3}, {"id": 2, "name": "Bo", "guests": 0}]"#,
    )
    .expect("write guests");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    assert_eq!(
        sql_rows(&bind_addr, "SELECT * FROM guests ORDER BY id"),
        serde_json::json!([
            {"id": 1, "name": "Ada", "guests": 3},
            {"id": 2, "name": "Bo", "guests": 0}
        ])
    );
    assert_eq!(
        sql_rows(&bind_addr, "SELECT guests, guests.name FROM guests WHERE guests = 3"),
        serde_json::json!([{"guests": 3, "guests.name": "Ada"}])
    );
}

#[test]
fn sql_select_star_with_join_returns_one_object_per_table_alias() {
    let temp = tempfile::tempdir().expect("create temp directory");
    std::fs::write(
        temp.path().join("users.json"),
        r#"[{"id": 1, "name": "Ada", "t": "kept"}, {"id": 2, "name": "Grace", "t": "kept"}]"#,
    )
    .expect("write users");
    std::fs::write(
        temp.path().join("teams.json"),
        r#"[{"id": 10, "user_id": 1, "name": "Core"}, {"id": 11, "user_id": 2, "name": "Infra"}]"#,
    )
    .expect("write teams");
    std::fs::write(
        temp.path().join("schema.dbml"),
        r#"
        Table users {
          id int [pk]
          name varchar
          t varchar
        }

        Table teams {
          id int [pk]
          user_id int [ref: > users.id]
          name varchar
        }
        "#,
    )
    .expect("write schema");

    let (_child, bind_addr) = spawn_folder_server(temp.path(), false);

    let ada = serde_json::json!({"id": 1, "name": "Ada", "t": "kept"});
    let grace = serde_json::json!({"id": 2, "name": "Grace", "t": "kept"});
    let core = serde_json::json!({"id": 10, "user_id": 1, "name": "Core"});
    let infra = serde_json::json!({"id": 11, "user_id": 2, "name": "Infra"});

    // Each row holds the tables under their aliases and nothing else: no copy of the FROM table's
    // columns beside them, and none under its table name.
    assert_eq!(
        sql_rows(
            &bind_addr,
            "SELECT * FROM users u JOIN teams t ON u.id = t.user_id ORDER BY u.id"
        ),
        serde_json::json!([{"u": ada, "t": core}, {"u": grace, "t": infra}])
    );
    // Without aliases the table names are the keys.
    assert_eq!(
        sql_rows(
            &bind_addr,
            "SELECT * FROM users JOIN teams ON users.id = teams.user_id WHERE teams.name = 'Infra'",
        ),
        serde_json::json!([{"users": grace, "teams": infra}])
    );

    // Columns resolve by alias, by table name, and without a table for the FROM table.
    assert_eq!(
        sql_rows(
            &bind_addr,
            "SELECT name, u.t, users.id, t.name, teams.id FROM users u JOIN teams t ON u.id = t.user_id WHERE name = 'Grace' AND teams.name = 'Infra' ORDER BY users.id",
        ),
        serde_json::json!([
            {"name": "Grace", "u.t": "kept", "users.id": 2, "t.name": "Infra", "teams.id": 11}
        ])
    );
}
