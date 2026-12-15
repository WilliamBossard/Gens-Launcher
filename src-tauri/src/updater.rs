//! Native Rust auto-updater 100% compatible with electron-updater manifests
//! (`latest.yml`, `latest-linux.yml`, `latest-mac.yml`) and Linux APT `.deb` updates.
//! Enables seamless Electron -> Rust upgrades and Rust -> Rust updates with SHA-512 verification.

use crate::game_validation::{ALLOWED_DOWNLOAD_DOMAINS, assert_allowed_https_url};
use crate::horizon::is_semver_newer;
use crate::sandbox::safe_data_dir;
use reqwest::Client;
use serde_json::{Value, json};
#[cfg(target_os = "linux")]
use sha2::Sha256;
use sha2::{Digest, Sha512};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tauri_plugin_opener::OpenerExt;

const REPO_BASE: &str = "https://github.com/WilliamBossard/Gens-Launcher/releases/latest/download";
const API_LATEST: &str =
    "https://api.github.com/repos/WilliamBossard/Gens-Launcher/releases/latest";
#[cfg(target_os = "linux")]
const APT_KEY_SHA256: &str = "9d9f654a0455664fdd3ce1b4fcdccf424fe3bd17614cc9c5ba5133710a7d8cd0";
const UPDATER_ED25519_PUBKEY_B64: &str = "NyF/3kpiyjgAHcI5ydGRTeJ+/E1NmTntqjY8Q8lzbf8=";
const MAX_UPDATE_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB max

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElectronYmlInfo {
    pub version: String,
    pub path: String,
    pub sha512: String,
    pub size: u64,
}

#[derive(Clone, Debug)]
struct PendingUpdate {
    version: String,
    download_url: String,
    file_name: String,
    expected_sha512_b64: String,
    expected_size: u64,
}

pub struct UpdateManager {
    auto_download: AtomicBool,
    user_confirmed: AtomicBool,
    download_in_flight: AtomicBool,
    #[cfg(target_os = "linux")]
    deb_already_installed: AtomicBool,
    pending: Mutex<Option<PendingUpdate>>,
    downloaded_path: Mutex<Option<PathBuf>>,
}

impl UpdateManager {
    pub fn new() -> Self {
        Self {
            auto_download: AtomicBool::new(false),
            user_confirmed: AtomicBool::new(false),
            download_in_flight: AtomicBool::new(false),
            #[cfg(target_os = "linux")]
            deb_already_installed: AtomicBool::new(false),
            pending: Mutex::new(None),
            downloaded_path: Mutex::new(None),
        }
    }

    pub fn set_auto_download(&self, enabled: bool) {
        self.auto_download.store(enabled, Ordering::SeqCst);
    }

    pub fn confirm_update(&self) {
        self.user_confirmed.store(true, Ordering::SeqCst);
    }

    pub fn is_deb_package_installation() -> bool {
        #[cfg(target_os = "linux")]
        {
            if std::env::var("APPIMAGE").is_ok()
                || std::env::var("FLATPAK_ID").is_ok()
                || std::env::var("SNAP").is_ok()
            {
                return false;
            }
            if cfg!(debug_assertions) {
                return false;
            }
            for marker in [
                "/var/lib/dpkg/info/gens-launcher.list",
                "/var/lib/dpkg/info/gens-launcher:amd64.list",
                "/var/lib/dpkg/info/gens-launcher:arm64.list",
                "/usr/share/doc/gens-launcher",
                "/etc/apt/sources.list.d/gens-launcher.list",
            ] {
                if std::path::Path::new(marker).exists() {
                    return true;
                }
            }
            false
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }

    pub async fn check_for_updates(
        &self,
        app: &AppHandle,
        http: &Client,
        is_manual: bool,
    ) -> Value {
        let current = env!("CARGO_PKG_VERSION");

        // Linux .deb path: check GitHub release tag only (download handled by APT)
        let is_deb = tokio::task::spawn_blocking(Self::is_deb_package_installation)
            .await
            .unwrap_or(false);
        if is_deb {
            match http
                .get(API_LATEST)
                .timeout(Duration::from_secs(10))
                .send()
                .await
            {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(rel) = resp.json::<Value>().await {
                        let latest = rel
                            .get("tag_name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim_start_matches('v')
                            .to_string();
                        if !latest.is_empty() && is_semver_newer(&latest, current) {
                            let _ = app.emit(
                                "update-available-prompt",
                                json!({ "version": latest, "isDeb": true }),
                            );
                            return json!({ "success": true, "version": latest, "updateAvailable": true, "isDeb": true });
                        }
                        if is_manual {
                            let _ = app.emit(
                                "update-msg",
                                json!({ "key": "msg_up_to_date", "text": "Gens Launcher est à jour !", "type": "success" }),
                            );
                        }
                        return json!({ "success": true, "version": Value::Null, "updateAvailable": false });
                    }
                }
                _ => {}
            }
            if is_manual {
                let _ = app.emit(
                    "update-msg",
                    json!({ "key": "msg_update_error", "text": "Erreur lors de la vérification des mises à jour.", "type": "error" }),
                );
            }
            return json!({ "success": false, "error": "Impossible de vérifier les mises à jour." });
        }

        // Standard Windows / Linux AppImage / macOS path via electron-updater YAML manifest
        let yml_name = if cfg!(target_os = "windows") {
            "latest.yml"
        } else if cfg!(target_os = "macos") {
            "latest-mac.yml"
        } else {
            "latest-linux.yml"
        };
        let yml_url = format!("{}/{}", REPO_BASE, yml_name);

        let resp = match http
            .get(&yml_url)
            .timeout(Duration::from_secs(10))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            _ => {
                // Fallback to GitHub Releases API if latest.yml is not present yet
                return self
                    .check_via_github_api_fallback(app, http, is_manual)
                    .await;
            }
        };

        let yml_text = match resp.text().await {
            Ok(t) => t,
            Err(e) => {
                if is_manual {
                    let _ = app.emit(
                        "update-msg",
                        json!({ "key": "msg_update_error", "text": "Erreur lecture manifeste de mise à jour.", "type": "error" }),
                    );
                }
                return json!({ "success": false, "error": e.to_string() });
            }
        };

        let sig_url = format!("{}.sig", yml_url);
        let sig_resp = http
            .get(&sig_url)
            .timeout(Duration::from_secs(10))
            .send()
            .await;
        let sig_text = match sig_resp {
            Ok(r) if r.status().is_success() => r.text().await.unwrap_or_default(),
            _ => String::new(),
        };
        if let Err(sig_err) = verify_manifest_ed25519(&yml_text, &sig_text) {
            if is_manual {
                let _ = app.emit(
                    "update-msg",
                    json!({ "key": "msg_update_error", "text": sig_err, "type": "error" }),
                );
            }
            return json!({ "success": false, "error": sig_err });
        }

        let Some(info) = parse_electron_yml(&yml_text) else {
            return self
                .check_via_github_api_fallback(app, http, is_manual)
                .await;
        };

        if is_semver_newer(&info.version, current) {
            let safe_file_name = std::path::Path::new(&info.path)
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.trim())
                .filter(|s| {
                    !s.is_empty() && !s.contains("..") && !s.contains('/') && !s.contains('\\')
                })
                .unwrap_or("Gens-Launcher-Update")
                .to_string();
            let download_url = if info.path.starts_with("https://") {
                info.path.clone()
            } else {
                format!("{}/{}", REPO_BASE, info.path.trim_start_matches('/'))
            };
            if let Ok(mut guard) = self.pending.lock() {
                *guard = Some(PendingUpdate {
                    version: info.version.clone(),
                    download_url,
                    file_name: safe_file_name,
                    expected_sha512_b64: info.sha512.clone(),
                    expected_size: info.size,
                });
            }
            let _ = app.emit(
                "update-available-prompt",
                json!({ "version": info.version }),
            );
            if !is_manual && self.auto_download.load(Ordering::SeqCst) {
                self.download_update(app, http).await;
            }
            return json!({
                "success": true,
                "version": info.version,
                "latestVersion": format!("v{}", info.version),
                "updateAvailable": true
            });
        }

        if is_manual {
            let _ = app.emit(
                "update-msg",
                json!({ "key": "msg_up_to_date", "text": "Gens Launcher est à jour !", "type": "success" }),
            );
        }
        json!({
            "success": true,
            "version": Value::Null,
            "latestVersion": format!("v{}", info.version),
            "updateAvailable": false
        })
    }

    async fn check_via_github_api_fallback(
        &self,
        app: &AppHandle,
        http: &Client,
        is_manual: bool,
    ) -> Value {
        let current = env!("CARGO_PKG_VERSION");
        match http
            .get(API_LATEST)
            .timeout(Duration::from_secs(10))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => {
                if let Ok(v) = r.json::<Value>().await {
                    let tag = v
                        .get("tag_name")
                        .and_then(|t| t.as_str())
                        .unwrap_or(current);
                    let clean = tag.trim_start_matches('v');
                    let newer = is_semver_newer(clean, current);
                    if newer {
                        let _ = app.emit("update-available-prompt", json!({ "version": clean }));
                    } else if is_manual {
                        let _ = app.emit(
                            "update-msg",
                            json!({ "key": "msg_up_to_date", "text": "Gens Launcher est à jour !", "type": "success" }),
                        );
                    }
                    return json!({
                        "success": true,
                        "version": if newer { json!(clean) } else { Value::Null },
                        "latestVersion": tag,
                        "updateAvailable": newer
                    });
                }
            }
            _ => {}
        }
        if is_manual {
            let _ = app.emit(
                "update-msg",
                json!({ "key": "msg_update_error", "text": "Erreur lors de la vérification des mises à jour.", "type": "error" }),
            );
        }
        json!({ "success": false })
    }

    pub async fn download_update(&self, app: &AppHandle, http: &Client) {
        if Self::is_deb_package_installation() {
            return;
        }
        if self
            .download_in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        struct ResetFlag<'a>(&'a AtomicBool);
        impl Drop for ResetFlag<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _guard = ResetFlag(&self.download_in_flight);
        let pending = self.pending.lock().ok().and_then(|g| g.clone());
        let Some(upd) = pending else {
            let _ = app.opener().open_url(
                "https://github.com/WilliamBossard/Gens-Launcher/releases/latest",
                None::<&str>,
            );
            return;
        };

        if let Err(err) = self.download_update_inner(app, http, &upd).await {
            let _ = app.emit(
                "update-msg",
                json!({
                    "key": "msg_update_dl_error",
                    "text": format!("Erreur téléchargement mise à jour : {}", err),
                    "type": "error"
                }),
            );
        }
    }

    async fn download_update_inner(
        &self,
        app: &AppHandle,
        http: &Client,
        upd: &PendingUpdate,
    ) -> Result<(), String> {
        assert_allowed_https_url(&upd.download_url, "updater", ALLOWED_DOWNLOAD_DOMAINS)?;
        if upd.expected_sha512_b64.is_empty() {
            return Err("Empreinte SHA-512 manquante dans le manifeste de mise à jour.".into());
        }

        let _ = http;
        let updates_dir = safe_data_dir().join("updates");
        fs::create_dir_all(&updates_dir).map_err(|e| e.to_string())?;
        let dest_path = updates_dir.join(&upd.file_name);

        let mut on_prog = |_received: u64, total: u64, pct: u64| {
            if total > 0 {
                let _ = app.emit("update-progress", pct);
            }
        };
        crate::network::stream_https_to_file(
            crate::network::StreamDownloadOpts {
                url: &upd.download_url,
                dest: &dest_path,
                allowed_domains: Some(ALLOWED_DOWNLOAD_DOMAINS),
                require_hash_on_multi_tenant: true,
                verify: crate::network::HashVerify::Sha512Base64(&upd.expected_sha512_b64),
                max_bytes: if upd.expected_size > 0 {
                    upd.expected_size.min(MAX_UPDATE_BYTES)
                } else {
                    MAX_UPDATE_BYTES
                },
                check_content_length: false,
                abort_flag: None,
            },
            Some(&mut on_prog),
        )
        .await?;
        if let Ok(mut guard) = self.downloaded_path.lock() {
            *guard = Some(dest_path);
        }
        let _ = app.emit("update-progress", 100);
        let _ = app.emit("update-downloaded", json!({ "version": upd.version }));
        Ok(())
    }

    fn verify_downloaded_sha512(&self, path: &std::path::Path) -> bool {
        let expected_b64 = self
            .pending
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|p| p.expected_sha512_b64.clone()))
            .unwrap_or_default();
        if expected_b64.is_empty() {
            return false;
        }
        let Ok(mut file) = fs::File::open(path) else {
            return false;
        };
        let mut hasher = Sha512::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            match std::io::Read::read(&mut file, &mut buf) {
                Ok(0) => break,
                Ok(n) => hasher.update(&buf[..n]),
                Err(_) => return false,
            }
        }
        let actual_b64 = crate::encoding::base64_encode(&hasher.finalize());
        actual_b64 == expected_b64
    }

    pub fn restart_and_install(&self, app: &AppHandle) {
        if !self.user_confirmed.swap(false, Ordering::SeqCst) {
            return;
        }

        #[cfg(target_os = "linux")]
        {
            if self.deb_already_installed.swap(false, Ordering::SeqCst) {
                app.restart();
                return;
            }
            if let Ok(appimage_path) = std::env::var("APPIMAGE")
                && let Some(downloaded) = self.downloaded_path.lock().ok().and_then(|g| g.clone())
                && self.verify_downloaded_sha512(&downloaded)
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&downloaded, fs::Permissions::from_mode(0o755));
                let target = PathBuf::from(&appimage_path);
                let replaced = fs::rename(&downloaded, &target)
                    .or_else(|_| {
                        let staged = target.with_extension(format!("tmp.{}", std::process::id()));
                        fs::copy(&downloaded, &staged)?;
                        let _ = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755));
                        fs::rename(&staged, &target)?;
                        let _ = fs::remove_file(&downloaded);
                        Ok::<_, std::io::Error>(())
                    })
                    .is_ok();
                if replaced {
                    let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o755));
                    // Delay relaunch by 1s so `app.exit(0)` releases the single-instance lock first.
                    let _ = std::process::Command::new("sh")
                        .args(["-c", "sleep 1; exec \"$1\"", "_"])
                        .arg(&target)
                        .spawn();
                    app.exit(0);
                    return;
                }
            }
            app.restart();
        }

        #[cfg(target_os = "windows")]
        {
            if let Some(installer) = self.downloaded_path.lock().ok().and_then(|g| g.clone())
                && installer.is_file()
                && self.verify_downloaded_sha512(&installer)
                && std::process::Command::new(&installer).spawn().is_ok()
            {
                app.exit(0);
                return;
            }
            app.restart();
        }

        #[cfg(target_os = "macos")]
        {
            if let Some(pkg) = self.downloaded_path.lock().ok().and_then(|g| g.clone())
                && pkg.is_file()
                && self.verify_downloaded_sha512(&pkg)
            {
                let _ = app
                    .opener()
                    .open_path(pkg.to_string_lossy().to_string(), None::<&str>);
                app.exit(0);
                return;
            }
            app.restart();
        }
    }

    pub async fn do_deb_update(&self, app: &AppHandle, http: &Client) -> Result<Value, String> {
        #[cfg(target_os = "linux")]
        {
            if !Self::is_deb_package_installation() {
                return Ok(
                    json!({ "success": false, "errorCode": "NOT_DEB", "error": "Not a .deb installation" }),
                );
            }
            let key_path = "/usr/share/keyrings/gens-launcher-keyring.gpg";
            let sources_path = "/etc/apt/sources.list.d/gens-launcher.list";
            let has_key = std::path::Path::new(key_path).exists();
            let has_sources = std::path::Path::new(sources_path).exists();

            let mut tmp_key_file: Option<PathBuf> = None;
            let pkexec_args: Vec<String> = if !has_key || !has_sources {
                let _ = app.emit(
                    "update-msg",
                    json!({ "key": "msg_apt_setup", "text": "Configuration du dépôt APT...", "type": "info" }),
                );
                let mut parts: Vec<String> = Vec::new();
                if !has_key {
                    let key_resp = http
                        .get("https://williambossard.github.io/Gens-Launcher/public.key")
                        .timeout(Duration::from_secs(15))
                        .send()
                        .await
                        .map_err(|e| e.to_string())?;
                    if !key_resp.status().is_success() {
                        return Ok(
                            json!({ "success": false, "error": format!("Téléchargement public.key HTTP {}", key_resp.status()) }),
                        );
                    }
                    let key_bytes = key_resp.bytes().await.map_err(|e| e.to_string())?;
                    if key_bytes.len() > 64 * 1024 {
                        return Ok(
                            json!({ "success": false, "error": "public.key dépasse la taille maximale autorisée." }),
                        );
                    }
                    let mut h = Sha256::new();
                    h.update(&key_bytes);
                    let actual = crate::encoding::hex_encode(&h.finalize());
                    if actual != APT_KEY_SHA256 {
                        return Ok(
                            json!({ "success": false, "error": format!("Empreinte SHA-256 invalide pour public.key ({})", actual) }),
                        );
                    }
                    let tmp_dir = std::env::temp_dir().join(format!(
                        "gens-apt-{}-{}",
                        std::process::id(),
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_nanos())
                            .unwrap_or(0)
                    ));
                    tokio::fs::create_dir_all(&tmp_dir)
                        .await
                        .map_err(|e| e.to_string())?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ =
                            tokio::fs::set_permissions(&tmp_dir, fs::Permissions::from_mode(0o700))
                                .await;
                    }
                    let tmp = tmp_dir.join("apt_key.asc");
                    tokio::fs::write(&tmp, &key_bytes)
                        .await
                        .map_err(|e| e.to_string())?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = tokio::fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))
                            .await;
                    }
                    tmp_key_file = Some(tmp);
                    parts.push("gpg --batch --yes --dearmor -o \"$1\" \"$2\"".into());
                }
                if !has_sources {
                    parts.push("printf \"%s\\n\" \"$3\" > \"$4\"".into());
                }
                parts.push("apt-get update -qq".into());
                parts.push("apt-get install -y gens-launcher".into());
                let repo_line = format!(
                    "deb [signed-by={}] https://williambossard.github.io/Gens-Launcher ./",
                    key_path
                );
                vec![
                    "sh".into(),
                    "-c".into(),
                    parts.join(" && "),
                    "_".into(),
                    key_path.into(),
                    tmp_key_file
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    repo_line,
                    sources_path.into(),
                ]
            } else {
                vec![
                    "sh".into(),
                    "-c".into(),
                    "apt-get update -qq && apt-get install -y gens-launcher".into(),
                ]
            };

            let _ = app.emit(
                "update-msg",
                json!({ "key": "msg_apt_installing", "text": "Installation en cours...", "type": "info" }),
            );
            let out = tokio::time::timeout(
                Duration::from_secs(180),
                tokio::process::Command::new("pkexec")
                    .args(&pkexec_args)
                    .output(),
            )
            .await
            .map_err(|_| "Timeout (180s) lors de la mise à jour APT.".to_string())?
            .map_err(|e| e.to_string())?;
            if let Some(tmp) = tmp_key_file {
                if let Some(parent) = tmp.parent() {
                    let _ = fs::remove_dir_all(parent);
                } else {
                    let _ = fs::remove_file(tmp);
                }
            }
            if out.status.success() {
                self.deb_already_installed.store(true, Ordering::SeqCst);
                Ok(json!({ "success": true }))
            } else {
                let msg = String::from_utf8_lossy(&out.stderr)
                    .lines()
                    .next()
                    .unwrap_or("APT update failed")
                    .to_string();
                Ok(json!({ "success": false, "error": msg }))
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (app, http);
            Ok(
                json!({ "success": false, "errorCode": "NOT_DEB", "error": "Not a .deb installation" }),
            )
        }
    }
}

#[derive(Clone, Debug)]
struct YmlFileEntry {
    url: String,
    sha512: String,
    size: u64,
}

fn arch_matches(name_lower: &str, target_arch: &str) -> bool {
    if name_lower.contains("universal") {
        return true;
    }
    let is_arm = target_arch == "aarch64" || target_arch == "arm64";
    if is_arm {
        name_lower.contains("arm64") || name_lower.contains("aarch64")
    } else {
        name_lower.contains("x64")
            || name_lower.contains("x86_64")
            || name_lower.contains("amd64")
            || (!name_lower.contains("arm64") && !name_lower.contains("aarch64"))
    }
}

/// Parse an `electron-updater` YAML manifest (`latest.yml`, `latest-linux.yml`, `latest-mac.yml`)
/// and select the best asset for the current OS & CPU architecture.
pub fn parse_electron_yml(content: &str) -> Option<ElectronYmlInfo> {
    parse_electron_yml_for_target(content, std::env::consts::OS, std::env::consts::ARCH)
}

/// Parse an `electron-updater` YAML manifest for an explicit `(target_os, target_arch)`.
/// Enables multi-artifact manifests (e.g. macOS `.zip` for Squirrel.Mac + `.dmg` for Rust,
/// or multi-arch `arm64`/`x64`) with deterministic SHA-512 matching.
pub fn parse_electron_yml_for_target(
    content: &str,
    target_os: &str,
    target_arch: &str,
) -> Option<ElectronYmlInfo> {
    let mut version = String::new();
    let mut top_path = String::new();
    let mut top_sha512 = String::new();
    let mut top_size: u64 = 0;

    let mut files: Vec<YmlFileEntry> = Vec::new();
    let mut cur_file: Option<YmlFileEntry> = None;

    let clean_val = |v: &str| v.trim().trim_matches(|c| c == '\'' || c == '"').to_string();

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let is_indented = raw_line.starts_with(' ') || raw_line.starts_with('\t');

        if let Some(v) = trimmed.strip_prefix("- url:") {
            if let Some(prev) = cur_file.take() {
                files.push(prev);
            }
            cur_file = Some(YmlFileEntry {
                url: clean_val(v),
                sha512: String::new(),
                size: 0,
            });
        } else if is_indented {
            if let Some(ref mut entry) = cur_file {
                if let Some(v) = trimmed.strip_prefix("sha512:") {
                    entry.sha512 = clean_val(v);
                } else if let Some(v) = trimmed.strip_prefix("size:")
                    && let Ok(n) = clean_val(v).parse::<u64>()
                {
                    entry.size = n;
                }
            }
        } else {
            if let Some(prev) = cur_file.take() {
                files.push(prev);
            }
            if let Some(v) = trimmed.strip_prefix("version:") {
                version = clean_val(v);
            } else if let Some(v) = trimmed.strip_prefix("path:") {
                top_path = clean_val(v);
            } else if let Some(v) = trimmed.strip_prefix("sha512:") {
                top_sha512 = clean_val(v);
            } else if let Some(v) = trimmed.strip_prefix("size:")
                && let Ok(n) = clean_val(v).parse::<u64>()
            {
                top_size = n;
            }
        }
    }
    if let Some(prev) = cur_file.take() {
        files.push(prev);
    }

    if version.is_empty() {
        return None;
    }

    // Score entries in `files:` to pick the best native artifact for (target_os, target_arch).
    let best = files.iter().max_by_key(|f| {
        let low = f.url.to_lowercase();
        let mut score: i32 = 0;
        if !f.sha512.is_empty() {
            score += 10;
        }
        if arch_matches(&low, target_arch) {
            score += 20;
        }
        match target_os {
            "macos" => {
                // Rust updater opens .dmg directly; electron-updater uses .zip (path:)
                if low.ends_with(".dmg") {
                    score += 40;
                } else if low.ends_with(".zip") {
                    score += 15;
                }
            }
            "linux" if low.ends_with(".appimage") => {
                score += 40;
            }
            "windows" if low.ends_with(".exe") => {
                score += 40;
            }
            _ => {}
        }
        score
    });

    if let Some(chosen) = best
        && !chosen.url.is_empty()
    {
        return Some(ElectronYmlInfo {
            version,
            path: chosen.url.clone(),
            sha512: if chosen.sha512.is_empty() {
                top_sha512
            } else {
                chosen.sha512.clone()
            },
            size: if chosen.size > 0 {
                chosen.size
            } else {
                top_size
            },
        });
    }

    if top_path.is_empty() {
        return None;
    }
    Some(ElectronYmlInfo {
        version,
        path: top_path,
        sha512: top_sha512,
        size: top_size,
    })
}

pub fn verify_manifest_ed25519(yml_text: &str, sig_b64: &str) -> Result<(), String> {
    let trimmed_sig = sig_b64.trim();
    if trimmed_sig.is_empty() {
        return Err("Signature Ed25519 du manifeste de mise à jour manquante.".into());
    }
    let pub_bytes = crate::encoding::base64_decode(UPDATER_ED25519_PUBKEY_B64)
        .map_err(|e| format!("Clé publique Ed25519 invalide: {}", e))?;
    let sig_bytes = crate::encoding::base64_decode(trimmed_sig)
        .map_err(|_| "Format de signature Ed25519 invalide.".to_string())?;
    let key = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &pub_bytes);
    key.verify(yml_text.as_bytes(), &sig_bytes)
        .map_err(|_| "Signature Ed25519 du manifeste de mise à jour invalide.".to_string())
}
