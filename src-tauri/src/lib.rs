mod config;
mod java_manager;
mod loaders;
mod minecraft;
mod modrinth;
mod models;
mod server_query;
mod server_sync;
mod updater;

use chrono::Utc;
use minecraft::RunningGameState;
use models::{
    Account, AppConfig, ExportManifestResult, GameLogEvent, GlobalSettings, InstalledMod,
    JavaInstallation, LaunchCompatibilityCheck, LauncherUpdateInfo, LoaderVersionInfo,
    LocalVersionSummary, McVersionInfo, ModLoader, ModrinthProjectHit, OfficialSkin, Profile,
    ServerModSyncOutcome, ServerQueryResult, SyncCheckResult, SyncHostStatus,
};
use server_sync::SyncHostState;
use std::path::PathBuf;
use std::process::Command;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

#[tauri::command]
fn get_config() -> Result<AppConfig, String> {
    config::load_config()
}

#[tauri::command]
fn save_settings(settings: GlobalSettings) -> Result<AppConfig, String> {
    let mut cfg = config::load_config()?;
    cfg.settings = settings;
    config::ensure_dirs(&cfg)?;
    config::save_config(&cfg)?;
    Ok(cfg)
}

#[tauri::command]
fn add_account(username: String) -> Result<AppConfig, String> {
    let clean = username.trim().to_string();
    if clean.len() < 3 || clean.len() > 16 {
        return Err("Никнейм должен содержать от 3 до 16 символов".into());
    }
    if !clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("Разрешены только латинские буквы, цифры и '_'".into());
    }
    let mut cfg = config::load_config()?;
    if cfg
        .accounts
        .iter()
        .any(|a| a.username.eq_ignore_ascii_case(&clean))
    {
        return Err("Аккаунт с таким ником уже существует".into());
    }
    let id = Uuid::new_v4().to_string();
    let acc = Account {
        id: id.clone(),
        uuid: config::offline_uuid(&clean),
        username: clean,
        created_at: Utc::now().to_rfc3339(),
        skin_id: Some("steve".to_string()),
        skin_path: None,
    };
    cfg.accounts.push(acc);
    cfg.active_account_id = Some(id);
    config::save_config(&cfg)?;
    Ok(cfg)
}

#[tauri::command]
fn delete_account(account_id: String) -> Result<AppConfig, String> {
    let mut cfg = config::load_config()?;
    if cfg.accounts.len() <= 1 {
        return Err("Нельзя удалить единственный аккаунт".into());
    }
    cfg.accounts.retain(|a| a.id != account_id);
    if cfg.active_account_id.as_deref() == Some(account_id.as_str()) {
        cfg.active_account_id = cfg.accounts.first().map(|a| a.id.clone());
    }
    config::save_config(&cfg)?;
    Ok(cfg)
}

#[tauri::command]
fn set_active_account(account_id: String) -> Result<AppConfig, String> {
    let mut cfg = config::load_config()?;
    if !cfg.accounts.iter().any(|a| a.id == account_id) {
        return Err("Аккаунт не найден".into());
    }
    cfg.active_account_id = Some(account_id);
    config::save_config(&cfg)?;
    Ok(cfg)
}

fn decode_base64_str(input: &str) -> Result<Vec<u8>, String> {
    let clean = input
        .split_once(',')
        .map(|(_, b)| b)
        .unwrap_or(input)
        .trim();
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for b in clean.bytes() {
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return Err("Некорректные данные PNG (base64)".into()),
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

#[tauri::command]
fn set_account_skin(
    account_id: String,
    skin_id: String,
    png_base64: String,
) -> Result<AppConfig, String> {
    let mut cfg = config::load_config()?;
    let bytes = decode_base64_str(&png_base64)?;
    if bytes.len() < 8 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("Файл скина должен быть в формате PNG".into());
    }
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("Файл скина слишком большой (максимум 2 МБ)".into());
    }
    let skins_dir = config::skins_root();
    std::fs::create_dir_all(&skins_dir).map_err(|e| e.to_string())?;
    let skin_file = skins_dir.join(format!("{}.png", account_id));
    std::fs::write(&skin_file, &bytes).map_err(|e| e.to_string())?;

    let Some(acc) = cfg.accounts.iter_mut().find(|a| a.id == account_id) else {
        return Err("Аккаунт не найден".into());
    };
    let shared_dir = config::shared_skins_root();
    if std::fs::create_dir_all(&shared_dir).is_ok() {
        let _ = std::fs::write(
            shared_dir.join(format!("{}.png", acc.username.to_lowercase())),
            &bytes,
        );
    }
    acc.skin_id = Some(skin_id);
    acc.skin_path = Some(skin_file.to_string_lossy().to_string());
    config::save_config(&cfg)?;
    Ok(cfg)
}

#[tauri::command]
fn get_account_skin(account_id: String) -> Result<Option<String>, String> {
    let cfg = config::load_config()?;
    let Some(acc) = cfg.accounts.iter().find(|a| a.id == account_id) else {
        return Ok(None);
    };
    let Some(ref path) = acc.skin_path else {
        return Ok(None);
    };
    let p = PathBuf::from(path);
    if !p.is_file() {
        return Ok(None);
    }
    let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
    Ok(Some(format!(
        "data:image/png;base64,{}",
        minecraft::encode_base64(&bytes)
    )))
}

#[tauri::command]
fn create_profile(
    name: String,
    mc_version: String,
    loader: ModLoader,
    loader_version: Option<String>,
    ram_mb: Option<u32>,
    server_address: Option<String>,
    auto_connect: Option<bool>,
) -> Result<AppConfig, String> {
    let clean_name = name.trim().to_string();
    if clean_name.is_empty() {
        return Err("Введите название профиля".into());
    }
    let mut cfg = config::load_config()?;
    let id = Uuid::new_v4().to_string();
    let folder_name = format!(
        "{}-{}",
        config::sanitize_dir_name(&clean_name),
        &id[..6]
    );
    let game_dir = config::instances_root().join(folder_name);
    std::fs::create_dir_all(game_dir.join("mods")).map_err(|e| e.to_string())?;

    let profile = Profile {
        id: id.clone(),
        name: clean_name,
        mc_version,
        loader,
        loader_version: loader_version.filter(|s| !s.trim().is_empty()),
        ram_mb: ram_mb.unwrap_or(cfg.settings.default_ram_mb),
        jvm_args: String::new(),
        java_path_override: None,
        server_address: server_address.filter(|s| !s.trim().is_empty()),
        auto_connect: auto_connect.unwrap_or(false),
        server_sync_url: None,
        sync_remove_extra: false,
        auto_sync_from_server: false,
        game_dir: game_dir.to_string_lossy().to_string(),
        custom_version_id: None,
        last_played: None,
        created_at: Utc::now().to_rfc3339(),
    };
    cfg.profiles.push(profile);
    cfg.active_profile_id = Some(id);
    config::save_config(&cfg)?;
    Ok(cfg)
}

#[tauri::command]
fn update_profile(profile: Profile) -> Result<AppConfig, String> {
    let mut cfg = config::load_config()?;
    let Some(existing) = cfg.profiles.iter_mut().find(|p| p.id == profile.id) else {
        return Err("Профиль не найден".into());
    };
    *existing = profile;
    config::save_config(&cfg)?;
    Ok(cfg)
}

#[tauri::command]
fn delete_profile(profile_id: String) -> Result<AppConfig, String> {
    let mut cfg = config::load_config()?;
    cfg.profiles.retain(|p| p.id != profile_id);
    if cfg.active_profile_id.as_deref() == Some(profile_id.as_str()) {
        cfg.active_profile_id = cfg.profiles.first().map(|p| p.id.clone());
    }
    config::save_config(&cfg)?;
    Ok(cfg)
}

#[tauri::command]
fn set_active_profile(profile_id: String) -> Result<AppConfig, String> {
    let mut cfg = config::load_config()?;
    if !cfg.profiles.iter().any(|p| p.id == profile_id) {
        return Err("Профиль не найден".into());
    }
    cfg.active_profile_id = Some(profile_id);
    config::save_config(&cfg)?;
    Ok(cfg)
}

#[tauri::command]
fn scan_local_versions() -> Result<Vec<LocalVersionSummary>, String> {
    let cfg = config::load_config()?;
    let mc_root = PathBuf::from(&cfg.settings.minecraft_root);
    Ok(config::scan_local_dot_minecraft_versions(&mc_root))
}

#[tauri::command]
fn import_local_version(version_id: String, mc_version_hint: String) -> Result<AppConfig, String> {
    let mut cfg = config::load_config()?;
    let mc_root = PathBuf::from(&cfg.settings.minecraft_root);
    let ver_dir = mc_root.join("versions").join(&version_id);
    let json_path = ver_dir.join(format!("{}.json", version_id));
    if !json_path.exists() {
        return Err(format!("Файл {} не найден", json_path.display()));
    }
    let raw = std::fs::read_to_string(&json_path).map_err(|e| e.to_string())?;
    let loader = if raw.contains("net.neoforged") {
        ModLoader::Neoforge
    } else if raw.contains("net.fabricmc") {
        ModLoader::Fabric
    } else if raw.contains("net.minecraftforge") {
        ModLoader::Forge
    } else {
        ModLoader::Vanilla
    };
    let id = Uuid::new_v4().to_string();
    let profile = Profile {
        id: id.clone(),
        name: format!("{} (импорт)", version_id),
        mc_version: if mc_version_hint.trim().is_empty() {
            version_id.clone()
        } else {
            mc_version_hint
        },
        loader,
        loader_version: None,
        ram_mb: cfg.settings.default_ram_mb,
        jvm_args: String::new(),
        java_path_override: None,
        server_address: None,
        auto_connect: false,
        server_sync_url: None,
        sync_remove_extra: false,
        auto_sync_from_server: false,
        game_dir: ver_dir.to_string_lossy().to_string(),
        custom_version_id: Some(version_id),
        last_played: None,
        created_at: Utc::now().to_rfc3339(),
    };
    cfg.profiles.push(profile);
    cfg.active_profile_id = Some(id);
    config::save_config(&cfg)?;
    Ok(cfg)
}

#[tauri::command]
async fn get_mc_versions(include_snapshots: bool) -> Result<Vec<McVersionInfo>, String> {
    minecraft::fetch_mc_versions(include_snapshots).await
}

#[tauri::command]
async fn get_loader_versions(
    loader: ModLoader,
    mc_version: String,
) -> Result<Vec<LoaderVersionInfo>, String> {
    loaders::list_loader_versions(&loader, &mc_version).await
}

#[tauri::command]
fn list_java_installations() -> Vec<JavaInstallation> {
    java_manager::discover_java_installations()
}

#[tauri::command]
async fn install_java(app: AppHandle, major: u32) -> Result<JavaInstallation, String> {
    java_manager::install_adoptium_java(Some(&app), major).await
}

fn loader_display_name(loader: &ModLoader) -> &'static str {
    match loader {
        ModLoader::Vanilla => "Vanilla",
        ModLoader::Fabric => "Fabric",
        ModLoader::Neoforge => "NeoForge",
        ModLoader::Forge => "Forge",
    }
}

async fn evaluate_profile_compatibility(
    cfg: &AppConfig,
    profile: &Profile,
) -> LaunchCompatibilityCheck {
    let mut server_online = false;
    let mut server_mc_version: Option<String> = None;
    let mut server_loader: Option<ModLoader> = None;

    // 1. Check sync manifest if configured (has authoritative mcVersion + loader)
    if let Some(ref sync_url) = profile.server_sync_url {
        if !sync_url.trim().is_empty() {
            if let Ok(manifest) = server_sync::fetch_manifest(sync_url).await {
                server_online = true;
                server_mc_version = Some(manifest.mc_version);
                server_loader = Some(manifest.loader);
            }
        }
    }

    // 1b. Auto-discover companion Kraft Sync host on :25580 from server_address (non-blocking)
    if server_loader.is_none() || server_mc_version.is_none() {
        if let Some(ref addr) = profile.server_address {
            if let Some(auto_url) = server_sync::default_server_manifest_url(addr) {
                if let Some(manifest) = server_sync::probe_manifest(&auto_url).await {
                    server_online = true;
                    if server_mc_version.is_none() {
                        server_mc_version = Some(manifest.mc_version);
                    }
                    if server_loader.is_none() {
                        server_loader = Some(manifest.loader);
                    }
                }
            }
        }
    }

    // 2. Query live Minecraft server if address is set and we still need loader/version
    if let Some(ref addr) = profile.server_address {
        if !addr.trim().is_empty() && (server_loader.is_none() || server_mc_version.is_none()) {
            if let Ok(res) = server_query::query_minecraft_server(profile, addr).await {
                if res.online {
                    server_online = true;
                    if server_mc_version.is_none() {
                        server_mc_version = res.detected_mc_version;
                    }
                    if server_loader.is_none() {
                        server_loader = res
                            .detected_loader
                            .as_deref()
                            .map(server_query::parse_loader_str);
                    }
                }
            }
        }
    }

    // 3. Determine conflict:
    // - Loader conflict: server requires a mod loader (NeoForge/Fabric/Forge) and client uses a different loader (e.g. Vanilla or another loader)
    // - Version conflict: server runs a different Minecraft version than the client profile
    let loader_conflict = match &server_loader {
        Some(srv_l) if *srv_l != ModLoader::Vanilla => *srv_l != profile.loader,
        _ => false,
    };
    let version_conflict = match &server_mc_version {
        Some(srv_v) if !srv_v.is_empty() => srv_v.trim() != profile.mc_version.trim(),
        _ => false,
    };

    let compatible = !loader_conflict && !version_conflict;
    let reason = if !compatible {
        let srv_l_str = server_loader
            .as_ref()
            .map(loader_display_name)
            .unwrap_or("Unknown");
        let srv_v_str = server_mc_version
            .as_deref()
            .unwrap_or(&profile.mc_version);
        if loader_conflict && version_conflict {
            Some(format!(
                "На сервере используется {} {}, а в твоём профиле выбран {} {}. Запуск остановлен, чтобы не было ошибки подключения.",
                srv_l_str,
                srv_v_str,
                loader_display_name(&profile.loader),
                profile.mc_version
            ))
        } else if loader_conflict {
            Some(format!(
                "Конфликт загрузчика: на сервере стоит {}, а у тебя выбран {}. Переключись на {} перед входом.",
                srv_l_str,
                loader_display_name(&profile.loader),
                srv_l_str
            ))
        } else {
            Some(format!(
                "Конфликт версии Minecraft: на сервере версия {}, а в профиле выбрана {}.",
                srv_v_str, profile.mc_version
            ))
        }
    } else {
        None
    };

    // Check if user already has a matching profile we can switch to instantaneously
    let target_loader = server_loader.clone().unwrap_or_else(|| profile.loader.clone());
    let target_ver = server_mc_version
        .clone()
        .unwrap_or_else(|| profile.mc_version.clone());
    let matching = cfg
        .profiles
        .iter()
        .find(|p| p.id != profile.id && p.loader == target_loader && p.mc_version == target_ver);

    LaunchCompatibilityCheck {
        compatible,
        server_online,
        server_address: profile.server_address.clone(),
        client_mc_version: profile.mc_version.clone(),
        client_loader: profile.loader.clone(),
        server_mc_version,
        server_loader,
        reason,
        matching_profile_id: matching.map(|p| p.id.clone()),
        matching_profile_name: matching.map(|p| p.name.clone()),
    }
}

#[tauri::command]
async fn check_launch_compatibility(
    profile_id: String,
) -> Result<LaunchCompatibilityCheck, String> {
    let cfg = config::load_config()?;
    let profile = cfg
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or_else(|| "Профиль не найден".to_string())?;
    Ok(evaluate_profile_compatibility(&cfg, &profile).await)
}

/// Automatically switches to an existing matching profile or creates a brand-new one
/// with the exact Minecraft version + mod loader required by the server.
#[tauri::command]
async fn prepare_profile_for_server(
    server_address: String,
    mc_version: Option<String>,
    loader: Option<ModLoader>,
    server_sync_url: Option<String>,
) -> Result<AppConfig, String> {
    let mut cfg = config::load_config()?;
    let clean_addr = server_address.trim().to_string();
    let clean_addr_opt = if clean_addr.is_empty() {
        None
    } else {
        Some(clean_addr.clone())
    };
    let clean_sync_opt = server_sync_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let active_fallback = cfg
        .profiles
        .iter()
        .find(|p| cfg.active_profile_id.as_deref() == Some(p.id.as_str()))
        .or_else(|| cfg.profiles.first())
        .cloned();

    let target_ver = mc_version
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| active_fallback.as_ref().map(|p| p.mc_version.clone()))
        .unwrap_or_else(|| "26.4.1".into());
    let target_loader = loader
        .or_else(|| active_fallback.as_ref().map(|p| p.loader.clone()))
        .unwrap_or(ModLoader::Vanilla);

    // 1. Reuse an existing matching profile if present (preserves existing mods & saves!)
    if let Some(existing) = cfg
        .profiles
        .iter_mut()
        .find(|p| p.mc_version == target_ver && p.loader == target_loader)
    {
        if clean_addr_opt.is_some() {
            existing.server_address = clean_addr_opt;
            existing.auto_connect = true;
            existing.auto_sync_from_server = true;
        }
        if clean_sync_opt.is_some() {
            existing.server_sync_url = clean_sync_opt;
        }
        let existing_id = existing.id.clone();
        cfg.active_profile_id = Some(existing_id);
        config::save_config(&cfg)?;
        return Ok(cfg);
    }

    // 2. Otherwise auto-fetch latest stable loader version and create a ready-to-play profile
    let loader_version = if target_loader == ModLoader::Vanilla {
        None
    } else {
        loaders::list_loader_versions(&target_loader, &target_ver)
            .await
            .ok()
            .and_then(|list| {
                list.iter()
                    .find(|v| v.stable)
                    .or_else(|| list.first())
                    .map(|v| v.version.clone())
            })
    };

    let host_label = clean_addr
        .split(':')
        .next()
        .unwrap_or("")
        .split('.')
        .next()
        .unwrap_or("")
        .trim();
    let profile_name = if !host_label.is_empty() {
        format!(
            "{} {} ({})",
            loader_display_name(&target_loader),
            target_ver,
            host_label
        )
    } else {
        format!("{} {}", loader_display_name(&target_loader), target_ver)
    };

    let id = Uuid::new_v4().to_string();
    let folder_name = format!(
        "{}-{}",
        config::sanitize_dir_name(&profile_name),
        &id[..6]
    );
    let game_dir = config::instances_root().join(folder_name);
    std::fs::create_dir_all(game_dir.join("mods")).map_err(|e| e.to_string())?;

    let profile = Profile {
        id: id.clone(),
        name: profile_name,
        mc_version: target_ver,
        loader: target_loader,
        loader_version,
        ram_mb: cfg.settings.default_ram_mb.max(6144),
        jvm_args: String::new(),
        java_path_override: None,
        server_address: clean_addr_opt.clone(),
        auto_connect: clean_addr_opt.is_some(),
        server_sync_url: clean_sync_opt,
        sync_remove_extra: true,
        auto_sync_from_server: clean_addr_opt.is_some(),
        game_dir: game_dir.to_string_lossy().to_string(),
        custom_version_id: None,
        last_played: None,
        created_at: Utc::now().to_rfc3339(),
    };
    cfg.profiles.push(profile);
    cfg.active_profile_id = Some(id);
    config::save_config(&cfg)?;
    Ok(cfg)
}

#[tauri::command]
async fn launch_game(
    app: AppHandle,
    profile_id: String,
    state: State<'_, RunningGameState>,
    host_state: State<'_, SyncHostState>,
) -> Result<(), String> {
    // Check if already running
    {
        let guard = state.child.lock().map_err(|e| e.to_string())?;
        if guard.is_some() {
            return Err("Игра уже запущена. Остановите текущий процесс перед новым запуском.".into());
        }
    }

    let mut cfg = config::load_config()?;
    let profile = cfg
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or_else(|| "Профиль не найден".to_string())?;
    let account = cfg
        .accounts
        .iter()
        .find(|a| cfg.active_account_id.as_deref() == Some(a.id.as_str()))
        .or_else(|| cfg.accounts.first())
        .cloned()
        .ok_or_else(|| "Не выбран аккаунт".to_string())?;

    // Hard pre-launch safety guard: never allow launching into a server with a conflicting loader or version
    let compat = evaluate_profile_compatibility(&cfg, &profile).await;
    if !compat.compatible {
        return Err(compat.reason.unwrap_or_else(|| {
            "Конфликт загрузчика или версии Minecraft с сервером. Переключите профиль на нужный загрузчик.".into()
        }));
    }

    // 1. Auto-sync from Host / Manifest URL if configured, otherwise probe server's :25580 companion sync
    let mut effective_sync_url: Option<String> = None;
    if let Some(ref sync_url) = profile.server_sync_url {
        if !sync_url.trim().is_empty() {
            let _ = server_sync::apply_server_sync(
                &app,
                &profile,
                sync_url,
                profile.sync_remove_extra,
            )
            .await?;
            effective_sync_url = Some(sync_url.clone());
        }
    }
    if effective_sync_url.is_none() {
        if let Some(ref addr) = profile.server_address {
            if let Some(auto_url) = server_sync::default_server_manifest_url(addr) {
                if server_sync::probe_manifest(&auto_url).await.is_some() {
                    let msg = server_sync::apply_server_sync(
                        &app,
                        &profile,
                        &auto_url,
                        profile.sync_remove_extra,
                    )
                    .await?;
                    let _ = app.emit(
                        "game-log",
                        GameLogEvent {
                            profile_id: profile.id.clone(),
                            stream: "system".into(),
                            line: format!("Автосинхронизация модов с {}: {}", auto_url, msg),
                        },
                    );
                    effective_sync_url = Some(auto_url);
                }
            }
        }
    }

    // 2. Fallback: query Minecraft server & auto-download missing mods from Modrinth
    // ONLY when companion Kraft Sync (:25580 / server_sync_url) did not already sync the profile.
    if effective_sync_url.is_none() {
        if let Some(ref addr) = profile.server_address {
            if !addr.trim().is_empty() {
                match server_query::sync_mods_from_server(&app, &profile, addr).await {
                    Ok(outcome) => {
                        let _ = app.emit(
                            "game-log",
                            GameLogEvent {
                                profile_id: profile.id.clone(),
                                stream: "system".into(),
                                line: format!(
                                    "Сервер {}: скачано модов {}, уже есть {}, не найдено на Modrinth {}",
                                    addr.trim(),
                                    outcome.installed.len(),
                                    outcome.already_present.len(),
                                    outcome.not_found.len()
                                ),
                            },
                        );
                    }
                    Err(err) => {
                        let _ = app.emit(
                            "game-log",
                            GameLogEvent {
                                profile_id: profile.id.clone(),
                                stream: "system".into(),
                                line: format!("Опрос сервера пропущен: {}", err),
                            },
                        );
                    }
                }
            }
        }
    }

    // Resolve shared skin hub URL (explicit sync URL, auto-discovered :25580 hub, or local Live Host)
    let mut skin_hub_root: Option<String> = None;
    if let Some(ref sync_url) = effective_sync_url {
        if let Some(hub) = server_sync::derive_skin_hub_root(sync_url) {
            if let Some(ref skin_path) = account.skin_path {
                server_sync::upload_skin_to_hub(&hub, &account.username, std::path::Path::new(skin_path)).await;
            }
            skin_hub_root = Some(hub);
        }
    }
    if skin_hub_root.is_none() {
        if let Ok(st) = server_sync::get_sync_host_status(&host_state) {
            if st.running {
                if let Some(ref skin_path) = account.skin_path {
                    let shared_dir = config::shared_skins_root();
                    let _ = std::fs::create_dir_all(&shared_dir);
                    let _ = std::fs::copy(
                        skin_path,
                        shared_dir.join(format!("{}.png", account.username.to_lowercase())),
                    );
                }
                skin_hub_root = Some(format!("http://127.0.0.1:{}/skins/", st.port));
            }
        }
    }

    // Update last_played
    if let Some(p) = cfg.profiles.iter_mut().find(|p| p.id == profile_id) {
        p.last_played = Some(Utc::now().to_rfc3339());
    }
    let _ = config::save_config(&cfg);

    minecraft::launch_profile(
        app,
        profile,
        account,
        cfg.settings,
        state.child.clone(),
        skin_hub_root,
    )
    .await
}

#[tauri::command]
fn stop_game(state: State<'_, RunningGameState>) -> Result<(), String> {
    let mut guard = state.child.lock().map_err(|e| e.to_string())?;
    if let Some((_, mut child)) = guard.take() {
        let _ = child.kill();
    }
    Ok(())
}

#[tauri::command]
fn get_running_profile_id(state: State<'_, RunningGameState>) -> Option<String> {
    let guard = state.child.lock().ok()?;
    guard.as_ref().map(|(id, _)| id.clone())
}

#[tauri::command]
fn list_profile_mods(profile_id: String) -> Result<Vec<InstalledMod>, String> {
    let cfg = config::load_config()?;
    let p = cfg
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| "Профиль не найден".to_string())?;
    modrinth::list_installed_mods(&p.game_dir, false)
}

#[tauri::command]
fn toggle_profile_mod(mod_path: String) -> Result<bool, String> {
    modrinth::toggle_mod(&mod_path)
}

#[tauri::command]
fn delete_profile_mod(mod_path: String) -> Result<(), String> {
    modrinth::delete_mod(&mod_path)
}

#[tauri::command]
async fn search_modrinth_mods(
    query: String,
    mc_version: String,
    loader: ModLoader,
) -> Result<Vec<ModrinthProjectHit>, String> {
    modrinth::search_modrinth(&query, &mc_version, &loader, 24).await
}

#[tauri::command]
async fn install_modrinth_mod(
    profile_id: String,
    project_id: String,
    install_deps: bool,
) -> Result<Vec<String>, String> {
    let cfg = config::load_config()?;
    let p = cfg
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| "Профиль не найден".to_string())?;
    modrinth::install_modrinth_mod(&p.game_dir, &project_id, &p.mc_version, &p.loader, install_deps)
        .await
}

#[tauri::command]
async fn install_fps_pack(profile_id: String) -> Result<Vec<String>, String> {
    let cfg = config::load_config()?;
    let p = cfg
        .profiles
        .into_iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| "Профиль не найден".to_string())?;
    modrinth::install_fps_pack(&p.game_dir, &p.mc_version, &p.loader).await
}

#[tauri::command]
async fn check_server_sync(
    profile_id: String,
    manifest_url: String,
) -> Result<SyncCheckResult, String> {
    let cfg = config::load_config()?;
    let p = cfg
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| "Профиль не найден".to_string())?;
    server_sync::check_server_sync(p, &manifest_url).await
}

#[tauri::command]
async fn apply_server_sync(
    app: AppHandle,
    profile_id: String,
    manifest_url: String,
    disable_extra: bool,
) -> Result<String, String> {
    let cfg = config::load_config()?;
    let p = cfg
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| "Профиль не найден".to_string())?;
    server_sync::apply_server_sync(&app, p, &manifest_url, disable_extra).await
}

#[tauri::command]
async fn export_server_manifest(profile_id: String) -> Result<ExportManifestResult, String> {
    let cfg = config::load_config()?;
    let p = cfg
        .profiles
        .into_iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| "Профиль не найден".to_string())?;
    server_sync::export_server_manifest(&p).await
}

#[tauri::command]
async fn start_sync_host(
    profile_id: String,
    port: u16,
    state: State<'_, SyncHostState>,
) -> Result<SyncHostStatus, String> {
    server_sync::start_sync_host(&state, profile_id, port).await
}

#[tauri::command]
fn stop_sync_host(state: State<'_, SyncHostState>) -> Result<SyncHostStatus, String> {
    server_sync::stop_sync_host(&state)
}

#[tauri::command]
fn get_sync_host_status(state: State<'_, SyncHostState>) -> Result<SyncHostStatus, String> {
    server_sync::get_sync_host_status(&state)
}

#[tauri::command]
async fn query_minecraft_server(
    profile_id: String,
    address: String,
) -> Result<ServerQueryResult, String> {
    let cfg = config::load_config()?;
    let p = cfg
        .profiles
        .into_iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| "Профиль не найден".to_string())?;
    server_query::query_minecraft_server(&p, &address).await
}

#[tauri::command]
async fn sync_mods_from_server(
    app: AppHandle,
    profile_id: String,
    address: String,
) -> Result<ServerModSyncOutcome, String> {
    let cfg = config::load_config()?;
    let p = cfg
        .profiles
        .into_iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| "Профиль не найден".to_string())?;
    server_query::sync_mods_from_server(&app, &p, &address).await
}

#[tauri::command]
async fn get_profile_panorama(profile_id: String) -> Result<Vec<String>, String> {
    let cfg = config::load_config()?;
    let mc_root = PathBuf::from(&cfg.settings.minecraft_root);
    let profile = cfg
        .profiles
        .into_iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| "Профиль не найден".to_string())?;
    tokio::task::spawn_blocking(move || minecraft::load_profile_panorama(&mc_root, &profile))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_official_default_skins() -> Result<Vec<OfficialSkin>, String> {
    let cfg = config::load_config()?;
    let mc_root = PathBuf::from(&cfg.settings.minecraft_root);
    tokio::task::spawn_blocking(move || minecraft::load_official_default_skins(&mc_root))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_launcher_version() -> String {
    updater::CURRENT_VERSION.to_string()
}

#[tauri::command]
async fn check_launcher_update(
    source_override: Option<String>,
) -> Result<LauncherUpdateInfo, String> {
    let cfg = config::load_config()?;
    let source = source_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            cfg.settings
                .update_repo
                .as_deref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            let def = updater::DEFAULT_UPDATE_SOURCE.trim();
            if def.is_empty() {
                None
            } else {
                Some(def.to_string())
            }
        })
        .unwrap_or_default();
    updater::check_for_update(&source).await
}

#[tauri::command]
async fn install_launcher_update(
    app: AppHandle,
    download_url: String,
    asset_name: Option<String>,
    sha256: Option<String>,
) -> Result<(), String> {
    updater::download_and_apply_update(
        &app,
        &download_url,
        asset_name.as_deref(),
        sha256.as_deref(),
    )
    .await
}

#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(&p)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    updater::cleanup_old_update_backup();
    tauri::Builder::default()
        .manage(RunningGameState::default())
        .manage(SyncHostState::default())
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_settings,
            add_account,
            delete_account,
            set_active_account,
            set_account_skin,
            get_account_skin,
            create_profile,
            update_profile,
            delete_profile,
            set_active_profile,
            scan_local_versions,
            import_local_version,
            get_mc_versions,
            get_loader_versions,
            list_java_installations,
            install_java,
            launch_game,
            stop_game,
            get_running_profile_id,
            list_profile_mods,
            toggle_profile_mod,
            delete_profile_mod,
            search_modrinth_mods,
            install_modrinth_mod,
            install_fps_pack,
            check_server_sync,
            apply_server_sync,
            export_server_manifest,
            start_sync_host,
            stop_sync_host,
            get_sync_host_status,
            query_minecraft_server,
            sync_mods_from_server,
            check_launch_compatibility,
            prepare_profile_for_server,
            get_profile_panorama,
            get_official_default_skins,
            get_launcher_version,
            check_launcher_update,
            install_launcher_update,
            open_folder,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Kraft Launcher");
}
