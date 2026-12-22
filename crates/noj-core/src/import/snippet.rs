//! Lossy snippet exporters for Playwright TypeScript and Selenium Python (E11-S03).
use serde_json::Value;

use crate::ports::ElementSource;
use crate::testcase::{ActionKind, Locator, Step, Test};

use super::{locator_value, SkippedStep, SnippetExport};

fn first_locator(step: &Step, elements: &dyn ElementSource) -> Option<Locator> {
    let t = step.target.as_ref()?;
    if let Some(locs) = t.locators.as_ref().filter(|l| !l.is_empty()) {
        return Some(locs[0].clone());
    }
    t.element
        .as_deref()
        .and_then(|k| elements.locators(k))
        .and_then(|l| l.into_iter().next())
}

fn s(v: &Locator, k: &str) -> String {
    v.extra
        .get(k)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn js_str(raw: &str) -> String {
    serde_json::to_string(raw).unwrap_or_else(|_| "\"\"".into())
}

fn pw_locator(loc: &Locator) -> String {
    match loc.kind.as_str() {
        "testid" => format!("page.getByTestId({})", js_str(&s(loc, "value"))),
        "role" => {
            let role = s(loc, "role");
            let name = s(loc, "name");
            if name.is_empty() {
                format!("page.getByRole({})", js_str(&role))
            } else {
                format!(
                    "page.getByRole({}, {{ name: {} }})",
                    js_str(&role),
                    js_str(&name)
                )
            }
        }
        "label" => format!("page.getByLabel({})", js_str(&s(loc, "text"))),
        "placeholder" => format!("page.getByPlaceholder({})", js_str(&s(loc, "text"))),
        "text" => format!("page.getByText({})", js_str(&s(loc, "text"))),
        "xpath" => format!(
            "page.locator({})",
            js_str(&format!("xpath={}", locator_value(loc).unwrap_or_default()))
        ),
        _ => format!(
            "page.locator({})",
            js_str(locator_value(loc).unwrap_or_default())
        ),
    }
}

fn py_locator(loc: &Locator) -> String {
    match loc.kind.as_str() {
        "testid" => format!(
            "driver.find_element(By.CSS_SELECTOR, {})",
            js_str(&format!("[data-testid=\"{}\"]", s(loc, "value")))
        ),
        "xpath" => format!(
            "driver.find_element(By.XPATH, {})",
            js_str(locator_value(loc).unwrap_or_default())
        ),
        _ => {
            let sel = locator_value(loc)
                .or_else(|| {
                    loc.extra
                        .get("text")
                        .or_else(|| loc.extra.get("name"))
                        .and_then(Value::as_str)
                })
                .unwrap_or("*");
            format!("driver.find_element(By.CSS_SELECTOR, {})", js_str(sel))
        }
    }
}

/// Exports a noj-test test to a standalone, lossy Playwright TypeScript snippet.
pub fn export_playwright_ts(test: &Test, elements: &dyn ElementSource) -> SnippetExport {
    let mut lines = vec![
        "// LOSSY EXPORT from noj-test — review locators, secrets, and skipped steps before running."
            .to_owned(),
        "import { test, expect } from '@playwright/test';".to_owned(),
        String::new(),
        format!("test({}, async ({{ page }}) => {{", js_str(&test.name)),
    ];
    let mut skipped = Vec::new();

    for step in test.steps.iter().filter(|st| st.enabled) {
        let val = step.value.as_deref().unwrap_or("");
        let loc = first_locator(step, elements);
        match step.action {
            ActionKind::Navigate => {
                lines.push(format!("  await page.goto({});", js_str(val)));
            }
            ActionKind::Click => {
                if let Some(l) = loc {
                    lines.push(format!("  await {}.click();", pw_locator(&l)));
                }
            }
            ActionKind::DoubleClick => {
                if let Some(l) = loc {
                    lines.push(format!("  await {}.dblclick();", pw_locator(&l)));
                }
            }
            ActionKind::RightClick => {
                if let Some(l) = loc {
                    lines.push(format!(
                        "  await {}.click({{ button: 'right' }});",
                        pw_locator(&l)
                    ));
                }
            }
            ActionKind::Hover => {
                if let Some(l) = loc {
                    lines.push(format!("  await {}.hover();", pw_locator(&l)));
                }
            }
            ActionKind::Type => {
                if let Some(l) = loc {
                    lines.push(format!("  await {}.fill({});", pw_locator(&l), js_str(val)));
                }
            }
            ActionKind::Clear => {
                if let Some(l) = loc {
                    lines.push(format!("  await {}.clear();", pw_locator(&l)));
                }
            }
            ActionKind::SelectOption => {
                if let Some(l) = loc {
                    lines.push(format!(
                        "  await {}.selectOption({});",
                        pw_locator(&l),
                        js_str(val)
                    ));
                }
            }
            ActionKind::Check => {
                if let Some(l) = loc {
                    lines.push(format!("  await {}.check();", pw_locator(&l)));
                }
            }
            ActionKind::Uncheck => {
                if let Some(l) = loc {
                    lines.push(format!("  await {}.uncheck();", pw_locator(&l)));
                }
            }
            ActionKind::PressKey => {
                lines.push(format!("  await page.keyboard.press({});", js_str(val)));
            }
            ActionKind::ScrollTo => {
                if let Some(l) = loc {
                    lines.push(format!(
                        "  await {}.scrollIntoViewIfNeeded();",
                        pw_locator(&l)
                    ));
                }
            }
            ActionKind::UploadFile => {
                if let Some(l) = loc {
                    lines.push(format!(
                        "  await {}.setInputFiles({});",
                        pw_locator(&l),
                        js_str(val)
                    ));
                }
            }
            ActionKind::Assert => {
                let check = step.option_str("check").unwrap_or("visible");
                match check {
                    "urlEquals" => {
                        lines.push(format!("  await expect(page).toHaveURL({});", js_str(val)));
                    }
                    "titleEquals" => {
                        lines.push(format!(
                            "  await expect(page).toHaveTitle({});",
                            js_str(val)
                        ));
                    }
                    "textEquals" => {
                        if let Some(l) = loc {
                            lines.push(format!(
                                "  await expect({}).toHaveText({});",
                                pw_locator(&l),
                                js_str(val)
                            ));
                        }
                    }
                    "textContains" => {
                        if let Some(l) = loc {
                            lines.push(format!(
                                "  await expect({}).toContainText({});",
                                pw_locator(&l),
                                js_str(val)
                            ));
                        }
                    }
                    "visible" | "exists" => {
                        if let Some(l) = loc {
                            lines
                                .push(format!("  await expect({}).toBeVisible();", pw_locator(&l)));
                        }
                    }
                    other => {
                        skipped.push(SkippedStep {
                            step_id: step.id.clone(),
                            action: format!("assert:{other}"),
                            reason: "Assertion check requires manual Playwright translation".into(),
                        });
                        lines.push(format!(
                            "  // TODO: translate assert ({other}) for step {}",
                            step.id
                        ));
                    }
                }
            }
            ActionKind::Screenshot => {
                lines.push("  await page.screenshot({ path: 'screenshot.png' });".into());
            }
            ActionKind::Widget | ActionKind::Script | ActionKind::Pause => {
                skipped.push(SkippedStep {
                    step_id: step.id.clone(),
                    action: step.action.name().to_owned(),
                    reason: format!(
                        "Action '{}' is noj-test-specific and skipped in snippet export",
                        step.action.name()
                    ),
                });
                lines.push(format!(
                    "  // SKIPPED ({}): {}",
                    step.id,
                    step.action.name()
                ));
            }
            other => {
                skipped.push(SkippedStep {
                    step_id: step.id.clone(),
                    action: other.name().to_owned(),
                    reason: "Step requires manual translation".into(),
                });
                lines.push(format!("  // TODO ({}): {}", step.id, other.name()));
            }
        }
    }
    lines.push("});".to_owned());

    SnippetExport {
        language: "playwright-ts".into(),
        code: lines.join("\n"),
        lossy: true,
        skipped_steps: skipped,
    }
}

/// Exports a noj-test test to a standalone, lossy Selenium Python snippet.
pub fn export_selenium_py(test: &Test, elements: &dyn ElementSource) -> SnippetExport {
    let mut lines = vec![
        "# LOSSY EXPORT from noj-test — review locators, secrets, and skipped steps before running."
            .to_owned(),
        "from selenium import webdriver".to_owned(),
        "from selenium.webdriver.common.by import By".to_owned(),
        String::new(),
        "driver = webdriver.Chrome()".to_owned(),
        "try:".to_owned(),
    ];
    let mut skipped = Vec::new();

    for step in test.steps.iter().filter(|st| st.enabled) {
        let val = step.value.as_deref().unwrap_or("");
        let loc = first_locator(step, elements);
        match step.action {
            ActionKind::Navigate => {
                lines.push(format!("    driver.get({})", js_str(val)));
            }
            ActionKind::Click => {
                if let Some(l) = loc {
                    lines.push(format!("    {}.click()", py_locator(&l)));
                }
            }
            ActionKind::Type => {
                if let Some(l) = loc {
                    lines.push(format!("    {}.send_keys({})", py_locator(&l), js_str(val)));
                }
            }
            ActionKind::Clear => {
                if let Some(l) = loc {
                    lines.push(format!("    {}.clear()", py_locator(&l)));
                }
            }
            ActionKind::Assert => {
                let check = step.option_str("check").unwrap_or("visible");
                match check {
                    "urlEquals" => {
                        lines.push(format!("    assert driver.current_url == {}", js_str(val)));
                    }
                    "titleEquals" => {
                        lines.push(format!("    assert driver.title == {}", js_str(val)));
                    }
                    "textEquals" => {
                        if let Some(l) = loc {
                            lines.push(format!(
                                "    assert {}.text == {}",
                                py_locator(&l),
                                js_str(val)
                            ));
                        }
                    }
                    other => {
                        skipped.push(SkippedStep {
                            step_id: step.id.clone(),
                            action: format!("assert:{other}"),
                            reason: "Assertion check requires manual Selenium translation".into(),
                        });
                        lines.push(format!(
                            "    # TODO: translate assert ({other}) for step {}",
                            step.id
                        ));
                    }
                }
            }
            ActionKind::Screenshot => {
                lines.push("    driver.save_screenshot('screenshot.png')".into());
            }
            ActionKind::Widget | ActionKind::Script | ActionKind::Pause => {
                skipped.push(SkippedStep {
                    step_id: step.id.clone(),
                    action: step.action.name().to_owned(),
                    reason: format!(
                        "Action '{}' is noj-test-specific and skipped in snippet export",
                        step.action.name()
                    ),
                });
                lines.push(format!(
                    "    # SKIPPED ({}): {}",
                    step.id,
                    step.action.name()
                ));
            }
            other => {
                skipped.push(SkippedStep {
                    step_id: step.id.clone(),
                    action: other.name().to_owned(),
                    reason: "Step requires manual translation".into(),
                });
                lines.push(format!("    # TODO ({}): {}", step.id, other.name()));
            }
        }
    }
    lines.push("finally:".to_owned());
    lines.push("    driver.quit()".to_owned());

    SnippetExport {
        language: "selenium-py".into(),
        code: lines.join("\n"),
        lossy: true,
        skipped_steps: skipped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::TestId;
    use crate::testcase::Target;

    struct NoEl;
    impl ElementSource for NoEl {
        fn locators(&self, _: &str) -> Option<Vec<Locator>> {
            None
        }
    }

    #[test]
    fn exports_lossy_playwright_and_selenium_with_skipped_steps() {
        let mut t = Test::new(
            TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap(),
            "Demo".into(),
        );
        let mut extra = serde_json::Map::new();
        extra.insert("value".into(), Value::String("submit-btn".into()));
        t.steps = vec![
            Step {
                id: "s1".into(),
                action: ActionKind::Navigate,
                target: None,
                value: Some("https://demo.local".into()),
                options: None,
                enabled: true,
                extra: Default::default(),
            },
            Step {
                id: "s2".into(),
                action: ActionKind::Click,
                target: Some(Target {
                    element: None,
                    locators: Some(vec![Locator {
                        kind: "testid".into(),
                        extra,
                    }]),
                    extra: Default::default(),
                }),
                value: None,
                options: None,
                enabled: true,
                extra: Default::default(),
            },
            Step {
                id: "s3".into(),
                action: ActionKind::Pause,
                target: None,
                value: Some("Solve captcha".into()),
                options: None,
                enabled: true,
                extra: Default::default(),
            },
        ];
        let pw = export_playwright_ts(&t, &NoEl);
        assert!(pw.lossy);
        assert!(pw.code.contains("LOSSY EXPORT"));
        assert!(pw.code.contains("page.getByTestId(\"submit-btn\").click()"));
        assert_eq!(pw.skipped_steps.len(), 1);
        assert_eq!(pw.skipped_steps[0].step_id, "s3");

        let py = export_selenium_py(&t, &NoEl);
        assert!(py.lossy);
        assert!(py.code.contains("LOSSY EXPORT"));
        assert!(py.code.contains("driver.get(\"https://demo.local\")"));
        assert_eq!(py.skipped_steps.len(), 1);
    }
}
