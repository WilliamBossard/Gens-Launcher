//! Native OS utilities: persistent main-process logging, memory info, Tauri Opener / Clipboard,
//! strict passive-file open_path, folder size, instance duplication, shortcuts, and diagnostics.

mod diagnostics;
mod process;
mod shortcuts;

#[cfg(test)]
pub use diagnostics::redact_diagnostic_log;
pub use diagnostics::{analyze_crash, collect_crash_logs, export_diagnostic};
pub use process::{is_pid_alive, is_pid_matching_names, terminate_pid};
pub use shortcuts::{
    check_shortcut_exists, create_desktop_shortcut, delete_desktop_shortcut, update_jump_list,
};
#[cfg(test)]
pub use shortcuts::{percent_encode_component, sanitize_shortcut_name};

use crate::sandbox::{
    AccessMode, assert_read_sandbox_opts, assert_renderer_write_sandbox, folder_size, safe_data_dir,
};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::AppHandle;
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};
use tauri_plugin_opener::OpenerExt;
use url::Url;
const ALLOWED_OPEN_EXTENSIONS: &[&str] = &[
    "png",
    "jpg",
    "jpeg",
    "webp",
    "gif",
    "bmp",
    "log",
    "txt",
    "json",
    "toml",
    "cfg",
    "properties",
    "mcmeta",
];

const MAX_CLIPBOARD_BYTES: usize = 1024 * 1024; // 1 MiB
const MAX_MAIN_LOG_BYTES: usize = 5 * 1024 * 1024; // 5 MiB (matches Node rotation threshold)
const MAX_KEPT_MAIN_LOGS: usize = 4;

struct MainLogger {
    file: Option<fs::File>,
    written: usize,
    rotations: u32,
}

fn logger_cell() -> &'static Mutex<MainLogger> {
    static LOGGER: OnceLock<Mutex<MainLogger>> = OnceLock::new();
    LOGGER.get_or_init(|| {
        Mutex::new(MainLogger {
            file: None,
            written: 0,
            rotations: 0,
        })
    })
}

/// Keep only the `keep` most recent `main-process_*.log` files in `logs_dir`.
pub fn prune_old_main_logs(logs_dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(logs_dir) else {
        return;
    };
    let mut logs: Vec<(PathBuf, SystemTime)> = Vec::new();
    for entry in entries.flatten() {
        if let Ok(name) = entry.file_name().into_string()
            && name.starts_with("main-process_")
            && name.ends_with(".log")
        {
            let p = entry.path();
            let mtime = fs::metadata(&p)
                .and_then(|m| m.modified())
                .unwrap_or(UNIX_EPOCH);
            logs.push((p, mtime));
        }
    }
    logs.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
    for (old_path, _) in logs.into_iter().skip(keep) {
        let _ = fs::remove_file(old_path);
    }
}

fn open_new_main_log(logs_dir: &Path, rotation: u32) -> Option<(fs::File, usize)> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let fname = if rotation == 0 {
        format!("main-process_{}.log", ts)
    } else {
        format!("main-process_{}_rot{}.log", ts, rotation)
    };
    let log_path = logs_dir.join(fname);
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .ok()?;
    let header = if rotation == 0 {
        format!(
            "--- Gens Launcher Rust Main Log v{} (ts={}) ---\n",
            env!("CARGO_PKG_VERSION"),
            ts
        )
    } else {
        format!(
            "--- Gens Launcher Rust Main Log (Rotation #{}) v{} (ts={}) ---\n",
            rotation,
            env!("CARGO_PKG_VERSION"),
            ts
        )
    };
    let _ = f.write_all(header.as_bytes());
    Some((f, header.len()))
}

pub fn init_main_log() {
    let logs_dir = safe_data_dir().join("logs");
    if fs::create_dir_all(&logs_dir).is_err() {
        return;
    }
    if let Some((f, written)) = open_new_main_log(&logs_dir, 0)
        && let Ok(mut guard) = logger_cell().lock()
    {
        guard.written = written;
        guard.rotations = 0;
        guard.file = Some(f);
    }
    prune_old_main_logs(&logs_dir, MAX_KEPT_MAIN_LOGS);
}

pub fn main_log(msg: &str) {
    if let Ok(mut guard) = logger_cell().lock() {
        if guard.written >= MAX_MAIN_LOG_BYTES {
            let logs_dir = safe_data_dir().join("logs");
            let next_rot = guard.rotations.saturating_add(1);
            if let Some((new_file, written)) = open_new_main_log(&logs_dir, next_rot) {
                if let Some(ref mut old) = guard.file {
                    let _ = old.flush();
                }
                guard.file = Some(new_file);
                guard.written = written;
                guard.rotations = next_rot;
                prune_old_main_logs(&logs_dir, MAX_KEPT_MAIN_LOGS);
            } else {
                return;
            }
        }
        if let Some(ref mut f) = guard.file {
            let line = format!("{}\n", msg);
            if f.write_all(line.as_bytes()).is_ok() {
                guard.written = guard.written.saturating_add(line.len());
            }
        }
    }
}

pub fn flush_main_log() {
    if let Ok(mut guard) = logger_cell().lock()
        && let Some(ref mut f) = guard.file
    {
        let _ = f.flush();
    }
}

pub fn get_mem_info() -> (u64, u64) {
    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        struct MemoryStatusEx {
            dw_length: u32,
            dw_memory_load: u32,
            ull_total_phys: u64,
            ull_avail_phys: u64,
            ull_total_page_file: u64,
            ull_avail_page_file: u64,
            ull_total_virtual: u64,
            ull_avail_virtual: u64,
            ull_avail_extended_virtual: u64,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
        }
        let mut st = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        if unsafe { GlobalMemoryStatusEx(&mut st) } != 0 {
            return (st.ull_total_phys, st.ull_avail_phys);
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(txt) = fs::read_to_string("/proc/meminfo") {
            let mut total = 0u64;
            let mut avail = 0u64;
            for line in txt.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    total = rest
                        .split_whitespace()
                        .next()
                        .and_then(|n| n.parse::<u64>().ok())
                        .unwrap_or(0)
                        * 1024;
                } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                    avail = rest
                        .split_whitespace()
                        .next()
                        .and_then(|n| n.parse::<u64>().ok())
                        .unwrap_or(0)
                        * 1024;
                }
            }
            if total > 0 {
                return (total, avail);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            && let Ok(total) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>()
            && total > 0
        {
            let mut free_bytes = total / 2;
            if let Ok(vm_out) = std::process::Command::new("vm_stat").output() {
                let txt = String::from_utf8_lossy(&vm_out.stdout);
                let mut page_size: u64 = 4096;
                let mut free_pages: u64 = 0;
                for line in txt.lines() {
                    if let Some(pos) = line.find("page size of ") {
                        if let Some(ps) = line[pos + 13..]
                            .split_whitespace()
                            .next()
                            .and_then(|s| s.parse::<u64>().ok())
                        {
                            page_size = ps;
                        }
                    } else if (line.starts_with("Pages free:")
                        || line.starts_with("Pages inactive:")
                        || line.starts_with("Pages speculative:"))
                        && let Some(val) = line
                            .split(':')
                            .nth(1)
                            .and_then(|s| s.trim().trim_end_matches('.').parse::<u64>().ok())
                    {
                        free_pages = free_pages.saturating_add(val);
                    }
                }
                if free_pages > 0 {
                    free_bytes = free_pages.saturating_mul(page_size).min(total);
                }
            }
            return (total, free_bytes);
        }
    }
    (8u64 * 1024 * 1024 * 1024, 4u64 * 1024 * 1024 * 1024)
}

const TRUSTED_EXTERNAL_DOMAINS: &[&str] = &[
    "github.com",
    "modrinth.com",
    "curseforge.com",
    "minecraft.net",
    "mojang.com",
    "microsoft.com",
    "live.com",
    "discord.com",
    "discord.gg",
    "adoptium.net",
    "neoforged.net",
    "fabricmc.net",
    "quiltmc.org",
    "minecraftforge.net",
    "optifine.net",
    "irisshaders.dev",
    "williambossard.github.io",
];

pub fn is_trusted_external_host(hostname: &str) -> bool {
    let h = hostname.trim().to_lowercase();
    if TRUSTED_EXTERNAL_DOMAINS
        .iter()
        .any(|d| h == *d || h.ends_with(&format!(".{}", d)))
    {
        return true;
    }
    let trusted_file = safe_data_dir().join("trusted_external_domains.json");
    if let Ok(raw) = fs::read_to_string(&trusted_file)
        && let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&raw)
    {
        return arr
            .iter()
            .filter_map(|v| v.as_str())
            .any(|d| d.trim().eq_ignore_ascii_case(&h));
    }
    false
}

const MAX_TRUSTED_DOMAINS: usize = 200;

pub fn remember_trusted_external_host(hostname: &str) -> Result<(), String> {
    let h = hostname.trim().to_lowercase();
    if h.is_empty() || h.len() > 255 || h.chars().any(|c| c.is_whitespace() || (c as u32) < 0x20) {
        return Err("Nom d'hôte invalide.".into());
    }
    let trusted_file = safe_data_dir().join("trusted_external_domains.json");
    let mut domains: Vec<String> = fs::read_to_string(&trusted_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.as_array().cloned())
        .map(|arr| {
            arr.into_iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_lowercase()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if !domains.iter().any(|d| d == &h) {
        while domains.len() >= MAX_TRUSTED_DOMAINS {
            domains.remove(0);
        }
        domains.push(h);
        let serialized = serde_json::to_string_pretty(&domains).map_err(|e| e.to_string())?;
        crate::sandbox::write_atomic(&trusted_file, serialized.as_bytes())?;
    }
    Ok(())
}

pub fn open_external(app: &AppHandle, raw_url: &str) -> Result<Value, String> {
    let parsed = Url::parse(raw_url.trim()).map_err(|_| "URL externe invalide.".to_string())?;
    if parsed.scheme() != "https" {
        return Err("Seuls les liens HTTPS sont autorisés.".into());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Les identifiants dans l'URL sont refusés.".into());
    }
    let host = parsed.host_str().unwrap_or("");
    if !is_trusted_external_host(host) {
        const BTN_ONCE: &str = "Ouvrir une fois";
        const BTN_ALWAYS: &str = "Toujours autoriser";
        const BTN_CANCEL: &str = "Annuler";
        let choice = app
            .dialog()
            .message(format!(
                "Voulez-vous ouvrir ce site externe dans votre navigateur ?\n\nDomaine : {}\n{}",
                host,
                parsed.as_str()
            ))
            .title("Ouvrir un lien externe")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::YesNoCancelCustom(
                BTN_ONCE.into(),
                BTN_ALWAYS.into(),
                BTN_CANCEL.into(),
            ))
            .blocking_show_with_result();
        match choice {
            MessageDialogResult::Yes => {}
            MessageDialogResult::No => {
                let _ = remember_trusted_external_host(host);
            }
            MessageDialogResult::Custom(ref label) if label == BTN_ONCE => {}
            MessageDialogResult::Custom(ref label) if label == BTN_ALWAYS => {
                let _ = remember_trusted_external_host(host);
            }
            _ => {
                return Ok(
                    json!({ "success": false, "error": "Ouverture annulée par l'utilisateur." }),
                );
            }
        }
    }
    app.opener()
        .open_url(parsed.as_str(), None::<&str>)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "success": true }))
}

/// Strict passive-file whitelist matching `ALLOWED_OPEN_EXTS` in `src/main/ipc-system.js`.
pub fn is_blocked_executable_path(path: &Path) -> bool {
    if path.is_dir() {
        return false;
    }
    let Some(base) = path.file_name().and_then(|n| n.to_str()) else {
        return true;
    };
    if base.contains(':') || base.ends_with('.') || base.ends_with(' ') {
        return true;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    !ALLOWED_OPEN_EXTENSIONS.contains(&ext.as_str())
}

pub fn open_path(app: &AppHandle, raw: &str) -> Result<Value, String> {
    let p = assert_read_sandbox_opts(raw, true, false)?;
    let lstat = fs::symlink_metadata(&p).map_err(|e| e.to_string())?;
    if lstat.file_type().is_symlink() {
        return Err("Ouverture directe de lien symbolique bloquée.".into());
    }
    if !lstat.is_dir() && (!lstat.is_file() || is_blocked_executable_path(&p)) {
        return Err("Ouverture directe bloquée : seul l'accès aux dossiers et fichiers passifs autorisés est permis.".into());
    }
    app.opener()
        .open_path(p.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "success": true }))
}

pub fn show_item_in_folder(app: &AppHandle, raw: &str) -> Result<Value, String> {
    let p = assert_read_sandbox_opts(raw, true, false)?;
    app.opener()
        .reveal_item_in_dir(&p)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "success": true }))
}

pub fn write_clipboard(app: &AppHandle, text: &str) -> Value {
    if text.len() > MAX_CLIPBOARD_BYTES {
        return json!({ "success": false, "error": "Contenu presse-papiers trop volumineux (> 1 Mo)." });
    }
    match app.clipboard().write_text(text.to_string()) {
        Ok(()) => json!({ "success": true }),
        Err(e) => json!({ "success": false, "error": e.to_string() }),
    }
}

/// Returns `{ success: true, bytes }` matching Electron's `get-folder-size` contract.
pub fn get_folder_size_cmd(raw: &str) -> Result<Value, String> {
    match assert_read_sandbox_opts(raw, true, false) {
        Ok(p) => Ok(json!({ "success": true, "bytes": folder_size(&p) })),
        Err(e) => Ok(json!({ "success": false, "error": e, "bytes": 0 })),
    }
}

fn copy_instance_dir_filtered(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let low = name.to_lowercase();
        if low == "instance.lock" || low.ends_with(".log") || low.ends_with(".tmp") {
            continue;
        }
        if crate::sandbox::assert_renderer_path_allowed(&path, crate::sandbox::AccessMode::Read)
            .is_err()
        {
            continue;
        }
        let target = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_instance_dir_filtered(&path, &target)?;
        } else if meta.is_file() {
            fs::copy(&path, &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn duplicate_instance_folder(src_raw: &str, dst_raw: &str) -> Result<Value, String> {
    let src = assert_read_sandbox_opts(src_raw, true, false)?;
    let dst = assert_renderer_write_sandbox(dst_raw, AccessMode::Write)?;
    copy_instance_dir_filtered(&src, &dst)?;
    Ok(json!({ "success": true }))
}
