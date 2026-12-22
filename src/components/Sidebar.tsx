import clsx from "clsx";
import { motion } from "framer-motion";
import { Activity, ChevronRight, Clock, Gamepad2, Settings, Star, Stethoscope } from "lucide-react";
import type { ReactNode } from "react";
import { useApp, type View } from "../lib/store";
import { LogoMark } from "./Brand";

const NAV: { view: View; label: string; icon: ReactNode; section?: string }[] = [
  { view: "library", label: "Library", icon: <Gamepad2 size={17} /> },
  { view: "favorites", label: "Favorites", icon: <Star size={17} /> },
  { view: "recent", label: "Recently Played", icon: <Clock size={17} /> },
  { view: "activity", label: "Sync Activity", icon: <Activity size={17} />, section: "Cloud" },
  { view: "doctor", label: "Crash Doctor", icon: <Stethoscope size={17} /> },
];

export function Sidebar() {
  const { view: rawView, prevView, setView, settings, games, startSignIn, openSettings, syncing } = useApp();
  const signingIn = useApp((s) => !!s.signIn);
  const view = rawView === "game" ? prevView : rawView;
  const google = settings?.accountMode === "google";

  return (
    <aside className="relative flex w-60 shrink-0 flex-col border-r border-line bg-surface pt-12">
      <div data-tauri-drag-region className="absolute inset-x-0 top-0 h-12" />
      <div className="relative flex items-center gap-2.5 px-5 pb-6">
        <LogoMark size={24} />
        <div className="text-[15px] font-semibold tracking-tight text-fg">Games Cloud</div>
      </div>

      <nav className="relative flex-1 space-y-0.5 px-3">
        {NAV.map((n) => (
          <div key={n.view}>
            {n.section && <div className="px-3 pb-1.5 pt-5 text-[11px] font-medium uppercase tracking-wider text-faint">{n.section}</div>}
            <NavItem active={view === n.view} onClick={() => setView(n.view)} icon={n.icon} label={n.label}
              badge={n.view === "library" ? games.length : undefined} />
          </div>
        ))}
      </nav>

      <div className="relative space-y-2 p-3">
        <NavItem active={view === "settings"} onClick={() => setView("settings")} icon={<Settings size={17} />} label="Settings" />
        <motion.button
          whileTap={{ scale: 0.98 }}
          onClick={() => (google ? openSettings("account") : startSignIn())}
          disabled={signingIn}
          title={google ? "Account & Cloud settings" : "Sign in with Google to sync saves"}
          className="group flex w-full items-center gap-3 rounded-lg bg-surface-2 px-3 py-2.5 text-left ring-1 ring-line transition hover:ring-line-strong"
        >
          <span className="relative grid size-2.5 place-items-center">
            {google && syncing && <span className="absolute size-2.5 animate-ping rounded-full bg-accent-500/60" />}
            <span className={clsx("size-2 rounded-full", google ? (syncing ? "bg-accent-500" : "bg-emerald-400") : "bg-slate-500")} />
          </span>
          <div className="min-w-0 flex-1">
            <div className="truncate text-xs font-medium text-fg">{settings?.deviceName}</div>
            <div className="truncate text-[11px] text-muted">
              {google ? (syncing ? "Syncing…" : settings?.googleEmail ?? "Google Drive") : <>Local only · <span className="text-accent-400 group-hover:text-accent-300">Sign in</span></>}
            </div>
          </div>
          <ChevronRight size={14} className="text-faint transition group-hover:translate-x-0.5 group-hover:text-muted" />
        </motion.button>
      </div>
    </aside>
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
        <motion.span layoutId="nav-active" className="absolute inset-0 rounded-lg bg-white/[0.06]" transition={{ type: "spring", stiffness: 520, damping: 42 }}>
          <span className="absolute inset-y-1.5 -left-3 w-[2px] rounded-r-full bg-accent-500" />
        </motion.span>
      )}
      <span className={clsx("relative", active ? "text-accent-400" : "text-faint")}>{icon}</span>
      <span className="relative flex-1 text-left">{label}</span>
      {badge !== undefined && badge > 0 && <span className="relative text-[11px] tabular-nums text-faint">{badge}</span>}
    </button>
  );
}
