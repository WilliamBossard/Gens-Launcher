//! Microsoft OAuth device-code / browser login, Xbox Live -> XSTS -> Minecraft token exchange,
//! refresh flow, and encrypted MSA cache management.

use crate::crypto::{decrypt_string, encrypt_string};
use crate::encoding::hex_encode;
use crate::sandbox::{safe_data_dir, write_atomic};
use reqwest::Client;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

const MS_CLIENT_ID: &str = "00000000441cc96b"; // Nintendo Switch Microsoft App ID (1:1 parity with gens-core/components/auth.js)
const MS_SCOPE: &str = "service::user.auth.xboxlive.com::MBI_SSL";

static AUTH_RUNNING: AtomicBool = AtomicBool::new(false);

fn ms_auth_cancel_notify() -> &'static tokio::sync::Notify {
    static NOTIFY: OnceLock<tokio::sync::Notify> = OnceLock::new();
    NOTIFY.get_or_init(tokio::sync::Notify::new)
}

pub fn notify_ms_auth_cancel() {
    ms_auth_cancel_notify().notify_waiters();
}

struct AuthRunningGuard;
impl Drop for AuthRunningGuard {
    fn drop(&mut self) {
        AUTH_RUNNING.store(false, Ordering::SeqCst);
    }
}

fn refresh_locks() -> &'static Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>> {
    static LOCKS: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = map.lock()
        && guard.len() > 32
    {
        guard.retain(|_, v| Arc::strong_count(v) > 1);
    }
    map
}

fn is_valid_session_label(label: &str) -> bool {
    let Some(rest) = label.strip_prefix("gens-") else {
        return false;
    };
    rest.len() == 36 && rest.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}
fn gen_uuid_v4() -> String {
    let mut b = [0u8; 16];
    rand::fill(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex_encode(&b);
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

async fn exchange_ms_token_for_mc(
    client: &Client,
    ms_access_token: &str,
) -> Result<(String, String, String, u64), String> {
    let rps_ticket = if ms_access_token.starts_with("t=") || ms_access_token.starts_with("d=") {
        ms_access_token.to_string()
    } else {
        format!("t={}", ms_access_token)
    };
    let xbl_resp = client
        .post("https://user.auth.xboxlive.com/user/authenticate")
        .header("Accept", "application/json")
        .header("x-xbl-contract-version", "1")
        .json(&json!({
            "Properties": { "AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": rps_ticket },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !xbl_resp.status().is_success() {
        return Err(format!(
            "Échec authentification Xbox Live: HTTP {}",
            xbl_resp.status().as_u16()
        ));
    }
    let xbl: Value = xbl_resp.json().await.map_err(|e| e.to_string())?;
    let xbl_tok = xbl
        .get("Token")
        .and_then(|v| v.as_str())
        .ok_or("XBL Token manquant")?;
    let uhs = xbl
        .pointer("/DisplayClaims/xui/0/uhs")
        .and_then(|v| v.as_str())
        .ok_or("UHS manquant")?;

    let xsts_resp = client
        .post("https://xsts.auth.xboxlive.com/xsts/authorize")
        .header("Accept", "application/json")
        .header("x-xbl-contract-version", "1")
        .json(&json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl_tok] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if xsts_resp.status().as_u16() == 401 {
        if let Ok(err_json) = xsts_resp.json::<Value>().await {
            match err_json.get("XErr").and_then(|v| v.as_u64()) {
                Some(2148916233) => {
                    return Err("Le compte Microsoft ne possède pas de compte Xbox Live.".into());
                }
                Some(2148916235) => {
                    return Err("Le compte Xbox Live est bloqué dans une région où il n'est pas disponible.".into());
                }
                Some(2148916238) => {
                    return Err(
                        "Le compte est un compte enfant. Vous devez l'ajouter à une famille."
                            .into(),
                    );
                }
                _ => {}
            }
        }
        return Err("Échec authentification XSTS (HTTP 401)".into());
    }
    if !xsts_resp.status().is_success() {
        return Err(format!(
            "Échec authentification XSTS: HTTP {}",
            xsts_resp.status().as_u16()
        ));
    }
    let xsts: Value = xsts_resp.json().await.map_err(|e| e.to_string())?;
    let xsts_tok = xsts
        .get("Token")
        .and_then(|v| v.as_str())
        .ok_or("XSTS Token manquant")?;
    let effective_uhs = xsts
        .pointer("/DisplayClaims/xui/0/uhs")
        .and_then(|v| v.as_str())
        .unwrap_or(uhs);

    let mc_resp = client
        .post("https://api.minecraftservices.com/authentication/login_with_xbox")
        .json(&json!({ "identityToken": format!("XBL3.0 x={};{}", effective_uhs, xsts_tok) }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !mc_resp.status().is_success() {
        return Err(format!(
            "Échec authentification Minecraft (login_with_xbox): HTTP {}",
            mc_resp.status().as_u16()
        ));
    }
    let mc: Value = mc_resp.json().await.map_err(|e| e.to_string())?;
    let mc_token = mc
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or("MC access_token manquant")?
        .to_string();
    let expires_in = mc
        .get("expires_in")
        .and_then(|v| v.as_u64())
        .unwrap_or(86400);

    let profile_resp = client
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(&mc_token)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !profile_resp.status().is_success() {
        return Err(
            "Failed to get Minecraft profile (Vous ne possédez peut-être pas le jeu).".into(),
        );
    }
    let profile: Value = profile_resp.json().await.map_err(|e| e.to_string())?;
    let name = profile
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or("Profil Minecraft introuvable")?
        .to_string();
    let uuid = profile
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or("UUID Minecraft introuvable")?
        .to_string();
    Ok((mc_token, name, uuid, expires_in))
}

pub async fn login_microsoft(
    app: &AppHandle,
    client: &Client,
    cancel_flag: &AtomicBool,
) -> Result<Value, String> {
    if AUTH_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(json!({
            "success": false,
            "error": "Une connexion Microsoft est déjà en cours.",
            "errorCode": "ERR_AUTH_RUNNING"
        }));
    }
    let _auth_guard = AuthRunningGuard;
    cancel_flag.store(false, Ordering::SeqCst);
    let dc_http = client
        .post("https://login.live.com/oauth20_connect.srf")
        .form(&[
            ("client_id", MS_CLIENT_ID),
            ("scope", MS_SCOPE),
            ("response_type", "device_code"),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !dc_http.status().is_success() {
        return Err(format!(
            "Échec obtention du code Microsoft: HTTP {}",
            dc_http.status().as_u16()
        ));
    }
    let dc_resp: Value = dc_http.json().await.map_err(|e| e.to_string())?;

    let user_code = dc_resp
        .get("user_code")
        .and_then(|v| v.as_str())
        .ok_or("user_code manquant")?
        .to_string();
    let device_code = dc_resp
        .get("device_code")
        .and_then(|v| v.as_str())
        .ok_or("device_code manquant")?
        .to_string();
    let verification_uri = dc_resp
        .get("verification_uri")
        .and_then(|v| v.as_str())
        .unwrap_or("https://www.microsoft.com/link")
        .to_string();
    let message = dc_resp
        .get("message")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            format!(
                "Please go to {} and enter code {}",
                verification_uri, user_code
            )
        });
    let expires_in = dc_resp
        .get("expires_in")
        .and_then(|v| v.as_u64())
        .unwrap_or(900);
    let mut interval = dc_resp
        .get("interval")
        .and_then(|v| v.as_u64())
        .unwrap_or(5)
        .max(1);

    let _ = app.emit(
        "microsoft-device-code",
        json!({
            "message": message,
            "user_code": user_code,
            "verification_uri": verification_uri,
            "expires_in": expires_in
        }),
    );

    let mut ms_token = String::new();
    let mut refresh_token = String::new();
    let mut consecutive_net_errs: u32 = 0;
    let deadline = Instant::now() + Duration::from_secs(expires_in);
    let cancel_notify = ms_auth_cancel_notify();
    let wait_cancel = || async {
        loop {
            let notified = cancel_notify.notified();
            if cancel_flag.load(Ordering::SeqCst) {
                return;
            }
            notified.await;
        }
    };
    while Instant::now() < deadline {
        for _ in 0..(interval * 4) {
            if cancel_flag.load(Ordering::SeqCst) {
                return Ok(json!({ "success": false, "cancelled": true }));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let poll_fut = client
            .post("https://login.live.com/oauth20_token.srf")
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("client_id", MS_CLIENT_ID),
                ("device_code", device_code.as_str()),
            ])
            .send();
        let resp = tokio::select! {
            _ = wait_cancel() => {
                return Ok(json!({ "success": false, "cancelled": true }));
            }
            res = poll_fut => match res {
                Ok(r) => r,
                Err(e) => {
                    consecutive_net_errs += 1;
                    if consecutive_net_errs >= 3 {
                        return Ok(json!({
                            "success": false,
                            "error": format!("Erreur réseau persistante Microsoft OAuth: {}", e)
                        }));
                    }
                    continue;
                }
            }
        };
        let Ok(tok) = resp.json::<Value>().await else {
            consecutive_net_errs += 1;
            if consecutive_net_errs >= 3 {
                return Ok(json!({
                    "success": false,
                    "error": "Réponse OAuth Microsoft invalide répétée."
                }));
            }
            continue;
        };
        consecutive_net_errs = 0;

        if let Some(at) = tok.get("access_token").and_then(|v| v.as_str()) {
            ms_token = at.to_string();
            refresh_token = tok
                .get("refresh_token")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            break;
        }
        let err = tok.get("error").and_then(|v| v.as_str()).unwrap_or("");
        if err == "slow_down" {
            interval = (interval + 5).min(30);
        } else if err != "authorization_pending" {
            return Ok(json!({ "success": false, "error": err }));
        }
    }
    if cancel_flag.load(Ordering::SeqCst) {
        return Ok(json!({ "success": false, "cancelled": true }));
    }
    if ms_token.is_empty() {
        return Ok(json!({ "success": false, "error": "Timeout Microsoft OAuth" }));
    }

    let (mc_token, name, uuid, expires_in) = tokio::select! {
        _ = wait_cancel() => {
            return Ok(json!({ "success": false, "cancelled": true }));
        }
        res = exchange_ms_token_for_mc(client, &ms_token) => res?,
    };
    if cancel_flag.load(Ordering::SeqCst) {
        return Ok(json!({ "success": false, "cancelled": true }));
    }
    let session_label = format!("gens-{}", gen_uuid_v4());
    if !refresh_token.is_empty()
        && let Ok(enc) = encrypt_string(&refresh_token)
    {
        let cache_path = safe_data_dir()
            .join("msa-cache")
            .join(format!("{}.json", session_label));
        let _ = write_atomic(
            &cache_path,
            json!({ "refreshToken": enc }).to_string().as_bytes(),
        );
    }

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let expires_at = now_ms + expires_in * 1000;

    Ok(json!({
        "success": true,
        "auth": {
            "access_token": mc_token,
            "client_token": gen_uuid_v4(),
            "uuid": uuid,
            "name": name,
            "user_properties": {},
            "meta": {
                "type": "msa",
                "demo": false,
                "msaCacheKey": session_label,
                "expiresAt": expires_at
            }
        }
    }))
}

pub async fn refresh_microsoft(client: &Client, session_label: &str) -> Result<Value, String> {
    if !is_valid_session_label(session_label) {
        return Ok(json!({ "success": false, "error": "Identifiant de session invalide." }));
    }
    // Serialize concurrent refreshes for the same session_label to avoid refresh_token rotation races
    let per_session_lock = {
        let mut map = refresh_locks().lock().unwrap_or_else(|e| e.into_inner());
        Arc::clone(
            map.entry(session_label.to_string())
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        )
    };
    let _session_guard = per_session_lock.lock().await;
    let cache_path = safe_data_dir()
        .join("msa-cache")
        .join(format!("{}.json", session_label));
    let cache_path_read = cache_path.clone();
    let refresh_tok = tokio::task::spawn_blocking(move || -> Option<String> {
        let raw = fs::read_to_string(&cache_path_read).ok()?;
        let parsed: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
        let enc = parsed.get("refreshToken").and_then(|v| v.as_str())?;
        decrypt_string(enc).ok()
    })
    .await
    .ok()
    .flatten();
    let Some(refresh_tok) = refresh_tok else {
        return Ok(
            json!({ "success": false, "error": "EXPIRED_TOKEN_REQUIRES_INTERACTIVE_LOGIN" }),
        );
    };

    let tok_resp = client
        .post("https://login.live.com/oauth20_token.srf")
        .timeout(Duration::from_secs(30))
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", MS_CLIENT_ID),
            ("refresh_token", refresh_tok.as_str()),
            ("scope", MS_SCOPE),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !tok_resp.status().is_success() {
        return Ok(
            json!({ "success": false, "error": "EXPIRED_TOKEN_REQUIRES_INTERACTIVE_LOGIN" }),
        );
    }
    let tok: Value = tok_resp.json().await.map_err(|e| e.to_string())?;

    let Some(ms_access) = tok.get("access_token").and_then(|v| v.as_str()) else {
        return Ok(
            json!({ "success": false, "error": "EXPIRED_TOKEN_REQUIRES_INTERACTIVE_LOGIN" }),
        );
    };
    // Only overwrite refresh_token when Microsoft returns a new non-empty one
    if let Some(new_ref) = tok
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        && let Ok(enc_new) = encrypt_string(new_ref)
    {
        let _ = write_atomic(
            &cache_path,
            json!({ "refreshToken": enc_new }).to_string().as_bytes(),
        );
    }

    let (mc_token, _name, _uuid, expires_in) = exchange_ms_token_for_mc(client, ms_access).await?;
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    Ok(json!({
        "success": true,
        "access_token": mc_token,
        "expiresAt": now_ms + expires_in * 1000
    }))
}

pub fn delete_msa_cache(session_label: &str) -> Value {
    if !is_valid_session_label(session_label) {
        return json!({ "success": false, "error": "Label invalide" });
    }
    let msa_dir = safe_data_dir().join("msa-cache");
    let cache_path = msa_dir.join(format!("{}.json", session_label));
    let _ = fs::remove_file(cache_path);
    let legacy_dir = msa_dir.join(session_label);
    if legacy_dir.is_dir() {
        let _ = fs::remove_dir_all(legacy_dir);
    }
    json!({ "success": true })
}
