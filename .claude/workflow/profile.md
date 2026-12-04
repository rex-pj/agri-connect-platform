# Workflow profile: Agri-Connect

The project layer of the dev-workflow plugin. Every dev-workflow skill reads this file first and never guesses what it leaves out.

## Stacks

- rust-axum (Rust, Axum, Sea-ORM, PostgreSQL + PostGIS, Tera templates, Alpine.js)
- svelte-islands (no pack yet): `backend/islands`, built into the committed `static/js/islands.js`
- react-zmp (no pack yet): `zalo-mini-app/`, a JSON API client

## Docs

- `CLAUDE.md` (root): vision, layout, architecture, general rules, and the table of where the rest lives
- the nested `CLAUDE.md` of every folder the task touches: `backend/`, `backend/crates/application/`, `backend/crates/infrastructure/`, `backend/crates/web/`
- `docs/api.md` for any JSON API change; `deploy/README.md` for deployment or database roles

## Pre-checks

| Name | Command | Failure means |
| --- | --- | --- |
| Postgres alive | `timeout 3 bash -c 'echo > /dev/tcp/127.0.0.1/5432'` | Local Postgres is down; it often crashes after the machine sleeps. Ask the user to restart it; do not debug code. |

## Verify

Mirrors `.github/workflows/ci.yml`. Commands are for Git Bash.

| # | Name | Command | Working dir | When |
| --- | --- | --- | --- | --- |
| 1 | Format | `cargo fmt --all --check` | `backend` | always |
| 2 | Lint | `cargo clippy --workspace --all-targets -- -D warnings` | `backend` | always |
| 3 | Tests incl. database | `TEST_DATABASE_URL="${TEST_DATABASE_URL:-postgres://postgres:postgres@localhost:5432/postgres}" cargo test --workspace -- --include-ignored` | `backend` | always |
| 4 | Islands bundle up to date | `[ -d node_modules ] \|\| npm ci; npm run build && git diff --exit-code -- ../crates/web/static/js/islands.js` | `backend/islands` | `backend/islands/**`, `backend/crates/web/static/js/islands.js` |
| 5 | Mini App builds | `[ -d node_modules ] \|\| npm ci; npm run build` | `zalo-mini-app` | `zalo-mini-app/**` |
| 6 | Deploy scripts | `shellcheck deploy/remote-deploy.sh deploy/backup/agri-backup.sh deploy/db-init/01-app-role.sh` (skip, saying so, when shellcheck is not installed) | repo root | `deploy/**` |

## Tests

- **Where:** unit tests in `#[cfg(test)]` modules beside the code; integration and convention tests in `backend/crates/tests/tests/it/`, one binary, each file a module declared in `it/main.rs` (a convention test fails on a file not declared).
- **Run one:** `TEST_DATABASE_URL=… cargo test -p integration-tests --test it <module>:: -- --include-ignored` (in `backend`); a unit test: `cargo test -p <crate> <name>`.
- **Traceability name:** `tc_<n>_<what>`, inside the `it/` module of the area under test.
- **Fixtures:** database tests are `#[ignore]`d and each copies its own database from a template; tests start from the demo catalogue (`Env`, `DemoDataRepository::load_catalogue`); a test placing something in a ward calls `load_admin_units`; bcrypt runs at `BcryptPasswordHasher::MIN_COST`; one shared `Views` (`integration_tests::views`).

## App

- **Start:** `cargo run --bin agri-connect` in `backend` (needs `backend/.env`: `DATABASE_URL`, a 32-byte `JWT_SECRET`).
- **URL:** http://localhost:5173
- **Data:** the small demo set from `/setup/seed` (an admin with `system.demo.manage`); at volume: `DEMO_ACCOUNT_PASSWORD=… cargo run --bin agri-connect -- demo-data` (development only). Demo provider and partner accounts sign in with `DEMO_ACCOUNT_PASSWORD`.
- **Widths:** 360 px (low-end Android, the primary user) and 1280 px.

## Audit

`PSQL` is `/d/Installations/Development/PostgreSQL/18/bin/psql` (not on PATH). Read-only SQL runs as `PGOPTIONS='-c default_transaction_read_only=on' "$PSQL" "<url>" -c "<SELECT …>"`, the URL read from `backend/.env` (`DATABASE_URL`) and never printed.

| Kind | Tools and commands | Data | Last numbers / notes |
| --- | --- | --- | --- |
| security | `cargo audit` (in `backend`; ignores in `backend/.cargo/audit.toml`); `npm audit --omit=dev` in `backend/islands` and `zalo-mini-app`; `cargo deny check` (in `backend`, config `backend/deny.toml`); `gitleaks git --log-opts="--all" --redact .` (repo root; `gitleaks` from winget, or `$LOCALAPPDATA/Microsoft/WinGet/Packages/Gitleaks.Gitleaks_*/gitleaks.exe` before a new shell); no local dynamic scanner: OWASP ZAP baseline is left to a future CI job (`zaproxy/action-baseline` on the GitHub runner, which has Docker), so report it as "not run locally, by choice"; the local dynamic checks are requests to `http://localhost:5173` and the existing header / cookie / origin tests; production read-only: `curl -sI https://viecvuon.com/` and `curl -sI https://viecvuon.com/login` for the headers | the local app with the small demo set | |
| logic | read-only `PSQL` as above | the local database (`DATABASE_URL`) with the demo data at volume loaded (`demo-data`, see **App**); ask the user before loading it | |
| ux | routes from `backend/crates/web/src/routes.rs` (`ROUTES`); `it/ux_markup.rs` for level A | the small demo set, every feature on | |
| code | no dead-code or unused-dependency tool installed (cargo-machete declined): leftovers by whole-repo grep; `cargo test -p integration-tests --test it conventions::` for the rules already enforced | the repository | |
| perf | `SCALE_PROBE=1 TEST_DATABASE_URL=… cargo test -p integration-tests --test it scale_probe -- --include-ignored --nocapture` (in `backend`, a few minutes); `pg_stat_statements` in production (`deploy/README.md`) | its own generated database | the last run is in `backend/crates/infrastructure/CLAUDE.md`, "Scale": every public read under 0.6 s, the demand report 1 to 3.5 s; a regression is a read 50 % slower or a public read over 1 s |

## Work files

- **Task files:** `docs/work/<slug>/` (git-ignored)
- **Audit reports:** `docs/audits/<date>-<kind>.md` (git-ignored)

## Project checklists

`.claude/workflow/checklists/<name>.md` for `test-design`, `definition-of-done`, `review`, `ux`, `security`, `logic`, `code`.
