//! Finds installed Chrome and Edge. Pure over `FileSystem` + `DetectEnv`.
use std::path::{Path, PathBuf};

use noj_core::{BrowserKind, FileSystem};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    MacOs,
    Linux,
}

#[derive(Debug, Clone)]
pub struct DetectEnv {
    pub os: Os,
    pub program_files: Option<PathBuf>,
    pub program_files_x86: Option<PathBuf>,
    pub local_app_data: Option<PathBuf>,
    pub home: Option<PathBuf>,
}

impl DetectEnv {
    pub fn from_process() -> Self {
        let os = if cfg!(target_os = "windows") {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        };
        let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
        let home = var("HOME").or_else(|| {
            if os == Os::Windows {
                var("USERPROFILE")
            } else {
                None
            }
        });
        Self {
            os,
            program_files: var("ProgramFiles"),
            program_files_x86: var("ProgramFiles(x86)"),
            local_app_data: var("LOCALAPPDATA"),
            home,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DetectedBrowser {
    pub kind: BrowserKind,
    pub name: String,
    pub path: PathBuf,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Detection {
    pub browsers: Vec<DetectedBrowser>,
}

impl Detection {
    pub fn is_empty(&self) -> bool {
        self.browsers.is_empty()
    }

    pub fn choose(&self, wanted: Option<BrowserKind>) -> Option<&DetectedBrowser> {
        match wanted {
            Some(k) => self.browsers.iter().find(|b| b.kind == k),
            None => self.browsers.first(),
        }
    }
}

fn under(base: &Option<PathBuf>, rel: &[&str]) -> Option<PathBuf> {
    base.as_ref()
        .map(|b| rel.iter().fold(b.clone(), |p, s| p.join(s)))
}

fn candidates(kind: BrowserKind, env: &DetectEnv) -> Vec<PathBuf> {
    let list: Vec<Option<PathBuf>> = match (env.os, kind) {
        (Os::Windows, BrowserKind::Chrome) => {
            let c = ["Google", "Chrome", "Application", "chrome.exe"];
            vec![
                under(&env.program_files, &c),
                under(&env.program_files_x86, &c),
                under(&env.local_app_data, &c),
            ]
        }
        (Os::Windows, BrowserKind::Edge) => {
            let e = ["Microsoft", "Edge", "Application", "msedge.exe"];
            vec![
                under(&env.program_files_x86, &e),
                under(&env.program_files, &e),
            ]
        }
        (Os::Windows, BrowserKind::Firefox) => {
            let f = ["Mozilla Firefox", "firefox.exe"];
            vec![
                under(&env.program_files, &f),
                under(&env.program_files_x86, &f),
            ]
        }
        (Os::Windows, BrowserKind::Safari) => Vec::new(),
        (Os::MacOs, BrowserKind::Safari) => {
            vec![Some(PathBuf::from(
                "/Applications/Safari.app/Contents/MacOS/Safari",
            ))]
        }
        (Os::MacOs, _) => {
            let rel: &[&str] = match kind {
                BrowserKind::Chrome => &["Google Chrome.app", "Contents", "MacOS", "Google Chrome"],
                BrowserKind::Edge => &["Microsoft Edge.app", "Contents", "MacOS", "Microsoft Edge"],
                BrowserKind::Firefox => &["Firefox.app", "Contents", "MacOS", "firefox"],
                BrowserKind::Safari => unreachable!(),
            };
            vec![
                Some(
                    rel.iter()
                        .fold(PathBuf::from("/Applications"), |p, s| p.join(s)),
                ),
                under(&env.home, &[&["Applications"], rel].concat()),
            ]
        }
        (Os::Linux, BrowserKind::Chrome) => [
            "/usr/bin/google-chrome-stable",
            "/usr/bin/google-chrome",
            "/opt/google/chrome/chrome",
        ]
        .iter()
        .map(|s| Some(PathBuf::from(s)))
        .collect(),
        (Os::Linux, BrowserKind::Edge) => [
            "/usr/bin/microsoft-edge-stable",
            "/usr/bin/microsoft-edge",
            "/opt/microsoft/msedge/msedge",
        ]
        .iter()
        .map(|s| Some(PathBuf::from(s)))
        .collect(),
        (Os::Linux, BrowserKind::Firefox) => ["/usr/bin/firefox", "/snap/bin/firefox"]
            .iter()
            .map(|s| Some(PathBuf::from(s)))
            .collect(),
        (Os::Linux, BrowserKind::Safari) => Vec::new(),
    };
    list.into_iter().flatten().collect()
}

fn parse_version(name: &str) -> Option<[u64; 4]> {
    let mut it = name.split('.');
    let mut out = [0u64; 4];
    for slot in &mut out {
        let part = it.next()?;
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = part.parse().ok()?;
    }
    it.next().is_none().then_some(out)
}

fn windows_version(fs: &dyn FileSystem, exe: &Path) -> Option<String> {
    let entries = fs.read_dir(exe.parent()?).ok()?;
    entries
        .iter()
        .filter(|e| e.is_dir)
        .filter_map(|e| parse_version(&e.name).map(|v| (v, &e.name)))
        .max_by_key(|(v, _)| *v)
        .map(|(_, n)| n.clone())
}

fn mac_version(fs: &dyn FileSystem, exe: &Path) -> Option<String> {
    // exe = <app>/Contents/MacOS/<bin>
    let plist = exe.parent()?.parent()?.join("Info.plist");
    let text = String::from_utf8(fs.read(&plist).ok()?).ok()?;
    let rest = &text[text.find("<key>CFBundleShortVersionString</key>")?
        + "<key>CFBundleShortVersionString</key>".len()..];
    let rest = rest.trim_start().strip_prefix("<string>")?;
    Some(rest[..rest.find("</string>")?].to_string())
}

#[cfg(target_os = "linux")]
fn linux_version(exe: &Path) -> Option<String> {
    let out = std::process::Command::new(exe)
        .arg("--version")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace()
        .find(|tok| tok.chars().next().is_some_and(|c| c.is_ascii_digit()) && tok.contains('.'))
        .map(ToOwned::to_owned)
}

#[cfg(not(target_os = "linux"))]
fn linux_version(_exe: &Path) -> Option<String> {
    None
}

pub fn detect(fs: &dyn FileSystem, env: &DetectEnv) -> Detection {
    let browsers = BrowserKind::ALL
        .iter()
        .filter_map(|&kind| {
            let path = candidates(kind, env).into_iter().find(|p| fs.is_file(p))?;
            let version = match env.os {
                Os::Windows => windows_version(fs, &path),
                Os::MacOs => mac_version(fs, &path),
                Os::Linux => linux_version(&path),
            };
            Some(DetectedBrowser {
                kind,
                name: kind.display_name().to_string(),
                path,
                version,
            })
        })
        .collect();
    Detection { browsers }
}

pub fn default_user_data_dirs(env: &DetectEnv) -> Vec<PathBuf> {
    let (base, rels): (&Option<PathBuf>, &[&[&str]]) = match env.os {
        Os::Windows => (
            &env.local_app_data,
            &[
                &["Google", "Chrome", "User Data"],
                &["Microsoft", "Edge", "User Data"],
            ],
        ),
        Os::MacOs => (
            &env.home,
            &[
                &["Library", "Application Support", "Google", "Chrome"],
                &["Library", "Application Support", "Microsoft Edge"],
            ],
        ),
        Os::Linux => (
            &env.home,
            &[
                &[".config", "google-chrome"],
                &[".config", "microsoft-edge"],
                &[".config", "chromium"],
            ],
        ),
    };
    rels.iter().filter_map(|r| under(base, r)).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use noj_core::DirEntryInfo;
    use std::collections::{BTreeMap, BTreeSet};
    use std::io;

    #[derive(Default)]
    struct Fake {
        files: BTreeSet<PathBuf>,
        dirs: BTreeMap<PathBuf, Vec<&'static str>>,
        contents: BTreeMap<PathBuf, Vec<u8>>,
    }

    impl FileSystem for Fake {
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
            self.contents
                .get(p)
                .cloned()
                .ok_or_else(|| io::ErrorKind::NotFound.into())
        }
        fn create_new_synced(&self, _: &Path, _: &[u8]) -> io::Result<()> {
            unreachable!()
        }
        fn rename(&self, _: &Path, _: &Path) -> io::Result<()> {
            unreachable!()
        }
        fn remove_file(&self, _: &Path) -> io::Result<()> {
            unreachable!()
        }
        fn create_dir_all(&self, _: &Path) -> io::Result<()> {
            unreachable!()
        }
        fn read_dir(&self, p: &Path) -> io::Result<Vec<DirEntryInfo>> {
            let d = self
                .dirs
                .get(p)
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
            Ok(d.iter()
                .map(|n| DirEntryInfo {
                    name: (*n).into(),
                    is_dir: !n.contains("exe"),
                })
                .collect())
        }
        fn is_file(&self, p: &Path) -> bool {
            self.files.contains(p)
        }
        fn is_dir(&self, p: &Path) -> bool {
            self.dirs.contains_key(p)
        }
    }

    fn win_env() -> DetectEnv {
        DetectEnv {
            os: Os::Windows,
            program_files: Some("PF".into()),
            program_files_x86: Some("PF86".into()),
            local_app_data: Some("LAD".into()),
            home: None,
        }
    }

    fn chrome_exe(base: &str) -> PathBuf {
        PathBuf::from(base)
            .join("Google")
            .join("Chrome")
            .join("Application")
            .join("chrome.exe")
    }

    fn edge_exe(base: &str) -> PathBuf {
        PathBuf::from(base)
            .join("Microsoft")
            .join("Edge")
            .join("Application")
            .join("msedge.exe")
    }

    #[test]
    fn windows_two_browsers_greatest_version() {
        let mut fs = Fake::default();
        let c = chrome_exe("PF");
        let e = edge_exe("PF86");
        fs.files.insert(c.clone());
        fs.files.insert(e.clone());
        fs.dirs.insert(
            c.parent().unwrap().to_path_buf(),
            vec![
                "158.0.4370.61",
                "159.0.4402.55",
                "chrome.exe",
                "Installer",
                "999.1.1",
                "1.2.3.4.5",
            ],
        );
        fs.dirs.insert(
            e.parent().unwrap().to_path_buf(),
            vec!["9.9.9.9", "10.0.0.0"],
        );
        let d = detect(&fs, &win_env());
        assert_eq!(d.browsers.len(), 2);
        assert_eq!(d.browsers[0].kind, BrowserKind::Chrome);
        assert_eq!(d.browsers[0].name, "Google Chrome");
        assert_eq!(d.browsers[0].version.as_deref(), Some("159.0.4402.55"));
        assert_eq!(d.browsers[1].kind, BrowserKind::Edge);
        assert_eq!(d.browsers[1].version.as_deref(), Some("10.0.0.0"));
        assert_eq!(d.choose(None).unwrap().kind, BrowserKind::Chrome);
        assert_eq!(d.choose(Some(BrowserKind::Edge)).unwrap().path, e);
    }

    #[test]
    fn windows_local_app_data_and_missing_dir_listing() {
        let mut fs = Fake::default();
        fs.files.insert(chrome_exe("LAD"));
        let d = detect(&fs, &win_env());
        assert_eq!(d.browsers.len(), 1);
        assert_eq!(d.browsers[0].path, chrome_exe("LAD"));
        assert_eq!(d.browsers[0].version, None);
        assert_eq!(d.choose(Some(BrowserKind::Edge)), None);
    }

    #[test]
    fn missing_env_var_skips_candidates() {
        let mut fs = Fake::default();
        fs.files.insert(chrome_exe("PF"));
        let mut env = win_env();
        env.program_files = None;
        assert!(detect(&fs, &env).is_empty());
    }

    #[test]
    fn macos_plist_version() {
        let mut fs = Fake::default();
        let exe = PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
        fs.files.insert(exe);
        let plist = PathBuf::from("/Applications/Google Chrome.app/Contents/Info.plist");
        fs.contents.insert(
            plist.clone(),
            b"<dict><key>CFBundleShortVersionString</key>\n\t<string>159.0.1</string></dict>"
                .to_vec(),
        );
        let env = DetectEnv {
            os: Os::MacOs,
            program_files: None,
            program_files_x86: None,
            local_app_data: None,
            home: Some("/Users/x".into()),
        };
        assert_eq!(
            detect(&fs, &env).browsers[0].version.as_deref(),
            Some("159.0.1")
        );
        fs.contents.insert(plist, vec![0xff, 0xfe, 0x00]);
        assert_eq!(detect(&fs, &env).browsers[0].version, None);
    }

    #[test]
    fn macos_home_applications_edge() {
        let mut fs = Fake::default();
        let exe = PathBuf::from("/Users/x")
            .join("Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge");
        fs.files.insert(exe.clone());
        let env = DetectEnv {
            os: Os::MacOs,
            program_files: None,
            program_files_x86: None,
            local_app_data: None,
            home: Some("/Users/x".into()),
        };
        let d = detect(&fs, &env);
        assert_eq!(d.browsers[0].kind, BrowserKind::Edge);
        assert_eq!(d.browsers[0].path, exe);
    }

    #[test]
    fn linux_no_version() {
        let mut fs = Fake::default();
        fs.files.insert("/usr/bin/google-chrome".into());
        fs.files.insert("/opt/microsoft/msedge/msedge".into());
        let env = DetectEnv {
            os: Os::Linux,
            program_files: None,
            program_files_x86: None,
            local_app_data: None,
            home: None,
        };
        let d = detect(&fs, &env);
        assert_eq!(d.browsers.len(), 2);
        assert!(d.browsers.iter().all(|b| b.version.is_none()));
        assert_eq!(d.browsers[0].path, PathBuf::from("/usr/bin/google-chrome"));
        assert!(detect(&Fake::default(), &env).is_empty());
    }

    #[test]
    fn user_data_dirs_per_os() {
        assert_eq!(
            default_user_data_dirs(&win_env()),
            vec![
                PathBuf::from("LAD")
                    .join("Google")
                    .join("Chrome")
                    .join("User Data"),
                PathBuf::from("LAD")
                    .join("Microsoft")
                    .join("Edge")
                    .join("User Data"),
            ]
        );
        let mut env = win_env();
        env.os = Os::Linux;
        env.home = Some("/h".into());
        assert_eq!(default_user_data_dirs(&env).len(), 3);
        assert_eq!(
            default_user_data_dirs(&env)[2],
            PathBuf::from("/h").join(".config").join("chromium")
        );
        env.os = Os::MacOs;
        assert_eq!(
            default_user_data_dirs(&env)[1],
            PathBuf::from("/h")
                .join("Library")
                .join("Application Support")
                .join("Microsoft Edge")
        );
        env.home = None;
        assert!(default_user_data_dirs(&env).is_empty());
    }
}
