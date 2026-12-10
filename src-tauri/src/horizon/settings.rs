//! Horizon settings persistence (validated merge) and local/online installation status.

use super::{ensure_horizon_dirs, horizon_dir, horizon_exe, is_semver_newer};
use crate::sandbox::{safe_data_dir, write_atomic};
use reqwest::Client;
use serde_json::{Map, Value, json};
use std::fs;
use std::sync::{Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant};

const RELEASE_CACHE_TTL: Duration = Duration::from_secs(2 * 60 * 60); // 2h

fn release_tag_cache() -> &'static StdMutex<Option<(String, Instant)>> {
    static CACHE: OnceLock<StdMutex<Option<(String, Instant)>>> = OnceLock::new();
    CACHE.get_or_init(|| StdMutex::new(None))
}
const ALLOWED_PROVIDERS: &[&str] = &["google", "dropbox", "onedrive"];
const ALLOWED_SYNC_MODES: &[&str] = &["SMART", "FULL"];
const ALLOWED_SELECTIVE_PROFILES: &[&str] =
    &["", "FULL", "ESSENTIAL", "WORLDS_ONLY", "WORLDS_MODS_PACKS"];

pub fn get_horizon_settings() -> Value {
    for p in [
        horizon_dir().join("horizon_settings.json"),
        safe_data_dir().join("bin").join("horizon_settings.json"),
    ] {
        if let Ok(txt) = fs::read_to_string(&p)
            && let Ok(v) = serde_json::from_str::<Value>(&txt)
        {
            return v;
        }
    }
    json!({
        "systemEnabled": true,
        "enabled": false,
        "provider": "google",
        "syncMode": "SMART",
        "autoSync": true,
        "autoUpload": true
    })
}

fn parse_bool_like(v: &Value) -> bool {
    if let Some(b) = v.as_bool() {
        return b;
    }
    if let Some(s) = v.as_str() {
        let low = s.trim().to_lowercase();
        return !matches!(low.as_str(), "false" | "0" | "");
    }
    if let Some(n) = v.as_i64() {
        return n != 0;
    }
    false
}

pub fn save_horizon_settings(settings: &Value) -> Result<Value, String> {
    ensure_horizon_dirs();
    let Some(obj) = settings.as_object() else {
        return Err("Paramètres Horizon invalides.".into());
    };

    let mut normalized = obj.clone();
    if !normalized.contains_key("deltaCleanupThreshold")
        && let Some(dt) = normalized.get("deltaThreshold").cloned()
    {
        normalized.insert("deltaCleanupThreshold".into(), dt);
    }

    let mut safe = Map::new();
    for (k, v) in &normalized {
        match k.as_str() {
            "provider" => {
                let s = v.as_str().unwrap_or("");
                if !ALLOWED_PROVIDERS.contains(&s) {
                    return Err(format!("Fournisseur cloud Horizon non autorisé : {}", s));
                }
                safe.insert(k.clone(), Value::String(s.to_string()));
            }
            "syncMode" => {
                let s = v.as_str().unwrap_or("");
                if !ALLOWED_SYNC_MODES.contains(&s) {
                    return Err(format!(
                        "Mode de synchronisation Horizon non autorisé : {}",
                        s
                    ));
                }
                safe.insert(k.clone(), Value::String(s.to_string()));
            }
            "autoSync"
            | "autoUpload"
            | "systemEnabled"
            | "enabled"
            | "verifyIntegrityOnLaunch"
            | "dryRunPreview"
            | "e2eEncryption"
            | "selectiveSync" => {
                safe.insert(k.clone(), Value::Bool(parse_bool_like(v)));
            }
            "selectiveProfiles" => {
                let mut clean_profiles = Map::new();
                if let Some(pmap) = v.as_object() {
                    for (inst_key, prof_val) in pmap {
                        let tk = inst_key.trim();
                        if tk.is_empty() || tk.len() > 100 {
                            continue;
                        }
                        if let Some(pv) = prof_val.as_str()
                            && ALLOWED_SELECTIVE_PROFILES.contains(&pv)
                            && !pv.is_empty()
                            && pv != "FULL"
                        {
                            clean_profiles.insert(tk.to_string(), Value::String(pv.to_string()));
                        }
                    }
                }
                safe.insert(k.clone(), Value::Object(clean_profiles));
            }
            "deltaCleanupThreshold" => {
                let n = v
                    .as_i64()
                    .or_else(|| v.as_f64().map(|f| f as i64))
                    .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
                    .ok_or(
                        "Valeur numérique invalide pour deltaCleanupThreshold (attendu 3..50).",
                    )?;
                if !(3..=50).contains(&n) {
                    return Err(
                        "Valeur numérique invalide pour deltaCleanupThreshold (attendu 3..50)."
                            .into(),
                    );
                }
                safe.insert(k.clone(), json!(n));
            }
            "maxRetries" => {
                let n = v
                    .as_i64()
                    .or_else(|| v.as_f64().map(|f| f as i64))
                    .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
                    .ok_or("Valeur numérique invalide pour maxRetries (attendu 0..10).")?;
                if !(0..=10).contains(&n) {
                    return Err("Valeur numérique invalide pour maxRetries (attendu 0..10).".into());
                }
                safe.insert(k.clone(), json!(n));
            }
            "retryBaseDelay" => {
                if let Some(n) = v.as_u64()
                    && n <= 60_000
                {
                    safe.insert(k.clone(), json!(n));
                }
            }
            _ => {}
        }
    }

    // Merge with existing settings instead of overwriting unrelated keys
    let mut merged = get_horizon_settings()
        .as_object()
        .cloned()
        .unwrap_or_default();
    for (k, v) in safe {
        merged.insert(k, v);
    }

    let p = horizon_dir().join("horizon_settings.json");
    let txt = serde_json::to_string_pretty(&Value::Object(merged)).map_err(|e| e.to_string())?;
    write_atomic(&p, txt.as_bytes())?;
    Ok(json!({ "success": true }))
}

pub fn check_horizon_status() -> Value {
    let dir = horizon_dir();
    let legacy_bin = safe_data_dir().join("bin");
    let exe = horizon_exe();
    let installed = exe.is_file();

    let settings = get_horizon_settings();
    let provider = settings
        .get("provider")
        .and_then(|v| v.as_str())
        .unwrap_or("google")
        .to_string();

    let token_name = format!("token_{}.json", provider);
    let linked = dir.join("auth").join(&token_name).is_file()
        || dir.join(&token_name).is_file()
        || legacy_bin.join(&token_name).is_file()
        || (provider == "google" && legacy_bin.join("token.json").is_file());

    let mut local_version = "v0.0.0".to_string();
    for vpath in [
        dir.join("horizon_version.json"),
        legacy_bin.join("horizon_version.json"),
    ] {
        if let Ok(txt) = fs::read_to_string(&vpath)
            && let Ok(v) = serde_json::from_str::<Value>(&txt)
            && let Some(ver) = v.get("version").and_then(|s| s.as_str())
            && !ver.trim().is_empty()
        {
            local_version = ver.trim().to_string();
            break;
        }
    }

    json!({
        "installed": installed,
        "localVersion": local_version,
        "latestVersion": local_version,
        "needsUpdate": false,
        "linked": linked,
        "provider": provider,
        "path": exe.to_string_lossy()
    })
}

pub async fn check_horizon_status_online(
    client: &Client,
    offline: bool,
    force_bypass_cache: bool,
) -> Value {
    let mut status = tokio::task::spawn_blocking(check_horizon_status)
        .await
        .unwrap_or_else(|_| json!({ "installed": false }));
    if offline {
        if let Some(obj) = status.as_object_mut() {
            obj.insert("offline".into(), Value::Bool(true));
            obj.insert("latestVersion".into(), Value::Null);
            obj.insert("needsUpdate".into(), Value::Bool(false));
        }
        return status;
    }
    let local_ver = status
        .get("localVersion")
        .and_then(|v| v.as_str())
        .unwrap_or("v0.0.0")
        .to_string();

    let cached_tag = if !force_bypass_cache {
        release_tag_cache()
            .lock()
            .ok()
            .and_then(|c| c.clone())
            .and_then(|(t, ts)| {
                if ts.elapsed() < RELEASE_CACHE_TTL {
                    Some(t)
                } else {
                    None
                }
            })
    } else {
        None
    };

    let tag_opt = if let Some(t) = cached_tag {
        Some(t)
    } else if let Ok(resp) = client
        .get("https://api.github.com/repos/WilliamBossard/Gens-Horizon/releases/latest")
        .timeout(Duration::from_secs(5))
        .send()
        .await
        && resp.status().is_success()
        && let Ok(rel) = resp.json::<Value>().await
        && let Some(tag) = rel.get("tag_name").and_then(|v| v.as_str())
    {
        if let Ok(mut c) = release_tag_cache().lock() {
            *c = Some((tag.to_string(), Instant::now()));
        }
        Some(tag.to_string())
    } else {
        None
    };

    if let Some(tag) = tag_opt {
        let needs_update = is_semver_newer(&tag, &local_ver);
        if let Some(obj) = status.as_object_mut() {
            obj.insert("latestVersion".into(), Value::String(tag));
            obj.insert("needsUpdate".into(), Value::Bool(needs_update));
        }
    } else if let Some(obj) = status.as_object_mut() {
        obj.insert("offline".into(), Value::Bool(true));
        obj.insert("latestVersion".into(), Value::Null);
        obj.insert("needsUpdate".into(), Value::Bool(false));
    }
    status
}

/// Provider-specific Horizon disconnect (1:1 parity with Node ipc-horizon.js:1237-1293).
pub fn disconnect_horizon(provider_opt: Option<&str>) -> Value {
    let settings = get_horizon_settings();
    let provider = provider_opt
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_else(|| {
            settings
                .get("provider")
                .and_then(|v| v.as_str())
                .unwrap_or("google")
                .to_lowercase()
        });
    if !ALLOWED_PROVIDERS.contains(&provider.as_str()) {
        return json!({ "success": false, "error": format!("Fournisseur invalide: {}", provider) });
    }
    let dir = horizon_dir();
    let legacy_bin = safe_data_dir().join("bin");
    let token_file = format!("token_{}.json", provider);
    let mut removed = Vec::new();

    for candidate in [
        dir.join("auth").join(&token_file),
        dir.join(&token_file),
        legacy_bin.join(&token_file),
        dir.join("cache")
            .join(format!("horizon_cache_{}.json", provider)),
        dir.join("cache").join("horizon_cloud_cache.json"),
        dir.join("cache").join("horizon_cloud_html_cache.txt"),
        dir.join("cache").join("horizon_quota_cache.json"),
        dir.join("cache").join("horizon_quota_html_cache.txt"),
        dir.join("last_sync.json"),
    ] {
        if candidate.is_file() && fs::remove_file(&candidate).is_ok() {
            removed.push(candidate.to_string_lossy().to_string());
        }
    }
    if provider == "google" {
        for legacy_tok in [
            dir.join("auth").join("token.json"),
            legacy_bin.join("token.json"),
        ] {
            if legacy_tok.is_file() && fs::remove_file(&legacy_tok).is_ok() {
                removed.push(legacy_tok.to_string_lossy().to_string());
            }
        }
    }
    json!({ "success": true, "provider": provider, "removed": removed })
}

fn is_safe_horizon_name(s: &str) -> bool {
    !s.is_empty() && !s.contains('/') && !s.contains('\\') && !s.contains("..")
}

/// Rename local Horizon sync state (`last_sync.json`, `metadata/meta_*.json`, `manifests/manifest_*.json`)
/// when an instance is renamed.
pub fn rename_horizon_instance_state(
    old_safe_name: &str,
    new_safe_name: &str,
) -> Result<bool, String> {
    if !is_safe_horizon_name(old_safe_name) || !is_safe_horizon_name(new_safe_name) {
        return Err("Nom d'instance Horizon invalide.".into());
    }
    if old_safe_name == new_safe_name {
        return Ok(false);
    }

    let dir = horizon_dir();
    let legacy_bin = safe_data_dir().join("bin");
    let mut updated = false;

    let sync_candidates = [
        dir.join("last_sync.json"),
        legacy_bin.join("last_sync.json"),
    ];
    for sync_path in &sync_candidates {
        if sync_path.is_file()
            && let Ok(txt) = fs::read_to_string(sync_path)
            && let Ok(mut map) = serde_json::from_str::<serde_json::Map<String, Value>>(&txt)
            && let Some(val) = map.remove(old_safe_name)
        {
            map.insert(new_safe_name.to_string(), val);
            let target = dir.join("last_sync.json");
            let out =
                serde_json::to_string_pretty(&Value::Object(map)).map_err(|e| e.to_string())?;
            write_atomic(&target, out.as_bytes())?;
            updated = true;
            break;
        }
    }

    for (cat, prefix) in [("metadata", "meta_"), ("manifests", "manifest_")] {
        let old_file = format!("{}{}.json", prefix, old_safe_name);
        let new_file = format!("{}{}.json", prefix, new_safe_name);
        let new_target = dir.join(cat).join(&new_file);
        for candidate in [
            dir.join(cat).join(&old_file),
            dir.join(&old_file),
            legacy_bin.join(&old_file),
        ] {
            if candidate.is_file() {
                if let Some(parent) = new_target.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                if new_target.exists() && new_target != candidate {
                    let _ = fs::remove_file(&new_target);
                }
                if fs::rename(&candidate, &new_target).is_ok() {
                    updated = true;
                }
                break;
            }
        }
    }

    Ok(updated)
}

/// Read a JSON file under `Horizon/<category>/<file>` (or legacy `bin/<file>`),
/// returning `{ "exists": bool, "data": Value }`.
pub fn read_horizon_json(category: &str, file: &str) -> Result<Value, String> {
    if !is_safe_horizon_name(file) {
        return Err("Nom de fichier Horizon invalide.".into());
    }
    let dir = horizon_dir();
    let legacy_bin = safe_data_dir().join("bin");
    let sub = match category {
        "cache" | "manifests" | "metadata" => Some(category),
        "root" => None,
        _ => return Err(format!("Catégorie Horizon invalide: {}", category)),
    };

    let mut candidates = Vec::new();
    if let Some(s) = sub {
        candidates.push(dir.join(s).join(file));
    }
    candidates.push(dir.join(file));
    candidates.push(legacy_bin.join(file));

    for path in candidates {
        if crate::sandbox::assert_renderer_path_allowed(&path, crate::sandbox::AccessMode::Read)
            .is_err()
        {
            continue;
        }
        if path.is_file()
            && let Ok(txt) = fs::read_to_string(&path)
            && let Ok(parsed) = serde_json::from_str::<Value>(&txt)
            && parsed.is_object()
        {
            return Ok(json!({ "exists": true, "data": parsed }));
        }
    }
    Ok(json!({ "exists": false, "data": {} }))
}

/// Write a JSON file atomically under `Horizon/<category>/<file>` (excluding `auth`).
pub fn write_horizon_json(category: &str, file: &str, data: &Value) -> Result<(), String> {
    if !is_safe_horizon_name(file) || !file.ends_with(".json") {
        return Err("Nom de fichier Horizon invalide.".into());
    }
    let dir = horizon_dir();
    let target = match category {
        "cache" | "manifests" | "metadata" => dir.join(category).join(file),
        "root" => {
            if !file.eq_ignore_ascii_case("last_sync.json") {
                return Err(format!(
                    "Fichier racine Horizon non autorisé en écriture renderer: {}",
                    file
                ));
            }
            dir.join(file)
        }
        _ => {
            return Err(format!(
                "Catégorie d'écriture Horizon non autorisée: {}",
                category
            ));
        }
    };
    crate::sandbox::assert_renderer_path_allowed(&target, crate::sandbox::AccessMode::Write)?;
    let txt = serde_json::to_string(data).map_err(|e| e.to_string())?;
    write_atomic(&target, txt.as_bytes())
}
