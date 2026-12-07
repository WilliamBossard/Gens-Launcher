//! Verified Mojang manifest/file downloads with retry, non-blocking disk writes,
//! and native library extraction.

use super::rules::should_skip_lib;
use crate::crypto::{hash_bytes, hash_file};
use crate::encoding::hex_encode;
use crate::sandbox::{AccessMode, assert_renderer_write_sandbox, rename_with_retry, write_atomic};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

pub(super) async fn ensure_version_json(
    http: &Client,
    root: &Path,
    version: &str,
    offline: bool,
    meta_base_override: Option<&str>,
) -> Result<Value, String> {
    let local = root
        .join("versions")
        .join(version)
        .join(format!("{}.json", version));
    if local.is_file()
        && let Ok(txt) = tokio::fs::read_to_string(&local).await
        && let Ok(v) = serde_json::from_str::<Value>(&txt)
    {
        return Ok(v);
    }
    let cached = root
        .join("cache")
        .join("json")
        .join(format!("{}.json", version));
    if cached.is_file()
        && let Ok(txt) = tokio::fs::read_to_string(&cached).await
        && let Ok(v) = serde_json::from_str::<Value>(&txt)
    {
        return Ok(v);
    }
    if offline {
        return Err(format!(
            "Métadonnées de version {} introuvables en mode hors-ligne.",
            version
        ));
    }
    let primary_base = meta_base_override
        .map(|s| s.trim_end_matches('/'))
        .filter(|s| !s.is_empty())
        .unwrap_or("https://piston-meta.mojang.com");
    let primary_url = format!("{}/mc/game/version_manifest_v2.json", primary_base);
    let fallback_url = format!(
        "{}/mc/game/version_manifest.json",
        meta_base_override
            .map(|s| s.trim_end_matches('/'))
            .filter(|s| !s.is_empty())
            .unwrap_or("https://launchermeta.mojang.com")
    );
    let manifest: Value = match http.get(&primary_url).send().await {
        Ok(resp) if resp.status().is_success() => resp.json().await.map_err(|e| e.to_string())?,
        _ => http
            .get(&fallback_url)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?,
    };

    let entry = manifest
        .get("versions")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter()
                .find(|e| e.get("id").and_then(|id| id.as_str()) == Some(version))
        })
        .ok_or_else(|| format!("Version {} introuvable dans le manifest Mojang", version))?;

    let ver_url = entry
        .get("url")
        .and_then(|u| u.as_str())
        .ok_or("URL de version manquante")?;
    assert_public_https_url(ver_url)?;
    let expected_sha1 = entry.get("sha1").and_then(|s| s.as_str());

    let txt = http
        .get(ver_url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    if let Some(exp) = expected_sha1 {
        let actual = hash_bytes(txt.as_bytes(), "sha1")?;
        if !actual.eq_ignore_ascii_case(exp) {
            return Err(format!(
                "SHA-1 invalide pour le JSON de version {}",
                version
            ));
        }
    }
    let bytes = txt.as_bytes().to_vec();
    tokio::task::spawn_blocking(move || write_atomic(&local, &bytes))
        .await
        .map_err(|e| e.to_string())??;
    serde_json::from_str(&txt).map_err(|e| e.to_string())
}

pub(super) async fn is_file_valid_async(path: PathBuf, expected_sha1: Option<String>) -> bool {
    tokio::task::spawn_blocking(move || is_file_valid_sync(&path, expected_sha1.as_deref()))
        .await
        .unwrap_or(false)
}

fn is_file_valid_sync(path: &Path, expected_sha1: Option<&str>) -> bool {
    if !path.is_file() {
        return false;
    }
    if let Some(exp) = expected_sha1
        && !exp.is_empty()
    {
        return hash_file(path, "sha1")
            .map(|h| h.eq_ignore_ascii_case(exp))
            .unwrap_or(false);
    }
    true
}

fn assert_public_https_url(raw_url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(raw_url)
        .map_err(|_| format!("URL invalide pour le téléchargement: {}", raw_url))?;
    if parsed.scheme() != "https" {
        return Err(format!(
            "Protocole HTTPS requis pour le téléchargement: {}",
            raw_url
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Identifiants dans l'URL interdits.".into());
    }
    let host = parsed
        .host_str()
        .ok_or("Hôte manquant dans l'URL de téléchargement")?;
    let low = host.trim_matches(|c| c == '[' || c == ']').to_lowercase();
    if low == "localhost"
        || low.ends_with(".localhost")
        || low.ends_with(".local")
        || low.ends_with(".internal")
    {
        return Err(format!("Hôte local/interne interdit (SSRF): {}", host));
    }
    if let Ok(ip) = low.parse::<std::net::IpAddr>()
        && crate::ping::is_private_or_reserved_ip(ip)
    {
        return Err(format!(
            "Adresse IP privée/locale interdite (SSRF): {}",
            host
        ));
    }
    Ok(())
}

async fn download_verified(
    http: &Client,
    url: &str,
    dest: &Path,
    expected_sha1: Option<&str>,
) -> Result<(), String> {
    assert_public_https_url(url)?;
    let resp = http.get(url).send().await.map_err(|e| e.to_string())?;
    assert_public_https_url(resp.url().as_str())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} sur {}", resp.status(), url));
    }

    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| e.to_string())?;
    }
    let tmp_path = dest.with_extension(format!(
        "tmp.{}.{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));

    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| e.to_string())?;
    let mut hasher = expected_sha1.filter(|s| !s.is_empty()).map(|_| Sha1::new());
    let mut stream = resp.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                drop(file);
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return Err(e.to_string());
            }
        };
        if let Some(ref mut h) = hasher {
            h.update(&chunk);
        }
        if let Err(e) = file.write_all(&chunk).await {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(e.to_string());
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);

    if let (Some(exp), Some(h)) = (expected_sha1.filter(|s| !s.is_empty()), hasher) {
        let actual = hex_encode(&h.finalize());
        if !actual.eq_ignore_ascii_case(exp) {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(format!("SHA-1 invalide pour {}", url));
        }
    }

    let dest_owned = dest.to_path_buf();
    let tmp_owned = tmp_path.clone();
    tokio::task::spawn_blocking(move || rename_with_retry(&tmp_owned, &dest_owned))
        .await
        .map_err(|e| e.to_string())?
        .inspect_err(|_| {
            let _ = fs::remove_file(&tmp_path);
        })
}

pub(super) async fn download_verified_with_retry(
    http: &Client,
    url: &str,
    dest: &Path,
    expected_sha1: Option<&str>,
    max_attempts: usize,
) -> Result<(), String> {
    let mut last_err = String::new();
    for attempt in 0..max_attempts.max(1) {
        match download_verified(http, url, dest, expected_sha1).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e;
                if attempt + 1 < max_attempts {
                    tokio::time::sleep(Duration::from_millis(400 * (attempt as u64 + 1))).await;
                }
            }
        }
    }
    Err(last_err)
}

pub(super) fn extract_natives_jar(jar_path: &Path, natives_dir: &Path) -> Result<(), String> {
    let file = fs::File::open(jar_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.to_string();
        if entry.is_dir() || name.starts_with("META-INF/") {
            continue;
        }
        let low = name.to_lowercase();
        if (low.ends_with(".dll")
            || low.ends_with(".so")
            || low.ends_with(".dylib")
            || low.ends_with(".jnilib"))
            && let Some(fname) = Path::new(&name).file_name()
        {
            let dst = natives_dir.join(fname);
            let mut out = fs::File::create(&dst).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Verify an instance's version JSON, asset index, client JAR, libraries, and asset objects
/// against their SHA-1 hashes, re-downloading any missing or corrupted files, and pruning old logs/installers.
pub async fn verify_repair_instance(
    app: Option<&AppHandle>,
    http: &Client,
    instance_dir: &str,
    version: &str,
) -> Result<Value, String> {
    let root = assert_renderer_write_sandbox(instance_dir, AccessMode::Write)?;
    let ver_clean = version.trim();
    if ver_clean.is_empty()
        || ver_clean.contains('/')
        || ver_clean.contains('\\')
        || ver_clean.contains("..")
    {
        return Err("Version d'instance invalide.".into());
    }

    if let Some(a) = app {
        let _ = a.emit(
            "repair-progress",
            json!({ "percent": 0, "checked": 0, "total": 0 }),
        );
    }

    // Load primary version JSON (re-downloading if missing/corrupted)
    let primary_json = ensure_version_json(http, &root, ver_clean, false, None).await?;
    let mut version_jsons = vec![(ver_clean.to_string(), primary_json.clone())];

    // If modded (inheritsFrom), also load parent vanilla version JSON
    if let Some(parent_ver) = primary_json
        .get("inheritsFrom")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && *s != ver_clean)
        && let Ok(parent_json) = ensure_version_json(http, &root, parent_ver, false, None).await
    {
        version_jsons.push((parent_ver.to_string(), parent_json));
    }

    // Collect (dest_path, url, sha1) targets
    let mut targets: Vec<(PathBuf, String, String)> = Vec::new();
    let os_name = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    };
    let arch_name = std::env::consts::ARCH;
    let libs_dir = root.join("libraries");

    for (ver_id, ver_json) in &version_jsons {
        let ver_dir = root.join("versions").join(ver_id);

        // 1. Client JAR
        if let (Some(client_url), Some(client_sha1)) = (
            ver_json
                .pointer("/downloads/client/url")
                .and_then(|v| v.as_str()),
            ver_json
                .pointer("/downloads/client/sha1")
                .and_then(|v| v.as_str()),
        ) {
            targets.push((
                ver_dir.join(format!("{}.jar", ver_id)),
                client_url.to_string(),
                client_sha1.to_string(),
            ));
        }

        // 2. Libraries
        if let Some(libs) = ver_json.get("libraries").and_then(|v| v.as_array()) {
            for lib in libs {
                if should_skip_lib(lib, os_name, arch_name) {
                    continue;
                }
                if let (Some(rel_path), Some(sha1)) = (
                    lib.pointer("/downloads/artifact/path")
                        .and_then(|v| v.as_str()),
                    lib.pointer("/downloads/artifact/sha1")
                        .and_then(|v| v.as_str()),
                ) {
                    let url = lib
                        .pointer("/downloads/artifact/url")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    targets.push((libs_dir.join(rel_path), url, sha1.to_string()));
                }
            }
        }

        // 3. Asset Index & Asset objects (download asset index if missing/corrupted!)
        if let Some(idx_id) = ver_json
            .pointer("/assetIndex/id")
            .or_else(|| ver_json.get("assets"))
            .and_then(|v| v.as_str())
        {
            let idx_path = root
                .join("assets")
                .join("indexes")
                .join(format!("{}.json", idx_id));
            let idx_url = ver_json.pointer("/assetIndex/url").and_then(|v| v.as_str());
            let idx_sha1 = ver_json
                .pointer("/assetIndex/sha1")
                .and_then(|v| v.as_str());

            if !is_file_valid_async(idx_path.clone(), idx_sha1.map(|s| s.to_string())).await
                && let Some(url) = idx_url
            {
                let _ = download_verified_with_retry(http, url, &idx_path, idx_sha1, 3).await;
            }

            if let Ok(idx_txt) = tokio::fs::read_to_string(&idx_path).await
                && let Ok(idx_json) = serde_json::from_str::<Value>(&idx_txt)
                && let Some(objects) = idx_json.get("objects").and_then(|v| v.as_object())
            {
                let objects_dir = root.join("assets").join("objects");
                for obj in objects.values() {
                    if let Some(hash) = obj.get("hash").and_then(|v| v.as_str())
                        && hash.len() >= 2
                    {
                        let prefix = &hash[..2];
                        let url = format!(
                            "https://resources.download.minecraft.net/{}/{}",
                            prefix, hash
                        );
                        targets.push((objects_dir.join(prefix).join(hash), url, hash.to_string()));
                    }
                }
            }
        }
    }

    let total = targets.len() as u64;
    let checked = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let missing = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let corrupted_removed = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let repaired = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let last_emit = std::sync::Arc::new(std::sync::Mutex::new(Instant::now()));

    let mut stream = futures_util::stream::iter(targets.into_iter().map(|(dest, url, sha1)| {
        let checked = std::sync::Arc::clone(&checked);
        let missing = std::sync::Arc::clone(&missing);
        let corrupted_removed = std::sync::Arc::clone(&corrupted_removed);
        let repaired = std::sync::Arc::clone(&repaired);
        let last_emit = std::sync::Arc::clone(&last_emit);
        async move {
            let valid = is_file_valid_async(dest.clone(), Some(sha1.clone())).await;
            if !valid {
                if dest.exists() {
                    corrupted_removed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                } else {
                    missing.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                if !url.is_empty()
                    && download_verified_with_retry(http, &url, &dest, Some(&sha1), 3)
                        .await
                        .is_ok()
                {
                    repaired.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            }
            let cur = checked.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if let Some(a) = app
                && let Ok(mut guard) = last_emit.lock()
                && guard.elapsed() >= Duration::from_millis(80)
            {
                *guard = Instant::now();
                let pct = if total > 0 {
                    ((cur as f64 / total as f64) * 100.0).min(99.0).round() as u64
                } else {
                    99
                };
                let _ = a.emit(
                    "repair-progress",
                    json!({ "percent": pct, "checked": cur, "total": total }),
                );
            }
        }
    }))
    .buffer_unordered(12);

    while stream.next().await.is_some() {}

    let mut cleaned_logs: u64 = 0;

    // 4. Prune old compressed logs (keep newest 10)
    let logs_dir = root.join("logs");
    if logs_dir.is_dir()
        && let Ok(entries) = fs::read_dir(&logs_dir)
    {
        let mut gz_logs: Vec<(PathBuf, SystemTime)> = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with(".log.gz"))
            {
                let mtime = fs::metadata(&p)
                    .and_then(|m| m.modified())
                    .unwrap_or(UNIX_EPOCH);
                gz_logs.push((p, mtime));
            }
        }
        gz_logs.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
        for (old, _) in gz_logs.into_iter().skip(10) {
            if fs::remove_file(old).is_ok() {
                cleaned_logs += 1;
            }
        }
    }

    // 5. Remove stale temporary installer files older than 7 days
    let installers_dir = root.join("installers");
    if installers_dir.is_dir()
        && let Ok(entries) = fs::read_dir(&installers_dir)
    {
        let cutoff = SystemTime::now()
            .checked_sub(Duration::from_secs(7 * 24 * 3600))
            .unwrap_or(UNIX_EPOCH);
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && let Ok(meta) = fs::metadata(&p)
                && let Ok(mtime) = meta.modified()
                && mtime < cutoff
                && fs::remove_file(p).is_ok()
            {
                cleaned_logs += 1;
            }
        }
    }

    let checked_val = checked.load(std::sync::atomic::Ordering::Relaxed);
    let missing_val = missing.load(std::sync::atomic::Ordering::Relaxed);
    let corrupted_val = corrupted_removed.load(std::sync::atomic::Ordering::Relaxed);
    let repaired_val = repaired.load(std::sync::atomic::Ordering::Relaxed);

    if let Some(a) = app {
        let _ = a.emit(
            "repair-progress",
            json!({ "percent": 100, "checked": checked_val, "total": total }),
        );
    }

    Ok(json!({
        "success": true,
        "checked": checked_val,
        "missing": missing_val,
        "corruptedRemoved": corrupted_val,
        "repaired": repaired_val,
        "cleanedLogs": cleaned_logs
    }))
}

fn is_valid_version_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
}

/// Resolve and download (if missing) a Fabric or Quilt loader profile JSON into
/// `<instance_dir>/versions/<loader>-loader-<loader_ver>-<mc_ver>/`.
pub async fn ensure_fabric_or_quilt_profile(
    http: &Client,
    instance_dir: &str,
    loader: &str,
    mc_version: &str,
    loader_version: Option<&str>,
    offline: bool,
) -> Result<String, String> {
    let root = assert_renderer_write_sandbox(instance_dir, AccessMode::Write)?;
    let (prefix, meta_base, label) = match loader {
        "fabric" => (
            "fabric-loader-",
            "https://meta.fabricmc.net/v2/versions/loader",
            "Fabric",
        ),
        "quilt" => (
            "quilt-loader-",
            "https://meta.quiltmc.org/v3/versions/loader",
            "Quilt",
        ),
        _ => return Err(format!("Loader non supporté: {}", loader)),
    };

    let mc_ver = mc_version.trim();
    if !is_valid_version_token(mc_ver) {
        return Err(format!("Version Minecraft invalide ({}).", mc_ver));
    }

    let mut resolved_loader = loader_version
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if let Some(ref lv) = resolved_loader
        && !is_valid_version_token(lv)
    {
        return Err(format!("Version {} invalide ({}).", label, lv));
    }

    let versions_dir = root.join("versions");
    if resolved_loader.is_none() && versions_dir.is_dir() {
        let suffix = format!("-{}", mc_ver);
        if let Ok(entries) = fs::read_dir(&versions_dir) {
            for entry in entries.flatten() {
                if let Ok(name) = entry.file_name().into_string()
                    && name.starts_with(prefix)
                    && name.ends_with(&suffix)
                {
                    let inner = &name[prefix.len()..name.len() - suffix.len()];
                    if is_valid_version_token(inner) {
                        resolved_loader = Some(inner.to_string());
                        break;
                    }
                }
            }
        }
    }

    let loader_ver = match resolved_loader {
        Some(v) => v,
        None => {
            if offline {
                return Err("Impossible de télécharger les métadonnées hors ligne.".into());
            }
            let list_url = format!("{}/{}", meta_base, mc_ver);
            let resp = http
                .get(&list_url)
                .timeout(Duration::from_secs(15))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("HTTP {}", resp.status()));
            }
            let list: Value = resp.json().await.map_err(|e| e.to_string())?;
            list.as_array()
                .and_then(|arr| arr.first())
                .and_then(|item| item.pointer("/loader/version"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| {
                    format!(
                        "Aucune version {} disponible pour Minecraft {}",
                        label, mc_ver
                    )
                })?
        }
    };

    if !is_valid_version_token(&loader_ver) {
        return Err(format!("Version {} invalide ({}).", label, loader_ver));
    }

    let custom_ver_name = format!("{}{}-{}", prefix, loader_ver, mc_ver);
    let profile_dir = versions_dir.join(&custom_ver_name);
    let json_path = profile_dir.join(format!("{}.json", custom_ver_name));

    if !json_path.is_file() {
        if offline {
            return Err("Impossible de télécharger les métadonnées hors ligne.".into());
        }
        let profile_url = format!("{}/{}/{}/profile/json", meta_base, mc_ver, loader_ver);
        let resp = http
            .get(&profile_url)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("Impossible d'obtenir le profil {}.", label));
        }
        let bytes = resp.bytes().await.map_err(|e| e.to_string())?.to_vec();
        let dest = json_path.clone();
        tokio::task::spawn_blocking(move || write_atomic(&dest, &bytes))
            .await
            .map_err(|e| e.to_string())??;
    }

    Ok(custom_ver_name)
}

/// Read cached Mojang versions (`$DATA/versions_cache.json`) or refresh them from Mojang.
pub async fn get_mojang_versions(
    http: &Client,
    refresh: bool,
    offline: bool,
) -> Result<Value, String> {
    let cache_path = crate::sandbox::safe_data_dir().join("versions_cache.json");
    if !refresh {
        if cache_path.is_file()
            && let Ok(txt) = tokio::fs::read_to_string(&cache_path).await
            && let Ok(val) = serde_json::from_str::<Value>(&txt)
            && val.as_array().is_some_and(|a| !a.is_empty())
        {
            return Ok(val);
        }
        return Ok(json!([]));
    }

    if offline {
        return Ok(json!([]));
    }

    for url in [
        "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
        "https://launchermeta.mojang.com/mc/game/version_manifest.json",
    ] {
        let Ok(resp) = http.get(url).timeout(Duration::from_secs(7)).send().await else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(data) = resp.json::<Value>().await else {
            continue;
        };
        if let Some(versions) = data
            .get("versions")
            .filter(|v| v.as_array().is_some_and(|a| !a.is_empty()))
        {
            let out = versions.clone();
            if let Ok(bytes) = serde_json::to_vec(&out) {
                let dest = cache_path.clone();
                let _ = tokio::task::spawn_blocking(move || write_atomic(&dest, &bytes)).await;
            }
            return Ok(out);
        }
    }

    Ok(json!([]))
}
