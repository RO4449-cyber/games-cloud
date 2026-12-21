// Mirrors the Rust structs in src-tauri/src (serde camelCase).

export type AccountMode = "offline" | "google";
export type StorageKind = "drive_app_data" | "drive_folder" | "local";
export type AiProvider = "none" | "openai" | "anthropic" | "gemini" | "ollama";
export type GameSource = "local" | "steam" | "gog" | "epic" | "wine";
export type Accent = "cyan" | "indigo" | "emerald" | "amber" | "rose";
export type SyncStatus = "synced" | "syncing" | "queued" | "conflict" | "error" | "offline";

export interface Settings {
  onboardingComplete: boolean;
  deviceId: string;
  deviceName: string;
  accountMode: AccountMode;
  googleEmail: string | null;
  storage: { kind: StorageKind; location: string | null; syncIntervalMinutes: number };
  ai: { provider: AiProvider; model: string | null; ollamaUrl: string; redactSecrets: boolean };
  backup: { encryptionEnabled: boolean; keepLast: number; verifySha256: boolean };
  ui: { runInBackground: boolean; launchAtLogin: boolean; gamepadNavigation: boolean; reduceMotion: boolean; accent: Accent };
  wine: { extraPrefixPaths: string[]; defaultBottleId: string | null };
  library: { autoScanOnStartup: boolean };
}

export type GraphicsBackend = "d3dmetal" | "dxvk" | "dxmt" | "wined3d";

export interface Game {
  id: string;
  name: string;
  source: GameSource;
  execPath: string | null;
  workingDir: string | null;
  launchArgs: string;
  env: Record<string, string>;
  bottleId: string | null;
  graphicsBackend: GraphicsBackend | null;
  steamAppId: string | null;
  sgdbId: number | null;
  coverUrl: string | null;
  heroUrl: string | null;
  logoUrl: string | null;
  playtimeSeconds: number;
  lastPlayedAt: string | null;
  lastBackupAt: string | null;
  syncStatus: SyncStatus;
  favorite: boolean;
  createdAt: string;
  storeId: string | null;
  installDir: string | null;
  origin: "manual" | "scan";
}

export interface NewGame {
  name: string;
  source: GameSource;
  execPath?: string | null;
  bottleId?: string | null;
  steamAppId?: string | null;
  coverUrl?: string | null;
}

export interface GameUpdate {
  name: string;
  source: GameSource;
  execPath: string | null;
  workingDir: string | null;
  launchArgs: string;
  env: Record<string, string>;
  bottleId: string | null;
  graphicsBackend: GraphicsBackend | null;
  steamAppId: string | null;
}

export interface PlaySession {
  id: string;
  gameId: string;
  startedAt: string;
  endedAt: string | null;
  exitCode: number | null;
  crashed: boolean;
  tracked: boolean;
  logPath: string | null;
}

export interface RunningInfo { gameId: string; sessionId: string; startedAt: string; pid: number | null }

export interface GameExited {
  gameId: string;
  gameName: string;
  sessionId: string;
  durationSeconds: number;
  exitCode: number | null;
  crashed: boolean;
  tracked: boolean;
  stoppedByUser: boolean;
  logPath: string | null;
}

export interface Bottle {
  id: string;
  kind: "crossover" | "whisky" | "porting_kit" | "wine";
  name: string;
  path: string;
  graphicsBackend: GraphicsBackend | null;
  runner: string | null;
  exists: boolean;
}

export interface DiscoveredApp { name: string; exePath: string; windowsPath: string; sizeBytes: number }
export interface SgdbGame { id: number; name: string; releaseYear: number | null; verified: boolean }

export interface AppInfo {
  version: string;
  os: string;
  arch: string;
  dataDir: string;
  dbPath: string;
}

export interface DetectedBottle { kind: "crossover" | "whisky" | "porting_kit" | "wine"; name: string; path: string }
export interface DetectedDir { label: string; path: string }
export interface EnvScan { os: string; bottles: DetectedBottle[]; gameDirs: DetectedDir[]; saveRoots: DetectedDir[] }

export type SecretName =
  | "steamgriddb_api_key"
  | "openai_api_key"
  | "anthropic_api_key"
  | "gemini_api_key"
  | "google_refresh_token"
  | "vault_key";
export type SecretStatus = Partial<Record<SecretName, boolean>>;

// ---------------------------------------------------------------- Phase 3: saves & backups

export type PathKind = "save" | "config";

export interface GamePath { id: string; gameId: string; kind: PathKind; path: string; platform: string; origin: "manual" | "ludusavi"; exists: boolean }

export interface Snapshot {
  id: string;
  gameId: string;
  createdAt: string;
  deviceName: string;
  tag: string | null;
  kind: "auto" | "manual" | "safety";
  playtimeSeconds: number;
  sizeBytes: number;
  archiveBytes: number;
  fileCount: number;
  sha256: string;
  encrypted: boolean;
  provider: string;
}

export interface ActivityItem extends Snapshot { gameName: string }

export type BackupOutcome =
  | { status: "created"; snapshot: Snapshot; verified: boolean; pruned: number }
  | { status: "unchanged"; snapshotId: string }
  | { status: "blocked"; warnings: string[] };

export interface BackupDone { gameId: string; gameName: string; outcome: BackupOutcome | null; error: string | null }
export interface RestoreReport { filesRestored: number; filesRemoved: number; configsSkipped: number; safetySnapshotId: string | null }
export interface VerifyReport { checked: number; ok: number; failed: string[] }
export interface Suggestion { kind: PathKind; path: string; template: string; exists: boolean }
export interface Detection { manifestName: string | null; suggestions: Suggestion[]; unresolved: string[] }
export interface ManifestStatus { downloadedAt: string | null; gameCount: number; etag: string | null }
export interface VaultStatus { hasKey: boolean; fingerprint: string | null }
export interface StorageInfo { provider: string; location: string }

// ---------------------------------------------------------------- Phase 3.5: store library scan

export interface ScanReport { found: number; added: Game[]; matched: number; ignored: number; steam: number; gog: number; epic: number }
