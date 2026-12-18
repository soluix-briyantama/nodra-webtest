/// Every IPC command. Read by `build.rs` (app manifest); mirrored in `main.rs` and
/// `capabilities/default.json`, checked by `scripts/check-ipc-manifest.mjs`.
pub const COMMANDS: &[&str] = &[
    "workspace_pick_folder",
    "workspace_create",
    "workspace_open",
    "workspace_recent",
    "workspace_close",
    "file_reload",
    "file_keep_edits",
    "test_list",
    "test_create",
    "test_read",
    "test_apply_edit",
    "test_save",
    "test_validate",
    "test_reload",
    "test_keep_edits",
    "run_start",
    "run_control",
    "browser_detect",
    "profile_list",
    "profile_save",
];
