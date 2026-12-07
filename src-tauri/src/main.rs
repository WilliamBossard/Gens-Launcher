#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archive;
mod commands;
mod crypto;
mod discord;
mod encoding;
mod fs_ops;
mod game;
mod game_validation;
mod horizon;
mod nbt;
mod network;
mod ping;
mod sandbox;
mod system;
#[cfg(test)]
mod tests_suite;
mod updater;

use reqwest::Client;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

pub(crate) struct AppState {
    pub(crate) http: Client,
    pub(crate) discord: Arc<discord::DiscordRpc>,
    pub(crate) game: Arc<game::GameManager>,
    pub(crate) updater: Arc<updater::UpdateManager>,
    pub(crate) cancel_ms_auth: Arc<AtomicBool>,
    pub(crate) offline_mode: Arc<AtomicBool>,
    pub(crate) renderer_shown: Arc<AtomicBool>,
    pub(crate) pending_auto_launch: Arc<std::sync::Mutex<Option<String>>>,
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h1 = (bytes[i + 1] as char).to_digit(16);
            let h2 = (bytes[i + 2] as char).to_digit(16);
            if let (Some(a), Some(b)) = (h1, h2) {
                out.push(((a << 4) | b) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn parse_auto_launch_arg(argv: &[String]) -> Option<String> {
    const PREFIX: &str = "--auto-launch=";
    for arg in argv {
        if let Some(rest) = arg.strip_prefix(PREFIX) {
            let trimmed = rest.trim_matches(|c| c == '"' || c == '\'').trim();
            if !trimmed.is_empty() {
                return Some(percent_decode(trimmed));
            }
        }
    }
    None
}

#[tauri::command]
async fn ipc_send(
    app: AppHandle,
    state: State<'_, AppState>,
    channel: String,
    data: Value,
) -> Result<(), String> {
    match channel.as_str() {
        "update-discord" => {
            let discord = Arc::clone(&state.discord);
            tokio::task::spawn_blocking(move || {
                if let Err(e) = discord.update_activity(&data) {
                    system::main_log(&format!("[Discord] Erreur update_activity : {}", e));
                }
            });
        }
        "cancel-login-microsoft" => {
            state.cancel_ms_auth.store(true, Ordering::SeqCst);
        }
        "launch-game" => {
            let game = Arc::clone(&state.game);
            let http = state.http.clone();
            let app_clone = app.clone();
            tokio::spawn(async move {
                game.launch_game(app_clone, http, data).await;
            });
        }
        "hide-window" => {
            if let Some(w) = app.get_webview_window("main") {
                #[cfg(target_os = "linux")]
                {
                    let _ = w.set_skip_taskbar(true);
                    let _ = w.minimize();
                }
                let _ = w.hide();
            }
        }
        "minimize-window" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.minimize();
            }
        }
        "show-window" | "overlay-ready" => {
            state.renderer_shown.store(true, Ordering::SeqCst);
            if let Some(w) = app.get_webview_window("main") {
                #[cfg(target_os = "linux")]
                let _ = w.set_skip_taskbar(false);
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }
        "restore-main-window" => {
            state.renderer_shown.store(true, Ordering::SeqCst);
            if let Some(w) = app.get_webview_window("main") {
                use tauri::{LogicalSize, Size};
                #[cfg(target_os = "linux")]
                let _ = w.set_skip_taskbar(false);
                let _ = w.set_decorations(true);
                let _ = w.set_resizable(true);
                let _ = w.set_maximizable(true);
                let _ = w.set_min_size(Some(Size::Logical(LogicalSize::new(1000.0, 600.0))));
                let _ = w.set_size(Size::Logical(LogicalSize::new(1200.0, 800.0)));
                let _ = w.center();
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }
        "set-offline-mode" => {
            state
                .offline_mode
                .store(data.as_bool().unwrap_or(false), Ordering::SeqCst);
        }
        "set-auto-download" => {
            state
                .updater
                .set_auto_download(data.as_bool().unwrap_or(false));
        }
        "download-update" => {
            let upd = Arc::clone(&state.updater);
            let http = state.http.clone();
            let app_clone = app.clone();
            tokio::spawn(async move {
                upd.download_update(&app_clone, &http).await;
            });
        }
        "confirm-update" => {
            state.updater.confirm_update();
        }
        "set-taskbar-progress" => {
            if let Some(w) = app.get_webview_window("main") {
                use tauri::window::{ProgressBarState, ProgressBarStatus};
                let pct = data.as_f64().unwrap_or(-1.0);
                let pb = if pct < 0.0 {
                    ProgressBarState {
                        status: Some(ProgressBarStatus::None),
                        progress: None,
                    }
                } else {
                    let norm = if pct > 0.0 && pct < 1.0 {
                        (pct * 100.0).round() as u64
                    } else {
                        pct.round() as u64
                    };
                    ProgressBarState {
                        status: Some(ProgressBarStatus::Normal),
                        progress: Some(norm.min(100)),
                    }
                };
                let _ = w.set_progress_bar(pb);
            }
        }
        "update-jump-list" => {
            tokio::task::spawn_blocking(move || {
                system::update_jump_list(&data);
            });
        }
        "restart_app" => state.updater.restart_and_install(&app),
        "relaunch-app" => app.restart(),
        "quit-app" => app.exit(0),
        other => {
            system::main_log(&format!("[IPC] Canal ipc_send inconnu ignoré : {}", other));
        }
    }
    Ok(())
}

fn build_boot_script(is_auto_launch: bool) -> String {
    let app_data = sandbox::app_data_root().to_string_lossy().to_string();
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "user".into());
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "localhost".into());
    let temp = std::env::temp_dir().to_string_lossy().to_string();
    let (totalmem, freemem) = system::get_mem_info();
    let cpu_count = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let platform = if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };

    let boot = json!({
        "appData": app_data,
        "platform": platform,
        "arch": arch,
        "version": env!("CARGO_PKG_VERSION"),
        "homedir": home,
        "username": user,
        "hostname": host,
        "tempdir": temp,
        "totalmem": totalmem,
        "freemem": freemem,
        "cpuCount": cpu_count,
        "isAutoLaunch": is_auto_launch,
        "isAppImage": std::env::var("APPIMAGE").is_ok()
    });
    format!("window.__GENS_BOOT__ = {};", boot)
}

fn read_saved_settings() -> Value {
    std::fs::read_to_string(sandbox::safe_data_dir().join("settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or(Value::Null)
}

fn load_tray_labels() -> (String, String) {
    let lang = read_saved_settings()
        .get("language")
        .and_then(|l| l.as_str())
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_else(|| "fr".into());
    let locale_json = if lang.starts_with("en") {
        include_str!("../../frontend/src/locales/en.json")
    } else {
        include_str!("../../frontend/src/locales/fr.json")
    };
    let parsed = serde_json::from_str::<Value>(locale_json).unwrap_or(Value::Null);
    let show_lbl = parsed
        .get("ctx_tray_show")
        .and_then(|v| v.as_str())
        .unwrap_or("Afficher Gens Launcher")
        .to_string();
    let quit_lbl = parsed
        .get("ctx_tray_quit")
        .and_then(|v| v.as_str())
        .unwrap_or("Quitter")
        .to_string();
    (show_lbl, quit_lbl)
}

fn setup_system_tray(app: &tauri::App) {
    use tauri::menu::{MenuBuilder, MenuItemBuilder};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let (show_lbl, quit_lbl) = load_tray_labels();

    let Ok(show_item) = MenuItemBuilder::with_id("tray_show", show_lbl).build(app) else {
        return;
    };
    let Ok(quit_item) = MenuItemBuilder::with_id("tray_quit", quit_lbl).build(app) else {
        return;
    };
    let Ok(menu) = MenuBuilder::new(app)
        .item(&show_item)
        .separator()
        .item(&quit_item)
        .build()
    else {
        return;
    };

    let mut builder = TrayIconBuilder::new()
        .tooltip("Gens Launcher")
        .menu(&menu)
        .on_menu_event(|app_handle, event| match event.id().as_ref() {
            "tray_show" => {
                if let Some(w) = app_handle.get_webview_window("main") {
                    #[cfg(target_os = "linux")]
                    let _ = w.set_skip_taskbar(false);
                    let _ = w.unminimize();
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
            "tray_quit" => {
                app_handle.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
                && let Some(w) = tray.app_handle().get_webview_window("main") {
                    #[cfg(target_os = "linux")]
                    let _ = w.set_skip_taskbar(false);
                    let _ = w.unminimize();
                    let _ = w.show();
                    let _ = w.set_focus();
                }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    if let Err(e) = builder.build(app) {
        system::main_log(&format!("[Tray] Impossible d'initialiser le Tray : {}", e));
    }
}

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".into());
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".into()
        };
        system::main_log(&format!(
            "[PANIC] thread='{}' at {} — {}",
            thread, location, msg
        ));
        default_hook(info);
    }));
}

fn main() {
    system::init_main_log();
    install_panic_hook();
    system::main_log("Gens Launcher (Rust + Tauri v2) démarré.");
    horizon::migrate_legacy_bin();

    let saved_settings = read_saved_settings();
    let initial_offline = saved_settings
        .get("offlineMode")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let disable_rpc = saved_settings
        .get("disableRPC")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let cli_args: Vec<String> = std::env::args().collect();
    let initial_auto_launch = parse_auto_launch_arg(&cli_args);
    let is_initial_auto = initial_auto_launch.is_some();
    let boot_script = build_boot_script(is_initial_auto);
    let renderer_shown = Arc::new(AtomicBool::new(false));
    let pending_auto_launch = Arc::new(std::sync::Mutex::new(initial_auto_launch));
    let state = AppState {
        http: network::build_http_client(),
        discord: Arc::new(discord::DiscordRpc::new()),
        game: Arc::new(game::GameManager::new()),
        updater: Arc::new(updater::UpdateManager::new()),
        cancel_ms_auth: Arc::new(AtomicBool::new(false)),
        offline_mode: Arc::new(AtomicBool::new(initial_offline)),
        renderer_shown: Arc::clone(&renderer_shown),
        pending_auto_launch: Arc::clone(&pending_auto_launch),
    };

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(inst) = parse_auto_launch_arg(&argv) {
                let _ = app.emit("trigger-auto-launch", inst);
                // Safety fallback: show window after 2.5s if overlay-ready didn't already show it
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
                    if let Some(w) = handle.get_webview_window("main") {
                        let _ = w.unminimize();
                        let _ = w.show();
                        let _ = w.set_focus();
                    }
                });
            } else if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            ipc_send,
            commands::cmd_fs_op,
            commands::cmd_ping_server,
            commands::cmd_hash_file,
            commands::cmd_hash_buffer,
            commands::cmd_nbt_parse,
            commands::cmd_nbt_write,
            commands::cmd_reconnect_discord,
            commands::cmd_download_file_stream,
            commands::cmd_download_mrpack_files,
            commands::cmd_download_curseforge_files,
            commands::cmd_search_modrinth,
            commands::cmd_check_mod_updates,
            commands::cmd_fetch_curseforge,
            commands::cmd_fetch_mojang_raw_skin,
            commands::cmd_fetch_mojang_profile,
            commands::cmd_upload_mojang_skin,
            commands::cmd_login_microsoft,
            commands::cmd_refresh_microsoft,
            commands::cmd_delete_msa_cache,
            commands::cmd_check_internet,
            commands::cmd_check_for_updates,
            commands::cmd_install_adoptium_java,
            commands::cmd_delete_java,
            commands::cmd_install_horizon,
            commands::cmd_export_diagnostic,
            commands::cmd_extract_zip,
            commands::cmd_extract_tar,
            commands::cmd_compress_folder,
            commands::cmd_read_zip_text,
            commands::cmd_read_zip_text_batch,
            commands::cmd_check_java,
            commands::cmd_scan_java_versions,
            commands::cmd_run_forge_installer,
            commands::cmd_get_still_running,
            commands::cmd_force_stop_game,
            commands::cmd_get_horizon_settings,
            commands::cmd_save_horizon_settings,
            commands::cmd_check_horizon_status,
            commands::cmd_call_horizon,
            commands::cmd_horizon_set_e2e_key,
            commands::cmd_horizon_get_e2e_key,
            commands::cmd_horizon_disconnect,
            commands::cmd_get_mem_info,
            commands::cmd_open_external,
            commands::cmd_open_path,
            commands::cmd_show_item_in_folder,
            commands::cmd_write_clipboard,
            commands::cmd_get_folder_size,
            commands::cmd_duplicate_instance_folder,
            commands::cmd_copy_image_to_sandbox,
            commands::cmd_copy_file_to_sandbox,
            commands::cmd_check_shortcut_exists,
            commands::cmd_create_desktop_shortcut,
            commands::cmd_delete_desktop_shortcut,
            commands::cmd_open_file_dialog,
            commands::cmd_consume_pending_auto_launch,
            commands::cmd_do_deb_update,
            commands::cmd_read_secure_json,
            commands::cmd_write_secure_json,
            commands::cmd_auto_backup_instance,
            commands::cmd_collect_crash_logs,
            commands::cmd_bootstrap_storage,
            commands::cmd_verify_repair_instance,
            commands::cmd_analyze_crash,
            commands::cmd_detect_required_java_version,
            commands::cmd_sync_servers_dat,
            commands::cmd_ensure_loader_profile,
            commands::cmd_prepare_forge_installer,
            commands::cmd_find_managed_java,
            commands::cmd_detect_loader_from_folder,
            commands::cmd_copy_filtered_overrides,
            commands::cmd_inject_default_instance_files,
            commands::cmd_rename_horizon_instance,
            commands::cmd_has_instance_libraries,
            commands::cmd_get_managed_java_status,
            commands::cmd_set_default_instance_profile,
            commands::cmd_read_horizon_json,
            commands::cmd_load_skin_caches,
            commands::cmd_write_horizon_json,
            commands::cmd_get_mojang_versions,
            commands::cmd_inspect_instance_folder,
            commands::cmd_find_instance_icon,
            commands::cmd_clean_instance_icons,
            commands::cmd_read_servers_dat_ips,
            commands::cmd_list_instance_content,
            commands::cmd_toggle_instance_content,
            commands::cmd_delete_instance_content,
            commands::cmd_list_instance_worlds,
        ])
        .setup(move |app| {
            setup_system_tray(app);
            let is_auto = is_initial_auto;
            let _win = tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title("Gens Launcher")
            .inner_size(if is_auto { 420.0 } else { 1200.0 }, if is_auto { 360.0 } else { 800.0 })
            .min_inner_size(if is_auto { 420.0 } else { 1000.0 }, if is_auto { 360.0 } else { 600.0 })
            .resizable(!is_auto)
            .decorations(!is_auto)
            .visible(false)
            .center()
            .initialization_script(&boot_script)
            .on_navigation(|url| {
                let s = url.as_str();
                s == "about:blank"
                    || s.starts_with("tauri://")
                    || s.starts_with("http://tauri.localhost")
                    || s.starts_with("https://tauri.localhost")
                    || (cfg!(debug_assertions) && s.starts_with("http://localhost:5173"))
            })
            .build()?;

            // Safety show timer (3s normal, 2.5s auto-launch) if renderer doesn't emit show-window / overlay-ready in time (parité Node main.js:600-629)
            {
                let handle = app.handle().clone();
                let shown_flag = Arc::clone(&renderer_shown);
                let delay_ms = if is_auto { 2500 } else { 3000 };
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                    if !shown_flag.swap(true, Ordering::SeqCst)
                        && let Some(w) = handle.get_webview_window("main")
                    {
                        let _ = w.show();
                        let _ = w.set_focus();
                    }
                });
            }

            // Auto-connect Discord RPC on startup (matching Node main.js)
            if disable_rpc || initial_offline {
                app.state::<AppState>().discord.set_enabled(false);
            } else {
                let st = app.state::<AppState>();
                let discord = Arc::clone(&st.discord);
                tauri::async_runtime::spawn_blocking(move || {
                    match discord.connect() {
                        Ok(()) => system::main_log("Discord RPC connecté."),
                        Err(_) => system::main_log("Discord RPC: Impossible de se connecter pour le moment."),
                    }
                });
            }

            // Automatic startup update check after 3s (matching Node main.js)
            {
                let st = app.state::<AppState>();
                let upd = Arc::clone(&st.updater);
                let http = st.http.clone();
                let offline_flag = Arc::clone(&st.offline_mode);
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    if offline_flag.load(Ordering::SeqCst) {
                        system::main_log("Info : Vérification des MAJ annulée (offlineMode actif).");
                        return;
                    }
                    let _ = upd.check_for_updates(&handle, &http, false).await;
                });
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Erreur démarrage Gens Launcher (Tauri)");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            let st = app_handle.state::<AppState>();
            st.discord.disconnect();
            horizon::shutdown_active_child();
            system::flush_main_log();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    pub(crate) fn with_temp_sandbox<F: FnOnce(&std::path::Path)>(f: F) {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "gens_launcher_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        sandbox::set_test_data_dir(Some(tmp.clone()));
        f(&tmp);
        sandbox::set_test_data_dir(None);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_hex_and_base64_roundtrip() {
        let data = b"Gens Launcher Rust 2026!";
        assert_eq!(encoding::hex_decode(&encoding::hex_encode(data)).unwrap(), data);
        assert_eq!(encoding::base64_decode(&encoding::base64_encode(data)).unwrap(), data);
    }

    #[test]
    fn test_ssrf_blocks_private_ips() {
        assert!(ping::is_private_or_reserved_ip("127.0.0.1".parse::<IpAddr>().unwrap()));
        assert!(ping::is_private_or_reserved_ip("10.0.0.5".parse::<IpAddr>().unwrap()));
        assert!(ping::is_private_or_reserved_ip("192.168.1.1".parse::<IpAddr>().unwrap()));
        assert!(ping::is_private_or_reserved_ip("169.254.169.254".parse::<IpAddr>().unwrap()));
        assert!(!ping::is_private_or_reserved_ip("8.8.8.8".parse::<IpAddr>().unwrap()));
    }

    #[test]
    fn test_sandbox_rejects_escape_unc_and_renderer_secrets() {
        with_temp_sandbox(|root| {
            let inside = root.join("instances").join("test");
            assert!(sandbox::assert_write_sandbox(&inside.to_string_lossy()).is_ok());

            let escape = root.join("..").join("evil.txt");
            assert!(sandbox::assert_write_sandbox(&escape.to_string_lossy()).is_err());

            assert!(sandbox::assert_write_sandbox(r"\\evil-server\share\file.txt").is_err());
            assert!(sandbox::assert_write_sandbox(r"/\evil-server/share/file.txt").is_err());

            // Renderer denylist: secrets & java/ writes blocked
            let secret = root.join(".secret_key");
            assert!(sandbox::assert_renderer_path_allowed(&secret, sandbox::AccessMode::Read).is_err());
            let msa = root.join("msa-cache").join("gens-1.json");
            assert!(sandbox::assert_renderer_path_allowed(&msa, sandbox::AccessMode::Read).is_err());
            let java_write = root.join("java").join("jre21").join("evil.dll");
            assert!(sandbox::assert_renderer_path_allowed(&java_write, sandbox::AccessMode::Write).is_err());
            assert!(sandbox::assert_renderer_path_allowed(root, sandbox::AccessMode::Delete).is_err());
        });
    }

    #[test]
    fn test_game_validation_blocks_dangerous_jvm_and_overrides() {
        with_temp_sandbox(|root| {
            assert!(game_validation::validate_custom_jvm_args(Some(&json!(["-XX:+UseG1GC"]))).is_ok());
            assert!(game_validation::validate_custom_jvm_args(Some(&json!(["-javaagent:evil.jar"]))).is_err());
            assert!(game_validation::validate_custom_jvm_args(Some(&json!(["-jar"]))).is_err());
            assert!(game_validation::validate_custom_jvm_args(Some(&json!(["--module-path=/tmp"]))).is_err());
            assert!(game_validation::validate_custom_jvm_args(Some(&json!(["@argfile.txt"]))).is_err());
            assert!(game_validation::validate_custom_launch_args(Some(&json!(["--accessToken=stolen"]))).is_err());
            assert!(game_validation::validate_safe_segment("../1.20", "version").is_err());
            assert!(game_validation::validate_safe_segment("1.21.4", "version").is_ok());

            // Out-of-sandbox override rejected
            let bad_opts = json!({ "overrides": { "gameDirectory": root.join("..").join("outside").to_string_lossy() } });
            assert!(game_validation::validate_launch_overrides(&bad_opts).is_err());

            // Non-HTTPS override URL rejected
            let bad_url = json!({ "overrides": { "url": { "meta": "http://piston-meta.mojang.com/x" } } });
            assert!(game_validation::validate_launch_overrides(&bad_url).is_err());

            // Executable open_path blocked
            assert!(system::is_blocked_executable_path(&root.join("evil.exe")));
            assert!(system::is_blocked_executable_path(&root.join("run.bat")));
            assert!(!system::is_blocked_executable_path(&root.join("latest.log")));
        });
    }

    #[test]
    fn test_crypto_roundtrip() {
        with_temp_sandbox(|root| {
            let enc = crypto::encrypt_string("{\"list\":[]}").unwrap();
            let dec = crypto::decrypt_string(&enc).unwrap();
            assert_eq!(dec, "{\"list\":[]}");
            assert_eq!(crypto::hash_bytes(b"abc", "md5").unwrap(), "900150983cd24fb0d6963f7d28e17f72");
            assert_eq!(crypto::hash_bytes(b"abc", "sha1").unwrap(), "a9993e364706816aba3e25717850c26c9cd0d89d");
            assert_eq!(crypto::hash_bytes(b"abc", "sha256").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");

            // Streaming hash_file (> 64 KiB to exercise multi-chunk reading across all algorithms)
            let big_data: Vec<u8> = (0..150_000usize).map(|i| ((i * 31 + 7) % 256) as u8).collect();
            let big_path = root.join("stream_hash_test.bin");
            std::fs::write(&big_path, &big_data).unwrap();
            for algo in ["md5", "sha1", "sha256", "sha512"] {
                assert_eq!(
                    crypto::hash_file(&big_path, algo).unwrap(),
                    crypto::hash_bytes(&big_data, algo).unwrap()
                );
            }
        });
    }

    #[test]
    fn test_motd_single_line_css_classes() {
        let comp = json!({ "text": "§aHypixel\n§c[1.8]" });
        let html = ping::parse_motd_html(&comp);
        assert!(html.contains("mc-c-green"));
        assert!(html.contains("mc-c-red"));
        assert!(!html.contains("<br>"));
        assert!(!html.contains("style="));
    }

    #[test]
    fn test_horizon_and_java_schemas() {
        with_temp_sandbox(|_| {
            let h = horizon::check_horizon_status();
            assert!(h.get("installed").is_some());
            assert!(h.get("localVersion").is_some());
            assert!(h.get("linked").is_some());
            assert!(h.get("provider").is_some());

            let j = game::scan_java_versions();
            assert_eq!(j.get("success").and_then(|v| v.as_bool()), Some(true));
            assert!(j.get("paths").and_then(|v| v.as_array()).is_some());
        });
    }

    #[test]
    fn test_fs_ops_and_zip_roundtrip() {
        with_temp_sandbox(|root| {
            let sub = root.join("_rust_test_tmp");
            let file_p = sub.join("hello.txt");
            let w = fs_ops::handle_fs("fs:writeFile", &json!([file_p.to_string_lossy(), "bonjour", "utf8"]));
            assert_eq!(w.get("ok").and_then(|v| v.as_bool()), Some(true));

            let r = fs_ops::handle_fs("fs:readFile", &json!([file_p.to_string_lossy(), "utf8"]));
            assert_eq!(r.get("data").and_then(|v| v.as_str()), Some("bonjour"));

            let zip_p = root.join("_rust_test_tmp.zip");
            let c = archive::compress_folder(None, &sub.to_string_lossy(), &zip_p.to_string_lossy(), &[]).unwrap();
            assert_eq!(c.get("success").and_then(|v| v.as_bool()), Some(true));

            // Compressing the root GensLauncher folder itself must be rejected
            assert!(archive::compress_folder(None, &root.to_string_lossy(), &zip_p.to_string_lossy(), &[]).is_err());

            let rz = archive::read_zip_text(&zip_p.to_string_lossy(), &["hello.txt".into()]).unwrap();
            assert_eq!(rz.get("text").and_then(|v| v.as_str()), Some("bonjour"));
        });
    }

    #[test]
    fn test_nbt_parser_basic_compound() {
        let mut buf = vec![10, 0, 0, 8, 0, 4];
        buf.extend_from_slice(b"name");
        buf.extend_from_slice(&[0, 7]);
        buf.extend_from_slice(b"Hypixel");
        buf.push(0);
        let parsed = nbt::parse_nbt(&buf).unwrap();
        assert_eq!(parsed.pointer("/value/name/value").and_then(|v| v.as_str()), Some("Hypixel"));

        // Truncated/oversized array must be rejected
        let bad = vec![10, 0, 0, 7, 0, 1, b'x', 0x7f, 0xff, 0xff, 0xff];
        assert!(nbt::parse_nbt(&bad).is_err());
    }

    #[test]
    fn test_mc_version_parsing_arch_rules_and_semver() {
        assert_eq!(game::parse_mc_version("26.1-forge-62.1.0"), (26, 1, 0));
        assert_eq!(game::parse_mc_version("fabric-loader-0.16.0-1.21.4"), (1, 21, 4));
        assert_eq!(game::parse_mc_version("26w01a"), (26, 0, 0));
        assert_eq!(game::parse_mc_version("14w10a"), (1, 0, 0));

        assert!(game::is_modern_forge(&json!({ "id": "26.1-forge-62.1.0", "inheritsFrom": "26.1" })));
        assert!(game::is_modern_forge(&json!({ "id": "neoforge-21.1.0", "inheritsFrom": "1.21.1" })));
        assert!(!game::is_modern_forge(&json!({ "id": "1.12.2-forge", "inheritsFrom": "1.12.2" })));

        // Arch filtering: bare natives-linux skipped on arm64, ^x86$ skipped on x86_64
        assert!(game::should_skip_lib(&json!({ "name": "org.lwjgl:lwjgl:3.3.3:natives-linux" }), "linux", "arm64"));
        assert!(!game::should_skip_lib(&json!({ "name": "org.lwjgl:lwjgl:3.3.3:natives-linux-arm64" }), "linux", "arm64"));
        assert!(game::should_skip_lib(
            &json!({ "name": "foo:bar:1.0", "rules": [{ "action": "allow", "os": { "arch": "^x86$" } }] }),
            "windows",
            "x86_64"
        ));

        // Semver ordering: never downgrade v1.5.0 -> v1.4.0
        assert!(!horizon::is_semver_newer("v1.4.0", "v1.5.0"));
        assert!(horizon::is_semver_newer("v1.5.1", "v1.5.0"));
        assert!(!horizon::is_semver_newer("1.9.4", "v1.9.4"));
    }

    #[test]
    fn test_domain_allowlist_and_shortcut_sanitization() {
        assert!(game_validation::is_allowed_domain("cdn.modrinth.com", game_validation::ALLOWED_DOWNLOAD_DOMAINS));
        assert!(!game_validation::is_allowed_domain("evil-modrinth.com", game_validation::ALLOWED_DOWNLOAD_DOMAINS));
        assert!(game_validation::is_allowed_domain("objects.githubusercontent.com", game_validation::MULTI_TENANT_DOMAINS));
        assert_eq!(system::sanitize_shortcut_name("CON"), "");
        assert_eq!(system::sanitize_shortcut_name("My Instance; rm -rf /"), "My Instance rm -rf");
    }

    #[test]
    fn test_parse_electron_yml_manifest() {
        let yml = "\
version: 2.0.0
files:
  - url: Gens-Launcher_2.0.0_x64-setup.exe
    sha512: abcdef123456==
    size: 11400000
path: Gens-Launcher_2.0.0_x64-setup.exe
sha512: abcdef123456==
releaseDate: '2026-11-27T15:00:00.000Z'
";
        let info = updater::parse_electron_yml(yml).unwrap();
        assert_eq!(info.version, "2.0.0");
        assert_eq!(info.path, "Gens-Launcher_2.0.0_x64-setup.exe");
        assert_eq!(info.sha512, "abcdef123456==");
        assert_eq!(info.size, 11400000);
    }

    #[test]
    fn test_horizon_args_whitelist_and_settings_merge() {
        // Public commands allowed
        assert!(horizon::validate_horizon_args(&["--sync".into(), "Survival 1.21".into()], false).is_ok());
        assert!(horizon::validate_horizon_args(&["--check".into(), "--dry-run".into()], false).is_ok());
        // Internal-only commands blocked on public call-horizon
        assert!(horizon::validate_horizon_args(&["--logout".into()], false).is_err());
        assert!(horizon::validate_horizon_args(&["--logout".into()], true).is_ok());
        // Injection / traversal blocked
        assert!(horizon::validate_horizon_args(&["--sync".into(), "../evil".into()], false).is_err());
        assert!(horizon::validate_horizon_args(&["--sync".into(), "a;rm -rf".into()], false).is_err());
        assert!(horizon::validate_horizon_args(&["--evil-cmd".into()], true).is_err());

        with_temp_sandbox(|_| {
            // Save initial settings with deltaThreshold alias + selectiveProfiles
            horizon::save_horizon_settings(&json!({
                "provider": "dropbox",
                "syncMode": "SMART",
                "deltaThreshold": 12,
                "e2eEncryption": true,
                "selectiveProfiles": { "Survival": "ESSENTIAL", "Bad": "INVALID" }
            }))
            .unwrap();
            // Partial update must merge instead of wiping previous fields
            horizon::save_horizon_settings(&json!({ "autoSync": false })).unwrap();
            let s = horizon::get_horizon_settings();
            assert_eq!(s.get("provider").and_then(|v| v.as_str()), Some("dropbox"));
            assert_eq!(s.get("deltaCleanupThreshold").and_then(|v| v.as_i64()), Some(12));
            assert_eq!(s.get("e2eEncryption").and_then(|v| v.as_bool()), Some(true));
            assert_eq!(s.get("autoSync").and_then(|v| v.as_bool()), Some(false));
            assert_eq!(s.pointer("/selectiveProfiles/Survival").and_then(|v| v.as_str()), Some("ESSENTIAL"));
            assert!(s.pointer("/selectiveProfiles/Bad").is_none());

            // Invalid provider / out-of-bounds threshold rejected
            assert!(horizon::save_horizon_settings(&json!({ "provider": "evil" })).is_err());
            assert!(horizon::save_horizon_settings(&json!({ "deltaCleanupThreshold": 999 })).is_err());
        });
    }

    #[test]
    fn test_magic_bytes_and_sandbox_upload_guards() {
        assert!(network::is_valid_image_magic(b"\x89PNG\r\n\x1a\nrest"));
        assert!(network::is_valid_image_magic(b"\xFF\xD8\xFF\xE0"));
        assert!(!network::is_valid_image_magic(b"MZ\x90\x00executable"));
        assert!(network::is_valid_zip_magic(b"PK\x03\x04content"));
        assert!(!network::is_valid_zip_magic(b"not a zip"));

        with_temp_sandbox(|_| {
            let png_b64 = encoding::base64_encode(b"\x89PNG\r\n\x1a\nfakebody");
            assert!(network::save_uploaded_bytes(&png_b64, "icon.png", "icons", true).is_ok());
            // Fake PNG with executable magic bytes must be rejected
            let exe_b64 = encoding::base64_encode(b"MZ\x90\x00notapng!");
            assert!(network::save_uploaded_bytes(&exe_b64, "evil.png", "icons", true).is_err());
            // Disallowed extension must be rejected
            assert!(network::save_uploaded_bytes(&png_b64, "evil.exe", "icons", true).is_err());
            // UNC path must be rejected in save_temp_copy
            assert!(network::save_temp_copy(r"\\evil\share\icon.png", "icon.png", "icons", true).is_err());
        });
    }

    #[test]
    fn test_tar_gz_extraction_and_slip_protection() {
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;

        fn build_tar_gz(entries: &[(&str, u8, &[u8])]) -> Vec<u8> {
            let mut tar_buf = Vec::new();
            for (name, typeflag, data) in entries {
                let mut hdr = [0u8; 512];
                hdr[..name.len()].copy_from_slice(name.as_bytes());
                hdr[100..108].copy_from_slice(b"0000755\0");
                let size_str = format!("{:011o}\0", data.len());
                hdr[124..136].copy_from_slice(size_str.as_bytes());
                hdr[156] = *typeflag;
                hdr[257..263].copy_from_slice(b"ustar\0");
                hdr[263..265].copy_from_slice(b"00");
                // Compute header checksum with checksum field (148..156) filled with spaces
                hdr[148..156].fill(b' ');
                let cksum: u32 = hdr.iter().map(|&b| b as u32).sum();
                let ck_str = format!("{:06o}\0 ", cksum);
                hdr[148..156].copy_from_slice(ck_str.as_bytes());
                tar_buf.extend_from_slice(&hdr);
                tar_buf.extend_from_slice(data);
                let pad = (512 - (data.len() % 512)) % 512;
                tar_buf.resize(tar_buf.len() + pad, 0);
            }
            tar_buf.resize(tar_buf.len() + 1024, 0);
            let mut enc = GzEncoder::new(Vec::new(), Compression::default());
            enc.write_all(&tar_buf).unwrap();
            enc.finish().unwrap()
        }

        with_temp_sandbox(|root| {
            let good_tar = root.join("good.tar.gz");
            std::fs::write(&good_tar, build_tar_gz(&[("sub/hello.txt", b'0', b"salut")])).unwrap();
            let dst = root.join("tar_out");
            let res = archive::extract_tar(&good_tar.to_string_lossy(), &dst.to_string_lossy()).unwrap();
            assert_eq!(res.get("success").and_then(|v| v.as_bool()), Some(true));
            assert_eq!(std::fs::read_to_string(dst.join("sub").join("hello.txt")).unwrap(), "salut");

            // Tar-Slip traversal must be blocked
            let slip_tar = root.join("slip.tar.gz");
            std::fs::write(&slip_tar, build_tar_gz(&[("../escape.txt", b'0', b"bad")])).unwrap();
            assert!(archive::extract_tar(&slip_tar.to_string_lossy(), &dst.to_string_lossy()).is_err());

            // Symlink inside tar must be blocked
            let sym_tar = root.join("sym.tar.gz");
            std::fs::write(&sym_tar, build_tar_gz(&[("link", b'2', b"")])).unwrap();
            assert!(archive::extract_tar(&sym_tar.to_string_lossy(), &dst.to_string_lossy()).is_err());
        });
    }

    #[test]
    fn test_folder_size_contract_and_duplicate_filter() {
        with_temp_sandbox(|root| {
            let src = root.join("inst_a");
            let dst = root.join("inst_b");
            std::fs::create_dir_all(&src).unwrap();
            std::fs::write(src.join("options.txt"), b"fov:90").unwrap();
            std::fs::write(src.join("instance.lock"), b"12345").unwrap();
            std::fs::write(src.join("latest.log"), b"logdata").unwrap();
            std::fs::write(src.join("temp.tmp"), b"tmp").unwrap();

            let sz = system::get_folder_size_cmd(&src.to_string_lossy()).unwrap();
            assert_eq!(sz.get("success").and_then(|v| v.as_bool()), Some(true));
            assert!(sz.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0) > 0);

            system::duplicate_instance_folder(&src.to_string_lossy(), &dst.to_string_lossy()).unwrap();
            assert!(dst.join("options.txt").is_file());
            assert!(!dst.join("instance.lock").exists());
            assert!(!dst.join("latest.log").exists());
            assert!(!dst.join("temp.tmp").exists());
        });
    }

    #[test]
    fn test_diagnostic_log_redaction_and_open_path_whitelist() {
        let raw = "User C:\\Users\\Alice\\AppData Bearer secretTok123 --accessToken=myToken456 alice@example.com";
        let red = system::redact_diagnostic_log(raw, r"C:\Users\Alice", "Alice");
        assert!(red.contains("<USER_HOME>"));
        assert!(!red.contains("secretTok123"));
        assert!(!red.contains("myToken456"));
        assert!(!red.contains("alice@example.com"));
        assert!(red.contains("<EMAIL_REDACTED>"));

        assert!(!system::is_blocked_executable_path(std::path::Path::new("latest.log")));
        assert!(!system::is_blocked_executable_path(std::path::Path::new("icon.png")));
        assert!(system::is_blocked_executable_path(std::path::Path::new("evil.exe")));
        assert!(system::is_blocked_executable_path(std::path::Path::new("notes.docx")));
        assert!(system::is_blocked_executable_path(std::path::Path::new("log.txt:ads")));
        assert!(system::is_blocked_executable_path(std::path::Path::new("log.txt.")));
    }

    #[test]
    fn test_auto_launch_percent_decoding() {
        let encoded = system::percent_encode_component("Mon Instance 1.21");
        assert_eq!(encoded, "Mon%20Instance%201.21");
        let args = vec!["gens.exe".into(), format!("--auto-launch={}", encoded)];
        assert_eq!(parse_auto_launch_arg(&args).as_deref(), Some("Mon Instance 1.21"));
    }

    #[test]
    fn test_trusted_external_domains() {
        with_temp_sandbox(|root| {
            assert!(system::is_trusted_external_host("github.com"));
            assert!(system::is_trusted_external_host("api.modrinth.com"));
            assert!(!system::is_trusted_external_host("evil-modrinth.com"));
            assert!(!system::is_trusted_external_host("random-site.example"));

            std::fs::write(
                root.join("trusted_external_domains.json"),
                r#"["custom-trusted.example"]"#,
            )
            .unwrap();
            assert!(system::is_trusted_external_host("custom-trusted.example"));
        });
    }

    #[test]
    fn test_secure_json_allowlist_and_migration() {
        with_temp_sandbox(|root| {
            let accounts = root.join("accounts.json");
            let data = json!({ "accounts": [{ "name": "Steve" }] });
            crypto::write_secure_json(&accounts.to_string_lossy(), &data).unwrap();
            let raw = std::fs::read_to_string(&accounts).unwrap();
            assert!(!raw.starts_with('{'), "accounts.json must be encrypted on disk");
            let read_back = crypto::read_secure_json(&accounts.to_string_lossy()).unwrap();
            assert_eq!(read_back, data);

            // Plaintext legacy migration
            let cf = root.join("cf_api_key.enc");
            std::fs::write(&cf, r#"{"key":"abc123"}"#).unwrap();
            let migrated = crypto::read_secure_json(&cf.to_string_lossy()).unwrap();
            assert_eq!(migrated, json!({ "key": "abc123" }));
            let raw_after = std::fs::read_to_string(&cf).unwrap();
            assert!(!raw_after.starts_with('{'), "legacy plaintext must be re-encrypted");

            // Disallowed paths must be rejected
            let evil = root.join("evil.json");
            assert!(crypto::write_secure_json(&evil.to_string_lossy(), &data).is_err());
            assert!(crypto::read_secure_json(&evil.to_string_lossy()).is_err());
            let settings = root.join("settings.json");
            assert!(crypto::write_secure_json(&settings.to_string_lossy(), &data).is_err());
        });
    }

    #[test]
    fn test_fs_ops_io_error_codes() {
        with_temp_sandbox(|root| {
            let missing = root.join("does_not_exist.txt");
            let res = fs_ops::handle_fs("fs:readFile", &json!([missing.to_string_lossy(), "utf8"]));
            assert_eq!(res.pointer("/error/code").and_then(|v| v.as_str()), Some("ENOENT"));

            let dir = root.join("a_dir");
            std::fs::create_dir_all(&dir).unwrap();
            let res_dir = fs_ops::handle_fs("fs:readFile", &json!([dir.to_string_lossy(), "utf8"]));
            assert_eq!(res_dir.get("ok").and_then(|v| v.as_bool()), Some(false));
            assert_ne!(
                res_dir.pointer("/error/code").and_then(|v| v.as_str()),
                Some("ENOENT"),
                "reading a directory must not report ENOENT"
            );
        });
    }

    #[test]
    fn test_auto_backup_rotation_and_crash_log_collection() {
        with_temp_sandbox(|root| {
            let inst = root.join("instances").join("TestWorld");
            let world = inst.join("saves").join("MyWorld");
            std::fs::create_dir_all(&world).unwrap();
            std::fs::write(world.join("level.dat"), b"world-bytes").unwrap();

            // Pre-seed 2 older auto-backups to verify rotation with limit=2
            let backups = inst.join("backups");
            std::fs::create_dir_all(&backups).unwrap();
            std::fs::write(backups.join("MyWorld_backup_auto_2020-01-01T00-00-00-000Z.zip"), b"old1").unwrap();
            std::fs::write(backups.join("MyWorld_backup_auto_2020-01-02T00-00-00-000Z.zip"), b"old2").unwrap();

            let res = archive::auto_backup_instance(None, &inst.to_string_lossy(), 2).unwrap();
            assert_eq!(res.get("success").and_then(|v| v.as_bool()), Some(true));
            assert_eq!(res.get("created").and_then(|v| v.as_array()).map(|a| a.len()), Some(1));
            let remaining = std::fs::read_dir(&backups).unwrap().flatten().count();
            assert_eq!(remaining, 2, "backup rotation must keep only `limit` archives");

            // Crash logs collection
            std::fs::create_dir_all(inst.join("crash-reports")).unwrap();
            std::fs::create_dir_all(inst.join("logs")).unwrap();
            std::fs::write(inst.join("crash-reports").join("crash-1.txt"), "OutOfMemoryError").unwrap();
            std::fs::write(inst.join("logs").join("latest.log"), "line1\nline2").unwrap();
            std::fs::write(inst.join("hs_err_pid1234.log"), "EXCEPTION_ACCESS_VIOLATION").unwrap();

            let logs = system::collect_crash_logs(&inst.to_string_lossy()).unwrap();
            assert_eq!(logs.get("latestReport").and_then(|v| v.as_str()), Some("OutOfMemoryError"));
            assert_eq!(logs.get("logData").and_then(|v| v.as_str()), Some("line1\nline2"));
            assert_eq!(logs.get("hsErrLog").and_then(|v| v.as_str()), Some("EXCEPTION_ACCESS_VIOLATION"));
            assert_eq!(logs.get("debugTail").and_then(|v| v.as_str()), Some(""));
        });
    }

    #[test]
    fn test_main_log_pruning_and_horizon_legacy_migration() {
        with_temp_sandbox(|root| {
            // 1. Main log pruning keeps only 4 newest main-process_*.log files
            let logs_dir = root.join("logs");
            std::fs::create_dir_all(&logs_dir).unwrap();
            for i in 1..=6 {
                std::fs::write(logs_dir.join(format!("main-process_{}.log", i)), "log").unwrap();
            }
            std::fs::write(logs_dir.join("other.log"), "keep").unwrap();
            system::prune_old_main_logs(&logs_dir, 4);
            let main_count = std::fs::read_dir(&logs_dir)
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("main-process_"))
                .count();
            assert_eq!(main_count, 4);
            assert!(logs_dir.join("other.log").exists());

            // 2. Horizon legacy bin/ migration (>= 1.4.2 purges bin/) + root temp cleanup
            let bin = root.join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join("horizon_version.json"), r#"{"version":"1.5.0"}"#).unwrap();
            std::fs::write(bin.join("token_google.json"), "{}").unwrap();
            std::fs::write(bin.join("meta_survival.json"), "{}").unwrap();
            std::fs::write(bin.join("manifest_survival.json"), "{}").unwrap();
            std::fs::write(root.join("horizon_temp.txt"), "tmp").unwrap();

            horizon::migrate_legacy_bin();
            assert!(root.join("Horizon").join("horizon_version.json").is_file());
            assert!(root.join("Horizon").join("auth").join("token_google.json").is_file());
            assert!(root.join("Horizon").join("metadata").join("meta_survival.json").is_file());
            assert!(root.join("Horizon").join("manifests").join("manifest_survival.json").is_file());
            assert!(!bin.exists(), "legacy bin/ should be purged when Horizon >= 1.4.2");
            assert!(!root.join("horizon_temp.txt").exists());
        });
    }

    #[test]
    fn test_discord_activity_and_clear_payloads() {
        let clear = discord::build_activity_payload(&json!("clear"));
        assert_eq!(clear.pointer("/cmd").and_then(|v| v.as_str()), Some("SET_ACTIVITY"));
        assert!(clear.pointer("/args/activity").is_some_and(|v| v.is_null()));

        let full = discord::build_activity_payload(&json!({
            "details": "En jeu — Survival",
            "state": "Minecraft 1.21.4",
            "startTimestamp": 1700000000000u64,
            "largeImageKey": "mc_icon",
            "largeImageText": "Survival",
            "smallImageKey": "fabric",
            "smallImageText": "Fabric",
            "buttons": [{ "label": "Gens Launcher", "url": "https://example.com" }]
        }));
        assert_eq!(full.pointer("/args/activity/details").and_then(|v| v.as_str()), Some("En jeu — Survival"));
        assert_eq!(full.pointer("/args/activity/timestamps/start").and_then(|v| v.as_u64()), Some(1700000000));
        assert_eq!(full.pointer("/args/activity/assets/small_image").and_then(|v| v.as_str()), Some("fabric"));
        assert_eq!(full.pointer("/args/activity/buttons/0/label").and_then(|v| v.as_str()), Some("Gens Launcher"));
    }
}
