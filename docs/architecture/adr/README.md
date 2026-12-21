# Architecture Decision Records

ADRs capture decisions that are costly to reverse. Format: MADR-lite (Status, Context, Decision, Consequences, Alternatives considered). Requirement tokens (R12.1, D2, NFR-3) refer to [requirements](../../product/requirements.md); `TS-§n` refers to [tech-stack](../tech-stack.md).

## Index

| # | Title | Status |
|---|---|---|
| [0001](0001-record-architecture-decisions.md) | Record architecture decisions | Accepted |
| [0002](0002-tauri-svelte-rust-stack.md) | Tauri 2, Svelte 5, Rust, SQLite stack | Accepted (budgets are proposals until Fase 0) |
| [0003](0003-no-bundled-browser-cdp-first.md) | No bundled browser, CDP first | Accepted |
| [0004](0004-driver-port-cdp-and-webdriver.md) | Driver port with CDP and WebDriver adapters | Accepted |
| [0005](0005-text-workspace-and-sqlite-split.md) | Storage split: text workspace and SQLite | Accepted |
| [0006](0006-recorder-by-injection.md) | Recorder by injection over CDP | Accepted |
| [0007](0007-multi-locator-and-healing.md) | Multi-locator elements and confirm-to-heal | Accepted |
| [0008](0008-one-engine-gui-and-cli.md) | One engine for GUI and CLI | Accepted |
| [0009](0009-webview-idle-memory-budget.md) | WebView2 idle memory against R12.3 | Accepted |
| [0010](0010-yaml-crate.md) | YAML crate: `serde-saphyr` | Accepted |
| [0011](0011-ipc-types-ts-rs.md) | IPC types generated with ts-rs | Accepted |
| [0012](0012-edit-commands-in-core.md) | Edit commands live in `noj-core` | Accepted |
| [0013](0013-engine-driver-dispatch-and-attach.md) | Engine driver dispatch, attach-only browser and evidence in the event stream | Accepted |
| [0014](0014-browser-launch-profiles-and-process-lifetime.md) | Browser launch, profiles and process lifetime | Accepted |
| [0015](0015-run-recording-and-history-store.md) | Run recording and history store | Accepted |
| [0016](0016-updater-from-rust-no-ui-network.md) | Updater runs in Rust; the UI gets no network permission | Accepted |
| [0017](0017-mobile-testing-adb-cdp-and-appium-webdriver.md) | Mobile testing via ADB-forwarded CDP (web) and loopback Appium WebDriver (native) | Proposed |

## Status values

- **Proposed**: direction chosen, a named gate is still open.
- **Accepted**: in force; changes need a superseding ADR.
- **Superseded by NNNN** / **Deprecated**: kept for history, never deleted.

## Adding an ADR

1. Copy the section layout of any existing ADR; name the file `NNNN-kebab-title.md` with the next free number.
2. Keep it 30-80 lines. Link to requirements by token instead of restating them.
3. Add a row to the index above.
4. Never edit an Accepted ADR's decision; write a new ADR and mark the old one `Superseded by NNNN`. Status flips of Proposed ADRs are edits to the Status line plus a dated note.
5. ADRs carry no work status; progress lives in the [epic breakdown](../../planning/epic-breakdown.md).
