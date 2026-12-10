//! Sandboxed filesystem IPC handlers matching src/main/ipc-fs.js contract ({ ok, data, error }).

use crate::encoding::{base64_decode, base64_encode, hex_decode, hex_encode};
use crate::sandbox::{
    AccessMode, assert_read_sandbox_opts, assert_renderer_write_sandbox,
    copy_dir_no_symlinks_guarded, rename_with_retry, write_atomic,
};
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::time::UNIX_EPOCH;

const MAX_IPC_READ_BYTES: u64 = 64 * 1024 * 1024; // 64 MiB anti-OOM

fn ok(data: Value) -> Value {
    json!({ "ok": true, "data": data })
}

fn err(msg: impl Into<String>, code: Option<&str>) -> Value {
    json!({ "ok": false, "error": { "message": msg.into(), "code": code } })
}

pub(crate) fn io_err_code(e: &std::io::Error) -> &'static str {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::NotFound => "ENOENT",
        ErrorKind::PermissionDenied => "EACCES",
        ErrorKind::AlreadyExists => "EEXIST",
        ErrorKind::IsADirectory => "EISDIR",
        ErrorKind::NotADirectory => "ENOTDIR",
        ErrorKind::DirectoryNotEmpty => "ENOTEMPTY",
        ErrorKind::InvalidInput => "EINVAL",
        _ => "EIO",
    }
}

fn validate_encoding(enc: Option<&str>) -> Result<Option<String>, String> {
    let Some(raw) = enc else { return Ok(None) };
    let low = raw.to_lowercase();
    if matches!(
        low.as_str(),
        "utf8" | "utf-8" | "base64" | "hex" | "latin1" | "ascii"
    ) {
        Ok(Some(low))
    } else {
        Err(format!("Encodage non autorisé : {}", raw))
    }
}

fn decode_write_payload(data_val: Option<&Value>, enc: Option<&str>) -> Result<Vec<u8>, String> {
    if let Some(s) = data_val.and_then(|v| v.as_str()) {
        match enc {
            Some("base64") => base64_decode(s),
            Some("hex") => hex_decode(s),
            Some("latin1") => Ok(s.chars().map(|c| (c as u32 & 0xFF) as u8).collect()),
            _ => Ok(s.as_bytes().to_vec()),
        }
    } else if let Some(b64) = data_val
        .and_then(|v| v.get("__bytes_b64"))
        .and_then(|v| v.as_str())
    {
        base64_decode(b64)
    } else if let Some(arr) = data_val.and_then(|v| v.as_array()) {
        Ok(arr
            .iter()
            .filter_map(|x| x.as_u64().map(|n| n as u8))
            .collect())
    } else {
        Ok(Vec::new())
    }
}

pub fn fs_exists(path_str: &str) -> Value {
    match assert_read_sandbox_opts(path_str, true, true) {
        Ok(p) => ok(json!(p.exists())),
        Err(_) => ok(json!(false)),
    }
}

pub fn fs_read_file(path_str: &str, enc_raw: Option<&str>) -> Value {
    let p = match assert_read_sandbox_opts(path_str, true, false) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    let enc = match validate_encoding(enc_raw) {
        Ok(e) => e,
        Err(e) => return err(e, Some("EINVAL")),
    };
    if let Ok(meta) = fs::metadata(&p)
        && meta.is_file()
        && meta.len() > MAX_IPC_READ_BYTES
    {
        return err(
            format!(
                "Fichier trop volumineux pour fs:readFile ({} octets > {}). Utilisez fs:readTail.",
                meta.len(),
                MAX_IPC_READ_BYTES
            ),
            Some("EFBIG"),
        );
    }
    match fs::read(&p) {
        Ok(bytes) => match enc.as_deref() {
            Some("utf8") | Some("utf-8") | Some("ascii") => {
                ok(json!(String::from_utf8_lossy(&bytes).into_owned()))
            }
            Some("latin1") => {
                let s: String = bytes.iter().map(|&b| b as char).collect();
                ok(json!(s))
            }
            Some("base64") => ok(json!(base64_encode(&bytes))),
            Some("hex") => ok(json!(hex_encode(&bytes))),
            _ => ok(json!({ "__bytes_b64": base64_encode(&bytes) })),
        },
        Err(e) => err(e.to_string(), Some(io_err_code(&e))),
    }
}

pub fn fs_read_tail(path_str: &str, max_bytes: Option<u64>) -> Value {
    let p = match assert_read_sandbox_opts(path_str, true, false) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    let req = max_bytes.unwrap_or(512 * 1024);
    let limit = req.clamp(1024, 2 * 1024 * 1024);
    match fs::File::open(&p) {
        Ok(mut f) => {
            let len = f.metadata().map(|m| m.len()).unwrap_or(0);
            let start = len.saturating_sub(limit);
            if let Err(e) = f.seek(SeekFrom::Start(start)) {
                return err(e.to_string(), Some(io_err_code(&e)));
            }
            let mut buf = Vec::new();
            if let Err(e) = f.take(limit).read_to_end(&mut buf) {
                return err(e.to_string(), Some(io_err_code(&e)));
            }
            ok(json!(String::from_utf8_lossy(&buf).into_owned()))
        }
        Err(e) => err(e.to_string(), Some(io_err_code(&e))),
    }
}

pub fn fs_write_file(path_str: &str, data: &Value, enc_raw: Option<&str>) -> Value {
    let p = match assert_renderer_write_sandbox(path_str, AccessMode::Write) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    let enc = match validate_encoding(enc_raw) {
        Ok(e) => e,
        Err(e) => return err(e, Some("EINVAL")),
    };
    let bytes = match decode_write_payload(Some(data), enc.as_deref()) {
        Ok(b) => b,
        Err(e) => return err(e, Some("EINVAL")),
    };
    match write_atomic(&p, &bytes) {
        Ok(()) => ok(Value::Null),
        Err(e) => err(e, Some("EIO")),
    }
}

pub fn fs_append_file(path_str: &str, data: &Value, enc_raw: Option<&str>) -> Value {
    let p = match assert_renderer_write_sandbox(path_str, AccessMode::Write) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    let enc = match validate_encoding(enc_raw) {
        Ok(e) => e,
        Err(e) => return err(e, Some("EINVAL")),
    };
    let bytes = match decode_write_payload(Some(data), enc.as_deref()) {
        Ok(b) => b,
        Err(e) => return err(e, Some("EINVAL")),
    };
    if let Ok(meta) = fs::symlink_metadata(&p)
        && meta.file_type().is_symlink()
    {
        return err("Écriture sur lien symbolique bloquée.", Some("EACCES"));
    }
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    match fs::OpenOptions::new().create(true).append(true).open(&p) {
        Ok(mut f) => match f.write_all(&bytes) {
            Ok(()) => ok(Value::Null),
            Err(e) => err(e.to_string(), Some(io_err_code(&e))),
        },
        Err(e) => err(e.to_string(), Some(io_err_code(&e))),
    }
}

pub fn fs_readdir(path_str: &str) -> Value {
    let p = match assert_read_sandbox_opts(path_str, true, false) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    match fs::read_dir(&p) {
        Ok(entries) => {
            let names: Vec<String> = entries
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .collect();
            ok(json!(names))
        }
        Err(e) => err(e.to_string(), Some(io_err_code(&e))),
    }
}

pub fn fs_stat(path_str: &str) -> Value {
    let p = match assert_read_sandbox_opts(path_str, true, true) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    match fs::metadata(&p) {
        Ok(m) => {
            let mtime_ms = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let btime_ms = m
                .created()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(mtime_ms);
            ok(json!({
                "isDirectory": m.is_dir(),
                "isFile": m.is_file(),
                "size": m.len(),
                "mtime": mtime_ms,
                "mtimeMs": mtime_ms,
                "birthtime": btime_ms
            }))
        }
        Err(e) => err(e.to_string(), Some(io_err_code(&e))),
    }
}

pub fn fs_mkdir(path_str: &str, recursive: bool) -> Value {
    let p = match assert_renderer_write_sandbox(path_str, AccessMode::Write) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    let res = if recursive {
        fs::create_dir_all(&p)
    } else {
        fs::create_dir(&p)
    };
    match res {
        Ok(()) => ok(Value::Null),
        Err(e) => err(e.to_string(), Some(io_err_code(&e))),
    }
}

pub fn fs_rm(path_str: &str, recursive: bool, force: bool) -> Value {
    let p = match assert_renderer_write_sandbox(path_str, AccessMode::Delete) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    let Ok(meta) = fs::symlink_metadata(&p) else {
        if force {
            return ok(Value::Null);
        }
        return err("Fichier ou dossier introuvable", Some("ENOENT"));
    };
    let res = if meta.file_type().is_symlink() {
        fs::remove_file(&p)
    } else if meta.is_dir() {
        if recursive {
            fs::remove_dir_all(&p)
        } else {
            fs::remove_dir(&p)
        }
    } else {
        fs::remove_file(&p)
    };
    match res {
        Ok(()) => ok(Value::Null),
        Err(e) => err(e.to_string(), Some(io_err_code(&e))),
    }
}

pub fn fs_unlink(path_str: &str) -> Value {
    let p = match assert_renderer_write_sandbox(path_str, AccessMode::Delete) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    match fs::remove_file(&p) {
        Ok(()) => ok(Value::Null),
        Err(e) => err(e.to_string(), Some(io_err_code(&e))),
    }
}

pub fn fs_rename(old_path: &str, new_path: &str) -> Value {
    let src = match assert_renderer_write_sandbox(old_path, AccessMode::Delete) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    let dst = match assert_renderer_write_sandbox(new_path, AccessMode::Write) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    match rename_with_retry(&src, &dst) {
        Ok(()) => ok(Value::Null),
        Err(e) => err(e, Some("EIO")),
    }
}

pub fn fs_copy_file(src_str: &str, dst_str: &str) -> Value {
    let src = match assert_read_sandbox_opts(src_str, true, false) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    let dst = match assert_renderer_write_sandbox(dst_str, AccessMode::Write) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    if let Ok(meta) = fs::symlink_metadata(&dst)
        && meta.file_type().is_symlink()
    {
        return err("Copie vers un lien symbolique bloquée.", Some("EACCES"));
    }
    if let Some(parent) = dst.parent() {
        let _ = fs::create_dir_all(parent);
    }
    match fs::copy(&src, &dst) {
        Ok(_) => ok(Value::Null),
        Err(e) => err(e.to_string(), Some(io_err_code(&e))),
    }
}

pub fn fs_cp(src_str: &str, dst_str: &str) -> Value {
    let src = match assert_read_sandbox_opts(src_str, true, false) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    let dst = match assert_renderer_write_sandbox(dst_str, AccessMode::Write) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    if let Ok(meta) = fs::symlink_metadata(&src)
        && meta.file_type().is_symlink()
    {
        return err(
            "Copie de lien symbolique bloquée (dereference: false).",
            Some("EACCES"),
        );
    }
    if let Ok(meta) = fs::symlink_metadata(&dst)
        && meta.file_type().is_symlink()
    {
        return err("Copie vers un lien symbolique bloquée.", Some("EACCES"));
    }
    let res = if src.is_dir() {
        copy_dir_no_symlinks_guarded(&src, &dst)
    } else {
        fs::copy(&src, &dst).map(|_| ()).map_err(|e| e.to_string())
    };
    match res {
        Ok(()) => ok(Value::Null),
        Err(e) => err(e, Some("EIO")),
    }
}

pub fn fs_access(path_str: &str) -> Value {
    match assert_read_sandbox_opts(path_str, true, true) {
        Ok(p) if p.exists() => ok(Value::Null),
        Ok(_) => err("Fichier introuvable", Some("ENOENT")),
        Err(e) => err(e, Some("EACCES")),
    }
}

pub fn fs_chmod(path_str: &str, mode_val: Option<&Value>) -> Value {
    let p = match assert_renderer_write_sandbox(path_str, AccessMode::Write) {
        Ok(p) => p,
        Err(e) => return err(e, Some("EACCES")),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = mode_val
            .and_then(|v| v.as_u64())
            .or_else(|| {
                mode_val
                    .and_then(|v| v.as_str())
                    .and_then(|s| u64::from_str_radix(s.trim_start_matches("0o"), 8).ok())
            })
            .unwrap_or(0o644) as u32;
        match fs::set_permissions(&p, fs::Permissions::from_mode(mode & 0o777)) {
            Ok(()) => ok(Value::Null),
            Err(e) => err(e.to_string(), Some(io_err_code(&e))),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (p, mode_val);
        ok(Value::Null)
    }
}

#[cfg(test)]
pub fn handle_fs(channel: &str, args: &Value) -> Value {
    let a = args.as_array().map(|v| v.as_slice()).unwrap_or(&[]);
    let path_str = a.first().and_then(|v| v.as_str()).unwrap_or("");

    match channel {
        "fs:exists" => fs_exists(path_str),
        "fs:readFile" => fs_read_file(path_str, a.get(1).and_then(|v| v.as_str())),
        "fs:readTail" => fs_read_tail(path_str, a.get(1).and_then(|v| v.as_u64())),
        "fs:writeFile" => fs_write_file(
            path_str,
            a.get(1).unwrap_or(&Value::Null),
            a.get(2).and_then(|v| v.as_str()),
        ),
        "fs:appendFile" => fs_append_file(
            path_str,
            a.get(1).unwrap_or(&Value::Null),
            a.get(2).and_then(|v| v.as_str()),
        ),
        "fs:readdir" => fs_readdir(path_str),
        "fs:stat" => fs_stat(path_str),
        "fs:mkdir" => fs_mkdir(
            path_str,
            a.get(1)
                .and_then(|v| v.get("recursive"))
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
        ),
        "fs:rm" => {
            let opts = a.get(1);
            let recursive = opts
                .and_then(|v| v.get("recursive"))
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let force = opts
                .and_then(|v| v.get("force"))
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            fs_rm(path_str, recursive, force)
        }
        "fs:unlink" => fs_unlink(path_str),
        "fs:rename" => fs_rename(path_str, a.get(1).and_then(|v| v.as_str()).unwrap_or("")),
        "fs:copyFile" => fs_copy_file(path_str, a.get(1).and_then(|v| v.as_str()).unwrap_or("")),
        "fs:cp" => fs_cp(path_str, a.get(1).and_then(|v| v.as_str()).unwrap_or("")),
        "fs:access" => fs_access(path_str),
        "fs:chmod" => fs_chmod(path_str, a.get(1)),
        _ => err(format!("Canal fs inconnu: {}", channel), Some("EINVAL")),
    }
}

/// Copy `default_options.txt` (and optionally `default_servers.dat`) from `$DATA` into `<instance_dir>`.
pub fn inject_default_instance_files(
    instance_dir: &str,
    overwrite: bool,
    include_servers: bool,
) -> Result<bool, String> {
    let dst_dir = assert_renderer_write_sandbox(instance_dir, AccessMode::Write)?;
    fs::create_dir_all(&dst_dir).map_err(|e| e.to_string())?;
    let data_dir = crate::sandbox::safe_data_dir();

    let mut copied_any = false;
    let pairs: Vec<(&str, &str)> = if include_servers {
        vec![
            ("default_options.txt", "options.txt"),
            ("default_servers.dat", "servers.dat"),
        ]
    } else {
        vec![("default_options.txt", "options.txt")]
    };

    for (src_name, dst_name) in pairs {
        let src = data_dir.join(src_name);
        let dst = dst_dir.join(dst_name);
        if src.is_file() && (overwrite || !dst.exists()) && fs::copy(&src, &dst).is_ok() {
            copied_any = true;
        }
    }
    Ok(copied_any)
}

/// Return `true` when `<instance_dir>/libraries` exists and contains at least one entry.
pub fn has_instance_libraries(instance_dir: &str) -> Result<bool, String> {
    let root = assert_read_sandbox_opts(instance_dir, true, false)?;
    let libs_dir = root.join("libraries");
    if !libs_dir.is_dir() {
        return Ok(false);
    }
    let mut entries = fs::read_dir(&libs_dir).map_err(|e| e.to_string())?;
    Ok(entries.next().is_some())
}

/// Save or clear `$DATA/default_options.txt` or `$DATA/default_servers.dat` from an instance directory.
pub fn set_default_instance_profile(
    kind: &str,
    instance_dir: Option<&str>,
) -> Result<bool, String> {
    let (src_name, dst_name) = match kind {
        "options" => ("options.txt", "default_options.txt"),
        "servers" => ("servers.dat", "default_servers.dat"),
        _ => return Err(format!("Type de profil par défaut invalide: {}", kind)),
    };
    let dst = crate::sandbox::safe_data_dir().join(dst_name);
    let Some(dir_str) = instance_dir.map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        if dst.is_file() {
            fs::remove_file(&dst).map_err(|e| e.to_string())?;
        }
        return Ok(true);
    };

    let inst_root = assert_read_sandbox_opts(dir_str, true, false)?;
    let src = inst_root.join(src_name);
    if !src.is_file() {
        return Ok(false);
    }
    fs::copy(&src, &dst).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Load `skin-cache.json` and `custom-skins.json` from `$DATA` in a single IPC call.
pub fn load_skin_caches() -> Value {
    let data_dir = crate::sandbox::safe_data_dir();
    let read_map = |name: &str| -> Value {
        let p = data_dir.join(name);
        if p.is_file()
            && let Ok(txt) = fs::read_to_string(&p)
            && let Ok(v) = serde_json::from_str::<Value>(&txt)
            && v.is_object()
        {
            return v;
        }
        json!({})
    };
    json!({
        "skinCache": read_map("skin-cache.json"),
        "customSkinCache": read_map("custom-skins.json"),
    })
}

/// Inspect `<instance_dir>/instance.json` or fall back to scanning `<instance_dir>/versions/`
/// to infer Minecraft version and loader for a cloud-restored instance.
pub fn inspect_instance_folder(instance_dir: &str) -> Result<Value, String> {
    let root = assert_read_sandbox_opts(instance_dir, true, false)?;
    let json_path = root.join("instance.json");
    if json_path.is_file()
        && let Ok(txt) = fs::read_to_string(&json_path)
        && let Ok(parsed) = serde_json::from_str::<Value>(&txt)
        && parsed.is_object()
    {
        return Ok(json!({
            "foundJson": true,
            "instanceJson": parsed,
            "detectedVersion": Value::Null,
            "detectedLoader": Value::Null,
        }));
    }

    let mut d_ver = "1.20.4".to_string();
    let mut d_loader = "vanilla".to_string();
    let v_dir = root.join("versions");
    if v_dir.is_dir()
        && let Ok(entries) = fs::read_dir(&v_dir)
        && let Some(first) = entries.flatten().next()
        && let Ok(name) = first.file_name().into_string()
    {
        let low = name.to_lowercase();
        let (maj, min, pat) = crate::game::parse_mc_version(&low);
        if (maj == 1 && min > 0) || maj >= 26 {
            d_ver = if pat > 0 {
                format!("{}.{}.{}", maj, min, pat)
            } else {
                format!("{}.{}", maj, min)
            };
        }
        if low.contains("fabric") {
            d_loader = "fabric".into();
        } else if low.contains("neoforge") {
            d_loader = "neoforge".into();
        } else if low.contains("forge") {
            d_loader = "forge".into();
        } else if low.contains("quilt") {
            d_loader = "quilt".into();
        }
    }

    Ok(json!({
        "foundJson": false,
        "instanceJson": Value::Null,
        "detectedVersion": d_ver,
        "detectedLoader": d_loader,
    }))
}

/// Return `{ "path": String, "mtimeMs": u64 }` for the first `icon.<ext>` found inside `<instance_dir>`.
pub fn find_instance_icon(instance_dir: &str) -> Result<Option<Value>, String> {
    let root = assert_read_sandbox_opts(instance_dir, true, false)?;
    for ext in ["png", "jpg", "jpeg", "gif", "webp", "bmp"] {
        let cand = root.join(format!("icon.{}", ext));
        if cand.is_file() {
            let mtime_ms = fs::metadata(&cand)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            return Ok(Some(json!({
                "path": cand.to_string_lossy().to_string(),
                "mtimeMs": mtime_ms
            })));
        }
    }
    Ok(None)
}

/// Remove `icon.<ext>` files inside `<instance_dir>`, optionally preserving `except_ext` (e.g. `".png"`).
pub fn clean_instance_icons(instance_dir: &str, except_ext: Option<&str>) -> Result<u64, String> {
    let root = assert_renderer_write_sandbox(instance_dir, AccessMode::Delete)?;
    let skip = except_ext
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_default();
    let mut removed: u64 = 0;
    for ext in [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"] {
        if !skip.is_empty() && ext == skip {
            continue;
        }
        let cand = root.join(format!("icon{}", ext));
        if cand.is_file() && fs::remove_file(&cand).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

fn validate_content_subdir(subdir: &str) -> Result<std::path::PathBuf, String> {
    match subdir {
        "mods" | "shaderpacks" | "resourcepacks" | "datapacks" => {
            Ok(std::path::PathBuf::from(subdir))
        }
        _ => {
            if let Some(rest) = subdir.strip_prefix("saves/")
                && let Some(world) = rest.strip_suffix("/datapacks")
                && !world.is_empty()
                && !world.contains('/')
                && !world.contains('\\')
                && !world.contains("..")
            {
                return Ok(std::path::PathBuf::from("saves")
                    .join(world)
                    .join("datapacks"));
            }
            Err(format!("Sous-dossier de contenu non autorisé: {}", subdir))
        }
    }
}

/// List world directory names inside `<instance_dir>/saves`.
pub fn list_instance_worlds(instance_dir: &str) -> Result<Vec<String>, String> {
    let inst_root = assert_read_sandbox_opts(instance_dir, true, false)?;
    let saves_dir = inst_root.join("saves");
    if !saves_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut worlds = Vec::new();
    for entry in fs::read_dir(&saves_dir)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        if entry.path().is_dir()
            && let Ok(name) = entry.file_name().into_string()
        {
            worlds.push(name);
        }
    }
    Ok(worlds)
}

fn validate_content_filename(name: &str) -> Result<&str, String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return Err("Nom de fichier invalide.".into());
    }
    Ok(trimmed)
}

/// List content files (e.g. `.zip` / `.jar`, including `.disabled`) in `<instance_dir>/<subdir>`.
pub fn list_instance_content(
    instance_dir: &str,
    subdir: &str,
    extensions: &[String],
) -> Result<Value, String> {
    let safe_sub = validate_content_subdir(subdir)?;
    let inst_root = assert_renderer_write_sandbox(instance_dir, AccessMode::Write)?;
    let dir = inst_root.join(safe_sub);
    if subdir.starts_with("saves/") {
        if !dir.is_dir() {
            return Ok(Value::Array(Vec::new()));
        }
    } else {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    }

    let is_datapacks = subdir == "datapacks" || subdir.ends_with("/datapacks");
    let mut items: Vec<Value> = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
        let Ok(fname) = entry.file_name().into_string() else {
            continue;
        };
        let entry_path = entry.path();
        if entry_path.is_file() {
            let low = fname.to_lowercase();
            let matches = extensions.iter().any(|ext| {
                let e = ext.to_lowercase();
                low.ends_with(&e) || low.ends_with(&format!("{}.disabled", e))
            });
            if matches {
                let enabled = !low.ends_with(".disabled");
                items.push(json!({ "fileName": fname, "enabled": enabled }));
            }
        } else if is_datapacks && entry_path.is_dir() && entry_path.join("pack.mcmeta").is_file() {
            let low = fname.to_lowercase();
            let enabled = !low.ends_with(".disabled");
            items.push(json!({ "fileName": fname, "enabled": enabled }));
        }
    }
    items.sort_by(|a, b| {
        let sa = a.get("fileName").and_then(|v| v.as_str()).unwrap_or("");
        let sb = b.get("fileName").and_then(|v| v.as_str()).unwrap_or("");
        sa.to_lowercase().cmp(&sb.to_lowercase())
    });
    Ok(Value::Array(items))
}

/// Toggle `.disabled` suffix on a content file inside `<instance_dir>/<subdir>`.
pub fn toggle_instance_content(
    instance_dir: &str,
    subdir: &str,
    file_name: &str,
    enabled: bool,
) -> Result<(), String> {
    let safe_sub = validate_content_subdir(subdir)?;
    let safe_file = validate_content_filename(file_name)?;
    let inst_root = assert_renderer_write_sandbox(instance_dir, AccessMode::Write)?;
    let dir = inst_root.join(safe_sub);
    let src = dir.join(safe_file);
    let dest_name = if enabled {
        safe_file
            .strip_suffix(".disabled")
            .unwrap_or(safe_file)
            .to_string()
    } else if safe_file.ends_with(".disabled") {
        safe_file.to_string()
    } else {
        format!("{}.disabled", safe_file)
    };
    let is_datapacks = subdir == "datapacks" || subdir.ends_with("/datapacks");
    let dst = dir.join(dest_name);
    if src != dst && (src.is_file() || (is_datapacks && src.is_dir())) {
        rename_with_retry(&src, &dst)?;
    }
    Ok(())
}

/// Delete a content file inside `<instance_dir>/<subdir>`.
pub fn delete_instance_content(
    instance_dir: &str,
    subdir: &str,
    file_name: &str,
) -> Result<bool, String> {
    let safe_sub = validate_content_subdir(subdir)?;
    let safe_file = validate_content_filename(file_name)?;
    let inst_root = assert_renderer_write_sandbox(instance_dir, AccessMode::Delete)?;
    let is_datapacks = subdir == "datapacks" || subdir.ends_with("/datapacks");
    let target = inst_root.join(safe_sub).join(safe_file);
    if is_datapacks && target.is_dir() {
        fs::remove_dir_all(&target).map_err(|e| e.to_string())?;
        return Ok(true);
    }
    if !target.is_file() {
        return Ok(false);
    }
    fs::remove_file(&target).map_err(|e| e.to_string())?;
    Ok(true)
}
