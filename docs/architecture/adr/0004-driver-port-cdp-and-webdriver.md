# 0004. Driver port with CDP and WebDriver adapters

## Status

Accepted and implemented (D2). CDP shipped in Fase 1A; WebDriver adapter (Firefox `geckodriver` + Safari `safaridriver`, OP-4 decided) shipped in Fase 3 (`5b600a5`).

## Context

Chrome and Edge are best driven over CDP (fast, rich evidence such as console and network). Firefox and Safari expose W3C WebDriver and their own driver binaries. The engine's step semantics, auto-wait (D10), and results must not depend on which protocol is underneath (D7, R5.1). CDP-only would lock noj-test to Chromium; WebDriver-only would lose speed and failure evidence on the browsers most users run.

## Decision

- `noj-driver` defines one `BrowserDriver` port. `noj-engine` depends on the port only; no CDP or WebDriver type crosses it.
- **Adapter 1, `cdp`** (Fase 1A): Chrome and Edge, own client on `tokio-tungstenite` ([TS-§5](../tech-stack.md)).
- **Adapter 2, `webdriver`** (Fase 3): Firefox and Safari via a minimal loopback-only (`127.0.0.1`) HTTP/1.1 W3C WebDriver client over `tokio::net::TcpStream` + `serde_json` (chosen over `thirtyfour` so `noj-driver` stays compliant with `scripts/check-network-surface.mjs`, zero `reqwest`/`hyper`/`rustls`/`native-tls` deps), using the driver found on the machine; a missing driver produces a message saying where to get it (R6.5, [TS-§6](../tech-stack.md)). Behind Cargo feature `webdriver`.
- The port is expressed in engine terms, not protocol terms: open page, resolve locator in frame or shadow context, act (click, type, press, scroll, upload), read state, evaluate, screenshot, capture dialogs and tabs, close.
- Each adapter reports a **capability set** (for example console capture, network capture, injected recorder, storage state). The engine omits evidence an adapter cannot provide and says so in the result; it never fabricates it.
- Locator resolution (D5, [ADR-0007](0007-multi-locator-and-healing.md)) and auto-wait live in `noj-engine` so they behave the same on both adapters. Adapters supply primitives, not policy.
- Every port call takes a cancellation token and a timeout; a hung call ends at its timeout and the run is marked errored (R5.7).
- The recorder is a CDP feature ([ADR-0006](0006-recorder-by-injection.md)); recording on the WebDriver adapter is out of scope until a Fase 3 decision.

## Consequences

- Positive: one engine and one test format across browsers (D7); a new adapter or protocol does not change steps.
- Negative: the port is the lowest common denominator plus capabilities, so engine code must handle "capability absent" branches; Fase 3 is where this is tested.
- WebDriver is slower per call and has no console or network feed; healing and failure evidence are thinner there. Documented, not hidden.
- Contract tests run against a fake driver in `noj-engine`, and the same suite runs against each real adapter.

## Alternatives considered

- **CDP only**: smallest build, but Firefox and Safari users are excluded; the port keeps the door open at low cost.
- **WebDriver only (including WebDriver BiDi)**: uniform, but Chromium needs a driver binary (against D1) and BiDi support varies by browser.
- **Wrap Playwright or Selenium for non-Chromium browsers**: pulls in a Node or Java runtime and download of browser builds (D1, R12.1).
- **Port shaped like CDP**: leaks protocol into the engine and makes the second adapter a rewrite.
