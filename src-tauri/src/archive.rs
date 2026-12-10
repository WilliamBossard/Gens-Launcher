//! Zip-Slip-safe ZIP & pure-Rust .tar.gz extraction, inspection, and folder compression.

use crate::sandbox::{
    AccessMode, assert_read_sandbox_opts, assert_renderer_path_allowed,
    assert_renderer_write_sandbox, assert_write_sandbox, copy_dir_no_symlinks_guarded, is_under,
    normalize_lexical, rename_with_retry, resolve_nearest_real_path, safe_data_dir,
};
use flate2::read::GzDecoder;
use serde_json::{Map, Value, json};
use std::fs;
use std::io::Read;
use std::path::Path;
use tauri::{AppHandle, Emitter};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const MAX_UNCOMPRESSED_BYTES: u64 = 4 * 1024 * 1024 * 1024; // 4 GiB anti-Zip-Bomb
const MAX_EXTRACT_ENTRIES: usize = 25_000;
const MAX_TEXT_ENTRY_BYTES: u64 = 10 * 1024 * 1024; // 10 MiB anti-OOM
const MAX_BATCH_ITEMS: usize = 500;

const ALWAYS_EXCLUDED_COMPRESS_NAMES: &[&str] = &[
    ".secret_key",
    ".key_salt",
    "horizon_seal.key",
    "msa-cache",
    "trusted_external_domains.json",
    "github_release_cache.json",
];

fn is_precompressed_ext(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "jar"
            | "zip"
            | "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "ogg"
            | "mp3"
            | "gz"
            | "7z"
            | "rar"
            | "mrpack"
    )
}

#[allow(dead_code)]
pub fn extract_zip(zip_path: &str, dest_dir: &str) -> Result<Value, String> {
    extract_zip_internal(None, zip_path, dest_dir, true)
}

pub fn extract_zip_privileged(zip_path: &str, dest_dir: &str) -> Result<Value, String> {
    extract_zip_internal(None, zip_path, dest_dir, false)
}

pub fn extract_zip_with_progress(
    app: Option<&AppHandle>,
    zip_path: &str,
    dest_dir: &str,
) -> Result<Value, String> {
    extract_zip_internal(app, zip_path, dest_dir, true)
}

fn extract_zip_internal(
    app: Option<&AppHandle>,
    zip_path: &str,
    dest_dir: &str,
    enforce_renderer_guard: bool,
) -> Result<Value, String> {
    let src = assert_read_sandbox_opts(zip_path, enforce_renderer_guard, false)?;
    let dst = if enforce_renderer_guard {
        assert_renderer_write_sandbox(dest_dir, AccessMode::Write)?
    } else {
        assert_write_sandbox(dest_dir)?
    };
    fs::create_dir_all(&dst).map_err(|e| e.to_string())?;
    let real_dst = resolve_nearest_real_path(&dst);

    let file = std::io::BufReader::new(fs::File::open(&src).map_err(|e| e.to_string())?);
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
    if archive.len() > MAX_EXTRACT_ENTRIES {
        return Err(format!(
            "Zip Bomb bloquée : trop d'entrées ({} > {}).",
            archive.len(),
            MAX_EXTRACT_ENTRIES
        ));
    }
    let total_entries = archive.len().max(1);
    let mut total_bytes: u64 = 0;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        // Reject symlinks inside ZIP archives (Unix mode S_IFLNK = 0o120000)
        if let Some(mode) = entry.unix_mode()
            && (mode & 0o170000) == 0o120000
        {
            return Err("Zip-Slip bloqué : lien symbolique interdit dans l'archive.".into());
        }
        let Some(rel) = entry.enclosed_name() else {
            return Err("Zip-Slip bloqué : chemin d'entrée invalide".into());
        };
        let target = normalize_lexical(&dst.join(rel));
        if !is_under(&target, &dst) {
            return Err("Zip-Slip bloqué : sortie hors répertoire".into());
        }
        let real_target = resolve_nearest_real_path(&target);
        if !is_under(&real_target, &real_dst) {
            return Err("Zip-Slip bloqué : parent symbolique hors répertoire".into());
        }
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            if let Ok(meta) = fs::symlink_metadata(&target)
                && meta.file_type().is_symlink()
            {
                let _ = fs::remove_file(&target);
            }
            let remaining = MAX_UNCOMPRESSED_BYTES.saturating_sub(total_bytes);
            let mut out = fs::File::create(&target).map_err(|e| e.to_string())?;
            let copied = std::io::copy(&mut entry.by_ref().take(remaining + 1), &mut out)
                .map_err(|e| e.to_string())?;
            total_bytes = total_bytes.saturating_add(copied);
            if total_bytes > MAX_UNCOMPRESSED_BYTES {
                drop(out);
                let _ = fs::remove_file(&target);
                return Err("Zip Bomb bloquée (> 4 Gio)".into());
            }
        }
        if let Some(handle) = app
            && (i % 10 == 0 || i + 1 == total_entries)
        {
            let pct = (((i + 1) as f64 / total_entries as f64) * 100.0).round() as u64;
            let _ = handle.emit(
                "zip-progress",
                json!({ "percent": pct, "current": i + 1, "total": total_entries }),
            );
        }
    }
    Ok(json!({ "success": true }))
}

pub fn extract_tar(archive_path: &str, dest_dir: &str) -> Result<Value, String> {
    extract_tar_internal(archive_path, dest_dir, true)
}

pub fn extract_tar_privileged(archive_path: &str, dest_dir: &str) -> Result<Value, String> {
    extract_tar_internal(archive_path, dest_dir, false)
}

fn parse_tar_octal(bytes: &[u8]) -> u64 {
    let s = std::str::from_utf8(bytes)
        .unwrap_or("")
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if s.is_empty() {
        return 0;
    }
    u64::from_str_radix(s, 8).unwrap_or(0)
}

fn parse_tar_cstr(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn sanitize_tar_rel_path(raw: &str) -> Result<Option<std::path::PathBuf>, String> {
    let norm = raw.replace('\\', "/");
    let trimmed = norm.trim_start_matches("./");
    if trimmed.is_empty() || trimmed == "." {
        return Ok(None);
    }
    if trimmed.starts_with('/') || (trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':') {
        return Err(format!("Tar-Slip bloqué : chemin absolu ({})", raw));
    }
    let mut out = std::path::PathBuf::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(format!("Tar-Slip bloqué : traversée '..' ({})", raw));
        }
        out.push(seg);
    }
    if out.as_os_str().is_empty() {
        Ok(None)
    } else {
        Ok(Some(out))
    }
}

/// Pure-Rust USTAR / GNU LongName / PAX `.tar.gz` extractor (0 extra crate).
/// Enforces Zip-Slip protection, rejects symlinks & hardlinks, and caps total bytes at 4 GiB.
fn extract_tar_internal(
    archive_path: &str,
    dest_dir: &str,
    enforce_renderer_guard: bool,
) -> Result<Value, String> {
    let src = assert_read_sandbox_opts(archive_path, enforce_renderer_guard, false)?;
    let dst = if enforce_renderer_guard {
        assert_renderer_write_sandbox(dest_dir, AccessMode::Write)?
    } else {
        assert_write_sandbox(dest_dir)?
    };
    fs::create_dir_all(&dst).map_err(|e| e.to_string())?;
    let real_dst = resolve_nearest_real_path(&dst);

    let file = std::io::BufReader::new(fs::File::open(&src).map_err(|e| e.to_string())?);
    let mut reader = GzDecoder::new(file);
    let mut header = [0u8; 512];
    let mut total_bytes: u64 = 0;
    let mut entry_count: usize = 0;
    let mut next_long_name: Option<String> = None;

    loop {
        match reader.read_exact(&mut header) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(format!("Erreur lecture tar.gz : {}", e)),
        }
        // Two consecutive zero blocks mark end-of-archive
        if header.iter().all(|&b| b == 0) {
            break;
        }
        entry_count += 1;
        if entry_count > MAX_EXTRACT_ENTRIES {
            return Err(format!(
                "Tar Bomb bloquée : trop d'entrées (> {}).",
                MAX_EXTRACT_ENTRIES
            ));
        }

        let size = parse_tar_octal(&header[124..136]);
        let mode = parse_tar_octal(&header[100..108]) as u32;
        let typeflag = header[156];
        let pad = (512 - (size % 512)) % 512;

        // GNU LongName ('L')
        if typeflag == b'L' {
            if size > 64 * 1024 {
                return Err("Tar-Slip bloqué : nom de fichier GNU trop long.".into());
            }
            let mut buf = vec![0u8; size as usize];
            reader.read_exact(&mut buf).map_err(|e| e.to_string())?;
            if pad > 0 {
                std::io::copy(&mut reader.by_ref().take(pad), &mut std::io::sink())
                    .map_err(|e| e.to_string())?;
            }
            next_long_name = Some(parse_tar_cstr(&buf));
            continue;
        }

        // PAX extended header ('x' / 'g') — extract `path=` if present
        if typeflag == b'x' || typeflag == b'g' {
            if size > 256 * 1024 {
                return Err("En-tête PAX trop volumineux.".into());
            }
            let mut buf = vec![0u8; size as usize];
            reader.read_exact(&mut buf).map_err(|e| e.to_string())?;
            if pad > 0 {
                std::io::copy(&mut reader.by_ref().take(pad), &mut std::io::sink())
                    .map_err(|e| e.to_string())?;
            }
            if typeflag == b'x' {
                let text = String::from_utf8_lossy(&buf);
                for line in text.lines() {
                    if let Some((_, kv)) = line.split_once(' ')
                        && let Some(p) = kv.strip_prefix("path=")
                    {
                        next_long_name = Some(p.to_string());
                    }
                }
            }
            continue;
        }

        let raw_name = if let Some(ln) = next_long_name.take() {
            ln
        } else {
            let name = parse_tar_cstr(&header[0..100]);
            let prefix = parse_tar_cstr(&header[345..500]);
            if prefix.is_empty() {
                name
            } else {
                format!("{}/{}", prefix, name)
            }
        };

        // Block hardlinks ('1') always; block symlinks ('2') for renderer, allow safe internal relative symlinks for privileged (Adoptium JRE)
        if typeflag == b'1' {
            return Err(format!(
                "Tar-Slip bloqué : lien dur interdit ({})",
                raw_name
            ));
        }
        if typeflag == b'2' {
            if enforce_renderer_guard {
                return Err(format!(
                    "Tar-Slip bloqué : lien symbolique/dur interdit ({})",
                    raw_name
                ));
            }
            let link_target = parse_tar_cstr(&header[157..257]);
            if link_target.starts_with('/') || link_target.starts_with('\\') {
                return Err(format!(
                    "Tar-Slip bloqué : lien symbolique absolu ({})",
                    raw_name
                ));
            }
            if let Some(rel) = sanitize_tar_rel_path(&raw_name)? {
                let target = normalize_lexical(&dst.join(&rel));
                if !is_under(&target, &dst) {
                    return Err(format!(
                        "Tar-Slip bloqué : sortie hors répertoire ({})",
                        raw_name
                    ));
                }
                if let Some(parent) = target.parent() {
                    let resolved_link = normalize_lexical(&parent.join(&link_target));
                    if !is_under(&resolved_link, &dst) {
                        return Err(format!(
                            "Tar-Slip bloqué : lien symbolique sortant ({})",
                            raw_name
                        ));
                    }
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    #[cfg(unix)]
                    {
                        let _ = fs::remove_file(&target);
                        let _ = std::os::unix::fs::symlink(&link_target, &target);
                    }
                }
            }
            if size > 0 {
                std::io::copy(&mut reader.by_ref().take(size), &mut std::io::sink())
                    .map_err(|e| e.to_string())?;
            }
            if pad > 0 {
                std::io::copy(&mut reader.by_ref().take(pad), &mut std::io::sink())
                    .map_err(|e| e.to_string())?;
            }
            continue;
        }

        let rel_opt = sanitize_tar_rel_path(&raw_name)?;
        if let Some(rel) = rel_opt {
            let target = normalize_lexical(&dst.join(&rel));
            if !is_under(&target, &dst) {
                return Err(format!(
                    "Tar-Slip bloqué : sortie hors répertoire ({})",
                    raw_name
                ));
            }
            let real_target = resolve_nearest_real_path(&target);
            if !is_under(&real_target, &real_dst) {
                return Err(format!(
                    "Tar-Slip bloqué : parent symbolique hors répertoire ({})",
                    raw_name
                ));
            }
            if typeflag == b'5' {
                fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                if size > 0 {
                    std::io::copy(&mut reader.by_ref().take(size), &mut std::io::sink())
                        .map_err(|e| e.to_string())?;
                }
            } else if typeflag == b'0' || typeflag == 0 {
                total_bytes = total_bytes.saturating_add(size);
                if total_bytes > MAX_UNCOMPRESSED_BYTES {
                    return Err("Zip Bomb bloquée (> 4 Gio)".into());
                }
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                if let Ok(meta) = fs::symlink_metadata(&target)
                    && meta.file_type().is_symlink()
                {
                    let _ = fs::remove_file(&target);
                }
                let mut out = fs::File::create(&target).map_err(|e| e.to_string())?;
                let copied = std::io::copy(&mut reader.by_ref().take(size), &mut out)
                    .map_err(|e| e.to_string())?;
                if copied != size {
                    return Err("Archive tar.gz tronquée.".into());
                }
                drop(out);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let perm = if (mode & 0o111) != 0 { 0o755 } else { 0o644 };
                    let _ = fs::set_permissions(&target, fs::Permissions::from_mode(perm));
                }
                #[cfg(not(unix))]
                {
                    let _ = mode;
                }
            } else if size > 0 {
                std::io::copy(&mut reader.by_ref().take(size), &mut std::io::sink())
                    .map_err(|e| e.to_string())?;
            }
        } else if size > 0 {
            std::io::copy(&mut reader.by_ref().take(size), &mut std::io::sink())
                .map_err(|e| e.to_string())?;
        }

        if pad > 0 {
            std::io::copy(&mut reader.by_ref().take(pad), &mut std::io::sink())
                .map_err(|e| e.to_string())?;
        }
    }

    Ok(json!({ "success": true }))
}

pub fn read_zip_text(zip_path: &str, entry_names: &[String]) -> Result<Value, String> {
    let src = assert_read_sandbox_opts(zip_path, true, false)?;
    let file = fs::File::open(&src).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| e.to_string())?;

    for name in entry_names {
        if let Ok(entry) = archive.by_name(name) {
            if entry.size() > MAX_TEXT_ENTRY_BYTES {
                return Err("Entrée ZIP trop volumineuse (> 10 Mio)".into());
            }
            let mut buf = Vec::new();
            entry
                .take(MAX_TEXT_ENTRY_BYTES + 1)
                .read_to_end(&mut buf)
                .map_err(|e| e.to_string())?;
            if buf.len() as u64 > MAX_TEXT_ENTRY_BYTES {
                return Err("Entrée ZIP trop volumineuse (> 10 Mio)".into());
            }
            let text = String::from_utf8_lossy(&buf).into_owned();
            // Format exact attendu par Electron : { success, text, file }
            return Ok(json!({ "success": true, "text": text, "file": name }));
        }
    }
    Ok(json!({ "success": false }))
}

pub fn read_zip_text_batch(items: &[Value], entry_names: &[String]) -> Value {
    if items.len() > MAX_BATCH_ITEMS {
        return json!({ "success": false, "results": {} });
    }
    let paths: Vec<&str> = items
        .iter()
        .filter_map(|item| {
            item.as_str()
                .or_else(|| item.get("path").and_then(|v| v.as_str()))
        })
        .collect();
    if paths.len() <= 4 {
        let mut results = Map::new();
        for path in paths {
            let v =
                read_zip_text(path, entry_names).unwrap_or_else(|_| json!({ "success": false }));
            results.insert(path.to_string(), v);
        }
        return json!({ "success": true, "results": results });
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8))
        .unwrap_or(4)
        .min(paths.len());
    let chunk_size = paths.len().div_ceil(workers);
    let mut results = Map::new();
    std::thread::scope(|s| {
        let handles: Vec<_> = paths
            .chunks(chunk_size)
            .map(|chunk| {
                s.spawn(move || {
                    chunk
                        .iter()
                        .map(|&path| {
                            let v = read_zip_text(path, entry_names)
                                .unwrap_or_else(|_| json!({ "success": false }));
                            (path.to_string(), v)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for h in handles {
            if let Ok(pairs) = h.join() {
                for (k, v) in pairs {
                    results.insert(k, v);
                }
            }
        }
    });
    json!({ "success": true, "results": results })
}

pub fn compress_folder(
    app: Option<&AppHandle>,
    src_dir: &str,
    dest_zip: &str,
    exclude: &[String],
) -> Result<Value, String> {
    let src = assert_read_sandbox_opts(src_dir, true, false)?;
    let dst = assert_renderer_write_sandbox(dest_zip, AccessMode::Write)?;
    if normalize_lexical(&src) == normalize_lexical(&safe_data_dir()) {
        return Err("La compression complète du dossier racine GensLauncher est interdite.".into());
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let mut files: Vec<(std::path::PathBuf, String)> = Vec::new();
    collect_files_recursive(&src, &src, exclude, &mut files)?;
    let total = files.len().max(1);

    static ZIP_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = ZIP_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp_dst = dst.with_extension(format!("zip.tmp.{}.{}.{}", std::process::id(), nanos, seq));
    let file = fs::File::create(&tmp_dst).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(std::io::BufWriter::new(file));
    let opts_deflate = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let opts_store = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

    for (idx, (path, rel)) in files.iter().enumerate() {
        let opts = if is_precompressed_ext(path) {
            opts_store
        } else {
            opts_deflate
        };
        if let Err(e) = zip.start_file(rel, opts) {
            drop(zip);
            let _ = fs::remove_file(&tmp_dst);
            return Err(e.to_string());
        }
        let mut f = match fs::File::open(path) {
            Ok(f) => f,
            Err(e) => {
                drop(zip);
                let _ = fs::remove_file(&tmp_dst);
                return Err(e.to_string());
            }
        };
        if let Err(e) = std::io::copy(&mut f, &mut zip) {
            drop(zip);
            let _ = fs::remove_file(&tmp_dst);
            return Err(e.to_string());
        }
        if let Some(handle) = app
            && (idx % 10 == 0 || idx + 1 == total)
        {
            let pct = (((idx + 1) as f64 / total as f64) * 100.0).round() as u64;
            let _ = handle.emit("zip-progress", json!({ "percent": pct }));
        }
    }
    if let Err(e) = zip.finish() {
        let _ = fs::remove_file(&tmp_dst);
        return Err(e.to_string());
    }
    rename_with_retry(&tmp_dst, &dst).inspect_err(|_| {
        let _ = fs::remove_file(&tmp_dst);
    })?;
    if let Some(handle) = app {
        let _ = handle.emit("zip-progress", json!({ "percent": 100 }));
    }
    Ok(json!({ "success": true }))
}

fn collect_files_recursive(
    base: &Path,
    current: &Path,
    exclude: &[String],
    out: &mut Vec<(std::path::PathBuf, String)>,
) -> Result<(), String> {
    for entry in fs::read_dir(current).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if ALWAYS_EXCLUDED_COMPRESS_NAMES
            .iter()
            .any(|ex| ex.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        if let Ok(rel_p) = path.strip_prefix(base) {
            let rel_norm = rel_p.to_string_lossy().replace('\\', "/").to_lowercase();
            if rel_norm == "horizon/auth" || rel_norm.starts_with("horizon/auth/") {
                continue;
            }
        }
        if exclude.iter().any(|ex| ex.eq_ignore_ascii_case(&name)) {
            continue;
        }
        if assert_renderer_path_allowed(&path, AccessMode::Read).is_err() {
            continue;
        }
        if meta.is_dir() {
            collect_files_recursive(base, &path, exclude, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(base)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((path, rel));
        }
    }
    Ok(())
}

/// Format a `SystemTime` as `YYYY-MM-DDTHH-MM-SS-mmmZ` (matching JS `toISOString().replace(/[:.]/g, "-")`).
fn format_backup_timestamp(t: std::time::SystemTime) -> String {
    let dur = t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let total_secs = dur.as_secs();
    let millis = dur.subsec_millis();
    let days = (total_secs / 86_400) as i64;
    let secs_of_day = total_secs % 86_400;
    let hour = secs_of_day / 3600;
    let min = (secs_of_day % 3600) / 60;
    let sec = secs_of_day % 60;

    // Howard Hinnant's civil_from_days algorithm (UTC, zero external dependencies)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!(
        "{:04}-{:02}-{:02}T{:02}-{:02}-{:02}-{:03}Z",
        year, m, d, hour, min, sec, millis
    )
}

/// Compress every world directory in `<inst_dir>/saves` into `<inst_dir>/backups` and rotate old auto-backups.
pub fn auto_backup_instance(
    app: Option<&AppHandle>,
    inst_dir: &str,
    limit: usize,
) -> Result<Value, String> {
    let root = assert_renderer_write_sandbox(inst_dir, AccessMode::Write)?;
    let saves_dir = root.join("saves");
    if !saves_dir.is_dir() {
        return Ok(json!({ "success": true, "created": [] }));
    }

    let mut save_dirs: Vec<(String, std::path::PathBuf)> = Vec::new();
    for entry in fs::read_dir(&saves_dir)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let p = entry.path();
        if let Ok(meta) = fs::symlink_metadata(&p)
            && !meta.file_type().is_symlink()
            && meta.is_dir()
            && let Ok(name) = entry.file_name().into_string()
        {
            save_dirs.push((name, p));
        }
    }
    if save_dirs.is_empty() {
        return Ok(json!({ "success": true, "created": [] }));
    }

    let backup_dir = root.join("backups");
    fs::create_dir_all(&backup_dir).map_err(|e| e.to_string())?;

    let keep = limit.clamp(1, 100);
    let ts = format_backup_timestamp(std::time::SystemTime::now());
    let mut created: Vec<String> = Vec::new();

    for (save_name, save_path) in save_dirs {
        let zip_path = backup_dir.join(format!("{}_backup_auto_{}.zip", save_name, ts));
        let zip_str = zip_path.to_string_lossy().to_string();
        compress_folder(app, &save_path.to_string_lossy(), &zip_str, &[])?;
        created.push(zip_str);

        let prefix = format!("{}_backup_auto_", save_name);
        let mut backups: Vec<(std::path::PathBuf, std::time::SystemTime)> = Vec::new();
        if let Ok(entries) = fs::read_dir(&backup_dir) {
            for entry in entries.flatten() {
                if let Ok(fname) = entry.file_name().into_string()
                    && fname.starts_with(&prefix)
                    && fname.ends_with(".zip")
                {
                    let p = entry.path();
                    let mtime = fs::metadata(&p)
                        .and_then(|m| m.modified())
                        .unwrap_or(std::time::UNIX_EPOCH);
                    backups.push((p, mtime));
                }
            }
        }
        backups.sort_by_key(|b| std::cmp::Reverse(b.1));
        for (old_path, _) in backups.into_iter().skip(keep) {
            let _ = fs::remove_file(old_path);
        }
    }

    Ok(json!({ "success": true, "created": created }))
}

fn extract_ver_after(haystack: &str, needle: &str, allow_dash: bool) -> String {
    let Some(idx) = haystack.find(needle) else {
        return String::new();
    };
    let rest = haystack[idx + needle.len()..].trim_start_matches(['-', '_', ' ']);
    rest.chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || (allow_dash && *c == '-'))
        .collect::<String>()
        .trim_end_matches(['.', '-'])
        .to_string()
}

/// Detect the mod loader (`neoforge`, `forge`, `fabric`, `quilt`, or `vanilla`)
/// and optional loader version from an extracted modpack/instance directory.
pub fn detect_loader_from_folder(inst_dir: &str) -> Result<Value, String> {
    let root = assert_read_sandbox_opts(inst_dir, true, false)?;
    let mods_dir = root.join("mods");
    if mods_dir.is_dir()
        && let Ok(entries) = fs::read_dir(&mods_dir)
    {
        for entry in entries.flatten() {
            let Ok(raw_name) = entry.file_name().into_string() else {
                continue;
            };
            let jar_name = raw_name.to_lowercase();
            if jar_name.starts_with("neoforge-") || jar_name.contains("neoforge") {
                let ver = extract_ver_after(&jar_name, "neoforge", false);
                return Ok(json!({ "loader": "neoforge", "loaderVersion": ver }));
            }
            if jar_name.starts_with("forge-")
                || (jar_name.contains("forge") && jar_name.contains("universal"))
            {
                let ver = extract_ver_after(&jar_name, "forge", true);
                return Ok(json!({ "loader": "forge", "loaderVersion": ver }));
            }
            if jar_name.starts_with("fabric-api") || jar_name == "fabric-loader.jar" {
                let ver = extract_ver_after(&jar_name, "fabric", false);
                return Ok(json!({ "loader": "fabric", "loaderVersion": ver }));
            }
            if jar_name.starts_with("quilt-") || jar_name.contains("quilt-loader") {
                let ver = extract_ver_after(&jar_name, "quilt", false);
                return Ok(json!({ "loader": "quilt", "loaderVersion": ver }));
            }
        }
    }

    if root.join("fabric.mod.json").is_file() {
        return Ok(json!({ "loader": "fabric", "loaderVersion": "" }));
    }
    if root.join("quilt.mod.json").is_file() {
        return Ok(json!({ "loader": "quilt", "loaderVersion": "" }));
    }
    let mods_toml = root.join("META-INF").join("mods.toml");
    if mods_toml.is_file()
        && let Ok(content) = fs::read_to_string(&mods_toml)
    {
        if content.contains("neoforge") {
            return Ok(json!({ "loader": "neoforge", "loaderVersion": "" }));
        }
        return Ok(json!({ "loader": "forge", "loaderVersion": "" }));
    }

    Ok(json!({ "loader": "vanilla", "loaderVersion": "" }))
}

/// Recursively copy top-level entries from `src_dir` into `dest_dir` (no symlinks),
/// skipping any entry whose lowercase filename is in `blocked_names`.
pub fn copy_filtered_overrides(
    src_dir: &str,
    dest_dir: &str,
    blocked_names: &[String],
) -> Result<u64, String> {
    let src = assert_read_sandbox_opts(src_dir, true, false)?;
    if !src.is_dir() {
        return Ok(0);
    }
    let dst = assert_renderer_write_sandbox(dest_dir, AccessMode::Write)?;
    fs::create_dir_all(&dst).map_err(|e| e.to_string())?;

    let blocked: std::collections::HashSet<String> =
        blocked_names.iter().map(|s| s.to_lowercase()).collect();

    let mut copied: u64 = 0;
    for entry in fs::read_dir(&src).map_err(|e| e.to_string())?.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if blocked.contains(&name.to_lowercase()) {
            continue;
        }
        let meta = match fs::symlink_metadata(entry.path()) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if assert_renderer_path_allowed(&entry.path(), AccessMode::Read).is_err() {
            continue;
        }
        let target = normalize_lexical(&dst.join(&name));
        if !is_under(&target, &dst) {
            continue;
        }
        if meta.is_dir() {
            copy_dir_no_symlinks_guarded(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target).map_err(|e| e.to_string())?;
        }
        copied += 1;
    }
    Ok(copied)
}
