use crate::java_manager;
use crate::loaders;
use crate::models::{
    Account, GameLogEvent, GlobalSettings, LaunchProgressEvent, McVersionInfo, ModLoader,
    OfficialSkin, Profile,
};
use crate::modrinth;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use tokio::sync::Semaphore;
use zip::ZipArchive;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[cfg(target_os = "windows")]
const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x00008000;

/// Sets Windows High Performance GPU preference (e.g. NVIDIA RTX / AMD dGPU) for java.exe
/// via native Win32 Registry API (no hidden reg.exe child process).
#[cfg(target_os = "windows")]
fn ensure_high_perf_gpu_for_java(java_exe: &Path) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    type HKEY = isize;
    const HKEY_CURRENT_USER: HKEY = 0x80000001u32 as isize;
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            hKey: HKEY,
            lpSubKey: *const u16,
            Reserved: u32,
            lpClass: *const u16,
            dwOptions: u32,
            samDesired: u32,
            lpSecurityAttributes: *const std::ffi::c_void,
            phkResult: *mut HKEY,
            lpdwDisposition: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            hKey: HKEY,
            lpValueName: *const u16,
            Reserved: u32,
            dwType: u32,
            lpData: *const u8,
            cbData: u32,
        ) -> i32;
        fn RegCloseKey(hKey: HKEY) -> i32;
    }

    let to_wide = |s: &OsStr| -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    };

    let mut targets = vec![java_exe.to_path_buf()];
    if let Some(parent) = java_exe.parent() {
        let javaw = parent.join("javaw.exe");
        if javaw.is_file() {
            targets.push(javaw);
        }
    }

    let subkey = to_wide(OsStr::new(r"Software\Microsoft\DirectX\UserGpuPreferences"));
    let data_w = to_wide(OsStr::new("GpuPreference=2;"));
    let mut hkey: HKEY = 0;

    unsafe {
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        ) == 0
        {
            for exe in targets {
                let val_name = to_wide(exe.as_os_str());
                let _ = RegSetValueExW(
                    hkey,
                    val_name.as_ptr(),
                    0,
                    REG_SZ,
                    data_w.as_ptr() as *const u8,
                    (data_w.len() * 2) as u32,
                );
            }
            let _ = RegCloseKey(hkey);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn ensure_high_perf_gpu_for_java(_java_exe: &Path) {}

fn turbo_jvm_flags(java_major: u32) -> &'static [&'static str] {
    if java_major >= 25 {
        // Java 25+: Generational ZGC + Compact Object Headers -> sub-millisecond GC pauses, zero stutters
        &[
            "-XX:+UseZGC",
            "-XX:+UseCompactObjectHeaders",
            "-XX:+AlwaysPreTouch",
            "-XX:+UseStringDeduplication",
            "-XX:+DisableExplicitGC",
        ]
    } else if java_major >= 17 {
        // Java 17-21: Low-latency tuned G1GC
        &[
            "-XX:+UseG1GC",
            "-XX:+ParallelRefProcEnabled",
            "-XX:MaxGCPauseMillis=35",
            "-XX:+UnlockExperimentalVMOptions",
            "-XX:+DisableExplicitGC",
            "-XX:+AlwaysPreTouch",
            "-XX:G1NewSizePercent=30",
            "-XX:G1MaxNewSizePercent=40",
            "-XX:G1HeapRegionSize=16M",
            "-XX:G1ReservePercent=20",
            "-XX:InitiatingHeapOccupancyPercent=15",
            "-XX:+PerfDisableSharedMem",
        ]
    } else {
        // Java 8: Classic tuned G1GC
        &[
            "-XX:+UseG1GC",
            "-XX:+UnlockExperimentalVMOptions",
            "-XX:G1NewSizePercent=20",
            "-XX:G1ReservePercent=20",
            "-XX:MaxGCPauseMillis=50",
            "-XX:G1HeapRegionSize=32M",
        ]
    }
}

#[derive(Default)]
pub struct RunningGameState {
    pub child: Arc<Mutex<Option<(String, Child)>>>,
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("KraftLauncher/0.1")
        .build()
        .map_err(|e| e.to_string())
}

pub async fn fetch_mc_versions(include_snapshots: bool) -> Result<Vec<McVersionInfo>, String> {
    let client = http_client()?;
    let resp = client
        .get("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
        .send()
        .await
        .map_err(|e| format!("Не удалось загрузить манифест Mojang: {}", e))?;
    let json: Value = resp.json().await.map_err(|e| e.to_string())?;
    let arr = json
        .get("versions")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Некорректный формат version_manifest_v2.json".to_string())?;

    let mut out = Vec::new();
    for v in arr {
        let vtype = v.get("type").and_then(|s| s.as_str()).unwrap_or("");
        if !include_snapshots && vtype != "release" {
            continue;
        }
        let id = v.get("id").and_then(|s| s.as_str()).unwrap_or("").to_string();
        let url = v.get("url").and_then(|s| s.as_str()).unwrap_or("").to_string();
        let release_time = v
            .get("releaseTime")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string();
        if !id.is_empty() && !url.is_empty() {
            out.push(McVersionInfo {
                id,
                version_type: vtype.to_string(),
                release_time,
                url,
            });
        }
    }
    Ok(out)
}

async fn ensure_vanilla_json(mc_root: &Path, version_id: &str) -> Result<Value, String> {
    let path = loaders::version_json_path(mc_root, version_id);
    if path.exists() {
        let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        return serde_json::from_str(&raw).map_err(|e| e.to_string());
    }

    let versions = fetch_mc_versions(true).await?;
    let info = versions
        .into_iter()
        .find(|v| v.id == version_id)
        .ok_or_else(|| format!("Версия Minecraft {} не найдена в манифесте Mojang", version_id))?;

    let client = http_client()?;
    let text = client
        .get(&info.url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, &text).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// Resolves version JSON + `inheritsFrom` chain (returns [base, ..., top])
async fn load_version_chain(mc_root: &Path, version_id: &str) -> Result<Vec<Value>, String> {
    let mut chain = Vec::new();
    let mut current_id = version_id.to_string();
    let mut visited = HashSet::new();

    loop {
        if !visited.insert(current_id.clone()) {
            return Err("Циклическая зависимость inheritsFrom".into());
        }
        let path = loaders::version_json_path(mc_root, &current_id);
        let val = if path.exists() {
            let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
            serde_json::from_str::<Value>(&raw).map_err(|e| e.to_string())?
        } else {
            ensure_vanilla_json(mc_root, &current_id).await?
        };
        let parent = val
            .get("inheritsFrom")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        chain.push(val);
        match parent {
            Some(p) => current_id = p,
            None => break,
        }
    }

    chain.reverse(); // [vanilla_base, ..., loader_overlay]
    Ok(chain)
}

fn rules_allow_windows(rules: Option<&Value>) -> bool {
    let Some(arr) = rules.and_then(|v| v.as_array()) else {
        return true;
    };
    if arr.is_empty() {
        return true;
    }
    let mut allowed = false;
    for rule in arr {
        let action = rule.get("action").and_then(|v| v.as_str()).unwrap_or("allow");
        // Skip feature-gated rules (demo user, quick plays handled separately)
        if rule.get("features").is_some() {
            continue;
        }
        let os_matches = match rule.get("os") {
            None => true,
            Some(os) => {
                let name_ok = os
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(|n| n == "windows")
                    .unwrap_or(true);
                let arch_ok = os
                    .get("arch")
                    .and_then(|v| v.as_str())
                    .map(|a| a != "x86" && a != "arm64")
                    .unwrap_or(true);
                name_ok && arch_ok
            }
        };
        if os_matches {
            allowed = action == "allow";
        }
    }
    allowed
}

fn maven_coords_to_rel_path(coords: &str) -> Option<String> {
    let (main_part, ext) = match coords.split_once('@') {
        Some((m, e)) => (m, e),
        None => (coords, "jar"),
    };
    let parts: Vec<&str> = main_part.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group_path = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    if parts.len() >= 4 {
        let classifier = parts[3];
        Some(format!(
            "{}/{}/{}/{}-{}-{}.{}",
            group_path, artifact, version, artifact, version, classifier, ext
        ))
    } else {
        Some(format!(
            "{}/{}/{}/{}-{}.{}",
            group_path, artifact, version, artifact, version, ext
        ))
    }
}

fn sha1_matches(path: &Path, expected: &str) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    let mut hasher = Sha1::new();
    hasher.update(&bytes);
    let digest = hex::encode(hasher.finalize());
    digest.eq_ignore_ascii_case(expected)
}

#[derive(Clone)]
struct DownloadTask {
    url: String,
    dest: PathBuf,
    sha1: Option<String>,
}

async fn run_parallel_downloads(
    app: &AppHandle,
    stage: &str,
    label: &str,
    tasks: Vec<DownloadTask>,
) -> Result<(), String> {
    let pending: Vec<DownloadTask> = tasks
        .into_iter()
        .filter(|t| {
            if !t.dest.exists() {
                return true;
            }
            if let Some(ref s) = t.sha1 {
                !sha1_matches(&t.dest, s)
            } else {
                false
            }
        })
        .collect();

    let total = pending.len() as u64;
    if total == 0 {
        return Ok(());
    }

    let client = http_client()?;
    let sem = Arc::new(Semaphore::new(14));
    let done = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let mut handles = Vec::with_capacity(pending.len());

    for task in pending {
        let client = client.clone();
        let sem = sem.clone();
        let done = done.clone();
        let app = app.clone();
        let stage = stage.to_string();
        let label = label.to_string();

        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire().await.map_err(|e| e.to_string())?;
            if let Some(parent) = task.dest.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut last_err = String::new();
            for attempt in 0..3 {
                match client.get(&task.url).send().await {
                    Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                        Ok(bytes) => {
                            fs::write(&task.dest, &bytes).map_err(|e| e.to_string())?;
                            let cur = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                            if cur == total || cur % 15 == 0 || total < 30 {
                                let _ = app.emit(
                                    "launch-progress",
                                    LaunchProgressEvent {
                                        stage: stage.clone(),
                                        message: format!("{}: {} / {}", label, cur, total),
                                        current: cur,
                                        total,
                                        percent: (cur as f32 / total as f32) * 100.0,
                                    },
                                );
                            }
                            return Ok(());
                        }
                        Err(e) => last_err = e.to_string(),
                    },
                    Ok(resp) => {
                        last_err = format!("HTTP {} for {}", resp.status(), task.url);
                    }
                    Err(e) => last_err = e.to_string(),
                }
                if attempt < 2 {
                    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                }
            }
            Err(format!("Не удалось скачать {}: {}", task.url, last_err))
        }));
    }

    for h in handles {
        h.await.map_err(|e| e.to_string())??;
    }
    Ok(())
}

fn extract_native_jar(jar_path: &Path, natives_dir: &Path) -> Result<(), String> {
    if !jar_path.exists() {
        return Ok(());
    }
    fs::create_dir_all(natives_dir).map_err(|e| e.to_string())?;
    let f = File::open(jar_path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(f).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().to_string();
        if entry.is_dir() || name.starts_with("META-INF/") {
            continue;
        }
        let lower = name.to_lowercase();
        if lower.ends_with(".dll") || lower.ends_with(".so") || lower.ends_with(".dylib") {
            let file_name = Path::new(&name)
                .file_name()
                .map(|s| s.to_os_string())
                .unwrap_or_default();
            let out_path = natives_dir.join(file_name);
            let mut out = File::create(&out_path).map_err(|e| e.to_string())?;
            io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn supports_quick_play(mc_version: &str) -> bool {
    let parts: Vec<u32> = mc_version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u32>().ok())
        .collect();
    if parts.is_empty() {
        return true;
    }
    if parts[0] >= 26 {
        return true;
    }
    parts[0] == 1 && parts.get(1).copied().unwrap_or(0) >= 20
}

fn substitute_vars(template: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = template.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("${{{}}}", k), v);
    }
    out
}

const DEFAULT_SKIN_PATHS: [&str; 18] = [
    "slim/alex.png",
    "slim/ari.png",
    "slim/efe.png",
    "slim/kai.png",
    "slim/makena.png",
    "slim/noor.png",
    "slim/steve.png",
    "slim/sunny.png",
    "slim/zuri.png",
    "wide/alex.png",
    "wide/ari.png",
    "wide/efe.png",
    "wide/kai.png",
    "wide/makena.png",
    "wide/noor.png",
    "wide/steve.png",
    "wide/sunny.png",
    "wide/zuri.png",
];

/// Exact replica of Minecraft's `DefaultPlayerSkin.get(UUID)`:
/// `Math.floorMod(uuid.hashCode(), 18)`
fn default_skin_slot_for_uuid(uuid_str: &str) -> &'static str {
    let hex_clean: String = uuid_str.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex_clean.len() != 32 {
        return "wide/steve.png";
    }
    let msb = u64::from_str_radix(&hex_clean[0..16], 16).unwrap_or(0) as i64;
    let lsb = u64::from_str_radix(&hex_clean[16..32], 16).unwrap_or(0) as i64;
    let hilo = msb ^ lsb;
    let hash_code = ((hilo >> 32) as i32) ^ (hilo as i32);
    let idx = hash_code.rem_euclid(18) as usize;
    DEFAULT_SKIN_PATHS[idx]
}

fn is_mc_26_plus(mc_version: &str) -> bool {
    mc_version
        .split(|c: char| !c.is_ascii_digit())
        .find(|s| !s.is_empty())
        .and_then(|s| s.parse::<u32>().ok())
        .map(|major| major >= 26)
        .unwrap_or(false)
}

/// Generates `<game_dir>/resourcepacks/KraftSkin` overriding the exact default skin slot
/// assigned by Minecraft to this offline account's UUID, and enables `"file/KraftSkin"` in `options.txt`.
fn apply_offline_skin_resource_pack(game_dir: &Path, account: &Account, mc_version: &str) {
    let Some(ref skin_path) = account.skin_path else {
        return;
    };
    let src = PathBuf::from(skin_path);
    if !src.is_file() {
        return;
    }

    // 1. Copy for CustomSkinLoader (if user also installs CSL)
    let csl_dir = game_dir
        .join("CustomSkinLoader")
        .join("LocalSkin")
        .join("skins");
    if fs::create_dir_all(&csl_dir).is_ok() {
        let _ = fs::copy(&src, csl_dir.join(format!("{}.png", account.username)));
    }

    // 2. Build clean local resource pack `resourcepacks/KraftSkin`
    let pack_root = game_dir.join("resourcepacks").join("KraftSkin");
    let entity_dir = pack_root
        .join("assets")
        .join("minecraft")
        .join("textures")
        .join("entity");
    let _ = fs::remove_dir_all(&entity_dir);

    let slot_rel = default_skin_slot_for_uuid(&account.uuid);
    let modern_target = entity_dir.join("player").join(slot_rel.replace('/', "\\"));
    if let Some(parent) = modern_target.parent() {
        if fs::create_dir_all(parent).is_ok() {
            let _ = fs::copy(&src, &modern_target);
        }
    }
    // Also override legacy 1.8-1.19.2 paths (`entity/steve.png` & `entity/alex.png`) for older versions
    if !is_mc_26_plus(mc_version) {
        let _ = fs::create_dir_all(&entity_dir);
        let _ = fs::copy(&src, entity_dir.join("steve.png"));
        let _ = fs::copy(&src, entity_dir.join("alex.png"));
    }

    let pack_mcmeta = if is_mc_26_plus(mc_version) {
        r#"{
  "pack": {
    "description": "Kraft Launcher Skin",
    "min_format": 1,
    "max_format": 999
  }
}"#
    } else {
        r#"{
  "pack": {
    "description": "Kraft Launcher Skin",
    "pack_format": 34,
    "supported_formats": [4, 999]
  }
}"#
    };
    let _ = fs::create_dir_all(&pack_root);
    let _ = fs::write(pack_root.join("pack.mcmeta"), pack_mcmeta);

    // 3. Ensure `"file/KraftSkin"` is enabled in `<game_dir>/options.txt`
    let options_path = game_dir.join("options.txt");
    if let Ok(raw) = fs::read_to_string(&options_path) {
        let mut found_line = false;
        let mut new_lines: Vec<String> = Vec::new();
        for line in raw.lines() {
            if let Some(rest) = line.strip_prefix("resourcePacks:") {
                found_line = true;
                if rest.contains("file/KraftSkin") {
                    new_lines.push(line.to_string());
                } else {
                    let trimmed = rest.trim();
                    let updated = if trimmed == "[]" || trimmed.is_empty() {
                        r#"resourcePacks:["vanilla","file/KraftSkin"]"#.to_string()
                    } else if let Some(inner) = trimmed.strip_suffix(']') {
                        format!(r#"{},"file/KraftSkin"]"#, inner)
                    } else {
                        r#"resourcePacks:["vanilla","file/KraftSkin"]"#.to_string()
                    };
                    new_lines.push(updated);
                }
            } else if line.starts_with("incompatibleResourcePacks:") && line.contains("file/KraftSkin") {
                // Remove stale incompatible flag if any
                new_lines.push("incompatibleResourcePacks:[]".to_string());
            } else {
                new_lines.push(line.to_string());
            }
        }
        if !found_line {
            new_lines.push(r#"resourcePacks:["vanilla","file/KraftSkin"]"#.to_string());
        }
        let _ = fs::write(&options_path, new_lines.join("\n") + "\n");
    } else {
        let _ = fs::write(
            &options_path,
            "resourcePacks:[\"vanilla\",\"file/KraftSkin\"]\n",
        );
    }
}

fn has_custom_skin_loader_mod(game_dir: &Path) -> bool {
    let mods_dir = game_dir.join("mods");
    let Ok(rd) = fs::read_dir(&mods_dir) else {
        return false;
    };
    rd.flatten().any(|e| {
        e.file_name()
            .to_str()
            .map(|n| {
                let l = n.to_lowercase();
                l.contains("customskinloader") && l.ends_with(".jar")
            })
            .unwrap_or(false)
    })
}

fn remove_kraft_skin_from_options(game_dir: &Path) {
    let options_path = game_dir.join("options.txt");
    let Ok(raw) = fs::read_to_string(&options_path) else {
        return;
    };
    if !raw.contains("file/KraftSkin") {
        return;
    }
    let updated: Vec<String> = raw
        .lines()
        .map(|line| {
            if line.starts_with("resourcePacks:") && line.contains("file/KraftSkin") {
                line.replace(",\"file/KraftSkin\"", "")
                    .replace("\"file/KraftSkin\",", "")
                    .replace("\"file/KraftSkin\"", "")
            } else {
                line.to_string()
            }
        })
        .collect();
    let _ = fs::write(&options_path, updated.join("\n") + "\n");
}

fn write_custom_skin_loader_config(
    game_dir: &Path,
    account: &Account,
    skin_hub_root: Option<&str>,
) {
    let csl_root = game_dir.join("CustomSkinLoader");
    let local_skins_dir = csl_root.join("LocalSkin").join("skins");
    let _ = fs::create_dir_all(&local_skins_dir);

    if let Some(ref skin_path) = account.skin_path {
        let src = PathBuf::from(skin_path);
        if src.is_file() {
            let _ = fs::copy(&src, local_skins_dir.join(format!("{}.png", account.username)));
            let lower = account.username.to_lowercase();
            if lower != account.username {
                let _ = fs::copy(&src, local_skins_dir.join(format!("{}.png", lower)));
            }
            // Clear stale CSL ProfileCache entries so skin changes apply immediately on next launch
            let profile_cache = csl_root.join("ProfileCache");
            if profile_cache.is_dir() {
                let _ = fs::remove_dir_all(&profile_cache);
            }
        }
    }

    let mut loadlist: Vec<Value> = Vec::new();
    if let Some(hub) = skin_hub_root {
        loadlist.push(json!({
            "name": "KraftLauncher",
            "type": "CustomSkinAPI",
            "root": hub
        }));
    }
    loadlist.push(json!({
        "name": "LocalSkin",
        "type": "LocalSkin",
        "skin": "LocalSkin/skins/{USERNAME}.png",
        "model": "auto"
    }));
    loadlist.push(json!({
        "name": "Mojang",
        "type": "MojangAPI",
        "apiRoot": "https://api.mojang.com/",
        "sessionRoot": "https://sessionserver.mojang.com/"
    }));
    loadlist.push(json!({
        "name": "ElyBy",
        "type": "ElyByAPI"
    }));
    loadlist.push(json!({
        "name": "LittleSkin",
        "type": "CustomSkinAPI",
        "root": "https://littleskin.cn/csl/"
    }));

    let csl_cfg = json!({
        "enable": true,
        "enableDynamicSkull": true,
        "enableTransparentSkin": true,
        "forceLoadAllTextures": false,
        "enableCape": true,
        "threadPoolSize": 4,
        "enableLogStdOut": false,
        "cacheExpiry": 10,
        "forceUpdateSkull": false,
        "enableLocalProfileCache": false,
        "enableCacheAutoClean": false,
        "forceDisableCache": false,
        "loadlist": loadlist
    });
    if let Ok(pretty) = serde_json::to_string_pretty(&csl_cfg) {
        let _ = fs::write(csl_root.join("CustomSkinLoader.json"), pretty);
    }
}

pub async fn launch_profile(
    app: AppHandle,
    profile: Profile,
    account: Account,
    settings: GlobalSettings,
    running_state: Arc<Mutex<Option<(String, Child)>>>,
    skin_hub_root: Option<String>,
) -> Result<(), String> {
    let mc_root = PathBuf::from(&settings.minecraft_root);
    let game_dir = PathBuf::from(&profile.game_dir);
    fs::create_dir_all(&game_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(game_dir.join("mods")).map_err(|e| e.to_string())?;

    // For modded profiles with a chosen skin or shared skin hub, auto-install & configure CustomSkinLoader
    // so both the player and all friends using Kraft Launcher see each other's skins in-game!
    let mut use_csl = false;
    if !matches!(profile.loader, ModLoader::Vanilla)
        && (account.skin_path.is_some() || skin_hub_root.is_some())
    {
        if !has_custom_skin_loader_mod(&game_dir) {
            let _ = modrinth::install_modrinth_mod(
                &profile.game_dir,
                "customskinloader",
                &profile.mc_version,
                &profile.loader,
                false,
            )
            .await;
        }
        if has_custom_skin_loader_mod(&game_dir) {
            write_custom_skin_loader_config(&game_dir, &account, skin_hub_root.as_deref());
            remove_kraft_skin_from_options(&game_dir);
            use_csl = true;
        }
    }

    // Fallback for Vanilla (no mod loader): apply chosen skin via local KraftSkin resource pack
    if !use_csl {
        apply_offline_skin_resource_pack(&game_dir, &account, &profile.mc_version);
    }

    let emit_stage = |stage: &str, msg: &str, pct: f32| {
        let _ = app.emit(
            "launch-progress",
            LaunchProgressEvent {
                stage: stage.into(),
                message: msg.into(),
                current: pct as u64,
                total: 100,
                percent: pct,
            },
        );
    };

    // Step 1: Ensure vanilla metadata exists so we know Java major version
    emit_stage("prepare", "Проверка метаданных версии Minecraft...", 5.0);
    let base_vanilla_json = if profile.custom_version_id.is_none() {
        Some(ensure_vanilla_json(&mc_root, &profile.mc_version).await?)
    } else {
        None
    };

    let json_java_major = base_vanilla_json
        .as_ref()
        .and_then(|v| v.get("javaVersion"))
        .and_then(|j| j.get("majorVersion"))
        .and_then(|m| m.as_u64().or_else(|| m.as_f64().map(|f| f as u64)))
        .map(|m| m as u32);

    let required_major = java_manager::required_java_for_mc(&profile.mc_version, json_java_major);

    // Step 2: Resolve or auto-install Java
    let java_exe = if let Some(ref custom_java) = profile.java_path_override {
        let p = PathBuf::from(custom_java);
        if !p.exists() {
            return Err(format!("Указанный путь к Java не найден: {}", custom_java));
        }
        p
    } else if let Some(found) = java_manager::find_java_for_major(required_major) {
        PathBuf::from(found.path)
    } else if settings.auto_install_java {
        let installed = java_manager::install_adoptium_java(Some(&app), required_major).await?;
        PathBuf::from(installed.path)
    } else {
        return Err(format!(
            "Не найдена Java {} (включите автоустановку Java в настройках)",
            required_major
        ));
    };

    // Step 3: Resolve or install mod loader
    let target_version_id = if let Some(ref custom_id) = profile.custom_version_id {
        custom_id.clone()
    } else {
        loaders::ensure_loader_installed(
            &app,
            &mc_root,
            &profile.mc_version,
            &profile.loader,
            profile.loader_version.as_deref(),
            &java_exe,
        )
        .await?
    };

    // Step 4: Load merged version chain [base, ..., loader]
    let chain = load_version_chain(&mc_root, &target_version_id).await?;
    let base_json = chain
        .first()
        .ok_or_else(|| "Пустая цепочка версий".to_string())?;
    let top_json = chain
        .last()
        .ok_or_else(|| "Пустая цепочка версий".to_string())?;

    // Check if chain specifies a Java major version (for imported custom profiles)
    let _ = top_json;

    // Step 5: Download client JAR
    emit_stage("client", "Проверка клиентского JAR Minecraft...", 20.0);
    let base_id = base_json
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or(&profile.mc_version);
    let client_jar = mc_root
        .join("versions")
        .join(base_id)
        .join(format!("{}.jar", base_id));

    if let Some(client_dl) = base_json
        .get("downloads")
        .and_then(|d| d.get("client"))
    {
        if let Some(url) = client_dl.get("url").and_then(|v| v.as_str()) {
            let sha1 = client_dl
                .get("sha1")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            run_parallel_downloads(
                &app,
                "client",
                "Клиент Minecraft",
                vec![DownloadTask {
                    url: url.to_string(),
                    dest: client_jar.clone(),
                    sha1,
                }],
            )
            .await?;
        }
    }

    // Step 6: Collect & download libraries + extract natives
    emit_stage("libraries", "Проверка библиотек...", 35.0);
    let libs_dir = mc_root.join("libraries");
    let natives_dir = game_dir.join("natives");
    fs::create_dir_all(&natives_dir).map_err(|e| e.to_string())?;
    for sub in ["java", "jna", "lwjgl", "netty"] {
        let _ = fs::create_dir_all(natives_dir.join(sub));
    }

    let mut lib_downloads: Vec<DownloadTask> = Vec::new();
    let mut classpath_entries: Vec<PathBuf> = Vec::new();
    let mut seen_cp_artifacts: HashSet<String> = HashSet::new();
    let mut native_jars_to_extract: Vec<PathBuf> = Vec::new();

    // Process top-down so loader libraries override vanilla versions of the same artifact!
    for ver in chain.iter().rev() {
        let Some(libs) = ver.get("libraries").and_then(|v| v.as_array()) else {
            continue;
        };
        for lib in libs {
            if !rules_allow_windows(lib.get("rules")) {
                continue;
            }
            let lib_name = lib.get("name").and_then(|v| v.as_str()).unwrap_or("");
            // Artifact key (group:artifact[:classifier]) for deduplicating different versions
            let dedup_key = {
                let parts: Vec<&str> = lib_name.split(':').collect();
                if parts.len() >= 4 {
                    format!("{}:{}:{}", parts[0], parts[1], parts[3])
                } else if parts.len() >= 2 {
                    format!("{}:{}", parts[0], parts[1])
                } else {
                    lib_name.to_string()
                }
            };

            let is_win_x64_native = lib_name.contains("natives-windows")
                && !lib_name.contains("arm64")
                && !lib_name.contains("natives-windows-x86");

            let mut artifact_added = false;
            if let Some(artifact) = lib
                .get("downloads")
                .and_then(|d| d.get("artifact"))
                .or_else(|| lib.get("artifact"))
            {
                if let Some(raw_rel) = artifact.get("path").and_then(|v| v.as_str()) {
                    let rel = raw_rel
                        .strip_prefix("libraries/")
                        .or_else(|| raw_rel.strip_prefix("libraries\\"))
                        .unwrap_or(raw_rel);
                    let dest = libs_dir.join(rel.replace('/', "\\"));
                    if let Some(url) = artifact.get("url").and_then(|v| v.as_str()) {
                        if !url.is_empty() {
                            lib_downloads.push(DownloadTask {
                                url: url.to_string(),
                                dest: dest.clone(),
                                sha1: artifact
                                    .get("sha1")
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.to_string()),
                            });
                        }
                    }
                    if seen_cp_artifacts.insert(dedup_key.clone()) {
                        classpath_entries.push(dest.clone());
                    }
                    if is_win_x64_native {
                        native_jars_to_extract.push(dest);
                    }
                    artifact_added = true;
                }
            }

            if !artifact_added && !lib_name.is_empty() {
                if let Some(rel) = maven_coords_to_rel_path(lib_name) {
                    let dest = libs_dir.join(rel.replace('/', "\\"));
                    let base_url = lib
                        .get("url")
                        .and_then(|v| v.as_str())
                        .unwrap_or("https://libraries.minecraft.net/");
                    let base_trim = base_url.trim_end_matches('/');
                    let url = format!("{}/{}", base_trim, rel);
                    lib_downloads.push(DownloadTask {
                        url,
                        dest: dest.clone(),
                        sha1: None,
                    });
                    if seen_cp_artifacts.insert(dedup_key.clone()) {
                        classpath_entries.push(dest.clone());
                    }
                    if is_win_x64_native {
                        native_jars_to_extract.push(dest);
                    }
                }
            }

            // Legacy natives classifier block
            if let Some(win_classifier) = lib
                .get("natives")
                .and_then(|n| n.get("windows"))
                .and_then(|v| v.as_str())
            {
                let resolved_cls = win_classifier.replace("${arch}", "64");
                if let Some(cls_obj) = lib
                    .get("downloads")
                    .and_then(|d| d.get("classifiers"))
                    .and_then(|c| c.get(&resolved_cls))
                {
                    if let (Some(rel), Some(url)) = (
                        cls_obj.get("path").and_then(|v| v.as_str()),
                        cls_obj.get("url").and_then(|v| v.as_str()),
                    ) {
                        let dest = libs_dir.join(rel.replace('/', "\\"));
                        lib_downloads.push(DownloadTask {
                            url: url.to_string(),
                            dest: dest.clone(),
                            sha1: cls_obj
                                .get("sha1")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string()),
                        });
                        native_jars_to_extract.push(dest);
                    }
                }
            }
        }
    }

    run_parallel_downloads(&app, "libraries", "Загрузка библиотек", lib_downloads).await?;

    for njar in &native_jars_to_extract {
        let _ = extract_native_jar(njar, &natives_dir);
        let _ = extract_native_jar(njar, &natives_dir.join("java"));
    }

    // Add client JAR to classpath (unless NeoForge/Forge replaces it via module path; adding at end is safe unless excluded)
    if client_jar.exists() {
        classpath_entries.push(client_jar.clone());
    }

    // Step 7: Download asset index & assets
    emit_stage("assets", "Проверка ресурсов игры (assets)...", 60.0);
    let assets_dir = mc_root.join("assets");
    let asset_index_id = base_json
        .get("assetIndex")
        .and_then(|a| a.get("id"))
        .and_then(|v| v.as_str())
        .or_else(|| base_json.get("assets").and_then(|v| v.as_str()))
        .unwrap_or("legacy")
        .to_string();

    if let Some(ai) = base_json.get("assetIndex") {
        if let Some(ai_url) = ai.get("url").and_then(|v| v.as_str()) {
            let index_file = assets_dir
                .join("indexes")
                .join(format!("{}.json", asset_index_id));
            run_parallel_downloads(
                &app,
                "assets",
                "Индекс ресурсов",
                vec![DownloadTask {
                    url: ai_url.to_string(),
                    dest: index_file.clone(),
                    sha1: ai
                        .get("sha1")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                }],
            )
            .await?;

            if let Ok(raw_idx) = fs::read_to_string(&index_file) {
                if let Ok(idx_val) = serde_json::from_str::<Value>(&raw_idx) {
                    if let Some(objects) = idx_val.get("objects").and_then(|o| o.as_object()) {
                        let mut asset_tasks = Vec::with_capacity(objects.len());
                        let mut seen_hashes = HashSet::new();
                        for obj in objects.values() {
                            if let Some(hash) = obj.get("hash").and_then(|h| h.as_str()) {
                                if hash.len() >= 2 && seen_hashes.insert(hash.to_string()) {
                                    let prefix = &hash[..2];
                                    let dest = assets_dir.join("objects").join(prefix).join(hash);
                                    if !dest.exists() {
                                        asset_tasks.push(DownloadTask {
                                            url: format!(
                                                "https://resources.download.minecraft.net/{}/{}",
                                                prefix, hash
                                            ),
                                            dest,
                                            sha1: Some(hash.to_string()),
                                        });
                                    }
                                }
                            }
                        }
                        run_parallel_downloads(&app, "assets", "Загрузка ресурсов", asset_tasks)
                            .await?;
                    }
                }
            }
        }
    }

    // Step 8: Build JVM & Game Arguments
    emit_stage("launch", "Запуск Minecraft...", 95.0);
    let main_class = chain
        .iter()
        .rev()
        .find_map(|v| v.get("mainClass").and_then(|m| m.as_str()))
        .ok_or_else(|| "mainClass не найден в JSON версии".to_string())?
        .to_string();

    let version_type = base_json
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("release")
        .to_string();

    let cp_string = classpath_entries
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join(";");

    let mut vars: HashMap<&str, String> = HashMap::new();
    vars.insert("auth_player_name", account.username.clone());
    vars.insert("version_name", target_version_id.clone());
    vars.insert("game_directory", game_dir.to_string_lossy().to_string());
    vars.insert("assets_root", assets_dir.to_string_lossy().to_string());
    vars.insert("game_assets", assets_dir.join("virtual").join("legacy").to_string_lossy().to_string());
    vars.insert("assets_index_name", asset_index_id);
    vars.insert("auth_uuid", account.uuid.replace('-', ""));
    vars.insert("auth_access_token", "0".to_string());
    vars.insert("clientid", "0".to_string());
    vars.insert("auth_xuid", "0".to_string());
    vars.insert("user_type", "legacy".to_string());
    vars.insert("version_type", version_type);
    vars.insert("natives_directory", natives_dir.to_string_lossy().to_string());
    vars.insert("launcher_name", "KraftLauncher".to_string());
    vars.insert("launcher_version", "0.1.0".to_string());
    vars.insert("classpath", cp_string);
    vars.insert("library_directory", libs_dir.to_string_lossy().to_string());
    vars.insert("classpath_separator", ";".to_string());
    vars.insert("user_properties", "{}".to_string());

    let mut jvm_args: Vec<String> = Vec::new();
    jvm_args.push(format!("-Xmx{}M", profile.ram_mb));
    jvm_args.push(format!("-Xms{}M", (profile.ram_mb / 2).max(512)));

    if settings.turbo_mode {
        ensure_high_perf_gpu_for_java(&java_exe);
        let user_set_gc = profile.jvm_args.contains("GC") || profile.jvm_args.contains("UseZGC");
        if !user_set_gc {
            for flag in turbo_jvm_flags(required_major) {
                jvm_args.push((*flag).to_string());
            }
        }
    }

    for extra in profile.jvm_args.split_whitespace() {
        jvm_args.push(extra.to_string());
    }

    let mut has_cp_arg = false;
    let mut has_natives_arg = false;

    for ver in &chain {
        if let Some(arr) = ver
            .get("arguments")
            .and_then(|a| a.get("jvm"))
            .and_then(|j| j.as_array())
        {
            for item in arr {
                match item {
                    Value::String(s) => {
                        let sub = substitute_vars(s, &vars);
                        if sub == "-cp" || sub == "-classpath" {
                            has_cp_arg = true;
                        }
                        if sub.starts_with("-Djava.library.path=") {
                            has_natives_arg = true;
                        }
                        jvm_args.push(sub);
                    }
                    Value::Object(obj) => {
                        if rules_allow_windows(obj.get("rules")) {
                            match obj.get("value").or_else(|| obj.get("values")) {
                                Some(Value::String(s)) => {
                                    let sub = substitute_vars(s, &vars);
                                    if sub == "-cp" || sub == "-classpath" {
                                        has_cp_arg = true;
                                    }
                                    if sub.starts_with("-Djava.library.path=") {
                                        has_natives_arg = true;
                                    }
                                    jvm_args.push(sub);
                                }
                                Some(Value::Array(vals)) => {
                                    for v in vals {
                                        if let Some(s) = v.as_str() {
                                            let sub = substitute_vars(s, &vars);
                                            if sub == "-cp" || sub == "-classpath" {
                                                has_cp_arg = true;
                                            }
                                            if sub.starts_with("-Djava.library.path=") {
                                                has_natives_arg = true;
                                            }
                                            jvm_args.push(sub);
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if !has_natives_arg {
        jvm_args.push(format!(
            "-Djava.library.path={}",
            natives_dir.to_string_lossy()
        ));
    }
    if !has_cp_arg {
        jvm_args.push("-cp".to_string());
        jvm_args.push(vars.get("classpath").cloned().unwrap_or_default());
    }

    let mut game_args: Vec<String> = Vec::new();
    let mut used_modern_game_args = false;

    for ver in &chain {
        if let Some(arr) = ver
            .get("arguments")
            .and_then(|a| a.get("game"))
            .and_then(|g| g.as_array())
        {
            used_modern_game_args = true;
            for item in arr {
                match item {
                    Value::String(s) => game_args.push(substitute_vars(s, &vars)),
                    Value::Object(obj) => {
                        if obj.get("features").is_none() && rules_allow_windows(obj.get("rules")) {
                            match obj.get("value").or_else(|| obj.get("values")) {
                                Some(Value::String(s)) => game_args.push(substitute_vars(s, &vars)),
                                Some(Value::Array(vals)) => {
                                    for v in vals {
                                        if let Some(s) = v.as_str() {
                                            game_args.push(substitute_vars(s, &vars));
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if !used_modern_game_args {
        if let Some(legacy) = chain
            .iter()
            .rev()
            .find_map(|v| v.get("minecraftArguments").and_then(|s| s.as_str()))
        {
            for tok in legacy.split_whitespace() {
                game_args.push(substitute_vars(tok, &vars));
            }
        }
    }

    // Server auto-connect!
    if profile.auto_connect {
        if let Some(ref addr) = profile.server_address {
            let trimmed = addr.trim();
            if !trimmed.is_empty() {
                if supports_quick_play(&profile.mc_version) {
                    game_args.push("--quickPlayMultiplayer".to_string());
                    game_args.push(trimmed.to_string());
                } else {
                    let (host, port) = match trimmed.split_once(':') {
                        Some((h, p)) => (h, p),
                        None => (trimmed, "25565"),
                    };
                    game_args.push("--server".to_string());
                    game_args.push(host.to_string());
                    game_args.push("--port".to_string());
                    game_args.push(port.to_string());
                }
            }
        }
    }

    let _ = app.emit(
        "game-log",
        GameLogEvent {
            profile_id: profile.id.clone(),
            stream: "system".into(),
            line: format!(
                "Запуск {} ({}) с Java: {}{}",
                profile.name,
                target_version_id,
                java_exe.display(),
                if settings.turbo_mode {
                    format!(" [Турбо: GPU + Java {} GC]", required_major)
                } else {
                    String::new()
                }
            ),
        },
    );

    let mut cmd = Command::new(&java_exe);
    cmd.current_dir(&game_dir)
        .args(&jvm_args)
        .arg(&main_class)
        .args(&game_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        let flags = if settings.turbo_mode {
            CREATE_NO_WINDOW | ABOVE_NORMAL_PRIORITY_CLASS
        } else {
            CREATE_NO_WINDOW
        };
        cmd.creation_flags(flags);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Не удалось запустить процесс Java: {}", e))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    {
        let mut guard = running_state.lock().map_err(|e| e.to_string())?;
        *guard = Some((profile.id.clone(), child));
    }

    emit_stage("running", "Minecraft запущен!", 100.0);

    // Spawn stdout & stderr reader threads
    if let Some(out) = stdout {
        let app_clone = app.clone();
        let pid = profile.id.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                let _ = app_clone.emit(
                    "game-log",
                    GameLogEvent {
                        profile_id: pid.clone(),
                        stream: "stdout".into(),
                        line,
                    },
                );
            }
        });
    }

    if let Some(err) = stderr {
        let app_clone = app.clone();
        let pid = profile.id.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(err);
            for line in reader.lines().map_while(Result::ok) {
                let _ = app_clone.emit(
                    "game-log",
                    GameLogEvent {
                        profile_id: pid.clone(),
                        stream: "stderr".into(),
                        line,
                    },
                );
            }
        });
    }

    // Monitor process exit in background thread
    let state_clone = running_state.clone();
    let app_exit = app.clone();
    let pid_exit = profile.id.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(800));
        let mut exited: Option<Option<i32>> = None;
        if let Ok(mut guard) = state_clone.lock() {
            if let Some((ref id, ref mut ch)) = *guard {
                if id == &pid_exit {
                    if let Ok(Some(status)) = ch.try_wait() {
                        exited = Some(status.code());
                        *guard = None;
                    }
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        if let Some(code) = exited {
            let _ = app_exit.emit(
                "game-log",
                GameLogEvent {
                    profile_id: pid_exit.clone(),
                    stream: "system".into(),
                    line: format!("Процесс Minecraft завершён (код: {:?})", code),
                },
            );
            let _ = app_exit.emit("game-exited", pid_exit);
            break;
        }
    });

    Ok(())
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i];
        let b1 = if i + 1 < input.len() { input[i + 1] } else { 0 };
        let b2 = if i + 2 < input.len() { input[i + 2] } else { 0 };

        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < input.len() {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < input.len() {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

fn try_read_panorama_from_jar(jar_path: &Path) -> Option<Vec<String>> {
    if !jar_path.is_file() {
        return None;
    }
    let file = File::open(jar_path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;
    let mut faces = Vec::with_capacity(6);
    for idx in 0..6 {
        let entry_name = format!(
            "assets/minecraft/textures/gui/title/background/panorama_{}.png",
            idx
        );
        let mut entry = archive.by_name(&entry_name).ok()?;
        if entry.size() < 1024 {
            // Skip 1x1 dummy placeholder PNGs (69 bytes in Minecraft 26.x JARs)
            return None;
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        io::Read::read_to_end(&mut entry, &mut bytes).ok()?;
        if bytes.len() < 1024 {
            return None;
        }
        faces.push(format!("data:image/png;base64,{}", encode_base64(&bytes)));
    }
    Some(faces)
}

fn try_read_panorama_from_asset_index(mc_root: &Path, index_path: &Path) -> Option<Vec<String>> {
    let raw = fs::read_to_string(index_path).ok()?;
    if !raw.contains("panorama_0.png") {
        return None;
    }
    let val: Value = serde_json::from_str(&raw).ok()?;
    let objects = val.get("objects")?.as_object()?;
    let objects_dir = mc_root.join("assets").join("objects");

    let mut faces = Vec::with_capacity(6);
    for idx in 0..6 {
        let key = format!("minecraft/textures/gui/title/background/panorama_{}.png", idx);
        let hash = objects.get(&key)?.get("hash")?.as_str()?;
        if hash.len() < 4 {
            return None;
        }
        let obj_path = objects_dir.join(&hash[..2]).join(hash);
        let bytes = fs::read(&obj_path).ok()?;
        if bytes.len() < 1024 {
            return None;
        }
        faces.push(format!("data:image/png;base64,{}", encode_base64(&bytes)));
    }
    Some(faces)
}

fn resolve_asset_index_id(mc_root: &Path, version_id: &str) -> Option<String> {
    let json_path = mc_root
        .join("versions")
        .join(version_id)
        .join(format!("{}.json", version_id));
    let raw = fs::read_to_string(&json_path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    if let Some(id) = val
        .get("assetIndex")
        .and_then(|a| a.get("id"))
        .and_then(|s| s.as_str())
        .or_else(|| val.get("assets").and_then(|s| s.as_str()))
    {
        return Some(id.to_string());
    }
    if let Some(parent) = val.get("inheritsFrom").and_then(|s| s.as_str()) {
        return resolve_asset_index_id(mc_root, parent);
    }
    None
}

/// Loads the 6 HD cubemap faces (`panorama_0.png` .. `panorama_5.png`) from Minecraft's asset objects
/// (26.x+) or version JARs (older versions), skipping 1x1 placeholder PNGs.
pub fn load_profile_panorama(mc_root: &Path, profile: &Profile) -> Result<Vec<String>, String> {
    let versions_dir = mc_root.join("versions");
    let indexes_dir = mc_root.join("assets").join("indexes");

    // 1. Profile's exact asset index (Minecraft 26.x+ stores HD panoramas in assets/objects)
    let mut index_ids_to_try: Vec<String> = Vec::new();
    if let Some(ref custom_id) = profile.custom_version_id {
        if let Some(aid) = resolve_asset_index_id(mc_root, custom_id) {
            index_ids_to_try.push(aid);
        }
    }
    if let Some(aid) = resolve_asset_index_id(mc_root, &profile.mc_version) {
        if !index_ids_to_try.contains(&aid) {
            index_ids_to_try.push(aid);
        }
    }
    for aid in &index_ids_to_try {
        let idx_path = indexes_dir.join(format!("{}.json", aid));
        if let Some(faces) = try_read_panorama_from_asset_index(mc_root, &idx_path) {
            return Ok(faces);
        }
    }

    // 2. Exact custom or MC version JAR (older versions where panoramas live in client JAR)
    if let Some(ref custom_id) = profile.custom_version_id {
        let candidate = versions_dir
            .join(custom_id)
            .join(format!("{}.jar", custom_id));
        if let Some(faces) = try_read_panorama_from_jar(&candidate) {
            return Ok(faces);
        }
    }
    let exact = versions_dir
        .join(&profile.mc_version)
        .join(format!("{}.jar", profile.mc_version));
    if let Some(faces) = try_read_panorama_from_jar(&exact) {
        return Ok(faces);
    }

    // 3. Fallback: scan all installed asset indexes (newest first)
    if let Ok(rd) = fs::read_dir(&indexes_dir) {
        let mut idx_files: Vec<(String, PathBuf)> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
            .filter_map(|p| {
                let name = p.file_name()?.to_str()?.to_string();
                Some((name, p))
            })
            .collect();
        idx_files.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, idx_path) in idx_files {
            if let Some(faces) = try_read_panorama_from_asset_index(mc_root, &idx_path) {
                return Ok(faces);
            }
        }
    }

    // 4. Fallback: scan installed version JARs (newest first)
    if let Ok(rd) = fs::read_dir(&versions_dir) {
        let mut candidates: Vec<(String, PathBuf)> = Vec::new();
        for entry in rd.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            if let Some(name) = dir.file_name().and_then(|s| s.to_str()) {
                let jar = dir.join(format!("{}.jar", name));
                if jar.is_file() {
                    candidates.push((name.to_string(), jar));
                }
            }
        }
        candidates.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, jar) in candidates {
            if let Some(faces) = try_read_panorama_from_jar(&jar) {
                return Ok(faces);
            }
        }
    }

    Err("Текстуры панорамы Minecraft не найдены в локальных версиях".into())
}

const OFFICIAL_SKIN_CATALOG: [(&str, &str); 9] = [
    ("steve", "Стив"),
    ("alex", "Алекс"),
    ("ari", "Ари"),
    ("efe", "Эфе"),
    ("kai", "Кай"),
    ("makena", "Макена"),
    ("noor", "Нур"),
    ("sunny", "Санни"),
    ("zuri", "Зури"),
];

fn try_read_official_skins_from_jar(jar_path: &Path) -> Option<Vec<OfficialSkin>> {
    if !jar_path.is_file() {
        return None;
    }
    let file = File::open(jar_path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;
    let mut out = Vec::new();

    for (id, label) in OFFICIAL_SKIN_CATALOG {
        let modern_path = format!("assets/minecraft/textures/entity/player/wide/{}.png", id);
        let legacy_path = format!("assets/minecraft/textures/entity/{}.png", id);
        let mut bytes = Vec::new();
        let mut found = false;
        if let Ok(mut entry) = archive.by_name(&modern_path) {
            if io::Read::read_to_end(&mut entry, &mut bytes).is_ok() {
                found = true;
            }
        }
        if !found {
            bytes.clear();
            if let Ok(mut entry) = archive.by_name(&legacy_path) {
                if io::Read::read_to_end(&mut entry, &mut bytes).is_ok() {
                    found = true;
                }
            }
        }
        if found && bytes.len() >= 100 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
            out.push(OfficialSkin {
                id: id.to_string(),
                name: label.to_string(),
                data_url: format!("data:image/png;base64,{}", encode_base64(&bytes)),
            });
        }
    }

    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Extracts all authentic Mojang default skins (Steve, Alex, Ari, Efe, Kai, Makena, Noor, Sunny, Zuri)
/// directly from the user's locally installed Minecraft client JARs.
pub fn load_official_default_skins(mc_root: &Path) -> Vec<OfficialSkin> {
    let versions_dir = mc_root.join("versions");
    let Ok(rd) = fs::read_dir(&versions_dir) else {
        return Vec::new();
    };
    let mut jars: Vec<(String, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        if let Some(name) = dir.file_name().and_then(|s| s.to_str()) {
            let jar = dir.join(format!("{}.jar", name));
            if jar.is_file() {
                jars.push((name.to_string(), jar));
            }
        }
    }
    // Prefer newest Minecraft versions (26.4.1 / 26.3 have all 9 official skins)
    jars.sort_by(|a, b| b.0.cmp(&a.0));

    let mut best: Vec<OfficialSkin> = Vec::new();
    for (_, jar) in jars {
        if let Some(skins) = try_read_official_skins_from_jar(&jar) {
            if skins.len() == OFFICIAL_SKIN_CATALOG.len() {
                return skins;
            }
            if skins.len() > best.len() {
                best = skins;
            }
        }
    }
    best
}
