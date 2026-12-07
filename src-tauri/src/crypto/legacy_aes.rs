//! Pure-Rust AES-128-CBC and AES-256-CBC decryption for legacy Electron/Node migration.

#[cfg(test)]
use super::{derive_legacy_sha256_key, get_or_create_pbkdf2_key};
#[cfg(test)]
use crate::encoding::hex_encode;
#[cfg(any(not(target_os = "windows"), test))]
use hmac::Hmac;
#[cfg(any(not(target_os = "windows"), test))]
use pbkdf2::pbkdf2;
#[cfg(any(not(target_os = "windows"), test))]
use sha1::Sha1;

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

    for chunk in ciphertext.as_chunks::<16>().0 {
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
    if !plain[plain.len() - pad..]
        .iter()
        .all(|&b| b as usize == pad)
    {
        return Err("Padding PKCS#7 corrompu".into());
    }
    plain.truncate(plain.len() - pad);
    String::from_utf8(plain).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "windows"))]
pub(super) fn decrypt_unix_chromium_safe_storage(blob: &[u8]) -> Result<String, String> {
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
    for chunk in padded.as_chunks::<16>().0 {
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
    for chunk in ciphertext.as_chunks::<16>().0 {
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
    if !plain[plain.len() - pad..]
        .iter()
        .all(|&b| b as usize == pad)
    {
        return Err("Padding PKCS#7 corrompu".into());
    }
    plain.truncate(plain.len() - pad);
    String::from_utf8(plain).map_err(|e| e.to_string())
}

#[cfg(test)]
pub(crate) fn encrypt_legacy_aes256_cbc_for_test(
    plaintext: &str,
    use_legacy_sha256: bool,
) -> String {
    let key = if use_legacy_sha256 {
        derive_legacy_sha256_key().unwrap()
    } else {
        get_or_create_pbkdf2_key().unwrap()
    };
    let rk = aes256_expand_key(&key);
    let iv: [u8; 16] = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x10, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc,
        0xfe,
    ];
    let pt = plaintext.as_bytes();
    let pad = 16 - (pt.len() % 16);
    let mut padded = pt.to_vec();
    padded.resize(pt.len() + pad, pad as u8);

    let mut ct = Vec::with_capacity(padded.len());
    let mut prev = iv;
    for chunk in padded.as_chunks::<16>().0 {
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
