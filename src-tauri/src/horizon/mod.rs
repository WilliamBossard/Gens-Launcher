//! Optional external Gens-Horizon Go binary bridge: directory layout, legacy migration,
//! argument whitelist, settings, verified GitHub installer, and sequential process runner.

mod install;
mod runner;
mod settings;

pub use install::install_horizon;
pub use runner::{horizon_queue, run_horizon_args, shutdown_active_child};
#[cfg(test)]
pub use settings::check_horizon_status;
pub use settings::{
    check_horizon_status_online, disconnect_horizon, get_horizon_settings, read_horizon_json,
    rename_horizon_instance_state, save_horizon_settings, write_horizon_json,
};

use crate::sandbox::safe_data_dir;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
pub(crate) fn is_version_at_least(ver: &str, min_ver: &str) -> bool {
    let parse = |s: &str| -> (u64, u64, u64) {
        let mut parts = s
            .trim()
            .trim_start_matches(['v', 'V'])
            .split('.')
            .map(|p| p.parse::<u64>().unwrap_or(0));
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    };
    parse(ver) >= parse(min_ver)
}

/// Migrate legacy `bin/` Horizon files into `Horizon/{auth,metadata,manifests,cache}`
/// and clean up root temporary `horizon_*.{html,json,txt}` files (1:1 parity with Node main.js).
pub fn migrate_legacy_bin() {
    ensure_horizon_dirs();
    let data_dir = safe_data_dir();
    let h_dir = horizon_dir();
    let legacy_dir = data_dir.join("bin");
    let bin_name = if cfg!(target_os = "windows") {
        "Horizon.exe"
    } else {
        "Horizon"
    };

    let installed_ver = [
        h_dir.join("horizon_version.json"),
        legacy_dir.join("horizon_version.json"),
    ]
    .iter()
    .find_map(|p| {
        fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| {
                v.get("version")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
            })
    });
    let can_purge_legacy = installed_ver
        .as_deref()
        .is_some_and(|v| is_version_at_least(v, "1.4.2"));

    if legacy_dir.is_dir()
        && let Ok(entries) = fs::read_dir(&legacy_dir)
    {
        for entry in entries.flatten() {
            let old_path = entry.path();
            if !old_path.is_file() {
                continue;
            }
            let Ok(file) = entry.file_name().into_string() else {
                continue;
            };
            let target = if file == bin_name
                || file == "horizon_version.json"
                || file == "horizon_settings.json"
                || file == "last_sync.json"
            {
                Some(h_dir.join(&file))
            } else if file == ".machine_id"
                || file == "salt.key"
                || file.starts_with("token_")
                || file == "token.json"
            {
                Some(h_dir.join("auth").join(&file))
            } else if file.starts_with("meta_") && file.ends_with(".json") {
                Some(h_dir.join("metadata").join(&file))
            } else if file.starts_with("manifest_") && file.ends_with(".json") {
                Some(h_dir.join("manifests").join(&file))
            } else if file.starts_with("horizon_") && file.contains("cache") {
                Some(h_dir.join("cache").join(&file))
            } else {
                None
            };

            if let Some(dst) = target {
                let copied_or_exists = if !dst.exists() {
                    fs::copy(&old_path, &dst).is_ok()
                } else {
                    true
                };
                if can_purge_legacy && copied_or_exists {
                    let _ = fs::remove_file(&old_path);
                }
            }
        }
        if can_purge_legacy
            && fs::read_dir(&legacy_dir)
                .map(|mut it| it.next().is_none())
                .unwrap_or(false)
        {
            let _ = fs::remove_dir_all(&legacy_dir);
        }
    }

    if let Ok(entries) = fs::read_dir(&data_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            if let Ok(file) = entry.file_name().into_string()
                && file.starts_with("horizon_")
                && (file.ends_with(".html") || file.ends_with(".json") || file.ends_with(".txt"))
            {
                let _ = fs::remove_file(p);
            }
        }
    }
}

const ALLOWED_PUBLIC_COMMANDS: &[&str] = &[
    "--check",
    "--sync",
    "--upload",
    "--login",
    "--quota",
    "--rollback",
    "--status",
    "--clean",
    "--has-e2e-key",
    "--help",
    "--version",
];

const ALLOWED_INTERNAL_COMMANDS: &[&str] = &["--logout", "--set-e2e-key", "--get-e2e-key"];

pub fn horizon_dir() -> PathBuf {
    safe_data_dir().join("Horizon")
}

pub fn ensure_horizon_dirs() {
    let base = horizon_dir();
    for sub in ["", "auth", "metadata", "manifests", "cache"] {
        let p = if sub.is_empty() {
            base.clone()
        } else {
            base.join(sub)
        };
        let _ = fs::create_dir_all(p);
    }
}

pub fn horizon_exe() -> PathBuf {
    let name = if cfg!(target_os = "windows") {
        "Horizon.exe"
    } else {
        "Horizon"
    };
    let modern = horizon_dir().join(name);
    if modern.is_file() {
        return modern;
    }
    let legacy = safe_data_dir().join("bin").join(name);
    if legacy.is_file() {
        return legacy;
    }
    modern
}

/// Validate Horizon CLI arguments (strict whitelist + character validation matching ipc-horizon.js).
pub fn validate_horizon_args(args: &[String], allow_internal: bool) -> Result<(), String> {
    if args.is_empty() {
        return Err("Arguments Horizon vides.".into());
    }
    let cmd = args[0].as_str();
    let cmd_ok = ALLOWED_PUBLIC_COMMANDS.contains(&cmd)
        || (allow_internal && ALLOWED_INTERNAL_COMMANDS.contains(&cmd));
    if !cmd_ok {
        return Err(format!("Commande Horizon non autorisée : {}", cmd));
    }

    for arg in &args[1..] {
        if arg.is_empty() || arg.len() > 200 || arg.contains("..") || arg.contains('\0') {
            return Err(format!("Argument Horizon invalide : {}", arg));
        }
        if let Some(flag_rest) = arg.strip_prefix("--") {
            // Matches ^--[a-zA-Z-]+(=[a-zA-Z0-9_.-]+)?$
            let (name, val_opt) = match flag_rest.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (flag_rest, None),
            };
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphabetic() || c == '-') {
                return Err(format!("Flag Horizon non autorisé : {}", arg));
            }
            if let Some(val) = val_opt
                && (val.is_empty()
                    || !val
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
            {
                return Err(format!("Valeur de flag Horizon non autorisée : {}", arg));
            }
        } else if arg.starts_with('-') {
            return Err(format!("Option courte Horizon non autorisée : {}", arg));
        } else {
            // Positional instance name: unicode letters/digits + safe punctuation, no slashes
            let ok = arg.chars().all(|c| {
                c.is_alphanumeric() || matches!(c, '_' | '-' | ' ' | '\'' | '(' | ')' | '.')
            });
            if !ok {
                return Err(format!("Nom d'instance Horizon non autorisé : {}", arg));
            }
        }
    }
    Ok(())
}

pub(super) fn is_write_op(args: &[String]) -> bool {
    let Some(cmd) = args.first().map(|s| s.as_str()) else {
        return false;
    };
    if cmd == "--sync" && args.iter().any(|a| a == "--list") {
        return false;
    }
    matches!(
        cmd,
        "--sync" | "--upload" | "--rollback" | "--clean" | "--login" | "--logout" | "--set-e2e-key"
    )
}

/// Returns true strictly if `candidate` is newer than `current` using semver ordering.
pub fn is_semver_newer(candidate: &str, current: &str) -> bool {
    let parse = |raw: &str| -> Option<(u64, u64, u64)> {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        let core = trimmed.split(&['-', '+'][..]).next().unwrap_or("");
        let parts: Vec<&str> = core.split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return None;
        }
        let maj = parts[0].parse::<u64>().ok()?;
        let min = parts
            .get(1)
            .and_then(|p| p.parse::<u64>().ok())
            .unwrap_or(0);
        let pat = parts
            .get(2)
            .and_then(|p| p.parse::<u64>().ok())
            .unwrap_or(0);
        Some((maj, min, pat))
    };
    match (parse(candidate), parse(current)) {
        (Some(c), Some(cur)) => c > cur,
        _ => candidate.trim() != current.trim(),
    }
}
