use crate::config;
use crate::models::{
    LaunchProgressEvent, ModLoader, Profile, ServerModInfo, ServerModSyncOutcome, ServerQueryResult,
};
use crate::modrinth;
use flate2::read::ZlibDecoder;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use zip::ZipArchive;

const IGNORED_MOD_IDS: &[&str] = &[
    "minecraft",
    "neoforge",
    "forge",
    "fml",
    "fabric",
    "fabricloader",
    "fabric-api",
    "fabric-api-base",
    "fabric-networking-api-v1",
    "fabric-registry-sync-v0",
    "fabric-resource-loader-v0",
    "fabric-command-api-v2",
    "fabric-lifecycle-events-v1",
    "java",
    "c",
    "common",
    "vanilla",
    "realms",
    "mojang",
    "bungeecord",
    "velocity",
    "paper",
    "spigot",
    "bukkit",
    "purpur",
    "floodgate",
    "geyser",
    "viaversion",
    "lunar",
    "badlion",
    "fml2",
    "fml3",
    "neoforged",
    "mod",
    "file",
    "server",
    "client",
    "map",
    "data",
    "meta",
    "pack",
    "tags",
    "tag",
    "item",
    "block",
    "entity",
    "world",
    "level",
    "config",
    "default",
    "custom",
    "network",
    "channel",
    "payload",
    "sync",
    "register",
    "version",
    "protocol",
    "status",
    "login",
    "play",
    "handshake",
    "brand",
    "debug",
    "test",
    "http",
    "https",
];

fn is_valid_mod_id(id: &str) -> bool {
    let lower = id.trim().to_lowercase();
    if lower.len() < 2 || lower.len() > 64 {
        return false;
    }
    if IGNORED_MOD_IDS.contains(&lower.as_str()) {
        return false;
    }
    if lower.starts_with("fabric-") && lower.ends_with("-v0")
        || lower.starts_with("fabric-") && lower.ends_with("-v1")
        || lower.starts_with("fabric-") && lower.ends_with("-v2")
    {
        return false;
    }
    lower
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn write_varint(mut val: i32, out: &mut Vec<u8>) {
    let mut u = val as u32;
    loop {
        let mut byte = (u & 0x7F) as u8;
        u >>= 7;
        if u != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if u == 0 {
            break;
        }
    }
    let _ = &mut val;
}

fn read_varint_slice(data: &[u8], cursor: &mut usize) -> Result<i32, String> {
    let mut num: i32 = 0;
    let mut shift = 0;
    for _ in 0..5 {
        if *cursor >= data.len() {
            return Err("Неожиданный конец пакета при чтении VarInt".into());
        }
        let b = data[*cursor];
        *cursor += 1;
        num |= ((b & 0x7F) as i32) << shift;
        if (b & 0x80) == 0 {
            return Ok(num);
        }
        shift += 7;
    }
    Err("Слишком длинный VarInt".into())
}

fn read_mc_string(data: &[u8], cursor: &mut usize) -> Result<String, String> {
    let len = read_varint_slice(data, cursor)?;
    if len < 0 || (*cursor + len as usize) > data.len() {
        return Err("Некорректная длина строки в пакете".into());
    }
    let slice = &data[*cursor..*cursor + len as usize];
    *cursor += len as usize;
    Ok(String::from_utf8_lossy(slice).into_owned())
}

fn write_mc_string(s: &str, out: &mut Vec<u8>) {
    let bytes = s.as_bytes();
    write_varint(bytes.len() as i32, out);
    out.extend_from_slice(bytes);
}

async fn read_varint_async(stream: &mut TcpStream) -> Result<i32, String> {
    let mut num: i32 = 0;
    let mut shift = 0;
    for _ in 0..5 {
        let mut b = [0u8; 1];
        stream
            .read_exact(&mut b)
            .await
            .map_err(|e| format!("Ошибка чтения VarInt: {}", e))?;
        num |= ((b[0] & 0x7F) as i32) << shift;
        if (b[0] & 0x80) == 0 {
            return Ok(num);
        }
        shift += 7;
    }
    Err("VarInt превышает 5 байт".into())
}

async fn send_packet(
    stream: &mut TcpStream,
    packet_id: i32,
    body: &[u8],
    compression_threshold: Option<i32>,
) -> Result<(), String> {
    let mut inner = Vec::with_capacity(body.len() + 5);
    write_varint(packet_id, &mut inner);
    inner.extend_from_slice(body);

    let frame = if let Some(_thresh) = compression_threshold {
        // Send uncompressed packet (data_length = 0) — valid for any packet under threshold
        let mut with_dl = Vec::with_capacity(inner.len() + 1);
        write_varint(0, &mut with_dl);
        with_dl.extend_from_slice(&inner);
        let mut framed = Vec::with_capacity(with_dl.len() + 5);
        write_varint(with_dl.len() as i32, &mut framed);
        framed.extend_from_slice(&with_dl);
        framed
    } else {
        let mut framed = Vec::with_capacity(inner.len() + 5);
        write_varint(inner.len() as i32, &mut framed);
        framed.extend_from_slice(&inner);
        framed
    };

    stream
        .write_all(&frame)
        .await
        .map_err(|e| format!("Ошибка отправки пакета: {}", e))?;
    stream.flush().await.map_err(|e| e.to_string())?;
    Ok(())
}

async fn recv_packet(
    stream: &mut TcpStream,
    compression_threshold: Option<i32>,
) -> Result<(i32, Vec<u8>), String> {
    let pkt_len = read_varint_async(stream).await?;
    if pkt_len <= 0 || pkt_len > 8 * 1024 * 1024 {
        return Err(format!("Некорректный размер пакета: {}", pkt_len));
    }
    let mut raw = vec![0u8; pkt_len as usize];
    stream
        .read_exact(&mut raw)
        .await
        .map_err(|e| format!("Ошибка чтения тела пакета: {}", e))?;

    let payload = if compression_threshold.is_some() {
        let mut cur = 0;
        let data_len = read_varint_slice(&raw, &mut cur)?;
        if data_len == 0 {
            raw[cur..].to_vec()
        } else {
            let mut decoder = ZlibDecoder::new(&raw[cur..]);
            let mut out = Vec::with_capacity((data_len as usize).min(4 * 1024 * 1024));
            decoder
                .read_to_end(&mut out)
                .map_err(|e| format!("Ошибка распаковки zlib пакета: {}", e))?;
            out
        }
    } else {
        raw
    };

    let mut cur = 0;
    let packet_id = read_varint_slice(&payload, &mut cur)?;
    Ok((packet_id, payload[cur..].to_vec()))
}

/// Resolves `_minecraft._tcp.<host>` SRV record over HTTPS (DoH) when no explicit port is provided
async fn resolve_server_address(raw_addr: &str) -> Result<(String, String, u16), String> {
    let trimmed = raw_addr.trim();
    if trimmed.is_empty() {
        return Err("Укажите адрес Minecraft-сервера".into());
    }
    let (host, explicit_port) = match trimmed.rsplit_once(':') {
        Some((h, p)) => match p.parse::<u16>() {
            Ok(port) => (h.trim().to_string(), Some(port)),
            Err(_) => (trimmed.to_string(), None),
        },
        None => (trimmed.to_string(), None),
    };

    if let Some(p) = explicit_port {
        return Ok((host.clone(), host, p));
    }

    // Raw IP addresses never have SRV records
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Ok((host.clone(), host, 25565));
    }

    // Clean DNS-over-HTTPS SRV lookup (no hidden PowerShell child process)
    let srv_name = format!("_minecraft._tcp.{}", host);
    let doh_url = format!(
        "https://cloudflare-dns.com/dns-query?name={}&type=SRV",
        urlencoding::encode(&srv_name)
    );
    if let Ok(client) = reqwest::Client::builder()
        .user_agent("KraftLauncher/0.2")
        .connect_timeout(Duration::from_millis(1500))
        .timeout(Duration::from_millis(2500))
        .build()
    {
        if let Ok(resp) = client
            .get(&doh_url)
            .header("Accept", "application/dns-json")
            .send()
            .await
        {
            if let Ok(json) = resp.json::<Value>().await {
                if let Some(answers) = json.get("Answer").and_then(|a| a.as_array()) {
                    for ans in answers {
                        if let Some(data) = ans.get("data").and_then(|d| d.as_str()) {
                            // SRV data format: "priority weight port target"
                            let parts: Vec<&str> = data.split_whitespace().collect();
                            if parts.len() >= 4 {
                                if let Ok(port) = parts[2].parse::<u16>() {
                                    let target = parts[3].trim_end_matches('.').to_string();
                                    if !target.is_empty() {
                                        return Ok((host, target, port));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Ok((host.clone(), host, 25565))
}

fn flatten_mc_text(val: &Value) -> String {
    let mut out = String::new();
    match val {
        Value::String(s) => out.push_str(s),
        Value::Object(map) => {
            if let Some(t) = map.get("text").and_then(|v| v.as_str()) {
                out.push_str(t);
            }
            if let Some(extra) = map.get("extra").and_then(|v| v.as_array()) {
                for item in extra {
                    out.push_str(&flatten_mc_text(item));
                }
            }
        }
        Value::Array(arr) => {
            for item in arr {
                out.push_str(&flatten_mc_text(item));
            }
        }
        _ => {}
    }
    strip_mc_formatting(&out)
}

fn strip_mc_formatting(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            let _ = chars.next();
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

/// Decodes Forge 1.18+ optimized UTF-16 packed `forgeData.d` string into `(mod_id, version)` pairs
fn decode_forge_d_payload(d: &str) -> Vec<(String, Option<String>)> {
    let utf16: Vec<u16> = d.encode_utf16().collect();
    if utf16.len() < 2 {
        return Vec::new();
    }
    let size = (utf16[0] as usize) | ((utf16[1] as usize) << 15);
    let mut bytes = Vec::with_capacity(size);
    let mut buffer: u32 = 0;
    let mut bits_in_buf: u32 = 0;
    for &ch in &utf16[2..] {
        let mut val = (ch & 0x7FFF) as u32;
        let mut bits = 15;
        while bits > 0 {
            if bits_in_buf < 8 {
                let take = (8 - bits_in_buf).min(bits);
                buffer |= (val & ((1 << take) - 1)) << bits_in_buf;
                val >>= take;
                bits -= take;
                bits_in_buf += take;
            }
            if bits_in_buf == 8 {
                bytes.push(buffer as u8);
                if bytes.len() >= size {
                    break;
                }
                buffer = 0;
                bits_in_buf = 0;
            }
        }
        if bytes.len() >= size {
            break;
        }
    }

    let mut cur = 0;
    let mut out = Vec::new();
    // Format: [bool truncated][u16 mod_count] then per mod: [VarInt channel_count_and_flags][String mod_id][optional String version][channels...]
    if bytes.len() < 3 {
        return out;
    }
    cur += 1; // truncated bool
    let mod_count = u16::from_be_bytes([bytes[cur], bytes[cur + 1]]) as usize;
    cur += 2;

    for _ in 0..mod_count {
        let Ok(flags) = read_varint_slice(&bytes, &mut cur) else {
            break;
        };
        let channel_count = (flags >> 1) as usize;
        let ignore_server_only = (flags & 1) != 0;
        let Ok(mod_id) = read_mc_string(&bytes, &mut cur) else {
            break;
        };
        let version = if !ignore_server_only {
            read_mc_string(&bytes, &mut cur).ok()
        } else {
            None
        };
        // Skip channels for this mod
        for _ in 0..channel_count {
            if read_mc_string(&bytes, &mut cur).is_err() {
                return out;
            }
            if read_mc_string(&bytes, &mut cur).is_err() {
                return out;
            }
            if cur >= bytes.len() {
                return out;
            }
            cur += 1; // client_required bool
        }
        if is_valid_mod_id(&mod_id) {
            out.push((mod_id.to_lowercase(), version));
        }
    }
    out
}

/// Extracts valid mod namespaces from length-prefixed Identifier strings OR null-delimited `minecraft:register` payloads
fn extract_namespaces_from_bytes(
    data: &[u8],
    out: &mut BTreeMap<String, (Option<String>, String)>,
    source: &str,
) {
    let text = String::from_utf8_lossy(data);
    for token in text.split(|c: char| {
        !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' || c == ':' || c == '/' || c == '.')
    }) {
        if let Some((ns, path)) = token.split_once(':') {
            // Require at least 3 chars for heuristic namespace matches and a valid non-trivial path
            if ns.len() >= 3
                && path.len() >= 2
                && path
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' || c == '/' || c == '.')
                && is_valid_mod_id(ns)
            {
                out.entry(ns.to_string())
                    .or_insert_with(|| (None, source.to_string()));
            }
        }
    }
}

/// Minimal anonymous-NBT value (used for MC 1.20.2+ / 1.21+ / 26.x network Text Components and RegistryData skipping)
#[derive(Debug, Clone)]
enum NbtVal {
    Str(String),
    List(Vec<NbtVal>),
    Compound(Vec<(String, NbtVal)>),
    Other,
}

fn read_nbt_payload(data: &[u8], cursor: &mut usize, tag_type: u8, depth: u8) -> Result<NbtVal, String> {
    if depth > 24 {
        return Err("NBT depth exceeded".into());
    }
    match tag_type {
        0 => Ok(NbtVal::Other),
        1 => {
            if *cursor + 1 > data.len() {
                return Err("EOF nbt byte".into());
            }
            *cursor += 1;
            Ok(NbtVal::Other)
        }
        2 => {
            if *cursor + 2 > data.len() {
                return Err("EOF nbt short".into());
            }
            *cursor += 2;
            Ok(NbtVal::Other)
        }
        3 | 5 => {
            if *cursor + 4 > data.len() {
                return Err("EOF nbt int/float".into());
            }
            *cursor += 4;
            Ok(NbtVal::Other)
        }
        4 | 6 => {
            if *cursor + 8 > data.len() {
                return Err("EOF nbt long/double".into());
            }
            *cursor += 8;
            Ok(NbtVal::Other)
        }
        7 => {
            if *cursor + 4 > data.len() {
                return Err("EOF nbt byte array len".into());
            }
            let len = i32::from_be_bytes([
                data[*cursor],
                data[*cursor + 1],
                data[*cursor + 2],
                data[*cursor + 3],
            ]);
            *cursor += 4;
            if len < 0 || *cursor + (len as usize) > data.len() {
                return Err("Bad nbt byte array".into());
            }
            *cursor += len as usize;
            Ok(NbtVal::Other)
        }
        8 => {
            if *cursor + 2 > data.len() {
                return Err("EOF nbt string len".into());
            }
            let len = u16::from_be_bytes([data[*cursor], data[*cursor + 1]]) as usize;
            *cursor += 2;
            if *cursor + len > data.len() {
                return Err("EOF nbt string".into());
            }
            let s = String::from_utf8_lossy(&data[*cursor..*cursor + len]).into_owned();
            *cursor += len;
            Ok(NbtVal::Str(s))
        }
        9 => {
            if *cursor + 5 > data.len() {
                return Err("EOF nbt list header".into());
            }
            let elem_type = data[*cursor];
            *cursor += 1;
            let len = i32::from_be_bytes([
                data[*cursor],
                data[*cursor + 1],
                data[*cursor + 2],
                data[*cursor + 3],
            ]);
            *cursor += 4;
            if len < 0 || len > 100_000 {
                return Err("Bad nbt list len".into());
            }
            let mut items = Vec::with_capacity((len as usize).min(64));
            for _ in 0..len {
                items.push(read_nbt_payload(data, cursor, elem_type, depth + 1)?);
            }
            Ok(NbtVal::List(items))
        }
        10 => {
            let mut fields = Vec::new();
            loop {
                if *cursor >= data.len() {
                    return Err("EOF nbt compound".into());
                }
                let t = data[*cursor];
                *cursor += 1;
                if t == 0 {
                    break;
                }
                if *cursor + 2 > data.len() {
                    return Err("EOF nbt field name len".into());
                }
                let name_len = u16::from_be_bytes([data[*cursor], data[*cursor + 1]]) as usize;
                *cursor += 2;
                if *cursor + name_len > data.len() {
                    return Err("EOF nbt field name".into());
                }
                let name = String::from_utf8_lossy(&data[*cursor..*cursor + name_len]).into_owned();
                *cursor += name_len;
                let val = read_nbt_payload(data, cursor, t, depth + 1)?;
                fields.push((name, val));
            }
            Ok(NbtVal::Compound(fields))
        }
        11 => {
            if *cursor + 4 > data.len() {
                return Err("EOF nbt int array len".into());
            }
            let len = i32::from_be_bytes([
                data[*cursor],
                data[*cursor + 1],
                data[*cursor + 2],
                data[*cursor + 3],
            ]);
            *cursor += 4;
            let bytes = (len as usize).checked_mul(4).ok_or("overflow")?;
            if len < 0 || *cursor + bytes > data.len() {
                return Err("Bad nbt int array".into());
            }
            *cursor += bytes;
            Ok(NbtVal::Other)
        }
        12 => {
            if *cursor + 4 > data.len() {
                return Err("EOF nbt long array len".into());
            }
            let len = i32::from_be_bytes([
                data[*cursor],
                data[*cursor + 1],
                data[*cursor + 2],
                data[*cursor + 3],
            ]);
            *cursor += 4;
            let bytes = (len as usize).checked_mul(8).ok_or("overflow")?;
            if len < 0 || *cursor + bytes > data.len() {
                return Err("Bad nbt long array".into());
            }
            *cursor += bytes;
            Ok(NbtVal::Other)
        }
        _ => Err(format!("Unknown NBT tag {}", tag_type)),
    }
}

fn read_anon_nbt(data: &[u8], cursor: &mut usize) -> Result<NbtVal, String> {
    if *cursor >= data.len() {
        return Err("EOF anon nbt".into());
    }
    let root_type = data[*cursor];
    *cursor += 1;
    read_nbt_payload(data, cursor, root_type, 0)
}

fn nbt_get<'a>(val: &'a NbtVal, key: &str) -> Option<&'a NbtVal> {
    if let NbtVal::Compound(fields) = val {
        fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    } else {
        None
    }
}

fn nbt_as_str(val: &NbtVal) -> Option<&str> {
    match val {
        NbtVal::Str(s) => Some(s.as_str()),
        NbtVal::Compound(_) => nbt_get(val, "text")
            .or_else(|| nbt_get(val, ""))
            .and_then(nbt_as_str),
        _ => None,
    }
}

/// Unwraps `neoforge.network.negotiation.failure.mod` wrapper (and MC 1.21.5+ heterogeneous list `""` wrappers)
/// to return `(translate_key, with_args)`
fn extract_neoforge_failure_reason(val: &NbtVal) -> Option<(String, Vec<String>)> {
    // Unwrap MC 1.21.5+ heterogeneous NBT list wrapper `{"": <inner>}` if present
    let val = if let Some(inner) = nbt_get(val, "") {
        if matches!(inner, NbtVal::Compound(_)) {
            inner
        } else {
            val
        }
    } else {
        val
    };
    let key = nbt_get(val, "translate").and_then(nbt_as_str)?;
    if key == "neoforge.network.negotiation.failure.mod" {
        if let Some(NbtVal::List(with_list)) = nbt_get(val, "with") {
            if let Some(inner) = with_list.get(1) {
                if let Some(res) = extract_neoforge_failure_reason(inner) {
                    return Some(res);
                }
            }
        }
    }
    let mut args = Vec::new();
    if let Some(NbtVal::List(with_list)) = nbt_get(val, "with") {
        for item in with_list {
            if let Some(s) = nbt_as_str(item) {
                args.push(s.to_string());
            } else if let NbtVal::Compound(_) = item {
                if let Some(t) = nbt_get(item, "translate").and_then(nbt_as_str) {
                    args.push(t.to_string());
                }
            }
        }
    }
    Some((key.to_string(), args))
}

#[derive(Debug, Clone)]
struct NeoForgeQueryComp {
    version: String,
    flow: Option<i32>, // None = bidirectional, Some(0) = SERVERBOUND, Some(1) = CLIENTBOUND
}

/// Encodes `ModdedNetworkQueryPayload` for `neoforge:register`.
/// Putting all discovered channels into BOTH `CONFIGURATION` (ordinal 4) and `PLAY` (ordinal 1)
/// with `optional = true` exploits NeoForge's `buildDisabledOptionalComponents`: NeoForge
/// silently drops each channel from the protocol that doesn't register it, while matching and
/// validating exact `flow` & `version` in the protocol that DOES register it!
fn build_neoforge_query_payload(channels: &BTreeMap<String, NeoForgeQueryComp>) -> Vec<u8> {
    let mut out = Vec::new();
    if channels.is_empty() {
        write_varint(0, &mut out);
        return out;
    }
    write_varint(2, &mut out); // 2 protocols: CONFIGURATION (4) and PLAY (1)
    for proto_ord in [4i32, 1i32] {
        write_varint(proto_ord, &mut out);
        write_varint(channels.len() as i32, &mut out);
        for (cid, comp) in channels {
            write_mc_string(cid, &mut out);
            write_mc_string(&comp.version, &mut out);
            match comp.flow {
                None => out.push(0),
                Some(f) => {
                    out.push(1);
                    write_varint(f, &mut out);
                }
            }
            out.push(1); // optional = true
        }
    }
    out
}

/// Parses `neoforge:modded_network_setup_failed` (`Map<Identifier, Component>`),
/// records every failed channel's mod namespace, and updates `channels` with newly discovered
/// missing channels, required `PacketFlow`, or exact server `version` strings.
/// Returns `true` if `channels` was updated (so another negotiation pass will make progress).
fn parse_neoforge_setup_failed(
    payload: &[u8],
    found: &mut BTreeMap<String, (Option<String>, String)>,
    channels: &mut BTreeMap<String, NeoForgeQueryComp>,
) -> bool {
    let mut cur = 0;
    let Ok(count) = read_varint_slice(payload, &mut cur) else {
        extract_namespaces_from_bytes(payload, found, "channels");
        return false;
    };
    if count <= 0 || count > 2000 {
        extract_namespaces_from_bytes(payload, found, "channels");
        return false;
    }

    let mut changed = false;
    for _ in 0..count {
        let Ok(cid) = read_mc_string(payload, &mut cur) else {
            break;
        };
        if let Some((ns, _)) = cid.split_once(':') {
            if is_valid_mod_id(ns) {
                found
                    .entry(ns.to_lowercase())
                    .or_insert_with(|| (None, "channels".into()));
            }
        }
        let Ok(nbt) = read_anon_nbt(payload, &mut cur) else {
            // Even if NBT fails partway, add unknown channel so next pass can test it
            if !channels.contains_key(&cid) {
                channels.insert(
                    cid,
                    NeoForgeQueryComp {
                        version: "1".into(),
                        flow: None,
                    },
                );
                changed = true;
            }
            break;
        };

        if let Some((key, args)) = extract_neoforge_failure_reason(&nbt) {
            if key.ends_with("missing.server.client") {
                if !channels.contains_key(&cid) {
                    channels.insert(
                        cid,
                        NeoForgeQueryComp {
                            version: "1".into(),
                            flow: None,
                        },
                    );
                    changed = true;
                }
            } else if key.contains("flow.client.missing") || key.contains("flow.client.mismatch") {
                if let Some(flow_str) = args.first() {
                    let upper = flow_str.to_uppercase();
                    let flow_ord = if upper.contains("SERVERBOUND") {
                        Some(0)
                    } else if upper.contains("CLIENTBOUND") {
                        Some(1)
                    } else {
                        None
                    };
                    if let Some(ord) = flow_ord {
                        let entry = channels.entry(cid).or_insert_with(|| NeoForgeQueryComp {
                            version: "1".into(),
                            flow: None,
                        });
                        if entry.flow != Some(ord) {
                            entry.flow = Some(ord);
                            changed = true;
                        }
                    }
                }
            } else if key.contains("version.mismatch") {
                // NeoForge NetworkComponentNegotiator.validateComponent(server, client, "client"):
                // passes (clientVersion, serverVersion) -> args[0] = client, args[1] = server!
                let ns_opt = cid
                    .split_once(':')
                    .map(|(ns, _)| ns.to_lowercase())
                    .filter(|ns| is_valid_mod_id(ns));
                let entry = channels.entry(cid).or_insert_with(|| NeoForgeQueryComp {
                    version: "1".into(),
                    flow: None,
                });
                let expected = args
                    .get(1)
                    .filter(|v| *v != &entry.version)
                    .or_else(|| args.first().filter(|v| *v != &entry.version));
                if let Some(ver) = expected {
                    let ver_owned = ver.clone();
                    entry.version = ver_owned.clone();
                    changed = true;
                    // Record semantic server mod version (e.g. "3.26.32", "1.5.55") so we download the EXACT matching build!
                    if modrinth::is_semantic_version(&ver_owned) {
                        if let Some(ns) = ns_opt {
                            let f_entry = found
                                .entry(ns)
                                .or_insert_with(|| (None, "channels".into()));
                            let replace_ver = match &f_entry.0 {
                                None => true,
                                Some(old) => !modrinth::is_semantic_version(old) || ver_owned.len() > old.len(),
                            };
                            if replace_ver {
                                f_entry.0 = Some(ver_owned);
                            }
                        }
                    }
                }
            } else if key.ends_with("missing.client.server") {
                if channels.remove(&cid).is_some() {
                    changed = true;
                }
            }
        } else if !channels.contains_key(&cid) {
            channels.insert(
                cid,
                NeoForgeQueryComp {
                    version: "1".into(),
                    flow: None,
                },
            );
            changed = true;
        }
    }
    changed
}

/// Structured parser for `ClientboundRegistryDataPacket` (`0x07`) that reads exact
/// `Identifier` entry keys (`ns:path`) while skipping NBT blobs (zero false positives!).
fn extract_registry_data_namespaces(
    data: &[u8],
    out: &mut BTreeMap<String, (Option<String>, String)>,
) {
    let mut cur = 0;
    let Ok(reg_id) = read_mc_string(data, &mut cur) else {
        return;
    };
    if let Some((ns, _)) = reg_id.split_once(':') {
        if is_valid_mod_id(ns) {
            out.entry(ns.to_lowercase())
                .or_insert_with(|| (None, "registry".into()));
        }
    }
    let Ok(count) = read_varint_slice(data, &mut cur) else {
        return;
    };
    if count <= 0 || count > 50_000 {
        return;
    }
    for _ in 0..count {
        let Ok(entry_id) = read_mc_string(data, &mut cur) else {
            break;
        };
        if let Some((ns, _)) = entry_id.split_once(':') {
            if is_valid_mod_id(ns) {
                out.entry(ns.to_lowercase())
                    .or_insert_with(|| (None, "registry".into()));
            }
        }
        if cur >= data.len() {
            break;
        }
        let has_nbt = data[cur] != 0;
        cur += 1;
        if has_nbt && read_anon_nbt(data, &mut cur).is_err() {
            break;
        }
    }
}

/// Attempts to parse `ClientboundSelectKnownPacks` payload: `[VarInt count] ([String ns][String id][String ver])*`
fn try_parse_known_packs(data: &[u8]) -> Option<Vec<(String, Option<String>)>> {
    let mut cur = 0;
    let count = read_varint_slice(data, &mut cur).ok()?;
    if count <= 0 || count > 600 {
        return None;
    }
    let mut mods = Vec::new();
    for _ in 0..count {
        let ns = read_mc_string(data, &mut cur).ok()?;
        let id = read_mc_string(data, &mut cur).ok()?;
        let ver = read_mc_string(data, &mut cur).ok()?;
        if ns.is_empty() || id.is_empty() || ns.len() > 80 || id.len() > 128 || ver.len() > 64 {
            return None;
        }
        // NeoForge/Fabric known packs look like ("mod", "biomesoplenty", "26.3.0.0.22") or ("neoforge", "mod/biomesoplenty", ...)
        let candidate = if ns == "mod" || ns == "fabric" || ns == "neoforge" || ns == "file" {
            id.strip_prefix("mod/")
                .or_else(|| id.strip_prefix("mod:"))
                .unwrap_or(&id)
                .trim_end_matches(".jar")
                .to_lowercase()
        } else {
            ns.to_lowercase()
        };
        let clean_ver = if ver.trim().is_empty() {
            None
        } else {
            Some(ver)
        };
        if is_valid_mod_id(&candidate) {
            mods.push((candidate, clean_ver));
        }
    }
    if cur == data.len() {
        Some(mods)
    } else {
        None
    }
}

struct SingleProbeOutcome {
    entered_config: bool,
    setup_failed: bool,
    state_changed: bool,
    reached_post_negotiation: bool,
    detected_loader: Option<String>,
    note: Option<String>,
}

/// Runs ONE Login -> Configuration pass with the given `negotiated_channels`.
async fn probe_configuration_once(
    connect_host: &str,
    handshake_host: &str,
    port: u16,
    protocol: i32,
    found: &mut BTreeMap<String, (Option<String>, String)>,
    negotiated_channels: &mut BTreeMap<String, NeoForgeQueryComp>,
) -> SingleProbeOutcome {
    let mut outcome = SingleProbeOutcome {
        entered_config: false,
        setup_failed: false,
        state_changed: false,
        reached_post_negotiation: false,
        detected_loader: None,
        note: None,
    };

    let Ok(Ok(mut stream)) = timeout(
        Duration::from_secs(4),
        TcpStream::connect((connect_host, port)),
    )
    .await
    else {
        return outcome;
    };

    // 1. Handshake (next_state = 2 -> Login) + 2. Login Start combined in ONE TCP write
    let _ = stream.set_nodelay(true);
    let mut hs = Vec::new();
    write_varint(protocol, &mut hs);
    write_mc_string(handshake_host, &mut hs);
    hs.extend_from_slice(&port.to_be_bytes());
    write_varint(2, &mut hs);

    let probe_user = "KraftProbe";
    let uuid_hex = config::offline_uuid(probe_user).replace('-', "");
    let uuid_bytes = hex::decode(&uuid_hex).unwrap_or_else(|_| vec![0u8; 16]);
    let mut ls = Vec::new();
    write_mc_string(probe_user, &mut ls);
    if uuid_bytes.len() == 16 {
        ls.extend_from_slice(&uuid_bytes);
    } else {
        ls.extend_from_slice(&[0u8; 16]);
    }

    let mut combined = build_framed_packet(0x00, &hs);
    combined.extend_from_slice(&build_framed_packet(0x00, &ls));
    if stream.write_all(&combined).await.is_err() || stream.flush().await.is_err() {
        return outcome;
    }

    // 3. Login loop
    let mut compression: Option<i32> = None;
    for _ in 0..16 {
        let Ok(Ok((pid, body))) =
            timeout(Duration::from_secs(4), recv_packet(&mut stream, compression)).await
        else {
            break;
        };
        match pid {
            0x00 => {
                // Login Disconnect
                let mut cur = 0;
                if let Ok(reason_json) = read_mc_string(&body, &mut cur) {
                    let msg = serde_json::from_str::<Value>(&reason_json)
                        .map(|v| flatten_mc_text(&v))
                        .unwrap_or(reason_json);
                    outcome.note = Some(format!("Сервер отклонил опрос: {}", msg));
                }
                break;
            }
            0x01 => {
                // Encryption Request -> online-mode=true server!
                outcome.note = Some(
                    "Сервер работает в лицензионном режиме (online-mode=true) и скрывает список модов до входа с аккаунтом Microsoft. Для таких серверов используй раздачу сборки хостом или манифест."
                        .into(),
                );
                break;
            }
            0x02 => {
                // Login Success -> reply Login Acknowledged (0x03) to enter Configuration phase
                if send_packet(&mut stream, 0x03, &[], compression).await.is_ok() {
                    outcome.entered_config = true;
                }
                break;
            }
            0x03 => {
                // Set Compression
                let mut cur = 0;
                if let Ok(thresh) = read_varint_slice(&body, &mut cur) {
                    compression = if thresh >= 0 { Some(thresh) } else { None };
                }
            }
            0x04 => {
                // Login Plugin Request (Velocity / Forge / NeoForge early plugin query)
                let mut cur = 0;
                if let Ok(msg_id) = read_varint_slice(&body, &mut cur) {
                    if let Ok(channel) = read_mc_string(&body, &mut cur) {
                        if channel.starts_with("fml:") || channel.starts_with("neoforge:") {
                            outcome.detected_loader = Some("neoforge".into());
                        }
                        extract_namespaces_from_bytes(&body[cur..], found, "channels");
                    }
                    // Reply Login Plugin Response (0x02): [VarInt msg_id][bool understood=false]
                    let mut resp = Vec::new();
                    write_varint(msg_id, &mut resp);
                    resp.push(0);
                    let _ = send_packet(&mut stream, 0x02, &resp, compression).await;
                }
            }
            _ => {}
        }
    }

    if !outcome.entered_config {
        return outcome;
    }

    // 4. Configuration loop: negotiate NeoForge channels, then collect SelectKnownPacks & RegistryData
    let deadline = Instant::now() + Duration::from_millis(4500);
    for _ in 0..320 {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let remain = deadline.saturating_duration_since(now).min(Duration::from_millis(2500));
        let Ok(Ok((pid, body))) =
            timeout(remain, recv_packet(&mut stream, compression)).await
        else {
            break;
        };

        match pid {
            0x01 => {
                // Clientbound Custom Payload: [String channel][raw payload]
                let mut cur = 0;
                if let Ok(channel) = read_mc_string(&body, &mut cur) {
                    let payload = &body[cur..];
                    if channel.starts_with("neoforge:") {
                        outcome.detected_loader = Some("neoforge".into());
                    } else if channel.starts_with("fabric:") {
                        outcome.detected_loader = Some("fabric".into());
                    } else if channel.starts_with("fml:") || channel.starts_with("forge:") {
                        outcome.detected_loader = Some("forge".into());
                    }

                    if let Some((ns, _)) = channel.split_once(':') {
                        if is_valid_mod_id(ns) {
                            found
                                .entry(ns.to_lowercase())
                                .or_insert_with(|| (None, "channels".into()));
                        }
                    }

                    match channel.as_str() {
                        "neoforge:register" => {
                            outcome.detected_loader = Some("neoforge".into());
                            let q = build_neoforge_query_payload(negotiated_channels);
                            let mut reply = Vec::with_capacity(channel.len() + q.len() + 4);
                            write_mc_string(&channel, &mut reply);
                            reply.extend_from_slice(&q);
                            let _ = send_packet(&mut stream, 0x02, &reply, compression).await;
                        }
                        "neoforge:modded_network_setup_failed" => {
                            outcome.detected_loader = Some("neoforge".into());
                            outcome.setup_failed = true;
                            if parse_neoforge_setup_failed(payload, found, negotiated_channels) {
                                outcome.state_changed = true;
                            }
                        }
                        "neoforge:network" => {
                            outcome.detected_loader = Some("neoforge".into());
                            outcome.reached_post_negotiation = true;
                            extract_namespaces_from_bytes(payload, found, "channels");
                        }
                        "neoforge:frozen_registry_sync_completed" => {
                            // Acknowledge sync completed so server advances to SelectKnownPacks
                            let mut reply = Vec::new();
                            write_mc_string(&channel, &mut reply);
                            let _ = send_packet(&mut stream, 0x02, &reply, compression).await;
                        }
                        "minecraft:unregister" => {
                            extract_namespaces_from_bytes(payload, found, "channels");
                        }
                        "minecraft:register" | "minecraft:brand" => {
                            // Internal control channels — don't scrape arbitrary tokens
                            if channel == "minecraft:register" {
                                extract_namespaces_from_bytes(payload, found, "channels");
                            }
                        }
                        "c:version" | "c:register" | "neoforge:version" => {
                            let mut reply = Vec::with_capacity(body.len());
                            write_mc_string(&channel, &mut reply);
                            reply.extend_from_slice(payload);
                            let _ = send_packet(&mut stream, 0x02, &reply, compression).await;
                        }
                        _ => {
                            extract_namespaces_from_bytes(payload, found, "channels");
                        }
                    }
                }
            }
            0x02 => {
                // Disconnect
                break;
            }
            0x03 => {
                // Finish Configuration — we have everything!
                outcome.reached_post_negotiation = true;
                break;
            }
            0x04 => {
                // KeepAlive -> echo back (0x04)
                let _ = send_packet(&mut stream, 0x04, &body, compression).await;
            }
            0x05 => {
                // Ping -> echo back (0x05) so server calls runConfiguration() after negotiation
                let _ = send_packet(&mut stream, 0x05, &body, compression).await;
            }
            0x07 => {
                // RegistryData: structured parse of exact entry identifiers
                outcome.reached_post_negotiation = true;
                extract_registry_data_namespaces(&body, found);
            }
            0x0E | 0x0F => {
                // SelectKnownPacks (0x0E in 1.21.4, 0x0F in 26.3)
                if let Some(packs) = try_parse_known_packs(&body) {
                    outcome.reached_post_negotiation = true;
                    for (mid, ver) in packs {
                        let entry = found
                            .entry(mid)
                            .or_insert_with(|| (None, "known_packs".into()));
                        if let Some(v) = ver {
                            let keep_new = match &entry.0 {
                                None => true,
                                Some(old) => {
                                    (modrinth::is_semantic_version(&v) && !modrinth::is_semantic_version(old))
                                        || (modrinth::is_semantic_version(&v) && v.len() > old.len())
                                }
                            };
                            if keep_new {
                                entry.0 = Some(v);
                            }
                        }
                        entry.1 = "known_packs".into();
                    }
                    // Acknowledge empty known packs so server sends RegistryData & completes cleanly
                    let mut reply = Vec::new();
                    write_varint(0, &mut reply);
                    let _ = send_packet(&mut stream, 0x07, &reply, compression).await;
                }
            }
            _ => {}
        }
    }

    outcome
}

/// Adaptive multi-pass Login -> Configuration probe.
/// On NeoForge 1.21+/26.x servers, learns required CONFIGURATION & PLAY channels, exact PacketFlows,
/// and exact channel version strings across passes until negotiation succeeds and the server sends
/// `SelectKnownPacks` + `RegistryData` with the COMPLETE mod list (including worldgen & datapack mods!).
async fn probe_configuration_mods(
    connect_host: &str,
    handshake_host: &str,
    port: u16,
    protocol: i32,
) -> (BTreeMap<String, (Option<String>, String)>, Option<String>, Option<String>) {
    let mut found: BTreeMap<String, (Option<String>, String)> = BTreeMap::new();
    let mut negotiated_channels: BTreeMap<String, NeoForgeQueryComp> = BTreeMap::new();
    let mut detected_loader: Option<String> = None;
    let mut note: Option<String> = None;

    for pass in 0..7 {
        let res = probe_configuration_once(
            connect_host,
            handshake_host,
            port,
            protocol,
            &mut found,
            &mut negotiated_channels,
        )
        .await;

        if let Some(dl) = res.detected_loader {
            detected_loader = Some(dl);
        }
        if let Some(n) = res.note {
            note = Some(n);
        }

        if !res.entered_config || res.reached_post_negotiation || !res.setup_failed || !res.state_changed {
            break;
        }

        if pass < 6 {
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    }

    (found, detected_loader, note)
}

/// Parses ONLY `[[mods]]` `(modId, version)` entries from a NeoForge/Forge TOML string
/// (explicitly ignoring `[[dependencies.*]]` sections so installing mod A never falsely marks
/// its optional/required dependency B as already installed!).
fn parse_toml_declared_mods(text: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    let mut in_mods_section = false;
    let mut cur_id: Option<String> = None;
    let mut cur_ver: Option<String> = None;

    let flush = |id: &mut Option<String>,
                 ver: &mut Option<String>,
                 out: &mut Vec<(String, Option<String>)>| {
        if let Some(mid) = id.take() {
            out.push((mid, ver.take()));
        } else {
            ver.take();
        }
    };

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') {
            if in_mods_section {
                flush(&mut cur_id, &mut cur_ver, &mut out);
            }
            in_mods_section = trimmed.starts_with("[[mods]]");
            continue;
        }
        if !in_mods_section {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let cleaned = v
                .split('#')
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches('"')
                .trim_matches('\'');
            if key == "modId" && cleaned.len() >= 2 {
                cur_id = Some(cleaned.to_lowercase());
            } else if key == "version" && !cleaned.is_empty() && !cleaned.contains("${") {
                cur_ver = Some(cleaned.to_string());
            }
        }
    }
    if in_mods_section {
        flush(&mut cur_id, &mut cur_ver, &mut out);
    }
    out
}

fn parse_toml_declared_mod_ids(text: &str, out: &mut HashSet<String>) {
    for (mid, _) in parse_toml_declared_mods(text) {
        out.insert(mid);
    }
}

#[derive(Debug, Clone)]
struct InstalledModEntry {
    path: PathBuf,
    filename: String,
    version: Option<String>,
}

/// Scans `<game_dir>/mods` and maps normalized mod IDs -> installed JAR entries (path, filename, declared version)
fn scan_installed_mods_detailed(game_dir: &str) -> HashMap<String, Vec<InstalledModEntry>> {
    let mut map: HashMap<String, Vec<InstalledModEntry>> = HashMap::new();
    let mods_dir = PathBuf::from(game_dir).join("mods");
    let Ok(rd) = fs::read_dir(&mods_dir) else {
        return map;
    };

    let mut insert_key = |map: &mut HashMap<String, Vec<InstalledModEntry>>,
                          key: &str,
                          entry: &InstalledModEntry| {
        let lower = key.to_lowercase();
        for variant in [
            lower.clone(),
            lower.replace('_', "-"),
            lower.replace('-', "_"),
            lower.replace(['_', '-'], ""),
        ] {
            if variant.len() >= 2 {
                let list = map.entry(variant).or_default();
                if !list.iter().any(|e| e.path == entry.path) {
                    list.push(entry.clone());
                }
            }
        }
    };

    for dir_entry in rd.flatten() {
        let path = dir_entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !fname.to_lowercase().ends_with(".jar") {
            continue;
        }

        let mut declared_mods: Vec<(String, Option<String>)> = Vec::new();
        if let Ok(file) = File::open(&path) {
            if let Ok(mut archive) = ZipArchive::new(file) {
                for toml_path in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
                    if let Ok(mut zf) = archive.by_name(toml_path) {
                        let mut text = String::new();
                        if zf.read_to_string(&mut text).is_ok() {
                            declared_mods.extend(parse_toml_declared_mods(&text));
                        }
                    }
                }
                if let Ok(mut zf) = archive.by_name("fabric.mod.json") {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Ok(val) = serde_json::from_str::<Value>(&text) {
                            if let Some(id) = val.get("id").and_then(|v| v.as_str()) {
                                let ver = val
                                    .get("version")
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.to_string());
                                declared_mods.push((id.to_lowercase(), ver));
                            }
                        }
                    }
                }
                if let Ok(mut zf) = archive.by_name("META-INF/jarjar/metadata.json") {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Ok(val) = serde_json::from_str::<Value>(&text) {
                            if let Some(jars) = val.get("jars").and_then(|v| v.as_array()) {
                                for j in jars {
                                    if let Some(artifact) = j
                                        .get("identifier")
                                        .and_then(|i| i.get("artifact"))
                                        .and_then(|a| a.as_str())
                                    {
                                        let clean = artifact
                                            .to_lowercase()
                                            .split('-')
                                            .next()
                                            .unwrap_or("")
                                            .to_string();
                                        if clean.len() >= 2 {
                                            declared_mods.push((clean, None));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if declared_mods.is_empty() {
            let stem = fname
                .trim_end_matches(".jar")
                .trim_end_matches(".JAR")
                .to_lowercase();
            let norm_stem: String = stem
                .chars()
                .take_while(|c| !c.is_ascii_digit())
                .collect::<String>()
                .trim_matches(|c| c == '-' || c == '_' || c == '+' || c == '.')
                .to_string();
            if norm_stem.len() >= 2 {
                let entry = InstalledModEntry {
                    path: path.clone(),
                    filename: fname.to_string(),
                    version: None,
                };
                insert_key(&mut map, &norm_stem, &entry);
            }
        } else {
            for (mid, ver) in declared_mods {
                let entry = InstalledModEntry {
                    path: path.clone(),
                    filename: fname.to_string(),
                    version: ver,
                };
                insert_key(&mut map, &mid, &entry);
            }
        }
    }
    map
}

fn find_installed_entries<'a>(
    mod_id: &str,
    detailed: &'a HashMap<String, Vec<InstalledModEntry>>,
) -> Vec<&'a InstalledModEntry> {
    let lower = mod_id.to_lowercase();
    let no_mr = lower.strip_prefix("mr_").unwrap_or(&lower);
    let keys = [
        lower.clone(),
        lower.replace('_', "-"),
        lower.replace('-', "_"),
        lower.replace(['_', '-'], ""),
        no_mr.to_string(),
        no_mr.replace(['_', '-'], ""),
    ];
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for k in keys {
        if let Some(list) = detailed.get(&k) {
            for e in list {
                if seen.insert(e.path.clone()) {
                    out.push(e);
                }
            }
        }
    }
    out
}

/// Checks if a server mod is installed AND (when the server specifies a semantic version like "3.26.32")
/// that the installed JAR actually matches that version!
fn is_mod_version_satisfied(
    mod_id: &str,
    required_version: Option<&str>,
    detailed: &HashMap<String, Vec<InstalledModEntry>>,
) -> bool {
    let entries = find_installed_entries(mod_id, detailed);
    if entries.is_empty() {
        return false;
    }
    let Some(req_ver) = required_version.filter(|v| modrinth::is_semantic_version(v)) else {
        return true;
    };
    entries.iter().any(|e| {
        e.version
            .as_deref()
            .map(|v| modrinth::version_matches_target(v, req_ver))
            .unwrap_or(false)
            || modrinth::version_matches_target(&e.filename, req_ver)
    })
}

/// Scans local enabled `.jar` files in `<game_dir>/mods` to extract declared mod IDs (NeoForge, Forge, Fabric, JarJar, filename stems)
pub fn scan_installed_mod_ids(game_dir: &str) -> HashSet<String> {
    scan_installed_mods_detailed(game_dir).into_keys().collect()
}

fn is_mod_installed(mod_id: &str, installed_ids: &HashSet<String>) -> bool {
    let lower = mod_id.to_lowercase();
    let dash = lower.replace('_', "-");
    let under = lower.replace('-', "_");
    let compact = lower.replace(['_', '-'], "");
    let no_mr = lower.strip_prefix("mr_").unwrap_or(&lower);
    let no_mr_compact = no_mr.replace(['_', '-'], "");

    installed_ids.contains(&lower)
        || installed_ids.contains(&dash)
        || installed_ids.contains(&under)
        || installed_ids.contains(&compact)
        || installed_ids.contains(no_mr)
        || installed_ids.contains(&no_mr_compact)
}

fn build_framed_packet(packet_id: i32, body: &[u8]) -> Vec<u8> {
    let mut inner = Vec::with_capacity(body.len() + 5);
    write_varint(packet_id, &mut inner);
    inner.extend_from_slice(body);
    let mut framed = Vec::with_capacity(inner.len() + 5);
    write_varint(inner.len() as i32, &mut framed);
    framed.extend_from_slice(&inner);
    framed
}

async fn slp_tcp_once(
    addr: std::net::SocketAddr,
    orig_host: &str,
    resolved_port: u16,
) -> Result<(Value, u64), String> {
    let start = Instant::now();
    let mut stream = timeout(Duration::from_secs(5), TcpStream::connect(addr))
        .await
        .map_err(|_| format!("Таймаут подключения к {}", addr))?
        .map_err(|e| format!("Не удалось подключиться к {}: {}", addr, e))?;
    let _ = stream.set_nodelay(true);

    // Combine SLP Handshake (next_state=1) + Status Request (0x00) in ONE single TCP write
    // so edge proxies (Aternos / Cloudflare / Velocity) never reset on split writes.
    let mut hs = Vec::new();
    write_varint(770, &mut hs);
    write_mc_string(orig_host, &mut hs);
    hs.extend_from_slice(&resolved_port.to_be_bytes());
    write_varint(1, &mut hs);

    let mut combined = build_framed_packet(0x00, &hs);
    combined.extend_from_slice(&build_framed_packet(0x00, &[]));

    stream
        .write_all(&combined)
        .await
        .map_err(|e| format!("Ошибка отправки SLP: {}", e))?;
    stream.flush().await.map_err(|e| e.to_string())?;

    let (pid, body) = timeout(Duration::from_secs(5), recv_packet(&mut stream, None))
        .await
        .map_err(|_| "Сервер не ответил на Status-запрос".to_string())??;
    let latency_ms = start.elapsed().as_millis() as u64;
    drop(stream);

    if pid != 0x00 {
        return Err(format!("Неожиданный ID ответа SLP: {}", pid));
    }
    let mut cur = 0;
    let json_str = read_mc_string(&body, &mut cur)?;
    let val: Value = serde_json::from_str(&json_str)
        .map_err(|e| format!("Некорректный JSON от сервера: {}", e))?;
    Ok((val, latency_ms))
}

async fn slp_http_fallback(raw_address: &str) -> Result<Value, String> {
    let client = reqwest::Client::builder()
        .user_agent("KraftLauncher/0.2")
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!(
        "https://api.mcsrvstat.us/3/{}",
        urlencoding::encode(raw_address.trim())
    );
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Резервный опрос не удался: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Резервный опрос вернул HTTP {}", resp.status()));
    }
    let api_val: Value = resp.json().await.map_err(|e| e.to_string())?;

    let online_flag = api_val.get("online").and_then(|v| v.as_bool()).unwrap_or(false);
    let version_name = api_val
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or(if online_flag { "Unknown" } else { "Offline" });
    let proto = api_val
        .get("protocol")
        .and_then(|p| p.get("version"))
        .and_then(|n| n.as_i64())
        .unwrap_or(if online_flag { 770 } else { -1 });
    let motd_clean = api_val
        .get("motd")
        .and_then(|m| m.get("clean"))
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    let p_online = api_val
        .get("players")
        .and_then(|p| p.get("online"))
        .and_then(|n| n.as_i64())
        .unwrap_or(0);
    let p_max = api_val
        .get("players")
        .and_then(|p| p.get("max"))
        .and_then(|n| n.as_i64())
        .unwrap_or(0);

    let mut mods_arr = Vec::new();
    if let Some(mods) = api_val.get("mods").and_then(|m| m.as_array()) {
        for m in mods {
            if let Some(name) = m.get("name").and_then(|s| s.as_str()) {
                let ver = m.get("version").and_then(|s| s.as_str()).unwrap_or("");
                mods_arr.push(serde_json::json!({ "modId": name, "modmarker": ver }));
            }
        }
    }

    let mut synthesized = serde_json::json!({
        "version": { "name": version_name, "protocol": if online_flag { proto } else { -1 } },
        "players": { "online": p_online, "max": p_max },
        "description": motd_clean,
    });
    if let Some(icon) = api_val.get("icon").and_then(|v| v.as_str()) {
        synthesized["favicon"] = Value::String(icon.to_string());
    }
    if !mods_arr.is_empty() {
        synthesized["forgeData"] = serde_json::json!({ "mods": mods_arr });
    }
    Ok(synthesized)
}

pub fn parse_loader_str(s: &str) -> ModLoader {
    match s.trim().to_lowercase().as_str() {
        "neoforge" => ModLoader::Neoforge,
        "forge" => ModLoader::Forge,
        "fabric" | "quilt" => ModLoader::Fabric,
        _ => ModLoader::Vanilla,
    }
}

fn protocol_to_mc_version(protocol: i32) -> Option<&'static str> {
    match protocol {
        779 => Some("26.4.1"),
        778 => Some("26.4"),
        777 => Some("26.3"),
        776 => Some("26.2"),
        775 => Some("26.1.2"),
        774 => Some("26.1"),
        773 => Some("1.21.11"),
        772 => Some("1.21.8"),
        771 => Some("1.21.6"),
        770 => Some("1.21.5"),
        769 => Some("1.21.4"),
        768 => Some("1.21.3"),
        767 => Some("1.21.1"),
        766 => Some("1.20.6"),
        765 => Some("1.20.4"),
        764 => Some("1.20.2"),
        763 => Some("1.20.1"),
        762 => Some("1.19.4"),
        761 => Some("1.19.3"),
        760 => Some("1.19.2"),
        758 => Some("1.18.2"),
        756 => Some("1.17.1"),
        754 => Some("1.16.5"),
        498 => Some("1.14.4"),
        340 => Some("1.12.2"),
        _ => None,
    }
}

fn extract_mc_version(version_name: &str, protocol: i32) -> Option<String> {
    // 1. Look for version tokens like "26.3", "26.4.1", "1.21.4", "1.20.1" inside version_name
    for token in version_name.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
        let clean = token.trim_matches('.');
        if clean.is_empty() || !clean.contains('.') {
            continue;
        }
        let parts: Vec<&str> = clean.split('.').collect();
        if parts.len() >= 2 && parts.len() <= 3 && parts.iter().all(|p| !p.is_empty()) {
            if let Ok(major) = parts[0].parse::<u32>() {
                if major == 1 || (major >= 26 && major <= 40) {
                    return Some(clean.to_string());
                }
            }
        }
    }
    // 2. Fallback to exact protocol version map
    protocol_to_mc_version(protocol).map(|s| s.to_string())
}

fn detect_loader_from_version_name(version_name: &str) -> Option<String> {
    let lower = version_name.to_lowercase();
    if lower.contains("neoforge") {
        Some("neoforge".into())
    } else if lower.contains("forge") {
        Some("forge".into())
    } else if lower.contains("fabric") || lower.contains("quilt") {
        Some("fabric".into())
    } else {
        None
    }
}

/// Pings a Minecraft server (SLP + optional deep Configuration probe) and returns live status + mod list
pub async fn query_minecraft_server(
    profile: &Profile,
    raw_address: &str,
) -> Result<ServerQueryResult, String> {
    let (orig_host, resolved_host, resolved_port) = resolve_server_address(raw_address).await?;

    // Resolve all IPv4 addresses first (preferring IPv4 to avoid IPv6 RSTs on Minecraft hosts)
    let mut addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((resolved_host.as_str(), resolved_port))
        .await
        .map(|iter| iter.collect())
        .unwrap_or_default();
    addrs.sort_by_key(|a| if a.is_ipv4() { 0 } else { 1 });

    let mut tcp_result: Option<(Value, u64)> = None;
    let mut last_err = String::new();

    // Try up to 3 attempts rotating across resolved IPs
    for attempt in 0..3 {
        if addrs.is_empty() {
            last_err = format!("Не удалось найти IP-адрес для {}", resolved_host);
            break;
        }
        let target_addr = addrs[attempt % addrs.len()];
        match slp_tcp_once(target_addr, &orig_host, resolved_port).await {
            Ok(res) => {
                tcp_result = Some(res);
                break;
            }
            Err(e) => {
                last_err = e;
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    }

    let (val, latency_ms) = match tcp_result {
        Some(res) => res,
        None => match slp_http_fallback(raw_address).await {
            Ok(fallback_val) => (fallback_val, 0),
            Err(_) => return Err(last_err),
        },
    };

    let version_name = val
        .get("version")
        .and_then(|v| v.get("name"))
        .and_then(|s| s.as_str())
        .map(strip_mc_formatting)
        .unwrap_or_else(|| "Unknown".into());
    let protocol = val
        .get("version")
        .and_then(|v| v.get("protocol"))
        .and_then(|n| n.as_i64())
        .unwrap_or(-1) as i32;
    let players_online = val
        .get("players")
        .and_then(|p| p.get("online"))
        .and_then(|n| n.as_i64())
        .unwrap_or(0);
    let players_max = val
        .get("players")
        .and_then(|p| p.get("max"))
        .and_then(|n| n.as_i64())
        .unwrap_or(0);
    let motd = val
        .get("description")
        .map(flatten_mc_text)
        .unwrap_or_default();
    let favicon = val
        .get("favicon")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let looks_offline = protocol <= 0
        || version_name.to_lowercase().contains("offline")
        || motd.to_lowercase().contains("server is offline");
    let online = !looks_offline;

    let mut mods_map: BTreeMap<String, (Option<String>, String)> = BTreeMap::new();
    let mut detected_loader: Option<String> = detect_loader_from_version_name(&version_name);
    let detected_mc_version: Option<String> = if online {
        extract_mc_version(&version_name, protocol)
    } else {
        None
    };

    // 1. Parse Forge/NeoForge `forgeData`
    if let Some(fd) = val.get("forgeData") {
        let fml_ver = fd
            .get("fmlNetworkVersion")
            .and_then(|v| v.as_i64())
            .unwrap_or(2);
        let mut is_neoforge = fml_ver >= 3;
        if let Some(arr) = fd.get("mods").and_then(|m| m.as_array()) {
            for m in arr {
                if let Some(id) = m.get("modId").and_then(|s| s.as_str()) {
                    if id.eq_ignore_ascii_case("neoforge") {
                        is_neoforge = true;
                    }
                    let ver = m
                        .get("modmarker")
                        .and_then(|s| s.as_str())
                        .filter(|s| !s.is_empty() && *s != "OHNOES" && *s != "NONE")
                        .map(|s| s.to_string());
                    if is_valid_mod_id(id) {
                        mods_map.insert(id.to_lowercase(), (ver, "slp".into()));
                    }
                }
            }
        }
        detected_loader = Some(if is_neoforge { "neoforge" } else { "forge" }.into());
        if mods_map.is_empty() {
            if let Some(d_str) = fd.get("d").and_then(|s| s.as_str()) {
                for (id, ver) in decode_forge_d_payload(d_str) {
                    mods_map.insert(id, (ver, "slp".into()));
                }
            }
        }
    }

    // 2. Parse legacy Forge `modinfo.modList`
    if let Some(mi) = val.get("modinfo") {
        if let Some(arr) = mi.get("modList").and_then(|m| m.as_array()) {
            if !arr.is_empty() {
                detected_loader = Some("forge".into());
                for m in arr {
                    if let Some(id) = m.get("modid").and_then(|s| s.as_str()) {
                        let ver = m
                            .get("version")
                            .and_then(|s| s.as_str())
                            .map(|s| s.to_string());
                        if is_valid_mod_id(id) {
                            mods_map.insert(id.to_lowercase(), (ver, "slp".into()));
                        }
                    }
                }
            }
        }
    }

    // 3. If server is online and SLP didn't include a mod list (NeoForge 1.21+/26.x, Fabric), run deep Configuration probe!
    let mut note: Option<String> = None;
    if !online {
        note = Some(
            "Сервер сейчас выключен (Offline). Запусти сервер (например, в панели Aternos) и повтори опрос, чтобы лаунчер получил список его модов."
                .into(),
        );
    } else if mods_map.is_empty() && protocol >= 764 {
        let (deep_mods, deep_loader, deep_note) =
            probe_configuration_mods(&resolved_host, &orig_host, resolved_port, protocol).await;
        if let Some(dl) = deep_loader {
            detected_loader = Some(dl);
        }
        if let Some(dn) = deep_note {
            note = Some(dn);
        }
        for (k, v) in deep_mods {
            mods_map.entry(k).or_insert(v);
        }
        if mods_map.is_empty() && detected_loader.is_none() && note.is_none() {
            detected_loader = Some("vanilla".into());
            note = Some(
                "Сервер онлайн, сторонние моды не обнаружены (Vanilla / Paper)."
                    .into(),
            );
        }
    }

    // Compare against currently installed mods (including version compatibility!)
    let installed_detailed = scan_installed_mods_detailed(&profile.game_dir);
    let mods: Vec<ServerModInfo> = mods_map
        .into_iter()
        .map(|(mod_id, (version, source))| ServerModInfo {
            installed: is_mod_version_satisfied(&mod_id, version.as_deref(), &installed_detailed),
            mod_id,
            version,
            source,
        })
        .collect();

    Ok(ServerQueryResult {
        address: raw_address.trim().to_string(),
        resolved_host,
        resolved_port,
        online,
        latency_ms,
        version_name,
        protocol,
        motd,
        players_online,
        players_max,
        favicon,
        detected_loader,
        detected_mc_version,
        mods,
        note,
    })
}

/// Known Modrinth slug aliases for popular mods whose `modId` differs from their Modrinth slug
fn known_modrinth_slug(mod_id: &str) -> Option<&'static str> {
    match mod_id.to_lowercase().as_str() {
        "voicechat" => Some("simple-voice-chat"),
        "xaerominimap" => Some("xaeros-minimap"),
        "xaeroworldmap" => Some("xaeros-world-map"),
        "xaeroheadtracker" => Some("xaero-head-tracker"),
        "t_and_t" => Some("towns-and-towers"),
        "mr_dungeons_andtaverns" | "dungeons_andtaverns" | "dungeons_and_taverns" => {
            Some("dungeons-and-taverns")
        }
        "the_sift" => Some("mielons-the-sift-neoforge"),
        "biomesoplenty" => Some("biomes-o-plenty"),
        "sophisticatedbackpacks" => Some("sophisticated-backpacks"),
        "sophisticatedcore" => Some("sophisticated-core"),
        "cristellib" => Some("cristel-lib"),
        "treeharvester" => Some("tree-harvester"),
        "teleport_commands" => Some("teleport-commands"),
        "terrablender" => Some("terrablender"),
        "glitchcore" => Some("glitchcore"),
        "geckolib" => Some("geckolib"),
        "ferritecore" => Some("ferrite-core"),
        "entityculling" => Some("entityculling"),
        "immediatelyfast" => Some("immediatelyfast"),
        "badoptimizations" => Some("badoptimizations"),
        "jei" => Some("jei"),
        "rei" => Some("rei"),
        "emi" => Some("emi"),
        "jade" => Some("jade"),
        "appleskin" => Some("appleskin"),
        "journeymap" => Some("journeymap"),
        "waystones" => Some("waystones"),
        "balm" => Some("balm"),
        "architectury" => Some("architectury-api"),
        "cloth_config" | "cloth-config" => Some("cloth-config"),
        "curios" => Some("curios"),
        "trinkets" => Some("trinkets"),
        "create" => Some("create"),
        _ => None,
    }
}

/// Known GitHub Releases repos for community NeoForge/Fabric ports not hosted on Modrinth
fn known_github_release_repo(mod_id: &str, loader: &ModLoader) -> Option<&'static str> {
    match (mod_id.to_lowercase().as_str(), loader) {
        ("the_sift", ModLoader::Neoforge) => Some("MikiKox1/mielons-the-sift-neoforge-port"),
        _ => None,
    }
}

/// Reads all declared mod IDs from a single `.jar` file (NeoForge/Forge `[[mods]]`, Fabric, and JarJar nested libs)
fn read_jar_declared_mod_ids(jar_path: &std::path::Path) -> HashSet<String> {
    let mut ids = HashSet::new();
    let Ok(file) = File::open(jar_path) else {
        return ids;
    };
    let Ok(mut archive) = ZipArchive::new(file) else {
        return ids;
    };
    for toml_path in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        if let Ok(mut zf) = archive.by_name(toml_path) {
            let mut text = String::new();
            if zf.read_to_string(&mut text).is_ok() {
                parse_toml_declared_mod_ids(&text, &mut ids);
            }
        }
    }
    if let Ok(mut zf) = archive.by_name("fabric.mod.json") {
        let mut text = String::new();
        if zf.read_to_string(&mut text).is_ok() {
            if let Ok(val) = serde_json::from_str::<Value>(&text) {
                if let Some(id) = val.get("id").and_then(|v| v.as_str()) {
                    ids.insert(id.to_lowercase());
                }
            }
        }
    }
    // Check NeoForge/Forge Jar-in-Jar metadata (e.g., xaerolib bundled inside xaeroworldmap/xaerominimap)
    if let Ok(mut zf) = archive.by_name("META-INF/jarjar/metadata.json") {
        let mut text = String::new();
        if zf.read_to_string(&mut text).is_ok() {
            if let Ok(val) = serde_json::from_str::<Value>(&text) {
                if let Some(jars) = val.get("jars").and_then(|v| v.as_array()) {
                    for j in jars {
                        if let Some(artifact) = j
                            .get("identifier")
                            .and_then(|i| i.get("artifact"))
                            .and_then(|a| a.as_str())
                        {
                            let clean = artifact
                                .to_lowercase()
                                .split('-')
                                .next()
                                .unwrap_or("")
                                .to_string();
                            if clean.len() >= 2 {
                                ids.insert(clean);
                            }
                        }
                    }
                }
            }
        }
    }
    ids
}

/// Downloads a matching `.jar` from a public GitHub Releases repository
async fn try_install_from_github_release(
    profile: &Profile,
    mod_id: &str,
    repo: &str,
) -> Option<Vec<String>> {
    let client = reqwest::Client::builder()
        .user_agent("KraftLauncher/0.2")
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;
    let url = format!("https://api.github.com/repos/{}/releases?per_page=25", repo);
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let releases: Vec<Value> = resp.json().await.ok()?;
    let mc_ver = profile.mc_version.trim().to_lowercase();
    let mc_tag = format!("mc{}", mc_ver);

    let mut chosen: Option<(String, String)> = None;
    for rel in &releases {
        let tag = rel
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let Some(assets) = rel.get("assets").and_then(|a| a.as_array()) else {
            continue;
        };
        for asset in assets {
            let name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let lower = name.to_lowercase();
            if !lower.ends_with(".jar")
                || lower.contains("-sources")
                || lower.contains("-javadoc")
                || lower.contains("-dev")
            {
                continue;
            }
            if lower.contains(&mc_tag)
                || lower.contains(&format!("-{}-", mc_ver))
                || tag.contains(&mc_tag)
                || tag.contains(&format!("-{}-", mc_ver))
            {
                if let Some(dl) = asset.get("browser_download_url").and_then(|v| v.as_str()) {
                    chosen = Some((name.to_string(), dl.to_string()));
                    break;
                }
            }
        }
        if chosen.is_some() {
            break;
        }
    }

    let (fname, dl_url) = chosen?;
    let mods_dir = PathBuf::from(&profile.game_dir).join("mods");
    let _ = fs::create_dir_all(&mods_dir);
    let dest = mods_dir.join(&fname);

    let dl_resp = client.get(&dl_url).send().await.ok()?;
    if !dl_resp.status().is_success() {
        return None;
    }
    let bytes = dl_resp.bytes().await.ok()?;
    if bytes.len() < 1024 {
        return None;
    }
    fs::write(&dest, &bytes).ok()?;
    if jar_matches_mod_id(&dest, mod_id) {
        Some(vec![fname])
    } else {
        let _ = fs::remove_file(&dest);
        None
    }
}

fn jar_matches_mod_id(jar_path: &std::path::Path, target_mod_id: &str) -> bool {
    let declared = read_jar_declared_mod_ids(jar_path);
    if declared.is_empty() {
        // Datapack-style mod JAR without mods.toml: fall back to filename check
        let fname = jar_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase()
            .replace(['_', '-', ' '], "");
        let target_c = target_mod_id
            .to_lowercase()
            .strip_prefix("mr_")
            .unwrap_or(target_mod_id)
            .replace(['_', '-', ' '], "");
        return fname.contains(&target_c);
    }
    is_mod_installed(target_mod_id, &declared)
}

fn snapshot_mod_filenames(mods_dir: &std::path::Path) -> HashSet<String> {
    fs::read_dir(mods_dir)
        .ok()
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| e.file_name().to_str().map(|s| s.to_lowercase()))
                .collect()
        })
        .unwrap_or_default()
}

/// Resolves a server `mod_id` to a Modrinth project slug/id (matching `preferred_version` when provided),
/// installs it into `profile`, and strictly verifies that the downloaded `.jar` actually declares `mod_id`
/// (removing only newly added wrong jars!).
async fn try_install_mod_by_id(
    profile: &Profile,
    mod_id: &str,
    preferred_version: Option<&str>,
) -> Option<Vec<String>> {
    let lower = mod_id.to_lowercase();
    let stripped = lower.strip_prefix("mr_").unwrap_or(&lower);
    let mods_dir = PathBuf::from(&profile.game_dir).join("mods");

    let mut direct_candidates: Vec<String> = Vec::new();
    if let Some(alias) = known_modrinth_slug(&lower) {
        direct_candidates.push(alias.to_string());
    }
    direct_candidates.push(lower.clone());
    direct_candidates.push(lower.replace('_', "-"));
    direct_candidates.push(stripped.to_string());
    direct_candidates.push(stripped.replace('_', "-"));

    // 1. Direct slug lookup (alias first, then exact modId variants)
    let mut tried = HashSet::new();
    for slug in &direct_candidates {
        if !tried.insert(slug.clone()) {
            continue;
        }
        let before = snapshot_mod_filenames(&mods_dir);
        if let Ok(files) = modrinth::install_modrinth_mod_versioned(
            &profile.game_dir,
            slug,
            &profile.mc_version,
            &profile.loader,
            false,
            preferred_version,
        )
        .await
        {
            if !files.is_empty() {
                let primary_ok = files
                    .iter()
                    .any(|f| jar_matches_mod_id(&mods_dir.join(f), mod_id));
                if primary_ok {
                    return Some(files);
                }
                // Wrong mod downloaded under that slug — remove only newly added files!
                for f in &files {
                    if !before.contains(&f.to_lowercase()) {
                        let _ = fs::remove_file(mods_dir.join(f));
                    }
                }
            }
        }
    }

    // 2. Smart Modrinth search fallback sorted by downloads DESC + strict JAR modId verification!
    let query = stripped.replace('_', " ");
    if let Ok(mut hits) =
        modrinth::search_modrinth(&query, &profile.mc_version, &profile.loader, 12).await
    {
        let target_compact = stripped.replace(['_', '-', ' '], "");
        // Prefer exact slug/title matches first, then highest downloads (so main mods beat tiny addons!)
        hits.sort_by(|a, b| {
            let score = |h: &crate::models::ModrinthProjectHit| -> (u8, u64) {
                let sc = h.slug.to_lowercase().replace(['_', '-', ' '], "");
                let tc: String = h
                    .title
                    .to_lowercase()
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .collect();
                let exact = if sc == target_compact || tc == target_compact {
                    2
                } else if sc.contains(&target_compact) || tc.contains(&target_compact) {
                    1
                } else {
                    0
                };
                (exact, h.downloads)
            };
            score(b).cmp(&score(a))
        });

        for hit in hits.into_iter().take(4) {
            if !tried.insert(hit.project_id.clone()) {
                continue;
            }
            let before = snapshot_mod_filenames(&mods_dir);
            if let Ok(files) = modrinth::install_modrinth_mod_versioned(
                &profile.game_dir,
                &hit.project_id,
                &profile.mc_version,
                &profile.loader,
                false,
                preferred_version,
            )
            .await
            {
                if !files.is_empty() {
                    let verified = files
                        .iter()
                        .any(|f| jar_matches_mod_id(&mods_dir.join(f), mod_id));
                    if verified {
                        return Some(files);
                    }
                    // Downloaded an addon or unrelated mod (e.g. voicechatprofiles instead of voicechat) — delete newly added files!
                    for f in &files {
                        if !before.contains(&f.to_lowercase()) {
                            let _ = fs::remove_file(mods_dir.join(f));
                        }
                    }
                }
            }
        }
    }

    // 3. Fallback to known public GitHub Releases (community ports not hosted on Modrinth)
    if let Some(repo) = known_github_release_repo(&lower, &profile.loader) {
        if let Some(files) = try_install_from_github_release(profile, mod_id, repo).await {
            return Some(files);
        }
    }

    None
}

/// Scans all installed `.jar` files for required NeoForge/Forge `[[dependencies.*]]` mod IDs
/// that are not yet installed (e.g., when a GitHub-downloaded mod or a Modrinth mod omits a dep).
fn scan_missing_required_dependencies(game_dir: &str) -> Vec<String> {
    let installed = scan_installed_mod_ids(game_dir);
    let mods_dir = PathBuf::from(game_dir).join("mods");
    let Ok(rd) = fs::read_dir(&mods_dir) else {
        return Vec::new();
    };
    let mut needed: Vec<String> = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !fname.to_lowercase().ends_with(".jar") {
            continue;
        }
        let Ok(file) = File::open(&path) else {
            continue;
        };
        let Ok(mut archive) = ZipArchive::new(file) else {
            continue;
        };
        for toml_path in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
            if let Ok(mut zf) = archive.by_name(toml_path) {
                let mut text = String::new();
                if zf.read_to_string(&mut text).is_ok() {
                    let mut in_dep = false;
                    let mut dep_mod_id: Option<String> = None;
                    let mut dep_required = false;
                    let mut dep_server_only = false;

                    let flush = |id: &mut Option<String>,
                                 req: &mut bool,
                                 srv_only: &mut bool,
                                 needed: &mut Vec<String>| {
                        if let Some(mid) = id.take() {
                            if *req
                                && !*srv_only
                                && is_valid_mod_id(&mid)
                                && !is_mod_installed(&mid, &installed)
                                && !needed.contains(&mid)
                            {
                                needed.push(mid);
                            }
                        }
                        *req = false;
                        *srv_only = false;
                    };

                    for line in text.lines() {
                        let trimmed = line.trim();
                        if trimmed.is_empty() || trimmed.starts_with('#') {
                            continue;
                        }
                        if trimmed.starts_with('[') {
                            if in_dep {
                                flush(&mut dep_mod_id, &mut dep_required, &mut dep_server_only, &mut needed);
                            }
                            in_dep = trimmed.starts_with("[[dependencies");
                            continue;
                        }
                        if !in_dep {
                            continue;
                        }
                        if let Some((k, v)) = trimmed.split_once('=') {
                            let key = k.trim();
                            let val = v
                                .split('#')
                                .next()
                                .unwrap_or("")
                                .trim()
                                .trim_matches('"')
                                .trim_matches('\'');
                            match key {
                                "modId" => dep_mod_id = Some(val.to_lowercase()),
                                "type" => {
                                    if val.eq_ignore_ascii_case("required") {
                                        dep_required = true;
                                    }
                                }
                                "mandatory" => {
                                    if val.eq_ignore_ascii_case("true") {
                                        dep_required = true;
                                    }
                                }
                                "side" => {
                                    if val.eq_ignore_ascii_case("server") {
                                        dep_server_only = true;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    if in_dep {
                        flush(&mut dep_mod_id, &mut dep_required, &mut dep_server_only, &mut needed);
                    }
                }
            }
        }
    }
    needed
}

/// Queries the Minecraft server and automatically downloads all missing mods from Modrinth
pub async fn sync_mods_from_server(
    app: &AppHandle,
    profile: &Profile,
    raw_address: &str,
) -> Result<ServerModSyncOutcome, String> {
    let _ = app.emit(
        "launch-progress",
        LaunchProgressEvent {
            stage: "server-query".into(),
            message: format!("Опрос сервера {}...", raw_address.trim()),
            current: 0,
            total: 100,
            percent: 5.0,
        },
    );

    let info = query_minecraft_server(profile, raw_address).await?;
    if !info.online {
        return Err(info
            .note
            .unwrap_or_else(|| "Сервер сейчас оффлайн — невозможно получить список модов.".into()));
    }

    let has_xaero_map = info.mods.iter().any(|m| {
        let l = m.mod_id.to_lowercase();
        l == "xaerominimap" || l == "xaeroworldmap"
    });
    let mut already_present = Vec::new();
    let mut missing: Vec<(String, Option<String>)> = Vec::new();
    for m in &info.mods {
        if m.installed {
            already_present.push(m.mod_id.clone());
        } else if m.mod_id.eq_ignore_ascii_case("xaerolib") && has_xaero_map {
            // xaerolib is bundled via Jar-in-Jar inside xaerominimap / xaeroworldmap
            continue;
        } else {
            missing.push((m.mod_id.clone(), m.version.clone()));
        }
    }

    let total = missing.len() as u64;
    let mut installed = Vec::new();
    let mut not_found = Vec::new();

    for (idx, (mod_id, req_ver)) in missing.iter().enumerate() {
        let label = match req_ver.as_deref().filter(|v| modrinth::is_semantic_version(v)) {
            Some(v) => format!("{} ({})", mod_id, v),
            None => mod_id.clone(),
        };
        let _ = app.emit(
            "launch-progress",
            LaunchProgressEvent {
                stage: "server-query".into(),
                message: format!(
                    "Скачивание мода с сервера: {} ({}/{})",
                    label,
                    idx + 1,
                    total
                ),
                current: idx as u64,
                total,
                percent: if total > 0 {
                    10.0 + ((idx as f32 / total as f32) * 85.0)
                } else {
                    100.0
                },
            },
        );

        let detailed = scan_installed_mods_detailed(&profile.game_dir);
        if is_mod_version_satisfied(mod_id, req_ver.as_deref(), &detailed) {
            already_present.push(mod_id.clone());
            continue;
        }

        // Remember any existing mismatched-version JARs for this mod_id so we cleanly replace them!
        let old_mismatched_jars: Vec<PathBuf> = find_installed_entries(mod_id, &detailed)
            .into_iter()
            .map(|e| e.path.clone())
            .collect();

        if let Some(files) = try_install_mod_by_id(profile, mod_id, req_ver.as_deref()).await {
            let new_names: HashSet<String> = files.iter().map(|f| f.to_lowercase()).collect();
            for old_path in old_mismatched_jars {
                let old_name = old_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if !new_names.contains(&old_name) {
                    let _ = fs::remove_file(&old_path);
                }
            }
            for f in files {
                if !installed.contains(&f) {
                    installed.push(f);
                }
            }
        } else {
            not_found.push(mod_id.clone());
        }
    }

    // Final safety pass: verify every installed JAR's required `[[dependencies.*]]` are present!
    for _ in 0..2 {
        let missing_deps = scan_missing_required_dependencies(&profile.game_dir);
        if missing_deps.is_empty() {
            break;
        }
        let mut installed_any = false;
        for dep_id in missing_deps {
            let _ = app.emit(
                "launch-progress",
                LaunchProgressEvent {
                    stage: "server-query".into(),
                    message: format!("Установка обязательной зависимости: {}...", dep_id),
                    current: total,
                    total,
                    percent: 96.0,
                },
            );
            let pinned_dep_ver = info
                .mods
                .iter()
                .find(|m| m.mod_id.eq_ignore_ascii_case(&dep_id))
                .and_then(|m| m.version.as_deref());
            if let Some(files) = try_install_mod_by_id(profile, &dep_id, pinned_dep_ver).await {
                installed_any = true;
                for f in files {
                    if !installed.contains(&f) {
                        installed.push(f);
                    }
                }
            }
        }
        if !installed_any {
            break;
        }
    }

    let _ = app.emit(
        "launch-progress",
        LaunchProgressEvent {
            stage: "server-query".into(),
            message: "Проверка модов сервера завершена".into(),
            current: total,
            total,
            percent: 100.0,
        },
    );

    Ok(ServerModSyncOutcome {
        installed,
        already_present,
        not_found,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_nbt_str_field(out: &mut Vec<u8>, name: &str, val: &str) {
        out.push(8); // TAG_String
        out.extend_from_slice(&(name.len() as u16).to_be_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&(val.len() as u16).to_be_bytes());
        out.extend_from_slice(val.as_bytes());
    }

    #[test]
    fn test_parse_toml_ignores_dependencies() {
        let toml = r#"
[[mods]]
modId="xaeroworldmap"
version="1.47.3"

[[dependencies.xaeroworldmap]]
modId="xaerominimap"
type="optional"
"#;
        let mut ids = HashSet::new();
        parse_toml_declared_mod_ids(toml, &mut ids);
        assert!(ids.contains("xaeroworldmap"));
        assert!(!ids.contains("xaerominimap"));
    }

    #[test]
    fn test_neoforge_setup_failed_version_and_flow_learning() {
        // Synthesize ModdedNetworkSetupFailedPayload with 2 entries:
        // 1. glitchcore:sync_config -> version.mismatch with [client="1", server="glitchcore"]
        // 2. sophisticatedbackpacks:open -> flow.client.missing with ["CLIENTBOUND"]
        let mut pl = Vec::new();
        write_varint(2, &mut pl);

        // Entry 1: wrapped in failure.mod
        write_mc_string("glitchcore:sync_config", &mut pl);
        pl.push(10); // root compound
        write_nbt_str_field(&mut pl, "translate", "neoforge.network.negotiation.failure.mod");
        pl.push(9); // TAG_List "with" of Compound
        pl.extend_from_slice(&4u16.to_be_bytes());
        pl.extend_from_slice(b"with");
        pl.push(10); // elem type Compound
        pl.extend_from_slice(&2i32.to_be_bytes());
        // with[0]: {"text": "GlitchCore"}
        write_nbt_str_field(&mut pl, "text", "GlitchCore");
        pl.push(0);
        // with[1]: {"translate": "neoforge.network.negotiation.failure.version.mismatch", "with": ["1", "glitchcore"]}
        write_nbt_str_field(&mut pl, "translate", "neoforge.network.negotiation.failure.version.mismatch");
        pl.push(9);
        pl.extend_from_slice(&4u16.to_be_bytes());
        pl.extend_from_slice(b"with");
        pl.push(8); // elem type String
        pl.extend_from_slice(&2i32.to_be_bytes());
        pl.extend_from_slice(&1u16.to_be_bytes());
        pl.extend_from_slice(b"1");
        pl.extend_from_slice(&10u16.to_be_bytes());
        pl.extend_from_slice(b"glitchcore");
        pl.push(0); // end with[1]
        pl.push(0); // end root compound

        // Entry 2: direct flow.client.missing
        write_mc_string("sophisticatedbackpacks:open", &mut pl);
        pl.push(10);
        write_nbt_str_field(&mut pl, "translate", "neoforge.network.negotiation.failure.flow.client.missing");
        pl.push(9);
        pl.extend_from_slice(&4u16.to_be_bytes());
        pl.extend_from_slice(b"with");
        pl.push(8);
        pl.extend_from_slice(&1i32.to_be_bytes());
        pl.extend_from_slice(&11u16.to_be_bytes());
        pl.extend_from_slice(b"CLIENTBOUND");
        pl.push(0);

        let mut found = BTreeMap::new();
        let mut channels = BTreeMap::new();
        channels.insert(
            "glitchcore:sync_config".into(),
            NeoForgeQueryComp { version: "1".into(), flow: None },
        );
        let changed = parse_neoforge_setup_failed(&pl, &mut found, &mut channels);
        assert!(changed);
        assert!(found.contains_key("glitchcore"));
        assert!(found.contains_key("sophisticatedbackpacks"));
        assert_eq!(channels["glitchcore:sync_config"].version, "glitchcore");
        assert_eq!(channels["sophisticatedbackpacks:open"].flow, Some(1));
    }

    #[test]
    fn test_semantic_version_matching_and_pinning() {
        assert!(modrinth::version_matches_target("26.3-3.26.32.2314", "3.26.32"));
        assert!(!modrinth::version_matches_target("26.3-3.26.34.2320", "3.26.32"));
        assert!(modrinth::version_matches_target("26.3-1.5.55.2556", "1.5.55"));
        assert!(!modrinth::version_matches_target("26.3-1.5.56.2573", "1.5.55"));
        assert!(!modrinth::version_matches_target("26.3-1.5.55.2556", "1.5.5"));
        assert!(!modrinth::is_semantic_version("1"));
        assert!(!modrinth::is_semantic_version("glitchcore"));
        assert!(modrinth::is_semantic_version("3.26.32"));
    }
}
