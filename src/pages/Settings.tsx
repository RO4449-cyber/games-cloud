import { canUpdate, useUpdates } from "../lib/updates";
import { confirmAction } from "../components/Confirm";
import { fmtCount, fmtDate } from "../lib/format";
import clsx from "clsx";
import { AnimatePresence, motion } from "framer-motion";
import {
  Bot, Check, Cloud, CloudOff, Compass, CloudUpload, Copy, LogOut, Cpu, Eye, EyeOff, FileCheck, Palette, ScanSearch, FolderSearch, Gamepad2, HardDrive, KeyRound, Laptop, Link2, Loader2, Lock, MonitorSmartphone,
  Layers, Power, RefreshCw, RotateCcw, ShieldCheck, Sparkles, Wine,
Download, Clock, Images,
} from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { BACKENDS, PathInput } from "../components/LaunchSettings";
import { GoogleSignInButton, useGoogleStatus } from "../components/CloudDialogs";
import { Modal } from "../components/Modal";
import { SyncPairs } from "../components/SyncPairs";
import { Button, Card, CommitInput, Input, Pill, Row, Segmented, Toggle } from "../components/ui";
import { api } from "../lib/api";
import { useApp } from "../lib/store";
import { THEMES } from "../lib/themes";
import type { Accent, AiProvider, Bottle, EnvScan, ManifestStatus, QueueItem, StorageInfo, VaultStatus, VerifyReport, SecretName, SecretStatus, StorageKind, ThemeId } from "../lib/types";

type Tab = "account" | "pairs" | "wine" | "backups" | "ai" | "ui";

const TABS: { id: Tab; label: string; icon: ReactNode }[] = [
  { id: "account", label: "Account & Cloud", icon: <Cloud size={16} /> },
  { id: "pairs", label: "Sync Pairs", icon: <Link2 size={16} /> },
  { id: "wine", label: "Wine & Paths", icon: <Wine size={16} /> },
  { id: "backups", label: "Backups & Security", icon: <ShieldCheck size={16} /> },
  { id: "ai", label: "AI Doctor", icon: <Bot size={16} /> },
  { id: "ui", label: "UI & Controller", icon: <Gamepad2 size={16} /> },
];

export function SettingsPage() {
  // Other screens can deep-link a tab (e.g. a conflict → Sync Pairs).
  const tab = (useApp((x) => x.settingsTab) as Tab | null) ?? "account";
  const setTab = useApp((x) => x.openSettings);
  const [secrets, setSecrets] = useState<SecretStatus>({});
  const refreshSecrets = () => api.secretStatus().then(setSecrets).catch(() => {});
  useEffect(() => { refreshSecrets(); }, []);

  return (
    <div className="flex h-full flex-col">
      <header data-tauri-drag-region className="px-8 pb-5 pt-10">
        <h1 className="text-2xl font-semibold tracking-tight">Settings</h1>
      </header>
      <div className="flex min-h-0 flex-1 gap-8 px-8">
        <nav className="relative w-48 shrink-0 space-y-0.5 border-l border-line">
          {TABS.map((t) => (
            <button key={t.id} onClick={() => setTab(t.id)}
              aria-current={tab === t.id ? "page" : undefined}
              className={clsx("relative flex h-8 w-full items-center gap-2.5 px-3.5 text-[13px] transition-[color,transform] active:scale-[0.98]", tab === t.id ? "text-fg" : "text-muted hover:text-slate-200")}>
              {tab === t.id && <motion.span layoutId="settings-tab" className="absolute inset-y-1 -left-px w-[2px] rounded-full bg-accent-500" transition={{ type: "spring", stiffness: 520, damping: 42 }} />}
              <span className={clsx("relative", tab === t.id ? "text-accent-400" : "text-faint")}>{t.icon}</span>
              <span className="relative">{t.label}</span>
            </button>
          ))}
        </nav>
        <div className="min-w-0 flex-1 overflow-y-auto pb-10 pr-1">
          <AnimatePresence mode="wait">
            <motion.div key={tab} initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -4 }} transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }} className="max-w-2xl space-y-6">
              {tab === "account" && <AccountTab />}
              {tab === "pairs" && <PairsTab />}
              {tab === "wine" && <WineTab />}
              {tab === "backups" && <BackupsTab />}
              {tab === "ai" && <AiTab secrets={secrets} onSecret={refreshSecrets} />}
              {tab === "ui" && <UiTab secrets={secrets} onSecret={refreshSecrets} />}
            </motion.div>
          </AnimatePresence>
        </div>
      </div>
    </div>
  );
}

function Section({ title, children, tour }: { title: string; children: ReactNode; tour?: string }) {
  return (
    <section data-tour={tour} className="space-y-2">
      <h2 className="px-1 text-[11px] font-medium uppercase tracking-wider text-faint">{title}</h2>
      <Card>{children}</Card>
    </section>
  );
}

// ------------------------------------------------------------------ tabs

function AccountTab() {
  const { settings: s, saveSettings, toast, reloadSettings, syncing, syncNow } = useApp();
  const [g, refreshG, setG] = useGoogleStatus();
  const [queue, setQueue] = useState<QueueItem[]>([]);
  const backupTick = useApp((x) => x.backupTick);
  useEffect(() => { api.syncQueue().then(setQueue).catch(() => {}); }, [backupTick, s?.storage.kind]);
  if (!s) return null;
  const signedIn = !!g?.signedIn;
  const drive = s.storage.kind !== "local";
  const needsFolderScope = s.storage.kind === "drive_folder" && signedIn && !g?.folderAccess;
  const storageOpts: { value: StorageKind; label: string }[] = [
    { value: "drive_app_data", label: "Drive (hidden)" }, { value: "drive_folder", label: "Drive folder" }, { value: "local", label: "Local / NAS" },
  ];
  const setKind = (kind: StorageKind) => {
    if (kind !== "local" && !signedIn) return toast("Sign in with Google first to store snapshots in Drive", "info");
    saveSettings((x) => ({ ...x, storage: { ...x.storage, kind, location: kind === x.storage.kind ? x.storage.location : null } }));
  };
  const signOut = async () => {
    if (!(await confirmAction({ title: "Sign out of Google?", body: "Games Cloud's access is revoked and backups switch to this device's local folder. Snapshots already in Drive stay there.", action: "Sign out", danger: true }))) return;
    try { setG(await api.googleSignOut()); await reloadSettings(); toast("Signed out — backups now stay on this device", "info"); } catch (e) { toast(String(e), "error"); }
  };
  return (
    <>
      <Section title="Account">
        <Row icon={<Cloud size={17} />} title="Google account"
          desc={g && !g.configured ? <span className="text-amber-300/90">{g.configError}</span>
            : signedIn ? <>Signed in as <span className="text-slate-200">{g?.email ?? s.googleEmail ?? "your Google account"}</span> · tokens are kept in the system keychain</>
            : "Not signed in — saves stay on this device or your NAS."}>
          {signedIn ? <Button size="sm" variant="ghost" onClick={signOut}><LogOut size={13} />Sign out</Button>
            : <GoogleSignInButton size="sm" folderAccess={s.storage.kind === "drive_folder"} onDone={(st) => { setG(st); refreshG(); }} />}
        </Row>
        <Row icon={<Laptop size={17} />} title="Device name" desc="Shown in the Save Timeline, conflicts and Sync Pairs.">
          <CommitInput className="w-56" aria-label="Device name" value={s.deviceName} onCommit={(v) => v && saveSettings((x) => ({ ...x, deviceName: v }))} />
        </Row>
      </Section>
      {signedIn && !drive && (
        <div className="glaze flex items-center gap-4 rounded-xl bg-amber-400/10 px-5 py-4 text-sm ring-1 ring-amber-400/25">
          <CloudOff size={17} className="shrink-0 text-amber-300" />
          <span className="min-w-0 flex-1 text-amber-100">You're signed in, but backups still stay on this device.</span>
          <Button size="sm" variant="primary" onClick={() => setKind("drive_app_data")}>Use Google Drive</Button>
        </div>
      )}
      <Section title="Storage" tour="storage">
        <Row icon={<HardDrive size={17} />} title="Where snapshots live" desc={drive
          ? s.storage.kind === "drive_app_data" ? "Drive's hidden app folder (drive.appdata): invisible in your Drive, removed if you disconnect the app." : "A visible folder Games Cloud creates (drive.file: it can only see files it made)."
          : "A folder on this device or a mounted NAS share."}>
          <Segmented value={s.storage.kind} options={storageOpts} onChange={setKind} />
        </Row>
        {needsFolderScope && (
          <Row icon={<KeyRound size={17} />} title="Reconnect Google" desc="A visible Drive folder needs one more permission (drive.file). Your hidden-folder backups are unaffected.">
            <GoogleSignInButton size="sm" variant="secondary" folderAccess label="Reconnect" onDone={(st) => setG(st)} />
          </Row>
        )}
        {s.storage.kind !== "drive_app_data" && (
          <Row title={s.storage.kind === "local" ? "Folder path" : "Drive folder name"} desc={s.storage.kind === "local" ? "Leave empty to use the app data folder." : "Created in My Drive if it doesn't exist."}>
            <CommitInput className="w-72" value={s.storage.location ?? ""} placeholder={s.storage.kind === "local" ? "/Volumes/NAS/GamesCloud" : "Games Cloud"}
              onCommit={(v) => saveSettings((x) => ({ ...x, storage: { ...x.storage, location: v || null } }))} />
          </Row>
        )}
        <Row icon={<RefreshCw size={17} />} title="Sync frequency" desc="Background sync interval. Saves are also backed up when a game exits.">
          <Segmented value={String(s.storage.syncIntervalMinutes)} onChange={(v) => saveSettings((x) => ({ ...x, storage: { ...x.storage, syncIntervalMinutes: Number(v) } }))}
            options={[{ value: "5", label: "5m" }, { value: "15", label: "15m" }, { value: "60", label: "1h" }, { value: "0", label: "On exit only" }]} />
        </Row>
        {signedIn && <DriveTestRow />}
        {drive && (
          <Row icon={<CloudUpload size={17} />} title="Sync now"
            desc={queue.length ? <span className="text-amber-200/90">{queue.length} backup{queue.length === 1 ? "" : "s"} waiting in the offline queue — see Sync Activity</span> : "Upload queued backups and pull newer saves from your other devices."}>
            <Button size="sm" variant="secondary" disabled={syncing || needsFolderScope} onClick={syncNow}>
              {syncing ? <Loader2 size={13} className="animate-spin" /> : <RefreshCw size={13} />}{syncing ? "Syncing…" : "Sync now"}
            </Button>
          </Row>
        )}
      </Section>
      <AboutSection />
    </>
  );
}

function UpdateRow() {
  const { state, check, download, restart } = useUpdates();
  const auto = useApp((s) => s.settings!.ui.checkUpdates);
  const saveSettings = useApp((s) => s.saveSettings);
  const playing = useApp((s) => Object.keys(s.running).length > 0);
  const desc = {
    idle: "Get new versions from GitHub.",
    checking: "Checking…",
    current: "You have the latest version.",
    available: state.status === "available" ? `Version ${state.version} is available. You can keep using the app while it downloads.` : "",
    downloading: state.status === "downloading" ? `Downloading ${state.version}${state.progress === null ? "…" : ` · ${state.progress}%`}` : "",
    ready: state.status === "ready" ? (playing ? "Quit your game first: the app restarts to update." : `Version ${state.version} is downloaded. Restart the app to update.`) : "",
    installing: "Restarting…",
    failed: state.status === "failed" ? `Couldn't ${state.version ? "update" : "check for updates"}: ${state.error}` : "",
  }[state.status];
  return (
    <>
      <Row icon={<Download size={17} />} title="Updates" desc={desc}>
        {state.status === "available" ? <Button size="sm" variant="primary" onClick={() => void download()}>Download</Button>
          : state.status === "ready" ? <Button size="sm" variant="primary" disabled={playing} onClick={() => void restart()}>Restart</Button>
          : state.status === "failed" && state.version ? <Button size="sm" onClick={() => void download()}>Try again</Button>
          : <Button size="sm" disabled={["checking", "downloading", "installing"].includes(state.status)} onClick={() => void check()}>Check now</Button>}
      </Row>
      <Row icon={<RefreshCw size={17} />} title="Check for updates automatically" desc="Once each time the app starts. Nothing installs until you say so.">
        <Toggle label="Check for updates automatically" checked={auto} onChange={(v) => saveSettings((x) => ({ ...x, ui: { ...x.ui, checkUpdates: v } }))} />
      </Row>
    </>
  );
}

function AboutSection() {
  const { info, saveSettings, sandbox } = useApp();
  return (
    <Section title="About">
      <Row icon={<Sparkles size={17} />} title={`Games Cloud ${info?.version ?? ""}`} desc={<span className="select-text break-all">Data: {info?.dataDir}</span>} />
      {canUpdate && <UpdateRow />}
      <Row icon={<RotateCcw size={17} />} title="Setup wizard" desc="Walk through first-run setup again. Your library is kept.">
        <Button size="sm" disabled={sandbox} onClick={() => saveSettings((x) => ({ ...x, onboardingComplete: false }))}>Run again</Button>
      </Row>
    </Section>
  );
}

function PairsTab() {
  const s = useApp((x) => x.settings);
  const [g] = useGoogleStatus();
  return <SyncPairs cloudReady={!!g?.signedIn && s?.storage.kind !== "local"} />;
}

function WineTab() {
  const { settings: s, saveSettings, toast } = useApp();
  const [scan, setScan] = useState<EnvScan | null>(null);
  const [bottles, setBottles] = useState<Bottle[]>([]);
  const [busy, setBusy] = useState(false);
  const [newPath, setNewPath] = useState("");
  const refresh = () => api.listBottles().then(setBottles).catch(() => {});
  useEffect(() => { refresh(); }, []);
  if (!s) return null;
  const run = async () => {
    setBusy(true);
    try { setScan(await api.scanEnvironment()); await refresh(); } catch (e) { toast(String(e), "error"); } finally { setBusy(false); }
  };
  const setBackend = async (id: string, backend: string) => {
    try {
      const b = await api.setBottleBackend(id, backend || null);
      setBottles((all) => all.map((x) => (x.id === b.id ? b : x)));
    } catch (e) { toast(String(e), "error"); }
  };
  const KIND = { crossover: "CrossOver", whisky: "Whisky", porting_kit: "Porting Kit", wine: "Wine" } as const;
  return (
    <>
      <Section title="Bottles & prefixes">
        <Row icon={<FolderSearch size={17} />} title="Scan for bottles" desc="CrossOver, Whisky, Porting Kit and ~/.wine prefixes, plus your custom prefixes below.">
          <Button size="sm" onClick={run} disabled={busy}>{busy ? <Loader2 size={14} className="animate-spin" /> : <RefreshCw size={14} />}Scan</Button>
        </Row>
        {bottles.length === 0 && <div className="px-5 py-4 text-xs text-muted">No bottles saved yet — run a scan.</div>}
        {bottles.map((b) => (
          <div key={b.id} className="flex items-center gap-4 px-5 py-3.5">
            <div className="grid size-9 shrink-0 place-items-center rounded-xl bg-accent2-500/10 text-accent2-300"><Wine size={16} /></div>
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-2 text-sm font-medium">{b.name}<Pill>{KIND[b.kind]}</Pill>
                {!b.exists ? <Pill tone="bad">Missing</Pill> : b.runner ? <Pill tone="good">Runner found</Pill> : <Pill tone="warn">No runner</Pill>}
              </div>
              <div className="mt-0.5 truncate text-[11px] text-slate-500" title={b.runner ?? b.path}>{b.path}</div>
            </div>
            <select aria-label={`Default graphics backend for ${b.name}`} value={b.graphicsBackend ?? ""} onChange={(e) => setBackend(b.id, e.target.value)}
              className="h-8 rounded-lg bg-white/[0.05] px-2 text-xs ring-1 ring-line focus:outline-none focus:ring-2 focus:ring-accent-400/60">
              <option value="">Wine default</option>
              {BACKENDS.filter((x) => x.value).map((x) => <option key={x.value} value={x.value}>{x.label}</option>)}
            </select>
          </div>
        ))}
        {scan && (scan.gameDirs.length > 0 || scan.saveRoots.length > 0) && <ScanResults scan={{ ...scan, bottles: [] }} />}
      </Section>
      <Section title="Custom Wine prefixes">
        {s.wine.extraPrefixPaths.map((p) => (
          <Row key={p} title={p}>
            <Button size="sm" variant="ghost" onClick={() => saveSettings((x) => ({ ...x, wine: { ...x.wine, extraPrefixPaths: x.wine.extraPrefixPaths.filter((y) => y !== p) } }))}>Remove</Button>
          </Row>
        ))}
        <form className="flex gap-2 px-5 py-4" onSubmit={(e) => {
          e.preventDefault();
          const v = newPath.trim();
          if (v && !s.wine.extraPrefixPaths.includes(v)) saveSettings((x) => ({ ...x, wine: { ...x.wine, extraPrefixPaths: [...x.wine.extraPrefixPaths, v] } }));
          setNewPath("");
        }}>
          <div className="flex-1"><PathInput directory value={newPath} onChange={setNewPath} placeholder="/path/to/prefix (contains drive_c) — then Scan" /></div>
          <Button type="submit" disabled={!newPath.trim()}>Add</Button>
        </form>
      </Section>
      <Section title="Save path database">
        <AutoSavesRow />
        <LudusaviRow />
      </Section>
    </>
  );
}

function AutoSavesRow() {
  const { settings: s, saveSettings, findSaves, findingSaves } = useApp();
  if (!s) return null;
  return (
    <Row icon={<FolderSearch size={17} />} title="Find save locations automatically"
      desc="Looks up games that have none, when they're added and after you play. Only adds folders that exist, and never changes ones you've edited. Downloads the list below from GitHub about once a week.">
      <div className="flex items-center gap-3">
        <Button size="sm" onClick={() => void findSaves()} disabled={findingSaves}>{findingSaves ? <Loader2 size={14} className="animate-spin" /> : <FolderSearch size={14} />}Find now</Button>
        <Toggle label="Find save locations automatically" checked={s.library.autoFindSaves} onChange={(v) => saveSettings((x) => ({ ...x, library: { ...x.library, autoFindSaves: v } }))} />
      </div>
    </Row>
  );
}

function DriveTestRow() {
  const [state, setState] = useState<{ ok: boolean; text: string } | "busy" | null>(null);
  const run = async () => {
    setState("busy");
    try { const r = await api.testDrive(); setState({ ok: true, text: `Working. A test file made the round trip in ${(r.millis / 1000).toFixed(1)}s and was deleted.` }); }
    catch (e) { setState({ ok: false, text: String(e) }); }
  };
  return (
    <Row icon={<FileCheck size={17} />} title="Test Google Drive"
      desc={state && state !== "busy" ? <span role="status" className={state.ok ? "text-emerald-300" : "text-rose-300"}>{state.text}</span> : "Uploads a tiny file, reads it back, compares it and deletes it."}>
      <Button size="sm" onClick={run} disabled={state === "busy"}>{state === "busy" && <Loader2 size={13} className="animate-spin" />}{state === "busy" ? "Testing…" : "Test"}</Button>
    </Row>
  );
}

function LudusaviRow() {
  const toast = useApp((x) => x.toast);
  const [st, setSt] = useState<ManifestStatus | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => { api.ludusaviStatus().then(setSt).catch(() => {}); }, []);
  const update = async () => {
    setBusy(true);
    try { const n = await api.ludusaviUpdate(); setSt(n); toast(`Ludusavi manifest ready · ${fmtCount(n.gameCount)} games`, "good"); }
    catch (e) { toast(String(e), "error"); } finally { setBusy(false); }
  };
  return (
    <Row icon={<Cpu size={17} />} title="Ludusavi manifest"
      desc={st?.downloadedAt ? `${fmtCount(st.gameCount)} games · updated ${fmtDate(st.downloadedAt)}` : "Open-source database of save locations for thousands of games. Download it to auto-detect saves."}>
      <Button size="sm" onClick={update} disabled={busy}>{busy ? <Loader2 size={14} className="animate-spin" /> : <RefreshCw size={14} />}{st?.downloadedAt ? "Update" : "Download"}</Button>
    </Row>
  );
}

export function ScanResults({ scan }: { scan: EnvScan }) {
  const KIND = { crossover: "CrossOver", whisky: "Whisky", porting_kit: "Porting Kit", wine: "Wine" } as const;
  const empty = !scan.bottles.length && !scan.gameDirs.length && !scan.saveRoots.length;
  return (
    <div className="space-y-3 px-5 py-4">
      {empty && <p className="text-xs text-muted">Nothing found. You can add prefixes or game paths manually.</p>}
      {scan.bottles.map((b) => (
        <div key={b.path} className="flex items-center gap-3 text-sm">
          <Wine size={15} className="text-accent2-300" />
          <span className="font-medium">{b.name}</span>
          <Pill>{KIND[b.kind]}</Pill>
          <span className="min-w-0 flex-1 truncate text-right text-[11px] text-slate-500" title={b.path}>{b.path}</span>
        </div>
      ))}
      {[...scan.gameDirs, ...scan.saveRoots].map((d) => (
        <div key={d.path} className="flex items-center gap-3 text-sm">
          <HardDrive size={15} className="text-accent-300" />
          <span className="font-medium">{d.label}</span>
          <span className="min-w-0 flex-1 truncate text-right text-[11px] text-slate-500" title={d.path}>{d.path}</span>
        </div>
      ))}
    </div>
  );
}

function BackupsTab() {
  const { settings: s, saveSettings, toast, openDoctor } = useApp();
  const [vault, setVault] = useState<VaultStatus | null>(null);
  const [storage, setStorage] = useState<StorageInfo | null>(null);
  const [storageErr, setStorageErr] = useState<string | null>(null);
  const [verify, setVerify] = useState<VerifyReport | null>(null);
  const [verifying, setVerifying] = useState(false);
  const [keyText, setKeyText] = useState<{ text: string; fresh: boolean } | null>(null);
  const [importing, setImporting] = useState(false);
  const [importText, setImportText] = useState("");

  const refresh = () => {
    api.vaultStatus().then(setVault).catch(() => setVault({ hasKey: false, fingerprint: null }));
    api.storageInfo().then((x) => { setStorage(x); setStorageErr(null); }).catch((e) => setStorageErr(String(e)));
  };
  useEffect(refresh, [s?.storage.kind, s?.storage.location]);
  if (!s) return null;

  const generate = async (replace: boolean) => {
    if (replace && !(await confirmAction({ title: "Replace the Vault Key?", body: "Snapshots encrypted with the current key can no longer be restored unless you keep a copy of it.", action: "Replace key", danger: true }))) return;
    try { setKeyText({ text: await api.vaultGenerate(replace), fresh: true }); refresh(); } catch (e) { toast(String(e), "error"); }
  };
  const setEncryption = async (on: boolean) => {
    if (on && !vault?.hasKey) {
      try { setKeyText({ text: await api.vaultGenerate(false), fresh: true }); refresh(); } catch (e) { toast(String(e), "error"); return; }
    }
    saveSettings((x) => ({ ...x, backup: { ...x.backup, encryptionEnabled: on } }));
  };
  const doImport = async () => {
    const replace = !!vault?.hasKey;
    if (replace && !(await confirmAction({ title: "Replace the existing Vault Key?", body: "Snapshots encrypted with the current key can no longer be restored unless you keep a copy of it.", action: "Replace key", danger: true }))) return;
    try {
      const st = await api.vaultImport(importText, replace);
      setVault(st); setImporting(false); setImportText(""); toast(`Vault Key imported (${st.fingerprint})`, "good");
    } catch (e) { toast(String(e), "error"); }
  };
  const runVerify = async () => {
    setVerifying(true);
    try { setVerify(await api.verifySnapshots()); } catch (e) { toast(String(e), "error"); } finally { setVerifying(false); }
  };

  return (
    <>
      <Section title="Storage">
        <Row icon={<HardDrive size={17} />} title={storage?.provider === "local" ? "Local / NAS folder" : "Snapshot storage"}
          desc={storageErr ? <span className="text-rose-300">{storageErr}</span> : <span className="select-text break-all">{storage?.location ?? "…"}</span>} />
      </Section>
      <Section title="Integrity">
        <Row icon={<ShieldCheck size={17} />} title="SHA-256 verification" desc="Hash every file before upload, after download and before restore.">
          <Toggle checked={s.backup.verifySha256} onChange={(v) => saveSettings((x) => ({ ...x, backup: { ...x.backup, verifySha256: v } }))} />
        </Row>
        <Row icon={<FileCheck size={17} />} title="Verify all snapshots"
          desc={verify ? (verify.failed.length ? <span className="text-rose-300">{verify.failed.length} of {verify.checked} failed — those snapshots are damaged; don't restore them.</span> : <span className="text-emerald-300">All {verify.checked} snapshots match their SHA-256.</span>) : "Re-read every stored archive and check its hash."}>
          <Button size="sm" onClick={runVerify} disabled={verifying}>{verifying ? <Loader2 size={14} className="animate-spin" /> : <ShieldCheck size={14} />}Verify</Button>
        </Row>
        <Row icon={<RotateCcw size={17} />} title="Keep last snapshots" desc="Per game. Named snapshots are never pruned; the 5 newest safety backups are kept.">
          <Segmented value={String(s.backup.keepLast)} onChange={(v) => saveSettings((x) => ({ ...x, backup: { ...x.backup, keepLast: Number(v) } }))}
            options={[{ value: "5", label: "5" }, { value: "10", label: "10" }, { value: "20", label: "20" }, { value: "50", label: "50" }]} />
        </Row>
      </Section>
      <Section title="Encryption" tour="encryption">
        <Row icon={<Lock size={17} />} title="Client-side encryption" desc="AES-256-GCM before snapshots leave this app. Applies to new snapshots.">
          <Toggle checked={s.backup.encryptionEnabled} onChange={setEncryption} label="Client-side encryption" />
        </Row>
        <Row icon={<KeyRound size={17} />} title="Vault Key"
          desc={vault?.hasKey ? <>Stored in your OS keychain · fingerprint <span className="font-mono text-slate-300">{vault.fingerprint}</span></> : "No key yet. One is created when you turn on encryption."}>
          <div className="flex items-center gap-2">
            {vault?.hasKey && <Button size="sm" variant="ghost" onClick={async () => { try { setKeyText({ text: await api.vaultExport(), fresh: false }); } catch (e) { toast(String(e), "error"); } }}><Eye size={14} />Show</Button>}
            <Button size="sm" variant="ghost" onClick={() => setImporting(true)}>Import</Button>
            <Button size="sm" variant="ghost" onClick={() => generate(!!vault?.hasKey)}>{vault?.hasKey ? "Replace" : "Generate"}</Button>
          </div>
        </Row>
      </Section>
      <Section title="Support">
        <Row title="Export support bundle" desc="A redacted ZIP of logs and system details for one crash. Open the crash, then choose Support Bundle.">
          <Button size="sm" onClick={() => openDoctor(null)}>Open Crash Doctor</Button>
        </Row>
      </Section>

      <Modal open={!!keyText} onClose={() => setKeyText(null)} title={keyText?.fresh ? "Save your Vault Key" : "Your Vault Key"}>
        <div className="space-y-4">
          <p className="text-sm leading-relaxed text-slate-300">
            {keyText?.fresh ? "This key encrypts your snapshots. Store it in a password manager: " : "Keep this secret. "}
            you'll need it to restore encrypted snapshots on another computer or after reinstalling. Without it, nobody can recover them.
          </p>
          <pre className="select-text break-all rounded-xl bg-black/40 p-3 font-mono text-xs text-slate-200 ring-1 ring-line">{keyText?.text}</pre>
          <div className="flex justify-end gap-2">
            <Button onClick={async () => { await navigator.clipboard.writeText(keyText?.text ?? ""); toast("Vault Key copied", "good"); }}><Copy size={14} />Copy</Button>
            <Button variant="primary" onClick={() => setKeyText(null)}>I've saved it</Button>
          </div>
        </div>
      </Modal>
      <Modal open={importing} onClose={() => setImporting(false)} title="Import a Vault Key">
        <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); doImport(); }}>
          <p className="text-sm text-muted">Paste the key from your other device (starts with GCVK1:).</p>
          <Input type="password" autoComplete="off" value={importText} onChange={(e) => setImportText(e.target.value)} placeholder="GCVK1:…" />
          <div className="flex justify-end gap-2">
            <Button type="button" variant="ghost" onClick={() => setImporting(false)}>Cancel</Button>
            <Button type="submit" variant="primary" disabled={!importText.trim()}>Import</Button>
          </div>
        </form>
      </Modal>
    </>
  );
}

function SecretField({ name, status, onSaved, placeholder }: { name: SecretName; status: SecretStatus; onSaved: () => void; placeholder: string }) {
  const [v, setV] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const has = !!status[name];
  const save = async (value: string) => {
    setErr(null);
    try { await api.setSecret(name, value); setV(""); onSaved(); } catch (e) { setErr(String(e)); }
  };
  return (
    <div className="flex flex-col items-end gap-1">
      <form className="flex items-center gap-2" onSubmit={(e) => { e.preventDefault(); save(v); }}>
        {has && <Pill tone="good"><Lock size={10} />In keychain</Pill>}
        <Input type="password" autoComplete="off" className="w-56" value={v} onChange={(e) => setV(e.target.value)} placeholder={has ? "Replace key…" : placeholder} />
        {v ? <Button size="sm" type="submit">Save</Button> : has ? <Button size="sm" variant="ghost" type="button" onClick={() => save("")}>Remove</Button> : null}
      </form>
      {err && <span className="text-[11px] text-rose-300">{err}</span>}
    </div>
  );
}

const AI_KEY: Partial<Record<AiProvider, SecretName>> = { openai: "openai_api_key", anthropic: "anthropic_api_key", gemini: "gemini_api_key" };

function AiTab({ secrets, onSecret }: { secrets: SecretStatus; onSecret: () => void }) {
  const { settings: s, saveSettings, toast } = useApp();
  const [models, setModels] = useState<string[] | null>(null);
  const [detecting, setDetecting] = useState(false);
  if (!s) return null;
  const key = AI_KEY[s.ai.provider];
  const local = s.ai.provider === "ollama";
  const detect = async () => {
    setDetecting(true);
    try {
      const m = await api.ollamaModels(s.ai.ollamaUrl);
      setModels(m);
      if (!m.length) toast("Ollama is running but has no models — run `ollama pull llama3.1`", "info");
    } catch (e) {
      toast(String(e), "error");
    } finally {
      setDetecting(false);
    }
  };
  return (
    <>
      <Section title="Provider">
        <Row icon={<Bot size={17} />} title="AI provider" desc="Bring your own key, or run fully local with Ollama.">
          <Segmented value={s.ai.provider} onChange={(provider) => { setModels(null); saveSettings((x) => ({ ...x, ai: { ...x.ai, provider, model: null } })); }}
            options={[{ value: "none", label: "Off" }, { value: "openai", label: "OpenAI" }, { value: "anthropic", label: "Claude" }, { value: "gemini", label: "Gemini" }, { value: "ollama", label: "Ollama" }]} />
        </Row>
        {key && <Row icon={<KeyRound size={17} />} title="API key" desc="Stored in the OS keychain, never in the database or the app's UI."><SecretField name={key} status={secrets} onSaved={onSecret} placeholder="Paste API key" /></Row>}
        {local && (
          <Row title="Ollama URL" desc="Usually http://localhost:11434.">
            <div className="flex items-center gap-2">
              <Input className="w-56" value={s.ai.ollamaUrl} onChange={(e) => saveSettings((x) => ({ ...x, ai: { ...x.ai, ollamaUrl: e.target.value } }))} />
              <Button size="sm" variant="secondary" onClick={detect} disabled={detecting}>{detecting ? <Loader2 size={13} className="animate-spin" /> : <ScanSearch size={13} />}Detect</Button>
            </div>
          </Row>
        )}
        {s.ai.provider !== "none" && (
          <Row title="Model" desc={local ? "Leave empty to use the first installed model." : `Leave empty for the default (${AI_DEFAULT_MODEL[s.ai.provider]}).`}>
            {local && models?.length ? (
              <select className="h-9 w-64 rounded-lg bg-white/[0.04] px-2 text-sm ring-1 ring-line" value={s.ai.model ?? ""} onChange={(e) => saveSettings((x) => ({ ...x, ai: { ...x.ai, model: e.target.value || null } }))}>
                <option value="">First installed model</option>
                {models.map((m) => <option key={m} value={m}>{m}</option>)}
              </select>
            ) : (
              <CommitInput className="w-64" placeholder={AI_DEFAULT_MODEL[s.ai.provider] || "e.g. llama3.1"} value={s.ai.model ?? ""} onCommit={(v) => saveSettings((x) => ({ ...x, ai: { ...x.ai, model: v || null } }))} />
            )}
          </Row>
        )}
      </Section>
      <Section title="Privacy">
        <Row icon={<ShieldCheck size={17} />} title="Cloud providers" desc="Reports sent to OpenAI, Claude or Gemini are always redacted first: usernames, home paths, e-mails, tokens, API keys and cookies are replaced with placeholders. You can inspect the exact payload before sending.">
          <Pill tone="good">Always on</Pill>
        </Row>
        <Row icon={<Lock size={17} />} title="Redact for local Ollama too" desc="Ollama runs on your machine, so nothing leaves it either way. Turn off to give the model unredacted paths.">
          <Toggle checked={s.ai.redactSecrets} onChange={(v) => saveSettings((x) => ({ ...x, ai: { ...x.ai, redactSecrets: v } }))} />
        </Row>
      </Section>
    </>
  );
}

const AI_DEFAULT_MODEL: Record<AiProvider, string> = { none: "", openai: "gpt-5", anthropic: "claude-opus-5-5", gemini: "gemini-2.5-flash", ollama: "" };

const ACCENTS: { value: Accent; label: string; color: string | null }[] = [
  { value: "auto", label: "Match theme", color: null },
  { value: "cobalt", label: "Cobalt", color: "#3b82f6" },
  { value: "indigo", label: "Indigo", color: "#6366f1" },
  { value: "emerald", label: "Emerald", color: "#10b981" },
  { value: "amber", label: "Amber", color: "#f59e0b" },
  { value: "rose", label: "Rose", color: "#f43f5e" },
];

function AccentPicker({ theme, value, onChange }: { theme: ThemeId; value: Accent; onChange: (v: Accent) => void }) {
  return (
    <div className="flex items-center gap-2" role="radiogroup" aria-label="Accent color">
      {ACCENTS.map((a) => (
        <button
          key={a.value}
          type="button"
          role="radio"
          aria-checked={value === a.value}
          aria-label={a.label}
          title={a.label}
          onClick={() => onChange(a.value)}
          className="relative grid size-7 place-items-center rounded-full transition-transform active:scale-[0.92]"
        >
          {value === a.value && (
            <motion.span layoutId="accent-ring" className="absolute -inset-[3px] rounded-full ring-[1.5px] ring-slate-300/70" transition={{ type: "spring", stiffness: 500, damping: 32 }} />
          )}
          {a.color ? <span className="size-6 rounded-full ring-1 ring-inset ring-white/15" style={{ background: a.color }} />
            : <span data-theme={theme} className="grid size-6 place-items-center rounded-full bg-accent-500 text-on-accent ring-1 ring-inset ring-white/15"><Palette size={12} /></span>}
        </button>
      ))}
    </div>
  );
}

/** Each preview is a tiny app window carrying its own data-theme, so it always shows the theme's real colors. */
function ThemePicker({ value, onChange }: { value: ThemeId; onChange: (v: ThemeId) => void }) {
  return (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(148px,1fr))] gap-3 p-5" role="radiogroup" aria-label="Theme">
      {THEMES.map((t) => {
        const on = value === t.id;
        return (
          <button key={t.id} type="button" role="radio" aria-checked={on} aria-label={t.label} onClick={() => onChange(t.id)}
            className={clsx("group rounded-xl p-1.5 text-left ring-1 transition-[box-shadow,transform,background-color] active:scale-[0.98]", on ? "bg-accent-500/[0.08] ring-2 ring-accent-500" : "ring-line hover:ring-line-strong")}>
            <span data-theme={t.id} aria-hidden className="flex h-[72px] overflow-hidden rounded-lg bg-base ring-1 ring-line-strong">
              <span className="flex w-8 flex-col gap-1 border-r border-line bg-surface p-1.5">
                <span className="h-1 rounded-full bg-accent-500" /><span className="h-1 rounded-full bg-faint/50" /><span className="h-1 rounded-full bg-faint/50" />
              </span>
              <span className="flex flex-1 flex-col justify-end gap-1.5 p-2">
                <span className="flex flex-1 flex-col justify-center gap-1 rounded-md bg-surface-2 px-2 ring-1 ring-line">
                  <span className="h-1 w-3/4 rounded-full bg-fg/80" /><span className="h-1 w-1/2 rounded-full bg-muted/70" />
                </span>
                <span className="h-3 w-9 rounded bg-accent-500" />
              </span>
            </span>
            <span className="flex items-center gap-1 px-1 pb-0.5 pt-2">
              <span className="min-w-0 flex-1">
                <span className="block truncate text-xs font-medium text-fg">{t.label}</span>
                <span className="block truncate text-[11px] text-faint">{t.desc}</span>
              </span>
              {on && <Check size={14} className="shrink-0 text-accent-400" />}
            </span>
          </button>
        );
      })}
    </div>
  );
}

function IgnoredGamesRow() {
  const toast = useApp((x) => x.toast);
  const [n, setN] = useState<number | null>(null);
  useEffect(() => { api.scanIgnoredCount().then(setN).catch(() => setN(0)); }, []);
  if (!n) return null;
  return (
    <Row icon={<EyeOff size={17} />} title="Removed store games" desc={`${n} game${n === 1 ? "" : "s"} you removed won't be re-added by scans.`}>
      <Button size="sm" onClick={async () => { await api.clearScanIgnores(); setN(0); toast("Removed games will come back on the next scan", "good"); }}>Allow again</Button>
    </Row>
  );
}

function UiTab({ secrets, onSecret }: { secrets: SecretStatus; onSecret: () => void }) {
  const { settings: s, saveSettings, startTutorial, sandbox, refreshSteamPlaytime } = useApp();
  if (!s) return null;
  return (
    <>
      <Section title="Background" tour="background">
        <Row icon={<MonitorSmartphone size={17} />} title="Run in background" desc="Closing the window keeps Games Cloud in the tray / menu bar to sync saves when games exit.">
          <Toggle checked={s.ui.runInBackground} onChange={(v) => saveSettings((x) => ({ ...x, ui: { ...x.ui, runInBackground: v } }))} />
        </Row>
        <Row icon={<Power size={17} />} title="Launch at login" desc="Starts hidden in the tray / menu bar.">
          <Toggle checked={s.ui.launchAtLogin} onChange={(v) => saveSettings((x) => ({ ...x, ui: { ...x.ui, launchAtLogin: v } }))} />
        </Row>
      </Section>
      <Section title="Theme" tour="themes">
        <ThemePicker value={s.ui.theme} onChange={(v) => saveSettings((x) => ({ ...x, ui: { ...x.ui, theme: v } }))} />
        <Row icon={<Palette size={17} />} title="Accent color" desc="Follow the theme, or pick one accent to use on top of every theme.">
          <AccentPicker theme={s.ui.theme} value={s.ui.accent} onChange={(v) => saveSettings((x) => ({ ...x, ui: { ...x.ui, accent: v } }))} />
        </Row>
      </Section>
      <Section title="Effects & tutorial">
        <Row icon={<Layers size={17} />} title="Glass effects" desc="Translucent panels with light reflections. Turn off for solid panels, which are easier to read and lighter on older Macs.">
          <Toggle label="Glass effects" checked={s.ui.glass !== false} onChange={(v) => saveSettings((x) => ({ ...x, ui: { ...x.ui, glass: v } }))} />
        </Row>
        <Row icon={<Images size={17} />} title="Live background" desc={s.ui.glass !== false ? "The app takes on the colors of the game you're looking at." : "The app takes on the colors of the game you're looking at. Needs glass effects."}>
          <Toggle label="Live background" checked={s.ui.liveBackground !== false} onChange={(v) => saveSettings((x) => ({ ...x, ui: { ...x.ui, liveBackground: v } }))} />
        </Row>
        <Row icon={<Compass size={17} />} title="Tutorial" desc="A guided tour with three demo games. Your library, saves and settings aren't touched.">
          <Button size="sm" onClick={startTutorial}>{sandbox ? "Restart tour" : "Start tutorial"}</Button>
        </Row>
        <Row icon={<Sparkles size={17} />} title="Reduce motion" desc="Tone down animations.">
          <Toggle checked={s.ui.reduceMotion} onChange={(v) => saveSettings((x) => ({ ...x, ui: { ...x.ui, reduceMotion: v } }))} />
        </Row>
      </Section>
      <Section title="Library">
        <Row icon={<ScanSearch size={17} />} title="Scan store libraries on startup" desc="Adds newly installed Steam, GOG and Epic games automatically. Your edits to existing games are kept.">
          <Toggle checked={s.library.autoScanOnStartup} onChange={(v) => saveSettings((x) => ({ ...x, library: { ...x.library, autoScanOnStartup: v } }))} />
        </Row>
        <IgnoredGamesRow />
        <Row icon={<Clock size={17} />} title="Steam playtime" desc="Shows the hours Steam recorded on this computer, for the account that signed in last. Read from Steam's own files; no key or sign-in.">
          <Toggle label="Steam playtime" checked={s.library.steamPlaytime !== false} onChange={async (v) => { await saveSettings((x) => ({ ...x, library: { ...x.library, steamPlaytime: v } })); await refreshSteamPlaytime(); }} />
        </Row>
        <Row icon={<Sparkles size={17} />} title="SteamGridDB API key" desc="Optional. Covers are found without it, by looking up titles on Steam and GOG. A free key adds more artwork to choose from.">
          <SecretField name="steamgriddb_api_key" status={secrets} onSaved={onSecret} placeholder="Paste API key" />
        </Row>
      </Section>
      <Section title="Controller">
        <Row icon={<Gamepad2 size={17} />} title="Gamepad navigation" desc="D-pad or left stick moves, A selects, B goes back, LB / RB switch sections. Start opens Big Picture.">
          <Toggle checked={s.ui.gamepadNavigation} onChange={(v) => saveSettings((x) => ({ ...x, ui: { ...x.ui, gamepadNavigation: v } }))} />
        </Row>
      </Section>
    </>
  );
}
