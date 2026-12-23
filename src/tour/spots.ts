import { DEMO } from "../lib/sandbox";
import { useApp } from "../lib/store";

export const STEPS = ["Library & quick actions", "Save Timeline & restore", "Cloud account & sync", "Device Sync Pairs", "Crash Doctor", "Security & themes", "All set"] as const;

export interface Spot {
  /** 1-based, one of STEPS. A step can highlight several things in turn. */
  step: number;
  /** `data-tour` value of the element to highlight; null centers the card. */
  target: string | null;
  title: string;
  body: string;
  /** Something the user can try inside the highlighted area. */
  tryIt?: string;
  legend?: { dot: string; label: string; text: string }[];
  /** Bring the app to the right screen. Safe to run from any other spot, in either direction. */
  enter: () => void;
}

const app = () => useApp.getState();
/** Close whatever a previous spot (or the user) left open. */
const tidy = () => useApp.setState({ doctorSessionId: null, attentionGameId: null, crash: null, signIn: null, search: "" });
const library = () => { tidy(); app().setView("library"); };
const saves = () => {
  tidy();
  if (app().view !== "game" || app().gameId !== DEMO.starlight) { app().setView("library"); app().openGame(DEMO.starlight); }
  app().setGameTab("saves");
};
const settings = (tab: string) => () => { tidy(); app().openSettings(tab); };
const doctor = (open: boolean) => () => { tidy(); app().openDoctor(open ? DEMO.crash : null); };

export const SPOTS: Spot[] = [
  {
    step: 1, target: `card-${DEMO.starlight}`, enter: library,
    title: "Play or back up from the card",
    body: "Hover any game for this bar. Play launches it and tracks your time; the drive icon backs up its saves right away.",
    tryIt: "Click the drive icon to back up Starlight Valley.",
  },
  {
    step: 1, target: "library-actions", enter: library,
    title: "Fill your library, back it all up",
    body: "Scan Libraries finds installed Steam, GOG and Epic games. The icon beside it backs up every game in one go, and tells you which ones need a save location. A badge on each cover shows its state: Neon Drift is Offline Queued, so its backup uploads once you're back online.",
  },
  {
    step: 2, target: "save-paths", enter: saves,
    title: "Saves and configs stay apart",
    body: "Save folders sync everywhere. Config files, like resolution and graphics, are backed up but kept per device, so your PC never overwrites your Mac's display settings.",
  },
  {
    step: 2, target: "timeline", enter: saves,
    title: "Go back to any save",
    body: "Each snapshot carries a SHA-256 fingerprint that's checked before anything is restored. Restore saves your current files first as a Safety backup, like the amber one here, so you can always undo.",
    tryIt: "Click Restore on “Before year 3”.",
  },
  {
    step: 3, target: "account", enter: () => { tidy(); app().openSettings("account"); },
    title: "Your cloud, at a glance",
    body: "This corner shows where your saves go. Signed out, everything stays on this device.",
    legend: [
      { dot: "bg-slate-500", label: "Local", text: "saved on this device only" },
      { dot: "bg-accent-500 animate-sync-pulse", label: "Syncing", text: "uploading or pulling saves" },
      { dot: "bg-emerald-400", label: "Synced", text: "signed in and up to date" },
    ],
    tryIt: "Click Sign in. It's simulated here: no browser, no real account.",
  },
  {
    step: 3, target: "storage", enter: () => { settings("account")(); app().demoSignIn(); },
    title: "Hidden in your own Drive",
    body: "Drive (hidden) is the recommended choice: a private app folder (appDataFolder) that only Games Cloud can open and that never clutters your files. You can also use a visible Drive folder, or a local or NAS folder.",
  },
  {
    step: 4, target: "pair", enter: () => { settings("pairs")(); app().demoSignIn(); },
    title: "One save, Mac and Windows",
    body: "Pair two devices, then map each game's folder: AppData on the PC to its place on your Mac, including inside a Wine bottle. A dry run lists every file a sync would add, replace or remove before you turn it on.",
    tryIt: "Click Edit mapping, then Dry run.",
  },
  {
    step: 5, target: "crash-row", enter: doctor(false),
    title: "Crashes are caught for you",
    body: "When a game exits with an error or closes seconds after launch, it lands here with its logs. Echoes of Ash just had a bad start.",
    tryIt: "Click the crash to open it, or press Next.",
  },
  {
    step: 5, target: "redaction", enter: doctor(true),
    title: "Secrets are removed first",
    body: "Usernames, home paths, e-mails, tokens and API keys are stripped before a report can go to a cloud AI. Nothing is sent until you press Analyze, and in this tutorial nothing is sent at all.",
    tryIt: "Click Inspect to read the exact report.",
  },
  {
    step: 5, target: "diagnose", enter: doctor(true),
    title: "A diagnosis, then a fix you approve",
    body: "Analyze explains the crash and suggests fixes. You review the exact change before it's applied, the original is backed up, and most fixes can be undone with one click.",
    tryIt: "Click Analyze, then Review a fix, tick the box and apply it.",
  },
  {
    step: 6, target: "encryption", enter: settings("backups"),
    title: "Encrypt with your own key",
    body: "Turn this on and snapshots are encrypted on this device before upload. Only your Vault Key opens them. Save a copy of it: without the key, nobody can recover those backups.",
  },
  {
    step: 6, target: "background", enter: settings("ui"),
    title: "Works while it's closed",
    body: "Games Cloud stays in the menu bar or tray after you close the window, so saves are backed up the moment a game exits.",
  },
  {
    step: 6, target: "themes", enter: settings("ui"),
    title: "Make it yours",
    body: "Five themes, plus an accent color that works on top of any of them.",
    tryIt: "Pick a theme. Your own choice comes back when the tutorial ends.",
  },
  {
    step: 7, target: null, enter: library,
    title: "You're ready",
    body: "The demo games disappear when you leave, and your library is exactly as you left it. You can replay this any time from the ? in the sidebar.",
  },
];
