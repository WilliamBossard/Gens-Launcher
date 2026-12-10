//! Pure-Rust Discord Rich Presence IPC client (0 external crate).
//! Supports PING/PONG/CLOSE opcodes, rate-limiting (15s), and exponential backoff.

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const DISCORD_CLIENT_ID: &str = "1490353507218227301";
const MAX_FRAME_LEN: usize = 1024 * 1024;
const MAX_RECONNECT_ATTEMPTS: u32 = 10;

#[cfg(target_os = "windows")]
type IpcStream = std::fs::File;
#[cfg(unix)]
type IpcStream = std::os::unix::net::UnixStream;

struct DiscordInner {
    conn: Option<IpcStream>,
    conn_gen: u64,
    reconnect_attempts: u32,
    next_retry_at: Option<Instant>,
    last_activity_at: Option<Instant>,
    last_data: Option<Value>,
    deferred_scheduled: bool,
    allow_connect: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum IncomingFrameAction {
    Pong(Value),
    Close,
    Ignore,
}

pub(crate) fn classify_incoming_frame(opcode: u32, payload: Value) -> IncomingFrameAction {
    match opcode {
        3 => IncomingFrameAction::Pong(payload),
        2 => IncomingFrameAction::Close,
        _ => IncomingFrameAction::Ignore,
    }
}

pub struct DiscordRpc {
    inner: Arc<Mutex<DiscordInner>>,
}

/// Build a Discord IPC `SET_ACTIVITY` payload from frontend data (`"clear"` or activity object).
pub(crate) fn build_activity_payload(data: &Value) -> Value {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if data.as_str() == Some("clear") {
        return json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": Value::Null
            },
            "nonce": format!("gens-clear-{}", now)
        });
    }

    let mut activity = serde_json::Map::new();
    let details = data
        .get("details")
        .and_then(|v| v.as_str())
        .unwrap_or("Dans les menus");
    let state = data
        .get("state")
        .and_then(|v| v.as_str())
        .unwrap_or("Gens Launcher");
    activity.insert("details".into(), json!(details));
    activity.insert("state".into(), json!(state));

    let start_ts = data
        .get("startTimestamp")
        .and_then(|v| v.as_u64())
        .map(|n| if n > 10_000_000_000 { n / 1000 } else { n })
        .unwrap_or(now);
    activity.insert("timestamps".into(), json!({ "start": start_ts }));

    let mut assets = serde_json::Map::new();
    let large_key = data
        .get("largeImageKey")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("gens_logo");
    let large_text = data
        .get("largeImageText")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Gens Launcher");
    assets.insert("large_image".into(), json!(large_key));
    assets.insert("large_text".into(), json!(large_text));
    if let Some(sk) = data
        .get("smallImageKey")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        assets.insert("small_image".into(), json!(sk));
    }
    if let Some(st) = data
        .get("smallImageText")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        assets.insert("small_text".into(), json!(st));
    }
    activity.insert("assets".into(), Value::Object(assets));

    if let Some(buttons) = data.get("buttons").and_then(|v| v.as_array())
        && !buttons.is_empty()
    {
        activity.insert("buttons".into(), Value::Array(buttons.clone()));
    }

    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": std::process::id(),
            "activity": Value::Object(activity)
        },
        "nonce": format!("gens-{}", now)
    })
}

impl DiscordRpc {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(DiscordInner {
                conn: None,
                conn_gen: 0,
                reconnect_attempts: 0,
                next_retry_at: None,
                last_activity_at: None,
                last_data: None,
                deferred_scheduled: false,
                allow_connect: true,
            })),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.allow_connect = enabled;
            if !enabled {
                if let Some(stream) = guard.conn.as_mut() {
                    let _ = write_frame(stream, 2, &json!({}));
                }
                guard.conn = None;
                guard.conn_gen = guard.conn_gen.wrapping_add(1);
            }
        }
    }

    pub fn disconnect(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(stream) = guard.conn.as_mut() {
                let _ = write_frame(stream, 2, &json!({}));
            }
            guard.conn = None;
            guard.conn_gen = guard.conn_gen.wrapping_add(1);
        }
    }

    pub fn connect(&self) -> Result<(), String> {
        let (target_gen, last_data) = {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "Mutex poisoned".to_string())?;
            guard.allow_connect = true;
            guard.conn = None;
            guard.conn_gen = guard.conn_gen.wrapping_add(1);
            guard.reconnect_attempts = 0;
            guard.next_retry_at = None;
            (guard.conn_gen, guard.last_data.clone())
        };

        // Perform blocking IPC pipe discovery & handshake outside the mutex so
        // disconnect() / set_enabled() never stall behind a hung Discord pipe.
        let stream = match Self::open_and_handshake() {
            Ok(s) => s,
            Err(e) => {
                if let Ok(mut guard) = self.inner.lock() {
                    Self::record_reconnect_failure(&mut guard);
                }
                return Err(e);
            }
        };

        let mut guard = self
            .inner
            .lock()
            .map_err(|_| "Mutex poisoned".to_string())?;
        if !guard.allow_connect || guard.conn_gen != target_gen {
            return Err("Connexion Discord annulée.".to_string());
        }
        guard.conn_gen = guard.conn_gen.wrapping_add(1);
        let gen_id = guard.conn_gen;
        Self::spawn_reader_thread(&stream, gen_id, &self.inner);
        guard.conn = Some(stream);
        guard.reconnect_attempts = 0;
        guard.next_retry_at = None;

        if let Some(last) = last_data.or_else(|| guard.last_data.clone()) {
            let payload = build_activity_payload(&last);
            if let Some(s) = guard.conn.as_mut() {
                if write_frame(s, 1, &payload).is_ok() {
                    guard.last_activity_at = Some(Instant::now());
                } else {
                    guard.conn = None;
                }
            }
        }
        Ok(())
    }

    fn open_and_handshake() -> Result<IpcStream, String> {
        for idx in 0..10 {
            if let Ok(mut stream) = open_ipc_socket(idx) {
                let handshake = json!({ "v": 1, "client_id": DISCORD_CLIENT_ID });
                if write_frame(&mut stream, 0, &handshake).is_ok() {
                    #[cfg(target_os = "windows")]
                    {
                        let deadline = std::time::Instant::now() + Duration::from_secs(2);
                        let mut ready = false;
                        while std::time::Instant::now() < deadline {
                            if let Ok(avail) = peek_windows_pipe_available(&stream)
                                && avail >= 8
                            {
                                ready = true;
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(25));
                        }
                        if !ready {
                            continue;
                        }
                    }
                    if let Ok((op, payload)) = read_frame(&mut stream) {
                        match classify_incoming_frame(op, payload) {
                            IncomingFrameAction::Pong(p) => {
                                let _ = write_frame(&mut stream, 4, &p);
                            }
                            IncomingFrameAction::Close => continue,
                            IncomingFrameAction::Ignore => {}
                        }
                        return Ok(stream);
                    }
                }
            }
        }
        Err("Discord RPC introuvable.".to_string())
    }

    fn spawn_reader_thread(stream: &IpcStream, gen_id: u64, inner_arc: &Arc<Mutex<DiscordInner>>) {
        #[cfg(unix)]
        if let Ok(mut reader_stream) = stream.try_clone() {
            let _ = reader_stream.set_read_timeout(Some(Duration::from_secs(5)));
            let arc_clone = Arc::clone(inner_arc);
            std::thread::spawn(move || {
                loop {
                    match read_frame(&mut reader_stream) {
                        Ok((op, pl)) => match classify_incoming_frame(op, pl) {
                            IncomingFrameAction::Pong(p) => {
                                if let Ok(mut g) = arc_clone.lock() {
                                    if g.conn_gen != gen_id {
                                        break;
                                    }
                                    if let Some(s) = g.conn.as_mut()
                                        && write_frame(s, 4, &p).is_err()
                                    {
                                        g.conn = None;
                                        break;
                                    }
                                }
                            }
                            IncomingFrameAction::Close => {
                                if let Ok(mut g) = arc_clone.lock()
                                    && g.conn_gen == gen_id
                                {
                                    g.conn = None;
                                }
                                break;
                            }
                            IncomingFrameAction::Ignore => {}
                        },
                        Err(ref e)
                            if e.contains("timed out")
                                || e.contains("Resource temporarily unavailable")
                                || e.contains("WouldBlock") =>
                        {
                            if let Ok(g) = arc_clone.lock()
                                && (g.conn_gen != gen_id || g.conn.is_none())
                            {
                                break;
                            }
                        }
                        Err(_) => {
                            if let Ok(mut g) = arc_clone.lock()
                                && g.conn_gen == gen_id
                            {
                                g.conn = None;
                            }
                            break;
                        }
                    }
                }
            });
        }
        #[cfg(target_os = "windows")]
        if let Ok(mut reader_stream) = stream.try_clone() {
            let arc_clone = Arc::clone(inner_arc);
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(1000));
                    if let Ok(g) = arc_clone.lock()
                        && (g.conn_gen != gen_id || g.conn.is_none())
                    {
                        break;
                    }
                    match peek_windows_pipe_available(&reader_stream) {
                        Ok(0) => {}
                        Ok(_) => match read_frame(&mut reader_stream) {
                            Ok((op, pl)) => match classify_incoming_frame(op, pl) {
                                IncomingFrameAction::Pong(p) => {
                                    if let Ok(mut g) = arc_clone.lock() {
                                        if g.conn_gen != gen_id {
                                            break;
                                        }
                                        if let Some(s) = g.conn.as_mut()
                                            && write_frame(s, 4, &p).is_err()
                                        {
                                            g.conn = None;
                                            break;
                                        }
                                    }
                                }
                                IncomingFrameAction::Close => {
                                    if let Ok(mut g) = arc_clone.lock()
                                        && g.conn_gen == gen_id
                                    {
                                        g.conn = None;
                                    }
                                    break;
                                }
                                IncomingFrameAction::Ignore => {}
                            },
                            Err(_) => {
                                if let Ok(mut g) = arc_clone.lock()
                                    && g.conn_gen == gen_id
                                {
                                    g.conn = None;
                                }
                                break;
                            }
                        },
                        Err(_) => {
                            if let Ok(mut g) = arc_clone.lock()
                                && g.conn_gen == gen_id
                            {
                                g.conn = None;
                            }
                            break;
                        }
                    }
                }
            });
        }
    }

    fn record_reconnect_failure(inner: &mut DiscordInner) {
        if inner.reconnect_attempts < MAX_RECONNECT_ATTEMPTS {
            let delay_secs = (5u64.saturating_mul(1u64 << inner.reconnect_attempts.min(4))).min(60);
            inner.reconnect_attempts += 1;
            inner.next_retry_at = Some(Instant::now() + Duration::from_secs(delay_secs));
        }
    }

    pub fn update_activity(&self, data: &Value) -> Result<(), String> {
        let need_connect_gen = {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "Mutex poisoned".to_string())?;
            guard.last_data = Some(data.clone());
            if guard.conn.is_none() {
                if !guard.allow_connect {
                    return Ok(());
                }
                if let Some(next) = guard.next_retry_at
                    && (Instant::now() < next || guard.reconnect_attempts >= MAX_RECONNECT_ATTEMPTS)
                {
                    return Err("Discord en attente de reconnexion (backoff).".into());
                }
                Some(guard.conn_gen)
            } else {
                None
            }
        };

        if let Some(target_gen) = need_connect_gen {
            let stream = match Self::open_and_handshake() {
                Ok(s) => s,
                Err(e) => {
                    if let Ok(mut guard) = self.inner.lock() {
                        Self::record_reconnect_failure(&mut guard);
                    }
                    return Err(e);
                }
            };
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "Mutex poisoned".to_string())?;
            if guard.conn.is_none() && guard.allow_connect && guard.conn_gen == target_gen {
                guard.conn_gen = guard.conn_gen.wrapping_add(1);
                let gen_id = guard.conn_gen;
                Self::spawn_reader_thread(&stream, gen_id, &self.inner);
                guard.conn = Some(stream);
                guard.reconnect_attempts = 0;
                guard.next_retry_at = None;
            }
        }

        let mut guard = self
            .inner
            .lock()
            .map_err(|_| "Mutex poisoned".to_string())?;

        let is_clear = data.as_str() == Some("clear");
        // Respect Discord's 15s rate limit by deferring the latest activity instead of dropping it
        if !is_clear
            && let Some(last) = guard.last_activity_at
            && last.elapsed() < Duration::from_secs(15)
        {
            if !guard.deferred_scheduled {
                guard.deferred_scheduled = true;
                let wait = Duration::from_secs(15).saturating_sub(last.elapsed())
                    + Duration::from_millis(100);
                let inner_arc = Arc::clone(&self.inner);
                std::thread::spawn(move || {
                    std::thread::sleep(wait);
                    if let Ok(mut g) = inner_arc.lock() {
                        g.deferred_scheduled = false;
                        if let Some(pending) = g.last_data.clone()
                            && let Some(stream) = g.conn.as_mut()
                        {
                            let payload = build_activity_payload(&pending);
                            if write_frame(stream, 1, &payload).is_ok() {
                                g.last_activity_at = Some(Instant::now());
                            } else {
                                g.conn = None;
                            }
                        }
                    }
                });
            }
            return Ok(());
        }

        let Some(stream) = guard.conn.as_mut() else {
            return Err("Discord non connecté.".into());
        };

        let payload = build_activity_payload(data);
        if let Err(e) = write_frame(stream, 1, &payload) {
            guard.conn = None;
            return Err(e);
        }
        guard.last_activity_at = Some(Instant::now());
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn peek_windows_pipe_available(file: &std::fs::File) -> Result<u32, ()> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn PeekNamedPipe(
            h_named_pipe: *mut std::ffi::c_void,
            lp_buffer: *mut std::ffi::c_void,
            n_buffer_size: u32,
            lp_bytes_read: *mut u32,
            lp_total_bytes_avail: *mut u32,
            lp_bytes_left_this_message: *mut u32,
        ) -> i32;
    }
    let mut avail: u32 = 0;
    let ok = unsafe {
        PeekNamedPipe(
            file.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut avail,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 { Err(()) } else { Ok(avail) }
}

#[cfg(target_os = "windows")]
fn open_ipc_socket(idx: u8) -> std::io::Result<IpcStream> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!(r"\\.\pipe\discord-ipc-{}", idx))
}

#[cfg(unix)]
fn open_ipc_socket(idx: u8) -> std::io::Result<IpcStream> {
    let xdg = std::env::var("XDG_RUNTIME_DIR").ok();
    let tmp = std::env::var("TMPDIR")
        .or_else(|_| std::env::var("TMP"))
        .unwrap_or_else(|_| "/tmp".into());
    let mut candidates: Vec<String> = Vec::new();
    if let Some(ref x) = xdg {
        let base = x.trim_end_matches('/');
        candidates.push(format!("{}/discord-ipc-{}", base, idx));
        candidates.push(format!(
            "{}/app/com.discordapp.Discord/discord-ipc-{}",
            base, idx
        ));
        candidates.push(format!("{}/snap.discord/discord-ipc-{}", base, idx));
    }
    candidates.push(format!("{}/discord-ipc-{}", tmp.trim_end_matches('/'), idx));
    candidates.push(format!("/tmp/discord-ipc-{}", idx));

    for p in candidates {
        if let Ok(s) = std::os::unix::net::UnixStream::connect(&p) {
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
            return Ok(s);
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "Discord socket not found",
    ))
}

fn write_frame<W: Write>(w: &mut W, opcode: u32, payload: &Value) -> Result<(), String> {
    let body = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
    let mut header = [0u8; 8];
    header[0..4].copy_from_slice(&opcode.to_le_bytes());
    header[4..8].copy_from_slice(&(body.len() as u32).to_le_bytes());
    w.write_all(&header).map_err(|e| e.to_string())?;
    w.write_all(&body).map_err(|e| e.to_string())?;
    w.flush().map_err(|e| e.to_string())
}

fn read_frame<R: Read>(r: &mut R) -> Result<(u32, Value), String> {
    let mut header = [0u8; 8];
    r.read_exact(&mut header).map_err(|e| e.to_string())?;
    let op = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > MAX_FRAME_LEN {
        return Err("Frame Discord trop volumineuse".into());
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).map_err(|e| e.to_string())?;
    let val = serde_json::from_slice(&body).unwrap_or(Value::Null);
    Ok((op, val))
}
