//! Modrinth and CurseForge HTTPS proxies, mod update checks, and batch downloads.

use reqwest::Client;
use serde_json::{Value, json};
use std::time::Duration;

pub async fn search_modrinth(_client: &Client, url: &str) -> Result<Value, String> {
    let full = if url.starts_with("http") {
        url.to_string()
    } else {
        format!("https://{}", url)
    };
    let parsed = match url::Url::parse(&full) {
        Ok(u) if u.scheme() == "https" && u.host_str() == Some("api.modrinth.com") => u,
        _ => return Ok(json!({ "success": false, "error": "Domaine Modrinth non autorisé" })),
    };
    let mut last_err = String::new();
    for attempt in 0..3u64 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(400 * attempt)).await;
        }
        let resp = match super::no_redirect_client()
            .get(parsed.clone())
            .header("Accept", "application/json")
            .timeout(Duration::from_secs(10))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                last_err = e.to_string();
                continue;
            }
        };
        let status = resp.status().as_u16();
        if resp.status().is_redirection() {
            return Ok(
                json!({ "success": false, "status": status, "error": "Redirection Modrinth bloquée" }),
            );
        }
        if (status == 429 || status >= 500) && attempt < 2 {
            last_err = format!("HTTP {}", status);
            continue;
        }
        let text = resp.text().await.map_err(|e| e.to_string())?;
        let data: Value = serde_json::from_str(&text).unwrap_or(Value::String(text));
        if status < 400 {
            return Ok(json!({ "success": true, "status": status, "data": data }));
        } else {
            return Ok(
                json!({ "success": false, "status": status, "error": format!("HTTP {}", status), "data": data }),
            );
        }
    }
    Err(last_err)
}

pub async fn fetch_curseforge(_client: &Client, payload: &Value) -> Result<Value, String> {
    let url_str = payload
        .get("url")
        .and_then(|v| v.as_str())
        .ok_or("URL manquante")?;
    let api_key = payload.get("apiKey").and_then(|v| v.as_str()).unwrap_or("");
    let parsed = match url::Url::parse(url_str) {
        Ok(u) if u.scheme() == "https" && u.host_str() == Some("api.curseforge.com") => u,
        _ => {
            return Ok(json!({
                "success": false,
                "error": "URL CurseForge non autorisée",
                "errorCode": "ERR_URL_REJECTED"
            }));
        }
    };
    let method = payload
        .get("method")
        .and_then(|v| v.as_str())
        .unwrap_or("GET")
        .to_ascii_uppercase();
    let no_redir = super::no_redirect_client();
    let body_val = payload.get("body").filter(|b| !b.is_null());
    let mut last_err = String::new();
    for attempt in 0..3u64 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(400 * attempt)).await;
        }
        let mut req = match method.as_str() {
            "GET" => no_redir.get(parsed.clone()),
            "POST" => no_redir.post(parsed.clone()),
            _ => {
                return Ok(json!({
                    "success": false,
                    "error": format!("Méthode HTTP non autorisée: {}", method)
                }));
            }
        };
        req = req
            .header("x-api-key", api_key.trim())
            .header("Accept", "application/json")
            .timeout(Duration::from_secs(20));
        if let Some(body) = body_val {
            if let Some(raw_str) = body.as_str() {
                req = req
                    .header("Content-Type", "application/json")
                    .body(raw_str.to_string());
            } else {
                req = req.json(body);
            }
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = e.to_string();
                continue;
            }
        };
        let status = resp.status().as_u16();
        if resp.status().is_redirection() {
            return Ok(json!({
                "success": false,
                "status": status,
                "error": "Redirection CurseForge bloquée (protection x-api-key)"
            }));
        }
        if (status == 429 || status >= 500) && attempt < 2 {
            last_err = format!("HTTP {}", status);
            continue;
        }
        let text = resp.text().await.map_err(|e| e.to_string())?;
        let data: Value = serde_json::from_str(&text).unwrap_or(Value::String(text));
        if status < 400 {
            return Ok(json!({ "success": true, "status": status, "data": data }));
        } else {
            return Ok(
                json!({ "success": false, "status": status, "error": format!("HTTP {}", status), "data": data }),
            );
        }
    }
    Err(last_err)
}

/// Hash all `.jar` mods in `mods_dir` (SHA-1) and query Modrinth batch update endpoints.
pub async fn check_mod_updates(
    mods_dir: &str,
    loaders: Vec<String>,
    game_version: &str,
    version_types: Vec<String>,
) -> Result<Value, String> {
    let dir = crate::sandbox::assert_read_sandbox_opts(mods_dir, true, false)?;
    let entries = tokio::task::spawn_blocking(
        move || -> Result<Vec<(String, std::path::PathBuf)>, String> {
            let mut jars = Vec::new();
            let rd = std::fs::read_dir(&dir).map_err(|e| e.to_string())?;
            for entry in rd.flatten() {
                let path = entry.path();
                if path.is_file()
                    && let Some(name) = entry.file_name().to_str()
                    && name.ends_with(".jar")
                {
                    jars.push((name.to_string(), path));
                }
            }
            Ok(jars)
        },
    )
    .await
    .map_err(|e| e.to_string())??;

    if entries.is_empty() {
        return Ok(json!({ "success": false, "errorCode": "ERR_NO_MODS" }));
    }

    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(8));
    let mut handles = Vec::with_capacity(entries.len());
    for (name, full_path) in entries {
        let permit_sem = std::sync::Arc::clone(&sem);
        handles.push(tokio::spawn(async move {
            let _permit = permit_sem.acquire().await.ok()?;
            tokio::task::spawn_blocking(move || {
                let sha1 = crate::crypto::hash_file(&full_path, "sha1").ok()?;
                let fp = compute_cf_murmur2(&full_path).ok();
                Some((sha1, fp, name))
            })
            .await
            .ok()
            .flatten()
        }));
    }

    let mut hashes_map = serde_json::Map::new();
    let mut fp_map = serde_json::Map::new();
    let mut hash_list = Vec::new();
    for h in handles {
        if let Ok(Some((hash, fp, name))) = h.await {
            hash_list.push(Value::String(hash.clone()));
            hashes_map.insert(hash, Value::String(name.clone()));
            if let Some(fp_val) = fp {
                fp_map.insert(name, json!(fp_val));
            }
        }
    }

    if hash_list.is_empty() {
        return Ok(json!({ "success": false, "errorCode": "ERR_NO_HASHES" }));
    }

    let client = super::no_redirect_client();
    let update_body = json!({
        "hashes": hash_list,
        "algorithm": "sha1",
        "loaders": loaders,
        "game_versions": [game_version],
        "version_types": version_types
    });
    let current_body = json!({
        "hashes": hash_list,
        "algorithm": "sha1"
    });

    let (update_res, current_res) = tokio::join!(
        client
            .post("https://api.modrinth.com/v2/version_files/update")
            .header("Accept", "application/json")
            .json(&update_body)
            .timeout(Duration::from_secs(30))
            .send(),
        client
            .post("https://api.modrinth.com/v2/version_files")
            .header("Accept", "application/json")
            .json(&current_body)
            .timeout(Duration::from_secs(30))
            .send()
    );

    let update_resp = update_res.map_err(|e| e.to_string())?;
    let status = update_resp.status().as_u16();
    if update_resp.status().is_redirection() {
        return Ok(
            json!({ "success": false, "status": status, "error": "Redirection Modrinth bloquée" }),
        );
    }
    if !update_resp.status().is_success() {
        return Ok(
            json!({ "success": false, "status": status, "error": format!("HTTP {}", status) }),
        );
    }

    let updates: Value = update_resp.json().await.map_err(|e| e.to_string())?;
    let current_versions: Value = match current_res {
        Ok(r) if r.status().is_success() => r
            .json()
            .await
            .unwrap_or_else(|_| Value::Object(serde_json::Map::new())),
        _ => Value::Object(serde_json::Map::new()),
    };

    Ok(json!({
        "success": true,
        "status": status,
        "hashes": Value::Object(hashes_map),
        "fingerprints": Value::Object(fp_map),
        "updates": updates,
        "currentVersions": current_versions
    }))
}

/// Compute CurseForge's whitespace-stripped MurmurHash2 (seed = 1) for a `.jar` file.
/// Uses a single-pass buffered read for typical mod JARs (<= 32 MiB) and falls back to O(1)-memory streaming for larger files.
pub fn compute_cf_murmur2(path: &std::path::Path) -> Result<u32, String> {
    use std::io::{Read, Seek, SeekFrom};
    const SINGLE_PASS_LIMIT: u64 = 32 * 1024 * 1024;
    const M: u32 = 0x5bd1e995;
    const R: u32 = 24;

    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let file_len = file.metadata().map(|m| m.len()).unwrap_or(u64::MAX);
    if file_len <= SINGLE_PASS_LIMIT {
        let mut raw = Vec::with_capacity(file_len as usize);
        file.read_to_end(&mut raw).map_err(|e| e.to_string())?;
        raw.retain(|&b| !matches!(b, 0x09 | 0x0a | 0x0d | 0x20));
        let len = u32::try_from(raw.len())
            .map_err(|_| "Fichier trop volumineux pour le calcul MurmurHash2.".to_string())?;
        let mut h: u32 = 1 ^ len;
        let (chunks, rem) = raw.as_chunks::<4>();
        for &chunk in chunks {
            let mut k = u32::from_le_bytes(chunk);
            k = k.wrapping_mul(M);
            k ^= k >> R;
            k = k.wrapping_mul(M);
            h = h.wrapping_mul(M);
            h ^= k;
        }
        if rem.len() >= 3 {
            h ^= (rem[2] as u32) << 16;
        }
        if rem.len() >= 2 {
            h ^= (rem[1] as u32) << 8;
        }
        if !rem.is_empty() {
            h ^= rem[0] as u32;
            h = h.wrapping_mul(M);
        }
        h ^= h >> 13;
        h = h.wrapping_mul(M);
        h ^= h >> 15;
        return Ok(h);
    }

    let mut buf = [0u8; 64 * 1024];

    // Pass 1: count non-whitespace bytes so the MurmurHash2 seed (`1 ^ len`) is exact without buffering huge files.
    let mut normalized_len: u64 = 0;
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        normalized_len += buf[..n]
            .iter()
            .filter(|&&b| !matches!(b, 0x09 | 0x0a | 0x0d | 0x20))
            .count() as u64;
    }
    let len = u32::try_from(normalized_len)
        .map_err(|_| "Fichier trop volumineux pour le calcul MurmurHash2.".to_string())?;

    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;

    let mut h: u32 = 1 ^ len;
    let mut rem = [0u8; 4];
    let mut rem_len = 0usize;

    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if matches!(b, 0x09 | 0x0a | 0x0d | 0x20) {
                continue;
            }
            rem[rem_len] = b;
            rem_len += 1;
            if rem_len == 4 {
                let mut k = u32::from_le_bytes(rem);
                k = k.wrapping_mul(M);
                k ^= k >> R;
                k = k.wrapping_mul(M);
                h = h.wrapping_mul(M);
                h ^= k;
                rem_len = 0;
            }
        }
    }

    if rem_len >= 3 {
        h ^= (rem[2] as u32) << 16;
    }
    if rem_len >= 2 {
        h ^= (rem[1] as u32) << 8;
    }
    if rem_len > 0 {
        h ^= rem[0] as u32;
        h = h.wrapping_mul(M);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^= h >> 15;
    Ok(h)
}

fn sanitize_cf_filename(raw: &str, fallback_id: u64) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric()
                || matches!(c, '.' | '-' | '_' | '+' | '[' | ']' | '(' | ')' | ' ')
            {
                c
            } else {
                '_'
            }
        })
        .take(200)
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return format!("file_{}.jar", fallback_id);
    }
    cleaned
}

fn determine_cf_target_folder(file_name: &str, class_id: Option<u64>) -> &'static str {
    match class_id {
        Some(6552) => return "shaderpacks",
        Some(12) => return "resourcepacks",
        Some(6) => return "mods",
        _ => {}
    }
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".jar") {
        return "mods";
    }
    if lower.ends_with(".zip") {
        const SHADER_HINTS: &[&str] = &[
            "shader",
            "bsl",
            "complementary",
            "solas",
            "makeup",
            "chocapic",
            "sildur",
            "astralex",
            "kappa",
            "vanilla",
            "nostalgia",
            "rethinking",
        ];
        if SHADER_HINTS.iter().any(|h| lower.contains(h)) {
            return "shaderpacks";
        }
        return "resourcepacks";
    }
    "mods"
}

fn cf_cdn_urls(file_id: u64, file_name: &str) -> Vec<String> {
    if file_id == 0 || file_name.is_empty() {
        return Vec::new();
    }
    let p1 = file_id / 1000;
    let p2 = file_id % 1000;
    let enc_name: String = url::form_urlencoded::byte_serialize(file_name.as_bytes()).collect();
    let enc_name = enc_name.replace('+', "%20");
    let mut urls = vec![
        format!("https://edge.forgecdn.net/files/{}/{}/{}", p1, p2, enc_name),
        format!(
            "https://mediafilez.forgecdn.net/files/{}/{}/{}",
            p1, p2, enc_name
        ),
    ];
    if p2 < 100 {
        let p2_pad = format!("{:03}", p2);
        urls.push(format!(
            "https://edge.forgecdn.net/files/{}/{}/{}",
            p1, p2_pad, enc_name
        ));
        urls.push(format!(
            "https://mediafilez.forgecdn.net/files/{}/{}/{}",
            p1, p2_pad, enc_name
        ));
    }
    urls
}

fn norm_alnum(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

async fn cf_modrinth_fallback(
    app: &tauri::AppHandle,
    client: &Client,
    proj_id: u64,
    mc_version: &str,
    loader_type: &str,
    target_dir: &std::path::Path,
    api_key: &str,
) -> bool {
    let proj_res = fetch_curseforge(
        client,
        &json!({
            "url": format!("https://api.curseforge.com/v1/mods/{}", proj_id),
            "apiKey": api_key
        }),
    )
    .await;
    let proj_name = proj_res
        .ok()
        .and_then(|v| {
            v.pointer("/data/data/name")
                .and_then(|s| s.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();
    if proj_name.is_empty() {
        return false;
    }

    let facets = json!([["project_type:mod"], [format!("versions:{}", mc_version)]]).to_string();
    let Ok(search_url) = url::Url::parse_with_params(
        "https://api.modrinth.com/v2/search",
        &[
            ("query", proj_name.as_str()),
            ("facets", facets.as_str()),
            ("index", "relevance"),
            ("limit", "10"),
        ],
    ) else {
        return false;
    };
    let Ok(search_res) = search_modrinth(client, search_url.as_str()).await else {
        return false;
    };
    let hits = search_res
        .pointer("/data/hits")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let loader = match loader_type {
        "fabric" | "forge" | "neoforge" | "quilt" => loader_type,
        _ => "",
    };
    let norm_target = norm_alnum(&proj_name);
    if norm_target.is_empty() {
        return false;
    }

    let no_redir = super::no_redirect_client();
    for hit in hits {
        let title = hit.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let slug = hit.get("slug").and_then(|v| v.as_str()).unwrap_or("");
        if norm_alnum(title) != norm_target && norm_alnum(slug) != norm_target {
            continue;
        }
        let Some(mr_id) = hit.get("project_id").and_then(|v| v.as_str()) else {
            continue;
        };
        let gv_param = json!([mc_version]).to_string();
        let mut params = vec![("game_versions", gv_param)];
        if !loader.is_empty() {
            params.push(("loaders", json!([loader]).to_string()));
        }
        let Ok(ver_url) = url::Url::parse_with_params(
            &format!("https://api.modrinth.com/v2/project/{}/version", mr_id),
            &params,
        ) else {
            continue;
        };
        let Ok(resp) = no_redir
            .get(ver_url)
            .header("Accept", "application/json")
            .timeout(Duration::from_secs(30))
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(versions) = resp.json::<Value>().await else {
            continue;
        };
        let Some(files) = versions
            .as_array()
            .and_then(|a| a.first())
            .and_then(|v| v.get("files"))
            .and_then(|f| f.as_array())
        else {
            continue;
        };
        let Some(mod_file) = files
            .iter()
            .find(|f| f.get("primary").and_then(|p| p.as_bool()) == Some(true))
            .or_else(|| files.first())
        else {
            continue;
        };
        let Some(dl_url) = mod_file
            .get("url")
            .and_then(|v| v.as_str())
            .filter(|u| u.starts_with("https://") || u.starts_with("HTTPS://"))
        else {
            continue;
        };
        let (algo, expected) = if let Some(s512) = mod_file
            .pointer("/hashes/sha512")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            ("sha512", s512.to_ascii_lowercase())
        } else if let Some(s1) = mod_file
            .pointer("/hashes/sha1")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            ("sha1", s1.to_ascii_lowercase())
        } else {
            continue;
        };
        let fallback_name = format!("{}.jar", if slug.is_empty() { mr_id } else { slug });
        let raw_fn = mod_file
            .get("filename")
            .and_then(|v| v.as_str())
            .unwrap_or(&fallback_name);
        let safe_fn = sanitize_cf_filename(raw_fn, proj_id);
        let dest_str = target_dir.join(safe_fn).to_string_lossy().to_string();
        if let Ok(r) = super::download::download_file_stream(
            app,
            client,
            &json!({
                "url": dl_url,
                "destPath": dest_str,
                "expectedHash": expected,
                "hashAlgo": algo
            }),
        )
        .await
            && r.get("success").and_then(|v| v.as_bool()) == Some(true)
        {
            return true;
        }
    }
    false
}

/// Download all CurseForge modpack files concurrently in Rust with batch metadata, CDN fallbacks, and Modrinth fallback.
#[allow(clippy::too_many_arguments)]
pub async fn download_curseforge_files(
    app: &tauri::AppHandle,
    client: &Client,
    inst_dir: &str,
    files: Vec<Value>,
    api_key: &str,
    mc_version: &str,
    loader_type: &str,
    progress_id: &str,
) -> Result<Value, String> {
    use crate::sandbox::{AccessMode, assert_renderer_write_sandbox};
    use tauri::Emitter;

    let safe_inst = assert_renderer_write_sandbox(inst_dir, AccessMode::Write)?;
    let mods_dir = safe_inst.join("mods");
    let shaders_dir = safe_inst.join("shaderpacks");
    let resource_dir = safe_inst.join("resourcepacks");
    for d in [&mods_dir, &shaders_dir, &resource_dir] {
        tokio::fs::create_dir_all(d)
            .await
            .map_err(|e| e.to_string())?;
    }

    let mut file_ids: Vec<u64> = files
        .iter()
        .filter_map(|f| f.get("fileID").and_then(|v| v.as_u64()))
        .filter(|&id| id > 0)
        .collect();
    file_ids.sort_unstable();
    file_ids.dedup();

    let mut mod_ids: Vec<u64> = files
        .iter()
        .filter_map(|f| f.get("projectID").and_then(|v| v.as_u64()))
        .filter(|&id| id > 0)
        .collect();
    mod_ids.sort_unstable();
    mod_ids.dedup();

    let mut file_meta_map: std::collections::HashMap<u64, Value> = std::collections::HashMap::new();
    for chunk in file_ids.chunks(100) {
        if let Ok(res) = fetch_curseforge(
            client,
            &json!({
                "url": "https://api.curseforge.com/v1/mods/files",
                "apiKey": api_key,
                "method": "POST",
                "body": { "fileIds": chunk }
            }),
        )
        .await
            && let Some(items) = res.pointer("/data/data").and_then(|v| v.as_array())
        {
            for item in items {
                if let Some(id) = item.get("id").and_then(|v| v.as_u64()) {
                    file_meta_map.insert(id, item.clone());
                }
            }
        }
    }

    let mut class_map: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
    for chunk in mod_ids.chunks(100) {
        if let Ok(res) = fetch_curseforge(
            client,
            &json!({
                "url": "https://api.curseforge.com/v1/mods",
                "apiKey": api_key,
                "method": "POST",
                "body": { "modIds": chunk }
            }),
        )
        .await
            && let Some(items) = res.pointer("/data/data").and_then(|v| v.as_array())
        {
            for item in items {
                if let (Some(id), Some(cid)) = (
                    item.get("id").and_then(|v| v.as_u64()),
                    item.get("classId").and_then(|v| v.as_u64()),
                ) {
                    class_map.insert(id, cid);
                }
            }
        }
    }

    let total = files.len();
    let done_count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let failed_count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(4));
    let meta_arc = std::sync::Arc::new(file_meta_map);
    let class_arc = std::sync::Arc::new(class_map);

    let mut handles = Vec::with_capacity(total);
    for file_info in files {
        let sem_c = std::sync::Arc::clone(&sem);
        let app_c = app.clone();
        let client_c = client.clone();
        let meta_c = std::sync::Arc::clone(&meta_arc);
        let class_c = std::sync::Arc::clone(&class_arc);
        let mods_c = mods_dir.clone();
        let shaders_c = shaders_dir.clone();
        let res_c = resource_dir.clone();
        let api_c = api_key.to_string();
        let mc_c = mc_version.to_string();
        let loader_c = loader_type.to_string();
        let pid = progress_id.to_string();
        let done_c = std::sync::Arc::clone(&done_count);
        let failed_c = std::sync::Arc::clone(&failed_count);

        handles.push(tokio::spawn(async move {
            let _permit = sem_c.acquire().await.ok();
            let proj_id = file_info
                .get("projectID")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let file_id = file_info
                .get("fileID")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);

            let mut safe_name = String::new();
            let mut downloaded = false;

            if proj_id > 0 && file_id > 0 {
                let mut file_data = meta_c.get(&file_id).cloned();
                if file_data.is_none()
                    && let Ok(single) = fetch_curseforge(
                        &client_c,
                        &json!({
                            "url": format!("https://api.curseforge.com/v1/mods/{}/files/{}", proj_id, file_id),
                            "apiKey": api_c
                        }),
                    )
                    .await
                {
                    file_data = single.pointer("/data/data").cloned();
                }

                let raw_name = file_data
                    .as_ref()
                    .and_then(|d| d.get("fileName"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                safe_name = sanitize_cf_filename(raw_name, file_id);
                let target_folder =
                    determine_cf_target_folder(&safe_name, class_c.get(&proj_id).copied());
                let target_dir = match target_folder {
                    "shaderpacks" => &shaders_c,
                    "resourcepacks" => &res_c,
                    _ => &mods_c,
                };
                let final_path = target_dir.join(&safe_name).to_string_lossy().to_string();

                let mut candidate_urls: Vec<String> = Vec::new();
                if let Some(dl) = file_data
                    .as_ref()
                    .and_then(|d| d.get("downloadUrl"))
                    .and_then(|v| v.as_str())
                    .filter(|u| u.starts_with("https://") || u.starts_with("HTTPS://"))
                {
                    candidate_urls.push(dl.to_string());
                }
                for u in cf_cdn_urls(file_id, raw_name) {
                    if !candidate_urls.contains(&u) {
                        candidate_urls.push(u);
                    }
                }
                if candidate_urls.is_empty()
                    && let Ok(dl_res) = fetch_curseforge(
                        &client_c,
                        &json!({
                            "url": format!("https://api.curseforge.com/v1/mods/{}/files/{}/download-url", proj_id, file_id),
                            "apiKey": api_c
                        }),
                    )
                    .await
                    && let Some(u) = dl_res
                        .pointer("/data/data")
                        .and_then(|v| v.as_str())
                        .filter(|u| u.starts_with("https://") || u.starts_with("HTTPS://"))
                {
                    candidate_urls.push(u.to_string());
                }

                let expected_sha1 = file_data
                    .as_ref()
                    .and_then(|d| d.get("hashes"))
                    .and_then(|h| h.as_array())
                    .and_then(|arr| {
                        arr.iter()
                            .find(|h| h.get("algo").and_then(|a| a.as_u64()) == Some(1))
                    })
                    .and_then(|h| h.get("value"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_ascii_lowercase());

                for url in candidate_urls {
                    let opts = json!({
                        "url": url,
                        "destPath": final_path,
                        "expectedHash": expected_sha1,
                        "hashAlgo": if expected_sha1.is_some() { Some("sha1") } else { None::<&str> }
                    });
                    if let Ok(r) = super::download::download_file_stream(&app_c, &client_c, &opts).await
                        && r.get("success").and_then(|v| v.as_bool()) == Some(true)
                    {
                        downloaded = true;
                        break;
                    }
                }

                if !downloaded {
                    downloaded = cf_modrinth_fallback(
                        &app_c,
                        &client_c,
                        proj_id,
                        &mc_c,
                        &loader_c,
                        target_dir,
                        &api_c,
                    )
                    .await;
                }
            }

            if !downloaded {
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
                        "percent": percent,
                        "fileName": safe_name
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
