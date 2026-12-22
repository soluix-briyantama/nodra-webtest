//! Live validation of a test (missing targets, unknown variables, `runTest` callees)
//! and call-cycle detection. Pure: the store fills the context.
use crate::locator::fragile_reasons;
use crate::options::{AssertCheck, WaitKind};
use crate::testcase::{ActionKind, Step, Test};
use crate::vars::placeholders;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum IssueCode {
    MissingTarget,
    UnknownVariable,
    UnknownTest,
    UnknownArgument,
    FixedWait,
    InvalidOption,
    UnknownElement,
    FragileLocator,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ValidationIssue {
    pub step_id: Option<String>,
    pub code: IssueCode,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Callee {
    Missing,
    Unreadable,
    Params(Vec<String>),
}

#[derive(Debug, Clone, Default)]
pub struct ValidationContext {
    /// `None` skips the unknown-variable check.
    pub variables: Option<BTreeSet<String>>,
    /// `None` skips the unknown-element check.
    pub elements: Option<BTreeSet<String>>,
    /// Keyed by callee path exactly as written in the step `value`.
    pub callees: BTreeMap<String, Callee>,
}

fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(f) if f.is_ascii_alphabetic() || f == '_')
        && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn leaves<'a>(v: &'a serde_json::Value, out: &mut Vec<&'a str>) {
    match v {
        serde_json::Value::String(s) => out.push(s),
        serde_json::Value::Array(a) => a.iter().for_each(|x| leaves(x, out)),
        serde_json::Value::Object(m) => m.values().for_each(|x| leaves(x, out)),
        _ => {}
    }
}

fn step_names(step: &Step) -> Vec<String> {
    let mut texts: Vec<String> = Vec::new();
    if let Some(v) = &step.value {
        texts.push(v.clone());
    }
    if let Some(t) = &step.target {
        if let Some(e) = &t.element {
            texts.push(e.clone());
        }
        if let Some(l) = &t.locators {
            let vals: Vec<_> = l
                .iter()
                .filter_map(|x| serde_json::to_value(x).ok())
                .collect();
            let mut found = Vec::new();
            vals.iter().for_each(|v| leaves(v, &mut found));
            texts.extend(found.into_iter().map(str::to_owned));
        }
    }
    if let Some(a) = step.options.as_ref().and_then(|o| o.get("args")) {
        let mut found = Vec::new();
        leaves(a, &mut found);
        texts.extend(found.into_iter().map(str::to_owned));
    }
    let mut names: Vec<String> = Vec::new();
    for t in &texts {
        for n in placeholders(t) {
            if !names.iter().any(|x| x == n) {
                names.push(n.to_owned());
            }
        }
    }
    names
}

fn issue(step: &Step, code: IssueCode, message: String) -> ValidationIssue {
    ValidationIssue {
        step_id: Some(step.id.clone()),
        code,
        message,
    }
}

fn option_issues(step: &Step, issues: &mut Vec<ValidationIssue>) {
    match step.action {
        // `download` is run by the step executor, not by `AssertCheck`.
        ActionKind::Assert
            if step.option_str("check") != Some("download")
                && step
                    .option_str("check")
                    .and_then(AssertCheck::from_name)
                    .is_none() =>
        {
            let names: Vec<_> = AssertCheck::ALL.iter().map(|c| c.name()).collect();
            issues.push(issue(
                step,
                IssueCode::InvalidOption,
                format!("Assert needs options.check, one of: {}", names.join(", ")),
            ));
        }
        ActionKind::WaitFor => match step.option_str("kind").and_then(WaitKind::from_name) {
            None => {
                let names: Vec<_> = WaitKind::ALL.iter().map(|c| c.name()).collect();
                issues.push(issue(
                    step,
                    IssueCode::InvalidOption,
                    format!("Wait for needs options.kind, one of: {}", names.join(", ")),
                ));
            }
            Some(WaitKind::Time) => issues.push(issue(
                step,
                IssueCode::FixedWait,
                "Fixed wait. Prefer waiting for an element or URL".into(),
            )),
            Some(_) => {}
        },
        _ => {}
    }
}

pub fn validate_test(test: &Test, ctx: &ValidationContext) -> Vec<ValidationIssue> {
    let mut known: BTreeSet<String> = test.params.iter().map(|p| p.name.clone()).collect();
    let mut issues = Vec::new();
    for step in test.steps.iter().filter(|s| s.enabled) {
        if step.needs_target() {
            let ok = step.target.as_ref().is_some_and(|t| {
                t.element.is_some() || t.locators.as_ref().is_some_and(|l| !l.is_empty())
            });
            if !ok {
                issues.push(issue(
                    step,
                    IssueCode::MissingTarget,
                    "Missing target. Enter an element name or a locator list".into(),
                ));
            }
        }
        if let Some(vars) = &ctx.variables {
            for n in step_names(step) {
                if !n.starts_with('$') && !vars.contains(&n) && !known.contains(&n) {
                    issues.push(issue(
                        step,
                        IssueCode::UnknownVariable,
                        format!("Unknown variable {{{{{n}}}}}. Define it in the environment"),
                    ));
                }
            }
        }
        if let Some(target) = &step.target {
            if let (Some(known_els), Some(el_key)) = (&ctx.elements, &target.element) {
                if !el_key.contains("{{") && !known_els.contains(el_key) {
                    issues.push(issue(
                        step,
                        IssueCode::UnknownElement,
                        format!("Unknown element \"{el_key}\". Add it to elements/ or pick an existing element"),
                    ));
                }
            }
            if let Some(locs) = &target.locators {
                for loc in locs {
                    let reasons = fragile_reasons(loc);
                    if !reasons.is_empty() {
                        let desc: Vec<_> = reasons.iter().map(|r| r.description()).collect();
                        issues.push(issue(
                            step,
                            IssueCode::FragileLocator,
                            format!("Fragile {} locator: {}", loc.kind, desc.join("; ")),
                        ));
                    }
                }
            }
        }
        option_issues(step, &mut issues);
        if step.action == ActionKind::RunTest {
            let v = step.value.as_deref().unwrap_or("").trim();
            if v.is_empty() {
                issues.push(issue(
                    step,
                    IssueCode::UnknownTest,
                    "Missing test to run. Enter the path of a test".into(),
                ));
            } else if !v.contains("{{") {
                match ctx.callees.get(v) {
                    Some(Callee::Missing) => issues.push(issue(
                        step,
                        IssueCode::UnknownTest,
                        format!("Unknown test \"{v}\". Use the path of an existing test, relative to tests/ and without .yml"),
                    )),
                    Some(Callee::Params(names)) => {
                        if let Some(args) =
                            step.options.as_ref().and_then(|o| o.get("args")).and_then(|a| a.as_object())
                        {
                            for k in args.keys().filter(|k| !names.contains(k)) {
                                issues.push(issue(
                                    step,
                                    IssueCode::UnknownArgument,
                                    format!("Unknown argument \"{k}\" for test \"{v}\". Declare it as a parameter of that test"),
                                ));
                            }
                        }
                    }
                    Some(Callee::Unreadable) | None => {}
                }
            }
        }
        if step.action == ActionKind::StoreValue {
            let n = step.value.as_deref().unwrap_or("").trim();
            if n.is_empty() {
                issues.push(issue(
                    step,
                    IssueCode::InvalidOption,
                    "storeValue requires a variable name in value".into(),
                ));
            } else if is_ident(n) {
                known.insert(n.to_owned());
            } else {
                issues.push(issue(
                    step,
                    IssueCode::InvalidOption,
                    format!("storeValue variable name \"{n}\" must be an identifier"),
                ));
            }
        }
    }
    issues
}

/// Trimmed values of enabled `runTest` steps, first occurrence only.
pub fn callee_paths(test: &Test) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in test
        .steps
        .iter()
        .filter(|s| s.enabled && s.action == ActionKind::RunTest)
    {
        let v = s.value.as_deref().unwrap_or("").trim();
        if !v.is_empty() && !out.iter().any(|x| x == v) {
            out.push(v.to_owned());
        }
    }
    out
}

/// DFS from `start`; returns the path to the first repeated node, inclusive.
pub fn find_cycle(graph: &BTreeMap<String, Vec<String>>, start: &str) -> Option<Vec<String>> {
    fn go<'a>(
        g: &'a BTreeMap<String, Vec<String>>,
        n: &'a str,
        path: &mut Vec<&'a str>,
        done: &mut BTreeSet<&'a str>,
    ) -> bool {
        path.push(n);
        for c in g.get(n).into_iter().flatten() {
            if path.contains(&c.as_str()) {
                path.push(c);
                return true;
            }
            if !done.contains(c.as_str()) && go(g, c, path, done) {
                return true;
            }
        }
        path.pop();
        done.insert(n);
        false
    }
    let mut path = Vec::new();
    go(graph, start, &mut path, &mut BTreeSet::new())
        .then(|| path.into_iter().map(str::to_owned).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::TestId;
    use crate::testcase::{Locator, Param, Target};
    use crate::workspace::Extra;

    fn step(id: &str, action: ActionKind, value: Option<&str>) -> Step {
        Step {
            id: id.into(),
            action,
            target: None,
            value: value.map(str::to_owned),
            options: None,
            enabled: true,
            extra: Extra::new(),
        }
    }
    fn test(steps: Vec<Step>) -> Test {
        let mut t = Test::new(
            TestId::parse("01JF3QA1B2C3D4E5F6G7H8J9KM").unwrap(),
            "t".into(),
        );
        t.steps = steps;
        t
    }
    fn vars(v: &[&str]) -> ValidationContext {
        ValidationContext {
            variables: Some(v.iter().map(|s| s.to_string()).collect()),
            elements: None,
            callees: BTreeMap::new(),
        }
    }
    fn opts(json: &str) -> Option<Extra> {
        serde_json::from_str(json).unwrap()
    }
    fn codes(i: &[ValidationIssue]) -> Vec<IssueCode> {
        i.iter().map(|x| x.code).collect()
    }

    #[test]
    fn missing_target_click_not_navigate() {
        let t = test(vec![
            step("s1", ActionKind::Click, None),
            step("s2", ActionKind::Navigate, None),
        ]);
        let i = validate_test(&t, &vars(&[]));
        assert_eq!(i.len(), 1);
        assert_eq!(i[0].step_id.as_deref(), Some("s1"));
        assert_eq!(
            i[0].message,
            "Missing target. Enter an element name or a locator list"
        );
        let mut s = step("s3", ActionKind::Click, None);
        s.target = Some(Target {
            element: None,
            locators: Some(vec![]),
            extra: Extra::new(),
        });
        assert_eq!(
            codes(&validate_test(&test(vec![s]), &vars(&[]))),
            [IssueCode::MissingTarget]
        );
    }

    #[test]
    fn unknown_variable_message_and_known_sources() {
        let t = test(vec![step("s1", ActionKind::Type, Some("a {{menuWait}} b"))]);
        let i = validate_test(&t, &vars(&[]));
        let u: Vec<_> = i
            .iter()
            .filter(|x| x.code == IssueCode::UnknownVariable)
            .collect();
        assert_eq!(u.len(), 1);
        assert_eq!(
            u[0].message,
            "Unknown variable {{menuWait}}. Define it in the environment"
        );
        assert_eq!(u[0].step_id.as_deref(), Some("s1"));

        let mut t = test(vec![
            step(
                "s1",
                ActionKind::Navigate,
                Some("{{$uuid}} {{ p }} {{later}}"),
            ),
            {
                let mut s = step("s2", ActionKind::StoreValue, Some("later"));
                s.target = Some(Target {
                    element: Some("e".into()),
                    locators: None,
                    extra: Extra::new(),
                });
                s
            },
            step("s3", ActionKind::Navigate, Some("{{later}} {{ws}}")),
            step("s4", ActionKind::Navigate, Some("{{unclosed")),
        ]);
        t.params.push(Param {
            name: "p".into(),
            default_value: None,
            extra: Default::default(),
        });
        let i = validate_test(&t, &vars(&["ws"]));
        // `later` is unknown at s1 (defined only afterwards), known at s3
        assert_eq!(i.len(), 1);
        assert_eq!(i[0].step_id.as_deref(), Some("s1"));
        assert!(i[0].message.contains("{{later}}"));
    }

    #[test]
    fn dedup_per_step_and_scan_locators_and_args() {
        let mut s = step("s1", ActionKind::Click, Some("{{x}}{{x}}"));
        s.target = Some(Target {
            element: None,
            locators: Some(vec![Locator {
                kind: "css".into(),
                extra: serde_json::from_str(r##"{"selector":"#{{y}}","n":{"deep":["{{z}}"]}}"##)
                    .unwrap(),
            }]),
            extra: Extra::new(),
        });
        s.options = opts(r#"{"args":{"a":"{{w}}"},"other":"{{ignored}}"}"#);
        let i = validate_test(&test(vec![s]), &vars(&[]));
        let names: Vec<_> = i.iter().map(|x| x.message.clone()).collect();
        assert_eq!(
            names,
            [
                "Unknown variable {{x}}. Define it in the environment",
                "Unknown variable {{y}}. Define it in the environment",
                "Unknown variable {{z}}. Define it in the environment",
                "Unknown variable {{w}}. Define it in the environment",
            ]
        );
    }

    #[test]
    fn disabled_ignored_and_none_skips() {
        let mut a = step("s1", ActionKind::Click, Some("{{x}}"));
        a.enabled = false;
        let mut d = step("s2", ActionKind::StoreValue, Some("v"));
        d.enabled = false;
        let b = step("s3", ActionKind::Navigate, Some("{{v}}"));
        let i = validate_test(&test(vec![a, d, b.clone()]), &vars(&[]));
        assert_eq!(i.len(), 1);
        assert_eq!(i[0].step_id.as_deref(), Some("s3"));
        assert!(validate_test(&test(vec![b]), &ValidationContext::default()).is_empty());
    }

    fn run(v: Option<&str>, o: Option<Extra>) -> Test {
        let mut s = step("s1", ActionKind::RunTest, v);
        s.options = o;
        test(vec![s])
    }
    fn ctx_with(c: Callee) -> ValidationContext {
        let mut x = vars(&["q"]);
        x.callees.insert("login".into(), c);
        x
    }

    #[test]
    fn run_test_rules() {
        let i = validate_test(&run(None, None), &vars(&[]));
        assert_eq!(i[0].code, IssueCode::UnknownTest);
        assert_eq!(
            i[0].message,
            "Missing test to run. Enter the path of a test"
        );

        let i = validate_test(&run(Some("login"), None), &ctx_with(Callee::Missing));
        assert_eq!(
            i[0].message,
            "Unknown test \"login\". Use the path of an existing test, relative to tests/ and without .yml"
        );
        assert!(validate_test(&run(Some("login"), None), &ctx_with(Callee::Unreadable)).is_empty());
        assert!(validate_test(&run(Some("{{t}}"), None), &vars(&["t"])).is_empty());

        let o = opts(r#"{"args":{"user":"u","bad":"b"}}"#);
        let i = validate_test(
            &run(Some("login"), o),
            &ctx_with(Callee::Params(vec!["user".into()])),
        );
        assert_eq!(i.len(), 1);
        assert_eq!(i[0].code, IssueCode::UnknownArgument);
        assert_eq!(
            i[0].message,
            "Unknown argument \"bad\" for test \"login\". Declare it as a parameter of that test"
        );
    }

    #[test]
    fn callee_paths_enabled_trimmed_deduped() {
        let mut off = step("s4", ActionKind::RunTest, Some("c"));
        off.enabled = false;
        let t = test(vec![
            step("s1", ActionKind::RunTest, Some(" b ")),
            step("s2", ActionKind::RunTest, Some("b")),
            step("s3", ActionKind::RunTest, Some("  ")),
            off,
            step("s5", ActionKind::Click, Some("x")),
            step("s6", ActionKind::RunTest, Some("a")),
        ]);
        assert_eq!(callee_paths(&t), ["b", "a"]);
    }

    fn g(edges: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
        edges
            .iter()
            .map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect()))
            .collect()
    }

    #[test]
    fn cycles() {
        assert_eq!(find_cycle(&g(&[("a", &["b"]), ("b", &[])]), "a"), None);
        assert_eq!(
            find_cycle(&g(&[("a", &["b"]), ("b", &["a"])]), "a").unwrap(),
            ["a", "b", "a"]
        );
        assert_eq!(find_cycle(&g(&[("a", &["a"])]), "a").unwrap(), ["a", "a"]);
        assert_eq!(
            find_cycle(&g(&[("a", &["b"]), ("b", &["c"]), ("c", &["b"])]), "a").unwrap(),
            ["a", "b", "c", "b"]
        );
        // diamond is not a cycle
        assert_eq!(
            find_cycle(&g(&[("a", &["b", "c"]), ("b", &["d"]), ("c", &["d"])]), "a"),
            None
        );
    }

    #[test]
    fn random_graphs() {
        let mut x: u64 = 0x2545F4914F6CDD1D;
        let mut next = move |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        for _ in 0..50 {
            let n = 2 + next(7);
            let mut graph = BTreeMap::new();
            for i in 0..n {
                let e: Vec<String> = (0..next(3)).map(|_| format!("n{}", next(n))).collect();
                graph.insert(format!("n{i}"), e);
            }
            if let Some(p) = find_cycle(&graph, "n0") {
                assert_eq!(p[0], "n0");
                let last = p.last().unwrap();
                assert!(p[..p.len() - 1].contains(last));
                for w in p.windows(2) {
                    assert!(graph[&w[0]].contains(&w[1]));
                }
            }
        }
    }

    #[test]
    fn option_rules_and_order() {
        let mut a = step("s1", ActionKind::Assert, None);
        let i = validate_test(&test(vec![a.clone()]), &vars(&[]));
        assert_eq!(codes(&i), [IssueCode::InvalidOption]);
        assert_eq!(i[0].message, "Assert needs options.check, one of: exists, notExists, visible, hidden, enabled, disabled, textEquals, textContains, valueEquals, attributeEquals, checked, count, urlEquals, urlMatches, titleEquals, titleContains, noConsoleErrors, screenshotMatches");
        a.options = opts(r#"{"check":"urlEquals"}"#);
        assert!(validate_test(&test(vec![a.clone()]), &vars(&[])).is_empty());
        a.options = opts(r#"{"check":"textEquals"}"#);
        assert_eq!(
            codes(&validate_test(&test(vec![a]), &vars(&[]))),
            [IssueCode::MissingTarget]
        );

        let mut w = step("s2", ActionKind::WaitFor, Some("{{x}}"));
        let i = validate_test(&test(vec![w.clone()]), &vars(&[]));
        assert_eq!(
            codes(&i),
            [IssueCode::UnknownVariable, IssueCode::InvalidOption]
        );
        assert_eq!(
            i[1].message,
            "Wait for needs options.kind, one of: element, url, networkIdle, time"
        );
        w.options = opts(r#"{"kind":"time"}"#);
        w.value = Some("500".into());
        let i = validate_test(&test(vec![w.clone()]), &vars(&[]));
        assert_eq!(codes(&i), [IssueCode::FixedWait]);
        assert_eq!(
            i[0].message,
            "Fixed wait. Prefer waiting for an element or URL"
        );
        w.options = opts(r#"{"kind":"element"}"#);
        w.value = None;
        assert_eq!(
            codes(&validate_test(&test(vec![w]), &vars(&[]))),
            [IssueCode::MissingTarget]
        );
    }
}
