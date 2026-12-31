use crate::models::{Account, AppConfig, GlobalSettings, LocalVersionSummary, ModLoader, Profile};
use chrono::Utc;
use md5::{Digest, Md5};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const DEFAULT_SERVER_ADDRESS: &str = "92.6.89.48";

pub fn launcher_root() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("KraftLauncher")
}

pub fn config_path() -> PathBuf {
    launcher_root().join("config.json")
}

pub fn instances_root() -> PathBuf {
    launcher_root().join("instances")
}

pub fn runtimes_root() -> PathBuf {
    launcher_root().join("runtimes")
}

pub fn skins_root() -> PathBuf {
    launcher_root().join("skins")
}

pub fn shared_skins_root() -> PathBuf {
    launcher_root().join("shared_skins")
}

pub fn default_minecraft_root() -> PathBuf {
    let roaming = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    let dot_mc = roaming.join(".minecraft");
    if dot_mc.exists() {
        dot_mc
    } else {
        launcher_root().join("minecraft")
    }
}

/// Deterministic Minecraft offline UUIDv3 matching Mojang's `OfflinePlayer:<username>`
pub fn offline_uuid(username: &str) -> String {
    let input = format!("OfflinePlayer:{}", username);
    let mut hasher = Md5::new();
    hasher.update(input.as_bytes());
    let mut bytes: [u8; 16] = hasher.finalize().into();
    bytes[6] = (bytes[6] & 0x0f) | 0x30; // version 3
    bytes[8] = (bytes[8] & 0x3f) | 0x80; // variant RFC 4122
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3],
        bytes[4], bytes[5],
        bytes[6], bytes[7],
        bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

pub fn ensure_dirs(cfg: &AppConfig) -> Result<(), String> {
    fs::create_dir_all(launcher_root()).map_err(|e| e.to_string())?;
    fs::create_dir_all(instances_root()).map_err(|e| e.to_string())?;
    fs::create_dir_all(runtimes_root()).map_err(|e| e.to_string())?;
    fs::create_dir_all(skins_root()).map_err(|e| e.to_string())?;
    fs::create_dir_all(shared_skins_root()).map_err(|e| e.to_string())?;
    fs::create_dir_all(&cfg.settings.minecraft_root).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn load_config() -> Result<AppConfig, String> {
    let path = config_path();
    let cur_ver = crate::updater::CURRENT_VERSION.to_string();
    if path.exists() {
        let raw = fs::read_to_string(&path).map_err(|e| format!("Failed to read config: {}", e))?;
        let mut cfg: AppConfig =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid config JSON: {}", e))?;
        ensure_dirs(&cfg)?;

        // Cross-version migration (handles upgrades AND downgrades cleanly without losing skins/accounts)
        if cfg.last_launcher_version.as_deref() != Some(cur_ver.as_str()) {
            let _ = fs::remove_dir_all(launcher_root().join("updates"));
            if cfg.settings.update_repo.as_deref().unwrap_or("").trim().is_empty()
                && !crate::updater::DEFAULT_UPDATE_SOURCE.is_empty()
            {
                cfg.settings.update_repo = Some(crate::updater::DEFAULT_UPDATE_SOURCE.to_string());
            }
            for p in &mut cfg.profiles {
                if p.server_address
                    .as_deref()
                    .map(|a| a.contains(DEFAULT_SERVER_ADDRESS))
                    .unwrap_or(false)
                {
                    p.sync_remove_extra = true;
                }
            }
            cfg.last_launcher_version = Some(cur_ver);
            let _ = save_config(&cfg);
        }
        return Ok(cfg);
    }

    let default_acc_id = Uuid::new_v4().to_string();
    let default_username = "Player".to_string();
    let default_profile_id = Uuid::new_v4().to_string();
    let mc_root = default_minecraft_root();
    let default_game_dir = instances_root().join("neoforge-26.3");

    let cfg = AppConfig {
        active_account_id: Some(default_acc_id.clone()),
        active_profile_id: Some(default_profile_id.clone()),
        accounts: vec![Account {
            id: default_acc_id,
            username: default_username.clone(),
            uuid: offline_uuid(&default_username),
            created_at: Utc::now().to_rfc3339(),
            skin_id: Some("steve".to_string()),
            skin_path: None,
        }],
        profiles: vec![Profile {
            id: default_profile_id,
            name: "NeoForge 26.3".to_string(),
            mc_version: "26.3".to_string(),
            loader: ModLoader::Neoforge,
            loader_version: Some("26.3.0.119".to_string()),
            ram_mb: 6144,
            jvm_args: String::new(),
            java_path_override: None,
            server_address: Some(DEFAULT_SERVER_ADDRESS.to_string()),
            auto_connect: true,
            server_sync_url: None,
            sync_remove_extra: true,
            auto_sync_from_server: true,
            game_dir: default_game_dir.to_string_lossy().to_string(),
            custom_version_id: None,
            last_played: None,
            created_at: Utc::now().to_rfc3339(),
        }],
        settings: GlobalSettings {
            default_ram_mb: 6144,
            auto_install_java: true,
            close_on_launch: false,
            minecraft_root: mc_root.to_string_lossy().to_string(),
            turbo_mode: true,
            update_repo: if crate::updater::DEFAULT_UPDATE_SOURCE.is_empty() {
                None
            } else {
                Some(crate::updater::DEFAULT_UPDATE_SOURCE.to_string())
            },
            auto_check_updates: true,
        },
        last_launcher_version: Some(cur_ver),
    };
    ensure_dirs(&cfg)?;
    save_config(&cfg)?;
    Ok(cfg)
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    fs::create_dir_all(launcher_root()).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(config_path(), json).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn sanitize_dir_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    s = s.trim_matches('-').to_string();
    if s.is_empty() {
        Uuid::new_v4().to_string()
    } else {
        s
    }
}

pub fn scan_local_dot_minecraft_versions(mc_root: &Path) -> Vec<LocalVersionSummary> {
    let mut list = Vec::new();
    let versions_dir = mc_root.join("versions");
    let Ok(entries) = fs::read_dir(&versions_dir) else {
        return list;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        let json_path = path.join(format!("{}.json", id));
        if !json_path.exists() {
            continue;
        }

        let detected_loader = if let Ok(raw) = fs::read_to_string(&json_path) {
            if raw.contains("net.neoforged") {
                ModLoader::Neoforge
            } else if raw.contains("net.fabricmc") {
                ModLoader::Fabric
            } else if raw.contains("net.minecraftforge") {
                ModLoader::Forge
            } else {
                ModLoader::Vanilla
            }
        } else {
            ModLoader::Vanilla
        };

        let mods_dir = path.join("mods");
        let mod_count = if mods_dir.exists() {
            fs::read_dir(&mods_dir)
                .map(|rd| {
                    rd.flatten()
                        .filter(|e| {
                            e.file_name()
                                .to_string_lossy()
                                .to_lowercase()
                                .ends_with(".jar")
                        })
                        .count()
                })
                .unwrap_or(0)
        } else {
            0
        };

        list.push(LocalVersionSummary {
            id,
            json_path: json_path.to_string_lossy().to_string(),
            mods_dir: mods_dir.to_string_lossy().to_string(),
            mod_count,
            detected_loader,
        });
    }

    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}
