# Implementation Roadmap

Milestones follow the "Release Phases" of the [requirements](../product/requirements.md). Phase boundaries are proposals (OP-2) and there are no dates. Epic details: [epic breakdown](epic-breakdown.md). Risks: [risk register](risk-register.md).

```mermaid
flowchart LR
  M0["0 Prototype sign-off"] --> M1A["1A Foundation"] --> M1B["1B Record, locate, secrets, widgets"] --> M2["2 Automation"] --> M3["3 Resilience and reach"] --> M4["4 Scripting"]
```

Each phase from 1A on is usable standalone. A story never ships across phases; a criterion that spans phases is split (see the story Fase table in the epic breakdown). All numeric exit targets are the *(proposal)* numbers of requirements.md until Fase 0 validates them (D11).

## Milestones

### 0 - Prototype sign-off
- **Theme:** throwaway prototype on the reference machine (4 cores, 8 GB RAM, SSD, Windows 11); nothing from it ships.
- **Epics:** E00.
- **Entry:** requirements Draft v1 reviewed; stack locked (Tauri 2, Svelte 5, Rust, rusqlite).
- **Exit:**
  - R12.8 numbers recorded on the reference machine: installer <= 30 MB (R12.1), cold start < 2 s (R12.2), idle memory <= 150 MB with a 500-test workspace open (R12.3), engine overhead <= 20 ms p95 per step (R12.4), workspace open < 1 s and keystroke p95 < 100 ms with 1,000 steps (R12.5). A missed number is recorded with the decision taken (accept, re-scope, or re-open the stack through an ADR).
  - CDP launch, injection, and a click performed on Chrome and on Edge (R12.8, R5.1 spike).
  - Injected recorder (R3.1 spike) captures one click on an Angular page, with the event returned over the CDP binding and no extension installed (D6).
  - Sign-off recorded; design freeze follows it.
  - Recorded 2026-12-16: [sign-off and design freeze](e00-signoff.md), [budget results](e00-budget-results.md), [CDP spike](e00-cdp-spike.md), [injection spike](e00-injection-spike.md). R12.3 missed on the tree metric and redefined to the host process by [ADR-0009](../architecture/adr/0009-webview-idle-memory-budget.md).

### 1A - Foundation
- **Theme:** write a test by hand, run it, see why it failed.
- **Epics (order):** E01 and E04 and E02 (parallel) -> E03 and E07 (1A stories) -> E14 (parallel after E01).
- **Entry:** Fase 0 exit; OP-2 settled.
- **Exit:**
  - Workspace create, open, save works with atomic writes, `schemaVersion`, read-only on newer schema, and external-change detection (R1.1-R1.5).
  - A test of every action in R2.2 can be edited in the step table and run; undo and redo work; every drag has a move up or down command (R2.3, R2.4).
  - Auto-wait and assertions pass the engine test suite; stop ends the browser session within 2 s; a hung call is cancelled at its timeout and the run is marked errored (R5.4, R5.7).
  - No orphan browser process after end, cancel, or app exit, verified on Windows (R6.4).
  - Run view shows timeline, status, duration, and failure screenshot (R9.1-R9.3).
  - Budgets of R12.1-R12.5 hold on the reference machine in the release build.
  - Per-user installer and portable build are produced, signed, with an SBOM (R17.1, R17.2); the network audit shows no request other than test traffic (R17.4).
  - Open points OP-1 and OP-3 resolved or recorded as accepted for release (R17.5).
  - **Completed** on `main` (see [implementation-plan](implementation-plan.md) §4).

### 1B - Record, locate, secrets, widgets
- **Theme:** record the reference apps without hand-written code.
- **Epics (order):** E08 (S01 secrets) -> E06 -> E05 and E16 -> E15 (S01-S02).
- **Entry:** 1A exit; OP-7 and OP-9 decided.
- **Exit:**
  - BCAF login and one grid navigation are recorded and replayed on both BCAF apps without hand-written code (R18.1).
  - Elements without `data-testid` get a usable primary locator with a match count (R18.2).
  - ag-grid steps (wait for rows, find row by cell text, read and click a cell, scroll a virtualized grid) work and are recorded as grid-aware steps (R18.3).
  - Angular Material, PrimeNG, and React multi-date pickers, plus select dropdowns and dialogs in overlay portals, work and record "set date" as a value step (R18.4, R18.5).
  - Password fields are never recorded; secrets are stored in the OS credential store, masked, and absent from workspace files (R3.6, R7.5, R1.6).
  - Pausing on failure, fixing a locator, and resuming from that step works (R15.5).
  - **Completed** on `main` (OP-7 & OP-9 decided; see [implementation-plan](implementation-plan.md) §4–§5).

### 2 - Automation
- **Epics:** E08 (S02-S06), E07 (S04-S06), E09, E10, E15 (S03, S04, S06).
- **Entry:** 1B exit; OP-5 decided (video or no video).
- **Exit:**
  - Same test produces the same step results from GUI and CLI (R11.2); exit codes 0, 1, 2, 3 verified (R11.3); the CLI binary does not link the Tauri runtime (R11.4).
  - Data-driven runs report one result per row (R7.4); precedence order verified by test (R7.2).
  - Parallel workers never exceed the memory-based cap and the UI states a lowered count (R10.3, R12.6).
  - HTML (opens offline), JUnit XML, and JSON reports export with secrets masked (R9.5, R9.6).
  - Upload, download assertion, login-once, rate-limit warning, and UAT CSV rows work on the reference apps (R18.6-R18.9).
  - Reference suites reach >= 95 percent pass rate over 20 consecutive runs on the reference machine within R12 budgets (R18.12) and contain no credentials (R18.13).
  - **Completed** on `main` (`f57efe2`; OP-5 decided as Opsi B1).

### 3 - Resilience and reach
- **Epics:** E12, E11, E04 (S06), E03 (S06), E15 (S05).
- **Entry:** 2 exit; OP-4, OP-6, and OP-8 decided.
- **Exit:**
  - Healed steps are marked, listed after the run, and a file changes only on user acceptance; no candidate is auto-applied (R16.1-R16.3).
  - Firefox runs through the WebDriver adapter with a clear message when the driver is missing; Safari per OP-4 (R6.5).
  - `.side` import reports every unmapped command; Katalon import is documented with a supported-command table (R13.1, R13.2).
  - Screenshot comparison assertion works against a stored baseline (R8.6).
  - CRM Portal captcha routes work without bypassing the captcha: saved login state, test-key environment, or manual step (R18.10); softphone prompts dismissed through the profile (R18.11).
  - **Completed** on `main` (`5af61bd`, `5b600a5`, `58de0d2`, `5eac09e`, `e8f4054`; OP-4, OP-6, OP-8 decided).

### 4 - Scripting
- **Epics:** E13.
- **Entry:** 3 exit.
- **Exit:**
  - Script step runs in the QuickJS sandbox with no filesystem or network access; time and memory limits fail the step with a clear error (R14.1-R14.3).
  - A workspace with scripts opens in restricted mode until trusted; scripts are visible in editor and report (R14.4, R14.5).
  - **Completed** on `main` (`61d6d44`; Q-02, SEC-57, and restricted-mode banner defaults recorded).

## Critical path

E00 (sign-off) -> E01 -> E02 -> E03 (needs E04) -> E08 secrets -> E06 -> E05 (with E16) -> E15 (1B) -> E08 rest -> E09 -> E10 -> E15 (reference suite pass rate). E07 (1A stories) and E14 run beside E03; E12 follows E06 in Fase 3.

Cross-cutting order rule: driver port and engine before recorder; locators before recorder and healing; secrets before recording of login forms.

## Rules

- Decision tasks (label `decision`) gate the stories that depend on them: OP-2 gates Fase 0 exit; OP-7 and OP-9 gate 1B; OP-5 gates Fase 2; OP-4, OP-6, OP-8 gate Fase 3.
- Fase 0 code is throwaway; production code starts in E01 after the sign-off record exists.
- The roadmap changes only through the planning docs.
