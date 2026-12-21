// Thin typed wrapper over Tauri commands and events. When running in a plain
// browser (vite dev without Tauri), a localStorage-backed mock keeps the UI usable.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  ActivityItem, BackupDone, ScanReport, BackupOutcome, Detection, GamePath, ManifestStatus, PathKind, RestoreReport, Snapshot,
  StorageInfo, VaultStatus, VerifyReport,
  AppInfo, Bottle, DiscoveredApp, EnvScan, Game, GameExited, GameUpdate, NewGame, PlaySession, RunningInfo, SecretName,
  SecretStatus, Settings, SgdbGame,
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
};

export type Events = { "game://started": RunningInfo; "game://exited": GameExited; "backup://done": BackupDone; "library://scanned": ScanReport; "library://artwork": Game; "tray://sync-now": null };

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
const LS = { settings: "gc.mock.settings", games: "gc.mock.games", secrets: "gc.mock.secrets", sessions: "gc.mock.sessions", paths: "gc.mock.paths", snaps: "gc.mock.snaps", vault: "gc.mock.vault", manifest: "gc.mock.manifest", ignores: "gc.mock.ignores" };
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
    ui: { runInBackground: true, launchAtLogin: false, gamepadNavigation: true, reduceMotion: false, accent: "cyan" },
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
    sha256: hex, encrypted: enc, provider: "local",
  };
}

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
      write(LS.games, read<Game[]>(LS.games, []).map((x) => (x.id === a.gameId ? { ...x, lastBackupAt: snap.createdAt, syncStatus: "synced" } : x)));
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
    case "storage_info":
      return { provider: "local", location: "~/Library/Application Support/com.gamescloud.desktop/vault" } satisfies StorageInfo as T;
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
    case "vault_import": {
      const t = String(a.text).trim();
      if (!/^GCVK1:[A-Za-z0-9+/]{43}=$/.test(t)) throw "That isn't a valid Vault Key";
      localStorage.setItem(LS.vault, t);
      return { hasKey: true, fingerprint: t.slice(6, 14) } as T;
    }
  }
  throw new Error(`mock: unknown command ${cmd}`);
}
