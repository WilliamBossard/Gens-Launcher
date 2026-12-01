//! Modrinth, CurseForge, and Mojang profile/skin HTTPS proxies.

use crate::encoding::{base64_decode, base64_encode};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{json, Value};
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
    let resp = super::no_redirect_client()
        .get(parsed)
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    if resp.status().is_redirection() {
        return Ok(json!({ "success": false, "status": status, "error": "Redirection Modrinth bloquée" }));
    }
    let text = resp.text().await.map_err(|e| e.to_string())?;
    let data: Value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    if status < 400 {
        Ok(json!({ "success": true, "status": status, "data": data }))
    } else {
        Ok(json!({ "success": false, "status": status, "error": format!("HTTP {}", status), "data": data }))
    }
}

pub async fn fetch_curseforge(_client: &Client, payload: &Value) -> Result<Value, String> {
    let url_str = payload
        .get("url")
        .and_then(|v| v.as_str())
        .ok_or("URL manquante")?;
    let api_key = payload
        .get("apiKey")
        .and_then(|v| v.as_str())
        .unwrap_or("");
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
    let mut req = match method.as_str() {
        "GET" => no_redir.get(parsed),
        "POST" => no_redir.post(parsed),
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
    if let Some(body) = payload.get("body")
        && !body.is_null()
    {
        if let Some(raw_str) = body.as_str() {
            req = req
                .header("Content-Type", "application/json")
                .body(raw_str.to_string());
        } else {
            req = req.json(body);
        }
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    if resp.status().is_redirection() {
        return Ok(json!({
            "success": false,
            "status": status,
            "error": "Redirection CurseForge bloquée (protection x-api-key)"
        }));
    }
    let text = resp.text().await.map_err(|e| e.to_string())?;
    let data: Value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    if status < 400 {
        Ok(json!({ "success": true, "status": status, "data": data }))
    } else {
        Ok(json!({ "success": false, "status": status, "error": format!("HTTP {}", status), "data": data }))
    }
}

pub async fn fetch_mojang_raw_skin(client: &Client, payload: &Value) -> Result<Value, String> {
    let name = payload.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let mut active_uuid = payload
        .get("uuid")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    // 1. Resolve username -> official Mojang UUID when no UUID is provided (e.g. offline/crack accounts)
    if active_uuid.is_empty() && !name.is_empty() {
        if name.len() > 16 || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Ok(json!({ "success": false, "error": "Nom de joueur invalide" }));
        }
        let lookup_url = format!("https://api.mojang.com/users/profiles/minecraft/{}", name);
        if let Ok(resp) = client
            .get(&lookup_url)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            && resp.status().is_success()
            && let Ok(data) = resp.json::<Value>().await
            && let Some(id) = data.get("id").and_then(|v| v.as_str())
        {
            active_uuid = id.to_string();
        }
    }

    if !(32..=36).contains(&active_uuid.len())
        || !active_uuid
            .chars()
            .all(|c| c.is_ascii_hexdigit() || c == '-')
    {
        return Ok(json!({ "success": false, "error": "No valid UUID found" }));
    }

    // 2. Fetch public Mojang sessionserver profile & decode base64 textures
    let profile_url = format!(
        "https://sessionserver.mojang.com/session/minecraft/profile/{}",
        active_uuid
    );
    let profile_resp = client
        .get(&profile_url)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !profile_resp.status().is_success() {
        return Ok(json!({ "success": false, "error": "Profile fetch failed" }));
    }
    let profile: Value = profile_resp.json().await.map_err(|e| e.to_string())?;
    let Some(encoded) = profile
        .get("properties")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter()
                .find(|p| p.get("name").and_then(|v| v.as_str()) == Some("textures"))
        })
        .and_then(|p| p.get("value").and_then(|v| v.as_str()))
    else {
        return Ok(json!({ "success": false, "error": "No textures property" }));
    };

    let decoded = base64_decode(encoded)?;
    let tex_doc: Value = serde_json::from_slice(&decoded).map_err(|e| e.to_string())?;
    let Some(raw_skin_url) = tex_doc.pointer("/textures/SKIN/url").and_then(|v| v.as_str()) else {
        return Ok(json!({ "success": false, "error": "No skin URL" }));
    };

    let https_skin_url = raw_skin_url.replacen("http://", "https://", 1);
    let parsed_url = match url::Url::parse(&https_skin_url) {
        Ok(u)
            if u.scheme() == "https"
                && u.host_str().is_some_and(|h| {
                    h.ends_with(".minecraft.net") || h.ends_with(".mojang.com")
                }) =>
        {
            u
        }
        _ => return Ok(json!({ "success": false, "error": "Domaine de skin non autorisé" })),
    };

    // 3. Download raw PNG skin (max 2 MiB, streamed cap, no redirects)
    const MAX_SKIN_BYTES: usize = 2 * 1024 * 1024;
    let skin_resp = super::no_redirect_client()
        .get(parsed_url)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if skin_resp.status().is_redirection() {
        return Ok(json!({ "success": false, "error": "Redirection de skin bloquée" }));
    }
    if !skin_resp.status().is_success() {
        return Ok(json!({ "success": false, "error": "Failed to download skin image" }));
    }
    if skin_resp.content_length().unwrap_or(0) > MAX_SKIN_BYTES as u64 {
        return Ok(json!({ "success": false, "error": "Image skin trop volumineuse (max 2 Mo)" }));
    }
    let mut bytes = Vec::new();
    let mut stream = skin_resp.bytes_stream();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| e.to_string())?;
        if bytes.len().saturating_add(chunk.len()) > MAX_SKIN_BYTES {
            return Ok(json!({ "success": false, "error": "Image skin trop volumineuse (max 2 Mo)" }));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(json!({ "success": true, "data": base64_encode(&bytes) }))
}

fn to_https_url(url: Option<&str>) -> Value {
    match url.filter(|s| !s.is_empty()) {
        Some(u) => Value::String(u.replacen("http://", "https://", 1)),
        None => Value::Null,
    }
}

pub async fn fetch_mojang_profile(client: &Client, payload: &Value) -> Result<Value, String> {
    let token = payload.get("token").and_then(|v| v.as_str()).unwrap_or("");
    let uuid = payload.get("uuid").and_then(|v| v.as_str()).unwrap_or("");
    let mut last_err: Option<String> = None;

    // 1. Authenticated Mojang Services endpoint (returns active skin & cape)
    if !token.is_empty()
        && token.len() <= 8192
        && !token.contains('\r')
        && !token.contains('\n')
        && !token.contains('\0')
    {
        match client
            .get("https://api.minecraftservices.com/minecraft/profile")
            .bearer_auth(token)
            .timeout(Duration::from_secs(15))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(profile) = resp.json::<Value>().await {
                    let active_skin = profile
                        .get("skins")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| {
                            arr.iter()
                                .find(|s| s.get("state").and_then(|v| v.as_str()) == Some("ACTIVE"))
                        })
                        .and_then(|s| s.get("url").and_then(|v| v.as_str()));
                    let active_cape = profile
                        .get("capes")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| {
                            arr.iter()
                                .find(|c| c.get("state").and_then(|v| v.as_str()) == Some("ACTIVE"))
                        })
                        .and_then(|c| c.get("url").and_then(|v| v.as_str()));
                    if active_skin.is_some() {
                        return Ok(json!({
                            "success": true,
                            "profile": profile,
                            "data": {
                                "skinUrl": to_https_url(active_skin),
                                "capeUrl": to_https_url(active_cape)
                            }
                        }));
                    }
                }
            }
            Ok(resp) => {
                last_err = Some(format!("HTTP {}", resp.status()));
            }
            Err(e) => {
                last_err = Some(e.to_string());
            }
        }
    }

    // 2. Fallback to public Mojang sessionserver by UUID (works even if MC token expired)
    if (32..=36).contains(&uuid.len()) && uuid.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        let url = format!(
            "https://sessionserver.mojang.com/session/minecraft/profile/{}",
            uuid
        );
        let resp = client
            .get(&url)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Ok(json!({
                "success": false,
                "error": format!("profile not found: {}", resp.status().as_u16())
            }));
        }
        let profile: Value = resp.json().await.map_err(|e| e.to_string())?;
        let encoded = profile
            .get("properties")
            .and_then(|v| v.as_array())
            .and_then(|arr| {
                arr.iter()
                    .find(|p| p.get("name").and_then(|v| v.as_str()) == Some("textures"))
            })
            .and_then(|p| p.get("value").and_then(|v| v.as_str()));

        let Some(b64) = encoded else {
            return Ok(json!({ "success": false, "error": "no textures" }));
        };
        let decoded = base64_decode(b64)?;
        let tex_doc: Value = serde_json::from_slice(&decoded).map_err(|e| e.to_string())?;
        let skin_url = tex_doc.pointer("/textures/SKIN/url").and_then(|v| v.as_str());
        let cape_url = tex_doc.pointer("/textures/CAPE/url").and_then(|v| v.as_str());
        return Ok(json!({
            "success": true,
            "data": {
                "skinUrl": to_https_url(skin_url),
                "capeUrl": to_https_url(cape_url)
            }
        }));
    }

    Ok(json!({
        "success": false,
        "error": last_err.unwrap_or_else(|| "No valid profile found".into())
    }))
}

pub async fn upload_mojang_skin(client: &Client, payload: &Value) -> Result<Value, String> {
    let token = payload
        .get("accessToken")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if token.is_empty()
        || token.len() > 8192
        || token.contains('\r')
        || token.contains('\n')
        || token.contains('\0')
    {
        return Ok(json!({ "success": false, "error": "Jeton d'accès invalide." }));
    }
    let variant = match payload.get("variant").and_then(|v| v.as_str()) {
        Some("slim") => "slim",
        _ => "classic",
    };
    let png_bytes: Vec<u8> = if let Some(s) = payload.get("skinData").and_then(|v| v.as_str()) {
        base64_decode(s.split(',').next_back().unwrap_or(s))?
    } else if let Some(arr) = payload.get("skinData").and_then(|v| v.as_array()) {
        arr.iter()
            .filter_map(|x| x.as_u64().map(|n| n as u8))
            .collect()
    } else if let Some(b64) = payload
        .pointer("/skinData/__bytes_b64")
        .and_then(|v| v.as_str())
    {
        base64_decode(b64)?
    } else {
        return Ok(json!({ "success": false, "error": "skinData invalide" }));
    };

    const MAX_SKIN_UPLOAD_BYTES: usize = 2 * 1024 * 1024;
    if png_bytes.len() < 8 || png_bytes.len() > MAX_SKIN_UPLOAD_BYTES {
        return Ok(json!({ "success": false, "error": "Taille du fichier skin invalide (max 2 Mo)." }));
    }
    if &png_bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return Ok(json!({ "success": false, "error": "Format invalide : le skin doit être un fichier PNG." }));
    }

    let boundary = "----GensLauncherSkinBoundary7MA4YWxkTrZu0gW";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{}\r\nContent-Disposition: form-data; name=\"variant\"\r\n\r\n{}\r\n",
            boundary, variant
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\nContent-Type: image/png\r\n\r\n",
            boundary
        )
        .as_bytes(),
    );
    body.extend_from_slice(&png_bytes);
    body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());

    let _ = client;
    let resp = super::no_redirect_client()
        .post("https://api.minecraftservices.com/minecraft/profile/skins")
        .bearer_auth(token)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={}", boundary),
        )
        .timeout(Duration::from_secs(20))
        .body(body)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let status = resp.status().as_u16();
    if resp.status().is_redirection() {
        return Ok(json!({ "success": false, "status": status, "error": "Redirection upload skin bloquée" }));
    }
    if resp.status().is_success() {
        Ok(json!({ "success": true, "status": status }))
    } else {
        let err_text = resp.text().await.unwrap_or_default();
        Ok(json!({
            "success": false,
            "status": status,
            "error": format!("Erreur HTTP {}: {}", status, err_text)
        }))
    }
}

