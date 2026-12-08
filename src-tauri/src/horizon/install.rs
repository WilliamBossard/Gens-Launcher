//! Fail-closed GitHub release installer and SHA-256 binary integrity verifier for Gens-Horizon.

use super::runner::horizon_queue;
use super::{ensure_horizon_dirs, horizon_dir, is_version_at_least, migrate_legacy_bin};
use crate::crypto::{decrypt_string, encrypt_string, hash_file};
use crate::encoding::hex_encode;
use crate::sandbox::{safe_data_dir, write_atomic};
use hmac::{Hmac, KeyInit, Mac};
use reqwest::Client;
use serde_json::{Value, json};
use sha2::Sha256;
use std::fs;
use std::path::Path;
use std::sync::{Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

type HmacSha256 = Hmac<Sha256>;
const HASH_CACHE_TTL: Duration = Duration::from_secs(2 * 60 * 60); // 2h

fn get_or_create_seal_key() -> Result<Vec<u8>, String> {
    let key_path = safe_data_dir().join("horizon_seal.key");
    if let Ok(raw) = fs::read_to_string(&key_path)
        && let Ok(dec) = decrypt_string(raw.trim())
        && !dec.is_empty()
    {
        return Ok(dec.into_bytes());
    }
    let mut rand_bytes = [0u8; 32];
    rand::fill(&mut rand_bytes);
    let hex_key = hex_encode(&rand_bytes);
    let enc = encrypt_string(&hex_key)?;
    let _ = write_atomic(&key_path, enc.as_bytes());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600));
    }
    Ok(hex_key.into_bytes())
}

fn compute_seal_hmac(version: &str, sha256: &str) -> Result<String, String> {
    let key = get_or_create_seal_key()?;
    let mut mac = HmacSha256::new_from_slice(&key).map_err(|e| e.to_string())?;
    mac.update(format!("{}|{}", version, sha256.to_lowercase()).as_bytes());
    Ok(hex_encode(&mac.finalize().into_bytes()))
}

fn read_sealed_horizon_hash() -> Option<String> {
    let path = horizon_dir().join("horizon_version.json");
    let txt = fs::read_to_string(path).ok()?;
    let doc: Value = serde_json::from_str(&txt).ok()?;
    let ver = doc.get("version").and_then(|v| v.as_str())?;
    let sha = doc.get("sha256").and_then(|v| v.as_str())?;
    let mac = doc.get("hmac").and_then(|v| v.as_str())?;
    if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let expected = compute_seal_hmac(ver, sha).ok()?;
    if expected.eq_ignore_ascii_case(mac) {
        Some(sha.to_lowercase())
    } else {
        None
    }
}

fn is_trusted_github_url(url_str: &str) -> bool {
    let Ok(u) = url::Url::parse(url_str) else {
        return false;
    };
    if u.scheme() != "https" {
        return false;
    }
    let host = u.host_str().unwrap_or("").to_lowercase();
    host == "github.com"
        || host.ends_with(".github.com")
        || host.ends_with(".githubusercontent.com")
}

fn pick_horizon_assets(assets: &[Value]) -> (String, String, String) {
    let (os_kw, arch_kw, arch_alt) = platform_asset_keywords();
    let mut bin_url = String::new();
    let mut bin_name = String::new();

    // 1. Find matching binary asset (matching Node ipc-horizon.js:432-471)
    for a in assets {
        let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let dl = a
            .get("browser_download_url")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let low = name.to_lowercase();
        if low.ends_with(".sha256")
            || low.contains("checksum")
            || low.ends_with(".txt")
            || low.ends_with(".sig")
        {
            continue;
        }
        let os_match = if cfg!(target_os = "windows") {
            low.ends_with(".exe")
        } else if cfg!(target_os = "macos") {
            low.contains("macos") || low.contains("darwin") || low.contains("mac")
        } else {
            low.contains("linux")
        };
        if !os_match {
            continue;
        }
        let arch_match = low.contains(arch_kw) || low.contains(arch_alt);
        if arch_match || bin_url.is_empty() {
            bin_url = dl.to_string();
            bin_name = name.to_string();
            if arch_match && (low.contains(os_kw) || cfg!(target_os = "windows")) {
                break;
            }
        }
    }

    // 2. Prefer exact `<bin_name>.sha256`, fallback to `checksums.txt` / `.sha256`
    let mut checksums_url = String::new();
    let exact_sha_name = format!("{}.sha256", bin_name).to_lowercase();
    for a in assets {
        let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let dl = a
            .get("browser_download_url")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let low = name.to_lowercase();
        if !bin_name.is_empty() && low == exact_sha_name {
            checksums_url = dl.to_string();
            break;
        }
        if checksums_url.is_empty() && (low.contains("checksum") || low.ends_with(".sha256")) {
            checksums_url = dl.to_string();
        }
    }

    (bin_name, bin_url, checksums_url)
}

fn extract_sha256_from_checksums(chk_txt: &str, bin_name: &str) -> Option<String> {
    // 1. Try line matching bin_name
    for line in chk_txt.lines() {
        if line.contains(bin_name)
            && let Some(tok) = line.split_whitespace().next()
            && tok.len() == 64
            && tok.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Some(tok.to_lowercase());
        }
    }
    // 2. Single-hash `.sha256` file without filename
    let non_empty: Vec<&str> = chk_txt
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    if non_empty.len() == 1
        && let Some(tok) = non_empty[0].split_whitespace().next()
        && tok.len() == 64
        && tok.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Some(tok.to_lowercase());
    }
    None
}

struct IntegrityCache {
    expected_sha256: Option<(String, Instant)>,
    local_hash: Option<(String, u128, u64)>, // (hash, mtime_ms, size)
}

fn integrity_cache() -> &'static StdMutex<IntegrityCache> {
    static CACHE: OnceLock<StdMutex<IntegrityCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        StdMutex::new(IntegrityCache {
            expected_sha256: None,
            local_hash: None,
        })
    })
}

fn platform_asset_keywords() -> (&'static str, &'static str, &'static str) {
    let os_kw = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let arch_kw = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    };
    let arch_alt = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    (os_kw, arch_kw, arch_alt)
}

pub(super) fn read_local_horizon_version() -> Option<String> {
    let dir = horizon_dir();
    let legacy_bin = safe_data_dir().join("bin");
    for vpath in [
        dir.join("horizon_version.json"),
        legacy_bin.join("horizon_version.json"),
    ] {
        if let Ok(txt) = fs::read_to_string(&vpath)
            && let Ok(v) = serde_json::from_str::<Value>(&txt)
            && let Some(ver) = v.get("version").and_then(|s| s.as_str())
            && !ver.trim().is_empty()
        {
            return Some(ver.trim().to_string());
        }
    }
    None
}

pub(super) async fn verify_horizon_binary_integrity(
    client: &Client,
    exe: &Path,
) -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Ok(());
    }
    let exe_owned = exe.to_path_buf();
    let meta = tokio::task::spawn_blocking(move || fs::metadata(&exe_owned))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Impossible de lire Horizon : {}", e))?;
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let size = meta.len();

    let local_sha = {
        let cached = integrity_cache()
            .lock()
            .ok()
            .and_then(|c| c.local_hash.clone());
        if let Some((h, cm, cs)) = cached
            && cm == mtime_ms
            && cs == size
        {
            h
        } else {
            let exe_owned = exe.to_path_buf();
            let fresh = tokio::task::spawn_blocking(move || hash_file(&exe_owned, "sha256"))
                .await
                .map_err(|e| e.to_string())??;
            if let Ok(mut c) = integrity_cache().lock() {
                c.local_hash = Some((fresh.clone(), mtime_ms, size));
            }
            fresh
        }
    };

    let expected_opt = {
        integrity_cache()
            .lock()
            .ok()
            .and_then(|c| c.expected_sha256.clone())
            .and_then(|(h, ts)| {
                if ts.elapsed() < HASH_CACHE_TTL {
                    Some(h)
                } else {
                    None
                }
            })
    };

    let expected = if let Some(h) = expected_opt {
        h
    } else {
        // Verify against the installed version's tag release first (Node parity), falling back to /releases/latest only if version is unknown.
        let local_ver = read_local_horizon_version();
        let release_url = match local_ver.as_deref() {
            Some(v) if !v.is_empty() && v != "v0.0.0" => {
                let tag = if v.starts_with('v') || v.starts_with('V') {
                    v.to_string()
                } else {
                    format!("v{}", v)
                };
                format!(
                    "https://api.github.com/repos/WilliamBossard/Gens-Horizon/releases/tags/{}",
                    tag
                )
            }
            _ => "https://api.github.com/repos/WilliamBossard/Gens-Horizon/releases/latest"
                .to_string(),
        };
        // Try GitHub release checksums first; if offline/unreachable, fall back ONLY to HMAC-sealed hash (fail-closed!)
        let fetched = async {
            let resp = client
                .get(&release_url)
                .timeout(Duration::from_secs(6))
                .send()
                .await
                .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let rel: Value = resp.json().await.ok()?;
            let assets = rel.get("assets")?.as_array()?;
            let (bin_name, _, checksums_url) = pick_horizon_assets(assets);
            if checksums_url.is_empty()
                || bin_name.is_empty()
                || !is_trusted_github_url(&checksums_url)
            {
                return None;
            }
            let chk_resp = client
                .get(&checksums_url)
                .timeout(Duration::from_secs(6))
                .send()
                .await
                .ok()?;
            if !chk_resp.status().is_success() {
                return None;
            }
            let chk_txt = chk_resp.text().await.ok()?;
            extract_sha256_from_checksums(&chk_txt, &bin_name)
        }
        .await;

        if let Some(h) = fetched {
            if let Ok(mut c) = integrity_cache().lock() {
                c.expected_sha256 = Some((h.clone(), Instant::now()));
            }
            h
        } else if let Some(sealed) = read_sealed_horizon_hash() {
            sealed
        } else {
            return Err(
                "SÉCURITÉ CRITIQUE : Impossible de vérifier l'intégrité SHA-256 du binaire Horizon (hors-ligne et aucun cache scellé valide)."
                    .into(),
            );
        }
    };

    if !local_sha.eq_ignore_ascii_case(&expected) {
        return Err("SÉCURITÉ CRITIQUE : Empreinte SHA-256 du binaire Horizon invalide !".into());
    }
    Ok(())
}

pub async fn install_horizon(app: &AppHandle, client: &Client) -> Result<Value, String> {
    let _lock = horizon_queue().lock().await;
    ensure_horizon_dirs();
    let _ = app.emit("horizon-install-progress", 10);
    let rel: Value = client
        .get("https://api.github.com/repos/WilliamBossard/Gens-Horizon/releases/latest")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let tag = rel
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("latest")
        .to_string();
    let assets = rel
        .get("assets")
        .and_then(|v| v.as_array())
        .ok_or("Assets GitHub introuvables")?;

    let (bin_name, bin_url, checksums_url) = pick_horizon_assets(assets);
    if bin_url.is_empty() {
        return Ok(json!({ "success": false, "error": "Binaire Horizon compatible introuvable." }));
    }
    if !is_trusted_github_url(&bin_url) {
        return Ok(
            json!({ "success": false, "error": "URL de téléchargement Horizon non autorisée." }),
        );
    }

    // Fail-closed in release builds: checksums file is mandatory
    if checksums_url.is_empty() && !cfg!(debug_assertions) {
        return Ok(
            json!({ "success": false, "error": "Fichier checksums SHA-256 Horizon manquant (fail-closed)." }),
        );
    }
    if !checksums_url.is_empty() && !is_trusted_github_url(&checksums_url) {
        return Ok(json!({ "success": false, "error": "URL de checksums Horizon non autorisée." }));
    }

    let _ = app.emit("horizon-install-progress", 30);
    const GITHUB_DOMAINS: &[&str] = &["github.com", "githubusercontent.com"];
    let expected_sha = if !checksums_url.is_empty() {
        let chk_resp = crate::network::get_https_with_validated_redirects(
            &checksums_url,
            Some(GITHUB_DOMAINS),
            false,
            false,
        )
        .await?;
        if !chk_resp.status().is_success() {
            return Ok(
                json!({ "success": false, "error": format!("HTTP {} (checksums)", chk_resp.status()) }),
            );
        }
        let chk_txt = chk_resp.text().await.map_err(|e| e.to_string())?;
        let Some(expected) = extract_sha256_from_checksums(&chk_txt, &bin_name) else {
            return Ok(
                json!({ "success": false, "error": "Entrée SHA-256 introuvable pour le binaire Horizon." }),
            );
        };
        Some(expected)
    } else {
        None
    };

    let name = if cfg!(target_os = "windows") {
        "Horizon.exe"
    } else {
        "Horizon"
    };
    let exe_path = horizon_dir().join(name);
    let _ = crate::network::stream_https_to_file(
        crate::network::StreamDownloadOpts {
            url: &bin_url,
            dest: &exe_path,
            allowed_domains: Some(GITHUB_DOMAINS),
            require_hash_on_multi_tenant: true,
            verify: match expected_sha.as_deref() {
                Some(exp) => crate::network::HashVerify::Hex {
                    algo: "sha256",
                    expected: exp,
                },
                None => crate::network::HashVerify::None,
            },
            max_bytes: 256 * 1024 * 1024,
            check_content_length: false,
            abort_flag: None,
        },
        None,
    )
    .await?;

    let _ = app.emit("horizon-install-progress", 75);
    let actual_sha = match expected_sha {
        Some(s) => s,
        None => {
            let exe_clone = exe_path.clone();
            tokio::task::spawn_blocking(move || hash_file(&exe_clone, "sha256"))
                .await
                .map_err(|e| e.to_string())??
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&exe_path, fs::Permissions::from_mode(0o755));
    }

    let seal_mac = compute_seal_hmac(&tag, &actual_sha).unwrap_or_default();
    let _ = write_atomic(
        &horizon_dir().join("horizon_version.json"),
        json!({ "version": tag, "sha256": actual_sha, "hmac": seal_mac })
            .to_string()
            .as_bytes(),
    );
    if is_version_at_least(&tag, "1.4.2") {
        tokio::task::spawn_blocking(migrate_legacy_bin)
            .await
            .map_err(|e| e.to_string())?;
    }
    if let Ok(mut c) = integrity_cache().lock() {
        c.local_hash = None;
        c.expected_sha256 = Some((actual_sha, Instant::now()));
    }
    let _ = app.emit("horizon-install-progress", 100);
    Ok(json!({ "success": true, "version": tag }))
}
