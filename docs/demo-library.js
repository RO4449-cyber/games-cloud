// Fills the browser preview with invented games, for README screenshots.
// In the console at http://localhost:1420: await (await import("/docs/demo-library.js")).seed()

const HOUR = 3600_000, DAY = 24 * HOUR;
const ago = (ms) => new Date(Date.now() - ms).toISOString();
const svg = (w, h, body) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" preserveAspectRatio="xMidYMid slice">${body}</svg>`)}`;
const many = (n, f) => Array.from({ length: n }, (_, i) => f(((i * 73.13 + 17) % 100) / 100, ((i * 41.77 + 9) % 100) / 100, i)).join("");
const sky = (w, h, a, b) => `<defs><linearGradient id="s" x2="0" y2="1"><stop stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs><rect width="${w}" height="${h}" fill="url(#s)"/>`;

const SCENES = {
  tide: (w, h) => `${sky(w, h, "#0d3b4f", "#2f8f8b")}<circle cx="${w * 0.3}" cy="${h * 0.42}" r="${h * 0.1}" fill="#f7d9a0"/>
    ${[0.56, 0.66, 0.77, 0.88].map((y, i) => `<path d="M0 ${h * y}q${w / 8} -${h * 0.05} ${w / 4} 0t${w / 4} 0t${w / 4} 0t${w / 4} 0V${h}H0z" fill="${["#22747a", "#1a5f69", "#134b58", "#0c3643"][i]}"/>`).join("")}
    <path d="M${w * 0.6} ${h * 0.64}h${h * 0.2}l-${h * 0.04} ${h * 0.06}h-${h * 0.12}z" fill="#8a4b32"/><path d="M${w * 0.6 + h * 0.1} ${h * 0.63}V${h * 0.42}l${h * 0.09} ${h * 0.19}z" fill="#f3ead6"/>`,
  orbit: (w, h) => `${sky(w, h, "#0b0d22", "#251a45")}${many(60, (x, y, i) => `<circle cx="${x * w}" cy="${y * h}" r="${0.8 + (i % 3) * 0.6}" fill="#dfe6ff" opacity="${0.3 + (i % 4) * 0.17}"/>`)}
    <circle cx="${w * 0.62}" cy="${h * 0.52}" r="${h * 0.19}" fill="#c96f4a"/><path d="M${w * 0.62 - h * 0.185} ${h * 0.48}q${h * 0.18} ${h * 0.06} ${h * 0.37} 0v${h * 0.05}q-${h * 0.18} ${h * 0.06}-${h * 0.375} 0z" fill="#e2935f"/>
    <ellipse cx="${w * 0.62}" cy="${h * 0.52}" rx="${h * 0.32}" ry="${h * 0.055}" fill="none" stroke="#e8cfa8" stroke-width="${h * 0.012}" transform="rotate(-14 ${w * 0.62} ${h * 0.52})"/><circle cx="${w * 0.2}" cy="${h * 0.75}" r="${h * 0.05}" fill="#7f8bb8"/>`,
  dune: (w, h) => `${sky(w, h, "#e8a86a", "#f2cf9b")}<circle cx="${w * 0.7}" cy="${h * 0.42}" r="${h * 0.09}" fill="#fff0cf"/>
    <path d="M0 ${h * 0.68}Q${w * 0.3} ${h * 0.5} ${w * 0.62} ${h * 0.68}T${w} ${h * 0.62}V${h}H0z" fill="#c9793f"/><path d="M0 ${h * 0.82}Q${w * 0.4} ${h * 0.62} ${w * 0.75} ${h * 0.82}T${w} ${h * 0.8}V${h}H0z" fill="#a4562f"/>
    <path d="M0 ${h * 0.94}Q${w * 0.3} ${h * 0.82} ${w} ${h * 0.95}V${h}H0z" fill="#7a3b24"/><path d="M${w * 0.3} ${h * 0.6}l${h * 0.07}-${h * 0.13} ${h * 0.07} ${h * 0.13}z" fill="#8c4a2d"/>`,
  frost: (w, h) => `${sky(w, h, "#1d3358", "#7fa6c9")}<path d="M0 ${h * 0.75}L${w * 0.25} ${h * 0.38} ${w * 0.45} ${h * 0.66} ${w * 0.7} ${h * 0.3} ${w} ${h * 0.7}V${h}H0z" fill="#4d6f96"/>
    <path d="M${w * 0.7} ${h * 0.3}l-${w * 0.09} ${h * 0.12} ${w * 0.05}-${h * 0.02} ${w * 0.04} ${h * 0.04} ${w * 0.04}-${h * 0.05} ${w * 0.055} ${h * 0.03}zM${w * 0.25} ${h * 0.38}l-${w * 0.07} ${h * 0.1} ${w * 0.05}-${h * 0.01} ${w * 0.03} ${h * 0.03} ${w * 0.05}-${h * 0.04}z" fill="#eef5fb"/>
    <path d="M0 ${h * 0.84}Q${w * 0.5} ${h * 0.72} ${w} ${h * 0.84}V${h}H0z" fill="#dce9f3"/>${many(34, (x, y, i) => `<circle cx="${x * w}" cy="${y * h}" r="${1.2 + (i % 3)}" fill="#fff" opacity=".75"/>`)}`,
  grove: (w, h) => `${sky(w, h, "#16322b", "#4f8a5b")}${many(9, (x, _, i) => `<path d="M${x * w} ${h * 0.9}l${h * 0.09}-${h * (0.45 + (i % 3) * 0.08)} ${h * 0.09} ${h * (0.45 + (i % 3) * 0.08)}z" fill="${["#24513f", "#1c4335", "#2f6249"][i % 3]}"/>`)}
    <path d="M0 ${h * 0.86}Q${w * 0.5} ${h * 0.76} ${w} ${h * 0.86}V${h}H0z" fill="#122a22"/>${many(16, (x, y) => `<circle cx="${x * w}" cy="${h * (0.45 + y * 0.45)}" r="3" fill="#f4e58c" opacity=".85"/>`)}`,
  vault: (w, h) => `${sky(w, h, "#2b2433", "#4b3a4a")}${many(14, (x, y) => `<rect x="${x * w}" y="${y * h}" width="${h * 0.16}" height="${h * 0.07}" fill="#5d4a5b" opacity=".5"/>`)}
    <path d="M${w / 2 - h * 0.16} ${h * 0.92}V${h * 0.55}a${h * 0.16} ${h * 0.16} 0 0 1 ${h * 0.32} 0V${h * 0.92}z" fill="#17121c"/><path d="M${w / 2 - h * 0.12} ${h * 0.92}V${h * 0.56}a${h * 0.12} ${h * 0.12} 0 0 1 ${h * 0.24} 0V${h * 0.92}z" fill="#d99a3e"/>
    <circle cx="${w / 2}" cy="${h * 0.66}" r="${h * 0.028}" fill="#17121c"/><path d="M${w / 2 - h * 0.012} ${h * 0.67}h${h * 0.024}l${h * 0.012} ${h * 0.08}h-${h * 0.048}z" fill="#17121c"/><rect y="${h * 0.9}" width="${w}" height="${h * 0.1}" fill="#17121c"/>`,
  circuit: (w, h) => `${sky(w, h, "#101a26", "#1d3346")}${many(12, (x, y, i) => `<path d="M${x * w} ${y * h}h${h * 0.1}v${h * 0.08}h${h * 0.08}" fill="none" stroke="${i % 3 ? "#3f7f93" : "#e0b04c"}" stroke-width="4"/><circle cx="${x * w}" cy="${y * h}" r="6" fill="${i % 3 ? "#3f7f93" : "#e0b04c"}"/>`)}
    <rect x="${w / 2 - h * 0.13}" y="${h * 0.48}" width="${h * 0.26}" height="${h * 0.26}" rx="14" fill="#0c141d" stroke="#5fb3c8" stroke-width="5"/><circle cx="${w / 2 - h * 0.05}" cy="${h * 0.59}" r="${h * 0.02}" fill="#8fe0ee"/><circle cx="${w / 2 + h * 0.05}" cy="${h * 0.59}" r="${h * 0.02}" fill="#8fe0ee"/><path d="M${w / 2 - h * 0.05} ${h * 0.66}h${h * 0.1}" stroke="#8fe0ee" stroke-width="6"/>`,
};
const GAMES = [
  ["Tidebound", ["TIDEBOUND"], "tide", "steam", 31, 8, "#f7ecd2", ["sailing", "relaxing"]],
  ["Ninth Orbit", ["NINTH", "ORBIT"], "orbit", "epic", 63, 30, "#e6e3fb", ["space", "strategy"]],
  ["Saltglass Road", ["SALTGLASS", "ROAD"], "dune", "gog", 18, 52, "#5a2a18", ["story"]],
  ["Whitepeak", ["WHITEPEAK"], "frost", "steam", 9, 75, "#f2f8fd", ["survival", "tough"]],
  ["Fernlight", ["FERNLIGHT"], "grove", "wine", 22, 120, "#e9f3d0", ["relaxing", "co-op"]],
  ["The Brass Door", ["THE", "BRASS DOOR"], "vault", "gog", 6, 200, "#f0d9ae", ["puzzle"]],
  ["Bolt & Bot", ["BOLT", "& BOT"], "circuit", "steam", 0, null, "#c8ecf3", ["puzzle", "co-op"]],
];

export async function seed(theme = "midnight") {
  const { demoData, DEMO } = await import("/src/lib/sandbox.ts");
  const store = (k, v) => localStorage.setItem(`gc.mock.${k}`, typeof v === "string" ? v : JSON.stringify(v));
  const ui = { runInBackground: true, launchAtLogin: false, gamepadNavigation: true, reduceMotion: true, theme, accent: "auto", glass: true, checkUpdates: true };
  const demo = demoData({ ui });
  const get = (k) => JSON.parse(demo.getItem(`gc.mock.${k}`));
  for (const k of ["paths", "snaps", "sessions", "history", "pairs", "secrets", "manifest", "seeded", "notes", "shots", "branches"]) store(k, get(k));
  const base = get("games");
  const extra = GAMES.map(([name, lines, scene, source, hours, last, fill, _], i) => ({
    ...base[1], id: `x-${i}`, name, source, bottleId: null, graphicsBackend: null, favorite: i === 1,
    coverUrl: svg(300, 400, SCENES[scene](300, 400) + lines.map((l, n) => `<text x="150" y="${98 + n * 34}" text-anchor="middle" font-family="Inter,system-ui,sans-serif" font-size="${l.length > 9 ? 26 : 30}" font-weight="700" letter-spacing="1.5" fill="${fill}">${l}</text>`).join("")),
    heroUrl: svg(1600, 600, SCENES[scene](1600, 600)), playtimeSeconds: hours * 3600 + 1500 * (hours ? 1 : 0),
    lastPlayedAt: last ? ago(last * HOUR) : null, lastBackupAt: last ? ago(last * HOUR) : null, syncStatus: last ? "synced" : "offline",
  }));
  const at = (g) => g.lastPlayedAt ?? "";
  store("games", [...base.map((g) => ({ ...g, syncStatus: "synced" })), ...extra].sort((a, b) => Number(b.favorite) - Number(a.favorite) || at(b).localeCompare(at(a))));
  store("history", get("history").map((h, i) => (i % 5 === 0 ? { ...h, gameId: `x-${i % 3}` } : h)));
  const org = get("organized");
  store("organized", { collections: [{ id: "c1", name: "Cozy evenings", gameIds: [DEMO.starlight, "x-0", "x-4"] }, { id: "c2", name: "Finish this year", gameIds: [DEMO.ashes, "x-2", "x-5"] }, { id: "c3", name: "With friends", gameIds: ["x-4", "x-6", DEMO.neon] }],
    tags: { ...org.tags, ...Object.fromEntries(GAMES.map((g, i) => [`x-${i}`, g[7]])) } });
  store("google", { email: "player@example.com", folderAccess: false });
  store("settings", { ...get("settings"), deviceName: "My Mac", accountMode: "google", googleEmail: "player@example.com", storage: { kind: "drive_app_data", location: null, syncIntervalMinutes: 15 }, ui });
  location.href = "/";
}
