//! L3 support: real headless Chrome/Edge, two-origin fixture server, process-tree guard.
//! Independent launcher on purpose: the attach-mode conformance tests must not depend on the launcher under test.
#![allow(dead_code)]

use std::collections::HashMap;
use std::future::Future;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

/// Headless browsers starved by parallel siblings made kill/timeout assertions flaky: one browser at a time.
static SERIAL: Mutex<()> = Mutex::new(());
use std::time::{Duration, Instant};

use noj_driver::cdp::{CdpConfig, CdpDriver};
use noj_driver::port::{CallCtx, ElementRef};
use tokio_util::sync::CancellationToken;

// ---------- browsers ----------

#[derive(Debug, Clone)]
pub struct BrowserExe {
    pub name: String,
    pub path: PathBuf,
}

pub fn browsers() -> Vec<BrowserExe> {
    if let Ok(p) = std::env::var("NOJ_TEST_TEST_BROWSER") {
        let path = PathBuf::from(p);
        let name = path
            .file_stem()
            .map_or_else(|| "custom".into(), |s| s.to_string_lossy().into_owned());
        return vec![BrowserExe { name, path }];
    }
    let candidates = [
        (
            "chrome",
            "C:/Program Files/Google/Chrome/Application/chrome.exe",
        ),
        (
            "chrome",
            "C:/Program Files (x86)/Google/Chrome/Application/chrome.exe",
        ),
        (
            "edge",
            "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
        ),
        (
            "edge",
            "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
        ),
        ("chrome", "/usr/bin/google-chrome"),
        ("chrome", "/usr/bin/chromium"),
        ("edge", "/usr/bin/microsoft-edge"),
    ];
    let mut out: Vec<BrowserExe> = Vec::new();
    for (name, p) in candidates {
        if Path::new(p).is_file() && !out.iter().any(|b| b.name == name) {
            out.push(BrowserExe {
                name: name.into(),
                path: p.into(),
            });
        }
    }
    out
}

/// A launched headless browser; dropping it kills the whole process tree.
pub struct Launched {
    pub name: String,
    pub endpoint: String,
    pub http_endpoint: String,
    pub port: u16,
    child: Mutex<Option<Child>>,
    pid: u32,
    dir: tempfile::TempDir,
}

// Serialize browser cold-start so parallel tests do not stampede Chrome startup on CI.
static LAUNCH_GATE: Mutex<()> = Mutex::new(());
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(60);

impl Launched {
    pub fn launch(exe: &BrowserExe) -> Self {
        let _gate = LAUNCH_GATE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().expect("temp profile dir");
        let child = Command::new(&exe.path)
            .args([
                "--remote-debugging-port=0",
                "--headless=new",
                "--no-first-run",
                "--no-default-browser-check",
            ])
            .arg(format!("--user-data-dir={}", dir.path().display()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|e| panic!("cannot start {}: {e}", exe.path.display()));
        let pid = child.id();
        let mut this = Self {
            name: exe.name.clone(),
            endpoint: String::new(),
            http_endpoint: String::new(),
            port: 0,
            child: Mutex::new(Some(child)),
            pid,
            dir,
        };
        let file = this.dir.path().join("DevToolsActivePort");
        let start = Instant::now();
        let port = loop {
            if let Ok(s) = std::fs::read_to_string(&file) {
                if let Some(p) = s.lines().next().and_then(|l| l.trim().parse::<u16>().ok()) {
                    break p;
                }
            }
            assert!(
                start.elapsed() < LAUNCH_TIMEOUT,
                "{}: DevToolsActivePort did not appear within {} s",
                exe.name,
                LAUNCH_TIMEOUT.as_secs()
            );
            // Polling the file the browser writes once it listens; no event to wait on.
            std::thread::sleep(Duration::from_millis(5));
        };
        this.port = port;
        this.http_endpoint = format!("http://127.0.0.1:{port}");
        // DEFECT WORKAROUND: CdpDriver::connect("http://..") fails against real Chrome (see report on
        // cdp/endpoint.rs HTTP/1.0); the tests attach through the ws URL instead.
        // The port file can appear before the HTTP server answers: retry until the body parses.
        let v: serde_json::Value = loop {
            let body = http_request("GET", &format!("127.0.0.1:{port}"), "/json/version").1;
            if let Ok(v) = serde_json::from_str(&body) {
                break v;
            }
            assert!(
                start.elapsed() < LAUNCH_TIMEOUT,
                "{}: /json/version did not answer within {} s (last body: {body:?})",
                exe.name,
                LAUNCH_TIMEOUT.as_secs()
            );
            // Polling the HTTP endpoint the browser opens right after writing the port file.
            std::thread::sleep(Duration::from_millis(20));
        };
        this.endpoint = v["webSocketDebuggerUrl"]
            .as_str()
            .expect("ws url")
            .to_owned();
        this
    }

    pub fn profile_dir(&self) -> &Path {
        self.dir.path()
    }

    /// Kills the whole tree now (idempotent).
    pub fn kill(&self) {
        let taken = self.child.lock().unwrap().take();
        if let Some(mut child) = taken {
            kill_tree(self.pid, &mut child);
            let _ = child.wait();
        }
    }

    /// `/json/list` page targets as `(id, url)`.
    pub fn page_targets(&self) -> Vec<(String, String)> {
        let body = http_request("PUT", &format!("127.0.0.1:{}", self.port), "/json/list").1;
        let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter(|t| t["type"] == "page")
                    .map(|t| {
                        (
                            t["id"].as_str().unwrap_or_default().to_owned(),
                            t["url"].as_str().unwrap_or_default().to_owned(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Opens a tab the driver does not own.
    pub fn open_foreign_tab(&self) {
        let (status, body) = http_request(
            "PUT",
            &format!("127.0.0.1:{}", self.port),
            "/json/new?about:blank",
        );
        assert!(status == 200, "json/new failed: {status} {body}");
    }

    pub fn alive(&self) -> bool {
        http_request("GET", &format!("127.0.0.1:{}", self.port), "/json/version").0 == 200
    }
}

fn kill_tree(pid: u32, child: &mut Child) {
    if cfg!(windows) {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

/// Force-kills every process whose command line mentions `dir`: `taskkill /T` misses children that
/// Chrome spawns while the tree is being killed.
fn kill_matching(dir: &Path) {
    let needle = dir.display().to_string();
    if cfg!(windows) {
        let script = format!(
            "Get-CimInstance Win32_Process | Where-Object {{ $_.ProcessId -ne $PID -and $_.Name -match '^(chrome|msedge)' -and $_.CommandLine -like '*{}*' }} | ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }}",
            needle.replace('\'', "''")
        );
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output();
    } else {
        let _ = Command::new("pkill").args(["-9", "-f", &needle]).output();
    }
}

/// Chrome or Edge processes (name and pid) whose command line mentions `dir`. Other processes that merely carry the path in their own command line (the checking shell, CI tooling) are not browsers and are ignored.
pub fn processes_with(dir: &Path) -> Vec<String> {
    let needle = dir.display().to_string();
    if cfg!(windows) {
        let script = format!(
            "Get-CimInstance Win32_Process | Where-Object {{ $_.ProcessId -ne $PID -and $_.Name -match '^(chrome|msedge)' -and $_.CommandLine -like '*{}*' }} | ForEach-Object {{ \"$($_.Name) $($_.ProcessId)\" }}",
            needle.replace('\'', "''")
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output()
            .expect("powershell");
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| l.trim().to_owned())
            .filter(|l| !l.is_empty())
            .collect()
    } else {
        let out = Command::new("pgrep")
            .args(["-f", &needle])
            .output()
            .expect("pgrep");
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

/// Full command line of `pid`; empty when the process is gone.
pub fn command_line(pid: u32) -> String {
    let out = if cfg!(windows) {
        let script =
            format!("(Get-CimInstance Win32_Process -Filter \"ProcessId={pid}\").CommandLine");
        Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output()
            .expect("powershell")
    } else {
        Command::new("ps")
            .args(["-o", "args=", "-p", &pid.to_string()])
            .output()
            .expect("ps")
    };
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// `noj_core::FileSystem` over `std::fs`.
pub struct RealFs;

impl noj_core::FileSystem for RealFs {
    fn read(&self, p: &Path) -> std::io::Result<Vec<u8>> {
        std::fs::read(p)
    }
    fn create_new_synced(&self, p: &Path, b: &[u8]) -> std::io::Result<()> {
        std::fs::write(p, b)
    }
    fn rename(&self, a: &Path, b: &Path) -> std::io::Result<()> {
        std::fs::rename(a, b)
    }
    fn remove_file(&self, p: &Path) -> std::io::Result<()> {
        std::fs::remove_file(p)
    }
    fn create_dir_all(&self, p: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(p)
    }
    fn read_dir(&self, p: &Path) -> std::io::Result<Vec<noj_core::DirEntryInfo>> {
        std::fs::read_dir(p)?
            .map(|e| {
                let e = e?;
                Ok(noj_core::DirEntryInfo {
                    name: e.file_name().to_string_lossy().into_owned(),
                    is_dir: e.path().is_dir(),
                })
            })
            .collect()
    }
    fn is_file(&self, p: &Path) -> bool {
        p.is_file()
    }
    fn is_dir(&self, p: &Path) -> bool {
        p.is_dir()
    }
}

/// Held for a whole test: one browser-launching test at a time per binary.
pub fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Drop for Launched {
    fn drop(&mut self) {
        self.kill();
        if std::thread::panicking() {
            return;
        }
        let start = Instant::now();
        loop {
            let left = processes_with(self.dir.path());
            if left.is_empty() {
                return;
            }
            kill_matching(self.dir.path());
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "{:?} still reference {} after kill",
                left,
                self.dir.path().display()
            );
        }
    }
}

// ---------- tiny HTTP client ----------

/// Blocking raw HTTP/1.1 request; returns `(status, body)` (`(0, "")` on failure).
pub fn http_request(method: &str, host: &str, path: &str) -> (u16, String) {
    let Ok(mut s) = TcpStream::connect(host) else {
        return (0, String::new());
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let req = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    if s.write_all(req.as_bytes()).is_err() {
        return (0, String::new());
    }
    // Chrome keeps the socket open after answering: read headers, then exactly Content-Length bytes.
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let text = String::from_utf8_lossy(&raw).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let want = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            if body.len() >= want {
                break;
            }
        }
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
        }
    }
    let text = String::from_utf8_lossy(&raw).into_owned();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body = text
        .split_once("\r\n\r\n")
        .map(|x| x.1.to_owned())
        .unwrap_or_default();
    (status, body)
}

// ---------- two-origin fixture site ----------

/// Serves `pages` (path -> html) on `127.0.0.1:<a>` and `localhost:<b>` (two origins).
/// `{A}` and `{B}` in a page are replaced by the origin base URLs. `/slow` answers after 600 ms
/// with `ok`; any other unknown path is a 404. Every request is logged as `"<a|b> <path>"`.
pub struct Site {
    pub a: String,
    pub b: String,
    pub log: Arc<Mutex<Vec<String>>>,
}

impl Site {
    pub fn start(pages: &[(&str, &str)]) -> Self {
        let la = TcpListener::bind("127.0.0.1:0").expect("bind a");
        let lb = TcpListener::bind("127.0.0.1:0").expect("bind b");
        let a = format!("http://127.0.0.1:{}", la.local_addr().unwrap().port());
        let b = format!("http://localhost:{}", lb.local_addr().unwrap().port());
        let map: HashMap<String, String> = pages
            .iter()
            .map(|(p, body)| ((*p).to_owned(), body.replace("{A}", &a).replace("{B}", &b)))
            .collect();
        let map = Arc::new(map);
        let log = Arc::new(Mutex::new(Vec::new()));
        for (tag, l) in [("a", la), ("b", lb)] {
            let (map, log) = (map.clone(), log.clone());
            std::thread::spawn(move || {
                for conn in l.incoming().flatten() {
                    let (map, log) = (map.clone(), log.clone());
                    std::thread::spawn(move || serve(conn, tag, &map, &log));
                }
            });
        }
        Self { a, b, log }
    }

    pub fn requests(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

fn serve(mut conn: TcpStream, tag: &str, map: &HashMap<String, String>, log: &Mutex<Vec<String>>) {
    let mut buf = [0u8; 8192];
    let mut head = Vec::new();
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        match conn.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => head.extend_from_slice(&buf[..n]),
        }
    }
    let head = String::from_utf8_lossy(&head);
    let path = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("/")
        .split('?')
        .next()
        .unwrap_or("/")
        .to_owned();
    log.lock().unwrap().push(format!("{tag} {path}"));
    let (status, ctype, body) = if path == "/slow" {
        // Deliberately slow endpoint: the network-idle test needs a request in flight for a while.
        std::thread::sleep(Duration::from_millis(600));
        ("200 OK", "text/plain", "ok".to_owned())
    } else if let Some(b) = map.get(&path) {
        let ct = if path.ends_with(".js") {
            "text/javascript"
        } else {
            "text/html; charset=utf-8"
        };
        ("200 OK", ct, b.clone())
    } else {
        ("404 Not Found", "text/plain", "missing".to_owned())
    };
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = conn.write_all(resp.as_bytes());
}

// ---------- harness ----------

#[derive(Clone)]
pub struct Env {
    pub browser: Arc<Launched>,
    pub site: Arc<Site>,
}

impl Env {
    pub fn a(&self, path: &str) -> String {
        format!("{}{path}", self.site.a)
    }
    pub fn b(&self, path: &str) -> String {
        format!("{}{path}", self.site.b)
    }
    pub async fn driver(&self) -> CdpDriver {
        CdpDriver::connect(CdpConfig {
            endpoint: self.browser.endpoint.clone(),
            test_id_attribute: "data-testid".into(),
        })
        .await
        .unwrap_or_else(|e| panic!("{}: connect failed: {e}", self.browser.name))
    }
}

/// Runs `f` once per browser found. No browser: fails, unless `NOJ_TEST_SKIP_L3=1`.
pub fn each_browser<F, Fut>(pages: &[(&str, &str)], f: F)
where
    F: Fn(Env) -> Fut,
    Fut: Future<Output = ()>,
{
    each_browser_within(Duration::from_secs(120), pages, f);
}

/// [`each_browser`] with a per-browser time limit, for long soak tests.
pub fn each_browser_within<F, Fut>(limit: Duration, pages: &[(&str, &str)], f: F)
where
    F: Fn(Env) -> Fut,
    Fut: Future<Output = ()>,
{
    let found = browsers();
    if found.is_empty() {
        if std::env::var("NOJ_TEST_SKIP_L3").as_deref() == Ok("1") {
            return;
        }
        panic!("no Chrome or Edge found (set NOJ_TEST_TEST_BROWSER or NOJ_TEST_SKIP_L3=1)");
    }
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    for exe in found {
        #[allow(clippy::print_stderr)] // test progress, visible with --nocapture
        {
            eprintln!("[L3] browser: {}", exe.name);
        }
        let browser = Arc::new(Launched::launch(&exe));
        let env = Env {
            browser: browser.clone(),
            site: Arc::new(Site::start(pages)),
        };
        let res = rt.block_on(async { tokio::time::timeout(limit, f(env)).await });
        drop(browser);
        assert!(res.is_ok(), "{}: test timed out after {limit:?}", exe.name);
    }
}

// ---------- helpers ----------

pub fn cx(ms: u64) -> CallCtx {
    CallCtx {
        deadline: Duration::from_millis(ms),
        cancel: CancellationToken::new(),
    }
}

pub fn loc(v: serde_json::Value) -> noj_core::testcase::Locator {
    serde_json::from_value(v).expect("locator json")
}

pub fn css(sel: &str) -> noj_core::testcase::Locator {
    loc(serde_json::json!({"kind": "css", "value": sel}))
}

/// Polls `f` every 25 ms until it returns `Some` or 15 s pass.
pub async fn eventually<T, F, Fut>(what: &str, mut f: F) -> T
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Option<T>>,
{
    let start = Instant::now();
    loop {
        if let Some(v) = f().await {
            return v;
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await; // poll interval of the condition wait
    }
}

pub async fn one(d: &CdpDriver, l: &noj_core::testcase::Locator) -> ElementRef {
    use noj_driver::port::BrowserDriver;
    let m = d.query(&cx(5000), l).await.expect("query");
    assert_eq!(m.count, 1, "locator {l:?} matched {} elements", m.count);
    m.element.expect("element ref")
}
