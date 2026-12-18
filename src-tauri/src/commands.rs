//! IPC commands. Thin: validate, call `tl-store`, map to DTOs. Bodies run on the blocking pool.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;
use tl_core::{
    BrowserKind, EditCommand, ErrorCode, RunControl, RunError, RunErrorCode, RunEvent, RunObserver,
    RunSelection, RunStatus,
};
use tl_driver::cdp::{CdpDriver, Emulation};
use tl_driver::detect::{detect, DetectEnv};
use tl_driver::launch::BrowserProcess;
use tl_engine::{EnginePorts, RunRequest, TeeObserver};
use tl_store::{
    new_workspace_id, ChangeSink, LaunchedFrom, OpenWorkspace, RunKind, RunMeta, WorkspaceChange,
};

use crate::dto::{
    BrowserDetectionDto, EditResultDto, HistoryCursorDto, HistoryFilterDto, HistoryPageDto,
    IpcError, NamedProfileDto, ProfileDto, ProfileListDto, ProfileSaveDto, RecentEntryDto,
    RunDetailDto, RunStartedDto, TestDocDto, TestSummaryDto, ValidationIssueDto,
    WorkspaceChangedDto, WorkspaceInfoDto,
};
use crate::state::{request_stop, AppState, NoElements, RunClaim};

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
    f: impl FnOnce(&mut OpenWorkspace) -> Result<T, tl_store::StoreError>,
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
    // ponytail: recents are disposable (R1.2); a failed record never fails the open.
    let _ = state.recent.record(&info.root, &info.name);
    let old = lock(&state.current)?.replace(ws);
    // Drop outside the guard: joins the writer thread and stops the watcher.
    drop(old);
    Ok(info.into())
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
    blocking(move || {
        with_current(&current, |ws| ws.reload_file(&path, discard_edits)).map(Into::into)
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
pub async fn run_start(
    state: State<'_, AppState>,
    path: String,
    selection: RunSelection,
    on_event: Channel<RunEvent>,
) -> Result<RunStartedDto, IpcError> {
    let state = state.inner().clone();
    let run_id = tl_store::new_run_id()?;
    // Claim before connecting so a losing start never opens a browser tab; freed on every early return.
    let claim = RunClaim::try_claim(&state.run, &run_id)
        .ok_or_else(|| IpcError::new(ErrorCode::RunInProgress, "a run is already active"))?;
    let current = Arc::clone(&state.current);
    let test_path = path.clone();
    let snap = blocking(move || with_current(&current, |ws| ws.run_snapshot(&path))).await?;
    let env = DetectEnv::from_process();
    let fs = state.deps.fs.clone();
    let detect_env = env.clone();
    let det = blocking(move || Ok(detect(fs.as_ref(), &detect_env))).await?;
    let wanted = snap
        .profile
        .browser
        .as_deref()
        .and_then(BrowserKind::from_name);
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
    let driver = CdpDriver::connect_launched(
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
    let meta = RunMeta {
        run_id: run_id.clone(),
        kind: RunKind::Test,
        target: test_path.clone(),
        launched_from: LaunchedFrom::Gui,
        environment: None,
        profile: snap.profile_name.clone(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        browser_name: found.name.clone(),
        browser_version: found.version.clone().unwrap_or_else(|| "unknown".into()),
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
        driver: Arc::new(driver),
        clock: state.deps.clock.clone(),
        tests: Arc::new(snap.test_source),
        elements: Arc::new(NoElements),
        fs: state.deps.fs.clone(),
    };
    let req = RunRequest {
        run_id: run_id.clone(),
        test_path,
        test: snap.test,
        selection,
        workspace_vars: snap.variables,
        default_timeout_ms: snap.default_timeout_ms,
        workspace_root: snap.workspace_root,
    };
    // The engine closes its driver when it ends; no fallible step remains after the connect.
    let on_panic = on_event.clone();
    let mut members: Vec<Arc<dyn RunObserver>> = vec![Arc::new(ChannelObserver(on_event))];
    if let Some(r) = recorder {
        members.push(r);
    }
    let (handle, join) = tl_engine::start(ports, req, Arc::new(TeeObserver::new(members)));
    claim.set_handle(handle);
    tauri::async_runtime::spawn(async move {
        // The claim frees the slot when this task ends, panic or not.
        let _claim = claim;
        if join.await.is_err() {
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
    match g
        .as_ref()
        .filter(|r| r.id == run_id)
        .and_then(|r| r.handle.as_ref())
    {
        Some(h) => {
            h.control(control);
            Ok(())
        }
        None => Err(IpcError::new(
            ErrorCode::InvalidArgument,
            format!("no active run: {run_id}"),
        )),
    }
}
