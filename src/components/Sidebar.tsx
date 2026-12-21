import clsx from "clsx";
import { motion } from "framer-motion";
import { Activity, Clock, Cloud, CloudOff, Gamepad2, Settings, Star, Stethoscope } from "lucide-react";
import type { ReactNode } from "react";
import { useApp, type View } from "../lib/store";

const NAV: { view: View; label: string; icon: ReactNode; section?: string }[] = [
  { view: "library", label: "Library", icon: <Gamepad2 size={18} /> },
  { view: "favorites", label: "Favorites", icon: <Star size={18} /> },
  { view: "recent", label: "Recently Played", icon: <Clock size={18} /> },
  { view: "activity", label: "Sync Activity", icon: <Activity size={18} />, section: "Cloud" },
  { view: "doctor", label: "Crash Doctor", icon: <Stethoscope size={18} /> },
];

export function Sidebar() {
  const { view: rawView, prevView, setView, settings, games } = useApp();
  const view = rawView === "game" ? prevView : rawView;
  const google = settings?.accountMode === "google";

  return (
    <aside className="flex w-60 shrink-0 flex-col border-r border-line bg-surface/40 pt-12">
      <div data-tauri-drag-region className="absolute inset-x-0 top-0 h-12" />
      <div className="flex items-center gap-2.5 px-5 pb-6">
        <div className="grid size-8 place-items-center rounded-xl bg-gradient-to-br from-sky-400 to-violet-500 shadow-lg shadow-violet-500/30">
          <Cloud size={17} className="text-slate-950" strokeWidth={2.5} />
        </div>
        <div className="text-[15px] font-semibold tracking-tight">Games Cloud</div>
      </div>

      <nav className="flex-1 space-y-0.5 px-3">
        {NAV.map((n) => (
          <div key={n.view}>
            {n.section && <div className="px-3 pb-1.5 pt-5 text-[11px] font-medium uppercase tracking-wider text-slate-500">{n.section}</div>}
            <NavItem active={view === n.view} onClick={() => setView(n.view)} icon={n.icon} label={n.label}
              badge={n.view === "library" ? games.length : undefined} />
          </div>
        ))}
      </nav>

      <div className="space-y-2 p-3">
        <NavItem active={view === "settings"} onClick={() => setView("settings")} icon={<Settings size={18} />} label="Settings" />
        <div className="flex items-center gap-3 rounded-xl bg-white/[0.03] px-3 py-2.5 ring-1 ring-line">
          {google ? <Cloud size={16} className="text-sky-300" /> : <CloudOff size={16} className="text-muted" />}
          <div className="min-w-0 flex-1">
            <div className="truncate text-xs font-medium">{settings?.deviceName}</div>
            <div className="truncate text-[11px] text-muted">{google ? settings?.googleEmail ?? "Google Drive" : "Local only"}</div>
          </div>
        </div>
      </div>
    </aside>
  );
}

function NavItem({ active, onClick, icon, label, badge }: { active: boolean; onClick: () => void; icon: ReactNode; label: string; badge?: number }) {
  return (
    <button
      onClick={onClick}
      className={clsx("relative flex h-9 w-full items-center gap-3 rounded-xl px-3 text-sm transition-colors", active ? "text-slate-50" : "text-muted hover:bg-white/[0.04] hover:text-slate-200")}
    >
      {active && <motion.span layoutId="nav-active" className="absolute inset-0 rounded-xl bg-white/[0.07] ring-1 ring-white/10" transition={{ type: "spring", stiffness: 500, damping: 40 }} />}
      <span className={clsx("relative", active && "text-sky-300")}>{icon}</span>
      <span className="relative flex-1 text-left">{label}</span>
      {badge !== undefined && badge > 0 && <span className="relative text-[11px] tabular-nums text-slate-500">{badge}</span>}
    </button>
  );
}
