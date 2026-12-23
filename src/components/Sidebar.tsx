import clsx from "clsx";
import { motion } from "framer-motion";
import { Activity, ChartColumn, ChevronRight, Tv, CircleQuestionMark, Clock, Download, Folder, Gamepad2, Loader2, Plus, Search, Settings, Star, Stethoscope } from "lucide-react";
import { useState, type ReactNode } from "react";
import { useApp, type View } from "../lib/store";
import { useUpdates } from "../lib/updates";
import { LogoMark } from "./Brand";
import { CollectionDialog } from "./Organize";
import { MOD } from "./Palette";

const NAV: { view: View; label: string; icon: ReactNode; section?: string }[] = [
  { view: "library", label: "Library", icon: <Gamepad2 size={17} /> },
  { view: "favorites", label: "Favorites", icon: <Star size={17} /> },
  { view: "recent", label: "Recently Played", icon: <Clock size={17} /> },
  { view: "stats", label: "Play Stats", icon: <ChartColumn size={17} /> },
  { view: "activity", label: "Sync Activity", icon: <Activity size={17} />, section: "Cloud" },
  { view: "doctor", label: "Crash Doctor", icon: <Stethoscope size={17} /> },
];

export function Sidebar() {
  const { view: rawView, prevView, setView, settings, games, startSignIn, openSettings, syncing, startTutorial, sandbox } = useApp();
  const { setPalette, organized, collectionId, openCollection } = useApp();
  const [creating, setCreating] = useState(false);
  const touring = useApp((s) => s.tourSpot !== null);
  const signingIn = useApp((s) => !!s.signIn);
  const view = rawView === "game" ? prevView : rawView;
  const collection = view === "library" ? collectionId : null;
  const google = settings?.accountMode === "google";
  // Signed in, but snapshots still go to a local folder: nothing syncs, so don't show green.
  const idle = google && settings?.storage.kind === "local";

  return (
    <aside className="relative flex w-60 shrink-0 flex-col border-r border-line pane-side pt-12">
      <div data-tauri-drag-region className="absolute inset-x-0 top-0 h-12" />
      <div className="relative flex items-center gap-2.5 px-5 pb-6">
        <LogoMark size={24} />
        <div className="text-[15px] font-semibold tracking-tight text-fg">Games Cloud</div>
      </div>

      <div className="relative px-3 pb-4">
        <button onClick={() => setPalette(true)} disabled={touring}
          className="glaze flex h-8 w-full items-center gap-2.5 rounded-lg bg-white/[0.04] px-3 text-[13px] text-faint ring-1 ring-line transition hover:text-muted hover:ring-line-strong active:scale-[0.98]">
          <Search size={14} /><span className="flex-1 text-left">Quick search</span><kbd className="font-sans text-[11px]">{MOD}K</kbd>
        </button>
      </div>

      <nav className="relative min-h-0 flex-1 space-y-0.5 overflow-y-auto px-3 pb-2">
        {NAV.map((n) => (
          <div key={n.view}>
            {n.section && <div className="px-3 pb-1.5 pt-5 text-[11px] font-medium uppercase tracking-wider text-faint">{n.section}</div>}
            <NavItem active={view === n.view && !collection} onClick={() => (n.view === "library" ? openCollection(null) : setView(n.view))} icon={n.icon} label={n.label}
              badge={n.view === "library" ? games.length : undefined} />
          </div>
        ))}
        <div className="flex items-center justify-between pb-1 pl-3 pr-1 pt-4">
          <span className="text-[11px] font-medium uppercase tracking-wider text-faint">Collections</span>
          <button onClick={() => setCreating(true)} disabled={touring} aria-label="New collection" title="New collection"
            className="grid size-6 place-items-center rounded-md text-faint transition hover:bg-white/[0.06] hover:text-fg active:scale-95"><Plus size={14} /></button>
        </div>
        {organized.collections.map((c) => (
          <NavItem key={c.id} active={collection === c.id} onClick={() => openCollection(c.id)} icon={<Folder size={17} />} label={c.name} badge={c.gameIds.length} />
        ))}
      </nav>
      <CollectionDialog open={creating} onClose={() => setCreating(false)} collection={null} />

      <div className="relative space-y-2 p-3">
        <UpdateButton />
        <div className="flex items-center gap-1">
          <NavItem active={view === "settings"} onClick={() => setView("settings")} icon={<Settings size={17} />} label="Settings" />
          <button onClick={() => useApp.getState().setBigPicture(true)} disabled={touring} aria-label="Big Picture" title="Big Picture: full screen, made for a controller"
            className="grid size-8 shrink-0 place-items-center rounded-lg text-faint transition hover:bg-white/[0.05] hover:text-fg active:scale-[0.96]">
            <Tv size={16} />
          </button>
          <button onClick={startTutorial} aria-label="Tutorial" title={sandbox ? "Restart the tutorial" : "Take the tutorial with demo games"}
            className="grid size-8 shrink-0 place-items-center rounded-lg text-faint transition hover:bg-white/[0.05] hover:text-fg active:scale-[0.96]">
            <CircleQuestionMark size={16} />
          </button>
        </div>
        <motion.button
          whileTap={{ scale: 0.98 }}
          onClick={() => (google ? openSettings("account") : startSignIn())}
          data-tour="account"
          disabled={signingIn}
          title={google ? "Account & Cloud settings" : "Sign in with Google to sync saves"}
          className="group flex w-full items-center gap-3 rounded-lg glaze bg-white/[0.05] px-3 py-2.5 text-left ring-1 ring-line transition hover:ring-line-strong"
        >
          <span className="relative grid size-2.5 place-items-center">
            {google && syncing && <span className="absolute size-2.5 animate-ping rounded-full bg-accent-500/60" />}
            <span className={clsx("size-2 rounded-full", google ? (syncing ? "bg-accent-500" : idle ? "bg-amber-400" : "bg-emerald-400") : "bg-slate-500")} />
          </span>
          <div className="min-w-0 flex-1">
            <div className="truncate text-xs font-medium text-fg">{settings?.deviceName}</div>
            <div className="truncate text-[11px] text-muted">
              {google ? (syncing ? "Syncing…" : idle ? "Signed in · sync is off" : settings?.googleEmail ?? "Google Drive") : <>Local only · <span className="text-accent-400 group-hover:text-accent-300">Sign in</span></>}
            </div>
          </div>
          <ChevronRight size={14} className="text-faint transition group-hover:translate-x-0.5 group-hover:text-muted" />
        </motion.button>
      </div>
    </aside>
  );
}

/** Only there while there is an update to install. */
function UpdateButton() {
  const { state, install } = useUpdates();
  const playing = useApp((s) => Object.keys(s.running).length > 0);
  if (state.status !== "available" && state.status !== "downloading") return null;
  const busy = state.status === "downloading";
  return (
    <button onClick={() => void install()} disabled={busy || playing} title={playing ? "Quit your game first: the app restarts to update" : "Downloads the update and restarts the app"}
      className="gloss flex w-full items-center gap-2.5 rounded-lg bg-accent-500 px-3 py-2 text-left text-xs font-medium text-on-accent transition hover:bg-accent-600 active:scale-[0.98] disabled:opacity-60">
      {busy ? <Loader2 size={14} className="animate-spin" /> : <Download size={14} />}
      <span className="flex-1">{busy ? `Updating${state.progress === null ? "…" : ` ${state.progress}%`}` : `Update to ${state.version}`}</span>
    </button>
  );
}

function NavItem({ active, onClick, icon, label, badge }: { active: boolean; onClick: () => void; icon: ReactNode; label: string; badge?: number }) {
  return (
    <button
      onClick={onClick}
      aria-current={active ? "page" : undefined}
      className={clsx("relative flex h-8 w-full items-center gap-3 rounded-lg px-3 text-[13px] transition-[color,background-color,transform] active:scale-[0.98]", active ? "text-fg" : "text-muted hover:bg-white/[0.03] hover:text-slate-200")}
    >
      {active && (
        <motion.span layoutId="nav-active" className="glaze absolute inset-0 rounded-lg bg-white/[0.09]" transition={{ type: "spring", stiffness: 520, damping: 42 }}>
          <span className="absolute inset-y-1.5 -left-3 w-[2px] rounded-r-full bg-accent-500" />
        </motion.span>
      )}
      <span className={clsx("relative", active ? "text-accent-400" : "text-faint")}>{icon}</span>
      <span className="relative min-w-0 flex-1 truncate text-left">{label}</span>
      {badge !== undefined && badge > 0 && <span className="relative text-[11px] tabular-nums text-faint">{badge}</span>}
    </button>
  );
}
