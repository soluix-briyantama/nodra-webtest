//! Injection-based recorder service: event normalization, typing coalescing,
//! iframe/tab tracking, password placeholders, and pause/resume/undo controls (E05-S01..S05).
use std::sync::Arc;

use noj_core::locator::{rank_candidates, CandidateLocator, LocatorKind};
use noj_core::testcase::{ActionKind, Locator, Step, Target};
use noj_driver::recorder::RawEvent;
use tokio::sync::mpsc;

use crate::mask::Masker;

#[derive(Debug, Clone, PartialEq)]
pub enum RecorderEvent {
    Started { start_url: String },
    StepAdded { step: Step },
    StepUpdated { step: Step },
    StepRemoved { step_id: String },
    SecretPlaceholderSuggested { step_id: String, name: String },
    Paused,
    Resumed,
    Stopped { step_count: usize },
}

#[derive(Debug, Clone, PartialEq)]
pub enum RecorderControl {
    Pause,
    Resume,
    UndoLast,
    InsertAssertion {
        check: String,
        target: Option<Target>,
        expected: Option<String>,
    },
    Stop,
}

#[derive(Clone)]
pub struct RecorderHandle {
    tx: mpsc::UnboundedSender<RecorderControl>,
}

impl RecorderHandle {
    pub fn send(&self, ctrl: RecorderControl) {
        let _ = self.tx.send(ctrl);
    }
}

pub struct RecorderService {
    start_url: String,
    locator_order: Vec<LocatorKind>,
    masker: Arc<Masker>,
    steps: Vec<Step>,
    next_id: u32,
    paused: bool,
    active_frame: Vec<Locator>,
    active_tab: usize,
    /// Tracks the last step if it is a coalescable `Type` step (`(step_id, target_key, is_password)`).
    last_type: Option<(String, String, bool)>,
}

impl RecorderService {
    pub fn new(start_url: String, locator_order: Vec<LocatorKind>, masker: Arc<Masker>) -> Self {
        Self {
            start_url,
            locator_order,
            masker,
            steps: Vec::new(),
            next_id: 0,
            paused: false,
            active_frame: Vec::new(),
            active_tab: 0,
            last_type: None,
        }
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    pub fn into_steps(self) -> Vec<Step> {
        self.steps
    }

    fn alloc_id(&mut self) -> String {
        self.next_id += 1;
        format!("rec_{}", self.next_id)
    }

    fn pick_target(&self, mut candidates: Vec<CandidateLocator>) -> Option<Target> {
        if candidates.is_empty() {
            return None;
        }
        rank_candidates(&mut candidates, &self.locator_order);
        let locators: Vec<Locator> = candidates.into_iter().take(4).map(|c| c.locator).collect();
        Some(Target {
            element: None,
            locators: Some(locators),
            extra: Default::default(),
        })
    }

    fn target_key(target: &Option<Target>, frame: &[Locator], tab: usize) -> String {
        let loc = target
            .as_ref()
            .and_then(|t| t.locators.as_ref())
            .and_then(|l| l.first())
            .map(|l| serde_json::to_string(l).unwrap_or_default())
            .unwrap_or_default();
        let fr = serde_json::to_string(frame).unwrap_or_default();
        format!("{tab}|{fr}|{loc}")
    }

    fn ensure_context(
        &mut self,
        frame_path: &[Locator],
        tab_index: usize,
        out: &mut Vec<RecorderEvent>,
    ) {
        if tab_index != self.active_tab {
            self.active_tab = tab_index;
            self.active_frame.clear();
            self.last_type = None;
            let step = Step {
                id: self.alloc_id(),
                action: ActionKind::SwitchTab,
                target: None,
                value: Some(tab_index.to_string()),
                options: None,
                enabled: true,
                extra: Default::default(),
            };
            self.steps.push(step.clone());
            out.push(RecorderEvent::StepAdded { step });
        }
        if frame_path != self.active_frame.as_slice() {
            self.last_type = None;
            // switchFrame enters relative to the current frame, so leave the old one first.
            if !self.active_frame.is_empty() {
                let step = Step {
                    id: self.alloc_id(),
                    action: ActionKind::SwitchFrame,
                    target: None,
                    value: Some("top".into()),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                };
                self.steps.push(step.clone());
                out.push(RecorderEvent::StepAdded { step });
            }
            for loc in frame_path {
                let step = Step {
                    id: self.alloc_id(),
                    action: ActionKind::SwitchFrame,
                    target: Some(Target {
                        element: None,
                        locators: Some(vec![loc.clone()]),
                        extra: Default::default(),
                    }),
                    value: None,
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                };
                self.steps.push(step.clone());
                out.push(RecorderEvent::StepAdded { step });
            }
            self.active_frame = frame_path.to_vec();
        }
    }

    /// Processes one `RawEvent` and returns zero or more resulting `RecorderEvent`s.
    pub fn handle_raw(&mut self, raw: RawEvent) -> Vec<RecorderEvent> {
        if self.paused {
            return Vec::new();
        }
        let mut out = Vec::new();
        match raw {
            RawEvent::Click {
                candidates,
                frame_path,
                tab_index,
                widget,
            } => {
                self.ensure_context(&frame_path, tab_index, &mut out);
                self.last_type = None;
                let target = self.pick_target(candidates);
                // A widget step without an op cannot replay: record the plain click instead.
                let widget =
                    widget.filter(|w| w.meta["op"].as_str().is_some_and(|s| !s.is_empty()));
                let step = if let Some(w) = widget {
                    let mut opts = serde_json::Map::new();
                    opts.insert("adapter".into(), serde_json::Value::String(w.adapter_id));
                    if let serde_json::Value::Object(m) = w.meta {
                        for (k, mut v) in m {
                            if let serde_json::Value::String(s) = &mut v {
                                *s = self.masker.mask_str(s);
                            }
                            opts.insert(k, v);
                        }
                    }
                    Step {
                        id: self.alloc_id(),
                        action: ActionKind::Widget,
                        target,
                        value: None,
                        options: Some(opts),
                        enabled: true,
                        extra: Default::default(),
                    }
                } else {
                    Step {
                        id: self.alloc_id(),
                        action: ActionKind::Click,
                        target,
                        value: None,
                        options: None,
                        enabled: true,
                        extra: Default::default(),
                    }
                };
                self.steps.push(step.clone());
                out.push(RecorderEvent::StepAdded { step });
            }
            RawEvent::DoubleClick {
                candidates,
                frame_path,
                tab_index,
            } => {
                self.ensure_context(&frame_path, tab_index, &mut out);
                self.last_type = None;
                let step = Step {
                    id: self.alloc_id(),
                    action: ActionKind::DoubleClick,
                    target: self.pick_target(candidates),
                    value: None,
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                };
                self.steps.push(step.clone());
                out.push(RecorderEvent::StepAdded { step });
            }
            RawEvent::Input {
                candidates,
                value,
                frame_path,
                tab_index,
            } => {
                self.ensure_context(&frame_path, tab_index, &mut out);
                let target = self.pick_target(candidates);
                let key = Self::target_key(&target, &frame_path, tab_index);
                let safe_val = self.masker.mask_str(&value);
                if let Some((last_id, last_key, false)) = &self.last_type {
                    if *last_key == key {
                        if let Some(last_step) = self.steps.last_mut().filter(|s| s.id == *last_id)
                        {
                            last_step.value = Some(safe_val);
                            out.push(RecorderEvent::StepUpdated {
                                step: last_step.clone(),
                            });
                            return out;
                        }
                    }
                }
                let id = self.alloc_id();
                let step = Step {
                    id: id.clone(),
                    action: ActionKind::Type,
                    target,
                    value: Some(safe_val),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                };
                self.steps.push(step.clone());
                self.last_type = Some((id, key, false));
                out.push(RecorderEvent::StepAdded { step });
            }
            RawEvent::PasswordInput {
                candidates,
                suggested_name,
                frame_path,
                tab_index,
            } => {
                self.ensure_context(&frame_path, tab_index, &mut out);
                let target = self.pick_target(candidates);
                let key = Self::target_key(&target, &frame_path, tab_index);
                let clean_name = sanitize_secret_name(&suggested_name);
                if let Some((last_id, last_key, true)) = &self.last_type {
                    if *last_key == key && self.steps.last().is_some_and(|s| s.id == *last_id) {
                        // Already emitted placeholder step for this password field; coalesce.
                        return out;
                    }
                }
                let id = self.alloc_id();
                let step = Step {
                    id: id.clone(),
                    action: ActionKind::Type,
                    target,
                    value: Some(format!("{{{{{clean_name}}}}}")),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                };
                self.steps.push(step.clone());
                self.last_type = Some((id.clone(), key, true));
                out.push(RecorderEvent::StepAdded { step });
                out.push(RecorderEvent::SecretPlaceholderSuggested {
                    step_id: id,
                    name: clean_name,
                });
            }
            RawEvent::Select {
                candidates,
                value,
                frame_path,
                tab_index,
            } => {
                self.ensure_context(&frame_path, tab_index, &mut out);
                self.last_type = None;
                let step = Step {
                    id: self.alloc_id(),
                    action: ActionKind::SelectOption,
                    target: self.pick_target(candidates),
                    value: Some(self.masker.mask_str(&value)),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                };
                self.steps.push(step.clone());
                out.push(RecorderEvent::StepAdded { step });
            }
            RawEvent::Check {
                candidates,
                checked,
                frame_path,
                tab_index,
            } => {
                self.ensure_context(&frame_path, tab_index, &mut out);
                self.last_type = None;
                let step = Step {
                    id: self.alloc_id(),
                    action: if checked {
                        ActionKind::Check
                    } else {
                        ActionKind::Uncheck
                    },
                    target: self.pick_target(candidates),
                    value: None,
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                };
                self.steps.push(step.clone());
                out.push(RecorderEvent::StepAdded { step });
            }
            RawEvent::Key {
                key,
                control,
                shift,
                alt,
                meta,
                frame_path,
                tab_index,
            } => {
                self.ensure_context(&frame_path, tab_index, &mut out);
                self.last_type = None;
                let mut chord = String::new();
                if control {
                    chord.push_str("Control+");
                }
                if shift {
                    chord.push_str("Shift+");
                }
                if alt {
                    chord.push_str("Alt+");
                }
                if meta {
                    chord.push_str("Meta+");
                }
                chord.push_str(&key);
                let step = Step {
                    id: self.alloc_id(),
                    action: ActionKind::PressKey,
                    target: None,
                    value: Some(chord),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                };
                self.steps.push(step.clone());
                out.push(RecorderEvent::StepAdded { step });
            }
            RawEvent::UploadFile {
                candidates,
                files,
                frame_path,
                tab_index,
            } => {
                self.ensure_context(&frame_path, tab_index, &mut out);
                self.last_type = None;
                let step = Step {
                    id: self.alloc_id(),
                    action: ActionKind::UploadFile,
                    target: self.pick_target(candidates),
                    value: Some(files.join("|")),
                    options: None,
                    enabled: true,
                    extra: Default::default(),
                };
                self.steps.push(step.clone());
                out.push(RecorderEvent::StepAdded { step });
            }
            RawEvent::Dialog {
                accept,
                prompt_text,
                // A dialog has no context of its own: it arms whatever tab the next step hits.
                tab_index: _,
            } => {
                self.last_type = None;
                let options = prompt_text.map(|t| {
                    let mut opts = serde_json::Map::new();
                    opts.insert("text".into(), self.masker.mask_str(&t).into());
                    opts
                });
                let step = Step {
                    id: self.alloc_id(),
                    action: ActionKind::HandleDialog,
                    target: None,
                    value: Some(if accept { "accept" } else { "dismiss" }.into()),
                    options,
                    enabled: true,
                    extra: Default::default(),
                };
                // Replay arms the answer in advance, so it goes before the step that opened the dialog.
                // ponytail: one armed slot, a single step opening two dialogs keeps only the last answer
                let trigger = self.steps.pop_if(|s| {
                    matches!(
                        s.action,
                        ActionKind::Click
                            | ActionKind::DoubleClick
                            | ActionKind::Check
                            | ActionKind::Uncheck
                            | ActionKind::SelectOption
                            | ActionKind::PressKey
                            | ActionKind::Widget
                    )
                });
                if let Some(t) = &trigger {
                    out.push(RecorderEvent::StepRemoved {
                        step_id: t.id.clone(),
                    });
                }
                self.steps.push(step.clone());
                out.push(RecorderEvent::StepAdded { step });
                if let Some(step) = trigger {
                    self.steps.push(step.clone());
                    out.push(RecorderEvent::StepAdded { step });
                }
            }
            RawEvent::TabOpened { tab_index, .. } => {
                self.ensure_context(&[], tab_index, &mut out);
            }
            RawEvent::InsertAssertion {
                check,
                candidates,
                expected,
                frame_path,
                tab_index,
            } => {
                self.ensure_context(&frame_path, tab_index, &mut out);
                self.last_type = None;
                let mut opts = serde_json::Map::new();
                opts.insert("check".into(), serde_json::Value::String(check));
                let step = Step {
                    id: self.alloc_id(),
                    action: ActionKind::Assert,
                    target: self.pick_target(candidates),
                    value: expected.map(|v| self.masker.mask_str(&v)),
                    options: Some(opts),
                    enabled: true,
                    extra: Default::default(),
                };
                self.steps.push(step.clone());
                out.push(RecorderEvent::StepAdded { step });
            }
        }
        out
    }

    /// Processes a user control command (`Pause`, `Resume`, `UndoLast`, `InsertAssertion`, `Stop`).
    /// Returns `(events, should_stop)`.
    pub fn handle_control(&mut self, ctrl: RecorderControl) -> (Vec<RecorderEvent>, bool) {
        match ctrl {
            RecorderControl::Pause => {
                self.paused = true;
                self.last_type = None;
                (vec![RecorderEvent::Paused], false)
            }
            RecorderControl::Resume => {
                self.paused = false;
                (vec![RecorderEvent::Resumed], false)
            }
            RecorderControl::UndoLast => {
                self.last_type = None;
                if let Some(removed) = self.steps.pop() {
                    (
                        vec![RecorderEvent::StepRemoved {
                            step_id: removed.id,
                        }],
                        false,
                    )
                } else {
                    (Vec::new(), false)
                }
            }
            RecorderControl::InsertAssertion {
                check,
                target,
                expected,
            } => {
                self.last_type = None;
                let mut opts = serde_json::Map::new();
                opts.insert("check".into(), serde_json::Value::String(check));
                let step = Step {
                    id: self.alloc_id(),
                    action: ActionKind::Assert,
                    target,
                    value: expected.map(|v| self.masker.mask_str(&v)),
                    options: Some(opts),
                    enabled: true,
                    extra: Default::default(),
                };
                self.steps.push(step.clone());
                (vec![RecorderEvent::StepAdded { step }], false)
            }
            RecorderControl::Stop => (
                vec![RecorderEvent::Stopped {
                    step_count: self.steps.len(),
                }],
                true,
            ),
        }
    }

    pub fn start_url(&self) -> &str {
        &self.start_url
    }
}

/// Spawns a recorder loop on tokio consuming `raw_rx` and control messages until `Stop` or channel close.
pub fn spawn_recorder(
    mut service: RecorderService,
    mut raw_rx: mpsc::UnboundedReceiver<RawEvent>,
    on_event: impl Fn(RecorderEvent) + Send + 'static,
) -> (RecorderHandle, tokio::task::JoinHandle<Vec<Step>>) {
    let (ctrl_tx, mut ctrl_rx) = mpsc::unbounded_channel();
    let handle = RecorderHandle { tx: ctrl_tx };
    let join = tokio::spawn(async move {
        on_event(RecorderEvent::Started {
            start_url: service.start_url().to_owned(),
        });
        // Prepend initial Navigate step if start_url is non-empty.
        if !service.start_url().is_empty() {
            let nav = Step {
                id: service.alloc_id(),
                action: ActionKind::Navigate,
                target: None,
                value: Some(service.start_url().to_owned()),
                options: None,
                enabled: true,
                extra: Default::default(),
            };
            service.steps.push(nav.clone());
            on_event(RecorderEvent::StepAdded { step: nav });
        }
        loop {
            tokio::select! {
                Some(ctrl) = ctrl_rx.recv() => {
                    let (evs, stop) = service.handle_control(ctrl);
                    for ev in evs {
                        on_event(ev);
                    }
                    if stop {
                        break;
                    }
                }
                raw = raw_rx.recv() => match raw {
                    Some(r) => {
                        for ev in service.handle_raw(r) {
                            on_event(ev);
                        }
                    }
                    None => {
                        on_event(RecorderEvent::Stopped { step_count: service.steps.len() });
                        break;
                    }
                }
            }
        }
        service.into_steps()
    });
    (handle, join)
}

fn sanitize_secret_name(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if ch == '-' || ch == ' ' {
            out.push('_');
        }
    }
    if out.is_empty() || out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("password_{out}").trim_end_matches('_').to_owned()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand_css(sel: &str) -> Vec<CandidateLocator> {
        vec![CandidateLocator {
            locator: Locator::css(sel),
            match_count: 1,
            fragile_reasons: vec![],
        }]
    }

    #[test]
    fn coalesces_typing_and_handles_password_placeholders() {
        let mut svc = RecorderService::new(
            "https://tujupan.vercel.app/admin/login".into(),
            vec![],
            Arc::new(Masker::new()),
        );
        let e1 = svc.handle_raw(RawEvent::Input {
            candidates: cand_css("#email"),
            value: "a".into(),
            frame_path: vec![],
            tab_index: 0,
        });
        assert!(matches!(e1[0], RecorderEvent::StepAdded { .. }));

        let e2 = svc.handle_raw(RawEvent::Input {
            candidates: cand_css("#email"),
            value: "admin@tujupan.com".into(),
            frame_path: vec![],
            tab_index: 0,
        });
        assert!(matches!(e2[0], RecorderEvent::StepUpdated { .. }));
        assert_eq!(svc.steps().len(), 1);
        assert_eq!(svc.steps()[0].value.as_deref(), Some("admin@tujupan.com"));

        // Password field emits {{password}} placeholder and coalesces
        let p1 = svc.handle_raw(RawEvent::PasswordInput {
            candidates: cand_css("#pw"),
            suggested_name: "admin-password".into(),
            frame_path: vec![],
            tab_index: 0,
        });
        assert!(matches!(
            p1[1],
            RecorderEvent::SecretPlaceholderSuggested { ref name, .. } if name == "admin_password"
        ));
        let p2 = svc.handle_raw(RawEvent::PasswordInput {
            candidates: cand_css("#pw"),
            suggested_name: "admin-password".into(),
            frame_path: vec![],
            tab_index: 0,
        });
        assert!(p2.is_empty());
        assert_eq!(svc.steps().len(), 2);
        assert_eq!(svc.steps()[1].value.as_deref(), Some("{{admin_password}}"));
    }

    #[test]
    fn dialog_precedes_its_trigger_and_uploads_join_with_pipe() {
        let mut svc = RecorderService::new(String::new(), vec![], Arc::new(Masker::new()));
        svc.handle_raw(RawEvent::Click {
            candidates: cand_css("#del"),
            frame_path: vec![],
            tab_index: 0,
            widget: None,
        });
        svc.handle_raw(RawEvent::Dialog {
            accept: false,
            prompt_text: Some("why".into()),
            tab_index: 0,
        });
        svc.handle_raw(RawEvent::UploadFile {
            candidates: cand_css("#f"),
            files: vec!["a.txt".into(), "b.txt".into()],
            frame_path: vec![],
            tab_index: 0,
        });
        let s = svc.steps();
        assert_eq!(s[0].action, ActionKind::HandleDialog);
        assert_eq!(s[0].value.as_deref(), Some("dismiss"));
        assert_eq!(s[0].option_str("text"), Some("why"));
        assert_eq!(s[1].action, ActionKind::Click);
        assert_eq!(s[2].value.as_deref(), Some("a.txt|b.txt"));
    }

    #[test]
    fn widget_hint_becomes_widget_options_only_with_an_op() {
        let mut svc = RecorderService::new(String::new(), vec![], Arc::new(Masker::new()));
        for meta in [
            serde_json::json!({"op": "setDate", "date": "2026-12-15"}),
            serde_json::json!({}),
        ] {
            svc.handle_raw(RawEvent::Click {
                candidates: cand_css("#d"),
                frame_path: vec![],
                tab_index: 0,
                widget: Some(noj_driver::recorder::WidgetHint {
                    adapter_id: "mat-datepicker".into(),
                    meta,
                }),
            });
        }
        let s = svc.steps();
        assert_eq!(s[0].action, ActionKind::Widget);
        assert_eq!(s[0].option_str("adapter"), Some("mat-datepicker"));
        assert_eq!(s[0].option_str("op"), Some("setDate"));
        assert_eq!(s[0].option_str("date"), Some("2026-12-15"));
        assert_eq!(s[1].action, ActionKind::Click);
    }

    #[test]
    fn leaves_the_old_frame_before_entering_another() {
        let mut svc = RecorderService::new(String::new(), vec![], Arc::new(Masker::new()));
        for frame in ["iframe#a", "iframe#b"] {
            svc.handle_raw(RawEvent::Click {
                candidates: cand_css("#x"),
                frame_path: vec![Locator::css(frame)],
                tab_index: 0,
                widget: None,
            });
        }
        // enter a, click, top, enter b, click
        assert_eq!(svc.steps().len(), 5);
        assert_eq!(svc.steps()[2].value.as_deref(), Some("top"));
    }

    #[test]
    fn emits_switch_frame_and_switch_tab_and_supports_pause_undo() {
        let mut svc =
            RecorderService::new("https://app.test".into(), vec![], Arc::new(Masker::new()));
        let evs = svc.handle_raw(RawEvent::Click {
            candidates: cand_css("#inside"),
            frame_path: vec![Locator::css("iframe#f1")],
            tab_index: 1,
            widget: None,
        });
        // SwitchTab + SwitchFrame + Click
        assert_eq!(evs.len(), 3);
        assert_eq!(svc.steps()[0].action, ActionKind::SwitchTab);
        assert_eq!(svc.steps()[1].action, ActionKind::SwitchFrame);
        assert_eq!(svc.steps()[2].action, ActionKind::Click);

        // Pause drops events
        svc.handle_control(RecorderControl::Pause);
        assert!(svc
            .handle_raw(RawEvent::Click {
                candidates: cand_css("#ignored"),
                frame_path: vec![],
                tab_index: 1,
                widget: None,
            })
            .is_empty());
        svc.handle_control(RecorderControl::Resume);

        // Undo pops last step
        let (undo_evs, _) = svc.handle_control(RecorderControl::UndoLast);
        assert!(matches!(undo_evs[0], RecorderEvent::StepRemoved { .. }));
        assert_eq!(svc.steps().len(), 2);
    }
}
