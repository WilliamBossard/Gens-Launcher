//! GameManager: Minecraft launch orchestration, parallel library/asset downloads,
//! process tracking, instance lock files, and log secret redaction.

use super::download::{
    download_verified_with_retry, ensure_version_json, extract_natives_jar, is_file_valid_async,
};
use super::forge::resolve_forged_wrapped;
use super::rules::{
    current_arch_name, current_os_name, default_os_jvm_arg, extract_arg_strings, lib_coord_key,
    maven_coord_to_path, parse_mc_version, should_skip_lib, substitute_vars,
};
use crate::game_validation::{
    validate_custom_jvm_args, validate_custom_launch_args, validate_java_executable,
    validate_launch_overrides, validate_safe_segment,
};
use crate::sandbox::{
    assert_read_sandbox_opts, assert_renderer_write_sandbox, safe_data_dir, AccessMode,
};
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::Semaphore;

fn safe_sub_path(base: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if p.is_absolute() {
        return Err(format!("Chemin relatif invalide (absolu): {}", rel));
    }
    for comp in p.components() {
        if matches!(comp, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
            return Err(format!("Traversée de chemin détectée dans: {}", rel));
        }
    }
    Ok(base.join(p))
}

pub struct GameManager {
    running_pids: Mutex<HashMap<String, u32>>,
    pending_launches: Mutex<HashSet<String>>,
    abort_flags: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl GameManager {
    pub fn new() -> Self {
        Self {
            running_pids: Mutex::new(HashMap::new()),
            pending_launches: Mutex::new(HashSet::new()),
            abort_flags: Mutex::new(HashMap::new()),
        }
    }

    pub fn still_running(&self) -> Vec<String> {
        let mut alive: HashSet<String> = self
            .running_pids
            .lock()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();

        // Also scan instances/*/instance.lock for detached/surviving Java processes
        let instances_dir = safe_data_dir().join("instances");
        if let Ok(entries) = fs::read_dir(&instances_dir) {
            for entry in entries.flatten() {
                let folder = entry.path();
                if !folder.is_dir() {
                    continue;
                }
                let lock_file = folder.join("instance.lock");
                if !lock_file.is_file() {
                    continue;
                }
                let raw = fs::read_to_string(&lock_file).unwrap_or_default();
                let trimmed = raw.trim();
                if trimmed.is_empty()
                    && let Ok(meta) = fs::metadata(&lock_file)
                    && let Ok(modified) = meta.modified()
                    && SystemTime::now()
                        .duration_since(modified)
                        .unwrap_or(Duration::from_secs(60))
                        < Duration::from_secs(10)
                {
                    continue;
                }
                let pid_opt: Option<u32> = if trimmed.starts_with('{') {
                    serde_json::from_str::<Value>(trimmed)
                        .ok()
                        .and_then(|v| v.get("pid").and_then(|p| p.as_u64()))
                        .map(|n| n as u32)
                } else {
                    trimmed.parse::<u32>().ok()
                };
                if let Some(pid) = pid_opt
                    && pid > 0
                    && is_running_java_pid(pid)
                {
                    let mut inst_name = entry.file_name().to_string_lossy().to_string();
                    if let Ok(jtxt) = fs::read_to_string(folder.join("instance.json"))
                        && let Ok(jv) = serde_json::from_str::<Value>(&jtxt)
                        && let Some(n) = jv.get("name").and_then(|v| v.as_str())
                        && !n.is_empty()
                    {
                        inst_name = n.to_string();
                    }
                    alive.insert(inst_name);
                    continue;
                }
                // Stale lock file -> clean up
                let _ = fs::remove_file(&lock_file);
            }
        }
        alive.into_iter().collect()
    }

    pub fn force_stop(&self, app: Option<&AppHandle>, instance_id: &str) -> Value {
        let mut stopped = false;
        if let Ok(flags) = self.abort_flags.lock()
            && let Some(flag) = flags.get(instance_id)
        {
            flag.store(true, Ordering::SeqCst);
            stopped = true;
        }
        let pid = self
            .running_pids
            .lock()
            .ok()
            .and_then(|mut m| m.remove(instance_id));
        if let Some(pid) = pid {
            kill_pid(pid);
            if let Some(a) = app {
                let _ = a.emit("mc-close", json!({ "instanceId": instance_id, "code": 0 }));
            }
            return json!({ "success": true });
        }
        // Fallback: check instance.lock for detached/surviving Java processes
        let instances_dir = safe_data_dir().join("instances");
        if let Ok(entries) = fs::read_dir(&instances_dir) {
            for entry in entries.flatten() {
                let folder = entry.path();
                if !folder.is_dir() {
                    continue;
                }
                let folder_name = entry.file_name().to_string_lossy().to_string();
                let mut inst_name = folder_name.clone();
                if let Ok(jtxt) = fs::read_to_string(folder.join("instance.json"))
                    && let Ok(jv) = serde_json::from_str::<Value>(&jtxt)
                    && let Some(n) = jv.get("name").and_then(|v| v.as_str())
                    && !n.is_empty()
                {
                    inst_name = n.to_string();
                }
                if inst_name != instance_id && folder_name != instance_id {
                    continue;
                }
                let lock_file = folder.join("instance.lock");
                if let Ok(raw) = fs::read_to_string(&lock_file) {
                    let trimmed = raw.trim();
                    let pid_opt: Option<u32> = if trimmed.starts_with('{') {
                        serde_json::from_str::<Value>(trimmed)
                            .ok()
                            .and_then(|v| v.get("pid").and_then(|p| p.as_u64()))
                            .map(|n| n as u32)
                    } else {
                        trimmed.parse::<u32>().ok()
                    };
                    if let Some(p) = pid_opt
                        && p > 0
                        && is_running_java_pid(p)
                    {
                        kill_pid(p);
                        let _ = fs::remove_file(&lock_file);
                        if let Some(a) = app {
                            let _ = a.emit("mc-close", json!({ "instanceId": instance_id, "code": 0 }));
                        }
                        return json!({ "success": true });
                    }
                    let _ = fs::remove_file(&lock_file);
                }
            }
        }
        json!({ "success": stopped })
    }

    pub async fn launch_game(&self, app: AppHandle, http: Client, opts: Value) {
        let inst_id = opts
            .get("instanceId")
            .or_else(|| opts.get("instanceName"))
            .and_then(|v| v.as_str())
            .unwrap_or("default")
            .to_string();

        let abort_flag = Arc::new(AtomicBool::new(false));
        // Prevent duplicate concurrent launches for the same instance
        {
            let already_running = self
                .running_pids
                .lock()
                .map(|m| m.contains_key(&inst_id))
                .unwrap_or(false);
            let mut pending = self
                .pending_launches
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if already_running || !pending.insert(inst_id.clone()) {
                let _ = app.emit(
                    "launch-game-rejected",
                    json!({ "instanceId": inst_id, "reason": "ALREADY_RUNNING" }),
                );
                return;
            }
            if let Ok(mut flags) = self.abort_flags.lock() {
                flags.insert(inst_id.clone(), Arc::clone(&abort_flag));
            }
        }

        let res = self
            .launch_game_inner(&app, &http, &inst_id, &opts, &abort_flag)
            .await;
        if let Ok(mut pending) = self.pending_launches.lock() {
            pending.remove(&inst_id);
        }
        if let Ok(mut flags) = self.abort_flags.lock() {
            flags.remove(&inst_id);
        }
        if let Err(err) = res {
            let _ = app.emit(
                "mc-data",
                json!({ "instanceId": inst_id, "data": format!("[Launcher] Erreur: {}", err) }),
            );
            let _ = app.emit("mc-close", json!({ "instanceId": inst_id, "code": 1 }));
        }
    }

    async fn launch_game_inner(
        &self,
        app: &AppHandle,
        http: &Client,
        inst_id: &str,
        opts: &Value,
        abort_flag: &Arc<AtomicBool>,
    ) -> Result<(), String> {
        let root_raw = opts
            .get("root")
            .and_then(|v| v.as_str())
            .ok_or("Dossier root manquant")?;
        let root = assert_renderer_write_sandbox(root_raw, AccessMode::Write)?;
        validate_launch_overrides(opts)?;
        let validated_jvm_args = validate_custom_jvm_args(opts.get("customArgs"))?;
        let validated_launch_args = validate_custom_launch_args(opts.get("customLaunchArgs"))?;

        let java_exe = opts
            .get("javaPath")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("java");
        validate_java_executable(java_exe)?;

        let offline = opts
            .get("offline")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let ver_number_raw = opts
            .pointer("/version/number")
            .and_then(|v| v.as_str())
            .ok_or("Version Minecraft manquante")?;
        let ver_number_owned = validate_safe_segment(ver_number_raw, "version.number")?;
        let ver_number = ver_number_owned.as_str();
        let ver_custom_owned = match opts
            .pointer("/version/custom")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            Some(c) => Some(validate_safe_segment(c, "version.custom")?),
            None => None,
        };
        let ver_custom = ver_custom_owned.as_deref();

        let game_dir = opts
            .pointer("/overrides/gameDirectory")
            .and_then(|v| v.as_str())
            .map(PathBuf::from)
            .unwrap_or_else(|| root.clone());
        let cwd_dir = opts
            .pointer("/overrides/cwd")
            .and_then(|v| v.as_str())
            .map(PathBuf::from)
            .unwrap_or_else(|| game_dir.clone());
        let assets_dir = opts
            .pointer("/overrides/assetRoot")
            .and_then(|v| v.as_str())
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("assets"));
        let libs_dir = opts
            .pointer("/overrides/libraryRoot")
            .and_then(|v| v.as_str())
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("libraries"));
        let natives_dir = opts
            .pointer("/overrides/natives")
            .and_then(|v| v.as_str())
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("natives").join(ver_custom.unwrap_or(ver_number)));

        tokio::fs::create_dir_all(&game_dir)
            .await
            .map_err(|e| e.to_string())?;
        tokio::fs::create_dir_all(&cwd_dir)
            .await
            .map_err(|e| e.to_string())?;
        tokio::fs::create_dir_all(&assets_dir)
            .await
            .map_err(|e| e.to_string())?;
        tokio::fs::create_dir_all(&libs_dir)
            .await
            .map_err(|e| e.to_string())?;
        tokio::fs::create_dir_all(&natives_dir)
            .await
            .map_err(|e| e.to_string())?;

        let _ = app.emit(
            "mc-data",
            json!({ "instanceId": inst_id, "data": format!("[Gens-Core] Préparation de Minecraft {}...", ver_custom.unwrap_or(ver_number)) }),
        );

        // 0. Extraction optionnelle de clientPackage (archive locale ou HTTPS, parité launcher.js::extractPackage)
        if let Some(cp_raw) = opts
            .get("clientPackage")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            let sentinel = root.join("CLIENT_PACKAGE_EXTRACTED");
            if !sentinel.is_file() {
                if cp_raw.starts_with("https://") {
                    if offline {
                        return Err("clientPackage distant indisponible en mode hors-ligne.".into());
                    }
                    let pkg_zip = root.join("clientPackage.zip");
                    download_verified_with_retry(http, cp_raw, &pkg_zip, None, 3).await?;
                    let zip_str = pkg_zip.to_string_lossy().to_string();
                    let root_str = root.to_string_lossy().to_string();
                    tokio::task::spawn_blocking(move || {
                        crate::archive::extract_zip(&zip_str, &root_str)
                    })
                    .await
                    .map_err(|e| e.to_string())??;
                    let _ = tokio::fs::remove_file(&pkg_zip).await;
                } else {
                    let zip_str = cp_raw.to_string();
                    let root_str = root.to_string_lossy().to_string();
                    tokio::task::spawn_blocking(move || {
                        crate::archive::extract_zip(&zip_str, &root_str)
                    })
                    .await
                    .map_err(|e| e.to_string())??;
                }
                let _ = tokio::fs::write(&sentinel, "ok").await;
            }
        }

        let meta_url_override = opts
            .pointer("/overrides/url/meta")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        let resource_base_url = opts
            .pointer("/overrides/url/resource")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().trim_end_matches('/'))
            .filter(|s| !s.is_empty())
            .unwrap_or("https://resources.download.minecraft.net")
            .to_string();
        let default_lib_repo = opts
            .pointer("/overrides/url/defaultRepoForge")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("https://libraries.minecraft.net/");

        // 1. Charger/Télécharger le JSON de version de base (ou override)
        let base_json = if let Some(vj_override) = opts
            .pointer("/overrides/versionJson")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            let txt = tokio::fs::read_to_string(vj_override)
                .await
                .map_err(|e| e.to_string())?;
            serde_json::from_str::<Value>(&txt).map_err(|e| e.to_string())?
        } else {
            ensure_version_json(http, &root, ver_number, offline, meta_url_override).await?
        };
        if abort_flag.load(Ordering::SeqCst) {
            return Err("Lancement annulé par l'utilisateur.".into());
        }

        // 2. Client JAR (ou override + copie vers versions/<custom>/<custom>.jar si absent)
        let has_mc_jar_override = opts
            .pointer("/overrides/minecraftJar")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.is_empty());
        let client_jar = opts
            .pointer("/overrides/minecraftJar")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                root.join("versions")
                    .join(ver_number)
                    .join(format!("{}.jar", ver_number))
            });
        if let Some(dl) = base_json.pointer("/downloads/client") {
            let url = dl.get("url").and_then(|v| v.as_str()).unwrap_or("");
            let sha1 = dl.get("sha1").and_then(|v| v.as_str());
            if !url.is_empty()
                && !is_file_valid_async(client_jar.clone(), sha1.map(|s| s.to_string())).await
            {
                if offline {
                    return Err(format!(
                        "Client JAR {} manquant en mode hors-ligne.",
                        ver_number
                    ));
                }
                let _ = app.emit(
                    "mc-progress",
                    json!({ "instanceId": inst_id, "type": "client", "task": 0, "total": 1 }),
                );
                download_verified_with_retry(http, url, &client_jar, sha1, 3).await?;
                let _ = app.emit(
                    "mc-progress",
                    json!({ "instanceId": inst_id, "type": "client", "task": 1, "total": 1 }),
                );
            }
        }
        let client_jar = if let Some(cust) = ver_custom.filter(|_| !has_mc_jar_override) {
            let custom_jar = root
                .join("versions")
                .join(cust)
                .join(format!("{}.jar", cust));
            if !custom_jar.is_file() && client_jar.is_file() {
                if let Some(parent) = custom_jar.parent() {
                    let _ = tokio::fs::create_dir_all(parent).await;
                }
                let _ = tokio::fs::copy(&client_jar, &custom_jar).await;
            }
            if custom_jar.is_file() {
                custom_jar
            } else {
                client_jar
            }
        } else {
            client_jar
        };
        if abort_flag.load(Ordering::SeqCst) {
            return Err("Lancement annulé par l'utilisateur.".into());
        }

        // 3. Profil custom (Fabric / Quilt / Forge / NeoForge) + ForgeWrapper si opts.forge fourni
        let mut custom_json: Option<Value> = None;
        let mut fw_extra_jvm: Vec<String> = Vec::new();
        let mut legacy_forge_jar: Option<PathBuf> = None;
        if let Some(forge_path_raw) = opts
            .get("forge")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            let forge_jar = assert_read_sandbox_opts(forge_path_raw, true, false)?;
            let forge_jar_for_legacy = forge_jar.clone();
            let (fw_json, extra_jvm, is_legacy) = resolve_forged_wrapped(
                http,
                &root,
                ver_number,
                &forge_jar,
                &libs_dir,
                &client_jar,
                opts,
            )
            .await?;
            fw_extra_jvm = extra_jvm;
            if is_legacy {
                legacy_forge_jar = Some(forge_jar_for_legacy);
            }
            custom_json = Some(fw_json);
        } else if let Some(cust) = ver_custom {
            let p = root
                .join("versions")
                .join(cust)
                .join(format!("{}.json", cust));
            if !p.is_file() {
                return Err(format!(
                    "JSON de version personnalisée introuvable: {}",
                    p.display()
                ));
            }
            let txt = tokio::fs::read_to_string(&p)
                .await
                .map_err(|e| e.to_string())?;
            custom_json = Some(serde_json::from_str(&txt).map_err(|e| e.to_string())?);
        }

        // 4. Bibliothèques + Natives (custom en premier pour déduplication, mavenFiles téléchargés mais hors -cp)
        let mut runtime_libs: Vec<Value> = Vec::new();
        let mut maven_only_libs: Vec<Value> = Vec::new();
        if let Some(c) = &custom_json {
            if let Some(arr) = c.get("libraries").and_then(|v| v.as_array()) {
                runtime_libs.extend(arr.iter().cloned());
            }
            if let Some(arr) = c.get("mavenFiles").and_then(|v| v.as_array()) {
                maven_only_libs.extend(arr.iter().cloned());
            }
        }
        if let Some(arr) = base_json.get("libraries").and_then(|v| v.as_array()) {
            runtime_libs.extend(arr.iter().cloned());
        }

        let current_os = current_os_name();
        let current_arch = current_arch_name();
        let mut cp_entries: Vec<String> = Vec::new();
        let mut seen_cp: HashSet<String> = HashSet::new();
        let mut seen_coords: HashSet<String> = HashSet::new();
        let mut dl_tasks: Vec<(String, PathBuf, Option<String>)> = Vec::new();
        let mut native_jars: Vec<PathBuf> = Vec::new();

        if let Some(ref lf) = legacy_forge_jar {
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
                    let target = safe_sub_path(&libs_dir, rel)?;
                    let sha1 = art
                        .get("sha1")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let s = target.to_string_lossy().to_string();
                    if seen_cp.insert(s.clone()) {
                        cp_entries.push(s);
                    }
                    if !url.is_empty() && !is_file_valid_async(target.clone(), sha1.clone()).await {
                        dl_tasks.push((url.to_string(), target, sha1));
                    }
                }
            } else if let Some(name) = lib.get("name").and_then(|v| v.as_str())
                && let Some(rel) = maven_coord_to_path(name)
            {
                let target = safe_sub_path(&libs_dir, &rel)?;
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

            let parsed_ver_nat = parse_mc_version(ver_number);
            let is_modern_natives =
                parsed_ver_nat.0 >= 26 || (parsed_ver_nat.0 == 1 && parsed_ver_nat.1 >= 19);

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
                let target = safe_sub_path(&libs_dir, rel)?;
                let sha1 = nat
                    .get("sha1")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                native_jars.push(target.clone());
                if !url.is_empty() && !is_file_valid_async(target.clone(), sha1.clone()).await {
                    dl_tasks.push((url.to_string(), target, sha1));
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
                let target = safe_sub_path(&libs_dir, rel)?;
                let sha1 = art
                    .get("sha1")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                if !url.is_empty() && !is_file_valid_async(target.clone(), sha1.clone()).await {
                    dl_tasks.push((url.to_string(), target, sha1));
                }
            }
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
                        && let Err(e) =
                            download_verified_with_retry(&http_c, &url, &target, sha1.as_deref(), 3)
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
            let nat_dir_c = natives_dir.clone();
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

        // 5. Assets (vérification taille, erreur fatale si échec, copie legacy resources/)
        let asset_index_id = base_json
            .pointer("/assetIndex/id")
            .and_then(|v| v.as_str())
            .unwrap_or("legacy")
            .to_string();
        let mut use_legacy_resources = false;
        let legacy_resources_dir = root.join("resources");
        if let Some(ai_url) = base_json.pointer("/assetIndex/url").and_then(|v| v.as_str()) {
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
            let ai_sha1 = base_json.pointer("/assetIndex/sha1").and_then(|v| v.as_str());
            if !is_file_valid_async(idx_path.clone(), ai_sha1.map(|s| s.to_string())).await
                && !offline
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
                let mut missing: Vec<(String, PathBuf)> = Vec::new();
                for (_, obj) in objs {
                    if let Some(h) = obj.get("hash").and_then(|v| v.as_str())
                        && h.len() >= 2
                    {
                        let p = assets_dir.join("objects").join(&h[..2]).join(h);
                        let expected_size = obj.get("size").and_then(|v| v.as_u64());
                        let valid = match fs::metadata(&p) {
                            Ok(m) if m.is_file() => expected_size.is_none_or(|sz| m.len() == sz),
                            _ => false,
                        };
                        if !valid {
                            missing.push((h.to_string(), p));
                        }
                    }
                }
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
                            if let Err(e) =
                                download_verified_with_retry(&http_c, &url, &p, Some(&h), 3).await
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
                                .filter(|h| h.len() >= 2)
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

        // Ajouter overrides.classes et client JAR au classpath
        if let Some(extra_classes) = opts.pointer("/overrides/classes").and_then(|v| v.as_array()) {
            for c in extra_classes {
                if let Some(s) = c.as_str()
                    && !s.is_empty()
                    && seen_cp.insert(s.to_string())
                {
                    cp_entries.push(s.to_string());
                }
            }
        }
        cp_entries.push(client_jar.to_string_lossy().to_string());
        let cp_sep = if cfg!(target_os = "windows") { ";" } else { ":" };
        let classpath = cp_entries.join(cp_sep);

        // 6. Construire les arguments JVM + Jeu
        let main_class = custom_json
            .as_ref()
            .and_then(|c| c.get("mainClass").and_then(|v| v.as_str()))
            .or_else(|| base_json.get("mainClass").and_then(|v| v.as_str()))
            .unwrap_or("net.minecraft.client.main.Main");

        let auth_name = opts
            .pointer("/authorization/name")
            .and_then(|v| v.as_str())
            .unwrap_or("Player");
        let auth_uuid = opts
            .pointer("/authorization/uuid")
            .and_then(|v| v.as_str())
            .unwrap_or("00000000000000000000000000000000");
        let auth_token = opts
            .pointer("/authorization/access_token")
            .and_then(|v| v.as_str())
            .unwrap_or("0")
            .to_string();
        let user_type = opts
            .pointer("/authorization/meta/type")
            .and_then(|v| v.as_str())
            .unwrap_or("msa");
        let is_demo = opts
            .pointer("/authorization/meta/demo")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let client_id = opts
            .pointer("/authorization/meta/clientId")
            .or_else(|| opts.pointer("/authorization/client_token"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let xuid = opts
            .pointer("/authorization/meta/xuid")
            .and_then(|v| v.as_str())
            .unwrap_or("0");

        let effective_assets_root = if use_legacy_resources {
            legacy_resources_dir.to_string_lossy().to_string()
        } else {
            assets_dir.to_string_lossy().to_string()
        };
        let version_type = base_json
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("release");
        let res_w = opts
            .pointer("/window/width")
            .and_then(|v| v.as_u64())
            .unwrap_or(854);
        let res_h = opts
            .pointer("/window/height")
            .and_then(|v| v.as_u64())
            .unwrap_or(480);

        let effective_asset_index_name = opts
            .pointer("/overrides/assetIndex")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(&asset_index_id)
            .to_string();

        let mut vars: HashMap<&str, String> = HashMap::new();
        vars.insert("${auth_player_name}", auth_name.to_string());
        vars.insert("${version_name}", ver_custom.unwrap_or(ver_number).to_string());
        vars.insert("${game_directory}", game_dir.to_string_lossy().to_string());
        vars.insert("${assets_root}", effective_assets_root.clone());
        vars.insert("${game_assets}", effective_assets_root);
        vars.insert("${assets_index_name}", effective_asset_index_name);
        vars.insert("${auth_uuid}", auth_uuid.to_string());
        vars.insert("${auth_access_token}", auth_token.clone());
        vars.insert("${auth_session}", auth_token.clone());
        vars.insert("${auth_xuid}", xuid.to_string());
        vars.insert("${clientid}", client_id.to_string());
        vars.insert("${user_type}", user_type.to_string());
        vars.insert("${user_properties}", "{}".to_string());
        vars.insert("${version_type}", version_type.to_string());
        vars.insert("${resolution_width}", res_w.to_string());
        vars.insert("${resolution_height}", res_h.to_string());
        vars.insert("${natives_directory}", natives_dir.to_string_lossy().to_string());
        vars.insert("${launcher_name}", "Gens-Launcher".to_string());
        vars.insert("${launcher_version}", env!("CARGO_PKG_VERSION").to_string());
        vars.insert("${classpath}", classpath.clone());
        vars.insert("${library_directory}", libs_dir.to_string_lossy().to_string());
        vars.insert("${classpath_separator}", cp_sep.to_string());

        let features: HashSet<String> = opts
            .get("features")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let mut args: Vec<String> = Vec::new();
        let min_mem_num = opts.pointer("/memory/min").and_then(|v| v.as_u64());
        let max_mem_num = opts.pointer("/memory/max").and_then(|v| v.as_u64());
        if let (Some(min_n), Some(max_n)) = (min_mem_num, max_mem_num) {
            let safe_min = min_n.min(max_n);
            args.push(format!("-Xms{}M", safe_min));
            args.push(format!("-Xmx{}M", max_n));
        } else {
            if let Some(min_m) = opts.pointer("/memory/min").and_then(|v| v.as_str()) {
                args.push(format!("-Xms{}", min_m));
            } else if let Some(min_n) = min_mem_num {
                args.push(format!("-Xms{}M", min_n));
            }
            if let Some(max_m) = opts.pointer("/memory/max").and_then(|v| v.as_str()) {
                args.push(format!("-Xmx{}", max_m));
            } else if let Some(max_n) = max_mem_num {
                args.push(format!("-Xmx{}M", max_n));
            } else {
                args.push("-Xmx4G".into());
            }
        }
        for s in fw_extra_jvm {
            args.push(s);
        }

        // Log4Shell mitigation (CVE-2021-44228) — parité exacte avec Node launcher.js:107-140
        let parsed_ver = parse_mc_version(ver_number);
        let custom_log4j_cfg = opts
            .pointer("/overrides/log4jConfigurationFile")
            .or_else(|| opts.pointer("/overrides/logj4ConfigurationFile"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty());
        if let Some(log4j_cfg) = custom_log4j_cfg {
            args.push(format!("-Dlog4j.configurationFile={}", log4j_cfg));
        } else if let Some((xml_name, xml_url, xml_sha1)) =
            log4j_mitigation_spec(parsed_ver.0, parsed_ver.1, parsed_ver.2)
        {
            let full_xml_path = cwd_dir.join(xml_name);
            let mut has_valid_xml =
                is_file_valid_async(full_xml_path.clone(), Some(xml_sha1.to_string())).await;
            if !has_valid_xml && !offline {
                let _ = download_verified_with_retry(
                    http,
                    xml_url,
                    &full_xml_path,
                    Some(xml_sha1),
                    3,
                )
                .await;
                has_valid_xml =
                    is_file_valid_async(full_xml_path.clone(), Some(xml_sha1.to_string())).await;
            }
            if has_valid_xml {
                args.push(format!(
                    "-Dlog4j.configurationFile={}",
                    full_xml_path.display()
                ));
            } else {
                args.push("-Dlog4j2.formatMsgNoLookups=true".into());
            }
        } else if parsed_ver.0 == 1
            && (parsed_ver.1 == 17 || (parsed_ver.1 == 18 && parsed_ver.2 == 0))
        {
            args.push("-Dlog4j2.formatMsgNoLookups=true".into());
        }

        // JVM args du JSON (base + custom), sans doublons -D / -XX:
        let mut json_jvm_args: Vec<String> = Vec::new();
        for doc in [Some(&base_json), custom_json.as_ref()].into_iter().flatten() {
            if let Some(jvm_arr) = doc.pointer("/arguments/jvm").and_then(|v| v.as_array()) {
                for item in jvm_arr {
                    for s in extract_arg_strings(item, current_os, current_arch, &features) {
                        if s == "-cp" || s == "${classpath}" {
                            continue;
                        }
                        let replaced = substitute_vars(&s, &vars);
                        if (replaced.starts_with("-D") || replaced.starts_with("-XX:"))
                            && json_jvm_args.contains(&replaced)
                        {
                            continue;
                        }
                        json_jvm_args.push(replaced);
                    }
                }
            }
        }
        if json_jvm_args.is_empty() {
            json_jvm_args.extend([
                "-XX:-UseAdaptiveSizePolicy".to_string(),
                "-XX:-OmitStackTraceInFastThrow".to_string(),
                "-Dfml.ignorePatchDiscrepancies=true".to_string(),
                "-Dfml.ignoreInvalidMinecraftCertificates=true".to_string(),
                format!("-Djava.library.path={}", natives_dir.display()),
                default_os_jvm_arg(current_os).to_string(),
            ]);
        } else {
            if !json_jvm_args
                .iter()
                .any(|a| a.starts_with("-Djava.library.path="))
            {
                json_jvm_args.push(format!("-Djava.library.path={}", natives_dir.display()));
            }
            if parsed_ver.0 >= 26
                && !json_jvm_args.iter().any(|a| a.contains("StackShadowPages"))
            {
                json_jvm_args.push("-XX:StackShadowPages=32".to_string());
            }
        }
        args.extend(json_jvm_args);
        // customArgs APRÈS les args JVM du JSON (parité Node launcher.js:103-106)
        for s in validated_jvm_args {
            args.push(s);
        }
        args.push("-cp".into());
        args.push(classpath);
        args.push(main_class.to_string());

        // Game args (sans perdre les args de base quand custom_json en ajoute)
        if let Some(legacy) = custom_json
            .as_ref()
            .and_then(|c| c.get("minecraftArguments").and_then(|v| v.as_str()))
            .or_else(|| base_json.get("minecraftArguments").and_then(|v| v.as_str()))
        {
            for tok in legacy.split_whitespace() {
                args.push(substitute_vars(tok, &vars));
            }
        } else {
            for doc in [Some(&base_json), custom_json.as_ref()].into_iter().flatten() {
                if let Some(game_arr) = doc.pointer("/arguments/game").and_then(|v| v.as_array()) {
                    for item in game_arr {
                        for s in extract_arg_strings(item, current_os, current_arch, &features) {
                            args.push(substitute_vars(&s, &vars));
                        }
                    }
                }
            }
        }

        if is_demo && !features.contains("is_demo_user") {
            args.push("--demo".into());
        }

        if opts.pointer("/window/fullscreen").and_then(|v| v.as_bool()) == Some(true) {
            args.push("--fullscreen".into());
        } else if let (Some(w), Some(h)) = (
            opts.pointer("/window/width").and_then(|v| v.as_u64()),
            opts.pointer("/window/height").and_then(|v| v.as_u64()),
        ) && w > 0
            && h > 0
        {
            args.push("--width".into());
            args.push(w.to_string());
            args.push("--height".into());
            args.push(h.to_string());
        }

        // QuickPlay (singleplayer / multiplayer / realms / legacy) ou legacy opts.server
        if let Some(qp) = opts.get("quickPlay").filter(|v| v.is_object()) {
            let qp_type = qp.get("type").and_then(|v| v.as_str()).unwrap_or("multiplayer");
            if let Some(id) = qp
                .get("identifier")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                match qp_type {
                    "singleplayer" => {
                        args.push("--quickPlaySingleplayer".into());
                        args.push(id.to_string());
                    }
                    "multiplayer" => {
                        args.push("--quickPlayMultiplayer".into());
                        args.push(id.to_string());
                    }
                    "realms" => {
                        args.push("--quickPlayRealms".into());
                        args.push(id.to_string());
                    }
                    "legacy" => {
                        let mut parts = id.splitn(2, ':');
                        let host = parts.next().unwrap_or(id);
                        let port = parts.next().unwrap_or("25565");
                        args.push("--server".into());
                        args.push(host.to_string());
                        args.push("--port".into());
                        args.push(port.to_string());
                    }
                    _ => {}
                }
                if let Some(qpath) = qp
                    .get("path")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    args.push("--quickPlayPath".into());
                    args.push(qpath.to_string());
                }
            }
        } else if let Some(host) = opts
            .pointer("/server/host")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            args.push("--server".into());
            args.push(host.to_string());
            if let Some(port) = opts.pointer("/server/port") {
                let ps = port
                    .as_str()
                    .map(|s| s.to_string())
                    .or_else(|| port.as_u64().map(|n| n.to_string()));
                if let Some(p) = ps.filter(|s| !s.is_empty()) {
                    args.push("--port".into());
                    args.push(p);
                }
            }
        }

        // Proxy (parité jvm-utils.js:346-357)
        let mut proxy_pass_secret: Option<String> = None;
        if let Some(proxy) = opts.get("proxy").filter(|v| v.is_object())
            && let Some(host) = proxy.get("host").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
        {
            args.push("--proxyHost".into());
            args.push(host.to_string());
            if let Some(port) = proxy.get("port") {
                let ps = port
                    .as_str()
                    .map(|s| s.to_string())
                    .or_else(|| port.as_u64().map(|n| n.to_string()));
                if let Some(p) = ps.filter(|s| !s.is_empty()) {
                    args.push("--proxyPort".into());
                    args.push(p);
                }
            }
            if let Some(user) = proxy.get("username").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                args.push("--proxyUser".into());
                args.push(user.to_string());
            }
            if let Some(pass) = proxy.get("password").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                args.push("--proxyPass".into());
                args.push(pass.to_string());
                proxy_pass_secret = Some(pass.to_string());
            }
        }

        for s in validated_launch_args {
            args.push(s);
        }

        let log_file_path = if let Some(p) = opts
            .get("logFilePath")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            let validated = assert_renderer_write_sandbox(p, AccessMode::Write)?;
            let logs_root = std::fs::canonicalize(safe_data_dir().join("logs"))
                .unwrap_or_else(|_| safe_data_dir().join("logs"));
            if !validated.starts_with(&logs_root) {
                return Err("Chemin de log invalide : doit se trouver dans logs/.".into());
            }
            Some(validated)
        } else {
            None
        };

        let detached = opts
            .pointer("/overrides/detached")
            .and_then(|v| v.as_bool())
            .or_else(|| opts.pointer("/spawnOptions/detached").and_then(|v| v.as_bool()))
            .unwrap_or(true);

        let mut cmd = Command::new(java_exe);
        #[cfg(target_os = "windows")]
        if detached {
            // CREATE_NEW_PROCESS_GROUP so Minecraft survives launcher shutdown
            cmd.creation_flags(0x00000200);
        }
        #[cfg(not(target_os = "windows"))]
        let _ = detached;
        cmd.args(&args)
            .current_dir(&cwd_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Échec lancement Java ({}): {}", java_exe, e))?;
        let lock_file = root.join("instance.lock");
        if let Some(pid) = child.id() {
            let _ = tokio::fs::write(&lock_file, pid.to_string()).await;
            if let Ok(mut map) = self.running_pids.lock() {
                map.insert(inst_id.to_string(), pid);
            }
        }
        let _ = app.emit("mc-started", json!({ "instanceId": inst_id }));

        if std::env::args().any(|a| a.starts_with("--auto-launch=")) {
            let app_hide = app.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(500)).await;
                if let Some(win) = app_hide.get_webview_window("main") {
                    let _ = win.hide();
                }
            });
        }

        let secret_tok = if auth_token.len() > 8 {
            Some(auth_token)
        } else {
            None
        };

        // Batching mc-data (60ms / 200 lignes / 64 Ko) + écriture optionnelle logFilePath
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let app_log = app.clone();
        let id_log = inst_id.to_string();
        let log_task = tokio::spawn(async move {
            let mut log_file = if let Some(ref lp) = log_file_path {
                if let Some(parent) = lp.parent() {
                    let _ = tokio::fs::create_dir_all(parent).await;
                }
                tokio::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(lp)
                    .await
                    .ok()
            } else {
                None
            };
            let mut buf: Vec<String> = Vec::new();
            let mut buf_bytes: usize = 0;
            let mut ticker = tokio::time::interval(Duration::from_millis(60));
            loop {
                tokio::select! {
                    maybe_line = rx.recv() => {
                        match maybe_line {
                            Some(line) => {
                                if let Some(ref mut f) = log_file {
                                    let _ = f.write_all(line.as_bytes()).await;
                                    let _ = f.write_all(b"\n").await;
                                }
                                buf_bytes += line.len() + 1;
                                buf.push(line);
                                if buf.len() >= 200 || buf_bytes >= 64 * 1024 {
                                    let batch = buf.join("\n");
                                    buf.clear();
                                    buf_bytes = 0;
                                    let _ = app_log.emit("mc-data", json!({ "instanceId": id_log, "data": batch }));
                                }
                            }
                            None => {
                                if !buf.is_empty() {
                                    let batch = buf.join("\n");
                                    let _ = app_log.emit("mc-data", json!({ "instanceId": id_log, "data": batch }));
                                }
                                break;
                            }
                        }
                    }
                    _ = ticker.tick() => {
                        if !buf.is_empty() {
                            let batch = buf.join("\n");
                            buf.clear();
                            buf_bytes = 0;
                            let _ = app_log.emit("mc-data", json!({ "instanceId": id_log, "data": batch }));
                        }
                    }
                }
            }
        });

        if let Some(stdout) = child.stdout.take() {
            let tx_out = tx.clone();
            let tok_out = secret_tok.clone();
            let ppass_out = proxy_pass_secret.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let s1 = redact_secret(&line, tok_out.as_deref());
                    let safe_line = redact_secret(&s1, ppass_out.as_deref());
                    let _ = tx_out.send(safe_line);
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            let tx_err = tx.clone();
            let tok_err = secret_tok;
            let ppass_err = proxy_pass_secret;
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let s1 = redact_secret(&line, tok_err.as_deref());
                    let safe_line = redact_secret(&s1, ppass_err.as_deref());
                    let _ = tx_err.send(safe_line);
                }
            });
        }
        drop(tx);

        let code = child
            .wait()
            .await
            .ok()
            .and_then(|s| s.code())
            .unwrap_or(-1);
        let _ = tokio::time::timeout(Duration::from_secs(2), log_task).await;
        let _ = tokio::fs::remove_file(&lock_file).await;
        if let Ok(mut map) = self.running_pids.lock() {
            map.remove(inst_id);
        }
        let _ = app.emit("mc-close", json!({ "instanceId": inst_id, "code": code }));
        Ok(())
    }
}

fn is_running_java_pid(pid: u32) -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(out) = std::process::Command::new("tasklist")
            .creation_flags(0x08000000)
            .args(["/FI", &format!("PID eq {}", pid), "/FO", "CSV", "/NH"])
            .output()
        {
            let txt = String::from_utf8_lossy(&out.stdout).to_lowercase();
            return txt.contains("java.exe") || txt.contains("javaw.exe");
        }
        false
    }
    #[cfg(unix)]
    {
        if let Ok(out) = std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "comm="])
            .output()
        {
            let txt = String::from_utf8_lossy(&out.stdout).to_lowercase();
            return out.status.success() && txt.contains("java");
        }
        false
    }
}

fn kill_pid(pid: u32) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .creation_flags(0x08000000)
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output();
    }
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .output();
    }
}

/// Returns the official Mojang Log4Shell mitigation XML `(filename, url, sha1)` for MC 1.7–1.16.
pub fn log4j_mitigation_spec(
    major: u32,
    minor: u32,
    _patch: u32,
) -> Option<(&'static str, &'static str, &'static str)> {
    if major != 1 {
        return None;
    }
    if (12..=16).contains(&minor) {
        Some((
            "log4j2_112-116.xml",
            "https://launcher.mojang.com/v1/objects/02937d122c86ce73319ef9975b58896fc1b491d1/log4j2_112-116.xml",
            "02937d122c86ce73319ef9975b58896fc1b491d1",
        ))
    } else if (7..=11).contains(&minor) {
        Some((
            "log4j2_17-111.xml",
            "https://launcher.mojang.com/v1/objects/dd2b723346a8dcd48e7f4d245f6bf09e98db9696/log4j2_17-111.xml",
            "dd2b723346a8dcd48e7f4d245f6bf09e98db9696",
        ))
    } else {
        None
    }
}

pub fn redact_secret(line: &str, secret: Option<&str>) -> String {
    let mut out = if let Some(tok) = secret
        && !tok.is_empty()
        && line.contains(tok)
    {
        line.replace(tok, "[REDACTED]")
    } else {
        line.to_string()
    };
    for flag in ["--accessToken", "--session", "--proxyPass"] {
        let mut search_from = 0usize;
        while let Some(rel) = out[search_from..].find(flag) {
            let pos = search_from + rel;
            let after = &out[pos + flag.len()..];
            let sep_len = after
                .chars()
                .take_while(|c| *c == ' ' || *c == '=')
                .map(|c| c.len_utf8())
                .sum::<usize>();
            if sep_len > 0 {
                let val_start = pos + flag.len() + sep_len;
                let val_len = out[val_start..]
                    .chars()
                    .take_while(|c| !c.is_whitespace())
                    .map(|c| c.len_utf8())
                    .sum::<usize>();
                if val_len > 0 {
                    out.replace_range(val_start..val_start + val_len, "[REDACTED]");
                    search_from = val_start + "[REDACTED]".len();
                    continue;
                }
            }
            search_from = pos + flag.len();
        }
    }
    out
}
