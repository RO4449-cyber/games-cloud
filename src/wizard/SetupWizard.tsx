import clsx from "clsx";
import { AnimatePresence, motion } from "framer-motion";
import {
  ArrowLeft, ArrowRight, Check, Cloud, CloudOff, EyeOff, FolderOpen, Gamepad2, HardDrive, Link2, Loader2, Lock, Plus,
  Power, ScanSearch, Sparkles,
} from "lucide-react";
import { useState, type ReactNode } from "react";
import { Button, Input, Pill, Segmented, Toggle } from "../components/ui";
import { GoogleSignInButton, useGoogleStatus } from "../components/CloudDialogs";
import { ScanResults } from "../pages/Settings";
import { api } from "../lib/api";
import { useApp } from "../lib/store";
import type { AiProvider, EnvScan, GameSource, SecretName, Settings, StorageKind } from "../lib/types";

const STEPS = ["Welcome", "Storage", "Scan", "Preferences", "First game"] as const;

export function SetupWizard() {
  const { settings, saveSettings, addGame } = useApp();
  const [step, setStep] = useState(0);
  const [dir, setDir] = useState(1);
  const [draft, setDraft] = useState<Settings>(() => structuredClone(settings!));
  const [scan, setScan] = useState<EnvScan | null>(null);
  const [keys, setKeys] = useState<Partial<Record<SecretName, string>>>({});
  const [firstGame, setFirstGame] = useState<{ name: string; source: GameSource }>({ name: "", source: "local" });
  const [finishing, setFinishing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const go = (n: number) => { setDir(n > step ? 1 : -1); setStep(n); };
  const patch = (fn: (s: Settings) => Settings) => setDraft((d) => fn(structuredClone(d)));

  const finish = async () => {
    setFinishing(true);
    setError(null);
    try {
      for (const [name, value] of Object.entries(keys)) if (value?.trim()) await api.setSecret(name as SecretName, value);
      if (draft.backup.encryptionEnabled && !(await api.vaultStatus()).hasKey) {
        await api.vaultGenerate(false);
        useApp.getState().toast("Encryption is on. Save your Vault Key from Settings → Backups & Security.", "info");
      }
      if (firstGame.name.trim()) await addGame(firstGame);
      await saveSettings(() => ({ ...draft, onboardingComplete: true }));
      // First run: pull in installed store games right away (later launches scan from Rust).
      if (draft.library.autoScanOnStartup) void useApp.getState().scanLibraries(true);
    } catch (e) {
      setError(String(e));
      setFinishing(false);
    }
  };

  return (
    <div className="relative flex h-full items-center justify-center overflow-clip">
      <Backdrop />
      <div data-tauri-drag-region className="absolute inset-x-0 top-0 h-12" />

      <motion.div initial={{ opacity: 0, y: 20, scale: 0.98 }} animate={{ opacity: 1, y: 0, scale: 1 }} transition={{ type: "spring", stiffness: 200, damping: 26 }}
        className="glass relative flex h-[580px] w-[760px] max-w-[calc(100vw-48px)] flex-col overflow-hidden rounded-3xl shadow-2xl shadow-black/60">
        {/* progress */}
        <div className="flex items-center gap-2 px-8 pt-7">
          {STEPS.map((label, i) => (
            <div key={label} className="flex flex-1 flex-col gap-2">
              <div className="h-1 overflow-hidden rounded-full bg-white/[0.07]">
                <motion.div className="h-full bg-gradient-to-r from-accent-400 to-accent2-500" initial={false} animate={{ width: i <= step ? "100%" : "0%" }} transition={{ duration: 0.4, ease: "easeOut" }} />
              </div>
              <span className={clsx("text-[11px] font-medium transition-colors", i === step ? "text-slate-200" : "text-slate-600")}>{label}</span>
            </div>
          ))}
        </div>

        <div className="relative min-h-0 flex-1">
          <AnimatePresence mode="wait" custom={dir}>
            <motion.div key={step} custom={dir}
              variants={{ enter: (d: number) => ({ opacity: 0, x: 40 * d }), center: { opacity: 1, x: 0 }, exit: (d: number) => ({ opacity: 0, x: -40 * d }) }}
              initial="enter" animate="center" exit="exit" transition={{ duration: 0.22, ease: "easeOut" }}
              className="absolute inset-0 overflow-y-auto px-8 py-6">
              {step === 0 && <WelcomeStep draft={draft} patch={patch} onNext={() => go(1)} />}
              {step === 1 && <StorageStep draft={draft} patch={patch} />}
              {step === 2 && <ScanStep os={useApp.getState().info?.os ?? ""} scan={scan} setScan={setScan} />}
              {step === 3 && <PrefsStep draft={draft} patch={patch} keys={keys} setKeys={setKeys} />}
              {step === 4 && <ImportStep game={firstGame} setGame={setFirstGame} />}
            </motion.div>
          </AnimatePresence>
        </div>

        {step > 0 && <footer className="flex items-center gap-3 border-t border-line px-8 py-5">
          <Button variant="ghost" onClick={() => go(step - 1)}><ArrowLeft size={16} />Back</Button>
          <div className="flex-1 text-xs text-rose-300">{error}</div>
          {step > 0 && step < STEPS.length - 1 && <Button variant="primary" onClick={() => go(step + 1)}>Continue<ArrowRight size={16} /></Button>}
          {step === STEPS.length - 1 && (
            <Button variant="primary" onClick={finish} disabled={finishing}>
              {finishing ? <Loader2 size={16} className="animate-spin" /> : <Check size={16} />}
              {firstGame.name.trim() ? "Add & finish" : "Finish setup"}
            </Button>
          )}
        </footer>}
      </motion.div>
    </div>
  );
}

function Backdrop() {
  return (
    <div className="pointer-events-none absolute inset-0 overflow-clip">
      <motion.div className="absolute -left-40 -top-40 size-[560px] rounded-full bg-accent-500/20 blur-[120px]" animate={{ x: [0, 60, 0], y: [0, 30, 0] }} transition={{ duration: 18, repeat: Infinity, ease: "easeInOut" }} />
      <motion.div className="absolute -bottom-48 -right-40 size-[620px] rounded-full bg-accent2-600/20 blur-[130px]" animate={{ x: [0, -50, 0], y: [0, -40, 0] }} transition={{ duration: 22, repeat: Infinity, ease: "easeInOut" }} />
    </div>
  );
}

function Heading({ title, sub }: { title: ReactNode; sub: ReactNode }) {
  return (
    <div className="mb-6">
      <h2 className="text-2xl font-semibold tracking-tight">{title}</h2>
      <p className="mt-1.5 max-w-lg text-sm leading-relaxed text-muted">{sub}</p>
    </div>
  );
}

function Choice({ selected, onClick, icon, title, desc, badge, disabled }: { selected: boolean; onClick: () => void; icon: ReactNode; title: string; desc: string; badge?: ReactNode; disabled?: boolean }) {
  return (
    <button onClick={onClick} disabled={disabled}
      className={clsx("flex w-full items-start gap-4 rounded-2xl p-4 text-left ring-1 transition-all disabled:cursor-not-allowed disabled:opacity-50",
        selected ? "bg-accent-400/[0.08] ring-accent-400/50" : "bg-white/[0.03] ring-white/[0.08] hover:bg-white/[0.06]")}>
      <div className={clsx("grid size-10 shrink-0 place-items-center rounded-xl", selected ? "bg-gradient-to-br from-accent-400 to-accent2-500 text-slate-950" : "bg-white/[0.06] text-muted")}>{icon}</div>
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2 text-sm font-medium">{title}{badge}</div>
        <div className="mt-0.5 text-xs leading-relaxed text-muted">{desc}</div>
      </div>
      <div className={clsx("mt-1 grid size-5 place-items-center rounded-full ring-1 transition", selected ? "bg-accent-400 text-slate-950 ring-accent-400" : "ring-white/20")}>
        {selected && <Check size={12} strokeWidth={3} />}
      </div>
    </button>
  );
}

type StepProps = { draft: Settings; patch: (fn: (s: Settings) => Settings) => void };

function WelcomeStep({ draft, patch, onNext }: StepProps & { onNext: () => void }) {
  return (
    <div className="flex h-full flex-col">
      <div className="mb-6 flex items-center gap-4">
        <motion.div initial={{ rotate: -12, scale: 0.6 }} animate={{ rotate: 0, scale: 1 }} transition={{ type: "spring", stiffness: 260, damping: 16 }}
          className="grid size-14 place-items-center rounded-2xl bg-gradient-to-br from-accent-400 to-accent2-500 shadow-xl shadow-accent2-500/30">
          <Cloud size={28} strokeWidth={2.4} className="text-slate-950" />
        </motion.div>
        <div>
          <h2 className="text-2xl font-semibold tracking-tight">Welcome to <span className="text-gradient">Games Cloud</span></h2>
          <p className="mt-1 text-sm text-muted">Your launcher, save vault and crash doctor — on Mac and Windows.</p>
        </div>
      </div>
      <div className="space-y-3">
        <GoogleChoice draft={draft} patch={patch} />
        <Choice selected={draft.accountMode === "offline"} onClick={() => patch((s) => ({ ...s, accountMode: "offline", storage: { ...s.storage, kind: "local" } }))}
          icon={<CloudOff size={18} />} title="Continue offline" desc="No account needed. Keep snapshots on this device or a NAS — connect Google Drive later in Settings." />
      </div>
      <div className="mt-auto flex items-end justify-between gap-4 pt-6">
        <label className="space-y-1.5">
          <span className="text-xs font-medium text-muted">This device is called</span>
          <Input className="w-64" value={draft.deviceName} onChange={(e) => patch((s) => ({ ...s, deviceName: e.target.value }))} />
        </label>
        <Button variant="primary" size="lg" onClick={onNext} disabled={!draft.deviceName.trim()}>Get started<ArrowRight size={16} /></Button>
      </div>
    </div>
  );
}

/** Sign in right from the wizard; the draft follows the account state. */
function GoogleChoice({ draft, patch }: StepProps) {
  const [g, , setG] = useGoogleStatus();
  const signedIn = !!g?.signedIn;
  const select = () => patch((s) => ({ ...s, accountMode: "google", googleEmail: g?.email ?? s.googleEmail, storage: { ...s.storage, kind: s.storage.kind === "local" ? "drive_app_data" : s.storage.kind } }));
  return (
    <div className="relative">
      <Choice selected={draft.accountMode === "google"} disabled={!signedIn} onClick={select} icon={<Cloud size={18} />} title="Sign in with Google"
        desc={signedIn ? `Signed in as ${g?.email ?? "your Google account"}. Saves go to Google Drive and follow you to every device.` : g && !g.configured ? g.configError ?? "" : "Back up saves to Google Drive and restore your whole library on a new machine."}
        badge={signedIn ? <Pill tone="good">Connected</Pill> : undefined} />
      {!signedIn && g?.configured && (
        <div className="absolute right-4 top-1/2 -translate-y-1/2">
          <GoogleSignInButton size="sm" onDone={(st) => {
            setG(st);
            patch((s) => ({ ...s, accountMode: "google", googleEmail: st.email, storage: { ...s.storage, kind: "drive_app_data" } }));
          }} />
        </div>
      )}
    </div>
  );
}

function StorageStep({ draft, patch }: StepProps) {
  const set = (kind: StorageKind) => patch((s) => ({ ...s, storage: { ...s.storage, kind } }));
  const google = draft.accountMode === "google";
  return (
    <>
      <Heading title="Where should snapshots live?" sub="You can change this anytime in Settings → Account & Cloud." />
      <div className="space-y-3">
        <Choice selected={draft.storage.kind === "drive_app_data"} disabled={!google} onClick={() => set("drive_app_data")} icon={<EyeOff size={18} />}
          title="Google Drive — hidden app folder" desc="Recommended. Stored in Drive's private appDataFolder so your Drive stays tidy." badge={!google && <Pill>Needs sign-in</Pill>} />
        <Choice selected={draft.storage.kind === "drive_folder"} disabled={!google} onClick={() => set("drive_folder")} icon={<FolderOpen size={18} />}
          title="Google Drive — visible folder" desc="A regular folder you can browse and share." badge={!google && <Pill>Needs sign-in</Pill>} />
        <Choice selected={draft.storage.kind === "local"} onClick={() => set("local")} icon={<HardDrive size={18} />}
          title="Local folder or NAS" desc="Any folder or mounted network share." />
      </div>
      {draft.storage.kind === "drive_folder" && <FolderAccess />}
      {draft.storage.kind === "local" && (
        <motion.label initial={{ opacity: 0, height: 0 }} animate={{ opacity: 1, height: "auto" }} className="mt-4 block space-y-1.5">
          <span className="text-xs font-medium text-muted">Folder path <span className="text-slate-600">(empty = app data folder)</span></span>
          <Input value={draft.storage.location ?? ""} placeholder="/Volumes/NAS/GamesCloud"
            onChange={(e) => patch((s) => ({ ...s, storage: { ...s.storage, location: e.target.value || null } }))} />
        </motion.label>
      )}
    </>
  );
}

/** A visible Drive folder needs the drive.file permission on top of the app folder. */
function FolderAccess() {
  const [g, , setG] = useGoogleStatus();
  if (!g?.signedIn || g.folderAccess) return null;
  return (
    <motion.div initial={{ opacity: 0, height: 0 }} animate={{ opacity: 1, height: "auto" }}
      className="mt-4 flex items-center gap-3 rounded-2xl bg-accent-400/[0.06] px-4 py-3 text-xs text-muted ring-1 ring-accent-400/20">
      <span className="flex-1">A visible folder needs one more Google permission: access to files Games Cloud creates (drive.file).</span>
      <GoogleSignInButton size="sm" variant="secondary" folderAccess label="Allow" onDone={setG} />
    </motion.div>
  );
}

function ScanStep({ os, scan, setScan }: { os: string; scan: EnvScan | null; setScan: (s: EnvScan) => void }) {
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const run = async () => {
    setBusy(true); setErr(null);
    try { setScan(await api.scanEnvironment()); } catch (e) { setErr(String(e)); } finally { setBusy(false); }
  };
  const mac = os === "macos" || os === "browser";
  return (
    <>
      <Heading title="Scan this machine" sub={mac
        ? "We'll look for CrossOver, Whisky and Porting Kit bottles plus Wine prefixes. macOS may ask permission to read other apps' data."
        : "We'll look for Steam, GOG and Epic install folders and common save locations."} />
      {!scan && (
        <div className="flex flex-col items-center py-10">
          <motion.div animate={busy ? { rotate: 360 } : { rotate: 0 }} transition={busy ? { repeat: Infinity, duration: 1.6, ease: "linear" } : {}}
            className="mb-6 grid size-20 place-items-center rounded-3xl bg-white/[0.04] text-accent-300 ring-1 ring-white/10">
            <ScanSearch size={34} />
          </motion.div>
          <Button variant="primary" onClick={run} disabled={busy}>{busy ? <><Loader2 size={16} className="animate-spin" />Scanning…</> : "Scan now"}</Button>
          <p className="mt-3 text-xs text-slate-500">Optional — you can skip and scan later.</p>
          {err && <p className="mt-3 text-xs text-rose-300">{err}</p>}
        </div>
      )}
      {scan && (
        <motion.div initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} className="overflow-hidden rounded-2xl bg-black/20 ring-1 ring-white/[0.08]">
          <div className="flex items-center gap-2 border-b border-line px-5 py-3 text-sm">
            <Check size={15} className="text-emerald-300" />
            Found {scan.bottles.length} bottle{scan.bottles.length === 1 ? "" : "s"} and {scan.gameDirs.length + scan.saveRoots.length} folder{scan.gameDirs.length + scan.saveRoots.length === 1 ? "" : "s"}
            <button onClick={run} className="ml-auto text-xs text-muted hover:text-slate-200">Rescan</button>
          </div>
          <ScanResults scan={scan} />
        </motion.div>
      )}
    </>
  );
}

const AI_KEY: Partial<Record<AiProvider, SecretName>> = { openai: "openai_api_key", anthropic: "anthropic_api_key", gemini: "gemini_api_key" };

function PrefsStep({ draft, patch, keys, setKeys }: StepProps & { keys: Partial<Record<SecretName, string>>; setKeys: (k: Partial<Record<SecretName, string>>) => void }) {
  const aiKey = AI_KEY[draft.ai.provider];
  return (
    <>
      <Heading title="Make it yours" sub="Everything here is optional and lives in Settings later. Keys go straight to your OS keychain." />
      <div className="divide-y divide-white/[0.05] overflow-hidden rounded-2xl bg-black/20 ring-1 ring-white/[0.08]">
        <PrefRow icon={<Power size={16} />} title="Run in background" desc="Close to tray / menu bar and sync when games exit.">
          <Toggle checked={draft.ui.runInBackground} onChange={(v) => patch((s) => ({ ...s, ui: { ...s.ui, runInBackground: v } }))} />
        </PrefRow>
        <PrefRow icon={<Power size={16} />} title="Start with OS" desc="Launch hidden at login.">
          <Toggle checked={draft.ui.launchAtLogin} onChange={(v) => patch((s) => ({ ...s, ui: { ...s.ui, launchAtLogin: v } }))} />
        </PrefRow>
        <PrefRow icon={<Lock size={16} />} title="Client-side encryption" desc="AES-256-GCM before upload. Off by default.">
          <Toggle checked={draft.backup.encryptionEnabled} onChange={(v) => patch((s) => ({ ...s, backup: { ...s.backup, encryptionEnabled: v } }))} />
        </PrefRow>
        <PrefRow icon={<Sparkles size={16} />} title="SteamGridDB API key" desc="Auto-fetch cover art.">
          <Input type="password" autoComplete="off" className="w-52" placeholder="Optional" value={keys.steamgriddb_api_key ?? ""} onChange={(e) => setKeys({ ...keys, steamgriddb_api_key: e.target.value })} />
        </PrefRow>
        <PrefRow icon={<Gamepad2 size={16} />} title="AI Crash Doctor" desc="Analyze crash logs. Secrets are redacted first.">
          <Segmented value={draft.ai.provider} onChange={(provider) => patch((s) => ({ ...s, ai: { ...s.ai, provider } }))}
            options={[{ value: "none", label: "Off" }, { value: "openai", label: "OpenAI" }, { value: "anthropic", label: "Claude" }, { value: "gemini", label: "Gemini" }, { value: "ollama", label: "Ollama" }]} />
        </PrefRow>
        {aiKey && (
          <PrefRow title="API key" desc={`Stored in your keychain as ${aiKey}.`}>
            <Input type="password" autoComplete="off" className="w-52" placeholder="Paste key" value={keys[aiKey] ?? ""} onChange={(e) => setKeys({ ...keys, [aiKey]: e.target.value })} />
          </PrefRow>
        )}
        {draft.ai.provider === "ollama" && (
          <PrefRow title="Ollama URL" desc="Runs fully on your machine.">
            <Input className="w-52" value={draft.ai.ollamaUrl} onChange={(e) => patch((s) => ({ ...s, ai: { ...s.ai, ollamaUrl: e.target.value } }))} />
          </PrefRow>
        )}
      </div>
    </>
  );
}

function PrefRow({ icon, title, desc, children }: { icon?: ReactNode; title: string; desc: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-4 px-5 py-3.5">
      <div className="grid size-8 shrink-0 place-items-center rounded-lg bg-white/[0.05] text-muted">{icon}</div>
      <div className="min-w-0 flex-1">
        <div className="text-sm font-medium">{title}</div>
        <div className="text-xs text-muted">{desc}</div>
      </div>
      {children}
    </div>
  );
}

function ImportStep({ game, setGame }: { game: { name: string; source: GameSource }; setGame: (g: { name: string; source: GameSource }) => void }) {
  return (
    <>
      <Heading title="Add your first game" sub="Optional — pick something you'd hate to lose a save for. You can add more from the Library." />
      <div className="space-y-4 rounded-2xl bg-black/20 p-5 ring-1 ring-white/[0.08]">
        <div className="flex items-center gap-3">
          <div className="grid size-10 place-items-center rounded-xl bg-white/[0.06] text-accent-300"><Plus size={18} /></div>
          <Input value={game.name} onChange={(e) => setGame({ ...game, name: e.target.value })} placeholder="e.g. Stardew Valley" />
        </div>
        <Segmented value={game.source} onChange={(source) => setGame({ ...game, source })}
          options={[{ value: "local", label: "Local" }, { value: "steam", label: "Steam" }, { value: "gog", label: "GOG" }, { value: "wine", label: "Wine" }]} />
      </div>
      <div className="mt-4">
        <Choice selected={false} disabled onClick={() => {}} icon={<Link2 size={18} />} title="Pair with an existing device"
          desc="Join a Mac ↔ Windows Sync Pair to share saves across machines." badge={<Pill tone="info">Phase 4</Pill>} />
      </div>
    </>
  );
}
