//! Network, Microsoft OAuth2, Mojang profile/skin, Modrinth/CurseForge, server ping, and updater commands.

use super::wrap_success_result;
use crate::{AppState, network, ping};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, State};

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

#[tauri::command]
pub async fn cmd_ping_server(ip: String) -> Result<Value, String> {
    match ping::ping_server(&ip).await {
        Ok(v) => Ok(v),
        Err(e) => Ok(json!({ "success": true, "data": { "online": false, "error": e } })),
    }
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
pub async fn cmd_search_modrinth(state: State<'_, AppState>, url: String) -> Result<Value, String> {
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
    Ok(state
        .updater
        .check_for_updates(&app, &state.http, true)
        .await)
}

#[tauri::command]
pub async fn cmd_do_deb_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    state.updater.do_deb_update(&app, &state.http).await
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

#[tauri::command]
pub async fn cmd_fetch_forge_versions(
    state: State<'_, AppState>,
    mc_version: String,
) -> Result<Value, String> {
    static FORGE_META_CACHE: std::sync::OnceLock<
        std::sync::Mutex<Option<(std::time::Instant, Value)>>,
    > = std::sync::OnceLock::new();
    let cache = FORGE_META_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    let cached_all = cache.lock().ok().and_then(|g| {
        g.as_ref().and_then(|(ts, val)| {
            if ts.elapsed() < std::time::Duration::from_secs(300) {
                Some(val.clone())
            } else {
                None
            }
        })
    });

    let all_meta = if let Some(v) = cached_all {
        Some(v)
    } else {
        let client = &state.http;
        let timeout = std::time::Duration::from_secs(15);
        if let Ok(resp) = client
            .get("https://files.minecraftforge.net/net/minecraftforge/forge/maven-metadata.json")
            .timeout(timeout)
            .send()
            .await
            && resp.status().is_success()
            && let Ok(all) = resp.json::<Value>().await
        {
            if let Ok(mut g) = cache.lock() {
                *g = Some((std::time::Instant::now(), all.clone()));
            }
            Some(all)
        } else {
            None
        }
    };

    if let Some(all) = all_meta
        && let Some(arr) = all.get(&mc_version).and_then(|v| v.as_array())
    {
        let versions: Vec<String> = arr
            .iter()
            .filter_map(|v| v.as_str())
            .filter_map(|s| s.split('-').next_back().map(str::to_string))
            .collect();
        if !versions.is_empty() {
            return Ok(json!({ "success": true, "versions": versions }));
        }
    }

    let client = &state.http;
    let timeout = std::time::Duration::from_secs(15);
    let bmcl_url = format!("https://bmclapi2.bangbang93.com/forge/minecraft/{mc_version}");
    if let Ok(resp) = client.get(&bmcl_url).timeout(timeout).send().await
        && resp.status().is_success()
        && let Ok(arr) = resp.json::<Vec<Value>>().await
    {
        let versions: Vec<String> = arr
            .iter()
            .filter_map(|item| {
                item.get("version")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })
            .collect();
        if !versions.is_empty() {
            return Ok(json!({ "success": true, "versions": versions }));
        }
    }

    Ok(json!({
        "success": false,
        "error": format!("Forge API introuvable pour MC {mc_version}")
    }))
}
