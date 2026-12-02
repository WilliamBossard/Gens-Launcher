//! Sequential execution queue, bounded timeouts, stdout/stderr streaming, and graceful shutdown
//! for the external Gens-Horizon Go binary.

use super::install::verify_horizon_binary_integrity;
use super::{horizon_dir, horizon_exe, is_write_op, validate_horizon_args};
use crate::sandbox::safe_data_dir;
use reqwest::Client;
use serde_json::{json, Value};
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::Mutex;
static ACTIVE_HORIZON_PID: AtomicU32 = AtomicU32::new(0);

struct ActivePidGuard;
impl Drop for ActivePidGuard {
    fn drop(&mut self) {
        ACTIVE_HORIZON_PID.store(0, Ordering::SeqCst);
    }
}

/// Gracefully terminate any active Horizon child process on app shutdown.
pub fn shutdown_active_child() {
    let pid = ACTIVE_HORIZON_PID.swap(0, Ordering::SeqCst);
    if pid == 0 {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .creation_flags(0x08000000)
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output();
    }
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .output();
    }
}


pub fn horizon_queue() -> &'static Mutex<()> {
    static QUEUE: OnceLock<Mutex<()>> = OnceLock::new();
    QUEUE.get_or_init(|| Mutex::new(()))
}

fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(out) = std::process::Command::new("tasklist")
            .creation_flags(0x08000000)
            .args(["/FI", &format!("PID eq {}", pid), "/NH", "/FO", "CSV"])
            .output()
        {
            let txt = String::from_utf8_lossy(&out.stdout);
            return txt.contains(&format!("\"{}\"", pid)) || txt.contains(&pid.to_string());
        }
        false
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


pub async fn run_horizon_args(
    app: &AppHandle,
    client: &Client,
    args: &[String],
    stdin_payload: Option<&str>,
    allow_internal: bool,
) -> Result<Value, String> {
    if let Err(reason) = validate_horizon_args(args, allow_internal) {
        return Ok(json!({
            "exitCode": -1,
            "lastJson": Value::Null,
            "success": false,
            "error": reason
        }));
    }

    let is_e2e = args
        .first()
        .map(|s| s == "--set-e2e-key" || s == "--get-e2e-key")
        .unwrap_or(false);
    let write_op = is_write_op(args);
    let _guard = if write_op || is_e2e {
        Some(horizon_queue().lock().await)
    } else {
        None
    };

    let exe = horizon_exe();
    if !exe.is_file() {
        return Ok(json!({
            "exitCode": -1,
            "lastJson": { "type": "ERROR", "message": "Gens-Horizon non installé." },
            "success": false,
            "error": "Gens-Horizon non installé."
        }));
    }

    if is_e2e
        && let Some(local_ver) = super::install::read_local_horizon_version()
        && !super::is_version_at_least(&local_ver, "1.4.3")
    {
        let msg = "Cette fonctionnalité requiert Horizon v1.4.3 ou supérieur.";
        return Ok(json!({
            "exitCode": -1,
            "lastJson": { "type": "ERROR", "message": msg },
            "success": false,
            "error": msg
        }));
    }

    if let Err(err) = verify_horizon_binary_integrity(client, &exe).await {
        let _ = app.emit("horizon-status", json!({ "type": "ERROR", "message": err }));
        return Ok(json!({
            "exitCode": -1,
            "lastJson": { "type": "ERROR", "message": err },
            "success": false,
            "error": err
        }));
    }

    let timeout = if is_e2e {
        Duration::from_secs(15)
    } else if write_op {
        Duration::from_secs(60 * 60)
    } else {
        Duration::from_secs(10 * 60)
    };

    let cwd = exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(horizon_dir);

    // Check horizon.lock before write ops (symlink check + PID liveness + 10-min heartbeat staleness)
    if write_op {
        let lock_path = cwd.join("horizon.lock");
        if let Ok(meta) = std::fs::symlink_metadata(&lock_path) {
            if meta.file_type().is_symlink() {
                return Ok(json!({
                    "exitCode": -1,
                    "lastJson": { "type": "ERROR", "message": "horizon.lock est un lien symbolique (bloqué)." },
                    "success": false,
                    "error": "horizon.lock est un lien symbolique."
                }));
            }
            let lock_pid = std::fs::read_to_string(&lock_path)
                .ok()
                .and_then(|raw| {
                    let t = raw.trim();
                    if t.starts_with('{') {
                        serde_json::from_str::<Value>(t)
                            .ok()
                            .and_then(|v| v.get("pid").and_then(|p| p.as_u64()))
                            .map(|n| n as u32)
                    } else {
                        t.parse::<u32>().ok()
                    }
                });
            let recent = meta
                .modified()
                .ok()
                .and_then(|m| std::time::SystemTime::now().duration_since(m).ok())
                .map(|d| d < Duration::from_secs(10 * 60))
                .unwrap_or(false);
            let alive = lock_pid.map(is_pid_alive).unwrap_or(recent);
            if recent && alive {
                return Ok(json!({
                    "exitCode": -1,
                    "lastJson": { "type": "ERROR", "message": "Une opération Horizon est déjà en cours (horizon.lock actif)." },
                    "success": false,
                    "error": "ERR_ALREADY_RUNNING"
                }));
            }
            // Stale or dead-PID lock -> clean up automatically
            let _ = std::fs::remove_file(&lock_path);
        }
    }

    let instances_dir = safe_data_dir().join("instances");

    let mut cmd = Command::new(&exe);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(0x08000000);
    }
    cmd.args(args)
        .current_dir(&cwd)
        .env("HORIZON_DATA_DIR", &cwd)
        .env("GENS_INSTANCES_DIR", &instances_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if write_op && let Some(pid) = child.id() {
        ACTIVE_HORIZON_PID.store(pid, Ordering::SeqCst);
    }
    let _pid_guard = if write_op { Some(ActivePidGuard) } else { None };
    let mut stdin_handle = child.stdin.take();
    if let (Some(payload), Some(mut stdin)) = (stdin_payload, stdin_handle.take()) {
        let _ = stdin.write_all(payload.as_bytes()).await;
        let _ = stdin.write_all(b"\n").await;
        drop(stdin);
    }

    // Always drain stderr in background to prevent 64 KiB pipe buffer deadlock
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(_line)) = lines.next_line().await {}
        });
    }

    let exec_future = async {
        let mut last_json: Option<Value> = None;
        let mut raw_out = String::new();
        if let Some(stdout) = child.stdout.take() {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if !is_e2e {
                        let _ = app.emit("horizon-status", &v);
                    }
                    last_json = Some(v);
                }
                if raw_out.len() < 256 * 1024 {
                    raw_out.push_str(&line);
                    raw_out.push('\n');
                }
            }
        }
        let status = child.wait().await.map_err(|e| e.to_string())?;
        Ok::<(i32, bool, Option<Value>, String), String>((
            status.code().unwrap_or(-1),
            status.success(),
            last_json,
            raw_out,
        ))
    };

    let (exit_code, ok_status, last_json, raw_out) = match tokio::time::timeout(timeout, exec_future).await {
        Ok(res) => res?,
        Err(_) => {
            if let Some(mut stdin) = stdin_handle.take() {
                let _ = stdin.write_all(b"SHUTDOWN\n").await;
                let _ = stdin.flush().await;
                drop(stdin);
                let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
            }
            let _ = child.kill().await;
            return Ok(json!({
                "exitCode": -1,
                "lastJson": { "type": "ERROR", "message": "Délai d'attente dépassé lors de l'opération Horizon." },
                "success": false,
                "error": "Délai d'attente dépassé lors de l'opération Horizon."
            }));
        }
    };

    if is_e2e {
        let is_err_type = last_json
            .as_ref()
            .and_then(|v| v.get("type"))
            .and_then(|v| v.as_str())
            == Some("ERROR");
        if ok_status && last_json.is_some() && !is_err_type {
            let passphrase = last_json
                .as_ref()
                .and_then(|v| v.get("passphrase"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| {
                    if args.first().map(|s| s.as_str()) == Some("--set-e2e-key") {
                        stdin_payload.map(|s| s.to_string())
                    } else {
                        None
                    }
                });
            let has_key = last_json
                .as_ref()
                .and_then(|v| v.get("hasKey"))
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| passphrase.as_ref().map(|s| !s.is_empty()).unwrap_or(false));
            return Ok(json!({
                "success": true,
                "hasKey": has_key,
                "passphrase": passphrase,
                "exitCode": exit_code,
                "lastJson": last_json
            }));
        }
        let msg = last_json
            .as_ref()
            .and_then(|v| v.get("message"))
            .and_then(|v| v.as_str())
            .unwrap_or("Erreur configuration clé E2E");
        return Ok(json!({
            "success": false,
            "error": msg,
            "exitCode": exit_code,
            "lastJson": last_json
        }));
    }

    Ok(json!({
        "exitCode": exit_code,
        "lastJson": last_json,
        "success": ok_status,
        "code": exit_code,
        "data": last_json,
        "output": raw_out
    }))
}
