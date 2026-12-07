//! Minecraft version parsing, Mojang OS/arch/feature rule evaluation,
//! Maven coordinate resolution, and argument template substitution.

use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub fn parse_mc_version(version_str: &str) -> (u32, u32, u32) {
    let s = version_str.trim();
    if s.is_empty() {
        return (0, 0, 0);
    }
    // Snapshot format: YYwWWx (e.g. 26w01a, 24w14a)
    let bytes = s.as_bytes();
    if bytes.len() == 6
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && (bytes[2] == b'w' || bytes[2] == b'W')
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
        && bytes[5].is_ascii_alphabetic()
    {
        let year: u32 = s[0..2].parse().unwrap_or(0);
        if year >= 26 {
            return (year, 0, 0);
        }
        return (1, if year >= 22 { 19 } else { 0 }, 0);
    }

    // Look for "1.X" or "1.X.Y" anywhere (e.g. "fabric-loader-0.15-1.20.4")
    for tok in s.split(|c: char| !c.is_ascii_digit() && c != '.') {
        let parts: Vec<&str> = tok.split('.').filter(|p| !p.is_empty()).collect();
        if parts.len() >= 2 && parts[0] == "1" {
            let minor = parts[1].parse::<u32>().unwrap_or(0);
            let patch = parts
                .get(2)
                .and_then(|p| p.parse::<u32>().ok())
                .unwrap_or(0);
            return (1, minor, patch);
        }
    }

    // Modern format: "26.1-forge-62.1.0" -> (26, 1, 0)
    for tok in s.split(|c: char| !c.is_ascii_digit() && c != '.') {
        let parts: Vec<&str> = tok.split('.').filter(|p| !p.is_empty()).collect();
        if parts.len() >= 2 {
            let maj = parts[0].parse::<u32>().unwrap_or(0);
            let min = parts[1].parse::<u32>().unwrap_or(0);
            let pat = parts
                .get(2)
                .and_then(|p| p.parse::<u32>().ok())
                .unwrap_or(0);
            if maj > 0 {
                return (maj, min, pat);
            }
        }
    }

    (0, 0, 0)
}

pub fn is_modern_forge(doc: &Value) -> bool {
    let Some(id) = doc.get("id").and_then(|v| v.as_str()) else {
        return false;
    };
    let low = id.to_lowercase();
    if low.contains("neoforge") {
        return true;
    }
    let inherits = doc
        .get("inheritsFrom")
        .and_then(|v| v.as_str())
        .unwrap_or(id);
    if inherits == "1.12.2" && low.contains("forge") && !low.contains("2847") {
        // Forge 1.12.2-14.23.5.2851+ uses modern installer format (unlike 2847)
        if doc.get("arguments").is_some() || doc.get("mavenFiles").is_some() {
            return true;
        }
    }
    let (maj, min, _) = parse_mc_version(inherits);
    maj >= 26 || (maj == 1 && min >= 13)
}

/// Returns `group:artifact` or `group:artifact:classifier` for library version deduplication.
pub fn lib_coord_key(coord: &str) -> Option<String> {
    let parts: Vec<&str> = coord.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    if parts.len() >= 4 && !parts[3].is_empty() {
        Some(format!("{}:{}:{}", parts[0], parts[1], parts[3]))
    } else {
        Some(format!("{}:{}", parts[0], parts[1]))
    }
}

pub(super) fn current_os_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

pub(super) fn current_arch_name() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86") {
        "x86"
    } else {
        "x86_64"
    }
}

pub(super) fn default_os_jvm_arg(os_name: &str) -> &'static str {
    match os_name {
        "windows" => {
            "-XX:HeapDumpPath=MojangTricksIntelDriversForPerformance_javaw.exe_minecraft.exe.heapdump"
        }
        "osx" => "-XstartOnFirstThread",
        _ => "-Xss1M",
    }
}

pub(super) fn match_arch(current_arch: &str, rule_arch: &str) -> bool {
    if rule_arch.is_empty() || rule_arch.len() > 32 {
        return false;
    }
    if rule_arch == current_arch {
        return true;
    }
    if current_arch == "arm64" && rule_arch == "aarch64" {
        return true;
    }
    if rule_arch == "^amd64$" {
        return current_arch == "x86_64";
    }
    if rule_arch == "^aarch64$" {
        return current_arch == "arm64";
    }
    if !rule_arch
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_^$|()-".contains(&b))
    {
        return false;
    }
    let trimmed = rule_arch
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(rule_arch);
    for branch in trimmed.split('|') {
        let mut pat = branch.trim();
        let anchored_start = pat.starts_with('^');
        if anchored_start {
            pat = &pat[1..];
        }
        let anchored_end = pat.ends_with('$');
        if anchored_end {
            pat = &pat[..pat.len() - 1];
        }
        let pat = pat
            .strip_prefix('(')
            .and_then(|s| s.strip_suffix(')'))
            .unwrap_or(pat);
        if pat.is_empty() {
            continue;
        }
        let matched = match (anchored_start, anchored_end) {
            (true, true) => current_arch == pat,
            (true, false) => current_arch.starts_with(pat),
            (false, true) => current_arch.ends_with(pat),
            (false, false) => current_arch.contains(pat),
        };
        if matched {
            return true;
        }
    }
    false
}

pub fn eval_rules_full(
    rules: Option<&Value>,
    current_os: &str,
    current_arch: &str,
    features: &HashSet<String>,
) -> bool {
    let Some(arr) = rules.and_then(|v| v.as_array()) else {
        return true;
    };
    if arr.is_empty() {
        return true;
    }
    let has_allow = arr
        .iter()
        .any(|r| r.get("action").and_then(|v| v.as_str()) == Some("allow"));
    let mut allowed = !has_allow;
    for r in arr {
        let mut matches = true;
        if let Some(os_obj) = r.get("os").and_then(|v| v.as_object()) {
            if let Some(name) = os_obj.get("name").and_then(|v| v.as_str())
                && name != current_os
            {
                matches = false;
            }
            if matches
                && let Some(arch) = os_obj.get("arch").and_then(|v| v.as_str())
                && !match_arch(current_arch, arch)
            {
                matches = false;
            }
        }
        if matches && let Some(feat_obj) = r.get("features").and_then(|v| v.as_object()) {
            for (k, v) in feat_obj {
                let want = v.as_bool().unwrap_or(false);
                if want != features.contains(k) {
                    matches = false;
                    break;
                }
            }
        }
        if matches {
            allowed = r.get("action").and_then(|v| v.as_str()) == Some("allow");
        }
    }
    allowed
}

pub fn should_skip_lib(lib: &Value, current_os: &str, current_arch: &str) -> bool {
    if let Some(name) = lib.get("name").and_then(|v| v.as_str()) {
        let is_arm64 = current_arch == "arm64";
        let is_x86 = current_arch == "x86";
        let is_x64 = current_arch == "x86_64";

        if name.contains("-arm64") && !is_arm64 {
            return true;
        }
        if name.contains("-arm32") {
            return true;
        }
        if (name.ends_with("-x86") || name.contains("-x86:")) && !is_x86 {
            return true;
        }
        if (name.contains("-x86_64") || name.contains("-amd64")) && !is_x64 {
            return true;
        }
        if is_arm64 {
            for bare in [
                ":natives-linux",
                ":natives-windows",
                ":natives-macos",
                ":natives-osx",
            ] {
                if name.ends_with(bare) || name.contains(&format!("{}:", bare)) {
                    return true;
                }
            }
        }
    }
    if let Some(rules) = lib.get("rules") {
        let empty = HashSet::new();
        return !eval_rules_full(Some(rules), current_os, current_arch, &empty);
    }
    false
}

fn strip_jar_suffix(s: &str) -> &str {
    s.strip_suffix("@jar")
        .or_else(|| s.strip_suffix("@JAR"))
        .unwrap_or(s)
}

pub fn maven_coord_to_path(coord: &str) -> Option<String> {
    let parts: Vec<&str> = coord.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = strip_jar_suffix(parts[2]);
    let suffix = if parts.len() >= 4 && !parts[3].is_empty() {
        let cls = strip_jar_suffix(parts[3]);
        if cls.is_empty() {
            String::new()
        } else {
            format!("-{}", cls)
        }
    } else {
        String::new()
    };
    Some(format!(
        "{}/{}/{}/{}-{}{}.jar",
        group, artifact, version, artifact, version, suffix
    ))
}

pub(super) fn extract_arg_strings(
    item: &Value,
    current_os: &str,
    current_arch: &str,
    features: &HashSet<String>,
) -> Vec<String> {
    if let Some(s) = item.as_str() {
        return vec![s.to_string()];
    }
    if let Some(obj) = item.as_object() {
        if !eval_rules_full(obj.get("rules"), current_os, current_arch, features) {
            return Vec::new();
        }
        if let Some(val) = obj.get("value") {
            if let Some(s) = val.as_str() {
                return vec![s.to_string()];
            }
            if let Some(arr) = val.as_array() {
                return arr
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect();
            }
        }
    }
    Vec::new()
}

pub fn substitute_vars(input: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = input.to_string();
    for (k, v) in vars {
        if out.contains(k) {
            out = out.replace(k, v);
        }
    }
    out
}
