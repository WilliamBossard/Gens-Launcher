//! ForgeWrapper resolution & legacy/modern Forge installer execution.

use super::rules::is_modern_forge;
use crate::game_validation::validate_java_executable;
use crate::sandbox::{
    AccessMode, assert_read_sandbox_opts, assert_renderer_write_sandbox, is_under,
    resolve_nearest_real_path, safe_data_dir, write_atomic,
};
use futures_util::future::join_all;
use reqwest::Client;
use serde_json::{Value, json};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::Duration;
use tokio::process::Command;

const DEFAULT_FW_VERSION: &str = "1.6.0";
const DEFAULT_FW_BASE_URL: &str = "https://github.com/ZekerZhayard/ForgeWrapper/releases/download/";
const DEFAULT_FW_SHA1: &str = "035a51fe6439792a61507630d89382f621da0f1f";
const DEFAULT_FW_SIZE: u64 = 28679;

pub(super) async fn resolve_forged_wrapped(
    _http: &Client,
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
        .pointer("/overrides/fw/sha1")
        .or_else(|| opts.pointer("/overrides/fw/sh1"))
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
    let cached_path_clone = cached_path.clone();
    let forge_jar_owned = forge_jar.to_path_buf();
    let fw_version_owned = fw_version.to_string();

    enum ForgeZipPhase {
        Cached(Value, bool, bool),
        Parsed {
            doc: Value,
            modern: bool,
            inherits_1122: bool,
        },
    }

    let phase = tokio::task::spawn_blocking(move || -> Result<ForgeZipPhase, String> {
        let forge_jar_sha1 = crate::crypto::hash_file(&forge_jar_owned, "sha1").ok();
        if cached_path_clone.is_file()
            && let Ok(txt) = fs::read_to_string(&cached_path_clone)
            && let Ok(parsed) = serde_json::from_str::<Value>(&txt)
            && parsed.get("forgeWrapperVersion").and_then(|v| v.as_str()) == Some(&fw_version_owned)
            && (forge_jar_sha1.is_none()
                || parsed.get("forgeJarSha1").and_then(|v| v.as_str()) == forge_jar_sha1.as_deref())
        {
            let modern = is_modern_forge(&parsed);
            let inherits_1122 =
                parsed.get("inheritsFrom").and_then(|v| v.as_str()) == Some("1.12.2");
            return Ok(ForgeZipPhase::Cached(parsed, modern, inherits_1122));
        }

        let file = fs::File::open(&forge_jar_owned).map_err(|e| {
            format!(
                "Archive Forge illisible ({}): {}",
                forge_jar_owned.display(),
                e
            )
        })?;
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

        let mut doc: Value = serde_json::from_str(if version_txt.is_empty() {
            "{}"
        } else {
            &version_txt
        })
        .map_err(|e| format!("version.json Forge invalide: {}", e))?;
        let inherits_1122 = doc.get("inheritsFrom").and_then(|v| v.as_str()) == Some("1.12.2");
        if !install_txt.is_empty()
            && let Ok(inst_doc) = serde_json::from_str::<Value>(&install_txt)
            && let Some(inst_libs) = inst_doc.get("libraries").and_then(|v| v.as_array())
        {
            let doc_obj = doc
                .as_object_mut()
                .ok_or_else(|| "version.json Forge invalide: objet JSON attendu".to_string())?;
            let entry = doc_obj
                .entry("mavenFiles")
                .or_insert_with(|| Value::Array(Vec::new()));
            if let Some(arr) = entry.as_array_mut() {
                for lib in inst_libs {
                    let mut cloned = lib.clone();
                    // Patch missing artifact URL for Forge / NeoForge mavenFiles
                    let lib_name = cloned
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if inherits_1122
                        && ((lib_name.starts_with("net.minecraftforge:")
                            && lib_name.contains("forge"))
                            || (lib_name.starts_with("net.neoforged:")
                                && lib_name.contains("neoforge")))
                    {
                        continue;
                    }
                    if let Some(art) = cloned
                        .pointer_mut("/downloads/artifact")
                        .and_then(|v| v.as_object_mut())
                    {
                        let empty_url = art
                            .get("url")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .is_empty();
                        if empty_url
                            && let Some(p) = art
                                .get("path")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string())
                        {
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
            let fname = first
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let is_forge = fname.starts_with("net.minecraftforge:forge:");
            let is_neoforge = fname.starts_with("net.neoforged:neoforge:");
            if is_forge || is_neoforge {
                let suffix = if modern && !inherits_1122 {
                    "launcher"
                } else {
                    "universal"
                };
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
                    if let Some(art) = first
                        .pointer_mut("/downloads/artifact")
                        .and_then(|v| v.as_object_mut())
                        && let Some(p) = art
                            .get("path")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                    {
                        let patched_p =
                            if p.ends_with(".jar") && !p.ends_with(&format!("-{}.jar", suffix)) {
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

        Ok(ForgeZipPhase::Parsed {
            doc,
            modern,
            inherits_1122,
        })
    })
    .await
    .map_err(|e| format!("Lecture Forge interrompue: {}", e))??;

    let (mut doc, modern, inherits_1122) = match phase {
        ForgeZipPhase::Cached(parsed, modern, inherits_1122) => {
            let extra = if modern && !inherits_1122 {
                make_fw_jvm()
            } else {
                Vec::new()
            };
            return Ok((parsed, extra, !modern));
        }
        ForgeZipPhase::Parsed {
            doc,
            modern,
            inherits_1122,
        } => (doc, modern, inherits_1122),
    };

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
            let name = obj
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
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
            let has_req = obj
                .get("serverreq")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
                || obj
                    .get("clientreq")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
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
            let checks = join_all(
                probe_targets
                    .into_iter()
                    .map(|(idx, probe_url)| async move {
                        let is_404 = matches!(
                            crate::network::no_redirect_client()
                                .head(&probe_url)
                                .timeout(Duration::from_secs(8))
                                .send()
                                .await,
                            Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND
                        );
                        (idx, is_404)
                    }),
            )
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

    let forge_jar_hash = forge_jar.to_path_buf();
    if let Ok(Ok(jar_sha1)) =
        tokio::task::spawn_blocking(move || crate::crypto::hash_file(&forge_jar_hash, "sha1")).await
        && let Some(obj) = doc.as_object_mut()
    {
        obj.insert("forgeJarSha1".into(), Value::String(jar_sha1));
    }

    if let Ok(pretty) = serde_json::to_string_pretty(&doc) {
        let _ = tokio::task::spawn_blocking(move || {
            let _ = write_atomic(&cached_path, pretty.as_bytes());
        })
        .await;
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
    let installers_root = resolve_nearest_real_path(&data_dir.join("installers"));
    let instances_root = resolve_nearest_real_path(&data_dir.join("instances"));
    if !is_under(&safe_installer, &installers_root)
        || safe_installer
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .as_deref()
            != Some("jar")
    {
        return Err(
            "Installeur Forge invalide : doit être un fichier .jar dans installers/.".into(),
        );
    }
    if !is_under(&safe_root, &instances_root) {
        return Err("Dossier cible Forge invalide : doit se trouver dans instances/.".into());
    }
    let profiles = safe_root.join("launcher_profiles.json");
    if !profiles.exists() {
        let _ = tokio::fs::write(&profiles, "{\"profiles\":{}}").await;
    }
    let mut cmd = Command::new(java_path);
    cmd.kill_on_drop(true);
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

fn is_valid_sha1_hex(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

async fn fetch_sha1_text(http: &Client, url: &str) -> Option<String> {
    let resp = http
        .get(url)
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let txt = resp.text().await.ok()?;
    let tok = txt.split_whitespace().next()?.trim().to_lowercase();
    if is_valid_sha1_hex(&tok) {
        Some(tok)
    } else {
        None
    }
}

/// Inspect Forge/NeoForge profile state in `<instance_dir>` and validate/prepare
/// the cached installer JAR in `$DATA/installers/`.
pub async fn prepare_forge_installer(
    http: &Client,
    instance_dir: &str,
    loader: &str,
    mc_version: &str,
    loader_version: &str,
    offline: bool,
) -> Result<Value, String> {
    if loader != "forge" && loader != "neoforge" {
        return Err(format!("Loader invalide: {}", loader));
    }
    let mc_ver = mc_version.trim();
    if mc_ver.is_empty()
        || mc_ver.contains("..")
        || !mc_ver
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(format!("Version Minecraft invalide ({}).", mc_ver));
    }
    let loader_ver = loader_version.trim();
    if loader_ver.is_empty()
        || loader_ver.contains("..")
        || !loader_ver
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(format!("Version de {} invalide ({}).", loader, loader_ver));
    }

    let root = assert_renderer_write_sandbox(instance_dir, AccessMode::Write)?;
    let installers_dir = safe_data_dir().join("installers");
    tokio::fs::create_dir_all(&installers_dir)
        .await
        .map_err(|e| e.to_string())?;

    let installer_name = format!("{}-{}-{}-installer.jar", loader, mc_ver, loader_ver);
    let installer_path = installers_dir.join(&installer_name);

    let root_scan = root.clone();
    let loader_scan = loader.to_string();
    let mc_ver_scan = mc_ver.to_string();
    let loader_ver_scan = loader_ver.to_string();
    let (needs_install, custom_version) = tokio::task::spawn_blocking(move || {
        let mut needs_install = true;
        let mut custom_version: Option<String> = None;

        let versions_dir = root_scan.join("versions");
        if versions_dir.is_dir()
            && let Ok(entries) = fs::read_dir(&versions_dir)
        {
            for entry in entries.flatten() {
                if let Ok(dir_name) = entry.file_name().into_string() {
                    let low = dir_name.to_lowercase();
                    let matches = if !low.contains(&loader_scan) {
                        false
                    } else if loader_scan == "neoforge" {
                        dir_name.contains(&loader_ver_scan)
                    } else {
                        dir_name.contains(&mc_ver_scan) && dir_name.contains(&loader_ver_scan)
                    };
                    if matches {
                        let custom_json = versions_dir
                            .join(&dir_name)
                            .join(format!("{}.json", dir_name));
                        if custom_json.is_file() {
                            needs_install = false;
                            custom_version = Some(dir_name);
                            if loader_scan == "forge" {
                                let forge_lib = root_scan
                                    .join("libraries")
                                    .join("net")
                                    .join("minecraftforge")
                                    .join("forge")
                                    .join(format!("{}-{}", mc_ver_scan, loader_ver_scan));
                                if !forge_lib.exists() {
                                    needs_install = true;
                                }
                            } else {
                                let neo_lib = root_scan
                                    .join("libraries")
                                    .join("net")
                                    .join("neoforged")
                                    .join("neoforge")
                                    .join(&loader_ver_scan);
                                let neo_fml = root_scan
                                    .join("libraries")
                                    .join("net")
                                    .join("neoforged")
                                    .join("fancymodloader");
                                if !neo_lib.exists() && !neo_fml.exists() {
                                    needs_install = true;
                                }
                            }
                            break;
                        }
                    }
                }
            }
        }
        (needs_install, custom_version)
    })
    .await
    .map_err(|e| e.to_string())?;

    if !needs_install {
        return Ok(json!({
            "needsInstall": false,
            "customVersion": custom_version,
            "installerPath": installer_path.to_string_lossy().to_string(),
            "shouldDownload": false,
            "downloadUrl": Value::Null,
            "expectedSha1": Value::Null,
        }));
    }

    let mut download_url = if loader == "neoforge" {
        format!(
            "https://maven.neoforged.net/releases/net/neoforged/neoforge/{}/neoforge-{}-installer.jar",
            loader_ver, loader_ver
        )
    } else {
        format!(
            "https://maven.minecraftforge.net/net/minecraftforge/forge/{}-{}/forge-{}-{}-installer.jar",
            mc_ver, loader_ver, mc_ver, loader_ver
        )
    };

    let mut expected_sha1: Option<String> = None;
    if !offline {
        expected_sha1 = fetch_sha1_text(http, &format!("{}.sha1", download_url)).await;
        if expected_sha1.is_none() && loader == "forge" {
            let legacy_ver = format!("{}-{}-{}", mc_ver, loader_ver, mc_ver);
            let legacy_url = format!(
                "https://maven.minecraftforge.net/net/minecraftforge/forge/{}/forge-{}-installer.jar",
                legacy_ver, legacy_ver
            );
            if let Some(sha) = fetch_sha1_text(http, &format!("{}.sha1", legacy_url)).await {
                expected_sha1 = Some(sha);
                download_url = legacy_url;
            }
        }
    }

    if installer_path.is_file()
        && let Some(ref exp) = expected_sha1
    {
        let p_clone = installer_path.clone();
        let actual =
            tokio::task::spawn_blocking(move || crate::crypto::hash_file(&p_clone, "sha1"))
                .await
                .ok()
                .and_then(|r| r.ok())
                .map(|s| s.trim().to_lowercase());
        if actual.as_deref() != Some(exp.as_str()) {
            let _ = tokio::fs::remove_file(&installer_path).await;
        }
    }

    let should_download = !installer_path.is_file();
    if should_download {
        if offline {
            return Err("Impossible de télécharger l'installeur hors ligne.".into());
        }
        if expected_sha1.is_none() {
            return Err(format!(
                "Empreinte SHA1 officielle indisponible pour {} {}. Installation annulée par sécurité.",
                loader, loader_ver
            ));
        }
    }

    Ok(json!({
        "needsInstall": true,
        "customVersion": custom_version,
        "installerPath": installer_path.to_string_lossy().to_string(),
        "shouldDownload": should_download,
        "downloadUrl": download_url,
        "expectedSha1": expected_sha1,
    }))
}
