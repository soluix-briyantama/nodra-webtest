//! Parallel suite runner: setup -> semaphore-bounded workers -> teardown (E09).
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use noj_core::run::{DriverError, RunError, RunErrorCode, RunSelection, RunStatus};
use noj_core::{
    Clock, ElementSource, FileSystem, LoginRateLimit, ResourceProbe, RunObserver, SecretStore,
    Test, TestSource,
};
use noj_driver::port::{BrowserDriver, CallCtx, StorageState};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::resource::{compute_worker_cap, WorkerCap};
use crate::{start, EnginePorts, RunRequest, TeeObserver};

/// Creates a fresh browser driver per suite worker (each worker owns its browser + temp profile).
#[async_trait]
pub trait DriverFactory: Send + Sync {
    async fn create(&self) -> Result<Arc<dyn BrowserDriver>, DriverError>;
}

/// Extra observer for one `(role, attempt, test)`, e.g. a history recorder.
pub type TestObserverFactory =
    Arc<dyn Fn(&str, u32, &Test) -> Option<Arc<dyn RunObserver>> + Send + Sync>;

#[derive(Clone)]
pub struct SuitePorts {
    pub test_observer: Option<TestObserverFactory>,
    pub clock: Arc<dyn Clock>,
    pub tests: Arc<dyn TestSource>,
    pub elements: Arc<dyn ElementSource>,
    pub fs: Arc<dyn FileSystem>,
    pub secrets: Arc<dyn SecretStore>,
    pub resource_probe: Arc<dyn ResourceProbe>,
}

pub struct SuiteRequest {
    pub run_id: String,
    pub suite_name: String,
    pub test_paths: Vec<String>,
    pub setup: Option<String>,
    pub teardown: Option<String>,
    pub requested_workers: Option<u32>,
    pub fail_fast: bool,
    pub retries: u32,
    pub login_rate_limit: Option<LoginRateLimit>,
    pub base_request: RunRequest,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SuiteTestOutcome {
    pub test_path: String,
    pub role: String,
    pub status: RunStatus,
    pub attempts: u32,
    pub flaky: bool,
    pub error: Option<RunError>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SuiteSummary {
    pub status: RunStatus,
    pub worker_cap: WorkerCap,
    pub outcomes: Vec<SuiteTestOutcome>,
    pub warnings: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
async fn run_one_test(
    factory: &Arc<dyn DriverFactory>,
    ports: &SuitePorts,
    base: &RunRequest,
    test_path: &str,
    role: &str,
    retries: u32,
    storage_in: Option<Arc<StorageState>>,
    export_storage: bool,
    observer: Arc<dyn RunObserver>,
    cancel: CancellationToken,
) -> (SuiteTestOutcome, Option<StorageState>, u32) {
    let test = match ports.tests.load(test_path) {
        Ok(mut t) => {
            if retries > 0 && t.retries.is_none() {
                t.retries = Some(retries);
            }
            t
        }
        Err(e) => {
            return (
                SuiteTestOutcome {
                    test_path: test_path.to_owned(),
                    role: role.to_owned(),
                    status: RunStatus::Errored,
                    attempts: 0,
                    flaky: false,
                    error: Some(RunError {
                        code: RunErrorCode::TestNotFound,
                        message: format!("failed to load test '{test_path}': {e:?}"),
                        expected: None,
                        actual: None,
                    }),
                },
                None,
                0,
            );
        }
    };

    let max_attempts = test.retries.unwrap_or(0).saturating_add(1);
    let mut attempts = 0u32;
    let mut final_status = RunStatus::Failed;
    let mut final_error = None;
    let mut exported_state: Option<StorageState> = None;
    let mut rate_hits = 0u32;

    while attempts < max_attempts {
        if cancel.is_cancelled() {
            final_status = RunStatus::Cancelled;
            break;
        }
        attempts += 1;
        let driver = match factory.create().await {
            Ok(d) => d,
            Err(e) => {
                final_status = RunStatus::Errored;
                final_error = Some(RunError {
                    code: RunErrorCode::BrowserGone,
                    message: format!("failed to create browser driver: {e}"),
                    expected: None,
                    actual: None,
                });
                break;
            }
        };

        if let Some(state) = storage_in.as_deref() {
            let cx = CallCtx {
                deadline: Duration::from_secs(5),
                cancel: cancel.clone(),
            };
            let _ = driver.import_storage_state(&cx, state).await;
        }

        let mut req = base.clone();
        req.test_path = test_path.to_owned();
        req.test = test.clone();
        req.test.retries = Some(0); // retries handled at suite-worker level so each retry gets a fresh driver
        req.selection = RunSelection::All;
        if role != "test" {
            // Data rows drive the tests; login-once setup and teardown run once.
            req.data_rows.clear();
        }

        let engine_ports = EnginePorts {
            driver: driver.clone(),
            clock: ports.clock.clone(),
            tests: ports.tests.clone(),
            elements: ports.elements.clone(),
            fs: ports.fs.clone(),
            secrets: ports.secrets.clone(),
        };

        let extra = ports
            .test_observer
            .as_ref()
            .and_then(|f| f(role, attempts, &test));
        let run_observer: Arc<dyn RunObserver> = match extra {
            Some(e) => Arc::new(TeeObserver::new(vec![observer.clone(), e])),
            None => observer.clone(),
        };
        let (handle, join) = start(engine_ports, req, run_observer);
        let cancel_watch = cancel.clone();
        let stopper = tokio::spawn(async move {
            cancel_watch.cancelled().await;
            handle.stop();
        });
        let summary = match join.await {
            Ok(s) => s,
            Err(e) => crate::RunSummary {
                status: RunStatus::Errored,
                error: Some(RunError {
                    code: RunErrorCode::Internal,
                    message: format!("worker panicked: {e}"),
                    expected: None,
                    actual: None,
                }),
                video_rel_path: None,
            },
        };
        stopper.abort();

        rate_hits = rate_hits.saturating_add(driver.rate_limit_hits());
        final_status = summary.status;
        final_error = summary.error;

        if final_status == RunStatus::Passed {
            if export_storage {
                let cx = CallCtx {
                    deadline: Duration::from_secs(5),
                    cancel: CancellationToken::new(),
                };
                if let Ok(st) = driver.export_storage_state(&cx).await {
                    exported_state = Some(st);
                }
            }
            break;
        }
        if matches!(final_status, RunStatus::Cancelled | RunStatus::Errored) {
            break;
        }
    }

    let flaky = final_status == RunStatus::Passed && attempts > 1;
    (
        SuiteTestOutcome {
            test_path: test_path.to_owned(),
            role: role.to_owned(),
            status: final_status,
            attempts,
            flaky,
            error: final_error,
        },
        exported_state,
        rate_hits,
    )
}

/// Runs a suite: sequential `setup` (exporting in-memory `StorageState`), parallel workers capped
/// by `ResourceProbe` + `login_rate_limit`, and sequential `teardown` (always runs even on failure).
pub async fn run_suite(
    factory: Arc<dyn DriverFactory>,
    ports: SuitePorts,
    req: SuiteRequest,
    observer: Arc<dyn RunObserver>,
    cancel: CancellationToken,
) -> SuiteSummary {
    let res = ports.resource_probe.probe();
    let worker_cap = compute_worker_cap(req.requested_workers, res, req.login_rate_limit.as_ref());
    let mut warnings = Vec::new();
    if let Some(reason) = &worker_cap.capped_reason {
        warnings.push(reason.clone());
    }
    if let Some(rl) = &req.login_rate_limit {
        if req.setup.is_none() && req.test_paths.len() as u32 > rl.max_logins {
            warnings.push(format!(
                "Suite has {} tests without login-once setup; may exceed environment loginRateLimit ({} logins / {}s)",
                req.test_paths.len(),
                rl.max_logins,
                rl.window_seconds
            ));
        }
    }

    let mut outcomes = Vec::new();
    let mut shared_storage: Option<Arc<StorageState>> = None;
    let mut setup_ok = true;
    let mut total_rate_hits = 0u32;

    // 1. Setup (sequential)
    if let Some(setup_path) = &req.setup {
        let (out, exported, hits) = run_one_test(
            &factory,
            &ports,
            &req.base_request,
            setup_path,
            "setup",
            req.retries,
            None,
            true,
            observer.clone(),
            cancel.clone(),
        )
        .await;
        total_rate_hits = total_rate_hits.saturating_add(hits);
        setup_ok = out.status == RunStatus::Passed;
        if let Some(st) = exported {
            shared_storage = Some(Arc::new(st));
        }
        outcomes.push(out);
    }

    // 2. Main tests (parallel across Semaphore)
    if setup_ok && !cancel.is_cancelled() {
        let sem = Arc::new(Semaphore::new(worker_cap.effective as usize));
        let fail_fast_tripped = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.child_token();
        let mut handles = Vec::with_capacity(req.test_paths.len());

        for path in &req.test_paths {
            let sem = sem.clone();
            let factory = factory.clone();
            let ports = ports.clone();
            let base = req.base_request.clone();
            let path = path.clone();
            let retries = req.retries;
            let storage = shared_storage.clone();
            let obs = observer.clone();
            let wc = worker_cancel.clone();
            let ff_flag = fail_fast_tripped.clone();
            let fail_fast = req.fail_fast;

            handles.push(tokio::spawn(async move {
                let Ok(_permit) = sem.acquire_owned().await else {
                    return None;
                };
                if wc.is_cancelled() || (fail_fast && ff_flag.load(Ordering::SeqCst)) {
                    return None;
                }
                let (out, _, hits) = run_one_test(
                    &factory,
                    &ports,
                    &base,
                    &path,
                    "test",
                    retries,
                    storage,
                    false,
                    obs,
                    wc.clone(),
                )
                .await;
                if fail_fast && out.status != RunStatus::Passed {
                    ff_flag.store(true, Ordering::SeqCst);
                    wc.cancel();
                }
                Some((out, hits))
            }));
        }

        for h in handles {
            if let Ok(Some((out, hits))) = h.await {
                total_rate_hits = total_rate_hits.saturating_add(hits);
                outcomes.push(out);
            }
        }
    }

    // 3. Teardown (always runs sequentially, even after setup/test failure)
    if let Some(teardown_path) = &req.teardown {
        let (out, _, hits) = run_one_test(
            &factory,
            &ports,
            &req.base_request,
            teardown_path,
            "teardown",
            0,
            shared_storage,
            false,
            observer,
            CancellationToken::new(),
        )
        .await;
        total_rate_hits = total_rate_hits.saturating_add(hits);
        outcomes.push(out);
    }

    if total_rate_hits > 0 {
        warnings.push(format!(
            "Detected {total_rate_hits} HTTP 429 rate-limit response(s) during suite execution"
        ));
    }

    let status = if cancel.is_cancelled() {
        RunStatus::Cancelled
    } else if outcomes.iter().any(|o| o.status == RunStatus::Errored) {
        RunStatus::Errored
    } else if outcomes.iter().any(|o| o.status == RunStatus::Failed) {
        RunStatus::Failed
    } else {
        RunStatus::Passed
    };

    SuiteSummary {
        status,
        worker_cap,
        outcomes,
        warnings,
    }
}
