# System Architecture

noj-test is a local, offline tool with three capabilities (see [project overview](../product/project-overview.md)): record and play, stable element targeting, light by design. Stack choices are in [tech-stack.md](tech-stack.md); crate layering and import rules are in [clean-architecture.md](clean-architecture.md); entities in [domain-model.md](domain-model.md). Decisions D1-D12 and requirements R1-R18 are defined in [requirements.md](../product/requirements.md) and are not restated here.

## 1. Context

```mermaid
flowchart LR
  User([QA engineer / developer]) --> App[noj-test GUI]
  User --> CLI[noj-cli]
  CI([CI job / OS scheduler]) --> CLI
  App --> Engine[Engine]
  CLI --> Engine
  Engine -->|CDP over loopback WebSocket| Chromium[Chrome / Edge]
  Engine -. WebDriver, Fase 3 .-> Other[Firefox / Safari driver]
  Chromium --> SUT[(Application under test)]
  Other --> SUT
  Engine --> WS[(Workspace folder)]
  Engine --> DB[(SQLite file)]
  Engine --> Keyring[OS credential store]
  Engine -. opt-in, off by default .-> Update[Update server]
```

Outbound traffic is the application under test (driven by the browser) and the opt-in update check (D8, R17.3, R17.4). No cloud service, no account, no telemetry. The browser is the user's own install (D1); noj-test launches it with a dedicated user data directory (R6.2) and closes it at run end, cancel, and app exit (R6.4).

## 2. Containers

| Container | Process | Contents | Notes |
|---|---|---|---|
| GUI app | One Tauri 2 process: Rust host plus the OS WebView | `ui/` (Svelte 5), `src-tauri`, and the engine crates linked in-process | No sidecar and no Node, keeps idle memory inside R12.3 |
| CLI | One native binary `noj-cli` | `noj-cli` plus the same engine crates | Links no Tauri and no UI (R11.4, D7) |
| Browser | One process tree per run or worker | Chrome or Edge, temp user data dir | Child of the app or CLI process, killed with it (§6.4) |
| Workspace | Folder on disk | `noj-test.workspace.yml`, `tests/`, `elements/`, `suites/`, `environments/`, `data/` | Source of truth for tests (D3, R1) |
| Local store | SQLite file under `.noj-test/` of the workspace | Runs, step results, artifact index, recorder drafts, locator health | Loss costs history only (D3, NFR-5) |
| Artifacts | `.noj-test/` folder, git-ignored | Screenshots, failure DOM snippets | Retention R9.4 |
| Per-run temp | OS temp folder | Downloads (R18.6), saved login state (R18.7) | Treated as secret, never inside the workspace |

```mermaid
flowchart TB
  subgraph GUI[GUI process]
    UI[ui Svelte 5 in WebView] -->|invoke, Channel, events| Host[src-tauri]
    Host --> Eng[noj-engine]
  end
  subgraph CLIP[CLI process]
    Cli[noj-cli] --> Eng2[noj-engine]
  end
  Eng -->|BrowserDriver port only| Drv[noj-driver]
  Eng2 -->|BrowserDriver port only| Drv
  Host -->|constructs adapters| Drv
  Host -->|constructs adapters| Sto[noj-store]
  Cli -->|constructs adapters| Drv
  Cli -->|constructs adapters| Sto
  Eng --> Core[noj-core ports and domain]
  Drv --> Core
  Sto --> Core
  Drv -->|CDP WebSocket 127.0.0.1| B1[Chrome / Edge]
  Sto --> Files[(Workspace files)]
  Sto --> Sql[(SQLite)]
  Sto --> Kr[OS credential store]
```

## 3. Module responsibilities

| Module | Responsibility | Epics |
|---|---|---|
| `noj-core` | Domain: `Test`, `Step`, `Action`, `Element`, `Locator`, ranking, variable resolution, validation, report rendering, importers (parse only). No IO | E02, E06, E08, E11 |
| `noj-engine` | Run loop, auto-wait, assertions, widget adapters, recorder session logic, scheduler, services used by both hosts. Sees `noj-core` ports and the driver port only; never imports `noj-store` (CA-§2) | E03, E09, E12, E13, E16 |
| `noj-driver` | `BrowserDriver` port; CDP adapter (Fase 1A); WebDriver adapter (Fase 3); browser detection and launch; the embedded page agent | E04, E05 (injection transport) |
| `noj-store` | Workspace repository (atomic writes, watcher), SQLite run store, artifact store, secret store (OS credential store, env fallback in CLI) | E01, E07 |
| `noj-cli` | Argument parsing, console and JSON progress, exit codes (R11.3), CLI composition root | E10 |
| `src-tauri` | Window, IPC commands and events, Tauri capabilities, GUI composition root | E00, E14 |
| `ui/` | Views and editor state; talks only to `src-tauri` through the typed IPC wrapper | E02, E05, E06, E07 |

Rules that bind every row: the engine never sees Tauri types; the UI never touches the filesystem or the database directly; the page agent is an asset of `noj-driver`, not a browser extension (D6).

## 4. Communication

- **IPC.** UI to host uses Tauri commands (`invoke`). Request and response types are Rust DTOs; the TypeScript types are generated from them and CI fails on drift. Errors are a serializable `IpcError { code, message, details }`, never a raw string. Detail in §8.
- **Streams.** Ordered, high-rate data (run progress, recorder steps, console and network panel) goes over a Tauri `Channel` passed to the starting command. Low-rate broadcasts (workspace changed, browser lost) use global events.
- **Engine to host.** The engine emits `RunEvent` and `RecorderEvent` into a `RunObserver` port; the GUI forwards them to a `Channel`, the CLI prints them (D7, R11.6). The same event types feed the SQLite run store.
- **Engine to browser.** One WebSocket per browser instance over loopback, multiplexed by CDP session id. Every call carries a deadline (R5.7).
- **Process model.** The Tauri async command runs on the tokio runtime, never on the UI thread. A run is a task owned by a `RunRegistry`; commands return a run id immediately. SQLite access is serialized through one writer thread per workspace (WAL); reads use separate connections.
- **Cancellation.** One `CancellationToken` per run, propagated to every driver call. Stop must end the browser session within 2 s (R5.4).

## 5. Record sequence

```mermaid
sequenceDiagram
  participant UI as ui
  participant H as src-tauri
  participant R as noj-engine RecorderService
  participant D as noj-driver (CDP)
  participant P as Page agent (in page)
  participant S as noj-store
  UI->>H: record_start(profile, startUrl, channel)
  H->>R: start
  R->>D: launch(profile, temp user data dir)
  D->>D: connect, auto-attach, inject agent (section 7)
  D-->>R: session ready
  R-->>UI: RecorderEvent::Started
  loop user acts in the browser
    P->>D: Runtime.bindingCalled (one JSON string)
    D->>R: RawEvent(frame path, target snapshot, candidate locators + match counts)
    R->>R: coalesce typing, rank locators (noj-core), build Step
    R-->>UI: RecorderEvent::StepAdded
  end
  UI->>H: record_control(stop)
  R->>S: save_draft(steps)  [SQLite]
  R->>D: close session
  UI->>H: draft_commit(name, folder)
  H->>S: write test file (atomic)
```

Points:

- The page agent computes candidate locators and their match counts in the page (it has the DOM); `noj-core` ranks them by the workspace order (R3.3, R4.4). Raw events carry a frame path so iframe steps can emit `switch frame` (R3.4).
- Typing is coalesced into one step per field in the recorder, not in the page, so pause and undo (R3.5) operate on finished steps.
- Password fields: the agent never reads the value; it sends a marker and the recorder emits a secret placeholder step to be bound (R3.6, R7.5).
- The draft is written to SQLite first; the test file is written only after the user names and confirms it (R3.7, D3).
- Widget hints (grid cell, date picker) arrive with the raw event and are turned into grid-aware or "set date" steps by the widget adapter (§9, R18.3, R18.4).

## 6. Run sequence

```mermaid
sequenceDiagram
  participant Host as GUI command or CLI
  participant RS as RunService (noj-engine)
  participant St as RunStore / WorkspaceRepo (noj-store)
  participant L as Run loop
  participant D as BrowserDriver session
  participant O as RunObserver
  Host->>RS: start(selection, env, profile, options, observer)
  RS->>St: load tests, elements, env, data rows
  RS->>St: create_run
  RS->>D: launch(profile)
  loop each step (strictly in order, R5.6)
    L->>L: resolve placeholders (noj-core), fail before acting if unresolved (R7.7)
    L->>D: query locators in rank order (D5)
    L->>D: wait actionable: attached, visible, enabled, stable (D10)
    L->>D: perform action (a widget step runs through its named adapter)
    L->>St: append step result
    L-->>O: RunEvent::StepFinished
    opt step failed
      L->>D: screenshot, URL, DOM snippet, console and network errors (R5.3)
    end
  end
  RS->>D: close (always: pass, fail, cancel, error)
  RS->>St: finish_run(status)
  RS-->>O: RunEvent::Finished
```

### 6.1 Step pipeline

| Phase | Owner | What happens |
|---|---|---|
| Resolve values | `noj-core` | `{{name}}` placeholders resolved with the R7.2 precedence chain; Fase 1A covers stored-in-run values, test parameters, and workspace variables; data rows and environments join in Fase 2 (R7) |
| Resolve target | `noj-engine` | Locators tried in rank order; the first with exactly one match wins; a lower-ranked success is recorded as a fallback (D5, R16.1) |
| Auto-wait | `noj-engine` calling the page agent | One awaited in-page call per wait: attached, visible, enabled, stable (same box on two consecutive animation frames *(proposal)*). The Rust side owns the timeout (default 10 s *(proposal)*, R5.2) |
| Act | `noj-driver` | Scroll into view, content quad center, hit-test that the target is the topmost element, then `Input.dispatchMouseEvent`; keyboard through `Input.dispatchKeyEvent` and `Input.insertText` |
| Assert | `noj-engine` | Retries until pass or timeout, then fails with expected and actual (R8.3) |
| Record | `noj-engine` | Status, duration, resolved locator, error, artifact refs (R5.1) |

Engine overhead per step excluding browser time and waits must stay <= 20 ms p95 (R12.4); this is why the waiting and querying primitives are coarse in-page calls and not Rust-side polling loops.

### 6.2 Run controls

Pause, resume, step over, run from here, and stop (R5.4) are messages on a per-run control channel read between steps and inside waits. "Fix the step and resume" on a failed step (R15.5) re-reads the step from the editor model at resume time.

### 6.3 Failure and timeouts

Every driver call has a deadline. A hung call is cancelled at its deadline, the step fails, and the run is marked errored with the reason; a run never stays unfinished (R5.7, NFR-4). Per-test retry re-runs the whole test; soft-fail continues and marks the test failed (R5.5).

### 6.4 Browser lifetime

The driver owns the process handle. On Windows the browser is assigned to a job object with kill-on-close; on macOS and Linux it runs in its own process group. Normal close is `Browser.close`; if the process remains after a short grace period the whole tree is killed so stop completes within 2 s (R5.4). The same guard runs on cancel, run end, and app exit (R6.4), so no orphan processes remain (NFR-4).

### 6.5 Parallel runs (Fase 2)

A scheduler in `noj-engine` runs tests on N workers, each with its own browser instance and temp profile. N defaults from CPU count and free memory using a `ResourceProbe` port (400 MB per instance *(proposal)*) and the UI is told when the count is lowered (R10.3, R12.6). Steps inside one test stay sequential (R5.6). All workers write through the single store writer.

## 7. CDP injection path

Used by the recorder (R3.1) and, in resolver mode, by every run. No extension is installed (D6).

1. **Launch.** The driver starts the detected Chrome or Edge with `--remote-debugging-port=0` and a dedicated `--user-data-dir` (a fresh temp directory, or a noj-test-owned directory for an opt-in persistent profile; R6.2). Recent Chrome ignores the debugging port when the user data directory is the browser's default, so a noj-test-owned directory is a requirement of the design, not only a safety choice. The port is chosen by the browser; the driver reads it from the `DevToolsActivePort` file in the user data directory. The endpoint listens on loopback only.
2. **Connect.** One WebSocket to the browser endpoint. The driver enables `Target.setDiscoverTargets` and `Target.setAutoAttach` with `autoAttach: true`, `waitForDebuggerOnStart: true`, `flatten: true`, so every new page, out-of-process iframe, and popup arrives paused with its own session id.
3. **Bootstrap each session**, before resuming it:
   - `Page.enable`, `Runtime.enable`, `Network.enable`;
   - `Runtime.addBinding` with name `__nojBridge` and `executionContextName: "noj-agent"`, so the binding exists only in the agent's world;
   - `Page.addScriptToEvaluateOnNewDocument` with the agent source and `worldName: "noj-agent"`, so the agent runs in an isolated world in every frame before page scripts;
   - `Runtime.runIfWaitingForDebugger`.
4. **Agent.** The embedded page agent installs capture-phase listeners on the document of each frame and reads the real target from `event.composedPath()`, which reaches open shadow roots (R3.4). Same-origin iframes receive the script as frames are created; cross-origin iframes are separate sessions and repeat step 3.
5. **Bridge.** The agent calls `__nojBridge(JSON.stringify(message))`. The binding takes exactly one string argument. The browser raises `Runtime.bindingCalled { name, payload, executionContextId }`; the driver maps the execution context to a frame path and forwards a typed `RawEvent`.
6. **Run mode.** For runs the agent is loaded the same way without listeners. The driver tracks the agent's execution context per frame from `Runtime.executionContextCreated` and calls agent functions (`query`, `waitActionable`, `describe`, widget probes) through `Runtime.callFunctionOn` with `awaitPromise` and `returnByValue`.
7. **New tabs and windows.** A new page target attaches through step 2, is bootstrapped through step 3, and the recorder emits a `switch tab` step (R3.4).

Consequences:

- The page's own scripts cannot see or call the bridge, because the agent lives in an isolated world and the binding is scoped to it. Payloads are still treated as untrusted data (they carry page text and attributes): size-capped, schema-validated, never evaluated ([security-standards.md](../engineering/security-standards.md)).
- The agent sees the DOM but not page JavaScript globals. Widget adapters therefore work from DOM structure and ARIA attributes, not framework internals (R18.3).
- Injection is a CDP call, not a `<script>` tag, so it does not depend on the page's CSP; the Fase 0 spike verifies injection and click on Chrome and Edge (R12.8).
- Downloads use `Browser.setDownloadBehavior` with a per-run path (R18.6); permissions and emulation come from the profile (R6.3) through `Browser.setPermission` and `Emulation.*`; login-once state is cookies and local storage read and written through CDP into the per-run temp folder (R18.7). Several of these CDP methods are marked experimental; the CDP adapter isolates them behind one module so a protocol change touches one file.

## 8. IPC: Tauri commands and events

Only commands listed in the Tauri capability file are callable, from the main window only; the UI has no filesystem, shell, or network permission of its own ([security-standards.md](../engineering/security-standards.md)). Command names are `snake_case`; each is `async` and returns `Result<T, IpcError>`.

| Area | Commands | Requirements |
|---|---|---|
| Workspace | `workspace_pick_folder`, `workspace_create`, `workspace_open`, `workspace_recent`, `workspace_close`, `file_reload`, `file_keep_edits` (the folder dialog is opened from Rust; the UI has no dialog permission) | R1.1, R1.2, R1.5 |
| Tests | `test_list`, `test_create`, `test_read`, `test_apply_edit`, `test_save`, `test_validate`, `test_reload`, `test_keep_edits` | R2 |
| Elements | `element_list`, `element_save`, `element_delete`, `element_usage` | R4.1, R4.6 |
| Browsers and profiles | `browser_detect`, `profile_list`, `profile_save` | R6.1, R6.3 |
| Variables and secrets | `env_list`, `env_set_active`, `data_preview`, `secret_set`, `secret_bind` | R7. `secret_set` takes a value in and never returns it (R7.5) |
| Run | `run_start`, `run_control`, `run_try_step`, `run_get`, `history_list`, `run_delete` | R5, R9.1-R9.3, R15.2 |
| Recorder | `record_start`, `record_control`, `record_insert_assertion`, `draft_list`, `draft_commit`, `draft_discard` | R3 |
| Authoring aids | `picker_start`, `locator_test`, `highlight_step`, `panel_subscribe` | R4.5, R15.1, R15.3, R15.4 |
| Suites (Fase 2) | `suite_list`, `suite_save`, `suite_run` | R10 |
| Reports (Fase 2) | `report_export` | R9.5 |
| App | `settings_get`, `settings_set`, `update_check` | R17.3 (opt-in only) |

E03 implements `run_start` and `run_control`, E04 `browser_detect`, `profile_list` and `profile_save`, E07 `run_get`, `history_list` and `run_delete`; the others arrive with their epics.

Commands that start a stream (`run_start`, `run_try_step`, `record_start`, `picker_start`, `panel_subscribe`) take a `Channel<RunEvent>` or `Channel<RecorderEvent>` argument. `RunEvent` variants: `Started`, `StepStarted`, `StepFinished`, `Paused`, `WorkerCountLowered` (R12.6), `Healed` (Fase 3), `Finished`. `RecorderEvent` variants: `Started`, `StepAdded`, `StepRemoved`, `Paused`, `Resumed`, `Stopped`.

Global events (low rate, any window):

| Event | Payload | Source |
|---|---|---|
| `workspace-changed` | Changed paths, kind | Watcher in `noj-store`; the UI offers reload and never overwrites unsaved edits (R1.5) |
| `browser-lost` | Session id, reason | Driver, when the browser exits outside a stop request |
| `settings-changed` | Key | Another window changed a setting |

Rules: no command returns a secret value; any string that can carry one passes through the masking filter before it crosses IPC (R7.5, R9.6); payloads are plain DTOs with a `schemaVersion` only where they mirror a file.

## 9. Widget adapter extension point

A widget adapter teaches the engine and the recorder one component library: ag-grid, Angular Material and PrimeNG date pickers, `react-multi-date-picker`, and overlay portals (E16, R18.3-R18.5, D10). It has two halves.

| Half | Lives in | Responsibility |
|---|---|---|
| In-page | Module bundled into the page agent (`noj-driver` asset) | `detect(element)`: cheap DOM and ARIA signature test; `describe(element)`: structured hint (grid id, row key, column id; picker kind; overlay root); `probe` helpers such as "rows rendered" and "animations finished" |
| Rust | `noj-engine::widgets`, trait `WidgetAdapter` | `id()`, `matches(hint)`, `resolve(target) -> ElementRef` (find a row by cell text, scroll a virtualized grid until a row appears), `perform(action)` (set date as a value, choose option in an overlay), `to_steps(hint) -> Vec<Step>` for the recorder, `settle()` (wait for animations, D10) |

```mermaid
flowchart LR
  Page[page agent: detect + describe] -->|hint in RawEvent| Rec[Recorder]
  Rec --> Reg[WidgetRegistry]
  Reg -->|first adapter whose matches hint| A[WidgetAdapter]
  A -->|grid-aware or set-date Step| Test[(Test file)]
  Run[Run loop: widget step names adapter and op] --> Reg
  Reg -->|lookup by id| A
  A -->|resolve / perform / settle via BrowserDriver| Drv[noj-driver]
  Rec -->|no match| Gen[Generic element path]
```

- Adapters are compiled in and registered at the composition root in a fixed order. Detection (`matches`) is a recorder concern: unmatched elements use the generic path, so a missing adapter degrades to plain click and type steps, never to coordinates (R18.3).
- Replay never auto-detects. A step produced by an adapter is a normal step (D4): `action: widget` with `options.adapter` and `options.op` (see [domain model](domain-model.md)), so the same file runs the same way in GUI and CLI (D7). A workspace opened by a build without that adapter shows the step as unsupported and does not run it.
- Adding an adapter touches one Rust module, one in-page module, and the registry list. No change to the run loop, the step table, or the file format.

## 10. Extension points

| Extension point | Mechanism | Where | Requirement |
|---|---|---|---|
| Actions | `ActionKind` and its schema in `noj-core`; handler registered by kind in `noj-engine`; one editor row type in `ui/` | Registry keyed by kind | R2.2, D4 |
| Locator kinds | Enum variant, candidate generator in the page agent, rank slot in the workspace ranking | `noj-core` and agent | R4.3, R4.4, D5 |
| Browser drivers | New `BrowserDriver` adapter plus `Capabilities` flags; the recorder requires the injected-binding capability, which only the CDP adapter has | `noj-driver` | D2, R6.5 |
| Widget adapters | `WidgetAdapter` plus in-page module (§9) | `noj-engine::widgets`, agent | R18.3-R18.5 |
| Report formats | Pure renderer `RunReport -> bytes` registered by format id; file writing stays in `noj-store` | `noj-core::report` | R9.5, NFR-10 |
| Importers and exporters | Pure parse or serialize on strings and bytes per format; file access stays in the use case | `noj-core::import`, `noj-core::export` | R13 |
| Healing strategies | Pure similarity scorers over a DOM snapshot; deterministic, no model, no network | `noj-core::heal` | R16.3, R16.5 |
| Script runtime (Fase 4) | `ScriptRuntime` port with a QuickJS adapter behind a cargo feature, off by default | `noj-engine` | R14 |
| Secret source | `SecretStore` port: OS credential store in the GUI, environment fallback in the CLI | `noj-store` | R7.5, R11.5 |

There is no dynamic plugin loading and no marketplace (D12); every extension point is a compile-time registration.

Related: [coding standards](../engineering/coding-standards.md), [testing strategy](../engineering/testing-strategy.md), [security standards](../engineering/security-standards.md), [database standards](../engineering/database-standards.md), [ADR index](adr/README.md) (see [ADR-0003](adr/0003-no-bundled-browser-cdp-first.md), [ADR-0004](adr/0004-driver-port-cdp-and-webdriver.md), [ADR-0006](adr/0006-recorder-by-injection.md), [ADR-0008](adr/0008-one-engine-gui-and-cli.md)).
