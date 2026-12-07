//! Typed Tauri v2 commands (`#[tauri::command]`) with compile-time Serde argument validation.
//! Called directly from `frontend/src/tauri-bridge.js` for all IPC domains.

use crate::{archive, crypto, encoding, fs_ops, game, horizon, nbt, network, ping, sandbox, system, AppState};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, State};

#[derive(Debug, Serialize)]
pub struct MemInfoResponse {
    pub totalmem: u64,
    pub freemem: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadStreamOpts {
    pub url: String,
    pub dest_path: String,
    #[serde(default)]
    pub expected_hash: Option<String>,
    #[serde(default)]
    pub expected_sha256: Option<String>,
    #[serde(default)]
    pub hash_algo: Option<String>,
    #[serde(default)]
    pub max_bytes: Option<u64>,
    #[serde(default)]
    pub progress_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurseForgeOpts {
    pub url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub body: Option<Value>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MojangRawSkinOpts {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub uuid: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MojangProfileOpts {
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub uuid: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum SkinDataInput {
    Base64(String),
    Bytes(Vec<u8>),
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadMojangSkinOpts {
    pub access_token: String,
    #[serde(default)]
    pub variant: Option<String>,
    pub skin_data: SkinDataInput,
}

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

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticOpts {
    #[serde(default)]
    pub dest_path: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ZipBatchItem {
    Path(String),
    Object { path: String },
}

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
pub async fn cmd_ping_server(ip: String) -> Result<Value, String> {
    match ping::ping_server(&ip).await {
        Ok(v) => Ok(v),
        Err(e) => Ok(json!({ "success": true, "data": { "online": false, "error": e } })),
    }
}

#[tauri::command]
pub async fn cmd_hash_file(file_path: String, algo: Option<String>) -> Result<Value, String> {
    let algo = algo.unwrap_or_else(|| "sha256".into());
    tokio::task::spawn_blocking(move || {
        let safe = sandbox::assert_read_sandbox_opts(&file_path, true, false)?;
        match crypto::hash_file(&safe, &algo) {
            Ok(h) => Ok(json!({ "success": true, "hash": h })),
            Err(e) => Ok(json!({ "success": false, "error": e })),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn wrap_success_result(res: Result<Value, String>) -> Value {
    match res {
        Ok(v) => v,
        Err(e) => json!({ "success": false, "error": e }),
    }
}

#[tauri::command]
pub async fn cmd_extract_zip(
    app: AppHandle,
    zip_path: String,
    dest_dir: String,
) -> Result<Value, String> {
    let res = tokio::task::spawn_blocking(move || {
        archive::extract_zip_with_progress(Some(&app), &zip_path, &dest_dir)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(wrap_success_result(res))
}

#[tauri::command]
pub async fn cmd_extract_tar(archive_path: String, dest_dir: String) -> Result<Value, String> {
    let res = tokio::task::spawn_blocking(move || archive::extract_tar(&archive_path, &dest_dir))
        .await
        .map_err(|e| e.to_string())?;
    Ok(wrap_success_result(res))
}

#[tauri::command]
pub async fn cmd_compress_folder(
    app: AppHandle,
    src: String,
    dest: String,
    exclude: Option<Vec<String>>,
) -> Result<Value, String> {
    let excl = exclude.unwrap_or_default();
    let res = tokio::task::spawn_blocking(move || {
        archive::compress_folder(Some(&app), &src, &dest, &excl)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(wrap_success_result(res))
}

#[tauri::command]
pub async fn cmd_read_zip_text(
    zip_path: String,
    entry_names: Vec<String>,
) -> Result<Value, String> {
    let res = tokio::task::spawn_blocking(move || archive::read_zip_text(&zip_path, &entry_names))
        .await
        .map_err(|e| e.to_string())?;
    Ok(wrap_success_result(res))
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
pub fn cmd_create_desktop_shortcut(instance_name: String, icon_path: Option<String>) -> Value {
    system::create_desktop_shortcut(&instance_name, icon_path.as_deref())
}

#[tauri::command]
pub fn cmd_delete_desktop_shortcut(instance_name: String) -> Value {
    system::delete_desktop_shortcut(&instance_name)
}

#[tauri::command]
pub async fn cmd_read_secure_json(file_path: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || crypto::read_secure_json(&file_path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_write_secure_json(file_path: String, data: Value) -> Result<(), String> {
    tokio::task::spawn_blocking(move || crypto::write_secure_json(&file_path, &data))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_auto_backup_instance(
    app: AppHandle,
    inst_dir: String,
    limit: Option<usize>,
) -> Result<Value, String> {
    let keep = limit.unwrap_or(5);
    tokio::task::spawn_blocking(move || archive::auto_backup_instance(Some(&app), &inst_dir, keep))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_collect_crash_logs(inst_dir: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || system::collect_crash_logs(&inst_dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_fs_op(channel: String, args: Value) -> Result<Value, String> {
    if !channel.starts_with("fs:") {
        return Err(format!("Canal FS invalide: {}", channel));
    }
    tokio::task::spawn_blocking(move || fs_ops::handle_fs(&channel, &args))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn cmd_hash_buffer(
    algo: Option<String>,
    buffer_b64: Option<String>,
    buffer: Option<Vec<u8>>,
) -> Result<Value, String> {
    const MAX_HASH_BUFFER_BYTES: usize = 32 * 1024 * 1024;
    let algo = algo.unwrap_or_else(|| "sha256".into());
    let bytes = if let Some(b64) = buffer_b64 {
        if b64.len() > (MAX_HASH_BUFFER_BYTES / 3 + 2) * 4 {
            return Ok(json!({ "success": false, "error": "Buffer trop volumineux (> 32 Mo). Utilisez hash-file." }));
        }
        encoding::base64_decode(&b64)?
    } else {
        buffer.unwrap_or_default()
    };
    if bytes.len() > MAX_HASH_BUFFER_BYTES {
        return Ok(json!({ "success": false, "error": "Buffer trop volumineux (> 32 Mo). Utilisez hash-file." }));
    }
    match crypto::hash_bytes(&bytes, &algo) {
        Ok(h) => Ok(json!({ "success": true, "hash": h })),
        Err(e) => Ok(json!({ "success": false, "error": e })),
    }
}

#[tauri::command]
pub fn cmd_nbt_parse(
    data_b64: Option<String>,
    data: Option<Vec<u8>>,
) -> Result<Value, String> {
    const MAX_NBT_INPUT_BYTES: usize = 5 * 1024 * 1024;
    let bytes = if let Some(b64) = data_b64 {
        if b64.len() > (MAX_NBT_INPUT_BYTES / 3 + 2) * 4 {
            return Ok(json!({ "success": false, "error": "Fichier NBT trop volumineux (> 5 Mo)." }));
        }
        encoding::base64_decode(&b64)?
    } else {
        data.unwrap_or_default()
    };
    if bytes.len() > MAX_NBT_INPUT_BYTES {
        return Ok(json!({ "success": false, "error": "Fichier NBT trop volumineux (> 5 Mo)." }));
    }
    match nbt::parse_nbt(&bytes) {
        Ok(parsed) => Ok(json!({ "success": true, "data": { "parsed": parsed } })),
        Err(e) => Ok(json!({ "success": false, "error": e })),
    }
}

#[tauri::command]
pub fn cmd_nbt_write(root: Value) -> Result<Value, String> {
    match nbt::write_nbt(&root) {
        Ok(bytes) => Ok(json!({
            "success": true,
            "dataB64": encoding::base64_encode(&bytes)
        })),
        Err(e) => Ok(json!({ "success": false, "error": e })),
    }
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
pub async fn cmd_download_file_stream(
    app: AppHandle,
    state: State<'_, AppState>,
    opts: DownloadStreamOpts,
) -> Result<Value, String> {
    let val = serde_json::to_value(&opts).map_err(|e| e.to_string())?;
    Ok(wrap_success_result(
        network::download_file_stream(&app, &state.http, &val).await,
    ))
}

#[tauri::command]
pub async fn cmd_search_modrinth(
    state: State<'_, AppState>,
    url: String,
) -> Result<Value, String> {
    Ok(wrap_success_result(
        network::search_modrinth(&state.http, &url).await,
    ))
}

#[tauri::command]
pub async fn cmd_fetch_curseforge(
    state: State<'_, AppState>,
    opts: CurseForgeOpts,
) -> Result<Value, String> {
    let val = serde_json::to_value(&opts).map_err(|e| e.to_string())?;
    Ok(wrap_success_result(
        network::fetch_curseforge(&state.http, &val).await,
    ))
}

#[tauri::command]
pub async fn cmd_fetch_mojang_raw_skin(
    state: State<'_, AppState>,
    opts: Option<MojangRawSkinOpts>,
) -> Result<Value, String> {
    let val = serde_json::to_value(opts.unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok(wrap_success_result(
        network::fetch_mojang_raw_skin(&state.http, &val).await,
    ))
}

#[tauri::command]
pub async fn cmd_fetch_mojang_profile(
    state: State<'_, AppState>,
    opts: Option<MojangProfileOpts>,
) -> Result<Value, String> {
    let val = serde_json::to_value(opts.unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok(wrap_success_result(
        network::fetch_mojang_profile(&state.http, &val).await,
    ))
}

#[tauri::command]
pub async fn cmd_upload_mojang_skin(
    state: State<'_, AppState>,
    opts: UploadMojangSkinOpts,
) -> Result<Value, String> {
    let val = serde_json::to_value(&opts).map_err(|e| e.to_string())?;
    Ok(wrap_success_result(
        network::upload_mojang_skin(&state.http, &val).await,
    ))
}

#[tauri::command]
pub async fn cmd_login_microsoft(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    Ok(wrap_success_result(
        network::login_microsoft(&app, &state.http, &state.cancel_ms_auth).await,
    ))
}

#[tauri::command]
pub async fn cmd_refresh_microsoft(
    state: State<'_, AppState>,
    refresh_token: String,
) -> Result<Value, String> {
    Ok(wrap_success_result(
        network::refresh_microsoft(&state.http, &refresh_token).await,
    ))
}

#[tauri::command]
pub fn cmd_delete_msa_cache(account_id: String) -> Value {
    network::delete_msa_cache(&account_id)
}

#[tauri::command]
pub async fn cmd_check_internet(state: State<'_, AppState>) -> Result<Value, String> {
    if state.offline_mode.load(Ordering::SeqCst) {
        Ok(json!(false))
    } else {
        Ok(network::check_internet(&state.http).await)
    }
}

#[tauri::command]
pub async fn cmd_check_for_updates(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    Ok(state.updater.check_for_updates(&app, &state.http, true).await)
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
pub fn cmd_delete_java(opts: JavaDeleteOpts) -> Value {
    let val = serde_json::to_value(&opts).unwrap_or(Value::Null);
    game::delete_java(&val)
}

#[tauri::command]
pub async fn cmd_install_horizon(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    horizon::install_horizon(&app, &state.http).await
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
pub async fn cmd_read_zip_text_batch(
    items: Vec<ZipBatchItem>,
    entry_names: Vec<String>,
) -> Result<Value, String> {
    let vals: Vec<Value> = items
        .into_iter()
        .filter_map(|it| serde_json::to_value(it).ok())
        .collect();
    tokio::task::spawn_blocking(move || archive::read_zip_text_batch(&vals, &entry_names))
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
pub fn cmd_get_still_running(state: State<'_, AppState>) -> Value {
    json!(state.game.still_running())
}

#[tauri::command]
pub fn cmd_force_stop_game(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
) -> Value {
    state.game.force_stop(Some(&app), &instance_id)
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
    let args_vec = args.map(HorizonArgsInput::into_vec).unwrap_or_else(|| vec!["--status".into()]);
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

fn copy_to_sandbox_inner(
    is_image: bool,
    src_path: Option<String>,
    bytes_b64: Option<String>,
    dest_name: Option<String>,
    sub_dir: Option<String>,
) -> Result<Value, String> {
    let dn = dest_name.as_deref().unwrap_or("file");
    let sd = sub_dir.as_deref().unwrap_or("imports");
    if let Some(b64) = bytes_b64 {
        network::save_uploaded_bytes(&b64, dn, sd, is_image)
    } else {
        network::save_temp_copy(src_path.as_deref().unwrap_or(""), dn, sd, is_image)
    }
}

#[tauri::command]
pub fn cmd_copy_image_to_sandbox(
    src_path: Option<String>,
    bytes_b64: Option<String>,
    dest_name: Option<String>,
    sub_dir: Option<String>,
) -> Value {
    wrap_success_result(copy_to_sandbox_inner(
        true, src_path, bytes_b64, dest_name, sub_dir,
    ))
}

#[tauri::command]
pub fn cmd_copy_file_to_sandbox(
    src_path: Option<String>,
    bytes_b64: Option<String>,
    dest_name: Option<String>,
    sub_dir: Option<String>,
) -> Value {
    wrap_success_result(copy_to_sandbox_inner(
        false, src_path, bytes_b64, dest_name, sub_dir,
    ))
}

#[derive(Debug, Deserialize)]
pub struct FileDialogFilter {
    pub name: String,
    pub extensions: Vec<String>,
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

#[tauri::command]
pub async fn cmd_do_deb_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    state.updater.do_deb_update(&app, &state.http).await
}

/// Single-shot storage bootstrap: ensures base directories exist and loads
/// `settings.json`, `instances.json`, `cf_api_key.enc`, and `accounts.json` in one IPC call.
#[tauri::command]
pub fn cmd_bootstrap_storage() -> Result<Value, String> {
    let root = sandbox::safe_data_dir();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(root.join("instances")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(root.join("locales")).map_err(|e| e.to_string())?;

    let settings_path = root.join("settings.json");
    let has_settings_file = settings_path.is_file();

    let read_opt = |p: &std::path::Path| -> Value {
        if !p.is_file() {
            return Value::Null;
        }
        crypto::read_secure_json(&p.to_string_lossy()).unwrap_or(Value::Null)
    };

    Ok(json!({
        "hasSettingsFile": has_settings_file,
        "settings": read_opt(&settings_path),
        "instances": read_opt(&root.join("instances.json")),
        "cfApiKey": read_opt(&root.join("cf_api_key.enc")),
        "accounts": read_opt(&root.join("accounts.json")),
    }))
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
    Ok(game::detect_required_java_version(&state.http, &instance_dir, &mc_version, is_offline).await)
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
pub async fn cmd_read_horizon_json(category: String, file: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || horizon::read_horizon_json(&category, &file))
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
pub async fn cmd_write_horizon_json(
    category: String,
    file: String,
    data: Value,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || horizon::write_horizon_json(&category, &file, &data))
        .await
        .map_err(|e| e.to_string())?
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

#[tauri::command]
pub async fn cmd_check_mod_updates(
    mods_dir: String,
    loaders: Vec<String>,
    game_version: String,
    version_types: Vec<String>,
) -> Result<Value, String> {
    network::check_mod_updates(&mods_dir, loaders, &game_version, version_types).await
}

#[tauri::command]
pub async fn cmd_download_mrpack_files(
    app: AppHandle,
    state: State<'_, AppState>,
    inst_dir: String,
    files: Vec<Value>,
    blocked_roots: Vec<String>,
    progress_id: Option<String>,
) -> Result<Value, String> {
    network::download_mrpack_files(
        &app,
        &state.http,
        &inst_dir,
        files,
        blocked_roots,
        progress_id.as_deref().unwrap_or(""),
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn cmd_download_curseforge_files(
    app: AppHandle,
    state: State<'_, AppState>,
    inst_dir: String,
    files: Vec<Value>,
    api_key: String,
    mc_version: String,
    loader_type: String,
    progress_id: Option<String>,
) -> Result<Value, String> {
    network::download_curseforge_files(
        &app,
        &state.http,
        &inst_dir,
        files,
        &api_key,
        &mc_version,
        &loader_type,
        progress_id.as_deref().unwrap_or(""),
    )
    .await
}
