//! Best-effort Katalon Groovy script importer (E11-S02; OP-6 deferred real samples).
use serde_json::{json, Map, Value};

use crate::ids::TestId;
use crate::testcase::{ActionKind, Locator, Step, Target, Test};

use super::{slugify_name, ImportReport, UnmappedItem};

/// Documented table of supported Katalon `WebUI.*` keywords (published in `docs/user-guide/import-export.md`).
pub const KATALON_SUPPORTED_COMMANDS: &[(&str, &str)] = &[
    ("navigateToUrl", "navigate"),
    ("click", "click"),
    ("doubleClick", "doubleClick"),
    ("rightClick", "rightClick"),
    ("setText", "type"),
    ("setEncryptedText", "type (with {{secret_placeholder}})"),
    ("selectOptionByLabel", "selectOption"),
    ("selectOptionByValue", "selectOption"),
    ("check", "check"),
    ("uncheck", "uncheck"),
    ("sendKeys", "pressKey"),
    ("verifyElementPresent", "assert (exists)"),
    ("verifyElementNotPresent", "assert (notExists)"),
    ("verifyElementVisible", "assert (visible)"),
    ("verifyElementText", "assert (textEquals)"),
    ("waitForElementVisible", "waitFor (element)"),
    ("delay", "waitFor (time)"),
    ("scrollToElement", "scrollTo"),
    ("uploadFile", "uploadFile"),
    ("switchToFrame", "switchFrame"),
    ("switchToWindowIndex", "switchTab"),
];

fn unquote(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('\'') && t.ends_with('\'')) || (t.starts_with('"') && t.ends_with('"')))
    {
        return t[1..t.len() - 1].to_owned();
    }
    t.to_owned()
}

fn split_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for ch in raw.chars() {
        match quote {
            Some(q) => {
                cur.push(ch);
                if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '\'' | '"' => {
                    quote = Some(ch);
                    cur.push(ch);
                }
                '(' | '[' | '{' => {
                    depth += 1;
                    cur.push(ch);
                }
                ')' | ']' | '}' => {
                    depth -= 1;
                    cur.push(ch);
                }
                ',' if depth == 0 => {
                    out.push(cur.trim().to_owned());
                    cur.clear();
                }
                _ => cur.push(ch),
            },
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_owned());
    }
    out
}

fn target_from_katalon_arg(arg: &str) -> Option<Target> {
    let trimmed = arg.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Extract findTestObject('Page/Element') -> element key or css fallback
    if let Some(rest) = trimmed.strip_prefix("findTestObject(") {
        let inner = rest.trim_end_matches(')');
        let obj = unquote(inner);
        let key = obj.replace('/', ".");
        let mut extra = Map::new();
        extra.insert(
            "selector".into(),
            Value::String(format!("[data-katalon-object=\"{}\"]", key)),
        );
        return Some(Target {
            element: None,
            locators: Some(vec![Locator {
                kind: "css".into(),
                extra,
            }]),
            extra: Default::default(),
        });
    }
    let mut extra = Map::new();
    extra.insert("selector".into(), Value::String(unquote(trimmed)));
    Some(Target {
        element: None,
        locators: Some(vec![Locator {
            kind: "css".into(),
            extra,
        }]),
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

/// Best-effort line-oriented parser for Katalon Groovy test scripts (`WebUI.<keyword>(...)`).
/// Unrecognized `WebUI.*` calls are always recorded in `report.unmapped` rather than dropped.
pub fn parse_katalon_script(name: &str, src: &str) -> ImportReport {
    let test_name = if name.trim().is_empty() {
        "Katalon Imported Test".to_owned()
    } else {
        name.trim().to_owned()
    };
    let id = TestId::parse("01000000000000000000000001").unwrap_or_else(|_| unreachable!());
    let mut test = Test::new(id, test_name.clone());
    let mut report = ImportReport::default();
    let mut step_num = 0usize;

    for (line_idx, raw_line) in src.lines().enumerate() {
        let line = raw_line.trim();
        let Some(after_webui) = line.strip_prefix("WebUI.") else {
            continue;
        };
        let Some(open_paren) = after_webui.find('(') else {
            continue;
        };
        let cmd = after_webui[..open_paren].trim();
        let args_str = after_webui[open_paren + 1..]
            .trim()
            .trim_end_matches(';')
            .trim_end_matches(')');
        let args = split_args(args_str);
        let arg0 = args.first().map(String::as_str).unwrap_or("");
        let arg1 = args.get(1).map(String::as_str).unwrap_or("");

        let next_id = |n: &mut usize| {
            *n += 1;
            format!("s{}", *n)
        };

        let mapped: Option<Step> = match cmd {
            "navigateToUrl" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::Navigate,
                target: None,
                value: Some(unquote(arg0)),
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            "click" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::Click,
                target: target_from_katalon_arg(arg0),
                value: None,
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            "doubleClick" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::DoubleClick,
                target: target_from_katalon_arg(arg0),
                value: None,
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            "rightClick" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::RightClick,
                target: target_from_katalon_arg(arg0),
                value: None,
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            "setText" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::Type,
                target: target_from_katalon_arg(arg0),
                value: Some(unquote(arg1)),
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            "setEncryptedText" => {
                report.warnings.push(format!(
                    "Line {}: setEncryptedText replaced with {{{{secret_placeholder}}}} — bind a real secret in noj-test Secrets.",
                    line_idx + 1
                ));
                Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::Type,
                    target: target_from_katalon_arg(arg0),
                    value: Some("{{secret_placeholder}}".into()),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                })
            }
            "selectOptionByLabel" | "selectOptionByValue" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::SelectOption,
                target: target_from_katalon_arg(arg0),
                value: Some(unquote(arg1)),
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            "check" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::Check,
                target: target_from_katalon_arg(arg0),
                value: None,
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            "uncheck" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::Uncheck,
                target: target_from_katalon_arg(arg0),
                value: None,
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            "sendKeys" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::PressKey,
                target: target_from_katalon_arg(arg0),
                value: Some(unquote(arg1)),
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            "verifyElementPresent" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::Assert,
                target: target_from_katalon_arg(arg0),
                value: None,
                options: opts(&[("check", json!("exists"))]),
                enabled: true,
                extra: Default::default(),
            }),
            "verifyElementNotPresent" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::Assert,
                target: target_from_katalon_arg(arg0),
                value: None,
                options: opts(&[("check", json!("notExists"))]),
                enabled: true,
                extra: Default::default(),
            }),
            "verifyElementVisible" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::Assert,
                target: target_from_katalon_arg(arg0),
                value: None,
                options: opts(&[("check", json!("visible"))]),
                enabled: true,
                extra: Default::default(),
            }),
            "verifyElementText" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::Assert,
                target: target_from_katalon_arg(arg0),
                value: Some(unquote(arg1)),
                options: opts(&[("check", json!("textEquals"))]),
                enabled: true,
                extra: Default::default(),
            }),
            "scrollToElement" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::ScrollTo,
                target: target_from_katalon_arg(arg0),
                value: None,
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            "waitForElementVisible" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::WaitFor,
                target: target_from_katalon_arg(arg0),
                value: None,
                options: opts(&[("kind", json!("element"))]),
                enabled: true,
                extra: Default::default(),
            }),
            "delay" => {
                let secs: u64 = unquote(arg0).parse().unwrap_or(1);
                Some(Step {
                    id: next_id(&mut step_num),
                    action: ActionKind::WaitFor,
                    target: None,
                    value: Some((secs * 1000).to_string()),
                    options: opts(&[("kind", json!("time"))]),
                    enabled: true,
                    extra: Default::default(),
                })
            }
            "uploadFile" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::UploadFile,
                target: target_from_katalon_arg(arg0),
                value: Some(unquote(arg1)),
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            "switchToFrame" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::SwitchFrame,
                target: target_from_katalon_arg(arg0),
                value: None,
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            "switchToWindowIndex" => Some(Step {
                id: next_id(&mut step_num),
                action: ActionKind::SwitchTab,
                target: None,
                value: Some(unquote(arg0)),
                options: None,
                enabled: true,
                extra: Default::default(),
            }),
            _ => None,
        };

        match mapped {
            Some(step) => test.steps.push(step),
            None => report.unmapped.push(UnmappedItem {
                test_name: test_name.clone(),
                index: line_idx as u32,
                command: format!("WebUI.{cmd}"),
                target: arg0.to_owned(),
                reason: format!("Katalon keyword 'WebUI.{cmd}' is not in the supported table"),
            }),
        }
    }

    let rel = format!("tests/{}.yml", slugify_name(&test_name));
    report.tests.push((rel, test));
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_katalon_script_and_reports_unmapped_and_encrypted_secret() {
        let script = r#"
            WebUI.navigateToUrl('https://demo.local/login')
            WebUI.setText(findTestObject('Login/Email'), 'qa@demo.local')
            WebUI.setEncryptedText(findTestObject('Login/Password'), 'encryptedBlob==')
            WebUI.click(findTestObject('Login/Submit'))
            WebUI.verifyElementText(findTestObject('Home/Banner'), 'Welcome')
            WebUI.executeJavaScript('return 1', null)
            WebUI.scrollToElement(findTestObject('Home/Footer'), 10)
        "#;
        let rep = parse_katalon_script("Login Katalon", script);
        assert_eq!(rep.tests.len(), 1);
        assert_eq!(rep.tests[0].1.steps.len(), 6);
        assert_eq!(rep.tests[0].1.steps[5].action, ActionKind::ScrollTo);
        assert_eq!(
            rep.tests[0].1.steps[2].value.as_deref(),
            Some("{{secret_placeholder}}")
        );
        assert_eq!(rep.warnings.len(), 1);
        assert_eq!(rep.unmapped.len(), 1);
        assert_eq!(rep.unmapped[0].command, "WebUI.executeJavaScript");
    }
}
