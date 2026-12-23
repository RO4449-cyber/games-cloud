// The tutorial must never reach the real app: no Tauri command, no localStorage write,
// and the UI state from before it started comes back exactly.

import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Game, Settings } from "../src/lib/types";

const h = vi.hoisted(() => {
  const g = globalThis as Record<string, unknown>;
  const touched: string[] = [];
  g.window = { __TAURI_INTERNALS__: {}, prompt: () => { touched.push("prompt"); return null; } };
  g.localStorage = { getItem: (k: string) => { touched.push(`get ${k}`); return null; }, setItem: (k: string) => touched.push(`set ${k}`), removeItem: (k: string) => touched.push(`remove ${k}`) };
  return {
    touched,
    calls: [] as { cmd: string; args: unknown }[],
    backend: {} as Record<string, (args: never) => unknown>,
    events: new Map<string, ((e: { payload: unknown }) => void)[]>(),
  };
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: never) => {
    h.calls.push({ cmd, args });
    if (!h.backend[cmd]) throw `unexpected real command: ${cmd}`;
    return h.backend[cmd](args);
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (event: string, cb: (e: { payload: unknown }) => void) => { h.events.set(event, [...(h.events.get(event) ?? []), cb]); return () => {}; },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: async () => { h.touched.push("open dialog"); return "/real"; }, save: async () => { h.touched.push("save dialog"); return "/real"; } }));

const { api, pickPath, pickSavePath } = await import("../src/lib/api");
const { useApp } = await import("../src/lib/store");
const { DEMO, demoData } = await import("../src/lib/sandbox");
const { SPOTS, STEPS } = await import("../src/tour/spots");

const realGame = { id: "real-1", name: "My Real Game", source: "steam", playtimeSeconds: 60, syncStatus: "synced", favorite: false } as Game;
let db: { settings: Settings; games: Game[] };
const app = () => useApp.getState();
const data = () => Object.fromEntries(Object.entries(app()).filter(([k, v]) => typeof v !== "function" && k !== "world"));
const settle = (ms = 0) => new Promise((r) => setTimeout(r, ms));
const fire = (event: string, payload: unknown) => h.events.get(event)?.forEach((cb) => cb({ payload }));
const deferred = <T,>() => { let resolve!: (v: T) => void; const promise = new Promise<T>((r) => { resolve = r; }); return { promise, resolve }; };

beforeEach(async () => {
  app().exitTutorial();
  await settle();
  db = {
    settings: {
      onboardingComplete: true, deviceId: "real-device", deviceName: "Real Mac", accountMode: "google", googleEmail: "real@example.com",
      storage: { kind: "drive_folder", location: "Saves", syncIntervalMinutes: 60 }, ai: { provider: "ollama", model: "m", ollamaUrl: "http://localhost:1", redactSecrets: false },
      backup: { encryptionEnabled: true, keepLast: 50, verifySha256: true },
      ui: { runInBackground: true, launchAtLogin: true, gamepadNavigation: false, reduceMotion: false, theme: "nordic", accent: "rose", glass: true, liveBackground: true, checkUpdates: true },
      wine: { extraPrefixPaths: ["/x"], defaultBottleId: null }, library: { autoScanOnStartup: false, autoFindSaves: false, steamPlaytime: true, sort: "name" },
    },
    games: [realGame],
  };
  h.backend = {
    get_app_info: () => ({ version: "1", os: "macos", arch: "aarch64", dataDir: "/d", dbPath: "/d/db" }),
    get_settings: () => structuredClone(db.settings),
    update_settings: ({ settings }: { settings: Settings }) => { db.settings = settings; return structuredClone(settings); },
    list_games: () => structuredClone(db.games),
    running_games: () => [],
    refresh_steam_playtime: () => 0,
    organized: () => ({ collections: [{ id: "c", name: "Real list", gameIds: ["real-1"] }], tags: { "real-1": ["mine"] } }),
  };
  h.events.clear();
  useApp.setState({ view: "library", prevView: "library", gameId: null, search: "", toasts: [], crash: null, scanning: false, backingUp: {}, backingUpAll: false });
  await app().init();
  h.calls.length = 0;
  h.touched.length = 0;
});

describe("tutorial sandbox", () => {
  it("runs every backend command without touching the real app", async () => {
    app().startTutorial();
    const args: Record<string, unknown[]> = {
      updateSettings: [structuredClone(app().settings)], addGame: [{ name: "New", source: "local" }], setFavorite: [DEMO.neon, true],
      updateGame: [DEMO.neon, { name: "Renamed" }], setSecret: ["openai_api_key", "x"], detectSavePaths: [DEMO.neon], addGamePath: [DEMO.neon, "save", "/a"],
      setGamePathKind: ["demo-p1", "save"], backupNow: [DEMO.starlight, null, false], restoreSnapshot: ["demo-snap-3", false], tagSnapshot: ["demo-snap-1", "t"],
      crashContext: [DEMO.crash], analyzeCrash: [DEMO.crash], previewFix: [DEMO.crash, 0], applyFix: [DEMO.crash, 0, "tok-0"], undoFix: ["fb-0"],
      vaultGenerate: [true], vaultImport: [`GCVK1:${"A".repeat(43)}=`, true], setBottleBackend: ["b-cx", "dxvk"], resolveConflict: [DEMO.neon, "keep_local"],
      sharePairGame: ["demo-pair", DEMO.neon, null, { roots: {}, includeConfigs: false }], suggestPairMapping: [DEMO.starlight, "mock-pc", null],
      dryRunPair: [DEMO.starlight, "mock-pc", null, { roots: { "pc-save": "/a" }, includeConfigs: false }], launchGame: [DEMO.neon], googleSignIn: [false],
      setTags: [DEMO.neon, ["fast"]], createCollection: ["New list", DEMO.neon], renameCollection: ["demo-c1", "Renamed"], setInCollection: ["demo-c1", DEMO.neon, true], setNote: [DEMO.neon, "hi"],
      addScreenshots: [DEMO.neon, ["/a.png"]], createBranch: [DEMO.neon, "Second"], switchBranch: [DEMO.starlight, "demo-b2"], renameBranch: ["demo-b1", "Home"], copySnapshotToFolder: ["demo-snap-1"],
    };
    const failed: string[] = [];
    // Deletions and sign-out last, so earlier commands still have something to work on.
    const names = (Object.keys(api) as (keyof typeof api)[]).sort((a, b) => Number(/delete|remove|signOut/i.test(a)) - Number(/delete|remove|signOut/i.test(b)));
    await Promise.all(names.filter((n) => !/delete|remove|signOut|stopGame/i.test(n)).map(async (n) => {
      try { await (api[n] as (...a: unknown[]) => Promise<unknown>)(...(args[n] ?? [DEMO.starlight])); } catch (e) { failed.push(`${n}: ${e}`); }
    }));
    for (const n of names.filter((n) => /delete|remove|signOut/i.test(n))) await (api[n] as (...a: unknown[]) => Promise<unknown>)(DEMO.starlight);
    expect(await pickPath({ directory: true })).toMatch(/^\/Demo/);
    expect(await pickSavePath()).toMatch(/^\/Demo/);

    expect(h.calls).toEqual([]);
    expect(h.touched).toEqual([]);
    // Artwork search is off in the demo, and syncNow / testDrive race sign-in here; nothing else may fail.
    expect(failed.filter((f) => !/^(sgdb|syncNow|testDrive)/.test(f))).toEqual([]);
  }, 20_000);

  it("restores the exact UI state and settings on exit", async () => {
    app().openGame("real-1");
    app().setGameTab("launch");
    app().setSearch("real");
    const before = structuredClone(data());
    const dbBefore = structuredClone(db);

    app().startTutorial();
    expect(app().games.map((g) => g.name)).toEqual(["Starlight Valley", "Neon Drift", "Echoes of Ash"]);
    expect(app().settings!.ui.theme).toBe("nordic");
    expect(app().settings!.googleEmail).toBeNull();
    for (let i = 0; i < SPOTS.length; i++) { app().setTourSpot(i); SPOTS[i].enter(); }
    await app().saveSettings((s) => ({ ...s, ui: { ...s.ui, theme: "crimson", accent: "amber", launchAtLogin: false } }));
    expect(app().settings!.ui.theme).toBe("crimson");
    await app().backupGame(DEMO.starlight);
    await app().deleteGame(DEMO.neon);
    expect(app().organized.collections.map((c) => c.name)).not.toContain("Real list");
    await app().organize(() => api.createCollection("Demo list", null));
    app().openCollection("demo-c1");

    app().exitTutorial();
    expect(data()).toEqual(before); // immediately, not after a reload
    await settle();
    expect(data()).toEqual(before);
    expect(db).toEqual(dbBefore);
    expect(h.calls.map((c) => c.cmd).sort()).toEqual(["list_games", "running_games"]);
  });

  it("drops demo work still in flight at exit", async () => {
    app().startTutorial();
    void app().backupAll();
    void app().saveSettings((s) => ({ ...s, deviceName: "Leaked" }));
    void app().scanLibraries();
    app().demoSignIn();
    void app().syncNow();
    app().exitTutorial();
    await settle(1800);
    expect(app().settings).toEqual(db.settings);
    expect(app().games).toEqual([realGame]);
    expect([app().scanning, app().syncing, app().backingUpAll]).toEqual([false, false, false]);
    expect(app().toasts).toEqual([]);
    expect(h.calls.map((c) => c.cmd).sort()).toEqual(["list_games", "running_games"]);
  });

  it("holds real results and events until the tutorial ends", async () => {
    const scan = deferred<unknown>();
    h.backend.scan_libraries = () => scan.promise;
    void app().scanLibraries();
    app().startTutorial();
    expect(app().scanning).toBe(false);

    const found = { ...realGame, id: "real-2", name: "Just Installed" };
    db.games = [realGame, found];
    scan.resolve({ found: 2, added: [found], matched: 1, ignored: 0, steam: 2, gog: 0, epic: 0 });
    fire("game://exited", { gameId: "real-1", gameName: "My Real Game", sessionId: "s", crashed: true });
    await settle();
    expect(app().games).toHaveLength(3);
    expect(app().crash).toBeNull();
    expect(app().toasts).toEqual([]);

    app().exitTutorial();
    await settle(10);
    expect(app().scanning).toBe(false);
    expect(app().games.map((g) => g.id)).toEqual(["real-1", "real-2"]);
    expect(app().crash?.gameId).toBe("real-1");
    expect(app().toasts.map((t) => t.text)).toEqual(["Added 1 game: Just Installed"]);
  });

  it("restarting keeps the original state and starts from fresh demo data", async () => {
    const before = structuredClone(data());
    app().startTutorial();
    await app().deleteGame(DEMO.neon);
    app().startTutorial();
    expect(await api.listGames()).toHaveLength(3);
    app().exitTutorial();
    await settle();
    expect(data()).toEqual(before);
  });

  it("works offline: demo art is inline and no real account data is seeded", () => {
    const kv = demoData(db.settings);
    const all = ["gc.mock.settings", "gc.mock.games", "gc.mock.snaps", "gc.mock.paths", "gc.mock.pairs"].map((k) => kv.getItem(k)).join();
    expect(all).not.toMatch(/https:\/\/|Real Mac|real@example|real-device/);
    expect(JSON.parse(kv.getItem("gc.mock.games")!).every((g: Game) => g.coverUrl?.startsWith("data:image/svg+xml"))).toBe(true);
  });
});

it("covers the seven tour steps in order", () => {
  expect(STEPS).toHaveLength(7);
  expect([...new Set(SPOTS.map((s) => s.step))]).toEqual([1, 2, 3, 4, 5, 6, 7]);
  expect(SPOTS.map((s) => s.step)).toEqual(SPOTS.map((s) => s.step).sort());
});
