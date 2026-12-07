//! Application bootstrap helpers: CLI auto-launch parsing, boot script generation,
//! system tray setup, and panic logging hook.

use crate::{sandbox, system};
use serde_json::{Value, json};
use tauri::Manager;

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

pub(crate) fn parse_auto_launch_arg(argv: &[String]) -> Option<String> {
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

pub(crate) fn build_boot_script(is_auto_launch: bool) -> String {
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

pub(crate) fn read_saved_settings() -> Value {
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

pub(crate) fn setup_system_tray(app: &tauri::App) {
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
                && let Some(w) = tray.app_handle().get_webview_window("main")
            {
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

pub(crate) fn install_panic_hook() {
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
