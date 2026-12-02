//! ForgeWrapper resolution & legacy/modern Forge installer execution.

use super::rules::is_modern_forge;
use crate::game_validation::validate_java_executable;
use crate::sandbox::{
    assert_read_sandbox_opts, assert_renderer_write_sandbox, safe_data_dir, write_atomic,
    AccessMode,
};
use futures_util::future::join_all;
use reqwest::Client;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::Duration;
use tokio::process::Command;

const DEFAULT_FW_VERSION: &str = "1.6.0";
const DEFAULT_FW_BASE_URL: &str =
    "https://github.com/ZekerZhayard/ForgeWrapper/releases/download/";
const DEFAULT_FW_SHA1: &str = "035a51fe6439792a61507630d89382f621da0f1f";
const DEFAULT_FW_SIZE: u64 = 28679;

pub(super) async fn resolve_forged_wrapped(
    http: &Client,
    root: &Path,
    ver_number: &str,
    forge_jar: &Path,
    libs_dir: &Path,
    client_jar: &Path,
    opts: &Value,
) -> Result<(Value, Vec<String>, bool), String> {
    let fw_version = opts
        .pointer("/overrides/fw/version")
        .and_then(|v| v.as_str())
        .unwrap_or(DEFAULT_FW_VERSION);
    let fw_base_url = opts
        .pointer("/overrides/fw/baseUrl")
        .and_then(|v| v.as_str())
        .unwrap_or(DEFAULT_FW_BASE_URL);
    let fw_sha1 = opts
        .pointer("/overrides/fw/sh1")
        .and_then(|v| v.as_str())
        .unwrap_or(DEFAULT_FW_SHA1);
    let fw_size = opts
        .pointer("/overrides/fw/size")
        .and_then(|v| v.as_u64())
        .unwrap_or(DEFAULT_FW_SIZE);

    let make_fw_jvm = || -> Vec<String> {
        vec![
            format!("-Dforgewrapper.librariesDir={}", libs_dir.display()),
            format!("-Dforgewrapper.installer={}", forge_jar.display()),
            format!("-Dforgewrapper.minecraft={}", client_jar.display()),
        ]
    };

    let cached_path = root.join("forge").join(ver_number).join("version.json");
    if cached_path.is_file()
        && let Ok(txt) = fs::read_to_string(&cached_path)
        && let Ok(parsed) = serde_json::from_str::<Value>(&txt)
        && parsed.get("forgeWrapperVersion").and_then(|v| v.as_str()) == Some(fw_version)
    {
        let modern = is_modern_forge(&parsed);
        let inherits_1122 = parsed.get("inheritsFrom").and_then(|v| v.as_str()) == Some("1.12.2");
        let extra = if modern && !inherits_1122 {
            make_fw_jvm()
        } else {
            Vec::new()
        };
        return Ok((parsed, extra, !modern));
    }

    let file = fs::File::open(forge_jar)
        .map_err(|e| format!("Archive Forge illisible ({}): {}", forge_jar.display(), e))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Archive Forge corrompue: {}", e))?;

    let mut version_txt = String::new();
    if let Ok(mut entry) = archive.by_name("version.json") {
        let _ = entry.read_to_string(&mut version_txt);
    }
    let mut install_txt = String::new();
    if let Ok(mut entry) = archive.by_name("install_profile.json") {
        let _ = entry.read_to_string(&mut install_txt);
    }

    let mut doc: Value =
        serde_json::from_str(if version_txt.is_empty() { "{}" } else { &version_txt })
            .map_err(|e| format!("version.json Forge invalide: {}", e))?;
    let inherits_1122 = doc.get("inheritsFrom").and_then(|v| v.as_str()) == Some("1.12.2");
    if !install_txt.is_empty()
        && let Ok(inst_doc) = serde_json::from_str::<Value>(&install_txt)
        && let Some(inst_libs) = inst_doc.get("libraries").and_then(|v| v.as_array())
    {
        let entry = doc
            .as_object_mut()
            .unwrap()
            .entry("mavenFiles")
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Some(arr) = entry.as_array_mut() {
            for lib in inst_libs {
                let mut cloned = lib.clone();
                // Patch missing artifact URL for Forge / NeoForge mavenFiles
                let lib_name = cloned.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                if inherits_1122
                    && ((lib_name.starts_with("net.minecraftforge:") && lib_name.contains("forge"))
                        || (lib_name.starts_with("net.neoforged:") && lib_name.contains("neoforge")))
                {
                    continue;
                }
                if let Some(art) = cloned.pointer_mut("/downloads/artifact").and_then(|v| v.as_object_mut()) {
                    let empty_url = art.get("url").and_then(|v| v.as_str()).unwrap_or("").is_empty();
                    if empty_url && let Some(p) = art.get("path").and_then(|v| v.as_str()).map(|s| s.to_string()) {
                        let repo = if lib_name.starts_with("net.neoforged:") {
                            "https://maven.neoforged.net/releases/"
                        } else {
                            "https://maven.minecraftforge.net/"
                        };
                        art.insert("url".into(), Value::String(format!("{}{}", repo, p)));
                    }
                }
                arr.push(cloned);
            }
        }
    }

    let modern = is_modern_forge(&doc);

    // Patch libraries[0] :launcher / :universal if Forge or NeoForge artifact has empty URL
    if let Some(libs_arr) = doc.get_mut("libraries").and_then(|v| v.as_array_mut())
        && let Some(first) = libs_arr.first_mut()
    {
        let fname = first.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let is_forge = fname.starts_with("net.minecraftforge:forge:");
        let is_neoforge = fname.starts_with("net.neoforged:neoforge:");
        if is_forge || is_neoforge {
            let suffix = if modern && !inherits_1122 { "launcher" } else { "universal" };
            let empty_url = first
                .pointer("/downloads/artifact/url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .is_empty();
            if empty_url && !fname.ends_with(&format!(":{}", suffix)) {
                let new_name = format!("{}:{}", fname, suffix);
                if let Some(obj) = first.as_object_mut() {
                    obj.insert("name".into(), Value::String(new_name));
                }
                if let Some(art) = first.pointer_mut("/downloads/artifact").and_then(|v| v.as_object_mut())
                    && let Some(p) = art.get("path").and_then(|v| v.as_str()).map(|s| s.to_string())
                {
                    let patched_p = if p.ends_with(".jar") && !p.ends_with(&format!("-{}.jar", suffix)) {
                        format!("{}-{}.jar", &p[..p.len() - 4], suffix)
                    } else {
                        p
                    };
                    let repo = if is_neoforge {
                        "https://maven.neoforged.net/releases/"
                    } else {
                        "https://maven.minecraftforge.net/"
                    };
                    art.insert(
                        "url".into(),
                        Value::String(format!("{}{}", repo, patched_p)),
                    );
                    art.insert("path".into(), Value::String(patched_p));
                }
            }
        }
    }

    // Legacy Forge libraries without URL -> default to overrides.url.mavenForge / defaultRepoForge
    // and probe HTTP 404 -> fallbackMaven (Node forge-wrapper.js parity)
    let maven_forge_base = opts
        .pointer("/overrides/url/mavenForge")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| s.starts_with("https://"))
        .unwrap_or("https://maven.minecraftforge.net/");
    let default_repo_forge = opts
        .pointer("/overrides/url/defaultRepoForge")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| s.starts_with("https://"))
        .unwrap_or(maven_forge_base);
    let fallback_maven = opts
        .pointer("/overrides/url/fallbackMaven")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| s.starts_with("https://"))
        .unwrap_or("https://search.maven.org/remotecontent?filepath=");
    let is_offline = opts
        .get("offline")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if !modern && let Some(libs_arr) = doc.get_mut("libraries").and_then(|v| v.as_array_mut()) {
        let mut probe_targets: Vec<(usize, String)> = Vec::new();
        for (idx, lib) in libs_arr.iter_mut().enumerate() {
            let has_art = lib
                .pointer("/downloads/artifact/url")
                .and_then(|v| v.as_str())
                .is_some_and(|u| !u.is_empty());
            if has_art {
                continue;
            }
            let Some(obj) = lib.as_object_mut() else {
                continue;
            };
            let name = obj.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let parts: Vec<&str> = name.split(':').collect();
            if parts.len() >= 3
                && ((parts[0] == "net.minecraftforge" && parts[1].contains("forge"))
                    || (parts[0] == "net.neoforged" && parts[1].contains("neoforge")))
            {
                continue;
            }

            let existing_url = obj
                .get("url")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let has_req = obj.get("serverreq").and_then(|v| v.as_bool()).unwrap_or(false)
                || obj.get("clientreq").and_then(|v| v.as_bool()).unwrap_or(false);
            let is_legacy_prefix = name.starts_with("net.minecraftforge:")
                || name.starts_with("de.oceanlabs.")
                || name.starts_with("com.typesafe")
                || name.starts_with("org.scala-lang")
                || name.starts_with("lzma:")
                || name.starts_with("java3d:");

            let chosen_url = if let Some(u) = existing_url {
                u
            } else if has_req {
                default_repo_forge.to_string()
            } else if is_legacy_prefix {
                maven_forge_base.to_string()
            } else {
                continue;
            };

            obj.insert("url".into(), Value::String(chosen_url.clone()));
            if !is_offline && parts.len() >= 3 && chosen_url.starts_with("https://") {
                let base = if chosen_url.ends_with('/') {
                    chosen_url
                } else {
                    format!("{}/", chosen_url)
                };
                let probe_url = format!(
                    "{}{}/{}/{}/{}-{}.jar",
                    base,
                    parts[0].replace('.', "/"),
                    parts[1],
                    parts[2],
                    parts[1],
                    parts[2]
                );
                probe_targets.push((idx, probe_url));
            }
        }

        if !probe_targets.is_empty() {
            let checks = join_all(probe_targets.into_iter().map(|(idx, probe_url)| async move {
                let is_404 = matches!(
                    http.head(&probe_url).timeout(Duration::from_secs(8)).send().await,
                    Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND
                );
                (idx, is_404)
            }))
            .await;
            for (idx, is_404) in checks {
                if is_404 && let Some(obj) = libs_arr.get_mut(idx).and_then(|v| v.as_object_mut()) {
                    obj.insert("url".into(), Value::String(fallback_maven.to_string()));
                }
            }
        }
    }

    let mut extra_jvm = Vec::new();
    if modern && !inherits_1122 {
        extra_jvm = make_fw_jvm();
        let fw_name = format!("ForgeWrapper-{}.jar", fw_version);
        let fw_rel = format!(
            "io/github/zekerzhayard/ForgeWrapper/{}/{}",
            fw_version, fw_name
        );
        let fw_lib = json!({
            "name": format!("io.github.zekerzhayard:ForgeWrapper:{}", fw_version),
            "downloads": {
                "artifact": {
                    "path": fw_rel,
                    "url": format!("{}{}/{}", fw_base_url, fw_version, fw_name),
                    "sha1": fw_sha1,
                    "size": fw_size
                }
            }
        });
        if let Some(obj) = doc.as_object_mut() {
            let libs = obj
                .entry("libraries")
                .or_insert_with(|| Value::Array(Vec::new()));
            if let Some(arr) = libs.as_array_mut() {
                arr.push(fw_lib);
            }
            obj.insert(
                "mainClass".into(),
                Value::String("io.github.zekerzhayard.forgewrapper.installer.Main".into()),
            );
            obj.insert(
                "forgeWrapperVersion".into(),
                Value::String(fw_version.to_string()),
            );
        }
    } else if let Some(obj) = doc.as_object_mut() {
        obj.insert(
            "forgeWrapperVersion".into(),
            Value::String(fw_version.to_string()),
        );
    }

    if let Ok(pretty) = serde_json::to_string_pretty(&doc) {
        let _ = write_atomic(&cached_path, pretty.as_bytes());
    }
    Ok((doc, extra_jvm, !modern))
}

pub async fn run_forge_installer(
    java_path: &str,
    installer_path: &str,
    root_path: &str,
) -> Result<Value, String> {
    validate_java_executable(java_path)?;
    let safe_root = assert_renderer_write_sandbox(root_path, AccessMode::Write)?;
    let safe_installer = assert_read_sandbox_opts(installer_path, true, false)?;
    let data_dir = safe_data_dir();
    let installers_root = std::fs::canonicalize(data_dir.join("installers"))
        .unwrap_or_else(|_| data_dir.join("installers"));
    let instances_root = std::fs::canonicalize(data_dir.join("instances"))
        .unwrap_or_else(|_| data_dir.join("instances"));
    if !safe_installer.starts_with(&installers_root)
        || safe_installer
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .as_deref()
            != Some("jar")
    {
        return Err("Installeur Forge invalide : doit être un fichier .jar dans installers/.".into());
    }
    if !safe_root.starts_with(&instances_root) {
        return Err("Dossier cible Forge invalide : doit se trouver dans instances/.".into());
    }
    let profiles = safe_root.join("launcher_profiles.json");
    if !profiles.exists() {
        let _ = tokio::fs::write(&profiles, "{\"profiles\":{}}").await;
    }
    let mut cmd = Command::new(java_path);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(0x08000000);
    }
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(300),
        cmd.args([
            "-jar",
            &safe_installer.to_string_lossy(),
            "--installClient",
            &safe_root.to_string_lossy(),
        ])
        .output(),
    )
    .await
    .map_err(|_| "Timeout (300s) lors de l'exécution de l'installeur Forge.".to_string())?
    .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if out.status.success() {
        Ok(json!({ "success": true, "stdout": stdout }))
    } else {
        Ok(json!({
            "err": format!("Forge installer exit {:?}", out.status.code()),
            "stdout": stdout,
            "stderr": stderr
        }))
    }
}
