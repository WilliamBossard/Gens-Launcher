//! Verified Mojang manifest/file downloads with retry, non-blocking disk writes,
//! and native library extraction.

use crate::crypto::{hash_bytes, hash_file};
use crate::encoding::hex_encode;
use crate::sandbox::{rename_with_retry, write_atomic};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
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
    let cached = root.join("cache").join("json").join(format!("{}.json", version));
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
            return Err(format!("SHA-1 invalide pour le JSON de version {}", version));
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
        return Err(format!("Protocole HTTPS requis pour le téléchargement: {}", raw_url));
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
        return Err(format!("Adresse IP privée/locale interdite (SSRF): {}", host));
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
    let mut hasher = expected_sha1
        .filter(|s| !s.is_empty())
        .map(|_| Sha1::new());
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
