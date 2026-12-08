//! Pure-Rust Minecraft Server List Ping (TCP + VarInt + anti-SSRF + MOTD HTML, 0 extra crate).

use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, lookup_host};

const MAX_PACKET_LEN: usize = 2 * 1024 * 1024;

pub fn is_private_or_reserved_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_unspecified()
                || (o[0] == 100 && (64..=127).contains(&o[1]))
                || o[0] >= 224
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_or_reserved_ip(IpAddr::V4(v4));
            }
            let s = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
        }
    }
}

pub fn parse_address(raw: &str) -> (String, u16) {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix('[')
        && let Some(end) = rest.find(']')
    {
        let host = rest[..end].to_string();
        let port = rest[end + 1..]
            .strip_prefix(':')
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(25565);
        return (host, port);
    }
    if let Some(idx) = s.rfind(':')
        && s.find(':') == Some(idx)
        && let Ok(port) = s[idx + 1..].parse::<u16>()
    {
        return (s[..idx].to_string(), port);
    }
    (s.to_string(), 25565)
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn mc_color_class(code: &str) -> Option<&'static str> {
    match code {
        "0" | "black" => Some("mc-c-black"),
        "1" | "dark_blue" => Some("mc-c-dark_blue"),
        "2" | "dark_green" => Some("mc-c-dark_green"),
        "3" | "dark_aqua" => Some("mc-c-dark_aqua"),
        "4" | "dark_red" => Some("mc-c-dark_red"),
        "5" | "dark_purple" => Some("mc-c-dark_purple"),
        "6" | "gold" => Some("mc-c-gold"),
        "7" | "gray" => Some("mc-c-gray"),
        "8" | "dark_gray" => Some("mc-c-dark_gray"),
        "9" | "blue" => Some("mc-c-blue"),
        "a" | "green" => Some("mc-c-green"),
        "b" | "aqua" => Some("mc-c-aqua"),
        "c" | "red" => Some("mc-c-red"),
        "d" | "light_purple" => Some("mc-c-light_purple"),
        "e" | "yellow" => Some("mc-c-yellow"),
        "f" | "white" => Some("mc-c-white"),
        _ => None,
    }
}

fn is_imds_or_link_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_link_local() || v4.is_unspecified() || v4.is_multicast(),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_imds_or_link_local(IpAddr::V4(v4));
            }
            let s = v6.segments();
            v6.is_unspecified() || v6.is_multicast() || (s[0] & 0xffc0) == 0xfe80
        }
    }
}

/// Collect system DNS resolvers (from `/etc/resolv.conf` on Unix) followed by public fallbacks.
fn dns_resolver_addrs() -> Vec<SocketAddr> {
    let mut resolvers: Vec<SocketAddr> = Vec::new();
    #[cfg(unix)]
    {
        if let Ok(txt) = std::fs::read_to_string("/etc/resolv.conf") {
            for line in txt.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("nameserver")
                    && let Some(ip_str) = rest.split_whitespace().next()
                    && let Ok(ip) = ip_str.parse::<IpAddr>()
                {
                    let sa = SocketAddr::new(ip, 53);
                    if !resolvers.contains(&sa) {
                        resolvers.push(sa);
                    }
                }
            }
        }
    }
    for fallback in ["1.1.1.1:53", "8.8.8.8:53"] {
        if let Ok(sa) = fallback.parse::<SocketAddr>()
            && !resolvers.contains(&sa)
        {
            resolvers.push(sa);
        }
    }
    resolvers
}

/// Parse all RFC 2782 SRV records from a raw DNS response packet and return the best
/// `(target, port)` ordered by `(priority ASC, weight DESC)` (matching Node `ping.js`).
pub fn parse_srv_response(resp: &[u8]) -> Option<(String, u16)> {
    let n = resp.len();
    if n < 12 || resp[0] != 0x47 || resp[1] != 0x4c {
        return None;
    }
    let qdcount = u16::from_be_bytes([resp[4], resp[5]]) as usize;
    let ancount = u16::from_be_bytes([resp[6], resp[7]]) as usize;
    if ancount == 0 {
        return None;
    }
    let mut off = 12usize;
    for _ in 0..qdcount {
        off = skip_dns_name(resp, off)?;
        off = off.checked_add(4)?;
    }
    let mut records: Vec<(u16, u16, u16, String)> = Vec::new();
    for _ in 0..ancount {
        off = skip_dns_name(resp, off)?;
        if off + 10 > n {
            break;
        }
        let rtype = u16::from_be_bytes([resp[off], resp[off + 1]]);
        let rdlen = u16::from_be_bytes([resp[off + 8], resp[off + 9]]) as usize;
        off += 10;
        if off + rdlen > n {
            break;
        }
        if rtype == 33 && rdlen > 6 {
            let priority = u16::from_be_bytes([resp[off], resp[off + 1]]);
            let weight = u16::from_be_bytes([resp[off + 2], resp[off + 3]]);
            let srv_port = u16::from_be_bytes([resp[off + 4], resp[off + 5]]);
            if let Some((target, _)) = read_dns_name(resp, off + 6, 0) {
                let clean = target.trim_end_matches('.').to_string();
                if !clean.is_empty() && srv_port > 0 {
                    records.push((priority, weight, srv_port, clean));
                }
            }
        }
        off += rdlen;
    }
    records.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
    records
        .into_iter()
        .next()
        .map(|(_, _, port, target)| (target, port))
}

/// Native Windows system DNS SRV lookup via `DnsQuery_W` (respects corporate/local DNS & hosts).
#[cfg(target_os = "windows")]
fn resolve_minecraft_srv_win32(qname: &str) -> Option<(String, u16)> {
    use windows::Win32::Foundation::WIN32_ERROR;
    use windows::Win32::NetworkManagement::Dns::{
        DNS_QUERY_STANDARD, DNS_RECORDA, DNS_RECORDW, DNS_TYPE_SRV, DnsFree, DnsFreeRecordList,
        DnsQuery_W,
    };
    use windows::core::{HSTRING, PCWSTR};

    let q_h = HSTRING::from(qname);
    let mut results: *mut DNS_RECORDW = std::ptr::null_mut();
    let status = unsafe {
        DnsQuery_W(
            PCWSTR(q_h.as_ptr()),
            DNS_TYPE_SRV,
            DNS_QUERY_STANDARD,
            None,
            (&mut results as *mut *mut DNS_RECORDW).cast::<*mut DNS_RECORDA>(),
            None,
        )
    };
    if status != WIN32_ERROR(0) || results.is_null() {
        return None;
    }

    let mut records: Vec<(u16, u16, u16, String)> = Vec::new();
    unsafe {
        let mut cur = results;
        let mut guard = 0usize;
        while !cur.is_null() && guard < 64 {
            guard += 1;
            let rec = &*cur;
            if rec.wType == DNS_TYPE_SRV.0 {
                let srv = rec.Data.SRV;
                if !srv.pNameTarget.is_null()
                    && srv.wPort > 0
                    && let Ok(target) = srv.pNameTarget.to_string()
                {
                    let clean = target.trim_end_matches('.').to_string();
                    if !clean.is_empty() {
                        records.push((srv.wPriority, srv.wWeight, srv.wPort, clean));
                    }
                }
            }
            cur = rec.pNext;
        }
        DnsFree(Some(results as *const std::ffi::c_void), DnsFreeRecordList);
    }

    records.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
    records
        .into_iter()
        .next()
        .map(|(_, _, port, target)| (target, port))
}

/// Pure-Rust RFC 2782 DNS SRV lookup for `_minecraft._tcp.<host>` (system DNS first, then UDP fallback).
async fn resolve_minecraft_srv(host: &str) -> Option<(String, u16)> {
    // Skip IPs and localhost
    if host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok()
        || !host.contains('.')
    {
        return None;
    }
    let qname = format!("_minecraft._tcp.{}", host.trim_end_matches('.'));

    #[cfg(target_os = "windows")]
    {
        let qname_c = qname.clone();
        if let Ok(Ok(res)) = tokio::time::timeout(
            Duration::from_millis(1500),
            tokio::task::spawn_blocking(move || resolve_minecraft_srv_win32(&qname_c)),
        )
        .await
        {
            return res;
        }
    }
    let mut pkt = Vec::with_capacity(64);
    pkt.extend_from_slice(&[
        0x47, 0x4c, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ]);
    for label in qname.split('.') {
        let b = label.as_bytes();
        if b.is_empty() || b.len() > 63 {
            return None;
        }
        pkt.push(b.len() as u8);
        pkt.extend_from_slice(b);
    }
    pkt.push(0);
    pkt.extend_from_slice(&[0x00, 0x21, 0x00, 0x01]); // QTYPE=SRV (33), QCLASS=IN (1)

    for resolver in dns_resolver_addrs() {
        let bind_addr = if resolver.is_ipv6() {
            "[::]:0"
        } else {
            "0.0.0.0:0"
        };
        let Ok(sock) = tokio::net::UdpSocket::bind(bind_addr).await else {
            continue;
        };
        let mut resp = [0u8; 512];
        let res = tokio::time::timeout(Duration::from_millis(1200), async {
            sock.send_to(&pkt, resolver).await.ok()?;
            let (len, _) = sock.recv_from(&mut resp).await.ok()?;
            Some(len)
        })
        .await;
        if let Ok(Some(n)) = res {
            if let Some(best) = parse_srv_response(&resp[..n]) {
                return Some(best);
            }
            // Resolver answered cleanly with 0 SRV records -> no need to query fallbacks
            if n >= 12 && resp[0] == 0x47 && resp[1] == 0x4c {
                return None;
            }
        }
    }
    None
}

fn skip_dns_name(buf: &[u8], mut off: usize) -> Option<usize> {
    let mut steps = 0;
    while off < buf.len() && steps < 64 {
        steps += 1;
        let len = buf[off];
        if len == 0 {
            return Some(off + 1);
        }
        if (len & 0xc0) == 0xc0 {
            return off.checked_add(2).filter(|&e| e <= buf.len());
        }
        off = off.checked_add(1 + len as usize)?;
    }
    None
}

fn read_dns_name(buf: &[u8], mut off: usize, depth: u8) -> Option<(String, usize)> {
    if depth > 8 {
        return None;
    }
    let mut labels = Vec::new();
    while off < buf.len() {
        let len = buf[off];
        if len == 0 {
            return Some((labels.join("."), off + 1));
        }
        if (len & 0xc0) == 0xc0 {
            if off + 1 >= buf.len() {
                return None;
            }
            let ptr = (((len & 0x3f) as usize) << 8) | (buf[off + 1] as usize);
            let (rest, _) = read_dns_name(buf, ptr, depth + 1)?;
            if !rest.is_empty() {
                labels.push(rest);
            }
            return Some((labels.join("."), off + 2));
        }
        let end = off.checked_add(1 + len as usize)?;
        if end > buf.len() {
            return None;
        }
        labels.push(String::from_utf8_lossy(&buf[off + 1..end]).into_owned());
        off = end;
    }
    None
}

fn render_legacy_text(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    let mut span_count: usize = 0;
    while let Some(c) = chars.next() {
        if c == '§' {
            if let Some(code) = chars.next() {
                let low = code.to_ascii_lowercase().to_string();
                if let Some(cls) = mc_color_class(&low) {
                    while span_count > 0 {
                        out.push_str("</span>");
                        span_count -= 1;
                    }
                    out.push_str(&format!("<span class=\"{}\">", cls));
                    span_count += 1;
                } else if low == "l" {
                    out.push_str("<span class=\"mc-bold\">");
                    span_count += 1;
                } else if low == "o" {
                    out.push_str("<span class=\"mc-italic\">");
                    span_count += 1;
                } else if low == "n" {
                    out.push_str("<span class=\"mc-underlined\">");
                    span_count += 1;
                } else if low == "m" {
                    out.push_str("<span class=\"mc-strikethrough\">");
                    span_count += 1;
                } else if low == "r" {
                    while span_count > 0 {
                        out.push_str("</span>");
                        span_count -= 1;
                    }
                }
            }
        } else if c == '\n' || c == '\r' {
            out.push(' ');
        } else {
            out.push_str(&escape_html(&c.to_string()));
        }
    }
    while span_count > 0 {
        out.push_str("</span>");
        span_count -= 1;
    }
    out
}

pub fn parse_motd_html(comp: &Value) -> String {
    match comp {
        Value::String(s) => render_legacy_text(s),
        Value::Array(arr) => arr.iter().map(parse_motd_html).collect::<Vec<_>>().join(""),
        Value::Object(map) => {
            let mut classes: Vec<&str> = Vec::new();
            let mut rgb_attr = String::new();
            if let Some(col) = map.get("color").and_then(|v| v.as_str()) {
                let c = col.trim();
                if let Some(cls) = mc_color_class(c) {
                    classes.push(cls);
                } else if c.starts_with('#') && c.len() <= 9 {
                    rgb_attr = format!(" data-mc-rgb=\"{}\"", escape_html(c));
                }
            }
            if map.get("bold").and_then(|v| v.as_bool()) == Some(true) {
                classes.push("mc-bold");
            }
            if map.get("italic").and_then(|v| v.as_bool()) == Some(true) {
                classes.push("mc-italic");
            }
            if map.get("underlined").and_then(|v| v.as_bool()) == Some(true) {
                classes.push("mc-underlined");
            }
            if map.get("strikethrough").and_then(|v| v.as_bool()) == Some(true) {
                classes.push("mc-strikethrough");
            }
            let mut inner = String::new();
            if let Some(txt) = map.get("text").and_then(|v| v.as_str()) {
                inner.push_str(&render_legacy_text(txt));
            }
            if let Some(extra) = map.get("extra").and_then(|v| v.as_array()) {
                for child in extra {
                    inner.push_str(&parse_motd_html(child));
                }
            }
            if classes.is_empty() && rgb_attr.is_empty() {
                inner
            } else {
                let cls_attr = if classes.is_empty() {
                    String::new()
                } else {
                    format!(" class=\"{}\"", classes.join(" "))
                };
                format!("<span{}{}>{}</span>", cls_attr, rgb_attr, inner)
            }
        }
        _ => String::new(),
    }
}

pub async fn ping_server(raw_address: &str) -> Result<Value, String> {
    if raw_address.trim().is_empty() {
        return Err("Adresse de serveur vide.".into());
    }
    let (raw_host, raw_port) = parse_address(raw_address);
    let mut connect_host = raw_host.clone();
    let mut connect_port = raw_port;
    let mut used_srv = false;
    if raw_port == 25565
        && !raw_address.contains(':')
        && let Some((srv_host, srv_port)) = resolve_minecraft_srv(&raw_host).await
    {
        used_srv = !srv_host.eq_ignore_ascii_case(&raw_host);
        connect_host = srv_host;
        connect_port = srv_port;
    }

    let addrs: Vec<SocketAddr> = lookup_host((connect_host.as_str(), connect_port))
        .await
        .map_err(|e| format!("DNS échoué pour {}: {}", connect_host, e))?
        .collect();

    if addrs.is_empty() {
        return Err("Aucune IP trouvée.".into());
    }
    for a in &addrs {
        // Block IMDS/link-local always; block private/loopback when redirected via SRV (parité ping.js)
        if is_imds_or_link_local(a.ip()) || (used_srv && is_private_or_reserved_ip(a.ip())) {
            return Err(format!("Ping SSRF bloqué vers IP réservée : {}", a.ip()));
        }
    }

    let start = Instant::now();
    let mut stream_opt = None;
    let mut last_err = "Timeout connexion serveur".to_string();
    for addr in addrs {
        match tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(addr)).await {
            Ok(Ok(s)) => {
                stream_opt = Some(s);
                break;
            }
            Ok(Err(e)) => last_err = e.to_string(),
            Err(_) => last_err = "Timeout connexion serveur".to_string(),
        }
    }
    let mut stream = stream_opt.ok_or(last_err)?;
    let latency_ms = start.elapsed().as_millis() as u64;

    let mut hs = Vec::new();
    write_varint(&mut hs, 0x00);
    write_varint(&mut hs, 767);
    write_mc_string(&mut hs, &raw_host);
    hs.push((connect_port >> 8) as u8);
    hs.push((connect_port & 0xff) as u8);
    write_varint(&mut hs, 1);
    tokio::time::timeout(Duration::from_secs(5), write_packet(&mut stream, &hs))
        .await
        .map_err(|_| "Timeout envoi handshake serveur".to_string())??;
    tokio::time::timeout(Duration::from_secs(5), write_packet(&mut stream, &[0x00]))
        .await
        .map_err(|_| "Timeout envoi requête serveur".to_string())??;

    let packet_len = read_varint(&mut stream).await? as usize;
    if packet_len == 0 || packet_len > MAX_PACKET_LEN {
        return Err("Réponse serveur invalide.".into());
    }
    let packet_id = read_varint(&mut stream).await?;
    if packet_id != 0x00 {
        return Err(format!("Packet ID inattendu: {}", packet_id));
    }
    let json_len = read_varint(&mut stream).await? as usize;
    if json_len > MAX_PACKET_LEN {
        return Err("JSON serveur trop volumineux.".into());
    }
    let mut buf = vec![0u8; json_len];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut buf))
        .await
        .map_err(|_| "Timeout lecture serveur".to_string())?
        .map_err(|e| e.to_string())?;

    let parsed: Value = serde_json::from_slice(&buf).map_err(|e| e.to_string())?;
    let online = parsed
        .pointer("/players/online")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0);
    let max = parsed
        .pointer("/players/max")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0);
    let favicon = parsed.get("favicon").and_then(|v| v.as_str()).unwrap_or("");
    let description = parsed
        .get("description")
        .cloned()
        .unwrap_or(Value::String(String::new()));
    let motd_html = parse_motd_html(&description);

    // Format exact attendu par src/ui/ServerUI.js
    Ok(json!({
        "success": true,
        "data": {
            "online": true,
            "icon": favicon,
            "motd": { "html": motd_html },
            "players": { "online": online, "max": max },
            "latency": latency_ms
        }
    }))
}

fn write_varint(out: &mut Vec<u8>, mut v: u32) {
    while (v & !0x7f) != 0 {
        out.push(((v & 0x7f) | 0x80) as u8);
        v >>= 7;
    }
    out.push(v as u8);
}

fn write_mc_string(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    write_varint(out, bytes.len() as u32);
    out.extend_from_slice(bytes);
}

async fn write_packet(stream: &mut TcpStream, payload: &[u8]) -> Result<(), String> {
    let mut frame = Vec::with_capacity(payload.len() + 5);
    write_varint(&mut frame, payload.len() as u32);
    frame.extend_from_slice(payload);
    stream.write_all(&frame).await.map_err(|e| e.to_string())
}

async fn read_varint(stream: &mut TcpStream) -> Result<i32, String> {
    let mut num_read = 0u32;
    let mut result = 0i32;
    loop {
        let mut b = [0u8; 1];
        tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut b))
            .await
            .map_err(|_| "Timeout VarInt".to_string())?
            .map_err(|e| e.to_string())?;
        let val = (b[0] & 0x7f) as i32;
        result |= val << (7 * num_read);
        num_read += 1;
        if num_read > 5 {
            return Err("VarInt trop long".into());
        }
        if (b[0] & 0x80) == 0 {
            break;
        }
    }
    Ok(result)
}
