# 0013. Engine driver dispatch, attach-only browser and evidence in the event stream

## Status

Accepted (2026-12-16); the dev env var decision is superseded by [ADR-0014](0014-browser-launch-profiles-and-process-lifetime.md).

## Context

E03 adds the run engine ([ADR-0004](0004-driver-port-cdp-and-webdriver.md) defined the port). Three choices were left open in `clean-architecture.md` and the E03 plan: how the engine holds its driver (trait object or generic), how E03 reaches a browser before E04 owns detection and launch, and where failure evidence lives before the run store exists (E07).

## Decision

- The engine holds `Arc<dyn BrowserDriver>`, chosen at the composition root per profile. The port is made dyn-compatible with `async-trait`. A generic parameter would spread `D: BrowserDriver` through `noj-engine`, the run loop and `src-tauri` for no measurable gain: each call crosses a CDP socket, so one virtual dispatch is noise (engine overhead is 5.7 µs per step against the 20 ms budget, R12.4).
- E03 was attach-only (superseded by ADR-0014). `run_start` read `NOJ_TEST_CDP_ENDPOINT` (an `http://127.0.0.1:<port>` or `ws://` URL; loopback only, enforced for both the given endpoint and the `webSocketDebuggerUrl` it returns) and drives a tab it creates itself. It never closed the browser, only its own tab. The env var was dev-only and is removed by E04.
- Failure evidence (screenshot as base64 PNG, URL, DOM snippet, console and network errors, and the names of evidence the adapter could not provide) travels inside `StepResult` events on the `Channel<RunEvent>`. There is no artifact store until E07. The CSP gains `img-src 'self' data:` so the UI can show the screenshot; no other directive changes.

## Consequences

- Measured on the release build: installer 2.51 MiB (E02: 2.12 MiB, budget 15 MiB), so `async-trait`, `tokio-tungstenite` and the dyn port cost about 0.4 MiB; host idle working set 28.7 MB (E02: 28.4 MB, budget 150 MB).
- Until E04 a user had to start Chrome or Edge with `--remote-debugging-port` and set the env var; since E04 noj-test launches the browser itself.
- Screenshots in events make large payloads over IPC; E07 moves them to files and keeps references in the event.
- Retry reuses the browser session; E04 gives a fresh profile per attempt.
- CDP quirks found against real Chrome and Edge (the L3 suite pins them): `GET /json/version` must be sent as HTTP/1.1 and read to `Content-Length` (HTTP/1.0 gets an empty reply, and the socket stays open after the body); an auto-attached child target paused by `waitForDebuggerOnStart` does not answer `Page.createIsolatedWorld` until `Runtime.runIfWaitingForDebugger` is sent; a page stuck in a script makes `Runtime.callFunctionOn` hang, so every call carries its own deadline; `taskkill /T` can miss browser children spawned while the tree dies, so the L3 harness also sweeps by profile path.

## Alternatives considered

- Generic `BrowserDriver` parameter: rejected, see above.
- Launching a browser in E03: duplicates E04 and its profile and lifecycle rules; rejected.
- Writing evidence to files in E03: needs the run store layout that E07 owns; rejected.
