# Clean Architecture

> **Status:** Proposed 2026-12-15. Crate names are placeholders until OP-1 (product name) resolves. Port signatures and the enforcement tooling are fixed by the owning epic's design (D11).
> Companion to [tech stack](tech-stack.md) and [domain model](domain-model.md). Requirement tokens (R11.4, D7) are defined in [requirements](../product/requirements.md); `CA-§n` refers to a section of this document.

One engine, two front doors. Business rules sit in the middle and know nothing about Chrome, SQLite, the OS credential store, or Tauri. Everything that touches the outside world is behind a port, and only two composition roots decide which adapter fills each port (D2, D7).

---

## CA-§1. Layers

Dependencies point inward. A crate never imports a crate in a layer outside it.

```mermaid
flowchart TB
  ui["ui (Svelte 5, TypeScript)"] -- "IPC commands and events" --> tauri["src-tauri (UI host)"]
  tauri --> engine
  tauri --> store
  tauri --> driver
  cli["noj-cli (headless binary)"] --> engine
  cli --> store
  cli --> driver
  engine["noj-engine (run loop, auto-wait, widget adapters)"] --> core
  engine -- "BrowserDriver port only" --> driver
  driver["noj-driver (port + CDP + WebDriver adapters)"] --> core
  store["noj-store (workspace files + SQLite, secrets adapters)"] --> core
  core["noj-core (domain, steps, locators, ports, no IO)"]
```

| Layer | Crate | Owns | Must not contain | Epics |
|---|---|---|---|---|
| Domain | `noj-core` | Entities and invariants of the [domain model](domain-model.md), step and locator types, variable resolution (R7.2), validation (R2.5, R2.7), healing heuristics (R16), port traits except `BrowserDriver` | IO, async, tokio, serde-format crates for files, any clock or random read | E02, E06, E08 |
| Application | `noj-engine` | Run loop, auto-wait (D10, R5.2), assertions (R8), retries, suites and workers (R10), secret masking filter (R7.5, R9.6), widget adapters (R18.3-R18.5), run events | Concrete driver, store, keyring, or Tauri types; `std::fs`, `std::time::SystemTime`, `rusqlite` | E03, E09, E12, E13, E16 |
| Adapter, outbound | `noj-driver` | `BrowserDriver` port, CDP adapter (D2), WebDriver adapter behind a Cargo feature (R6.5), browser detection and launch (R6.1, R6.2, R6.4) | Step semantics, auto-wait, retries, anything that decides pass or fail | E04, E05 (injection transport) |
| Adapter, outbound | `noj-store` | YAML workspace files, atomic write, file watching (R1.3, R1.5), SQLite history and migrations (R9), `SecretStore` and `FileSystem` implementations | Run decisions, locator ranking, any UI or driver knowledge | E01, E07 |
| Delivery | `noj-cli` | `clap` arguments, exit codes (R11.3), progress printing, env-var secrets (R11.5) | `tauri`, any WebView crate, UI types, business rules | E10 |
| Delivery | `src-tauri` | Window, menu, dialogs, IPC commands, capability files, event forwarding (TS-§2) | Business rules, step semantics, SQL, CDP calls | E00, E14 |
| Presentation | `ui` | Views, view state, undo stack over core edit commands (TS-§3) | Test files, run state, validation (Rust owns them) | E02, E05, E07 |

Where each recorder piece lives: injected script and CDP binding transport in `noj-driver`, step synthesis and locator ranking in `noj-core`, draft persistence (R3.7) behind `Store` in `noj-store`, live step list in `ui`.

---

## CA-§2. Allowed Imports

Row imports column. `yes` is allowed, `-` is forbidden, `port` means the named port module only.

| Importer | `noj-core` | `noj-engine` | `noj-driver` | `noj-store` | `tauri` | `ui` |
|---|---|---|---|---|---|---|
| `noj-core` | self | - | - | - | - | - |
| `noj-engine` | yes | self | port (`noj_driver::port`) | - | - | - |
| `noj-driver` | yes | - | self | - | - | - |
| `noj-store` | yes | - | - | self | - | - |
| `noj-cli` | yes | yes | yes | yes | **never** | - |
| `src-tauri` | yes | yes | yes | yes | yes | - |
| `ui` | - | - | - | - | JS API `@tauri-apps/api` for IPC only | self |

Rules behind the table:

1. **Core imports nothing of ours.** `noj-core` depends on `serde` derives, `thiserror`, and small pure crates. No `tokio`, no `std::fs`, no `rusqlite`, no `keyring` (TS-§4).
2. **Engine sees ports, never adapters.** `noj-engine` depends on `noj-driver` for the `port` module only; the `cdp` and `webdriver` modules are off limits to it. Enforced by `clippy.toml` `disallowed-types` and `disallowed-methods` entries naming the adapter paths, and by a unit-test fake driver that compiles without them.
3. **Adapters never import each other.** `noj-driver` knows nothing of `noj-store`, and the reverse. Data crosses only as `noj-core` types.
4. **Adapters never import the engine.** An adapter that needs engine behavior is wrongly cut (for example, auto-wait belongs to the engine, not the CDP adapter).
5. **Delivery crates import everything inward and nothing sideways.** `noj-cli` and `src-tauri` never import each other. Shared startup code that both need goes into an inner crate, never into one root that the other links.
6. **The UI reaches Rust only through IPC commands.** It never reads workspace files, SQLite, or the OS credential store directly (TS-§3 rule 1; capability files expose no filesystem or shell plugin, TS-§2).
7. **No cycles.** The Cargo graph is checked in CI (CA-§8).

---

## CA-§3. Ports

Ports are traits named for what the engine needs, not for the library behind them. A port is owned by the crate that consumes the abstraction's vocabulary: five ports live in `noj-core` (sync, no IO in the definition), and `BrowserDriver` lives in `noj-driver` because it is async and tokio-bound (R5.7, TS-§4).

| Port | Defined in | Adapters | Used by | Fake for tests | Req |
|---|---|---|---|---|---|
| `BrowserDriver` | `noj-driver::port` | `CdpDriver` (Chrome, Edge; Fase 1A), `WebDriverDriver` (Firefox, Safari if OP-4; Fase 3) | `noj-engine`, recorder | `FakeDriver` scripted DOM and event timeline | D2, R5, R6, R3 |
| `Clock` | `noj-core::ports` | `SystemClock` | `noj-engine`, `noj-store` timestamps | `ManualClock` | R5.2, R9.1, R7.6 |
| `SecretStore` | `noj-core::ports` | `KeyringSecretStore`, `EnvSecretStore`, `ChainSecretStore` (all in `noj-store`) | `noj-engine` (resolution, masking) | `MemorySecretStore` | R1.6, R7.5, R11.5 |
| `FileSystem` | `noj-core::ports` | `StdFileSystem` (in `noj-store`) | `noj-store` (atomic write), `noj-engine` (upload source, download assertions, per-run temp folder) | `MemoryFileSystem` | R1.3, R18.6, R18.7 |
| `Store` | `noj-core::ports` | `FsWorkspaceStore`, `SqliteHistoryStore` (in `noj-store`) | `noj-engine`, `src-tauri` commands, `noj-cli` | `MemoryStore` | D3, R1, R9, R3.7 |

### CA-§3.1 `BrowserDriver`

One session-scoped capability set, expressed in `noj-core` vocabulary. Every method takes a `CallCtx { deadline, cancel }` except the two sync ones. Exact methods (`noj-driver::port`):

| Family | Methods |
|---|---|
| Capabilities and diagnostics | `capabilities`, `diagnostics_mark` (sync), `diagnostics_since(mark)` |
| Navigation | `navigate`, `current_url`, `title`, `switch_frame(FrameTarget)`, `switch_tab(TabTarget)`, `arm_dialog(accept, prompt_text)`, `wait_network_idle(quiet)` |
| Resolution | `query(locator) -> Match { count, element }`, `wait_actionable(el, Actionability)`, `describe(el)`, `attribute(el, name)` |
| Input | `click(el, ClickKind)`, `hover`, `type_text`, `clear`, `press_key(KeyPress)`, `select_option`, `set_checked`, `upload`, `scroll_into_view` |
| Evidence | `screenshot_png_base64`, `dom_snippet(el)`, `diagnostics_since` |
| Session | `close` (a launched driver kills its whole browser tree, R6.4; attach mode closes only its own tabs and never the browser) |

Launch and profile directories are adapter concerns outside this port (`noj-driver::launch`). A launched `CdpDriver` owns its browser process: `close()` kills the whole tree (R6.4).

Contract rules, binding for every adapter (Liskov):

1. Every call takes a cancellation token and returns at its timeout; a hung call is the adapter's failure to report, never the engine's to wait on (R5.7).
2. Errors are typed in `noj-core` terms (`Timeout`, `NotFound`, `Detached`, `Unsupported`, `BrowserGone`); no CDP or WebDriver error text decides control flow in the engine.
3. The port performs one action, never a wait loop. Polling and stability checks are engine logic (D10), so both adapters wait identically (D7).
4. The port is dyn-compatible: the adapter is chosen per profile at run time, so the engine holds an `Arc<dyn BrowserDriver>` fixed at the composition root (`#[async_trait]`).

### CA-§3.2 `Clock`

`now()` returns a UTC instant with millisecond precision, `monotonic()` returns an elapsed-time source for durations. Sleeping and timeouts use `tokio::time` so tests pause virtual time; the port exists so timestamps stored in SQLite, `{{$timestamp}}` values (R7.6), and rate-limit windows (R18.8) are deterministic under test.

### CA-§3.3 `SecretStore`

`get(workspace_id, environment, name)` and `set`, `delete` for the GUI binding flow (R3.6). Values return as a `Secret` wrapper whose `Debug` and `Display` print a mask. The engine registers every resolved secret with its masking filter before use (TS-§9). The CLI chain tries the OS store first, then `NOJ_TEST_SECRET_<NAME>` variables (R11.5); the GUI uses the OS store only and shows a clear error when it is unavailable.

### CA-§3.4 `FileSystem`

Read, write atomically (temp file in the same folder, flush, rename; R1.3), list, stat, hash, create a per-run temp folder, remove. The file watcher (`notify`, R1.5) is a `noj-store` concern and is not part of this port. The engine reaches the disk only through this port, so upload and download steps (R18.6) and saved login state (R18.7) are testable without a real disk.

### CA-§3.5 `Store`

Two traits, one per half of D3, so a consumer depends only on what it uses (ISP):

| Trait | Backs | Operations (families) |
|---|---|---|
| `WorkspaceStore` | YAML files | open and create workspace, list, load and save tests, elements, suites, environments, data files, detect external change, read-only on newer `schemaVersion` (R1.4) |
| `HistoryStore` | SQLite | start run, append run test and step results, attach artifact, finish run, mark stale `running` runs `errored` with reason `interrupted` at open (R5.7), query history (R9.3), save and load recorder drafts (R3.7), locator health (R16.4), retention sweep (R9.4) |

As built (E07): `RunObserver` (the event sink of a run) lives in `noj-core::ports`; the recorder (a `RunObserver` with its own thread over a cloned writer handle) and the history queries are concrete `noj-store` types, not behind a `HistoryStore` trait yet. The crate edges of CA-§8 do not change.

`HistoryStore` is append-only for results ([domain model](domain-model.md) invariants). Both traits are sync; async callers use `spawn_blocking` or the single writer thread (TS-§7). SQL stays inside `SqliteHistoryStore`; no SQL string crosses the port.

---

## CA-§4. Composition Roots

Only `src-tauri` and `noj-cli` construct adapters and wire ports. Nothing else calls `new` on an adapter. Both roots build the same engine value from the same inputs, so GUI and CLI runs match (D7, R11.2, [ADR-0008](adr/0008-one-engine-gui-and-cli.md)).

| Step | `src-tauri` (GUI) | `noj-cli` (headless) |
|---|---|---|
| Runtime | Tauri's tokio runtime, handle passed to the engine | `#[tokio::main]`, handle passed to the engine |
| Arguments | Window and IPC commands | `clap` (R11.1) |
| `FileSystem` | `StdFileSystem` | `StdFileSystem` |
| `Clock` | `SystemClock` | `SystemClock` |
| `SecretStore` | `KeyringSecretStore` | `ChainSecretStore(Keyring, Env)` (R11.5) |
| `Store` | `FsWorkspaceStore` plus `SqliteHistoryStore` at `.noj-test/noj-test.db`; recent-workspaces file in app data (R1.2) | Same stores; no recent-workspaces file |
| `BrowserDriver` | Driver factory keyed by profile browser: `CdpDriver`, later `WebDriverDriver` | Same factory; headless profile default (R11.4) |
| Run events | Engine event channel forwarded to the WebView as Tauri events | Engine event channel rendered as progress lines and the final summary (R11.6) |
| Failure mapping | Errors shown in the UI | Exit codes 0 pass, 1 test failures, 2 usage or workspace, 3 browser or infrastructure (R11.3) |
| Lifetime | Engine in Tauri managed state; browsers closed on app exit (R6.4) | Engine per invocation; browsers closed on exit and on signal (R6.4) |

```text
fn main() {                              // either root, shape only
    let fs      = StdFileSystem::new();
    let clock   = SystemClock;
    let secrets = <root-specific SecretStore>;
    let ws      = FsWorkspaceStore::new(&fs, &clock);
    let history = SqliteHistoryStore::open(&workspace_db_path, &clock)?;
    let drivers = DriverFactory::default();      // maps profile.browser to an adapter
    let engine  = Engine::new(EnginePorts { fs, clock, secrets, ws, history, drivers });
    // GUI: register IPC commands that call engine methods, forward events.
    // CLI: parse args, call engine.run(..), print events, map outcome to exit code.
}
```

Rules:

1. **The root contains wiring and mapping only.** No step semantics, no retries, no locator logic. A conditional on run content in a root is a layering bug.
2. **IPC commands are thin.** A command deserializes arguments, calls one engine or store method, serializes the result. A command longer than a few lines moves its logic into `noj-engine` or `noj-core`.
3. **Both roots call the same engine entry points** (`run_test`, `run_suite`, `try_step`, `cancel`). A capability that exists only for the GUI (picker, try this step, pause on failure; R15) is an engine method the CLI simply does not call, never a GUI-side reimplementation.
4. **Test composition roots exist.** An integration test builds the engine from fakes (`FakeDriver`, `ManualClock`, `MemoryStore`, `MemoryFileSystem`, `MemorySecretStore`) with the same `EnginePorts` struct.

---

## CA-§5. `noj-cli` Never Links Tauri

This is a hard rule derived from R11.4: the CLI runs without a display and without the Tauri runtime, and is a separate binary that does not link the UI.

| Rule | Meaning |
|---|---|
| No dependency | `tauri`, `tauri-build`, `tauri-plugin-*`, `wry`, `tao`, and WebView crates appear in no `[dependencies]`, `[build-dependencies]`, or feature of `noj-cli`, nor of any crate it depends on |
| Only `src-tauri` depends on Tauri | Library crates (`noj-core`, `noj-engine`, `noj-driver`, `noj-store`) have no Tauri dependency, optional or not; a `tauri` Cargo feature in a library crate is forbidden |
| No Tauri types in the engine API | Engine methods take and return `noj-core` types and channels. `AppHandle`, `Window`, and `State` never appear below `src-tauri` |
| Separate artifact | `noj-cli` builds with `cargo build -p noj-cli --locked`, produces its own binary, and starts on a machine with no WebView2, WebKitGTK, or display (R11.4, NFR-3) |
| No shared root | The CLI does not import `src-tauri`, and `src-tauri` does not import `noj-cli`; shared wiring lives in inner crates only (CA-§2 rule 5) |

Enforcement (CI, each a one-line check):

1. `cargo tree -p noj-cli -e normal,build --prefix none` filtered for `tauri`, `wry`, `tao`, `webview2`, and `webkit2gtk` returns no lines.
2. The same check runs for `noj-core`, `noj-engine`, `noj-driver`, and `noj-store`.
3. A smoke test starts the built `noj-cli` binary with `--help` in a container image without a display server or WebView libraries.
4. Binary size of `noj-cli` is recorded per release; a jump beyond the previous build by more than a defined threshold fails review (size budget R12.1 spirit).

---

## CA-§6. Data Crossing Boundaries

| Boundary | Carried as | Rule |
|---|---|---|
| ui to `src-tauri` | IPC command arguments and results, typed from Rust types (TS-§3) | Payloads are DTOs derived from `noj-core` types; no raw SQL rows, no file paths the UI composes itself |
| `src-tauri` to `ui` | Tauri events carrying run events | Events carry masked text only; the engine masks before emit (R7.5) |
| engine to driver | `noj-core` locators, step options, timeouts, cancellation token | No CDP method names, no WebDriver JSON |
| driver to engine | `noj-core` evidence and typed errors | Browser version string and capability set reported once per session (R9.6) |
| engine to store | `noj-core` run, step result, artifact records | Secrets already masked; the store never sees a raw secret (R1.6, R18.13) |
| store to engine | `noj-core` entities with their invariants checked on load | Newer `schemaVersion` surfaces as a read-only flag, not an exception |

Error types: library crates use `thiserror` enums; each layer maps the error of the layer below into its own variant, never leaking a foreign error type across a port. `anyhow` appears only in `noj-cli` and `src-tauri` mains (TS-§10).

---

## CA-§7. Testing per Layer

| Layer | Test kind | Collaborators |
|---|---|---|
| `noj-core` | Unit and property tests: variable precedence (R7.2), cycle rejection (R2.7), locator ranking (R4.4), deterministic serialization inputs | None |
| `noj-engine` | Behavior tests with fakes: auto-wait, retry, soft-fail, cancel within timeout, masking, event order | `FakeDriver`, `ManualClock`, in-memory ports; no network, no browser |
| `noj-driver` | Contract suite run against each adapter: the same cases for `CdpDriver` and `WebDriverDriver`, capability-gated | Installed Chrome or Edge (Firefox in Fase 3); local fixture pages |
| `noj-store` | Round-trip byte stability, atomic write under interruption, migration forward from each version | Temp folder, real SQLite |
| `noj-cli` | End-to-end on a fixture workspace: exit codes (R11.3), reports (R9.5) | Real adapters, headless browser |
| `src-tauri` and `ui` | Command-to-engine smoke tests; UI component tests; reference-app acceptance (E15, R18) | Fake engine for UI tests |

The driver contract suite is what makes the second adapter safe to add: a new adapter passes the shared cases or reports the missing capability.

---

## CA-§8. Enforcing the Rules

| Check | Tool | Fails when |
|---|---|---|
| Crate graph matches CA-§2 | A CI script over `cargo metadata` comparing edges to an allow list | Any edge outside the table or any cycle |
| No Tauri below `src-tauri` | `cargo tree` filter (CA-§5) | A forbidden crate in a library or in `noj-cli` |
| Engine never uses adapter modules | `clippy.toml` `disallowed-types` and `disallowed-methods` for `noj_driver::cdp` and `noj_driver::webdriver` in `noj-engine` | Import of an adapter path |
| Core stays pure | `noj-core` has no `tokio`, `rusqlite`, `keyring`, or file-IO crate in its tree; `#![forbid(unsafe_code)]` | Any such dependency or use |
| No hidden globals | Review rule plus clippy: no `static` mutable state, no `Instant::now()` or `SystemTime::now()` outside `SystemClock` | A direct clock read in `noj-core`, `noj-engine`, `noj-store` |
| Dependency licenses and advisories | `cargo deny` (TS-§10) | New crate with disallowed license or advisory |

Adding a dependency edge or a new crate is a design change: it updates this document and the allow list in the same pull request.

---

## CA-§9. Extension Points

| Change | Where it lands | Touches |
|---|---|---|
| Firefox through WebDriver (R6.5) | New adapter in `noj-driver` behind its feature; factory entry in both roots | `noj-driver`, roots; engine and core unchanged |
| New widget library (R18.3-R18.5) | New widget adapter module in `noj-engine`, registered by id; recorder detection through the injected script | `noj-engine`, injected script |
| Script step (R14) | `rquickjs` behind a feature in `noj-engine`; `page.evaluate` goes through `BrowserDriver` (TS-§8) | `noj-engine` only |
| New report format (R9.5) | Report writer consuming `noj-core` run records | `noj-engine` or a reporting module; no store or driver change |
| Another front end | New delivery crate wiring the same `EnginePorts` | New root; inner crates unchanged |

A change that forces edits in more than the listed places signals a leaked boundary and goes back to design.

---

## CA-§10. Open Decisions

- Final home of `ChainSecretStore` and `KeyringSecretStore` if `keyring` pulls platform libraries the CLI should not require (TS-§9); fallback is a `noj-secrets` crate behind the same port.
- Decided: `BrowserDriver` is used as `Arc<dyn BrowserDriver>`, not a generic parameter on `Engine`. The installer-size effect is measured in E03 Wave G (R12.1); see [ADR-0013](adr/0013-engine-driver-dispatch-and-attach.md).
- IPC type generator (TS-§3), chosen in the prototype; it must read `noj-core` types without making `noj-core` depend on Tauri.
- Crate rename with the product name (OP-1).
