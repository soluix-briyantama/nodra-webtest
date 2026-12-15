# 0006. Recorder by injection over CDP

## Status

Accepted (D6). Feasibility on Chrome and Edge is a Fase 0 spike (R3.1, R12.8).

## Context

Recording needs page events (clicks, typing, selection, uploads, dialogs) and element context (role, accessible name, label, attributes) from inside the page, including iframes, open shadow roots, and new tabs (R3.4). Browser extensions are the common route but need installation per browser, store policies, and extra permissions; they are also invisible to tests running in a clean temporary profile (R6.2). CDP can inject script into every document before page code runs and send events back.

## Decision

- Recording launches the selected profile and injects the recorder script through CDP: `Page.addScriptToEvaluateOnNewDocument` on every attached target, with auto-attach so iframes and new tabs get it too. No extension is installed (D6, R3.1).
- Events return to the app over a CDP binding (`Runtime.addBinding`) as small JSON messages, one per user action.
- The injected script captures all candidate locators for the target element (R4.3, R3.3) and a match count each; the Rust side ranks them and picks the primary ([ADR-0007](0007-multi-locator-and-healing.md)).
- Typing is coalesced into one step per field. Password-field values are never sent; the recorder emits a secret variable placeholder and prompts the user to bind it (R3.6).
- Widget adapters (ag-grid, date pickers, overlays) extend the recorder to emit grid-aware and set-date steps instead of coordinates and calendar clicks (R18.3, R18.4).
- The live step list and pause, resume, undo, and insert-assertion controls are UI over the engine's draft state. A draft is saved to SQLite on stop; a test file is written only after naming and confirmation (R3.7).
- The same injected locator code backs the element picker and the locator tester (R4.5, R15.3), so recording and playback resolve the same way.
- The recorder script is a build-time embedded asset, versioned with the app, with no network access.

## Consequences

- Positive: nothing to install, works in the temporary profile, and the same CDP session serves recording and replay.
- Page code can detect or interfere with injected scripts; the script avoids page globals and runs in an isolated scope. Sites with strict Content Security Policy are not affected by CDP-level injection, but this is confirmed in the prototype.
- Cross-origin iframes and closed shadow roots depend on target auto-attach behavior; closed shadow roots stay out of reach and are documented.
- Recording is CDP-only, hence Chrome and Edge; no recording on WebDriver in Fase 3 unless a later ADR adds it ([ADR-0004](0004-driver-port-cdp-and-webdriver.md)).
- The recorder is tested against fixture pages and the reference apps (R18.1, R18.2).

## Alternatives considered

- **Browser extension**: install friction, per-browser packaging, not present in clean profiles, store review; rejected by D6.
- **Proxy-injected script (MITM)**: needs certificate trust and breaks on pinned or HTTPS-strict sites.
- **Screen or pixel recording**: brittle, no element context.
- **Parse browser DevTools Recorder exports**: a manual step for the user and no widget awareness; usable only as an import later (R13).
