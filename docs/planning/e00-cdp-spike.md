# E00-S03 CDP launch and click spike

Date: 2026-12-16. Machine: Windows 11 build 26300, i7-13620H, 16 logical CPUs, 15.7 GB. Raw data: `prototype/results/cdp-launch.json` (throwaway harness, not kept in the tree; values below are the record).

## Results

| | Chrome | Edge |
|---|---|---|
| Version (`Browser.getVersion`) | Chrome/158.0.8127.109 | Edg/159.0.4402.55 |
| launchToPortMs (5 runs) | 242, 205, 196, 191, 245 | 776, 443, 281, 250, 353 |
| launchToPortMs median | 205 | 353 |
| clickOk (5/5 runs) | true | true |
| orphansAfterKill (max over runs, after 5 s retry) | 2 | 0 |

## CDP quirks (observed)

- `--headless=new` accepted by both; `--remote-debugging-port=0` wrote `DevToolsActivePort` (line 1 port, line 2 `/devtools/browser/<id>`) in every run in both browsers.
- Both print `DevTools listening on ws://127.0.0.1:<port>/...` to stderr; the file was used instead.
- Edge first launch was slowest (776 ms) then 250-443 ms; Chrome stayed 191-245 ms.
- Killing only the direct child (`Child::kill`, TerminateProcess) left browser child processes alive carrying the temp dir in their command line (first run: 6 for Chrome). `taskkill /T /F /PID <pid>` reduced it: Chrome still left 1-2 processes after the 5 s retry in the runs; Edge left 0 in the final run.
- A prior aborted run left `msedge.exe` processes alive (tree not killed); they had to be removed manually.
- Chrome and Edge stderr show non-fatal noise: Chrome `external_registry_loader_win.cc` missing extension registry value, Edge `named_mojo_server_endpoint_connector_win.cc` "Failed to claim pipe name plugin_browser_pipe_Default_" and a task-manager fallback provider error. None affected CDP.
- Click via `Input.dispatchMouseEvent` (`mouseMoved`, `mousePressed`, `mouseReleased`, `button:left`) on a flattened session set `document.body.dataset.clicked` to `"1"`.
- `Target.createTarget` with the fixture URL directly was replaced by createTarget `about:blank` + `Page.enable` + `Page.navigate`, so `Page.loadEventFired` is not missed.

## Method

`prototype/cdp-client` launches the browser with `--remote-debugging-port=0 --no-first-run --no-default-browser-check --headless=new --user-data-dir=<fresh temp dir> about:blank`, polls `DevToolsActivePort` every 5 ms (launchToPortMs = spawn to file readable), and connects over `tokio-tungstenite`. `prototype/cdp-spike` serves `prototype/fixtures/click.html` from a std-lib `TcpListener` on 127.0.0.1, then per browser runs 5 times: launch, `Browser.getVersion`, createTarget, `Target.attachToTarget {flatten:true}`, `Page.enable`, `Page.navigate`, wait `Page.loadEventFired`, read `#go` rect, dispatch the three mouse events at its centre, read `dataset.clicked`. Then kill (`taskkill /T /F`), and count processes (PowerShell `Get-CimInstance Win32_Process`, excluding powershell) whose command line contains the temp dir name, retrying for up to 5 s. Other work (builds) may have overlapped; launch times are indicative only.
