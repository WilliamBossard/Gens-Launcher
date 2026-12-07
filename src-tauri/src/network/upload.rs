//! Sandboxed image & archive upload validation (magic bytes, extensions, UNC blocking,
//! and approved-source provenance tracking matching Node's `_approvedCopySourcesBySender`).

use crate::encoding::base64_decode;
use crate::sandbox::{
    AccessMode, assert_renderer_write_sandbox, assert_write_sandbox, normalize_lexical,
    safe_data_dir, write_atomic,
};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

const MAX_APPROVED_COPY_SOURCES: usize = 200;
const MAX_UPLOAD_IMAGE_BYTES: usize = 25 * 1024 * 1024; // 25 MiB
const MAX_UPLOAD_FILE_BYTES: usize = 512 * 1024 * 1024; // 512 MiB
const ALLOWED_IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp", "ico"];
const ALLOWED_IMPORT_EXTS: &[&str] = &["zip", "mrpack", "jar"];

fn approved_sources_store() -> &'static Mutex<VecDeque<String>> {
    static STORE: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn normalize_approved_key(raw: &str) -> String {
    let norm = normalize_lexical(Path::new(raw.trim()));
    #[cfg(target_os = "windows")]
    {
        norm.to_string_lossy().to_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        norm.to_string_lossy().to_string()
    }
}

/// Register a user-selected file path (e.g. from native file dialog) as an approved source
/// for `copy-image-to-sandbox` / `copy-file-to-sandbox`.
pub fn approve_copy_source(raw: &str) {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || crate::sandbox::is_unc_path(trimmed) {
        return;
    }
    let key = normalize_approved_key(trimmed);
    if let Ok(mut queue) = approved_sources_store().lock() {
        if queue.iter().any(|k| k == &key) {
            return;
        }
        while queue.len() >= MAX_APPROVED_COPY_SOURCES {
            queue.pop_front();
        }
        queue.push_back(key);
    }
}

/// Returns true iff `src` was explicitly approved by a native picker or is already inside the sandbox.
pub fn is_approved_copy_source(src: &str) -> bool {
    let trimmed = src.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || crate::sandbox::is_unc_path(trimmed) {
        return false;
    }
    let key = normalize_approved_key(trimmed);
    if let Ok(queue) = approved_sources_store().lock()
        && queue.iter().any(|k| k == &key)
    {
        return true;
    }
    assert_write_sandbox(trimmed).is_ok()
}

pub fn is_valid_image_magic(bytes: &[u8]) -> bool {
    if bytes.len() < 4 {
        return false;
    }
    // PNG: 89 50 4E 47 0D 0A 1A 0A
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        return true;
    }
    // JPEG: FF D8 FF
    if bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return true;
    }
    // GIF: GIF87a / GIF89a
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return true;
    }
    // WEBP: RIFF....WEBP
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return true;
    }
    // BMP: BM
    if &bytes[..2] == b"BM" {
        return true;
    }
    // ICO: 00 00 01 00
    if bytes[..4] == [0x00, 0x00, 0x01, 0x00] {
        return true;
    }
    false
}

pub fn is_valid_zip_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 4
        && bytes[0] == 0x50
        && bytes[1] == 0x4B
        && ((bytes[2] == 0x03 && bytes[3] == 0x04) || (bytes[2] == 0x05 && bytes[3] == 0x06))
}

fn sanitize_sandbox_dest_name(dest_name: &str) -> Result<String, String> {
    let base = std::path::Path::new(dest_name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+' | '(' | ')' | ' ') {
                c
            } else {
                '_'
            }
        })
        .take(200)
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return Err("Nom de fichier de destination invalide.".into());
    }
    Ok(cleaned)
}

fn infer_image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        return Some("png");
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some("jpg");
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return Some("gif");
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    if bytes.len() >= 2 && &bytes[..2] == b"BM" {
        return Some("bmp");
    }
    if bytes.len() >= 4 && bytes[..4] == [0x00, 0x00, 0x01, 0x00] {
        return Some("ico");
    }
    None
}

fn ensure_dest_extension(safe_name: String, fallback_ext: &str, is_image: bool) -> String {
    let allowed = if is_image {
        ALLOWED_IMAGE_EXTS
    } else {
        ALLOWED_IMPORT_EXTS
    };
    let existing_ext = std::path::Path::new(&safe_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase());
    if existing_ext
        .as_deref()
        .is_some_and(|e| allowed.contains(&e))
    {
        safe_name
    } else if !fallback_ext.is_empty() {
        format!("{}.{}", safe_name, fallback_ext)
    } else {
        safe_name
    }
}

fn validate_ext_for_kind(name_or_path: &str, is_image: bool) -> Result<(), String> {
    let ext = std::path::Path::new(name_or_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    let allowed = if is_image {
        ALLOWED_IMAGE_EXTS
    } else {
        ALLOWED_IMPORT_EXTS
    };
    if !allowed.contains(&ext.as_str()) {
        return Err(if is_image {
            format!("Extension d'image non autorisée (.{}).", ext)
        } else {
            format!(
                "Extension de fichier non autorisée pour l'import (.{}).",
                ext
            )
        });
    }
    Ok(())
}

pub fn save_temp_copy(
    src: &str,
    dest_name: &str,
    sub_dir: &str,
    is_image: bool,
) -> Result<Value, String> {
    use std::io::Read;
    let trimmed = src.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("Chemin source invalide.".into());
    }
    if crate::sandbox::is_unc_path(trimmed) {
        return Err("Accès aux partages réseau UNC bloqué.".into());
    }
    if !is_approved_copy_source(trimmed) {
        return Err(
            "EACCES: Source non autorisée (doit provenir d'un sélecteur de fichiers ou du sandbox)."
                .into(),
        );
    }
    validate_ext_for_kind(trimmed, is_image)?;

    let src_path = std::path::Path::new(trimmed);
    let lstat = fs::symlink_metadata(src_path).map_err(|_| "Fichier source introuvable.")?;
    if lstat.file_type().is_symlink() || !lstat.is_file() {
        return Err("Le chemin source n'est pas un fichier régulier.".into());
    }
    let max_bytes = if is_image {
        MAX_UPLOAD_IMAGE_BYTES as u64
    } else {
        MAX_UPLOAD_FILE_BYTES as u64
    };
    if lstat.len() > max_bytes {
        return Err("Fichier source trop volumineux.".into());
    }
    let real_src = fs::canonicalize(src_path).map_err(|e| e.to_string())?;
    let norm_src = crate::sandbox::normalize_lexical(src_path);
    let norm_real = crate::sandbox::normalize_lexical(&real_src);
    let same = {
        #[cfg(target_os = "windows")]
        {
            fn strip_verbatim(s: &str) -> std::borrow::Cow<'_, str> {
                if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
                    std::borrow::Cow::Owned(format!(r"\\{rest}"))
                } else if let Some(rest) = s.strip_prefix(r"\\?\") {
                    std::borrow::Cow::Borrowed(rest)
                } else {
                    std::borrow::Cow::Borrowed(s)
                }
            }
            let src_s = norm_src.to_string_lossy();
            let real_s = norm_real.to_string_lossy();
            let src_clean = strip_verbatim(&src_s);
            let real_clean = strip_verbatim(&real_s);
            if src_clean.eq_ignore_ascii_case(&real_clean) {
                true
            } else if src_clean.contains('~') {
                norm_src.ancestors().all(|a| {
                    a.as_os_str().is_empty()
                        || fs::symlink_metadata(a)
                            .map(|m| !m.file_type().is_symlink())
                            .unwrap_or(false)
                })
            } else {
                false
            }
        }
        #[cfg(target_os = "macos")]
        {
            if norm_src == norm_real {
                true
            } else {
                let s_str = norm_src.to_string_lossy();
                let r_str = norm_real.to_string_lossy();
                (s_str.starts_with("/tmp/")
                    || s_str.starts_with("/var/")
                    || s_str.starts_with("/etc/"))
                    && r_str.strip_prefix("/private") == Some(s_str.as_ref())
            }
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            norm_src == norm_real
        }
    };
    if !same {
        return Err("Lien symbolique ou jonction détecté dans le chemin source.".into());
    }

    let mut header = [0u8; 16];
    let mut f = fs::File::open(&real_src).map_err(|e| e.to_string())?;
    let n = f.read(&mut header).map_err(|e| e.to_string())?;
    let valid_magic = if is_image {
        is_valid_image_magic(&header[..n])
    } else {
        is_valid_zip_magic(&header[..n])
    };
    if !valid_magic {
        return Err(if is_image {
            "Signature binaire d'image invalide (Magic Bytes).".into()
        } else {
            "Signature d'archive ZIP/JAR invalide.".into()
        });
    }

    let dir = if sub_dir.is_empty() {
        safe_data_dir()
    } else {
        safe_data_dir().join(sub_dir)
    };
    let safe_dir = assert_renderer_write_sandbox(&dir.to_string_lossy(), AccessMode::Write)?;
    fs::create_dir_all(&safe_dir).map_err(|e| e.to_string())?;
    let src_ext = std::path::Path::new(&real_src)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    let safe_name =
        ensure_dest_extension(sanitize_sandbox_dest_name(dest_name)?, &src_ext, is_image);
    let dst = assert_renderer_write_sandbox(
        &safe_dir.join(&safe_name).to_string_lossy(),
        AccessMode::Write,
    )?;
    fs::copy(&real_src, &dst).map_err(|e| e.to_string())?;
    Ok(json!({ "success": true, "destPath": dst.to_string_lossy(), "path": dst.to_string_lossy() }))
}

pub fn save_uploaded_bytes(
    bytes_b64: &str,
    dest_name: &str,
    sub_dir: &str,
    is_image: bool,
) -> Result<Value, String> {
    let max_bytes = if is_image {
        MAX_UPLOAD_IMAGE_BYTES
    } else {
        MAX_UPLOAD_FILE_BYTES
    };
    // Base64 expands by ~4/3; reject oversized payloads before allocating
    let max_b64_len = (max_bytes / 3 + 2) * 4;
    if bytes_b64.len() > max_b64_len {
        return Err("Fichier envoyé trop volumineux.".into());
    }
    let raw_safe_name = sanitize_sandbox_dest_name(dest_name)?;
    let has_ext = std::path::Path::new(&raw_safe_name).extension().is_some();
    if has_ext {
        validate_ext_for_kind(&raw_safe_name, is_image)?;
    }

    let bytes = base64_decode(bytes_b64)?;
    if bytes.len() > max_bytes {
        return Err("Fichier envoyé trop volumineux.".into());
    }
    let valid_magic = if is_image {
        is_valid_image_magic(&bytes)
    } else {
        is_valid_zip_magic(&bytes)
    };
    if !valid_magic {
        return Err(if is_image {
            "Signature binaire d'image invalide (Magic Bytes).".into()
        } else {
            "Signature d'archive ZIP/JAR invalide.".into()
        });
    }

    let inferred_ext = if is_image {
        infer_image_ext(&bytes).unwrap_or("png")
    } else {
        "zip"
    };
    let safe_name = ensure_dest_extension(raw_safe_name, inferred_ext, is_image);
    validate_ext_for_kind(&safe_name, is_image)?;

    let dir = if sub_dir.is_empty() {
        safe_data_dir()
    } else {
        safe_data_dir().join(sub_dir)
    };
    let safe_dir = assert_renderer_write_sandbox(&dir.to_string_lossy(), AccessMode::Write)?;
    fs::create_dir_all(&safe_dir).map_err(|e| e.to_string())?;
    let dst = assert_renderer_write_sandbox(
        &safe_dir.join(&safe_name).to_string_lossy(),
        AccessMode::Write,
    )?;
    write_atomic(&dst, &bytes)?;
    Ok(json!({ "success": true, "destPath": dst.to_string_lossy(), "path": dst.to_string_lossy() }))
}
