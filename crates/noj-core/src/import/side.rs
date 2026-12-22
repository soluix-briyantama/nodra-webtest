//! Selenium IDE `.side` JSON importer (E11-S01).
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::ids::TestId;
use crate::testcase::{ActionKind, Locator, Step, Target, Test};

use super::{slugify_name, ImportError, ImportReport, UnmappedItem};

#[derive(Deserialize)]
struct SideFile {
    #[serde(default)]
    url: String,
    #[serde(default)]
    tests: Vec<SideTest>,
}

#[derive(Deserialize)]
struct SideTest {
    #[serde(default)]
    name: String,
    #[serde(default)]
    commands: Vec<SideCommand>,
}

#[derive(Deserialize)]
struct SideCommand {
    #[serde(default)]
    command: String,
    #[serde(default)]
    target: String,
    #[serde(default)]
    value: String,
}

fn parse_side_target(raw: &str) -> Option<Target> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    let loc = if let Some(id) = t.strip_prefix("id=") {
        let mut extra = Map::new();
        extra.insert("value".into(), Value::String(format!("#{id}")));
        Locator {
            kind: "css".into(),
            extra,
        }
    } else if let Some(css) = t.strip_prefix("css=") {
        let mut extra = Map::new();
        extra.insert("value".into(), Value::String(css.to_owned()));
        Locator {
            kind: "css".into(),
            extra,
        }
    } else if let Some(xp) = t.strip_prefix("xpath=") {
        let mut extra = Map::new();
        extra.insert("value".into(), Value::String(xp.to_owned()));
        Locator {
            kind: "xpath".into(),
            extra,
        }
    } else if let Some(link) = t.strip_prefix("linkText=") {
        let mut extra = Map::new();
        extra.insert("role".into(), Value::String("link".into()));
        extra.insert("name".into(), Value::String(link.to_owned()));
        extra.insert("exact".into(), Value::Bool(true));
        Locator {
            kind: "role".into(),
            extra,
        }
    } else if let Some(name) = t.strip_prefix("name=") {
        let mut extra = Map::new();
        extra.insert(
            "value".into(),
            Value::String(format!("[name=\"{}\"]", name.replace('"', "\\\""))),
        );
        Locator {
            kind: "css".into(),
            extra,
        }
    } else if t.starts_with("//") || t.starts_with(".//") {
        let mut extra = Map::new();
        extra.insert("value".into(), Value::String(t.to_owned()));
        Locator {
            kind: "xpath".into(),
            extra,
        }
    } else {
        let mut extra = Map::new();
        extra.insert("value".into(), Value::String(t.to_owned()));
        Locator {
            kind: "css".into(),
            extra,
        }
    };
    Some(Target {
        element: None,
        locators: Some(vec![loc]),
        extra: Default::default(),
    })
}

fn opts(pairs: &[(&str, Value)]) -> Option<Map<String, Value>> {
    let mut m = Map::new();
    for (k, v) in pairs {
        m.insert((*k).to_owned(), v.clone());
    }
    Some(m)
}

fn resolve_url(base: &str, target: &str) -> String {
    if target.starts_with("http://") || target.starts_with("https://") || base.is_empty() {
        target.to_owned()
    } else {
        format!(
            "{}/{}",
            base.trim_end_matches('/'),
            target.trim_start_matches('/')
        )
    }
}

fn make_placeholder_id(idx: usize) -> Result<TestId, ImportError> {
    // Deterministic valid Crockford base32 26-char ULID; store replaces with fresh ULID on commit if needed.
    const ALPH: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut s = String::from("010000000000000000000000");
    let hi = ALPH[(idx / 32) % 32] as char;
    let lo = ALPH[idx % 32] as char;
    s.push(hi);
    s.push(lo);
    TestId::parse(&s).map_err(|e| ImportError::Parse(e.to_string()))
}

/// Parses a Selenium IDE `.side` JSON document into noj-test tests and reports every unmapped command.
pub fn parse_side_json(src: &str) -> Result<ImportReport, ImportError> {
    let side: SideFile =
        serde_json::from_str(src).map_err(|e| ImportError::Parse(e.to_string()))?;
    if side.tests.is_empty() {
        return Err(ImportError::Empty);
    }

    let mut report = ImportReport::default();
    for (t_idx, st) in side.tests.into_iter().enumerate() {
        let name = if st.name.trim().is_empty() {
            format!("Imported Test {}", t_idx + 1)
        } else {
            st.name.trim().to_owned()
        };
        let mut test = Test::new(make_placeholder_id(t_idx)?, name.clone());
        let mut step_num = 0usize;

        for (c_idx, cmd) in st.commands.into_iter().enumerate() {
            let c = cmd.command.trim();
            if c.is_empty() || c.starts_with("//") {
                continue;
            }
            let next_id = |n: &mut usize| {
                *n += 1;
                format!("s{}", *n)
            };
            let mapped: Option<Step> = match c {
                "open" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::Navigate,
                    target: None,
                    value: Some(resolve_url(&side.url, cmd.target.trim())),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                }),
                "click" | "clickAt" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::Click,
                    target: parse_side_target(&cmd.target),
                    value: None,
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                }),
                "doubleClick" | "doubleClickAt" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::DoubleClick,
                    target: parse_side_target(&cmd.target),
                    value: None,
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                }),
                "mouseOver" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::Hover,
                    target: parse_side_target(&cmd.target),
                    value: None,
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                }),
                "type" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::Type,
                    target: parse_side_target(&cmd.target),
                    value: Some(cmd.value),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                }),
                "sendKeys" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::PressKey,
                    target: parse_side_target(&cmd.target),
                    value: Some(
                        cmd.value
                            .replace("${KEY_ENTER}", "Enter")
                            .replace("${KEY_TAB}", "Tab")
                            .replace("${KEY_ESC}", "Escape"),
                    ),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                }),
                "select" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::SelectOption,
                    target: parse_side_target(&cmd.target),
                    value: Some(
                        cmd.value
                            .strip_prefix("label=")
                            .or_else(|| cmd.value.strip_prefix("value="))
                            .unwrap_or(&cmd.value)
                            .to_owned(),
                    ),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                }),
                "check" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::Check,
                    target: parse_side_target(&cmd.target),
                    value: None,
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                }),
                "uncheck" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::Uncheck,
                    target: parse_side_target(&cmd.target),
                    value: None,
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                }),
                "assertText" | "verifyText" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::Assert,
                    target: parse_side_target(&cmd.target),
                    value: Some(cmd.value),
                    options: opts(&[("check", json!("textEquals"))]),
                    enabled: true,
                    extra: Default::default(),
                }),
                "assertValue" | "verifyValue" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::Assert,
                    target: parse_side_target(&cmd.target),
                    value: Some(cmd.value),
                    options: opts(&[("check", json!("valueEquals"))]),
                    enabled: true,
                    extra: Default::default(),
                }),
                "assertTitle" | "verifyTitle" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::Assert,
                    target: None,
                    value: Some(cmd.target.clone()),
                    options: opts(&[("check", json!("titleEquals"))]),
                    enabled: true,
                    extra: Default::default(),
                }),
                "assertElementPresent" | "verifyElementPresent" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::Assert,
                    target: parse_side_target(&cmd.target),
                    value: None,
                    options: opts(&[("check", json!("exists"))]),
                    enabled: true,
                    extra: Default::default(),
                }),
                "assertElementNotPresent" | "verifyElementNotPresent" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::Assert,
                    target: parse_side_target(&cmd.target),
                    value: None,
                    options: opts(&[("check", json!("notExists"))]),
                    enabled: true,
                    extra: Default::default(),
                }),
                "waitForElementVisible" | "waitForElementPresent" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::WaitFor,
                    target: parse_side_target(&cmd.target),
                    value: None,
                    options: opts(&[("kind", json!("element"))]),
                    enabled: true,
                    extra: Default::default(),
                }),
                "pause" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::WaitFor,
                    target: None,
                    value: Some(cmd.target.clone()),
                    options: opts(&[("kind", json!("time"))]),
                    enabled: true,
                    extra: Default::default(),
                }),
                "storeText" | "storeValue" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::StoreValue,
                    target: parse_side_target(&cmd.target),
                    value: Some(cmd.value),
                    options: opts(&[(
                        "from",
                        json!(if c == "storeValue" { "value" } else { "text" }),
                    )]),
                    enabled: true,
                    extra: Default::default(),
                }),
                "selectFrame" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::SwitchFrame,
                    target: None,
                    value: Some(cmd.target.clone()),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                }),
                "selectWindow" => Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::SwitchTab,
                    target: None,
                    value: Some(cmd.target.clone()),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                }),
                _ => None,
            };

            match mapped {
                Some(step) => test.steps.push(step),
                None => report.unmapped.push(UnmappedItem {
                    test_name: name.clone(),
                    index: c_idx as u32,
                    command: c.to_owned(),
                    target: cmd.target,
                    reason: format!("Selenium IDE command '{c}' has no automatic mapping"),
                }),
            }
        }

        let stem = slugify_name(&name);
        let mut rel = format!("tests/{stem}.yml");
        let mut n = 2;
        while report.tests.iter().any(|(r, _)| *r == rel) {
            rel = format!("tests/{stem}-{n}.yml");
            n += 1;
        }
        report.tests.push((rel, test));
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedupes_slugs_and_writes_value_key() {
        let side = r#"{"tests":[
            {"name":"ログイン","commands":[{"command":"click","target":"id=a","value":""}]},
            {"name":"ログアウト","commands":[{"command":"click","target":"xpath=//b","value":""}]}
        ]}"#;
        let rep = parse_side_json(side).unwrap();
        let rels: Vec<&str> = rep.tests.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            rels,
            ["tests/imported-test.yml", "tests/imported-test-2.yml"]
        );
        for ((_, test), want) in rep.tests.iter().zip(["#a", "//b"]) {
            let target = test.steps[0].target.as_ref().unwrap();
            let loc = &target.locators.as_ref().unwrap()[0];
            assert_eq!(loc.extra.get("value").and_then(Value::as_str), Some(want));
        }
    }

    #[test]
    fn parses_side_commands_and_reports_unmapped() {
        let side = r#"{
            "url": "https://demo.local",
            "tests": [{
                "name": "Login Flow",
                "commands": [
                    { "command": "open", "target": "/login", "value": "" },
                    { "command": "type", "target": "id=email", "value": "qa@demo.local" },
                    { "command": "click", "target": "css=button.submit", "value": "" },
                    { "command": "assertText", "target": "xpath=//h1", "value": "Welcome" },
                    { "command": "runScript", "target": "window.foo()", "value": "" }
                ]
            }]
        }"#;
        let rep = parse_side_json(side).unwrap();
        assert_eq!(rep.tests.len(), 1);
        assert_eq!(rep.tests[0].0, "tests/login-flow.yml");
        assert_eq!(rep.tests[0].1.steps.len(), 4);
        assert_eq!(rep.tests[0].1.steps[0].action, ActionKind::Navigate);
        assert_eq!(
            rep.tests[0].1.steps[0].value.as_deref(),
            Some("https://demo.local/login")
        );
        assert_eq!(rep.unmapped.len(), 1);
        assert_eq!(rep.unmapped[0].command, "runScript");
    }
}
