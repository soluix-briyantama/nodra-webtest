# E00 Prototype sign-off (Fase 0)

Date: 2026-12-16. Status: **verdict recorded; design freeze pending owner decision on R12.3** ([ADR-0009](../architecture/adr/0009-webview-idle-memory-budget.md), Proposed).

## Environment

| Item | Value |
|---|---|
| Machine | Intel Core i7-13620H, 16 logical CPUs, 15.7 GB RAM, WD PC SN5000S SSD, Windows 11 build 10.0.26300 |
| Reference machine | R12 text lists 4 cores / 8 GB as a *(proposal)*; this machine is stronger. The owner accepted it as the reference machine on 2026-12-16, so this sign-off is final for that machine, not provisional. |
| rustc / tauri / svelte | 1.100.1 / 2.13.1 / 5.61.1 |
| WebView2 runtime | 159.0.4402.55 |
| Chrome / Edge | 158.0.8127.109 / 159.0.4402.55 |

## R12.1-R12.5 (details: [budget results](e00-budget-results.md))

| Req | Budget | Measured | Result |
|---|---|---|---|
| R12.1 installer | <= 15 MB | 1.12 MB download bootstrapper, 3.01 MB embed bootstrapper; 300.4 MB offline installer; fixed runtime not measured (about 180 MB) | Pass for bootstrapper modes; the offline and fixed-runtime options exceed the budget |
| R12.2 cold start | < 2 s | median 578 ms, max 3,900 ms (20 launches, 2 dropped, warm disk cache) | Pass on median |
| R12.3 idle memory | <= 150 MB, 500 tests | working-set sum median 502.5 MB (max 632.5); private sum about 293 MB | **Fail** |
| R12.4 engine overhead | <= 20 ms p95 | 0.0002 ms fake driver; 0.0172 ms over CDP on Chrome | Pass |
| R12.5a open 500 tests | < 1 s | median 42.6 ms, p95 46.0 ms | Pass |
| R12.5b keystroke, 1,000 steps | p95 < 100 ms | p95 16.9 ms (in-page measurement) | Pass |

## CDP launch, inject, click (R12.8, R5.1 spike) (details: [CDP spike](e00-cdp-spike.md))

| | Chrome | Edge |
|---|---|---|
| Launch, attach, click (5 runs) | 5/5 clickOk | 5/5 clickOk |
| Launch to port, median | 205 ms | 353 ms |
| Orphans after kill | 2 (max over runs) | 0 |

Open item: killing the browser process tree leaves processes behind in Chrome (1-2) and sometimes Edge. E04 must own orphan sweeping (R6.4). Not a Fase 0 budget.

## Recorder spike (R3.1 spike, Q-04, SEC-19) (details: [injection spike](e00-injection-spike.md))

- Isolated world `tl-agent` observed a capture-phase `click` on `document` for a real `Input.dispatchMouseEvent` click on an Angular button; payload `id: "ng-btn"` on Chrome and Edge. No main-world fallback needed. No extension installed.
- The binding fired from the isolated context with and without `executionContextName`.
- Under `script-src 'none'` the injected script still ran and the binding fired.
- Not covered: events other than click, iframes and OOPIFs, the `setAutoAttach` / `waitForDebuggerOnStart` flow. Q-04 stays open for those.

## R12.8 statement

R12.1-R12.5 were measured on the reference machine, and CDP launch, injection and click were performed on Chrome and Edge. One number is missed (R12.3). No budget was relaxed.

## Stack verdict

**Stack re-opened for R12.3.** Idle memory of the app tree with a 500-test workspace is about 3.3 times the proposal on the working-set metric (502.5 vs 150 MB) and about 2 times on private bytes. An empty-workspace WebView2 tree is already about 141 MB private. All other budgets and both browser paths pass. The decision options (accept with a redefined metric, accept with a new number, reduce and re-measure, re-open the stack) are in ADR-0009 and belong to the owner.

## Design freeze

Not written. It follows the owner decision on ADR-0009.
