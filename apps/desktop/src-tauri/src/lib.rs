//! Tauri shell: wires adapters into use cases and exposes them as commands.
//! Keep this crate thin; behavior lives in `crates/application` and `crates/domain`.

/// Returns the app version so the UI can show it (and to prove the IPC bridge works).
#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Starts the desktop application.
///
/// # Panics
/// Panics if Tauri fails to start (e.g. invalid `tauri.conf.json`), which is
/// unrecoverable at startup.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![app_version])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
