//! IPC commands. Thin: validate, call `tl-store`, map to DTOs. Bodies run on the blocking pool.
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;
use tl_core::ErrorCode;
use tl_store::{new_workspace_id, ChangeSink, OpenWorkspace, WorkspaceChange};

use crate::dto::{IpcError, RecentEntryDto, WorkspaceChangedDto, WorkspaceInfoDto};
use crate::state::AppState;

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
    ws.watch(sink)?;
    let info = ws.info();
    // ponytail: recents are disposable (R1.2); a failed record never fails the open.
    let _ = state.recent.record(&info.root, &info.name);
    *lock(&state.current)? = Some(ws);
    Ok(info.into())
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
        let id = new_workspace_id()?;
        let ws = OpenWorkspace::create(&PathBuf::from(path), &name, id, state.deps.clone())?;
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
        let ws = OpenWorkspace::open(&PathBuf::from(path), state.deps.clone())?;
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
    blocking(move || {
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
