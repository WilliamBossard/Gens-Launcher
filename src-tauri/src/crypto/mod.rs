//! Crypto: Windows DPAPI (FFI crypt32.dll, 0 extra crate) + Electron AES-256-GCM + SHA-1/256/512.

mod dpapi;
mod hash;
mod legacy_aes;

pub use hash::{hash_bytes, hash_file};

#[cfg(test)]
pub(crate) use legacy_aes::{
    aes128_encrypt_cbc_for_test, decrypt_chromium_os_crypt_aes128_cbc,
    encrypt_legacy_aes256_cbc_for_test,
};

use crate::encoding::{hex_decode, hex_encode};
use crate::sandbox::{
    AccessMode, assert_read_sandbox_opts, assert_renderer_write_sandbox, normalize_lexical,
    resolve_nearest_real_path, safe_data_dir, write_atomic,
};
use aes_gcm::{Aes256Gcm, KeyInit, aead::Aead};
#[cfg(target_os = "windows")]
use dpapi::{dpapi_protect, dpapi_unprotect, read_chromium_os_crypt_key};
use hmac::Hmac;
use legacy_aes::decrypt_aes256_cbc;
#[cfg(not(target_os = "windows"))]
use legacy_aes::decrypt_unix_chromium_safe_storage;
use pbkdf2::pbkdf2;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

static SECURE_JSON_LOCK: Mutex<()> = Mutex::new(());

fn allowed_secure_filename(path: &Path, allowed: &[&str]) -> bool {
    let root = normalize_lexical(&safe_data_dir());
    let real_root = resolve_nearest_real_path(&root);
    let norm = normalize_lexical(path);
    let real = resolve_nearest_real_path(&norm);

    let matches_under = |base: &Path, candidate: &Path| -> bool {
        let Some(parent) = candidate.parent() else {
            return false;
        };
        let Some(name) = candidate.file_name().and_then(|n| n.to_str()) else {
            return false;
        };
        #[cfg(target_os = "windows")]
        let parent_ok = parent
            .to_string_lossy()
            .eq_ignore_ascii_case(&base.to_string_lossy());
        #[cfg(not(target_os = "windows"))]
        let parent_ok = parent == base;

        parent_ok && allowed.iter().any(|a| a.eq_ignore_ascii_case(name))
    };

    matches_under(&root, &norm) && matches_under(&real_root, &real)
}

fn is_allowed_secure_write_path(path: &Path) -> bool {
    allowed_secure_filename(path, &["accounts.json", "cf_api_key.enc"])
}

fn is_allowed_secure_read_path(path: &Path) -> bool {
    allowed_secure_filename(
        path,
        &[
            "accounts.json",
            "cf_api_key.enc",
            "settings.json",
            "instances.json",
        ],
    )
}

/// Write an encrypted JSON file strictly restricted to `accounts.json` and `cf_api_key.enc`.
pub fn write_secure_json(file_path: &str, data: &Value) -> Result<(), String> {
    let safe_path = assert_renderer_write_sandbox(file_path, AccessMode::Write)?;
    if !is_allowed_secure_write_path(&safe_path) {
        return Err(
            "Accès refusé : security.writeJSON est réservé aux fichiers sécurisés autorisés (accounts.json, cf_api_key.enc)."
                .into(),
        );
    }
    let json_string = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    let _guard = SECURE_JSON_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let encrypted = encrypt_string(&json_string)?;
    write_atomic(&safe_path, encrypted.as_bytes())
}

/// Read an encrypted (or legacy plaintext) JSON file restricted to the secure migration allowlist.
pub fn read_secure_json(file_path: &str) -> Result<Value, String> {
    let safe_path = assert_read_sandbox_opts(file_path, true, false)?;
    if !is_allowed_secure_read_path(&safe_path) {
        return Err(
            "Accès refusé : security.readJSON est restreint aux fichiers autorisés.".into(),
        );
    }
    if !safe_path.exists() {
        return Ok(Value::Null);
    }
    let raw = fs::read_to_string(&safe_path).map_err(|e| e.to_string())?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Value::Null);
    }
    let mut needs_migration = false;
    let parsed: Value = if trimmed.starts_with('{') || trimmed.starts_with('[') {
        needs_migration = true;
        serde_json::from_str(trimmed).map_err(|e| e.to_string())?
    } else {
        let dec = decrypt_string(trimmed)?;
        // Re-encrypt legacy Electron formats (aes:, v2:, Chromium v10/v11 os_crypt, or non-Windows safeStorage)
        // into native Rust format so future Rust -> Rust upgrades never depend on Electron's Local State / os_crypt.
        if trimmed.starts_with("aes:") || trimmed.starts_with("v2:") {
            needs_migration = true;
        } else if let Some(hex_blob) = trimmed.strip_prefix("safeStorage:") {
            #[cfg(not(target_os = "windows"))]
            {
                let _ = hex_blob;
                needs_migration = true;
            }
            #[cfg(target_os = "windows")]
            {
                // Chromium os_crypt v10/v11 starts with ASCII "v10" (763130) or "v11" (763131)
                if hex_blob.starts_with("763130") || hex_blob.starts_with("763131") {
                    needs_migration = true;
                }
            }
        }
        serde_json::from_str(&dec).map_err(|e| e.to_string())?
    };

    if needs_migration && is_allowed_secure_write_path(&safe_path) {
        let _ = write_secure_json(file_path, &parsed);
    }

    Ok(parsed)
}

pub fn encrypt_string(plaintext: &str) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(blob) = dpapi_protect(plaintext.as_bytes()) {
            return Ok(format!("safeStorage:{}", hex_encode(&blob)));
        }
    }
    let key = get_or_create_pbkdf2_key()?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| e.to_string())?;
    let mut iv = [0u8; 12];
    rand::fill(&mut iv);
    let mut ciphertext = cipher
        .encrypt((&iv).into(), plaintext.as_bytes())
        .map_err(|_| "Erreur chiffrement AES-GCM".to_string())?;
    let tag_start = ciphertext.len().saturating_sub(16);
    let tag = ciphertext.split_off(tag_start);
    Ok(format!(
        "aes-gcm:{}:{}:{}",
        hex_encode(&iv),
        hex_encode(&tag),
        hex_encode(&ciphertext)
    ))
}

pub fn decrypt_string(encoded: &str) -> Result<String, String> {
    let s = encoded.trim();
    if let Some(hex_blob) = s.strip_prefix("safeStorage:") {
        #[cfg(target_os = "windows")]
        {
            let blob = hex_decode(hex_blob)?;
            // 1. Format Chromium os_crypt v10 (Electron safeStorage sur Windows)
            if blob.len() > 3 + 12 + 16
                && (&blob[0..3] == b"v10" || &blob[0..3] == b"v11")
                && let Ok(os_key) = read_chromium_os_crypt_key()
            {
                let cipher = Aes256Gcm::new_from_slice(&os_key).map_err(|e| e.to_string())?;
                let nonce: [u8; 12] = blob[3..15].try_into().map_err(|_| "Nonce invalide")?;
                if let Ok(plain) = cipher.decrypt((&nonce).into(), &blob[15..]) {
                    return String::from_utf8(plain).map_err(|e| e.to_string());
                }
            }
            // 2. DPAPI brut
            let plain = dpapi_unprotect(&blob)?;
            return String::from_utf8(plain).map_err(|e| e.to_string());
        }
        #[cfg(not(target_os = "windows"))]
        {
            let blob = hex_decode(hex_blob)?;
            return decrypt_unix_chromium_safe_storage(&blob);
        }
    }
    if let Some(rest) = s.strip_prefix("v2:") {
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() != 3 {
            return Err("Format v2 invalide".into());
        }
        let nonce: [u8; 12] = crate::encoding::base64_decode(parts[0])?
            .try_into()
            .map_err(|_| "Nonce v2 invalide")?;
        let tag = crate::encoding::base64_decode(parts[1])?;
        let mut ct = crate::encoding::base64_decode(parts[2])?;
        ct.extend_from_slice(&tag);
        let key = read_v2_master_key()?;
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| e.to_string())?;
        let plain = cipher
            .decrypt((&nonce).into(), ct.as_ref())
            .map_err(|_| "Échec déchiffrement v2".to_string())?;
        return String::from_utf8(plain).map_err(|e| e.to_string());
    }
    if let Some(rest) = s.strip_prefix("aes-gcm:") {
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() != 3 {
            return Err("Format aes-gcm invalide".into());
        }
        let iv: [u8; 12] = hex_decode(parts[0])?
            .try_into()
            .map_err(|_| "IV invalide")?;
        let tag = hex_decode(parts[1])?;
        let mut ct = hex_decode(parts[2])?;
        ct.extend_from_slice(&tag);

        let key = get_or_create_pbkdf2_key()?;
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| e.to_string())?;
        if let Ok(plain) = cipher.decrypt((&iv).into(), ct.as_ref()) {
            return String::from_utf8(plain).map_err(|e| e.to_string());
        }
        // Fallback: legacy Node pre-PBKDF2 SHA-256 key (matching _getLegacyKey in crypto-utils.js)
        if let Ok(legacy_key) = derive_legacy_sha256_key() {
            let legacy_cipher =
                Aes256Gcm::new_from_slice(&legacy_key).map_err(|e| e.to_string())?;
            if let Ok(plain) = legacy_cipher.decrypt((&iv).into(), ct.as_ref()) {
                return String::from_utf8(plain).map_err(|e| e.to_string());
            }
        }
        return Err("Échec déchiffrement AES-GCM".to_string());
    }
    if let Some(rest) = s.strip_prefix("aes:") {
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() < 2 {
            return Err("Format aes invalide".into());
        }
        let iv: [u8; 16] = hex_decode(parts[0])?
            .try_into()
            .map_err(|_| "IV aes invalide")?;
        let ct = hex_decode(&parts[1..].join(":"))?;
        let key = get_or_create_pbkdf2_key()?;
        if let Ok(plain) = decrypt_aes256_cbc(&iv, &ct, &key) {
            return Ok(plain);
        }
        if let Ok(legacy_key) = derive_legacy_sha256_key()
            && let Ok(plain) = decrypt_aes256_cbc(&iv, &ct, &legacy_key)
        {
            return Ok(plain);
        }
        return Err("Échec déchiffrement AES-256-CBC".into());
    }
    Err("Format chiffré non reconnu".into())
}

pub(super) fn derive_legacy_sha256_key() -> Result<[u8; 32], String> {
    let secret_path = safe_data_dir().join(".secret_key");
    let raw = if secret_path.exists() {
        fs::read(&secret_path).map_err(|e| e.to_string())?
    } else {
        let host = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "localhost".into());
        let user = std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_else(|_| "user".into());
        format!("{}_{}", host, user).into_bytes()
    };
    let mut h = Sha256::new();
    h.update(&raw);
    let d = h.finalize();
    let mut k = [0u8; 32];
    k.copy_from_slice(&d);
    Ok(k)
}

fn read_v2_master_key() -> Result<[u8; 32], String> {
    let secret_path = safe_data_dir().join(".secret_key");
    let raw = fs::read(&secret_path).map_err(|e| e.to_string())?;
    #[cfg(target_os = "windows")]
    if raw.starts_with(b"DPAPI:") {
        let unp = dpapi_unprotect(&raw[6..])?;
        if unp.len() == 32 {
            let mut k = [0u8; 32];
            k.copy_from_slice(&unp);
            return Ok(k);
        }
    }
    if raw.len() == 32 {
        let mut k = [0u8; 32];
        k.copy_from_slice(&raw);
        return Ok(k);
    }
    let mut h = Sha256::new();
    h.update(&raw);
    let d = h.finalize();
    let mut k = [0u8; 32];
    k.copy_from_slice(&d);
    Ok(k)
}

pub(super) fn get_or_create_pbkdf2_key() -> Result<[u8; 32], String> {
    #[cfg(not(test))]
    {
        static CACHED_KEY: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
        if let Some(k) = CACHED_KEY.get() {
            return Ok(*k);
        }
        let derived = derive_pbkdf2_key_from_disk()?;
        let _ = CACHED_KEY.set(derived);
        Ok(derived)
    }
    #[cfg(test)]
    {
        derive_pbkdf2_key_from_disk()
    }
}

#[cfg(all(target_os = "macos", not(test)))]
fn try_os_keyring_get() -> Option<Vec<u8>> {
    let out = std::process::Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-s",
            "gens-launcher",
            "-a",
            "master-key",
            "-w",
        ])
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(s.into_bytes());
        }
    }
    None
}

#[cfg(all(target_os = "macos", not(test)))]
fn try_os_keyring_set(secret_hex: &str) -> bool {
    use std::io::Write;
    use std::process::Stdio;
    // Pass secret via `security -i` stdin instead of CLI `-w <secret>` so it never leaks in `ps` / argv.
    if !secret_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let Ok(mut child) = std::process::Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let cmd = format!(
            "add-generic-password -U -s gens-launcher -a master-key -w {}\n",
            secret_hex
        );
        let _ = stdin.write_all(cmd.as_bytes());
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

#[cfg(all(unix, not(target_os = "macos"), not(test)))]
fn try_os_keyring_get() -> Option<Vec<u8>> {
    let out = std::process::Command::new("secret-tool")
        .args([
            "lookup",
            "service",
            "gens-launcher",
            "account",
            "master-key",
        ])
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(s.into_bytes());
        }
    }
    None
}

#[cfg(all(unix, not(target_os = "macos"), not(test)))]
fn try_os_keyring_set(secret_hex: &str) -> bool {
    use std::io::Write;
    use std::process::Stdio;
    let Ok(mut child) = std::process::Command::new("secret-tool")
        .args([
            "store",
            "--label=Gens Launcher Master Key",
            "service",
            "gens-launcher",
            "account",
            "master-key",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(secret_hex.as_bytes());
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

#[cfg(any(target_os = "windows", test))]
fn try_os_keyring_get() -> Option<Vec<u8>> {
    None
}

#[cfg(any(target_os = "windows", test))]
fn try_os_keyring_set(_secret_hex: &str) -> bool {
    false
}

fn derive_pbkdf2_key_from_disk() -> Result<[u8; 32], String> {
    static KEY_INIT_LOCK: Mutex<()> = Mutex::new(());
    let _guard = KEY_INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = safe_data_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let secret_path = dir.join(".secret_key");
    let salt_path = dir.join(".key_salt");

    // 1. Preserve existing .secret_key if present; otherwise prefer native OS keyring (macOS Keychain / Linux Secret Service)
    let secret = if secret_path.exists() {
        fs::read(&secret_path).map_err(|e| e.to_string())?
    } else if let Some(kr_secret) = try_os_keyring_get() {
        kr_secret
    } else {
        let mut rnd = [0u8; 32];
        rand::fill(&mut rnd);
        let hex = hex_encode(&rnd);
        if !try_os_keyring_set(&hex) {
            write_atomic(&secret_path, hex.as_bytes())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&secret_path, fs::Permissions::from_mode(0o600));
            }
        }
        hex.into_bytes()
    };

    let salt = if salt_path.exists() {
        fs::read(&salt_path).map_err(|e| e.to_string())?
    } else {
        let mut rnd = [0u8; 16];
        rand::fill(&mut rnd);
        write_atomic(&salt_path, &rnd)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&salt_path, fs::Permissions::from_mode(0o600));
        }
        rnd.to_vec()
    };

    let mut key = [0u8; 32];
    let _ = pbkdf2::<Hmac<Sha256>>(&secret, &salt, 600_000, &mut key);
    Ok(key)
}
