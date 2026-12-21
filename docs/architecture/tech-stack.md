# Tech Stack

> **Status:** Proposed 2026-12-15. The stack (Tauri 2, Svelte 5, Rust, SQLite) is locked by the product owner; see [ADR-0002](adr/0002-tauri-svelte-rust-stack.md). Every numeric budget is a proposal until the Fase 0 prototype validates it (D11, R12.8).
> Companion to [requirements](../product/requirements.md) and [project overview](../product/project-overview.md). Requirement tokens (R12.1, D2, NFR-2) are defined there; `TS-§n` refers to a section of this document.

---

## TS-§1. Decision Summary

| Area | Choice | Short reason | ADR |
|---|---|---|---|
| Desktop shell | Tauri 2 | System WebView, no bundled Chromium; installer and memory budgets (R12.1, R12.3) | [0002](adr/0002-tauri-svelte-rust-stack.md) |
| UI | Svelte 5 (runes) + TypeScript + Vite | Small runtime, fine-grained reactivity for a 1,000-step table (R12.5) | [0002](adr/0002-tauri-svelte-rust-stack.md) |
| Core language | Rust (one Cargo workspace) | No GC pauses, one native binary for GUI and CLI (D7) | [0002](adr/0002-tauri-svelte-rust-stack.md) |
| Async runtime | tokio | One runtime for CDP sockets, process control, parallel workers (R10.3) | [0002](adr/0002-tauri-svelte-rust-stack.md) |
| Browser control | Own CDP client on `tokio-tungstenite` | Small surface, no generated protocol crate; Chrome and Edge only (D1, D2) | [0003](adr/0003-no-bundled-browser-cdp-first.md), [0004](adr/0004-driver-port-cdp-and-webdriver.md) |
| Firefox and Safari | `thirtyfour` (W3C WebDriver), Fase 3 | Second adapter behind the same port (R6.5) | [0004](adr/0004-driver-port-cdp-and-webdriver.md) |
| Run history | SQLite via `rusqlite` | Queryable history, drafts, locator health (D3, R9) | [0005](adr/0005-text-workspace-and-sqlite-split.md) |
| Workspace files | YAML via a serde YAML crate (TS-§7) | Readable, diffable, stable key order (D3, R1.3) | [0005](adr/0005-text-workspace-and-sqlite-split.md) |
| Recorder | Script injected over CDP, binding back | No extension (D6, R3.1) | [0006](adr/0006-recorder-by-injection.md) |
| Targeting | Ranked multi-locator elements, confirm-to-heal | Survives UI change without hand edits (D5, R4, R16) | [0007](adr/0007-multi-locator-and-healing.md) |
| Script step | `rquickjs` (QuickJS), Fase 4 | Sandbox with memory and time limits (R14) | TS-§8 |
| Secrets | `keyring` crate, OS credential store | Never in workspace files (R1.6, R7.5) | TS-§9 |
| Engine reuse | One engine crate for GUI and CLI | Identical results (D7, R11.2) | [0008](adr/0008-one-engine-gui-and-cli.md) |
| Distribution | Tauri bundler, per-user NSIS plus portable build | No admin rights (R17.1) | TS-§2 |

---

## TS-§2. Desktop Shell: Tauri 2

| Need | Approach |
|---|---|
| Window, menu, file dialogs, IPC | Tauri 2 core; `src-tauri` is a thin host that exposes IPC commands and forwards engine events (D7) |
| Rendering | OS WebView: WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux |
| Installer | Tauri bundler, NSIS in per-user mode (no admin, R17.1); portable build from the same binary |
| Signing, SBOM | Authenticode on Windows, notarization on macOS (R17.2); one SBOM per release covering Cargo and npm trees |
| IPC permissions | Tauri 2 capability files list only the commands the UI needs; no shell or filesystem plugin exposed to the WebView |
| Headless | `noj-cli` never links `tauri` (R11.4, [ADR-0008](adr/0008-one-engine-gui-and-cli.md)) |

Points the prototype SHALL settle (R12.8):

1. **WebView2 availability.** Windows 11 ships WebView2; Windows 10 22H2 may not. The default Tauri installer downloads a bootstrapper, which breaks the offline expectation (NFR-3); embedding the bootstrapper or the fixed runtime costs installer size against R12.1. Measure all three options.
2. **Per-user install.** Confirm the NSIS per-user mode installs WebView2 handling without elevation, or document the fallback.
3. **Three WebViews.** WebKitGTK and WKWebView differ from WebView2 in CSS and API support. Windows is first (NFR-9); the UI avoids features without cross-engine support and is checked on macOS and Linux before those platforms ship.

---

## TS-§3. UI: Svelte 5 with Runes

| Need | Choice |
|---|---|
| Framework | Svelte 5, runes only (`$state`, `$derived`, `$effect`, `$props`); no legacy `$:` or stores for new code |
| Language | TypeScript, `strict` |
| Build | Vite with the Svelte plugin; plain Svelte SPA, no SvelteKit routing or SSR |
| Step table | Own component with row virtualization; keyboard reordering and move up/down commands (R2.3, R2.4) |
| Undo and redo | Command stack in the UI over the core's edit commands (R2.3) |
| Accessibility | WCAG 2.2 AA for core flows (NFR-8); semantic table, focus management, non-drag alternatives |
| IPC types | `ts-rs` 12 on the DTOs in `src-tauri`; `ErrorCode` via the optional `ts` feature of `noj-core`; generated files committed in `ui/src/lib/ipc/generated/` and checked for drift in CI ([ADR-0011](adr/0011-ipc-types-ts-rs.md)) |

Rules:

1. The UI holds view state only. Test files, run state, and validation live in Rust; the UI calls commands and renders events.
2. Large lists (history, steps, 1,000-step tests) are virtualized to meet keystroke p95 < 100 ms (R12.5).
3. Anything not needed for first paint loads on first use, to protect cold start (R12.2).

---

## TS-§4. Async Runtime: tokio

| Need | Use |
|---|---|
| CDP and WebDriver I/O | tokio tasks and channels |
| Browser process control | `tokio::process`; Windows Job Object so children die with the engine (R6.4, NFR-4) |
| Timeouts and cancellation | `tokio::time::timeout` and a cancellation token on every driver call; a hung call ends at its timeout (R5.7); stop ends the session within 2 s (R5.4) |
| Parallel tests | One task per worker, bounded by the memory-aware worker count (R10.3, R12.6) |
| Blocking work | `rusqlite` and file IO run on `spawn_blocking` or a dedicated writer thread, never on the async executor |

The engine owns the runtime. Tauri's runtime and the CLI's `#[tokio::main]` both hand the engine a handle; `noj-core` has no async and no IO (clean separation, see [clean architecture](clean-architecture.md)).

---

## TS-§5. CDP: `tokio-tungstenite` over `chromiumoxide`

Decision: implement a small CDP client in `noj-driver` on `tokio-tungstenite` plus `serde_json`. Do not depend on `chromiumoxide`.

| Criterion | Own client | `chromiumoxide` |
|---|---|---|
| Binary and compile cost | Only the methods used (roughly 40-60) | Generated types for the whole protocol; larger binary, slower builds (R12.1) |
| Protocol drift | We pin the methods we use; browser updates cannot break unused domains | Generated code lags or leads the installed browser |
| Control of launch, flags, user data dir, process tree | Full (R6.2, R6.4) | Own launcher; still needs overrides |
| Session, target, and iframe handling | Written for our model (`Target.setAutoAttach` with flattened sessions) | Built in, shaped for its own page API |
| Behind the port | Yes | The `BrowserDriver` port ([ADR-0004](adr/0004-driver-port-cdp-and-webdriver.md)) hides it either way, so its page abstraction gives little |
| Maintenance burden | Ours | Third party |

Method families used (names are CDP methods; confirm against the protocol viewer before coding): `Target` (attach, auto-attach, create, close), `Page` (navigate, lifecycle, screenshot, `addScriptToEvaluateOnNewDocument`, dialogs, file chooser), `Runtime` (evaluate, call function, `addBinding`), `DOM` and `Input` (dispatch mouse and key events), `Network` and `Log` (failure evidence for R5.3), `Emulation` (viewport, locale, timezone, geolocation, R6.3), `Browser` (permissions, downloads, R6.3, R18.6).

Launch mechanics (Proposed, prototype validates): start the browser with `--remote-debugging-port=0` and a noj-test-owned user data directory, read the `DevToolsActivePort` file for the port, then connect to the browser WebSocket endpoint. A debugging pipe is not used; Windows handle inheritance makes it harder to keep portable.

Re-evaluate `chromiumoxide` if the own client grows past the methods the port needs or the prototype shows a maintenance cost the size win does not justify.

---

## TS-§6. WebDriver: `thirtyfour` (Fase 3)

| Need | Choice |
|---|---|
| Protocol | W3C WebDriver over HTTP via `thirtyfour` (tokio based) |
| Drivers | The browser's own driver found on the machine (geckodriver, safaridriver); noj-test never downloads one (D1, R6.5) |
| Missing driver | Clear message with where to get it (R6.5) |
| Safari | In or out of scope per OP-4 |
| Capability gaps | Classic WebDriver offers no console or network capture; the adapter reports a capability set, and the engine omits that evidence from failure captures instead of faking it ([ADR-0004](adr/0004-driver-port-cdp-and-webdriver.md)) |

`thirtyfour` is confined to the `webdriver` module of `noj-driver` behind a Cargo feature, so Fase 1A builds do not pay for it. Chrome and Edge never use this adapter (D2).

---

## TS-§7. Storage: `rusqlite` and YAML

### SQLite

| Need | Choice |
|---|---|
| Binding | `rusqlite` with the `bundled` feature: SQLite compiled into the binary, same version on every OS, no system library |
| Mode | WAL, `foreign_keys = ON`, `busy_timeout`; the GUI and CLI may open the same file |
| Contents | Runs, step results, artifact index, recorder drafts, locator health (D3, R3.7, R9.1, R16.4) |
| Migrations | Forward-only numbered SQL files, tracked by `PRAGMA user_version`, applied in one transaction at open |
| Threading | One writer thread owning a connection; readers on short-lived connections via `spawn_blocking` |
| Loss | Losing the file loses history only, never tests (D3, NFR-5) |

Conventions live in [database standards](../engineering/database-standards.md).

### Workspace files

| Need | Choice |
|---|---|
| Format | YAML (`*.yml`, R1.1), `schemaVersion` on every file (R1.3) |
| Serialization | `serde` with a YAML serde crate; structs serialize in declaration order, maps use an ordered map (`IndexMap` or `BTreeMap`) so key order is stable and Git diffs stay clean |
| Atomic write | Write to a temp file in the same folder, flush, then rename over the target (R1.3); `std::fs::rename` replaces an existing file on all three platforms |
| Change detection | A file watcher (`notify`) plus content hash before write, so outside edits are detected and unsaved edits are never overwritten silently (R1.5) |
| Newer schema | Open read-only with an explanation (R1.4) |

Crate decision. `serde_yaml` is archived and deprecated, so the workspace uses `serde-saphyr` 3.1 (block style, 2-space indent), hidden behind `noj-store`'s `yaml` module. It passed the four tests (byte-identical round-trip, stable key order, line and column in parse errors, LF/2-space/single trailing newline output). Unknown keys ride in a `serde_json::Map` and are written after the known keys. See [ADR-0010](adr/0010-yaml-crate.md).

---

## TS-§8. Scripting: `rquickjs` (Fase 4)

| Need | Approach |
|---|---|
| Engine | `rquickjs` binding to QuickJS, embedded in `noj-engine` behind a Cargo feature (R14.1) |
| Sandbox | No filesystem, network, or process APIs; only the noj-test API (`page.evaluate`, variable get and set, logging, assertions) (R14.2) |
| Limits | Memory limit and an interrupt handler for time limit; exceeding either fails the step with a clear error (R14.3) |
| Page access | `page.evaluate` goes through the `BrowserDriver` port, so scripts run on both adapters |
| Trust | A workspace containing scripts opens in restricted mode until trusted (R14.4, NFR-7) |

Nothing in Fase 1A to 3 depends on a JS engine; the feature flag keeps QuickJS out of earlier installers (R12.1).

---

## TS-§9. Secrets: `keyring`

| Need | Approach |
|---|---|
| Store | `keyring` crate: Windows Credential Manager, macOS Keychain, Secret Service on Linux (R7.5) |
| Reference | A secret variable is named in workspace files; the value lives only in the store (R1.6) |
| Masking | A single masking filter in `noj-engine` applied to logs, step results, reports, and artifact text before they leave the engine (R7.5, R9.6) |
| No store available | `noj-cli` reads secrets from environment variables (R11.5); the GUI shows a clear error |
| Login state | Saved browser storage state from R18.7 is treated as a secret and kept in the per-run temp folder, never the workspace |

Ships in Fase 1B with the recorder, because the recorder needs a placeholder for password fields (R3.6). Until then Fase 1A tests contain no secrets (R1.6).

---

## TS-§10. Supporting Crates

| Need | Choice |
|---|---|
| Serialization | `serde`, `serde_json` (CDP messages, JSON report) |
| CLI parsing | `clap` (R11.1) |
| Errors | `thiserror` in libraries, `anyhow` only at binaries |
| Logging | `tracing`; secret masking applied at the sink (TS-§9) |
| Reports | HTML report is one self-contained file built from an embedded template; JUnit XML written with a small XML writer (R9.5) |
| Data files | `csv` crate for CSV rows (R7.4, R18.9) |
| Lint and supply chain | `cargo clippy`, `cargo deny` for licenses and advisories; `npm audit` for the UI tree |

Each crate beyond TS-§2 to TS-§9 needs a justification in its PR; the dependency count is part of the size budget (R12.1).

---

## TS-§11. Budgets from R12

| ID | Target (proposal) | Main levers |
|---|---|---|
| R12.1 | Installer <= 15 MB | System WebView, no bundled browser (D1), release profile with `lto`, `opt-level = "s"`, `strip`, `panic = "abort"` in release; scripting and WebDriver behind features; no generated CDP crate (TS-§5) |
| R12.2 | Cold start < 2 s | Lazy-load UI routes, open the workspace index lazily, SQLite opened off the main path |
| R12.3 | Idle <= 150 MB, 500-test workspace, excluding browser | Test bodies parsed on demand, list holds names and metadata only; virtualized lists |
| R12.4 | Engine overhead <= 20 ms p95 per step | No per-step allocation churn, one CDP round trip per action where possible, locator resolved by one injected call (ADR-0007) |
| R12.5 | Open 500 tests < 1 s; 1,000-step keystroke p95 < 100 ms | Parallel directory scan, lazy parse, virtualized step table |
| R12.6 | Worker count capped by free memory, 400 MB per browser | Memory probe at run start; UI states when the count is lowered |
| R12.7 | Windows 10 22H2 and 11 first, 100-200% scaling | Tauri 2 on WebView2; macOS and Linux from the same code |
| R12.8 | Prototype sign-off | Fase 0: measure R12.1-R12.5, plus CDP launch, injection, and click on Chrome and Edge |

If a budget is missed, the Fase 0 sign-off records the measured value and the owner decides to change the number or the design; the stack is not silently relaxed.

---

## TS-§12. Rejected Alternatives

| Alternative | Rejected because |
|---|---|
| **Electron** | Ships a full Chromium plus Node (typically well over 80 MB installed and a high idle footprint), which cannot meet R12.1 and R12.3; the user already has a browser (D1) |
| **Java / Eclipse (Katalon-style)** | The problem noj-test exists to remove: large install, JVM memory, slow start, account tie-in |
| **Bundled Playwright (Node plus browser builds)** | Adds a runtime and downloaded browser binaries, violating D1 and R12.1; ties us to its browser versions instead of the user's Chrome and Edge |
| **Extension-based recorder** | Needs per-browser extension install and store policies, cannot attach in every context, and breaks D6; CDP injection needs no install ([ADR-0006](adr/0006-recorder-by-injection.md)) |
| **`chromiumoxide`** | See TS-§5 |
| **Selenium Grid or `chromedriver` for Chromium** | A driver binary that must match the browser version; the pain D1 removes |
| **Embedded database other than SQLite** | No benefit; SQLite is the locked choice ([ADR-0005](adr/0005-text-workspace-and-sqlite-split.md)) |

---

## TS-§13. Versions Policy

1. **Pin in lockfiles.** `Cargo.lock` and the npm lockfile are committed; builds use `--locked` and `npm ci`. Tauri crates and the `@tauri-apps/*` npm packages are kept on matching minor versions.
2. **Pin the toolchain.** `rust-toolchain.toml` fixes the Rust channel; the Node version for the UI build is fixed in the repo.
3. **Verify before coding.** Before writing code against a library, check the pinned version's official documentation; training-data memory of API shapes is not a source. Applies to Tauri 2 capabilities, Svelte 5 runes, `rquickjs`, `thirtyfour`, `keyring`, the YAML crate, and the CDP method list.
4. **No feature newer than the pin** without saying so and proposing the upgrade.
5. **Upgrades are deliberate.** A dependency bump is its own change with the size, startup, and memory budgets re-measured when it touches the shell, the UI runtime, or the driver.
6. **Browser versions are not pinned.** The user's Chrome or Edge updates itself; the engine uses stable CDP domains only, and the browser version is recorded in every report (R9.6).

---

## TS-§14. Risks and Fase 0 Spikes

| # | Risk | Spike and pass criterion |
|---|---|---|
| 1 | Installer > 15 MB or cold start > 2 s with WebView2 handling | Build the shell with each WebView2 option; measure size and cold start on the reference machine (R12.1, R12.2) |
| 2 | Own CDP client cannot launch, inject, and click reliably on Chrome and Edge | Prototype launch, `addScriptToEvaluateOnNewDocument`, binding, and click on both (R12.8) |
| 3 | Chrome ignores debugging switches for some profile directories | Confirm the temp and persistent profile launch paths on current Chrome and Edge (R6.2) |
| 4 | Step table not responsive at 1,000 steps | Prototype a virtualized Svelte 5 table; keystroke p95 < 100 ms (R12.5) |
| 5 | YAML crate round-trip not byte-stable | Round-trip and key-order test on sample workspaces (TS-§7) |
| 6 | Engine overhead > 20 ms per step | Micro-benchmark a navigate-click-assert loop on a local page (R12.4) |
| 7 | WebKitGTK or WKWebView rendering differences | Smoke the UI on macOS and Linux before those platforms ship (NFR-9) |

Spike results are recorded as the R12.8 sign-off (D11) and feed the [risk register](../planning/risk-register.md).

---

## TS-§15. Open Decisions

- ~~YAML crate~~: decided, `serde-saphyr` ([ADR-0010](adr/0010-yaml-crate.md)).
- WebView2 delivery mode for the Windows installer (TS-§2).
- Whether Safari ships or only Firefox on the WebDriver adapter (OP-4).
- Video recording needs an encoder; none ships unless OP-5 resolves in favor.
- Licensing model (OP-3) and product name (OP-1); crates are renamed with the product.
