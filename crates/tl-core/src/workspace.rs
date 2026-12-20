//! Workspace manifest model (`testlite.workspace.yml`). Field order = file key order.
use crate::ids::WorkspaceId;
use crate::schema::WORKSPACE_SCHEMA_VERSION;
use serde::{Deserialize, Serialize};
use serde_json::Map;
use std::collections::{BTreeMap, BTreeSet};

/// Opaque carrier of unknown keys; preserved after the known keys.
pub type Extra = Map<String, serde_json::Value>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub schema_version: u32,
    pub id: WorkspaceId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub variables: BTreeMap<String, String>,
    /// Declared secret names (names only, never values; E08-S01).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub secrets: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub profiles: BTreeMap<String, Profile>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Extra,
}

impl Workspace {
    pub fn new(id: WorkspaceId, name: String) -> Self {
        Self {
            schema_version: WORKSPACE_SCHEMA_VERSION,
            id,
            name,
            settings: None,
            variables: BTreeMap::new(),
            secrets: BTreeSet::new(),
            profiles: BTreeMap::new(),
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Default `data-testid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_id_attribute: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator_order: Option<Vec<String>>,
    /// Default 10000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention: Option<Retention>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_environment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_profile: Option<String>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Retention {
    /// Default 50.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_runs: Option<u32>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Extra,
}

/// Browser launch profile. Field order = YAML key order.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    /// "chrome" | "edge"; kept as text so later browsers survive a round trip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<String>,
    /// `None` = headed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headless: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport: Option<Viewport>,
    /// Name from `profile::DEVICES`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geolocation: Option<Geolocation>,
    /// Keys camera|microphone|notifications|clipboard, values allow|deny.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub permissions: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    /// Absent = fresh temporary directory; a value = persistent, non-portable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_data_dir: Option<String>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Extra,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Geolocation {
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

/// Probe of a manifest before typed parsing; ignores other keys.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHeader {
    pub schema_version: u32,
    /// Lenient: a newer schema may change the shape of `id`/`name`; read-only open must still work.
    #[serde(default)]
    pub id: Option<serde_json::Value>,
    #[serde(default)]
    pub name: Option<serde_json::Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id() -> WorkspaceId {
        WorkspaceId::parse("01JF3Q8Y2K7M5N9R4T6V8W0XZB").unwrap()
    }

    #[test]
    fn new_has_minimal_keys() {
        let v = serde_json::to_value(Workspace::new(id(), "W".into())).unwrap();
        let keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["schemaVersion", "id", "name"]);
    }

    #[test]
    fn unknown_keys_preserved_after_known() {
        let src = json!({"schemaVersion":1,"id":"01JF3Q8Y2K7M5N9R4T6V8W0XZB","name":"W",
            "zzz":1,"settings":{"zoom":2,"timeoutMs":5}});
        let ws: Workspace = serde_json::from_value(src).unwrap();
        let v = serde_json::to_value(&ws).unwrap();
        let keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["schemaVersion", "id", "name", "settings", "zzz"]);
        let s: Vec<_> = v["settings"].as_object().unwrap().keys().cloned().collect();
        assert_eq!(s, ["timeoutMs", "zoom"]);
    }

    #[test]
    fn variables_sorted() {
        let mut ws = Workspace::new(id(), "W".into());
        ws.variables.insert("b".into(), "1".into());
        ws.variables.insert("a".into(), "2".into());
        let s = serde_json::to_string(&ws).unwrap();
        assert!(s.find("\"a\"").unwrap() < s.find("\"b\"").unwrap());
    }
}
