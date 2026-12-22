import clsx from "clsx";
import { AlertTriangle, CheckCircle2, Cloud, CloudDownload, CloudOff, GitCompare, RefreshCw, Timer } from "lucide-react";
import type { GameSource, Snapshot, SyncStatus } from "../lib/types";

const SYNC: Record<SyncStatus, { label: string; icon: React.ReactNode; cls: string }> = {
  synced: { label: "Synced", icon: <CheckCircle2 size={11} />, cls: "text-emerald-300" },
  syncing: { label: "Syncing", icon: <RefreshCw size={11} className="animate-spin [animation-duration:1.6s]" />, cls: "text-accent-300" },
  queued: { label: "Offline Queued", icon: <Timer size={11} />, cls: "text-amber-300" },
  conflict: { label: "Conflict", icon: <GitCompare size={11} />, cls: "text-rose-300" },
  error: { label: "Error", icon: <AlertTriangle size={11} />, cls: "text-[#ff9b8f]" },
  offline: { label: "Not backed up", icon: <CloudOff size={11} />, cls: "text-slate-300" },
};

/** Sync state. Sits on cover art, so it carries its own dark frosted backdrop. */
export function SyncBadge({ status }: { status: SyncStatus }) {
  const m = SYNC[status];
  return (
    <span className={clsx("frost inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium", m.cls)}>
      {m.icon}
      <span className="text-slate-200">{m.label}</span>
    </span>
  );
}

/** Where a snapshot stands with the cloud, for the Save Timeline. */
export function CloudPill({ state, device }: { state: Snapshot["cloud"]; device: string }) {
  const m = ({
    queued: { icon: <Timer size={10} />, label: "Offline Queued", cls: "bg-amber-400/10 text-amber-200 ring-amber-400/30" },
    uploaded: { icon: <Cloud size={10} />, label: "In cloud", cls: "bg-accent-400/10 text-accent-200 ring-accent-400/25" },
    remote: { icon: <CloudDownload size={10} />, label: `From ${device}`, cls: "bg-violet-400/10 text-violet-200 ring-violet-400/25" },
  } as const)[state as Exclude<Snapshot["cloud"], "local">];
  if (!m) return null;
  return <span className={clsx("inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium ring-1", m.cls)}>{m.icon}{m.label}</span>;
}

export const SOURCE_LABEL: Record<GameSource, string> = { local: "Local", steam: "Steam", gog: "GOG", epic: "Epic", wine: "Wine" };

/** Fixed store colors, independent of the accent theme so platforms stay recognisable. */
const PLATFORM: Record<GameSource, string> = {
  steam: "text-sky-300",
  gog: "text-violet-300",
  epic: "text-slate-200",
  wine: "text-amber-300",
  local: "text-emerald-300",
};

export function PlatformBadge({ source, label, className }: { source: GameSource; label?: string; className?: string }) {
  return (
    <span className={clsx("inline-flex items-center gap-1 rounded-md bg-slate-400/[0.08] px-1.5 py-0.5 text-[10px] font-medium uppercase tracking-wider ring-1 ring-line", className)}>
      <span className={clsx("size-1.5 rounded-full bg-current", PLATFORM[source])} />
      <span className="text-slate-300">{label ?? SOURCE_LABEL[source]}</span>
    </span>
  );
}
