import { create } from "zustand";
import { api, enterSandboxWorld, leaveSandboxWorld, on } from "./api";
import { LS } from "./mock";
import { demoData, demoSettings, demoSignIn } from "./sandbox";
import type { ScanReport, AppInfo, AutoReport, Game, GameExited, GameUpdate, GoogleStatus, NewGame, RunningInfo, SessionSummary, Settings, SyncReport, Organized } from "./types";

export type View = "library" | "favorites" | "recent" | "activity" | "doctor" | "stats" | "settings" | "game";

export interface Toast { id: number; tone: "info" | "error" | "good"; text: string; summary?: SessionSummary; action?: { label: string; run: () => void } }

interface AppStore {
  ready: boolean;
  error: string | null;
  info: AppInfo | null;
  settings: Settings | null;
  games: Game[];
  running: Record<string, RunningInfo>;
  view: View;
  /** Where "Back" from the game page returns to. */
  prevView: View;
  gameId: string | null;
  search: string;
  crash: GameExited | null;
  toasts: Toast[];
  /** Bumped whenever a background backup finishes, so open timelines can refresh. */
  backupTick: number;
  refreshGames: () => Promise<void>;
  /** Pick up the hours Steam recorded since the last look. */
  refreshSteamPlaytime: () => Promise<void>;
  /** Library card last pointed at; the live background follows it. */
  glance: string | null;
  setGlance: (id: string) => void;
  scanning: boolean;
  /** Scan Steam / GOG / Epic and merge new games. Quiet mode only toasts when something was added. */
  scanLibraries: (quiet?: boolean) => Promise<void>;
  init: () => Promise<void>;
  setView: (v: View) => void;
  openGame: (id: string) => void;
  setSearch: (q: string) => void;
  saveSettings: (patch: (s: Settings) => Settings) => Promise<void>;
  addGame: (g: NewGame) => Promise<Game>;
  updateGame: (id: string, u: GameUpdate) => Promise<Game>;
  replaceGame: (g: Game) => void;
  deleteGame: (id: string) => Promise<void>;
  toggleFavorite: (id: string) => Promise<void>;
  launch: (id: string) => Promise<void>;
  stop: (id: string) => Promise<void>;
  dismissCrash: () => void;
  /** Quick search (⌘K). */
  palette: boolean;
  /** Collections and tags. */
  organized: Organized;
  /** Run a change to collections or tags and keep the result. False (with a toast) if it was refused. */
  organize: (change: () => Promise<Organized>) => Promise<boolean>;
  /** Collection the Library is showing; null for all games. */
  collectionId: string | null;
  openCollection: (id: string | null) => void;
  setPalette: (open: boolean) => void;
  /** Full-screen, controller-first view. */
  bigPicture: boolean;
  setBigPicture: (on: boolean) => void;
  /** Open a random game's page, leaning towards ones not played yet. */
  surprise: () => void;
  findingSaves: boolean;
  /** Look for save locations of games that have none. */
  findSaves: () => Promise<void>;
  toast: (text: string, tone?: Toast["tone"], action?: Toast["action"]) => void;
  dropToast: (id: number) => void;
  /** Cloud sync in progress (Sync Now). */
  syncing: boolean;
  syncNow: () => Promise<void>;
  /** Game whose conflict / needs-attention dialog is open. */
  attentionGameId: string | null;
  openAttention: (gameId: string | null) => void;
  reloadSettings: () => Promise<void>;
  /** Open Settings tab; null means the first one. */
  settingsTab: string | null;
  openSettings: (tab: string) => void;
  /** Session the Crash Doctor drawer should open on (deep link from the crash prompt). */
  doctorSessionId: string | null;
  openDoctor: (sessionId: string | null) => void;
  /** Games with a manual backup in flight (Library quick actions). */
  backingUp: Record<string, true>;
  backupGame: (id: string) => Promise<void>;
  backingUpAll: boolean;
  backupAll: () => Promise<void>;
  /** The animated Google sign-in sheet; null when closed. */
  signIn: { folderAccess: boolean; onDone?: (s: GoogleStatus) => void } | null;
  startSignIn: (opts?: { folderAccess?: boolean; onDone?: (s: GoogleStatus) => void }) => void;
  closeSignIn: () => void;
  /** Game page tab. In the store so the tour can open one and leaving the tour can restore it. */
  gameTab: GameTab;
  setGameTab: (t: GameTab) => void;

  /** Tutorial: demo games in memory instead of the real backend. */
  sandbox: boolean;
  /** Changes whenever the backend is swapped; the UI is keyed on it so no component keeps data from the other side. */
  world: number;
  /** Index of the highlighted tour spot, or null when just exploring the demo. */
  tourSpot: number | null;
  setTourSpot: (i: number | null) => void;
  /** Offer the tutorial (set when the setup wizard finishes). */
  tutorialOffer: boolean;
  startTutorial: () => void;
  exitTutorial: () => void;
  /** Tutorial only: skip ahead to the signed-in state for steps that need it. */
  demoSignIn: () => void;
}

export type GameTab = "overview" | "saves" | "notes" | "launch";
type Data = { [K in keyof AppStore as AppStore[K] extends (...args: never[]) => unknown ? never : K]: AppStore[K] };

/** The real app's UI state while the tutorial runs, and the tutorial's own storage. */
let suspended: Data | null = null;
let demo: ReturnType<typeof demoData> | null = null;

const NO_SAVES = /has no save locations|No save files found/;

let unsubscribers: (() => void)[] = [];
let toastSeq = 0;

export const useApp = create<AppStore>((set, get) => ({
  ready: false,
  error: null,
  info: null,
  settings: null,
  games: [],
  running: {},
  view: "library",
  prevView: "library",
  gameId: null,
  search: "",
  crash: null,
  toasts: [],
  backupTick: 0,
  refreshGames: async () => set({ games: await api.listGames() }),
  refreshSteamPlaytime: async () => {
    // A nice-to-have: without Steam, or if its file can't be read, our own playtime stands.
    try { if (await api.refreshSteamPlaytime()) await get().refreshGames(); } catch (e) { console.warn("Steam playtime:", e); }
  },
  glance: null,
  setGlance: (glance) => set({ glance }),
  scanning: false,
  scanLibraries: async (quiet = false) => {
    if (get().scanning) return;
    set({ scanning: true });
    try {
      reportScan(await api.scanLibraries(), quiet);
      await api.refreshSteamPlaytime().catch(() => 0);
      set({ games: await api.listGames() });
    } catch (e) {
      get().toast(String(e), "error");
    } finally {
      set({ scanning: false });
    }
  },

  init: async () => {
    try {
      const [info, settings, games, running, organized] = await Promise.all([api.appInfo(), api.getSettings(), api.listGames(), api.runningGames(), api.organized()]);
      set({ info, settings, games, organized, running: Object.fromEntries(running.map((r) => [r.gameId, r])), ready: true });
    } catch (e) {
      set({ error: String(e), ready: true });
    }
    unsubscribers.forEach((u) => u());
    unsubscribers = [
      on("game://started", (r) => set({
        running: { ...get().running, [r.gameId]: r },
        games: get().games.map((g) => (g.id === r.gameId ? { ...g, lastPlayedAt: r.startedAt } : g)),
      })),
      on("game://exited", async (e) => {
        const { [e.gameId]: _, ...rest } = get().running;
        set({ running: rest });
        // Pull fresh playtime / last played.
        const games = await api.listGames();
        set({ games });
        void get().refreshSteamPlaytime();
        if (e.crashed) set({ crash: e });
        // Tracked sessions get a fuller summary (session://summary) once the backup is done.
      }),
      // Background scan at startup (Rust side).
      on("library://scanned", async (rep) => {
        set({ games: await api.listGames() });
        reportScan(rep, true);
        void get().refreshSteamPlaytime();
      }),
      // Artwork arriving for freshly scanned games.
      on("library://artwork", (g) => set({ games: get().games.map((x) => (x.id === g.id ? g : x)) })),
      on("sync://done", async () => {
        // Settings too: the first sync may have filled in the account's address.
        const [games, settings] = await Promise.all([api.listGames(), get().settings?.googleEmail ? get().settings : api.getSettings()]);
        set({ syncing: false, games, settings, backupTick: get().backupTick + 1 });
      }),
      // A tray "Sync Now" that couldn't run.
      on("sync://failed", (why) => { set({ syncing: false }); get().toast(why, "error"); }),
      on("sync://queue", async () => set({ games: await api.listGames(), backupTick: get().backupTick + 1 })),
      // Menu bar / tray "Sync Now" is handled by the Rust worker; reflect it here.
      on("tray://sync-now", () => set({ syncing: true })),
      on("backup://done", async (d) => {
        set({ games: await api.listGames(), backupTick: get().backupTick + 1 });
        const o = d.outcome;
        // Success is reported in the post-session summary.
        if (d.error) get().toast(`${d.gameName}: backup failed — ${d.error}`, "error");
        else if (o?.status === "blocked") get().toast(`${d.gameName}: backup paused — ${o.warnings[0]}. Review it in the Saves tab.`, "error");
      }),
      on("saves://found", (rep) => { set({ backupTick: get().backupTick + 1 }); reportSaves(rep); }),
      on("session://summary", (summary) => {
        if (summary.durationSeconds <= 0 && !summary.backup) return;
        const id = ++toastSeq;
        set({ toasts: [...get().toasts, { id, text: `${summary.gameName} — session ${formatDuration(summary.durationSeconds)}`, tone: summary.backupError ? "error" : "good", summary }] });
        setTimeout(() => get().dropToast(id), 7000);
      }),
    ];
    if (get().settings?.onboardingComplete) void get().refreshSteamPlaytime();
  },
  setView: (view) => set({ view, settingsTab: view === get().view ? get().settingsTab : null }),
  openGame: (id) => set({ gameId: id, gameTab: "overview", prevView: get().view === "game" ? get().prevView : get().view, view: "game" }),
  setSearch: (search) => set({ search }),
  saveSettings: async (patch) => {
    const cur = get().settings;
    if (!cur) return;
    const next = patch(structuredClone(cur));
    set({ settings: next }); // optimistic
    try {
      set({ settings: await api.updateSettings(next) });
    } catch (e) {
      set({ settings: cur });
      get().toast(String(e), "error");
    }
  },
  addGame: async (g) => {
    const game = await api.addGame(g);
    set({ games: [game, ...get().games] });
    // Fire-and-forget artwork lookup (a no-op when nothing matches).
    api.sgdbAuto(game.id).then((art) => art && get().replaceGame(art)).catch(() => {});
    return game;
  },
  updateGame: async (id, u) => {
    const game = await api.updateGame(id, u);
    get().replaceGame(game);
    return game;
  },
  replaceGame: (g) => set({ games: get().games.map((x) => (x.id === g.id ? g : x)) }),
  deleteGame: async (id) => {
    try {
      await api.deleteGame(id);
    } catch (e) {
      return get().toast(String(e), "error");
    }
    set({ games: get().games.filter((g) => g.id !== id), ...(get().gameId === id ? { view: get().prevView, gameId: null } : {}) });
  },
  toggleFavorite: async (id) => {
    const g = get().games.find((x) => x.id === id);
    if (!g) return;
    try { get().replaceGame(await api.setFavorite(id, !g.favorite)); } catch (e) { get().toast(String(e), "error"); }
  },
  launch: async (id) => {
    try {
      await api.launchGame(id);
    } catch (e) {
      get().toast(String(e), "error");
    }
  },
  stop: async (id) => {
    try {
      await api.stopGame(id);
    } catch (e) {
      get().toast(String(e), "error");
    }
  },
  organized: { collections: [], tags: {} },
  organize: async (change) => {
    try {
      set({ organized: await change() });
      return true;
    } catch (e) {
      get().toast(String(e), "error");
      // Part of a longer change may have gone through.
      set({ organized: await api.organized().catch(() => get().organized) });
      return false;
    }
  },
  collectionId: null,
  openCollection: (collectionId) => set({ collectionId, view: "library", settingsTab: null }),
  palette: false,
  setPalette: (palette) => set({ palette }),
  dismissCrash: () => set({ crash: null }),
  bigPicture: false,
  setBigPicture: (bigPicture) => set({ bigPicture, palette: false }),
  surprise: () => {
    const free = get().games.filter((g) => !get().running[g.id]);
    const fresh = free.filter((g) => !g.lastPlayedAt);
    const pool = fresh.length && Math.random() < 0.6 ? fresh : free;
    if (!pool.length) return get().toast("Add some games first", "info");
    get().openGame(pool[Math.floor(Math.random() * pool.length)].id);
  },
  findingSaves: false,
  findSaves: async () => {
    if (get().findingSaves) return;
    set({ findingSaves: true });
    try {
      const rep = await api.findSaves();
      set({ backupTick: get().backupTick + 1 });
      if (rep.found.length) reportSaves(rep);
      else get().toast(rep.checked ? `No saves found yet for ${rep.checked} game${rep.checked === 1 ? "" : "s"}. Most games create them the first time you play.` : "Every game already has its save locations", "info");
    } catch (e) {
      get().toast(String(e), "error");
    } finally {
      set({ findingSaves: false });
    }
  },
  toast: (text, tone = "info", action) => {
    const id = ++toastSeq;
    set({ toasts: [...get().toasts, { id, text, tone, action }] });
    setTimeout(() => get().dropToast(id), action ? 10_000 : tone === "error" ? 6000 : 4000);
  },
  dropToast: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),
  doctorSessionId: null,
  openDoctor: (doctorSessionId) => set({ doctorSessionId, view: "doctor" }),
  backingUp: {},
  backupGame: async (id) => {
    const { backingUp, toast, games } = get();
    if (backingUp[id]) return;
    const name = games.find((g) => g.id === id)?.name ?? "Game";
    set({ backingUp: { ...get().backingUp, [id]: true } });
    try {
      const o = await api.backupNow(id, null, false);
      if (o.status === "created") toast(`${name}: backed up${o.verified ? " · SHA-256 verified" : ""}`, "good");
      else if (o.status === "unchanged") toast(`${name}: already backed up — nothing changed`, "info");
      else toast(`${name}: backup paused — ${o.warnings[0]}. Review it in the Saves tab.`, "error");
    } catch (e) {
      toast(String(e), NO_SAVES.test(String(e)) ? "info" : "error");
    } finally {
      const { [id]: _, ...rest } = get().backingUp;
      set({ backingUp: rest, games: await api.listGames().catch(() => get().games), backupTick: get().backupTick + 1 });
    }
  },
  backingUpAll: false,
  backupAll: async () => {
    if (get().backingUpAll) return;
    const targets = get().games.filter((g) => !get().running[g.id]);
    set({ backingUpAll: true, backingUp: Object.fromEntries(targets.map((g) => [g.id, true as const])) });
    let created = 0, unchanged = 0, noSaves = 0;
    const problems: string[] = [];
    // One at a time: backups are disk-heavy and the backend serialises them anyway.
    for (const g of targets) {
      try {
        const o = await api.backupNow(g.id, null, false);
        if (o.status === "created") created++;
        else if (o.status === "unchanged") unchanged++;
        else problems.push(g.name);
      } catch (e) {
        if (NO_SAVES.test(String(e))) noSaves++;
        else problems.push(g.name);
      }
      const { [g.id]: _, ...rest } = get().backingUp;
      set({ backingUp: rest });
    }
    set({ backingUpAll: false, backingUp: {}, games: await api.listGames().catch(() => get().games), backupTick: get().backupTick + 1 });
    const parts = [created && `${created} backed up`, unchanged && `${unchanged} unchanged`, noSaves && `${noSaves} without save locations`].filter(Boolean);
    get().toast(
      problems.length ? `Back up all: ${parts.join(" · ") || "done"} — needs attention: ${problems.join(", ")}` : `Back up all: ${parts.join(" · ") || "nothing to back up"}`,
      problems.length ? "error" : created ? "good" : "info",
      noSaves ? { label: "Find saves", run: () => void get().findSaves() } : undefined,
    );
  },
  signIn: null,
  startSignIn: (opts) => set({ signIn: { folderAccess: !!opts?.folderAccess, onDone: opts?.onDone } }),
  closeSignIn: () => set({ signIn: null }),
  syncing: false,
  syncNow: async () => {
    if (get().syncing) return;
    set({ syncing: true });
    try {
      reportSync(await api.syncNow());
    } catch (e) {
      get().toast(String(e), "error");
    } finally {
      set({ syncing: false, games: await api.listGames().catch(() => get().games), backupTick: get().backupTick + 1 });
    }
  },
  attentionGameId: null,
  openAttention: (attentionGameId) => set({ attentionGameId }),
  reloadSettings: async () => set({ settings: await api.getSettings() }),
  settingsTab: null,
  openSettings: (tab) => set({ settingsTab: tab, view: "settings" }),
  gameTab: "overview",
  setGameTab: (gameTab) => set({ gameTab }),

  sandbox: false,
  world: 0,
  tourSpot: null,
  setTourSpot: (tourSpot) => set({ tourSpot }),
  tutorialOffer: false,
  startTutorial: () => {
    const cur = get();
    // An open Google sign-in belongs to the real app; let it finish first.
    if (!cur.settings || (!cur.sandbox && cur.signIn)) return;
    // Restarting from inside the sandbox keeps the original real state.
    suspended ??= Object.fromEntries(Object.entries(cur).filter(([, v]) => typeof v !== "function")) as unknown as Data;
    demo = demoData(suspended.settings!);
    enterSandboxWorld(demo);
    set({
      sandbox: true, world: cur.world + 1, tourSpot: 0, tutorialOffer: false,
      settings: demoSettings(suspended.settings!), games: JSON.parse(demo.getItem(LS.games)!) as Game[], running: {},
      organized: JSON.parse(demo.getItem(LS.organized)!) as Organized, collectionId: null,
      view: "library", prevView: "library", gameId: null, gameTab: "overview", settingsTab: null, search: "", glance: null, crash: null, toasts: [],
      backingUp: {}, backingUpAll: false, scanning: false, syncing: false, palette: false, bigPicture: false, findingSaves: false, signIn: null, doctorSessionId: null, attentionGameId: null,
    });
  },
  exitTutorial: () => {
    const real = suspended;
    if (!real) return;
    leaveSandboxWorld(() => {
      suspended = null;
      demo = null;
      // Toasts are timed messages; the ones from before have long expired.
      set({ ...real, sandbox: false, tourSpot: null, tutorialOffer: false, world: get().world + 1, toasts: [] });
    });
    // Games may have been played, scanned or synced for real in the meantime.
    void Promise.all([api.listGames(), api.runningGames()])
      .then(([games, running]) => set({ games, running: Object.fromEntries(running.map((r) => [r.gameId, r])) }))
      .catch((e) => get().toast(String(e), "error"));
  },
  demoSignIn: () => {
    if (!demo) return;
    demoSignIn(demo);
    void get().reloadSettings();
  },
}));

function reportSaves(rep: AutoReport) {
  const { toast, backupGame } = useApp.getState();
  const names = rep.found.slice(0, 3).map((f) => f.gameName).join(", ");
  const more = rep.found.length > 3 ? ` and ${rep.found.length - 3} more` : "";
  toast(`Found where ${names}${more} ${rep.found.length === 1 ? "keeps its" : "keep their"} saves`, "good",
    rep.backupFollows ? undefined : { label: "Back up now", run: () => void (async () => { for (const f of rep.found) await backupGame(f.gameId); })() });
}

/** Summarise a sync in one toast; conflicts and needed actions get their own. */
function reportSync(rep: SyncReport) {
  const { toast } = useApp.getState();
  if (rep.queue.offline) return toast(`Offline — ${rep.queue.remaining} backup${rep.queue.remaining === 1 ? "" : "s"} queued, will upload when you're back online`, "info");
  const by = (a: string) => rep.games.filter((g) => g.action === a);
  const conflicts = by("conflict");
  if (conflicts.length) toast(`${conflicts.map((g) => g.gameName).join(", ")}: saves changed on two devices — choose which to keep`, "error");
  for (const g of by("needs_mapping")) toast(`${g.gameName}: map the other device's save folder in Settings → Sync Pairs`, "info");
  for (const g of by("needs_key")) toast(`${g.gameName}: encrypted with another Vault Key — import it to restore`, "info");
  for (const g of by("error")) toast(`${g.gameName}: ${g.detail ?? "sync failed"}`, "error");
  const restored = by("restored");
  const up = rep.queue.uploaded;
  if (!conflicts.length && !by("error").length)
    toast(restored.length ? `Pulled newer saves for ${restored.map((g) => g.gameName).join(", ")}${up ? ` · ${up} uploaded` : ""}` : up ? `Synced · ${up} snapshot${up === 1 ? "" : "s"} uploaded` : "Everything is in sync", "good");
}

export function formatDuration(sec: number): string {
  if (sec < 60) return `${sec}s`;
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  return h ? `${h}h ${m}m` : `${m}m`;
}

export function formatPlaytime(sec: number): string {
  if (sec === 0) return "Never played";
  return sec < 60 ? "< 1 min" : formatDuration(sec);
}

export function timeAgo(iso: string | null): string {
  if (!iso) return "Never";
  const d = (Date.now() - new Date(iso).getTime()) / 1000;
  if (d < 60) return "Just now";
  if (d < 3600) return `${Math.floor(d / 60)}m ago`;
  if (d < 86400) return `${Math.floor(d / 3600)}h ago`;
  return `${Math.floor(d / 86400)}d ago`;
}

export function formatBytes(b: number): string {
  if (b >= 1 << 30) return `${(b / (1 << 30)).toFixed(1)} GB`;
  if (b >= 1 << 20) return `${(b / (1 << 20)).toFixed(1)} MB`;
  if (b >= 1024) return `${Math.round(b / 1024)} KB`;
  return `${b} B`;
}

function reportScan(rep: ScanReport, quiet: boolean) {
  const { toast } = useApp.getState();
  const n = rep.added.length;
  if (n > 0) {
    const names = rep.added.slice(0, 3).map((g) => g.name).join(", ");
    toast(`Added ${n} game${n === 1 ? "" : "s"}: ${names}${n > 3 ? ` and ${n - 3} more` : ""}`, "good");
  } else if (!quiet) {
    toast(rep.found === 0 ? "No installed Steam, GOG or Epic games found" : `Library is up to date · ${rep.found} installed game${rep.found === 1 ? "" : "s"} found`, "info");
  }
}
