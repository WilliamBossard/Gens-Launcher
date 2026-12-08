//! Phase 4 (libraries & natives) and Phase 5 (assets) preparation for Minecraft launch.

use super::download::{
    download_verified_with_abort, download_verified_with_retry, extract_natives_jar,
    is_file_valid_async,
};
use super::launch_utils::safe_sub_path;
use super::rules::{
    current_arch_name, current_os_name, lib_coord_key, maven_coord_to_path, parse_mc_version,
    should_skip_lib,
};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use tokio::sync::Semaphore;

#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare_libraries_and_natives(
    app: &AppHandle,
    http: &Client,
    libs_dir: &Path,
    natives_dir: &Path,
    base_json: &Value,
    custom_json: Option<&Value>,
    legacy_forge_jar: Option<&PathBuf>,
    ver_number: &str,
    offline: bool,
    default_lib_repo: &str,
    inst_id: &str,
    abort_flag: &Arc<AtomicBool>,
) -> Result<(Vec<String>, HashSet<String>), String> {
    // 4. Bibliothèques + Natives (custom en premier pour déduplication, mavenFiles téléchargés mais hors -cp)
    let mut runtime_libs: Vec<&Value> = Vec::new();
    let mut maven_only_libs: Vec<&Value> = Vec::new();
    if let Some(c) = &custom_json {
        if let Some(arr) = c.get("libraries").and_then(|v| v.as_array()) {
            runtime_libs.extend(arr.iter());
        }
        if let Some(arr) = c.get("mavenFiles").and_then(|v| v.as_array()) {
            maven_only_libs.extend(arr.iter());
        }
    }
    if let Some(arr) = base_json.get("libraries").and_then(|v| v.as_array()) {
        runtime_libs.extend(arr.iter());
    }

    let current_os = current_os_name();
    let current_arch = current_arch_name();
    let parsed_ver_nat = parse_mc_version(ver_number);
    let is_modern_natives =
        parsed_ver_nat.0 >= 26 || (parsed_ver_nat.0 == 1 && parsed_ver_nat.1 >= 19);
    let mut cp_entries: Vec<String> = Vec::new();
    let mut seen_cp: HashSet<String> = HashSet::new();
    let mut seen_coords: HashSet<String> = HashSet::new();
    let mut candidate_dls: Vec<(String, PathBuf, Option<String>)> = Vec::new();
    let mut dl_tasks: Vec<(String, PathBuf, Option<String>)> = Vec::new();
    let mut native_jars: Vec<PathBuf> = Vec::new();

    if let Some(lf) = legacy_forge_jar {
        let s = lf.to_string_lossy().to_string();
        if seen_cp.insert(s.clone()) {
            cp_entries.push(s);
        }
    }

    for lib in &runtime_libs {
        if should_skip_lib(lib, current_os, current_arch) {
            continue;
        }
        // Déduplication par group:artifact[:classifier] (le modloader prime sur Vanilla)
        if let Some(name) = lib.get("name").and_then(|v| v.as_str()) {
            if name.contains("forge-installer") || name.ends_with(":installer") {
                continue;
            }
            if let Some(key) = lib_coord_key(name)
                && !seen_coords.insert(key)
            {
                continue;
            }
        }
        if let Some(art) = lib.pointer("/downloads/artifact") {
            if let (Some(rel), Some(url)) = (
                art.get("path").and_then(|v| v.as_str()),
                art.get("url").and_then(|v| v.as_str()),
            ) {
                if rel.ends_with("-installer.jar") {
                    continue;
                }
                let target = safe_sub_path(libs_dir, rel)?;
                let sha1 = art
                    .get("sha1")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let s = target.to_string_lossy().to_string();
                if seen_cp.insert(s.clone()) {
                    cp_entries.push(s);
                }
                if !url.is_empty() {
                    candidate_dls.push((url.to_string(), target, sha1));
                }
            }
        } else if let Some(name) = lib.get("name").and_then(|v| v.as_str())
            && let Some(rel) = maven_coord_to_path(name)
        {
            let target = safe_sub_path(libs_dir, &rel)?;
            let base_url = lib
                .get("url")
                .and_then(|v| v.as_str())
                .unwrap_or(default_lib_repo);
            let url = format!("{}/{}", base_url.trim_end_matches('/'), rel);
            let s = target.to_string_lossy().to_string();
            if seen_cp.insert(s.clone()) {
                cp_entries.push(s);
            }
            if !target.is_file() {
                dl_tasks.push((url, target, None));
            }
        }

        // Native classifier (ignoré pour MC >= 1.19, avec fallback natives-macos sur macOS)
        let native_obj = if is_modern_natives {
            None
        } else if cfg!(target_os = "windows") {
            lib.pointer("/downloads/classifiers/natives-windows")
        } else if cfg!(target_os = "macos") {
            lib.pointer("/downloads/classifiers/natives-osx")
                .or_else(|| lib.pointer("/downloads/classifiers/natives-macos"))
        } else {
            lib.pointer("/downloads/classifiers/natives-linux")
        };
        if let Some(nat) = native_obj
            && let (Some(rel), Some(url)) = (
                nat.get("path").and_then(|v| v.as_str()),
                nat.get("url").and_then(|v| v.as_str()),
            )
        {
            let target = safe_sub_path(libs_dir, rel)?;
            let sha1 = nat
                .get("sha1")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            native_jars.push(target.clone());
            if !url.is_empty() {
                candidate_dls.push((url.to_string(), target, sha1));
            }
        }
    }

    // mavenFiles : téléchargés sur disque mais JAMAIS ajoutés au classpath -cp
    for lib in &maven_only_libs {
        if should_skip_lib(lib, current_os, current_arch) {
            continue;
        }
        if let Some(art) = lib.pointer("/downloads/artifact")
            && let (Some(rel), Some(url)) = (
                art.get("path").and_then(|v| v.as_str()),
                art.get("url").and_then(|v| v.as_str()),
            )
        {
            let target = safe_sub_path(libs_dir, rel)?;
            let sha1 = art
                .get("sha1")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            if !url.is_empty() {
                candidate_dls.push((url.to_string(), target, sha1));
            }
        }
    }

    if !candidate_dls.is_empty() {
        let checked = futures_util::stream::iter(candidate_dls)
            .map(|(url, target, sha1)| async move {
                if !is_file_valid_async(target.clone(), sha1.clone()).await {
                    Some((url, target, sha1))
                } else {
                    None
                }
            })
            .buffer_unordered(12)
            .collect::<Vec<_>>()
            .await;
        dl_tasks.extend(checked.into_iter().flatten());
    }

    if !dl_tasks.is_empty() {
        if offline {
            return Err(format!(
                "{} bibliothèque(s) manquante(s) en mode hors-ligne.",
                dl_tasks.len()
            ));
        }
        let total = dl_tasks.len();
        let done = Arc::new(AtomicUsize::new(0));
        let errors: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let sem = Arc::new(Semaphore::new(12));
        let mut handles = Vec::new();
        for (url, target, sha1) in dl_tasks {
            let http_c = http.clone();
            let sem_c = Arc::clone(&sem);
            let done_c = Arc::clone(&done);
            let errs_c = Arc::clone(&errors);
            let app_c = app.clone();
            let id_c = inst_id.to_string();
            let abort_c = Arc::clone(abort_flag);
            handles.push(tokio::spawn(async move {
                if abort_c.load(Ordering::SeqCst) {
                    return;
                }
                let _permit = sem_c.acquire().await.ok();
                if abort_c.load(Ordering::SeqCst) {
                    return;
                }
                if !is_file_valid_async(target.clone(), sha1.clone()).await
                    && let Err(e) = download_verified_with_abort(
                        &http_c,
                        &url,
                        &target,
                        sha1.as_deref(),
                        3,
                        Some(&abort_c),
                    )
                    .await
                    && let Ok(mut list) = errs_c.lock()
                {
                    list.push(format!("{}: {}", url, e));
                }
                let c = done_c.fetch_add(1, Ordering::Relaxed) + 1;
                let _ = app_c.emit(
                    "mc-progress",
                    json!({ "instanceId": id_c, "type": "classes", "task": c, "total": total }),
                );
            }));
        }
        for h in handles {
            let _ = h.await;
        }
        if abort_flag.load(Ordering::SeqCst) {
            return Err("Lancement annulé par l'utilisateur.".into());
        }
        let failed = errors.lock().map(|v| v.clone()).unwrap_or_default();
        if !failed.is_empty() {
            return Err(format!(
                "Échec du téléchargement de {} bibliothèque(s) (ex: {})",
                failed.len(),
                failed[0]
            ));
        }
    }

    // Extraire les natives si MC < 1.19 et que .natives_complete est absent ;
    // pour MC >= 1.19, créer les sous-dossiers java/jna/lwjgl/netty (Node handler.js parity).
    let parsed_ver_nat = parse_mc_version(ver_number);
    let is_modern_natives =
        parsed_ver_nat.0 >= 26 || (parsed_ver_nat.0 == 1 && parsed_ver_nat.1 >= 19);
    if is_modern_natives {
        for sub in ["java", "jna", "lwjgl", "netty"] {
            let _ = tokio::fs::create_dir_all(natives_dir.join(sub)).await;
        }
    }
    let natives_stamp = natives_dir.join(".natives_complete");
    if !is_modern_natives && !native_jars.is_empty() && !natives_stamp.is_file() {
        let nat_dir_c = natives_dir.to_path_buf();
        let jars_c = native_jars;
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            for jar in jars_c {
                if jar.is_file() {
                    extract_natives_jar(&jar, &nat_dir_c)?;
                }
            }
            let _ = fs::write(nat_dir_c.join(".natives_complete"), "ok");
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())??;
    }
    Ok((cp_entries, seen_cp))
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare_assets(
    app: &AppHandle,
    http: &Client,
    opts: &Value,
    root: &Path,
    assets_dir: &Path,
    base_json: &Value,
    offline: bool,
    resource_base_url: &str,
    inst_id: &str,
    abort_flag: &Arc<AtomicBool>,
) -> Result<(String, bool, PathBuf), String> {
    let resource_base_url = resource_base_url.to_string();
    // 5. Assets (vérification taille, erreur fatale si échec, copie legacy resources/)
    let asset_index_id = base_json
        .pointer("/assetIndex/id")
        .and_then(|v| v.as_str())
        .unwrap_or("legacy")
        .to_string();
    let mut use_legacy_resources = false;
    let legacy_resources_dir = root.join("resources");
    if let Some(ai_url) = base_json
        .pointer("/assetIndex/url")
        .and_then(|v| v.as_str())
    {
        let idx_path = opts
            .pointer("/overrides/assetIndex")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|id| assets_dir.join("indexes").join(format!("{}.json", id)))
            .unwrap_or_else(|| {
                assets_dir
                    .join("indexes")
                    .join(format!("{}.json", asset_index_id))
            });
        let ai_sha1 = base_json
            .pointer("/assetIndex/sha1")
            .and_then(|v| v.as_str());
        if !is_file_valid_async(idx_path.clone(), ai_sha1.map(|s| s.to_string())).await && !offline
        {
            download_verified_with_retry(http, ai_url, &idx_path, ai_sha1, 3).await?;
        }
        if let Ok(txt) = tokio::fs::read_to_string(&idx_path).await
            && let Ok(idx_doc) = serde_json::from_str::<Value>(&txt)
            && let Some(objs) = idx_doc.get("objects").and_then(|v| v.as_object())
        {
            let map_to_res = idx_doc
                .get("map_to_resources")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
                || asset_index_id == "legacy"
                || asset_index_id == "pre-1.6";
            let objs_owned: Vec<(String, Option<u64>)> = objs
                .values()
                .filter_map(|obj| {
                    let h = obj.get("hash").and_then(|v| v.as_str())?;
                    if h.len() < 2 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return None;
                    }
                    let expected_size = obj.get("size").and_then(|v| v.as_u64());
                    Some((h.to_string(), expected_size))
                })
                .collect();
            let assets_dir_c = assets_dir.to_path_buf();
            let missing: Vec<(String, PathBuf)> = tokio::task::spawn_blocking(move || {
                let mut out = Vec::new();
                for (h, expected_size) in objs_owned {
                    let p = assets_dir_c.join("objects").join(&h[..2]).join(&h);
                    let valid = match fs::metadata(&p) {
                        Ok(m) if m.is_file() => expected_size.is_none_or(|sz| m.len() == sz),
                        _ => false,
                    };
                    if !valid {
                        out.push((h, p));
                    }
                }
                out
            })
            .await
            .map_err(|e| e.to_string())?;
            if !missing.is_empty() && !offline {
                let total = missing.len();
                let done = Arc::new(AtomicUsize::new(0));
                let asset_errors: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
                let sem = Arc::new(Semaphore::new(16));
                let mut handles = Vec::new();
                for (h, p) in missing {
                    let http_c = http.clone();
                    let sem_c = Arc::clone(&sem);
                    let done_c = Arc::clone(&done);
                    let errs_c = Arc::clone(&asset_errors);
                    let app_c = app.clone();
                    let id_c = inst_id.to_string();
                    let abort_c = Arc::clone(abort_flag);
                    let res_base_c = resource_base_url.clone();
                    handles.push(tokio::spawn(async move {
                            if abort_c.load(Ordering::SeqCst) {
                                return;
                            }
                            let _permit = sem_c.acquire().await.ok();
                            if abort_c.load(Ordering::SeqCst) {
                                return;
                            }
                            let url = format!("{}/{}/{}", res_base_c, &h[..2], h);
                            if let Err(e) = download_verified_with_abort(
                                &http_c,
                                &url,
                                &p,
                                Some(&h),
                                3,
                                Some(&abort_c),
                            )
                            .await
                                && let Ok(mut list) = errs_c.lock()
                            {
                                list.push(format!("{}: {}", h, e));
                            }
                            let c = done_c.fetch_add(1, Ordering::Relaxed) + 1;
                            if c.is_multiple_of(10) || c == total {
                                let _ = app_c.emit(
                                    "mc-progress",
                                    json!({ "instanceId": id_c, "type": "assets", "task": c, "total": total }),
                                );
                            }
                        }));
                }
                for h in handles {
                    let _ = h.await;
                }
                if abort_flag.load(Ordering::SeqCst) {
                    return Err("Lancement annulé par l'utilisateur.".into());
                }
                let failed_assets = asset_errors.lock().map(|v| v.clone()).unwrap_or_default();
                if !failed_assets.is_empty() {
                    return Err(format!(
                        "Échec du téléchargement de {} asset(s) (ex: {}).",
                        failed_assets.len(),
                        failed_assets[0]
                    ));
                }
            }
            if map_to_res {
                use_legacy_resources = true;
                let objects_dir = assets_dir.join("objects");
                let res_dir = legacy_resources_dir.clone();
                let pairs: Vec<(String, String)> = objs
                    .iter()
                    .filter_map(|(rel, obj)| {
                        obj.get("hash")
                            .and_then(|v| v.as_str())
                            .filter(|h| h.len() >= 2 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                            .map(|h| (rel.clone(), h.to_string()))
                    })
                    .collect();
                let _ = tokio::task::spawn_blocking(move || {
                    for (rel, h) in pairs {
                        let src = objects_dir.join(&h[..2]).join(&h);
                        if let Ok(dst) = safe_sub_path(&res_dir, &rel)
                            && !dst.is_file()
                            && src.is_file()
                        {
                            if let Some(parent) = dst.parent() {
                                let _ = fs::create_dir_all(parent);
                            }
                            let _ = fs::copy(&src, &dst);
                        }
                    }
                })
                .await;
            }
        }
    }
    Ok((asset_index_id, use_legacy_resources, legacy_resources_dir))
}
