# 0009. WebView2 idle memory against R12.3

## Status

Accepted (owner decision, 2026-12-16): option 1. R12.3 counts the Rust host process only; the OS WebView (WebView2) is treated as the browser engine.

## Context

The E00 prototype measured R12.3 on the reference machine ([budget results](../../planning/e00-budget-results.md)). With a 500-test workspace open and 10 s idle, the app process tree (Rust process plus all WebView2 child processes) has a median working-set sum of 502.5 MB (max 632.5 MB) and a private-bytes sum of about 293 MB. The budget is <= 150 MB *(proposal)*, "excluding any browser".

Breakdown from one run: Rust process 26.6 MB working set; six WebView2 processes 10 to 207 MB each. With no workspace open the tree is about 345 MB working set / 141 MB private, so the WebView2 baseline alone is above the budget on the tree-sum metric. The 500-test workspace adds about 155 MB working set, mostly in the renderer.

All other R12 budgets passed. The locked stack is Tauri 2 (WebView2 on Windows), Svelte 5, Rust ([ADR-0002](0002-tauri-svelte-rust-stack.md)).

## Decision

Option 1 chosen. The options considered:

1. **Accept, redefine the metric:** R12.3 counts only the Rust process and its own allocations (26.6 MB measured), treating WebView2 as the browser engine. Stack stays.
2. **Accept, raise the number:** keep the tree-sum metric and set a new budget from the measurement (about 550 MB working set, about 300 MB private). Stack stays.
3. **Reduce, then re-measure:** keep the budget, load less into the renderer (paged or lazy step data, no full workspace payload over IPC), re-run the prototype. Stack stays; needs a new E00 measurement before sign-off.
4. **Re-open the stack:** evaluate a lighter UI host. Largest cost; invalidates ADR-0002.

## Consequences

- [e00-signoff](../../planning/e00-signoff.md) records the verdict "locked stack stands" and the design freeze.
- R12.3 now gates the host process only. The WebView2 tree (about 500 MB working set, about 293 MB private with 500 tests, about 141 MB private empty) is recorded as information in each measurement and is not a gate. A user on a very small machine still pays that cost; the requirement no longer protects against it.
- Evidence for the new metric is thin: host process 26.6 MB working set / 5.6 MB private in one run with the 500-test workspace; skeleton shell without workspace 23.7-25.7 MB working set / 4.9-5.0 MB private in 5 runs. Re-measure in Fase 1A when real workspace parsing exists (R12.3 is re-run on every shell, UI runtime or driver bump, TS-§13 item 5).
- Requirement text R12.3 and testing strategy §10 row R12.3 are updated in the same change; the *(proposal)* marker stays until the owner removes it.

## Alternatives considered

- Relax R12.3 silently in the testing strategy: rejected, misses are recorded, never relaxed ([testing strategy §10](../../engineering/testing-strategy.md)).
- Fixed-runtime WebView2: does not lower process memory and adds about 180 MB to the installer (fails R12.1).
