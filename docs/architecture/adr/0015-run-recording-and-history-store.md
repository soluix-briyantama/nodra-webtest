# 0015. Run recording and history store

## Status

Accepted (2026-12-18).

## Context

E07 S01-S03 records every run in the workspace SQLite, shows a run view with failure evidence and a filterable history (R9.1-R9.3). The writer thread of `noj-store` is single (database-standards §4); the engine must never wait for the database.

## Decision

- `RunObserver` moves to `noj-core::ports`; `noj-engine` adds `TeeObserver` (UI channel plus recorder). No crate edge changes (CA-§8).
- The recorder is a concrete `noj-store` type, `RunRecorder`, built by `OpenWorkspace::start_recording`: an observer whose `on_event` is one unbounded channel send, plus a per-run thread (`noj-run-recorder`) that batches step results into one transaction per 250 ms, on a new attempt and on `Finished`. It writes through a `HistoryWriter`, a cloned sender of the single writer thread. Dropping the workspace therefore waits for a live recorder (bounded: close stops the run first, and a stop requested before the engine handle exists is remembered and applied by `RunClaim::set_handle`). The recorder `Drop` only closes its channel; the thread marks an unfinished run `errored`/`interrupted` by itself.
- A history write failure never aborts a run and is not shown in the UI. After a failed write only the final status is still attempted, so a finished run is not reported as `interrupted`. Screenshot files of a rolled-back batch are removed.
- Screenshots are flat PNG files `.noj-test/artifacts/<run_test_id>-<seq>.png` (20 MiB cap, written with `atomic_write`) with an `artifacts` row; `diagnostics_json` never carries base64. The `FileSystem` port has no `remove_dir`, which flat files do not need. `run_get` rebuilds `screenshotPngBase64` inline from the file; a missing, oversized or hostile `rel_path` becomes the `screenshot` entry of `omitted`.
- History uses keyset paging `(started_at, id) < (?, ?)`, parameterized SQL and a validated filter (status set, UTC millisecond dates). `EXPLAIN QUERY PLAN` tests prove `idx_runs_started_at` and `idx_runs_status_started_at` on 2,000 rows. `delete_run` refuses a `running` run, deletes the row (cascade) in one writer transaction, then removes every file and returns the first failure.
- Stale `running` rows are marked `errored`/`interrupted` when the store opens (E01); the recording starts only after the browser is connected and is skipped when the open workspace is no longer the one the run was started in.
- Migration 0002 adds `step_results` and `artifacts`; a v1 fixture upgrade test checks rows, `foreign_key_check` and `integrity_check`.

## Consequences

- Measured on the release build (Windows, Chrome 159): installer 2.64 MiB (budget 15 MiB); idle working set 26.6 MB (150 MB); keystroke p95 16.9 ms; `test_list` 506 tests p95 154 ms; engine overhead test passes; `history_list` p95 2.8 ms on 127 runs (informational, target 100 ms).
- Proven on the real app: pass, fail (PNG file, screenshot renders under the CSP), retry (two attempts), stop (66 ms), close-during-run (`cancelled`, close took 911 ms), `taskkill /F` (`errored`/`interrupted`), 120 seeded runs paged 50/100/all with no duplicate, UI delete removes the row and its PNG, a running run cannot be deleted, new commands are in the ACL.
- Not built (Fase 2): retention (S04), export (S05), flaky and the screenshot setting (S06). Artifacts accumulate until retention exists. `value_masked` stays NULL until E08, `flaky` stays 0, `Suite` filter has no data until E10.
- The browser version comes from detection, not from CDP.

## Alternatives considered

- Base64 screenshots in SQLite: bloats the database and every `run_get`, rejected.
- Recorder as a trait object in `noj-core`: no second implementation, deferred.
- Recording from the UI channel: loses runs when the window is gone, rejected.
