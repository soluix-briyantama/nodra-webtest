# Coding Standards

Applies to every Rust crate and to the Svelte UI in `ui/`. Layer rules: [clean architecture](../architecture/clean-architecture.md). Stack and versions policy: [tech stack](../architecture/tech-stack.md) (TS-§n). Test rules: [testing strategy](testing-strategy.md). Security rules: [security standards](security-standards.md). Storage rules: [database standards](database-standards.md). Requirement tokens (R5.7, D7, NFR-4) are defined in [requirements](../product/requirements.md).

Formatting and lint configs are the tool defaults (`rustfmt`, `clippy`, TypeScript `strict`); this document lists only the deviations and the rules the tools cannot check. Before writing code against a library, read the pinned version's official docs (TS-§13); memory of API shapes is not a source.

## 1. Language, toolchain, lint gates

| Area | Rule | Source |
|---|---|---|
| Rust toolchain | Channel pinned in `rust-toolchain.toml`; edition set once in the workspace `Cargo.toml`; `Cargo.lock` committed, builds use `--locked` | TS-§13 |
| Format | `cargo fmt --check`, default `rustfmt` config | - |
| Lint | `cargo clippy --workspace --all-targets --locked -- -D warnings` | TS-§10 |
| Workspace lints | `unsafe_code = "forbid"`; clippy `unwrap_used`, `expect_used`, `dbg_macro`, `todo`, `unimplemented`, `print_stdout`, `print_stderr`, `await_holding_lock`, `await_holding_refcell_ref` set to deny in library crates; `clippy.toml` allows `unwrap` and `expect` in tests only | - |
| `unsafe` | Forbidden everywhere except one module of `noj-driver` that creates the Windows Job Object (R6.4, ADR-0003); every `unsafe` block carries a `// SAFETY:` comment naming the invariant | NFR-4 |
| Supply chain | `cargo deny check` (licenses, advisories, duplicate versions, banned crates) | TS-§10 |
| TypeScript | `strict: true`, `noUncheckedIndexedAccess: true`, `exactOptionalPropertyTypes: true`; `svelte-check` clean | TS-§3 |
| UI lint | A rule forbidding `{@html}` (for example `svelte/no-at-html-tags`), no `console.*` outside a dev-only logger | [security](security-standards.md) |
| Panic policy | Release profile uses `panic = "abort"` (TS-§11). A panic ends the process, so no code path may panic on input that comes from a page, a file, the database, or the UI | R5.7, NFR-4 |

A panic hook in each binary writes the panic message and location to the local log through `tracing` and then exits; nothing is uploaded (D8). Browser children die with the process through the Job Object (RSK-10).

## 2. Layers and ownership

The dependency rule and the crate table are in [clean architecture](../architecture/clean-architecture.md). Rules that apply to every change:

- `noj-core` has no IO and no async. It holds steps, locators, variable resolution, validation, and ids.
- `noj-engine` depends on the `BrowserDriver` port, never on CDP or WebDriver types ([ADR-0004](../architecture/adr/0004-driver-port-cdp-and-webdriver.md)). Auto-wait, locator resolution, retries, and secret masking live here and nowhere else ([ADR-0008](../architecture/adr/0008-one-engine-gui-and-cli.md)).
- `tauri` appears only in `src-tauri`. `clap` appears only in `noj-cli`. A CI check fails if `cargo tree` for `noj-core`, `noj-engine`, `noj-driver`, `noj-store`, or `noj-cli` lists `tauri` (R11.4).
- SQL and workspace file IO appear only in `noj-store` ([database standards](database-standards.md)).
- Time, randomness, secrets, filesystem, and the browser are ports passed in through constructors. No `Instant::now()`, `SystemTime::now()`, or `rand::thread_rng()` in engine or core code; use the `Clock` and seeded RNG ports so runs are reproducible (R7.6) and auto-wait is testable on a paused clock.
- One reason to change per module. Add a trait only at a real boundary (I/O, browser, OS credential store, clock) or when a second implementation exists. Duplicate twice, abstract on the third.
- Objects are valid after construction; prefer immutable data and constructors that return `Result`. Newtypes for ids (`TestId`, `StepId`, `RunId`), for `WorkspacePath`, and for `Secret`; no bare `String` for these.
- Extension points (new action, locator kind, widget adapter, report format, driver) are added by implementing a trait or adding an enum variant in one place, not by editing a growing `match` in several crates (NFR-10). Enums that cross a crate boundary are `#[non_exhaustive]`.

## 3. Naming

| Kind | Convention | Example |
|---|---|---|
| Rust crates | `noj-<area>`; renamed with the product (OP-1) | `noj-engine` |
| Rust modules, functions, variables, files | `snake_case` | `auto_wait.rs`, `resolve_locator` |
| Rust types, traits, enum variants | `PascalCase`; ports are nouns, no `I` prefix | `BrowserDriver`, `StepResult` |
| Rust constants | `SCREAMING_SNAKE_CASE` | `DEFAULT_STEP_TIMEOUT_MS` |
| Cargo features | `kebab-case`, additive only | `webdriver`, `scripting`, `testing` |
| Tauri commands | `snake_case` verb first; JS arguments are `camelCase` | `open_workspace`, `{ workspaceId }` |
| Event and channel payload tags | `camelCase`, `kind` discriminator | `{ kind: "stepFinished" }` |
| Error codes | `SCREAMING_SNAKE_CASE`, stable, never reused | `UNSUPPORTED_SCHEMA_VERSION`, `DB_LOCKED` |
| Workspace file keys | `camelCase`, fixed order per schema | `timeoutMs`, `schemaVersion` |
| SQLite | See [database standards](database-standards.md#2-sqlite-conventions) | `step_results` |
| TS and Svelte files | Components `PascalCase.svelte`; modules `kebab-case.ts`; rune modules `kebab-case.svelte.ts` | `StepTable.svelte`, `undo-stack.svelte.ts` |
| TS types, interfaces | `PascalCase`, no `I` prefix | `StepRow` |
| TS functions, variables | `camelCase`; constants `SCREAMING_SNAKE_CASE` | `moveStepUp`, `MAX_VISIBLE_ROWS` |
| Test names | State the behavior | `fails_before_acting_when_variable_unresolved` |
| Product name in UI and docs | Read from one constant until OP-1 closes | `PRODUCT_NAME` |

A rune module and a component never share a stem (`toast.svelte.ts` next to `Toast.svelte` collides on case-insensitive file systems, NFR-9).

## 4. Errors

Libraries use `thiserror`; `anyhow` appears only in binaries (`noj-cli` `main`, `src-tauri` setup) at the point where an error is turned into an exit code or a dialog (TS-§10).

### 4.1 Typed errors per crate

| Crate | Error type | Examples |
|---|---|---|
| `noj-core` | `ValidationError`, `ParseError` | missing target, unknown variable, circular `runTest` (R2.5, R2.7) |
| `noj-driver` | `DriverError` | `Timeout`, `Cancelled`, `TargetClosed`, `Protocol { method, code }`, `BrowserNotFound`, `CapabilityAbsent`, `LaunchFailed` |
| `noj-store` | `StoreError` | `UnsupportedSchemaVersion`, `DbLocked`, `Io { path }`, `Corrupt` |
| `noj-engine` | `EngineError` | wraps the above with `#[from]`; adds `UnresolvedVariable { name }`, `AmbiguousLocator`, `RestrictedMode` |

Rules:

- Expected outcomes of a test are values, not errors: a failed assertion or a locator that never matched is a `StepStatus::Failed` with evidence (R5.1, R5.3). Errors are for things that stop the run: browser crash, hung call past its timeout, store failure. The engine maps them to a run status `errored` with a reason (R5.7) and the CLI to exit code 3 (R11.3).
- Distinguish test failure (exit 1) from usage or workspace error (exit 2) from infrastructure error (exit 3) by error variant, not by string matching (R11.3).
- Every variant has a stable code. The text is for humans; code is for the UI, the CLI, and tests.
- Never swallow an error. A `Result` is handled, wrapped with context (`#[source]`), or propagated. `let _ =` on a `Result` needs a comment.
- Add context where the information exists: path for IO, method name for CDP, locator and frame for resolution, step id for the engine.
- No `unwrap` or `expect` outside tests. An `expect` that documents a true invariant (for example a regex literal compiled once) is allowed with the reason in the message and an `#[allow]` that names the reason.
- Any value that came from a page (DOM text, console messages, URLs) is data in an error, never part of a format string used as a code path, a file name, or a SQL fragment.

### 4.2 Errors across IPC

```rust
#[derive(Debug, thiserror::Error, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[error("{code}: {message}")]
pub struct IpcError {
    pub code: ErrorCode,          // stable enum, serialized as SCREAMING_SNAKE_CASE
    pub message: String,          // already masked, user-facing wording
    pub details: Option<serde_json::Value>, // masked, never a secret
}
```

- Commands return `Result<T, IpcError>`. The conversion from crate errors lives in `src-tauri` and applies the masking filter before serialization (R7.5, R9.6).
- The UI switches on `code`, never on `message`. User-facing wording follows [UI guidelines](../design/ui-guidelines.md).
- A secret value never appears in an error, a `Debug` output, or a log field. `Secret` has no `Serialize` impl and a masked `Debug` and `Display` ([security](security-standards.md#5-secrets)).

## 5. Async rules

The engine owns the tokio runtime; Tauri and `#[tokio::main]` hand it a handle (TS-§4). `noj-core` is synchronous.

1. **Every driver call has a timeout and a cancellation token.** A hung call ends at its timeout and the run is marked errored (R5.7); stop ends the browser session within 2 s (R5.4). Use `tokio::time::timeout` around the call and `select!` on the token; never an unbounded `await` on the browser.
2. **No blocking on the executor.** `rusqlite`, file IO, `keyring`, process waits, and CPU-heavy work (YAML parse of a large tree, report rendering) run on `spawn_blocking` or on the store's writer thread ([database standards](database-standards.md#2-sqlite-conventions)). The UI thread never touches the database.
3. **No lock held across `.await`.** Use `tokio::sync` primitives only when a lock must span an await, and then document why. Prefer message passing (bounded `mpsc`) over shared state.
4. **Bounded channels everywhere.** Results go to the store over a bounded channel so a step never waits on disk (R12.4). A full channel applies back-pressure or drops with a counted `tracing` event, never grows without limit.
5. **Structured concurrency.** Every spawned task belongs to a `JoinSet` or a handle owned by its parent and ends when the run ends. No detached `tokio::spawn` that outlives a run. Cancellation propagates parent to child through `CancellationToken`.
6. **Steps run strictly in order.** Parallelism exists only between tests, one task per worker, bounded by the memory-aware worker count (R5.6, R10.3, R12.6).
7. **Cleanup is not cancellable.** Closing the browser, deleting the temp profile, and flushing results run in a `Drop` guard plus an explicit async `shutdown`; the same code path serves run end, cancel, and app exit (R6.4).
8. **Time through the `Clock` port.** Auto-wait polling, retries, and timeouts use it so tests run on a paused clock.
9. **Cancel safety is stated.** An `async fn` that is not cancel safe says so in its doc comment and is never used inside `select!` branches that may drop it mid-way.
10. **Events are ordered.** Engine events for one run flow through one ordered channel; consumers (GUI channel, CLI printer, report writer) never reorder them.

## 6. Logging

- `tracing` with structured fields; event names are short constants (`step.finished`), not interpolated sentences. Levels `error`, `warn`, `info`, `debug`; `trace` is off in release.
- Local only (D8, R17.4): a rolling file in the app data folder and stderr for the CLI. No network sink, no crash upload.
- Masking is applied once, at the sink, by the filter owned by `noj-engine` (TS-§9). Code still must not put secret values in fields: the `Secret` type makes that a compile error for `Serialize` and prints `***` for `Debug`.
- `info` and above never log page content (DOM, console text, request bodies) or CDP payloads. `debug` may log CDP method names and ids, not parameters that contain typed text.
- The CDP browser WebSocket URL is a capability: never logged ([security](security-standards.md#4-the-cdp-port)).
- `print!`, `println!`, and `eprintln!` are lint errors in library crates. The CLI prints through one output module that handles `--verbose` (R11.6).

## 7. Validation at boundaries

- **Files:** every workspace file is parsed into typed structs with `serde`, then validated, before it reaches the engine. A newer `schemaVersion` opens read-only with `UNSUPPORTED_SCHEMA_VERSION` (R1.4). Unknown keys are preserved ([database standards](database-standards.md#6-workspace-file-standards)).
- **Paths:** workspace-relative references go through `WorkspacePath::resolve`; no raw `PathBuf::join` with data from a file, an import, or the UI ([security](security-standards.md#6-paths-and-files)).
- **IPC:** Rust deserializes typed arguments; ids are parsed into newtypes at the command edge; strings have length caps where they are stored.
- **Page data:** everything that returns from the browser (recorder messages, evaluation results, evidence) is parsed into typed structs with size caps and treated as untrusted data ([security](security-standards.md#3-untrusted-pages-and-the-recorder-bridge)).
- **Variables:** `{{name}}` resolution is a pure function in `noj-core`; an unresolved name fails the step before acting and names the variable (R7.7).

## 8. Dependencies

- Each new crate or npm package is justified in its PR: need, alternatives, size delta, license, maintenance state. The installer budget (R12.1) and cold start (R12.2) are checked when the dependency touches the shell, the UI runtime, or the driver (TS-§13 rule 5).
- Optional capabilities sit behind Cargo features so earlier installers do not pay: `webdriver` (Fase 3), `scripting` (Fase 4) (TS-§6, TS-§8).
- Licenses must pass `cargo deny`; the SBOM job must stay green (R17.2).
- No dependency may send network traffic on its own, add telemetry, or download a binary at build or run time (D1, D8).
- Tauri crates and `@tauri-apps/*` packages move together on matching minor versions (TS-§13 rule 1).
- Build scripts and proc macros are reviewed like code; a new crate with a `build.rs` is called out in the PR.

## 9. Tauri host (`src-tauri`)

- A command is a thin adapter: parse arguments, call a service owned by the engine or store, convert the result. No business logic, no SQL, no file parsing in `src-tauri`.
- Commands never block. Long work returns a handle at once and reports through a run event stream.
- Run progress and recorder step lists stream over a Tauri `Channel` created per run (ordered, built for streaming); the global event system is for small notifications such as "workspace file changed" (R1.5).
- Commands take ids and enums where possible, not paths or URLs. The few that take a path validate it at the edge ([security](security-standards.md#7-tauri-host-and-webview)).
- Every command is listed in `AppManifest::commands` and granted in a capability file; a command not listed there is reachable by every window and webview by default, so the CI check compares the registered handler list with the manifest list.
- IPC types are generated from Rust, not hand-written twice. The generator is chosen in the prototype (TS-§3); generated files are committed and a CI step fails when they are stale.

## 10. Svelte and TypeScript state rules

Svelte 5 runes only; plain Svelte SPA built with Vite, no SvelteKit routing or SSR (TS-§3).

1. **The UI holds view state only.** Test files, run state, validation, and variable resolution live in Rust. The UI sends commands and renders what comes back (TS-§3 rule 1).
2. **Runes only.** `$props`, `$state`, `$derived`, `$effect`, `$bindable`; callback props; `{#snippet}` and `{@render}`; `onclick` attributes. Never `export let`, `$:`, `on:`, `<slot>`, `createEventDispatcher`, `writable` stores, or `$store` syntax in new code.
3. **`$derived` before `$effect`.** An effect is for talking to the outside (DOM measurement, focus, subscriptions) and returns a cleanup. Never assign state inside an effect to mirror other state; derive it.
4. **Shared state lives in `*.svelte.ts` modules** that export an object or a class instance with `$state` fields. Mutate its properties; never reassign an exported binding. One module per concern (selection, undo stack, run view, settings).
5. **Large payloads use `$state.raw`.** The step list of a 1,000-step test and history pages are replaced wholesale from Rust, not deeply proxied. Check against the keystroke budget in the prototype (R12.5).
6. **No Svelte reactivity in `$state` classes that cross IPC.** Payload types are plain data; view models wrap them.
7. **Virtualize lists** (steps, history, console, network) and expose `aria-rowcount` and `aria-rowindex` (R12.5, NFR-8, RSK-25). Anything not needed for first paint loads on first use (R12.2).
8. **Undo and redo are a command stack** in the UI over the core's edit commands (R2.3). A command has `apply`, `revert`, and a label that is announced to assistive technology.
9. **One IPC module.** Components never call `invoke` directly. `ui/src/lib/ipc/` wraps each command with its generated types and maps `IpcError.code` to UI messages. Component tests mock this module or use `mockIPC`.
10. **Streams are batched.** Run and recorder events are applied in one pass per animation frame so a fast run does not re-render per event.
11. **Page text is text.** Console lines, DOM snippets, URLs, and titles render through text interpolation only; `{@html}` is forbidden.
12. **Every drag has a non-drag path** (move up and down commands, `Alt+Up` and `Alt+Down`, R2.4). Status is never color alone: icon and text (NFR-8).
13. **Use only features that exist in all three WebViews** (WebView2, WKWebView, WebKitGTK). Anything newer is checked on macOS and Linux before those platforms ship (NFR-9, TS-§14 risk 7).
14. **Exhaustive matches.** Discriminated unions that mirror Rust enums end their `switch` with a `satisfies never` default so a new variant is a compile error.

## 11. Directory layout

```text
Cargo.toml  rust-toolchain.toml  deny.toml  clippy.toml
crates/
  noj-core/    src/  tests/
  noj-engine/  src/  tests/
  noj-driver/  src/{port, cdp, webdriver, fake}  tests/
  noj-store/   src/  migrations/  tests/
  noj-cli/     src/  tests/
src-tauri/    src/  capabilities/  build.rs  tauri.conf.json
ui/           src/lib/{ipc, state, components, views}  src/App.svelte
fixtures/     site/  server/  workspaces/                (dev only, see testing strategy)
acceptance/   workspace of the R18 reference suites      (no credentials, R18.13)
```

- A crate exposes its public surface from `lib.rs` re-exports only; modules not re-exported are private.
- Unit tests sit beside the code in `#[cfg(test)] mod tests`; integration tests in `crates/<name>/tests/`. Details in [testing strategy](testing-strategy.md#3-organization).

## 12. Comments and docs

- `///` on every public item: what it does, invariants, error variants, cancel safety for async functions. Do not narrate the obvious.
- A deliberate simplification with a known ceiling is marked `// ponytail: <ceiling>, <upgrade path>` and gets a tracking issue.
- Behavior or contract change updates the matching doc in the same PR (requirements text changes only through the product owner).
- User-visible strings come from one place per crate or UI module so wording and localization stay possible without a search.

## 13. Code review checklist

- [ ] Layer rule holds: no `tauri` below `src-tauri`, no CDP type above the port, SQL and file IO only in `noj-store`.
- [ ] `noj-core` change adds no IO and no async.
- [ ] Errors typed with stable codes; test failure, usage error, and infrastructure error stay distinct.
- [ ] No `unwrap`, `expect`, `todo!`, `dbg!`, or `println!` outside tests; no new `unsafe`.
- [ ] Every driver call has a timeout and a cancellation token; no blocking call on the executor; no lock across `.await`.
- [ ] Spawned tasks are owned and end with the run; cleanup runs on end, cancel, and app exit (R6.4).
- [ ] Time, randomness, secrets, and browser come through ports; the test uses a paused clock or fake driver where relevant.
- [ ] Inputs from files, pages, IPC, and imports are validated and size-capped; paths go through `WorkspacePath`.
- [ ] No secret in logs, errors, fixtures, snapshots, or artifacts; `Secret` used for secret values (R7.5, R18.13).
- [ ] New command is in `AppManifest::commands` and the capability file; takes ids or enums where possible.
- [ ] UI: runes only, state lives in `.svelte.ts` modules, no direct `invoke`, no `{@html}`, lists virtualized, drag has a keyboard path.
- [ ] Accessibility: names, roles, focus order, live announcements for run progress ([UI guidelines](../design/ui-guidelines.md#9-accessibility-wcag-22-aa)).
- [ ] Budget impact considered for installer, cold start, idle memory, step overhead (R12.1-R12.5); measured if the change touches shell, UI runtime, or driver.
- [ ] New dependency justified or none added; features keep optional code out of earlier installers.
- [ ] Tests at the right level ([testing strategy](testing-strategy.md)); no retry or sleep added to hide a flaky test.
- [ ] Docs updated; schema or file-format change has a migration and a golden file.
