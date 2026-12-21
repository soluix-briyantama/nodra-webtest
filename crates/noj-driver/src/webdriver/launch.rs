//! Process management and binary detection for `geckodriver` (Firefox) and `safaridriver` (Safari).
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::json;
use noj_core::profile::BrowserKind;
use noj_core::run::DriverError;
use noj_core::workspace::Profile;

use super::http::{map_wd_error, WebDriverHttp};

const READY_TIMEOUT: Duration = Duration::from_secs(10);

/// Locates the WebDriver binary for `Firefox` or `Safari`, returning actionable install/setup guidance.
pub fn detect_webdriver_binary(kind: BrowserKind) -> Result<PathBuf, DriverError> {
    match kind {
        BrowserKind::Firefox => {
            if let Some(p) = std::env::var_os("NOJ_TEST_GECKODRIVER") {
                let pb = PathBuf::from(p);
                if pb.is_file() {
                    return Ok(pb);
                }
            }
            if let Some(found) = find_on_path(if cfg!(windows) {
                "geckodriver.exe"
            } else {
                "geckodriver"
            }) {
                return Ok(found);
            }
            Err(DriverError::Protocol(
                "geckodriver not found on PATH. Download from https://github.com/mozilla/geckodriver/releases and add to PATH (or set NOJ_TEST_GECKODRIVER).".into(),
            ))
        }
        BrowserKind::Safari => {
            if !cfg!(target_os = "macos") {
                return Err(DriverError::Protocol(
                    "Safari WebDriver is only available on macOS.".into(),
                ));
            }
            let safari = PathBuf::from("/usr/bin/safaridriver");
            if safari.is_file() {
                Ok(safari)
            } else {
                Err(DriverError::Protocol(
                    "Run 'safaridriver --enable' once in Terminal to allow Safari WebDriver."
                        .into(),
                ))
            }
        }
        BrowserKind::Chrome | BrowserKind::Edge => Err(DriverError::Unsupported(
            "Chrome and Edge use the CDP adapter, not WebDriver".into(),
        )),
    }
}

fn find_on_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn free_loopback_port() -> Result<u16, DriverError> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| DriverError::Protocol(format!("failed to reserve loopback port: {e}")))?;
    listener
        .local_addr()
        .map(|a| a.port())
        .map_err(|e| DriverError::Protocol(format!("failed to read loopback port: {e}")))
}

/// Supervised WebDriver child process (`geckodriver` or `safaridriver`). Killed on `Drop`.
pub struct WebDriverProcess {
    child: Child,
    port: u16,
    kind: BrowserKind,
}

impl WebDriverProcess {
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn kind(&self) -> BrowserKind {
        self.kind
    }

    /// Spawns `geckodriver` or `safaridriver` on a free loopback port, waits for `/status` ready,
    /// and creates a W3C WebDriver session.
    pub async fn spawn_and_create_session(
        kind: BrowserKind,
        profile: &Profile,
    ) -> Result<(Self, String), DriverError> {
        let bin = detect_webdriver_binary(kind)?;
        let port = free_loopback_port()?;
        let mut cmd = Command::new(&bin);
        match kind {
            BrowserKind::Firefox => {
                cmd.arg("--host")
                    .arg("127.0.0.1")
                    .arg("--port")
                    .arg(port.to_string());
            }
            BrowserKind::Safari => {
                cmd.arg("-p").arg(port.to_string());
            }
            _ => {
                return Err(DriverError::Unsupported(
                    "WebDriver only supports Firefox and Safari".into(),
                ));
            }
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let child = cmd.spawn().map_err(|e| {
            DriverError::Protocol(format!("failed to spawn {}: {e}", bin.display()))
        })?;
        let proc = Self { child, port, kind };
        let http = WebDriverHttp::new(port);

        let deadline = Instant::now() + READY_TIMEOUT;
        loop {
            if let Ok(resp) = http
                .request_with_timeout(Duration::from_millis(400), "GET", "/status", None)
                .await
            {
                if resp.status == 200
                    && resp
                        .body
                        .pointer("/value/ready")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                {
                    break;
                }
            }
            if Instant::now() >= deadline {
                return Err(DriverError::Protocol(format!(
                    "{} did not become ready on 127.0.0.1:{port} within {}s",
                    bin.display(),
                    READY_TIMEOUT.as_secs()
                )));
            }
            tokio::time::sleep(Duration::from_millis(80)).await;
        }

        let session_id = create_session(&http, kind, profile).await?;
        Ok((proc, session_id))
    }
}

pub async fn create_session(
    http: &WebDriverHttp,
    kind: BrowserKind,
    profile: &Profile,
) -> Result<String, DriverError> {
    let caps = match kind {
        BrowserKind::Firefox => {
            let mut args: Vec<String> = Vec::new();
            if profile.headless == Some(true) {
                args.push("-headless".into());
            }
            args.extend(profile.flags.iter().cloned());
            json!({
                "capabilities": {
                    "alwaysMatch": {
                        "browserName": "firefox",
                        "moz:firefoxOptions": {
                            "args": args
                        }
                    }
                }
            })
        }
        BrowserKind::Safari => json!({
            "capabilities": {
                "alwaysMatch": {
                    "browserName": "safari"
                }
            }
        }),
        _ => {
            return Err(DriverError::Unsupported(
                "WebDriver only supports Firefox and Safari".into(),
            ));
        }
    };

    let resp = http
        .request_with_timeout(Duration::from_secs(20), "POST", "/session", Some(&caps))
        .await?;
    if resp.status >= 400 {
        return Err(map_wd_error(&resp));
    }
    resp.body
        .pointer("/value/sessionId")
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .ok_or_else(|| {
            DriverError::Protocol("WebDriver /session response missing sessionId".into())
        })
}

impl Drop for WebDriverProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
