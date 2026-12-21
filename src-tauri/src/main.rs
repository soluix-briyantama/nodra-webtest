//! noj-test desktop shell. Wiring only; behavior lives in the inner crates.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(test)]
mod command_names;
mod commands;
mod dto;
mod state;
mod update;

use std::sync::{Arc, Mutex};

use noj_store::{
    AppSettingsStore, Deps, KeyringSecretStore, RecentWorkspaces, StdFileSystem, SystemClock,
    WorkspaceTrustStore,
};
use tauri::Manager;

fn main() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let fs = Arc::new(StdFileSystem);
            let clock = Arc::new(SystemClock);
            let dir = app.path().app_data_dir()?;
            app.manage(state::AppState {
                current: Arc::new(Mutex::new(None)),
                recent: Arc::new(RecentWorkspaces::new(fs.clone(), clock.clone(), &dir)),
                settings: Arc::new(AppSettingsStore::new(fs.clone(), &dir)),
                trust: Arc::new(WorkspaceTrustStore::new(fs.clone(), &dir)),
                secrets: Arc::new(KeyringSecretStore::new()),
                pending_update: Arc::new(Mutex::new(None)),
                deps: Deps { fs, clock },
                op_lock: Arc::new(Mutex::new(())),
                run: Arc::new(Mutex::new(None)),
                recorder: Arc::new(Mutex::new(None)),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::workspace_pick_folder,
            commands::workspace_create,
            commands::workspace_open,
            commands::workspace_recent,
            commands::workspace_close,
            commands::file_reload,
            commands::file_keep_edits,
            commands::test_list,
            commands::test_create,
            commands::test_read,
            commands::test_apply_edit,
            commands::test_save,
            commands::test_validate,
            commands::test_reload,
            commands::test_keep_edits,
            commands::run_start,
            commands::run_control,
            commands::browser_detect,
            commands::profile_list,
            commands::profile_save,
            commands::run_get,
            commands::history_list,
            commands::run_delete,
            commands::secret_list,
            commands::secret_set,
            commands::secret_bind,
            commands::secret_delete,
            commands::element_list,
            commands::element_save,
            commands::element_delete,
            commands::element_usage,
            commands::locator_test,
            commands::try_step,
            commands::run_replace_and_resume,
            commands::picker_start,
            commands::picker_stop,
            commands::record_start,
            commands::record_control,
            commands::draft_list,
            commands::draft_commit,
            commands::draft_discard,
            update::app_settings_get,
            update::app_settings_set_update_check,
            update::update_check,
            update::update_install,
            commands::env_list,
            commands::env_save,
            commands::env_delete,
            commands::report_export,
            commands::retention_prune,
            commands::ffmpeg_detect,
            commands::suite_list,
            commands::suite_save,
            commands::suite_delete,
            commands::suite_run_start,
            commands::baseline_accept,
            commands::heal_list_proposals,
            commands::heal_accept_promotion,
            commands::locator_health_list,
            commands::import_preview_side,
            commands::import_preview_katalon,
            commands::import_commit,
            commands::export_snippet,
            commands::workspace_export_zip,
            commands::workspace_preview_zip,
            commands::workspace_import_zip,
            commands::workspace_trust_status,
            commands::workspace_trust_accept,
        ])
        .build(tauri::generate_context!());
    match result {
        Ok(app) => app.run(|_, event| {
            // SEC-12: no launched browser outlives the app. Exit fires after the last window closes.
            if matches!(event, tauri::RunEvent::Exit) {
                noj_driver::launch::kill_all();
            }
        }),
        Err(_) => std::process::exit(1),
    }
}

#[cfg(test)]
mod tests {
    /// `COMMANDS` (build manifest) must list exactly the handler names above.
    #[test]
    fn command_names_match_handler_list() {
        let src = include_str!("main.rs");
        let body = src
            .split("generate_handler![")
            .nth(1)
            .and_then(|s| s.split(']').next())
            .unwrap();
        let names: Vec<&str> = body
            .split(',')
            .filter_map(|s| s.trim().rsplit("::").next().filter(|n| !n.is_empty()))
            .collect();
        assert_eq!(names, super::command_names::COMMANDS);
    }
}
