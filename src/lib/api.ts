import { invoke } from "@tauri-apps/api/core";
import type {
  AppConfig,
  ExportManifestResult,
  GlobalSettings,
  InstalledMod,
  JavaInstallation,
  LaunchCompatibilityCheck,
  LauncherUpdateInfo,
  LoaderVersionInfo,
  LocalVersionSummary,
  McVersionInfo,
  ModLoader,
  ModrinthProjectHit,
  OfficialSkin,
  Profile,
  ServerModSyncOutcome,
  ServerQueryResult,
  SyncCheckResult,
  SyncHostStatus,
} from "./types";

export const api = {
  getConfig: () => invoke<AppConfig>("get_config"),
  saveSettings: (settings: GlobalSettings) => invoke<AppConfig>("save_settings", { settings }),
  addAccount: (username: string) => invoke<AppConfig>("add_account", { username }),
  deleteAccount: (accountId: string) => invoke<AppConfig>("delete_account", { accountId }),
  setActiveAccount: (accountId: string) => invoke<AppConfig>("set_active_account", { accountId }),
  setAccountSkin: (accountId: string, skinId: string, pngBase64: string) =>
    invoke<AppConfig>("set_account_skin", { accountId, skinId, pngBase64 }),
  getAccountSkin: (accountId: string) =>
    invoke<string | null>("get_account_skin", { accountId }),

  createProfile: (params: {
    name: string;
    mcVersion: string;
    loader: ModLoader;
    loaderVersion?: string | null;
    ramMb?: number;
    serverAddress?: string | null;
    autoConnect?: boolean;
  }) =>
    invoke<AppConfig>("create_profile", {
      name: params.name,
      mcVersion: params.mcVersion,
      loader: params.loader,
      loaderVersion: params.loaderVersion ?? null,
      ramMb: params.ramMb ?? null,
      serverAddress: params.serverAddress ?? null,
      autoConnect: params.autoConnect ?? false,
    }),

  updateProfile: (profile: Profile) => invoke<AppConfig>("update_profile", { profile }),
  deleteProfile: (profileId: string) => invoke<AppConfig>("delete_profile", { profileId }),
  setActiveProfile: (profileId: string) => invoke<AppConfig>("set_active_profile", { profileId }),

  scanLocalVersions: () => invoke<LocalVersionSummary[]>("scan_local_versions"),
  importLocalVersion: (versionId: string, mcVersionHint: string) =>
    invoke<AppConfig>("import_local_version", { versionId, mcVersionHint }),

  getMcVersions: (includeSnapshots: boolean) =>
    invoke<McVersionInfo[]>("get_mc_versions", { includeSnapshots }),
  getLoaderVersions: (loader: ModLoader, mcVersion: string) =>
    invoke<LoaderVersionInfo[]>("get_loader_versions", { loader, mcVersion }),

  listJavaInstallations: () => invoke<JavaInstallation[]>("list_java_installations"),
  installJava: (major: number) => invoke<JavaInstallation>("install_java", { major }),

  launchGame: (profileId: string) => invoke<void>("launch_game", { profileId }),
  stopGame: () => invoke<void>("stop_game"),
  getRunningProfileId: () => invoke<string | null>("get_running_profile_id"),

  listProfileMods: (profileId: string) => invoke<InstalledMod[]>("list_profile_mods", { profileId }),
  toggleProfileMod: (modPath: string) => invoke<boolean>("toggle_profile_mod", { modPath }),
  deleteProfileMod: (modPath: string) => invoke<void>("delete_profile_mod", { modPath }),

  searchModrinthMods: (query: string, mcVersion: string, loader: ModLoader) =>
    invoke<ModrinthProjectHit[]>("search_modrinth_mods", { query, mcVersion, loader }),
  installModrinthMod: (profileId: string, projectId: string, installDeps: boolean) =>
    invoke<string[]>("install_modrinth_mod", { profileId, projectId, installDeps }),
  installFpsPack: (profileId: string) =>
    invoke<string[]>("install_fps_pack", { profileId }),

  checkServerSync: (profileId: string, manifestUrl: string) =>
    invoke<SyncCheckResult>("check_server_sync", { profileId, manifestUrl }),
  applyServerSync: (profileId: string, manifestUrl: string, disableExtra: boolean) =>
    invoke<string>("apply_server_sync", { profileId, manifestUrl, disableExtra }),
  exportServerManifest: (profileId: string) =>
    invoke<ExportManifestResult>("export_server_manifest", { profileId }),

  startSyncHost: (profileId: string, port: number) =>
    invoke<SyncHostStatus>("start_sync_host", { profileId, port }),
  stopSyncHost: () => invoke<SyncHostStatus>("stop_sync_host"),
  getSyncHostStatus: () => invoke<SyncHostStatus>("get_sync_host_status"),

  queryMinecraftServer: (profileId: string, address: string) =>
    invoke<ServerQueryResult>("query_minecraft_server", { profileId, address }),
  syncModsFromServer: (profileId: string, address: string) =>
    invoke<ServerModSyncOutcome>("sync_mods_from_server", { profileId, address }),
  checkLaunchCompatibility: (profileId: string) =>
    invoke<LaunchCompatibilityCheck>("check_launch_compatibility", { profileId }),
  prepareProfileForServer: (params: {
    serverAddress: string;
    mcVersion?: string | null;
    loader?: ModLoader | null;
    serverSyncUrl?: string | null;
  }) =>
    invoke<AppConfig>("prepare_profile_for_server", {
      serverAddress: params.serverAddress,
      mcVersion: params.mcVersion ?? null,
      loader: params.loader ?? null,
      serverSyncUrl: params.serverSyncUrl ?? null,
    }),

  getProfilePanorama: (profileId: string) =>
    invoke<string[]>("get_profile_panorama", { profileId }),
  getOfficialDefaultSkins: () => invoke<OfficialSkin[]>("get_official_default_skins"),

  getLauncherVersion: () => invoke<string>("get_launcher_version"),
  checkLauncherUpdate: (sourceOverride?: string | null) =>
    invoke<LauncherUpdateInfo>("check_launcher_update", {
      sourceOverride: sourceOverride ?? null,
    }),
  installLauncherUpdate: (params: {
    downloadUrl: string;
    assetName?: string | null;
    sha256?: string | null;
  }) =>
    invoke<void>("install_launcher_update", {
      downloadUrl: params.downloadUrl,
      assetName: params.assetName ?? null,
      sha256: params.sha256 ?? null,
    }),

  openFolder: (path: string) => invoke<void>("open_folder", { path }),
};

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function formatLoaderLabel(loader: ModLoader): string {
  switch (loader) {
    case "vanilla":
      return "Vanilla";
    case "fabric":
      return "Fabric";
    case "neoforge":
      return "NeoForge";
    case "forge":
      return "Forge";
  }
}
