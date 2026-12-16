# 0009. WebView2 idle memory against R12.3

## Status

Proposed. Owner decides; no budget is relaxed by this document.

## Context

The E00 prototype measured R12.3 on the reference machine ([budget results](../../planning/e00-budget-results.md)). With a 500-test workspace open and 10 s idle, the app process tree (Rust process plus all WebView2 child processes) has a median working-set sum of 502.5 MB (max 632.5 MB) and a private-bytes sum of about 293 MB. The budget is <= 150 MB *(proposal)*, "excluding any browser".

Breakdown from one run: Rust process 26.6 MB working set; six WebView2 processes 10 to 207 MB each. With no workspace open the tree is about 345 MB working set / 141 MB private, so the WebView2 baseline alone is above the budget on the tree-sum metric. The 500-test workspace adds about 155 MB working set, mostly in the renderer.

All other R12 budgets passed. The locked stack is Tauri 2 (WebView2 on Windows), Svelte 5, Rust ([ADR-0002](0002-tauri-svelte-rust-stack.md)).

## Decision

Not yet taken. Options for the owner:

1. **Accept, redefine the metric:** R12.3 counts only the Rust process and its own allocations (26.6 MB measured), treating WebView2 as the browser engine. Stack stays.
2. **Accept, raise the number:** keep the tree-sum metric and set a new budget from the measurement (about 550 MB working set, about 300 MB private). Stack stays.
3. **Reduce, then re-measure:** keep the budget, load less into the renderer (paged or lazy step data, no full workspace payload over IPC), re-run the prototype. Stack stays; needs a new E00 measurement before sign-off.
4. **Re-open the stack:** evaluate a lighter UI host. Largest cost; invalidates ADR-0002.

## Consequences

- Until decided, [e00-signoff](../../planning/e00-signoff.md) carries the verdict "stack re-opened for R12.3" and the design freeze is not written.
- Options 1 and 2 change requirement text, which only the product owner can do.
- Option 3 is bounded by the WebView2 baseline of about 141 MB private with an empty workspace, so it cannot reach 150 MB on the tree-sum metric by itself.

## Alternatives considered

- Relax R12.3 silently in the testing strategy: rejected, misses are recorded, never relaxed ([testing strategy §10](../../engineering/testing-strategy.md)).
- Fixed-runtime WebView2: does not lower process memory and adds about 180 MB to the installer (fails R12.1).
