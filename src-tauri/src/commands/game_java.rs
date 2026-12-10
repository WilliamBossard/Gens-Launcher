//! Java runtime management, Minecraft loader/instance inspection, content, worlds, and crash analysis commands.

use crate::{AppState, archive, fs_ops, game, nbt, system};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, State};

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaInstallOpts {
    #[serde(default)]
    pub version: Option<u64>,
    #[serde(default, rename = "type")]
    pub image_type: Option<String>,
    #[serde(default)]
    pub progress_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum JavaDeleteOpts {
    Number(u64),
    Object {
        #[serde(default)]
        version: Option<u64>,
    },
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaScanOpts {
    #[serde(default)]
    pub force_refresh: Option<bool>,
}

#[tauri::command]
pub async fn cmd_check_java(java_path: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || game::check_java(&java_path))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_run_forge_installer(
    java_path: String,
    installer_path: String,
    root_path: String,
) -> Result<Value, String> {
    game::run_forge_installer(&java_path, &installer_path, &root_path).await
}

#[tauri::command]
pub async fn cmd_install_adoptium_java(
    app: AppHandle,
    state: State<'_, AppState>,
    opts: Option<JavaInstallOpts>,
) -> Result<Value, String> {
    let val = serde_json::to_value(opts.unwrap_or_default()).map_err(|e| e.to_string())?;
    game::install_adoptium_java(&app, &state.http, &val).await
}

#[tauri::command]
pub async fn cmd_delete_java(opts: JavaDeleteOpts) -> Result<Value, String> {
    let val = serde_json::to_value(&opts).unwrap_or(Value::Null);
    tokio::task::spawn_blocking(move || game::delete_java(&val))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_scan_java_versions(opts: Option<JavaScanOpts>) -> Result<Value, String> {
    let val = serde_json::to_value(opts.unwrap_or_default()).map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || game::scan_java_versions_with_opts(&val))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_get_still_running(state: State<'_, AppState>) -> Result<Value, String> {
    let game = std::sync::Arc::clone(&state.game);
    tokio::task::spawn_blocking(move || json!(game.still_running()))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_force_stop_game(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Value, String> {
    let game = std::sync::Arc::clone(&state.game);
    tokio::task::spawn_blocking(move || game.force_stop(Some(&app), &instance_id))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_collect_crash_logs(inst_dir: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || system::collect_crash_logs(&inst_dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_verify_repair_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_dir: String,
    version: String,
) -> Result<Value, String> {
    game::verify_repair_instance(Some(&app), &state.http, &instance_dir, &version).await
}

#[tauri::command]
pub async fn cmd_analyze_crash(
    inst_dir: String,
    ui_logs: Option<String>,
    exit_code: Option<i64>,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        system::analyze_crash(&inst_dir, ui_logs.as_deref().unwrap_or(""), exit_code)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_detect_required_java_version(
    state: State<'_, AppState>,
    instance_dir: String,
    mc_version: String,
    offline: Option<bool>,
) -> Result<u32, String> {
    let is_offline = offline.unwrap_or_else(|| state.offline_mode.load(Ordering::SeqCst));
    Ok(
        game::detect_required_java_version(&state.http, &instance_dir, &mc_version, is_offline)
            .await,
    )
}

#[tauri::command]
pub async fn cmd_sync_servers_dat(
    instance_dir: String,
    servers: Vec<String>,
    replace: Option<bool>,
) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || {
        nbt::sync_servers_dat(&instance_dir, &servers, replace.unwrap_or(false))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_ensure_loader_profile(
    state: State<'_, AppState>,
    instance_dir: String,
    loader: String,
    mc_version: String,
    loader_version: Option<String>,
    offline: Option<bool>,
) -> Result<String, String> {
    let is_offline = offline.unwrap_or_else(|| state.offline_mode.load(Ordering::SeqCst));
    game::ensure_fabric_or_quilt_profile(
        &state.http,
        &instance_dir,
        &loader,
        &mc_version,
        loader_version.as_deref(),
        is_offline,
    )
    .await
}

#[tauri::command]
pub async fn cmd_prepare_forge_installer(
    state: State<'_, AppState>,
    instance_dir: String,
    loader: String,
    mc_version: String,
    loader_version: String,
    offline: Option<bool>,
) -> Result<Value, String> {
    let is_offline = offline.unwrap_or_else(|| state.offline_mode.load(Ordering::SeqCst));
    game::prepare_forge_installer(
        &state.http,
        &instance_dir,
        &loader,
        &mc_version,
        &loader_version,
        is_offline,
    )
    .await
}

#[tauri::command]
pub fn cmd_find_managed_java(major: u32) -> Option<String> {
    game::find_managed_java(major)
}

#[tauri::command]
pub async fn cmd_detect_loader_from_folder(inst_dir: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || archive::detect_loader_from_folder(&inst_dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_copy_filtered_overrides(
    src_dir: String,
    dest_dir: String,
    blocked_names: Vec<String>,
) -> Result<u64, String> {
    tokio::task::spawn_blocking(move || {
        archive::copy_filtered_overrides(&src_dir, &dest_dir, &blocked_names)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_inject_default_instance_files(
    instance_dir: String,
    overwrite: Option<bool>,
    include_servers: Option<bool>,
) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || {
        fs_ops::inject_default_instance_files(
            &instance_dir,
            overwrite.unwrap_or(false),
            include_servers.unwrap_or(false),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_has_instance_libraries(instance_dir: String) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || fs_ops::has_instance_libraries(&instance_dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn cmd_get_managed_java_status(versions: Vec<u32>) -> Value {
    game::get_managed_java_status(&versions)
}

#[tauri::command]
pub async fn cmd_set_default_instance_profile(
    kind: String,
    instance_dir: Option<String>,
) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || {
        fs_ops::set_default_instance_profile(&kind, instance_dir.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_load_skin_caches() -> Result<Value, String> {
    tokio::task::spawn_blocking(fs_ops::load_skin_caches)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_get_mojang_versions(
    state: State<'_, AppState>,
    refresh: Option<bool>,
    offline: Option<bool>,
) -> Result<Value, String> {
    let is_offline = offline.unwrap_or_else(|| state.offline_mode.load(Ordering::SeqCst));
    game::get_mojang_versions(&state.http, refresh.unwrap_or(false), is_offline).await
}

#[tauri::command]
pub async fn cmd_inspect_instance_folder(instance_dir: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::inspect_instance_folder(&instance_dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_find_instance_icon(instance_dir: String) -> Result<Option<Value>, String> {
    tokio::task::spawn_blocking(move || fs_ops::find_instance_icon(&instance_dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_clean_instance_icons(
    instance_dir: String,
    except_ext: Option<String>,
) -> Result<u64, String> {
    tokio::task::spawn_blocking(move || {
        fs_ops::clean_instance_icons(&instance_dir, except_ext.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_read_servers_dat_ips(instance_dir: String) -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(move || nbt::read_servers_dat_ips(&instance_dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_list_instance_content(
    instance_dir: String,
    subdir: String,
    extensions: Vec<String>,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        fs_ops::list_instance_content(&instance_dir, &subdir, &extensions)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_toggle_instance_content(
    instance_dir: String,
    subdir: String,
    file_name: String,
    enabled: bool,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        fs_ops::toggle_instance_content(&instance_dir, &subdir, &file_name, enabled)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_delete_instance_content(
    instance_dir: String,
    subdir: String,
    file_name: String,
) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || {
        fs_ops::delete_instance_content(&instance_dir, &subdir, &file_name)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_list_instance_worlds(instance_dir: String) -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(move || fs_ops::list_instance_worlds(&instance_dir))
        .await
        .map_err(|e| e.to_string())?
}
