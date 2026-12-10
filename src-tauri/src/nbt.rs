//! Pure-Rust binary NBT parser (uncompressed & gzipped, anti-Gzip-bomb & bounds-checked,
//! compatible with prismarine-nbt JSON format).

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde_json::{Map, Value, json};
use std::io::{Read, Write};

const MAX_NBT_DECOMPRESSED_BYTES: u64 = 20 * 1024 * 1024; // 20 MiB (parité Node)
const MAX_NBT_ARRAY_LEN: usize = 1_000_000;
const MAX_NBT_DEPTH: usize = 64;

pub fn parse_nbt(raw: &[u8]) -> Result<Value, String> {
    let data: Vec<u8> = if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        let dec = GzDecoder::new(raw);
        let mut limited = dec.take(MAX_NBT_DECOMPRESSED_BYTES + 1);
        let mut buf = Vec::new();
        limited.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        if (buf.len() as u64) > MAX_NBT_DECOMPRESSED_BYTES {
            return Err("Archive NBT Gzip trop volumineuse (> 20 Mio).".into());
        }
        buf
    } else {
        if (raw.len() as u64) > MAX_NBT_DECOMPRESSED_BYTES {
            return Err("Flux NBT trop volumineux (> 20 Mio).".into());
        }
        raw.to_vec()
    };

    let mut cur = Cursor {
        data: &data,
        pos: 0,
    };
    let root_type = cur.read_u8()?;
    if root_type == 0 {
        return Ok(json!({ "name": "", "type": "end", "value": Value::Null }));
    }
    if root_type > 12 {
        return Err(format!("Tag racine NBT invalide: {}", root_type));
    }
    let name = cur.read_string()?;
    let val = cur.read_payload(root_type, 0)?;
    Ok(json!({
        "name": name,
        "type": Cursor::type_name(root_type),
        "value": val
    }))
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| "Débordement de taille NBT".to_string())?;
        if end > self.data.len() {
            return Err("Fin de flux NBT inattendue".into());
        }
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_bytes(1)?[0])
    }
    fn read_i8(&mut self) -> Result<i8, String> {
        Ok(self.read_u8()? as i8)
    }
    fn read_i16(&mut self) -> Result<i16, String> {
        let b = self.read_bytes(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }
    fn read_u16(&mut self) -> Result<u16, String> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    fn read_i32(&mut self) -> Result<i32, String> {
        let b = self.read_bytes(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn read_i64(&mut self) -> Result<i64, String> {
        let b = self.read_bytes(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn read_f32(&mut self) -> Result<f32, String> {
        let b = self.read_bytes(4)?;
        Ok(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn read_f64(&mut self) -> Result<f64, String> {
        let b = self.read_bytes(8)?;
        Ok(f64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn read_string(&mut self) -> Result<String, String> {
        let len = self.read_u16()? as usize;
        let b = self.read_bytes(len)?;
        Ok(String::from_utf8_lossy(b).into_owned())
    }
    fn read_checked_len(&mut self, item_min_bytes: usize) -> Result<usize, String> {
        let raw = self.read_i32()?;
        if raw < 0 {
            return Err("Longueur de tableau NBT négative".into());
        }
        let len = raw as usize;
        if len > MAX_NBT_ARRAY_LEN {
            return Err(format!("Longueur de tableau NBT excessive ({})", len));
        }
        let remaining = self.data.len().saturating_sub(self.pos);
        if item_min_bytes > 0 && len.saturating_mul(item_min_bytes) > remaining {
            return Err("Tableau NBT tronqué".into());
        }
        Ok(len)
    }

    fn type_name(t: u8) -> &'static str {
        match t {
            1 => "byte",
            2 => "short",
            3 => "int",
            4 => "long",
            5 => "float",
            6 => "double",
            7 => "byteArray",
            8 => "string",
            9 => "list",
            10 => "compound",
            11 => "intArray",
            12 => "longArray",
            _ => "end",
        }
    }

    fn read_payload(&mut self, tag: u8, depth: usize) -> Result<Value, String> {
        if depth > MAX_NBT_DEPTH {
            return Err("Profondeur NBT dépassée".into());
        }
        match tag {
            1 => Ok(json!(self.read_i8()?)),
            2 => Ok(json!(self.read_i16()?)),
            3 => Ok(json!(self.read_i32()?)),
            4 => {
                let v = self.read_i64()?;
                Ok(json!([(v >> 32) as i32, (v & 0xffffffff) as i32]))
            }
            5 => Ok(json!(self.read_f32()?)),
            6 => Ok(json!(self.read_f64()?)),
            7 => {
                let len = self.read_checked_len(1)?;
                let b = self.read_bytes(len)?;
                Ok(json!(b.to_vec()))
            }
            8 => Ok(json!(self.read_string()?)),
            9 => {
                let item_tag = self.read_u8()?;
                let len = self.read_checked_len(if item_tag == 0 { 0 } else { 1 })?;
                let mut arr = Vec::with_capacity(len.min(1024));
                for _ in 0..len {
                    arr.push(self.read_payload(item_tag, depth + 1)?);
                }
                Ok(json!({ "type": Self::type_name(item_tag), "value": arr }))
            }
            10 => {
                let mut map = Map::new();
                loop {
                    let child_tag = self.read_u8()?;
                    if child_tag == 0 {
                        break;
                    }
                    let name = self.read_string()?;
                    let v = self.read_payload(child_tag, depth + 1)?;
                    map.insert(
                        name,
                        json!({ "type": Self::type_name(child_tag), "value": v }),
                    );
                }
                Ok(Value::Object(map))
            }
            11 => {
                let len = self.read_checked_len(4)?;
                let mut arr = Vec::with_capacity(len.min(1024));
                for _ in 0..len {
                    arr.push(self.read_i32()?);
                }
                Ok(json!(arr))
            }
            12 => {
                let len = self.read_checked_len(8)?;
                let mut arr = Vec::with_capacity(len.min(1024));
                for _ in 0..len {
                    let v = self.read_i64()?;
                    arr.push(json!([(v >> 32) as i32, (v & 0xffffffff) as i32]));
                }
                Ok(json!(arr))
            }
            _ => Err(format!("Tag NBT inconnu: {}", tag)),
        }
    }
}

fn type_id_from_name(name: &str) -> Result<u8, String> {
    match name {
        "end" => Ok(0),
        "byte" => Ok(1),
        "short" => Ok(2),
        "int" => Ok(3),
        "long" => Ok(4),
        "float" => Ok(5),
        "double" => Ok(6),
        "byteArray" => Ok(7),
        "string" => Ok(8),
        "list" => Ok(9),
        "compound" => Ok(10),
        "intArray" => Ok(11),
        "longArray" => Ok(12),
        _ => Err(format!("Type NBT inconnu: {}", name)),
    }
}

fn write_nbt_string(out: &mut Vec<u8>, s: &str) -> Result<(), String> {
    let bytes = s.as_bytes();
    if bytes.len() > u16::MAX as usize {
        return Err("Chaîne NBT trop longue (> 65535 octets).".into());
    }
    out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}

fn write_nbt_long(out: &mut Vec<u8>, val: &Value) {
    let v: i64 = if let Some(arr) = val.as_array() {
        let hi = arr.first().and_then(|x| x.as_i64()).unwrap_or(0) as i32;
        let lo = arr.get(1).and_then(|x| x.as_i64()).unwrap_or(0) as i32 as u32;
        ((hi as i64) << 32) | (lo as i64)
    } else {
        val.as_i64().unwrap_or(0)
    };
    out.extend_from_slice(&v.to_be_bytes());
}

fn write_nbt_payload(out: &mut Vec<u8>, tag: u8, val: &Value, depth: usize) -> Result<(), String> {
    if depth > MAX_NBT_DEPTH {
        return Err("Profondeur NBT dépassée".into());
    }
    match tag {
        1 => out.push(val.as_i64().unwrap_or(0) as i8 as u8),
        2 => out.extend_from_slice(&(val.as_i64().unwrap_or(0) as i16).to_be_bytes()),
        3 => out.extend_from_slice(&(val.as_i64().unwrap_or(0) as i32).to_be_bytes()),
        4 => write_nbt_long(out, val),
        5 => out.extend_from_slice(&(val.as_f64().unwrap_or(0.0) as f32).to_be_bytes()),
        6 => out.extend_from_slice(&val.as_f64().unwrap_or(0.0).to_be_bytes()),
        7 => {
            let arr = val.as_array().map(|a| a.as_slice()).unwrap_or(&[]);
            out.extend_from_slice(&(arr.len() as i32).to_be_bytes());
            for b in arr {
                out.push(b.as_i64().unwrap_or(0) as i8 as u8);
            }
        }
        8 => write_nbt_string(out, val.as_str().unwrap_or(""))?,
        9 => {
            let list_type_name = val.get("type").and_then(|v| v.as_str()).unwrap_or("end");
            let item_tag = type_id_from_name(list_type_name)?;
            let items = val
                .get("value")
                .and_then(|v| v.as_array())
                .map(|a| a.as_slice())
                .unwrap_or(&[]);
            out.push(item_tag);
            out.extend_from_slice(&(items.len() as i32).to_be_bytes());
            for item in items {
                write_nbt_payload(out, item_tag, item, depth + 1)?;
            }
        }
        10 => {
            if let Some(map) = val.as_object() {
                for (k, tv) in map {
                    let tname = tv.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    let child_tag = type_id_from_name(tname)?;
                    out.push(child_tag);
                    write_nbt_string(out, k)?;
                    let inner = tv.get("value").unwrap_or(&Value::Null);
                    write_nbt_payload(out, child_tag, inner, depth + 1)?;
                }
            }
            out.push(0);
        }
        11 => {
            let arr = val.as_array().map(|a| a.as_slice()).unwrap_or(&[]);
            out.extend_from_slice(&(arr.len() as i32).to_be_bytes());
            for item in arr {
                out.extend_from_slice(&(item.as_i64().unwrap_or(0) as i32).to_be_bytes());
            }
        }
        12 => {
            let arr = val.as_array().map(|a| a.as_slice()).unwrap_or(&[]);
            out.extend_from_slice(&(arr.len() as i32).to_be_bytes());
            for item in arr {
                write_nbt_long(out, item);
            }
        }
        _ => return Err(format!("Tag NBT non supporté: {}", tag)),
    }
    Ok(())
}

pub fn write_nbt(root: &Value) -> Result<Vec<u8>, String> {
    let root_type_name = root
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or("Type racine NBT manquant")?;
    let root_tag = type_id_from_name(root_type_name)?;
    let name = root.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let val = root.get("value").unwrap_or(&Value::Null);
    let mut out = Vec::with_capacity(256);
    out.push(root_tag);
    if root_tag != 0 {
        write_nbt_string(&mut out, name)?;
        write_nbt_payload(&mut out, root_tag, val, 0)?;
    }
    Ok(out)
}

pub fn write_nbt_gzip(root: &Value) -> Result<Vec<u8>, String> {
    let raw = write_nbt(root)?;
    let mut enc = GzEncoder::new(Vec::with_capacity(raw.len() / 2), Compression::default());
    enc.write_all(&raw).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

/// Ensure `servers.dat` in `<instance_dir>` contains `servers`.
/// When `replace` is `true`, entries not in `servers` are removed while preserving existing NBT metadata for kept IPs.
pub fn sync_servers_dat(
    instance_dir: &str,
    servers: &[String],
    replace: bool,
) -> Result<bool, String> {
    if !replace && servers.is_empty() {
        return Ok(false);
    }
    let root_dir = crate::sandbox::assert_renderer_write_sandbox(
        instance_dir,
        crate::sandbox::AccessMode::Write,
    )?;
    let dat_path = root_dir.join("servers.dat");

    let mut parsed = if dat_path.is_file() {
        let raw = std::fs::read(&dat_path).map_err(|e| e.to_string())?;
        parse_nbt(&raw).unwrap_or_else(|_| {
            json!({
                "type": "compound",
                "name": "",
                "value": { "servers": { "type": "list", "value": { "type": "compound", "value": [] } } }
            })
        })
    } else {
        json!({
            "type": "compound",
            "name": "",
            "value": { "servers": { "type": "list", "value": { "type": "compound", "value": [] } } }
        })
    };

    if parsed.get("value").and_then(|v| v.as_object()).is_none() {
        parsed["value"] = json!({});
    }
    if parsed
        .pointer("/value/servers/value/value")
        .and_then(|v| v.as_array())
        .is_none()
    {
        parsed["value"]["servers"] =
            json!({ "type": "list", "value": { "type": "compound", "value": [] } });
    }

    let list = parsed
        .pointer_mut("/value/servers/value/value")
        .and_then(|v| v.as_array_mut())
        .ok_or("Structure servers.dat invalide")?;

    let mut changed = false;
    if replace {
        let mut by_ip: std::collections::HashMap<String, Value> = std::collections::HashMap::new();
        for entry in list.iter() {
            let ip_val = entry
                .pointer("/ip/value")
                .or_else(|| entry.pointer("/host/value"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !ip_val.is_empty() && !by_ip.contains_key(ip_val) {
                by_ip.insert(ip_val.to_string(), entry.clone());
            }
        }
        let mut rebuilt: Vec<Value> = Vec::with_capacity(servers.len());
        for ip in servers {
            if ip.is_empty() {
                continue;
            }
            if let Some(existing) = by_ip.get(ip) {
                rebuilt.push(existing.clone());
            } else {
                rebuilt.push(json!({
                    "name": { "type": "string", "value": ip },
                    "ip": { "type": "string", "value": ip }
                }));
            }
        }
        *list = rebuilt;
        parsed["value"]["servers"]["value"]["type"] =
            json!(if list.is_empty() { "end" } else { "compound" });
        changed = true;
    } else {
        let existing_ips: Vec<String> = list
            .iter()
            .filter_map(|s| {
                s.pointer("/ip/value")
                    .and_then(|v| v.as_str())
                    .map(|x| x.to_string())
            })
            .collect();
        for ip in servers {
            if !ip.is_empty() && !existing_ips.iter().any(|e| e == ip) {
                list.push(json!({
                    "name": { "type": "string", "value": ip },
                    "ip": { "type": "string", "value": ip }
                }));
                changed = true;
            }
        }
    }

    if changed {
        let bytes = write_nbt(&parsed)?;
        crate::sandbox::write_atomic(&dat_path, &bytes)?;
    }
    Ok(changed)
}

fn is_valid_server_ip(ip: &str) -> bool {
    if ip.is_empty() {
        return false;
    }
    let (host, port_opt) = match ip.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (ip, None),
    };
    if host.is_empty()
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return false;
    }
    if let Some(p_str) = port_opt {
        if let Ok(port) = p_str.parse::<u16>() {
            return port >= 1;
        }
        return false;
    }
    true
}

/// Read validated server IPs from `<instance_dir>/servers.dat`.
pub fn read_servers_dat_ips(instance_dir: &str) -> Result<Vec<String>, String> {
    let root_dir = crate::sandbox::assert_read_sandbox_opts(instance_dir, true, false)?;
    let dat_path = root_dir.join("servers.dat");
    if !dat_path.is_file() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read(&dat_path).map_err(|e| e.to_string())?;
    let parsed = parse_nbt(&raw)?;
    let Some(entries) = parsed
        .pointer("/value/servers/value/value")
        .and_then(|v| v.as_array())
    else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for entry in entries {
        let raw_ip = entry
            .pointer("/ip/value")
            .or_else(|| entry.pointer("/host/value"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if is_valid_server_ip(raw_ip) && !out.iter().any(|x| x == raw_ip) {
            out.push(raw_ip.to_string());
        }
    }
    Ok(out)
}
