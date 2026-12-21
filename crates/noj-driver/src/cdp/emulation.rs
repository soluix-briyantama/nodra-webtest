//! Profile emulation: the CDP calls that make a page look like the profile says.
//! This module only builds the calls; the driver sends them.

use noj_core::profile::device;
use noj_core::Profile;
use serde_json::{json, Value};

/// Device metrics override of a page.
#[derive(Debug, Clone, PartialEq)]
pub struct Metrics {
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub mobile: bool,
    pub touch: bool,
}

/// What a profile asks of the browser beyond launch flags.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Emulation {
    pub metrics: Option<Metrics>,
    pub locale: Option<String>,
    pub timezone: Option<String>,
    pub geolocation: Option<(f64, f64)>,
    /// `(CDP permission descriptor name, granted)`.
    pub permissions: Vec<(String, bool)>,
}

impl Emulation {
    /// Attach mode: nothing is emulated.
    pub fn none() -> Self {
        Self::default()
    }

    pub fn from_profile(p: &Profile) -> Self {
        let metrics = match p.device.as_deref().and_then(device) {
            Some(d) => Some(Metrics {
                width: d.width,
                height: d.height,
                scale_factor: d.scale_factor,
                mobile: d.mobile,
                touch: true,
            }),
            None => p.viewport.as_ref().map(|v| Metrics {
                width: v.width,
                height: v.height,
                scale_factor: 1.0,
                mobile: false,
                touch: false,
            }),
        };
        let mut permissions = Vec::new();
        for (key, value) in &p.permissions {
            let granted = value == "allow";
            let names: &[&str] = match key.as_str() {
                "camera" => &["camera"],
                "microphone" => &["microphone"],
                "notifications" => &["notifications"],
                "clipboard" => &["clipboard-read", "clipboard-write"],
                _ => &[],
            };
            permissions.extend(names.iter().map(|n| ((*n).to_owned(), granted)));
        }
        let geolocation = p.geolocation.map(|g| (g.latitude, g.longitude));
        if geolocation.is_some() {
            permissions.push(("geolocation".to_owned(), true));
        }
        Self {
            metrics,
            locale: p.locale.clone(),
            timezone: p.timezone.clone(),
            geolocation,
            permissions,
        }
    }

    /// Calls for every page session, in order, only the parts that are set.
    pub(crate) fn page_calls(&self) -> Vec<(&'static str, Value)> {
        let mut c = Vec::new();
        if let Some(m) = &self.metrics {
            c.push((
                "Emulation.setDeviceMetricsOverride",
                json!({"width": m.width, "height": m.height,
                       "deviceScaleFactor": m.scale_factor, "mobile": m.mobile}),
            ));
            if m.touch {
                c.push((
                    "Emulation.setTouchEmulationEnabled",
                    json!({"enabled": true, "maxTouchPoints": 5}),
                ));
            }
        }
        if let Some(l) = &self.locale {
            c.push(("Emulation.setLocaleOverride", json!({"locale": l})));
        }
        if let Some(t) = &self.timezone {
            c.push(("Emulation.setTimezoneOverride", json!({"timezoneId": t})));
        }
        if let Some((lat, lon)) = self.geolocation {
            c.push((
                "Emulation.setGeolocationOverride",
                json!({"latitude": lat, "longitude": lon, "accuracy": 1.0}),
            ));
        }
        c
    }

    /// Calls once per connection on the browser session.
    pub(crate) fn browser_calls(&self) -> Vec<(&'static str, Value)> {
        self.permissions
            .iter()
            .map(|(name, granted)| {
                (
                    "Browser.setPermission",
                    json!({"permission": {"name": name},
                           "setting": if *granted { "granted" } else { "denied" }}),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use noj_core::{Geolocation, Viewport};

    #[test]
    fn empty_profile_is_none() {
        assert_eq!(
            Emulation::from_profile(&Profile::default()),
            Emulation::none()
        );
    }

    #[test]
    fn device_beats_viewport_and_sets_touch() {
        let p = Profile {
            device: Some("Pixel 7".into()),
            viewport: Some(Viewport {
                width: 800,
                height: 600,
            }),
            ..Profile::default()
        };
        let m = Emulation::from_profile(&p).metrics.unwrap();
        assert_eq!((m.width, m.height, m.scale_factor), (412, 915, 2.625));
        assert!(m.mobile && m.touch);
    }

    #[test]
    fn viewport_alone() {
        let p = Profile {
            viewport: Some(Viewport {
                width: 800,
                height: 600,
            }),
            ..Profile::default()
        };
        let e = Emulation::from_profile(&p);
        assert_eq!(
            e.metrics,
            Some(Metrics {
                width: 800,
                height: 600,
                scale_factor: 1.0,
                mobile: false,
                touch: false
            })
        );
        let calls = e.page_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "Emulation.setDeviceMetricsOverride");
    }

    #[test]
    fn geolocation_grant_comes_last() {
        let mut p = Profile {
            geolocation: Some(Geolocation {
                latitude: -6.2,
                longitude: 106.8,
            }),
            ..Profile::default()
        };
        p.permissions.insert("notifications".into(), "deny".into());
        let e = Emulation::from_profile(&p);
        assert_eq!(e.geolocation, Some((-6.2, 106.8)));
        assert_eq!(
            e.permissions,
            vec![
                ("notifications".to_owned(), false),
                ("geolocation".to_owned(), true)
            ]
        );
    }

    #[test]
    fn clipboard_deny_is_two_entries() {
        let mut p = Profile::default();
        p.permissions.insert("clipboard".into(), "deny".into());
        assert_eq!(
            Emulation::from_profile(&p).permissions,
            vec![
                ("clipboard-read".to_owned(), false),
                ("clipboard-write".to_owned(), false)
            ]
        );
    }
}
