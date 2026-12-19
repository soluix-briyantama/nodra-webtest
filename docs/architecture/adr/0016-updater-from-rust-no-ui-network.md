# 0016. Updater runs in Rust; the UI gets no network permission

## Status

Accepted (2026-01-19).

## Context

R17.3 makes update checks opt-in; SEC-89 requires confirmation, signature verification and HTTPS before an update installs; SEC-23 caps the UI's capability list to named commands. D8 and SEC-90 forbid any background network traffic the user did not trigger. Tauri's updater can be driven from either side: a JS plugin (`@tauri-apps/plugin-updater`) needs `updater:*` plus a CSP `connect-src` for the endpoint, or from Rust via `tauri-plugin-updater` with the UI calling plain commands.

## Decision

- The check runs from Rust (`src-tauri/src/update.rs`) using `tauri-plugin-updater`. The UI talks to four commands only: `app_settings_get`, `app_settings_set_update_check`, `update_check`, `update_install`. No `updater:*` or `process:*` permission is added to `src-tauri/capabilities/default.json`, and the CSP keeps `default-src 'self'` with no `connect-src`.
- The signing public key and the endpoint live in `tauri.conf.json` (`plugins.updater`); artifacts are signed at release time with `createUpdaterArtifacts` passed by the release workflow. `tauri-plugin-updater` verifies the minisign signature before installing (SEC-89).
- The automatic check only fires when `app-settings.json` holds `updateCheck: true` (default false). A manual "Check for updates" click always checks.
- `scripts/check-network-surface.mjs` fails CI if a plugin-prefixed permission appears in the capability file, the CSP gains remote sources, an HTTP/TLS crate enters the inner-crate dependency graph, or `updater`/`download_and_install` is referenced outside `update.rs`/`main.rs`.

## Consequences

- The webview can never reach the network on its own; the whole network surface of the app is one Rust file plus the Tauri runtime.
- The update endpoint is `https://github.com/soluix-briyantama/nodra-webtest/releases/latest/download/latest.json`. The repository is private, so unauthenticated clients get 404 until releases are made public or the `latest.json` is hosted elsewhere. The UI surfaces that as the `UPDATE_FAILED` message; this is accepted for Fase 1A.
- Installing restarts the app (`app.restart()`), so unsaved editor state would be lost; the install only runs behind the explicit confirm dialog.
- `tauri-plugin-updater` pulls TLS/HTTP crates into the shell only; `cargo deny` and the network-surface check cover them.

## Alternatives considered

- JS-side updater plugin: needs `updater:default` + CSP `connect-src https:`, widening the webview's capability beyond any command the user triggers from Rust; rejected under SEC-23's minimal-allowlist reading.
- Separate helper binary checking for updates: extra process, extra attack surface, no benefit over one Rust module.
