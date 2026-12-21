//! Browser launch: fresh or persistent profile directory, debugging port from
//! `DevToolsActivePort`, and process-tree lifetime (R6.4, SEC-7..13).

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use noj_core::{has_errors, validate_profile, IssueSeverity, Profile};
use tempfile::TempDir;

use crate::detect::{default_user_data_dirs, DetectEnv, DetectedBrowser};

/// How long `launch` waits for `DevToolsActivePort`.
pub const LAUNCH_TIMEOUT: Duration = Duration::from_secs(20);
/// Marks a directory as created by noj-test.
pub const MARKER_FILE: &str = ".noj-test-profile";
const MARKER_TEXT: &str = "noj-test profile v1\n";
/// Prefix of temporary profile directories.
pub const TEMP_PREFIX: &str = "noj-test-profile-";

const POLL: Duration = Duration::from_millis(20);
const REAP_TIMEOUT: Duration = Duration::from_millis(800);
const ACTIVE_PORT_FILE: &str = "DevToolsActivePort";

#[derive(Debug, Clone, PartialEq)]
pub enum LaunchError {
    Spawn(String),
    Exited(Option<i32>),
    Timeout,
    Dir(String),
    DefaultProfileDir(PathBuf),
    NotOwned(PathBuf),
    InvalidProfile(String),
}

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(e) => write!(f, "could not start the browser: {e}"),
            Self::Exited(c) => {
                let code = c.map_or_else(|| "unknown".to_owned(), |c| c.to_string());
                write!(f, "the browser exited right after it started (exit code {code}). The profile directory may be in use by another browser")
            }
            Self::Timeout => write!(
                f,
                "the browser did not open its debugging port within {} s",
                LAUNCH_TIMEOUT.as_secs()
            ),
            Self::Dir(e) => write!(f, "could not prepare the profile directory: {e}"),
            Self::DefaultProfileDir(p) => write!(
                f,
                "{} is the browser's own profile directory. Choose a separate directory for a persistent profile",
                p.display()
            ),
            Self::NotOwned(p) => write!(
                f,
                "{} is not empty and was not created by noj-test. Choose an empty directory",
                p.display()
            ),
            Self::InvalidProfile(m) => write!(f, "invalid profile: {m}"),
        }
    }
}

impl std::error::Error for LaunchError {}

/// Browser command line for a profile. Never exposes a non-loopback or
/// origin-relaxed debug port (SEC-7, SEC-10).
pub fn launch_args(profile: &Profile, user_data_dir: &Path) -> Vec<String> {
    let mut a = vec![
        "--remote-debugging-port=0".to_owned(),
        format!("--user-data-dir={}", user_data_dir.display()),
        "--no-first-run".to_owned(),
        "--no-default-browser-check".to_owned(),
    ];
    if profile.headless == Some(true) {
        a.push("--headless=new".to_owned());
    }
    if let Some(p) = &profile.proxy {
        a.push(format!("--proxy-server={p}"));
    }
    if let Some(l) = &profile.locale {
        a.push(format!("--lang={l}"));
    }
    let has_flag = |f: &str| profile.flags.iter().any(|x| x == f);
    let allow_media = matches!(
        profile.permissions.get("camera").map(String::as_str),
        Some("allow")
    ) || matches!(
        profile.permissions.get("microphone").map(String::as_str),
        Some("allow")
    );
    if allow_media {
        for flag in [
            "--use-fake-ui-for-media-stream",
            "--use-fake-device-for-media-stream",
        ] {
            if !has_flag(flag) {
                a.push(flag.to_owned());
            }
        }
    }
    let any_allow = profile.permissions.values().any(|v| v == "allow");
    let any_deny = profile.permissions.values().any(|v| v == "deny");
    if any_deny && !any_allow && !has_flag("--deny-permission-prompts") {
        a.push("--deny-permission-prompts".to_owned());
    }
    a.extend(profile.flags.iter().cloned());
    a.push("about:blank".to_owned());
    a
}

// ---- live registry ----------------------------------------------------

/// pid -> temporary profile dir (removed by `kill_all`, SEC-11).
static LIVE: Mutex<BTreeMap<u32, Option<PathBuf>>> = Mutex::new(BTreeMap::new());

fn live() -> MutexGuard<'static, BTreeMap<u32, Option<PathBuf>>> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Number of launched browsers not yet killed and reaped.
pub fn live_count() -> usize {
    live().len()
}

/// Kills every live launched browser tree; returns how many were registered.
pub fn kill_all() -> usize {
    let entries = std::mem::take(&mut *live());
    for pid in entries.keys() {
        kill_pid_tree(*pid);
    }
    // The detached cleanup thread dies with the process, so remove temp dirs here.
    // Files stay locked until the trees die: bounded retries, 3 s across all dirs.
    let start = Instant::now();
    for dir in entries.values().flatten() {
        while dir.exists() && std::fs::remove_dir_all(dir).is_err() {
            if start.elapsed() >= Duration::from_secs(3) {
                break;
            }
            // Retry pause: the killed tree may still hold file locks.
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    entries.len()
}

#[cfg(windows)]
fn kill_pid_tree(pid: u32) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Failure means the tree is already gone; nothing else to try.
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

// ponytail: unix has no host-death kill (no PR_SET_PDEATHSIG without unsafe), `kill_all` on exit is the only net there
#[cfg(unix)]
fn kill_pid_tree(pid: u32) {
    // Failure means the group is already gone.
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

// ---- profile directory ------------------------------------------------

enum ProfileDir {
    Temp(TempDir),
    Persistent(PathBuf),
}

impl ProfileDir {
    fn path(&self) -> &Path {
        match self {
            Self::Temp(t) => t.path(),
            Self::Persistent(p) => p,
        }
    }

    fn temp_path(&self) -> Option<PathBuf> {
        match self {
            Self::Temp(t) => Some(t.path().to_path_buf()),
            Self::Persistent(_) => None,
        }
    }

    /// Temp dirs are removed by a detached retry loop: the browser tree may
    /// still hold files for a moment after the kill.
    fn release(self) {
        let Self::Temp(t) = self else { return };
        let path = t.keep();
        let _ = std::thread::Builder::new()
            .name("noj-test-profile-cleanup".to_owned())
            .spawn(move || {
                let start = Instant::now();
                while path.exists() && start.elapsed() < Duration::from_secs(10) {
                    if std::fs::remove_dir_all(&path).is_ok() {
                        break;
                    }
                    // Retry pause: the browser may still hold file locks.
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
    }
}

fn norm(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    // A verbatim prefix (`\\?\C:\..`) names the same directory.
    let s = s.strip_prefix("//?/").unwrap_or(&s);
    s.trim_end_matches('/').to_lowercase()
}

fn is_default_dir(p: &Path, env: &DetectEnv) -> bool {
    let n = norm(p);
    default_user_data_dirs(env).iter().any(|d| {
        let d = norm(d);
        n == d || n.starts_with(&format!("{d}/"))
    })
}

fn dir_err(e: impl fmt::Display) -> LaunchError {
    LaunchError::Dir(e.to_string())
}

/// Best-effort one-time sweep of stale `noj-test-profile-*` temp dirs older than 1 hour
/// (left behind if a previous host process was terminated with `taskkill /F` / `SIGKILL`).
fn sweep_stale_temp_profiles() {
    static SWEPT: std::sync::Once = std::sync::Once::new();
    SWEPT.call_once(|| {
        let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
            return;
        };
        let cutoff = Duration::from_secs(3600);
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(s) = name.to_str() else { continue };
            if !s.starts_with(TEMP_PREFIX) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_dir() {
                continue;
            }
            let stale = meta
                .modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age >= cutoff);
            if stale {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    });
}

fn prepare_dir(profile: &Profile, env: &DetectEnv) -> Result<ProfileDir, LaunchError> {
    let Some(p) = &profile.user_data_dir else {
        sweep_stale_temp_profiles();
        let t = tempfile::Builder::new()
            .prefix(TEMP_PREFIX)
            .tempdir()
            .map_err(dir_err)?;
        return Ok(ProfileDir::Temp(t));
    };
    let path = PathBuf::from(p);
    if is_default_dir(&path, env) {
        return Err(LaunchError::DefaultProfileDir(path));
    }
    if path.exists() {
        let marker = path.join(MARKER_FILE);
        let non_empty = std::fs::read_dir(&path).map_err(dir_err)?.next().is_some();
        if non_empty && !marker.is_file() {
            return Err(LaunchError::NotOwned(path));
        }
    } else {
        std::fs::create_dir_all(&path).map_err(dir_err)?;
    }
    std::fs::write(path.join(MARKER_FILE), MARKER_TEXT).map_err(dir_err)?;
    match std::fs::remove_file(path.join(ACTIVE_PORT_FILE)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(dir_err(e)),
    }
    Ok(ProfileDir::Persistent(path))
}

/// `DevToolsActivePort`: line 1 port, optional line 2 browser ws path.
fn parse_active_port(text: &str) -> Option<String> {
    let mut lines = text.lines();
    let port: u16 = lines.next()?.trim().parse().ok()?;
    match lines.next().map(str::trim) {
        Some(path) if path.starts_with('/') => Some(format!("ws://127.0.0.1:{port}{path}")),
        _ => Some(format!("http://127.0.0.1:{port}")),
    }
}

// ---- process ----------------------------------------------------------

/// A launched browser. Dropping it kills the whole process tree.
pub struct BrowserProcess {
    child: Option<Child>,
    #[cfg(windows)]
    job: Option<win32job::Job>,
    dir: Option<ProfileDir>,
    endpoint: String,
    kind: noj_core::BrowserKind,
    pid: u32,
}

impl fmt::Debug for BrowserProcess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BrowserProcess")
            .field("pid", &self.pid)
            .field("kind", &self.kind)
            .finish()
    }
}

#[cfg(windows)]
fn make_job(child: &Child) -> Option<win32job::Job> {
    use std::os::windows::io::AsRawHandle;
    let mut info = win32job::ExtendedLimitInfo::new();
    info.limit_kill_on_job_close();
    let job = win32job::Job::create_with_limit_info(&info).ok()?;
    job.assign_process(child.as_raw_handle() as isize).ok()?;
    Some(job)
}

impl BrowserProcess {
    pub async fn launch(
        browser: &DetectedBrowser,
        profile: &Profile,
        env: &DetectEnv,
    ) -> Result<BrowserProcess, LaunchError> {
        if let Some(i) = validate_profile(profile)
            .into_iter()
            .find(|i| i.severity == IssueSeverity::Error)
        {
            return Err(LaunchError::InvalidProfile(i.message));
        }
        debug_assert!(!has_errors(&validate_profile(profile)));
        let dir = prepare_dir(profile, env)?;

        let mut cmd = Command::new(&browser.path);
        // SEC-39: never leak NOJ_TEST_SECRET_* env vars to spawned browser child processes.
        for (k, _) in std::env::vars_os() {
            if k.to_str()
                .is_some_and(|s| s.starts_with("NOJ_TEST_SECRET_"))
            {
                cmd.env_remove(&k);
            }
        }
        cmd.args(launch_args(profile, dir.path()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let child = cmd.spawn().map_err(|e| {
            // `dir` drops here: a TempDir removes itself, a persistent dir stays.
            LaunchError::Spawn(e.to_string())
        })?;

        // No await between spawn and registration: a cancelled future cannot
        // leak an unregistered browser.
        let pid = child.id();
        live().insert(pid, dir.temp_path());
        #[cfg(windows)]
        // ponytail: assignment happens just after spawn, a browser child spawned in that window escapes the job, the kill paths then sweep by pid tree
        let job = make_job(&child);
        let mut p = BrowserProcess {
            child: Some(child),
            #[cfg(windows)]
            job,
            dir: Some(dir),
            endpoint: String::new(),
            kind: browser.kind,
            pid,
        };
        p.endpoint = p.wait_for_endpoint().await?;
        Ok(p)
    }

    async fn wait_for_endpoint(&mut self) -> Result<String, LaunchError> {
        let file = self.user_data_dir().join(ACTIVE_PORT_FILE);
        let start = Instant::now();
        loop {
            if let Some(child) = self.child.as_mut() {
                if let Ok(Some(st)) = child.try_wait() {
                    return Err(LaunchError::Exited(st.code()));
                }
            }
            if let Some(ep) = std::fs::read_to_string(&file)
                .ok()
                .as_deref()
                .and_then(parse_active_port)
            {
                return Ok(ep);
            }
            if start.elapsed() >= LAUNCH_TIMEOUT {
                return Err(LaunchError::Timeout);
            }
            tokio::time::sleep(POLL).await;
        }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn user_data_dir(&self) -> &Path {
        self.dir.as_ref().map_or(Path::new(""), ProfileDir::path)
    }

    /// A secret (SEC-9): never log it.
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Kills the tree, waits up to 800 ms and schedules profile cleanup.
    pub async fn shutdown(self) {
        // The kill path blocks briefly (taskkill, reap polling).
        let _ = tokio::task::spawn_blocking(move || drop(self)).await;
    }

    fn terminate(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        #[cfg(windows)]
        {
            // Dropping the job kills the tree; without one, sweep by pid.
            if self.job.take().is_none() {
                kill_pid_tree(self.pid);
            }
        }
        #[cfg(unix)]
        kill_pid_tree(self.pid);
        let _ = child.kill();
        let start = Instant::now();
        while start.elapsed() < REAP_TIMEOUT {
            if !matches!(child.try_wait(), Ok(None)) {
                break;
            }
            // Reap poll: the kernel needs a moment to finish the tree.
            std::thread::sleep(POLL);
        }
        live().remove(&self.pid);
        if let Some(d) = self.dir.take() {
            d.release();
        }
    }
}

impl Drop for BrowserProcess {
    fn drop(&mut self) {
        self.terminate();
        // Also covers a kill_all that already drained the registry.
        if let Some(d) = self.dir.take() {
            d.release();
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::detect::Os;

    static SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn env_in(root: &Path) -> DetectEnv {
        DetectEnv {
            os: if cfg!(windows) {
                Os::Windows
            } else {
                Os::Linux
            },
            program_files: Some(root.join("pf")),
            program_files_x86: Some(root.join("pf86")),
            local_app_data: Some(root.join("lad")),
            home: Some(root.to_path_buf()),
        }
    }

    fn eventually(mut f: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if f() {
                return true;
            }
            // Condition poll, bounded by the 10 s above.
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    fn sleeper() -> Child {
        #[cfg(windows)]
        let c = Command::new("cmd")
            .args(["/c", "ping", "-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn();
        #[cfg(not(windows))]
        let c = Command::new("sleep")
            .arg("30")
            .stdout(Stdio::null())
            .spawn();
        c.unwrap()
    }

    #[test]
    fn args_for_a_full_profile() {
        let p = Profile {
            headless: Some(true),
            proxy: Some("http://p:8080".into()),
            locale: Some("id-ID".into()),
            flags: vec!["--a".into(), "--b=1".into()],
            ..Profile::default()
        };
        assert_eq!(
            launch_args(&p, Path::new("/d")),
            [
                "--remote-debugging-port=0",
                "--user-data-dir=/d",
                "--no-first-run",
                "--no-default-browser-check",
                "--headless=new",
                "--proxy-server=http://p:8080",
                "--lang=id-ID",
                "--a",
                "--b=1",
                "about:blank"
            ]
        );
    }

    #[test]
    fn args_for_an_empty_profile_are_headed() {
        let a = launch_args(&Profile::default(), Path::new("/d"));
        assert_eq!(
            a,
            [
                "--remote-debugging-port=0",
                "--user-data-dir=/d",
                "--no-first-run",
                "--no-default-browser-check",
                "about:blank"
            ]
        );
    }

    #[tokio::test]
    async fn forbidden_flag_fails_before_spawn() {
        let tmp = tempfile::tempdir().unwrap();
        let b = DetectedBrowser {
            kind: noj_core::BrowserKind::Chrome,
            name: "x".into(),
            path: tmp.path().join("does-not-exist"),
            version: None,
        };
        let p = Profile {
            flags: vec!["--remote-debugging-address=0.0.0.0".into()],
            ..Profile::default()
        };
        let e = BrowserProcess::launch(&b, &p, &env_in(tmp.path()))
            .await
            .unwrap_err();
        assert_eq!(
            e,
            LaunchError::InvalidProfile("Flag --remote-debugging-address is not allowed: it would expose the browser debug port".into())
        );
    }

    #[test]
    fn default_profile_dir_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env_in(tmp.path());
        let d = default_user_data_dirs(&env)[0].clone();
        let shout = PathBuf::from(format!("{}/", d.to_string_lossy().to_uppercase()));
        let verbatim = PathBuf::from(format!(r"\\?\{}", d.to_string_lossy()));
        for p in [d.clone(), d.join("Default"), shout, verbatim] {
            let prof = Profile {
                user_data_dir: Some(p.to_string_lossy().into_owned()),
                ..Profile::default()
            };
            assert!(
                matches!(
                    prepare_dir(&prof, &env),
                    Err(LaunchError::DefaultProfileDir(_))
                ),
                "{p:?}"
            );
        }
        assert!(!d.exists());
    }

    #[test]
    fn persistent_dir_rules() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env_in(tmp.path());
        let prof = |p: &Path| Profile {
            user_data_dir: Some(p.to_string_lossy().into_owned()),
            ..Profile::default()
        };

        let missing = tmp.path().join("new").join("p");
        let d = prepare_dir(&prof(&missing), &env).unwrap();
        assert_eq!(d.path(), missing);
        assert_eq!(
            std::fs::read_to_string(missing.join(MARKER_FILE)).unwrap(),
            MARKER_TEXT
        );

        let empty = tmp.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        prepare_dir(&prof(&empty), &env).unwrap();
        assert!(empty.join(MARKER_FILE).is_file());

        let foreign = tmp.path().join("foreign");
        std::fs::create_dir(&foreign).unwrap();
        std::fs::write(foreign.join("x"), "1").unwrap();
        assert_eq!(
            prepare_dir(&prof(&foreign), &env).err(),
            Some(LaunchError::NotOwned(foreign.clone()))
        );

        std::fs::write(foreign.join(MARKER_FILE), MARKER_TEXT).unwrap();
        std::fs::write(foreign.join(ACTIVE_PORT_FILE), "1\n").unwrap();
        prepare_dir(&prof(&foreign), &env).unwrap();
        assert!(!foreign.join(ACTIVE_PORT_FILE).exists());
        assert!(foreign.join("x").exists());
    }

    #[test]
    fn temp_dir_has_prefix() {
        let tmp = tempfile::tempdir().unwrap();
        let d = prepare_dir(&Profile::default(), &env_in(tmp.path())).unwrap();
        let name = d.path().file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with(TEMP_PREFIX), "{name}");
    }

    #[test]
    fn endpoint_parsing() {
        assert_eq!(
            parse_active_port("9222\n/devtools/browser/abc\n").as_deref(),
            Some("ws://127.0.0.1:9222/devtools/browser/abc")
        );
        assert_eq!(
            parse_active_port("9222\n").as_deref(),
            Some("http://127.0.0.1:9222")
        );
        assert_eq!(
            parse_active_port("9222").as_deref(),
            Some("http://127.0.0.1:9222")
        );
        assert_eq!(parse_active_port("garbage\n/x"), None);
        assert_eq!(parse_active_port(""), None);
    }

    #[test]
    fn display_strings() {
        assert_eq!(
            LaunchError::Timeout.to_string(),
            "the browser did not open its debugging port within 20 s"
        );
        assert!(LaunchError::Exited(None)
            .to_string()
            .contains("exit code unknown)"));
    }

    #[test]
    fn kill_all_kills_registered_trees() {
        let _g = serial();
        let mut child = sleeper();
        live().insert(child.id(), None);
        assert!(live_count() >= 1);
        assert!(kill_all() >= 1);
        assert_eq!(live_count(), 0);
        assert!(eventually(|| child.try_wait().unwrap().is_some()));
    }

    #[test]
    fn registry_insert_and_remove() {
        let _g = serial();
        live().insert(u32::MAX, None);
        assert_eq!(live_count(), 1);
        live().remove(&u32::MAX);
        assert_eq!(live_count(), 0);
    }
}
