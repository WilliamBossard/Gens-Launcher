//! OS, shell, clipboard, desktop shortcuts, file dialogs, diagnostics, and Discord RPC commands.

use super::wrap_success_result;
use crate::{AppState, network, system};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, State};

#[derive(Debug, Serialize)]
pub struct MemInfoResponse {
    pub totalmem: u64,
    pub freemem: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticOpts {
    #[serde(default)]
    pub dest_path: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct FileDialogFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

#[tauri::command]
pub fn cmd_get_mem_info() -> MemInfoResponse {
    let (totalmem, freemem) = system::get_mem_info();
    MemInfoResponse { totalmem, freemem }
}

#[tauri::command]
pub async fn cmd_open_external(app: AppHandle, url: String) -> Result<Value, String> {
    let res = tokio::task::spawn_blocking(move || system::open_external(&app, &url))
        .await
        .map_err(|e| e.to_string())?;
    Ok(wrap_success_result(res))
}

#[tauri::command]
pub fn cmd_open_path(app: AppHandle, path: String) -> Value {
    wrap_success_result(system::open_path(&app, &path))
}

#[tauri::command]
pub fn cmd_show_item_in_folder(app: AppHandle, path: String) -> Value {
    wrap_success_result(system::show_item_in_folder(&app, &path))
}

#[tauri::command]
pub fn cmd_write_clipboard(app: AppHandle, text: String) -> Value {
    system::write_clipboard(&app, &text)
}

#[tauri::command]
pub async fn cmd_get_folder_size(path: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || system::get_folder_size_cmd(&path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_duplicate_instance_folder(
    src_path: String,
    dest_path: String,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || system::duplicate_instance_folder(&src_path, &dest_path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn cmd_check_shortcut_exists(safe_name: String) -> Value {
    system::check_shortcut_exists(&safe_name)
}

#[tauri::command]
pub async fn cmd_create_desktop_shortcut(
    instance_name: String,
    icon_path: Option<String>,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        system::create_desktop_shortcut(&instance_name, icon_path.as_deref())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn cmd_delete_desktop_shortcut(instance_name: String) -> Value {
    system::delete_desktop_shortcut(&instance_name)
}

#[tauri::command]
pub async fn cmd_reconnect_discord(state: State<'_, AppState>) -> Result<Value, String> {
    let discord = std::sync::Arc::clone(&state.discord);
    tokio::task::spawn_blocking(move || match discord.connect() {
        Ok(()) => json!({ "success": true }),
        Err(e) => json!({ "success": false, "error": e }),
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_export_diagnostic(
    app: AppHandle,
    opts: Option<DiagnosticOpts>,
) -> Result<Value, String> {
    let val = serde_json::to_value(opts.unwrap_or_default()).map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || system::export_diagnostic(&app, &val))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_open_file_dialog(
    app: AppHandle,
    title: Option<String>,
    filters: Option<Vec<FileDialogFilter>>,
) -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || {
        use tauri_plugin_dialog::DialogExt;
        let mut builder = app.dialog().file();
        if let Some(ref t) = title
            && !t.trim().is_empty()
        {
            builder = builder.set_title(t);
        }
        if let Some(ref flist) = filters {
            for f in flist {
                let exts: Vec<&str> = f.extensions.iter().map(|s| s.as_str()).collect();
                if !exts.is_empty() {
                    builder = builder.add_filter(&f.name, &exts);
                }
            }
        }
        let picked = builder.blocking_pick_file();
        match picked.and_then(|fp| fp.into_path().ok()) {
            Some(path) => {
                let s = path.to_string_lossy().to_string();
                network::approve_copy_source(&s);
                Ok(Some(s))
            }
            None => Ok(None),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn cmd_consume_pending_auto_launch(state: State<'_, AppState>) -> Option<String> {
    state
        .pending_auto_launch
        .lock()
        .ok()
        .and_then(|mut g| g.take())
}
