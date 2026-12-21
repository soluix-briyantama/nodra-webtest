# 0017. Mobile testing via ADB-forwarded CDP (web) and loopback Appium WebDriver (native)

## Status

Proposed (2026-12-21). Direction chosen; implementation gated on a future mobile phase after desktop Fase 4.

## Context

`noj-test` already supports desktop mobile-web emulation through CDP device presets (`crates/noj-driver/src/cdp/emulation.rs`), and has two driver adapters behind `BrowserDriver` ([ADR-0004](0004-driver-port-cdp-and-webdriver.md)): a direct CDP client (`cdp/`) and a loopback-only HTTP/1.1 W3C WebDriver client (`webdriver/http.rs`).

Teams migrating from Katalon Studio and Selenium also test on real phones over USB and on emulators/simulators. Bundling Appium, Node.js, or Android/iOS SDKs would violate D1 (no bundled browser/runtime) and R12.1 (installer <= 15 MB). At the same time, real-device mobile web and native mobile apps (APK/IPA) have very different protocol, locator, and recording models.

## Decision

Split mobile support into two incremental tiers that reuse existing `noj-driver` protocols without bundling external runtimes:

1. **Tier 1 — Real-device Mobile Web (Android Chrome over USB & Android Emulator):**
   - Detect connected physical devices and emulators uniformly via the user's installed `adb` (`adb devices`).
   - Forward Chrome's DevTools Unix socket (`adb -s <serial> forward tcp:0 localabstract:chrome_devtools_remote`) to loopback (`127.0.0.1`) and attach the existing `CdpDriver`.
   - Reuse the full existing YAML step model, auto-wait, self-healing, evidence capture, and CDP injection recorder ([ADR-0006](0006-recorder-by-injection.md)) with no new protocol or runtime.
2. **Tier 2 — Native & Hybrid Mobile Apps (Android APK / iOS IPA):**
   - Introduce a dedicated mobile driver port (`MobileDriver`, separate from DOM-oriented `BrowserDriver`) backed by an adapter talking to a user-installed local **Appium** server over loopback W3C WebDriver (`127.0.0.1:4723`), reusing `crates/noj-driver/src/webdriver/http.rs` so `scripts/check-network-surface.mjs` (zero HTTP/TLS crates in inner crates) stays green.
   - Follow the external-driver pattern of `geckodriver`/`safaridriver` (R6.5): `noj-test` never bundles Appium, Node.js, Android SDK, or Xcode/WebDriverAgent; missing prerequisites produce an actionable setup message.
   - Extend the YAML schema with mobile-specific locators ranked native-first (`accessibilityId` -> `resourceId` -> iOS `predicate`/`classChain` -> XML `xpath` last, avoiding slow full-tree snapshots on iOS) and gestures (`tap`, `longPress`, `swipe`, `back`, `launchApp`, `switchContext` for WebView <-> Native).
   - **Latency & recording architecture:** decouple live device preview from XML inspection — stream video via `scrcpy` (Android H.264 over `adb forward`, ~35-70 ms) and WDA `mjpegServerPort` (iOS MJPEG over HTTP), fetching XML hierarchy lazily on click/inspect rather than polling PNG screenshots every step. Apply low-latency session defaults (`waitForIdleTimeout: 0`, `disableWindowAnimation: true`, `ignoreUnimportantViews: true`, `shouldUseCompactResponses: true`, `excludeNonModalElements: true`, `pageSourceExcludedAttributes`, and preinstalled/prebuilt WDA on iOS) so `noj-engine` owns retry/auto-wait.

## Consequences

- **Positive:** Tier 1 delivers real Android phone (USB) and emulator web testing (~10-50 ms/step over persistent CDP WebSocket) with minimal code and zero external runtime beyond `adb`, including live recording and full CDP evidence.
- **Positive:** Tier 2 keeps the installer under 15 MB (R12.1), preserves the loopback-only network boundary (D8, SEC-23), and avoids Katalon/Appium's ~1-3 s per-step polling delay via decoupled streaming, lazy XML fetch, and zero idle-wait defaults.
- **Negative:** Tier 2 shifts Appium / Android SDK / Xcode setup onto the user's machine (same trade-off as Katalon Studio and Selenium + Appium).
- **Negative:** Complex native screens still incur an XML hierarchy lookup cost on inspect/fallback XPath; native-first locator ranking mitigates this during playback.

## Alternatives considered

- **Direct `adb` + `uiautomator dump` + `input tap/swipe` without Appium:** zero Node.js dependency, but Android-only, slow (~1-2 s per XML dump), and lacks reliable iOS or WebView context switching; rejected as the primary native strategy.
- **Talk directly from Rust `noj-driver` to WDA / UiAutomator2 HTTP servers (skipping Appium Node.js hop):** eliminates one local HTTP hop and Appium startup, but couples `noj-driver` to upstream driver protocol churn across OS updates; kept as a later optimization only if benchmarks show Appium Node.js itself is the bottleneck.
- **Bundle Appium or a Node.js runtime inside `noj-test`:** breaks R12.1 (15 MB installer budget) and D1; rejected.
- **Direct touch capture on physical devices (`adb shell getevent` mapped to XML hierarchy):** feels natural on-device, but suffers from severe race conditions when UI transitions occur before the XML dump finishes; rejected in favor of inspector-driven recording.
- **Reuse `BrowserDriver` directly for native apps:** leaks DOM assumptions (CSS selectors, frames, JS evaluation, console/network) into native mobile where none exist; rejected in favor of a separate `MobileDriver` port.
