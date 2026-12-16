# E00-S02 Budget results (R12.1-R12.5)

Date: 2026-12-16. Raw data: `prototype/results/*.json` (deleted from the tree at cleanup; values copied here are the record). Missed numbers are recorded, never relaxed ([testing strategy §10](../engineering/testing-strategy.md)).

## Machine

| Item | Value |
|---|---|
| CPU | Intel Core i7-13620H, 16 logical CPUs |
| RAM | 15.7 GB |
| Disk | WD PC SN5000S 512 GB (SSD) |
| OS | Windows 11, build 10.0.26300 |
| WebView2 runtime | 159.0.4402.55 |
| rustc | 1.100.1 (20ddd0171 2026-11-25) |
| tauri | 2.13.1, tauri-cli 2.13.1 |
| svelte | 5.61.1 |
| Chrome / Edge | 158.0.8127.109 / 159.0.4402.55 |

The owner accepted this machine as the reference machine on 2026-12-16. R12 text says 4 cores and 8 GB as a *(proposal)*; this machine is stronger, so a pass here is weaker evidence than a pass on the proposal spec. Timing runs happened with no other build running.

## Results

| Req | Budget | Measured | Result | Method | Runs |
|---|---|---|---|---|---|
| R12.1 installer size | <= 15 MB | `downloadBootstrapper` 1,122,706 B; `embedBootstrapper` 3,012,138 B; `offlineInstaller` 300,421,916 B; `fixedRuntime` not measured (about 180 MB runtime, exceeds budget by construction); portable exe 3,119,104 B | Pass for download and embed bootstrapper; fail for offline installer and fixed runtime | `cargo tauri build --bundles nsis`, `nsis.installMode currentUser`, `webviewInstallMode.type` set per mode | 1 build per mode (deterministic) |
| R12.2 cold start | < 2 s | median 578 ms, max 3,900 ms | Pass on median; 4 of 18 kept runs over 1 s (1,077, 1,295, 1,901, 3,900 ms), 1 of 18 over 2 s (3,900 ms outlier, cause not investigated); harness median is the upper middle value of 18 sorted runs (true median 568 ms) | 20 launches of the release exe, first 2 dropped, `READY` ms since process start to first interactive frame; disk cache warm | 20 (18 kept) |
| R12.3 idle memory | <= 150 MB with 500-test workspace | working-set sum median 502.5 MB, max 632.5 MB; private-bytes sum median 293 MB (runs 292.8, 437.6, 296.9, 294.3, 295.8) | Fail on the tree metric (decided: host process only, ADR-0009); host process 26.6 MB working set, pass | app process plus all `msedgewebview2.exe` descendants, 10 s idle after `READY`, 500-test workspace open | 5 |
| R12.4 engine overhead | <= 20 ms p95 per step | fake driver p95 0.0002 ms (10,000 steps); CDP/Chrome p95 0.0172 ms (1,000 steps, 0 failed; mean browser round trip 10.36 ms) | Pass | `Instant` around engine-side work; CDP variant subtracts time waiting for CDP responses | 10,000 and 1,000 |
| R12.5a open 500 tests | < 1 s | median 42.6 ms, p95 46.0 ms | Pass | `invoke('load_workspace')` round trip, 500 tests x 10 steps | 20 |
| R12.5b keystroke, 1,000 steps | p95 < 100 ms | p95 16.9 ms | Pass | in-page: `performance.now()` from synthetic `keydown`/`input` dispatch to next `requestAnimationFrame` | 200 |

## Caveats

- R12.3 breakdown (one extra run, 500-test workspace, 10 s idle): `proto-shell` 26.6 MB working set / 5.6 MB private; six `msedgewebview2.exe` processes 10 to 207 MB working set each (largest renderer 207.0 MB / 168.6 MB private). With no workspace open the same tree is 344 to 348 MB working set / 141 MB private (3 runs). R12.3 says "excluding any browser"; whether WebView2 counts as the browser is an owner decision (ADR 0009). The plan metric (tree sum) fails; the Rust process alone would pass.
- R12.3 working set double-counts shared pages across WebView2 processes; private bytes is the lower bound. Both fail 150 MB on the tree metric. Owner decision 2026-12-16 (ADR-0009, option 1): the gate is the Rust host process only. Host process, skeleton shell without workspace, 5 runs after 10 s idle: working set 25.7, 23.7, 23.8, 23.7, 23.7 MB; private 5.0, 5.0, 4.9, 4.9, 4.9 MB.
- R12.2 is cold process, warm disk cache. A cold-disk first launch after boot is not measured.
- R12.5b is measured in-page. It ends at the next animation frame, so values near 16.6 ms are the display frame time (display refresh rate not recorded), not input cost. It does not include OS input delivery.
- R12.5a includes JSON serialization and IPC but the prototype parses with a line-based reader, not a YAML crate. The YAML crate choice (TS-§7) is owned by E01 and not measured here.
- R12.4 fake-driver result measures the enum dispatch and result building only; the 10 ms-scale numbers belong to the browser.
- The prototype UI renders a virtualized table (fixed 28 px rows); results hold only for that design.
- Installer `offlineInstaller` measured 300 MB; Tauri docs state about 127 MB extra. Observed value is the one recorded.
