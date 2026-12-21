# 0005. Storage split: text workspace and SQLite

## Status

- Storage split (D3) and SQLite through `rusqlite`: **Accepted**.
- YAML crate: **Accepted** (2026-12-16), `serde-saphyr`, see [ADR-0010](0010-yaml-crate.md).

## Context

D3: a workspace is a folder of human-readable text that diffs cleanly in Git, and SQLite holds run history. Tests, elements, suites, environments, and data are authored by people and shared by Git, with no server (R1). Run history, step results, artifact index, recorder drafts, and locator health need querying, filtering, and retention (R9, R3.7, R16.4) but must never be the source of truth. The app is offline and installs per user (R17). `serde_yaml` is archived and deprecated on crates.io, so the YAML library must sit behind `noj-store`.

## Decision

- **Workspace files** are the source of truth: `noj-test.workspace.yml`, `tests/`, `elements/`, `suites/`, `environments/`, `data/` (R1.1). YAML with a `schemaVersion` field and stable key order (struct declaration order, ordered maps).
- **Atomic writes**: temp file in the same folder, flush, rename over the target (R1.3). A newer `schemaVersion` opens read-only with an explanation (R1.4). Outside changes are detected by watcher and content hash; unsaved edits are never overwritten silently (R1.5).
- **No secrets in the workspace**; secret values live in the OS credential store and files hold only names (R1.6, R7.5).
- **SQLite** (`rusqlite`, `bundled`) holds runs, step results, artifact index, recorder drafts, and locator health. WAL, `foreign_keys = ON`, `busy_timeout`. Forward-only numbered SQL migrations, tracked by `PRAGMA user_version`, one transaction at open.
- **Location**: workspace-local, git-ignored `.noj-test/` holds the database and artifacts (R9.4). Retention deletes old runs and artifacts (default keep last 50, proposal).
- Losing the database loses history, drafts, and locator health only; never a test (D3, NFR-5). A failed migration leaves the file untouched and offers an explicit reset.
- `noj-store` owns both persistence paths; `noj-core` and `noj-engine` see ports. Conventions: [database standards](../../engineering/database-standards.md).

## Consequences

- Positive: Git-friendly sharing with no server; history queries and retention are cheap; corruption of the database cannot touch tests.
- Two persistence mechanisms to test; integration tests cover both.
- A recorder draft lives in SQLite first, and a test file appears only after the user names and confirms it (R3.7); a lost database loses an unsaved draft.
- Key order and number formatting must be byte-stable; Fase 0 round-trip tests gate the YAML crate choice.
- GUI and CLI may open the same database; WAL and `busy_timeout` cover it, and a lock that outlasts the timeout is a reported error.

## Alternatives considered

- **Everything in SQLite**: breaks Git diffing and review (D3).
- **JSON workspace files**: no comments, noisier diffs for hand edits; YAML preferred for authoring.
- **TOML**: weak for deeply nested step lists.
- **Custom DSL file format**: parser and tooling cost with no benefit over YAML.
- **History in files**: poor querying and retention at volume (R9.3).
- **Embedded KV store (sled, redb)**: no ad-hoc queries; SQLite is the locked choice.
- **Database in app data instead of the workspace**: history would not follow the workspace folder; revisit if `.noj-test/` proves awkward on synced or read-only folders.
