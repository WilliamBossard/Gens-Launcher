//! Streamed & hash-verified file downloads with HTTPS allowlist and post-redirect verification.

use crate::encoding::{base64_encode, hex_encode};
use crate::game_validation::{
    ALLOWED_DOWNLOAD_DOMAINS, MULTI_TENANT_DOMAINS, assert_allowed_https_url,
    assert_public_https_url_resolved, is_allowed_domain,
};
use crate::sandbox::{AccessMode, assert_renderer_write_sandbox, rename_with_retry};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{Value, json};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

const DEFAULT_MAX_DOWNLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB
enum StreamHasher {
    Sha1(Sha1),
    Sha256(Sha256),
    Sha512(Sha512),
}

impl StreamHasher {
    fn new(algo: &str) -> Result<Self, String> {
        match algo.to_lowercase().as_str() {
            "sha1" => Ok(Self::Sha1(Sha1::new())),
            "sha256" => Ok(Self::Sha256(Sha256::new())),
            "sha512" => Ok(Self::Sha512(Sha512::new())),
            other => Err(format!("Algorithme de hachage non supporté : {}", other)),
        }
    }
    fn update(&mut self, data: &[u8]) {
        match self {
            Self::Sha1(h) => h.update(data),
            Self::Sha256(h) => h.update(data),
            Self::Sha512(h) => h.update(data),
        }
    }
    fn finalize_bytes(self) -> Vec<u8> {
        match self {
            Self::Sha1(h) => h.finalize().to_vec(),
            Self::Sha256(h) => h.finalize().to_vec(),
            Self::Sha512(h) => h.finalize().to_vec(),
        }
    }
    fn finalize_hex(self) -> String {
        hex_encode(&self.finalize_bytes())
    }
}

pub(crate) enum HashVerify<'a> {
    None,
    Hex { algo: &'a str, expected: &'a str },
    Sha512Base64(&'a str),
}

pub(crate) struct StreamDownloadOpts<'a> {
    pub url: &'a str,
    pub dest: &'a Path,
    pub allowed_domains: Option<&'a [&'a str]>,
    pub require_hash_on_multi_tenant: bool,
    pub verify: HashVerify<'a>,
    pub max_bytes: u64,
    pub check_content_length: bool,
    pub abort_flag: Option<&'a AtomicBool>,
}

async fn validate_hop_url(
    url_str: &str,
    allowed_domains: Option<&[&str]>,
    require_hash_on_multi_tenant: bool,
    has_expected_hash: bool,
    is_redirect: bool,
) -> Result<(), String> {
    match allowed_domains {
        Some(domains) => {
            let parsed = url::Url::parse(url_str).map_err(|e| e.to_string())?;
            let host = parsed.host_str().unwrap_or("");
            if parsed.scheme() != "https" || !is_allowed_domain(host, domains) {
                return Err(if is_redirect {
                    format!(
                        "Redirection vers un domaine non autorisé bloquée ({}).",
                        host
                    )
                } else {
                    format!("Domaine HTTPS non autorisé ({}).", host)
                });
            }
            if require_hash_on_multi_tenant
                && is_allowed_domain(host, MULTI_TENANT_DOMAINS)
                && !has_expected_hash
            {
                return Err(if is_redirect {
                    format!(
                        "Empreinte cryptographique requise après redirection vers un hôte multi-locataire ({}).",
                        host
                    )
                } else {
                    format!(
                        "Empreinte cryptographique requise pour les téléchargements depuis un hôte multi-locataire ({}).",
                        host
                    )
                });
            }
            assert_public_https_url_resolved(url_str).await
        }
        None => assert_public_https_url_resolved(url_str).await,
    }
}

pub(crate) async fn get_https_with_validated_redirects(
    url_str: &str,
    allowed_domains: Option<&[&str]>,
    require_hash_on_multi_tenant: bool,
    has_expected_hash: bool,
) -> Result<reqwest::Response, String> {
    validate_hop_url(
        url_str,
        allowed_domains,
        require_hash_on_multi_tenant,
        has_expected_hash,
        false,
    )
    .await?;
    let no_redir = super::no_redirect_client();
    let mut current_url = url_str.to_string();
    let mut hops = 0u8;
    loop {
        let r = no_redir
            .get(&current_url)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if r.status().is_redirection() {
            hops += 1;
            if hops > 5 {
                return Err("Trop de redirections HTTP (> 5).".into());
            }
            let loc = r
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or("Redirection HTTP sans en-tête Location.")?;
            let base = url::Url::parse(&current_url).map_err(|e| e.to_string())?;
            let next = base.join(loc).map_err(|e| e.to_string())?;
            let next_str = next.to_string();
            validate_hop_url(
                &next_str,
                allowed_domains,
                require_hash_on_multi_tenant,
                has_expected_hash,
                true,
            )
            .await?;
            current_url = next_str;
            continue;
        }
        return Ok(r);
    }
}

pub(crate) async fn stream_https_to_file(
    opts: StreamDownloadOpts<'_>,
    mut on_progress: Option<&mut (dyn FnMut(u64, u64, u64) + Send)>,
) -> Result<(u64, u64), String> {
    let has_expected_hash = !matches!(opts.verify, HashVerify::None);
    let resp = get_https_with_validated_redirects(
        opts.url,
        opts.allowed_domains,
        opts.require_hash_on_multi_tenant,
        has_expected_hash,
    )
    .await?;

    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let total_bytes = resp.content_length().unwrap_or(0);
    if total_bytes > opts.max_bytes {
        return Err(format!(
            "Fichier trop volumineux ({} octets > limite {} octets).",
            total_bytes, opts.max_bytes
        ));
    }

    if let Some(parent) = opts.dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| e.to_string())?;
    }
    static DL_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = DL_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp_path = opts.dest.with_extension(format!(
        "tmp.{}.{}.{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
        seq
    ));

    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| e.to_string())?;
    let mut hasher = match opts.verify {
        HashVerify::None => None,
        HashVerify::Hex { algo, .. } => Some(StreamHasher::new(algo)?),
        HashVerify::Sha512Base64(_) => Some(StreamHasher::new("sha512")?),
    };
    let mut received: u64 = 0;
    let mut last_emit = Instant::now();
    let mut stream = resp.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        if opts.abort_flag.is_some_and(|f| f.load(Ordering::SeqCst)) {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err("Téléchargement annulé.".into());
        }
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                drop(file);
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return Err(e.to_string());
            }
        };
        received = received.saturating_add(chunk.len() as u64);
        if received > opts.max_bytes {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(format!(
                "Téléchargement interrompu : taille maximale dépassée (> {} octets).",
                opts.max_bytes
            ));
        }
        if let Err(e) = file.write_all(&chunk).await {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(e.to_string());
        }
        if let Some(ref mut h) = hasher {
            h.update(&chunk);
        }
        if let Some(cb) = on_progress.as_deref_mut()
            && (last_emit.elapsed() >= Duration::from_millis(120)
                || (total_bytes > 0 && received >= total_bytes))
        {
            last_emit = Instant::now();
            let percent = if total_bytes > 0 {
                ((received as f64 / total_bytes as f64) * 100.0)
                    .min(100.0)
                    .round() as u64
            } else {
                0
            };
            cb(received, total_bytes, percent);
        }
    }

    if let Err(e) = file.flush().await {
        drop(file);
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(e.to_string());
    }
    drop(file);

    if opts.check_content_length && total_bytes > 0 && received != total_bytes {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(format!(
            "Téléchargement tronqué ({} / {} octets reçus).",
            received, total_bytes
        ));
    }

    match (opts.verify, hasher) {
        (HashVerify::Hex { algo, expected }, Some(h)) => {
            let actual = h.finalize_hex();
            if !actual.eq_ignore_ascii_case(expected) {
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return Err(format!("Empreinte {} invalide", algo));
            }
        }
        (HashVerify::Sha512Base64(expected_b64), Some(h)) => {
            let actual_b64 = base64_encode(&h.finalize_bytes());
            if actual_b64 != expected_b64.trim() {
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return Err("Échec de vérification SHA-512 !".into());
            }
        }
        _ => {}
    }

    let tmp_clone = tmp_path.clone();
    let dst_clone = opts.dest.to_path_buf();
    let rename_res = tokio::task::spawn_blocking(move || rename_with_retry(&tmp_clone, &dst_clone))
        .await
        .map_err(|e| e.to_string())?;
    if let Err(e) = rename_res {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(e);
    }

    Ok((received, total_bytes))
}

pub async fn download_file_stream(
    app: &AppHandle,
    client: &Client,
    payload: &Value,
) -> Result<Value, String> {
    let url_str = payload
        .get("url")
        .and_then(|v| v.as_str())
        .ok_or("URL manquante")?;
    let dest = payload
        .get("destPath")
        .and_then(|v| v.as_str())
        .ok_or("destPath manquant")?;

    let parsed =
        assert_allowed_https_url(url_str, "download-file-stream", ALLOWED_DOWNLOAD_DOMAINS)?;
    let host = parsed.host_str().unwrap_or("");
    let expected_hash = payload
        .get("expectedHash")
        .or_else(|| payload.get("expectedSha256"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());

    if is_allowed_domain(host, MULTI_TENANT_DOMAINS) && expected_hash.is_none() {
        return Err(format!(
            "Empreinte cryptographique requise pour les téléchargements depuis un hôte multi-locataire ({}).",
            host
        ));
    }

    let safe_dest = assert_renderer_write_sandbox(dest, AccessMode::Write)?;
    let hash_algo = payload
        .get("hashAlgo")
        .and_then(|v| v.as_str())
        .unwrap_or("sha256");
    let max_bytes = payload
        .get("maxBytes")
        .and_then(|v| v.as_u64())
        .filter(|&n| n > 0)
        .map(|n| n.min(DEFAULT_MAX_DOWNLOAD_BYTES))
        .unwrap_or(DEFAULT_MAX_DOWNLOAD_BYTES);
    let progress_id = payload
        .get("progressId")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let _ = client;
    let mut on_prog = |received: u64, total_bytes: u64, percent: u64| {
        if !progress_id.is_empty() {
            let _ = app.emit(
                "download-progress",
                json!({
                    "progressId": progress_id,
                    "receivedBytes": received,
                    "totalBytes": total_bytes,
                    "percent": percent
                }),
            );
        }
    };
    let verify = match expected_hash.as_deref() {
        Some(exp) => HashVerify::Hex {
            algo: hash_algo,
            expected: exp,
        },
        None => HashVerify::None,
    };
    let (received, total_bytes) = stream_https_to_file(
        StreamDownloadOpts {
            url: url_str,
            dest: &safe_dest,
            allowed_domains: Some(ALLOWED_DOWNLOAD_DOMAINS),
            require_hash_on_multi_tenant: true,
            verify,
            max_bytes,
            check_content_length: true,
            abort_flag: None,
        },
        if progress_id.is_empty() {
            None
        } else {
            Some(&mut on_prog)
        },
    )
    .await?;

    if !progress_id.is_empty() {
        let _ = app.emit(
            "download-progress",
            json!({
                "progressId": progress_id,
                "receivedBytes": received,
                "totalBytes": if total_bytes > 0 { total_bytes } else { received },
                "percent": 100
            }),
        );
    }
    Ok(json!({ "success": true }))
}

/// Download all `.mrpack` `index.files` concurrently in Rust with path-confinement and SHA-1/SHA-512 verification.
pub async fn download_mrpack_files(
    app: &AppHandle,
    client: &Client,
    inst_dir: &str,
    files: Vec<Value>,
    blocked_roots: Vec<String>,
    progress_id: &str,
) -> Result<Value, String> {
    let safe_inst = assert_renderer_write_sandbox(inst_dir, AccessMode::Write)?;
    let blocked: Vec<String> = blocked_roots
        .into_iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();

    let queue: Vec<Value> = files
        .into_iter()
        .filter(|f| {
            f.get("env")
                .and_then(|e| e.get("client"))
                .and_then(|v| v.as_str())
                != Some("unsupported")
        })
        .collect();

    let total = queue.len();
    let done_count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let failed_count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(10));
    let blocked_arc = std::sync::Arc::new(blocked);

    let mut handles = Vec::with_capacity(total);
    for mod_file in queue {
        let sem_c = std::sync::Arc::clone(&sem);
        let app_c = app.clone();
        let client_c = client.clone();
        let inst_c = safe_inst.clone();
        let blocked_c = std::sync::Arc::clone(&blocked_arc);
        let done_c = std::sync::Arc::clone(&done_count);
        let failed_c = std::sync::Arc::clone(&failed_count);
        let pid = progress_id.to_string();

        handles.push(tokio::spawn(async move {
            let _permit = sem_c.acquire().await.ok();
            let rel_raw = mod_file
                .get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .replace('\\', "/");
            let rel_path = rel_raw.trim_start_matches('/');
            let top_seg = rel_path
                .split('/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();

            let mut ok = false;
            let is_safe_rel = !rel_path.is_empty()
                && !rel_path.split('/').any(|s| s == "..")
                && !blocked_c.iter().any(|b| b == &top_seg);

            if is_safe_rel {
                let dest_path = inst_c.join(rel_path);
                if dest_path.starts_with(&inst_c)
                    && dest_path != inst_c
                    && crate::sandbox::assert_renderer_write_sandbox(
                        &dest_path.to_string_lossy(),
                        crate::sandbox::AccessMode::Write,
                    )
                    .is_ok()
                {
                    if let Some(parent) = dest_path.parent() {
                        let _ = tokio::fs::create_dir_all(parent).await;
                    }
                    let (algo, expected_hash) = if let Some(s512) = mod_file
                        .pointer("/hashes/sha512")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                    {
                        ("sha512", Some(s512.to_ascii_lowercase()))
                    } else if let Some(s1) = mod_file
                        .pointer("/hashes/sha1")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                    {
                        ("sha1", Some(s1.to_ascii_lowercase()))
                    } else {
                        ("sha256", None)
                    };

                    let urls: Vec<String> = mod_file
                        .get("downloads")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|u| u.as_str())
                                .filter(|u| u.starts_with("https://") || u.starts_with("HTTPS://"))
                                .map(|s| s.to_string())
                                .collect()
                        })
                        .unwrap_or_default();

                    if let Some(exp) = expected_hash
                        && !urls.is_empty()
                    {
                        let dest_str = dest_path.to_string_lossy().to_string();
                        for url in urls {
                            let opts = json!({
                                "url": url,
                                "destPath": dest_str,
                                "expectedHash": exp,
                                "hashAlgo": algo
                            });
                            if let Ok(r) = download_file_stream(&app_c, &client_c, &opts).await
                                && r.get("success").and_then(|v| v.as_bool()) == Some(true)
                            {
                                ok = true;
                                break;
                            }
                        }
                    }
                }
            }

            if !ok {
                failed_c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            let done = done_c.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if !pid.is_empty() {
                let percent = if total > 0 {
                    ((done as u64 * 100) / (total as u64)).min(100)
                } else {
                    100
                };
                let _ = app_c.emit(
                    "download-progress",
                    json!({
                        "progressId": pid,
                        "done": done,
                        "total": total,
                        "percent": percent
                    }),
                );
            }
        }));
    }

    for h in handles {
        let _ = h.await;
    }

    let failed = failed_count.load(std::sync::atomic::Ordering::Relaxed);
    let done = done_count.load(std::sync::atomic::Ordering::Relaxed);
    Ok(json!({
        "success": failed == 0,
        "downloaded": done.saturating_sub(failed),
        "failed": failed,
        "total": total
    }))
}
