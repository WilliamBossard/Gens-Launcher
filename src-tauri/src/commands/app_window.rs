//! Typed fire-and-forget application, window, updater, Discord, and game-launch commands
//! (migrated from the legacy `ipc_send` channel dispatcher).

use crate::{AppState, system};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, State};

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JumpListItem {
    pub name: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordButton {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum DiscordActivityInput {
    Action(String),
    Activity {
        #[serde(default)]
        details: Option<String>,
        #[serde(default)]
        state: Option<String>,
        #[serde(default, rename = "startTimestamp")]
        start_timestamp: Option<u64>,
        #[serde(default, rename = "largeImageKey")]
        large_image_key: Option<String>,
        #[serde(default, rename = "largeImageText")]
        large_image_text: Option<String>,
        #[serde(default, rename = "smallImageKey")]
        small_image_key: Option<String>,
        #[serde(default, rename = "smallImageText")]
        small_image_text: Option<String>,
        #[serde(default)]
        buttons: Option<Vec<DiscordButton>>,
    },
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchGameOpts {
    #[serde(default)]
    pub instance_id: Option<String>,
    #[serde(default)]
    pub instance_name: Option<String>,
    #[serde(default)]
    pub root: Option<String>,
    #[serde(default)]
    pub java_path: Option<String>,
    #[serde(default)]
    pub version: Option<Value>,
    #[serde(default)]
    pub memory: Option<Value>,
    #[serde(default)]
    pub authorization: Option<Value>,
    #[serde(default)]
    pub forge: Option<String>,
    #[serde(default)]
    pub quick_play: Option<Value>,
    #[serde(default)]
    pub overrides: Option<Value>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

#[tauri::command]
pub fn cmd_set_auto_download(state: State<'_, AppState>, enabled: bool) {
    state.updater.set_auto_download(enabled);
}

#[tauri::command]
pub fn cmd_set_offline_mode(state: State<'_, AppState>, offline: bool) {
    state.offline_mode.store(offline, Ordering::SeqCst);
}

#[tauri::command]
pub fn cmd_download_update(app: AppHandle, state: State<'_, AppState>) {
    let upd = Arc::clone(&state.updater);
    let http = state.http.clone();
    tauri::async_runtime::spawn(async move {
        upd.download_update(&app, &http).await;
    });
}

#[tauri::command]
pub fn cmd_confirm_update(state: State<'_, AppState>) {
    state.updater.confirm_update();
}

#[tauri::command]
pub fn cmd_hide_window(app: AppHandle, state: State<'_, AppState>) {
    state.renderer_shown.store(true, Ordering::SeqCst);
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(w) = app_handle.get_webview_window("main") {
            #[cfg(target_os = "linux")]
            let _ = w.set_skip_taskbar(true);
            let _ = w.hide();
        }
    });
}

#[tauri::command]
pub fn cmd_minimize_window(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.minimize();
    }
}

#[tauri::command]
pub fn cmd_show_window(app: AppHandle, state: State<'_, AppState>) {
    state.renderer_shown.store(true, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("main") {
        #[cfg(target_os = "linux")]
        let _ = w.set_skip_taskbar(false);
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[tauri::command]
pub fn cmd_overlay_ready(app: AppHandle, state: State<'_, AppState>) {
    cmd_show_window(app, state);
}

#[tauri::command]
pub fn cmd_restore_main_window(app: AppHandle, state: State<'_, AppState>) {
    state.renderer_shown.store(true, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("main") {
        use tauri::{LogicalSize, Size};
        #[cfg(target_os = "linux")]
        let _ = w.set_skip_taskbar(false);
        let _ = w.set_decorations(true);
        let _ = w.set_resizable(true);
        let _ = w.set_maximizable(true);
        let _ = w.set_min_size(Some(Size::Logical(LogicalSize::new(1000.0, 600.0))));
        let _ = w.set_size(Size::Logical(LogicalSize::new(1200.0, 800.0)));
        let _ = w.center();
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[tauri::command]
pub fn cmd_restart_app(app: AppHandle, state: State<'_, AppState>) {
    state.updater.restart_and_install(&app);
}

#[tauri::command]
pub fn cmd_relaunch_app(app: AppHandle) {
    app.restart();
}

#[tauri::command]
pub fn cmd_quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn cmd_update_jump_list(data: Vec<JumpListItem>) -> Result<(), String> {
    let val = serde_json::to_value(&data).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        system::update_jump_list(&val);
    });
    Ok(())
}

#[tauri::command]
pub fn cmd_launch_game(
    app: AppHandle,
    state: State<'_, AppState>,
    data: LaunchGameOpts,
) -> Result<(), String> {
    let val = serde_json::to_value(&data).map_err(|e| e.to_string())?;
    let game = Arc::clone(&state.game);
    let http = state.http.clone();
    tauri::async_runtime::spawn(async move {
        game.launch_game(app, http, val).await;
    });
    Ok(())
}

#[tauri::command]
pub fn cmd_update_discord(
    state: State<'_, AppState>,
    data: DiscordActivityInput,
) -> Result<(), String> {
    let val = serde_json::to_value(&data).map_err(|e| e.to_string())?;
    let discord = Arc::clone(&state.discord);
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = discord.update_activity(&val) {
            system::main_log(&format!("[Discord] Erreur update_activity : {}", e));
        }
    });
    Ok(())
}

#[tauri::command]
pub fn cmd_cancel_login_microsoft(state: State<'_, AppState>) {
    state.cancel_ms_auth.store(true, Ordering::SeqCst);
    crate::network::notify_ms_auth_cancel();
}

#[tauri::command]
pub fn cmd_set_taskbar_progress(app: AppHandle, progress: f64) {
    if let Some(w) = app.get_webview_window("main") {
        use tauri::window::{ProgressBarState, ProgressBarStatus};
        let pb = if progress < 0.0 {
            ProgressBarState {
                status: Some(ProgressBarStatus::None),
                progress: None,
            }
        } else {
            let norm = if progress > 0.0 && progress < 1.0 {
                (progress * 100.0).round() as u64
            } else {
                progress.round() as u64
            };
            ProgressBarState {
                status: Some(ProgressBarStatus::Normal),
                progress: Some(norm.min(100)),
            }
        };
        let _ = w.set_progress_bar(pb);
    }
}
