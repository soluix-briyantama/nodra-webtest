//! Sandboxed JavaScript step execution via QuickJS (`rquickjs` behind `scripting` feature).
//! Implements R14.1–R14.3 and SEC-48..SEC-53:
//! - Fresh Runtime + Context per step (SEC-51)
//! - No filesystem, network, process, os, module loader, or timers (SEC-49)
//! - Memory limit, stack limit, and interrupt-handler time limit (SEC-50)
//! - noj-test API only: `vars.get`, `vars.set`, `log`, `assert`, `page.evaluate` (R14.2)
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use noj_core::run::{ConsoleEntry, Evidence, RunErrorCode};
use noj_driver::port::BrowserDriver;
use tokio_util::sync::CancellationToken;

use crate::ctx::{failed, StepError};
use crate::mask::Masker;
use crate::steps::StepOutcome;

pub const DEFAULT_SCRIPT_TIMEOUT_MS: u64 = 5_000;
pub const MAX_SCRIPT_TIMEOUT_MS: u64 = 60_000;
pub const DEFAULT_SCRIPT_MEMORY_MB: u64 = 16;
pub const MAX_SCRIPT_MEMORY_MB: u64 = 128;
const STACK_LIMIT_BYTES: usize = 256 * 1024;
const MAX_LOGS: usize = 200;

pub(crate) struct ScriptInput<'a> {
    pub code: &'a str,
    pub timeout: Duration,
    pub memory_limit_bytes: usize,
    pub readable_vars: BTreeMap<String, String>,
    pub driver: Arc<dyn BrowserDriver>,
    pub cancel: &'a CancellationToken,
    pub masker: Arc<Masker>,
}

pub(crate) struct ScriptOutput {
    pub outcome: StepOutcome,
    pub var_writes: BTreeMap<String, String>,
}

#[cfg(not(feature = "scripting"))]
pub(crate) async fn execute_script(_input: ScriptInput<'_>) -> Result<ScriptOutput, StepError> {
    Err(failed(
        RunErrorCode::UnsupportedAction,
        "Script steps require the 'scripting' Cargo feature",
    ))
}

#[cfg(feature = "scripting")]
pub(crate) async fn execute_script(input: ScriptInput<'_>) -> Result<ScriptOutput, StepError> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    use rquickjs::prelude::{Func, MutFn, Opt};
    use rquickjs::{CatchResultExt, Context, Object, Runtime, Value};

    let code = input.code;
    if code.trim().is_empty() {
        return Err(failed(
            RunErrorCode::InvalidStep,
            "Script step value must contain JavaScript code",
        ));
    }

    let deadline = Instant::now() + input.timeout;
    let timed_out = Arc::new(AtomicBool::new(false));
    let cancelled_flag = Arc::new(AtomicBool::new(false));
    let assertion_err: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let eval_err: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let vars_read = Arc::new(Mutex::new(input.readable_vars));
    let vars_write = Arc::new(Mutex::new(BTreeMap::<String, String>::new()));
    let logs = Arc::new(Mutex::new(Vec::<String>::new()));

    let handle = tokio::runtime::Handle::current();
    let driver = input.driver;
    let cancel = input.cancel;
    let masker = input.masker;

    // QuickJS Runtime is synchronous and !Send; run inside block_in_place so async
    // page.evaluate bridges cleanly onto the current tokio runtime without blocking worker threads.
    let run_res: Result<(), StepError> = tokio::task::block_in_place(|| {
        let rt = Runtime::new().map_err(|e| {
            failed(
                RunErrorCode::ScriptError,
                format!("Failed to initialize QuickJS runtime: {e}"),
            )
        })?;
        rt.set_memory_limit(input.memory_limit_bytes);
        rt.set_max_stack_size(STACK_LIMIT_BYTES);

        let to_flag = Arc::clone(&timed_out);
        let cx_flag = Arc::clone(&cancelled_flag);
        let cancel_clone = cancel.clone();
        rt.set_interrupt_handler(Some(Box::new(move || {
            if cancel_clone.is_cancelled() {
                cx_flag.store(true, Ordering::Relaxed);
                return true;
            }
            if Instant::now() >= deadline {
                to_flag.store(true, Ordering::Relaxed);
                return true;
            }
            false
        })));

        let ctx = Context::full(&rt).map_err(|e| {
            failed(
                RunErrorCode::ScriptError,
                format!("Failed to initialize QuickJS context: {e}"),
            )
        })?;

        ctx.with(|ctx| {
            let globals = ctx.globals();

            // `vars` object: vars.get(name), vars.set(name, value)
            let vars_obj = Object::new(ctx.clone()).map_err(|e| {
                failed(
                    RunErrorCode::ScriptError,
                    format!("Failed to build vars API: {e}"),
                )
            })?;
            let vr_get = Arc::clone(&vars_read);
            let vw_get = Arc::clone(&vars_write);
            vars_obj
                .set(
                    "__get",
                    Func::from(move |name: String| -> Option<String> {
                        if let Ok(w) = vw_get.lock() {
                            if let Some(v) = w.get(&name) {
                                return Some(v.clone());
                            }
                        }
                        vr_get.lock().ok().and_then(|r| r.get(&name).cloned())
                    }),
                )
                .map_err(|e| failed(RunErrorCode::ScriptError, format!("vars.get: {e}")))?;

            let vw_set = Arc::clone(&vars_write);
            vars_obj
                .set(
                    "set",
                    Func::from(MutFn::from(move |name: String, val: String| {
                        let ok = {
                            let mut chars = name.chars();
                            chars
                                .next()
                                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
                        };
                        if ok {
                            if let Ok(mut w) = vw_set.lock() {
                                w.insert(name, val);
                            }
                        }
                    })),
                )
                .map_err(|e| failed(RunErrorCode::ScriptError, format!("vars.set: {e}")))?;
            globals
                .set("vars", vars_obj)
                .map_err(|e| failed(RunErrorCode::ScriptError, format!("set vars: {e}")))?;

            // `log(msg)`
            let logs_ref = Arc::clone(&logs);
            let masker_log = Arc::clone(&masker);
            globals
                .set(
                    "log",
                    Func::from(MutFn::from(move |msg: String| {
                        if let Ok(mut l) = logs_ref.lock() {
                            if l.len() < MAX_LOGS {
                                l.push(masker_log.mask_str(&msg));
                            }
                        }
                    })),
                )
                .map_err(|e| failed(RunErrorCode::ScriptError, format!("set log: {e}")))?;

            // `assert(cond, message?)`
            let assert_ref = Arc::clone(&assertion_err);
            let masker_assert = Arc::clone(&masker);
            globals
                .set(
                    "assert",
                    Func::from(
                        move |ctx: rquickjs::Ctx<'_>,
                              cond: bool,
                              msg: Opt<String>|
                              -> rquickjs::Result<()> {
                            if !cond {
                                let text = masker_assert.mask_str(
                                    msg.0.as_deref().unwrap_or("Script assertion failed"),
                                );
                                if let Ok(mut g) = assert_ref.lock() {
                                    *g = Some(text.clone());
                                }
                                return Err(rquickjs::Exception::throw_message(&ctx, &text));
                            }
                            Ok(())
                        },
                    ),
                )
                .map_err(|e| failed(RunErrorCode::ScriptError, format!("set assert: {e}")))?;

            // `page.evaluate(expr, argJson?)` -> JSON string (parsed in JS wrapper)
            let page_obj = Object::new(ctx.clone()).map_err(|e| {
                failed(
                    RunErrorCode::ScriptError,
                    format!("Failed to build page API: {e}"),
                )
            })?;
            let eval_err_ref = Arc::clone(&eval_err);
            let masker_eval = Arc::clone(&masker);
            let cancel_eval = cancel.clone();
            let handle_eval = handle.clone();
            page_obj
                .set(
                    "__evalJson",
                    Func::from(
                        move |ctx: rquickjs::Ctx<'_>,
                              expr: String,
                              arg_json: Opt<String>|
                              -> rquickjs::Result<String> {
                            let rem = deadline.saturating_duration_since(Instant::now());
                            if rem.is_zero() {
                                return Err(rquickjs::Exception::throw_message(
                                    &ctx,
                                    "Script time limit exceeded during page.evaluate",
                                ));
                            }
                            let arg = match arg_json.0 {
                                Some(s) if !s.is_empty() => {
                                    serde_json::from_str::<serde_json::Value>(&s).ok()
                                }
                                _ => None,
                            };
                            let call_cx = noj_driver::port::CallCtx {
                                deadline: rem,
                                cancel: cancel_eval.clone(),
                            };
                            let res =
                                handle_eval.block_on(driver.evaluate_js(&call_cx, &expr, arg));
                            match res {
                                Ok(val) => {
                                    let raw = serde_json::to_string(&val)
                                        .unwrap_or_else(|_| "null".into());
                                    Ok(masker_eval.mask_str(&raw))
                                }
                                Err(e) => {
                                    let msg = masker_eval.mask_str(&e.to_string());
                                    if let Ok(mut g) = eval_err_ref.lock() {
                                        *g = Some(msg.clone());
                                    }
                                    Err(rquickjs::Exception::throw_message(&ctx, &msg))
                                }
                            }
                        },
                    ),
                )
                .map_err(|e| failed(RunErrorCode::ScriptError, format!("page.__evalJson: {e}")))?;
            globals
                .set("page", page_obj)
                .map_err(|e| failed(RunErrorCode::ScriptError, format!("set page: {e}")))?;

            // Wire ergonomic `vars.get` (returns undefined on missing key) and `page.evaluate(expr, arg)`.
            ctx.eval::<(), _>(
                "vars.get = function(name) {\
                    const v = vars.__get(String(name));\
                    return v === null ? undefined : v;\
                };\
                (function(a, l) {\
                    globalThis.assert = function(c, m) {\
                        return m === undefined ? a(!!c) : a(!!c, String(m));\
                    };\
                    globalThis.log = function(m) { l(String(m)); };\
                })(assert, log);\
                page.evaluate = function(expr, arg) {\
                    const src = typeof expr === 'function' ? expr.toString() : String(expr);\
                    const raw = page.__evalJson(src, arg === undefined ? '' : JSON.stringify(arg));\
                    return JSON.parse(raw);\
                };",
            )
            .map_err(|e| {
                failed(
                    RunErrorCode::ScriptError,
                    format!("init page.evaluate: {e}"),
                )
            })?;

            // Execute user script inside an IIFE so `let`/`const` declarations stay scoped.
            let wrapped = format!("(function() {{\n{code}\n}})()");
            match ctx.eval::<Value, _>(wrapped).catch(&ctx) {
                Ok(_) => {
                    let _ = ctx.drain_jobs();
                    Ok(())
                }
                Err(caught) => {
                    if cancelled_flag.load(Ordering::Relaxed) {
                        return Err(StepError::Cancelled);
                    }
                    if timed_out.load(Ordering::Relaxed) {
                        return Err(failed(
                            RunErrorCode::Timeout,
                            format!(
                                "Script exceeded time limit ({} ms)",
                                input.timeout.as_millis()
                            ),
                        ));
                    }
                    if let Ok(mut g) = assertion_err.lock() {
                        if let Some(msg) = g.take() {
                            return Err(failed(RunErrorCode::AssertionFailed, msg));
                        }
                    }
                    if let Ok(mut g) = eval_err.lock() {
                        if let Some(msg) = g.take() {
                            return Err(failed(RunErrorCode::ScriptError, msg));
                        }
                    }
                    let is_oom = matches!(
                        caught,
                        rquickjs::CaughtError::Error(rquickjs::Error::Allocation)
                    );
                    let msg = masker.mask_str(&caught.to_string());
                    let lower = msg.to_ascii_lowercase();
                    if is_oom || lower.contains("out of memory") || lower.contains("allocation") {
                        return Err(failed(
                            RunErrorCode::ScriptError,
                            format!(
                                "Script exceeded memory limit ({} MiB)",
                                input.memory_limit_bytes / (1024 * 1024)
                            ),
                        ));
                    }
                    Err(failed(
                        RunErrorCode::ScriptError,
                        format!("Script error: {msg}"),
                    ))
                }
            }
        })
    });

    run_res?;

    let var_writes = vars_write.lock().map(|g| g.clone()).unwrap_or_default();
    let collected_logs = logs.lock().map(|g| g.clone()).unwrap_or_default();
    let evidence = if collected_logs.is_empty() {
        None
    } else {
        Some(Evidence {
            screenshot_png_base64: None,
            dom_snippet: None,
            url: None,
            console_errors: collected_logs
                .into_iter()
                .map(|text| ConsoleEntry {
                    level: "log".into(),
                    text,
                })
                .collect(),
            network_failures: Vec::new(),
            omitted: Vec::new(),
            visual_diff: None,
            page_title: None,
            recent_requests: Vec::new(),
        })
    };

    Ok(ScriptOutput {
        outcome: StepOutcome {
            locator: None,
            evidence,
        },
        var_writes,
    })
}
