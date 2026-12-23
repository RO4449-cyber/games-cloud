// The tutorial's demo library. Everything here is built fresh into a Map each time the
// tutorial starts and is garbage once it ends: nothing is read from or written to the
// database, disk, keychain, localStorage or Drive.

import { DEMO_EMAIL, LS, type KV } from "./mock";
import type { Branch, Organized, Screenshot, Game, GamePath, Pair, PlaySession, PlaySpan, Settings, Snapshot } from "./types";

export const DEMO = { starlight: "demo-starlight", neon: "demo-neon", ashes: "demo-ashes", crash: "demo-crash" } as const;

const HOUR = 3600_000;
const DAY = 24 * HOUR;
const ago = (ms: number) => new Date(Date.now() - ms).toISOString();

// ---------------------------------------------------------------- cover art

const svg = (w: number, h: number, body: string) =>
  `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" preserveAspectRatio="xMidYMid slice">${body}</svg>`)}`;

/** Deterministic scatter, so the art is the same on every run. */
const dots = (n: number, w: number, h: number, dot: (x: number, y: number, i: number) => string) =>
  Array.from({ length: n }, (_, i) => dot(((i * 73.13 + 17) % 100) / 100 * w, ((i * 41.77 + 9) % 100) / 100 * h, i)).join("");

const title = (lines: string[], fill: string) =>
  lines.map((l, i) => `<text x="150" y="${98 + i * 34}" text-anchor="middle" font-family="Inter,system-ui,sans-serif" font-size="29" font-weight="700" letter-spacing="1.5" fill="${fill}">${l}</text>`).join("");

type Scene = (w: number, h: number) => string;
const starlight: Scene = (w, h) => `
  <rect width="${w}" height="${h}" fill="#16213f"/><rect y="${h * 0.42}" width="${w}" height="${h * 0.58}" fill="#24345c"/>
  ${dots(38, w, h * 0.6, (x, y, i) => `<circle cx="${x}" cy="${y}" r="${1 + (i % 3) * 0.6}" fill="#f4e9c1" opacity="${0.4 + (i % 4) * 0.15}"/>`)}
  <circle cx="${w * 0.72}" cy="${h * 0.4}" r="${h * 0.075}" fill="#f4e3a8"/>
  <path d="M0 ${h * 0.68} Q${w * 0.25} ${h * 0.52} ${w * 0.55} ${h * 0.66} T${w} ${h * 0.6} V${h} H0Z" fill="#2f5a4e"/>
  <path d="M0 ${h * 0.82} Q${w * 0.35} ${h * 0.68} ${w * 0.7} ${h * 0.8} T${w} ${h * 0.76} V${h} H0Z" fill="#1f4038"/>
  <path d="M${w * 0.3} ${h * 0.73}h${h * 0.09}v${h * 0.07}h-${h * 0.09}z M${w * 0.3 - h * 0.015} ${h * 0.73}l${h * 0.06}-${h * 0.05} ${h * 0.06} ${h * 0.05}z" fill="#8c4f3f"/>
  <rect x="${w * 0.3 + h * 0.035}" y="${h * 0.755}" width="${h * 0.02}" height="${h * 0.022}" fill="#ffd97a"/>`;
const neon: Scene = (w, h) => `
  <rect width="${w}" height="${h}" fill="#1b1430"/><circle cx="${w / 2}" cy="${h * 0.5}" r="${h * 0.17}" fill="#e2627c"/>
  ${[0.49, 0.535, 0.58, 0.62].map((y, i) => `<rect y="${h * y}" width="${w}" height="${3 + i * 2}" fill="#1b1430"/>`).join("")}
  ${dots(16, w, 1, (x, _, i) => `<rect x="${x}" y="${h * (0.6 - (i % 5) * 0.035)}" width="${h * 0.045}" height="${h * 0.3}" fill="#120d22"/>`)}
  <rect y="${h * 0.64}" width="${w}" height="${h * 0.36}" fill="#0f0b1c"/>
  <path d="M${w / 2 - h * 0.03} ${h * 0.64}L${w / 2 - h * 0.3} ${h}h${h * 0.6}L${w / 2 + h * 0.03} ${h * 0.64}z" fill="#231b3d"/>
  <path d="M${w / 2} ${h * 0.66}v${h * 0.34}" stroke="#5fc8d8" stroke-width="4" stroke-dasharray="14 16"/>
  <path d="M${w / 2 - h * 0.09} ${h * 0.86}l${h * 0.025}-${h * 0.05}h${h * 0.13}l${h * 0.025} ${h * 0.05}v${h * 0.04}h-${h * 0.18}z" fill="#5fc8d8"/>
  <path d="M${w / 2 - h * 0.08} ${h * 0.875}h${h * 0.03}m${h * 0.1} 0h${h * 0.03}" stroke="#ff8398" stroke-width="5"/>`;
const ashes: Scene = (w, h) => `
  <rect width="${w}" height="${h}" fill="#2a2023"/><rect y="${h * 0.35}" width="${w}" height="${h * 0.4}" fill="#4a2c29"/>
  <path d="M0 ${h * 0.72}L${w * 0.22} ${h * 0.45} ${w * 0.4} ${h * 0.62} ${w * 0.62} ${h * 0.32} ${w * 0.68} ${h * 0.32} ${w} ${h * 0.7}V${h}H0Z" fill="#1c1517"/>
  <path d="M${w * 0.62} ${h * 0.32}h${w * 0.06}l-${w * 0.012} ${h * 0.1}-${w * 0.02} ${h * 0.14}-${w * 0.012}-${h * 0.13}z" fill="#d9632f"/>
  <path d="M0 ${h * 0.86}L${w * 0.3} ${h * 0.76} ${w * 0.7} ${h * 0.88} ${w} ${h * 0.8}V${h}H0Z" fill="#110d0e"/>
  ${dots(30, w, h * 0.85, (x, y, i) => `<circle cx="${x}" cy="${y}" r="${1 + (i % 3) * 0.7}" fill="${i % 3 ? "#8d807d" : "#e98a4e"}" opacity="${0.35 + (i % 4) * 0.12}"/>`)}`;

const cover = (s: Scene, lines: string[], fill: string) => svg(300, 400, s(300, 400) + title(lines, fill));
const hero = (s: Scene) => svg(1600, 600, s(1600, 600));

// ---------------------------------------------------------------- seed data

const HEX = "0123456789abcdef";
const fakeSha = (seed: number) => Array.from({ length: 64 }, (_, i) => HEX[(seed * 31 + i * 7 + ((i * i * seed) % 13)) % 16]).join("");

function snap(n: number, gameId: string, age: number, x: Partial<Snapshot>): Snapshot {
  const sizeBytes = 1_120_000 + n * 86_500;
  return {
    id: `demo-snap-${n}`, gameId, createdAt: ago(age), deviceName: "Demo Mac", tag: null, kind: "auto", playtimeSeconds: 0,
    sizeBytes, archiveBytes: Math.round(sizeBytes * 0.29), fileCount: 6, sha256: fakeSha(n + 3), encrypted: false, provider: "local", cloud: "local", ...x,
  };
}

function game(id: string, name: string, x: Partial<Game>): Game {
  return {
    id, name, source: "local", execPath: `/Demo/${name}`, workingDir: null, launchArgs: "", env: {}, bottleId: null, graphicsBackend: null, steamAppId: null,
    sgdbId: null, coverUrl: null, heroUrl: null, logoUrl: null, playtimeSeconds: 0, steamSeconds: 0, lastPlayedAt: null, lastBackupAt: null, syncStatus: "synced", favorite: false,
    createdAt: ago(60 * DAY), storeId: null, installDir: null, origin: "scan", ...x,
  };
}

/** The user's look and input preferences carry over; accounts, paths and keys never do. */
export function demoSettings(real: Settings): Settings {
  return {
    onboardingComplete: true, deviceId: "demo-device", deviceName: "Demo Mac", accountMode: "offline", googleEmail: null,
    storage: { kind: "local", location: null, syncIntervalMinutes: 15 },
    ai: { provider: "anthropic", model: null, ollamaUrl: "http://localhost:11434", redactSecrets: true },
    backup: { encryptionEnabled: false, keepLast: 20, verifySha256: true },
    ui: { ...real.ui }, wine: { extraPrefixPaths: [], defaultBottleId: null }, library: { autoScanOnStartup: true, autoFindSaves: true, steamPlaytime: true, sort: "recent" },
  };
}

export function demoData(real: Settings): KV & { size: () => number } {
  const m = new Map<string, string>();
  const put = (k: string, v: unknown) => m.set(k, JSON.stringify(v));

  put(LS.settings, demoSettings(real));
  put(LS.games, [
    game(DEMO.starlight, "Starlight Valley", {
      source: "steam", steamAppId: "0", coverUrl: cover(starlight, ["STARLIGHT", "VALLEY"], "#f7eccb"), heroUrl: hero(starlight),
      playtimeSeconds: 47 * 3600 + 1260, lastPlayedAt: ago(2 * HOUR), lastBackupAt: ago(2 * HOUR), favorite: true,
    }),
    game(DEMO.neon, "Neon Drift", {
      source: "gog", coverUrl: cover(neon, ["NEON", "DRIFT"], "#f3dbe2"), heroUrl: hero(neon),
      playtimeSeconds: 12 * 3600 + 2400, lastPlayedAt: ago(26 * HOUR), lastBackupAt: ago(26 * HOUR), syncStatus: "queued",
    }),
    game(DEMO.ashes, "Echoes of Ash", {
      source: "wine", bottleId: "b-cx", graphicsBackend: "dxvk", coverUrl: cover(ashes, ["ECHOES", "OF ASH"], "#ecd9cf"), heroUrl: hero(ashes),
      playtimeSeconds: 5 * 3600 + 900, lastPlayedAt: ago(5 * HOUR), lastBackupAt: ago(3 * DAY),
    }),
  ] satisfies Game[]);
  const path = (id: string, gameId: string, kind: GamePath["kind"], p: string): GamePath => ({ id, gameId, kind, path: p, platform: "macos", origin: "ludusavi", exists: true });
  put(LS.paths, [
    path("demo-p1", DEMO.starlight, "save", "~/Library/Application Support/StarlightValley/Saves"),
    path("demo-p2", DEMO.starlight, "config", "~/Library/Application Support/StarlightValley/startup_preferences"),
    path("demo-p3", DEMO.neon, "save", "~/Library/Application Support/NeonDrift/Profiles"),
    path("demo-p4", DEMO.ashes, "save", "~/Demo Bottle/drive_c/users/crossover/Saved Games/EchoesOfAsh"),
  ]);
  put(LS.snaps, [
    snap(1, DEMO.starlight, 2 * HOUR, { playtimeSeconds: 47 * 3600 + 1260 }),
    snap(2, DEMO.starlight, 27 * HOUR, { kind: "safety", tag: "Before restore", playtimeSeconds: 44 * 3600 }),
    snap(3, DEMO.starlight, 3 * DAY, { kind: "manual", tag: "Before year 3", playtimeSeconds: 41 * 3600 }),
    snap(4, DEMO.neon, 26 * HOUR, { cloud: "queued", provider: "gdrive", playtimeSeconds: 12 * 3600 + 2400 }),
    snap(5, DEMO.ashes, 3 * DAY, { playtimeSeconds: 5 * 3600 }),
  ]);
  const session = (id: string, gameId: string, start: number, len: number, crashed = false): PlaySession =>
    ({ id, gameId, startedAt: ago(start), endedAt: ago(start - len), exitCode: crashed ? 1 : 0, crashed, tracked: true, logPath: "demo.log" });
  put(LS.sessions, [
    session("demo-s1", DEMO.starlight, 4 * HOUR, 2 * HOUR),
    session(DEMO.crash, DEMO.ashes, 5 * HOUR, 2000, true),
    session("demo-s2", DEMO.neon, 27 * HOUR, HOUR),
    session("demo-s3", DEMO.starlight, 30 * HOUR, 3 * HOUR),
  ]);
  // Older play, only for the Stats page: evenings over four months, tapering between games.
  put(LS.history, Array.from({ length: 120 }, (_, i) => i + 2).filter((d) => (d * 7919) % 10 < 5).map((d): PlaySpan => {
    const start = new Date();
    start.setDate(start.getDate() - d);
    start.setHours(18 + (d % 4), (d * 13) % 60, 0, 0);
    const minutes = 25 + ((d * 37) % 110);
    const gameId = d % 11 === 0 ? DEMO.ashes : d % 4 === 0 ? DEMO.neon : DEMO.starlight;
    return { gameId, startedAt: start.toISOString(), endedAt: new Date(start.getTime() + minutes * 60_000).toISOString() };
  }));
  put(LS.pairs, [{
    id: "demo-pair", createdAt: ago(20 * DAY),
    device: { id: "mock-pc", name: "Gaming PC", platform: "windows", isSelf: false, lastSeen: ago(HOUR), paired: true },
    games: [{ gameId: DEMO.starlight, gameName: "Starlight Valley", cloudKey: "name:starlight valley", mapping: { roots: { "pc-save": "~/Library/Application Support/StarlightValley/Saves" }, includeConfigs: false } }],
  }] satisfies Pair[]);
  put(LS.organized, {
    collections: [{ id: "demo-c1", name: "Cozy evenings", gameIds: [DEMO.starlight] }, { id: "demo-c2", name: "Finish this year", gameIds: [DEMO.ashes, DEMO.neon] }],
    tags: { [DEMO.starlight]: ["farming", "relaxing"], [DEMO.neon]: ["racing"], [DEMO.ashes]: ["story", "tough"] },
  } satisfies Organized);
  put(LS.notes, { [DEMO.starlight]: "Winter plan\n- Give Mira the opal on day 12\n- Cave level 80: bring the lantern\n- Save up for the second barn" });
  put(LS.shots, ([[starlight, 5], [starlight, 29], [starlight, 76]] as const).map(([s, h], i): Screenshot => ({ id: `demo-shot-${i}`, gameId: DEMO.starlight, path: svg(1600 - i * 250, 900 - i * 90, s(1600 - i * 250, 900 - i * 90)), takenAt: ago(h * HOUR) })));
  put(LS.branches, [
    { id: "demo-b1", gameId: DEMO.starlight, name: "Main farm", active: true, updatedAt: ago(20 * DAY), snapshotId: "demo-snap-3" },
    { id: "demo-b2", gameId: DEMO.starlight, name: "Co-op with Sam", active: false, updatedAt: ago(3 * DAY), snapshotId: "demo-snap-3" },
  ] satisfies Branch[]);
  put(LS.secrets, { anthropic_api_key: true }); // a flag, not a key
  put(LS.manifest, { downloadedAt: ago(DAY), gameCount: 18734, etag: "demo" });
  put(LS.seeded, 1); // no surprise sync conflict mid-tour

  return { getItem: (k) => m.get(k) ?? null, setItem: (k, v) => void m.set(k, v), removeItem: (k) => void m.delete(k), size: () => m.size };
}

/** Put the sandbox in its signed-in state without playing the sign-in animation (when that step is skipped). */
export function demoSignIn(data: KV): void {
  const s = JSON.parse(data.getItem(LS.settings)!) as Settings;
  if (s.accountMode === "google") return;
  data.setItem(LS.google, JSON.stringify({ email: DEMO_EMAIL, folderAccess: false }));
  data.setItem(LS.settings, JSON.stringify({ ...s, accountMode: "google", googleEmail: DEMO_EMAIL, storage: { ...s.storage, kind: "drive_app_data", location: null } }));
}
