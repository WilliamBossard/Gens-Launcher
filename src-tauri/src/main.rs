#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_setup;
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
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, Manager};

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

fn main() {
    system::init_main_log();
    app_setup::install_panic_hook();
    system::main_log("Gens Launcher (Rust + Tauri v2) démarré.");
    horizon::migrate_legacy_bin();

    let saved_settings = app_setup::read_saved_settings();
    let initial_offline = saved_settings
        .get("offlineMode")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let disable_rpc = saved_settings
        .get("disableRPC")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let cli_args: Vec<String> = std::env::args().collect();
    let initial_auto_launch = app_setup::parse_auto_launch_arg(&cli_args);
    let is_initial_auto = initial_auto_launch.is_some();
    let boot_script = app_setup::build_boot_script(is_initial_auto);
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
            if let Some(inst) = app_setup::parse_auto_launch_arg(&argv) {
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
            commands::cmd_set_auto_download,
            commands::cmd_set_offline_mode,
            commands::cmd_download_update,
            commands::cmd_confirm_update,
            commands::cmd_hide_window,
            commands::cmd_minimize_window,
            commands::cmd_show_window,
            commands::cmd_overlay_ready,
            commands::cmd_restore_main_window,
            commands::cmd_restart_app,
            commands::cmd_relaunch_app,
            commands::cmd_quit_app,
            commands::cmd_update_jump_list,
            commands::cmd_launch_game,
            commands::cmd_update_discord,
            commands::cmd_cancel_login_microsoft,
            commands::cmd_set_taskbar_progress,
            commands::cmd_fs_exists,
            commands::cmd_fs_read_file,
            commands::cmd_fs_read_tail,
            commands::cmd_fs_write_file,
            commands::cmd_fs_append_file,
            commands::cmd_fs_readdir,
            commands::cmd_fs_stat,
            commands::cmd_fs_mkdir,
            commands::cmd_fs_rm,
            commands::cmd_fs_unlink,
            commands::cmd_fs_rename,
            commands::cmd_fs_copy_file,
            commands::cmd_fs_cp,
            commands::cmd_fs_access,
            commands::cmd_fs_chmod,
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
            commands::cmd_fetch_forge_versions,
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
            app_setup::setup_system_tray(app);
            let is_auto = is_initial_auto;
            let _win = tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title("Gens Launcher")
            .inner_size(
                if is_auto { 420.0 } else { 1200.0 },
                if is_auto { 360.0 } else { 800.0 },
            )
            .min_inner_size(
                if is_auto { 420.0 } else { 1000.0 },
                if is_auto { 360.0 } else { 600.0 },
            )
            .resizable(!is_auto)
            .decorations(!is_auto)
            .disable_drag_drop_handler()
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

            // Safety show timer (3s normal, 2.5s auto-launch) if renderer doesn't emit show-window / overlay-ready in time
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

            // Background cleanup of orphaned .tmp.* files (> 24h)
            tauri::async_runtime::spawn_blocking(|| {
                let removed = sandbox::cleanup_stale_temp_files(
                    &sandbox::safe_data_dir(),
                    std::time::Duration::from_secs(24 * 3600),
                );
                if removed > 0 {
                    system::main_log(&format!(
                        "Nettoyage démarrage : {} fichier(s) temporaire(s) orphelin(s) supprimé(s).",
                        removed
                    ));
                }
            });

            // Auto-connect Discord RPC on startup
            if disable_rpc || initial_offline {
                app.state::<AppState>().discord.set_enabled(false);
            } else {
                let st = app.state::<AppState>();
                let discord = Arc::clone(&st.discord);
                tauri::async_runtime::spawn_blocking(move || match discord.connect() {
                    Ok(()) => system::main_log("Discord RPC connecté."),
                    Err(_) => {
                        system::main_log("Discord RPC: Impossible de se connecter pour le moment.")
                    }
                });
            }

            // Automatic startup update check after 3s
            {
                let st = app.state::<AppState>();
                let upd = Arc::clone(&st.updater);
                let http = st.http.clone();
                let offline_flag = Arc::clone(&st.offline_mode);
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    if offline_flag.load(Ordering::SeqCst) {
                        system::main_log(
                            "Info : Vérification des MAJ annulée (offlineMode actif).",
                        );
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
