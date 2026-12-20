//! Test model (`tests/**/*.yml`). Field order = file key order.
use crate::ids::TestId;
use crate::options::AssertCheck;
use crate::workspace::Extra;
use serde::{Deserialize, Deserializer, Serialize};

pub const TEST_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ActionKind {
    Navigate,
    Click,
    DoubleClick,
    RightClick,
    Hover,
    Type,
    Clear,
    SelectOption,
    Check,
    Uncheck,
    PressKey,
    ScrollTo,
    UploadFile,
    SwitchFrame,
    SwitchTab,
    HandleDialog,
    WaitFor,
    Assert,
    StoreValue,
    Screenshot,
    RunTest,
    Pause,
    Widget,
    Script,
}

impl ActionKind {
    pub const ALL: [ActionKind; 24] = [
        Self::Navigate,
        Self::Click,
        Self::DoubleClick,
        Self::RightClick,
        Self::Hover,
        Self::Type,
        Self::Clear,
        Self::SelectOption,
        Self::Check,
        Self::Uncheck,
        Self::PressKey,
        Self::ScrollTo,
        Self::UploadFile,
        Self::SwitchFrame,
        Self::SwitchTab,
        Self::HandleDialog,
        Self::WaitFor,
        Self::Assert,
        Self::StoreValue,
        Self::Screenshot,
        Self::RunTest,
        Self::Pause,
        Self::Widget,
        Self::Script,
    ];

    /// Actions offered when adding a step (R2.2). `Widget` is E16, `Script` is Fase 4:
    /// both stay readable and writable.
    pub const EDITOR: [ActionKind; 22] = [
        Self::Navigate,
        Self::Click,
        Self::DoubleClick,
        Self::RightClick,
        Self::Hover,
        Self::Type,
        Self::Clear,
        Self::SelectOption,
        Self::Check,
        Self::Uncheck,
        Self::PressKey,
        Self::ScrollTo,
        Self::UploadFile,
        Self::SwitchFrame,
        Self::SwitchTab,
        Self::HandleDialog,
        Self::WaitFor,
        Self::Assert,
        Self::StoreValue,
        Self::Screenshot,
        Self::RunTest,
        Self::Pause,
    ];

    /// The camelCase name used in files.
    pub fn name(self) -> &'static str {
        match self {
            Self::Navigate => "navigate",
            Self::Click => "click",
            Self::DoubleClick => "doubleClick",
            Self::RightClick => "rightClick",
            Self::Hover => "hover",
            Self::Type => "type",
            Self::Clear => "clear",
            Self::SelectOption => "selectOption",
            Self::Check => "check",
            Self::Uncheck => "uncheck",
            Self::PressKey => "pressKey",
            Self::ScrollTo => "scrollTo",
            Self::UploadFile => "uploadFile",
            Self::SwitchFrame => "switchFrame",
            Self::SwitchTab => "switchTab",
            Self::HandleDialog => "handleDialog",
            Self::WaitFor => "waitFor",
            Self::Assert => "assert",
            Self::StoreValue => "storeValue",
            Self::Screenshot => "screenshot",
            Self::RunTest => "runTest",
            Self::Pause => "pause",
            Self::Widget => "widget",
            Self::Script => "script",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name() == s)
    }

    /// True when a step of this action is flagged if it has no target.
    pub fn requires_target(self) -> bool {
        matches!(
            self,
            Self::Click
                | Self::DoubleClick
                | Self::RightClick
                | Self::Hover
                | Self::Type
                | Self::Clear
                | Self::SelectOption
                | Self::Check
                | Self::Uncheck
                | Self::ScrollTo
                | Self::UploadFile
                | Self::Widget
        )
    }
}

// ponytail: locator kinds are typed in E06; here an opaque map keeps files round-tripping
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Locator {
    pub kind: String,
    #[serde(flatten, default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Target {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locators: Option<Vec<Locator>>,
    #[serde(flatten, default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub extra: Extra,
}

impl Target {
    /// True when the target names an element or lists at least one locator.
    pub fn is_set(&self) -> bool {
        self.element.is_some() || self.locators.as_ref().is_some_and(|l| !l.is_empty())
    }
}

fn default_true() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

// ponytail: an unquoted 007 loads as 7 (YAML 1.2 int); quote it
fn de_scalar_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    use serde::de::Error;
    match Option::<serde_json::Value>::deserialize(d)? {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) => Ok(Some(s)),
        Some(v @ (serde_json::Value::Number(_) | serde_json::Value::Bool(_))) => {
            Ok(Some(v.to_string()))
        }
        Some(_) => Err(D::Error::custom(
            "step value must be a string, number or boolean",
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub id: String,
    pub action: ActionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "de_scalar_string"
    )]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Extra>,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(flatten, default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub extra: Extra,
}

impl Step {
    pub fn option_str(&self, key: &str) -> Option<&str> {
        self.options.as_ref()?.get(key)?.as_str()
    }

    pub fn option_u32(&self, key: &str) -> Option<u32> {
        u32::try_from(self.options.as_ref()?.get(key)?.as_u64()?).ok()
    }

    pub fn option_f64(&self, key: &str) -> Option<f64> {
        self.options.as_ref()?.get(key)?.as_f64()
    }

    pub fn option_bool(&self, key: &str) -> Option<bool> {
        self.options.as_ref()?.get(key)?.as_bool()
    }

    /// True when the step needs a target; assert and waitFor depend on their options.
    pub fn needs_target(&self) -> bool {
        match self.action {
            ActionKind::Assert => self
                .option_str("check")
                .and_then(AssertCheck::from_name)
                .is_some_and(AssertCheck::needs_target),
            ActionKind::WaitFor => self.option_str("kind") == Some("element"),
            ActionKind::StoreValue => true,
            a => a.requires_target(),
        }
    }
    /// Table cell text of the target: `""`, the element name, or compact JSON.
    pub fn target_text(&self) -> String {
        match &self.target {
            None => String::new(),
            Some(Target {
                element: Some(e),
                locators: None,
                extra,
            }) if extra.is_empty() => e.clone(),
            Some(t) => serde_json::to_string(t).unwrap_or_default(),
        }
    }

    /// Table cell text of the options: `""` or compact JSON.
    pub fn options_text(&self) -> String {
        match &self.options {
            None => String::new(),
            Some(o) => serde_json::to_string(o).unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Param {
    pub name: String,
    #[serde(default, rename = "default", skip_serializing_if = "Option::is_none")]
    pub default_value: Option<String>,
    #[serde(flatten, default, skip_serializing_if = "serde_json::Map::is_empty")]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Test {
    pub schema_version: u32,
    pub id: TestId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retries: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Param>,
    #[serde(default)]
    pub steps: Vec<Step>,
    #[serde(flatten, default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub extra: Extra,
}

impl Test {
    pub fn new(id: TestId, name: String) -> Self {
        Self {
            schema_version: TEST_SCHEMA_VERSION,
            id,
            name,
            description: None,
            tags: Vec::new(),
            timeout_ms: None,
            retries: None,
            params: Vec::new(),
            steps: Vec::new(),
            extra: Extra::new(),
        }
    }

    pub fn meta(&self) -> TestMeta {
        TestMeta {
            name: self.name.clone(),
            description: self.description.clone(),
            tags: self.tags.clone(),
            timeout_ms: self.timeout_ms,
            retries: self.retries,
            params: self.params.clone(),
        }
    }

    pub fn set_meta(&mut self, m: TestMeta) {
        self.name = m.name;
        self.description = m.description;
        self.tags = m.tags;
        self.timeout_ms = m.timeout_ms;
        self.retries = m.retries;
        self.params = m.params;
    }
}

/// The editable header of a test (settings panel, R2.6/R2.7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TestMeta {
    pub name: String,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub timeout_ms: Option<u32>,
    pub retries: Option<u32>,
    pub params: Vec<Param>,
}

/// Probe of a test file before typed parsing; ignores other keys.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestHeader {
    pub schema_version: u32,
    #[serde(default)]
    pub id: Option<serde_json::Value>,
    #[serde(default)]
    pub name: Option<serde_json::Value>,
    #[serde(default)]
    pub tags: Option<serde_json::Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id() -> TestId {
        TestId::parse("01JF3QA1B2C3D4E5F6G7H8J9KM").unwrap()
    }

    fn step(v: serde_json::Value) -> Step {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn names_round_trip() {
        assert_eq!(ActionKind::ALL.len(), 24);
        for a in ActionKind::ALL {
            assert_eq!(serde_json::to_value(a).unwrap(), json!(a.name()));
            assert_eq!(ActionKind::from_name(a.name()), Some(a));
        }
        assert_eq!(ActionKind::DoubleClick.name(), "doubleClick");
        assert_eq!(ActionKind::from_name("DoubleClick"), None);
        assert_eq!(ActionKind::from_name(""), None);
    }

    #[test]
    fn editor_is_all_without_widget_and_script() {
        let expect: Vec<_> = ActionKind::ALL
            .into_iter()
            .filter(|a| !matches!(a, ActionKind::Widget | ActionKind::Script))
            .collect();
        assert_eq!(ActionKind::EDITOR.to_vec(), expect);
    }

    #[test]
    fn requires_target_set() {
        let n = ActionKind::ALL
            .into_iter()
            .filter(|a| a.requires_target())
            .count();
        assert_eq!(n, 12);
        assert!(ActionKind::Click.requires_target());
        assert!(ActionKind::Widget.requires_target());
        assert!(!ActionKind::Navigate.requires_target());
        assert!(!ActionKind::Assert.requires_target());
    }

    #[test]
    fn new_test_has_minimal_keys() {
        let v = serde_json::to_value(Test::new(id(), "Valid login".into())).unwrap();
        let keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["schemaVersion", "id", "name", "steps"]);
        assert_eq!(v["steps"], json!([]));
    }

    #[test]
    fn enabled_omitted_when_true_and_defaults_true() {
        let s = step(json!({"id":"s1","action":"click"}));
        assert!(s.enabled);
        assert!(serde_json::to_value(&s).unwrap().get("enabled").is_none());
        let s = step(json!({"id":"s1","action":"click","enabled":false}));
        assert!(!s.enabled);
        assert_eq!(serde_json::to_value(&s).unwrap()["enabled"], json!(false));
    }

    #[test]
    fn scalar_values_load_as_strings() {
        assert_eq!(
            step(json!({"id":"s","action":"type","value":5000}))
                .value
                .as_deref(),
            Some("5000")
        );
        assert_eq!(
            step(json!({"id":"s","action":"type","value":true}))
                .value
                .as_deref(),
            Some("true")
        );
        assert_eq!(
            step(json!({"id":"s","action":"type","value":null})).value,
            None
        );
        assert!(
            serde_json::from_value::<Step>(json!({"id":"s","action":"type","value":[1]})).is_err()
        );
    }

    #[test]
    fn unknown_keys_survive_in_step_target_locator() {
        let src = json!({"id":"s1","action":"click","zzz":1,
            "target":{"locators":[{"kind":"css","selector":"#a","weight":2}],"hint":"x"}});
        let s = step(src.clone());
        assert_eq!(serde_json::to_value(&s).unwrap(), src);
    }

    #[test]
    fn text_forms() {
        let s = step(json!({"id":"s","action":"click"}));
        assert_eq!(s.target_text(), "");
        assert_eq!(s.options_text(), "");
        let s = step(json!({"id":"s","action":"click","target":{"element":"login.user"}}));
        assert_eq!(s.target_text(), "login.user");
        let s = step(json!({"id":"s","action":"click",
            "target":{"locators":[{"kind":"css","selector":"#a"}]},"options":{"timeoutMs":20000}}));
        assert_eq!(
            s.target_text(),
            r##"{"locators":[{"kind":"css","selector":"#a"}]}"##
        );
        assert_eq!(s.options_text(), r#"{"timeoutMs":20000}"#);
    }

    #[test]
    fn meta_round_trip() {
        let mut t = Test::new(id(), "A".into());
        let mut m = t.meta();
        m.name = "B".into();
        m.tags = vec!["x".into()];
        m.timeout_ms = Some(5);
        m.params = vec![Param {
            name: "p".into(),
            default_value: Some("1".into()),
            extra: Default::default(),
        }];
        t.set_meta(m.clone());
        assert_eq!(t.meta(), m);
        let v = serde_json::to_value(&t).unwrap();
        assert_eq!(v["params"][0]["default"], json!("1"));
    }

    #[test]
    fn needs_target_table() {
        let mk = |a, o: &str| Step {
            id: "s".into(),
            action: a,
            target: None,
            value: None,
            options: serde_json::from_str(o).unwrap(),
            enabled: true,
            extra: Extra::new(),
        };
        assert!(mk(ActionKind::Assert, r#"{"check":"textEquals"}"#).needs_target());
        assert!(!mk(ActionKind::Assert, r#"{"check":"urlEquals"}"#).needs_target());
        assert!(mk(ActionKind::WaitFor, r#"{"kind":"element"}"#).needs_target());
        assert!(!mk(ActionKind::WaitFor, r#"{"kind":"time"}"#).needs_target());
        assert!(mk(ActionKind::StoreValue, "null").needs_target());
        assert!(mk(ActionKind::Click, "null").needs_target());
        assert!(!mk(ActionKind::Navigate, "null").needs_target());
        let s = mk(ActionKind::Click, r#"{"a":"x","n":7,"b":true,"big":-1}"#);
        assert_eq!(
            (s.option_str("a"), s.option_u32("n"), s.option_bool("b")),
            (Some("x"), Some(7), Some(true))
        );
        assert_eq!(s.option_u32("big"), None);
    }
}
