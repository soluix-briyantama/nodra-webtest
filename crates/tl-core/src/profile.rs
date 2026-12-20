//! Browser profile rules: kinds, device presets, validation.
use crate::workspace::Profile;
use serde::Serialize;
use std::path::{Component, Path};

/// Browsers Testlite can launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrowserKind {
    Chrome,
    Edge,
    Firefox,
    Safari,
}

impl BrowserKind {
    pub const ALL: [BrowserKind; 4] = [
        BrowserKind::Chrome,
        BrowserKind::Edge,
        BrowserKind::Firefox,
        BrowserKind::Safari,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BrowserKind::Chrome => "chrome",
            BrowserKind::Edge => "edge",
            BrowserKind::Firefox => "firefox",
            BrowserKind::Safari => "safari",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            BrowserKind::Chrome => "Google Chrome",
            BrowserKind::Edge => "Microsoft Edge",
            BrowserKind::Firefox => "Mozilla Firefox",
            BrowserKind::Safari => "Apple Safari",
        }
    }

    /// Exact lowercase names only.
    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == s)
    }
}

/// Device preset (product decision, not a vendor list).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Device {
    pub name: &'static str,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub mobile: bool,
}

pub const DEVICES: [Device; 4] = [
    Device {
        name: "iPhone 14",
        width: 390,
        height: 844,
        scale_factor: 3.0,
        mobile: true,
    },
    Device {
        name: "Pixel 7",
        width: 412,
        height: 915,
        scale_factor: 2.625,
        mobile: true,
    },
    Device {
        name: "iPad Air",
        width: 820,
        height: 1180,
        scale_factor: 2.0,
        mobile: true,
    },
    Device {
        name: "Galaxy S20",
        width: 360,
        height: 800,
        scale_factor: 3.0,
        mobile: true,
    },
];

/// Exact name match.
pub fn device(name: &str) -> Option<&'static Device> {
    DEVICES.iter().find(|d| d.name == name)
}

pub const PERMISSION_KEYS: [&str; 4] = ["camera", "microphone", "notifications", "clipboard"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum IssueSeverity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ProfileIssueCode {
    InvalidName,
    UnsupportedBrowser,
    InvalidViewport,
    UnknownDevice,
    DeviceOverridesViewport,
    InvalidLocale,
    InvalidTimezone,
    InvalidGeolocation,
    InvalidPermission,
    InvalidFlag,
    ForbiddenFlag,
    RiskyFlag,
    InvalidProxy,
    InvalidUserDataDir,
    PersistentProfile,
    ProfileDirInWorkspace,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProfileIssue {
    pub field: String,
    pub code: ProfileIssueCode,
    pub severity: IssueSeverity,
    pub message: String,
}

fn issue(
    field: &str,
    code: ProfileIssueCode,
    severity: IssueSeverity,
    message: String,
) -> ProfileIssue {
    ProfileIssue {
        field: field.to_string(),
        code,
        severity,
        message,
    }
}

pub fn has_errors(issues: &[ProfileIssue]) -> bool {
    issues.iter().any(|i| i.severity == IssueSeverity::Error)
}

pub fn validate_profile_name(name: &str) -> Option<ProfileIssue> {
    let t = name.trim();
    let ok = !t.is_empty()
        && t.chars().count() <= 64
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '.' | '-'));
    (!ok).then(|| {
        issue(
            "name",
            ProfileIssueCode::InvalidName,
            IssueSeverity::Error,
            "Profile name must be 1-64 characters: letters, digits, space, dot, dash or underscore"
                .into(),
        )
    })
}

fn locale_ok(s: &str) -> bool {
    let mut parts = s.split('-');
    let first = parts.next().unwrap_or("");
    (2..=3).contains(&first.len())
        && first.bytes().all(|b| b.is_ascii_alphabetic())
        && parts.all(|p| (2..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn timezone_ok(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'/' | b'-'))
}

const BAD_PROXY: &str = "Proxy must look like http://host:port (http, https, socks4 or socks5)";

fn proxy_error(p: &str) -> Option<&'static str> {
    if p.contains('@') {
        return Some("Proxy must not contain credentials");
    }
    let shape = || -> Option<()> {
        if p.chars().any(char::is_whitespace) {
            return None;
        }
        let (scheme, rest) = p.split_once("://")?;
        if !["http", "https", "socks4", "socks5"].contains(&scheme) {
            return None;
        }
        if rest.contains(['/', '?', '#']) {
            return None;
        }
        let (host, port) = match rest.rsplit_once(':') {
            Some((h, port)) => (h, Some(port)),
            None => (rest, None),
        };
        if host.is_empty() || host.contains(':') {
            return None;
        }
        if let Some(port) = port {
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            if !matches!(port.parse::<u32>(), Ok(1..=65535)) {
                return None;
            }
        }
        Some(())
    };
    shape().is_none().then_some(BAD_PROXY)
}

/// Pure profile validation, field order as in the profile.
pub fn validate_profile(p: &Profile) -> Vec<ProfileIssue> {
    use IssueSeverity::{Error, Warning};
    use ProfileIssueCode as C;
    let mut out = Vec::new();
    if let Some(b) = p.browser.as_deref() {
        if BrowserKind::from_name(b).is_none() {
            out.push(issue(
                "browser",
                C::UnsupportedBrowser,
                Error,
                format!(
                    "Browser \"{b}\" is not supported yet. Use chrome, edge, firefox, or safari"
                ),
            ));
        }
    }
    if let Some(v) = p.viewport {
        let r = 100..=10000;
        if !r.contains(&v.width) || !r.contains(&v.height) {
            out.push(issue(
                "viewport",
                C::InvalidViewport,
                Error,
                "Viewport must be between 100 and 10000 pixels".into(),
            ));
        }
    }
    if let Some(d) = p.device.as_deref() {
        if device(d).is_none() {
            let names: Vec<_> = DEVICES.iter().map(|d| d.name).collect();
            out.push(issue(
                "device",
                C::UnknownDevice,
                Error,
                format!("Unknown device \"{d}\". Use one of: {}", names.join(", ")),
            ));
        }
        if p.viewport.is_some() {
            out.push(issue(
                "device",
                C::DeviceOverridesViewport,
                Warning,
                "Device overrides the viewport".into(),
            ));
        }
    }
    if let Some(l) = p.locale.as_deref() {
        if !locale_ok(l) {
            out.push(issue(
                "locale",
                C::InvalidLocale,
                Error,
                "Locale must look like en-US".into(),
            ));
        }
    }
    if let Some(t) = p.timezone.as_deref() {
        // ponytail: shape only, the browser rejects an unknown zone at launch; bundle a zone list if early feedback is needed
        if !timezone_ok(t) {
            out.push(issue(
                "timezone",
                C::InvalidTimezone,
                Error,
                "Timezone must look like Asia/Jakarta".into(),
            ));
        }
    }
    if let Some(g) = p.geolocation {
        let ok = g.latitude.is_finite()
            && g.longitude.is_finite()
            && (-90.0..=90.0).contains(&g.latitude)
            && (-180.0..=180.0).contains(&g.longitude);
        if !ok {
            out.push(issue(
                "geolocation",
                C::InvalidGeolocation,
                Error,
                "Latitude must be between -90 and 90, longitude between -180 and 180".into(),
            ));
        }
    }
    for (k, v) in &p.permissions {
        let field = format!("permissions.{k}");
        if !PERMISSION_KEYS.contains(&k.as_str()) {
            out.push(issue(
                &field,
                C::InvalidPermission,
                Error,
                format!("Unknown permission \"{k}\". Use camera, microphone, notifications or clipboard"),
            ));
        } else if v != "allow" && v != "deny" {
            out.push(issue(
                &field,
                C::InvalidPermission,
                Error,
                format!("Permission \"{k}\" must be allow or deny"),
            ));
        }
    }
    for (i, f) in p.flags.iter().enumerate() {
        let field = format!("flags[{i}]");
        if f.is_empty() || !f.starts_with("--") || f.contains(['\n', '\r', '\0']) {
            out.push(issue(
                &field,
                C::InvalidFlag,
                Error,
                "Flag must start with -- and be one argument".into(),
            ));
            continue;
        }
        let name = f.split('=').next().unwrap_or("").to_ascii_lowercase();
        let n = name.as_str();
        if [
            "--remote-debugging-port",
            "--remote-debugging-address",
            "--remote-debugging-pipe",
            "--remote-allow-origins",
        ]
        .contains(&n)
        {
            out.push(issue(
                &field,
                C::ForbiddenFlag,
                Error,
                format!("Flag {name} is not allowed: it would expose the browser debug port"),
            ));
        } else if ["--user-data-dir", "--headless", "--proxy-server"].contains(&n) {
            out.push(issue(
                &field,
                C::ForbiddenFlag,
                Error,
                format!("Flag {name} is set by Testlite. Use the profile setting instead"),
            ));
        } else if [
            "--disable-web-security",
            "--load-extension",
            "--disable-extensions-except",
            "--no-sandbox",
            "--ignore-certificate-errors",
            "--allow-running-insecure-content",
            "--disable-site-isolation-trials",
        ]
        .contains(&n)
        {
            out.push(issue(
                &field,
                C::RiskyFlag,
                Warning,
                format!(
                    "Flag {name} weakens browser security. Use it only on a machine you control"
                ),
            ));
        }
    }
    if let Some(px) = p.proxy.as_deref() {
        if let Some(m) = proxy_error(px) {
            out.push(issue("proxy", C::InvalidProxy, Error, m.into()));
        }
    }
    if let Some(d) = p.user_data_dir.as_deref() {
        let path = Path::new(d);
        if d.trim().is_empty()
            || !path.is_absolute()
            || path.components().any(|c| c == Component::ParentDir)
        {
            out.push(issue(
                "userDataDir",
                C::InvalidUserDataDir,
                Error,
                "Profile directory must be an absolute path".into(),
            ));
        } else {
            out.push(issue(
                "userDataDir",
                C::PersistentProfile,
                Warning,
                "A persistent profile keeps cookies and history. It is not portable and may hold secrets".into(),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::workspace::{Geolocation, Viewport};

    fn one(p: &Profile) -> ProfileIssue {
        let v = validate_profile(p);
        assert_eq!(v.len(), 1, "{v:?}");
        v.into_iter().next().unwrap()
    }
    fn check(p: &Profile, field: &str, code: ProfileIssueCode, sev: IssueSeverity, msg: &str) {
        assert_eq!(
            one(p),
            ProfileIssue {
                field: field.into(),
                code,
                severity: sev,
                message: msg.into()
            }
        );
    }
    fn flag(f: &str) -> Profile {
        Profile {
            flags: vec![f.into()],
            ..Default::default()
        }
    }
    fn proxy(s: &str) -> Profile {
        Profile {
            proxy: Some(s.into()),
            ..Default::default()
        }
    }
    use IssueSeverity::{Error, Warning};
    use ProfileIssueCode as C;

    #[test]
    fn empty_profile_is_clean() {
        assert!(validate_profile(&Profile::default()).is_empty());
    }

    #[test]
    fn browser() {
        let p = Profile {
            browser: Some("opera".into()),
            ..Default::default()
        };
        check(
            &p,
            "browser",
            C::UnsupportedBrowser,
            Error,
            "Browser \"opera\" is not supported yet. Use chrome, edge, firefox, or safari",
        );
        for b in ["chrome", "edge", "firefox", "safari"] {
            let p = Profile {
                browser: Some(b.into()),
                ..Default::default()
            };
            assert!(validate_profile(&p).is_empty(), "{b} should be supported");
        }
    }

    #[test]
    fn viewport_and_device() {
        for (w, h) in [(99, 600), (800, 10001)] {
            let p = Profile {
                viewport: Some(Viewport {
                    width: w,
                    height: h,
                }),
                ..Default::default()
            };
            check(
                &p,
                "viewport",
                C::InvalidViewport,
                Error,
                "Viewport must be between 100 and 10000 pixels",
            );
        }
        let p = Profile {
            device: Some("Nokia".into()),
            ..Default::default()
        };
        check(
            &p,
            "device",
            C::UnknownDevice,
            Error,
            "Unknown device \"Nokia\". Use one of: iPhone 14, Pixel 7, iPad Air, Galaxy S20",
        );
        let p = Profile {
            device: Some("Pixel 7".into()),
            viewport: Some(Viewport {
                width: 800,
                height: 600,
            }),
            ..Default::default()
        };
        check(
            &p,
            "device",
            C::DeviceOverridesViewport,
            Warning,
            "Device overrides the viewport",
        );
    }

    #[test]
    fn locale_and_timezone() {
        for l in [
            "",
            "e",
            "en_US",
            "en-",
            "en-U",
            "english",
            "en-US-abcdefghi",
        ] {
            let p = Profile {
                locale: Some(l.into()),
                ..Default::default()
            };
            check(
                &p,
                "locale",
                C::InvalidLocale,
                Error,
                "Locale must look like en-US",
            );
        }
        for l in ["en", "en-US", "id-ID", "zh-Hant-TW"] {
            let p = Profile {
                locale: Some(l.into()),
                ..Default::default()
            };
            assert!(validate_profile(&p).is_empty(), "{l}");
        }
        for t in ["", "Asia Jakarta", "Asia/Jakarta!", &"a".repeat(65)] {
            let p = Profile {
                timezone: Some(t.into()),
                ..Default::default()
            };
            check(
                &p,
                "timezone",
                C::InvalidTimezone,
                Error,
                "Timezone must look like Asia/Jakarta",
            );
        }
        let p = Profile {
            timezone: Some("Etc/GMT+7".into()),
            ..Default::default()
        };
        assert!(validate_profile(&p).is_empty());
    }

    #[test]
    fn geolocation() {
        for (la, lo) in [
            (91.0, 0.0),
            (0.0, -181.0),
            (f64::NAN, 0.0),
            (0.0, f64::INFINITY),
        ] {
            let p = Profile {
                geolocation: Some(Geolocation {
                    latitude: la,
                    longitude: lo,
                }),
                ..Default::default()
            };
            check(
                &p,
                "geolocation",
                C::InvalidGeolocation,
                Error,
                "Latitude must be between -90 and 90, longitude between -180 and 180",
            );
        }
        let p = Profile {
            geolocation: Some(Geolocation {
                latitude: -6.2,
                longitude: 106.8,
            }),
            ..Default::default()
        };
        assert!(validate_profile(&p).is_empty());
    }

    #[test]
    fn permissions() {
        let mut p = Profile::default();
        p.permissions.insert("usb".into(), "allow".into());
        check(
            &p,
            "permissions.usb",
            C::InvalidPermission,
            Error,
            "Unknown permission \"usb\". Use camera, microphone, notifications or clipboard",
        );
        let mut p = Profile::default();
        p.permissions.insert("camera".into(), "maybe".into());
        check(
            &p,
            "permissions.camera",
            C::InvalidPermission,
            Error,
            "Permission \"camera\" must be allow or deny",
        );
    }

    #[test]
    fn flags() {
        for f in ["", "-x", "x", "--a\nb", "--a\rb", "--a\0b"] {
            check(
                &flag(f),
                "flags[0]",
                C::InvalidFlag,
                Error,
                "Flag must start with -- and be one argument",
            );
        }
        check(
            &flag("--remote-debugging-address=0.0.0.0"),
            "flags[0]",
            C::ForbiddenFlag,
            Error,
            "Flag --remote-debugging-address is not allowed: it would expose the browser debug port",
        );
        check(
            &flag("--Remote-Allow-Origins=*"),
            "flags[0]",
            C::ForbiddenFlag,
            Error,
            "Flag --remote-allow-origins is not allowed: it would expose the browser debug port",
        );
        for f in ["--remote-debugging-port=1", "--remote-debugging-pipe"] {
            assert_eq!(one(&flag(f)).code, C::ForbiddenFlag);
        }
        check(
            &flag("--headless=new"),
            "flags[0]",
            C::ForbiddenFlag,
            Error,
            "Flag --headless is set by Testlite. Use the profile setting instead",
        );
        assert_eq!(one(&flag("--user-data-dir=x")).code, C::ForbiddenFlag);
        assert_eq!(one(&flag("--proxy-server=x")).code, C::ForbiddenFlag);
        check(
            &flag("--no-sandbox"),
            "flags[0]",
            C::RiskyFlag,
            Warning,
            "Flag --no-sandbox weakens browser security. Use it only on a machine you control",
        );
        for f in [
            "--disable-web-security",
            "--load-extension=x",
            "--disable-extensions-except=x",
            "--ignore-certificate-errors",
            "--allow-running-insecure-content",
            "--disable-site-isolation-trials",
        ] {
            assert_eq!(one(&flag(f)).code, C::RiskyFlag, "{f}");
        }
        let p = Profile {
            flags: vec!["--ok".into(), "bad".into()],
            ..Default::default()
        };
        assert_eq!(one(&p).field, "flags[1]");
    }

    #[test]
    fn proxy_rules() {
        for ok in [
            "http://p:8080",
            "https://p",
            "socks4://1.2.3.4:1080",
            "socks5://h:65535",
        ] {
            assert!(validate_profile(&proxy(ok)).is_empty(), "{ok}");
        }
        check(
            &proxy("http://user:pw@host:80"),
            "proxy",
            C::InvalidProxy,
            Error,
            "Proxy must not contain credentials",
        );
        for bad in [
            "",
            "host:80",
            "ftp://h:1",
            "http://",
            "http://h:0",
            "http://h:65536",
            "http://h:x",
            "http://h/p",
            "http://h :1",
            "http://h:",
        ] {
            check(
                &proxy(bad),
                "proxy",
                C::InvalidProxy,
                Error,
                "Proxy must look like http://host:port (http, https, socks4 or socks5)",
            );
        }
    }

    #[test]
    fn user_data_dir() {
        let abs = std::env::temp_dir().join("tl-profile");
        let p = Profile {
            user_data_dir: Some(abs.to_string_lossy().into()),
            ..Default::default()
        };
        check(&p, "userDataDir", C::PersistentProfile, Warning, "A persistent profile keeps cookies and history. It is not portable and may hold secrets");
        let dotdot = abs.join("..").join("x");
        for bad in ["", "  ", "rel/dir", &dotdot.to_string_lossy()] {
            let p = Profile {
                user_data_dir: Some(bad.into()),
                ..Default::default()
            };
            check(
                &p,
                "userDataDir",
                C::InvalidUserDataDir,
                Error,
                "Profile directory must be an absolute path",
            );
        }
    }

    #[test]
    fn names() {
        for ok in ["a", "My profile-1_x.y", &"a".repeat(64)] {
            assert!(validate_profile_name(ok).is_none(), "{ok}");
        }
        for bad in ["", "   ", "a/b", "é", &"a".repeat(65)] {
            let i = validate_profile_name(bad).unwrap();
            assert_eq!(i.field, "name");
            assert_eq!(i.code, C::InvalidName);
            assert_eq!(i.message, "Profile name must be 1-64 characters: letters, digits, space, dot, dash or underscore");
        }
    }

    #[test]
    fn full_valid_profile_only_warns_persistent() {
        let abs = std::env::temp_dir().join("tl-profile");
        let mut p = Profile {
            browser: Some("chrome".into()),
            headless: Some(true),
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
            flags: vec!["--mute-audio".into()],
            proxy: Some("http://p:8080".into()),
            user_data_dir: Some(abs.to_string_lossy().into()),
            ..Default::default()
        };
        p.permissions.insert("clipboard".into(), "deny".into());
        let v = validate_profile(&p);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].code, C::PersistentProfile);
        assert!(!has_errors(&v));
    }

    #[test]
    fn devices() {
        let mut names: Vec<_> = DEVICES.iter().map(|d| d.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), DEVICES.len());
        assert!(DEVICES.iter().all(|d| d.mobile));
        assert_eq!(device("Pixel 7").unwrap().width, 412);
        assert!(device("pixel 7").is_none());
        assert!(device("Pixel").is_none());
    }

    #[test]
    fn serialized_shape() {
        let v = serde_json::to_value(one(&flag("--no-sandbox"))).unwrap();
        assert_eq!(v["code"], "RISKY_FLAG");
        assert_eq!(v["severity"], "warning");
    }

    #[test]
    fn profile_key_order_and_legacy_extra() {
        let json = r#"{"userDataDir":"/x","proxy":"http://p:1","flags":["--a"],"permissions":{"camera":"deny"},
            "geolocation":{"latitude":1.0,"longitude":2.0},"timezone":"UTC","locale":"en","device":"Pixel 7",
            "viewport":{"width":800,"height":600},"headless":true,"browser":"edge","zzz":1}"#;
        let p: Profile = serde_json::from_str(json).unwrap();
        assert_eq!(p.device.as_deref(), Some("Pixel 7"));
        assert_eq!(
            p.geolocation,
            Some(Geolocation {
                latitude: 1.0,
                longitude: 2.0
            })
        );
        assert_eq!(p.proxy.as_deref(), Some("http://p:1"));
        assert_eq!(p.user_data_dir.as_deref(), Some("/x"));
        assert_eq!(p.extra.len(), 1);
        let v = serde_json::to_value(&p).unwrap();
        let keys: Vec<_> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "browser",
                "headless",
                "viewport",
                "device",
                "locale",
                "timezone",
                "geolocation",
                "permissions",
                "flags",
                "proxy",
                "userDataDir",
                "zzz"
            ]
        );
    }
}
