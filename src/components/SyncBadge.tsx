import clsx from "clsx";
import { AlertTriangle, CheckCircle2, CloudOff, GitCompare, RefreshCw, Timer } from "lucide-react";
import type { GameSource, SyncStatus } from "../lib/types";

const SYNC: Record<SyncStatus, { label: string; icon: React.ReactNode; cls: string }> = {
  synced: {
    label: "Synced",
    icon: <CheckCircle2 size={11} />,
    cls: "bg-emerald-400/15 text-emerald-200 ring-emerald-400/40 shadow-[0_0_14px_-2px_rgb(52_211_153/0.55)]",
  },
  syncing: {
    label: "Syncing",
    icon: <RefreshCw size={11} className="animate-spin [animation-duration:1.6s]" />,
    cls: "bg-sky-400/15 text-sky-200 ring-sky-400/45 animate-sync-pulse",
  },
  queued: { label: "Queued", icon: <Timer size={11} />, cls: "bg-amber-400/15 text-amber-200 ring-amber-400/40" },
  conflict: { label: "Conflict", icon: <GitCompare size={11} />, cls: "bg-rose-400/15 text-rose-200 ring-rose-400/45 shadow-[0_0_14px_-2px_rgb(251_113_133/0.5)]" },
  error: { label: "Error", icon: <AlertTriangle size={11} />, cls: "bg-[#ff7a6b]/15 text-[#ffb4a8] ring-[#ff7a6b]/45 shadow-[0_0_14px_-2px_rgb(255_122_107/0.5)]" },
  offline: { label: "Not backed up", icon: <CloudOff size={11} />, cls: "bg-black/40 text-slate-300 ring-white/15" },
};

/** Sync state with a status-colored glow. Sits on cover art, so it carries its own backdrop. */
export function SyncBadge({ status }: { status: SyncStatus }) {
  const m = SYNC[status];
  return (
    <span className={clsx("inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium ring-1 backdrop-blur-md", m.cls)}>
      {m.icon}
      {m.label}
    </span>
  );
}

export const SOURCE_LABEL: Record<GameSource, string> = { local: "Local", steam: "Steam", gog: "GOG", epic: "Epic", wine: "Wine" };

/** Fixed store colors, independent of the accent theme so platforms stay recognisable. */
const PLATFORM: Record<GameSource, string> = {
  steam: "bg-sky-400/12 text-sky-300 ring-sky-400/30",
  gog: "bg-violet-400/12 text-violet-300 ring-violet-400/30",
  epic: "bg-slate-100/10 text-slate-100 ring-slate-200/30",
  wine: "bg-amber-400/12 text-amber-300 ring-amber-400/30",
  local: "bg-emerald-400/12 text-emerald-300 ring-emerald-400/30",
};

export function PlatformBadge({ source, label, className }: { source: GameSource; label?: string; className?: string }) {
  return (
    <span className={clsx("inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wider ring-1", PLATFORM[source], className)}>
      <span className="size-1.5 rounded-full bg-current opacity-80" />
      {label ?? SOURCE_LABEL[source]}
    </span>
  );
}
