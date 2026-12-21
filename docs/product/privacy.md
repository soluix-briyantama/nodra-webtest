# Privacy

Nodra - NOJ (No Overthinking Just) Test runs tests against browsers. What it sends over the network, and what it never sends.

## No telemetry

- No analytics, no crash reporting upload, no usage metrics, no "ping home" on launch or on install (D8, SEC-90).
- Crash and error information stays in local files and the local history database; failure evidence is written into the workspace folder the user chose.

## The only outbound requests

1. **The application's own traffic:** the test pages the user runs. The tool drives a real browser to whatever URL the test targets; that traffic is the user's test intent, not ours.
2. **Update checks (opt-in or user-triggered)** (SEC-89, [ADR-0016](../architecture/adr/0016-updater-from-rust-no-ui-network.md)):
   - "Check for updates automatically" is **off by default**. Nothing reaches out until the user turns it on or presses "Check for updates".
   - When it runs, the check is one HTTPS GET to `https://github.com/soluix-briyantama/nodra-webtest/releases/latest/download/latest.json`. It carries no user identifiers — GitHub sees an IP address and a User-Agent, like any web request.
   - Downloading an update fetches the signed installer from the release asset URL. The minisign signature is verified before anything is installed, and an update only installs after the user confirms the dialog.
3. **Browser traffic to the site under test**, including anything that page's own scripts do. The tool does not proxy or record request bodies beyond what failure evidence needs.

## Local network use

- The driver talks to the launched browser over the **loopback CDP port only** (127.0.0.1). No other application on the machine is reachable through it, and the port is closed when the run ends.
- The app's own UI ↔ Rust IPC never leaves the process.

## What stays on disk (and where)

- Workspaces: the user's folder (YAML test files, `.noj-test/` artifacts such as screenshots).
- App data folder: recent-workspaces list and app settings (`updateCheck`). No test content, no credentials.
- Secrets entered in a test stay in that test file and in history only in masked form once E08 lands; until then treat test files as sensitive.

## Enforcement in CI

`scripts/check-network-surface.mjs` runs on every commit and fails the build if:

- `src-tauri/capabilities/default.json` gains a plugin-prefixed permission (`http`, `shell`, `fs`, `updater`, `process`, `opener`, `websocket`, `dialog`, `os`);
- the CSP gains `connect-src`, remote schemes or `unsafe-eval`;
- an HTTP/TLS crate (`reqwest`, `hyper`, `ureq`, `rustls`, `native-tls`, `tauri-plugin-updater`) enters the dependency graph of the inner crates (`noj-core`, `noj-store`, `noj-engine`, `noj-driver`, `noj-cli`);
- `updater` or `download_and_install` appears in any Rust source outside `update.rs`/`main.rs`.

Net effect: the webview cannot reach the network at all, the engine crates cannot either, and the whole product's external surface is one reviewed Rust module plus the user's own test traffic.
