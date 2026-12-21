# 0002. Tauri 2, Svelte 5, Rust, SQLite stack

## Status

Accepted (stack locked by the product owner, 2026-12-15). The size and memory numbers it must meet are proposals until the Fase 0 prototype measures them (D11, R12.8); a miss is recorded in the sign-off and decided by the owner, not absorbed silently.

## Context

noj-test targets QA engineers on ordinary laptops (reference machine: 4 cores, 8 GB, R12). The budgets are installer <= 15 MB, idle memory <= 150 MB excluding the browser, cold start < 2 s (R12.1-R12.3, D9). The tool drives the user's own browser (D1), so it does not need to carry a rendering engine of its own. The GUI and CLI must share one engine (D7). Installs are per user, without admin rights (R17.1).

## Decision

- **Shell:** Tauri 2, using the OS WebView (WebView2, WKWebView, WebKitGTK). `src-tauri` is a thin host: IPC commands in, engine events out.
- **UI:** Svelte 5 with runes and TypeScript, built with Vite as a plain SPA, in `/ui`.
- **Core:** Rust in one Cargo workspace: `noj-core` (domain, no IO), `noj-engine`, `noj-driver`, `noj-store`, `noj-cli`, `src-tauri`.
- **Async:** tokio, owned by the engine.
- **Storage:** SQLite through `rusqlite` plus text workspace files ([ADR-0005](0005-text-workspace-and-sqlite-split.md)).
- Detail per choice, versions policy, and rejected alternatives: [tech-stack](../tech-stack.md) (TS-§2 to TS-§13).

## Consequences

- Positive: small installer and low idle memory because no Chromium or Node ships; one native language for engine, CLI, and host; Svelte compiles away most framework runtime, which helps R12.2 and R12.5.
- The UI renders in three different WebViews. CSS and API differences are managed by using only features available in all three and smoke testing macOS and Linux before they ship (NFR-9).
- Windows 10 22H2 may lack WebView2; how the installer delivers it trades offline install against installer size and is settled by the prototype (TS-§2).
- Team needs Rust skill; mitigated by keeping `noj-core` plain synchronous Rust and the UI in TypeScript.
- Tauri 2 and Svelte 5 APIs are recent; code is written against the pinned versions' official docs, not memory (TS-§13).

## Alternatives considered

- **Electron + Node**: bundles Chromium and Node; its footprint conflicts with R12.1 and R12.3, and a second browser engine on a machine that already has Chrome contradicts the premise (D1).
- **Java / Eclipse RCP (Katalon-style)**: the heavy install, JVM memory, and slow start noj-test replaces.
- **.NET (WPF or MAUI)**: Windows first but weak macOS and Linux story (NFR-9); runtime or self-contained size is larger than Tauri.
- **Qt**: native and light at runtime, but licensing questions (OP-3) and a UI toolchain unrelated to the web skills of the team.
- **Svelte alternatives (React, Vue, Solid)**: workable; Svelte 5 chosen for smaller runtime and fine-grained updates in a large table. UI is isolated behind IPC, so a swap does not touch the engine.
