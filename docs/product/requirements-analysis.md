# Requirements analysis

Decisions D1-D12 are defined in requirements.md and not restated here. Source: [requirements.md](requirements.md) (Draft v1, 2026-12-15), the only place criteria text lives. This document summarizes it by token. Epic IDs refer to the [epic breakdown](../planning/epic-breakdown.md); sequencing: [roadmap](../planning/implementation-roadmap.md); risks: [risk register](../planning/risk-register.md).

## 1. Functional requirements

Fase span is the range over which the section's criteria ship (per "Release Phases" and inline markers). The owning epic holds the section; exceptions are moved to the epic named in the notes.

| Req | Title | Fase span | Owning epic | Notes |
|---|---|---|---|---|
| R1 | Workspace | 1A | E01 | R1.6 is vacuous until R7.5 ships in 1B (1A tests contain no secrets) |
| R2 | Test Case and Step Editor | 1A | E02 | R2.5 unknown-variable check and the R2.2 store-value action need R7 resolution (Fase 2); see Q-01 |
| R3 | Recorder | 0 (spike)-1B | E05 | R3.1 spike in E00; R3.6 placeholder binds through R7.5 (E08); R3.3 uses R4 locators (E06) |
| R4 | Element Repository and Locators | 1B | E06 | Step targets in 1A use inline locator lists (R4.2) until the repository ships; see Q-01 |
| R5 | Execution Engine | 0 (spike)-1A | E03 | R5.1 spike in E00; R5.6 parallelism between tests → E09 (R10.3) |
| R6 | Browser Management | 1A-3 | E04 | R6.5 (Firefox, Safari through WebDriver) in Fase 3; Safari scope is OP-4; R6.3 permissions feed R18.11 |
| R7 | Variables, Environments, and Data-Driven Runs | 1B-2 | E08 | R7.5 secrets in 1B; R7.1-R7.4, R7.6, R7.7 in 2; R7.5 store is the OS credential store (R1.6) |
| R8 | Assertions and Waits | 1A-3 | E03 | R8.6 screenshot comparison in Fase 3 |
| R9 | Results, Reports, and History | 1A-2 | E07 | R9.1-R9.3 in 1A; R9.4-R9.8 in 2; R9.4 video depends on OP-5 |
| R10 | Suites and Scheduling | 2 | E09 | R10.3 default worker count follows R12.6; R10.6 scheduling is the CLI (R11) |
| R11 | Headless CLI | 2 | E10 | R11.4 CLI links no Tauri (D7); R11.5 env-var secrets fallback |
| R12 | Performance and Platform | 0-1A | E14 | R12.8 prototype and sign-off → E00; R12.1 installer size and R12.7 platform packaging here; R12.6 → E09; R12.2-R12.5 are budgets measured in E00 and gated in E01, E02, E03 |
| R13 | Import and Export | 3 | E11 | R13.2 Katalon best effort depends on OP-6 |
| R14 | Scripting (Escape Hatch) | 4 | E13 | |
| R15 | Debugging and Authoring Aids | 1B | E06 | R15.1-R15.5 need R5 pause and resume (E03) |
| R16 | Locator Healing | 3 | E12 | Builds on D5 fallback order; locator health in SQLite |
| R17 | Distribution, Updates, and Privacy | 1A | E14 | R17.5 licensing is OP-3 |
| R18 | Reference Applications (Acceptance Gate) | 1B-3 | E15 | R18.3-R18.5 → E16; R18.12 and R18.13 apply from Fase 2; R18.10-R18.11 in 3 |

Engineering-only work with no R section (workspace scaffold, CI, prototype throwaway code, sign-off) lives in E00.

## 2. Non-functional requirements

Rows follow the "Non-Functional Summary" order. Each maps to at least one story.

| ID | Area | Measurable target | Source criteria |
|---|---|---|---|
| NFR-1 | Users | QA first, developers second, no login | D8; project overview "Target users" |
| NFR-2 | Weight | Installer <= 15 MB, idle <= 150 MB, cold start < 2 s *(proposals)* | R12.1-R12.3, D9, D11 |
| NFR-3 | Offline | Fully offline, data local (D8) | D8, R17.3, R17.4 |
| NFR-4 | Reliability | Auto-wait default, no run left unfinished, no orphan browser processes | D10, R5.2, R5.7, R6.4 |
| NFR-5 | Data integrity | Atomic files, schema versions, DB loss never loses tests | D3, R1.3, R1.4, R1.5 |
| NFR-6 | Parity | One engine for GUI and CLI (D7) | D7, R11.2 |
| NFR-7 | Security | Secrets in OS store, script sandbox, restricted mode | R1.6, R7.5, R14.1, R14.4 |
| NFR-8 | Accessibility | WCAG 2.2 AA for core flows, non-drag alternatives | R2.4 |
| NFR-9 | Platform | Windows 10 22H2+ and 11 first, macOS and Linux later | R12.7 |
| NFR-10 | Extensibility | New actions, locator kinds, drivers, widget adapters, and report formats without rework | D2, D4, D5, R18.3-R18.5 |

Further numeric targets (all *(proposal)*, validated by the Fase 0 prototype, D11):

| Metric | Target | Criterion |
|---|---|---|
| Reference machine | 4 cores, 8 GB RAM, SSD, Windows 11 | R12 |
| Engine overhead per step | <= 20 ms p95, excluding browser time and waits | R12.4 |
| Open workspace with 500 tests | < 1 s | R12.5 |
| Step table with 1,000 steps | keystroke p95 < 100 ms | R12.5 |
| Memory estimate per browser instance | 400 MB default | R12.6 |
| Step timeout | 10 s default | R5.2 |
| Stop ends browser session | within 2 s | R5.4 |
| Retention | last 50 runs | R9.4 |
| Reference suite pass rate | >= 95 percent over 20 consecutive runs | R18.12 |

## 3. System boundaries and integrations

```mermaid
flowchart LR
  user([QA engineer / developer]) --> app
  subgraph app[noj-test - local only]
    ui[UI host] --> engine[Engine]
    cli[CLI] --> engine
    engine --> ws[(Workspace files)]
    engine --> db[(Local SQLite)]
  end
  engine -->|CDP| chromium[Chrome / Edge]
  engine -->|WebDriver, Fase 3| other[Firefox / Safari driver]
  chromium --> sut[Application under test]
  other --> sut
  engine --> os[OS credential store]
```

Inside: UI host, engine, CLI, workspace files, local database. Outside: the browser, the application under test, the OS credential store, and everything else. Nothing is hosted; no accounts, no telemetry (D8). The browser is the user's own install (D1); noj-test launches it with a temporary user data directory (R6.2) and closes it at run end (R6.4).

### External integrations

| Integration | Direction | Used for | Requirement |
|---|---|---|---|
| Chrome and Edge (installed) | local process, CDP | Launch, drive, record by injection | D1, D2, D6, R6.1 |
| Firefox and Safari drivers (installed by the user) | local process, WebDriver | Cross-browser runs; missing driver is reported, never downloaded | D2, R6.5, OP-4 |
| Application under test | outbound, test traffic only | The only default network traffic | D8, R17.4 |
| OS credential store | local | Secret variable values | R1.6, R7.5 |
| File system | local | Workspace folders, atomic writes, change detection, `.noj-test/` artifacts | D3, R1, R9.4 |
| SQLite database | local | Run history, step results, artifact index, recorder drafts, locator health | D3, R9.1, R3.7, R16.4 |
| Selenium IDE `.side`, Katalon exports | file import | Migration | R13.1, R13.2 |
| Playwright and Selenium snippets, workspace zip | file export | Convenience export, backup | R13.3, R13.4 |
| JUnit XML, HTML, JSON reports | file export | CI and sharing | R9.5, R11.1 |
| Update server | outbound, opt-in, off by default | Update checks | R17.3, D8 |
| OS scheduler | calls the CLI | Local scheduling, no built-in scheduler | R10.6, R11 |

## 4. Assumptions

| ID | Assumption |
|---|---|
| A-01 | The stack (Tauri 2, Svelte 5, Rust, rusqlite) passes the R12.8 prototype; a failed budget triggers a re-decision before E01 starts (E00 sign-off). |
| A-02 | Chrome and Edge expose a CDP endpoint through a launch flag on all three platforms; the prototype confirms it on Windows first. |
| A-03 | Fase boundaries in "Release Phases" are accepted as proposed; OP-2 allows adjustment. |
| A-04 | The reference-app facts in R18 hold at design freeze; they are re-verified then (R18 note). |
| A-05 | The OS credential store is available on the user's machine; where it is not, only the CLI fallback of R11.5 applies. |
| A-06 | The reference suites run against environments the team controls (OP-7), never against production. |
| A-07 | Tests record against pages without `data-testid`; role, label, text, and placeholder locators suffice for the reference apps (R18.2). |
| A-08 | Open points are tracked as OP-1..OP-9 in the order they appear in requirements.md. |
| A-09 | Coverage and mutation gates are engineering targets set in the testing strategy, not requirements. |

## 5. Open questions

Open Points OP-1..OP-9 from requirements.md. Needed-by is a proposal and follows OP-2.

| ID | Question | Needed by | Linked epics |
|---|---|---|---|
| OP-1 | Product name and trademark clearance | Fase 1A release (installer, R17.1) | E14 |
| OP-2 | Fase boundaries | Fase 0 exit | All |
| OP-3 | Licensing model | Fase 1A release (R17.5) | E14 |
| OP-4 | Safari in scope, or only Chrome, Edge, and Firefox | Start of Fase 3 | E04 |
| OP-5 | Video recording: ship no encoder, or a light optional one | Start of Fase 2 (R9.4) | E07 |
| OP-6 | Katalon import fidelity depends on obtaining sample exports | Start of Fase 3 (R13.2) | E11 |
| OP-7 | Environments and test accounts for the reference suites | Start of Fase 1B (R18.1) | E15 |
| OP-8 | Non-production CRM Portal environment with reCAPTCHA disabled or a test key | Start of Fase 3 (R18.10) | E15 |
| OP-9 | Whether to add `data-testid` to the reference apps (a change in those repos) | Start of Fase 1B (R18.2) | E15 |

Open points specific to this analysis:

| ID | Question | Linked epics |
|---|---|---|
| Q-01 | Fase 1A includes the R2.2 store-value action, R2.5 unknown-variable validation, and R2.7 call-with-parameters, while R7 variable resolution ships in Fase 2 and R4 repository in 1B. Proposal: 1A ships the action and parameter model with local-scope resolution only (run-scoped values, call parameters, inline locators); the full R7.2 precedence chain ships in Fase 2. | E02, E03, E08 |
| Q-02 | R5.3 captures a failure screenshot in Fase 1A and R9.2 shows it, while the `.noj-test/` artifact store and retention of R9.4 are listed in Fase 2. Proposal: 1A writes artifacts to `.noj-test/` without retention; R9.4 adds the retention setting. | E03, E07 |
| Q-03 | R12.6 (worker cap by free memory) sits in the Fase 1A section, while parallel workers arrive with R10.3 in Fase 2. Proposal: 1A ships the memory estimator; 2 consumes it. | E09 |
