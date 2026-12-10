//! Redacted diagnostic ZIP export and crash log collection.

use super::get_mem_info;
use crate::sandbox::{AccessMode, assert_renderer_write_sandbox, safe_data_dir};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};
fn find_case_insensitive_at(haystack: &str, needle: &str, start: usize) -> Option<(usize, usize)> {
    if needle.is_empty() || start > haystack.len() {
        return None;
    }
    let slice = &haystack[start..];
    if needle.is_ascii() {
        let nb = needle.as_bytes();
        let sb = slice.as_bytes();
        if sb.len() < nb.len() {
            return None;
        }
        for i in 0..=sb.len() - nb.len() {
            if sb[i..i + nb.len()].eq_ignore_ascii_case(nb) {
                return Some((start + i, start + i + nb.len()));
            }
        }
        return None;
    }
    let needle_low = needle.to_lowercase();
    for (byte_idx, _) in slice.char_indices() {
        let sub = &slice[byte_idx..];
        let mut h_chars = sub.char_indices();
        let mut matched_end = None;
        let mut built = String::new();
        for (ci, ch) in h_chars.by_ref() {
            for lc in ch.to_lowercase() {
                built.push(lc);
            }
            if built == needle_low {
                matched_end = Some(ci + ch.len_utf8());
                break;
            }
            if built.len() >= needle_low.len() && !needle_low.starts_with(&built) {
                break;
            }
        }
        if let Some(end_rel) = matched_end {
            return Some((start + byte_idx, start + byte_idx + end_rel));
        }
    }
    None
}

fn replace_case_insensitive(text: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let mut rebuilt = String::with_capacity(text.len());
    let mut idx = 0usize;
    while let Some((start, end)) = find_case_insensitive_at(text, needle, idx) {
        rebuilt.push_str(&text[idx..start]);
        rebuilt.push_str(replacement);
        idx = end;
    }
    if idx == 0 {
        return text.to_string();
    }
    rebuilt.push_str(&text[idx..]);
    rebuilt
}

pub fn redact_diagnostic_log(raw: &str, homedir: &str, username: &str) -> String {
    let mut out = raw.to_string();
    if homedir.len() >= 3 {
        out = replace_case_insensitive(&out, homedir, "<USER_HOME>");
        let slash_home = homedir.replace('\\', "/");
        if slash_home != homedir {
            out = replace_case_insensitive(&out, &slash_home, "<USER_HOME>");
        }
    }
    if username.len() >= 2 {
        for sep in ['\\', '/'] {
            let pat = format!("{}{}{}", sep, username, sep);
            let rep = format!("{}<USER>{}", sep, sep);
            out = replace_case_insensitive(&out, &pat, &rep);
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
                let core = tok.trim_matches(|c: char| {
                    matches!(
                        c,
                        '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '<' | '>'
                    )
                });
                if core.contains('@')
                    && core.contains('.')
                    && !core.starts_with("http")
                    && core.chars().all(|c| {
                        c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-' | '@')
                    })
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
    let mut zip = ZipWriter::new(std::io::BufWriter::new(file));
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
        .and_then(|v| {
            v.get("version")
                .and_then(|s| s.as_str())
                .map(|s| s.to_string())
        });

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

fn matching_lines(haystack: &str, needle: &str, limit: usize) -> String {
    haystack
        .lines()
        .filter(|l| l.contains(needle))
        .take(limit)
        .collect::<Vec<_>>()
        .join("\n")
}

fn matching_lines_ci(haystack: &str, needles: &[&str], limit: usize) -> String {
    haystack
        .lines()
        .filter(|l| {
            let low = l.to_lowercase();
            needles.iter().any(|n| low.contains(n))
        })
        .take(limit)
        .collect::<Vec<_>>()
        .join("\n")
}

fn extract_first_u32_after(haystack: &str, prefix: &str) -> Option<u32> {
    let idx = haystack.find(prefix)?;
    let rest = &haystack[idx + prefix.len()..];
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u32>().ok()
}

#[allow(clippy::too_many_arguments)]
fn crash_result(
    cause_key: &str,
    cause_fallback: &str,
    action_key: &str,
    action_fallback: &str,
    log_excerpt: String,
    mod_name: Option<String>,
    java_needed: Option<String>,
    params: Value,
) -> Value {
    json!({
        "causeKey": cause_key,
        "causeFallback": cause_fallback,
        "actionKey": action_key,
        "actionFallback": action_fallback,
        "logExcerpt": log_excerpt,
        "mod": mod_name,
        "javaNeeded": java_needed,
        "params": params
    })
}

/// Analyze collected crash logs and exit code in pure Rust, returning i18n keys + structured metadata.
pub fn analyze_crash_from_logs(
    latest_report: &str,
    log_data: &str,
    debug_tail: &str,
    hs_err_log: &str,
    ui_logs: &str,
    exit_code: Option<i64>,
) -> Value {
    let mut combined = format!(
        "{}\n\n{}\n\n{}\n\n{}\n\n{}",
        latest_report, hs_err_log, log_data, debug_tail, ui_logs
    );
    if combined.len() > 240_000 {
        let mut end = 240_000;
        while end > 0 && !combined.is_char_boundary(end) {
            end -= 1;
        }
        combined.truncate(end);
    }

    // 1. UnsupportedClassVersionError
    if ui_logs.contains("UnsupportedClassVersionError")
        || combined.contains("UnsupportedClassVersionError")
        || combined.contains("class file version ")
    {
        let source = if ui_logs.contains("class file version ") {
            ui_logs
        } else {
            &combined
        };
        let req_ver = extract_first_u32_after(source, "class file version ");
        let cur_ver = extract_first_u32_after(source, "class file versions up to ");
        let (action_key, action_fb, java_needed, params) = match (req_ver, cur_ver) {
            (Some(r), Some(c)) => {
                let needed = if r >= 53 { r - 44 } else { 8 }.to_string();
                let current = if c >= 53 { c - 44 } else { 8 }.to_string();
                (
                    "crash_java_ver_exact",
                    "Minecraft requiert Java {needed} mais vous utilisez Java {current}. Changez la version de Java dans les paramètres de l'instance.",
                    Some(needed.clone()),
                    json!({ "needed": needed, "current": current }),
                )
            }
            _ => (
                "crash_java_ver_action",
                "Le jeu requiert une version plus récente de Java. Mettez à jour la version de Java dans les paramètres de l'instance.",
                None,
                json!({}),
            ),
        };
        let excerpt = {
            let u = matching_lines(ui_logs, "UnsupportedClassVersionError", 5);
            if !u.is_empty() {
                u
            } else {
                let c = matching_lines(&combined, "UnsupportedClassVersionError", 5);
                if !c.is_empty() {
                    c
                } else {
                    "UnsupportedClassVersionError détecté".into()
                }
            }
        };
        return crash_result(
            "crash_java_ver_cause",
            "Version de Java incompatible",
            action_key,
            action_fb,
            excerpt,
            None,
            java_needed,
            params,
        );
    }

    // 2. OutOfMemoryError
    if combined.contains("OutOfMemoryError") {
        let excerpt = {
            let m = matching_lines(&combined, "OutOfMemoryError", 5);
            if m.is_empty() {
                "OutOfMemoryError détecté".into()
            } else {
                m
            }
        };
        if combined.contains("Metaspace") {
            return crash_result(
                "crash_mem_meta_cause",
                "Manque de mémoire (Metaspace)",
                "crash_mem_meta_action",
                "Le jeu manque d'espace pour charger le code des mods. Augmentez la RAM ou utilisez un argument JVM (ex: -XX:MaxMetaspaceSize=512M).",
                excerpt,
                None,
                None,
                json!({}),
            );
        }
        return crash_result(
            "crash_mem_heap_cause",
            "Manque de RAM (Heap Space)",
            "crash_mem_heap_action",
            "Le jeu manque de mémoire vive. Augmentez la RAM allouée dans les paramètres de l'instance.",
            excerpt,
            None,
            None,
            json!({}),
        );
    }

    // 3. Fabric / Loader Java version requirement
    for marker in [
        "requires Java >= ",
        "requires Java ",
        "Fabric Loader requires Java ",
        "Fabric requires Java ",
    ] {
        if let Some(needed) = extract_first_u32_after(&combined, marker) {
            let excerpt = matching_lines(&combined, marker, 2);
            return crash_result(
                "crash_java_ver_cause",
                "Version de Java incompatible",
                "crash_java_ver_fabric",
                "Le jeu requiert Java {needed} ou plus. Modifiez la version de Java dans les paramètres de l'instance.",
                excerpt,
                None,
                Some(needed.to_string()),
                json!({ "needed": needed.to_string() }),
            );
        }
    }

    // 4. InaccessibleObjectException
    if combined.contains("InaccessibleObjectException") {
        let excerpt = matching_lines(&combined, "InaccessibleObjectException", 5);
        return crash_result(
            "crash_java_mod_cause",
            "Incompatibilité Java / Modules bloqués",
            "crash_java_mod_action",
            "Vous essayez probablement d'utiliser une version récente de Java (17+) sur une ancienne version de Minecraft (1.12, 1.8). Utilisez Java 8 pour les anciennes versions.",
            if excerpt.is_empty() {
                "InaccessibleObjectException détecté".into()
            } else {
                excerpt
            },
            None,
            None,
            json!({}),
        );
    }

    // 5. macOS GLFW main thread
    if combined.contains("GLFW may only be used on the main thread") {
        let excerpt = matching_lines(&combined, "GLFW may only be used on the main thread", 3);
        return crash_result(
            "crash_glfw_mac_cause",
            "Version de Java incompatible (macOS GLFW)",
            "crash_glfw_mac_action",
            "Sur Mac, cette erreur d'affichage (GLFW) survient si la version de Java utilisée n'est pas parfaitement adaptée à cette version du jeu. Veuillez installer et utiliser la version recommandée.",
            excerpt,
            None,
            Some("auto".into()),
            json!({}),
        );
    }

    // 6. OpenGL / Vulkan / Access Violation
    if combined.contains("GLFW error 65542")
        || combined.contains("does not appear to support OpenGL")
    {
        let excerpt = matching_lines(&combined, "GLFW error", 3);
        return crash_result(
            "crash_gl_cause",
            "Erreur Graphique (OpenGL non supporté)",
            "crash_gl_action",
            "Vos pilotes graphiques sont obsolètes ou non installés. Veuillez les mettre à jour, ou votre carte graphique est trop ancienne pour cette version de Minecraft.",
            if excerpt.is_empty() {
                "Erreur OpenGL détectée".into()
            } else {
                excerpt
            },
            None,
            None,
            json!({}),
        );
    }
    if combined.contains("VK_ERROR_INCOMPATIBLE_DRIVER")
        || combined.contains("BackendCreationException")
    {
        let excerpt = matching_lines_ci(
            &combined,
            &["backendcreationexception", "vk_error_incompatible_driver"],
            3,
        );
        return crash_result(
            "crash_vk_cause",
            "Erreur Graphique (Vulkan non supporté)",
            "crash_vk_action",
            "Votre carte graphique ou votre machine virtuelle ne supporte pas Vulkan, qui est requis pour l'affichage de ce jeu.",
            excerpt,
            None,
            None,
            json!({}),
        );
    }
    if combined.contains("EXCEPTION_ACCESS_VIOLATION") || combined.contains("Problematic frame") {
        let excerpt = matching_lines_ci(
            &combined,
            &["exception_access_violation", "problematic frame"],
            3,
        );
        return crash_result(
            "crash_driver_cause",
            "Crash Graphique / Driver (Access Violation)",
            "crash_driver_action",
            "Mettez à jour vos pilotes graphiques. Si le problème persiste, désactivez les mods d'optimisation graphique.",
            excerpt,
            None,
            None,
            json!({}),
        );
    }

    // 7. Network / Duplicate / Corrupt JAR / SessionLock
    if combined.contains("Failed to download file") || combined.contains("java.net.SocketException")
    {
        let excerpt = matching_lines_ci(
            &combined,
            &["failed to download file", "socketexception"],
            5,
        );
        return crash_result(
            "crash_net_cause",
            "Erreur de réseau / Fichier corrompu",
            "crash_net_action",
            "Vérifiez votre connexion internet, le pare-feu ou l'antivirus qui pourrait bloquer le jeu.",
            excerpt,
            None,
            None,
            json!({}),
        );
    }
    if combined.contains("Duplicate mods found") || combined.contains("Found a duplicate mod") {
        let excerpt = matching_lines_ci(
            &combined,
            &["duplicate mods found", "found a duplicate mod"],
            5,
        );
        return crash_result(
            "crash_dup_mod_cause",
            "Mod en double détecté",
            "crash_dup_mod_action",
            "Deux versions du même mod sont présentes dans votre dossier mods/. Supprimez l'exemplaire en trop.",
            excerpt,
            None,
            None,
            json!({}),
        );
    }
    if combined.contains("ZipException")
        || combined.contains("Invalid CEN header")
        || combined.contains("error in opening zip file")
    {
        let excerpt = matching_lines_ci(
            &combined,
            &[
                "zipexception",
                "invalid cen header",
                "error in opening zip file",
            ],
            5,
        );
        return crash_result(
            "crash_corrupt_jar_cause",
            "Archive ou mod (.jar) corrompu",
            "crash_corrupt_jar_action",
            "Un fichier .jar téléchargé est incomplet ou corrompu. Supprimez le mod concerné et réinstallez-le.",
            excerpt,
            None,
            None,
            json!({}),
        );
    }
    if combined.contains("SessionLockException")
        || combined.contains("Failed to check session lock")
    {
        let excerpt = matching_lines_ci(&combined, &["sessionlockexception", "session lock"], 3);
        return crash_result(
            "crash_world_lock_cause",
            "Monde verrouillé (session.lock)",
            "crash_world_lock_action",
            "Un autre processus utilise ce monde ou un crash précédent a laissé un verrou. Fermez toute autre instance Minecraft.",
            excerpt,
            None,
            None,
            json!({}),
        );
    }

    // 8. hs_err GPU DLL
    for dll in [
        "nvoglv64.dll",
        "atio6axx.dll",
        "amdvlk64.dll",
        "igxelpicd64.dll",
        "ig9icd64.dll",
        "lwjgl_opengl.dll",
    ] {
        if hs_err_log.to_lowercase().contains(dll) {
            let excerpt = matching_lines_ci(hs_err_log, &[dll], 3);
            return crash_result(
                "crash_gpu_dll_cause",
                "Crash natif du pilote graphique ({dll})",
                "crash_driver_action",
                "Mettez à jour vos pilotes graphiques. Si le problème persiste, désactivez les mods d'optimisation graphique ou shaders.",
                excerpt,
                None,
                None,
                json!({ "dll": dll }),
            );
        }
    }

    // 9. Missing / incompatible mod dependencies
    for dep_marker in [
        "Incompatible mods found!",
        "Missing or unsupported mandatory dependencies",
        "Could not find required mod:",
        "ModLoadingException:",
        "ModResolutionException:",
    ] {
        if combined.contains(dep_marker) {
            let excerpt = matching_lines(&combined, dep_marker, 8);
            return crash_result(
                "crash_dep_cause",
                "Incompatibilité ou dépendance de mod manquante",
                "crash_dep_action",
                "Un mod requiert une autre version ou une dépendance manquante. Vérifiez les versions de vos mods dans le gestionnaire de mods.",
                excerpt,
                None,
                None,
                json!({}),
            );
        }
    }

    // 9b. Mixin injection / transformer failure
    for mixin_marker in ["MixinApplyError", "MixinTransformerError"] {
        if find_case_insensitive_at(latest_report, mixin_marker, 0).is_some()
            || find_case_insensitive_at(&combined, mixin_marker, 0).is_some()
        {
            let excerpt = matching_lines(latest_report, mixin_marker, 5);
            let excerpt = if excerpt.is_empty() {
                matching_lines(&combined, mixin_marker, 5)
            } else {
                excerpt
            };
            return crash_result(
                "crash_mixin_cause",
                "Conflit de Mixin entre mods",
                "crash_mixin_action",
                "Un mod n'a pas pu injecter son code (Mixin). Vérifiez la compatibilité de vos mods avec cette version de Minecraft et du loader.",
                excerpt,
                None,
                None,
                json!({}),
            );
        }
    }

    // 9c. Java class version mismatch (UnsupportedClassVersionError)
    if find_case_insensitive_at(latest_report, "UnsupportedClassVersionError", 0).is_some()
        || find_case_insensitive_at(&combined, "UnsupportedClassVersionError", 0).is_some()
    {
        let excerpt = matching_lines(&combined, "UnsupportedClassVersionError", 5);
        return crash_result(
            "crash_java_class_version_cause",
            "Version de Java incompatible (UnsupportedClassVersionError)",
            "crash_java_class_version_action",
            "Un mod ou le jeu requiert une version de Java plus récente. Sélectionnez Java 17 ou Java 21 dans la configuration de l'instance.",
            excerpt,
            None,
            None,
            json!({}),
        );
    }

    // 9d. Metaspace OutOfMemoryError
    if find_case_insensitive_at(latest_report, "OutOfMemoryError: Metaspace", 0).is_some()
        || find_case_insensitive_at(&combined, "OutOfMemoryError: Metaspace", 0).is_some()
    {
        let excerpt = matching_lines(&combined, "Metaspace", 5);
        return crash_result(
            "crash_metaspace_cause",
            "Mémoire Metaspace Java saturée",
            "crash_metaspace_action",
            "Trop de classes de mods chargées en mémoire. Augmentez la limite Metaspace (-XX:MaxMetaspaceSize=512M) ou retirez quelques mods.",
            excerpt,
            None,
            None,
            json!({}),
        );
    }

    // 9e. Ticking entity / Ticking block entity
    for tick_marker in ["Ticking entity", "Ticking block entity"] {
        if find_case_insensitive_at(latest_report, tick_marker, 0).is_some() {
            let excerpt = matching_lines(latest_report, tick_marker, 6);
            return crash_result(
                "crash_ticking_cause",
                "Entité ou bloc corrompu dans le monde (Ticking)",
                "crash_ticking_action",
                "Une entité ou un bloc moddé fait planter le monde. Restaurez une sauvegarde du monde ou utilisez un mod de suppression d'entités.",
                excerpt,
                None,
                None,
                json!({}),
            );
        }
    }

    // 9f. GLFW / OpenGL window initialization failure
    if find_case_insensitive_at(latest_report, "GLFW error", 0).is_some()
        || find_case_insensitive_at(&combined, "GLFW error", 0).is_some()
    {
        let excerpt = matching_lines(&combined, "GLFW error", 5);
        return crash_result(
            "crash_glfw_cause",
            "Erreur d'initialisation graphique (GLFW / OpenGL)",
            "crash_glfw_action",
            "Mettez à jour vos pilotes GPU ou vérifiez les paramètres de résolution/plein écran.",
            excerpt,
            None,
            None,
            json!({}),
        );
    }

    // 10. Suspected mod in crash report
    let mut suspected_mod: Option<String> = None;
    for line in latest_report.lines() {
        if let Some((pos, _)) = find_case_insensitive_at(line, "suspected mod", 0)
            && let Some(colon) = line[pos..].find(':')
        {
            let raw = line[pos + colon + 1..].trim();
            let candidate = raw.split('(').next().unwrap_or(raw).trim();
            if !candidate.is_empty()
                && !matches!(
                    candidate.to_lowercase().as_str(),
                    "minecraft" | "forge" | "java" | "fabricloader" | "unknown"
                )
            {
                suspected_mod = Some(candidate.to_string());
                break;
            }
        }
    }
    if let Some(mod_name) = suspected_mod {
        let excerpt = matching_lines(latest_report, &mod_name, 5);
        return crash_result(
            "crash_mod_cause",
            "Mod défaillant : {mod}",
            "crash_mod_action",
            "Essayez de désactiver ou de mettre à jour le mod \"{mod}\" dans le gestionnaire de mods.",
            if excerpt.is_empty() {
                format!("Crash provoqué par le mod {}", mod_name)
            } else {
                excerpt
            },
            Some(mod_name.clone()),
            None,
            json!({ "mod": mod_name }),
        );
    }

    // 11. Exit code fallbacks
    if let Some(code) = exit_code {
        if code == -1073740791 || code == 3221226505 || code == 0xC0000409_u32 as i64 {
            return crash_result(
                "crash_gl_buffer_overrun_cause",
                "Crash critique du pilote GPU ou Buffer Overrun (Code -1073740791)",
                "crash_gl_buffer_overrun_action",
                "Le pilote graphique ou une superposition (overlay Discord, GeForce Experience, RivaTuner) a forcé l'arrêt du jeu. Désactivez les overlays et mettez à jour votre pilote graphique.",
                "Exit Code 0xC0000409 (STATUS_STACK_BUFFER_OVERRUN) — Crash soudain du sous-système graphique.".into(),
                None,
                None,
                json!({}),
            );
        }
        if code == -1073741819 || code == 3221225477 || code == 0xC0000005_u32 as i64 {
            return crash_result(
                "crash_access_violation_cause",
                "Violation d'accès mémoire native (Code -1073741819)",
                "crash_access_violation_action",
                "Une bibliothèque native (pilote GPU, OpenAL ou mod natif) a tenté d'accéder à une mémoire inaccessible. Mettez à jour vos pilotes graphiques.",
                "Exit Code 0xC0000005 (STATUS_ACCESS_VIOLATION) — Erreur mémoire native.".into(),
                None,
                None,
                json!({}),
            );
        }
        if code == -805306369 || code == 0xCFFFFFFF_u32 as i64 {
            return crash_result(
                "crash_win_oom_cause",
                "Mémoire saturée / Arrêt forcé par l'OS (Code -805306369)",
                "crash_mem_heap_action",
                "Le jeu manque de mémoire vive. Augmentez la RAM allouée dans les paramètres de l'instance.",
                "Exit Code 0xCFFFFFFF — Windows a interrompu le processus par manque de mémoire."
                    .into(),
                None,
                None,
                json!({}),
            );
        }
        if code == 137 {
            return crash_result(
                "crash_linux_oom_cause",
                "Processus tué par l'OOM Killer Linux (Code 137)",
                "crash_linux_oom_action",
                "Le système a tué Minecraft par manque de mémoire RAM. Réduisez la mémoire allouée ou fermez d'autres programmes.",
                "Exit Code 137 (SIGKILL) — Processus tué par le gestionnaire de mémoire Linux."
                    .into(),
                None,
                None,
                json!({}),
            );
        }
        if code == 139 {
            return crash_result(
                "crash_linux_segv_cause",
                "Erreur de segmentation (Code 139 / SIGSEGV)",
                "crash_driver_action",
                "Mettez à jour vos pilotes graphiques. Si le problème persiste, désactivez les mods d'optimisation graphique.",
                "Exit Code 139 (SIGSEGV) — Crash natif dans une bibliothèque partagée.".into(),
                None,
                None,
                json!({}),
            );
        }
    }

    // 12. Fallback tail
    let non_empty: Vec<&str> = combined
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    let tail_start = non_empty.len().saturating_sub(15);
    crash_result(
        "cause_unknown",
        "Raison inconnue",
        "action_unknown",
        "Aucune action spécifique recommandée. Vérifiez les logs complets.",
        non_empty[tail_start..].join("\n"),
        None,
        None,
        json!({}),
    )
}

/// Collect instance crash logs and analyze them natively in Rust.
pub fn analyze_crash(
    inst_dir: &str,
    ui_logs: &str,
    exit_code: Option<i64>,
) -> Result<Value, String> {
    let logs = collect_crash_logs(inst_dir)?;
    let latest_report = logs
        .get("latestReport")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let log_data = logs.get("logData").and_then(|v| v.as_str()).unwrap_or("");
    let debug_tail = logs.get("debugTail").and_then(|v| v.as_str()).unwrap_or("");
    let hs_err_log = logs.get("hsErrLog").and_then(|v| v.as_str()).unwrap_or("");
    Ok(analyze_crash_from_logs(
        latest_report,
        log_data,
        debug_tail,
        hs_err_log,
        ui_logs,
        exit_code,
    ))
}
