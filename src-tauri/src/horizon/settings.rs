//! Horizon settings persistence (validated merge) and local/online installation status.

use super::{ensure_horizon_dirs, horizon_dir, horizon_exe, is_semver_newer};
use crate::sandbox::{safe_data_dir, write_atomic};
use reqwest::Client;
use serde_json::{json, Map, Value};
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
const ALLOWED_SELECTIVE_PROFILES: &[&str] = &[
    "",
    "FULL",
    "ESSENTIAL",
    "WORLDS_ONLY",
    "WORLDS_MODS_PACKS",
];


pub fn get_horizon_settings() -> Value {
    for p in [
        horizon_dir().join("horizon_settings.json"),
        safe_data_dir().join("bin").join("horizon_settings.json"),
    ] {
        if let Ok(txt) = fs::read_to_string(&p)
            && let Ok(v) = serde_json::from_str::<Value>(&txt) {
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
        && let Some(dt) = normalized.get("deltaThreshold").cloned() {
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
                    return Err(format!("Mode de synchronisation Horizon non autorisé : {}", s));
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
                            && ALLOWED_SELECTIVE_PROFILES.contains(&pv) && !pv.is_empty() && pv != "FULL" {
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
                    .ok_or("Valeur numérique invalide pour deltaCleanupThreshold (attendu 3..50).")?;
                if !(3..=50).contains(&n) {
                    return Err("Valeur numérique invalide pour deltaCleanupThreshold (attendu 3..50).".into());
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
                    && n <= 60_000 {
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
                    && !ver.trim().is_empty() {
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
    let mut status = check_horizon_status();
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
            .and_then(|(t, ts)| if ts.elapsed() < RELEASE_CACHE_TTL { Some(t) } else { None })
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
        dir.join("cache").join(format!("horizon_cache_{}.json", provider)),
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
        for legacy_tok in [dir.join("auth").join("token.json"), legacy_bin.join("token.json")] {
            if legacy_tok.is_file() && fs::remove_file(&legacy_tok).is_ok() {
                removed.push(legacy_tok.to_string_lossy().to_string());
            }
        }
    }
    json!({ "success": true, "provider": provider, "removed": removed })
}

