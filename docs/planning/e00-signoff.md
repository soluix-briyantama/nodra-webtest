# E00 Prototype sign-off (Fase 0)

Date: 2026-12-16. Status: **signed off, design freeze recorded.** R12.3 was missed on the tree-sum metric; the owner chose to redefine the metric to the Rust host process ([ADR-0009](../architecture/adr/0009-webview-idle-memory-budget.md), Accepted).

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
| R12.3 idle memory | <= 150 MB, 500 tests | Original metric (app + WebView2 tree): working-set sum median 502.5 MB (max 632.5), private sum about 293 MB, **fail**. Metric after ADR-0009 (Rust host only): 26.6 MB working set / 5.6 MB private with 500 tests (1 run); 23.7-25.7 MB / 4.9-5.0 MB for the skeleton shell without workspace (5 runs) | Pass on the decided metric; the fail on the tree metric is recorded, not hidden |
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

- Isolated world `noj-agent` observed a capture-phase `click` on `document` for a real `Input.dispatchMouseEvent` click on an Angular button; payload `id: "ng-btn"` on Chrome and Edge. No main-world fallback needed. No extension installed.
- The binding fired from the isolated context with and without `executionContextName`.
- Under `script-src 'none'` the injected script still ran and the binding fired.
- Not covered: events other than click, iframes and OOPIFs, the `setAutoAttach` / `waitForDebuggerOnStart` flow. Q-04 stays open for those.

## R12.8 statement

R12.1-R12.5 were measured on the reference machine, and CDP launch, injection and click were performed on Chrome and Edge. One number was missed on the original metric (R12.3, tree sum). The owner accepted option 1 of ADR-0009 on 2026-12-16: R12.3 now counts the Rust host process only and treats WebView2 as the browser engine. The number 150 MB was not changed; the measured scope was.

## Stack verdict

**Locked stack stands (Tauri 2, Svelte 5, Rust).** All of R12.1-R12.5 pass on the metrics as now defined, and both browsers pass launch, inject and click. Caveats the owner accepted by choosing option 1: the WebView2 tree stays at about 500 MB working set / 293 MB private with 500 tests (about 141 MB private empty), which is no longer gated; R12.3 evidence for the host process rests on one run with the 500-test workspace and must be re-measured with real workspace parsing in Fase 1A.

## Design freeze

Design freeze recorded 2026-12-16 after the owner decision on ADR-0009. The locked stack and the budgets in requirements R12 (still *(proposal)* until the owner removes the marker) are the baseline for Fase 1A. Changing the stack or a budget from here needs a new ADR.
