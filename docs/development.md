# Development

This repository contains a Rust server, a Bun-built React overview UI, and a Bun package wrapper for npm distribution.

## Setup

Install Rust from `rust-toolchain.toml` and the latest stable Bun.

```bash
bun install --cwd ui --frozen-lockfile
bun install --cwd js --frozen-lockfile
```

Cargo commands require Bun: `build.rs` builds the embedded overview UI from `ui/` on every build that needs it and fails with instructions when Bun is missing.

## Daily Development

```bash
bun run dev
```

This starts `cargo run -- ./examples/school --bind 127.0.0.1:4444`.

For focused work, prefer the native command for the area you are changing:

```bash
cargo test -- --test-threads=1
cargo test --test api_contracts -- --test-threads=1
cargo test --test storage_reliability -- --test-threads=1
bun run --cwd ui test
bun run --cwd js test
```

## Standard Project Commands

```bash
bun run test
bun run lint
bun run format
bun run format:check
bun run build
bun run verify
bun run hygiene
```

`bun run verify` runs formatting checks, Rust Clippy, UI typecheck, a Rust build, and `scripts/run_repo_tests.sh`.

## Public Contracts

Compatibility surfaces and maintenance rules are documented in [`contracts.md`](./contracts.md). When a change affects CLI behavior, routes, error responses, OpenAPI, GraphQL, SQL, storage, schema, overview UI workflows, or the JS wrapper, add or update contract coverage before changing internals.

## Security

Runtime exposure, auth, CORS, operational endpoints, browser headers, and npm package integrity are documented in [`security.md`](./security.md). Keep that file current when changing defaults, publish workflows, or HTTP middleware.

## UI Bundle

The Rust server embeds a UI bundle that `build.rs` builds from `ui/` into Cargo's `OUT_DIR`; nothing generated is committed. Cargo rebuilds it whenever UI sources, `ui/package.json`, `ui/bun.lock` or the build config change, so dependency updates need no manual bundle refresh.

`bun run build:ui` builds the same bundle standalone into the ignored `ui/dist/` (plus `ui/src/tailwind.generated.css`), which the e2e suite and local inspection use.

## Full Verification

Use this before opening a PR that touches multiple areas:

```bash
git status --short
bun run format:check
bun run lint
bun run test
bun run build
bun run verify
```

`scripts/run_repo_tests.sh` is the canonical CI-style local test script. It runs Rust tests, validates the test matrix, typechecks UI, runs UI unit tests, UI coverage, Playwright E2E, and JS wrapper tests.

If Playwright browsers are missing locally, install Chromium with:

```bash
cd ui
bunx playwright install --with-deps chromium
```

Do not use `cd ui && bun test`; that invokes Bun's test runner instead of Vitest.

## Repo Hygiene

Run the reporting-only hygiene check when generated files may have been created:

```bash
bun run hygiene
```

It reports dirty status, untracked files, upstream configuration, ahead/behind state, generated directories that are accidentally tracked, and local-only ignore coverage.

Ignored local outputs include `target/`, `data/`, `requests.log`, `node_modules/`, `js/dist/`, `js/bin/`, UI coverage and Playwright reports, and benchmark work/results outputs. `ui/dist/` and `ui/src/tailwind.generated.css` are generated and ignored.

## Benchmark Summaries

Run the benchmark with the default comparison settings:

```bash
bash scripts/benchmark_vs_json_server.sh
```

Print a compact summary of the latest benchmark output:

```bash
python3 scripts/summarize_benchmark_result.py
```

## Release And Publish

There is no local root release command. The npm package publish flow is handled by `.github/workflows/rust-to-bun.yml`.

- Tags matching `bun-v*` or manual `workflow_dispatch` trigger the workflow.
- The workflow builds platform Rust binaries, bundles the JS launcher, downloads the binaries into `js/bin`, and runs `bun publish`.
- Publishing requires the `NPM_TOKEN` GitHub Actions secret.

## Troubleshooting

- If `bun run --cwd ui test:e2e` fails because Chromium is unavailable, run `cd ui && bunx playwright install --with-deps chromium`.
- If a Cargo build fails with "Bun is required to build dirbase", install Bun and rerun; the overview UI is built from source on every Cargo build.
- If `bun run hygiene` reports missing upstream, set one with `git push --set-upstream origin <branch>` after confirming the branch should be published.
