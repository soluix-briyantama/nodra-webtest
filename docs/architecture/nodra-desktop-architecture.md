# NODRA Desktop Architecture

**Architecture proposal:** Tauri 2 + Svelte 5 + TypeScript + Rust  
**Target operating systems:** Windows, macOS, and Linux  
**Document status:** Proposed — validate the open technical spikes before implementation  
**Last reviewed:** 20 December 2026

---

## 1. Executive summary

NODRA is planned as two developer-tool products with a shared desktop foundation:

1. **NODRA API** — an API client and testing workspace inspired by Postman and Bruno.
2. **NODRA Automate** — a browser automation and test-authoring workspace inspired by Selenium IDE and Katalon.

The recommended foundation is **Tauri 2 + Svelte 5 + TypeScript + Rust**. Each product should be independently packaged and released, while reusing shared UI packages, Rust crates, storage abstractions, telemetry, and desktop integrations.

The main architectural split is:

- **Svelte** owns presentation, interaction, editor experiences, and client-side view state.
- **Tauri 2** owns the desktop application boundary, window lifecycle, permissions, and controlled IPC.
- **Rust** owns domain operations, persistence, networking, job orchestration, and process supervision.
- **Playwright running in a Node.js sidecar** executes browser automation. It is a separate runtime, not part of the Tauri WebView.

This split keeps the API engine independent from the browser automation engine. It also avoids writing a browser engine or an HTTP stack from scratch.

## 2. Goals and non-goals

### Goals

- Ship desktop applications for Windows, macOS, and Linux from a shared codebase.
- Keep product interfaces responsive during long-running requests and test runs.
- Keep networking, secrets, and filesystem operations out of the untrusted UI layer.
- Support local-first workspaces and projects.
- Allow the API and automation products to evolve and release independently.
- Keep the automation engine replaceable so Playwright and a future Selenium/WebDriver adapter can coexist.
- Provide a clear path to future team collaboration or remote execution without requiring a backend service for the initial local-first release.

### Non-goals for the first release

- Building a browser engine or browser rendering stack.
- Reimplementing HTTP, WebSocket, or gRPC protocols from scratch.
- Shipping a cloud collaboration backend before the local workflows are stable.
- Making every feature a plugin from day one.
- Guaranteeing identical rendering across all operating systems. Tauri uses the operating system's WebView, so platform-specific validation is required.

## 3. Architecture at a glance

```mermaid
flowchart TB
    subgraph Desktop[Independent desktop products]
      API[NODRA API]
      AUTO[NODRA Automate]
    end

    subgraph UI[Shared Svelte frontend packages]
      UIKIT[Design system / shared components]
      APIUI[API workspace UI]
      AUTOUI[Automation workspace UI]
      EDITORS[Editors / diff / JSON / code views]
    end

    subgraph Tauri[Tauri 2 application boundary]
      WINDOWS[Windows, menus, tray, dialogs]
      IPC[Typed commands / channels / events]
      PERMS[Capabilities and permissions]
    end

    subgraph Rust[Rust application core]
      APP[Application services]
      DOMAIN[Domain models and use cases]
      STORE[Workspace and persistence services]
      APIENGINE[API execution engine]
      SUPERVISOR[Automation process supervisor]
    end

    subgraph Runtime[Execution runtimes]
      HTTP[reqwest / Tokio]
      WS[tokio-tungstenite]
      GRPC[tonic — optional capability]
      NODE[Node.js runner sidecar]
      PW[Playwright]
      BROWSERS[Chromium / Firefox / WebKit]
    end

    DB[(SQLite workspace database)]
    FILES[(Workspace files and artifacts)]
    SECRETS[(OS-backed secret store / encrypted vault)]

    API --> APIUI
    AUTO --> AUTOUI
    APIUI --> UIKIT
    AUTOUI --> UIKIT
    APIUI --> EDITORS
    AUTOUI --> EDITORS
    APIUI --> IPC
    AUTOUI --> IPC
    IPC --> APP
    PERMS -. constrains .-> IPC
    WINDOWS --> IPC
    APP --> DOMAIN
    APP --> STORE
    APP --> APIENGINE
    APP --> SUPERVISOR
    STORE --> DB
    STORE --> FILES
    STORE --> SECRETS
    APIENGINE --> HTTP
    APIENGINE --> WS
    APIENGINE --> GRPC
    SUPERVISOR --> NODE
    NODE --> PW
    PW --> BROWSERS
```

### Runtime boundaries

| Boundary | Responsibility | Must not own |
|---|---|---|
| Svelte UI | Screens, editors, navigation, view state, user interactions | Secrets, unrestricted filesystem access, network execution policy |
| Tauri host | Window lifecycle, native integrations, IPC registration, permissions | Product-specific business rules |
| Rust core | Domain use cases, storage, API execution, job lifecycle, process supervision | UI layout and component state |
| Playwright sidecar | Browser sessions, page interaction, recording, screenshots, traces | Desktop window lifecycle or application workspace persistence |
| Browser processes | Actual page rendering and browser automation | NODRA workspace ownership |

## 4. Technology decisions

| Layer | Proposed technology | Responsibility / rationale |
|---|---|---|
| Desktop shell | Tauri 2 | Native desktop packaging, windows, IPC, permissions, plugins |
| UI framework | Svelte 5 | Reactive component UI and compact application structure |
| UI language | TypeScript | Typed frontend contracts and editor integrations |
| Frontend build | Vite | Bundling the Svelte frontend for the Tauri WebView |
| Core language | Rust | Application services, networking, persistence, orchestration |
| Async runtime | Tokio through Tauri's async runtime integration | Async I/O and concurrent jobs |
| HTTP | `reqwest` | HTTP client, TLS, redirects, proxy, cookies, request/response bodies |
| WebSocket | `tokio-tungstenite` | Async WebSocket connections |
| gRPC | `tonic` | Optional native gRPC client capability |
| Local database | SQLite through `sqlx` | Workspace metadata, collections, projects, history metadata, migrations |
| Browser automation | Playwright Library for Node.js | Browser automation and test execution |
| Automation process | Node.js sidecar | Isolates Playwright and browser lifecycle from the Rust core |
| Local artifacts | Filesystem managed by Rust | Screenshots, traces, downloads, large response bodies, reports |
| Secret storage | OS-backed credential store or encrypted vault behind an interface | Prevents plaintext secrets in the frontend and ordinary database fields |

Tauri's official project generator includes a Svelte template and supports TypeScript-based frontend projects. Svelte 5 uses runes such as `$state` for reactive state. See [Tauri — Create a Project](https://v2.tauri.app/start/create-project/) and [Svelte — What are runes?](https://svelte.dev/docs/svelte/what-are-runes).

### Important frontend choice

Use **Svelte + Vite** as the default desktop UI rather than introducing SvelteKit server-side rendering. A desktop WebView does not need an application server for its primary UI. SvelteKit remains an option if the product later needs route-based static generation or a shared web deployment; in that case, use its static adapter and verify the Tauri build output. See [SvelteKit — Static site generation](https://svelte.dev/docs/kit/adapter-static).

## 5. Product decomposition

### 5.1 NODRA API

The API product should be implemented as a separate application experience on top of shared desktop infrastructure.

**Core capabilities**

- Workspaces and collections.
- HTTP requests: method, URL, query parameters, headers, authentication, and body.
- Environment variables and variable resolution.
- Cookie management.
- Proxy and TLS configuration.
- Request history and saved examples.
- Response inspector for headers, status, timing, and body.
- WebSocket client.
- GraphQL over HTTP.
- gRPC client as a later capability.
- Collection runner and assertions.
- Import/export adapters for supported collection formats.

**Execution flow**

1. The UI submits a normalized request definition to a Rust command.
2. Rust validates the request, resolves environment references, and obtains required secrets.
3. The API engine executes it using a reusable async HTTP client.
4. Rust streams progress and large response chunks through a Tauri channel where appropriate.
5. Rust persists request metadata and selected artifacts.
6. The UI renders the response and execution timeline.

Use reusable `reqwest::Client` instances per compatible configuration rather than creating a new client for every request. The `reqwest` documentation describes its async client, TLS, proxy, cookie, redirect, and connection-pooling capabilities. For WebSocket work, `tokio-tungstenite` provides Tokio integration. For gRPC, `tonic` is a possible Rust implementation.

References: [reqwest](https://docs.rs/reqwest/latest/reqwest/), [tokio-tungstenite](https://docs.rs/tokio-tungstenite/latest/tokio_tungstenite/), [tonic](https://docs.rs/tonic/latest/tonic/).

### 5.2 NODRA Automate

The automation product should have its own domain model and runner lifecycle. Do not couple the UI directly to Playwright-specific types.

**Core capabilities**

- Projects, suites, test cases, and reusable steps.
- Browser and execution configuration.
- Test authoring and step editing.
- Locator strategies and assertions.
- Browser sessions and run queue.
- Screenshots, downloads, logs, traces, and reports.
- Recording and playback as incremental capabilities.
- Parallel execution with explicit resource limits.
- CI-friendly project and test formats.

**Recommended initial engine: Playwright**

Use the Playwright Library from a Node.js runner process. Playwright supports Chromium, Firefox, and WebKit automation, and its browser binaries are installed separately from the library. Each Playwright version expects compatible browser binaries, so pin the Playwright version and manage browser installation as part of the runner lifecycle.

Use separate Playwright `BrowserContext` instances for isolated test sessions. Browser contexts provide isolated sessions and avoid sharing cookies or local storage between tests unless the user explicitly configures reuse.

References: [Playwright Library](https://playwright.dev/docs/library), [Playwright Browsers](https://playwright.dev/docs/browsers), [Browser Contexts and Isolation](https://playwright.dev/docs/browser-contexts).

**Selenium compatibility path**

Keep a domain-level automation interface, for example `AutomationEngine`, with operations such as `start_session`, `run_step`, `capture_artifact`, `cancel_run`, and `close_session`. Implement Playwright first. A future Selenium adapter can communicate with a local or remote W3C WebDriver endpoint without changing the test-authoring UI or project model.

Do not build Selenium support into the initial execution path unless an explicit compatibility requirement demands it. Treat remote Selenium Grid support as a separate engine adapter and integration milestone.

### 5.3 Shared platform capabilities

Shared capabilities should be reusable, but not force the two products into one tightly coupled application.

- Desktop shell and window lifecycle.
- Design system, navigation patterns, command palette, notifications, and settings UI.
- Workspace identity and local profile management.
- Database migration utilities and file artifact management.
- Secret-store abstraction.
- Logging, diagnostics, crash reporting hooks, and export/import utilities.
- Update checks and release metadata.

## 6. Repository and package layout

Recommended monorepo structure:

```text
nodra/
├── apps/
│   ├── api/
│   │   ├── src/                    # Svelte API product UI
│   │   └── src-tauri/              # API app Tauri configuration and entry point
│   └── automate/
│       ├── src/                    # Svelte automation product UI
│       └── src-tauri/              # Automation app Tauri configuration and entry point
│
├── packages/
│   ├── ui/                         # Shared Svelte components and design tokens
│   ├── frontend-contracts/          # Shared TypeScript DTOs and command wrappers
│   ├── editor/                     # Code, JSON, diff, and syntax editor adapters
│   └── test-utils/                  # Frontend fixtures and testing helpers
│
├── crates/
│   ├── nodra-domain/               # Product-neutral domain primitives and errors
│   ├── nodra-app-core/             # Use cases and application services
│   ├── nodra-storage/              # SQLite repositories, migrations, artifact metadata
│   ├── nodra-secrets/              # Secret-store interface and platform implementation
│   ├── nodra-api-engine/           # HTTP, WebSocket, and gRPC adapters
│   ├── nodra-automation-contracts/ # Engine-neutral automation models and protocol
│   └── nodra-tauri-adapter/        # Tauri commands, channels, events, and app state
│
├── services/
│   └── playwright-runner/          # Node.js + TypeScript sidecar
│       ├── src/
│       ├── package.json
│       └── tsconfig.json
│
├── schemas/                        # Versioned IPC and sidecar protocol schemas
├── docs/                           # ADRs, product specs, release runbooks
├── Cargo.toml                      # Rust workspace
├── pnpm-workspace.yaml             # Frontend and sidecar workspace
└── README.md
```

**Repository rules**

- Each desktop app has its own Tauri configuration, bundle identifier, capabilities, and release pipeline.
- Shared Rust crates must not depend on a particular Tauri window or frontend component.
- Product-specific business rules stay inside the corresponding product service/module.
- Keep the automation sidecar independently buildable and testable.
- Version IPC and sidecar protocol contracts explicitly.
- Prefer a small number of stable shared packages over a large collection of premature abstractions.

## 7. IPC and background-job design

Tauri provides commands for request/response calls and events for notifications. Its documentation recommends channels for streaming data such as streamed HTTP responses. Events are not intended for high-throughput streaming and carry JSON payloads; avoid sending large response bodies through ordinary events.

References: [Calling Rust from the Frontend](https://v2.tauri.app/develop/calling-rust/) and [Calling the Frontend from Rust](https://v2.tauri.app/develop/calling-frontend/).

### IPC conventions

| Mechanism | Use it for | Examples |
|---|---|---|
| Command | One request with a result or error | `api.execute`, `workspace.open`, `automation.start_run` |
| Channel | Ordered streaming or chunked data | Response body chunks, run output, progress stream |
| Event | Low-volume notifications | `run.finished`, `workspace.changed`, `update.available` |

### Command contract principles

- Use explicit request and response DTOs. Do not expose Rust internal structs directly as public IPC contracts.
- Include a `request_id` or `job_id` for long-running work.
- Return structured error codes and safe messages; do not leak raw secrets or internal paths.
- Make cancellation explicit, e.g. `jobs.cancel(job_id)`.
- Validate all input in Rust even when the UI already validates it.
- Use pagination or chunked reads for histories and large collections.
- Do not serialize large binary artifacts as base64 JSON when a file reference or channel is more appropriate.

Example command names (illustrative, not final API):

```text
workspace.list
workspace.open
collection.save
api.execute
api.cancel
api.response.read_chunk
automation.project.open
automation.start_run
automation.cancel_run
automation.artifact.open
```

### Long-running job lifecycle

```mermaid
stateDiagram-v2
    [*] --> Queued
    Queued --> Running
    Running --> Succeeded
    Running --> Failed
    Running --> Cancelling
    Cancelling --> Cancelled
    Running --> TimedOut
    Failed --> [*]
    Succeeded --> [*]
    Cancelled --> [*]
    TimedOut --> [*]
```

Every job should have a stable ID, timestamps, status, cancellation handle, bounded output buffers, and artifact references. The UI should be able to reconnect to the job state after a panel is closed or reopened.

## 8. Playwright sidecar protocol

The Rust core should own sidecar lifecycle. The sidecar owns Playwright and browser processes.

**Proposed communication:** versioned JSON-RPC-style messages over standard input/output. Reserve `stdout` for protocol messages and send diagnostic logs to `stderr`.

Example message shape:

```json
{
  "protocol_version": 1,
  "request_id": "req_01J...",
  "method": "session.start",
  "params": {
    "browser": "chromium",
    "headless": false
  }
}
```

Runner output should be normalized into engine-neutral records:

```json
{
  "protocol_version": 1,
  "request_id": "req_01J...",
  "type": "run.progress",
  "data": {
    "run_id": "run_123",
    "step_id": "step_04",
    "status": "running"
  }
}
```

**Sidecar responsibilities**

- Start and stop browser processes.
- Create and dispose browser contexts and pages.
- Execute test steps and return normalized outcomes.
- Stream console output, network events, and step status.
- Capture screenshots, traces, downloads, and other artifacts.
- Enforce run timeouts and respond to cancellation.
- Report runtime and browser version information.

**Rust supervisor responsibilities**

- Locate and launch the correct sidecar binary.
- Negotiate protocol version and runner capabilities.
- Track process health and active sessions.
- Apply concurrency limits and cancellation.
- Validate messages and map them to application jobs.
- Persist run metadata and artifact references.
- Restart a crashed runner safely; never silently mark an incomplete run as successful.

Tauri supports bundling external binaries as sidecars. Sidecar binaries need target-specific names for the platform architecture, and the shell plugin requires explicit permission to execute or spawn the configured sidecar. This means the release pipeline must produce and test runner artifacts for every supported target. See [Tauri — Embedding External Binaries](https://v2.tauri.app/develop/sidecar/).

### Browser installation strategy

Do not assume that shipping the Node runner automatically ships the browser binaries. Playwright browser binaries are version-specific and may require operating-system dependencies, particularly on Linux.

Recommended initial approach:

1. Pin the Playwright package version.
2. On first use, offer a browser-runtime setup step.
3. Download only the browser engines selected by the user or product edition.
4. Verify checksums/signatures where available and store browser files in an application-managed cache.
5. Check browser/runtime compatibility after application updates.
6. Provide a diagnostic screen for missing Linux libraries and failed browser launches.

A release spike must decide whether browser binaries are downloaded on demand, installed by a managed bootstrapper, or bundled in selected enterprise/offline distributions. Measure installer size and first-run experience before finalizing this decision.

## 9. Persistence and file storage

Use SQLite for structured local workspace data and the filesystem for large artifacts.

### SQLite is appropriate for

- Workspaces, folders, collections, requests, environments, projects, test suites, and test cases.
- Run metadata and history indexes.
- User preferences and non-secret configuration.
- Migration version tracking.

### Filesystem artifacts are appropriate for

- Large HTTP response bodies.
- Screenshots and browser traces.
- Downloads and generated reports.
- Attachments and imported source files.

Store artifact metadata and references in SQLite; avoid placing large binary payloads directly into frequently queried tables. Use stable application-managed directories and atomic writes for artifact creation.

`sqlx` is a candidate async SQL toolkit and supports SQLite. Confirm its feature flags and runtime configuration against the selected Tokio setup. See [SQLx documentation](https://docs.rs/sqlx/latest/sqlx/).

### Secrets

- Never store API keys, passwords, cookies, or tokens in Svelte state longer than necessary.
- Never log authorization headers, cookies, passwords, or resolved secret values.
- Store secret references in workspace records and secret values in an OS-backed credential store or encrypted vault.
- Redact secrets in request history and export files by default.
- Make secret inclusion in exports an explicit action.
- Introduce a `SecretStore` interface so the backend implementation can be selected and replaced without changing product modules.

The exact credential-store implementation is an implementation spike and must be validated on Windows, macOS, and Linux before committing to a specific library.

## 10. Security model

Tauri separates the Rust core from the frontend WebView through IPC. Frontend access to core and plugin functionality is controlled through capabilities and permissions. Treat the frontend as a lower-trust boundary and Rust as the enforcement point.

References: [Tauri Security](https://v2.tauri.app/security/), [Capabilities](https://v2.tauri.app/security/capabilities/), [Content Security Policy](https://v2.tauri.app/security/csp/).

### Required controls

1. **Least-privilege capabilities** — grant only the commands and plugin permissions each window needs. Do not give every window filesystem or shell access by default.
2. **Strict CSP** — allow only required sources. Avoid remote scripts and CDN-loaded executable code in the desktop UI.
3. **Input validation** — validate URLs, file paths, runner arguments, import files, and IPC payloads in Rust.
4. **Shell safety** — launch only the configured sidecar executable; pass arguments as structured arguments, never interpolate user input into a shell command.
5. **Secret handling** — redact credentials in logs, errors, history, exports, and crash metadata.
6. **Artifact access** — scope file access to the application workspace and user-selected locations.
7. **Dependency hygiene** — pin critical runtime versions, audit dependencies, and keep an SBOM/release inventory.
8. **Untrusted collections and scripts** — imported collections, test projects, and user scripts must be treated as untrusted input. Do not execute scripts with unrestricted access to the host environment.
9. **Network behavior** — make proxy, certificate, redirect, and private-network behavior explicit. API tools legitimately need to reach localhost and internal environments, so network restrictions must not silently break those workflows.

### Capability separation

At minimum, define separate capability profiles for:

- Main product window.
- File import/export dialogs.
- Automation runner management.
- Any future plugin or extension host.

Do not expose shell execution to the general frontend. Prefer a Rust-owned runner manager that accepts a small, validated set of operations.

## 11. Cross-platform strategy

Tauri uses the platform WebView rather than bundling one universal browser engine:

- Windows: Microsoft Edge WebView2.
- macOS: WKWebView.
- Linux: WebKitGTK.

This reduces the need to ship a separate UI browser engine, but it also means WebView versions and rendering behavior differ by operating system. Browser automation uses Playwright-managed browser processes and is separate from the Tauri WebView used to render NODRA itself.

Reference: [Tauri — WebView Versions](https://v2.tauri.app/reference/webview-versions/).

### Supported release matrix — proposed starting point

| OS | Initial architecture target | Packaging and validation |
|---|---|---|
| Windows | x64 | Installer, WebView2 prerequisite validation, code signing |
| macOS | Apple Silicon and Intel if demand justifies it | Signed app, notarization, DMG validation |
| Linux | x86_64 | AppImage and/or distro packages; validate WebKitGTK and browser dependencies |

The matrix is a product decision, not an automatic guarantee. Confirm supported OS minimum versions and distribution formats before the first public release.

### Visual and behavior QA

Maintain a real-device/VM test matrix for:

- Font rendering, text metrics, and editor cursor behavior.
- Native file dialogs and drag-and-drop.
- Window resizing, multiple windows, menus, and keyboard shortcuts.
- Clipboard, deep links, and file associations.
- Large response rendering and virtualized lists.
- Playwright browser installation and launch.
- Linux WebKitGTK dependencies and graphics behavior.

## 12. Build, signing, and release

Use separate pipelines for `nodra-api` and `nodra-automate`, sharing reusable build steps where possible.

### Release pipeline

1. Run formatting, lint, type checking, unit tests, and integration tests.
2. Build frontend assets and Rust application for each target OS/architecture.
3. Build the Playwright sidecar for supported automation targets.
4. Generate installers and bundles.
5. Sign platform artifacts where required.
6. Run installation, startup, upgrade, and uninstall smoke tests on clean machines.
7. Publish checksums, release notes, and dependency inventory.
8. Publish update metadata and signed update artifacts.

Tauri's updater verifies signed update artifacts. Protect the private signing key as a release secret, keep backups in controlled storage, and never commit it to the repository. See [Tauri — Updater](https://v2.tauri.app/plugin/updater/).

### Version alignment

Track these versions explicitly:

- Product application version.
- Tauri version and plugin versions.
- Rust toolchain and lockfile.
- Svelte and frontend dependency lockfile.
- Playwright package version.
- Browser binary revision installed by Playwright.
- Sidecar protocol version.
- Workspace schema version.

The app should detect incompatible runner protocol or workspace schema versions and present an actionable recovery or migration message.

## 13. Testing strategy

| Layer | Test approach | What it should protect |
|---|---|---|
| Rust domain/core | Unit tests | Validation, variable resolution, job state, request semantics |
| Rust storage | Integration tests with temporary SQLite databases | Migrations, repository behavior, transactions |
| API engine | Local mock HTTP/WebSocket/gRPC servers | Headers, redirects, cookies, proxy, timeout, streaming, TLS cases |
| Playwright runner | Node unit and integration tests | Protocol, sessions, cancellation, artifact generation, crash recovery |
| Svelte UI | Component and interaction tests | Editors, forms, navigation, accessibility, state transitions |
| Desktop app | Tauri WebDriver/smoke tests on OS runners | Startup, IPC wiring, native dialogs, packaging, upgrades |
| End-to-end products | Repeatable fixture projects | User journeys from workspace creation to completed execution |

Use Playwright for NODRA Automate's browser automation product. For testing the Tauri desktop shell itself, use Tauri's WebDriver guidance and OS-specific smoke tests rather than assuming the app's internal WebView is identical to a separately launched Playwright browser. See [Tauri — WebDriver testing](https://v2.tauri.app/develop/tests/webdriver/).

## 14. Delivery roadmap

### Phase 0 — Technical validation

- Create a minimal Tauri 2 + Svelte 5 + TypeScript shell.
- Build and launch it on Windows, macOS, and Linux.
- Validate Tauri capabilities and strict CSP.
- Build a Rust HTTP request proof of concept with streaming response handling.
- Build the Node.js Playwright sidecar and verify process lifecycle.
- Validate Playwright browser installation and packaging on all target OSes.
- Benchmark memory, startup time, large response rendering, and parallel browser sessions.

**Exit criteria:** the same source repository can build, launch, and execute a representative API request and one browser test on every supported OS.

### Phase 1 — Shared desktop foundation

- Shared shell, menus, settings, logging, storage, migrations, secret-store abstraction.
- Typed IPC contract and long-running job manager.
- CI build matrix and signed development artifacts.

### Phase 2 — NODRA API MVP

- Workspace and collection model.
- HTTP execution, environment variables, secrets, history, and response inspector.
- Import/export and collection runner foundations.

### Phase 3 — NODRA Automate MVP

- Project and test model.
- Playwright runner sidecar and lifecycle supervisor.
- Browser selection, step execution, screenshots, logs, and basic reports.

### Phase 4 — Hardening and advanced capabilities

- WebSocket and gRPC API support.
- Recording, trace viewer, parallel runs, and CI execution.
- Selenium/WebDriver adapter evaluation.
- Plugin and extension model only after core contracts stabilize.

## 15. Technical spikes and unresolved decisions

These should be answered with prototypes or measurements rather than assumptions.

| Spike | Question | Why it matters |
|---|---|---|
| Browser distribution | Download on demand, managed install, or bundle browsers? | Installer size, offline support, first-run experience |
| Sidecar packaging | How will Node and the runner be built for each target triple? | Reliable Windows/macOS/Linux distribution |
| Linux support | Which distributions and WebKitGTK versions are supported? | Installability and browser launch compatibility |
| Secret storage | Which OS-backed credential store works consistently across targets? | Security and portability |
| Large response handling | What body-size threshold switches from memory to file-backed storage? | Avoid UI and memory pressure |
| Script execution | Which sandbox and permission model is required for user scripts? | Imported content can be untrusted |
| API engine TLS | How will custom CA certificates and client certificates be configured? | Enterprise and internal API compatibility |
| Multi-product release | Separate installers and update channels or one unified shell? | Product positioning and release independence |
| Selenium adapter | Is W3C WebDriver compatibility required for MVP or later? | Scope and runner abstraction |

## 16. Architecture decisions

| ID | Decision | Status |
|---|---|---|
| ADR-001 | Use Tauri 2 as the desktop shell | Proposed |
| ADR-002 | Use Svelte 5 + TypeScript + Vite for desktop UI | Proposed |
| ADR-003 | Use Rust for application core and API execution | Proposed |
| ADR-004 | Ship API and automation as separate desktop products sharing packages/crates | Proposed |
| ADR-005 | Use Playwright via a Node.js sidecar for the first automation engine | Proposed |
| ADR-006 | Keep automation engine contracts vendor-neutral for future Selenium/WebDriver adapter | Proposed |
| ADR-007 | Use SQLite for structured local data and filesystem storage for large artifacts | Proposed |
| ADR-008 | Use commands for request/response, channels for streaming, events for notifications | Proposed |
| ADR-009 | Use least-privilege Tauri capabilities and strict CSP | Required design constraint |

No decision above should be considered final until Phase 0 validates cross-platform packaging and runtime behavior.

## 17. Official documentation references

The architecture is based primarily on these official documentation sources. Check them again when implementation begins because framework APIs and packaging behavior can change.

### Tauri 2

- [Create a Project](https://v2.tauri.app/start/create-project/) — supported frontend templates, including Svelte.
- [Process Model](https://v2.tauri.app/concept/process-model/) — Rust core, frontend WebView, and platform WebView considerations.
- [Calling Rust from the Frontend](https://v2.tauri.app/develop/calling-rust/) — commands and channels.
- [Calling the Frontend from Rust](https://v2.tauri.app/develop/calling-frontend/) — events and frontend notifications.
- [Embedding External Binaries](https://v2.tauri.app/develop/sidecar/) — sidecar bundling and execution permissions.
- [Capabilities](https://v2.tauri.app/security/capabilities/) — window/webview access control.
- [Security](https://v2.tauri.app/security/) — trust boundaries and security model.
- [Content Security Policy](https://v2.tauri.app/security/csp/) — frontend content restrictions.
- [WebView Versions](https://v2.tauri.app/reference/webview-versions/) — Windows, macOS, and Linux WebView implementations.
- [Updater Plugin](https://v2.tauri.app/plugin/updater/) — signed update artifacts.
- [WebDriver Testing](https://v2.tauri.app/develop/tests/webdriver/) — desktop application test automation.

### Svelte

- [Svelte 5 — What are runes?](https://svelte.dev/docs/svelte/what-are-runes) — reactive state model.
- [SvelteKit — Static adapter](https://svelte.dev/docs/kit/adapter-static) — optional route/static generation path if SvelteKit is introduced.

### Rust and execution engines

- [Tokio runtime](https://docs.rs/tokio/latest/tokio/runtime/) — async I/O runtime and task scheduling.
- [reqwest](https://docs.rs/reqwest/latest/reqwest/) — HTTP client capabilities.
- [tokio-tungstenite](https://docs.rs/tokio-tungstenite/latest/tokio_tungstenite/) — asynchronous WebSocket integration.
- [tonic](https://docs.rs/tonic/latest/tonic/) — Rust gRPC implementation.
- [SQLx](https://docs.rs/sqlx/latest/sqlx/) — async SQL toolkit, including SQLite support.

### Playwright

- [Playwright Library](https://playwright.dev/docs/library) — Node.js library usage and browser launch.
- [Browser installation](https://playwright.dev/docs/browsers) — browser binaries and version compatibility.
- [Browser contexts](https://playwright.dev/docs/browser-contexts) — isolated browser sessions.

---

## Appendix A — Prototype acceptance checklist

- [ ] Tauri 2 + Svelte 5 + TypeScript shell runs on all target operating systems.
- [ ] Windows WebView2, macOS WKWebView, and Linux WebKitGTK behavior is covered by smoke tests.
- [ ] Rust can execute an HTTP request without blocking the UI.
- [ ] Large response bodies can be streamed or stored without unbounded frontend memory growth.
- [ ] A Node.js Playwright sidecar can start, report its version, launch a browser, run a test, and shut down cleanly.
- [ ] Cancellation works for both API jobs and automation jobs.
- [ ] Sidecar crash recovery does not lose or misreport job state.
- [ ] Browser installation and updates are reproducible for the pinned Playwright version.
- [ ] Tauri capabilities do not expose broad filesystem or shell permissions to the UI.
- [ ] Secrets are absent from logs, crash reports, ordinary history records, and default exports.
- [ ] Install, update, and uninstall flows are tested on clean machines.

## Appendix B — Short recommendation

Proceed with **Tauri 2 + Svelte 5 + TypeScript + Rust** as the shared desktop foundation. Keep the two products independently packaged. Build the API engine natively in Rust, and run Playwright in a separately managed Node.js sidecar. Prioritize Phase 0 validation—especially WebKitGTK, browser distribution, and sidecar packaging—before committing to a public release plan.

## 18. Industry references and production examples

This section records publicly documented products that use Tauri. These are **implementation references**, not proof that their internal architecture is identical to NODRA's proposal. Prefer first-party engineering posts, official product documentation, and source repositories over third-party app directories.

### 18.1 Closest references for NODRA API

| Product / team | Publicly documented stack or use | Why it matters to NODRA | Primary evidence |
|---|---|---|---|
| **Hoppscotch Desktop** | The Hoppscotch team states that its desktop application is built with Tauri and Rust, wrapping the Hoppscotch web client. Its desktop release was announced for macOS, Windows, and Linux. | The closest product-level precedent for packaging an API development/testing client as a Tauri desktop application. Study its desktop-specific behavior, API workflows, and separation between web client and desktop capabilities. | [Introducing Hoppscotch Desktop](https://hoppscotch.com/blog/introducing-hoppscotch-desktop-application) · [Desktop release notes](https://hoppscotch.com/changelog/08-11-2023) |
| **Yaak** | Its official repository describes it as an API client built with Tauri, Rust, and React. It supports REST, GraphQL, WebSocket, SSE, and gRPC. Its development guide documents a Node.js + Rust monorepo and a Node.js sidecar used by its plugin system, communicating with the app over gRPC. | The strongest architectural reference for NODRA API: native Rust core, API-client domain, local-first workspace, OS keychain integration, plugin extension points, and a separately managed Node.js process. Note that Yaak uses React, not Svelte. | [Official repository](https://github.com/mountain-loop/yaak) · [Development setup and architecture notes](https://github.com/mountain-loop/yaak/blob/main/DEVELOPMENT.md) · [Troubleshooting / Tauri runtime notes](https://yaakapp.featurebase.app/help/articles/5252825-troubleshooting) |
| **Testfully** | Listed in the Tauri community application catalogue as an offline API client and testing tool. | A further API-testing product to inspect for product positioning and offline workflows. The catalogue listing alone is not sufficient evidence for its detailed internal architecture. | [Tauri community application catalogue](https://github.com/tauri-apps/awesome-tauri) |

### 18.2 References for complex desktop developer tools

| Product / team | Publicly documented stack or use | Why it matters to NODRA | Primary evidence |
|---|---|---|---|
| **GitButler** | GitButler engineering posts explicitly describe its desktop client as using Tauri and a Svelte frontend. Its release documentation describes distribution for macOS, Windows, and Linux and records its move to Tauri 2. | Useful reference for a sophisticated multi-panel developer UI, drag-and-drop interactions, frontend/backend debugging, cross-platform packaging, and the practical cost of supporting Linux WebKitGTK and Windows. | [Building Virtual Branches — Svelte + Tauri](https://blog.gitbutler.com/building-virtual-branches) · [Debugging Tauri in VS Code](https://blog.gitbutler.com/debugging-tauri-in-vs-code) · [Release platforms and Tauri 2 migration](https://docs.gitbutler.com/releases) |
| **Aptakube** | Its maker's first-person engineering article explains the decision to build the Kubernetes desktop client with Tauri instead of Electron. The article discusses the developer experience and cross-platform audience. | A useful case study for a data-heavy developer tool that manages external systems. Study the trade-offs from the maker's perspective; it is a product/maker case study, not evidence of a large enterprise adopting Tauri. | [Why I chose Tauri instead of Electron](https://aptabase.com/blog/why-chose-to-build-on-tauri-instead-electron) |

### 18.3 What these examples validate — and what they do not

**Validated by public product evidence:**

- Tauri is used for a desktop API client: Hoppscotch Desktop and Yaak.
- Tauri can support a complex developer-facing desktop UI built with Svelte: GitButler's engineering material documents Svelte + Tauri.
- A Rust/Tauri desktop application can use a separate Node.js process for extensibility: Yaak's development guide documents its Node.js sidecar and gRPC communication.
- Tauri products are distributed across Windows, macOS, and Linux; GitButler's release documentation also records platform-specific packaging and WebKitGTK constraints.
- An independent developer has publicly documented choosing Tauri for a Kubernetes desktop client: Aptakube.

**Not established by these references:**

- They do not prove that Tauri is universally faster than Electron or native GUI frameworks. No controlled, comparable benchmark is provided here.
- They do not prove that every product uses Svelte, or that Svelte is required by Tauri. Yaak uses React; Tauri supports multiple frontend frameworks.
- They do not establish a mature, widely adopted Tauri-based Selenium/Katalon competitor. The examples above are strongest for API clients and general developer tools, not browser-automation IDEs.
- A public app listing does not establish the vendor's legal entity size, enterprise adoption, customer count, or exact production architecture.

### 18.4 Architecture lessons for NODRA

1. **Use Yaak as the closest API architecture study.** Inspect how it separates its Rust application from frontend concerns, stores response bodies, handles secrets, and runs its Node.js plugin process. Do not copy its implementation blindly; verify current code and license terms before reusing anything.
2. **Use Hoppscotch as the API desktop product precedent.** Its public desktop announcement directly confirms the Tauri choice for an API development/testing client.
3. **Use GitButler as the Svelte + Tauri UI precedent.** Study its engineering posts for complex interactions and its release notes for real cross-platform operational constraints.
4. **Keep Playwright as a separate execution runtime.** Yaak demonstrates that a Tauri application can supervise a Node.js sidecar, but its plugin sidecar is not evidence that it uses Playwright. NODRA's Playwright runner remains our own proposed architecture and must be validated independently.
5. **Do not overstate the Selenium comparison.** The references support Tauri as a credible desktop foundation; they do not remove the need to prototype browser lifecycle, recording, debugging, parallel execution, and browser installation for NODRA Automate.

### 18.5 Additional ecosystem catalogue

The community-maintained [Awesome Tauri catalogue](https://github.com/tauri-apps/awesome-tauri) and [community app index](https://tauri.by.simon.hyll.nu/awesome/) contain further examples such as database clients, Kubernetes utilities, Git tools, and API clients. Treat these as discovery indexes. For any product selected as an architectural precedent, confirm its stack and implementation details from that product's own repository or engineering documentation before relying on it.

---

## Appendix C — Industry reference quick links

- [Hoppscotch Desktop announcement](https://hoppscotch.com/blog/introducing-hoppscotch-desktop-application)
- [Hoppscotch Desktop release notes](https://hoppscotch.com/changelog/08-11-2023)
- [Yaak source repository](https://github.com/mountain-loop/yaak)
- [Yaak development guide](https://github.com/mountain-loop/yaak/blob/main/DEVELOPMENT.md)
- [Yaak troubleshooting guide](https://yaakapp.featurebase.app/help/articles/5252825-troubleshooting)
- [GitButler: Building Virtual Branches](https://blog.gitbutler.com/building-virtual-branches)
- [GitButler: Debugging Tauri in VS Code](https://blog.gitbutler.com/debugging-tauri-in-vs-code)
- [GitButler release platforms and Tauri 2 migration](https://docs.gitbutler.com/releases)
- [Aptakube: Why I chose Tauri instead of Electron](https://aptabase.com/blog/why-chose-to-build-on-tauri-instead-electron)
- [Official Tauri application catalogue](https://github.com/tauri-apps/awesome-tauri)
