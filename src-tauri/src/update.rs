//! Update-check commands. The only module allowed to touch the network (SEC-89, ADR-0016):
//! the check runs from Rust; the UI has no updater or network permission.
use std::sync::Arc;

use tauri::{AppHandle, State};
use tauri_plugin_updater::UpdaterExt;

use crate::dto::{AppSettingsDto, IpcError, UpdateInfoDto};
use crate::state::AppState;

/// Auto checks only run when the setting is on; a manual click always checks.
fn may_check(setting_on: bool, manual: bool) -> bool {
    manual || setting_on
}

#[tauri::command]
pub async fn app_settings_get(state: State<'_, AppState>) -> Result<AppSettingsDto, IpcError> {
    let settings = Arc::clone(&state.settings);
    tauri::async_runtime::spawn_blocking(move || Ok(AppSettingsDto::from(settings.get()?)))
        .await
        .map_err(|e| IpcError::new(noj_core::ErrorCode::Internal, e.to_string()))?
}

#[tauri::command]
pub async fn app_settings_set_update_check(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), IpcError> {
    let settings = Arc::clone(&state.settings);
    tauri::async_runtime::spawn_blocking(move || Ok(settings.set_update_check(enabled)?))
        .await
        .map_err(|e| IpcError::new(noj_core::ErrorCode::Internal, e.to_string()))?
}

#[tauri::command]
pub async fn update_check(
    app: AppHandle,
    state: State<'_, AppState>,
    manual: bool,
) -> Result<Option<UpdateInfoDto>, IpcError> {
    let setting = state.settings.get()?.update_check;
    if !may_check(setting, manual) {
        return Ok(None);
    }
    let update = app
        .updater()
        .map_err(updater_error)?
        .check()
        .await
        .map_err(updater_error)?;
    Ok(update.map(|u| {
        let dto = UpdateInfoDto {
            version: u.version.clone(),
            notes: u.body.clone(),
        };
        *state
            .pending_update
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(u);
        dto
    }))
}

#[tauri::command]
pub async fn update_install(app: AppHandle, state: State<'_, AppState>) -> Result<(), IpcError> {
    let update = state
        .pending_update
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .ok_or_else(|| {
            IpcError::new(
                noj_core::ErrorCode::UpdateFailed,
                "no update pending; check for updates first",
            )
        })?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(updater_error)?;
    app.restart();
}

fn updater_error(e: tauri_plugin_updater::Error) -> IpcError {
    IpcError::new(noj_core::ErrorCode::UpdateFailed, e.to_string())
}

#[cfg(test)]
mod tests {
    use super::may_check;

    #[test]
    fn auto_respects_setting_manual_always_checks() {
        assert!(!may_check(false, false));
        assert!(may_check(false, true));
        assert!(may_check(true, false));
    }
}
