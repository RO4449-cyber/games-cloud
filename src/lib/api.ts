// Thin typed wrapper over Tauri commands and events. When running in a plain
// browser (vite dev without Tauri), a localStorage-backed mock keeps the UI usable.
// This is the only file that talks to the backend, which is what makes the tutorial
// sandbox airtight: see "worlds" below.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createMockBackend, type Backend, type KV } from "./mock";
import type {
  ActivityItem, BackupDone, ScanReport, BackupOutcome, Detection, GamePath, ManifestStatus, PathKind, RestoreReport, Snapshot,
  StorageInfo, VaultStatus, VerifyReport, AppInfo, Bottle, DiscoveredApp, EnvScan, Game, GameExited, GameUpdate, NewGame, PlaySession,
  RunningInfo, SecretName, SecretStatus, Settings, SgdbGame, Attention, CloudGame, DeviceInfo, DryRun, GameSync, GoogleStatus, Mapping,
  MappingSuggestion, Pair, QueueItem, QueueReport, Resolution, SyncReport, AnalysisView, BundlePreview, ContextView, CrashSession,
  FixPreview, FixResult, SessionSummary, PlaySpan, AutoReport, DriveCheck,
  Branch, Copied, Gallery, Organized, Screenshot,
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
  sgdbApply: (gameId: string, hit: Pick<SgdbGame, "id" | "source">) => call<Game>("sgdb_apply", { gameId, sgdbId: hit.id, source: hit.source }),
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
  /** Re-read the hours Steam recorded; returns how many games changed. */
  refreshSteamPlaytime: () => call<number>("refresh_steam_playtime"),
  scanLibraries: () => call<ScanReport>("scan_libraries"),
  scanIgnoredCount: () => call<number>("scan_ignored_count"),
  clearScanIgnores: () => call<void>("clear_scan_ignores"),
  findSaves: () => call<AutoReport>("find_saves"),
  playHistory: () => call<PlaySpan[]>("play_history"),
  testDrive: () => call<DriveCheck>("test_drive"),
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
  // Collections, tags, notes, screenshots, save branches
  organized: () => call<Organized>("organized"),
  createCollection: (name: string, gameId: string | null) => call<Organized>("create_collection", { name, gameId }),
  renameCollection: (id: string, name: string) => call<Organized>("rename_collection", { id, name }),
  deleteCollection: (id: string) => call<Organized>("delete_collection", { id }),
  setInCollection: (id: string, gameId: string, member: boolean) => call<Organized>("set_in_collection", { id, gameId, member }),
  setTags: (gameId: string, tags: string[]) => call<Organized>("set_tags", { gameId, tags }),
  getNote: (gameId: string) => call<string>("get_note", { gameId }),
  setNote: (gameId: string, body: string) => call<void>("set_note", { gameId, body }),
  listScreenshots: (gameId: string) => call<Screenshot[]>("list_screenshots", { gameId }),
  addScreenshots: (gameId: string, paths: string[]) => call<Gallery>("add_screenshots", { gameId, paths }),
  importSteamScreenshots: (gameId: string) => call<Gallery>("import_steam_screenshots", { gameId }),
  deleteScreenshot: (id: string) => call<void>("delete_screenshot", { id }),
  listBranches: (gameId: string) => call<Branch[]>("list_branches", { gameId }),
  createBranch: (gameId: string, name: string) => call<Branch[]>("create_branch", { gameId, name }),
  switchBranch: (gameId: string, id: string) => call<Branch[]>("switch_branch", { gameId, id }),
  renameBranch: (id: string, name: string) => call<Branch[]>("rename_branch", { id, name }),
  deleteBranch: (id: string) => call<Branch[]>("delete_branch", { id }),
  copySnapshotToFolder: (id: string) => call<Copied>("copy_snapshot_to_folder", { id }),
};

export type Events = { "game://started": RunningInfo; "game://exited": GameExited; "backup://done": BackupDone; "library://scanned": ScanReport; "library://artwork": Game; "tray://sync-now": null; "sync://done": SyncReport; "sync://queue": unknown; "sync://failed": string; "session://summary": SessionSummary; "saves://found": AutoReport };

// ---------------------------------------------------------------- worlds
//
// Every backend call belongs to a "world": the real app, or one run of the tutorial
// sandbox. While a sandbox is active, call() never reaches Tauri (or localStorage).
//
// Code that was already awaiting something when the world changed must not carry on in
// the wrong one: a demo "back up all" loop finishing against the real database, or
// demo settings being saved for real. So a result is only delivered in its own world:
//   - real results that arrive during the tutorial wait until it ends
//   - sandbox results that arrive after it ended are dropped (the promise never settles)
// Real backend events are held the same way and replayed on exit.

interface World { backend: Backend | null }
const REAL: World = { backend: null };
let world: World = REAL;
let held: (() => void)[] = [];

function inWorld<T>(w: World, p: Promise<T>): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const deliver = (settle: () => void) => {
      if (world === w) settle();
      else if (w === REAL) held.push(settle);
    };
    p.then((v) => deliver(() => resolve(v)), (e) => deliver(() => reject(e)));
  });
}

/** Swap in an in-memory backend holding `data`. Replaces (and discards) a previous sandbox. */
export function enterSandboxWorld(data: KV): void {
  const w: World = { backend: null };
  w.backend = createMockBackend(data, (event, detail) => { if (world === w) dispatch(event, detail); }, { demo: true });
  world = w;
}

/**
 * Drop the sandbox and go back to the real backend. `restore` runs before anything
 * held from the real world is released, so late results land on the real UI state.
 */
export function leaveSandboxWorld(restore: () => void): void {
  if (world === REAL) return;
  world = REAL;
  restore();
  const waiting = held;
  held = [];
  waiting.forEach((f) => f());
}

function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const w = world;
  const p = w.backend ? w.backend.call<T>(cmd, args ?? {}) : isTauri ? invoke<T>(cmd, args) : preview.call<T>(cmd, args ?? {});
  return inWorld(w, p);
}

// ---------------------------------------------------------------- events

type Handler = (payload: unknown) => void;
const handlers = new Map<keyof Events, Set<Handler>>();
const dispatch = (event: keyof Events, payload: unknown) => handlers.get(event)?.forEach((h) => h(payload));

/** Subscribe to a backend event. Returns an unsubscribe function. */
export function on<K extends keyof Events>(event: K, cb: (payload: Events[K]) => void): () => void {
  const h = cb as Handler;
  const set = handlers.get(event) ?? new Set<Handler>();
  handlers.set(event, set.add(h));
  if (!isTauri) return () => { set.delete(h); };
  const p = listen<Events[K]>(event, (e) => {
    if (world === REAL) h(e.payload);
    else held.push(() => { if (set.has(h)) h(e.payload); });
  });
  return () => { set.delete(h); p.then((un) => un()); };
}

/** The browser preview's stand-in for the Rust side. */
const preview = createMockBackend(
  { getItem: (k) => localStorage.getItem(k), setItem: (k, v) => localStorage.setItem(k, v), removeItem: (k) => localStorage.removeItem(k) },
  (event, detail) => { if (world === REAL) dispatch(event, detail); else held.push(() => dispatch(event, detail)); },
);

// ---------------------------------------------------------------- native dialogs

/** Native save-file dialog. Falls back to a text prompt in the browser preview. */
export async function pickSavePath(opts: { title?: string; defaultPath?: string; extension?: string } = {}): Promise<string | null> {
  if (world !== REAL) return `/Demo/${opts.defaultPath ?? "export.zip"}`; // the sandbox never touches real files
  if (!isTauri) return window.prompt(opts.title ?? "Save as", opts.defaultPath ?? "") || null;
  const { save } = await import("@tauri-apps/plugin-dialog");
  return inWorld(REAL, save({ title: opts.title, defaultPath: opts.defaultPath, filters: opts.extension ? [{ name: opts.extension.toUpperCase(), extensions: [opts.extension] }] : undefined }));
}

/** Native file/folder picker. Falls back to a text prompt in the browser preview. */
export async function pickPath(opts: { directory?: boolean; title?: string; defaultPath?: string } = {}): Promise<string | null> {
  if (world !== REAL) return opts.directory ? "/Demo/Chosen Folder" : "/Demo/chosen-file";
  if (!isTauri) return window.prompt(opts.title ?? "Path", opts.defaultPath ?? "") || null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await inWorld(REAL, open({ multiple: false, directory: !!opts.directory, title: opts.title, defaultPath: opts.defaultPath }));
  return typeof r === "string" ? r : null;
}

/** Native picker for one or more images. */
export async function pickImages(): Promise<string[]> {
  if (world !== REAL) return ["/Demo/screenshot.png"];
  if (!isTauri) { const p = window.prompt("Image URL"); return p ? [p] : []; }
  const { open } = await import("@tauri-apps/plugin-dialog");
  return (await inWorld(REAL, open({ multiple: true, title: "Choose screenshots", filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp"] }] }))) ?? [];
}

/** Show a file or folder in Finder / Explorer. */
export async function revealPath(path: string): Promise<void> {
  if (world !== REAL || !isTauri) return;
  const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
  await revealItemInDir(path);
}

/** Big Picture takes the whole screen in the native app; the browser preview just fills the page. */
export async function setFullscreen(on: boolean): Promise<void> {
  if (!isTauri) return;
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  await getCurrentWindow().setFullscreen(on);
}
