//! Cross-platform process inspection and termination utilities.
//! Uses native Win32 APIs on Windows to avoid spawning `tasklist`/`taskkill` subprocesses.

/// Returns `true` if `pid` is currently alive.
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };

        unsafe {
            let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return false;
            };
            let mut exit_code: u32 = 0;
            let ok = GetExitCodeProcess(handle, &mut exit_code).is_ok();
            let _ = CloseHandle(handle);
            ok && exit_code == STILL_ACTIVE.0 as u32
        }
    }
    #[cfg(unix)]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

/// Returns `true` if `pid` is alive and its executable name matches any entry in `expected_names`
/// (case-insensitive on Windows, substring match on Unix `comm`).
pub fn is_pid_matching_names(pid: u32, expected_names: &[&str]) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        };
        use windows::core::PWSTR;

        unsafe {
            let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return false;
            };
            let mut exit_code: u32 = 0;
            let alive = GetExitCodeProcess(handle, &mut exit_code).is_ok()
                && exit_code == STILL_ACTIVE.0 as u32;
            if !alive {
                let _ = CloseHandle(handle);
                return false;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = CloseHandle(handle);
            if !ok {
                return false;
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            let exe_name = path
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            expected_names
                .iter()
                .any(|name| exe_name == name.to_ascii_lowercase())
        }
    }
    #[cfg(unix)]
    {
        if let Ok(out) = std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "comm="])
            .output()
        {
            let txt = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
            return out.status.success()
                && expected_names
                    .iter()
                    .any(|name| txt.contains(&name.to_ascii_lowercase()));
        }
        false
    }
}

/// Terminates the process identified by `pid`.
/// On Unix, `force` selects `SIGKILL` (`-9`) instead of `SIGTERM`.
pub fn terminate_pid(pid: u32, force: bool) {
    if pid == 0 {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        let _ = force;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};

        unsafe {
            if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let _ = TerminateProcess(handle, 1);
                let _ = CloseHandle(handle);
            }
        }
    }
    #[cfg(unix)]
    {
        let sig = if force { "-9" } else { "-TERM" };
        let _ = std::process::Command::new("kill")
            .args([sig, &pid.to_string()])
            .output();
    }
}
