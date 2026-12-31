export type ModLoader = "vanilla" | "fabric" | "neoforge" | "forge";

export interface Account {
  id: string;
  username: string;
  uuid: string;
  createdAt: string;
  skinId?: string | null;
  skinPath?: string | null;
}

export interface Profile {
  id: string;
  name: string;
  mcVersion: string;
  loader: ModLoader;
  loaderVersion: string | null;
  ramMb: number;
  jvmArgs: string;
  javaPathOverride: string | null;
  serverAddress: string | null;
  autoConnect: boolean;
  serverSyncUrl: string | null;
  syncRemoveExtra: boolean;
  autoSyncFromServer: boolean;
  gameDir: string;
  customVersionId: string | null;
  lastPlayed: string | null;
  createdAt: string;
}

export interface GlobalSettings {
  defaultRamMb: number;
  autoInstallJava: boolean;
  closeOnLaunch: boolean;
  minecraftRoot: string;
  turboMode: boolean;
  updateRepo?: string | null;
  autoCheckUpdates?: boolean;
}

export interface AppConfig {
  activeAccountId: string | null;
  activeProfileId: string | null;
  accounts: Account[];
  profiles: Profile[];
  settings: GlobalSettings;
}

export interface JavaInstallation {
  major: number;
  versionString: string;
  path: string;
  source: string;
}

export interface McVersionInfo {
  id: string;
  versionType: string;
  releaseTime: string;
  url: string;
}

export interface LoaderVersionInfo {
  version: string;
  stable: boolean;
}

export interface InstalledMod {
  filename: string;
  path: string;
  sizeBytes: number;
  enabled: boolean;
  sha256: string | null;
}

export interface ModrinthProjectHit {
  projectId: string;
  slug: string;
  title: string;
  description: string;
  author: string;
  iconUrl: string | null;
  downloads: number;
  categories: string[];
  latestVersion: string | null;
}

export interface SyncDiffItem {
  filename: string;
  status: "matched" | "missing" | "outdated" | "extra";
  url: string | null;
  sha256: string | null;
}

export interface ServerSyncManifest {
  name: string;
  mcVersion: string;
  loader: ModLoader;
  loaderVersion: string | null;
  serverAddress: string | null;
  mods: {
    filename: string;
    url: string | null;
    sha256: string;
    sizeBytes: number | null;
    required: boolean;
  }[];
}

export interface SyncCheckResult {
  manifest: ServerSyncManifest;
  items: SyncDiffItem[];
  missingCount: number;
  outdatedCount: number;
  extraCount: number;
  matchedCount: number;
}

export interface ExportManifestResult {
  path: string;
  totalMods: number;
  resolvedCount: number;
  unresolvedFiles: string[];
}

export interface SyncHostStatus {
  running: boolean;
  profileId: string | null;
  profileName: string | null;
  port: number;
  urls: string[];
  activeMods: number;
  servedRequests: number;
}

export interface ServerModInfo {
  modId: string;
  version: string | null;
  installed: boolean;
  source: string;
}

export interface ServerQueryResult {
  address: string;
  resolvedHost: string;
  resolvedPort: number;
  online: boolean;
  latencyMs: number;
  versionName: string;
  protocol: number;
  motd: string;
  playersOnline: number;
  playersMax: number;
  favicon: string | null;
  detectedLoader: string | null;
  detectedMcVersion: string | null;
  mods: ServerModInfo[];
  note: string | null;
}

export interface OfficialSkin {
  id: string;
  name: string;
  dataUrl: string;
}

export interface LaunchCompatibilityCheck {
  compatible: boolean;
  serverOnline: boolean;
  serverAddress: string | null;
  clientMcVersion: string;
  clientLoader: ModLoader;
  serverMcVersion: string | null;
  serverLoader: ModLoader | null;
  reason: string | null;
  matchingProfileId: string | null;
  matchingProfileName: string | null;
}

export interface ServerModSyncOutcome {
  installed: string[];
  alreadyPresent: string[];
  notFound: string[];
}

export interface LaunchProgressEvent {
  stage: string;
  message: string;
  current: number;
  total: number;
  percent: number;
}

export interface GameLogEvent {
  profileId: string;
  stream: "stdout" | "stderr" | "system";
  line: string;
}

export interface LocalVersionSummary {
  id: string;
  jsonPath: string;
  modsDir: string;
  modCount: number;
  detectedLoader: ModLoader;
}

export interface LauncherUpdateInfo {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  releaseNotes: string;
  publishedAt: string | null;
  downloadUrl: string | null;
  assetName: string | null;
  sha256: string | null;
  releasePageUrl: string | null;
}

export interface UpdateProgressEvent {
  stage: string;
  message: string;
  downloaded: number;
  total: number;
  percent: number;
}
