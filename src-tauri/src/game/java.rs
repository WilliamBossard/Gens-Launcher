//! Java detection, version scanning (with TTL cache), Adoptium JRE/JDK installer
//! (async streamed + SHA-256 verified), and managed runtime deletion.

use crate::archive::{extract_tar_privileged, extract_zip_privileged};
use crate::game_validation::validate_java_executable;
use crate::sandbox::safe_data_dir;
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

static JAVA_INSTALL_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

struct JavaInstallGuard;
impl Drop for JavaInstallGuard {
    fn drop(&mut self) {
        JAVA_INSTALL_IN_PROGRESS.store(false, Ordering::SeqCst);
    }
}

pub fn check_java(java_path: &str) -> Value {
    let exe = if java_path.trim().is_empty() {
        "java"
    } else {
        java_path
    };
    if let Err(msg) = validate_java_executable(exe) {
        return json!({ "err": { "message": msg, "code": "EACCES" }, "stdout": "", "stderr": "" });
    }
    // On Windows, javaw.exe produces empty stdout/stderr for -version; prefer sibling java.exe
    let probe_exe: PathBuf = {
        #[cfg(target_os = "windows")]
        {
            let p = Path::new(exe);
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("javaw.exe"))
            {
                let sibling = p.with_file_name("java.exe");
                if sibling.is_file() {
                    sibling
                } else {
                    p.to_path_buf()
                }
            } else {
                p.to_path_buf()
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            PathBuf::from(exe)
        }
    };
    let mut cmd = std::process::Command::new(&probe_exe);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    match cmd.arg("-version").output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).to_string();
            if out.status.success() {
                json!({ "err": null, "stdout": stdout, "stderr": stderr })
            } else {
                json!({ "err": { "message": "Java exit non-zero", "code": out.status.code() }, "stdout": stdout, "stderr": stderr })
            }
        }
        Err(e) => {
            json!({ "err": { "message": e.to_string(), "code": "ENOENT" }, "stdout": "", "stderr": "" })
        }
    }
}

const JAVA_SCAN_CACHE_TTL: Duration = Duration::from_secs(5 * 60);

type JavaScanCache = Mutex<Option<(Vec<String>, Instant)>>;

fn java_scan_cache() -> &'static JavaScanCache {
    static CACHE: std::sync::OnceLock<JavaScanCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn invalidate_java_scan_cache() {
    if let Ok(mut guard) = java_scan_cache().lock() {
        *guard = None;
    }
}

#[allow(dead_code)]
pub fn scan_java_versions() -> Value {
    scan_java_versions_with_opts(&Value::Null)
}

pub fn scan_java_versions_with_opts(opts: &Value) -> Value {
    let force_refresh = opts
        .get("forceRefresh")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !force_refresh
        && let Ok(guard) = java_scan_cache().lock()
        && let Some((ref paths, ts)) = *guard
        && ts.elapsed() < JAVA_SCAN_CACHE_TTL
    {
        return json!({ "success": true, "paths": paths });
    }

    let mut found: Vec<String> = Vec::new();
    let bin_name = if cfg!(target_os = "windows") {
        "javaw.exe"
    } else {
        "java"
    };

    let managed = safe_data_dir().join("java");
    scan_dir_for_java(&managed, bin_name, &mut found, 4);

    #[cfg(target_os = "windows")]
    {
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
        let pfx86 =
            std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
        let mut bases = vec![
            PathBuf::from(&pf).join("Java"),
            PathBuf::from(&pfx86).join("Java"),
            PathBuf::from(&pf).join("Eclipse Adoptium"),
            PathBuf::from(&pf).join("Microsoft"),
            PathBuf::from(&pf).join("BellSoft"),
            PathBuf::from(&pf).join("Zulu"),
            PathBuf::from(&pf).join("Amazon Corretto"),
            PathBuf::from(&pf).join("Semeru"),
            crate::sandbox::app_data_root()
                .join(".minecraft")
                .join("runtime"),
        ];
        if let Ok(local_ad) = std::env::var("LOCALAPPDATA")
            && !local_ad.is_empty()
        {
            bases.push(
                PathBuf::from(local_ad)
                    .join("Programs")
                    .join("Eclipse Adoptium"),
            );
        }
        for base in bases {
            scan_dir_for_java(&base, bin_name, &mut found, 4);
        }
    }
    #[cfg(target_os = "macos")]
    {
        scan_dir_for_java(
            &PathBuf::from("/Library/Java/JavaVirtualMachines"),
            bin_name,
            &mut found,
            4,
        );
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut bases = vec![
            PathBuf::from("/usr/lib/jvm"),
            PathBuf::from("/usr/lib64/jvm"),
            PathBuf::from("/usr/java"),
            PathBuf::from("/opt/jdk"),
        ];
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            bases.push(h.join(".sdkman").join("candidates").join("java"));
            bases.push(h.join(".jdks"));
        }
        for base in bases {
            scan_dir_for_java(&base, bin_name, &mut found, 4);
        }
    }

    found.sort();
    found.dedup();
    if let Ok(mut guard) = java_scan_cache().lock() {
        *guard = Some((found.clone(), Instant::now()));
    }
    json!({ "success": true, "paths": found })
}

fn scan_dir_for_java(dir: &PathBuf, bin_name: &str, out: &mut Vec<String>, depth: usize) {
    if depth == 0 || !dir.exists() {
        return;
    }
    let candidate = dir.join("bin").join(bin_name);
    if candidate.is_file() {
        out.push(candidate.to_string_lossy().to_string());
    } else if cfg!(target_os = "windows") && bin_name.eq_ignore_ascii_case("javaw.exe") {
        let fallback = dir.join("bin").join("java.exe");
        if fallback.is_file() {
            out.push(fallback.to_string_lossy().to_string());
        }
    }
    let is_ms_root = dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.eq_ignore_ascii_case("Microsoft"))
        .unwrap_or(false);
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if is_ms_root {
                let n = e.file_name().to_string_lossy().to_lowercase();
                if !(n.contains("jdk")
                    || n.contains("jre")
                    || n.contains("java")
                    || n.contains("openjdk"))
                {
                    continue;
                }
            }
            if let Ok(meta) = fs::symlink_metadata(&p)
                && !meta.file_type().is_symlink()
                && meta.is_dir()
            {
                scan_dir_for_java(&p, bin_name, out, depth - 1);
            }
        }
    }
}

#[cfg(unix)]
fn chmod_java_binaries(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fn walk(d: &Path, depth: usize) {
        if depth == 0 {
            return;
        }
        if let Ok(entries) = fs::read_dir(d) {
            for e in entries.flatten() {
                let p = e.path();
                if let Ok(m) = fs::symlink_metadata(&p) {
                    if m.file_type().is_symlink() {
                        continue;
                    }
                    if m.is_dir() {
                        let is_bin = e.file_name().to_str().is_some_and(|n| n == "bin");
                        if is_bin {
                            if let Ok(bins) = fs::read_dir(&p) {
                                for b in bins.flatten() {
                                    let bp = b.path();
                                    if bp.is_file() {
                                        let _ = fs::set_permissions(
                                            &bp,
                                            fs::Permissions::from_mode(0o755),
                                        );
                                    }
                                }
                            }
                        } else {
                            walk(&p, depth - 1);
                        }
                    } else if m.is_file() {
                        let fname = e.file_name().to_string_lossy().to_string();
                        if fname == "jspawnhelper" || fname == "jexec" {
                            let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o755));
                        }
                    }
                }
            }
        }
    }
    walk(dir, 5);
}

pub async fn install_adoptium_java(
    app: &AppHandle,
    http: &Client,
    payload: &Value,
) -> Result<Value, String> {
    let version = payload
        .get("version")
        .and_then(|v| v.as_u64())
        .unwrap_or(21);
    if !(8..=30).contains(&version) {
        return Ok(json!({ "success": false, "error": "Version Java invalide (attendu 8..=30)." }));
    }
    let img_type = payload
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("jre");
    if img_type != "jre" && img_type != "jdk" {
        return Ok(
            json!({ "success": false, "error": "Type Java invalide (attendu jre ou jdk)." }),
        );
    }
    if JAVA_INSTALL_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(
            json!({ "success": false, "error": "Une installation Java est déjà en cours." }),
        );
    }
    let _guard = JavaInstallGuard;

    let progress_id = payload
        .get("progressId")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "mac"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x64"
    };
    let api_url = format!(
        "https://api.adoptium.net/v3/assets/latest/{}/hotspot?architecture={}&image_type={}&os={}&vendor=eclipse",
        version, arch, img_type, os
    );

    let assets: Value = http
        .get(&api_url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let pkg = assets
        .pointer("/0/binary/package")
        .ok_or("Package Adoptium introuvable")?;
    let link = pkg
        .get("link")
        .and_then(|v| v.as_str())
        .ok_or("Lien Adoptium manquant")?;
    if !link.starts_with("https://") {
        return Ok(json!({ "success": false, "error": "Lien Adoptium non-HTTPS refusé." }));
    }
    let parsed_link = url::Url::parse(link).map_err(|_| "URL Adoptium invalide".to_string())?;
    let link_host = parsed_link.host_str().unwrap_or("").to_lowercase();
    if !(link_host == "github.com"
        || link_host.ends_with(".github.com")
        || link_host.ends_with(".githubusercontent.com")
        || link_host == "api.adoptium.net"
        || link_host.ends_with(".adoptium.net"))
    {
        return Ok(
            json!({ "success": false, "error": format!("Domaine Adoptium non autorisé: {}", link_host) }),
        );
    }
    let sha256 = pkg
        .get("checksum")
        .and_then(|v| v.as_str())
        .ok_or("SHA-256 Adoptium manquant")?;

    let java_dir = safe_data_dir().join("java");
    tokio::fs::create_dir_all(&java_dir)
        .await
        .map_err(|e| e.to_string())?;
    let ext = if cfg!(target_os = "windows") {
        "zip"
    } else {
        "tar.gz"
    };
    let archive_path = java_dir.join(format!("{}{}.{}", img_type, version, ext));
    let tmp_path = archive_path.with_extension(format!("tmp.{}", std::process::id()));

    // Stream directly to disk asynchronously with incremental SHA-256 & real progress events
    let resp = http.get(link).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Ok(json!({ "success": false, "error": format!("HTTP {}", resp.status()) }));
    }
    let total_bytes = resp.content_length().unwrap_or(0);
    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut received: u64 = 0;
    let mut last_emit = Instant::now();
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
        if let Err(e) = file.write_all(&chunk).await {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(e.to_string());
        }
        hasher.update(&chunk);
        received = received.saturating_add(chunk.len() as u64);
        if !progress_id.is_empty() && last_emit.elapsed() >= Duration::from_millis(120) {
            last_emit = Instant::now();
            let pct = if total_bytes > 0 {
                ((received as f64 / total_bytes as f64) * 90.0).min(90.0) as u64
            } else {
                0
            };
            let _ = app.emit(
                "download-progress",
                json!({
                    "progressId": progress_id,
                    "receivedBytes": received,
                    "totalBytes": total_bytes,
                    "percent": pct
                }),
            );
        }
    }
    if let Err(e) = file.flush().await {
        drop(file);
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(e.to_string());
    }
    drop(file);

    let actual = crate::encoding::hex_encode(&hasher.finalize());
    if !actual.eq_ignore_ascii_case(sha256) {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Ok(json!({ "success": false, "error": "Empreinte SHA-256 Adoptium invalide !" }));
    }

    let extract_dir = java_dir.join(format!("{}{}", img_type, version));
    let staging_dir = java_dir.join(format!(
        "{}{}.staging.{}",
        img_type,
        version,
        std::process::id()
    ));
    let backup_dir = java_dir.join(format!(
        "{}{}.bak.{}",
        img_type,
        version,
        std::process::id()
    ));
    let tmp_c = tmp_path.clone();
    let arch_c = archive_path.clone();
    let ext_c = extract_dir.clone();
    let java_path = tokio::task::spawn_blocking(move || -> Result<String, String> {
        crate::sandbox::rename_with_retry(&tmp_c, &arch_c)?;
        let _ = fs::remove_dir_all(&staging_dir);
        let extract_res = if cfg!(target_os = "windows") {
            extract_zip_privileged(&arch_c.to_string_lossy(), &staging_dir.to_string_lossy())
        } else {
            extract_tar_privileged(&arch_c.to_string_lossy(), &staging_dir.to_string_lossy())
        };
        let _ = fs::remove_file(&arch_c);
        if let Err(e) = extract_res {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(e);
        }
        #[cfg(unix)]
        chmod_java_binaries(&staging_dir);

        // Atomic swap with rollback if target exists
        let had_existing = ext_c.exists();
        if had_existing {
            let _ = fs::remove_dir_all(&backup_dir);
            if let Err(e) = fs::rename(&ext_c, &backup_dir) {
                let _ = fs::remove_dir_all(&staging_dir);
                return Err(format!(
                    "Impossible de sauvegarder l'ancien runtime Java: {}",
                    e
                ));
            }
        }
        if let Err(e) = fs::rename(&staging_dir, &ext_c) {
            if had_existing {
                let _ = fs::rename(&backup_dir, &ext_c);
            }
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(format!(
                "Impossible de finaliser l'installation Java: {}",
                e
            ));
        }
        let mut found = Vec::new();
        let bin_name = if cfg!(target_os = "windows") {
            "javaw.exe"
        } else {
            "java"
        };
        scan_dir_for_java(&ext_c, bin_name, &mut found, 5);
        if found.is_empty() {
            let _ = fs::remove_dir_all(&ext_c);
            if had_existing {
                let _ = fs::rename(&backup_dir, &ext_c);
            }
            return Err("Exécutable Java introuvable après extraction Adoptium.".into());
        }
        if had_existing {
            let _ = fs::remove_dir_all(&backup_dir);
        }
        invalidate_java_scan_cache();
        Ok(found.into_iter().next().unwrap_or_default())
    })
    .await
    .map_err(|e| e.to_string())??;

    if !progress_id.is_empty() {
        let _ = app.emit(
            "download-progress",
            json!({
                "progressId": progress_id,
                "receivedBytes": received,
                "totalBytes": total_bytes,
                "percent": 100
            }),
        );
    }
    Ok(json!({ "success": !java_path.is_empty(), "exePath": java_path, "javaPath": java_path }))
}

pub fn delete_java(payload: &Value) -> Value {
    if JAVA_INSTALL_IN_PROGRESS.load(Ordering::SeqCst) {
        return json!({ "success": false, "error": "Impossible de supprimer Java pendant une installation en cours." });
    }
    let ver = payload
        .as_u64()
        .or_else(|| payload.get("version").and_then(|v| v.as_u64()))
        .unwrap_or(0);
    if !(8..=30).contains(&ver) {
        return json!({ "success": false, "error": "Version Java invalide" });
    }
    let java_dir = safe_data_dir().join("java");
    let _ = fs::remove_dir_all(java_dir.join(format!("jre{}", ver)));
    let _ = fs::remove_dir_all(java_dir.join(format!("jdk{}", ver)));
    invalidate_java_scan_cache();
    json!({ "success": true })
}

pub fn required_java_version_for_mc(mc_version: &str) -> u32 {
    let trimmed = mc_version.trim();
    if trimmed.is_empty() {
        return 21;
    }
    let (major, minor, patch) = super::rules::parse_mc_version(trimmed);
    if major >= 26 {
        25
    } else if major == 1 {
        if minor > 20 || (minor == 20 && patch >= 5) {
            21
        } else if minor >= 17 {
            17
        } else {
            8
        }
    } else {
        21
    }
}

/// Detect the required Java major version for an instance by inspecting its local/cached
/// version JSON, fetching Mojang metadata if online, or falling back to version heuristics.
pub async fn detect_required_java_version(
    http: &Client,
    instance_dir: &str,
    mc_version: &str,
    offline: bool,
) -> u32 {
    let ver_clean = mc_version.trim();
    let fallback = required_java_version_for_mc(ver_clean);
    if ver_clean.is_empty()
        || ver_clean.contains('/')
        || ver_clean.contains('\\')
        || ver_clean.contains("..")
    {
        return fallback;
    }

    let Ok(root) = crate::sandbox::assert_read_sandbox_opts(instance_dir, true, false) else {
        return fallback;
    };

    if let Ok(ver_json) =
        super::download::ensure_version_json(http, &root, ver_clean, offline, None).await
        && let Some(major) = ver_json
            .pointer("/javaVersion/majorVersion")
            .and_then(|v| v.as_u64())
        && (8..=99).contains(&major)
    {
        return major as u32;
    }

    fallback
}

/// Locate an installed managed Java runtime (`jre<major>` or `jdk<major>`) under `$DATA/java/`.
pub fn find_managed_java(major: u32) -> Option<String> {
    if !(8..=99).contains(&major) {
        return None;
    }
    let exe_name = if cfg!(target_os = "windows") {
        "javaw.exe"
    } else {
        "java"
    };
    let java_root = safe_data_dir().join("java");
    for prefix in ["jre", "jdk"] {
        let base = java_root.join(format!("{}{}", prefix, major));
        if !base.is_dir() {
            continue;
        }
        let direct = base.join("bin").join(exe_name);
        if direct.is_file() {
            return Some(direct.to_string_lossy().to_string());
        }
        if let Ok(entries) = fs::read_dir(&base) {
            for entry in entries.flatten() {
                let sub = entry.path();
                if !sub.is_dir() {
                    continue;
                }
                let sub_direct = sub.join("bin").join(exe_name);
                if sub_direct.is_file() {
                    return Some(sub_direct.to_string_lossy().to_string());
                }
                let mac_sub = sub.join("Contents").join("Home").join("bin").join(exe_name);
                if mac_sub.is_file() {
                    return Some(mac_sub.to_string_lossy().to_string());
                }
            }
        }
    }
    None
}

/// Return a map `{ "<major>": bool }` indicating whether a managed `jre<major>` or `jdk<major>`
/// directory exists under `$DATA/java/`.
pub fn get_managed_java_status(versions: &[u32]) -> Value {
    let java_root = safe_data_dir().join("java");
    let mut map = serde_json::Map::new();
    for &v in versions {
        let installed = (8..=99).contains(&v)
            && (java_root.join(format!("jre{}", v)).exists()
                || java_root.join(format!("jdk{}", v)).exists());
        map.insert(v.to_string(), json!(installed));
    }
    Value::Object(map)
}
