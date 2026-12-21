# Epic Breakdown

This file defines the hierarchy and the epic map. It carries no status and no dates. Requirement text lives in [requirements](../product/requirements.md); the per-requirement summary is in [requirements analysis](../product/requirements-analysis.md); order and gates are in the [roadmap](implementation-roadmap.md).

## Hierarchy and ID conventions

```mermaid
flowchart TD
  E["Epic E## (capability area)"] --> S["Story E##-S## (coherent group of ~3-8 criteria)"]
  S --> T["Task E##-S##-T## (one PR, <= 3 dev-days)"]
```

| Level | ID | Size rule | Notes |
|---|---|---|---|
| Epic | `E00`-`E16` | 3-6 stories | Fixed IDs, listed below. `Fase` = earliest story Fase. |
| Story | `E03-S01` | 2-5 tasks | Never mixes Fase. Lists covered criteria individually (`R5.2`, no ranges). |
| Task | `E03-S01-T01` | <= 3 dev-days, names the target crate or `ui/` path | Tests are part of its Definition of Done. Labels: `spike`, `decision`. |

- IDs are two-digit, sequential from 01; the prefix equals the parent ID.
- Other ID families: `ADR-NNNN` architecture decisions, `RSK-nn` risks, `Q-nn` open analysis questions, `OP-n` open points, `D1`-`D12` binding decisions, `R<n>.<k>` criteria, `NFR-n`.
- `Fase` is the product release phase (0, 1A, 1B, 2, 3, 4) in which the item ships; see the [roadmap](implementation-roadmap.md).
- Epic-to-epic order is in the roadmap's critical path. Story and task dependencies are recorded as links between items.
- Every criterion, decision (D1-D12), NFR, and open point maps to at least one story.
- Criterion `Rn.k` belongs to the epic owning `Rn`, unless listed as an exception in "Owns".
- Crates: `noj-core`, `noj-engine`, `noj-driver`, `noj-store`, `noj-cli`, `src-tauri`; UI in `ui/`.

## Epic map

| ID | Epic | Goal | Requirements | Fase | Stories |
|---|---|---|---|---|---|
| E00 | Prototype and sign-off | Prove the budgets and the CDP and injection path on the reference machine before design freeze (D11); scaffold workspace and CI | R12.8, R3.1 (spike), R5.1 (spike), D11 | 0 | S01 Cargo workspace, Tauri shell, and CI scaffold; S02 Budget prototype for R12.1-R12.5 with recorded numbers; S03 CDP launch and click spike on Chrome and Edge; S04 Injected recorder spike capturing one click on an Angular page; S05 Sign-off record and design freeze |
| E01 | Workspace and storage | Open, create, and save a workspace as diff-friendly text files; SQLite beside it | R1, D3 | 1A | S01 Workspace layout and `noj-test.workspace.yml`; S02 Atomic writes, stable key order, `schemaVersion`; S03 Newer-schema read-only mode; S04 External change detection and reload; S05 Recent workspaces; S06 SQLite bootstrap and migrations |
| E02 | Step model and editor | Domain model of tests and steps, and the inline step table | R2, D4 | 1A | S01 Step and test model in `noj-core`; S02 Step table with inline editing; S03 Add, duplicate, reorder, disable, delete with undo and redo; S04 Move up and down commands (non-drag alternative); S05 Live step validation; S06 Test settings and call-test with cycle rejection |
| E03 | Execution engine and auto-wait | Deterministic run loop with auto-wait, assertions, failure evidence, run controls | R5, R8, D7, D10 | 1A | S01 Run loop and per-step result; S02 Auto-wait (attached, visible, enabled, stable); S03 Element and page assertions with retry, explicit waits, soft assertions; S04 Run controls and hung-call cancellation; S05 Failure evidence capture; S06 Screenshot comparison assertion |
| E04 | Browser management | Find installed browsers, launch with isolated profiles, never leak processes | R6, D1, D2 | 1A | S01 Chrome and Edge detection; S02 Temporary and persistent user data directories; S03 Profile settings (viewport, emulation, permissions, proxy, flags); S04 Process lifecycle and orphan prevention; S05 No-browser-found first-screen message; S06 WebDriver adapter for Firefox and Safari |
| E05 | Recorder | Record a flow in the user's browser by injection and turn it into steps | R3, D6 | 1B | S01 Injection and CDP binding transport; S02 Event capture and coalescing; S03 Frames, shadow roots, and new tabs; S04 Live step list, pause, resume, undo, assertion menu; S05 Password and secret placeholder handling; S06 Draft in SQLite and confirm-to-save |
| E06 | Element repository and locators | Named elements with ranked locators, picker, and debugging aids | R4, R15, D5 | 1B | S01 Locator kinds and ranking; S02 Element repository files and references; S03 Element picker with match counts; S04 Usage tracking and fragile-locator flags; S05 Locator tester and highlight; S06 Try-step, side panel, and fix-and-resume |
| E07 | Results, reports, history | Persist runs and show, filter, export, and retain them | R9 | 1A | S01 Run, step, and artifact tables in SQLite; S02 Run view with timeline; S03 History list with filters; S04 Artifact store and retention; S05 HTML, JUnit, and JSON export with masking; S06 Flaky marking and screenshot settings |
| E08 | Variables, environments, data | Placeholders, environments, data-driven runs, and secrets | R7, D4 | 1B | S01 OS credential store secrets with masking; S02 Placeholder resolution and precedence; S03 Environments and toolbar selector; S04 CSV and JSON data-driven runs; S05 Dynamic variables and seeded mode; S06 Unresolved-variable failure |
| E09 | Suites and parallel | Group tests, run them in parallel without overloading the laptop | R10, R12.6 | 2 | S01 Suite file model and tag expressions; S02 Setup and teardown; S03 Parallel workers with memory-aware cap; S04 Fail-fast and run-all; S05 Re-run failed tests |
| E10 | CLI | Headless binary with the same engine as the GUI | R11, D7 | 2 | S01 `noj-cli` argument model and `run` command; S02 Exit codes and progress output; S03 Report flags; S04 Secret fallback from environment variables; S05 GUI and CLI parity test |
| E11 | Import and export | Bring existing tests in, send runnable snippets out | R13 | 3 | S01 Selenium IDE `.side` import with report; S02 Katalon best-effort import; S03 Playwright and Selenium snippet export; S04 Workspace zip import and export; S05 No-overwrite confirmation |
| E12 | Locator healing | Fallback logging, confirmed repairs, and similarity candidates | R16, D5 | 3 | S01 Fallback run and healed status; S02 Post-run promotion list; S03 Similarity candidates with confidence; S04 Locator health tracking; S05 Local and deterministic guard |
| E13 | Scripting | Sandboxed JavaScript step as an escape hatch | R14 | 4 | S01 QuickJS sandbox and script step; S02 Script API; S03 Time and memory limits; S04 Restricted mode for untrusted workspaces; S05 Editor and report visibility |
| E14 | Distribution and updates | Per-user installer, portable build, signing, SBOM, opt-in updates, platform support | R17, R12.1, R12.7, D8, D9 | 1A | S01 Per-user installer and portable build; S02 Signing and SBOM; S03 Opt-in update check; S04 No-telemetry network audit; S05 Windows scaling and macOS and Linux builds |
| E15 | Reference app acceptance | Prove the product on the CRM Portal and BCAF apps | R18 (excl. R18.3-R18.5), D12 | 1B | S01 BCAF login and grid navigation record and replay (R18.1); S02 Locators without `data-testid` (R18.2); S03 Upload, download, and login-once (R18.6, R18.7); S04 Login rate limit and UAT CSV data (R18.8, R18.9); S05 CRM Portal captcha routes and softphone (R18.10, R18.11); S06 Reference suite pass rate and credential-free files (R18.12, R18.13) |
| E16 | Widget adapters | ag-grid, date pickers, and overlay widgets in engine and recorder | R18.3, R18.4, R18.5 | 1B | S01 Widget adapter interface in `noj-engine`; S02 ag-grid steps (rows, cells, virtual scroll); S03 Date picker adapters and set-date recording; S04 Overlay portals for selects, dialogs, menus, snackbars; S05 Animation settling before action |

Story Fase in epics that span phases (stories never mix Fase):

| Epic | Fase by story |
|---|---|
| E00 | All stories Fase 0 |
| E03 | S01-S05 in 1A; S06 in 3 (R8.6) |
| E04 | S01-S05 in 1A; S06 in 3 (R6.5) |
| E07 | S01-S03 in 1A (R9.1-R9.3); S04-S06 in 2 (R9.4-R9.8) |
| E08 | S01 in 1B (R7.5); S02-S06 in 2 |
| E15 | S01-S02 in 1B; S03-S04 in 2; S05 in 3; S06 from 2 (R18.12, R18.13) |
| E16 | All stories Fase 1B |

## Ownership (requirement tokens per epic)

| Epic | Owns |
|---|---|
| E00 | R12.8, R3.1 (spike), R5.1 (spike), D11 |
| E01 | R1, D3 |
| E02 | R2, D4 |
| E03 | R5 (excl. R5.1 spike), R8, D7, D10 |
| E04 | R6, D1, D2 |
| E05 | R3 (excl. R3.1 spike), D6 |
| E06 | R4, R15, D5 |
| E07 | R9 |
| E08 | R7 |
| E09 | R10, R12.6 |
| E10 | R11 |
| E11 | R13 |
| E12 | R16 |
| E13 | R14 |
| E14 | R17, R12.1, R12.7, D8, D9 |
| E15 | R18 (excl. R18.3-R18.5), D12 |
| E16 | R18.3, R18.4, R18.5 |

R12.2-R12.5 are budgets measured in E00 and enforced as gates in E01, E02, and E03; they have no separate story owner. R12.8 sign-off closes in E00.

## Mandatory E00 stories (no requirement section)

1. Cargo workspace with the crates `noj-core`, `noj-engine`, `noj-driver`, `noj-store`, `noj-cli`, `src-tauri`, and `ui/` (Svelte 5, TypeScript), with layer rules enforced in CI.
2. CI for Windows (lint, type check, unit tests, build, SBOM) with Linux added before Fase 2.
3. Throwaway prototype and design sign-off on the reference machine (R12.8, D11): the recorded numbers decide whether the locked stack stands or is re-opened through an ADR.
4. Sign-off record stored with the prototype results; design freeze happens only after it.
