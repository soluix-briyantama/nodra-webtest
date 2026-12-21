# 0008. One engine for GUI and CLI

## Status

Accepted (D7).

## Context

CI results must equal desktop results (R11.2, NFR-6). Two implementations of step semantics, waiting, and result recording drift apart. The CLI must run without a display and without the Tauri runtime (R11.4), so the engine cannot depend on the UI host.

## Decision

- `noj-engine` is the only place where tests run: step execution, auto-wait (D10), locator resolution, retries, soft-fail, cancellation, result recording, and secret masking.
- `noj-core` (domain, steps, locators; no IO) and `noj-engine` do not depend on `tauri`, the UI, or `clap`.
- Two thin hosts call the engine:
  - `src-tauri`: IPC commands in, engine events out to the UI.
  - `noj-cli`: separate binary, parses arguments, calls the engine, prints progress, sets exit codes (R11.1, R11.3, R11.6). It does not link Tauri.
- The engine talks to the outside through ports: `BrowserDriver` ([ADR-0004](0004-driver-port-cdp-and-webdriver.md)), workspace and history repositories in `noj-store` ([ADR-0005](0005-text-workspace-and-sqlite-split.md)), a secrets source, a clock, and an event sink.
- Run progress is an event stream. The GUI renders it live; the CLI prints it; reports consume it (R9, R11.6).
- Parallelism is between tests only, one browser instance per worker; steps in a test are strictly sequential (R5.6, R10.3).
- Secrets: GUI reads the OS credential store; the CLI reads it, or environment variables when the store is unavailable (R11.5).
- Parity is tested: a golden workspace runs through the engine twice, from the GUI host path and from `noj-cli`, and step results compare equal except timestamps and durations.

## Consequences

- Positive: one behavior to learn, test, and fix; a CI failure reproduces on the desktop.
- The engine API must stay free of UI concepts (selection, panels); features such as "run selected steps" or "run from here" are expressed as run plans (R5.4), not UI calls.
- Pause, resume, and step-over are engine states controlled through commands; the CLI never uses them but the contract is shared.
- Two binaries are built and signed; `noj-cli` stays small because it carries no UI (R12.1 applies to the installer, and the CLI ships in the same package).
- Architecture tests in CI forbid `tauri` in the dependency tree of `noj-core`, `noj-engine`, `noj-driver`, `noj-store`, and `noj-cli`.

## Alternatives considered

- **CLI shells out to the GUI binary headlessly**: needs a display stack and the Tauri runtime; violates R11.4.
- **Separate CLI runner implementation**: drift is the problem this decision prevents.
- **Engine as a long-lived local service that GUI and CLI call**: extra process and port, security surface, and a failure mode for CI; not needed for single-user local runs.
- **Engine inside the Tauri crate**: the CLI could not avoid linking the UI.
