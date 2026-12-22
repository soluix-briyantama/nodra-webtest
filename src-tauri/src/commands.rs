//! IPC commands. Thin: validate, call `noj-store`, map to DTOs. Bodies run on the blocking pool.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use noj_core::{
    validate_secret_name, BrowserKind, EditCommand, ErrorCode, ResourceProbe, RunControl, RunError,
    RunErrorCode, RunEvent, RunObserver, RunSelection, RunStatus, Secret, DEFAULT_SECRET_ENV,
};
use noj_driver::cdp::{CdpDriver, Emulation};
use noj_driver::detect::{detect, DetectEnv};
use noj_driver::launch::BrowserProcess;
use noj_engine::{EnginePorts, RunRequest, TeeObserver};
use noj_store::{
    new_workspace_id, ChangeSink, LaunchedFrom, OpenWorkspace, RunKind, RunMeta, WorkspaceChange,
};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;

use crate::dto::{
    BrowserDetectionDto, EditResultDto, ElementEntryDto, ElementHealthDto, ElementUsageDto,
    EnvironmentDto, FfmpegStatusDto, HealProposalDto, HistoryCursorDto, HistoryFilterDto,
    HistoryPageDto, ImportCommitSummaryDto, ImportPreviewDto, ImportPreviewTestDto, IpcError,
    LocatorTestResultDto, NamedProfileDto, ProfileDto, ProfileListDto, ProfileSaveDto,
    PruneReportDto, RecentEntryDto, RecordControlDto, RecorderDraftDto, RecorderEventDto,
    ReportFormatDto, RunDetailDto, RunStartedDto, SecretEntryDto, SecretListDto, SuiteDto,
    SuiteRunStartedDto, TestDocDto, TestSummaryDto, ValidationIssueDto, WorkspaceChangedDto,
    WorkspaceInfoDto, WorkspaceTrustDto, ZipExportSummaryDto, ZipImportSummaryDto, ZipPreviewDto,
};
use crate::state::{request_stop, ActiveRecorder, AppState, RunClaim};

const CHANGED_EVENT: &str = "workspace-changed";

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, IpcError> + Send + 'static,
) -> Result<T, IpcError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| IpcError::new(ErrorCode::Internal, e.to_string()))?
}

fn lock<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>, IpcError> {
    m.lock()
        .map_err(|_| IpcError::new(ErrorCode::Internal, "workspace state lock poisoned"))
}

fn with_current<T>(
    current: &Mutex<Option<OpenWorkspace>>,
    f: impl FnOnce(&mut OpenWorkspace) -> Result<T, noj_store::StoreError>,
) -> Result<T, IpcError> {
    let mut guard = lock(current)?;
    let ws = guard
        .as_mut()
        .ok_or_else(|| IpcError::new(ErrorCode::NoOpenWorkspace, "no workspace is open"))?;
    Ok(f(ws)?)
}

/// Starts the watcher, records the recent entry and swaps the new workspace in.
fn install(
    app: &AppHandle,
    state: &AppState,
    mut ws: OpenWorkspace,
) -> Result<WorkspaceInfoDto, IpcError> {
    let handle = app.clone();
    let sink: ChangeSink = Arc::new(move |c: WorkspaceChange| {
        // ponytail: serialized by hand because the DTO is not Clone; a failed emit means the
        // window is gone, so the event is dropped.
        if let Ok(v) = serde_json::to_value(WorkspaceChangedDto::from(c)) {
            let _ = handle.emit(CHANGED_EVENT, v);
        }
    });
    // A run belongs to the workspace being replaced.
    stop_active_run(state);
    ws.watch(sink)?;
    let info = ws.info();
    let scan = noj_store::scan_workspace_scripts(&mut ws);
    let restricted = !state.trust.is_trusted(ws.canonical_root(), &scan);
    // ponytail: recents are disposable (R1.2); a failed record never fails the open.
    let _ = state.recent.record(&info.root, &info.name);
    let old = lock(&state.current)?.replace(ws);
    // Drop outside the guard: joins the writer thread and stops the watcher.
    drop(old);
    let mut dto: WorkspaceInfoDto = info.into();
    dto.restricted = restricted;
    dto.script_locations = scan.locations.into_iter().map(Into::into).collect();
    Ok(dto)
}

/// Asks the active run, if any, to stop. A poisoned lock means no run can be reached.
fn stop_active_run(state: &AppState) {
    request_stop(&state.run);
}

struct ChannelObserver(Channel<RunEvent>);

impl RunObserver for ChannelObserver {
    fn on_event(&self, event: RunEvent) {
        // ponytail: a failed send means the window is gone; the run ends via stop or completion.
        let _ = self.0.send(event);
    }
}

/// A suite run's channel: the engine's per-test `Finished` would read as the end of the suite.
struct SuiteObserver<O>(O);

impl<O: RunObserver> RunObserver for SuiteObserver<O> {
    fn on_event(&self, event: RunEvent) {
        if !matches!(event, RunEvent::Finished { .. }) {
            self.0.on_event(event);
        }
    }
}

#[cfg(test)]
mod suite_observer_tests {
    use super::*;

    struct Count(std::sync::atomic::AtomicUsize);
    impl RunObserver for Count {
        fn on_event(&self, _: RunEvent) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[test]
    fn per_test_finished_is_not_forwarded() {
        let observer = SuiteObserver(Count(Default::default()));
        observer.on_event(RunEvent::Finished {
            status: RunStatus::Passed,
            error: None,
            attempts: 1,
            duration_ms: 0,
        });
        observer.on_event(RunEvent::Resumed);
        assert_eq!(observer.0 .0.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}

/// Run settings stored with the run row. Never holds secrets.
fn settings_json(retries: Option<u32>, timeout_ms: u32, profile: Option<&str>) -> String {
    serde_json::json!({ "retries": retries, "timeoutMs": timeout_ms, "profile": profile })
        .to_string()
}

const DEFAULT_PAGE: u32 = 50;

/// IPC-edge check: workspace paths must be absolute.
fn require_absolute(path: &str) -> Result<PathBuf, IpcError> {
    if path.trim().is_empty() {
        return Err(IpcError::new(ErrorCode::InvalidArgument, "path is empty"));
    }
    let p = Path::new(path);
    if !p.is_absolute() {
        return Err(IpcError::new(
            ErrorCode::InvalidArgument,
            format!("path must be absolute: {path}"),
        ));
    }
    Ok(p.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_absolute_rejects_empty_and_relative() {
        for bad in ["", "  ", "rel", "./rel"] {
            let e = require_absolute(bad).unwrap_err();
            assert_eq!(e.code, ErrorCode::InvalidArgument, "{bad:?}");
        }
    }

    #[test]
    fn settings_json_has_the_three_keys_and_nulls() {
        let v: serde_json::Value = serde_json::from_str(&settings_json(None, 5000, None)).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"retries": null, "timeoutMs": 5000, "profile": null})
        );
        let v: serde_json::Value =
            serde_json::from_str(&settings_json(Some(2), 100, Some("mobile"))).unwrap();
        assert_eq!(v["retries"], 2);
        assert_eq!(v["profile"], "mobile");
    }

    #[test]
    fn require_absolute_accepts_absolute() {
        let abs = std::env::temp_dir();
        assert_eq!(require_absolute(abs.to_str().unwrap()).unwrap(), abs);
    }
}

#[tauri::command]
pub async fn workspace_pick_folder(app: AppHandle) -> Result<Option<String>, IpcError> {
    blocking(move || {
        let Some(picked) = app
            .dialog()
            .file()
            .set_title("Choose a folder")
            .blocking_pick_folder()
        else {
            return Ok(None);
        };
        let path = picked
            .into_path()
            .map_err(|e| IpcError::new(ErrorCode::InvalidPath, e.to_string()))?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
}

#[tauri::command]
pub async fn workspace_create(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    name: String,
) -> Result<WorkspaceInfoDto, IpcError> {
    let state = state.inner().clone();
    blocking(move || {
        let dir = require_absolute(&path)?;
        let _op = lock(&state.op_lock)?;
        let id = new_workspace_id()?;
        let ws = OpenWorkspace::create(&dir, &name, id, state.deps.clone())?;
        install(&app, &state, ws)
    })
    .await
}

#[tauri::command]
pub async fn workspace_open(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<WorkspaceInfoDto, IpcError> {
    let state = state.inner().clone();
    blocking(move || {
        let dir = require_absolute(&path)?;
        let _op = lock(&state.op_lock)?;
        let ws = OpenWorkspace::open(&dir, state.deps.clone())?;
        install(&app, &state, ws)
    })
    .await
}

#[tauri::command]
pub async fn workspace_recent(state: State<'_, AppState>) -> Result<Vec<RecentEntryDto>, IpcError> {
    let recent = Arc::clone(&state.recent);
    blocking(move || Ok(recent.list()?.into_iter().map(Into::into).collect())).await
}

#[tauri::command]
pub async fn workspace_close(state: State<'_, AppState>) -> Result<(), IpcError> {
    let current = Arc::clone(&state.current);
    let op_lock = Arc::clone(&state.op_lock);
    let run = Arc::clone(&state.run);
    blocking(move || {
        let _op = lock(&op_lock)?;
        request_stop(&run);
        // Dropping stops the watcher and the writer thread.
        let old = lock(&current)?.take();
        drop(old);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn file_reload(
    state: State<'_, AppState>,
    path: String,
    discard_edits: bool,
) -> Result<WorkspaceInfoDto, IpcError> {
    let current = Arc::clone(&state.current);
    let trust = Arc::clone(&state.trust);
    blocking(move || {
        with_current(&current, |ws| {
            let info = ws.reload_file(&path, discard_edits)?;
            let scan = noj_store::scan_workspace_scripts(ws);
            let restricted = !trust.is_trusted(ws.canonical_root(), &scan);
            let mut dto: WorkspaceInfoDto = info.into();
            dto.restricted = restricted;
            dto.script_locations = scan.locations.into_iter().map(Into::into).collect();
            Ok::<WorkspaceInfoDto, noj_store::StoreError>(dto)
        })
    })
    .await
}

#[tauri::command]
pub async fn file_keep_edits(state: State<'_, AppState>, path: String) -> Result<(), IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || with_current(&current, |ws| ws.keep_edits(&path))).await
}

#[tauri::command]
pub async fn test_list(state: State<'_, AppState>) -> Result<Vec<TestSummaryDto>, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        with_current(&current, |ws| ws.list_tests())
            .map(|v| v.into_iter().map(Into::into).collect())
    })
    .await
}

#[tauri::command]
pub async fn test_create(state: State<'_, AppState>, name: String) -> Result<TestDocDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || with_current(&current, |ws| ws.create_test(&name)).map(Into::into)).await
}

#[tauri::command]
pub async fn test_read(state: State<'_, AppState>, path: String) -> Result<TestDocDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || with_current(&current, |ws| ws.read_test(&path)).map(Into::into)).await
}

#[tauri::command]
pub async fn test_apply_edit(
    state: State<'_, AppState>,
    path: String,
    command: EditCommand,
) -> Result<EditResultDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        with_current(&current, |ws| ws.apply_edit(&path, command))
            .map(|(view, applied)| EditResultDto::new(view, applied))
    })
    .await
}

#[tauri::command]
pub async fn test_save(state: State<'_, AppState>, path: String) -> Result<TestDocDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || with_current(&current, |ws| ws.save_test(&path)).map(Into::into)).await
}

#[tauri::command]
pub async fn test_validate(
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<ValidationIssueDto>, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        with_current(&current, |ws| ws.validate_test(&path))
            .map(|v| v.into_iter().map(Into::into).collect())
    })
    .await
}

#[tauri::command]
pub async fn test_reload(
    state: State<'_, AppState>,
    path: String,
    discard_edits: bool,
) -> Result<TestDocDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        with_current(&current, |ws| ws.reload_test(&path, discard_edits)).map(Into::into)
    })
    .await
}

#[tauri::command]
pub async fn test_keep_edits(state: State<'_, AppState>, path: String) -> Result<(), IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || with_current(&current, |ws| ws.keep_test_edits(&path))).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn run_start(
    state: State<'_, AppState>,
    path: String,
    selection: RunSelection,
    environment: Option<String>,
    data_path: Option<String>,
    record_video: Option<bool>,
    video_mode: Option<noj_core::VideoMode>,
    screenshot_mode: Option<noj_core::ScreenshotMode>,
    on_event: Channel<RunEvent>,
) -> Result<RunStartedDto, IpcError> {
    let video_mode = video_mode.unwrap_or(if record_video.unwrap_or(false) {
        noj_core::VideoMode::OnFailure
    } else {
        noj_core::VideoMode::Off
    });
    let screenshot_mode = screenshot_mode.unwrap_or(noj_core::ScreenshotMode::OnFailure);
    let state = state.inner().clone();
    let run_id = noj_store::new_run_id()?;
    // Claim before connecting so a losing start never opens a browser tab; freed on every early return.
    let claim = RunClaim::try_claim(&state.run, &run_id)
        .ok_or_else(|| IpcError::new(ErrorCode::RunInProgress, "a run is already active"))?;
    let current = Arc::clone(&state.current);
    let test_path = path.clone();
    let env_opt = environment.filter(|s| !s.trim().is_empty());
    let data_opt = data_path.filter(|s| !s.trim().is_empty());
    let (snap, data_rows) = blocking(move || {
        with_current(&current, |ws| {
            let snap = ws.run_snapshot_with_env(&path, env_opt.as_deref())?;
            let rows = match data_opt.as_deref() {
                Some(dp) => ws.load_data_file(dp)?,
                None => Vec::new(),
            };
            Ok((snap, rows))
        })
    })
    .await?;
    let env = DetectEnv::from_process();
    let fs = state.deps.fs.clone();
    let detect_env = env.clone();
    let det = blocking(move || Ok(detect(fs.as_ref(), &detect_env))).await?;
    let wanted = snap
        .profile
        .browser
        .as_deref()
        .and_then(BrowserKind::from_name);
    let (driver, browser_name, browser_version): (
        Arc<dyn noj_driver::port::BrowserDriver>,
        String,
        String,
    ) = match wanted {
        Some(k @ (BrowserKind::Firefox | BrowserKind::Safari)) => {
            let wd = noj_driver::webdriver::WebDriverDriver::launch(
                k,
                &snap.profile,
                snap.test_id_attribute.clone(),
            )
            .await
            .map_err(|e| IpcError::new(ErrorCode::BrowserLaunchFailed, e.to_string()))?;
            (Arc::new(wd), k.display_name().to_owned(), "unknown".into())
        }
        _ => {
            let Some(found) = det.choose(wanted) else {
                let msg = match (det.is_empty(), wanted) {
                    (false, Some(k)) => format!("{} is not installed", k.display_name()),
                    _ => "no Chrome or Edge was found".to_owned(),
                };
                return Err(IpcError::new(ErrorCode::BrowserUnavailable, msg));
            };
            let process = BrowserProcess::launch(found, &snap.profile, &env)
                .await
                .map_err(|e| IpcError::new(ErrorCode::BrowserLaunchFailed, e.to_string()))?;
            let cdp = CdpDriver::connect_launched(
                process,
                snap.test_id_attribute.clone(),
                Emulation::from_profile(&snap.profile),
            )
            .await
            .map_err(|e| {
                IpcError::new(
                    ErrorCode::BrowserLaunchFailed,
                    format!("could not start the browser session: {e}"),
                )
            })?;
            (
                Arc::new(cdp),
                found.name.clone(),
                found.version.clone().unwrap_or_else(|| "unknown".into()),
            )
        }
    };
    let meta = RunMeta {
        run_id: run_id.clone(),
        kind: RunKind::Test,
        target: test_path.clone(),
        launched_from: LaunchedFrom::Gui,
        environment: snap.environment.clone(),
        profile: snap.profile_name.clone(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        browser_name,
        browser_version,
        settings_json: settings_json(
            snap.test.retries,
            snap.default_timeout_ms,
            snap.profile_name.as_deref(),
        ),
        test_id: snap.test.id.as_str().to_owned(),
        test_name: snap.test.name.clone(),
    };
    let current = Arc::clone(&state.current);
    // ponytail: recording failures never abort a run and are not shown in the UI; the run row stays as far as written, a later open marks a still-`running` row errored.
    let snap_root = snap.workspace_root.clone();
    // A workspace swapped in while the browser launched must not receive this run.
    let recorder = blocking(move || {
        with_current(&current, |ws| {
            if ws.canonical_root() == snap_root {
                ws.start_recording(meta)
            } else {
                Ok(None)
            }
        })
    })
    .await
    .ok()
    .flatten();
    let ports = EnginePorts {
        driver: driver.clone(),
        clock: state.deps.clock.clone(),
        tests: Arc::new(snap.test_source),
        elements: Arc::new(snap.element_source),
        fs: state.deps.fs.clone(),
        secrets: state.secrets.clone(),
    };
    let req = RunRequest {
        run_id: run_id.clone(),
        test_path,
        test: snap.test,
        selection,
        workspace_id: snap.workspace_id,
        cli_overrides: Default::default(),
        workspace_vars: snap.variables,
        env_vars: snap.env_vars,
        secret_env: snap
            .environment
            .unwrap_or_else(|| DEFAULT_SECRET_ENV.into()),
        secret_names: snap.secret_names,
        env_secret_names: snap.env_secret_names,
        data_rows,
        seed: None,
        locator_order: snap.locator_order,
        interactive: true,
        allow_scripts: with_current(&state.current, |ws| {
            let scan = noj_store::scan_workspace_scripts(ws);
            Ok::<bool, noj_store::StoreError>(state.trust.is_trusted(ws.canonical_root(), &scan))
        })
        .unwrap_or(false),
        pause_on_failure: false,
        video_mode,
        screenshot_mode,
        default_timeout_ms: snap.default_timeout_ms,
        workspace_root: snap.workspace_root,
    };
    // The engine closes its driver when it ends; no fallible step remains after the connect.
    let on_panic = on_event.clone();
    let mut members: Vec<Arc<dyn RunObserver>> = vec![Arc::new(ChannelObserver(on_event))];
    if let Some(r) = recorder.clone() {
        members.push(r);
    }
    let (handle, join) = noj_engine::start(ports, req, Arc::new(TeeObserver::new(members)));
    claim.set_handle(handle, driver);
    tauri::async_runtime::spawn(async move {
        // The claim frees the slot when this task ends, panic or not.
        let _claim = claim;
        let joined = join.await;
        if let Some(r) = recorder {
            // History is complete before the run slot is freed.
            let _ = tauri::async_runtime::spawn_blocking(move || r.finish()).await;
        }
        if joined.is_err() {
            // ponytail: best-effort send; a closed window just drops it
            let _ = on_panic.send(RunEvent::Finished {
                status: RunStatus::Errored,
                error: Some(RunError {
                    code: RunErrorCode::Internal,
                    message: "the run stopped unexpectedly".into(),
                    expected: None,
                    actual: None,
                }),
                attempts: 1,
                duration_ms: 0,
            });
        }
    });
    Ok(RunStartedDto { run_id })
}

#[tauri::command]
pub async fn browser_detect(state: State<'_, AppState>) -> Result<BrowserDetectionDto, IpcError> {
    let fs = state.deps.fs.clone();
    blocking(move || {
        Ok(BrowserDetectionDto::from(&detect(
            fs.as_ref(),
            &DetectEnv::from_process(),
        )))
    })
    .await
}

#[tauri::command]
pub async fn profile_list(state: State<'_, AppState>) -> Result<ProfileListDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        with_current(&current, |ws| {
            let (profiles, default_profile) = ws.list_profiles();
            Ok(ProfileListDto {
                profiles: profiles
                    .iter()
                    .map(|(name, p)| NamedProfileDto {
                        name: name.clone(),
                        profile: ProfileDto::from(p),
                    })
                    .collect(),
                default_profile,
                read_only: ws.info().read_only.is_some(),
            })
        })
    })
    .await
}

#[tauri::command]
pub async fn profile_save(
    state: State<'_, AppState>,
    name: String,
    profile: ProfileDto,
    make_default: bool,
) -> Result<ProfileSaveDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        with_current(&current, |ws| {
            ws.save_profile(&name, profile.into_core(), make_default)
        })
        .map(|r| ProfileSaveDto {
            saved: r.saved,
            issues: r.issues,
        })
    })
    .await
}

#[tauri::command]
pub async fn run_get(state: State<'_, AppState>, run_id: String) -> Result<RunDetailDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || with_current(&current, |ws| ws.get_run(&run_id)).map(Into::into)).await
}

#[tauri::command]
pub async fn history_list(
    state: State<'_, AppState>,
    filter: HistoryFilterDto,
    cursor: Option<HistoryCursorDto>,
    limit: Option<u32>,
) -> Result<HistoryPageDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        let filter = filter.into();
        let cursor = cursor.map(Into::into);
        with_current(&current, |ws| {
            ws.list_history(&filter, cursor.as_ref(), limit.unwrap_or(DEFAULT_PAGE))
        })
        .map(Into::into)
    })
    .await
}

#[tauri::command]
pub async fn run_delete(state: State<'_, AppState>, run_id: String) -> Result<(), IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || with_current(&current, |ws| ws.delete_run(&run_id))).await
}

#[tauri::command]
pub async fn run_control(
    state: State<'_, AppState>,
    run_id: String,
    control: RunControl,
) -> Result<(), IpcError> {
    let g = lock(&state.run)?;
    let run = g.as_ref().filter(|r| r.id == run_id);
    if let (Some(r), RunControl::Stop) = (run, &control) {
        r.cancel.cancel();
    }
    match run.and_then(|r| r.handle.as_ref()) {
        Some(h) => {
            h.control(control);
            Ok(())
        }
        // A suite run has no handle; its stop went through the token above.
        None if run.is_some() && matches!(control, RunControl::Stop) => Ok(()),
        None => Err(IpcError::new(
            ErrorCode::InvalidArgument,
            format!("no active run: {run_id}"),
        )),
    }
}

#[tauri::command]
pub async fn secret_list(state: State<'_, AppState>) -> Result<SecretListDto, IpcError> {
    let current = Arc::clone(&state.current);
    let secrets = Arc::clone(&state.secrets);
    blocking(move || {
        let (ws_id, names, read_only) = with_current(&current, |ws| {
            let info = ws.info();
            Ok((info.id, ws.secret_names(), info.read_only.is_some()))
        })?;
        let mut entries = Vec::with_capacity(names.len());
        for name in names {
            let is_set = match ws_id.as_ref() {
                Some(id) => secrets
                    .exists(id, DEFAULT_SECRET_ENV, &name)
                    .map_err(noj_store::StoreError::from)?,
                None => false,
            };
            entries.push(SecretEntryDto { name, is_set });
        }
        Ok(SecretListDto {
            secrets: entries,
            read_only,
        })
    })
    .await
}

#[tauri::command]
pub async fn secret_set(
    state: State<'_, AppState>,
    name: String,
    value: String,
) -> Result<SecretEntryDto, IpcError> {
    let current = Arc::clone(&state.current);
    let secrets = Arc::clone(&state.secrets);
    blocking(move || {
        validate_secret_name(&name).map_err(noj_store::StoreError::from)?;
        let secret = Secret::new(value).map_err(noj_store::StoreError::from)?;
        let ws_id = with_current(&current, |ws| {
            ws.bind_secret(&name)?;
            ws.info()
                .id
                .ok_or_else(|| noj_store::StoreError::InvalidArgument("workspace has no id".into()))
        })?;
        secrets
            .set(&ws_id, DEFAULT_SECRET_ENV, &name, &secret)
            .map_err(noj_store::StoreError::from)?;
        drop(secret);
        Ok(SecretEntryDto { name, is_set: true })
    })
    .await
}

#[tauri::command]
pub async fn secret_bind(
    state: State<'_, AppState>,
    name: String,
) -> Result<SecretEntryDto, IpcError> {
    let current = Arc::clone(&state.current);
    let secrets = Arc::clone(&state.secrets);
    blocking(move || {
        validate_secret_name(&name).map_err(noj_store::StoreError::from)?;
        let ws_id = with_current(&current, |ws| {
            ws.bind_secret(&name)?;
            Ok(ws.info().id)
        })?;
        let is_set = match ws_id.as_ref() {
            Some(id) => secrets
                .exists(id, DEFAULT_SECRET_ENV, &name)
                .map_err(noj_store::StoreError::from)?,
            None => false,
        };
        Ok(SecretEntryDto { name, is_set })
    })
    .await
}

#[tauri::command]
pub async fn secret_delete(
    state: State<'_, AppState>,
    name: String,
    unbind: bool,
) -> Result<(), IpcError> {
    let current = Arc::clone(&state.current);
    let secrets = Arc::clone(&state.secrets);
    blocking(move || {
        let ws_id = with_current(&current, |ws| {
            let id = ws.info().id;
            if unbind {
                ws.unbind_secret(&name)?;
            }
            Ok(id)
        })?;
        if let Some(id) = ws_id.as_ref() {
            secrets
                .delete(id, DEFAULT_SECRET_ENV, &name)
                .map_err(noj_store::StoreError::from)?;
        }
        Ok(())
    })
    .await
}

fn to_element_dto(s: noj_store::StoredElement) -> ElementEntryDto {
    let fragile = s
        .entry
        .locators
        .iter()
        .any(|l| !noj_core::fragile_reasons(l).is_empty());
    let locators_json = serde_json::to_string(&s.entry.locators).unwrap_or_else(|_| "[]".into());
    ElementEntryDto {
        key: s.key,
        file: s.file,
        name: s.name,
        description: s.entry.description,
        locators_json,
        fragile,
    }
}

#[tauri::command]
pub async fn element_list(state: State<'_, AppState>) -> Result<Vec<ElementEntryDto>, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        let items = with_current(&current, |ws| ws.list_elements())?;
        Ok(items.into_iter().map(to_element_dto).collect())
    })
    .await
}

#[tauri::command]
pub async fn element_save(
    state: State<'_, AppState>,
    key: String,
    description: Option<String>,
    locators_json: String,
) -> Result<ElementEntryDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        let locators: Vec<noj_core::Locator> = serde_json::from_str(&locators_json)
            .map_err(|e| IpcError::new(ErrorCode::InvalidArgument, format!("bad locators: {e}")))?;
        let entry = noj_core::ElementEntry {
            description,
            locators,
            extra: Default::default(),
        };
        let saved = with_current(&current, |ws| ws.save_element(&key, entry))?;
        Ok(to_element_dto(saved))
    })
    .await
}

#[tauri::command]
pub async fn element_delete(state: State<'_, AppState>, key: String) -> Result<(), IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || with_current(&current, |ws| ws.delete_element(&key))).await
}

#[tauri::command]
pub async fn element_usage(
    state: State<'_, AppState>,
    key: String,
) -> Result<Vec<ElementUsageDto>, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        let items = with_current(&current, |ws| ws.element_usage(&key))?;
        Ok(items
            .into_iter()
            .map(|u| ElementUsageDto {
                test_path: u.test_path,
                step_id: u.step_id,
                step_index: u.step_index,
            })
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn locator_test(
    state: State<'_, AppState>,
    locator_json: String,
) -> Result<LocatorTestResultDto, IpcError> {
    let locator: noj_core::Locator = serde_json::from_str(&locator_json)
        .map_err(|e| IpcError::new(ErrorCode::InvalidArgument, format!("bad locator: {e}")))?;
    let driver = {
        let g = lock(&state.run)?;
        g.as_ref().and_then(|r| r.driver.clone())
    }
    .ok_or_else(|| {
        IpcError::new(
            ErrorCode::InvalidArgument,
            "start or pause a run first to test locators in the browser",
        )
    })?;
    let masker = noj_engine::Masker::new();
    let res = noj_engine::test_locator(
        &*driver,
        &masker,
        &locator,
        std::time::Duration::from_secs(5),
    )
    .await
    .map_err(|e| IpcError::new(ErrorCode::Internal, e.to_string()))?;
    Ok(LocatorTestResultDto {
        count: res.count,
        samples: res.samples,
    })
}

#[tauri::command]
pub async fn try_step(
    state: State<'_, AppState>,
    run_id: String,
    step_json: String,
) -> Result<(), IpcError> {
    let step: noj_core::Step = serde_json::from_str(&step_json)
        .map_err(|e| IpcError::new(ErrorCode::InvalidArgument, format!("bad step: {e}")))?;
    let g = lock(&state.run)?;
    match g
        .as_ref()
        .filter(|r| r.id == run_id)
        .and_then(|r| r.handle.as_ref())
    {
        Some(h) => {
            h.try_step(step);
            Ok(())
        }
        None => Err(IpcError::new(
            ErrorCode::InvalidArgument,
            format!("no active run: {run_id}"),
        )),
    }
}

#[tauri::command]
pub async fn run_replace_and_resume(
    state: State<'_, AppState>,
    run_id: String,
    step_json: String,
) -> Result<(), IpcError> {
    let step: noj_core::Step = serde_json::from_str(&step_json)
        .map_err(|e| IpcError::new(ErrorCode::InvalidArgument, format!("bad step: {e}")))?;
    let g = lock(&state.run)?;
    match g
        .as_ref()
        .filter(|r| r.id == run_id)
        .and_then(|r| r.handle.as_ref())
    {
        Some(h) => {
            h.replace_and_resume(step);
            Ok(())
        }
        None => Err(IpcError::new(
            ErrorCode::InvalidArgument,
            format!("no active run: {run_id}"),
        )),
    }
}

#[tauri::command]
pub async fn picker_start(state: State<'_, AppState>) -> Result<(), IpcError> {
    let driver = {
        let g = lock(&state.run)?;
        g.as_ref().and_then(|r| r.driver.clone())
    }
    .ok_or_else(|| {
        IpcError::new(
            ErrorCode::InvalidArgument,
            "start or pause a run first to use the element picker",
        )
    })?;
    let cx = noj_driver::port::CallCtx::timeout(std::time::Duration::from_secs(5));
    driver
        .start_picker(&cx)
        .await
        .map_err(|e| IpcError::new(ErrorCode::Internal, e.to_string()))
}

#[tauri::command]
pub async fn picker_stop(state: State<'_, AppState>) -> Result<(), IpcError> {
    let driver = {
        let g = lock(&state.run)?;
        g.as_ref().and_then(|r| r.driver.clone())
    };
    if let Some(driver) = driver {
        let cx = noj_driver::port::CallCtx::timeout(std::time::Duration::from_secs(3));
        let _ = driver.stop_picker(&cx).await;
    }
    Ok(())
}

fn step_summary(step: &noj_core::Step) -> String {
    if let Some(v) = &step.value {
        format!("{} {}", step.action.name(), v)
    } else if let Some(el) = step.target.as_ref().and_then(|t| t.element.as_ref()) {
        format!("{} {el}", step.action.name())
    } else {
        step.action.name().to_owned()
    }
}

#[tauri::command]
pub async fn record_start(
    state: State<'_, AppState>,
    url: String,
    on_event: Channel<RecorderEventDto>,
) -> Result<(), IpcError> {
    {
        let g = lock(&state.recorder)?;
        if g.is_some() {
            return Err(IpcError::new(
                ErrorCode::RunInProgress,
                "a recording session is already active",
            ));
        }
    }
    let current = Arc::clone(&state.current);
    let (profile, test_id_attr, locator_order) = blocking(move || {
        with_current(&current, |ws| {
            let (profiles, default_name) = ws.list_profiles();
            let profile = default_name
                .as_deref()
                .and_then(|n| {
                    profiles
                        .iter()
                        .find(|(k, _)| k == n)
                        .map(|(_, p)| p.clone())
                })
                .unwrap_or_default();
            Ok((profile, "data-testid".to_owned(), Vec::new()))
        })
    })
    .await?;

    let env = DetectEnv::from_process();
    let fs = state.deps.fs.clone();
    let detect_env = env.clone();
    let det = blocking(move || Ok(detect(fs.as_ref(), &detect_env))).await?;
    let wanted = profile.browser.as_deref().and_then(BrowserKind::from_name);
    let Some(found) = det.choose(wanted) else {
        return Err(IpcError::new(
            ErrorCode::BrowserUnavailable,
            "no Chrome or Edge was found",
        ));
    };
    let proc = BrowserProcess::launch(found, &profile, &env)
        .await
        .map_err(|e| IpcError::new(ErrorCode::BrowserLaunchFailed, e.to_string()))?;
    let driver = CdpDriver::connect_launched(proc, test_id_attr, Emulation::from_profile(&profile))
        .await
        .map_err(|e| IpcError::new(ErrorCode::BrowserLaunchFailed, e.to_string()))?;
    let driver: Arc<dyn noj_driver::port::BrowserDriver> = Arc::new(driver);

    let cx = noj_driver::port::CallCtx::timeout(std::time::Duration::from_secs(30));
    if !url.trim().is_empty() {
        driver
            .navigate(&cx, url.trim())
            .await
            .map_err(|e| IpcError::new(ErrorCode::Internal, e.to_string()))?;
    }
    let raw_rx = driver
        .start_recording(&cx)
        .await
        .map_err(|e| IpcError::new(ErrorCode::Internal, e.to_string()))?;

    let service = noj_engine::RecorderService::new(
        url.clone(),
        locator_order,
        Arc::new(noj_engine::Masker::new()),
    );
    let chan = on_event.clone();
    let (handle, join) = noj_engine::spawn_recorder(service, raw_rx, move |ev| {
        let dto = match ev {
            noj_engine::RecorderEvent::Started { start_url } => {
                RecorderEventDto::Started { start_url }
            }
            noj_engine::RecorderEvent::StepAdded { step } => RecorderEventDto::StepAdded {
                summary: step_summary(&step),
                step_id: step.id,
                action: step.action.name().to_owned(),
            },
            noj_engine::RecorderEvent::StepUpdated { step } => RecorderEventDto::StepUpdated {
                summary: step_summary(&step),
                step_id: step.id,
                action: step.action.name().to_owned(),
            },
            noj_engine::RecorderEvent::StepRemoved { step_id } => {
                RecorderEventDto::StepRemoved { step_id }
            }
            noj_engine::RecorderEvent::SecretPlaceholderSuggested { step_id, name } => {
                RecorderEventDto::SecretPlaceholderSuggested { step_id, name }
            }
            noj_engine::RecorderEvent::Paused => RecorderEventDto::Paused,
            noj_engine::RecorderEvent::Resumed => RecorderEventDto::Resumed,
            noj_engine::RecorderEvent::Stopped { .. } => return,
        };
        let _ = chan.send(dto);
    });

    {
        let mut g = lock(&state.recorder)?;
        *g = Some(ActiveRecorder { handle });
    }

    let rec_slot = Arc::clone(&state.recorder);
    let current_ws = Arc::clone(&state.current);
    let clock = Arc::clone(&state.deps.clock);
    tauri::async_runtime::spawn(async move {
        let steps = join.await.unwrap_or_default();
        let cx = noj_driver::port::CallCtx::timeout(std::time::Duration::from_secs(3));
        let _ = driver.stop_recording(&cx).await;
        let _ = driver.close(&cx).await;
        if let Ok(mut g) = rec_slot.lock() {
            *g = None;
        }
        let step_count = steps.len();
        let draft_id = if step_count > 0 {
            let id = noj_store::new_run_id()
                .map(|r| format!("draft_{r}"))
                .unwrap_or_else(|_| "draft_0".into());
            let draft = noj_store::RecorderDraft {
                id: id.clone(),
                created_at: noj_core::format_utc_millis(clock.now_utc_millis()),
                start_url: url,
                steps,
            };
            let saved =
                blocking(move || with_current(&current_ws, |ws| ws.save_draft(draft))).await;
            if saved.is_ok() {
                Some(id)
            } else {
                None
            }
        } else {
            None
        };
        let _ = on_event.send(RecorderEventDto::Stopped {
            draft_id,
            step_count,
        });
    });

    Ok(())
}

#[tauri::command]
pub async fn record_control(
    state: State<'_, AppState>,
    control: RecordControlDto,
) -> Result<(), IpcError> {
    let g = lock(&state.recorder)?;
    let Some(active) = g.as_ref() else {
        return Err(IpcError::new(
            ErrorCode::InvalidArgument,
            "no active recording session",
        ));
    };
    let ctrl = match control {
        RecordControlDto::Pause => noj_engine::RecorderControl::Pause,
        RecordControlDto::Resume => noj_engine::RecorderControl::Resume,
        RecordControlDto::UndoLast => noj_engine::RecorderControl::UndoLast,
        RecordControlDto::Stop => noj_engine::RecorderControl::Stop,
    };
    active.handle.send(ctrl);
    Ok(())
}

#[tauri::command]
pub async fn draft_list(state: State<'_, AppState>) -> Result<Vec<RecorderDraftDto>, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        let drafts = with_current(&current, |ws| ws.list_drafts())?;
        Ok(drafts
            .into_iter()
            .map(|d| RecorderDraftDto {
                id: d.id,
                created_at: d.created_at,
                start_url: d.start_url,
                step_count: d.steps.len(),
            })
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn draft_commit(
    state: State<'_, AppState>,
    draft_id: String,
    test_name: String,
) -> Result<TestDocDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        with_current(&current, |ws| ws.commit_draft(&draft_id, &test_name)).map(Into::into)
    })
    .await
}

#[tauri::command]
pub async fn draft_discard(state: State<'_, AppState>, draft_id: String) -> Result<(), IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || with_current(&current, |ws| ws.delete_draft(&draft_id))).await
}

#[tauri::command]
pub async fn env_list(state: State<'_, AppState>) -> Result<Vec<EnvironmentDto>, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        let envs = with_current(&current, |ws| ws.list_environments())?;
        Ok(envs.into_iter().map(Into::into).collect())
    })
    .await
}

#[tauri::command]
pub async fn env_save(
    state: State<'_, AppState>,
    env: EnvironmentDto,
) -> Result<EnvironmentDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        let model: noj_core::EnvironmentFile = env.into();
        with_current(&current, |ws| ws.save_environment(&model))?;
        Ok(model.into())
    })
    .await
}

#[tauri::command]
pub async fn env_delete(state: State<'_, AppState>, name: String) -> Result<(), IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || with_current(&current, |ws| ws.delete_environment(&name))).await
}

#[tauri::command]
pub async fn report_export(
    state: State<'_, AppState>,
    run_id: String,
    format: ReportFormatDto,
    dest_path: Option<String>,
) -> Result<String, IpcError> {
    let current = Arc::clone(&state.current);
    let fs = state.deps.fs.clone();
    blocking(move || {
        with_current(&current, |ws| {
            let detail = ws.get_run(&run_id)?;
            let (ext, fmt) = match format {
                ReportFormatDto::Html => ("html", noj_store::ReportFormat::Html),
                ReportFormatDto::Junit => ("xml", noj_store::ReportFormat::Junit),
                ReportFormatDto::Json => ("json", noj_store::ReportFormat::Json),
                ReportFormatDto::Markdown => ("md", noj_store::ReportFormat::Markdown),
            };
            let dest = match dest_path.filter(|s| !s.trim().is_empty()) {
                Some(p) => std::path::PathBuf::from(p),
                None => ws
                    .canonical_root()
                    .join(".noj-test")
                    .join("reports")
                    .join(format!("{run_id}.{ext}")),
            };
            noj_store::export_report(&detail, fmt, &dest, fs.as_ref())?;
            Ok(dest.to_string_lossy().into_owned())
        })
    })
    .await
}

#[tauri::command]
pub async fn retention_prune(state: State<'_, AppState>) -> Result<PruneReportDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        let rep = with_current(&current, |ws| ws.prune_configured_runs())?;
        Ok(PruneReportDto {
            runs_deleted: rep.runs_deleted,
            files_deleted: rep.files_deleted,
        })
    })
    .await
}

#[tauri::command]
pub async fn ffmpeg_detect() -> Result<FfmpegStatusDto, IpcError> {
    blocking(move || Ok(noj_driver::video::detect_ffmpeg().into())).await
}

#[tauri::command]
pub async fn suite_list(state: State<'_, AppState>) -> Result<Vec<SuiteDto>, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        let suites = with_current(&current, |ws| ws.list_suites())?;
        Ok(suites.into_iter().map(Into::into).collect())
    })
    .await
}

#[tauri::command]
pub async fn suite_save(state: State<'_, AppState>, suite: SuiteDto) -> Result<SuiteDto, IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || {
        let model: noj_core::SuiteFile = suite.into();
        with_current(&current, |ws| ws.save_suite(&model))?;
        Ok(model.into())
    })
    .await
}

#[tauri::command]
pub async fn suite_delete(state: State<'_, AppState>, name: String) -> Result<(), IpcError> {
    let current = Arc::clone(&state.current);
    blocking(move || with_current(&current, |ws| ws.delete_suite(&name))).await
}

struct CdpDriverFactory {
    browser: noj_driver::detect::DetectedBrowser,
    profile: noj_core::Profile,
    env: DetectEnv,
    test_id_attribute: String,
}

#[async_trait::async_trait]
impl noj_engine::scheduler::DriverFactory for CdpDriverFactory {
    async fn create(
        &self,
    ) -> Result<Arc<dyn noj_driver::port::BrowserDriver>, noj_core::DriverError> {
        if matches!(
            self.browser.kind,
            BrowserKind::Firefox | BrowserKind::Safari
        ) {
            let wd = noj_driver::webdriver::WebDriverDriver::launch(
                self.browser.kind,
                &self.profile,
                self.test_id_attribute.clone(),
            )
            .await?;
            return Ok(Arc::new(wd));
        }
        let process = BrowserProcess::launch(&self.browser, &self.profile, &self.env)
            .await
            .map_err(|e| noj_core::DriverError::Protocol(e.to_string()))?;
        let driver = CdpDriver::connect_launched(
            process,
            self.test_id_attribute.clone(),
            Emulation::from_profile(&self.profile),
        )
        .await
        .map_err(|e| noj_core::DriverError::Protocol(e.to_string()))?;
        Ok(Arc::new(driver))
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn suite_run_start(
    state: State<'_, AppState>,
    name: String,
    environment: Option<String>,
    profile: Option<String>,
    workers: Option<u32>,
    record_video: Option<bool>,
    video_mode: Option<noj_core::VideoMode>,
    screenshot_mode: Option<noj_core::ScreenshotMode>,
    on_event: Channel<RunEvent>,
) -> Result<SuiteRunStartedDto, IpcError> {
    let video_mode = video_mode.unwrap_or(if record_video.unwrap_or(false) {
        noj_core::VideoMode::OnFailure
    } else {
        noj_core::VideoMode::Off
    });
    let screenshot_mode = screenshot_mode.unwrap_or(noj_core::ScreenshotMode::OnFailure);
    let state = state.inner().clone();
    let run_id = noj_store::new_run_id()?;
    let claim = RunClaim::try_claim(&state.run, &run_id)
        .ok_or_else(|| IpcError::new(ErrorCode::RunInProgress, "a run is already active"))?;
    let current = Arc::clone(&state.current);
    let suite_name = name.clone();
    let env_override = environment.filter(|s| !s.trim().is_empty());
    let profile_override = profile.filter(|s| !s.trim().is_empty());

    let (
        suite,
        test_paths,
        ws_id,
        ws_vars,
        ws_secrets,
        env_name,
        env_vars,
        env_secrets,
        rate_limit,
        chosen_profile,
        default_timeout_ms,
        test_id_attribute,
        locator_order,
        test_source,
        element_source,
        workspace_root,
    ) = blocking(move || {
        with_current(&current, |ws| {
            let mut suite = ws.read_suite(&name)?;
            let test_paths = ws.resolve_suite_tests(&suite)?;
            if test_paths.is_empty() {
                return Err(noj_store::StoreError::InvalidArgument(format!(
                    "suite '{}' matched zero tests",
                    suite.name
                )));
            }
            let eff_env = env_override
                .or_else(|| suite.environment.clone())
                .or_else(|| {
                    ws.manifest()
                        .and_then(|w| w.settings.as_ref())
                        .and_then(|s| s.default_environment.clone())
                });
            let (env_vars, env_secrets, rate_limit) = if let Some(en) = &eff_env {
                let ef = ws.read_environment(en)?;
                let mut v = ef.variables;
                if let Some(bu) = ef.base_url {
                    v.entry("base_url".to_owned()).or_insert(bu);
                }
                (v, ef.secrets, ef.login_rate_limit)
            } else {
                (Default::default(), Default::default(), None)
            };
            let (profiles, default_prof) = ws.list_profiles();
            let prof_name = profile_override
                .or_else(|| suite.profile.clone())
                .or(default_prof);
            suite.profile.clone_from(&prof_name);
            let chosen_profile = prof_name
                .as_deref()
                .and_then(|n| {
                    profiles
                        .iter()
                        .find(|(k, _)| k == n)
                        .map(|(_, p)| p.clone())
                })
                .unwrap_or_default();
            let manifest = ws.manifest();
            let settings = manifest.and_then(|w| w.settings.as_ref());
            let default_timeout_ms = settings.and_then(|s| s.timeout_ms).unwrap_or(10_000);
            let test_id_attribute = settings
                .and_then(|s| s.test_id_attribute.clone())
                .unwrap_or_else(|| "data-testid".to_owned());
            let locator_order =
                noj_core::resolve_locator_order(settings.and_then(|s| s.locator_order.as_deref()));
            let ws_id = manifest.map(|w| w.id.clone());
            let ws_vars = manifest.map(|w| w.variables.clone()).unwrap_or_default();
            let ws_secrets = manifest.map(|w| w.secrets.clone()).unwrap_or_default();
            let test_source = noj_store::FsTestSource {
                fs: ws.deps().fs.clone(),
                root: ws.workspace_root().clone(),
            };
            let element_source =
                noj_store::FsElementSource::load(&*ws.deps().fs, ws.workspace_root())?;
            let workspace_root = ws.canonical_root().to_path_buf();
            Ok((
                suite,
                test_paths,
                ws_id,
                ws_vars,
                ws_secrets,
                eff_env,
                env_vars,
                env_secrets,
                rate_limit,
                chosen_profile,
                default_timeout_ms,
                test_id_attribute,
                locator_order,
                test_source,
                element_source,
                workspace_root,
            ))
        })
    })
    .await?;

    let env = DetectEnv::from_process();
    let fs = state.deps.fs.clone();
    let detect_env = env.clone();
    let det = blocking(move || Ok(detect(fs.as_ref(), &detect_env))).await?;
    let wanted = chosen_profile
        .browser
        .as_deref()
        .and_then(BrowserKind::from_name);
    let Some(found) = det.choose(wanted).cloned() else {
        return Err(IpcError::new(
            ErrorCode::BrowserUnavailable,
            "no Chrome or Edge was found",
        ));
    };

    let probe = Arc::new(noj_engine::resource::SysResourceProbe);
    let req_workers = workers.or_else(|| suite.workers.as_ref().and_then(|w| w.requested_count()));
    let cap =
        noj_engine::resource::compute_worker_cap(req_workers, probe.probe(), rate_limit.as_ref());
    let mut warnings = Vec::new();
    if let Some(r) = &cap.capped_reason {
        warnings.push(r.clone());
    }

    let meta = RunMeta {
        run_id: run_id.clone(),
        kind: RunKind::Suite,
        target: suite_name.clone(),
        launched_from: LaunchedFrom::Gui,
        environment: env_name.clone(),
        profile: suite.profile.clone(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        browser_name: found.name.clone(),
        browser_version: found.version.clone().unwrap_or_else(|| "unknown".into()),
        settings_json: settings_json(suite.retries, default_timeout_ms, suite.profile.as_deref()),
        test_id: String::new(),
        test_name: String::new(),
    };
    let current = Arc::clone(&state.current);
    let root = workspace_root.clone();
    // ponytail: recording failures never abort a run; a workspace swapped in meanwhile gets no run.
    let recorder = blocking(move || {
        with_current(&current, |ws| {
            if ws.canonical_root() == root {
                ws.start_suite_recording(meta)
            } else {
                Ok(None)
            }
        })
    })
    .await
    .ok()
    .flatten()
    .map(Arc::new);
    let test_observer = recorder.clone().map(|rec| {
        Arc::new(move |role: &str, attempt: u32, test: &noj_core::Test| {
            rec.test(role, attempt, test.id.as_str())
                .map(|r| r as Arc<dyn RunObserver>)
        }) as noj_engine::scheduler::TestObserverFactory
    });

    let factory = Arc::new(CdpDriverFactory {
        browser: found,
        profile: chosen_profile,
        env,
        test_id_attribute,
    });
    let suite_ports = noj_engine::scheduler::SuitePorts {
        test_observer,
        clock: state.deps.clock.clone(),
        tests: Arc::new(test_source),
        elements: Arc::new(element_source),
        fs: state.deps.fs.clone(),
        secrets: state.secrets.clone(),
        resource_probe: probe,
    };
    let placeholder_test = noj_core::Test::new(noj_store::new_test_id()?, suite_name.clone());
    let base_request = RunRequest {
        run_id: run_id.clone(),
        test_path: String::new(),
        test: placeholder_test,
        selection: RunSelection::All,
        workspace_id: ws_id,
        cli_overrides: Default::default(),
        workspace_vars: ws_vars,
        env_vars,
        secret_env: env_name.unwrap_or_else(|| DEFAULT_SECRET_ENV.into()),
        secret_names: ws_secrets,
        env_secret_names: env_secrets,
        data_rows: Vec::new(),
        seed: None,
        locator_order,
        interactive: true,
        allow_scripts: with_current(&state.current, |ws| {
            let scan = noj_store::scan_workspace_scripts(ws);
            Ok::<bool, noj_store::StoreError>(state.trust.is_trusted(ws.canonical_root(), &scan))
        })
        .unwrap_or(false),
        pause_on_failure: false,
        video_mode,
        screenshot_mode,
        default_timeout_ms,
        workspace_root,
    };
    let suite_req = noj_engine::scheduler::SuiteRequest {
        run_id: run_id.clone(),
        suite_name,
        test_paths,
        setup: suite.setup,
        teardown: suite.teardown,
        requested_workers: req_workers,
        fail_fast: suite.fail_fast.unwrap_or(false),
        retries: suite.retries.unwrap_or(0),
        login_rate_limit: rate_limit,
        base_request,
    };

    let observer: Arc<dyn RunObserver> = Arc::new(SuiteObserver(ChannelObserver(on_event.clone())));
    let cancel = claim.cancel_token();
    tauri::async_runtime::spawn(async move {
        let _claim = claim;
        let summary =
            noj_engine::scheduler::run_suite(factory, suite_ports, suite_req, observer, cancel)
                .await;
        if let Some(rec) = recorder {
            let status = summary.status;
            let failures: Vec<(String, String, String)> = summary
                .outcomes
                .into_iter()
                .filter_map(|o| Some((o.test_path, o.role, o.error?.message)))
                .collect();
            // ponytail: a failed history write is not shown; the next open marks the run errored.
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let refs: Vec<_> = failures
                    .iter()
                    .map(|(p, r, m)| (p.as_str(), r.as_str(), m.as_str()))
                    .collect();
                rec.finish(status, &refs)
            })
            .await;
        }
        let _ = on_event.send(RunEvent::Finished {
            status: summary.status,
            error: None,
            attempts: 1,
            duration_ms: 0,
        });
    });

    Ok(SuiteRunStartedDto {
        run_id,
        effective_workers: cap.effective,
        workers_capped_reason: cap.capped_reason,
        warnings,
    })
}

#[tauri::command]
pub fn baseline_accept(
    state: State<'_, AppState>,
    name: String,
    png_base64: String,
) -> Result<String, IpcError> {
    with_current(&state.current, |ws| ws.accept_baseline(&name, &png_base64))
}

#[tauri::command]
pub fn heal_list_proposals(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<Vec<HealProposalDto>, IpcError> {
    with_current(&state.current, |ws| {
        ws.list_heal_proposals(&run_id)
            .map(|list| list.into_iter().map(HealProposalDto::from).collect())
    })
}

#[tauri::command]
pub fn heal_accept_promotion(
    state: State<'_, AppState>,
    element_key: String,
    locator_json: String,
) -> Result<ElementEntryDto, IpcError> {
    let locator: noj_core::Locator = serde_json::from_str(&locator_json).map_err(|e| {
        IpcError::new(
            ErrorCode::InvalidArgument,
            format!("invalid locator JSON: {e}"),
        )
    })?;
    with_current(&state.current, |ws| {
        ws.apply_heal_promotion(&element_key, locator)
            .map(to_element_dto)
    })
}

#[tauri::command]
pub fn locator_health_list(
    state: State<'_, AppState>,
    limit: Option<u32>,
) -> Result<Vec<ElementHealthDto>, IpcError> {
    with_current(&state.current, |ws| {
        ws.list_unstable_elements(limit.unwrap_or(50))
            .map(|list| list.into_iter().map(ElementHealthDto::from).collect())
    })
}

fn preview_from_report(
    ws: &noj_store::OpenWorkspace,
    report: &noj_core::ImportReport,
) -> ImportPreviewDto {
    let rels: Vec<String> = report.tests.iter().map(|(p, _)| p.clone()).collect();
    let conflicts = noj_store::detect_conflicts(ws.workspace_root(), &rels);
    ImportPreviewDto {
        tests: report
            .tests
            .iter()
            .map(|(rel_path, t)| ImportPreviewTestDto {
                rel_path: rel_path.clone(),
                name: t.name.clone(),
                step_count: u32::try_from(t.steps.len()).unwrap_or(u32::MAX),
            })
            .collect(),
        conflicts,
        unmapped: report.unmapped.clone(),
        warnings: report.warnings.clone(),
    }
}

#[tauri::command]
pub fn import_preview_side(
    state: State<'_, AppState>,
    content: String,
) -> Result<ImportPreviewDto, IpcError> {
    let report = noj_core::parse_side_json(&content)
        .map_err(|e| IpcError::new(ErrorCode::InvalidArgument, e.to_string()))?;
    with_current(&state.current, |ws| Ok(preview_from_report(ws, &report)))
}

#[tauri::command]
pub fn import_preview_katalon(
    state: State<'_, AppState>,
    name: String,
    content: String,
) -> Result<ImportPreviewDto, IpcError> {
    let report = noj_core::parse_katalon_script(&name, &content);
    with_current(&state.current, |ws| Ok(preview_from_report(ws, &report)))
}

#[tauri::command]
pub fn import_commit(
    state: State<'_, AppState>,
    kind: String,
    name: Option<String>,
    content: String,
    overwrite: std::collections::BTreeMap<String, bool>,
) -> Result<ImportCommitSummaryDto, IpcError> {
    let report = match kind.as_str() {
        "side" => noj_core::parse_side_json(&content)
            .map_err(|e| IpcError::new(ErrorCode::InvalidArgument, e.to_string()))?,
        "katalon" => {
            noj_core::parse_katalon_script(name.as_deref().unwrap_or("Katalon Test"), &content)
        }
        other => {
            return Err(IpcError::new(
                ErrorCode::InvalidArgument,
                format!("unsupported import kind '{other}'"),
            ));
        }
    };
    with_current(&state.current, |ws| {
        let sum = noj_store::commit_import_report(
            &*state.deps.fs,
            ws.workspace_root(),
            &report,
            &overwrite,
        )?;
        Ok(ImportCommitSummaryDto {
            written_tests: sum.written_tests,
            written_elements: sum.written_elements,
            skipped: sum.skipped,
        })
    })
}

#[tauri::command]
pub fn export_snippet(
    state: State<'_, AppState>,
    test_path: String,
    language: String,
) -> Result<noj_core::SnippetExport, IpcError> {
    with_current(&state.current, |ws| {
        let view = ws.read_test(&test_path)?;
        let test = view.test.ok_or_else(|| {
            noj_store::StoreError::InvalidArgument(format!("test '{test_path}' is read-only"))
        })?;
        let el_src = noj_store::load_element_source(&state.deps.fs, ws.workspace_root())?;
        let out = match language.as_str() {
            "playwright-ts" => noj_core::export_playwright_ts(&test, &*el_src),
            "selenium-py" => noj_core::export_selenium_py(&test, &*el_src),
            other => {
                return Err(noj_store::StoreError::InvalidArgument(format!(
                    "unsupported snippet language '{other}'"
                )));
            }
        };
        Ok(out)
    })
}

#[tauri::command]
pub fn workspace_export_zip(
    state: State<'_, AppState>,
    out_path: String,
) -> Result<ZipExportSummaryDto, IpcError> {
    let dest = require_absolute(&out_path)?;
    with_current(&state.current, |ws| {
        let sum = noj_store::export_workspace_zip(ws.workspace_root(), &dest)?;
        Ok(ZipExportSummaryDto {
            out_path: sum.out_path,
            file_count: u32::try_from(sum.file_count).unwrap_or(u32::MAX),
            total_bytes: sum.total_bytes,
        })
    })
}

#[tauri::command]
pub fn workspace_preview_zip(
    state: State<'_, AppState>,
    zip_path: String,
) -> Result<ZipPreviewDto, IpcError> {
    let src = require_absolute(&zip_path)?;
    with_current(&state.current, |ws| {
        let prev = noj_store::preview_workspace_zip(ws.workspace_root(), &src)?;
        Ok(ZipPreviewDto {
            files: prev.files,
            conflicts: prev.conflicts,
        })
    })
}

#[tauri::command]
pub fn workspace_import_zip(
    state: State<'_, AppState>,
    zip_path: String,
    overwrite: std::collections::BTreeMap<String, bool>,
) -> Result<ZipImportSummaryDto, IpcError> {
    let src = require_absolute(&zip_path)?;
    with_current(&state.current, |ws| {
        let sum = noj_store::import_workspace_zip(
            &*state.deps.fs,
            ws.workspace_root(),
            &src,
            &overwrite,
        )?;
        Ok(ZipImportSummaryDto {
            written: sum.written,
            skipped: sum.skipped,
        })
    })
}

#[tauri::command]
pub fn workspace_trust_status(state: State<'_, AppState>) -> Result<WorkspaceTrustDto, IpcError> {
    with_current(&state.current, |ws| {
        let scan = noj_store::scan_workspace_scripts(ws);
        let restricted = !state.trust.is_trusted(ws.canonical_root(), &scan);
        Ok::<WorkspaceTrustDto, noj_store::StoreError>(WorkspaceTrustDto {
            restricted,
            scripts: scan.locations.into_iter().map(Into::into).collect(),
        })
    })
}

#[tauri::command]
pub fn workspace_trust_accept(state: State<'_, AppState>) -> Result<WorkspaceTrustDto, IpcError> {
    with_current(&state.current, |ws| {
        let scan = noj_store::scan_workspace_scripts(ws);
        if scan.has_scripts() {
            state.trust.trust(ws.canonical_root(), &scan.fingerprint)?;
        }
        Ok::<WorkspaceTrustDto, noj_store::StoreError>(WorkspaceTrustDto {
            restricted: false,
            scripts: scan.locations.into_iter().map(Into::into).collect(),
        })
    })
}
