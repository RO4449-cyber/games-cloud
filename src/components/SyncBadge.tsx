import { AlertTriangle, CheckCircle2, CloudOff, GitCompare, Loader2, Timer } from "lucide-react";
import type { SyncStatus } from "../lib/types";
import { Pill } from "./ui";

const MAP: Record<SyncStatus, { label: string; tone: "good" | "info" | "warn" | "bad" | "neutral"; icon: React.ReactNode }> = {
  synced: { label: "Synced", tone: "good", icon: <CheckCircle2 size={11} /> },
  syncing: { label: "Syncing", tone: "info", icon: <Loader2 size={11} className="animate-spin" /> },
  queued: { label: "Queued", tone: "warn", icon: <Timer size={11} /> },
  conflict: { label: "Conflict", tone: "warn", icon: <GitCompare size={11} /> },
  error: { label: "Error", tone: "bad", icon: <AlertTriangle size={11} /> },
  offline: { label: "Not backed up", tone: "neutral", icon: <CloudOff size={11} /> },
};

export function SyncBadge({ status }: { status: SyncStatus }) {
  const m = MAP[status];
  return <Pill tone={m.tone}>{m.icon}{m.label}</Pill>;
}
