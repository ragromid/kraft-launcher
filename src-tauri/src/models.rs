use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ModLoader {
    Vanilla,
    Fabric,
    Neoforge,
    Forge,
}

impl ModLoader {
    pub fn as_modrinth_str(&self) -> Option<&'static str> {
        match self {
            ModLoader::Vanilla => None,
            ModLoader::Fabric => Some("fabric"),
            ModLoader::Neoforge => Some("neoforge"),
            ModLoader::Forge => Some("forge"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub username: String,
    pub uuid: String,
    pub created_at: String,
    #[serde(default)]
    pub skin_id: Option<String>,
    #[serde(default)]
    pub skin_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    pub loader: ModLoader,
    pub loader_version: Option<String>,
    pub ram_mb: u32,
    pub jvm_args: String,
    pub java_path_override: Option<String>,
    pub server_address: Option<String>,
    pub auto_connect: bool,
    pub server_sync_url: Option<String>,
    pub sync_remove_extra: bool,
    #[serde(default)]
    pub auto_sync_from_server: bool,
    pub game_dir: String,
    /// Optional path to an imported custom version JSON (e.g. from .minecraft/versions/rrrr)
    pub custom_version_id: Option<String>,
    pub last_played: Option<String>,
    pub created_at: String,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalSettings {
    pub default_ram_mb: u32,
    pub auto_install_java: bool,
    pub close_on_launch: bool,
    pub minecraft_root: String,
    #[serde(default = "default_true")]
    pub turbo_mode: bool,
    #[serde(default)]
    pub update_repo: Option<String>,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub active_account_id: Option<String>,
    pub active_profile_id: Option<String>,
    pub accounts: Vec<Account>,
    pub profiles: Vec<Profile>,
    pub settings: GlobalSettings,
    #[serde(default)]
    pub last_launcher_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaInstallation {
    pub major: u32,
    pub version_string: String,
    pub path: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McVersionInfo {
    pub id: String,
    pub version_type: String,
    pub release_time: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderVersionInfo {
    pub version: String,
    pub stable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledMod {
    pub filename: String,
    pub path: String,
    pub size_bytes: u64,
    pub enabled: bool,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthProjectHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub categories: Vec<String>,
    pub latest_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthVersionInfo {
    pub id: String,
    pub name: String,
    pub version_number: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub filename: String,
    pub download_url: String,
    pub size: u64,
    pub dependencies: Vec<ModrinthDep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthDep {
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    pub dependency_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSyncManifest {
    pub name: String,
    pub mc_version: String,
    pub loader: ModLoader,
    pub loader_version: Option<String>,
    pub server_address: Option<String>,
    pub mods: Vec<ServerSyncEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSyncEntry {
    pub filename: String,
    pub url: Option<String>,
    pub sha256: String,
    pub size_bytes: Option<u64>,
    pub required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncDiffItem {
    pub filename: String,
    pub status: String, // "matched" | "missing" | "outdated" | "extra"
    pub url: Option<String>,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCheckResult {
    pub manifest: ServerSyncManifest,
    pub items: Vec<SyncDiffItem>,
    pub missing_count: usize,
    pub outdated_count: usize,
    pub extra_count: usize,
    pub matched_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportManifestResult {
    pub path: String,
    pub total_mods: usize,
    pub resolved_count: usize,
    pub unresolved_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncHostStatus {
    pub running: bool,
    pub profile_id: Option<String>,
    pub profile_name: Option<String>,
    pub port: u16,
    pub urls: Vec<String>,
    pub active_mods: usize,
    pub served_requests: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerModInfo {
    pub mod_id: String,
    pub version: Option<String>,
    pub installed: bool,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerQueryResult {
    pub address: String,
    pub resolved_host: String,
    pub resolved_port: u16,
    pub online: bool,
    pub latency_ms: u64,
    pub version_name: String,
    pub protocol: i32,
    pub motd: String,
    pub players_online: i64,
    pub players_max: i64,
    pub favicon: Option<String>,
    pub detected_loader: Option<String>,
    pub detected_mc_version: Option<String>,
    pub mods: Vec<ServerModInfo>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialSkin {
    pub id: String,
    pub name: String,
    pub data_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchCompatibilityCheck {
    pub compatible: bool,
    pub server_online: bool,
    pub server_address: Option<String>,
    pub client_mc_version: String,
    pub client_loader: ModLoader,
    pub server_mc_version: Option<String>,
    pub server_loader: Option<ModLoader>,
    pub reason: Option<String>,
    pub matching_profile_id: Option<String>,
    pub matching_profile_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerModSyncOutcome {
    pub installed: Vec<String>,
    pub already_present: Vec<String>,
    pub not_found: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchProgressEvent {
    pub stage: String,
    pub message: String,
    pub current: u64,
    pub total: u64,
    pub percent: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLogEvent {
    pub profile_id: String,
    pub stream: String, // "stdout" | "stderr" | "system"
    pub line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalVersionSummary {
    pub id: String,
    pub json_path: String,
    pub mods_dir: String,
    pub mod_count: usize,
    pub detected_loader: ModLoader,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherUpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_notes: String,
    pub published_at: Option<String>,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub sha256: Option<String>,
    pub release_page_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressEvent {
    pub stage: String,
    pub message: String,
    pub downloaded: u64,
    pub total: u64,
    pub percent: f32,
}
