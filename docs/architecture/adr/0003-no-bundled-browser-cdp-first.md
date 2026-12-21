# 0003. No bundled browser, CDP first

## Status

Accepted (D1, D2).

## Context

Selenium needs a driver binary that matches the browser version; Katalon and Playwright ship or download their own browsers and drivers. noj-test must install under 15 MB (R12.1) and start a first test within 5 minutes of install, with no setup beyond having Chrome or Edge ([project overview](../../product/project-overview.md)). Chrome and Edge are Chromium browsers and expose the Chrome DevTools Protocol (CDP) on a debugging port, with no separate driver.

## Decision

- noj-test uses the Chrome or Edge already installed. It never ships or downloads a browser or a driver binary for Chromium browsers (D1, R6.6).
- Chrome and Edge are driven directly over CDP (Fase 1A), by an own client in `noj-driver` ([TS-§5](../tech-stack.md)).
- Browser detection covers Windows, macOS, and Linux; the user picks one per profile (R6.1).
- Launch uses a dedicated temporary user data directory by default so tests never touch the user's real profile; a persistent profile is opt-in (R6.2).
- Every browser process noj-test launched is closed at run end, on cancel, and on app exit (R6.4); on Windows a Job Object ties children to the engine process.
- If no supported browser is found, the first screen says so and links the install page; nothing is downloaded (R6.6).
- Browser version is not pinned. Only stable CDP domains are used, and the browser version is stored in every report (R9.6).

## Consequences

- Positive: zero driver matching, small installer, tests run on the browser the team actually uses.
- Browser auto-updates can change behavior under tests; reports carry the browser version so a change is traceable.
- A CDP method removed or changed by a browser release breaks us without notice; mitigated by a small method set and a prototype check against current Chrome and Edge (R12.8).
- Firefox and Safari have no CDP path of the same quality; they go through the second adapter ([ADR-0004](0004-driver-port-cdp-and-webdriver.md)).
- Orphan browser processes are a reliability risk (NFR-4); cleanup is a tested requirement, not best effort.

## Alternatives considered

- **Bundle Chromium or Playwright browser builds**: forbidden by D1 and D12; adds hundreds of MB and a version matrix.
- **Download a browser on first run**: violates D1, offline operation (NFR-3), and corporate download policies.
- **chromedriver for Chromium browsers**: the version-matching pain D1 removes; adds an extra process per session.
- **Browser extension as the control channel**: cannot start or close browsers, and needs per-store install ([ADR-0006](0006-recorder-by-injection.md)).
