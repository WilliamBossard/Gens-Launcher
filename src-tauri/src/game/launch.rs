//! GameManager: Minecraft launch orchestration, parallel library/asset downloads,
//! process tracking, instance lock files, and log secret redaction.

use super::download::{download_verified_with_retry, ensure_version_json, is_file_valid_async};
use super::forge::resolve_forged_wrapped;
use super::launch_utils::{is_running_java_pid, kill_pid, log4j_mitigation_spec, redact_secret};
use super::rules::{
    current_arch_name, current_os_name, default_os_jvm_arg, extract_arg_strings, parse_mc_version,
    substitute_vars,
};
use crate::game_validation::{
    validate_custom_jvm_args, validate_custom_launch_args, validate_java_executable,
    validate_launch_overrides, validate_safe_segment,
};
use crate::sandbox::{
    AccessMode, assert_read_sandbox_opts, assert_renderer_write_sandbox, is_under,
    resolve_nearest_real_path, safe_data_dir,
};
use reqwest::Client;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

pub struct GameManager {
    running_pids: Mutex<HashMap<String, u32>>,
    pending_launches: Mutex<HashSet<String>>,
    abort_flags: Mutex<HashMap<String, Arc<AtomicBool>>>,
    stopped_by_user: Mutex<HashSet<String>>,
}

impl GameManager {
    pub fn new() -> Self {
        Self {
            running_pids: Mutex::new(HashMap::new()),
            pending_launches: Mutex::new(HashSet::new()),
            abort_flags: Mutex::new(HashMap::new()),
            stopped_by_user: Mutex::new(HashSet::new()),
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
        if let Ok(mut stopped_set) = self.stopped_by_user.lock() {
            stopped_set.insert(instance_id.to_string());
        }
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
            let _ = app;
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
                            let _ =
                                a.emit("mc-close", json!({ "instanceId": instance_id, "code": 0 }));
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
        if res.is_err()
            && let Ok(mut stopped) = self.stopped_by_user.lock()
        {
            stopped.remove(&inst_id);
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

        if let Some(pre_cmd) = opts
            .get("preLaunchCmd")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            run_prelaunch_command(
                app,
                inst_id,
                pre_cmd,
                java_exe,
                &game_dir,
                &root,
                abort_flag,
            )
            .await?;
        }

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
            if abort_flag.load(Ordering::SeqCst) {
                return Err("Lancement annulé.".into());
            }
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

        let (mut cp_entries, mut seen_cp) = super::launch_prepare::prepare_libraries_and_natives(
            app,
            http,
            &libs_dir,
            &natives_dir,
            &base_json,
            custom_json.as_ref(),
            legacy_forge_jar.as_ref(),
            ver_number,
            offline,
            default_lib_repo,
            inst_id,
            abort_flag,
        )
        .await?;

        let (asset_index_id, use_legacy_resources, legacy_resources_dir) =
            super::launch_prepare::prepare_assets(
                app,
                http,
                opts,
                &root,
                &assets_dir,
                &base_json,
                offline,
                &resource_base_url,
                inst_id,
                abort_flag,
            )
            .await?;

        // Ajouter overrides.classes et client JAR au classpath
        if let Some(extra_classes) = opts
            .pointer("/overrides/classes")
            .and_then(|v| v.as_array())
        {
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
        let cp_sep = if cfg!(target_os = "windows") {
            ";"
        } else {
            ":"
        };
        let classpath = cp_entries.join(cp_sep);

        // 6. Construire les arguments JVM + Jeu
        let current_os = current_os_name();
        let current_arch = current_arch_name();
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
        vars.insert(
            "${version_name}",
            ver_custom.unwrap_or(ver_number).to_string(),
        );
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
        vars.insert(
            "${natives_directory}",
            natives_dir.to_string_lossy().to_string(),
        );
        vars.insert("${launcher_name}", "Gens-Launcher".to_string());
        vars.insert("${launcher_version}", env!("CARGO_PKG_VERSION").to_string());
        vars.insert("${classpath}", classpath.clone());
        vars.insert(
            "${library_directory}",
            libs_dir.to_string_lossy().to_string(),
        );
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
            let is_valid_mem = |s: &str| -> bool {
                let s = s.trim();
                s.len() >= 2
                    && matches!(s.as_bytes().last(), Some(b'm' | b'M' | b'g' | b'G'))
                    && s[..s.len() - 1].bytes().all(|b| b.is_ascii_digit())
            };
            if let Some(min_m) = opts.pointer("/memory/min").and_then(|v| v.as_str()) {
                if is_valid_mem(min_m) {
                    args.push(format!("-Xms{}", min_m.trim()));
                }
            } else if let Some(min_n) = min_mem_num {
                args.push(format!("-Xms{}M", min_n));
            }
            if let Some(max_m) = opts.pointer("/memory/max").and_then(|v| v.as_str()) {
                if is_valid_mem(max_m) {
                    args.push(format!("-Xmx{}", max_m.trim()));
                } else {
                    args.push("-Xmx4G".into());
                }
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
                let _ =
                    download_verified_with_retry(http, xml_url, &full_xml_path, Some(xml_sha1), 3)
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
        for doc in [Some(&base_json), custom_json.as_ref()]
            .into_iter()
            .flatten()
        {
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
            if parsed_ver.0 >= 26 && !json_jvm_args.iter().any(|a| a.contains("StackShadowPages")) {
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
            for doc in [Some(&base_json), custom_json.as_ref()]
                .into_iter()
                .flatten()
            {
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
            let qp_type = qp
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("multiplayer");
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
                        if id.trim_start().starts_with('-') {
                            return Err(
                                "Identifiant QuickPlay invalide (préfixe '-' interdit).".into()
                            );
                        }
                        if id.trim_start().starts_with('-') {
                            return Err(
                                "Identifiant QuickPlay invalide (préfixe '-' interdit).".into()
                            );
                        }
                        args.push("--quickPlayMultiplayer".into());
                        args.push(id.to_string());
                    }
                    "realms" => {
                        if id.trim_start().starts_with('-') {
                            return Err(
                                "Identifiant QuickPlay Realms invalide (préfixe '-' interdit)."
                                    .into(),
                            );
                        }
                        if id.trim_start().starts_with('-') {
                            return Err(
                                "Identifiant QuickPlay Realms invalide (préfixe '-' interdit)."
                                    .into(),
                            );
                        }
                        args.push("--quickPlayRealms".into());
                        args.push(id.to_string());
                    }
                    "legacy" => {
                        let mut parts = id.splitn(2, ':');
                        let host = parts.next().unwrap_or(id).trim();
                        let port = parts.next().unwrap_or("25565").trim();
                        if !host.is_empty()
                            && !host.starts_with('-')
                            && !port.is_empty()
                            && !port.starts_with('-')
                        {
                            args.push("--server".into());
                            args.push(host.to_string());
                            args.push("--port".into());
                            args.push(port.to_string());
                        }
                    }
                    _ => {}
                }
                if let Some(qpath) = qp
                    .get("path")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    if qpath.trim_start().starts_with('-') {
                        return Err("Chemin QuickPlay invalide (préfixe '-' interdit).".into());
                    }
                    args.push("--quickPlayPath".into());
                    args.push(qpath.to_string());
                }
            }
        } else if let Some(host) = opts
            .pointer("/server/host")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            if host.starts_with('-') {
                return Err("Nom d'hôte serveur invalide (préfixe '-' interdit).".into());
            }
            args.push("--server".into());
            args.push(host.to_string());
            if let Some(port) = opts.pointer("/server/port") {
                let ps = port
                    .as_str()
                    .map(|s| s.to_string())
                    .or_else(|| port.as_u64().map(|n| n.to_string()));
                if let Some(p) = ps.filter(|s| !s.is_empty()) {
                    if p.trim_start().starts_with('-') {
                        return Err("Port serveur invalide (préfixe '-' interdit).".into());
                    }
                    args.push("--port".into());
                    args.push(p);
                }
            }
        }

        // Proxy (parité jvm-utils.js:346-357)
        let mut proxy_pass_secret: Option<String> = None;
        if let Some(proxy) = opts.get("proxy").filter(|v| v.is_object())
            && let Some(host) = proxy
                .get("host")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
        {
            if host.starts_with('-') {
                return Err("Nom d'hôte proxy invalide (préfixe '-' interdit).".into());
            }
            args.push("--proxyHost".into());
            args.push(host.to_string());
            if let Some(port) = proxy.get("port") {
                let ps = port
                    .as_str()
                    .map(|s| s.to_string())
                    .or_else(|| port.as_u64().map(|n| n.to_string()));
                if let Some(p) = ps.filter(|s| !s.is_empty()) {
                    if p.trim_start().starts_with('-') {
                        return Err("Port proxy invalide (préfixe '-' interdit).".into());
                    }
                    args.push("--proxyPort".into());
                    args.push(p);
                }
            }
            if let Some(user) = proxy
                .get("username")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                if user.trim_start().starts_with('-') {
                    return Err("Nom d'utilisateur proxy invalide (préfixe '-' interdit).".into());
                }
                args.push("--proxyUser".into());
                args.push(user.to_string());
            }
            if let Some(pass) = proxy
                .get("password")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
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
            let logs_root = resolve_nearest_real_path(&safe_data_dir().join("logs"));
            if !is_under(&validated, &logs_root) {
                return Err("Chemin de log invalide : doit se trouver dans logs/.".into());
            }
            Some(validated)
        } else {
            None
        };

        let detached = opts
            .pointer("/overrides/detached")
            .and_then(|v| v.as_bool())
            .or_else(|| {
                opts.pointer("/spawnOptions/detached")
                    .and_then(|v| v.as_bool())
            })
            .unwrap_or(true);

        let mut cmd = Command::new(java_exe);
        #[cfg(target_os = "windows")]
        if detached {
            // CREATE_NEW_PROCESS_GROUP so Minecraft survives launcher shutdown
            cmd.creation_flags(0x00000200);
        }
        cmd.args(&args).current_dir(&cwd_dir);
        #[cfg(not(target_os = "windows"))]
        if detached {
            // Avoid SIGPIPE killing Minecraft if the launcher exits while running
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        } else {
            cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        }
        #[cfg(target_os = "windows")]
        if detached {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        } else {
            cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        }

        if abort_flag.load(Ordering::SeqCst) {
            return Err("Lancement annulé.".into());
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Échec lancement Java ({}): {}", java_exe, e))?;
        let lock_file = root.join("instance.lock");
        if let Some(pid) = child.id() {
            let lock_clone = lock_file.clone();
            let pid_bytes = pid.to_string().into_bytes();
            let _ = tokio::task::spawn_blocking(move || {
                let _ = crate::sandbox::write_atomic(&lock_clone, &pid_bytes);
            })
            .await;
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
        let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(2048);
        let app_log = app.clone();
        let id_log = inst_id.to_string();
        let log_task = tokio::spawn(async move {
            let mut log_writer = if let Some(ref lp) = log_file_path {
                if let Some(parent) = lp.parent() {
                    let _ = tokio::fs::create_dir_all(parent).await;
                }
                tokio::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(lp)
                    .await
                    .ok()
                    .map(tokio::io::BufWriter::new)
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
                                if let Some(ref mut w) = log_writer {
                                    let _ = w.write_all(line.as_bytes()).await;
                                    let _ = w.write_all(b"\n").await;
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
                                if let Some(ref mut w) = log_writer {
                                    let _ = w.flush().await;
                                }
                                break;
                            }
                        }
                    }
                    _ = ticker.tick() => {
                        if let Some(ref mut w) = log_writer {
                            let _ = w.flush().await;
                        }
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
                    let _ = tx_out.try_send(safe_line);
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
                    let _ = tx_err.try_send(safe_line);
                }
            });
        }
        drop(tx);

        let raw_code = child.wait().await.ok().and_then(|s| s.code()).unwrap_or(-1);
        let _ = tokio::time::timeout(Duration::from_secs(2), log_task).await;
        let _ = tokio::fs::remove_file(&lock_file).await;
        if let Ok(mut map) = self.running_pids.lock() {
            map.remove(inst_id);
        }
        let was_stopped = self
            .stopped_by_user
            .lock()
            .map(|mut s| s.remove(inst_id))
            .unwrap_or(false)
            || abort_flag.load(Ordering::SeqCst);
        let code = if was_stopped { 0 } else { raw_code };
        let _ = app.emit("mc-close", json!({ "instanceId": inst_id, "code": code }));
        Ok(())
    }
}

fn parse_prelaunch_tokens(raw: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\0' || ch == '\r' || ch == '\n' {
            return Err("La commande de pré-lancement contient un caractère invalide.".into());
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else if q == '"' && ch == '\\' && chars.peek() == Some(&'"') {
                cur.push('"');
                chars.next();
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            in_token = true;
        } else if ch.is_whitespace() {
            if in_token {
                tokens.push(std::mem::take(&mut cur));
                in_token = false;
            }
        } else {
            cur.push(ch);
            in_token = true;
        }
    }
    if quote.is_some() {
        return Err("Guillemet non fermé dans la commande de pré-lancement.".into());
    }
    if in_token {
        tokens.push(cur);
    }
    Ok(tokens)
}

fn substitute_prelaunch_vars(
    token: &str,
    java_exe: &str,
    mc_dir: &str,
    inst_dir: &str,
    inst_id: &str,
) -> String {
    token
        .replace("${INST_JAVA}", java_exe)
        .replace("$INST_JAVA", java_exe)
        .replace("${INST_MC_DIR}", mc_dir)
        .replace("$INST_MC_DIR", mc_dir)
        .replace("${INST_DIR}", inst_dir)
        .replace("$INST_DIR", inst_dir)
        .replace("${INST_NAME}", inst_id)
        .replace("$INST_NAME", inst_id)
        .replace("${INST_ID}", inst_id)
        .replace("$INST_ID", inst_id)
}

async fn run_prelaunch_command(
    app: &AppHandle,
    inst_id: &str,
    raw_cmd: &str,
    java_exe: &str,
    game_dir: &std::path::Path,
    root_dir: &std::path::Path,
    abort_flag: &Arc<AtomicBool>,
) -> Result<(), String> {
    let raw_tokens = parse_prelaunch_tokens(raw_cmd)?;
    if raw_tokens.is_empty() {
        return Ok(());
    }
    let mc_dir_str = game_dir.to_string_lossy();
    let inst_dir_str = root_dir.to_string_lossy();
    let mut tokens: Vec<String> = raw_tokens
        .into_iter()
        .map(|t| substitute_prelaunch_vars(&t, java_exe, &mc_dir_str, &inst_dir_str, inst_id))
        .collect();

    let program = tokens.remove(0);
    if program.is_empty() || program.starts_with('-') {
        return Err("Exécutable de pré-lancement invalide.".into());
    }
    if cfg!(target_os = "windows") && (program.starts_with("\\\\") || program.starts_with("//")) {
        return Err("Chemin réseau UNC interdit dans la commande de pré-lancement.".into());
    }

    let _ = app.emit(
        "mc-data",
        json!({ "instanceId": inst_id, "data": format!("[Pre-launch] Exécution : {}", program) }),
    );

    let mut cmd = Command::new(&program);
    cmd.args(&tokens)
        .current_dir(game_dir)
        .env("INST_JAVA", java_exe)
        .env("INST_MC_DIR", mc_dir_str.as_ref())
        .env("INST_DIR", inst_dir_str.as_ref())
        .env("INST_NAME", inst_id)
        .env("INST_ID", inst_id)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Échec commande de pré-lancement ({}): {}", program, e))?;

    if let Some(stdout) = child.stdout.take() {
        let app_out = app.clone();
        let id_out = inst_id.to_string();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let _ = app_out.emit(
                    "mc-data",
                    json!({ "instanceId": id_out, "data": format!("[Pre-launch] {}", line) }),
                );
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        let app_err = app.clone();
        let id_err = inst_id.to_string();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let _ = app_err.emit(
                    "mc-data",
                    json!({ "instanceId": id_err, "data": format!("[Pre-launch] {}", line) }),
                );
            }
        });
    }

    let status = loop {
        if abort_flag.load(Ordering::SeqCst) {
            let _ = child.kill().await;
            return Err("Lancement annulé pendant la commande de pré-lancement.".into());
        }
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            break st;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };

    if !status.success() {
        return Err(format!(
            "La commande de pré-lancement a échoué (code {}).",
            status.code().unwrap_or(-1)
        ));
    }
    Ok(())
}
