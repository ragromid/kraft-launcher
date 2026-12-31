use crate::config;
use crate::models::{
    ExportManifestResult, LaunchProgressEvent, Profile, ServerSyncEntry, ServerSyncManifest,
    SyncCheckResult, SyncDiffItem, SyncHostStatus,
};
use crate::modrinth;
use futures_util::stream::{self, StreamExt};
use serde_json::{json, Value};
use sha2::{Digest, Sha256, Sha512};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::net::{IpAddr, ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

struct HashCacheEntry {
    len: u64,
    mtime_secs: u64,
    sha256: String,
}

struct ActiveSyncHost {
    profile_id: String,
    port: u16,
    urls: Vec<String>,
    served_requests: Arc<AtomicU64>,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

#[derive(Default)]
pub struct SyncHostState {
    inner: Mutex<Option<ActiveSyncHost>>,
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("KraftLauncher/0.2")
        .build()
        .map_err(|e| e.to_string())
}

fn compute_sha256_and_sha512(path: &Path) -> Result<(String, String), String> {
    let mut f = File::open(path).map_err(|e| format!("Не удалось открыть {}: {}", path.display(), e))?;
    let mut h256 = Sha256::new();
    let mut h512 = Sha512::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h256.update(&buf[..n]);
        h512.update(&buf[..n]);
    }
    Ok((hex::encode(h256.finalize()), hex::encode(h512.finalize())))
}

fn compute_sha256_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

fn compute_sha256_cached(
    path: &Path,
    cache: &Arc<Mutex<HashMap<PathBuf, HashCacheEntry>>>,
) -> Result<(String, u64), String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    let len = meta.len();
    let mtime_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if let Ok(guard) = cache.lock() {
        if let Some(entry) = guard.get(path) {
            if entry.len == len && entry.mtime_secs == mtime_secs {
                return Ok((entry.sha256.clone(), len));
            }
        }
    }

    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    io::copy(&mut f, &mut h).map_err(|e| e.to_string())?;
    let sha256 = hex::encode(h.finalize());

    if let Ok(mut guard) = cache.lock() {
        guard.insert(
            path.to_path_buf(),
            HashCacheEntry {
                len,
                mtime_secs,
                sha256: sha256.clone(),
            },
        );
    }

    Ok((sha256, len))
}

/// Discovers usable local/VPN IPv4 addresses (LAN, Radmin VPN, ZeroTier, Tailscale, Hamachi)
fn discover_host_ips() -> Vec<String> {
    let mut ips: Vec<String> = Vec::new();

    // Primary outbound route IP via UDP socket (does not send packets)
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                let ip = addr.ip().to_string();
                if !ip.starts_with("127.") && !ips.contains(&ip) {
                    ips.push(ip);
                }
            }
        }
    }

    // Enumerate additional local IPv4 addresses natively via OS hostname resolution (no PowerShell!)
    if let Ok(hostname) = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")) {
        if let Ok(addrs) = (hostname.as_str(), 0u16).to_socket_addrs() {
            for sock_addr in addrs {
                if let IpAddr::V4(v4) = sock_addr.ip() {
                    let ip = v4.to_string();
                    if !v4.is_loopback() && !v4.is_link_local() && !ips.contains(&ip) {
                        ips.push(ip);
                    }
                }
            }
        }
    }

    if ips.is_empty() {
        ips.push("127.0.0.1".into());
    }
    ips
}

fn build_live_manifest(
    profile: &Profile,
    base_url: &str,
    cache: &Arc<Mutex<HashMap<PathBuf, HashCacheEntry>>>,
) -> Result<ServerSyncManifest, String> {
    let mods_dir = PathBuf::from(&profile.game_dir).join("mods");
    fs::create_dir_all(&mods_dir).map_err(|e| e.to_string())?;

    let mut entries = Vec::new();
    let rd = fs::read_dir(&mods_dir).map_err(|e| e.to_string())?;
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !name.to_lowercase().ends_with(".jar") {
            continue;
        }
        let (sha256, size_bytes) = compute_sha256_cached(&path, cache)?;
        let encoded = urlencoding::encode(name);
        entries.push(ServerSyncEntry {
            filename: name.to_string(),
            url: Some(format!("{}/mods/{}", base_url.trim_end_matches('/'), encoded)),
            sha256,
            size_bytes: Some(size_bytes),
            required: true,
        });
    }

    entries.sort_by(|a, b| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()));

    Ok(ServerSyncManifest {
        name: profile.name.clone(),
        mc_version: profile.mc_version.clone(),
        loader: profile.loader.clone(),
        loader_version: profile.loader_version.clone(),
        server_address: profile.server_address.clone(),
        mods: entries,
    })
}

async fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes()).await;
    let _ = stream.write_all(body).await;
    let _ = stream.flush().await;
}

async fn handle_sync_http_connection(
    mut stream: TcpStream,
    profile_id: String,
    port: u16,
    served_requests: Arc<AtomicU64>,
    cache: Arc<Mutex<HashMap<PathBuf, HashCacheEntry>>>,
) {
    // Read HTTP headers (up to 16 KB) cleanly before inspecting method / Content-Length
    let mut raw_buf: Vec<u8> = Vec::with_capacity(8192);
    let mut tmp = [0u8; 4096];
    let mut header_end: Option<usize> = None;
    while raw_buf.len() < 16384 {
        match stream.read(&mut tmp).await {
            Ok(0) => break,
            Ok(n) => {
                raw_buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = raw_buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = Some(pos + 4);
                    break;
                }
            }
            Err(_) => return,
        }
    }
    let Some(hdr_end) = header_end else {
        return;
    };

    let req_text = String::from_utf8_lossy(&raw_buf[..hdr_end]);
    let mut lines = req_text.lines();
    let Some(request_line) = lines.next() else {
        return;
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("/");

    let mut host_header: Option<String> = None;
    let mut content_length: usize = 0;
    for line in lines {
        if line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("host") {
                host_header = Some(v.trim().to_string());
            } else if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }

    let path_only = raw_target.split('?').next().unwrap_or("/");

    // === SHARED SKIN HUB ENDPOINTS (CustomSkinLoader CustomSkinAPI + Upload) ===
    if method == "POST" {
        if let Some(raw_user) = path_only.strip_prefix("/skins/") {
            let username = urlencoding::decode(raw_user)
                .map(|s| s.into_owned())
                .unwrap_or_default()
                .trim()
                .to_lowercase();
            if username.len() < 3
                || username.len() > 24
                || !username
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                write_http_response(&mut stream, "400 Bad Request", "text/plain", b"Invalid username").await;
                return;
            }
            if content_length == 0 || content_length > 2 * 1024 * 1024 {
                write_http_response(&mut stream, "413 Payload Too Large", "text/plain", b"Invalid size").await;
                return;
            }
            let mut body = raw_buf[hdr_end..].to_vec();
            while body.len() < content_length {
                let remain = (content_length - body.len()).min(65536);
                let mut chunk = vec![0u8; remain];
                match stream.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(r) => body.extend_from_slice(&chunk[..r]),
                }
            }
            body.truncate(content_length);
            if body.len() < 8 || &body[0..8] != b"\x89PNG\r\n\x1a\n" {
                write_http_response(&mut stream, "400 Bad Request", "text/plain", b"PNG required").await;
                return;
            }
            let shared_dir = config::shared_skins_root();
            if fs::create_dir_all(&shared_dir).is_ok() {
                let _ = fs::write(shared_dir.join(format!("{}.png", username)), &body);
                served_requests.fetch_add(1, Ordering::Relaxed);
                write_http_response(&mut stream, "200 OK", "text/plain", b"OK").await;
                return;
            }
            write_http_response(&mut stream, "500 Internal Server Error", "text/plain", b"Write error").await;
            return;
        }
        write_http_response(&mut stream, "404 Not Found", "text/plain", b"Not Found").await;
        return;
    }

    if method != "GET" && method != "HEAD" {
        write_http_response(&mut stream, "405 Method Not Allowed", "text/plain", b"Method Not Allowed").await;
        return;
    }

    // Serve CustomSkinAPI texture by hash: GET /skins/textures/<sha256>
    if let Some(hash_req) = path_only.strip_prefix("/skins/textures/") {
        let clean_hash = hash_req.trim().trim_end_matches(".png").to_lowercase();
        let shared_dir = config::shared_skins_root();
        if let Ok(rd) = fs::read_dir(&shared_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_file() {
                    if let Ok(bytes) = fs::read(&p) {
                        if compute_sha256_bytes(&bytes).eq_ignore_ascii_case(&clean_hash) {
                            served_requests.fetch_add(1, Ordering::Relaxed);
                            write_http_response(&mut stream, "200 OK", "image/png", &bytes).await;
                            return;
                        }
                    }
                }
            }
        }
        write_http_response(&mut stream, "404 Not Found", "text/plain", b"Texture not found").await;
        return;
    }

    // Serve CustomSkinAPI profile JSON: GET /skins/<username>.json
    if let Some(rest) = path_only.strip_prefix("/skins/") {
        if let Some(raw_user) = rest.strip_suffix(".json") {
            let username = urlencoding::decode(raw_user)
                .map(|s| s.into_owned())
                .unwrap_or_default()
                .trim()
                .to_lowercase();
            let skin_file = config::shared_skins_root().join(format!("{}.png", username));
            if skin_file.is_file() {
                if let Ok(bytes) = fs::read(&skin_file) {
                    let hash = compute_sha256_bytes(&bytes);
                    let profile_json = json!({
                        "username": username,
                        "skins": {
                            "default": hash
                        }
                    });
                    if let Ok(jbytes) = serde_json::to_vec(&profile_json) {
                        served_requests.fetch_add(1, Ordering::Relaxed);
                        write_http_response(
                            &mut stream,
                            "200 OK",
                            "application/json; charset=utf-8",
                            &jbytes,
                        )
                        .await;
                        return;
                    }
                }
            }
            write_http_response(&mut stream, "404 Not Found", "text/plain", b"Skin not found").await;
            return;
        }
        if let Some(raw_user) = rest.strip_suffix(".png") {
            let username = urlencoding::decode(raw_user)
                .map(|s| s.into_owned())
                .unwrap_or_default()
                .trim()
                .to_lowercase();
            let skin_file = config::shared_skins_root().join(format!("{}.png", username));
            if skin_file.is_file() {
                if let Ok(bytes) = fs::read(&skin_file) {
                    served_requests.fetch_add(1, Ordering::Relaxed);
                    write_http_response(&mut stream, "200 OK", "image/png", &bytes).await;
                    return;
                }
            }
            write_http_response(&mut stream, "404 Not Found", "text/plain", b"Skin not found").await;
            return;
        }
    }

    let cfg = match config::load_config() {
        Ok(c) => c,
        Err(e) => {
            write_http_response(&mut stream, "500 Internal Server Error", "text/plain", e.as_bytes()).await;
            return;
        }
    };
    let Some(profile) = cfg.profiles.into_iter().find(|p| p.id == profile_id) else {
        write_http_response(&mut stream, "404 Not Found", "text/plain", b"Profile not found").await;
        return;
    };

    served_requests.fetch_add(1, Ordering::Relaxed);

    if path_only == "/" || path_only == "/manifest.json" {
        let host = host_header.unwrap_or_else(|| format!("127.0.0.1:{}", port));
        let base_url = format!("http://{}", host);
        match build_live_manifest(&profile, &base_url, &cache) {
            Ok(manifest) => match serde_json::to_vec_pretty(&manifest) {
                Ok(bytes) => {
                    if method == "HEAD" {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                            bytes.len()
                        );
                        let _ = stream.write_all(header.as_bytes()).await;
                    } else {
                        write_http_response(
                            &mut stream,
                            "200 OK",
                            "application/json; charset=utf-8",
                            &bytes,
                        )
                        .await;
                    }
                }
                Err(e) => {
                    write_http_response(&mut stream, "500 Internal Server Error", "text/plain", e.to_string().as_bytes()).await;
                }
            },
            Err(e) => {
                write_http_response(&mut stream, "500 Internal Server Error", "text/plain", e.as_bytes()).await;
            }
        }
        return;
    }

    if let Some(encoded_name) = path_only.strip_prefix("/mods/") {
        let decoded = match urlencoding::decode(encoded_name) {
            Ok(s) => s.into_owned(),
            Err(_) => {
                write_http_response(&mut stream, "400 Bad Request", "text/plain", b"Invalid filename").await;
                return;
            }
        };

        // Strict path traversal guard: only bare .jar filenames allowed
        if decoded.is_empty()
            || decoded.contains('/')
            || decoded.contains('\\')
            || decoded.contains("..")
            || !decoded.to_lowercase().ends_with(".jar")
        {
            write_http_response(&mut stream, "403 Forbidden", "text/plain", b"Forbidden").await;
            return;
        }

        let mod_path = PathBuf::from(&profile.game_dir).join("mods").join(&decoded);
        if !mod_path.is_file() {
            write_http_response(&mut stream, "404 Not Found", "text/plain", b"Mod not found").await;
            return;
        }

        match tokio::fs::metadata(&mod_path).await {
            Ok(meta) => {
                let len = meta.len();
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/java-archive\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                    len
                );
                if stream.write_all(header.as_bytes()).await.is_err() {
                    return;
                }
                if method == "HEAD" {
                    let _ = stream.flush().await;
                    return;
                }
                if let Ok(mut file) = tokio::fs::File::open(&mod_path).await {
                    let mut chunk = vec![0u8; 65536];
                    loop {
                        match file.read(&mut chunk).await {
                            Ok(0) => break,
                            Ok(r) => {
                                if stream.write_all(&chunk[..r]).await.is_err() {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    let _ = stream.flush().await;
                }
            }
            Err(_) => {
                write_http_response(&mut stream, "404 Not Found", "text/plain", b"Mod not found").await;
            }
        }
        return;
    }

    write_http_response(&mut stream, "404 Not Found", "text/plain", b"Not Found").await;
}

pub async fn start_sync_host(
    state: &SyncHostState,
    profile_id: String,
    port: u16,
) -> Result<SyncHostStatus, String> {
    // Stop existing server if already running
    stop_sync_host(state)?;

    let cfg = config::load_config()?;
    let profile = cfg
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or_else(|| "Профиль не найден".to_string())?;

    let listener = TcpListener::bind(("0.0.0.0", port))
        .await
        .map_err(|e| format!("Не удалось занять порт {}: {}", port, e))?;

    let ips = discover_host_ips();
    let urls: Vec<String> = ips
        .into_iter()
        .map(|ip| format!("http://{}:{}/manifest.json", ip, port))
        .collect();

    let served_requests = Arc::new(AtomicU64::new(0));
    let served_clone = served_requests.clone();
    let cache: Arc<Mutex<HashMap<PathBuf, HashCacheEntry>>> = Arc::new(Mutex::new(HashMap::new()));
    let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
    let pid_clone = profile_id.clone();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut shutdown_rx => {
                    break;
                }
                accept_res = listener.accept() => {
                    if let Ok((stream, _addr)) = accept_res {
                        let pid = pid_clone.clone();
                        let sr = served_clone.clone();
                        let c = cache.clone();
                        tokio::spawn(async move {
                            handle_sync_http_connection(stream, pid, port, sr, c).await;
                        });
                    }
                }
            }
        }
    });

    let active_mods = modrinth::list_installed_mods(&profile.game_dir, false)
        .map(|list| list.into_iter().filter(|m| m.enabled).count())
        .unwrap_or(0);

    {
        let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
        *guard = Some(ActiveSyncHost {
            profile_id: profile_id.clone(),
            port,
            urls: urls.clone(),
            served_requests,
            shutdown_tx: Some(shutdown_tx),
        });
    }

    Ok(SyncHostStatus {
        running: true,
        profile_id: Some(profile_id),
        profile_name: Some(profile.name),
        port,
        urls,
        active_mods,
        served_requests: 0,
    })
}

pub fn stop_sync_host(state: &SyncHostState) -> Result<SyncHostStatus, String> {
    let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
    if let Some(mut host) = guard.take() {
        if let Some(tx) = host.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
    Ok(SyncHostStatus {
        running: false,
        profile_id: None,
        profile_name: None,
        port: 25580,
        urls: Vec::new(),
        active_mods: 0,
        served_requests: 0,
    })
}

pub fn get_sync_host_status(state: &SyncHostState) -> Result<SyncHostStatus, String> {
    let guard = state.inner.lock().map_err(|e| e.to_string())?;
    let Some(ref host) = *guard else {
        return Ok(SyncHostStatus {
            running: false,
            profile_id: None,
            profile_name: None,
            port: 25580,
            urls: Vec::new(),
            active_mods: 0,
            served_requests: 0,
        });
    };

    let cfg = config::load_config().ok();
    let profile = cfg
        .as_ref()
        .and_then(|c| c.profiles.iter().find(|p| p.id == host.profile_id));
    let active_mods = profile
        .and_then(|p| modrinth::list_installed_mods(&p.game_dir, false).ok())
        .map(|list| list.into_iter().filter(|m| m.enabled).count())
        .unwrap_or(0);

    Ok(SyncHostStatus {
        running: true,
        profile_id: Some(host.profile_id.clone()),
        profile_name: profile.map(|p| p.name.clone()),
        port: host.port,
        urls: host.urls.clone(),
        active_mods,
        served_requests: host.served_requests.load(Ordering::Relaxed),
    })
}

pub async fn fetch_manifest(source: &str) -> Result<ServerSyncManifest, String> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err("URL или путь к манифесту сервера не указан".into());
    }
    let raw = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let client = http_client()?;
        let resp = client
            .get(trimmed)
            .send()
            .await
            .map_err(|e| format!("Ошибка загрузки манифеста: {}", e))?;
        if !resp.status().is_success() {
            return Err(format!(
                "Сервер вернул HTTP {} при загрузке манифеста",
                resp.status()
            ));
        }
        resp.text().await.map_err(|e| e.to_string())?
    } else {
        fs::read_to_string(trimmed)
            .map_err(|e| format!("Не удалось прочитать файл манифеста: {}", e))?
    };

    serde_json::from_str::<ServerSyncManifest>(&raw)
        .map_err(|e| format!("Некорректный формат JSON манифеста: {}", e))
}

pub async fn check_server_sync(
    profile: &Profile,
    manifest_source: &str,
) -> Result<SyncCheckResult, String> {
    let manifest = fetch_manifest(manifest_source).await?;
    let installed = modrinth::list_installed_mods(&profile.game_dir, true)?;

    let mut installed_map: HashMap<String, (String, bool)> = HashMap::new();
    for m in &installed {
        if m.enabled {
            installed_map.insert(
                m.filename.to_lowercase(),
                (m.sha256.clone().unwrap_or_default(), true),
            );
        }
    }

    let mut items = Vec::new();
    let mut manifest_names = HashSet::new();
    let mut matched = 0usize;
    let mut missing = 0usize;
    let mut outdated = 0usize;
    let mut extra = 0usize;

    for entry in &manifest.mods {
        let key = entry.filename.to_lowercase();
        manifest_names.insert(key.clone());
        match installed_map.get(&key) {
            None => {
                missing += 1;
                items.push(SyncDiffItem {
                    filename: entry.filename.clone(),
                    status: "missing".into(),
                    url: entry.url.clone(),
                    sha256: Some(entry.sha256.clone()),
                });
            }
            Some((local_hash, _)) => {
                if !entry.sha256.is_empty() && !local_hash.eq_ignore_ascii_case(&entry.sha256) {
                    outdated += 1;
                    items.push(SyncDiffItem {
                        filename: entry.filename.clone(),
                        status: "outdated".into(),
                        url: entry.url.clone(),
                        sha256: Some(entry.sha256.clone()),
                    });
                } else {
                    matched += 1;
                    items.push(SyncDiffItem {
                        filename: entry.filename.clone(),
                        status: "matched".into(),
                        url: entry.url.clone(),
                        sha256: Some(entry.sha256.clone()),
                    });
                }
            }
        }
    }

    for m in &installed {
        if m.enabled && !manifest_names.contains(&m.filename.to_lowercase()) {
            extra += 1;
            items.push(SyncDiffItem {
                filename: m.filename.clone(),
                status: "extra".into(),
                url: None,
                sha256: m.sha256.clone(),
            });
        }
    }

    Ok(SyncCheckResult {
        manifest,
        items,
        missing_count: missing,
        outdated_count: outdated,
        extra_count: extra,
        matched_count: matched,
    })
}

pub async fn apply_server_sync(
    app: &AppHandle,
    profile: &Profile,
    manifest_source: &str,
    disable_extra: bool,
) -> Result<String, String> {
    let diff = check_server_sync(profile, manifest_source).await?;
    let mods_dir = PathBuf::from(&profile.game_dir).join("mods");
    fs::create_dir_all(&mods_dir).map_err(|e| e.to_string())?;

    let to_download: Vec<SyncDiffItem> = diff
        .items
        .iter()
        .filter(|i| i.status == "missing" || i.status == "outdated")
        .cloned()
        .collect();

    let total = to_download.len() as u64;
    let client = http_client()?;
    let mut reenabled_count = 0usize;
    let mut disabled_count = 0usize;
    let mut net_downloads: Vec<SyncDiffItem> = Vec::new();

    for item in to_download {
        // Safety guard against malicious filenames in remote manifests
        if item.filename.contains('/')
            || item.filename.contains('\\')
            || item.filename.contains("..")
        {
            return Err(format!("Небезопасное имя файла в манифесте: {}", item.filename));
        }

        let target_path = mods_dir.join(&item.filename);
        let disabled_copy = mods_dir.join(format!("{}.disabled", item.filename));

        // If the exact mod was previously disabled and matches SHA-256, re-enable it instantly!
        if item.status == "missing" && disabled_copy.is_file() {
            if let Ok(bytes) = fs::read(&disabled_copy) {
                let actual = compute_sha256_bytes(&bytes);
                let expected = item.sha256.as_deref().unwrap_or("");
                if expected.is_empty() || actual.eq_ignore_ascii_case(expected) {
                    fs::rename(&disabled_copy, &target_path).map_err(|e| e.to_string())?;
                    reenabled_count += 1;
                    continue;
                }
            }
        }
        net_downloads.push(item);
    }

    // Download missing/updated mods concurrently (6 parallel streams -> 4-6x faster sync!)
    let done_counter = Arc::new(AtomicU64::new(reenabled_count as u64));
    let download_results: Vec<Result<(), String>> = stream::iter(net_downloads)
        .map(|item| {
            let client = client.clone();
            let mods_dir = mods_dir.clone();
            let app = app.clone();
            let done_counter = done_counter.clone();
            async move {
                let Some(ref url) = item.url else {
                    return Err(format!(
                        "В манифесте не указан URL для скачивания {}",
                        item.filename
                    ));
                };
                let resp = client
                    .get(url)
                    .send()
                    .await
                    .map_err(|e| format!("Ошибка загрузки {}: {}", item.filename, e))?;
                if !resp.status().is_success() {
                    return Err(format!(
                        "HTTP {} при загрузке {}",
                        resp.status(),
                        item.filename
                    ));
                }
                let bytes = resp.bytes().await.map_err(|e| e.to_string())?;

                if let Some(ref expected) = item.sha256 {
                    if !expected.is_empty() {
                        let actual = compute_sha256_bytes(&bytes);
                        if !actual.eq_ignore_ascii_case(expected) {
                            return Err(format!(
                                "Ошибка контрольной суммы SHA-256 для {}",
                                item.filename
                            ));
                        }
                    }
                }

                let target_path = mods_dir.join(&item.filename);
                let disabled_copy = mods_dir.join(format!("{}.disabled", item.filename));
                let tmp_path = mods_dir.join(format!("{}.krafttmp", item.filename));
                fs::write(&tmp_path, &bytes).map_err(|e| e.to_string())?;
                if target_path.exists() {
                    let _ = fs::remove_file(&target_path);
                }
                fs::rename(&tmp_path, &target_path).map_err(|e| e.to_string())?;
                if disabled_copy.exists() {
                    let _ = fs::remove_file(&disabled_copy);
                }

                let cur = done_counter.fetch_add(1, Ordering::Relaxed) + 1;
                let _ = app.emit(
                    "launch-progress",
                    LaunchProgressEvent {
                        stage: "sync".into(),
                        message: format!("Синхронизация ({}/{}): {}", cur, total, item.filename),
                        current: cur,
                        total,
                        percent: if total > 0 {
                            (cur as f32 / total as f32) * 100.0
                        } else {
                            100.0
                        },
                    },
                );
                Ok(())
            }
        })
        .buffer_unordered(6)
        .collect()
        .await;

    let mut downloaded_count = 0usize;
    for res in download_results {
        res?;
        downloaded_count += 1;
    }

    if disable_extra {
        for item in diff.items.iter().filter(|i| i.status == "extra") {
            let p = mods_dir.join(&item.filename);
            if p.exists() {
                let disabled_path = mods_dir.join(format!("{}.disabled", item.filename));
                if disabled_path.exists() {
                    let _ = fs::remove_file(&disabled_path);
                }
                let _ = fs::rename(&p, &disabled_path);
                disabled_count += 1;
            }
        }
    }

    let _ = app.emit(
        "launch-progress",
        LaunchProgressEvent {
            stage: "sync".into(),
            message: "Синхронизация модов сервера завершена".into(),
            current: total,
            total,
            percent: 100.0,
        },
    );

    if reenabled_count > 0 {
        Ok(format!(
            "Готово: скачано {}, включено обратно {}, отключено лишних {}",
            downloaded_count, reenabled_count, disabled_count
        ))
    } else {
        Ok(format!(
            "Готово: скачано {}, отключено лишних {}",
            downloaded_count, disabled_count
        ))
    }
}

/// Generates `<profile>/server-sync-manifest.json` and auto-resolves direct Modrinth CDN URLs via bulk SHA-512 lookup
pub async fn export_server_manifest(profile: &Profile) -> Result<ExportManifestResult, String> {
    let mods_dir = PathBuf::from(&profile.game_dir).join("mods");
    fs::create_dir_all(&mods_dir).map_err(|e| e.to_string())?;

    let mut local_mods: Vec<(String, u64, String, String)> = Vec::new();
    let rd = fs::read_dir(&mods_dir).map_err(|e| e.to_string())?;
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !name.to_lowercase().ends_with(".jar") {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let (sha256, sha512) = compute_sha256_and_sha512(&path)?;
        local_mods.push((name.to_string(), size, sha256, sha512));
    }
    local_mods.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));

    // Bulk resolve Modrinth download URLs by SHA-512 hash
    let mut sha512_to_url: HashMap<String, String> = HashMap::new();
    if !local_mods.is_empty() {
        let hashes: Vec<String> = local_mods.iter().map(|m| m.3.clone()).collect();
        if let Ok(client) = http_client() {
            let body = json!({
                "hashes": hashes,
                "algorithm": "sha512"
            });
            if let Ok(resp) = client
                .post("https://api.modrinth.com/v2/version_files")
                .json(&body)
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(map) = resp.json::<HashMap<String, Value>>().await {
                        for (hash, version_val) in map {
                            if let Some(files) =
                                version_val.get("files").and_then(|f| f.as_array())
                            {
                                // Match exact file hash first, fallback to primary file
                                let matched_url = files
                                    .iter()
                                    .find(|f| {
                                        f.get("hashes")
                                            .and_then(|h| h.get("sha512"))
                                            .and_then(|s| s.as_str())
                                            .map(|s| s.eq_ignore_ascii_case(&hash))
                                            .unwrap_or(false)
                                    })
                                    .or_else(|| {
                                        files.iter().find(|f| {
                                            f.get("primary")
                                                .and_then(|b| b.as_bool())
                                                .unwrap_or(false)
                                        })
                                    })
                                    .or_else(|| files.first())
                                    .and_then(|f| f.get("url"))
                                    .and_then(|u| u.as_str());

                                if let Some(url) = matched_url {
                                    sha512_to_url.insert(hash.to_lowercase(), url.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut entries = Vec::with_capacity(local_mods.len());
    let mut resolved_count = 0usize;
    let mut unresolved_files = Vec::new();

    for (filename, size_bytes, sha256, sha512) in local_mods {
        let url = sha512_to_url.get(&sha512.to_lowercase()).cloned();
        if url.is_some() {
            resolved_count += 1;
        } else {
            unresolved_files.push(filename.clone());
        }
        entries.push(ServerSyncEntry {
            filename,
            url,
            sha256,
            size_bytes: Some(size_bytes),
            required: true,
        });
    }

    let total_mods = entries.len();
    let manifest = ServerSyncManifest {
        name: profile.name.clone(),
        mc_version: profile.mc_version.clone(),
        loader: profile.loader.clone(),
        loader_version: profile.loader_version.clone(),
        server_address: profile.server_address.clone(),
        mods: entries,
    };

    let out_path = PathBuf::from(&profile.game_dir).join("server-sync-manifest.json");
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    fs::write(&out_path, json).map_err(|e| e.to_string())?;

    Ok(ExportManifestResult {
        path: out_path.to_string_lossy().to_string(),
        total_mods,
        resolved_count,
        unresolved_files,
    })
}

/// Builds the default companion sync manifest URL (`http://<host>:25580/manifest.json`)
/// from a Minecraft server address (`host` or `host:port`).
pub fn default_server_manifest_url(server_address: &str) -> Option<String> {
    let trimmed = server_address.trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed);
    let host_port = without_scheme.split('/').next().unwrap_or("").trim();
    let host = if host_port.starts_with('[') {
        host_port
            .split(']')
            .next()
            .map(|h| format!("{}]", h))
            .unwrap_or_default()
    } else {
        host_port.split(':').next().unwrap_or("").trim().to_string()
    };
    if host.is_empty() {
        return None;
    }
    Some(format!("http://{}:25580/manifest.json", host))
}

/// Fast non-blocking probe to check whether a Minecraft server exposes Kraft Sync on :25580.
pub async fn probe_manifest(url: &str) -> Option<ServerSyncManifest> {
    let client = reqwest::Client::builder()
        .user_agent("KraftLauncher/0.2")
        .connect_timeout(std::time::Duration::from_millis(2000))
        .timeout(std::time::Duration::from_millis(3000))
        .build()
        .ok()?;
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let raw = resp.text().await.ok()?;
    serde_json::from_str::<ServerSyncManifest>(&raw).ok()
}

/// Derives the Kraft Shared Skin Hub root URL (`http://<host>:<port>/skins/`) from a sync manifest URL
pub fn derive_skin_hub_root(manifest_url: &str) -> Option<String> {
    let trimmed = manifest_url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return None;
    }
    let without_manifest = trimmed
        .strip_suffix("/manifest.json")
        .or_else(|| trimmed.strip_suffix("manifest.json"))?;
    Some(format!("{}/skins/", without_manifest.trim_end_matches('/')))
}

/// Uploads the player's local PNG skin to the shared Kraft Host so all connected friends see it in-game
pub async fn upload_skin_to_hub(skin_hub_root: &str, username: &str, skin_path: &Path) {
    let Ok(bytes) = fs::read(skin_path) else {
        return;
    };
    if bytes.len() < 8 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return;
    }
    let Ok(client) = http_client() else {
        return;
    };
    let url = format!(
        "{}{}",
        skin_hub_root.trim_end_matches('/'),
        format!("/{}", urlencoding::encode(&username.to_lowercase()))
    );
    let _ = client
        .post(&url)
        .header("Content-Type", "image/png")
        .body(bytes)
        .send()
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ModLoader;

    #[test]
    fn live_manifest_tracks_added_updated_and_disabled_mods() {
        let tmp = std::env::temp_dir().join(format!("kraft_sync_test_{}", uuid::Uuid::new_v4()));
        let mods_dir = tmp.join("mods");
        fs::create_dir_all(&mods_dir).unwrap();

        fs::write(mods_dir.join("alpha-1.0.jar"), b"mod-alpha-v1").unwrap();
        fs::write(mods_dir.join("beta.jar.disabled"), b"disabled-mod").unwrap();

        let profile = Profile {
            id: "test-prof".into(),
            name: "Test Pack".into(),
            mc_version: "26.4.1".into(),
            loader: ModLoader::Fabric,
            loader_version: Some("0.18.0".into()),
            ram_mb: 4096,
            jvm_args: String::new(),
            java_path_override: None,
            server_address: Some("127.0.0.1:25565".into()),
            auto_connect: true,
            auto_sync_from_server: true,
            server_sync_url: None,
            sync_remove_extra: true,
            game_dir: tmp.to_string_lossy().to_string(),
            custom_version_id: None,
            last_played: None,
            created_at: String::new(),
        };

        let cache = Arc::new(Mutex::new(HashMap::new()));
        let m1 = build_live_manifest(&profile, "http://127.0.0.1:25580", &cache).unwrap();
        assert_eq!(m1.mods.len(), 1);
        assert_eq!(m1.mods[0].filename, "alpha-1.0.jar");
        assert_eq!(
            m1.mods[0].url.as_deref(),
            Some("http://127.0.0.1:25580/mods/alpha-1.0.jar")
        );
        let h1 = m1.mods[0].sha256.clone();

        // Update mod content + add a second mod with spaces in filename
        fs::write(mods_dir.join("alpha-1.0.jar"), b"mod-alpha-v2-updated").unwrap();
        fs::write(mods_dir.join("my custom mod.jar"), b"custom-mod-bytes").unwrap();

        let m2 = build_live_manifest(&profile, "http://26.1.2.3:25580", &cache).unwrap();
        assert_eq!(m2.mods.len(), 2);
        assert_ne!(m2.mods[0].sha256, h1);
        assert_eq!(
            m2.mods[1].url.as_deref(),
            Some("http://26.1.2.3:25580/mods/my%20custom%20mod.jar")
        );

        let _ = fs::remove_dir_all(&tmp);
    }
}
