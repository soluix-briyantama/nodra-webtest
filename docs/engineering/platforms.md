# Platform support

## Supported / shipped

| Platform | Status | Notes |
|---|---|---|
| Windows 10 22H2, Windows 11 | **Supported (product target)** | NSIS per-user installer + portable zip, built and released by `release.yml`. Requires WebView2 runtime (preinstalled on Win 10 22H2+/Win 11). Tested browser: latest Chrome or Edge (R2.1). |
| macOS | Build-only | `release.yml` `macos` job builds `Nodra-NOJ-Test_<ver>_aarch64.dmg` on `macos-latest` and `attach-unix` attaches it to the draft GitHub release (alongside the workflow artifact); build-only, unsigned, unnotarized (testing-strategy §10). |
| Linux | Build-only | `release.yml` `linux` job installs `libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev patchelf` and builds `Nodra-NOJ-Test_<ver>_amd64.deb` + `Nodra-NOJ-Test_<ver>_amd64.AppImage`, and `attach-unix` attaches them to the draft GitHub release (alongside the workflow artifacts); build-only, unsigned. No crate needed `cfg`-gating: the workspace compiles on all three OSes in CI (the same `cargo build --workspace --release` is already Linux/Windows-proven by `ci.yml` history; the macOS/Linux jobs are new). |

## Scaling pass (R12.4 / E14 S05)

Captured on the production UI build (`npm run build`, served by `vite preview` at `http://localhost:4173/`), headless Edge with `--window-size=960,600 --force-device-scale-factor=<N>`, each PNG inspected individually. The fixed physical window means each step down is a narrower CSS viewport, i.e. the scaling stress case:

| Scale factor | CSS viewport (measured) | Result |
|---|---|---|
| 1.0 | 960x600 | no clipping, no horizontal scroll (title, 2 workspace buttons, updates checkbox + button fit) |
| 1.25 | 768x480 | no clipping, no horizontal scroll |
| 1.5 | 640x400 | no clipping, no horizontal scroll; content taller than viewport → vertical scroll only |
| 2.0 | 480x300 | no clipping, no horizontal scroll; vertical scroll only. Long product title wraps to 2 lines as expected |

No CSS defect found, so no layout change was needed: the home screen already uses rem units and wrapping flex rows instead of fixed-px widths, so text wraps rather than overflowing. The shipped window enforces `minWidth`/`minHeight` 960x600 logical px (`src-tauri/tauri.conf.json`), so the 640x400/480x300 cases above are harder than anything a user sees; vertical scrolling there is acceptable behaviour, not a defect.

## Known limits

- macOS/Linux artifacts have not been QA'd by a human; treat them as compile-and-package proof only until Fase 1B decides to support them.
- Notarization, signing identities and a public channel for macOS are owner decisions (OP-3, see [release guide](release-guide.md)).
