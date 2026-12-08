//! Launch helper utilities: path guards, Java PID checks, Log4Shell mitigation, and log secret redaction.

use std::path::{Component, Path, PathBuf};

pub(super) fn safe_sub_path(base: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if p.is_absolute() {
        return Err(format!("Chemin relatif invalide (absolu): {}", rel));
    }
    for comp in p.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err(format!("Traversée de chemin détectée dans: {}", rel));
        }
    }
    Ok(base.join(p))
}

pub(super) fn is_running_java_pid(pid: u32) -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::system::is_pid_matching_names(pid, &["java.exe", "javaw.exe"])
    }
    #[cfg(unix)]
    {
        crate::system::is_pid_matching_names(pid, &["java"])
    }
}

pub(super) fn kill_pid(pid: u32) {
    crate::system::terminate_pid(pid, true);
}

/// Returns the official Mojang Log4Shell mitigation XML `(filename, url, sha1)` for MC 1.7–1.16.
pub fn log4j_mitigation_spec(
    major: u32,
    minor: u32,
    _patch: u32,
) -> Option<(&'static str, &'static str, &'static str)> {
    if major != 1 {
        return None;
    }
    if (12..=16).contains(&minor) {
        Some((
            "log4j2_112-116.xml",
            "https://launcher.mojang.com/v1/objects/02937d122c86ce73319ef9975b58896fc1b491d1/log4j2_112-116.xml",
            "02937d122c86ce73319ef9975b58896fc1b491d1",
        ))
    } else if (7..=11).contains(&minor) {
        Some((
            "log4j2_17-111.xml",
            "https://launcher.mojang.com/v1/objects/dd2b723346a8dcd48e7f4d245f6bf09e98db9696/log4j2_17-111.xml",
            "dd2b723346a8dcd48e7f4d245f6bf09e98db9696",
        ))
    } else {
        None
    }
}

pub fn redact_secret(line: &str, secret: Option<&str>) -> String {
    let mut out = if let Some(tok) = secret
        && !tok.is_empty()
        && line.contains(tok)
    {
        line.replace(tok, "[REDACTED]")
    } else {
        line.to_string()
    };
    for flag in ["--accessToken", "--session", "--proxyPass"] {
        let mut search_from = 0usize;
        while search_from + flag.len() <= out.len() {
            let rel = out.as_bytes()[search_from..]
                .windows(flag.len())
                .position(|w| w.eq_ignore_ascii_case(flag.as_bytes()));
            let Some(rel) = rel else {
                break;
            };
            let pos = search_from + rel;
            let after = &out[pos + flag.len()..];
            let sep_len = after
                .chars()
                .take_while(|c| *c == ' ' || *c == '=')
                .map(|c| c.len_utf8())
                .sum::<usize>();
            if sep_len > 0 {
                let val_start = pos + flag.len() + sep_len;
                let val_len = out[val_start..]
                    .chars()
                    .take_while(|c| !c.is_whitespace())
                    .map(|c| c.len_utf8())
                    .sum::<usize>();
                if val_len > 0 {
                    out.replace_range(val_start..val_start + val_len, "[REDACTED]");
                    search_from = val_start + "[REDACTED]".len();
                    continue;
                }
            }
            search_from = pos + flag.len();
        }
    }
    out
}
