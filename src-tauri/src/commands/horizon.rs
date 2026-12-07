//! Gens-Horizon cloud sync engine commands.

use crate::{AppState, horizon};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, State};

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum HorizonArgsInput {
    List(Vec<String>),
    Single(String),
    None(()),
}

impl HorizonArgsInput {
    fn into_vec(self) -> Vec<String> {
        match self {
            Self::List(v) if !v.is_empty() => v,
            Self::Single(s) if !s.is_empty() => vec![s],
            _ => vec!["--status".into()],
        }
    }
}

#[tauri::command]
pub async fn cmd_install_horizon(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    horizon::install_horizon(&app, &state.http).await
}

#[tauri::command]
pub fn cmd_get_horizon_settings() -> Value {
    horizon::get_horizon_settings()
}

#[tauri::command]
pub fn cmd_save_horizon_settings(settings: Value) -> Value {
    match horizon::save_horizon_settings(&settings) {
        Ok(v) => v,
        Err(e) => json!({ "success": false, "error": e }),
    }
}

#[tauri::command]
pub async fn cmd_check_horizon_status(
    state: State<'_, AppState>,
    force_bypass_cache: Option<bool>,
) -> Result<Value, String> {
    let offline = state.offline_mode.load(Ordering::SeqCst);
    Ok(horizon::check_horizon_status_online(
        &state.http,
        offline,
        force_bypass_cache.unwrap_or(false),
    )
    .await)
}

#[tauri::command]
pub async fn cmd_call_horizon(
    app: AppHandle,
    state: State<'_, AppState>,
    args: Option<HorizonArgsInput>,
) -> Result<Value, String> {
    let args_vec = args
        .map(HorizonArgsInput::into_vec)
        .unwrap_or_else(|| vec!["--status".into()]);
    horizon::run_horizon_args(&app, &state.http, &args_vec, None, false).await
}

#[tauri::command]
pub async fn cmd_horizon_set_e2e_key(
    app: AppHandle,
    state: State<'_, AppState>,
    passphrase: String,
) -> Result<Value, String> {
    if !passphrase.is_empty() && passphrase.chars().count() < 12 {
        return Ok(json!({
            "success": false,
            "error": "La phrase secrète E2E doit contenir au moins 12 caractères."
        }));
    }
    horizon::run_horizon_args(
        &app,
        &state.http,
        &["--set-e2e-key".into()],
        Some(&passphrase),
        true,
    )
    .await
}

#[tauri::command]
pub async fn cmd_horizon_get_e2e_key(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    horizon::run_horizon_args(&app, &state.http, &["--get-e2e-key".into()], None, true).await
}

#[tauri::command]
pub async fn cmd_horizon_disconnect(provider: Option<String>) -> Result<Value, String> {
    let _guard = horizon::horizon_queue().lock().await;
    Ok(horizon::disconnect_horizon(provider.as_deref()))
}

#[tauri::command]
pub async fn cmd_rename_horizon_instance(
    old_safe_name: String,
    new_safe_name: String,
) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || {
        horizon::rename_horizon_instance_state(&old_safe_name, &new_safe_name)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_read_horizon_json(category: String, file: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || horizon::read_horizon_json(&category, &file))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_write_horizon_json(
    category: String,
    file: String,
    data: Value,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || horizon::write_horizon_json(&category, &file, &data))
        .await
        .map_err(|e| e.to_string())?
}
