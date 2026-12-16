//! IPC commands. Thin: validate, call `tl-store`, map to DTOs. Bodies run on the blocking pool.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;
use tl_core::{EditCommand, ErrorCode};
use tl_store::{new_workspace_id, ChangeSink, OpenWorkspace, WorkspaceChange};

use crate::dto::{
    EditResultDto, IpcError, RecentEntryDto, TestDocDto, TestSummaryDto, ValidationIssueDto,
    WorkspaceChangedDto, WorkspaceInfoDto,
};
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
    let old = lock(&state.current)?.replace(ws);
    // Drop outside the guard: joins the writer thread and stops the watcher.
    drop(old);
    Ok(info.into())
}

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
    blocking(move || {
        let _op = lock(&op_lock)?;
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
