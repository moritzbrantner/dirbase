# dirbase

`dirbase` is a small Rust API server for a directory-based JSON datastore. It takes the `json-server` idea and applies it to an **entire folder** of JSON files instead of a single JSON document.

## Install options

| Path | Best for | Command |
| --- | --- | --- |
| Direct binary | Fastest first run | Download the latest release from <https://github.com/moritzbrantner/dirbase/releases> and run `dirbase ./data` |
| `cargo install` | Rust users who want a local CLI | `cargo install --git https://github.com/moritzbrantner/dirbase.git` |
| Bun wrapper | Optional JavaScript distribution flow | `bunx --bun dirbase ./data --bind 127.0.0.1:4444` |

Default recommendation: use a release binary when you want the shortest path to a working server. `cargo build`, `cargo run`, `cargo test`, and `cargo install` build the embedded overview UI from `ui/` and require [Bun](https://bun.sh) on `PATH`; without Bun the build fails with instructions.

## First run

### 1) Create a small dataset

```bash
mkdir -p data
cat > data/users.json <<'JSON'
[
  {"id": 1, "name": "Ada"},
  {"id": 2, "name": "Linus"}
]
JSON

cat > data/posts.json <<'JSON'
[
  {"id": 1, "title": "Hello", "user_id": 1}
]
JSON
```

### 2) Start the server

```bash
dirbase ./data

# Or, without installing globally:
cargo run -- ./data
```

Startup prints a short summary that includes the detected source mode, resource count, schema status, and the browser URL to open.

### 3) Verify it works

```bash
curl http://127.0.0.1:4444/users
curl http://127.0.0.1:4444/users/1
curl -X POST http://127.0.0.1:4444/users \
  -H 'content-type: application/json' \
  -d '{"name":"Grace"}'
```

Then open the printed browser URL to use the built-in overview, explorer, relation map, and schema editor.

## Idea

`json-server` usually serves one file (for example `db.json`) as REST resources. This project applies the same idea to a whole directory:

- each `*.json` file in a folder becomes a resource,
- the file name becomes the route name,
- writes are persisted back to the same file.

You can point `dirbase` directly at either a folder or a single JSON database file by passing the path positionally. In file mode, each top-level key in the file is served as a resource, like `json-server`.

So if the folder contains:

- `users.json`
- `posts.json`

you get:

- `GET /users`
- `GET /posts`
- `GET /users/:id`, `POST /users`, `PUT /users/:id`, `PATCH /users/:id`, `DELETE /users/:id`, etc.

## Behavior

- `GET /` lists all available resources as JSON for API clients, and renders a visual HTML overview for browsers.
- `GET /resources` lists all available resources as JSON.
- `POST /resources` creates a new resource with `{"name":"projects","initial":[]}`. In folder mode this creates `projects.json`; in file mode this adds a top-level `projects` key.
- `DELETE /resources/{resource}?confirm=true` deletes a resource file in folder mode or removes the top-level key in file mode.
- `GET /openapi.json` returns a schema-derived OpenAPI 3.1 document for the current REST API, resources, and readonly capabilities.
- While the server is running, file additions, edits, and deletions in the selected folder are watched and the available endpoints update automatically.
- `GET /{resource}` returns the whole JSON document from `{resource}.json` (array or object).
- `GET /{resource}?field=value&other=...` filters array resources (default operator is `eq`).
- Advanced filters use `field:operator=value` and support: `eq`, `ne`, `lt`, `lte`, `gt`, `gte`, `in`, `contains`, `startsWith`, and `endsWith` (for example `views:gt=100`, `author.name:eq=typicode`, `title:contains=hello`).
- `field_operator=value` is read the same way (`views_gt=100`), unless the resource has a field with that full name: `checked_in=true` filters on the field `checked_in` where it exists, also when a field `checked` exists too. `checked:in=a,b` always names the operator.
- Null filters support `field:isNull=true` and `field:isNotNull=true`.
- Sorting supports `sort` and `_sort` keywords; use `-column` for descending and comma-separated multi-sort (for example `_sort=author.name,-views`).
- Pagination supports `page`/`_page` and `per_page`/`_per_page`. Array responses become an object containing `{ first, prev, next, last, pages, items, data }`.
- Embedding supports `embed` and `_embed` keywords to replace foreign key fields with the related object from another table when schema foreign keys are defined (for example `embed=author_id`).
- `GET /events` streams `overview_changed`, `resource_changed`, and `schema_changed` SSE notifications for live UIs.
- `GET /schema` returns the current schema metadata inferred from JSON tables and merged with any declared schema.
- `POST /schema` saves the full effective schema as `schema.json` next to the served folder or database file.
- `PUT /schema` validates and saves a declared schema overlay to `schema.json`.
- `POST /schema/infer` re-infers schema metadata from the current data and writes that inferred snapshot to `schema.json`.
- `GET /graphql` serves GraphiQL for browser requests and executes GraphQL queries for API requests.
- `POST /graphql` accepts standard GraphQL JSON bodies with `query`, `variables`, and `operationName`.
- `GET /sql?q=...` and `POST /sql` with `{"query": "..."}` run a `SELECT`. `SELECT *` returns each row's stored columns. With a join it returns one object per table alias, or per table name where no alias is given (`SELECT * FROM users u JOIN teams t ON ...` gives `{"u": {...}, "t": {...}}`). Columns can be written as `name`, `u.name` or `users.name`; `alias.*` is not supported.
- Item routes (`/{resource}/{id}`) use the table primary key from schema metadata when available, and fall back to `id`.
- `POST /{resource}` appends a new object to the array and auto-generates a numeric primary key when none is provided.
- `PUT`, `PATCH`, and `DELETE` mutate the corresponding array item and persist changes to disk.
- For object resources, `PUT /{resource}` replaces the full object and `PATCH /{resource}` merges fields.
- Passing a positional path makes `dirbase` inspect the filesystem and choose file or folder mode automatically.
- If the positional path does not exist yet, it is treated as a folder unless it ends in `.json`.
- If `./dirbase.conf` exists in the current working directory, `dirbase` loads it automatically using the same CLI-style arguments as the command line; explicit CLI arguments take precedence.
- `--port <port>` overrides just the listen port while keeping the current bind address host.
- `--log` enables request logging and `--logname <path>` selects the log output file (default `requests.log`).
- `--xml` returns JSON response bodies as XML with `application/xml` content type.
- `--readonly` disables mutation routes and only serves `GET` endpoints.
- `--auth-token <token>` enables bearer-token auth for application routes.
- `--clone-from <url>` enables transparent REST clone proxy mode. Cacheable `GET /resource` and `GET /resource/:id` misses are fetched from the foreign API and persisted as normal dirbase JSON resources. `?_refresh=true` refreshes a cached collection or item. Other query-string requests and non-GET resource requests proxy to the foreign API without local writes.
- `--clone-header <NAME=VALUE>` can be repeated to send configured headers to the clone source. Inbound `Authorization` headers are not forwarded automatically.
- `--cors-origin <origin>` enables explicit CORS for a single allowed origin.
- `--protect-ops` requires bearer auth for `/readyz` and `/metrics` when `--auth-token` is set.
- `--max-body-bytes`, `--max-query-bytes`, `--max-per-page`, `--max-sql-scan-rows`, and `--max-sql-selected-rows` configure request and query limits.
- `GET /healthz`, `GET /readyz`, and `GET /metrics` expose operational status and counters.
- See [`docs/security.md`](./docs/security.md) for runtime exposure, auth, CORS, and release-integrity guidance.
- Schema metadata is inferred automatically for array-of-object resources. Object tables prefer `id` as the primary key and also detect `<table>_id` or `<singular_table>_id` when those columns are unique and present on every row. Foreign keys are inferred conservatively from `*_id` columns.
- Declared schema overlays are enabled automatically when `{folder}/schema.json`, `{folder}/schema.xsd`, or `{folder}/schema.dbml` exists.
- Use `--schema <path>` to load a custom `.json`, `.xsd`, or `.dbml` schema file.
- Schema auto-discovery prefers `schema.json`, then `schema.xsd`, then `schema.dbml`.
- Declared schema overlays are permissive: undeclared resources and undeclared columns are still allowed, while declared columns, primary keys, and foreign keys override inferred metadata.
- GraphQL remains read-only, but now also exposes query-capable collection fields such as `usersQuery(filter:, sort:, page:, perPage:)`.

## Capabilities by interface

| Interface | Read | Write | Filtering / sorting / pagination | Relations | Notes |
| --- | --- | --- | --- | --- | --- |
| REST | Yes | Yes unless `--readonly` | Yes | `embed` plus item routes | Primary API surface, OpenAPI at `/openapi.json` |
| GraphQL | Yes | No | `*Query` fields support filter / sort / pagination | Foreign-key traversal | GraphiQL at `GET /graphql` |
| SQL | Yes | No | `SELECT`, projection aliases, plain identifiers only, `WHERE` with comparisons / `BETWEEN` / `IN` / simple `LIKE`, `ORDER BY`, `LIMIT/OFFSET` | Schema-backed `INNER JOIN` | Query endpoint at `/sql` |
| Overview UI | Yes | Yes unless `--readonly` | Explorer drives REST params | Live-updating relation map | Root HTML at `GET /` |

## Why dirbase?

`dirbase` is for projects where the local JSON files are the source of truth and should become a usable API immediately. Compared with `json-server`, it keeps each resource in its own file, watches the folder for changes, infers schema metadata, supports schema-backed relations, exposes REST, GraphQL, and SQL read paths over the same data, and includes operational endpoints such as health checks and metrics.

| Capability | dirbase | json-server | Mockoon | Prism |
| --- | --- | --- | --- | --- |
| Folder of JSON files as API | Yes | No | Configured mocks | No |
| Single `db.json` mode | Yes | Yes | No | No |
| Persisted CRUD writes | Yes | Yes | Mock-oriented | No |
| REST API | Yes | Yes | Yes | Yes |
| GraphQL API | Yes, read-only | No | No | No |
| SQL endpoint | Yes, read-only | No | No | No |
| File watching | Yes | Limited / version-dependent | No | No |
| Schema inference | Yes | No | No | OpenAPI-driven |
| Best fit | Local JSON datastore API | Simple fake REST API | Rich mock scenarios | Contract-first API mocking |

See [`BENCHMARKS.md`](./BENCHMARKS.md) for comparison notes, benchmark methodology, and reproduction commands.

## CLI examples

```bash
# Keep the default host and only override the port
dirbase ./data --port 5555

# Read-only mode (only GET routes)
dirbase ./data --readonly

# Auth + explicit CORS
dirbase ./data --auth-token secret --cors-origin http://localhost:3000

# Explicit schema file (if not using ./data/schema.xsd)
dirbase ./data --schema ./schema.xsd

# Clone a REST-shaped foreign JSON API into local resource files on cache misses
dirbase ./data --clone-from https://api.example.com/v1 \
  --clone-header 'Authorization=Bearer remote-token'

# Serve a single json-server-style database file
dirbase ./db.json --bind 127.0.0.1:4444
```

Optional local config in the directory where you run `dirbase`:

```bash
cat > dirbase.conf <<'CONF'
--folder ./data
--port 4444
--readonly
CONF

# Uses dirbase.conf automatically
dirbase

# Explicit CLI args override dirbase.conf
dirbase --bind 127.0.0.1:5555
```

## Schema files

`dirbase` supports `schema.json`, `schema.xsd`, and `schema.dbml`.

- `schema.json` is the editable, preferred format.
- `schema.xsd` can declare tables, columns, primary keys, and keyref-backed foreign keys with XML Schema elements.
- `schema.dbml` is still supported for compatibility.
- If multiple schema files exist next to the data source, `schema.json` wins, then `schema.xsd`, then `schema.dbml`.
- `GET /schema` always shows the merged effective schema.
- `POST /schema` writes the merged effective schema back to `schema.json`.
- `PUT /schema` writes a declared schema overlay to `schema.json`.
- `POST /schema/infer` writes a fresh inferred schema snapshot to `schema.json`.

Manual schema files act as overlays on top of inference:

- omitted fields keep their inferred values
- declared `primary_key` overrides inferred primary-key detection
- declared `foreign_keys` override or add relationships by source column
- declared `columns` override inferred type/nullability for those columns only

### JSON example

This example connects `posts.author_ref` to `users.user_id`, even though the names do not follow the default `*_id` convention:

```json
{
  "tables": {
    "users": {
      "primary_key": "user_id"
    },
    "posts": {
      "foreign_keys": {
        "author_ref": {
          "target_table": "users",
          "target_column": "user_id"
        }
      }
    }
  }
}
```

### XSD example

The same relationship can be declared with XML Schema `key` and `keyref` constraints:

```xml
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
  <xs:element name="users">
    <xs:complexType>
      <xs:sequence>
        <xs:element name="user_id" type="xs:int"/>
        <xs:element name="name" type="xs:string" minOccurs="0"/>
      </xs:sequence>
    </xs:complexType>
    <xs:key name="users_pk">
      <xs:selector xpath="."/>
      <xs:field xpath="user_id"/>
    </xs:key>
  </xs:element>

  <xs:element name="posts">
    <xs:complexType>
      <xs:sequence>
        <xs:element name="id" type="xs:int"/>
        <xs:element name="author_ref" type="xs:int"/>
      </xs:sequence>
    </xs:complexType>
    <xs:keyref name="posts_author_ref_fk" refer="users_pk">
      <xs:selector xpath="."/>
      <xs:field xpath="author_ref"/>
    </xs:keyref>
  </xs:element>
</xs:schema>
```

### DBML example

The same relationship can be declared in DBML:

```dbml
Table users {
  user_id int [pk]
  name varchar
}

Table posts {
  id int [pk]
  author_ref int
  title varchar
}

Ref: posts.author_ref > users.user_id
```

With any schema format:

- `GET /posts?embed=author_ref` replaces the foreign-key value with the matching user row
- `GET /users/1` resolves against `user_id` when that is the declared primary key
- `POST /schema` exports a complete `schema.json` snapshot with inferred columns plus declared PK/FK overrides

## Optional Bun package pipeline (Rust + esbuild)

This repository now contains a Bun-powered package wrapper in [`js/`](./js) that bundles a tiny CLI launcher with **esbuild** and ships the compiled Rust binary.

### Build the package locally

```bash
cd js
bun install
bun run build
bun pm pack
```

`bun run build` performs three steps:

1. bundle `src/index.ts` and `src/cli.ts` using esbuild,
2. compile Rust in release mode,
3. copy the resulting `dirbase` binary into `js/bin/` so the package can execute it.

### Publish pipeline

A GitHub Actions workflow is provided at `.github/workflows/rust-to-bun.yml`.

- Trigger: pushing tags matching `bun-v*` (or manual `workflow_dispatch`).
- Toolchain: Rust stable + latest stable Bun.
- Steps: build native binaries on Linux, macOS, and Windows, bundle the JS launcher, then publish one package containing all prebuilt binaries with Bun.
- Secret required: `NPM_TOKEN`.

Once published, users can run:

```bash
bunx --bun dirbase ./data --bind 127.0.0.1:4444
```

## Notes

- Resource names are restricted to letters, numbers, `_`, and `-`.
- `resources`, `schema`, `graphql`, `sql`, `events`, `healthz`, `readyz`, `metrics`, and `openapi` are reserved route names. A file named `openapi.json` is hidden because it maps to the reserved `openapi` resource name.
- Item-level endpoints (`/{resource}/{id}`) expect array-based resources (`[{"id": ...}, ...]`).
- Object resources support `GET /{resource}`, `PUT /{resource}`, and `PATCH /{resource}`.
- Invalid JSON in a file returns a 500 with an error payload.
- See [`docs/security.md`](./docs/security.md) before exposing a server beyond loopback.

## Rust toolchain and formatting

This repo pins the Rust toolchain in `rust-toolchain.toml` and includes `rustfmt` + `clippy` as required components.

### One-time local setup

```bash
git config core.hooksPath .githooks
```

This enables the repository's `pre-commit` hook, which runs `cargo fmt --all` automatically before every commit (and stages formatting changes).

### Editor / Codex format-on-save

Workspace settings are provided in `.vscode/settings.json` to enable format-on-save for Rust via rust-analyzer + rustfmt.

If your editor uses different settings, configure it to run `cargo fmt --all` on save.

## Development checks

The standard local task aliases are documented in [`docs/development.md`](./docs/development.md). From the repository root:

```bash
bun run dev
bun run test
bun run lint
bun run format:check
bun run build
bun run verify
bun run hygiene
```

Before committing or opening a PR, always run linting and tests:

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features -- --test-threads=1
bash scripts/run_repo_tests.sh
```

Canonical test commands:

```bash
cargo test -- --test-threads=1

cd ui
bun run test
bun run test:coverage
bun run test:e2e
bun run test:e2e:ui

cd ../js
bun test
```

From the repository root, use the root package scripts to run the UI checks without changing folders:

```bash
bun run test:ui
bun run test:e2e
bun run playwright
bun run playwright:ui
```

`bun run playwright` and `bun run playwright:ui` open Playwright UI mode in the browser and use the same fixture-backed `dirbase` server as the headless E2E suite.

Do not use `cd ui && bun test` in this repository. That invokes Bun's test runner instead of Vitest, bypasses the `jsdom` setup in [`ui/vitest.config.ts`](./ui/vitest.config.ts), and produces false failures around globals such as `vi.stubGlobal`, `document`, and `EventSource`.

The overview UI bundle is generated, not committed. `build.rs` runs `bun install --frozen-lockfile` (when `ui/node_modules` is missing) and `bun run build` in `ui/`, writes `overview.js` and `overview.css` to Cargo's `OUT_DIR`, and the server embeds them. Cargo reruns it when `ui/` sources, `package.json`, `bun.lock` or the build config change. A standalone `cd ui && bun run build` writes the same bundle to the ignored `ui/dist/` for inspection.

### Coverage

Coverage is reported separately from the fast PR test commands so it can guide test expansion without making local iteration slower.

```bash
cargo llvm-cov --all-features --summary-only -- --test-threads=1
cargo llvm-cov --all-features --lcov --output-path target/llvm-cov/lcov.info -- --test-threads=1

cd ui
bun run test:coverage
```

## Benchmarking against typicode/json-server

A reproducible benchmark script is available at [`scripts/benchmark_vs_json_server.sh`](./scripts/benchmark_vs_json_server.sh).

- Comparison guide and methodology: [`BENCHMARKS.md`](./BENCHMARKS.md)
- Usage and methodology: [`benchmarks/README.md`](./benchmarks/README.md)
- Historical measurements: [`benchmarks/results/benchmark-report-20260416-132545.md`](./benchmarks/results/benchmark-report-20260416-132545.md) (dated snapshot; fresh run results are generated artifacts)
