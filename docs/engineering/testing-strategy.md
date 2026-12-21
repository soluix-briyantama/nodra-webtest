# Testing Strategy

How noj-test is tested: layers, tools, fixtures, budgets, and CI. Requirement tokens (R5.4, D7, NFR-8) are defined in [requirements](../product/requirements.md); `TS-§n` refers to [tech stack](../architecture/tech-stack.md). Entities are in [domain model](../architecture/domain-model.md); the driver port is in [ADR-0004](../architecture/adr/0004-driver-port-cdp-and-webdriver.md). Tool names and numbers marked *(proposal)* are fixed by the owning epic's design (D11). Open questions are Q-nn in section 14.

---

## 1. Scope and Principles

| # | Principle | Consequence |
|---|---|---|
| 1 | The product tests browsers, so the test suite must not depend on the network or on the reference apps. | Everything in CI runs offline against a local fixture site (section 6) (NFR-3). |
| 2 | Test at the lowest layer that can fail for the reason under test. | Step semantics are tested on a fake driver, not a browser (section 4). |
| 3 | One engine (D7). | The same engine tests cover GUI and CLI; only the host layer is tested twice (section 7). |
| 4 | Budgets are requirements (D9). | Performance is a test with a number, not a review (section 10). |
| 5 | No test touches the user's browser profile, secrets, or workspace. | Temporary user data dirs (R6.2), temp workspaces, in-memory credential store fake (R7.5). |
| 6 | A flaky test is a defect in the test or the product, never retried to green in CI. | Quarantine rules in section 12. |
| 7 | The reference apps are an acceptance gate (R18), not a test dependency. | Dogfood runs on the reference machine, outside the CI matrix (section 9). |

Out of scope: testing Chrome, Edge, or WebView2 themselves; load testing (D12); visual-AI services (D12).

---

## 2. Test Pyramid

| Layer | Scope | Driver | Speed target *(proposal)* | Runs in | Epics |
|---|---|---|---|---|---|
| L1 Unit and property | `noj-core` types, step validation, variable resolution, locator ranking; `noj-store` file round-trip and migrations | none | whole layer < 30 s | every push, all OS | E01, E02, E06, E08 |
| L2 Engine (fake driver) | `noj-engine` run loop, auto-wait, retries, soft-fail, cancel, healing, widget adapters logic | `FakeDriver` in memory | < 2 min | every push, all OS | E03, E09, E12, E16 |
| L3 Driver integration | CDP client against real headless Chrome and Edge; recorder injection; driver conformance suite | real browser | < 5 min | every push, all OS | E04, E05, E03 |
| L4 Fixture end-to-end | Real engine and CDP adapter on the fixture site: ag-grid, date pickers, overlays, upload, download | real browser | < 10 min | every push (smoke subset), nightly (full) | E15, E16 |
| L5 Host and UI | Svelte components, IPC commands, GUI smoke; CLI binary black-box | none or real browser | < 5 min | every push, all OS | E02, E10 |
| L6 Dogfood | R18 reference suites on the reference apps | real browser, real apps | 20 consecutive runs | nightly, reference machine | E15 |
| L7 Budgets and accessibility | R12 bench, installer size, a11y checks | n/a | per release and nightly | reference machine and CI | E00, E14 |

Target shape: many L1 and L2 tests, fewer L3, a small L4 set per widget, one L6 suite. A failure found at L4 or L6 gets a regression test at the lowest layer that reproduces it.

---

## 3. L1: Unit and Property Tests

Rust `#[test]` plus `proptest` *(proposal)*; Svelte unit tests in section 7.

| Area | What is asserted | Req |
|---|---|---|
| Serialization | Parse then serialize any workspace file gives identical bytes; key order follows the schema; maps of user keys sorted | R1.3 |
| Schema version | A newer `schemaVersion` opens read-only and carries an explanation | R1.4 |
| Atomic write | Kill between temp write and rename leaves the old file intact and no half file | R1.3, NFR-5 |
| Change detection | External edit detected; unsaved in-memory edit never overwritten silently | R1.5 |
| Variable resolution | Pure function; precedence stored-in-run, data row, test parameters, environment, workspace; unresolved name fails and names the variable | R7.2, R7.7 |
| Seeded dynamic variables | Same seed gives the same `{{$uuid}}`, `{{$randomEmail}}` sequence | R7.6 |
| Test-call graph | Any cycle is rejected at save with the path listed (property test over random graphs) | R2.7 |
| Locator ranking | Default order testid, role, label, text, css, xpath; per-workspace override respected; fragile-locator flags | R4.4, R4.7 |
| Secret masking | Property: no secret value appears in any log, result, report, or artifact text produced from random inputs | R7.5, R9.6 |
| Migrations | Each numbered SQL migration applies on the previous schema and on an empty database; `PRAGMA user_version` advances | [database standards](database-standards.md) |
| Stale runs | On open, `running` runs become `errored` with reason `interrupted` | R5.7 |

Golden files live under each crate's `tests/golden/`. A golden update is a reviewed diff, never an automatic overwrite.

---

## 4. L2: Engine Tests on a Fake `BrowserDriver`

`FakeDriver` implements the `BrowserDriver` port (D2) over an in-memory page model. It lives in `noj-driver` behind a Cargo feature `fake` so release builds do not carry it (R12.1). No new crate *(proposal)*.

### 4.1 Fake design

| Part | Behavior |
|---|---|
| Page model | A small tree of nodes with role, name, text, attributes, bounding box, visibility, enabled state, and a per-node script of state changes over virtual time |
| Clock | tokio paused time (`tokio::time::pause`); waits and timeouts advance instantly and deterministically |
| Fault injection | Per call: delay, hang forever, error, disconnect; per node: moving, covered, detached on next call |
| Capabilities | Configurable capability set; a fake without console or network capture exercises the omit-evidence path from ADR-0004 |
| Recording | Every call is logged in order, so tests assert the exact call sequence and count of round trips |

### 4.2 What L2 proves

| Behavior | Cases | Req |
|---|---|---|
| Auto-wait | Waits for attached, visible, enabled, stable; fails at step timeout with the unmet condition named; a moving node must hold still before the action | D10, R5.2 |
| Failure evidence | Failed step captures screenshot, URL, DOM snippet, console and network errors since the previous step; missing capability omits evidence, never fakes it | R5.3 |
| Retrying assertions | Passes when the state converges inside the timeout; fails with expected and actual otherwise; soft assertion records and continues | R8.1-R8.3, R8.5 |
| Waits | Element state, URL, network idle, fixed time | R8.4 |
| Run controls | Run all, selected, from here, pause, resume, step over, stop | R5.4 |
| Stop | Stop ends the session within 2 s of virtual time while a driver call hangs | R5.4 |
| Hung call | A call exceeding its timeout is cancelled; the run ends `errored` with the reason, never `running` | R5.7, NFR-4 |
| Order | Steps strictly sequential in one test; concurrency only across RunTests | R5.6 |
| Retry and soft-fail | Whole-test retry creates a new attempt row; step soft-fail continues and marks the test failed; pass after retry marks flaky | R5.5, R9.7 |
| Locator fallback | Primary fails, lower rank succeeds: the step passes, the fallback is logged, no file write | D5, R16.1 |
| Healing proposals | All locators fail: candidates with confidence, never auto-applied; promotion only through an accepted proposal | R16.2, R16.3 |
| Test calls | `runTest` passes parameters; callee failure propagates; disabled steps skipped | R2.7, R2.3 |
| Data-driven | One RunTest per data row with `data_row` and `data_label` | R7.4, R18.9 |
| Parallel workers | Worker count capped by the fake memory probe; the lowered count is reported | R10.3, R12.6 |
| Login rate limit | Suite warned before it would exceed `loginRateLimit` | R18.8 |
| Widget adapters | Adapter operations (find grid row by cell text, scroll a virtualized list until a row appears, set date, wait for overlay animation) against fake nodes that mimic the structure and timing of each library | R18.3-R18.5 |
| Secrets | A secret bound in the fake credential store never appears in recorded calls logs, results, or artifacts | R7.5 |

Fake adapters for widgets prove the engine logic, not the library's real DOM. The real DOM is proven at L4 (section 6). A widget adapter without an L4 test does not ship.

### 4.3 Overhead measurement

With zero fake latency, wall time per step equals engine overhead. This is how R12.4 is measured without a browser (section 10).

---

## 5. L3: CDP Integration on Headless Chrome

Real browser, real `noj-driver` CDP adapter, tiny static pages served from the harness. No fixture framework pages here: these tests are about the protocol, not widgets.

### 5.1 Browser provisioning

| Rule | Detail |
|---|---|
| Source | The browser found by the R6.1 detection code. CI images that lack one install it with the OS package manager in a CI step; the product never downloads a browser (D1) |
| Matrix | Chrome on all three OS; Edge on Windows and macOS where installed; both are required on the Windows leg (R12.8) |
| Launch | Temporary user data dir, `--remote-debugging-port=0`, port read from `DevToolsActivePort` (TS-§5), headless |
| Version | The browser version is printed in the CI log and stored in each run record (R9.6); versions are not pinned (TS-§13 item 6) |

### 5.2 Driver conformance suite

One suite of black-box tests, written against the port, run on every adapter. The CDP adapter runs it from Fase 1A; the WebDriver adapter joins in Fase 3 and reports a capability set instead of failing on gaps (ADR-0004).

| Group | Assertions | Req |
|---|---|---|
| Launch and close | Launch, attach, navigate, close; no browser process left after run end, cancel, and app exit (process-tree check) | R6.2, R6.4, NFR-4 |
| Actions | Click, type, key, select, check, scroll, hover, double and right click land on the intended element | R2.2 |
| Frames and tabs | Same-origin and cross-origin iframes; switch frame; page-opened tab; switch tab | R2.2, R3.4 |
| Dialogs | Accept and dismiss alert, confirm, prompt | R2.2 |
| Evidence | Screenshot is non-empty; console and network failures reported | R5.3 |
| Profile | Viewport, locale, timezone, geolocation, permissions applied and observable in the page | R6.3 |
| Hang and kill | Browser killed mid-call: the call errors within its timeout; stop ends the session within 2 s | R5.4, R5.7 |
| Orphans | After a hard-killed engine the browser dies with it (Windows Job Object; Unix process group) | TS-§4, NFR-4 |

### 5.3 Recorder injection tests

| Assertion | Req |
|---|---|
| Injected script survives navigation (`addScriptToEvaluateOnNewDocument`) and arrives in iframes, open shadow roots, and new tabs | R3.1, R3.4 |
| Events reach the app over the CDP binding in order | D6 |
| Typing in a field coalesces into one step; a password field yields a placeholder step and no value | R3.2, R3.6 |
| Candidate locators for an element are captured and ranked; match counts are right; ambiguity flagged | R3.3, R4.5 |
| Injected script leaves no extension and no persistent change in the profile | D6 |

---

## 6. L4: Local Fixture Site

A deterministic site that imitates the widget classes in the R18 table. It is test infrastructure, not a reference app: R18 holds the facts about the real apps, and the fixture copies only the widget behavior needed to prove R18.3-R18.5.

### 6.1 Layout and rules

| Rule | Detail |
|---|---|
| Location | `fixtures/site/` in the repo root, its own npm project, never part of the installer (R12.1) |
| Serving | A static file server started by the test harness on a random port; no outbound network (NFR-3) |
| Versions | Pinned in its lockfile and verified against the library docs before use (TS-§13). The Angular major tracks the Angular version named in R18 |
| Determinism | No clock, random, or network dependence in page logic; animation durations fixed so overlay timing tests are stable |
| Accessibility | Pages use proper roles and accessible names so role-and-name locators are exercised, matching the "no `data-testid`" condition of R18 (R18.2) |
| Data | Fixed JSON datasets; the grid dataset is large enough to virtualize |

### 6.2 Pages

| Page | Contents | Proves | Req | Phase |
|---|---|---|---|---|
| `login` | Username and password form, token stored after submit, error and blocked states | Record and replay of a login (against the fixture, before the real apps) | R18.1 | 1B |
| `grid` | ag-grid with a few thousand rows: sort, filter, virtualized scroll, cell click, cell read | Wait for rows, find row by cell text, read cell, click cell, scroll until a row appears; recorder emits grid-aware steps, not coordinates | R18.3 | 1B |
| `datepicker-material` | Angular Material datepicker in a form, opened in an overlay | Engine operates the picker; recorder emits one "set date" value step, not calendar clicks | R18.4 | 1B |
| `datepicker-others` | PrimeNG calendar and a React multi-date picker | Same, for the other library classes named in R18.4 | R18.4 | 1B |
| `overlay-dialog` | Dialog, menu, select dropdown, and snackbar rendered outside the component root with enter and exit animations | Targets portal content and waits for animation end before acting | R18.5, D10 | 1B |
| `upload-download` | Native file input, dropzone, and a link that downloads a text file | Upload both ways; assert downloaded file exists, name matches, size or text matches; per-run temp folder | R18.6 | 2 |
| `rate-limit` | Login endpoint that locks out after 10 attempts in 60 s on the fixture server | Pre-run warning from `loginRateLimit`; login-once reuse of saved state | R18.7, R18.8 | 2 |
| `captcha-gate` | A page with a "human check" step that needs an out-of-band release | Run pauses at a manual step and continues; the tool never solves or evades it | R18.10, D12 | 3 |
| `frames-shadow` | Same-origin and cross-origin iframes, open shadow root, popup tab | Recorder and engine reach into each | R3.4 | 1B |

The cross-origin iframe is served from a second local origin (another port) by the same harness.

### 6.3 Fixture suites

The suites that run on the fixture are noj-test workspaces stored in `fixtures/workspaces/`, executed through the CLI binary (section 7). They double as acceptance material for E15 and E16 and as sample workspaces in the docs. They contain no credentials (R18.13).

| Suite | Content |
|---|---|
| `smoke` | Login, grid search, set date, open dialog, one assertion each; target < 60 s on CI |
| `widgets` | Each widget operation, positive and negative (row absent, date out of range, dialog closes mid-action) |
| `recorder-roundtrip` | A scripted human (synthetic input events through CDP) performs a flow; the recorded test is replayed and must pass without edits |

A negative case matters as much as a positive one: each widget op has a test that fails with a clear message when the target is absent (R5.3, R8.3).

---

## 7. UI Tests (Svelte and IPC)

| Layer | Tool *(proposal)* | Scope | Req |
|---|---|---|---|
| Component | Vitest plus Testing Library for Svelte | Step table, element picker view, run view, history list; props in, events out | R2.1-R2.5, R9.2, R9.3 |
| Typed IPC | Generated types compile on both sides; a contract test calls each command with a fake engine | IPC surface stays in sync with Rust (TS-§3) | D7 |
| Host smoke | `src-tauri` built and started on a temp workspace; open workspace, edit a step, run a fixture test headed, read the result | The Tauri host starts and forwards engine events | R11.2 |
| Undo and redo | Command stack over edit commands; property test of undo then redo returns the same state | R2.3 |
| Virtualization | Render 1,000 steps; DOM node count bounded | R12.5 |

The UI holds view state only (TS-§3 rule 1), so most logic is covered at L1 and L2, not here.

### GUI and CLI parity (D7)

The same fixture workspace runs through the engine in-process, through `noj-cli`, and through the GUI host. The test compares the step results (status, resolved locator, error text) after masking time and ids. A difference is a bug in the host, not the engine (R11.2, NFR-6).

| CLI check | Req |
|---|---|
| Exit codes: 0 all passed, 1 test failures, 2 usage or workspace error, 3 browser or infrastructure error | R11.3 |
| Runs with no display and without linking `tauri` (dependency-tree check in CI) | R11.4 |
| Secrets read from `NOJ_TEST_SECRET_<NAME>` when the credential store is unavailable | R11.5 |
| Progress line per test, final summary, `--verbose` per step | R11.6 |
| Reports: HTML opens offline and is one file; JUnit XML validates against its schema; JSON parses; secrets masked; app and browser versions present | R9.5, R9.6 |

---

## 8. Workspace Safety Tests

| Check | Req |
|---|---|
| A secret scanner walks every workspace under `fixtures/workspaces/` and every sample the app generates; any credential-like value fails the build | R1.6, R18.13 |
| SQLite deleted between runs: tests, elements, suites still open; history empty | D3, NFR-5 |
| Workspace opened from a newer schema: read-only, no write attempt reaches disk | R1.4 |
| Git cleanliness: saving an unchanged workspace produces no diff | R1.3 |

---

## 9. L6: Dogfood on the R18 Reference Suites

The R18 reference apps are tested with noj-test, not with CI. They are on an internal network and need accounts (OP-7), so this layer runs on the reference machine on a schedule, not in the matrix.

| Item | Detail |
|---|---|
| Suites | Login, one grid search per menu, create and save on one form, one upload, one download, the 15 UAT rows as tests (R18.12, R18.9) |
| Apps | CRM Portal, BCAF Sales Incentive, BCAF PMSD (R18 table); re-verify the facts in R18 before design freeze |
| Gate | At least 95 percent pass over 20 consecutive runs of the unchanged apps, within the R12 budgets *(proposal)* (R18.12) |
| Credentials | Never in the workspace; secrets from the OS store, or environment variables for the CLI (R7.5, R11.5, R18.13) |
| Rate limit | BCAF login limited to 10 per 60 s: suites use login-once (R18.7) and the declared limit (R18.8) |
| CRM Portal | reCAPTCHA is never bypassed; run against an environment with the test key or no captcha, with a saved login state, or with a manual step (R18.10, OP-8) |
| Out of scope | Softphone and WebRTC assertions; permission prompts dismissed through the profile (R18.11) |
| Failure triage | A dogfood failure is classified product bug, app change, environment, or test defect. Only the first leads to a noj-test fix, with a regression test at the lowest layer (section 2) |
| Record | Each run stores pass rate and budget numbers; the 20-run series is kept as the E15 acceptance evidence |

Until OP-7 resolves, the gate runs on the fixture workspaces (section 6.3) as a stand-in and the result is labeled so. Phases: R18.1-R18.5 from Fase 1B, R18.6-R18.9 from Fase 2, R18.10-R18.11 in Fase 3; R18.12 and R18.13 from Fase 2 (see [requirements](../product/requirements.md#release-phases)).

---

## 10. L7: Performance Bench (R12)

A `bench/` harness generates workspaces and measures. Absolute numbers are asserted only on the reference machine; CI checks regression against a stored baseline.

Reference machine: 4 cores, 8 GB RAM, SSD, Windows 11 *(proposal)* (R12).

| Req | Budget *(proposal)* | How measured | Where |
|---|---|---|---|
| R12.1 | Installer <= 15 MB | Size of the produced per-user installer and portable build; every WebView2 option from TS-§2 measured | CI size gate, reference machine for sign-off |
| R12.2 | Cold start < 2 s | Launch the binary N times from a cold process, time until the first interactive frame is reported by the app | Reference machine |
| R12.3 | Idle memory <= 150 MB, 500-test workspace, host process only (WebView2 excluded, ADR-0009) | Open a generated 500-test workspace, wait idle, read working set of the Rust host process; also record the WebView2 child tree as information, not as a gate | Reference machine |
| R12.4 | Engine overhead <= 20 ms p95 per step | `FakeDriver` at zero latency, navigate-click-assert loop, 10,000 steps, p95 of per-step time; also the same loop on the fixture page over CDP minus measured browser time | CI regression, reference machine for sign-off |
| R12.5a | Open 500 tests < 1 s | Time the workspace open of a generated 500-test workspace | CI regression, reference machine |
| R12.5b | Keystroke p95 < 100 ms, 1,000 steps | Scripted edits in the step table under the WebView, input-to-paint latency | Reference machine |
| R12.6 | Workers capped by free memory, 400 MB per browser | Fake memory probe at L2; one real check with memory limited on a Linux runner | L2, CI |
| R12.7 | Windows 10 22H2 and 11, 100-200% scaling | Manual and scripted UI pass at 100, 150, 200% on the reference machine | Reference machine, per release |

Rules:

1. A budget miss fails the release gate. The Fase 0 sign-off records the measured value and the owner decides to change the number or the design (R12.8, TS-§11); the test is never relaxed silently.
2. CI hardware is not the reference machine, so CI asserts that a metric did not regress by more than a threshold against the last accepted baseline *(proposal: 20 percent)*, not the absolute number.
3. The harness generates its own workspaces (500 tests, 1,000-step test) from a seed so runs are comparable and no large files are committed.
4. The prototype for Fase 0 uses this harness in throwaway form; the sign-off record is the first baseline (E00, R12.8).
5. A dependency bump that touches the shell, UI runtime, or driver re-runs R12.1-R12.3 (TS-§13 item 5).

---

## 11. L7: Accessibility (NFR-8)

Target: WCAG 2.2 AA for core flows (open workspace, edit steps, record, run, read result).

| Check | Tool *(proposal)* | Req |
|---|---|---|
| Automated rule scan of each core view | axe-core inside Vitest component tests, and on the running UI through the WebView remote debugging port on the Windows leg | NFR-8 |
| Keyboard-only walkthrough of each core flow, scripted | Scripted key events; every control reachable, focus visible, no focus trap, focus restored after a dialog | NFR-8 |
| Non-drag alternative | Test asserts every drag operation has a move up/down command with the same effect | R2.4 |
| Table semantics | Step table exposes a table role with column headers and row state (disabled, invalid) | R2.1, R2.5 |
| Status not by color alone | Pass, fail, healed, flaky carry text or icon, not only color | R9.2 |
| Contrast and scaling | Token contrast checks at design time; UI checked at 200% display scaling | R12.7, [UI guidelines](../design/ui-guidelines.md) |
| Screen reader | Manual pass with NVDA on Windows per release; VoiceOver on macOS before that platform ships | NFR-8, NFR-9 |

Automated scans catch part of the problem; the manual pass is a release-gate checklist item, not optional.

---

## 12. CI Matrix and Flake Policy

### 12.1 Matrix

| Leg | Runner | Browsers | Purpose |
|---|---|---|---|
| Windows | Windows Server or Windows 11 image | Chrome, Edge | Primary platform (NFR-9, R12.7): all layers, installer build, size gate, a11y scan, host smoke |
| Ubuntu | Current Ubuntu LTS image | Chrome | L1-L5, CLI headless without a display, WebKitGTK build of the host, Xvfb for the GUI smoke |
| macOS | Current macOS image | Chrome, Edge if installed | L1-L5, WKWebView host smoke; signing and notarization dry run before macOS ships |

| Job | Trigger | Content |
|---|---|---|
| `fast` | Every push and pull request | `cargo fmt --check`, `clippy`, `cargo deny`, L1, L2, UI unit tests, `npm audit`; all three OS |
| `browser` | Every push and pull request | L3, L4 smoke suite, CLI black-box; all three OS |
| `nightly` | Schedule | Full L4 widgets suite, parity run, bench regression, a11y scan, three-OS full run, SBOM generation check |
| `release` | Tag | Installer and portable build, signing, SBOM, size gate, release notes check (R17.1, R17.2) |
| `reference` | Schedule, reference machine only | L6 dogfood, absolute R12 numbers, scaling pass |

Rules:

1. Builds use `--locked` and `npm ci`; the toolchain files pin Rust and Node (TS-§13).
2. Cache keys include the lockfile hash.
3. Test results upload as JUnit XML plus the noj-test HTML report for fixture runs, which also exercises R9.5.
4. Failed browser tests upload their artifacts (screenshots, console logs) and the browser version.
5. No job needs an account, a hosted service, or outbound network at test time apart from package installs (NFR-3). The CI itself is not part of the product (D12 on cloud).
6. Linux and macOS legs run a subset of L4 until each platform ships (NFR-9); the subset is the `smoke` suite.

### 12.2 Flake policy

| Rule | Detail |
|---|---|
| No retry to green | CI does not re-run a failed test automatically |
| Quarantine | A test failing 2 times in 20 nightly runs without a code change moves to a `quarantine` list with an owner and a 14-day limit *(proposal)*; the job reports the list every run |
| Root cause first | A quarantined L4 test is a suspect bug in auto-wait (D10) or an adapter, not a reason to add a sleep |
| No fixed sleeps in tests | Tests wait for conditions through the same auto-wait the product ships; a fixed sleep in a test needs a comment naming the reason |
| Time | L2 uses paused virtual time; L3 and L4 use condition waits with a generous timeout so slow CI machines do not flake |
| Isolation | One browser and one temp profile per test or per worker; no shared state across tests |
| Leaks | A final CI step fails if any browser process launched by the tests is still alive (R6.4, NFR-4) |

---

## 13. Phase Gates

A phase does not close until its tests exist and pass.

| Phase | Test gate |
|---|---|
| Fase 0 | Prototype harness measures R12.1-R12.5; CDP launch, injection, and click pass on Chrome and Edge (R12.8) |
| Fase 1A | L1, L2, driver conformance and L3 on all three OS; step-table keystroke and workspace open benches; installer size gate; `smoke` fixture suite through the CLI-equivalent engine path; a11y automated scan baseline |
| Fase 1B | Recorder tests (section 5.3); L4 `grid`, `datepicker-material`, `datepicker-others`, `overlay-dialog`, `frames-shadow`; secret masking property tests; R18.1-R18.5 on the fixture and then on the BCAF apps |
| Fase 2 | `noj-cli` black-box and exit codes; parity run; parallel and memory-cap tests; reports; `upload-download` and `rate-limit` pages; dogfood series (R18.12) |
| Fase 3 | WebDriver adapter passes the conformance suite or reports the capability gap; healing tests; `captcha-gate`; screenshot comparison threshold tests (R8.6); import tests with sample exports (R13, OP-6) |
| Fase 4 | Script sandbox: no filesystem or network, time and memory limits fail the step with a clear error, restricted mode on first open (R14) |

---

## 14. Open Questions

| ID | Question | Decided by |
|---|---|---|
| Q-01 | ag-grid edition in the fixture: the CRM Portal uses Enterprise (R18); does the fixture need Enterprise-only features, and how is a license key kept out of the repo | E16 design |
| Q-02 | Which CI service hosts the matrix, and whether it offers Windows 11 with Edge; this document is provider-neutral | E00 or E14 |
| Q-03 | UI latency measurement under WebView2: remote debugging port versus an in-app timing hook | Fase 0 prototype |
| Q-04 | Whether the 20-run dogfood series needs a fixture stand-in until OP-7 and OP-8 resolve, and how the result is labeled | Product owner |
| Q-05 | Property-test and bench crate choices (`proptest`, `criterion`) are proposals pending a dependency review per TS-§10 | E00 |
