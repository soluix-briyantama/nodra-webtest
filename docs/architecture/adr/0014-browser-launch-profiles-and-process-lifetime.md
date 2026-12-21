# 0014. Browser launch, profiles and process lifetime

## Status

Accepted (2026-12-18). Supersedes the dev env var decision of [ADR-0013](0013-engine-driver-dispatch-and-attach.md).

## Context

E04 owns browser detection, launch, profiles and the guarantee that no browser outlives a run (R6.1-R6.4, SEC-7 to SEC-13, SEC-46). E03 attached to a browser through `NOJ_TEST_CDP_ENDPOINT`.

## Decision

- Launch lives in `noj-driver::launch`, detection in `noj-driver::detect`; no new crate edge. A launched `CdpDriver` (`connect_launched`) owns its `BrowserProcess`: `close()` and `Drop` kill the whole tree. `CdpDriver::connect` stays attach-only (L3 and engine end-to-end tests); the app always launches.
- Windows: the browser is assigned to a Job Object with kill-on-close (`win32job`), so the tree dies when the host dies. Every pid is also in a registry; `kill_all()` runs on `RunEvent::Exit` and in the CLI exit path and removes the temp profile directories. Unix: own process group and `kill -KILL -- -<pid>`; no host-death kill without `unsafe`.
- Launch args: `--remote-debugging-port=0`, a dedicated `--user-data-dir`, never `--remote-debugging-address` or `--remote-allow-origins`. The endpoint comes from `DevToolsActivePort` (line 2 is the browser websocket path) and is a secret: it is redacted from errors and absent from `Debug`.
- Profile directory: fresh `noj-test-profile-*` temp dir, removed with retries after the kill. A persistent `userDataDir` is allowed only when empty or carrying the `.noj-test-profile` marker, and never a browser's own default user data directory.
- `Profile` is typed (`device`, `geolocation`, `proxy`, `userDataDir`); `validate_profile` rejects debug-port flags and profile/proxy flags owned by noj-test and warns on risky flags. Emulation (viewport or device, locale, timezone, geolocation, permissions) is applied per page session via CDP.
- `NOJ_TEST_CDP_ENDPOINT` is removed. Retry still reuses the browser of the run.

## Consequences

- Measured on the release build: installer 2.58 MiB (E03: 2.51 MiB, budget 15 MiB); host idle working set 28.8 MB (budget 150 MB); keystroke p95 17.1 ms; `test_list` 506 tests p95 419 ms; engine overhead test passes.
- Proven on the real app: Job Object kills the browser tree 1.7 s after `taskkill /F` of the host without `/T`. A hard host death leaves the temp profile directory behind (no process remains to delete it); a startup sweep of `noj-test-profile-*` is the upgrade path.
- CDP quirks: `Browser.setPermission` accepts the `camera` and `notifications` descriptor names on Chrome and Edge; Edge reports `navigator.language` as the bare subtag (`id`) for `--lang=id-ID`; mobile emulation needs a viewport meta tag to lay out at the device width; Windows resets `ProgramFiles` from `ProgramW6432` for child processes, so hiding browsers needs both.
- No restricted mode for flags, proxy and `userDataDir` of an untrusted workspace (SEC-58); the unix branches compile-checked only.

## Alternatives considered

- Keeping the env var next to launching: two paths to test, rejected (clean cutover).
- Per-attempt browsers for Retry: needs a driver factory port, deferred.
