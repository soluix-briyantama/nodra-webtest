# Requirements: Testlite

> Draft v1 (2026-12-15). Proposed; numbers marked *(proposal)* are validated by the Fase 0 prototype (D11).

## Introduction

Testlite lets QA engineers record, edit, and run browser UI tests on an ordinary laptop. It drives the user's installed Chrome or Edge directly, stores tests as plain text files, keeps run history in SQLite, and runs the same engine from the GUI and the CLI. It is offline: no account, no telemetry.

## Release Phases

| Phase | Theme | Requirements |
|---|---|---|
| Fase 0 | Prototype sign-off | R12.8, R3.1 (spike), R5.1 (spike) |
| Fase 1A | Foundation | R1, R2, R5, R6 (except R6.5), R7.1, R7.2, R7.7, R8 (except R8.6), R9.1-R9.4 (artifact store; retention setting in Fase 2), R12 (R12.6 applies once R10.3 ships), R17 |
| Fase 1B | Record, locate, secrets, widgets | R3, R4, R7.5, R15, R18.1-R18.5 |
| Fase 2 | Automation | R7.3, R7.4, R7.6, R9.4 (retention), R9.5-R9.8, R10, R11, R12.6, R18.6-R18.9 |
| Fase 3 | Resilience and reach | R6.5, R8.6, R13, R16, R18.10-R18.11 |
| Fase 4 | Scripting | R14 |

R18.12 and R18.13 apply from Fase 2 onward. Until R7.5 ships in Fase 1B, Fase 1A tests contain no secrets (R1.6).

## Cross-Requirement Design Decisions

These bind every requirement and SHALL NOT be violated by design or tasks.

- **D1 - No bundled browser.** Testlite uses the Chrome or Edge already installed. It never ships or downloads a browser or a driver binary for Chromium browsers.
- **D2 - Driver port with two adapters.** Execution goes through one `BrowserDriver` port. Adapter 1 speaks the Chrome DevTools Protocol (CDP) directly to Chrome and Edge (Fase 1A). Adapter 2 speaks W3C WebDriver for Firefox (Fase 3); Safari is included only if OP-4 resolves in favor.
- **D3 - Text workspace plus SQLite.** A workspace is a folder; tests, elements, suites, environments, and data are human-readable text files with stable key order that diff cleanly in Git. SQLite holds run history, step results, artifact index, recorder drafts, and locator health. Losing the database loses history only, never tests.
- **D4 - Steps are data.** A test is an ordered list of declarative steps (action, target, value, options). Code is never required. Optional JavaScript steps exist only as a Fase 4 escape hatch (R14).
- **D5 - Multi-locator targets.** An element holds several locators (test id, role and accessible name, label or text, CSS, XPath, position hint) ranked by stability. The engine tries them in rank order. A fallback that succeeds is logged and offered as a repair; the file changes only after the user confirms.
- **D6 - Recorder by injection.** Recording injects a script into the controlled browser through CDP. No browser extension is installed. Events return to the app over the CDP binding.
- **D7 - One engine.** The GUI and CLI call the same Rust engine crate; step semantics, waiting, and results are identical.
- **D8 - No accounts and no telemetry, ever.** Network traffic is only what the tests drive and what the user triggers. Update checks are opt-in and off by default (R17).
- **D9 - Resource budgets are requirements.** Installer, idle memory, cold start, and per-step overhead are measured against a reference machine (R12).
- **D10 - Auto-wait by default.** Before an action the engine waits for the target to be attached, visible, enabled, and stable (not moving) up to a timeout. Fixed sleeps exist but are discouraged and flagged in the editor.
- **D11 - Measured targets.** Every number marked *(proposal)* SHALL be validated on a throwaway prototype on the reference machine before design freeze.
- **D12 - Permanently out of scope.** Cloud grid, accounts, real-time collaboration, mobile-native testing, visual-AI services, load testing, plugin marketplace, bundled browser, solving or evading captchas.

## Glossary

| Term | Meaning |
|---|---|
| Workspace | Folder with `testlite.workspace.yml` and test files |
| Test | Ordered steps with a name, tags, and settings |
| Step | One action (click, type, navigate, assert, wait, ...) |
| Element | Named target with ranked locators, stored in the element repository |
| Locator | One way to find an element (testid, role, text, css, xpath) |
| Suite | Ordered or tagged group of tests with shared settings |
| Run | One execution of a test or suite, stored in SQLite |
| Profile | Browser launch settings (browser, headless, viewport, user data dir) |
| Healing | Suggesting a replacement locator after the primary one fails |
| Widget adapter | Engine and recorder logic that understands a component library (ag-grid, date pickers, overlays) |

## Requirements

### R1. Workspace

**Phase:** 1A
**User story:** As a QA engineer, I want my tests in a folder I can version, so that I can share them with my team.

1. The system SHALL create a workspace as a folder containing `testlite.workspace.yml`, `tests/`, `elements/`, `suites/`, `environments/`, and `data/`.
2. The system SHALL open a workspace by folder and keep a recent-workspaces list.
3. The system SHALL write every file atomically (write to temp, then rename) with stable key order and a `schemaVersion` field.
4. WHEN a file has a newer `schemaVersion` than the app supports THEN the system SHALL open it read-only and explain why.
5. WHEN a file is changed outside the app THEN the system SHALL detect it and offer to reload; unsaved edits SHALL NOT be overwritten silently.
6. The workspace SHALL NOT contain secrets; secret variable values are stored in the OS credential store and referenced by name (R7.5).

### R2. Test Case and Step Editor

**Phase:** 1A
**User story:** As a QA engineer, I want to edit steps in a table, so that I can fix a test without writing code.

1. The system SHALL show a test as a table of steps with columns action, target, value, and options, editable inline.
2. The system SHALL support these actions: navigate, click, double-click, right-click, hover, type, clear, select option, check, uncheck, press key, scroll to, upload file, switch frame, switch tab, accept or dismiss dialog, wait for, assert, store value, screenshot, and run test (call another test).
3. The system SHALL allow steps to be added, duplicated, reordered by drag and by keyboard, disabled without deletion, and deleted, with undo and redo.
4. Every drag action SHALL have a non-drag alternative (move up/down command).
5. The system SHALL validate a step as the user edits it (missing target, unknown variable) and mark it in the table.
6. The system SHALL support tags, a description, and a per-test timeout and retry count.
7. Reusable steps: a test SHALL be able to call another test with parameters; circular calls SHALL be rejected at save time.

### R3. Recorder

**Phase:** 1B (spike in Fase 0)
**User story:** As a QA engineer, I want to click through the site once and get a test, so that I do not hand-write steps.

1. WHEN the user starts recording THEN the system SHALL launch the selected browser profile and inject the recorder through CDP, with no extension installed (D6).
2. The system SHALL record navigation, click, double-click, typing (coalesced into one step per field), select, check, key presses that are not text, file upload, and dialogs.
3. For each recorded element the system SHALL capture all candidate locators of R4 and choose the primary by the stability ranking.
4. The recorder SHALL work inside same-origin and cross-origin iframes, open shadow roots, and new tabs or windows opened by the page.
5. The recorder SHALL show a live step list; the user SHALL be able to pause, resume, undo the last step, and insert an assertion from a right-click menu on any element (text, visible, value, enabled, count).
6. The recorder SHALL NOT record the value of password fields; it SHALL record a secret variable placeholder and prompt the user to bind it (R7.5).
7. WHEN recording stops THEN the system SHALL save a draft to SQLite first and write the test file only after the user names and confirms it.

### R4. Element Repository and Locators

**Phase:** 1B
**User story:** As a QA engineer, I want named elements shared across tests, so that a UI change is fixed in one place.

1. The system SHALL store elements as named entries in `elements/*.yml`, each with an ordered locator list.
2. A step target SHALL reference an element by name or hold an inline locator list.
3. Locator kinds SHALL be: test id (configurable attribute, default `data-testid`), role with accessible name, label, visible text, placeholder, CSS, XPath, and relative position (near another element).
4. The ranking SHALL prefer test id, then role+name, label, text, CSS, XPath; the order SHALL be configurable per workspace.
5. The system SHALL offer an element picker: the user clicks an element in the live browser and sees all candidate locators with a match count each; a locator that matches more than one element SHALL be flagged as ambiguous.
6. The system SHALL show where each element is used and warn before deleting an element in use.
7. The system SHALL flag fragile locators (auto-generated class names, index-based XPath, long CSS chains) in the editor.

### R5. Execution Engine

**Phase:** 1A (spike in Fase 0)
**User story:** As a QA engineer, I want to press Run and see each step pass or fail, so that I trust the result.

1. The system SHALL run a test step by step through the `BrowserDriver` port (D2) and record a result per step: status, duration, resolved locator, error, and artifacts.
2. Before each action the system SHALL apply auto-wait (D10): attached, visible, enabled, and stable, within the step timeout (default 10 s *(proposal)*).
3. WHEN a step fails THEN the system SHALL capture a screenshot, the page URL, the DOM snippet of the target, and the console and network errors since the previous step.
4. The system SHALL support run controls: run all, run selected steps, run from here, pause, resume, step over, and stop; stop SHALL end the browser session within 2 s.
5. The system SHALL support per-test retry (re-run the whole test) and per-step soft-fail (continue after failure, mark test failed).
6. The engine SHALL be deterministic about order: steps run strictly in sequence; parallelism exists only between tests (R10.3).
7. The system SHALL cancel a hung browser call at its timeout and never leave the run unfinished; the run is marked errored with the reason.

### R6. Browser Management

**Phase:** 1A (R6.5 in Fase 3)
**User story:** As a QA engineer, I want it to find my browser by itself, so that I do not install drivers.

1. The system SHALL detect installed Chrome and Edge on Windows, macOS, and Linux, and let the user pick one per profile (D1).
2. The system SHALL launch the browser with a dedicated temporary user data directory by default so tests never touch the user's real profile; a persistent profile SHALL be opt-in.
3. A profile SHALL define: browser, headless or headed, viewport size, device emulation, locale, timezone, geolocation, browser permissions (camera, microphone, notifications, clipboard: allow or deny), extra launch flags, and proxy.
4. The system SHALL close every browser process it launched at run end, on cancel, and on app exit.
5. *(Fase 3)* The system SHALL drive Firefox (and Safari, if OP-4 resolves in favor) through the W3C WebDriver adapter, using the browser's own driver found on the machine; it SHALL show a clear message when the driver is missing and where to get it.
6. IF no supported browser is found THEN the system SHALL say so on the first screen and link the install page; it SHALL NOT download a browser.

### R7. Variables, Environments, and Data-Driven Runs

**Phase:** 1A (R7.1, R7.2, R7.7), 1B (R7.5), 2 (R7.3, R7.4, R7.6). In Fase 1A, precedence (R7.2) covers stored-in-run variables, test parameters, and workspace variables; data rows and environments join in Fase 2.
**User story:** As a QA engineer, I want one test to run against many inputs and environments, so that I do not copy tests.

1. The system SHALL support `{{name}}` placeholders in values, targets, and URLs.
2. Precedence from highest to lowest SHALL be: stored-in-run variables, data row, test parameters, active environment, workspace variables.
3. The system SHALL support environments (`environments/*.yml`) such as dev, staging, and prod, switchable from a toolbar selector.
4. The system SHALL run a test once per row of a CSV or JSON data file and report each row as its own result.
5. *(Fase 1B)* Variables marked secret SHALL be stored in the OS credential store, masked in the UI, logs, reports, and artifacts, and never written to workspace files.
6. The system SHALL provide dynamic variables (`{{$uuid}}`, `{{$timestamp}}`, `{{$randomEmail}}`, and similar) and a seeded mode so a run can be reproduced.
7. WHEN a placeholder cannot be resolved at run time THEN the step SHALL fail before acting, naming the variable.

### R8. Assertions and Waits

**Phase:** 1A (R8.6 in Fase 3)
**User story:** As a QA engineer, I want to check what the page shows, so that a pass means something.

1. The system SHALL provide element assertions: exists, not exists, visible, hidden, enabled, disabled, text equals, text contains, value equals, attribute equals, checked, and count.
2. The system SHALL provide page assertions: URL equals or matches, title equals or contains, and no console errors.
3. Assertions SHALL retry until they pass or the timeout ends (auto-retrying assertions), then fail with expected and actual values.
4. The system SHALL provide explicit waits: for element state, for URL, for network idle, and for a fixed time; a fixed-time wait SHALL be flagged with a warning in the editor.
5. The system SHALL provide soft assertions that record a failure and continue.
6. *(Fase 3)* The system SHALL support a screenshot comparison assertion against a stored baseline with a pixel-difference threshold.

### R9. Results, Reports, and History

**Phase:** 1A (R9.1-R9.4 except the retention setting), 2 (retention setting, R9.5-R9.8)
**User story:** As a QA engineer, I want to see why a test failed and share the result, so that bugs get fixed.

1. The system SHALL store every run in SQLite: run, tests, step results, timings, and an index of artifacts.
2. The system SHALL show a run view with a step timeline, per-step status, duration, screenshot on failure, and the error.
3. The system SHALL keep a history list filterable by test, suite, status, environment, and date.
4. Artifacts (screenshots, and video only if OP-5 is resolved in favor) SHALL be stored in a workspace-local, git-ignored `.testlite/` folder; a retention setting SHALL delete old runs and artifacts (default keep the last 50 runs *(proposal)*).
5. The system SHALL export a run or suite report as a single self-contained HTML file that opens offline, JUnit XML, and JSON.
6. Reports SHALL mask secrets and record app version, browser version, environment, and time.
7. The system SHALL mark a test flaky when it passes after a retry and show a flakiness rate across the last N runs.
8. The report SHALL show step screenshots on demand (all steps, or failures only) as a run setting.

### R10. Suites and Scheduling

**Phase:** 2
**User story:** As a QA engineer, I want to run a group of tests, so that I can do a regression pass in one click.

1. The system SHALL define a suite as an ordered list of tests, or a tag expression, with shared environment, profile, and retry settings.
2. The system SHALL support setup and teardown tests per suite (run before and after, teardown runs even on failure).
3. The system SHALL run tests in parallel across separate browser instances with a configurable worker count; the default SHALL be derived from the CPU count and free memory so a laptop is not overloaded (R12.6).
4. The system SHALL support fail-fast and run-all modes.
5. The system SHALL support re-running only the failed tests of a previous run.
6. The system SHALL NOT include a built-in cloud scheduler; local OS scheduling is done by calling the CLI (R11).

### R11. Headless CLI

**Phase:** 2
**User story:** As a developer, I want to run the same tests in CI, so that results match the desktop.

1. The system SHALL provide a CLI `testlite run <workspace> [--test|--suite|--tag] [--env] [--profile] [--workers] [--report junit,html,json]`.
2. The CLI SHALL use the same engine crate as the GUI (D7); the same test SHALL produce the same step results.
3. Exit codes SHALL be: 0 all passed, 1 test failures, 2 usage or workspace error, 3 browser or infrastructure error.
4. The CLI SHALL run without a display (headless browser) and without the Tauri runtime; it SHALL be a separate binary or mode that does not link the UI.
5. The CLI SHALL read secrets from environment variables when the OS credential store is unavailable.
6. The CLI SHALL print a compact progress line per test and a final summary; `--verbose` prints per-step lines.

### R12. Performance and Platform

**Phase:** 1A (Fase 0 for validation; R12.6 applies from Fase 2, when parallel runs exist)
**User story:** As a QA engineer on a modest laptop, I want the tool to stay out of the way, so that my browser and tests get the resources.

Reference machine: 4 cores, 8 GB RAM, SSD, Windows 11 *(proposal)*.

1. Installer size SHALL be <= 15 MB *(proposal)*.
2. Cold start to an interactive window SHALL be < 2 s *(proposal)*.
3. Idle memory of the app host process (the Rust process; the OS WebView is the browser engine and is excluded, as is any automated browser) SHALL be <= 150 MB with a 500-test workspace open *(proposal)*. Decision of 2026-12-16, [ADR-0009](../architecture/adr/0009-webview-idle-memory-budget.md).
4. Engine overhead per step (excluding browser time and waits) SHALL be <= 20 ms p95 *(proposal)*.
5. Opening a workspace with 500 tests SHALL take < 1 s; the step table SHALL stay responsive (keystroke p95 < 100 ms) with 1,000 steps *(proposal)*.
6. Parallel workers SHALL never exceed what free memory allows (estimate per browser instance, default 400 MB *(proposal)*), and the UI SHALL tell the user when it lowers the count.
7. The system SHALL support Windows 10 22H2 and 11 first (100-200% display scaling), macOS and Linux from the same codebase.
8. Before design freeze a throwaway prototype SHALL validate R12.1-R12.5, plus CDP launch, injection, and click on Chrome and Edge; results are recorded as a sign-off requirement (D11).

### R13. Import and Export

**Phase:** 3
**User story:** As a QA engineer with existing tests, I want to bring them over, so that I do not start from zero.

1. The system SHALL import Selenium IDE `.side` files into tests and elements, with an import report listing every unmapped command.
2. The system SHALL import test steps exported from Katalon Studio as best effort, documented with a supported-command table; unsupported items SHALL be listed, never dropped silently.
3. The system SHALL export a test as a runnable code snippet for Playwright (TypeScript) and Selenium (Python) as a convenience, labeled lossy.
4. The system SHALL import and export a workspace as a zip.
5. Import SHALL never overwrite existing files without confirmation.

### R14. Scripting (Escape Hatch)

**Phase:** 4
**User story:** As a developer, I want a script step for odd cases, so that the editor does not block me.

1. The system SHALL provide a "script" step that runs JavaScript in a sandbox (QuickJS) with no filesystem or network access by default.
2. The script API SHALL offer page evaluation (`page.evaluate`), variable get and set, logging, and assertions.
3. A script SHALL have a time limit and a memory limit; exceeding either SHALL fail the step with a clear error.
4. A workspace that contains scripts SHALL open in restricted mode on first open until the user trusts it.
5. Script use SHALL be visible in the editor (icon) and in the report.

### R15. Debugging and Authoring Aids

**Phase:** 1B
**User story:** As a QA engineer, I want to see what the engine sees, so that I can fix a broken step fast.

1. The system SHALL highlight the resolved element in the live browser when a step is selected during a paused run.
2. The system SHALL let the user run a single step or a selection against the open browser session ("try this step").
3. The system SHALL provide a locator tester: type a locator, see the match count and highlight the matches.
4. The system SHALL show the console, network failures, and current URL of the controlled page in a side panel during a run.
5. WHEN a run pauses on failure THEN the user SHALL be able to fix the step or locator and resume from that step without restarting the test.

### R16. Locator Healing

**Phase:** 3
**User story:** As a QA engineer, I want broken locators to be repaired with my approval, so that UI changes cost minutes, not hours.

1. WHEN the primary locator fails and a lower-ranked locator succeeds THEN the system SHALL continue the run, record the fallback in the result, and mark the step "healed".
2. After the run the system SHALL list healed steps and propose promoting the working locator; the file SHALL change only when the user accepts.
3. WHEN all locators fail THEN the system SHALL propose candidates by similarity (same role and name, same text, nearby test id) with a confidence score, and SHALL NOT auto-apply them.
4. The system SHALL track locator health in SQLite (success rate, last failure) and show unstable elements in a list.
5. Healing SHALL be deterministic and local: heuristics only, no model, no network (D8).

### R17. Distribution, Updates, and Privacy

**Phase:** 1A
**User story:** As a QA engineer, I want to install it without admin rights, so that I can start today.

1. The system SHALL ship a per-user installer (no admin rights) and a portable build.
2. Binaries SHALL be signed and an SBOM SHALL be published per release.
3. Update checks SHALL be opt-in and off by default; an update SHALL never install without confirmation (D8).
4. The system SHALL send no telemetry and make no network request except test traffic and user-triggered actions.
5. The licensing model is undecided and recorded in Open Points (OP-3).

### R18. Reference Applications (Acceptance Gate)

**Phase:** 1B-3 (marked per criterion)
**User story:** As the product owner, I want Testlite proven on our own web apps, so that "works" means working on real pages.

Reference apps (facts from a read-only scan, 2026-12-15; re-verify before design freeze):

| App | Location | UI stack | Login | Widgets and risks |
|---|---|---|---|---|
| CRM Portal | `java-project/crm-mid/XRIS_IDR-CRM-FE-WebappsPortal` | React 18 (CRA, dev `:3000`), MUI 5 | Keycloak sign-in plus Google reCAPTCHA Enterprise, password-expiry and blocked-account screens | ag-grid Enterprise, `react-multi-date-picker`, `react-dropzone`, MUI dialogs in portals, rich text editor, file downloads, WebRTC softphone; no iframes or shadow DOM; `data-testid` almost absent |
| BCAF Sales Incentive | `bcaf-project/XRIS_IDR-BCAF-FE-SalesIncentive` (dev URL from `XRIS_IDR-BCAF-Deployment-Dev`) | Angular 19 (dev `:4200`) | Plain username and password form over LDAP, Bearer token; login rate limit 10 per 60 s | ag-grid, `mat-datepicker`, PrimeNG `p-calendar` and `p-dialog`, file upload and text-file download; no iframes, shadow DOM, or `data-testid` |
| BCAF PMSD | `bcaf-project/web-pmsd` | Same Angular app family and route set as Sales Incentive | Same | Same |
| UAT checklist | `bcaf-project/uat.csv` | n/a | n/a | 15 manual rows: menu, field, label, message, and length assertions |

Neither app has an existing automated UI test.

1. (Fase 1B) The system SHALL record and replay the BCAF login flow and one navigation to a grid page on both BCAF apps without hand-written code.
2. (Fase 1B) The element picker SHALL produce a usable primary locator for elements with no `data-testid`, using role and accessible name, label, text, or placeholder first (R4.4), and SHALL show the match count.
3. (Fase 1B) The engine SHALL interact with ag-grid: wait for rows to render, find a row by cell text, read a cell, click a cell, and scroll a virtualized grid until a row appears; the recorder SHALL emit these as grid-aware steps, not coordinates.
4. (Fase 1B) The engine SHALL operate Angular Material and PrimeNG date pickers, React multi-date pickers, and select dropdowns rendered in overlay portals; the recorder SHALL record "set date" as a value step when the picker is detected, not as a sequence of calendar clicks.
5. (Fase 1B) The engine SHALL target dialogs, menus, and snackbars rendered outside the component root and SHALL wait for their animations to finish before acting (D10).
6. (Fase 2) The system SHALL upload a file through both a native `<input type="file">` and a dropzone, and SHALL assert on a downloaded file: it exists, its name matches, and its size or text content matches a rule. Downloads SHALL be saved to a per-run temp folder.
7. (Fase 2) The system SHALL support a login-once strategy: run a login test, save the resulting browser storage state (cookies and local storage) to the run's temp folder, and reuse it for later tests in the suite so login runs once per suite and not once per test. Saved state SHALL be treated as a secret and never written into the workspace.
8. (Fase 2) The system SHALL honor a rate limit declared per environment (maximum logins per window) and SHALL warn before a suite would exceed it, because the BCAF backend locks out after 10 logins in 60 s.
9. (Fase 2) The system SHALL accept a CSV of UAT-style rows (menu, scenario, expected result) as a data file (R7.4) and report one result per row.
10. (Fase 3) For the CRM Portal, reCAPTCHA Enterprise SHALL NOT be bypassed by the tool. The system SHALL support these documented routes: reuse a saved login state (R18.7), run against an environment where the team has configured the reCAPTCHA test key or disabled it, or pause the run at the captcha step for a human to solve it ("manual step") and then continue. The tool SHALL NOT solve or evade captchas.
11. (Fase 3) The system SHALL treat the softphone and WebRTC widgets of the CRM Portal as out of scope for assertions; a test SHALL be able to dismiss their permission prompts through the profile (R6.3 permissions).
12. The reference suites (login, one grid search per menu, create and save on one form, one upload, one download, and the 15 UAT rows expressed as tests) SHALL run on the reference machine within the R12 budgets, with a pass rate of at least 95 percent over 20 consecutive runs of the unchanged apps *(proposal)*.
13. Workspace files for these suites SHALL contain no credentials; the scan found plaintext secrets in committed deployment configs, and Testlite files SHALL NOT repeat that pattern (R1.6, R7.5).

## Non-Functional Summary

| ID | Area | Target |
|---|---|---|
| NFR-1 | Users | QA first, developers second, no login |
| NFR-2 | Weight | Installer <= 15 MB, idle <= 150 MB, cold start < 2 s *(proposals)* |
| NFR-3 | Offline | Fully offline, data local (D8) |
| NFR-4 | Reliability | Auto-wait default, no run left unfinished, no orphan browser processes |
| NFR-5 | Data integrity | Atomic files, schema versions, DB loss never loses tests |
| NFR-6 | Parity | One engine for GUI and CLI (D7) |
| NFR-7 | Security | Secrets in OS store, script sandbox, restricted mode |
| NFR-8 | Accessibility | WCAG 2.2 AA for core flows, non-drag alternatives |
| NFR-9 | Platform | Windows 10 22H2+ and 11 first, macOS and Linux later |
| NFR-10 | Extensibility | New actions, locator kinds, drivers, widget adapters, and report formats without rework |

## Open Points

| ID | Question |
|---|---|
| OP-1 | Product name and trademark clearance |
| OP-2 | Fase boundaries |
| OP-3 | Licensing model |
| OP-4 | Whether Safari is in scope or only Chrome, Edge, and Firefox |
| OP-5 | Video recording: CDP screencast frames to mp4 needs an encoder; ship none, or add a light optional one |
| OP-6 | Katalon import fidelity depends on obtaining sample exports |
| OP-7 | Which environment and test accounts the reference suites use (the BCAF dev host is a `nip.io` address on an internal network; the UAT host is not in the repos) |
| OP-8 | Whether the CRM Portal team can provide a non-production environment with reCAPTCHA disabled or a test key |
| OP-9 | Whether to add `data-testid` attributes to the reference apps, which is a change in those repos and not in Testlite |
