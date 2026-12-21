# Database and Storage Standards

noj-test has two stores with different authority (D3): **workspace files** (source of truth, text, Git-friendly) and a **SQLite database** per workspace (run history, step results, artifact index, drafts, locator health). Requirement text: [requirements](../product/requirements.md). Entities, file shapes, and table definitions: [domain model](../architecture/domain-model.md). Code owner: `noj-store`; no SQL and no workspace file IO outside it ([clean architecture](../architecture/clean-architecture.md)).

## 1. What lives where

| Data | Store | Lost if store is deleted? | Source |
|---|---|---|---|
| Tests, elements, suites, environments (names and non-secret values), data files, profiles, workspace settings | Workspace files | n/a (authoritative) | D3, R1.1 |
| Secret values | OS credential store; CLI fallback: environment variables | Re-entered by the user | R1.6, R7.5, R11.5 |
| Runs, run tests, step results, artifact index | SQLite | Yes, history only | D3, R9.1 |
| Artifact files (screenshots, downloads) | `.noj-test/artifacts/` | Yes, history only | R9.4 |
| Recorder drafts | SQLite | Yes, unsaved recordings only | R3.7 |
| Locator health, heal proposals | SQLite | Yes, statistics and pending proposals only | R16.4 |
| Recent-workspaces list, app preferences | Small file in the app data folder | List only | R1.2 |
| Saved browser storage state (login reuse) | Per-run temp folder, deleted with the run | Yes | R18.7 |

Rule: nothing in the database may be required to open, edit, or run a workspace. Deleting `.noj-test/` must never lose a test, element, suite, environment, or data file (NFR-5).

## 2. SQLite conventions

- Engine: SQLite through `rusqlite` with the `bundled` feature, so no system SQLite is needed and behavior is the same on every OS. All access sits behind store ports in `noj-store`.
- **One database file per workspace:** `<workspace>/.noj-test/noj-test.db`, plus its `-wal` and `-shm` files *(proposal)*. The folder is created on first run and holds a `.gitignore` with `*` (R9.4). The GUI and the CLI open the same file (D7).
- Connection pragmas on open, in this order: `journal_mode = WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, `busy_timeout = 5000`. The open check fails if `journal_mode` does not report `wal` (for example on a network share); the store then reports history unavailable with that reason.
- **Writer and readers:** one writer connection owned by a store thread; the engine sends results to it over a bounded channel so a step never waits on disk (R12.4). UI queries and CLI reports use separate read-only connections. Parallel workers (R10.3) share the one writer. A GUI process and a CLI process may both write; a write still blocked after `busy_timeout` is retried once, then fails the run with `DB_LOCKED` and a visible message.
- Naming: tables plural `snake_case`; columns `snake_case`; indexes `idx_<table>_<columns>`; foreign key columns `<entity>_id`.
- Tables are `STRICT`. Primary keys: event-like tables use `id TEXT PRIMARY KEY` holding a ULID generated in code (time-ordered, no coordination); `step_results` uses an integer rowid key for volume. Tables with a natural key use it (`locator_health`).
- Timestamps `*_at` are `TEXT` ISO-8601 UTC with milliseconds (`2026-12-15T10:15:30.123Z`), which sorts lexically. Durations are integer milliseconds in `*_ms`.
- Structured payloads are `TEXT` with `CHECK (json_valid(col))`; booleans `INTEGER CHECK (col IN (0, 1))`; enums `TEXT` with `CHECK (col IN (...))`, except values that new drivers or adapters extend (`runs.browser_name`), which stay unchecked (NFR-10).
- Integrity lives in the database: `NOT NULL` on every required column, `CHECK`, `UNIQUE`, and a foreign key with an explicit `ON DELETE` for every reference.
- **Secrets never stored.** Values are masked before they reach the store channel (`value_masked`, masked `error_json`, masked `diagnostics_json`); a scanner pass over every outgoing row compares against the resolved secret values of the run and fails the write loudly if one is found (R7.5, R9.6).
- Page size, `cache_size`, and `mmap_size` stay at defaults; change them only with a measurement from the reference machine (D11).

## 3. Migrations

- Forward-only SQL files `NNNN_snake_description.sql` in `crates/noj-store/migrations/`, embedded in the binary with `include_str!`. `NNNN` is zero-padded and strictly increasing; a file is never edited after merge.
- The applied version is `PRAGMA user_version`. On open the store applies every file with a number greater than `user_version`, **all in one transaction**, setting `user_version` last. A fresh database is migration `0001` onward, so a new install and an upgrade end in the same schema.
- Data transformation is plain SQL; no code migrations *(proposal)*.
- **Failure handling:** roll back, leave the file untouched, disable history features, and show the error with an explicit **Reset local database** action. No silent data loss and no silent reset. Tests and elements stay editable because they do not depend on the database (D3).
- A `user_version` newer than the app knows (database written by a newer noj-test) is `UNSUPPORTED_SCHEMA_VERSION`: history is read-only or disabled, with an explicit message, mirroring R1.4 for files.
- The CLI treats an unusable database as an infrastructure error (exit 3, R11.3) because reports are built from stored results *(proposal)*.
- Each migration ships with a test that upgrades a fixture database from the previous version and runs `PRAGMA foreign_key_check` and `PRAGMA integrity_check` afterwards.
- Tables arrive with their epics (E07 results, E05 drafts, E12 healing): each epic adds its own numbered file; none creates tables ahead of use.

## 4. Indexing and queries

- Index set is fixed in the [domain model](../architecture/domain-model.md#sqlite-schema). Add another index only with a measured query in the PR description; drop unused ones.
- Index every foreign key column used in joins or cascaded deletes. `step_results(run_test_id, seq)` is a `UNIQUE` constraint and serves both the FK and the timeline order.
- **Parameterized queries only** (`?` or named parameters through `rusqlite`); never build SQL by string concatenation or `format!`. Identifiers come from code constants, not input.
- Multi-row writes run in one transaction; keep transactions short and make no browser, network, or file call inside one. The store thread batches the step results of one RunTest into one transaction per flush (at most every 250 ms or at RunTest end) *(proposal)*; a crash loses at most the last unflushed steps of an unfinished run, which is then marked errored (section 5).
- List queries use keyset pagination (`WHERE (started_at, id) < (?, ?) ORDER BY started_at DESC, id DESC LIMIT ?`), never `OFFSET` on history (R9.3).
- Flakiness rate over the last N runs (R9.7) is one query over `run_tests` by `(test_path, started_at)`; it is not a stored column.
- DB access never runs on the UI thread; Tauri commands call the read connections from the async runtime's blocking pool.

## 5. Integrity, retention, reset

- On open, run `PRAGMA quick_check` when the previous session did not shut down cleanly (flag file in `.noj-test/`); failure follows the migration-failure path.
- **Stale runs:** on open, every run with `status = 'running'` and its `run_tests` still `running` is set to `errored` with `error = 'interrupted'`, so no run stays unfinished (R5.7, NFR-4).
- **Retention (R9.4):** the workspace setting `settings.retention.keepRuns` (default 50 *(proposal)*) keeps that many most recent runs. Pruning runs after a run finishes and at open, off the UI thread, in this order: select run ids beyond the limit; delete those rows in one transaction (`ON DELETE CASCADE` removes `run_tests`, `step_results`, `artifacts`, `heal_proposals`); after commit, delete the files named by the removed `artifacts.rel_path` values and remove empty folders. A file whose row is gone is an orphan and is swept at open by comparing `.noj-test/artifacts/` with the `artifacts` table. A run in `running` state is never pruned.
- `PRAGMA wal_checkpoint(TRUNCATE)` runs after pruning and on clean close; `VACUUM` only from the **Compact history** action, never automatically.
- **Reset local database** deletes `noj-test.db`, `-wal`, `-shm` and recreates the database. Artifact files are deleted with it unless the user keeps them. It is safe because the database holds no source-of-truth data (D3).
- The database and `.noj-test/` are excluded from Git by `.noj-test/.gitignore`, from workspace zip export (R13.4), and from workspace import. Exporting history is done through reports (R9.5), not by copying the file.

## 6. Workspace file standards

| Concern | Convention | Source |
|---|---|---|
| Layout | `noj-test.workspace.yml`, `tests/`, `elements/`, `suites/`, `environments/`, `data/`; one test per file, one file per environment and suite; elements grouped per page or area in one file | R1.1 |
| Format | YAML, UTF-8 without BOM, LF line endings always (avoids Git diffs across OSes) | R1.3, D3 |
| Determinism | Fixed key order per schema, user-named map keys sorted, list order kept, defaults omitted, no volatile fields (no timestamps, no absolute paths); re-saving an unchanged file is byte-identical (golden tests) | R1.3 |
| Schema version | `schemaVersion` first key of every file. Older: migrate forward in memory, write the new version on the next save, after a copy of the whole file to `.noj-test/backup/` *(proposal)*. Newer: open read-only (GUI) and explain why; CLI exits 2; writes fail with `UNSUPPORTED_SCHEMA_VERSION` | R1.4, R11.3 |
| Unknown keys | Preserved on load and save, kept after the known keys of the same map in their original relative order (serialization is struct-driven, so an unknown key does not keep its original position; [ADR-0010](../architecture/adr/0010-yaml-crate.md)) | NFR-10 |
| Atomic write | Write to a temp file in the same folder, `fsync`, then rename over the target (`tempfile::NamedTempFile::persist`, which replaces the target on Windows). Never write in place; never leave a temp file behind on error | R1.3, NFR-5 |
| External edits | A `notify` watcher on the workspace root (excluding `.noj-test/`) debounces events and compares file content hashes; a changed file offers reload; a file with unsaved edits is never overwritten silently, and a conflict prompt keeps the editor copy | R1.5 |
| Own writes | The app records the hash of each file it writes and ignores the matching watcher event | R1.5 |
| Names | File stems restricted to letters, digits, `-`, `_`, space; forbidden characters and Windows reserved names (`CON`, `NUL`, `COM1`) are sanitized; collisions get a numeric suffix; the display name is stored in the file (`name`) | R1.1, R2 |
| Case | Names that differ only by case collide on Windows and macOS, so they are rejected on every OS | NFR-9 |
| Paths | Relative with `/` in files; test calls and data file references are workspace-relative; a reference that leaves the workspace is flagged non-portable | R2.7, R7.4 |
| Identity | Workspace `id` and test `id` (ULID) are written once and survive rename, move, and clone | R1.1, R9.3 |
| Secrets | Names only in files, values never; a save that would write a detected secret value is refused | R1.6, R7.5, R18.13 |
| Lazy load | Opening a workspace reads file names and the header keys (`name`, `tags`) first; step bodies load when a test opens; 500 tests open in under 1 s *(proposal)* | R12.5 |
| Data files | `data/*.csv` (UTF-8, header row) and `data/*.json` (array of objects) are read-only inputs for the app | R7.4, R18.9 |
| Locking | No lock for files: Git and the OS handle concurrent edits and the watcher detects them. The CLI never writes workspace files | D7, R11 |
| Version control | `.noj-test/` is ignored; everything else is meant to be committed | D3, R9.4 |

Decisions behind the storage split and the YAML format: [ADR index](../architecture/adr/README.md). Fase boundaries for when each file kind first ships: [roadmap](../planning/implementation-roadmap.md).
