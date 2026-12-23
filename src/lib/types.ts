// Mirrors the Rust structs in src-tauri/src (serde camelCase).

export type AccountMode = "offline" | "google";
export type StorageKind = "drive_app_data" | "drive_folder" | "local";
export type AiProvider = "none" | "openai" | "anthropic" | "gemini" | "ollama";
export type GameSource = "local" | "steam" | "gog" | "epic" | "wine";
export type ThemeId = "midnight" | "obsidian" | "slate" | "nordic" | "crimson";
/** "auto" follows the theme; the others override it. */
export type Accent = "auto" | "cobalt" | "indigo" | "emerald" | "amber" | "rose";
export type SyncStatus = "synced" | "syncing" | "queued" | "conflict" | "error" | "offline";

export type LibrarySort = "recent" | "name" | "playtime";

export interface Settings {
  onboardingComplete: boolean;
  deviceId: string;
  deviceName: string;
  accountMode: AccountMode;
  googleEmail: string | null;
  storage: { kind: StorageKind; location: string | null; syncIntervalMinutes: number };
  ai: { provider: AiProvider; model: string | null; ollamaUrl: string; redactSecrets: boolean };
  backup: { encryptionEnabled: boolean; keepLast: number; verifySha256: boolean };
  ui: { runInBackground: boolean; launchAtLogin: boolean; gamepadNavigation: boolean; reduceMotion: boolean; theme: ThemeId; accent: Accent; checkUpdates: boolean; glass: boolean; liveBackground: boolean };
  wine: { extraPrefixPaths: string[]; defaultBottleId: string | null };
  library: { autoScanOnStartup: boolean; autoFindSaves: boolean; steamPlaytime: boolean; sort: LibrarySort };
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
  /** Playtime Steam reports, already part of playtimeSeconds. */
  steamSeconds: number;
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
export interface SgdbGame { id: number; name: string; releaseYear: number | null; verified: boolean; source: "sgdb" | "steam" }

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
  /** remote = another device's · uploaded · queued (offline queue) · local */
  cloud: "remote" | "uploaded" | "queued" | "local";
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

/** A finished session, for the Stats page. */
export interface PlaySpan { gameId: string; startedAt: string; endedAt: string }
/** Result of the automatic save-location search. */
export interface AutoReport { checked: number; found: { gameId: string; gameName: string; locations: number }[]; backupFollows: boolean }
export interface DriveCheck { location: string; millis: number }

// ---------------------------------------------------------------- Phase 4: Google, sync, pairs

export interface GoogleStatus { configured: boolean; configError: string | null; signedIn: boolean; email: string | null; folderAccess: boolean }

export interface Side { deviceName: string; modifiedAt: string | null; playtimeSeconds: number; sizeBytes: number; snapshotId: string | null }
export interface Attention { kind: "conflict" | "needs_mapping" | "needs_key"; message: string; local: Side | null; cloud: Side | null; keyFingerprint: string | null }

export type SyncState = "in_sync" | "local_only" | "local_ahead" | "remote_ahead" | "conflict";
export interface GameSync { gameId: string; gameName: string; state: SyncState; action: string; detail: string | null }
export interface QueueReport { uploaded: number; failed: number; remaining: number; offline: boolean; conflicts: string[] }
export interface SyncReport { games: GameSync[]; queue: QueueReport; devices: number }
export interface QueueItem {
  id: string; gameId: string; gameName: string; snapshotId: string; status: "pending" | "running" | "failed"; attempts: number;
  lastError: string | null; nextAttemptAt: string | null; createdAt: string; archiveBytes: number;
}
export type Resolution = "keep_local" | "use_cloud";

export interface DeviceInfo { id: string; name: string; platform: string; isSelf: boolean; lastSeen: string | null; paired: boolean }
export interface Mapping { roots: Record<string, string>; includeConfigs: boolean }
export interface SharedGame { gameId: string; gameName: string; cloudKey: string; mapping: Mapping }
export interface Pair { id: string; device: DeviceInfo; createdAt: string; games: SharedGame[] }
export interface CloudGame { key: string; name: string; devices: string[] }
export interface RootSuggestion {
  remotePathId: string; remotePath: string; kind: PathKind; hasFiles: boolean; localPath: string | null; confidence: number; reason: string;
}
export interface MappingSuggestion { snapshotId: string; deviceName: string; createdAt: string; roots: RootSuggestion[] }
export interface FileAction { rel: string; action: "create" | "overwrite" | "unchanged" | "remove"; size: number }
export interface RootPlan { remotePath: string; kind: PathKind; localPath: string | null; skipped: string | null; files: FileAction[] }
export interface DryRun {
  snapshotId: string; deviceName: string; createdAt: string; roots: RootPlan[];
  create: number; overwrite: number; unchanged: number; remove: number; ready: boolean;
}

// ---------------------------------------------------------------- Phase 5: AI Crash Doctor

export interface CrashSession {
  id: string; gameId: string; gameName: string; coverUrl: string | null; startedAt: string; endedAt: string | null;
  exitCode: number | null; crashed: boolean; hasLog: boolean; durationSeconds: number | null;
}
export type ContextFileKind = "session_log" | "crash_report" | "wine_log" | "config";
export interface ContextFile {
  id: string; kind: ContextFileKind; name: string; path: string; sizeBytes: number; includedBytes: number; truncated: boolean; skipped: string | null;
}
export interface SystemInfo { os: string; osVersion: string; arch: string; gpu: string | null; runner: string | null; wineVersion: string | null; graphicsBackend: string | null }
export interface CrashContext {
  gameId: string; gameName: string; source: string; launchArgs: string; envKeys: string[];
  session: { id: string; startedAt: string; endedAt: string | null; exitCode: number | null; durationSeconds: number | null; crashed: boolean };
  system: SystemInfo; files: ContextFile[];
}
export interface RedactionReport { counts: Record<string, number> }
export interface Payload { text: string; sha256: string; redacted: boolean; report: RedactionReport }
export type AiDestination = "cloud" | "local" | "none";
export interface ContextView {
  context: CrashContext; payload: Payload; provider: AiProvider; model: string; destination: AiDestination; keyPresent: boolean; lastGoodSnapshot: Snapshot | null;
}
export type FixKind = "config_edit" | "launch_args" | "env_var" | "graphics_backend" | "restore_snapshot" | "manual";
export type Level = "low" | "medium" | "high";
export interface Fix {
  kind: FixKind; title: string; rationale: string; risk: Level; fileId: string; find: string; replace: string;
  launchArgs: string; envKey: string; envValue: string; graphicsBackend: string; steps: string[];
}
export interface Diagnosis { summary: string; confidence: Level; causes: { title: string; detail: string; evidence: string }[]; fixes: Fix[] }
export interface AnalysisView { diagnosis: Diagnosis; provider: AiProvider; model: string; payloadSha256: string; payloadBytes: number; redacted: boolean; redactions: number }
export interface DiffLine { tag: "equal" | "insert" | "delete" | "skip"; oldLine: number | null; newLine: number | null; text: string }
export interface FixPreview {
  kind: FixKind; title: string; target: string; diff: DiffLine[]; changes: { label: string; before: string; after: string }[];
  snapshot: Snapshot | null; steps: string[]; token: string | null; blocked: string | null;
}
export interface FixResult { message: string; backupId: string | null; safetySnapshotId: string | null }
export interface BundlePreview { entries: { name: string; source: string; bytes: number; redactions: number }[]; totalBytes: number; report: RedactionReport }
export interface SessionSummary {
  gameId: string; gameName: string; durationSeconds: number; backup: BackupOutcome | null; backupError: string | null; pairedDevices: string[];
}

// Collections, tags, screenshots and save branches
export interface Collection { id: string; name: string; gameIds: string[] }
/** `tags` maps a game id to its tags, alphabetical. */
export interface Organized { collections: Collection[]; tags: Record<string, string[]> }
export interface Screenshot { id: string; gameId: string; path: string; takenAt: string }
export interface Gallery { added: number; shots: Screenshot[] }
/** A named playthrough. The active one is what's in the save folder now. */
export interface Branch { id: string; gameId: string; name: string; active: boolean; updatedAt: string; snapshotId: string | null }
export interface Copied { path: string; files: number }
