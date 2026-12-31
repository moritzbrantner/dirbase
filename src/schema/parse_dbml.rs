use std::collections::BTreeMap;

use crate::schema::{
    ColumnSchema, ColumnType, DeclaredSchema, DeclaredTableSchema, ForeignKey, TableKind,
    is_valid_identifier,
};

use super::relations::infer_declared_table_kind;

/// Opens and closes a string literal that may span several lines.
const BLOCK_QUOTE: &str = "'''";

fn normalize_identifier(name: &str) -> String {
    name.trim().trim_matches('"').to_string()
}

fn validate_identifier(name: &str, kind: &str, line_number: usize) -> Result<String, String> {
    let normalized = normalize_identifier(name);
    if !is_valid_identifier(&normalized) {
        return Err(format!("line {line_number}: invalid {kind} '{normalized}'"));
    }

    Ok(normalized)
}

pub fn parse_dbml_schema(input: &str) -> Result<DeclaredSchema, String> {
    let mut tables = BTreeMap::new();
    let mut open_table: Option<OpenTable> = None;

    for (line_number, line) in code_lines(input) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        match open_table.take() {
            Some(mut table) => {
                let closed = table
                    .read_line(line)
                    .map_err(|err| format!("line {line_number} (table {}): {err}", table.name))?;
                if closed {
                    tables.insert(table.name, table.schema);
                } else {
                    open_table = Some(table);
                }
            }
            None if line.starts_with("Ref:") => parse_ref_line(line, line_number, &mut tables)?,
            None => {
                if let Some(header) = line.strip_prefix("Table ") {
                    let name = header.trim().trim_end_matches('{');
                    let name = validate_identifier(name, "table name", line_number)?;
                    open_table = Some(OpenTable::new(name));
                }
            }
        }
    }

    if let Some(table) = open_table {
        return Err(format!("Table '{}' is missing closing '}}'", table.name));
    }

    let inferred_kinds = tables
        .iter()
        .map(|(table_name, table)| {
            (
                table_name.clone(),
                table
                    .kind
                    .clone()
                    .or_else(|| infer_declared_table_kind(table_name, table, &tables)),
            )
        })
        .collect::<Vec<_>>();
    for (table_name, kind) in inferred_kinds {
        if let Some(table) = tables.get_mut(&table_name)
            && table.kind.is_none()
        {
            table.kind = kind;
        }
    }

    Ok(DeclaredSchema { tables })
}

/// The schema as lines of code, each with the number of the input line it starts on. Comments
/// and string literals are left out, so their text is never read as syntax, and a line that
/// opens a `'''` block string runs on to the line that closes it.
fn code_lines(input: &str) -> Vec<(usize, String)> {
    let mut lines = Vec::new();
    let mut unfinished: Option<(usize, String)> = None;

    for (index, raw_line) in input.lines().enumerate() {
        let in_block_string = unfinished.is_some();
        let (line_number, mut code) = unfinished.take().unwrap_or((index + 1, String::new()));
        if push_code(raw_line, in_block_string, &mut code) {
            unfinished = Some((line_number, code));
        } else {
            lines.push((line_number, code));
        }
    }

    lines.extend(unfinished);
    lines
}

/// Appends the code of one input line to `code`: everything but its `//` comment and its
/// string literals (`'…'`, `'''…'''` and backtick expressions). Quoted identifiers (`"…"`) are
/// kept. Returns whether the line ends inside a block string.
fn push_code(line: &str, mut in_block_string: bool, code: &mut String) -> bool {
    let mut rest = line;
    loop {
        if in_block_string {
            let Some(end) = rest.find(BLOCK_QUOTE) else {
                return true;
            };
            rest = &rest[end + BLOCK_QUOTE.len()..];
            in_block_string = false;
        }

        let Some(start) = rest.find(['\'', '`', '"', '/']) else {
            code.push_str(rest);
            return false;
        };
        code.push_str(&rest[..start]);
        rest = &rest[start..];

        if rest.starts_with("//") {
            return false;
        }
        if let Some(after) = rest.strip_prefix(BLOCK_QUOTE) {
            rest = after;
            in_block_string = true;
        } else if let Some(after) = rest.strip_prefix('/') {
            code.push('/');
            rest = after;
        } else {
            let (quoted, after) = rest.split_at(quoted_len(rest));
            if quoted.starts_with('"') {
                code.push_str(quoted);
            }
            rest = after;
        }
    }
}

/// The length of the quoted text that `text` starts with, both quotes included. A backslash
/// escapes the next character, and a quote that is never closed runs to the end of the line.
fn quoted_len(text: &str) -> usize {
    let mut chars = text.char_indices();
    let Some((_, quote)) = chars.next() else {
        return 0;
    };
    while let Some((index, ch)) = chars.next() {
        if ch == '\\' {
            chars.next();
        } else if ch == quote {
            return index + ch.len_utf8();
        }
    }
    text.len()
}

/// A table whose closing `}` has not been read yet.
struct OpenTable {
    name: String,
    schema: DeclaredTableSchema,
    /// Inside the table's `indexes { … }` or `Note { … }` block, whose lines are not columns.
    in_block: bool,
}

impl OpenTable {
    fn new(name: String) -> Self {
        Self { name, schema: DeclaredTableSchema::default(), in_block: false }
    }

    /// Reads one line of the table's body. Returns whether it was the table's closing `}`.
    fn read_line(&mut self, line: &str) -> Result<bool, String> {
        if self.in_block {
            self.in_block = !line.contains('}');
            return Ok(false);
        }
        if line == "}" {
            return Ok(true);
        }
        if let Some(body) = table_element_body(line) {
            self.in_block = body.starts_with('{') && !body.contains('}');
            return Ok(false);
        }

        let column = parse_column_line(line)?;
        if let Some(reference) = column.reference {
            self.schema.foreign_keys.insert(column.name.clone(), reference);
        }
        if column.primary_key {
            self.schema.primary_key = Some(column.name.clone());
            self.schema.kind = Some(TableKind::Object);
        }
        self.schema.columns.insert(column.name, column.schema);
        Ok(false)
    }
}

/// What follows the keyword of a table's `indexes { … }`, `Note: '…'` or `Note { … }` line.
/// `None` for a column, which may itself be called `note`, `notes` or `indexes_built`: only
/// the `{` or `:` after the keyword tells the two apart.
fn table_element_body(line: &str) -> Option<&str> {
    let after_keyword = |keyword: &str| {
        let (head, rest) = line.split_at_checked(keyword.len())?;
        head.eq_ignore_ascii_case(keyword).then(|| rest.trim_start())
    };

    after_keyword("indexes")
        .filter(|body| body.starts_with('{'))
        .or_else(|| after_keyword("note").filter(|body| body.starts_with([':', '{'])))
}

struct Column {
    name: String,
    schema: ColumnSchema,
    primary_key: bool,
    reference: Option<ForeignKey>,
}

fn parse_column_line(line: &str) -> Result<Column, String> {
    let (definition, settings) = split_column_settings(line);

    let mut parts = definition.split_whitespace();
    let name = parts.next().ok_or_else(|| "column name is missing".to_string())?;
    if !is_valid_identifier(name.trim_matches('"')) {
        return Err(format!("invalid column name '{name}'"));
    }
    let raw_type = parts.next().ok_or_else(|| format!("column type is missing for '{name}'"))?;

    let mut primary_key = false;
    let mut not_null = false;
    let mut reference = None;
    for setting in settings.split(',') {
        let words = setting.split_whitespace().collect::<Vec<_>>().join(" ");
        match words.to_ascii_lowercase().as_str() {
            "pk" | "primary key" => primary_key = true,
            "not null" => not_null = true,
            _ => reference = parse_inline_reference(setting).or(reference),
        }
    }

    let column_type = ColumnType::from_dbml_type(raw_type);

    Ok(Column {
        name: normalize_identifier(name),
        schema: ColumnSchema::new(column_type, !not_null && !primary_key),
        primary_key,
        reference,
    })
}

/// Splits a column line into its definition (name and type) and the text between the square
/// brackets of its settings. The brackets of an array type (`int[]`, `char[3]`) are not
/// settings.
fn split_column_settings(line: &str) -> (&str, &str) {
    line.strip_suffix(']')
        .and_then(|line| line.rsplit_once('['))
        .filter(|(_, settings)| !settings.trim().chars().all(|ch| ch.is_ascii_digit()))
        .unwrap_or((line, ""))
}

/// The target of a `ref: > table.column` column setting.
fn parse_inline_reference(setting: &str) -> Option<ForeignKey> {
    let (key, relation) = setting.split_once(':')?;
    if !key.trim().eq_ignore_ascii_case("ref") {
        return None;
    }
    let (_, target) = relation.split_once('>')?;
    let (target_table, target_column) = target.split_once('.')?;

    let target_table = normalize_identifier(target_table);
    let target_column = normalize_identifier(target_column);
    if !is_valid_identifier(&target_table) || !is_valid_identifier(&target_column) {
        return None;
    }

    Some(ForeignKey { target_table, target_column })
}

fn parse_ref_line(
    line: &str,
    line_number: usize,
    tables: &mut BTreeMap<String, DeclaredTableSchema>,
) -> Result<(), String> {
    let expression = line.trim_start_matches("Ref:").trim();
    let (left, right) = expression
        .split_once('>')
        .ok_or_else(|| format!("line {line_number}: invalid Ref expression '{line}'"))?;

    let (source_table, source_column) = parse_ref_side(left.trim(), line_number)?;
    let (target_table, target_column) = parse_ref_side(right.trim(), line_number)?;

    let Some(table) = tables.get_mut(&source_table) else {
        return Err(format!("line {line_number}: Ref source table '{source_table}' not found"));
    };

    table.foreign_keys.insert(source_column, ForeignKey { target_table, target_column });
    Ok(())
}

fn parse_ref_side(side: &str, line_number: usize) -> Result<(String, String), String> {
    let cleaned = side.trim().trim_matches('"');
    let (table, column) = cleaned
        .split_once('.')
        .ok_or_else(|| format!("line {line_number}: invalid Ref side '{side}'"))?;
    let table = validate_identifier(table, "table name", line_number)?;
    let column = validate_identifier(column, "column name", line_number)?;
    Ok((table, column))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column_names(table: &DeclaredTableSchema) -> Vec<&str> {
        table.columns.keys().map(String::as_str).collect()
    }

    #[test]
    fn pk_substring_is_not_primary_key() {
        let schema =
            parse_dbml_schema("Table packages {\n  id integer [pk]\n  pkg_name text\n}\n").unwrap();

        let packages = &schema.tables["packages"];
        assert_eq!(packages.primary_key.as_deref(), Some("id"));
        assert!(packages.columns["pkg_name"].nullable);
    }

    #[test]
    fn pk_substring_in_table_without_pk() {
        let schema =
            parse_dbml_schema("Table logs {\n  speaker text\n  spk_id integer\n}\n").unwrap();

        assert_eq!(schema.tables["logs"].primary_key, None);
    }

    #[test]
    fn pk_inside_a_column_note_is_not_a_setting() {
        let schema = parse_dbml_schema(
            "Table logs {\n  id integer [pk]\n  origin text [note: 'pk, not null, ref: > a.b']\n}\n",
        )
        .unwrap();

        let logs = &schema.tables["logs"];
        assert_eq!(logs.primary_key.as_deref(), Some("id"));
        assert!(logs.columns["origin"].nullable);
        assert!(logs.foreign_keys.is_empty());
    }

    #[test]
    fn primary_key_setting_is_read_from_the_brackets() {
        let schema = parse_dbml_schema(
            r#"
            Table users {
              id integer [primary key]
            }

            Table posts {
              id   integer   [PK, not null]
              slug text [not null, note: 'see https://example.com/slugs', unique]
            }

            Table comments {
              id integer [pk, ref: > posts.id]
              user_id integer [ref: > users.id, not null]
            }
            "#,
        )
        .unwrap();

        let users = &schema.tables["users"];
        assert_eq!(users.primary_key.as_deref(), Some("id"));
        assert_eq!(users.kind, Some(TableKind::Object));
        assert!(!users.columns["id"].nullable);

        let posts = &schema.tables["posts"];
        assert_eq!(posts.primary_key.as_deref(), Some("id"));
        assert_eq!(posts.columns["id"].column_type, ColumnType::Integer);
        assert!(!posts.columns["slug"].nullable);

        let comments = &schema.tables["comments"];
        assert_eq!(comments.primary_key.as_deref(), Some("id"));
        assert_eq!(comments.foreign_keys["id"].target_table, "posts");
        assert_eq!(comments.foreign_keys["user_id"].target_table, "users");
        assert_eq!(comments.foreign_keys["user_id"].target_column, "id");
        assert!(!comments.columns["user_id"].nullable);
    }

    #[test]
    fn array_type_brackets_are_not_settings() {
        let schema =
            parse_dbml_schema("Table posts {\n  tags int[]\n  codes int[3] [not null]\n}\n")
                .unwrap();

        let posts = &schema.tables["posts"];
        assert_eq!(posts.columns["tags"].column_type, ColumnType::String);
        assert!(posts.columns["tags"].nullable);
        assert_eq!(posts.columns["codes"].column_type, ColumnType::String);
        assert!(!posts.columns["codes"].nullable);
    }

    #[test]
    fn notes_column_kept() {
        let schema = parse_dbml_schema(
            "Table packages {\n  id integer [pk]\n  notes text\n  indexes_built integer\n}\n",
        )
        .unwrap();

        assert_eq!(column_names(&schema.tables["packages"]), ["id", "indexes_built", "notes"]);
    }

    #[test]
    fn columns_named_like_table_keywords_are_kept() {
        let schema = parse_dbml_schema(
            "Table pages {\n  note text\n  note_id integer\n  notebook text\n  indexes integer\n}\n",
        )
        .unwrap();

        assert_eq!(
            column_names(&schema.tables["pages"]),
            ["indexes", "note", "note_id", "notebook"]
        );
    }

    #[test]
    fn indexes_block_is_skipped_to_its_end() {
        let schema = parse_dbml_schema(
            r#"
            Table users {
              id integer [pk]
              name text
              indexes {
                (id, name) [unique]
                name
              }
              email text
            }
            "#,
        )
        .unwrap();

        let users = &schema.tables["users"];
        assert_eq!(column_names(users), ["email", "id", "name"]);
        assert_eq!(users.primary_key.as_deref(), Some("id"));
    }

    #[test]
    fn index_lines_are_not_columns_and_do_not_close_the_table() {
        let schema = parse_dbml_schema(
            r#"
            Table users {
              id integer [pk]
              Indexes {
                created_at [name: 'created_at_index', note: 'pk']
                email [unique]
              }
              email text
            }

            Table posts {
              id integer [pk]
              indexes { id }
              title text
            }
            "#,
        )
        .unwrap();

        let users = &schema.tables["users"];
        assert_eq!(column_names(users), ["email", "id"]);
        assert_eq!(users.columns["email"].column_type, ColumnType::String);
        assert_eq!(users.primary_key.as_deref(), Some("id"));
        assert_eq!(column_names(&schema.tables["posts"]), ["id", "title"]);
    }

    #[test]
    fn table_notes_are_skipped_to_their_end() {
        let schema = parse_dbml_schema(
            r#"
            Table users {
              id integer [pk]
              Note: 'The pk is } not // here'
              name text
              note: '''
                A block string may hold anything:
                }
                legacy_id integer [pk]
                // and 'quotes'
              '''
              email text
              Note {
                'One more form of the same thing'
              }
              phone text
            }

            Table posts {
              id integer [pk]
              Note: '''one line, see https://example.com'''
              title text [note: '''
                spans
                lines''', not null]
              body text
            }
            "#,
        )
        .unwrap();

        let users = &schema.tables["users"];
        assert_eq!(column_names(users), ["email", "id", "name", "phone"]);
        assert_eq!(users.primary_key.as_deref(), Some("id"));

        let posts = &schema.tables["posts"];
        assert_eq!(column_names(posts), ["body", "id", "title"]);
        assert!(!posts.columns["title"].nullable);
    }

    #[test]
    fn error_after_a_block_string_names_its_own_line() {
        let err = parse_dbml_schema(
            "Table users {\n  Note: '''\n    two\n    lines\n  '''\n  bad$name int\n}\n",
        )
        .unwrap_err();

        assert_eq!(err, "line 6 (table users): invalid column name 'bad$name'");
    }
}
