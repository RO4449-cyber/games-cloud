// Thin typed wrapper over Tauri commands and events. When running in a plain
// browser (vite dev without Tauri), a localStorage-backed mock keeps the UI usable.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  ActivityItem, BackupDone, ScanReport, BackupOutcome, Detection, GamePath, ManifestStatus, PathKind, RestoreReport, Snapshot,
  StorageInfo, VaultStatus, VerifyReport,
  AppInfo, Bottle, DiscoveredApp, EnvScan, Game, GameExited, GameUpdate, NewGame, PlaySession, RunningInfo, SecretName,
  SecretStatus, Settings, SgdbGame,
  Attention, CloudGame, DeviceInfo, DryRun, GameSync, GoogleStatus, Mapping, MappingSuggestion, Pair, QueueItem, QueueReport, Resolution,
  RootSuggestion, SyncReport,
  AnalysisView, BundlePreview, ContextView, CrashSession, FixPreview, FixResult, SessionSummary, Diagnosis,
} from "./types";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const api = {
  appInfo: () => call<AppInfo>("get_app_info"),
  getSettings: () => call<Settings>("get_settings"),
  updateSettings: (settings: Settings) => call<Settings>("update_settings", { settings }),
  listGames: () => call<Game[]>("list_games"),
  addGame: (game: NewGame) => call<Game>("add_game", { game }),
  updateGame: (id: string, update: GameUpdate) => call<Game>("update_game", { id, update }),
  deleteGame: (id: string) => call<void>("delete_game", { id }),
  setFavorite: (id: string, favorite: boolean) => call<Game>("set_game_favorite", { id, favorite }),
  scanEnvironment: () => call<EnvScan>("scan_environment"),
  setSecret: (name: SecretName, value: string) => call<void>("set_secret", { name, value }),
  secretStatus: () => call<SecretStatus>("secret_status"),
  launchGame: (id: string) => call<string>("launch_game", { id }),
  stopGame: (id: string) => call<void>("stop_game", { id }),
  runningGames: () => call<RunningInfo[]>("running_games"),
  listSessions: (gameId: string) => call<PlaySession[]>("list_sessions", { gameId }),
  readSessionLog: (sessionId: string) => call<string>("read_session_log", { sessionId }),
  listBottles: () => call<Bottle[]>("list_bottles"),
  setBottleBackend: (id: string, backend: string | null) => call<Bottle>("set_bottle_backend", { id, backend }),
  discoverBottleApps: (bottleId: string) => call<DiscoveredApp[]>("discover_bottle_apps", { bottleId }),
  sgdbSearch: (term: string) => call<SgdbGame[]>("sgdb_search", { term }),
  sgdbApply: (gameId: string, sgdbId: number) => call<Game>("sgdb_apply", { gameId, sgdbId }),
  sgdbAuto: (gameId: string) => call<Game | null>("sgdb_auto", { gameId }),
  // Phase 3
  listGamePaths: (gameId: string) => call<GamePath[]>("list_game_paths", { gameId }),
  addGamePath: (gameId: string, kind: PathKind, path: string, origin?: "manual" | "ludusavi") => call<GamePath[]>("add_game_path", { gameId, kind, path, origin }),
  setGamePathKind: (id: string, kind: PathKind) => call<void>("set_game_path_kind", { id, kind }),
  removeGamePath: (id: string) => call<void>("remove_game_path", { id }),
  ludusaviStatus: () => call<ManifestStatus>("ludusavi_status"),
  ludusaviUpdate: () => call<ManifestStatus>("ludusavi_update"),
  detectSavePaths: (gameId: string) => call<Detection>("detect_save_paths", { gameId }),
  backupNow: (gameId: string, tag: string | null, force: boolean) => call<BackupOutcome>("backup_now", { gameId, tag, force }),
  listSnapshots: (gameId: string) => call<Snapshot[]>("list_snapshots", { gameId }),
  recentActivity: (limit?: number) => call<ActivityItem[]>("recent_activity", { limit }),
  tagSnapshot: (id: string, tag: string | null) => call<Snapshot>("tag_snapshot", { id, tag }),
  deleteSnapshot: (id: string) => call<void>("delete_snapshot", { id }),
  restoreSnapshot: (id: string, includeConfigs: boolean) => call<RestoreReport>("restore_snapshot", { id, includeConfigs }),
  exportSnapshotZip: (id: string, dest: string) => call<number>("export_snapshot_zip", { id, dest }),
  importSaveZip: (gameId: string, zipPath: string, target: string | null) => call<RestoreReport>("import_save_zip", { gameId, zipPath, target }),
  verifySnapshots: () => call<VerifyReport>("verify_snapshots"),
  storageInfo: () => call<StorageInfo>("storage_info"),
  vaultStatus: () => call<VaultStatus>("vault_status"),
  vaultGenerate: (replace: boolean) => call<string>("vault_generate", { replace }),
  vaultExport: () => call<string>("vault_export"),
  vaultImport: (text: string, replace: boolean) => call<VaultStatus>("vault_import", { text, replace }),
  // Phase 3.5
  scanLibraries: () => call<ScanReport>("scan_libraries"),
  scanIgnoredCount: () => call<number>("scan_ignored_count"),
  clearScanIgnores: () => call<void>("clear_scan_ignores"),
  // Phase 4
  googleStatus: () => call<GoogleStatus>("google_status"),
  googleSignIn: (folderAccess: boolean) => call<GoogleStatus>("google_sign_in", { folderAccess }),
  googleCancelSignIn: () => call<void>("google_cancel_sign_in"),
  googleSignOut: () => call<GoogleStatus>("google_sign_out"),
  syncNow: () => call<SyncReport>("sync_now"),
  syncQueue: () => call<QueueItem[]>("sync_queue"),
  retryQueue: () => call<QueueReport>("sync_retry_queue"),
  cloudAttention: (gameId: string) => call<Attention | null>("cloud_attention", { gameId }),
  resolveConflict: (gameId: string, choice: Resolution) => call<GameSync>("resolve_conflict", { gameId, choice }),
  listDevices: () => call<DeviceInfo[]>("list_devices"),
  listPairs: () => call<Pair[]>("list_pairs"),
  createPair: (deviceId: string) => call<Pair[]>("create_pair", { deviceId }),
  deletePair: (pairId: string) => call<Pair[]>("delete_pair", { pairId }),
  sharePairGame: (pairId: string, gameId: string, cloudKey: string | null, mapping: Mapping) => call<Pair[]>("share_pair_game", { pairId, gameId, cloudKey, mapping }),
  unsharePairGame: (pairId: string, gameId: string) => call<Pair[]>("unshare_pair_game", { pairId, gameId }),
  cloudGames: () => call<CloudGame[]>("cloud_games"),
  suggestPairMapping: (gameId: string, deviceId: string, cloudKey: string | null) => call<MappingSuggestion>("suggest_pair_mapping", { gameId, deviceId, cloudKey }),
  dryRunPair: (gameId: string, deviceId: string, cloudKey: string | null, mapping: Mapping) => call<DryRun>("dry_run_pair", { gameId, deviceId, cloudKey, mapping }),
  // Phase 5: AI Crash Doctor
  crashSessions: () => call<CrashSession[]>("crash_sessions"),
  crashContext: (sessionId: string) => call<ContextView>("crash_context", { sessionId }),
  analyzeCrash: (sessionId: string) => call<AnalysisView>("analyze_crash", { sessionId }),
  ollamaModels: (url: string) => call<string[]>("ollama_models", { url }),
  previewFix: (sessionId: string, index: number) => call<FixPreview>("preview_fix", { sessionId, index }),
  applyFix: (sessionId: string, index: number, token: string) => call<FixResult>("apply_fix", { sessionId, index, token }),
  undoFix: (backupId: string) => call<string>("undo_fix", { backupId }),
  supportBundlePreview: (sessionId: string) => call<BundlePreview>("support_bundle_preview", { sessionId }),
  exportSupportBundle: (sessionId: string, dest: string) => call<BundlePreview>("export_support_bundle", { sessionId, dest }),
};

export type Events = { "game://started": RunningInfo; "game://exited": GameExited; "backup://done": BackupDone; "library://scanned": ScanReport; "library://artwork": Game; "tray://sync-now": null; "sync://done": SyncReport; "sync://queue": unknown; "session://summary": SessionSummary };

/** Subscribe to a backend event. Returns an unsubscribe function. */
export function on<K extends keyof Events>(event: K, cb: (payload: Events[K]) => void): () => void {
  if (isTauri) {
    const p = listen<Events[K]>(event, (e) => cb(e.payload));
    return () => { p.then((un) => un()); };
  }
  const h = (e: Event) => cb((e as CustomEvent).detail);
  mockBus.addEventListener(event, h);
  return () => mockBus.removeEventListener(event, h);
}

/** Native save-file dialog. Falls back to a text prompt in the browser preview. */
export async function pickSavePath(opts: { title?: string; defaultPath?: string; extension?: string } = {}): Promise<string | null> {
  if (!isTauri) return window.prompt(opts.title ?? "Save as", opts.defaultPath ?? "") || null;
  const { save } = await import("@tauri-apps/plugin-dialog");
  return save({ title: opts.title, defaultPath: opts.defaultPath, filters: opts.extension ? [{ name: opts.extension.toUpperCase(), extensions: [opts.extension] }] : undefined });
}

/** Native file/folder picker. Falls back to a text prompt in the browser preview. */
export async function pickPath(opts: { directory?: boolean; title?: string; defaultPath?: string } = {}): Promise<string | null> {
  if (!isTauri) return window.prompt(opts.title ?? "Path", opts.defaultPath ?? "") || null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ multiple: false, directory: !!opts.directory, title: opts.title, defaultPath: opts.defaultPath });
  return typeof r === "string" ? r : null;
}

function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return isTauri ? invoke<T>(cmd, args) : mock<T>(cmd, args ?? {});
}

// ---------------------------------------------------------------- browser mock

const mockBus = new EventTarget();
const emit = (event: keyof Events, detail: unknown) => mockBus.dispatchEvent(new CustomEvent(event, { detail }));
const LS = { settings: "gc.mock.settings", games: "gc.mock.games", secrets: "gc.mock.secrets", sessions: "gc.mock.sessions", paths: "gc.mock.paths", snaps: "gc.mock.snaps", vault: "gc.mock.vault", manifest: "gc.mock.manifest", ignores: "gc.mock.ignores", google: "gc.mock.google", attention: "gc.mock.attention", pairs: "gc.mock.pairs", seeded: "gc.mock.seeded" };
const running = new Map<string, { info: RunningInfo; timer: number; started: number; stop?: () => void }>();

function defaults(): Settings {
  return {
    onboardingComplete: false,
    deviceId: crypto.randomUUID(),
    deviceName: "Browser Preview",
    accountMode: "offline",
    googleEmail: null,
    storage: { kind: "local", location: null, syncIntervalMinutes: 15 },
    ai: { provider: "none", model: null, ollamaUrl: "http://localhost:11434", redactSecrets: true },
    backup: { encryptionEnabled: false, keepLast: 20, verifySha256: true },
    ui: { runInBackground: true, launchAtLogin: false, gamepadNavigation: true, reduceMotion: false, accent: "cobalt" },
    wine: { extraPrefixPaths: [], defaultBottleId: null },
    library: { autoScanOnStartup: true },
  };
}

const MOCK_BOTTLES: Bottle[] = [
  { id: "b-cx", kind: "crossover", name: "Steam", path: "~/Library/Application Support/CrossOver/Bottles/Steam", graphicsBackend: "d3dmetal", runner: "/Applications/CrossOver.app/…/bin/wine", exists: true },
  { id: "b-wh", kind: "whisky", name: "Gaming", path: "~/Library/Containers/com.isaacmarovitz.Whisky/Bottles/…", graphicsBackend: null, runner: null, exists: true },
];

const read = <T,>(k: string, fallback: T): T => {
  const raw = localStorage.getItem(k);
  return raw ? (JSON.parse(raw) as T) : fallback;
};
const write = (k: string, v: unknown) => localStorage.setItem(k, JSON.stringify(v));

function mockSnapshot(g: Game, kind: Snapshot["kind"], tag: string | null): Snapshot {
  const size = 200_000 + Math.round(Math.random() * 2_000_000);
  const enc = !!read<Settings | null>(LS.settings, null)?.backup.encryptionEnabled;
  const hex = [...crypto.getRandomValues(new Uint8Array(32))].map((b) => b.toString(16).padStart(2, "0")).join("");
  return {
    id: crypto.randomUUID(), gameId: g.id, createdAt: new Date().toISOString(), deviceName: read<Settings | null>(LS.settings, null)?.deviceName ?? "Browser",
    tag, kind, playtimeSeconds: g.playtimeSeconds, sizeBytes: size, archiveBytes: Math.round(size * 0.28), fileCount: 3 + Math.floor(Math.random() * 6),
    sha256: hex, encrypted: enc, provider: mockCloud() ? "gdrive" : "local", cloud: mockCloud() && kind !== "safety" ? "queued" : "local",
  };
}

const mockCloud = () => (read<Settings | null>(LS.settings, null)?.storage.kind ?? "local") !== "local";
const PC: DeviceInfo = { id: "mock-pc", name: "Gaming PC", platform: "windows", isSelf: false, lastSeen: new Date(Date.now() - 3600_000).toISOString(), paired: false };
const slug = (n: string) => n.replace(/\W+/g, "");
const remoteRoots = (name: string): RootSuggestion[] => [
  { remotePathId: "pc-save", remotePath: `C:\\Users\\Player\\AppData\\Roaming\\${slug(name)}\\Saves`, kind: "save", hasFiles: true, localPath: null, confidence: 0, reason: "No matching folder here — choose one" },
  { remotePathId: "pc-cfg", remotePath: `C:\\Users\\Player\\AppData\\Roaming\\${slug(name)}\\startup_preferences`, kind: "config", hasFiles: true, localPath: null, confidence: 0, reason: "Config folders stay separate by default" },
];

function mockGame(g: NewGame): Game {
  return {
    id: crypto.randomUUID(), name: g.name.trim(), source: g.source, execPath: g.execPath ?? null, workingDir: null, launchArgs: "",
    env: {}, bottleId: g.bottleId ?? null, graphicsBackend: null, steamAppId: g.steamAppId ?? null, sgdbId: null,
    coverUrl: g.coverUrl ?? null, heroUrl: null, logoUrl: null, playtimeSeconds: 0, lastPlayedAt: null, lastBackupAt: null,
    syncStatus: "offline", favorite: false, createdAt: new Date().toISOString(), storeId: null, installDir: null, origin: "manual",
  };
}

/** What the browser mock "finds" on disk. */
const MOCK_STORE: { source: "steam" | "gog" | "epic"; storeId: string; name: string; installDir: string }[] = [
  { source: "steam", storeId: "413150", name: "Stardew Valley", installDir: "~/Library/Application Support/Steam/steamapps/common/Stardew Valley" },
  { source: "steam", storeId: "1091500", name: "Cyberpunk 2077", installDir: "D:/SteamLibrary/steamapps/common/Cyberpunk 2077" },
  { source: "steam", storeId: "1145360", name: "Hades", installDir: "~/Library/Application Support/Steam/steamapps/common/Hades" },
  { source: "gog", storeId: "1207664663", name: "The Witcher 3: Wild Hunt", installDir: "C:/GOG Games/The Witcher 3" },
  { source: "epic", storeId: "Fortnite", name: "Fortnite", installDir: "C:/Program Files/Epic Games/Fortnite" },
  { source: "epic", storeId: "Kinglet", name: "Alan Wake 2", installDir: "C:/Program Files/Epic Games/AlanWake2" },
];

async function mock<T>(cmd: string, a: Record<string, unknown>): Promise<T> {
  await new Promise((r) => setTimeout(r, 80));
  // Older mock data may lack Phase 2 fields.
  const games = read<Game[]>(LS.games, []).map((g) => ({ ...mockGame({ name: g.name, source: g.source }), ...g }));
  // Snapshots stored before Phase 4 lack the cloud state.
  write(LS.snaps, read<Snapshot[]>(LS.snaps, []).map((x) => ({ ...x, cloud: x.cloud ?? "local" })));
  const sessions = read<PlaySession[]>(LS.sessions, []);
  const saveGame = (g: Game) => write(LS.games, games.map((x) => (x.id === g.id ? g : x)));
  const find = (id: unknown) => {
    const g = games.find((x) => x.id === id);
    if (!g) throw "Game not found";
    return g;
  };
  switch (cmd) {
    case "get_app_info":
      return { version: "0.1.0-preview", os: "browser", arch: "wasm", dataDir: "(localStorage)", dbPath: "(mock)" } as T;
    case "get_settings": {
      const d = defaults();
      const stored = read<Settings | null>(LS.settings, null);
      // Older mock data may lack newer fields.
      const s = stored ? { ...d, ...stored, ui: { ...d.ui, ...stored.ui }, library: { ...d.library, ...stored.library } } : d;
      if (!["cobalt", "indigo", "emerald", "amber", "rose"].includes(s.ui.accent)) s.ui.accent = "cobalt";
      write(LS.settings, s);
      return s as T;
    }
    case "update_settings":
      write(LS.settings, a.settings);
      return a.settings as T;
    case "list_games":
      return games as T;
    case "add_game": {
      const g = a.game as NewGame;
      if (!g.name.trim()) throw "Game name is required";
      const game = mockGame(g);
      write(LS.games, [game, ...games]);
      return game as T;
    }
    case "update_game": {
      const u = a.update as GameUpdate;
      if (!u.name.trim()) throw "Game name is required";
      const g = { ...find(a.id), ...u, name: u.name.trim() };
      saveGame(g);
      return g as T;
    }
    case "delete_game": {
      const g = games.find((x) => x.id === a.id);
      if (g?.storeId) write(LS.ignores, [...read<string[]>(LS.ignores, []), `${g.source}:${g.storeId}`]);
      write(LS.games, games.filter((x) => x.id !== a.id));
      return undefined as T;
    }
    case "scan_libraries": {
      await new Promise((r) => setTimeout(r, 900));
      const ignores = read<string[]>(LS.ignores, []);
      const norm = (n: string) => n.toLowerCase().replace(/[^a-z0-9]/g, "");
      const rep: ScanReport = { found: MOCK_STORE.length, added: [], matched: 0, ignored: 0, steam: 0, gog: 0, epic: 0 };
      let lib = [...games];
      for (const f of MOCK_STORE) {
        rep[f.source]++;
        if (ignores.includes(`${f.source}:${f.storeId}`)) { rep.ignored++; continue; }
        const hit = lib.find((g) => (g.source === f.source && g.storeId === f.storeId) || (f.source === "steam" && g.steamAppId === f.storeId) || norm(g.name) === norm(f.name));
        if (hit) {
          rep.matched++;
          lib = lib.map((g) => (g === hit && !g.storeId && g.source === f.source ? { ...g, storeId: f.storeId, installDir: g.installDir ?? f.installDir } : g));
          continue;
        }
        const cdn = `https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/${f.storeId}`;
        const g: Game = {
          ...mockGame({ name: f.name, source: f.source, steamAppId: f.source === "steam" ? f.storeId : null }),
          storeId: f.storeId, installDir: f.installDir, origin: "scan",
          ...(f.source === "steam" ? { coverUrl: `${cdn}/library_600x900.jpg`, heroUrl: `${cdn}/library_hero.jpg`, logoUrl: `${cdn}/logo.png` } : {}),
        };
        lib = [...lib, g];
        rep.added.push(g);
      }
      write(LS.games, lib);
      return rep as T;
    }
    case "scan_ignored_count":
      return read<string[]>(LS.ignores, []).length as T;
    case "clear_scan_ignores":
      write(LS.ignores, []);
      return undefined as T;
    case "set_game_favorite": {
      const g = { ...find(a.id), favorite: !!a.favorite };
      saveGame(g);
      return g as T;
    }
    case "scan_environment":
      await new Promise((r) => setTimeout(r, 900));
      return {
        os: "macos",
        bottles: MOCK_BOTTLES.map(({ kind, name, path }) => ({ kind, name, path })),
        gameDirs: [{ label: "Steam (macOS)", path: "~/Library/Application Support/Steam/steamapps/common" }],
        saveRoots: [{ label: "Application Support", path: "~/Library/Application Support" }],
      } as T;
    case "set_secret": {
      const s = read<Record<string, boolean>>(LS.secrets, {});
      s[a.name as string] = !!(a.value as string).trim();
      write(LS.secrets, s);
      return undefined as T;
    }
    case "secret_status":
      return read<SecretStatus>(LS.secrets, {}) as T;

    // Launching: the fake game "runs" for 4s. Names containing "crash" exit with code 1.
    case "launch_game": {
      const g = find(a.id);
      if (running.has(g.id)) throw "This game is already running";
      if ((g.source === "local" || g.source === "gog" || g.source === "wine") && !g.execPath) throw `Set an executable for ${g.name} in its launch settings`;
      if (g.source === "steam" && !g.steamAppId) throw `Set a numeric Steam App ID for ${g.name}`;
      const info: RunningInfo = { gameId: g.id, sessionId: crypto.randomUUID(), startedAt: new Date().toISOString(), pid: 4242 };
      const crash = /crash/i.test(g.name);
      const finish = (stopped: boolean) => {
        const r = running.get(g.id)!;
        running.delete(g.id);
        const secs = Math.round((Date.now() - r.started) / 1000) * (crash ? 1 : 600); // pretend minutes passed
        const all = read<Game[]>(LS.games, []);
        write(LS.games, all.map((x) => (x.id === g.id ? { ...x, playtimeSeconds: x.playtimeSeconds + secs, lastPlayedAt: new Date().toISOString() } : x)));
        const crashed = crash && !stopped;
        write(LS.sessions, [{ id: info.sessionId, gameId: g.id, startedAt: info.startedAt, endedAt: new Date().toISOString(), exitCode: crashed ? 1 : 0, crashed, tracked: true, logPath: "mock.log" }, ...read<PlaySession[]>(LS.sessions, [])]);
        emit("game://exited", { gameId: g.id, gameName: g.name, sessionId: info.sessionId, durationSeconds: secs, exitCode: crashed ? 1 : 0, crashed, tracked: true, stoppedByUser: stopped, logPath: "mock.log" } satisfies GameExited);
        if (!crashed) {
          const snap = { ...mockSnapshot(g, "auto", null), sizeBytes: 3_400_000, archiveBytes: 1_250_000, cloud: mockCloud() ? "queued" : "local" } as Snapshot;
          const pairs = read<Pair[]>(LS.pairs, []).filter((p) => p.games.some((x) => x.gameId === g.id)).map((p) => p.device.name);
          setTimeout(() => emit("session://summary", { gameId: g.id, gameName: g.name, durationSeconds: secs, backup: { status: "created", snapshot: snap, verified: true, pruned: 0 }, backupError: null, pairedDevices: pairs } satisfies SessionSummary), 600);
        }
      };
      running.set(g.id, { info, started: Date.now(), timer: window.setTimeout(() => finish(false), crash ? 2000 : 4000), stop: () => finish(true) });
      setTimeout(() => emit("game://started", info), 0);
      return info.sessionId as T;
    }
    case "stop_game": {
      const r = running.get(a.id as string);
      if (!r) throw "That game isn't running";
      clearTimeout(r.timer);
      r.stop?.();
      return undefined as T;
    }
    case "running_games":
      return [...running.values()].map((r) => r.info) as T;
    case "list_sessions":
      return sessions.filter((s) => s.gameId === a.gameId) as T;
    case "read_session_log":
      return "0024:err:module:import_dll Library d3d11.dll (which is needed by L\"C:\\Games\\X\\x.exe\") not found\n0024:err:module:LdrInitializeThunk Importing dlls for L\"C:\\Games\\X\\x.exe\" failed, status c0000135\n" as T;
    case "list_bottles":
      return MOCK_BOTTLES as T;
    case "set_bottle_backend": {
      const b = MOCK_BOTTLES.find((x) => x.id === a.id)!;
      b.graphicsBackend = (a.backend as Bottle["graphicsBackend"]) ?? null;
      return b as T;
    }
    case "discover_bottle_apps":
      await new Promise((r) => setTimeout(r, 500));
      return [
        { name: "Elden Ring", exePath: "…/drive_c/Program Files (x86)/Steam/steamapps/common/ELDEN RING/Game/eldenring.exe", windowsPath: "C:\\Program Files (x86)\\Steam\\steamapps\\common\\ELDEN RING\\Game\\eldenring.exe", sizeBytes: 87_000_000 },
        { name: "Hollow Knight", exePath: "…/drive_c/GOG Games/Hollow Knight/hollow_knight.exe", windowsPath: "C:\\GOG Games\\Hollow Knight\\hollow_knight.exe", sizeBytes: 650_000 },
      ] as T;
    case "sgdb_search":
    case "sgdb_apply":
      if (!read<Record<string, boolean>>(LS.secrets, {}).steamgriddb_api_key) throw "Add a SteamGridDB API key in Settings → UI & Controller";
      throw "SteamGridDB isn't reachable from the browser preview";
    case "sgdb_auto":
      return null as T;

    // ---- Phase 3 mock: paths and snapshots live in localStorage; no real files.
    case "list_game_paths":
      return read<GamePath[]>(LS.paths, []).filter((p) => p.gameId === a.gameId) as T;
    case "add_game_path": {
      const all = read<GamePath[]>(LS.paths, []);
      const path = String(a.path).trim();
      if (!path.startsWith("/") && !/^[A-Za-z]:\\/.test(path) && !path.startsWith("~")) throw "Save paths must be absolute";
      if (!all.some((p) => p.gameId === a.gameId && p.path === path && p.kind === a.kind))
        all.push({ id: crypto.randomUUID(), gameId: a.gameId as string, kind: a.kind as PathKind, path, platform: "macos", origin: (a.origin as "manual") ?? "manual", exists: !/missing/i.test(path) });
      write(LS.paths, all);
      return all.filter((p) => p.gameId === a.gameId) as T;
    }
    case "set_game_path_kind":
      write(LS.paths, read<GamePath[]>(LS.paths, []).map((p) => (p.id === a.id ? { ...p, kind: a.kind as PathKind } : p)));
      return undefined as T;
    case "remove_game_path":
      write(LS.paths, read<GamePath[]>(LS.paths, []).filter((p) => p.id !== a.id));
      return undefined as T;
    case "ludusavi_status":
      return read<ManifestStatus>(LS.manifest, { downloadedAt: null, gameCount: 0, etag: null }) as T;
    case "ludusavi_update": {
      await new Promise((r) => setTimeout(r, 1200));
      const st: ManifestStatus = { downloadedAt: new Date().toISOString(), gameCount: 18734, etag: "mock" };
      write(LS.manifest, st);
      return st as T;
    }
    case "detect_save_paths": {
      if (!read<ManifestStatus>(LS.manifest, { downloadedAt: null, gameCount: 0, etag: null }).downloadedAt) throw "Download the Ludusavi manifest first (Settings → Wine & Paths)";
      const g = find(a.gameId);
      const slug = g.name.replace(/\W+/g, "");
      return {
        manifestName: g.name,
        suggestions: [
          { kind: "save", path: `~/Library/Application Support/${slug}/Saves`, template: `<xdgConfig>/${slug}/Saves`, exists: true },
          { kind: "config", path: `~/Library/Application Support/${slug}/settings.ini`, template: `<xdgConfig>/${slug}/settings.ini`, exists: true },
          { kind: "save", path: `~/Documents/My Games/${slug}`, template: `<winDocuments>/My Games/${slug}`, exists: false },
        ],
        unresolved: ["<base>/userdata/*.sav"],
      } satisfies Detection as T;
    }
    case "backup_now": {
      const paths = read<GamePath[]>(LS.paths, []).filter((p) => p.gameId === a.gameId);
      if (!paths.length) throw `${find(a.gameId).name} has no save locations yet — add one in the Saves tab`;
      if (!a.force && paths.some((p) => !p.exists)) return { status: "blocked", warnings: [`Save location missing: ${paths.find((p) => !p.exists)!.path}`] } as T;
      const snap = mockSnapshot(find(a.gameId), "manual", (a.tag as string) || null);
      write(LS.snaps, [snap, ...read<Snapshot[]>(LS.snaps, [])]);
      write(LS.games, read<Game[]>(LS.games, []).map((x) => (x.id === a.gameId ? { ...x, lastBackupAt: snap.createdAt, syncStatus: snap.cloud === "queued" ? "queued" : "synced" } : x)));
      return { status: "created", snapshot: snap, verified: true, pruned: 0 } as T;
    }
    case "list_snapshots":
      return read<Snapshot[]>(LS.snaps, []).filter((s) => s.gameId === a.gameId) as T;
    case "recent_activity": {
      const names = Object.fromEntries(games.map((g) => [g.id, g.name]));
      return read<Snapshot[]>(LS.snaps, []).map((s) => ({ ...s, gameName: names[s.gameId] ?? "Removed game" })) as T;
    }
    case "tag_snapshot": {
      const tag = (a.tag as string)?.trim() || null;
      const all = read<Snapshot[]>(LS.snaps, []).map((s) => (s.id === a.id ? { ...s, tag, kind: s.kind === "safety" && tag ? "manual" : s.kind } : s));
      write(LS.snaps, all);
      return all.find((s) => s.id === a.id) as T;
    }
    case "delete_snapshot":
      write(LS.snaps, read<Snapshot[]>(LS.snaps, []).filter((s) => s.id !== a.id));
      return undefined as T;
    case "restore_snapshot": {
      await new Promise((r) => setTimeout(r, 700));
      const s = read<Snapshot[]>(LS.snaps, []).find((x) => x.id === a.id)!;
      const safety = mockSnapshot(find(s.gameId), "safety", "Before restore");
      write(LS.snaps, [safety, ...read<Snapshot[]>(LS.snaps, [])]);
      return { filesRestored: s.fileCount - (a.includeConfigs ? 0 : 1), filesRemoved: 0, configsSkipped: a.includeConfigs ? 0 : 1, safetySnapshotId: safety.id } satisfies RestoreReport as T;
    }
    case "export_snapshot_zip":
      return 3 as T;
    case "import_save_zip":
      return { filesRestored: 4, filesRemoved: 0, configsSkipped: 0, safetySnapshotId: null } satisfies RestoreReport as T;
    case "verify_snapshots": {
      const n = read<Snapshot[]>(LS.snaps, []).length;
      return { checked: n, ok: n, failed: [] } satisfies VerifyReport as T;
    }
    case "storage_info": {
      const st = read<Settings>(LS.settings, defaults()).storage;
      if (st.kind === "drive_app_data") return { provider: "gdrive", location: "Google Drive (hidden app folder)" } as T;
      if (st.kind === "drive_folder") return { provider: "gdrive", location: `Google Drive › ${st.location?.trim() || "Games Cloud"}` } as T;
      return { provider: "local", location: st.location || "~/Library/Application Support/com.gamescloud.desktop/vault" } satisfies StorageInfo as T;
    }
    case "vault_status": {
      const k = localStorage.getItem(LS.vault);
      return { hasKey: !!k, fingerprint: k ? k.slice(6, 14) : null } satisfies VaultStatus as T;
    }
    case "vault_generate": {
      if (localStorage.getItem(LS.vault) && !a.replace) throw "A Vault Key already exists — replacing it makes existing encrypted snapshots unreadable";
      const bytes = crypto.getRandomValues(new Uint8Array(32));
      const text = "GCVK1:" + btoa(String.fromCharCode(...bytes));
      localStorage.setItem(LS.vault, text);
      return text as T;
    }
    case "vault_export": {
      const k = localStorage.getItem(LS.vault);
      if (!k) throw "No Vault Key in the keychain";
      return k as T;
    }
    // ---- Phase 4 mock: a pretend Google account, a "Gaming PC" and one seeded conflict.
    case "google_status": {
      const g = read<{ email: string; folderAccess: boolean } | null>(LS.google, null);
      return { configured: true, configError: null, signedIn: !!g, email: g?.email ?? null, folderAccess: !!g?.folderAccess } satisfies GoogleStatus as T;
    }
    case "google_sign_in": {
      await new Promise((r) => setTimeout(r, 1400));
      const g = { email: "player@gmail.com", folderAccess: !!a.folderAccess || !!read<{ folderAccess: boolean } | null>(LS.google, null)?.folderAccess };
      write(LS.google, g);
      const st = read<Settings>(LS.settings, defaults());
      write(LS.settings, { ...st, accountMode: "google", googleEmail: g.email });
      return { configured: true, configError: null, signedIn: true, email: g.email, folderAccess: g.folderAccess } as T;
    }
    case "google_cancel_sign_in":
      return undefined as T;
    case "google_sign_out": {
      localStorage.removeItem(LS.google);
      const st = read<Settings>(LS.settings, defaults());
      write(LS.settings, { ...st, accountMode: "offline", googleEmail: null, storage: { ...st.storage, kind: "local", location: null } });
      return { configured: true, configError: null, signedIn: false, email: null, folderAccess: false } as T;
    }
    case "sync_now": {
      if (!mockCloud()) throw "Cloud sync needs Google Drive storage — choose it in Settings → Account & Cloud";
      await new Promise((r) => setTimeout(r, 1100));
      const snaps = read<Snapshot[]>(LS.snaps, []);
      const uploaded = snaps.filter((x) => x.cloud === "queued").length;
      write(LS.snaps, snaps.map((x) => (x.cloud === "queued" ? { ...x, cloud: "uploaded" } : x)));
      const withSaves = games.filter((g) => read<GamePath[]>(LS.paths, []).some((p) => p.gameId === g.id && p.kind === "save"));
      const att = read<Record<string, Attention>>(LS.attention, {});
      // First sync: the "Gaming PC" also played the first game → conflict.
      if (withSaves[0] && !localStorage.getItem(LS.seeded)) {
        localStorage.setItem(LS.seeded, "1");
        const g = withSaves[0];
        att[g.id] = {
          kind: "conflict", message: `${read<Settings>(LS.settings, defaults()).deviceName} and Gaming PC both changed these saves since they last synced`, keyFingerprint: null,
          local: { deviceName: read<Settings>(LS.settings, defaults()).deviceName, modifiedAt: new Date(Date.now() - 20 * 60_000).toISOString(), playtimeSeconds: g.playtimeSeconds + 7200, sizeBytes: 1_284_000, snapshotId: null },
          cloud: { deviceName: "Gaming PC", modifiedAt: new Date(Date.now() - 95 * 60_000).toISOString(), playtimeSeconds: g.playtimeSeconds + 5400, sizeBytes: 1_196_000, snapshotId: "pc-snap" },
        };
        write(LS.attention, att);
      }
      write(LS.games, games.map((g) => (withSaves.some((w) => w.id === g.id) ? { ...g, syncStatus: att[g.id] ? (att[g.id].kind === "conflict" ? "conflict" : "error") : "synced" } : g)));
      const rep: SyncReport = {
        devices: 2,
        queue: { uploaded, failed: 0, remaining: 0, offline: false, conflicts: [] },
        games: withSaves.map((g) => ({ gameId: g.id, gameName: g.name, state: att[g.id] ? "conflict" : "in_sync", action: att[g.id]?.kind ?? "unchanged", detail: null })),
      };
      setTimeout(() => emit("sync://done", rep), 0);
      return rep as T;
    }
    case "sync_queue": {
      const names = Object.fromEntries(games.map((g) => [g.id, g.name]));
      return read<Snapshot[]>(LS.snaps, []).filter((x) => x.cloud === "queued").map((x, i) => ({
        id: `q-${x.id}`, gameId: x.gameId, gameName: names[x.gameId] ?? "Removed game", snapshotId: x.id, status: i === 0 ? "failed" : "pending",
        attempts: i === 0 ? 2 : 0, lastError: i === 0 ? "Network error: offline" : null, nextAttemptAt: i === 0 ? new Date(Date.now() + 60_000).toISOString() : null,
        createdAt: x.createdAt, archiveBytes: x.archiveBytes,
      } satisfies QueueItem)) as T;
    }
    case "sync_retry_queue": {
      await new Promise((r) => setTimeout(r, 700));
      const snaps = read<Snapshot[]>(LS.snaps, []);
      const n = snaps.filter((x) => x.cloud === "queued").length;
      write(LS.snaps, snaps.map((x) => (x.cloud === "queued" ? { ...x, cloud: "uploaded" } : x)));
      write(LS.games, games.map((g) => (g.syncStatus === "queued" ? { ...g, syncStatus: "synced" } : g)));
      return { uploaded: n, failed: 0, remaining: 0, offline: false, conflicts: [] } satisfies QueueReport as T;
    }
    case "cloud_attention":
      return (read<Record<string, Attention>>(LS.attention, {})[a.gameId as string] ?? null) as T;
    case "resolve_conflict": {
      await new Promise((r) => setTimeout(r, 900));
      const att = read<Record<string, Attention>>(LS.attention, {});
      delete att[a.gameId as string];
      write(LS.attention, att);
      saveGame({ ...find(a.gameId), syncStatus: "synced" });
      return { gameId: String(a.gameId), gameName: find(a.gameId).name, state: a.choice === "use_cloud" ? "remote_ahead" : "local_ahead", action: a.choice === "use_cloud" ? "restored" : "uploaded", detail: null } satisfies GameSync as T;
    }
    case "list_devices": {
      const st = read<Settings>(LS.settings, defaults());
      const me: DeviceInfo = { id: st.deviceId, name: st.deviceName, platform: "macos", isSelf: true, lastSeen: new Date().toISOString(), paired: false };
      if (!read(LS.google, null)) return [me] as T;
      return [me, { ...PC, paired: read<Pair[]>(LS.pairs, []).length > 0 }] as T;
    }
    case "list_pairs":
      return read<Pair[]>(LS.pairs, []) as T;
    case "create_pair": {
      const pairs = read<Pair[]>(LS.pairs, []);
      if (!pairs.length) pairs.push({ id: crypto.randomUUID(), device: { ...PC, paired: true }, createdAt: new Date().toISOString(), games: [] });
      write(LS.pairs, pairs);
      return pairs as T;
    }
    case "delete_pair": {
      const pairs = read<Pair[]>(LS.pairs, []).filter((p) => p.id !== a.pairId);
      write(LS.pairs, pairs);
      return pairs as T;
    }
    case "share_pair_game": {
      const m = a.mapping as Mapping;
      for (const v of Object.values(m.roots)) if (!v.startsWith("/") && !v.startsWith("~") && !/^[A-Za-z]:\\/.test(v)) throw `'${v}' isn't a full folder path`;
      const g = find(a.gameId);
      const pairs = read<Pair[]>(LS.pairs, []).map((p) => p.id !== a.pairId ? p : {
        ...p, games: [...p.games.filter((x) => x.gameId !== g.id), { gameId: g.id, gameName: g.name, cloudKey: (a.cloudKey as string) || `name:${g.name.toLowerCase()}`, mapping: m }],
      });
      write(LS.pairs, pairs);
      return pairs as T;
    }
    case "unshare_pair_game": {
      const pairs = read<Pair[]>(LS.pairs, []).map((p) => (p.id === a.pairId ? { ...p, games: p.games.filter((x) => x.gameId !== a.gameId) } : p));
      write(LS.pairs, pairs);
      return pairs as T;
    }
    case "cloud_games":
      return games.map((g) => ({ key: `name:${g.name.toLowerCase()}`, name: g.name, devices: ["Gaming PC"] })) satisfies CloudGame[] as T;
    case "suggest_pair_mapping": {
      await new Promise((r) => setTimeout(r, 400));
      const g = find(a.gameId);
      const local = read<GamePath[]>(LS.paths, []).filter((p) => p.gameId === g.id);
      const roots = remoteRoots(g.name).map((r) => {
        const last = r.remotePath.split("\\").slice(-2).join("/").toLowerCase();
        const hit = local.find((l) => l.kind === r.kind && l.path.toLowerCase().endsWith(last));
        const only = r.kind === "save" && local.filter((l) => l.kind === "save").length === 1 ? local.find((l) => l.kind === "save") : undefined;
        return hit ? { ...r, localPath: hit.path, confidence: 0.9, reason: "Same last 2 folders" } : only ? { ...r, localPath: only.path, confidence: 0.7, reason: "Only save folder on each device" } : r;
      });
      return { snapshotId: "pc-snap", deviceName: "Gaming PC", createdAt: new Date(Date.now() - 95 * 60_000).toISOString(), roots } satisfies MappingSuggestion as T;
    }
    case "dry_run_pair": {
      await new Promise((r) => setTimeout(r, 500));
      const g = find(a.gameId);
      const m = a.mapping as Mapping;
      const plans = remoteRoots(g.name).map((r) => {
        const localPath = m.roots[r.remotePathId] ?? null;
        const skipped = r.kind === "config" && !m.includeConfigs ? "Config folders aren't synced unless you include them" : !localPath ? "Not mapped to a folder here" : null;
        const files = skipped ? [] : r.kind === "save"
          ? [{ rel: "Farm_1/Farm_1", action: "overwrite", size: 1_190_000 }, { rel: "Farm_1/SaveGameInfo", action: "overwrite", size: 4_200 }, { rel: "Farm_2/Farm_2", action: "create", size: 880_000 }, { rel: "Farm_1/Farm_1_old", action: "unchanged", size: 1_100_000 }, { rel: "notes.txt", action: "remove", size: 0 }]
          : [{ rel: "startup_preferences", action: "overwrite", size: 2_100 }];
        return { remotePath: r.remotePath, kind: r.kind, localPath, skipped, files } as DryRun["roots"][number];
      });
      const all = plans.flatMap((p) => p.files);
      const count = (k: string) => all.filter((f) => f.action === k).length;
      return {
        snapshotId: "pc-snap", deviceName: "Gaming PC", createdAt: new Date(Date.now() - 95 * 60_000).toISOString(), roots: plans,
        create: count("create"), overwrite: count("overwrite"), unchanged: count("unchanged"), remove: count("remove"), ready: plans.every((p) => p.skipped !== "Not mapped to a folder here"),
      } satisfies DryRun as T;
    }
    // ------------------------------------------------ Phase 5: Crash Doctor
    case "crash_sessions":
      return sessions.filter((s) => s.endedAt).map((s) => {
        const g = games.find((x) => x.id === s.gameId);
        return { id: s.id, gameId: s.gameId, gameName: g?.name ?? "Unknown game", coverUrl: g?.coverUrl ?? null, startedAt: s.startedAt, endedAt: s.endedAt, exitCode: s.exitCode, crashed: s.crashed, hasLog: !!s.logPath, durationSeconds: s.endedAt ? Math.round((Date.parse(s.endedAt) - Date.parse(s.startedAt)) / 1000) : null };
      }) as T;
    case "crash_context": {
      await new Promise((r) => setTimeout(r, 400));
      const s = sessions.find((x) => x.id === a.sessionId);
      if (!s) throw "That session no longer exists";
      const g = find(s.gameId);
      const st = read<Settings | null>(LS.settings, null) ?? defaults();
      const provider = st.ai.provider;
      const dest = provider === "none" ? "none" : provider === "ollama" ? "local" : "cloud";
      const keys = read<Record<string, string>>(LS.secrets, {});
      const keyName = { openai: "openai_api_key", anthropic: "anthropic_api_key", gemini: "gemini_api_key" }[provider as string];
      const redact = dest === "cloud" || st.ai.redactSecrets;
      const u = redact ? "<user>" : "alex";
      const text = `# Crash report: ${g.name}\n\n- Launcher source: ${g.source}\n- Exit: code ${s.exitCode ?? "unknown"}\n- Ran for: 2s\n- Flagged as crash: yes\n- Launch arguments: ${g.launchArgs || "(none)"}\n- OS: macos 26.1 (aarch64)\n- GPU: Apple M3 Pro\n- Compatibility layer: crossover (wine-9.0 CrossOver 25.1)\n- Graphics backend: dxvk\n\n## Files\n- [session-log] /Users/${u}/Library/Application Support/com.gamescloud.desktop/logs/${g.id}/20261221T101500Z.log (session_log)\n- [log-0] /Users/${u}/…/Game/x_d3d11.log (wine_log)\n- [config-0] /Users/${u}/…/AppData/Local/Game/Saved/Config/Engine.ini (config)\n\n## [session-log] session_log\n\`\`\`\n0024:err:module:import_dll Library d3d11.dll not found\nwine: loading C:\\\\users\\\\${redact ? "<user>" : "alex"}\\\\AppData\\\\Local\\\\Game\nAuthorization: Bearer ${redact ? "<redacted>" : "ya29.a0AfH6SMBx9kQ2"}\n\`\`\`\n\n## [config-0] config — Engine.ini\n\`\`\`\n[/Script/Engine.RendererSettings]\nr.DefaultFeature.AntiAliasing=2\nr.RHICmdBypass=0\n\`\`\`\n`;
      const counts: Record<string, number> = redact ? { paths: 4, tokens: 1, usernames: 1 } : {};
      return {
        context: {
          gameId: g.id, gameName: g.name, source: g.source, launchArgs: g.launchArgs, envKeys: Object.keys(g.env ?? {}),
          session: { id: s.id, startedAt: s.startedAt, endedAt: s.endedAt, exitCode: s.exitCode, durationSeconds: 2, crashed: s.crashed },
          system: { os: "macos", osVersion: "macOS 26.1", arch: "aarch64", gpu: "Apple M3 Pro", runner: g.source === "wine" ? "crossover" : null, wineVersion: g.source === "wine" ? "wine-9.0 (CrossOver 25.1)" : null, graphicsBackend: g.source === "wine" ? "dxvk" : null },
          files: [
            { id: "session-log", kind: "session_log", name: "20261221T101500Z.log", path: `~/Library/Application Support/com.gamescloud.desktop/logs/${g.id}/20261221T101500Z.log`, sizeBytes: 182_330, includedBytes: 65_420, truncated: true, skipped: null },
            { id: "log-0", kind: "wine_log", name: "x_d3d11.log", path: "~/…/Game/x_d3d11.log", sizeBytes: 3_110, includedBytes: 3_110, truncated: false, skipped: null },
            { id: "log-1", kind: "crash_report", name: "wine64-preloader-2026-12-21-101502.ips", path: "~/Library/Logs/DiagnosticReports/wine64-preloader-2026-12-21-101502.ips", sizeBytes: 48_200, includedBytes: 32_700, truncated: true, skipped: null },
            { id: "config-0", kind: "config", name: "Engine.ini", path: "~/…/Saved/Config/Engine.ini", sizeBytes: 412, includedBytes: 412, truncated: false, skipped: null },
            { id: "config-1", kind: "config", name: "GameUserSettings.ini", path: "~/…/Saved/Config/GameUserSettings.ini", sizeBytes: 220_000, includedBytes: 0, truncated: false, skipped: "Larger than 64 KB" },
          ],
        },
        payload: { text, sha256: "9f2c4e1ab07d3c55e1f0a9b2c8d4e6f7a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6", redacted: redact, report: { counts } },
        provider, model: st.ai.model || { anthropic: "claude-opus-5-5", openai: "gpt-5", gemini: "gemini-2.5-flash", ollama: "llama3.1", none: "" }[provider],
        destination: dest, keyPresent: !keyName || !!keys[keyName],
        lastGoodSnapshot: read<Snapshot[]>(LS.snaps, []).filter((x) => x.gameId === g.id && x.createdAt < s.startedAt)[0] ?? null,
      } satisfies ContextView as T;
    }
    case "analyze_crash": {
      await new Promise((r) => setTimeout(r, 1800));
      const st = read<Settings | null>(LS.settings, null) ?? defaults();
      if (st.ai.provider === "none") throw "Choose an AI provider in Settings → AI Crash Doctor first";
      const blank = { fileId: "", find: "", replace: "", launchArgs: "", envKey: "", envValue: "", graphicsBackend: "", steps: [] as string[] };
      const diagnosis: Diagnosis = {
        summary: "The game couldn't load Direct3D 11: DXVK's d3d11.dll isn't installed in this bottle, so Wine aborts before the first frame.",
        confidence: "high",
        causes: [
          { title: "d3d11.dll missing from the bottle", detail: "The bottle is set to DXVK, but DXVK's DLLs aren't in system32, so the game's import of d3d11.dll fails.", evidence: "err:module:import_dll Library d3d11.dll not found" },
          { title: "Renderer setting forces a D3D11 feature level", detail: "Engine.ini pins the RHI command bypass, which some Wine builds mishandle.", evidence: "r.RHICmdBypass=0" },
        ],
        fixes: [
          { ...blank, kind: "graphics_backend", title: "Switch the graphics backend to D3DMetal", rationale: "D3DMetal ships with CrossOver and provides d3d11 natively on Apple silicon.", risk: "low", graphicsBackend: "d3dmetal" },
          { ...blank, kind: "config_edit", title: "Remove the RHI bypass override", rationale: "Let the engine choose its default command path.", risk: "low", fileId: "config-0", find: "r.RHICmdBypass=0\n", replace: "" },
          { ...blank, kind: "launch_args", title: "Force DirectX 11 mode", rationale: "Skips the DirectX 12 probe that fails under Wine.", risk: "low", launchArgs: "-dx11" },
          { ...blank, kind: "restore_snapshot", title: "Restore the last good save", rationale: "Only if the crash keeps happening after the fixes above.", risk: "medium" },
          { ...blank, kind: "manual", title: "Reinstall DXVK in the bottle", rationale: "If you prefer DXVK, put its DLLs back.", risk: "medium", steps: ["Open CrossOver → the bottle → Install Software", "Search for DXVK and install it", "Launch the game again"] },
        ],
      };
      return { diagnosis, provider: st.ai.provider, model: st.ai.model || "claude-opus-5-5", payloadSha256: "9f2c4e1ab07d3c55e1f0a9b2c8d4e6f7a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6", payloadBytes: 18_240, redacted: st.ai.provider !== "ollama" || st.ai.redactSecrets, redactions: 6 } satisfies AnalysisView as T;
    }
    case "ollama_models":
      await new Promise((r) => setTimeout(r, 300));
      return ["llama3.1:8b", "qwen2.5-coder:14b"] as T;
    case "preview_fix": {
      const i = a.index as number;
      const base = { snapshot: null, steps: [] as string[], diff: [], changes: [], blocked: null, token: `tok-${i}` };
      const previews: FixPreview[] = [
        { ...base, kind: "graphics_backend", title: "Switch the graphics backend to D3DMetal", target: "Launch settings", changes: [{ label: "Graphics backend", before: "dxvk", after: "d3dmetal" }] },
        { ...base, kind: "config_edit", title: "Remove the RHI bypass override", target: "~/Library/Application Support/CrossOver/Bottles/Steam/drive_c/users/crossover/AppData/Local/Game/Saved/Config/Engine.ini", diff: [
          { tag: "equal", oldLine: 1, newLine: 1, text: "[/Script/Engine.RendererSettings]" },
          { tag: "equal", oldLine: 2, newLine: 2, text: "r.DefaultFeature.AntiAliasing=2" },
          { tag: "delete", oldLine: 3, newLine: null, text: "r.RHICmdBypass=0" },
          { tag: "equal", oldLine: 4, newLine: 3, text: "" },
          { tag: "equal", oldLine: 5, newLine: 4, text: "[Core.System]" },
        ] },
        { ...base, kind: "launch_args", title: "Force DirectX 11 mode", target: "Launch settings", changes: [{ label: "Launch arguments", before: "", after: "-dx11" }] },
        { ...base, kind: "restore_snapshot", title: "Restore the last good save", target: "Saves", snapshot: read<Snapshot[]>(LS.snaps, [])[0] ?? null, blocked: read<Snapshot[]>(LS.snaps, []).length ? null : "There's no backup from before this session to restore", token: read<Snapshot[]>(LS.snaps, []).length ? "tok-3" : null },
        { ...base, kind: "manual", title: "Reinstall DXVK in the bottle", target: "", steps: ["Open CrossOver → the bottle → Install Software", "Search for DXVK and install it", "Launch the game again"], token: null },
      ];
      await new Promise((r) => setTimeout(r, 250));
      return previews[i] as T;
    }
    case "apply_fix":
      await new Promise((r) => setTimeout(r, 600));
      if (a.token !== `tok-${a.index}`) throw "Something changed since the preview — review the fix again before applying";
      return ({ 0: { message: "Updated launch settings", backupId: "fb-0", safetySnapshotId: null }, 1: { message: "Updated Engine.ini (the original is backed up)", backupId: "fb-1", safetySnapshotId: null }, 2: { message: "Updated launch settings", backupId: "fb-2", safetySnapshotId: null }, 3: { message: "Restored 4 files from the backup", backupId: null, safetySnapshotId: "safety-1" } } as Record<number, FixResult>)[a.index as number] as T;
    case "undo_fix":
      await new Promise((r) => setTimeout(r, 300));
      return "Undid the fix" as T;
    case "support_bundle_preview":
    case "export_support_bundle": {
      await new Promise((r) => setTimeout(r, 500));
      return { entries: [
        { name: "summary.md", source: "Crash summary", bytes: 1_820, redactions: 3 },
        { name: "context.json", source: "Session, system and file list", bytes: 2_410, redactions: 5 },
        { name: "files/01-session_log-20261221T101500Z.log.txt", source: "/Users/<user>/Library/Application Support/com.gamescloud.desktop/logs/…", bytes: 65_420, redactions: 4 },
        { name: "files/02-wine_log-x_d3d11.log.txt", source: "/Users/<user>/…/x_d3d11.log", bytes: 3_110, redactions: 0 },
        { name: "files/03-config-Engine.ini.txt", source: "/Users/<user>/…/Engine.ini", bytes: 412, redactions: 0 },
      ], totalBytes: 73_172, report: { counts: { paths: 7, tokens: 1, usernames: 2, emails: 2 } } } satisfies BundlePreview as T;
    }
    case "vault_import": {
      const t = String(a.text).trim();
      if (!/^GCVK1:[A-Za-z0-9+/]{43}=$/.test(t)) throw "That isn't a valid Vault Key";
      localStorage.setItem(LS.vault, t);
      return { hasKey: true, fingerprint: t.slice(6, 14) } as T;
    }
  }
  throw new Error(`mock: unknown command ${cmd}`);
}
