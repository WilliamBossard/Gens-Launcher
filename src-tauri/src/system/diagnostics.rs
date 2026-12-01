//! Redacted diagnostic ZIP export and crash log collection.

use super::get_mem_info;
use crate::sandbox::{assert_renderer_write_sandbox, safe_data_dir, AccessMode};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};
pub fn redact_diagnostic_log(raw: &str, homedir: &str, username: &str) -> String {
    let mut out = raw.to_string();
    if homedir.len() >= 3 {
        out = out.replace(homedir, "<USER_HOME>");
        let slash_home = homedir.replace('\\', "/");
        if slash_home != homedir {
            out = out.replace(&slash_home, "<USER_HOME>");
        }
    }
    if username.len() >= 2 {
        for sep in ['\\', '/'] {
            let pat = format!("{}{}{}", sep, username, sep);
            let rep = format!("{}<USER>{}", sep, sep);
            out = out.replace(&pat, &rep);
            // Case-insensitive replacement for Windows paths
            let low_out = out.to_lowercase();
            let low_pat = pat.to_lowercase();
            if low_pat != pat && low_out.contains(&low_pat) {
                let mut rebuilt = String::with_capacity(out.len());
                let mut idx = 0usize;
                while let Some(rel) = low_out[idx..].find(&low_pat) {
                    let pos = idx + rel;
                    rebuilt.push_str(&out[idx..pos]);
                    rebuilt.push_str(&rep);
                    idx = pos + pat.len();
                }
                rebuilt.push_str(&out[idx..]);
                out = rebuilt;
            }
        }
    }

    let mut lines_out = Vec::new();
    for line in out.lines() {
        let mut tokens: Vec<String> = Vec::new();
        let mut redact_next = false;
        for tok in line.split_whitespace() {
            if redact_next {
                tokens.push("***REDACTED***".into());
                redact_next = false;
                continue;
            }
            let low = tok.to_lowercase();
            if matches!(
                low.as_str(),
                "bearer" | "--accesstoken" | "--session" | "--proxypass"
            ) {
                tokens.push(tok.to_string());
                redact_next = true;
            } else if low.starts_with("--accesstoken=")
                || low.starts_with("--session=")
                || low.starts_with("--proxypass=")
            {
                let prefix = tok.split('=').next().unwrap_or(tok);
                tokens.push(format!("{}=***REDACTED***", prefix));
            } else {
                let core = tok.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '<' | '>'));
                if core.contains('@')
                    && core.contains('.')
                    && !core.starts_with("http")
                    && core
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-' | '@'))
                {
                    tokens.push(tok.replace(core, "<EMAIL_REDACTED>"));
                } else {
                    tokens.push(tok.to_string());
                }
            }
        }
        lines_out.push(tokens.join(" "));
    }
    lines_out.join("\n")
}

pub fn export_diagnostic(app: &AppHandle, opts: &Value) -> Result<Value, String> {
    let root = safe_data_dir();
    let dest = if let Some(dp) = opts
        .get("destPath")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        let safe = assert_renderer_write_sandbox(dp, AccessMode::Write)?;
        let ext = safe
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_lowercase())
            .unwrap_or_default();
        if ext != "zip" {
            return Err("Extension .zip requise pour l'export de diagnostic.".into());
        }
        if let Some(p) = safe.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        safe
    } else {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let default_name = format!("gens-diagnostic-{}.zip", ts);
        let picked = app
            .dialog()
            .file()
            .set_title("Exporter un rapport de diagnostic")
            .set_file_name(&default_name)
            .add_filter("Archive ZIP", &["zip"])
            .blocking_save_file();
        let Some(file_path) = picked else {
            return Ok(json!({ "success": false, "canceled": true }));
        };
        let p = file_path
            .into_path()
            .map_err(|_| "Chemin de destination invalide.".to_string())?;
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        p
    };

    let file = fs::File::create(&dest).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let zip_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let homedir = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    let username = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default();

    let mut included_logs: Vec<String> = Vec::new();
    let logs_dir = root.join("logs");
    if let Ok(entries) = fs::read_dir(&logs_dir) {
        let mut all_logs: Vec<(String, PathBuf, u128)> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if !name.ends_with(".log") {
                    return None;
                }
                let meta = fs::metadata(&p).ok()?;
                if !meta.is_file() {
                    return None;
                }
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                Some((name, p, mtime))
            })
            .collect();
        all_logs.sort_by_key(|b| std::cmp::Reverse(b.2));

        let main_logs: Vec<_> = all_logs
            .iter()
            .filter(|(n, _, _)| n.starts_with("main-process_"))
            .take(2)
            .cloned()
            .collect();
        let game_logs: Vec<_> = all_logs
            .iter()
            .filter(|(n, _, _)| n.starts_with("game_"))
            .take(1)
            .cloned()
            .collect();

        for (name, path, _) in main_logs.into_iter().chain(game_logs) {
            if let Ok(txt) = fs::read_to_string(&path) {
                let redacted = redact_diagnostic_log(&txt, &homedir, &username);
                let rel = format!("logs/{}", name);
                if zip.start_file(&rel, zip_opts).is_ok() {
                    let _ = zip.write_all(redacted.as_bytes());
                    included_logs.push(rel);
                }
            }
        }
    }

    let horizon_ver = fs::read_to_string(root.join("Horizon").join("horizon_version.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("version").and_then(|s| s.as_str()).map(|s| s.to_string()));

    let (tot, free) = get_mem_info();
    let diag_summary = json!({
        "generatedAt": SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        "appVersion": env!("CARGO_PKG_VERSION"),
        "platform": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "runtime": "tauri-v2-rust",
        "totalMemMB": tot / (1024 * 1024),
        "freeMemMB": free / (1024 * 1024),
        "horizonVersion": horizon_ver,
        "includedLogs": included_logs
    });
    zip.start_file("diagnostic.json", zip_opts)
        .map_err(|e| e.to_string())?;
    zip.write_all(
        serde_json::to_string_pretty(&diag_summary)
            .unwrap_or_default()
            .as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    zip.finish().map_err(|e| e.to_string())?;
    Ok(json!({ "success": true, "path": dest.to_string_lossy() }))
}


fn read_file_tail_utf8(path: &Path, max_bytes: u64) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = fs::File::open(path) else {
        return String::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(max_bytes);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut buf = Vec::new();
    let _ = f.take(max_bytes).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

fn is_hs_err_log(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    let Some(rest) = low.strip_prefix("hs_err_pid") else {
        return false;
    };
    let Some(digits) = rest.strip_suffix(".log") else {
        return false;
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Collect recent crash reports and bounded log tails for an instance in a single IPC call.
pub fn collect_crash_logs(inst_dir: &str) -> Result<Value, String> {
    let root = crate::sandbox::assert_read_sandbox_opts(inst_dir, true, false)?;
    let now = std::time::SystemTime::now();

    // 1. Latest crash report modified within the last 60 seconds
    let mut latest_report = String::new();
    let crash_dir = root.join("crash-reports");
    if crash_dir.is_dir()
        && let Ok(entries) = fs::read_dir(&crash_dir)
    {
        let mut newest: Option<(std::path::PathBuf, std::time::SystemTime)> = None;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("txt")
                && let Ok(meta) = fs::metadata(&p)
                && let Ok(mtime) = meta.modified()
                && newest.as_ref().is_none_or(|(_, t)| mtime > *t)
            {
                newest = Some((p, mtime));
            }
        }
        if let Some((p, mtime)) = newest
            && now.duration_since(mtime).unwrap_or_default() < std::time::Duration::from_secs(60)
        {
            latest_report = read_file_tail_utf8(&p, 256 * 1024);
        }
    }

    // 2. logs/latest.log (512 KiB tail, trimmed to last 200k chars)
    let mut log_data = String::new();
    let latest_log = root.join("logs").join("latest.log");
    if latest_log.is_file() {
        log_data = read_file_tail_utf8(&latest_log, 512 * 1024);
        if log_data.len() > 200_000 {
            let mut idx = log_data.len() - 200_000;
            while idx < log_data.len() && !log_data.is_char_boundary(idx) {
                idx += 1;
            }
            log_data = log_data[idx..].to_string();
        }
    }

    // 3. logs/debug.log (128 KiB tail, only when no crash report was found)
    let mut debug_tail = String::new();
    if latest_report.is_empty() {
        let debug_log = root.join("logs").join("debug.log");
        if debug_log.is_file() {
            debug_tail = read_file_tail_utf8(&debug_log, 128 * 1024);
        }
    }

    // 4. Latest hs_err_pid*.log modified within the last 120 seconds (64 KiB tail)
    let mut hs_err_log = String::new();
    if let Ok(entries) = fs::read_dir(&root) {
        let mut newest: Option<(std::path::PathBuf, std::time::SystemTime)> = None;
        for entry in entries.flatten() {
            if let Ok(fname) = entry.file_name().into_string()
                && is_hs_err_log(&fname)
            {
                let p = entry.path();
                if let Ok(meta) = fs::metadata(&p)
                    && let Ok(mtime) = meta.modified()
                    && newest.as_ref().is_none_or(|(_, t)| mtime > *t)
                {
                    newest = Some((p, mtime));
                }
            }
        }
        if let Some((p, mtime)) = newest
            && now.duration_since(mtime).unwrap_or_default() < std::time::Duration::from_secs(120)
        {
            hs_err_log = read_file_tail_utf8(&p, 64 * 1024);
        }
    }

    Ok(json!({
        "latestReport": latest_report,
        "logData": log_data,
        "debugTail": debug_tail,
        "hsErrLog": hs_err_log
    }))
}
