//! Crypto: Windows DPAPI (FFI crypt32.dll, 0 extra crate) + Electron AES-256-GCM + SHA-1/256/512.

use crate::encoding::{hex_decode, hex_encode};
use crate::sandbox::{
    assert_read_sandbox_opts, assert_renderer_write_sandbox, normalize_lexical,
    resolve_nearest_real_path, safe_data_dir, write_atomic, AccessMode,
};
use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit};
use hmac::Hmac;
use pbkdf2::pbkdf2;
use serde_json::Value;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use std::fs;
use std::io::{BufReader, Read};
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
    let mut needs_migration = false;
    let parsed: Option<Value> = if trimmed.starts_with('{') || trimmed.starts_with('[') {
        needs_migration = true;
        Some(serde_json::from_str(trimmed).map_err(|e| e.to_string())?)
    } else if let Ok(dec) = decrypt_string(trimmed) {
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
        Some(serde_json::from_str(&dec).map_err(|e| e.to_string())?)
    } else {
        None
    };

    if let Some(ref val) = parsed
        && needs_migration
        && is_allowed_secure_write_path(&safe_path)
    {
        let _ = write_secure_json(file_path, val);
    }

    Ok(parsed.unwrap_or(Value::Null))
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
            if blob.len() > 3 + 12 + 16 && (&blob[0..3] == b"v10" || &blob[0..3] == b"v11")
                && let Ok(os_key) = read_chromium_os_crypt_key() {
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
        let nonce: [u8; 12] = crate::encoding::base64_decode(parts[0])?.try_into().map_err(|_| "Nonce v2 invalide")?;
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
        let iv: [u8; 12] = hex_decode(parts[0])?.try_into().map_err(|_| "IV invalide")?;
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
            let legacy_cipher = Aes256Gcm::new_from_slice(&legacy_key).map_err(|e| e.to_string())?;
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

fn derive_legacy_sha256_key() -> Result<[u8; 32], String> {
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

#[cfg(target_os = "windows")]
fn read_chromium_os_crypt_key() -> Result<[u8; 32], String> {
    let appdata = crate::sandbox::app_data_root();
    for folder in ["gens-launcher", "Gens Launcher"] {
        let ls = appdata.join(folder).join("Local State");
        if let Ok(txt) = fs::read_to_string(&ls)
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt)
                && let Some(b64) = v.pointer("/os_crypt/encrypted_key").and_then(|s| s.as_str()) {
                    let mut raw = crate::encoding::base64_decode(b64)?;
                    if raw.starts_with(b"DPAPI") {
                        raw.drain(0..5);
                    }
                    let unp = dpapi_unprotect(&raw)?;
                    if unp.len() == 32 {
                        let mut k = [0u8; 32];
                        k.copy_from_slice(&unp);
                        return Ok(k);
                    }
                }
    }
    Err("Local State Electron introuvable".into())
}

fn get_or_create_pbkdf2_key() -> Result<[u8; 32], String> {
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
        .args(["find-generic-password", "-s", "gens-launcher", "-a", "master-key", "-w"])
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
        .args(["lookup", "service", "gens-launcher", "account", "master-key"])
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

pub fn hash_bytes(bytes: &[u8], algo: &str) -> Result<String, String> {
    match algo.to_lowercase().as_str() {
        "md5" => {
            let mut h = Md5Hasher::new();
            h.update(bytes);
            Ok(hex_encode(&h.finalize()))
        }
        "sha1" => {
            let mut h = Sha1::new();
            h.update(bytes);
            Ok(hex_encode(&h.finalize()))
        }
        "sha256" => {
            let mut h = Sha256::new();
            h.update(bytes);
            Ok(hex_encode(&h.finalize()))
        }
        "sha512" => {
            let mut h = Sha512::new();
            h.update(bytes);
            Ok(hex_encode(&h.finalize()))
        }
        other => Err(format!("Algorithme non supporté: {}", other)),
    }
}

/// Pure-Rust streaming RFC 1321 MD5 (0 external crate) — used for Minecraft OfflinePlayer UUIDs & file hashing.
struct Md5Hasher {
    state: [u32; 4],
    total_len: u64,
    buf: [u8; 64],
    buf_len: usize,
}

impl Md5Hasher {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];

    fn new() -> Self {
        Self {
            state: [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476],
            total_len: 0,
            buf: [0u8; 64],
            buf_len: 0,
        }
    }

    fn compress(state: &mut [u32; 4], chunk: &[u8; 64]) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (state[0], state[1], state[2], state[3]);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            b = b.wrapping_add(
                a.wrapping_add(f)
                    .wrapping_add(Self::K[i])
                    .wrapping_add(m[g])
                    .rotate_left(Self::S[i]),
            );
            a = temp;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }

    fn update(&mut self, mut input: &[u8]) {
        self.total_len = self.total_len.wrapping_add(input.len() as u64);
        if self.buf_len > 0 {
            let need = 64 - self.buf_len;
            if input.len() >= need {
                self.buf[self.buf_len..64].copy_from_slice(&input[..need]);
                let block = self.buf;
                Self::compress(&mut self.state, &block);
                self.buf_len = 0;
                input = &input[need..];
            } else {
                self.buf[self.buf_len..self.buf_len + input.len()].copy_from_slice(input);
                self.buf_len += input.len();
                return;
            }
        }
        let mut chunks = input.chunks_exact(64);
        for chunk in &mut chunks {
            let block: &[u8; 64] = chunk.try_into().unwrap();
            Self::compress(&mut self.state, block);
        }
        let rem = chunks.remainder();
        if !rem.is_empty() {
            self.buf[..rem.len()].copy_from_slice(rem);
            self.buf_len = rem.len();
        }
    }

    fn finalize(mut self) -> [u8; 16] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.update(&[0x80]);
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            Self::compress(&mut self.state, &block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bit_len.to_le_bytes());
        let block = self.buf;
        Self::compress(&mut self.state, &block);

        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&self.state[0].to_le_bytes());
        out[4..8].copy_from_slice(&self.state[1].to_le_bytes());
        out[8..12].copy_from_slice(&self.state[2].to_le_bytes());
        out[12..16].copy_from_slice(&self.state[3].to_le_bytes());
        out
    }
}

/// Stream-hash a file in 64 KiB chunks (O(1) memory) to avoid loading large JARs/archives in RAM.
pub fn hash_file(path: &Path, algo: &str) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut buf = [0u8; 64 * 1024];

    match algo.to_lowercase().as_str() {
        "md5" => {
            let mut h = Md5Hasher::new();
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            Ok(hex_encode(&h.finalize()))
        }
        "sha1" => {
            let mut h = Sha1::new();
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            Ok(hex_encode(&h.finalize()))
        }
        "sha256" => {
            let mut h = Sha256::new();
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            Ok(hex_encode(&h.finalize()))
        }
        "sha512" => {
            let mut h = Sha512::new();
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            Ok(hex_encode(&h.finalize()))
        }
        other => Err(format!("Algorithme non supporté: {}", other)),
    }
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct DataBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

#[cfg(target_os = "windows")]
#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        p_data_in: *const DataBlob,
        sz_data_descr: *const u16,
        p_optional_entropy: *const DataBlob,
        pv_reserved: *mut std::ffi::c_void,
        p_prompt_struct: *mut std::ffi::c_void,
        dw_flags: u32,
        p_data_out: *mut DataBlob,
    ) -> i32;
    fn CryptUnprotectData(
        p_data_in: *const DataBlob,
        ppsz_data_descr: *mut *mut u16,
        p_optional_entropy: *const DataBlob,
        pv_reserved: *mut std::ffi::c_void,
        p_prompt_struct: *mut std::ffi::c_void,
        dw_flags: u32,
        p_data_out: *mut DataBlob,
    ) -> i32;
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(h_mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
}

#[cfg(target_os = "windows")]
fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut input = data.to_vec();
    let in_blob = DataBlob {
        cb_data: input.len() as u32,
        pb_data: input.as_mut_ptr(),
    };
    let mut out_blob = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0x1,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pb_data.is_null() {
        return Err("CryptProtectData a échoué".into());
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) };
    let res = slice.to_vec();
    unsafe { LocalFree(out_blob.pb_data as *mut _) };
    Ok(res)
}


#[cfg(target_os = "windows")]
fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut input = data.to_vec();
    let in_blob = DataBlob {
        cb_data: input.len() as u32,
        pb_data: input.as_mut_ptr(),
    };
    let mut out_blob = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0x1,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pb_data.is_null() {
        return Err("CryptUnprotectData a échoué".into());
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) };
    let res = slice.to_vec();
    unsafe { LocalFree(out_blob.pb_data as *mut _) };
    Ok(res)
}

/// Pure-Rust AES-128-CBC decryption (PKCS#7 unpadding) for seamless Electron `safeStorage`
/// (`os_crypt` v10/v11) migration on macOS and Linux without adding external crates.
#[cfg(any(not(target_os = "windows"), test))]
pub(crate) fn decrypt_chromium_os_crypt_aes128_cbc(
    blob: &[u8],
    password: &[u8],
    iterations: u32,
) -> Result<String, String> {
    if blob.len() < 3 + 16 || (&blob[0..3] != b"v10" && &blob[0..3] != b"v11") {
        return Err("Préfixe Chromium os_crypt v10/v11 invalide".into());
    }
    let ciphertext = &blob[3..];
    if !ciphertext.len().is_multiple_of(16) {
        return Err("Taille de bloc AES-128-CBC invalide".into());
    }

    let mut key = [0u8; 16];
    let _ = pbkdf2::<Hmac<Sha1>>(password, b"saltysalt", iterations, &mut key);

    let round_keys = aes128_expand_key(&key);
    let mut prev_block = [b' '; 16];
    let mut plain = Vec::with_capacity(ciphertext.len());

    for chunk in ciphertext.chunks_exact(16) {
        let mut block = [0u8; 16];
        block.copy_from_slice(chunk);
        let mut dec = aes128_decrypt_block(&block, &round_keys);
        for i in 0..16 {
            dec[i] ^= prev_block[i];
        }
        plain.extend_from_slice(&dec);
        prev_block = block;
    }

    let pad = *plain.last().ok_or("Buffer vide")? as usize;
    if pad == 0 || pad > 16 || pad > plain.len() {
        return Err("Padding PKCS#7 invalide".into());
    }
    if !plain[plain.len() - pad..].iter().all(|&b| b as usize == pad) {
        return Err("Padding PKCS#7 corrompu".into());
    }
    plain.truncate(plain.len() - pad);
    String::from_utf8(plain).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "windows"))]
fn decrypt_unix_chromium_safe_storage(blob: &[u8]) -> Result<String, String> {
    if blob.len() < 3 + 16 {
        return Err("Blob safeStorage trop court".into());
    }
    let prefix = &blob[0..3];

    #[cfg(target_os = "macos")]
    {
        if prefix == b"v10" {
            for service in [
                "Gens Launcher Safe Storage",
                "gens-launcher Safe Storage",
                "Electron Safe Storage",
            ] {
                if let Ok(out) = std::process::Command::new("/usr/bin/security")
                    .args(["find-generic-password", "-s", service, "-w"])
                    .output()
                    && out.status.success()
                {
                    let pw = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !pw.is_empty()
                        && let Ok(plain) =
                            decrypt_chromium_os_crypt_aes128_cbc(blob, pw.as_bytes(), 1003)
                    {
                        return Ok(plain);
                    }
                }
            }
        }
        Err("Impossible de déchiffrer safeStorage macOS (clé Keychain Electron introuvable)".into())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if prefix == b"v10" {
            return decrypt_chromium_os_crypt_aes128_cbc(blob, b"peanuts", 1);
        }
        if prefix == b"v11" {
            for app_name in ["Gens Launcher", "gens-launcher", "chromium", "chrome"] {
                if let Ok(out) = std::process::Command::new("secret-tool")
                    .args(["lookup", "application", app_name])
                    .output()
                    && out.status.success()
                {
                    let pw = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !pw.is_empty()
                        && let Ok(plain) =
                            decrypt_chromium_os_crypt_aes128_cbc(blob, pw.as_bytes(), 1)
                    {
                        return Ok(plain);
                    }
                }
            }
            // Fallback to hardcoded v10 key in case keyring returned empty
            if let Ok(plain) = decrypt_chromium_os_crypt_aes128_cbc(blob, b"peanuts", 1) {
                return Ok(plain);
            }
        }
        Err("Impossible de déchiffrer safeStorage Linux (clé Secret Service introuvable)".into())
    }
}

const AES_SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

const AES_INV_SBOX: [u8; 256] = [
    0x52, 0x09, 0x6a, 0xd5, 0x30, 0x36, 0xa5, 0x38, 0xbf, 0x40, 0xa3, 0x9e, 0x81, 0xf3, 0xd7, 0xfb,
    0x7c, 0xe3, 0x39, 0x82, 0x9b, 0x2f, 0xff, 0x87, 0x34, 0x8e, 0x43, 0x44, 0xc4, 0xde, 0xe9, 0xcb,
    0x54, 0x7b, 0x94, 0x32, 0xa6, 0xc2, 0x23, 0x3d, 0xee, 0x4c, 0x95, 0x0b, 0x42, 0xfa, 0xc3, 0x4e,
    0x08, 0x2e, 0xa1, 0x66, 0x28, 0xd9, 0x24, 0xb2, 0x76, 0x5b, 0xa2, 0x49, 0x6d, 0x8b, 0xd1, 0x25,
    0x72, 0xf8, 0xf6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xd4, 0xa4, 0x5c, 0xcc, 0x5d, 0x65, 0xb6, 0x92,
    0x6c, 0x70, 0x48, 0x50, 0xfd, 0xed, 0xb9, 0xda, 0x5e, 0x15, 0x46, 0x57, 0xa7, 0x8d, 0x9d, 0x84,
    0x90, 0xd8, 0xab, 0x00, 0x8c, 0xbc, 0xd3, 0x0a, 0xf7, 0xe4, 0x58, 0x05, 0xb8, 0xb3, 0x45, 0x06,
    0xd0, 0x2c, 0x1e, 0x8f, 0xca, 0x3f, 0x0f, 0x02, 0xc1, 0xaf, 0xbd, 0x03, 0x01, 0x13, 0x8a, 0x6b,
    0x3a, 0x91, 0x11, 0x41, 0x4f, 0x67, 0xdc, 0xea, 0x97, 0xf2, 0xcf, 0xce, 0xf0, 0xb4, 0xe6, 0x73,
    0x96, 0xac, 0x74, 0x22, 0xe7, 0xad, 0x35, 0x85, 0xe2, 0xf9, 0x37, 0xe8, 0x1c, 0x75, 0xdf, 0x6e,
    0x47, 0xf1, 0x1a, 0x71, 0x1d, 0x29, 0xc5, 0x89, 0x6f, 0xb7, 0x62, 0x0e, 0xaa, 0x18, 0xbe, 0x1b,
    0xfc, 0x56, 0x3e, 0x4b, 0xc6, 0xd2, 0x79, 0x20, 0x9a, 0xdb, 0xc0, 0xfe, 0x78, 0xcd, 0x5a, 0xf4,
    0x1f, 0xdd, 0xa8, 0x33, 0x88, 0x07, 0xc7, 0x31, 0xb1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xec, 0x5f,
    0x60, 0x51, 0x7f, 0xa9, 0x19, 0xb5, 0x4a, 0x0d, 0x2d, 0xe5, 0x7a, 0x9f, 0x93, 0xc9, 0x9c, 0xef,
    0xa0, 0xe0, 0x3b, 0x4d, 0xae, 0x2a, 0xf5, 0xb0, 0xc8, 0xeb, 0xbb, 0x3c, 0x83, 0x53, 0x99, 0x61,
    0x17, 0x2b, 0x04, 0x7e, 0xba, 0x77, 0xd6, 0x26, 0xe1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0c, 0x7d,
];

#[cfg(any(not(target_os = "windows"), test))]
fn aes128_expand_key(key: &[u8; 16]) -> [[u8; 16]; 11] {
    const RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];
    let mut rk = [[0u8; 16]; 11];
    rk[0] = *key;
    for r in 1..=10 {
        let prev = rk[r - 1];
        let mut t = [
            AES_SBOX[prev[13] as usize] ^ RCON[r - 1],
            AES_SBOX[prev[14] as usize],
            AES_SBOX[prev[15] as usize],
            AES_SBOX[prev[12] as usize],
        ];
        for i in 0..4 {
            t[i] ^= prev[i];
        }
        rk[r][..4].copy_from_slice(&t);
        for w in 1..4 {
            for i in 0..4 {
                rk[r][w * 4 + i] = rk[r][(w - 1) * 4 + i] ^ prev[w * 4 + i];
            }
        }
    }
    rk
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        let hi = a & 0x80;
        a <<= 1;
        if hi != 0 {
            a ^= 0x1b;
        }
        b >>= 1;
    }
    p
}

#[cfg(any(not(target_os = "windows"), test))]
fn aes128_decrypt_block(input: &[u8; 16], rk: &[[u8; 16]; 11]) -> [u8; 16] {
    let mut s = *input;
    for i in 0..16 {
        s[i] ^= rk[10][i];
    }
    for r in (1..10).rev() {
        // InvShiftRows
        let t = s;
        s[1] = t[13];
        s[5] = t[1];
        s[9] = t[5];
        s[13] = t[9];
        s[2] = t[10];
        s[6] = t[14];
        s[10] = t[2];
        s[14] = t[6];
        s[3] = t[7];
        s[7] = t[11];
        s[11] = t[15];
        s[15] = t[3];
        // InvSubBytes
        for b in &mut s {
            *b = AES_INV_SBOX[*b as usize];
        }
        // AddRoundKey
        for i in 0..16 {
            s[i] ^= rk[r][i];
        }
        // InvMixColumns
        for c in 0..4 {
            let idx = c * 4;
            let (s0, s1, s2, s3) = (s[idx], s[idx + 1], s[idx + 2], s[idx + 3]);
            s[idx] = gf_mul(s0, 14) ^ gf_mul(s1, 11) ^ gf_mul(s2, 13) ^ gf_mul(s3, 9);
            s[idx + 1] = gf_mul(s0, 9) ^ gf_mul(s1, 14) ^ gf_mul(s2, 11) ^ gf_mul(s3, 13);
            s[idx + 2] = gf_mul(s0, 13) ^ gf_mul(s1, 9) ^ gf_mul(s2, 14) ^ gf_mul(s3, 11);
            s[idx + 3] = gf_mul(s0, 11) ^ gf_mul(s1, 13) ^ gf_mul(s2, 9) ^ gf_mul(s3, 14);
        }
    }
    // Final round (no InvMixColumns)
    let t = s;
    s[1] = t[13];
    s[5] = t[1];
    s[9] = t[5];
    s[13] = t[9];
    s[2] = t[10];
    s[6] = t[14];
    s[10] = t[2];
    s[14] = t[6];
    s[3] = t[7];
    s[7] = t[11];
    s[11] = t[15];
    s[15] = t[3];
    for b in &mut s {
        *b = AES_INV_SBOX[*b as usize];
    }
    for i in 0..16 {
        s[i] ^= rk[0][i];
    }
    s
}

#[cfg(test)]
pub(crate) fn aes128_encrypt_cbc_for_test(
    plaintext: &[u8],
    password: &[u8],
    iterations: u32,
    prefix: &[u8; 3],
) -> Vec<u8> {
    let mut key = [0u8; 16];
    let _ = pbkdf2::<Hmac<Sha1>>(password, b"saltysalt", iterations, &mut key);
    let rk = aes128_expand_key(&key);
    let pad = 16 - (plaintext.len() % 16);
    let mut padded = plaintext.to_vec();
    padded.resize(plaintext.len() + pad, pad as u8);

    let mut out = prefix.to_vec();
    let mut prev = [b' '; 16];
    for chunk in padded.chunks_exact(16) {
        let mut s = [0u8; 16];
        for i in 0..16 {
            s[i] = chunk[i] ^ prev[i] ^ rk[0][i];
        }
        for round_key in rk.iter().take(10).skip(1) {
            for b in &mut s {
                *b = AES_SBOX[*b as usize];
            }
            let t = s;
            s[1] = t[5];
            s[5] = t[9];
            s[9] = t[13];
            s[13] = t[1];
            s[2] = t[10];
            s[6] = t[14];
            s[10] = t[2];
            s[14] = t[6];
            s[3] = t[15];
            s[7] = t[3];
            s[11] = t[7];
            s[15] = t[11];
            for c in 0..4 {
                let idx = c * 4;
                let (s0, s1, s2, s3) = (s[idx], s[idx + 1], s[idx + 2], s[idx + 3]);
                s[idx] = gf_mul(s0, 2) ^ gf_mul(s1, 3) ^ s2 ^ s3;
                s[idx + 1] = s0 ^ gf_mul(s1, 2) ^ gf_mul(s2, 3) ^ s3;
                s[idx + 2] = s0 ^ s1 ^ gf_mul(s2, 2) ^ gf_mul(s3, 3);
                s[idx + 3] = gf_mul(s0, 3) ^ s1 ^ s2 ^ gf_mul(s3, 2);
            }
            for i in 0..16 {
                s[i] ^= round_key[i];
            }
        }
        for b in &mut s {
            *b = AES_SBOX[*b as usize];
        }
        let t = s;
        s[1] = t[5];
        s[5] = t[9];
        s[9] = t[13];
        s[13] = t[1];
        s[2] = t[10];
        s[6] = t[14];
        s[10] = t[2];
        s[14] = t[6];
        s[3] = t[15];
        s[7] = t[3];
        s[11] = t[7];
        s[15] = t[11];
        for i in 0..16 {
            s[i] ^= rk[10][i];
        }
        out.extend_from_slice(&s);
        prev = s;
    }
    out
}

fn aes256_expand_key(key: &[u8; 32]) -> [[u8; 16]; 15] {
    const RCON: [u8; 7] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40];
    let mut w = [[0u8; 4]; 60];
    for i in 0..8 {
        w[i] = [key[4 * i], key[4 * i + 1], key[4 * i + 2], key[4 * i + 3]];
    }
    for i in 8..60 {
        let mut temp = w[i - 1];
        if i % 8 == 0 {
            temp = [
                AES_SBOX[temp[1] as usize] ^ RCON[i / 8 - 1],
                AES_SBOX[temp[2] as usize],
                AES_SBOX[temp[3] as usize],
                AES_SBOX[temp[0] as usize],
            ];
        } else if i % 8 == 4 {
            for b in &mut temp {
                *b = AES_SBOX[*b as usize];
            }
        }
        for j in 0..4 {
            w[i][j] = w[i - 8][j] ^ temp[j];
        }
    }
    let mut rk = [[0u8; 16]; 15];
    for r in 0..15 {
        for c in 0..4 {
            rk[r][c * 4..c * 4 + 4].copy_from_slice(&w[r * 4 + c]);
        }
    }
    rk
}

fn aes256_decrypt_block(input: &[u8; 16], rk: &[[u8; 16]; 15]) -> [u8; 16] {
    let mut s = *input;
    for i in 0..16 {
        s[i] ^= rk[14][i];
    }
    for r in (1..14).rev() {
        let t = s;
        s[1] = t[13];
        s[5] = t[1];
        s[9] = t[5];
        s[13] = t[9];
        s[2] = t[10];
        s[6] = t[14];
        s[10] = t[2];
        s[14] = t[6];
        s[3] = t[7];
        s[7] = t[11];
        s[11] = t[15];
        s[15] = t[3];
        for b in &mut s {
            *b = AES_INV_SBOX[*b as usize];
        }
        for i in 0..16 {
            s[i] ^= rk[r][i];
        }
        for c in 0..4 {
            let idx = c * 4;
            let (s0, s1, s2, s3) = (s[idx], s[idx + 1], s[idx + 2], s[idx + 3]);
            s[idx] = gf_mul(s0, 14) ^ gf_mul(s1, 11) ^ gf_mul(s2, 13) ^ gf_mul(s3, 9);
            s[idx + 1] = gf_mul(s0, 9) ^ gf_mul(s1, 14) ^ gf_mul(s2, 11) ^ gf_mul(s3, 13);
            s[idx + 2] = gf_mul(s0, 13) ^ gf_mul(s1, 9) ^ gf_mul(s2, 14) ^ gf_mul(s3, 11);
            s[idx + 3] = gf_mul(s0, 11) ^ gf_mul(s1, 13) ^ gf_mul(s2, 9) ^ gf_mul(s3, 14);
        }
    }
    let t = s;
    s[1] = t[13];
    s[5] = t[1];
    s[9] = t[5];
    s[13] = t[9];
    s[2] = t[10];
    s[6] = t[14];
    s[10] = t[2];
    s[14] = t[6];
    s[3] = t[7];
    s[7] = t[11];
    s[11] = t[15];
    s[15] = t[3];
    for b in &mut s {
        *b = AES_INV_SBOX[*b as usize];
    }
    for i in 0..16 {
        s[i] ^= rk[0][i];
    }
    s
}

/// Pure-Rust AES-256-CBC decryption (PKCS#7 unpadding) for legacy Node `aes:<iv>:<ct>` files.
pub(crate) fn decrypt_aes256_cbc(
    iv: &[u8; 16],
    ciphertext: &[u8],
    key: &[u8; 32],
) -> Result<String, String> {
    if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(16) {
        return Err("Taille de bloc AES-256-CBC invalide".into());
    }
    let rk = aes256_expand_key(key);
    let mut prev = *iv;
    let mut plain = Vec::with_capacity(ciphertext.len());
    for chunk in ciphertext.chunks_exact(16) {
        let mut block = [0u8; 16];
        block.copy_from_slice(chunk);
        let mut dec = aes256_decrypt_block(&block, &rk);
        for i in 0..16 {
            dec[i] ^= prev[i];
        }
        plain.extend_from_slice(&dec);
        prev = block;
    }
    let pad = *plain.last().ok_or("Buffer vide")? as usize;
    if pad == 0 || pad > 16 || pad > plain.len() {
        return Err("Padding PKCS#7 invalide".into());
    }
    if !plain[plain.len() - pad..].iter().all(|&b| b as usize == pad) {
        return Err("Padding PKCS#7 corrompu".into());
    }
    plain.truncate(plain.len() - pad);
    String::from_utf8(plain).map_err(|e| e.to_string())
}

#[cfg(test)]
pub(crate) fn encrypt_legacy_aes256_cbc_for_test(plaintext: &str, use_legacy_sha256: bool) -> String {
    let key = if use_legacy_sha256 {
        derive_legacy_sha256_key().unwrap()
    } else {
        get_or_create_pbkdf2_key().unwrap()
    };
    let rk = aes256_expand_key(&key);
    let iv: [u8; 16] = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef,
        0x10, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc, 0xfe,
    ];
    let pt = plaintext.as_bytes();
    let pad = 16 - (pt.len() % 16);
    let mut padded = pt.to_vec();
    padded.resize(pt.len() + pad, pad as u8);

    let mut ct = Vec::with_capacity(padded.len());
    let mut prev = iv;
    for chunk in padded.chunks_exact(16) {
        let mut s = [0u8; 16];
        for i in 0..16 {
            s[i] = chunk[i] ^ prev[i] ^ rk[0][i];
        }
        for round_key in rk.iter().take(14).skip(1) {
            for b in &mut s {
                *b = AES_SBOX[*b as usize];
            }
            let t = s;
            s[1] = t[5];
            s[5] = t[9];
            s[9] = t[13];
            s[13] = t[1];
            s[2] = t[10];
            s[6] = t[14];
            s[10] = t[2];
            s[14] = t[6];
            s[3] = t[15];
            s[7] = t[3];
            s[11] = t[7];
            s[15] = t[11];
            for c in 0..4 {
                let idx = c * 4;
                let (s0, s1, s2, s3) = (s[idx], s[idx + 1], s[idx + 2], s[idx + 3]);
                s[idx] = gf_mul(s0, 2) ^ gf_mul(s1, 3) ^ s2 ^ s3;
                s[idx + 1] = s0 ^ gf_mul(s1, 2) ^ gf_mul(s2, 3) ^ s3;
                s[idx + 2] = s0 ^ s1 ^ gf_mul(s2, 2) ^ gf_mul(s3, 3);
                s[idx + 3] = gf_mul(s0, 3) ^ s1 ^ s2 ^ gf_mul(s3, 2);
            }
            for i in 0..16 {
                s[i] ^= round_key[i];
            }
        }
        for b in &mut s {
            *b = AES_SBOX[*b as usize];
        }
        let t = s;
        s[1] = t[5];
        s[5] = t[9];
        s[9] = t[13];
        s[13] = t[1];
        s[2] = t[10];
        s[6] = t[14];
        s[10] = t[2];
        s[14] = t[6];
        s[3] = t[15];
        s[7] = t[3];
        s[11] = t[7];
        s[15] = t[11];
        for i in 0..16 {
            s[i] ^= rk[14][i];
        }
        ct.extend_from_slice(&s);
        prev = s;
    }
    format!("aes:{}:{}", hex_encode(&iv), hex_encode(&ct))
}
