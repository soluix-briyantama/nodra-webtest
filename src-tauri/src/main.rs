//! Testlite desktop shell. Wiring only; behavior lives in the inner crates.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if tauri::Builder::default()
        .run(tauri::generate_context!())
        .is_err()
    {
        std::process::exit(1);
    }
}
