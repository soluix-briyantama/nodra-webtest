//! L3 of `noj_driver::launch` + `CdpDriver::connect_launched` on real headless Chrome and Edge.
//! Every test takes the support `serial()` guard: `kill_all` kills every live browser of the binary.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::future::Future;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use support::{
    browsers, command_line, cx, eventually, processes_with, serial, BrowserExe, RealFs, Site,
};
use noj_core::{BrowserKind, Geolocation, Profile, Viewport};
use noj_driver::cdp::{CdpDriver, Emulation};
use noj_driver::detect::{detect, DetectEnv, DetectedBrowser};
use noj_driver::launch::{kill_all, live_count, BrowserProcess, MARKER_FILE};
use noj_driver::port::BrowserDriver;

/// Runs `f` once per browser found, one at a time. No browser: fails unless `NOJ_TEST_SKIP_L3=1`.
fn each<F, Fut>(f: F)
where
    F: Fn(BrowserExe) -> Fut,
    Fut: Future<Output = ()>,
{
    let found = browsers();
    if found.is_empty() {
        if std::env::var("NOJ_TEST_SKIP_L3").as_deref() == Ok("1") {
            return;
        }
        panic!("no Chrome or Edge found (set NOJ_TEST_TEST_BROWSER or NOJ_TEST_SKIP_L3=1)");
    }
    let _serial = serial();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    for exe in found {
        let name = exe.name.clone();
        let res =
            rt.block_on(async { tokio::time::timeout(Duration::from_secs(120), f(exe)).await });
        assert!(res.is_ok(), "{name}: test timed out after 120 s");
    }
}

fn detected(exe: &BrowserExe) -> DetectedBrowser {
    let kind = BrowserKind::from_name(&exe.name).unwrap_or(BrowserKind::Chrome);
    DetectedBrowser {
        kind,
        name: kind.display_name().to_owned(),
        path: exe.path.clone(),
        version: None,
    }
}

fn headless() -> Profile {
    Profile {
        headless: Some(true),
        ..Profile::default()
    }
}

async fn launch(exe: &BrowserExe, profile: &Profile) -> BrowserProcess {
    BrowserProcess::launch(&detected(exe), profile, &DetectEnv::from_process())
        .await
        .unwrap_or_else(|e| panic!("{}: launch failed: {e}", exe.name))
}

async fn connect(process: BrowserProcess, profile: &Profile) -> CdpDriver {
    CdpDriver::connect_launched(
        process,
        "data-testid".into(),
        Emulation::from_profile(profile),
    )
    .await
    .expect("connect_launched")
}

fn port_of(endpoint: &str) -> u16 {
    let rest = endpoint.split("://").nth(1).expect("scheme");
    let authority = rest.split('/').next().expect("authority");
    assert!(
        authority.starts_with("127.0.0.1:"),
        "not loopback: {authority}"
    );
    authority["127.0.0.1:".len()..].parse().expect("port")
}

async fn gone(dir: &Path) {
    eventually("browser processes gone", || async {
        processes_with(dir).is_empty().then_some(())
    })
    .await;
}

#[test]
fn detect_finds_the_installed_browsers() {
    let found = browsers();
    if found.is_empty() {
        assert_eq!(
            std::env::var("NOJ_TEST_SKIP_L3").as_deref(),
            Ok("1"),
            "no Chrome or Edge found"
        );
        return;
    }
    let _serial = serial();
    let det = detect(&RealFs, &DetectEnv::from_process());
    if std::env::var("NOJ_TEST_TEST_BROWSER").is_ok() {
        return; // a custom executable is not a standard install location
    }
    for exe in &found {
        let kind = BrowserKind::from_name(&exe.name).expect("kind");
        let b = det
            .browsers
            .iter()
            .find(|b| b.kind == kind)
            .unwrap_or_else(|| panic!("{} not detected: {det:?}", exe.name));
        assert!(b.path.is_file());
        if cfg!(windows) {
            let v = b
                .version
                .as_deref()
                .unwrap_or_else(|| panic!("no version for {}", exe.name));
            let parts: Vec<&str> = v.split('.').collect();
            assert!(
                parts.len() == 4
                    && parts
                        .iter()
                        .all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit())),
                "version {v:?}"
            );
        }
    }
}

#[test]
fn launch_connect_run_and_close() {
    let site = Site::start(&[("/page", "<title>launched page</title><p>hi</p>")]);
    each(|exe| {
        let url = format!("{}/page", site.a);
        async move {
            let profile = headless();
            let p = launch(&exe, &profile).await;
            let dir = p.user_data_dir().to_path_buf();
            assert!(dir.is_dir());
            let d = connect(p, &profile).await;
            d.navigate(&cx(10_000), &url).await.expect("navigate");
            let title = eventually("title", || async {
                d.title(&cx(2_000))
                    .await
                    .ok()
                    .filter(|t| t == "launched page")
            })
            .await;
            assert_eq!(title, "launched page");
            d.close(&cx(5_000)).await.expect("close");
            gone(&dir).await;
            eventually("temp dir removed", || async {
                (!dir.exists()).then_some(())
            })
            .await;
        }
    });
}

#[test]
fn launched_browser_is_loopback_random_port_and_unrelaxed() {
    each(|exe| async move {
        let profile = headless();
        let a = launch(&exe, &profile).await;
        let b = launch(&exe, &profile).await;
        assert_ne!(port_of(a.endpoint()), port_of(b.endpoint()));
        for p in [&a, &b] {
            let cmd = command_line(p.pid());
            assert!(cmd.contains("--remote-debugging-port=0"), "{cmd}");
            assert!(cmd.contains("--user-data-dir="), "{cmd}");
            assert!(!cmd.contains("--remote-debugging-address"), "{cmd}");
            assert!(!cmd.contains("--remote-allow-origins"), "{cmd}");
            assert!(
                !format!("{p:?}").contains(p.endpoint()),
                "endpoint leaked through Debug"
            );
        }
        let dirs = [
            a.user_data_dir().to_path_buf(),
            b.user_data_dir().to_path_buf(),
        ];
        a.shutdown().await;
        b.shutdown().await;
        for d in &dirs {
            gone(d).await;
        }
    });
}

// The viewport meta matters: mobile emulation lays out at ~980 px without it.
const EMU_PAGE: &str = r#"<title>pending</title><meta name="viewport" content="width=device-width"><script>
(async () => {
  const cam = (await navigator.permissions.query({name: 'camera'})).state;
  const geo = await new Promise(r => navigator.geolocation.getCurrentPosition(
    p => r(p.coords.latitude + ',' + p.coords.longitude), () => r('err'), {timeout: 5000}));
  document.title = JSON.stringify({
    w: innerWidth, h: innerHeight, lang: navigator.language,
    tz: Intl.DateTimeFormat().resolvedOptions().timeZone,
    notif: Notification.permission, cam, geo});
})();
</script>"#;

async fn computed(d: &CdpDriver, url: &str) -> serde_json::Value {
    d.navigate(&cx(10_000), url).await.expect("navigate");
    let title = eventually("page computed its values", || async {
        d.title(&cx(2_000))
            .await
            .ok()
            .filter(|t| t.starts_with('{'))
    })
    .await;
    serde_json::from_str(&title).expect("json title")
}

#[test]
fn profile_emulation_reaches_the_page() {
    let site = Site::start(&[("/emu", EMU_PAGE)]);
    each(|exe| {
        let url = format!("{}/emu", site.a);
        async move {
            let mut profile = Profile {
                viewport: Some(Viewport {
                    width: 800,
                    height: 600,
                }),
                locale: Some("id-ID".into()),
                timezone: Some("Asia/Jakarta".into()),
                geolocation: Some(Geolocation {
                    latitude: -6.2,
                    longitude: 106.8,
                }),
                ..headless()
            };
            profile
                .permissions
                .insert("notifications".into(), "deny".into());
            profile.permissions.insert("camera".into(), "deny".into());
            let d = connect(launch(&exe, &profile).await, &profile).await;
            let v = computed(&d, &url).await;
            assert_eq!(v["w"], 800, "{v}");
            // Edge 159 reports the bare language subtag ("id"), Chrome the full tag.
            let lang = v["lang"].as_str().unwrap_or_default();
            assert!(lang == "id-ID" || lang == "id", "{v}");
            assert_eq!(v["tz"], "Asia/Jakarta", "{v}");
            assert_eq!(v["notif"], "denied", "{v}");
            assert_eq!(v["cam"], "denied", "{v}");
            assert_eq!(v["geo"], "-6.2,106.8", "{v}");
            d.close(&cx(5_000)).await.expect("close");

            let profile = Profile {
                device: Some("Pixel 7".into()),
                ..headless()
            };
            let d = connect(launch(&exe, &profile).await, &profile).await;
            let v = computed(&d, &url).await;
            assert_eq!(v["w"], 412, "{v}");
            d.close(&cx(5_000)).await.expect("close");
        }
    });
}

#[test]
fn persistent_profile_keeps_its_directory_and_marker() {
    each(|exe| async move {
        let dir = tempfile::tempdir().expect("tempdir");
        let profile = Profile {
            user_data_dir: Some(dir.path().to_str().expect("utf8").to_owned()),
            ..headless()
        };
        for _ in 0..2 {
            let p = launch(&exe, &profile).await;
            assert_eq!(p.user_data_dir(), dir.path());
            p.shutdown().await;
            gone(dir.path()).await;
            assert!(dir.path().is_dir());
            assert!(dir.path().join(MARKER_FILE).is_file());
        }
    });
}

#[test]
fn kill_all_kills_every_live_browser() {
    each(|exe| async move {
        let p = launch(&exe, &headless()).await;
        let dir: PathBuf = p.user_data_dir().to_path_buf();
        assert!(kill_all() >= 1);
        assert_eq!(live_count(), 0);
        gone(&dir).await;
        drop(p);
    });
}

#[test]
fn kill_all_removes_the_temp_profile_dir() {
    each(|exe| async move {
        let p = launch(&exe, &headless()).await;
        let dir: PathBuf = p.user_data_dir().to_path_buf();
        assert!(kill_all() >= 1);
        // Mimics process exit: no Drop runs, no cleanup thread survives.
        std::mem::forget(p);
        eventually("profile dir removed", || async {
            (!dir.exists() && live_count() == 0).then_some(())
        })
        .await;
    });
}

/// Child half of `killing_the_host_process_kills_the_browser`; does nothing unless re-run by it.
#[test]
#[ignore = "helper process of killing_the_host_process_kills_the_browser"]
#[allow(clippy::print_stdout)] // the parent reads PID and DIR from this process's stdout
fn host_helper() {
    if std::env::var("NOJ_LAUNCH_HELPER").as_deref() != Ok("1") {
        return;
    }
    let exe = browsers().into_iter().next().expect("a browser");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let p = rt.block_on(launch(&exe, &headless()));
    println!("PID {}", p.pid());
    println!("DIR {}", p.user_data_dir().display());
    // Stay alive holding the browser until the parent force-kills this process.
    std::thread::sleep(Duration::from_secs(600)); // test helper: parked until killed
    drop(p);
}

#[cfg(windows)]
#[test]
fn killing_the_host_process_kills_the_browser() {
    if browsers().is_empty() {
        return;
    }
    let _serial = serial();
    let mut helper = Command::new(std::env::current_exe().expect("exe"))
        .args(["--exact", "host_helper", "--ignored", "--nocapture"])
        .env("NOJ_LAUNCH_HELPER", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn helper");
    let out = helper.stdout.take().expect("stdout");
    let (tx, rx) = mpsc::channel::<(String, String)>();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some((k, v)) = line.split_once(' ') {
                if tx.send((k.to_owned(), v.to_owned())).is_err() {
                    return;
                }
            }
        }
    });
    let (mut pid, mut dir) = (None, None);
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while pid.is_none() || dir.is_none() {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left) {
            Ok((k, v)) if k == "PID" => pid = Some(v),
            Ok((k, v)) if k == "DIR" => dir = Some(PathBuf::from(v)),
            Ok(_) => {}
            Err(e) => {
                let _ = helper.kill();
                panic!("helper did not report PID and DIR within 30 s: {e}");
            }
        }
    }
    let (pid, dir) = (pid.unwrap(), dir.unwrap());
    assert!(
        !processes_with(&dir).is_empty(),
        "browser {pid} not running before the kill"
    );
    // /F without /T: only the host dies; the job object must take the browser tree down.
    let st = Command::new("taskkill")
        .args(["/F", "/PID", &helper.id().to_string()])
        .output()
        .expect("taskkill");
    assert!(
        st.status.success(),
        "{}",
        String::from_utf8_lossy(&st.stderr)
    );
    let _ = helper.wait();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(gone(&dir));
    let _ = std::fs::remove_dir_all(&dir); // killed host never cleaned its temp profile
}
