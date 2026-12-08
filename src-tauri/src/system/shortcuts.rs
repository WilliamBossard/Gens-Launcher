//! Desktop shortcuts (.lnk / .desktop / .command) and Windows Jump List management.

#[cfg(target_os = "windows")]
use super::main_log;
use crate::sandbox::assert_read_sandbox_opts;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
pub fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// Update the Windows Taskbar Jump List with recent Minecraft instances (1:1 with Electron `setUserTasks`).
pub fn update_jump_list(instances: &Value) {
    #[cfg(target_os = "windows")]
    {
        let Some(arr) = instances.as_array() else {
            return;
        };
        if let Err(e) = update_jump_list_win32(arr) {
            main_log(&format!("[JumpList] Erreur mise à jour Jump List : {}", e));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = instances;
    }
}

#[cfg(target_os = "windows")]
fn update_jump_list_win32(instances: &[Value]) -> Result<(), String> {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{
        DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ShellLink,
    };
    use windows::core::{HSTRING, Interface, PCWSTR};

    // PKEY_Title = {F29F85E0-4FF9-1068-AB91-08002B27B3D9}, PID 2
    const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
        fmtid: windows::core::GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9),
        pid: 2,
    };

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = exe.to_string_lossy().to_string();

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr.is_ok();

        let res = (|| -> Result<(), String> {
            let dest_list: ICustomDestinationList =
                CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| e.to_string())?;

            let mut max_slots: u32 = 0;
            let _removed: IObjectArray = dest_list
                .BeginList(&mut max_slots)
                .map_err(|e| e.to_string())?;

            let collection: IObjectCollection =
                CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| e.to_string())?;

            let mut added = 0usize;
            for inst in instances.iter().take(10) {
                let raw_name = inst.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let safe_name = sanitize_shortcut_name(raw_name);
                if safe_name.is_empty() {
                    continue;
                }
                let icon_path = inst
                    .get("iconIcoPath")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .and_then(|p| assert_read_sandbox_opts(p, true, false).ok())
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| exe_str.clone());

                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| e.to_string())?;
                let exe_h = HSTRING::from(&exe_str);
                let args_h = HSTRING::from(format!(
                    "--auto-launch=\"{}\"",
                    percent_encode_component(raw_name)
                ));
                let desc_h = HSTRING::from(format!("Démarrer l'instance {}", safe_name));
                let icon_h = HSTRING::from(&icon_path);

                link.SetPath(PCWSTR(exe_h.as_ptr()))
                    .map_err(|e| e.to_string())?;
                link.SetArguments(PCWSTR(args_h.as_ptr()))
                    .map_err(|e| e.to_string())?;
                link.SetDescription(PCWSTR(desc_h.as_ptr()))
                    .map_err(|e| e.to_string())?;
                link.SetIconLocation(PCWSTR(icon_h.as_ptr()), 0)
                    .map_err(|e| e.to_string())?;

                let store: IPropertyStore = link.cast().map_err(|e| e.to_string())?;
                let title_pv = PROPVARIANT::from(format!("Lancer {}", safe_name).as_str());
                store
                    .SetValue(&PKEY_TITLE, &title_pv)
                    .map_err(|e| e.to_string())?;
                store.Commit().map_err(|e| e.to_string())?;

                collection.AddObject(&link).map_err(|e| e.to_string())?;
                added += 1;
            }

            if added > 0 {
                let tasks: IObjectArray = collection.cast().map_err(|e| e.to_string())?;
                dest_list.AddUserTasks(&tasks).map_err(|e| e.to_string())?;
            }
            dest_list.CommitList().map_err(|e| e.to_string())?;
            Ok(())
        })();

        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

fn desktop_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{
            FOLDERID_Desktop, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath,
        };
        unsafe {
            if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_Desktop, KNOWN_FOLDER_FLAG(0), None) {
                let s = pwstr.to_string().unwrap_or_default();
                CoTaskMemFree(Some(pwstr.0 as *const std::ffi::c_void));
                if !s.is_empty() {
                    let p = PathBuf::from(s);
                    if p.is_dir() {
                        return p;
                    }
                }
            }
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let user_dirs = PathBuf::from(&home).join(".config").join("user-dirs.dirs");
            if let Ok(txt) = fs::read_to_string(user_dirs) {
                for line in txt.lines() {
                    if let Some(rest) = line.trim().strip_prefix("XDG_DESKTOP_DIR=") {
                        let cleaned = rest.trim_matches('"').replace("$HOME", &home);
                        let p = PathBuf::from(cleaned);
                        if p.is_dir() {
                            return p;
                        }
                    }
                }
            }
        }
    }
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        return PathBuf::from(home).join("Desktop");
    }
    std::env::temp_dir()
}

pub fn sanitize_shortcut_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| {
            !matches!(
                c,
                '<' | '>'
                    | ':'
                    | '"'
                    | '/'
                    | '\\'
                    | '|'
                    | '?'
                    | '*'
                    | '\r'
                    | '\n'
                    | '\0'
                    | '\''
                    | '`'
                    | ';'
                    | '$'
            )
        })
        .collect::<String>()
        .trim()
        .trim_end_matches(['.', ' '])
        .chars()
        .take(100)
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return String::new();
    }
    let low = cleaned.to_lowercase();
    let stem = low.split('.').next().unwrap_or("");
    if matches!(
        stem,
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    ) {
        return String::new();
    }
    cleaned
}

pub fn check_shortcut_exists(safe_name: &str) -> Value {
    let clean = sanitize_shortcut_name(safe_name);
    if clean.is_empty() {
        return json!(false);
    }
    #[cfg(target_os = "macos")]
    {
        json!(
            desktop_dir().join(format!("{}.app", clean)).exists()
                || desktop_dir().join(format!("{}.command", clean)).exists()
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        let ext = if cfg!(target_os = "windows") {
            "lnk"
        } else {
            "desktop"
        };
        json!(desktop_dir().join(format!("{}.{}", clean, ext)).exists())
    }
}

pub fn delete_desktop_shortcut(instance_name: &str) -> Value {
    let clean = sanitize_shortcut_name(instance_name);
    if clean.is_empty() {
        return json!({ "success": false });
    }
    let mut removed = false;
    #[cfg(target_os = "macos")]
    {
        let app_p = desktop_dir().join(format!("{}.app", clean));
        if app_p.exists() && fs::remove_dir_all(&app_p).is_ok() {
            removed = true;
        }
        let cmd_p = desktop_dir().join(format!("{}.command", clean));
        if cmd_p.exists() && fs::remove_file(&cmd_p).is_ok() {
            removed = true;
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let p = desktop_dir().join(format!("{}.desktop", clean));
        if p.exists() && fs::remove_file(&p).is_ok() {
            removed = true;
        }
        if let Ok(home) = std::env::var("HOME") {
            let app_menu = PathBuf::from(home)
                .join(".local/share/applications")
                .join(format!("genslauncher-{}.desktop", clean));
            if app_menu.exists() && fs::remove_file(app_menu).is_ok() {
                removed = true;
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        let p = desktop_dir().join(format!("{}.lnk", clean));
        if p.exists() && fs::remove_file(&p).is_ok() {
            removed = true;
        }
    }
    if removed {
        json!({ "success": true })
    } else {
        json!({ "success": false, "reason": "not_found" })
    }
}

#[cfg(target_os = "windows")]
fn png_to_ico_bytes(png: &[u8]) -> Option<Vec<u8>> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" || png.len() > u32::MAX as usize - 22 {
        return None;
    }
    let len = png.len() as u32;
    let mut ico = Vec::with_capacity(22 + png.len());
    ico.extend_from_slice(&[0, 0, 1, 0, 1, 0]); // ICONDIR: reserved=0, type=1(ICO), count=1
    ico.extend_from_slice(&[0, 0, 0, 0, 1, 0, 32, 0]); // width=256(0), height=256(0), colors=0, res=0, planes=1, bpp=32
    ico.extend_from_slice(&len.to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes()); // imageOffset = 6 + 16
    ico.extend_from_slice(png);
    Some(ico)
}

pub fn create_desktop_shortcut(instance_name: &str, icon_path: Option<&str>) -> Value {
    let clean = sanitize_shortcut_name(instance_name);
    if clean.is_empty() {
        return json!({ "success": false, "error": "Nom invalide" });
    }
    let Ok(exe) = std::env::current_exe() else {
        return json!({ "success": false, "error": "Exécutable introuvable" });
    };
    let encoded_arg = percent_encode_component(instance_name);
    let safe_icon = icon_path
        .filter(|s| !s.trim().is_empty())
        .and_then(|p| assert_read_sandbox_opts(p, true, false).ok())
        .filter(|p| p.is_file());

    #[cfg(target_os = "windows")]
    {
        let lnk = desktop_dir().join(format!("{}.lnk", clean));
        let already_exists = lnk.exists();
        let mut icon_loc = exe.to_string_lossy().to_string();
        if let Some(ref ic) = safe_icon {
            let ext = ic
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase())
                .unwrap_or_default();
            if ext == "ico" {
                icon_loc = ic.to_string_lossy().to_string();
            } else if ext == "png"
                && let Ok(png_bytes) = fs::read(ic)
                && let Some(ico_bytes) = png_to_ico_bytes(&png_bytes)
            {
                let ico_dir = ic.parent().unwrap_or(ic);
                let ico_dest = ico_dir.join("icon_win.ico");
                if fs::write(&ico_dest, &ico_bytes).is_ok() {
                    icon_loc = ico_dest.to_string_lossy().to_string();
                }
            }
        }
        // Pass values via environment variables to avoid any PowerShell string interpolation injection
        use std::os::windows::process::CommandExt;
        let ps_script = "$ws = New-Object -ComObject WScript.Shell; \
            $s = $ws.CreateShortcut($env:GENS_LNK_PATH); \
            $s.TargetPath = $env:GENS_EXE_PATH; \
            $s.Arguments = '--auto-launch=\"' + $env:GENS_INST_ARG + '\"'; \
            $s.IconLocation = $env:GENS_ICON_PATH + ',0'; \
            $s.Save()";
        let ok = std::process::Command::new("powershell")
            .creation_flags(0x08000000)
            .env("GENS_LNK_PATH", &lnk)
            .env("GENS_EXE_PATH", &exe)
            .env("GENS_INST_ARG", &encoded_arg)
            .env("GENS_ICON_PATH", &icon_loc)
            .args([
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-Command",
                ps_script,
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        json!({ "success": ok, "updated": already_exists })
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        let app_bundle = desktop_dir().join(format!("{}.app", clean));
        let shell_single = exe.display().to_string().replace('\'', "'\\''");
        let apple_escaped = shell_single.replace('\\', "\\\\").replace('"', "\\\"");
        let apple_script = format!(
            "do shell script \"'{}' '--auto-launch={}' > /dev/null 2>&1 &\"",
            apple_escaped, encoded_arg
        );
        let compiled = std::process::Command::new("osacompile")
            .args(["-o", &app_bundle.to_string_lossy(), "-e", &apple_script])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if compiled {
            return json!({ "success": true });
        }
        // Fallback .command
        let p = desktop_dir().join(format!("{}.command", clean));
        let content = format!(
            "#!/bin/sh\nexec '{}' '--auto-launch={}'\n",
            shell_single, encoded_arg
        );
        let ok = fs::write(&p, content).is_ok()
            && fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).is_ok();
        let _ = safe_icon;
        json!({ "success": ok })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::os::unix::fs::PermissionsExt;
        let launch_exe = std::env::var("APPIMAGE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| exe.to_string_lossy().to_string());
        let icon_line = safe_icon
            .as_ref()
            .map(|p| format!("Icon={}\n", p.display()))
            .unwrap_or_default();
        let p = desktop_dir().join(format!("{}.desktop", clean));
        let already_exists = p.exists();
        let exec_exe = launch_exe.replace('%', "%%");
        let exec_arg = encoded_arg.replace('%', "%%");
        let content = format!(
            "[Desktop Entry]\nType=Application\nName={}\nExec=\"{}\" \"--auto-launch={}\"\n{}Terminal=false\nCategories=Game;\n",
            clean, exec_exe, exec_arg, icon_line
        );
        let ok = fs::write(&p, &content).is_ok()
            && fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).is_ok();
        if let Ok(home) = std::env::var("HOME") {
            let app_dir = PathBuf::from(home).join(".local/share/applications");
            let _ = fs::create_dir_all(&app_dir);
            let app_entry = app_dir.join(format!("genslauncher-{}.desktop", clean));
            let _ = fs::write(&app_entry, &content);
            let _ = fs::set_permissions(&app_entry, fs::Permissions::from_mode(0o755));
        }
        json!({ "success": ok, "updated": already_exists })
    }
}
