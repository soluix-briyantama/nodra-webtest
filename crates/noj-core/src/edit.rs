//! Edit commands on a [`Test`]: pure, invertible (R2.3, ADR-0012).
use crate::testcase::{ActionKind, Step, Target, Test, TestMeta};
use crate::workspace::Extra;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum StepField {
    Action,
    Target,
    Value,
    Options,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum EditCommand {
    AddStep {
        after: Option<String>,
        action: ActionKind,
    },
    DuplicateStep {
        id: String,
    },
    DeleteStep {
        id: String,
    },
    MoveStep {
        id: String,
        to: u32,
    },
    SetEnabled {
        id: String,
        enabled: bool,
    },
    SetStepField {
        id: String,
        field: StepField,
        text: String,
    },
    SetMeta {
        meta: TestMeta,
    },
    /// Produced only as undo/redo.
    InsertStep {
        index: u32,
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        step: Step,
    },
    /// Produced only as undo/redo.
    ReplaceStep {
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        step: Step,
    },
}

/// Result of a successful command: the inverse, the repeat, and a UI label.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Applied {
    pub undo: EditCommand,
    pub redo: EditCommand,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("step not found: {0}")]
    StepNotFound(String),
    #[error("duplicate step id: {0}")]
    DuplicateId(String),
    #[error("index out of range: {0}")]
    OutOfRange(u32),
    #[error("{0}")]
    Invalid(String),
}

/// `"s"` + (highest `s<digits>` id + 1).
// ponytail: ids are not stored monotonic; add a file counter if history must never confuse reused ids
pub fn next_step_id(test: &Test) -> String {
    let max = test
        .steps
        .iter()
        .filter_map(|s| {
            let d = s.id.strip_prefix('s')?;
            if d.is_empty() || !d.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            d.parse::<u32>().ok().map(u64::from)
        })
        .max()
        .unwrap_or(0);
    // An ignored (non-u32) id such as `s4294967296` may equal `max + 1`: skip taken ids.
    let mut n = max + 1;
    while test.steps.iter().any(|s| s.id == format!("s{n}")) {
        n += 1;
    }
    format!("s{n}")
}

const MAX_TEXT_BYTES: usize = 65_536;

fn index_of(test: &Test, id: &str) -> Result<usize, EditError> {
    test.steps
        .iter()
        .position(|s| s.id == id)
        .ok_or_else(|| EditError::StepNotFound(id.to_owned()))
}

fn applied(undo: EditCommand, redo: EditCommand, label: &str) -> Applied {
    Applied {
        undo,
        redo,
        label: label.to_owned(),
    }
}

/// Inserts `step` at `at` (caller checked bounds and id uniqueness).
fn insert(test: &mut Test, at: usize, step: Step, label: &str) -> Applied {
    let id = step.id.clone();
    test.steps.insert(at, step.clone());
    applied(
        EditCommand::DeleteStep { id },
        EditCommand::InsertStep {
            index: at as u32,
            step,
        },
        label,
    )
}

/// Applies `cmd`; on error `test` is unchanged.
pub fn apply(test: &mut Test, cmd: &EditCommand) -> Result<Applied, EditError> {
    match cmd {
        EditCommand::AddStep { after, action } => {
            let at = match after {
                Some(id) => index_of(test, id)? + 1,
                None => test.steps.len(),
            };
            let step = Step {
                id: next_step_id(test),
                action: *action,
                target: None,
                value: None,
                options: None,
                enabled: true,
                extra: Extra::new(),
            };
            Ok(insert(test, at, step, "Add step"))
        }
        EditCommand::DuplicateStep { id } => {
            let i = index_of(test, id)?;
            let mut step = test.steps[i].clone();
            step.id = next_step_id(test);
            Ok(insert(test, i + 1, step, "Duplicate step"))
        }
        EditCommand::DeleteStep { id } => {
            let i = index_of(test, id)?;
            let step = test.steps.remove(i);
            Ok(applied(
                EditCommand::InsertStep {
                    index: i as u32,
                    step,
                },
                cmd.clone(),
                "Delete step",
            ))
        }
        EditCommand::MoveStep { id, to } => {
            let i = index_of(test, id)?;
            if *to as usize >= test.steps.len() {
                return Err(EditError::OutOfRange(*to));
            }
            if *to as usize == i {
                return Err(EditError::Invalid("step is already there".into()));
            }
            let step = test.steps.remove(i);
            test.steps.insert(*to as usize, step);
            Ok(applied(
                EditCommand::MoveStep {
                    id: id.clone(),
                    to: i as u32,
                },
                cmd.clone(),
                "Move step",
            ))
        }
        EditCommand::SetEnabled { id, enabled } => {
            let i = index_of(test, id)?;
            let old = test.steps[i].enabled;
            test.steps[i].enabled = *enabled;
            let set = |enabled| EditCommand::SetEnabled {
                id: id.clone(),
                enabled,
            };
            let label = if *enabled {
                "Enable step"
            } else {
                "Disable step"
            };
            Ok(applied(set(old), set(*enabled), label))
        }
        EditCommand::SetStepField { id, field, text } => {
            let i = index_of(test, id)?;
            if !matches!(field, StepField::Action) && text.len() > MAX_TEXT_BYTES {
                return Err(EditError::Invalid(format!(
                    "text is too long (max {MAX_TEXT_BYTES} bytes)"
                )));
            }
            let old = test.steps[i].clone();
            let mut new = old.clone();
            let label = match field {
                StepField::Action => {
                    new.action = ActionKind::from_name(text.trim()).ok_or_else(|| {
                        EditError::Invalid(format!("unknown action {:?}", text.trim()))
                    })?;
                    "Edit action"
                }
                StepField::Target => {
                    new.target = parse_target(text)?;
                    "Edit target"
                }
                StepField::Value => {
                    new.value = if text.is_empty() {
                        None
                    } else {
                        Some(text.clone())
                    };
                    "Edit value"
                }
                StepField::Options => {
                    new.options = parse_options(text)?;
                    "Edit options"
                }
            };
            test.steps[i] = new.clone();
            Ok(applied(
                EditCommand::ReplaceStep { step: old },
                EditCommand::ReplaceStep { step: new },
                label,
            ))
        }
        EditCommand::SetMeta { meta } => {
            let new = normalize_meta(meta)?;
            let old = test.meta();
            test.set_meta(new.clone());
            Ok(applied(
                EditCommand::SetMeta { meta: old },
                EditCommand::SetMeta { meta: new },
                "Edit test settings",
            ))
        }
        EditCommand::InsertStep { index, step } => {
            if *index as usize > test.steps.len() {
                return Err(EditError::OutOfRange(*index));
            }
            if test.steps.iter().any(|s| s.id == step.id) {
                return Err(EditError::DuplicateId(step.id.clone()));
            }
            Ok(insert(test, *index as usize, step.clone(), "Insert step"))
        }
        EditCommand::ReplaceStep { step } => {
            let i = index_of(test, &step.id)?;
            let old = std::mem::replace(&mut test.steps[i], step.clone());
            Ok(applied(
                EditCommand::ReplaceStep { step: old },
                cmd.clone(),
                "Edit step",
            ))
        }
    }
}

fn parse_target(text: &str) -> Result<Option<Target>, EditError> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    if !t.starts_with('{') {
        return Ok(Some(Target {
            element: Some(t.to_owned()),
            ..Target::default()
        }));
    }
    let bad =
        || EditError::Invalid("target must be an element name or {\"locators\": [...]}".into());
    let target: Target = serde_json::from_str(t).map_err(|_| bad())?;
    let has_locators = target.locators.as_ref().is_some_and(|l| !l.is_empty());
    if target.element.is_some() == has_locators {
        return Err(bad());
    }
    Ok(Some(target))
}

fn parse_options(text: &str) -> Result<Option<Extra>, EditError> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    serde_json::from_str::<Extra>(t).map(Some).map_err(|_| {
        EditError::Invalid(
            "options must be a JSON object, for example {\"timeoutMs\": 20000}".into(),
        )
    })
}

fn normalize_meta(m: &TestMeta) -> Result<TestMeta, EditError> {
    let bad = |s: &str| Err(EditError::Invalid(s.to_owned()));
    let name = m.name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return bad("name must be 1 to 200 characters");
    }
    if m.timeout_ms.is_some_and(|t| !(1..=3_600_000).contains(&t)) {
        return bad("timeout must be between 1 and 3600000 ms");
    }
    if m.retries.is_some_and(|r| r > 10) {
        return bad("retries must be between 0 and 10");
    }
    if m.description
        .as_ref()
        .is_some_and(|d| d.chars().count() > 10_000)
    {
        return bad("description must be at most 10000 characters");
    }
    if m.tags.len() > 100 || m.tags.iter().any(|t| t.chars().count() > 100) {
        return bad("tags: at most 100 tags of at most 100 characters each");
    }
    if m.params.len() > 100 {
        return bad("params: at most 100 parameters");
    }
    let mut tags: Vec<String> = Vec::new();
    for t in m.tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        if !tags.iter().any(|x| x == t) {
            tags.push(t.to_owned());
        }
    }
    for (i, p) in m.params.iter().enumerate() {
        let mut c = p.name.chars();
        let ok = c
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && c.all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !ok {
            return Err(EditError::Invalid(format!(
                "params: name {:?} must match [A-Za-z_][A-Za-z0-9_]*",
                p.name
            )));
        }
        if m.params[..i].iter().any(|q| q.name == p.name) {
            return Err(EditError::Invalid(format!(
                "params: duplicate name {:?}",
                p.name
            )));
        }
    }
    Ok(TestMeta {
        name: name.to_owned(),
        tags,
        ..m.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::TestId;
    use crate::testcase::Param;

    fn base(n: usize) -> Test {
        let id = TestId::parse("01JF3QA1B2C3D4E5F6G7H8J9KM").unwrap();
        let mut t = Test::new(id, "T".into());
        for _ in 0..n {
            let a = EditCommand::AddStep {
                after: None,
                action: ActionKind::Click,
            };
            apply(&mut t, &a).unwrap();
        }
        t
    }

    fn ids(t: &Test) -> Vec<&str> {
        t.steps.iter().map(|s| s.id.as_str()).collect()
    }

    /// apply cmd, then undo restores, then redo reproduces.
    fn roundtrip(t: &Test, cmd: EditCommand) -> Test {
        let mut w = t.clone();
        let a = apply(&mut w, &cmd).unwrap();
        let changed = w.clone();
        apply(&mut w, &a.undo).unwrap();
        assert_eq!(&w, t, "undo of {cmd:?}");
        apply(&mut w, &a.redo).unwrap();
        assert_eq!(w, changed, "redo of {cmd:?}");
        changed
    }

    fn err_unchanged(t: &Test, cmd: EditCommand) -> EditError {
        let mut w = t.clone();
        let e = apply(&mut w, &cmd).unwrap_err();
        assert_eq!(&w, t);
        e
    }

    fn set(id: &str, field: StepField, text: &str) -> EditCommand {
        EditCommand::SetStepField {
            id: id.into(),
            field,
            text: text.into(),
        }
    }

    #[test]
    fn add_step() {
        let t = base(2);
        let c = roundtrip(
            &t,
            EditCommand::AddStep {
                after: Some("s1".into()),
                action: ActionKind::Navigate,
            },
        );
        assert_eq!(ids(&c), ["s1", "s3", "s2"]);
        assert_eq!(c.steps[1].action, ActionKind::Navigate);
        assert_eq!(
            err_unchanged(
                &t,
                EditCommand::AddStep {
                    after: Some("zz".into()),
                    action: ActionKind::Click
                }
            ),
            EditError::StepNotFound("zz".into())
        );
        let mut w = t.clone();
        let a = apply(
            &mut w,
            &EditCommand::AddStep {
                after: None,
                action: ActionKind::Click,
            },
        )
        .unwrap();
        assert_eq!(ids(&w), ["s1", "s2", "s3"]);
        assert_eq!(a.label, "Add step");
    }

    #[test]
    fn duplicate_delete_move_enable() {
        let t = base(3);
        let c = roundtrip(&t, EditCommand::DuplicateStep { id: "s2".into() });
        assert_eq!(ids(&c), ["s1", "s2", "s4", "s3"]);
        let c = roundtrip(&t, EditCommand::DeleteStep { id: "s2".into() });
        assert_eq!(ids(&c), ["s1", "s3"]);
        let c = roundtrip(
            &t,
            EditCommand::MoveStep {
                id: "s1".into(),
                to: 2,
            },
        );
        assert_eq!(ids(&c), ["s2", "s3", "s1"]);
        let c = roundtrip(
            &t,
            EditCommand::SetEnabled {
                id: "s1".into(),
                enabled: false,
            },
        );
        assert!(!c.steps[0].enabled);
        assert_eq!(
            err_unchanged(
                &t,
                EditCommand::MoveStep {
                    id: "s1".into(),
                    to: 3
                }
            ),
            EditError::OutOfRange(3)
        );
        assert_eq!(
            err_unchanged(
                &t,
                EditCommand::MoveStep {
                    id: "s1".into(),
                    to: 0
                }
            ),
            EditError::Invalid("step is already there".into())
        );
        assert!(matches!(
            err_unchanged(&t, EditCommand::DeleteStep { id: "x".into() }),
            EditError::StepNotFound(_)
        ));
    }

    #[test]
    fn duplicate_keeps_extra() {
        let mut t = base(1);
        t.steps[0].extra.insert("note".into(), "hi".into());
        let c = roundtrip(&t, EditCommand::DuplicateStep { id: "s1".into() });
        assert_eq!(c.steps[1].extra, t.steps[0].extra);
    }

    #[test]
    fn field_edits() {
        let t = base(1);
        let c = roundtrip(&t, set("s1", StepField::Action, " navigate "));
        assert_eq!(c.steps[0].action, ActionKind::Navigate);
        let c = roundtrip(&t, set("s1", StepField::Target, " login.user "));
        assert_eq!(c.steps[0].target_text(), "login.user");
        let c = roundtrip(
            &t,
            set(
                "s1",
                StepField::Target,
                r##"{"locators":[{"kind":"css","value":"#a"}]}"##,
            ),
        );
        assert!(c.steps[0].target.as_ref().unwrap().is_set());
        let c = roundtrip(&t, set("s1", StepField::Value, " x "));
        assert_eq!(c.steps[0].value.as_deref(), Some(" x "));
        let c = roundtrip(&t, set("s1", StepField::Options, r#"{"timeoutMs": 20000}"#));
        assert_eq!(c.steps[0].options_text(), r#"{"timeoutMs":20000}"#);
        let mut w = c.clone();
        apply(&mut w, &set("s1", StepField::Options, "  ")).unwrap();
        assert!(w.steps[0].options.is_none());
        apply(&mut w, &set("s1", StepField::Value, "")).unwrap();
        assert!(w.steps[0].value.is_none());
        apply(&mut w, &set("s1", StepField::Target, "")).unwrap();
        assert!(w.steps[0].target.is_none());
        let labels: Vec<_> = [
            (StepField::Action, "click"),
            (StepField::Target, ""),
            (StepField::Value, ""),
            (StepField::Options, ""),
        ]
        .into_iter()
        .map(|(f, text)| apply(&mut w.clone(), &set("s1", f, text)).unwrap().label)
        .collect();
        assert_eq!(
            labels,
            ["Edit action", "Edit target", "Edit value", "Edit options"]
        );
    }

    #[test]
    fn field_errors() {
        let t = base(1);
        for (f, text) in [
            (StepField::Action, "fly"),
            (StepField::Target, "{}"),
            (
                StepField::Target,
                r#"{"element":"a","locators":[{"kind":"css"}]}"#,
            ),
            (StepField::Target, r#"{"locators":[]}"#),
            (StepField::Target, "{oops"),
            (StepField::Options, "[1]"),
            (StepField::Options, "nope"),
        ] {
            assert!(
                matches!(err_unchanged(&t, set("s1", f, text)), EditError::Invalid(_)),
                "{text}"
            );
        }
        assert_eq!(
            err_unchanged(&t, set("s1", StepField::Options, "x")),
            EditError::Invalid(
                "options must be a JSON object, for example {\"timeoutMs\": 20000}".into()
            )
        );
    }

    #[test]
    fn set_meta() {
        let t = base(0);
        let m = TestMeta {
            name: "  New  ".into(),
            tags: vec![" a ".into(), "".into(), "b".into(), "a".into()],
            timeout_ms: Some(20000),
            retries: Some(2),
            params: vec![Param {
                name: "user".into(),
                default_value: Some("x".into()),
                extra: Extra::new(),
            }],
            ..t.meta()
        };
        let c = roundtrip(&t, EditCommand::SetMeta { meta: m });
        assert_eq!(c.name, "New");
        assert_eq!(c.tags, ["a", "b"]);
        let bad = |f: &dyn Fn(&mut TestMeta)| {
            let mut m = t.meta();
            f(&mut m);
            let EditError::Invalid(msg) = err_unchanged(&t, EditCommand::SetMeta { meta: m })
            else {
                panic!()
            };
            msg
        };
        assert!(bad(&|m| m.name = " ".into()).contains("name"));
        assert!(bad(&|m| m.name = "x".repeat(201)).contains("name"));
        assert!(bad(&|m| m.timeout_ms = Some(0)).contains("timeout"));
        assert!(bad(&|m| m.timeout_ms = Some(3_600_001)).contains("timeout"));
        assert!(bad(&|m| m.retries = Some(11)).contains("retries"));
        let p = |n: &str| Param {
            name: n.into(),
            default_value: None,
            extra: Extra::new(),
        };
        assert!(bad(&|m| m.description = Some("x".repeat(10_001))).contains("description"));
        assert!(bad(&|m| m.tags = vec!["x".repeat(101)]).contains("tags"));
        assert!(bad(&|m| m.tags = (0..101).map(|i| i.to_string()).collect()).contains("tags"));
        assert!(
            bad(&|m| m.params = (0..101).map(|i| p(&format!("p{i}"))).collect()).contains("params")
        );
        assert!(bad(&|m| m.params = vec![p("1a")]).contains("params"));
        assert!(bad(&|m| m.params = vec![p("a"), p("a")]).contains("params"));
    }

    #[test]
    fn low_level_commands() {
        let t = base(2);
        let mut step = t.steps[0].clone();
        step.id = "s9".into();
        let c = roundtrip(
            &t,
            EditCommand::InsertStep {
                index: 1,
                step: step.clone(),
            },
        );
        assert_eq!(ids(&c), ["s1", "s9", "s2"]);
        assert_eq!(
            err_unchanged(
                &t,
                EditCommand::InsertStep {
                    index: 3,
                    step: step.clone()
                }
            ),
            EditError::OutOfRange(3)
        );
        step.id = "s1".into();
        assert_eq!(
            err_unchanged(
                &t,
                EditCommand::InsertStep {
                    index: 0,
                    step: step.clone()
                }
            ),
            EditError::DuplicateId("s1".into())
        );
        step.value = Some("v".into());
        let c = roundtrip(&t, EditCommand::ReplaceStep { step: step.clone() });
        assert_eq!(c.steps[0].value.as_deref(), Some("v"));
        step.id = "nope".into();
        assert!(matches!(
            err_unchanged(&t, EditCommand::ReplaceStep { step }),
            EditError::StepNotFound(_)
        ));
    }

    #[test]
    fn text_limit() {
        let t = base(1);
        let long = "x".repeat(65_537);
        for f in [StepField::Target, StepField::Value, StepField::Options] {
            let EditError::Invalid(m) = err_unchanged(&t, set("s1", f, &long)) else {
                panic!()
            };
            assert!(m.contains("too long"));
        }
    }

    #[test]
    fn huge_ids_do_not_panic() {
        let mut t = base(3);
        t.steps[0].id = "s18446744073709551615".into();
        t.steps[1].id = "s4294967295".into();
        let n = next_step_id(&t);
        assert!(t.steps.iter().all(|s| s.id != n));
        t.steps[1].id = "s4294967295".into();
        t.steps[2].id = "s4294967296".into();
        let n = next_step_id(&t);
        assert!(t.steps.iter().all(|s| s.id != n));
        apply(
            &mut t,
            &EditCommand::AddStep {
                after: None,
                action: ActionKind::Click,
            },
        )
        .unwrap();
    }

    #[test]
    fn ids_after_gaps() {
        let mut t = base(3);
        apply(&mut t, &EditCommand::DeleteStep { id: "s3".into() }).unwrap();
        assert_eq!(next_step_id(&t), "s3");
        t.steps[0].id = "custom".into();
        assert_eq!(next_step_id(&t), "s3");
    }

    #[test]
    fn json_shape() {
        let c: EditCommand =
            serde_json::from_str(r#"{"kind":"moveStep","id":"s1","to":2}"#).unwrap();
        assert_eq!(
            c,
            EditCommand::MoveStep {
                id: "s1".into(),
                to: 2
            }
        );
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    // ponytail: no proptest until Q-05 settles the dependency
    #[test]
    fn random_undo_redo_reproduces_snapshots() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut t = base(20);
        let mut log: Vec<(Test, Test, Applied)> = Vec::new();
        while log.len() < 300 {
            let n = t.steps.len();
            let id = if n == 0 {
                String::new()
            } else {
                t.steps[rng.below(n)].id.clone()
            };
            let cmd = match rng.below(6) {
                0 => EditCommand::AddStep {
                    after: if n > 0 && rng.below(2) == 0 {
                        Some(id)
                    } else {
                        None
                    },
                    action: ActionKind::EDITOR[rng.below(ActionKind::EDITOR.len())],
                },
                1 => EditCommand::DuplicateStep { id },
                2 => EditCommand::DeleteStep { id },
                3 => EditCommand::MoveStep {
                    id,
                    to: rng.below(n.max(1)) as u32,
                },
                4 => EditCommand::SetEnabled {
                    id,
                    enabled: rng.below(2) == 0,
                },
                _ => set(&id, StepField::Value, &format!("v{}", rng.next() % 100)),
            };
            let before = t.clone();
            // invalid random picks (empty test, same-index move) are skipped
            if let Ok(a) = apply(&mut t, &cmd) {
                log.push((before, t.clone(), a));
            }
        }
        for (before, _, a) in log.iter().rev() {
            apply(&mut t, &a.undo).unwrap();
            assert_eq!(&t, before);
        }
        for (_, after, a) in &log {
            apply(&mut t, &a.redo).unwrap();
            assert_eq!(&t, after);
        }
    }
}
