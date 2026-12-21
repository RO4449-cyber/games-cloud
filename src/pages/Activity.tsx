import clsx from "clsx";
import { motion } from "framer-motion";
import { Activity as ActivityIcon, Lock, ShieldCheck } from "lucide-react";
import { useEffect, useState } from "react";
import { Card, Pill } from "../components/ui";
import { api } from "../lib/api";
import { formatBytes, useApp } from "../lib/store";
import type { ActivityItem } from "../lib/types";

/** Every snapshot across all games, newest first. */
export function Activity() {
  const { backupTick, openGame, games } = useApp();
  const [items, setItems] = useState<ActivityItem[] | null>(null);
  useEffect(() => { api.recentActivity(200).then(setItems).catch(() => setItems([])); }, [backupTick]);

  const groups = new Map<string, ActivityItem[]>();
  for (const it of items ?? []) {
    const day = new Date(it.createdAt).toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric" });
    groups.set(day, [...(groups.get(day) ?? []), it]);
  }
  const total = (items ?? []).reduce((n, i) => n + i.archiveBytes, 0);

  return (
    <div className="flex h-full flex-col">
      <header data-tauri-drag-region className="px-8 pb-6 pt-10">
        <h1 className="text-2xl font-semibold tracking-tight">Sync Activity</h1>
        <p className="mt-0.5 text-sm text-muted">{items ? `${items.length} snapshots · ${formatBytes(total)} stored` : "Loading…"}</p>
      </header>
      <div className="flex-1 space-y-6 overflow-y-auto px-8 pb-10">
        {items?.length === 0 && (
          <motion.div initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} className="mx-auto mt-16 flex max-w-sm flex-col items-center text-center">
            <div className="mb-5 grid size-16 place-items-center rounded-2xl bg-white/[0.04] text-accent-300 ring-1 ring-white/10"><ActivityIcon size={28} /></div>
            <p className="text-sm leading-relaxed text-muted">No backups yet. Add save locations to a game — it's backed up automatically each time you stop playing.</p>
          </motion.div>
        )}
        {[...groups].map(([day, list]) => (
          <section key={day} className="space-y-2">
            <h2 className="px-1 text-xs font-medium uppercase tracking-wider text-slate-500">{day}</h2>
            <Card>
              {list.map((it) => (
                <button key={it.id} onClick={() => games.some((g) => g.id === it.gameId) && openGame(it.gameId)}
                  className="flex w-full items-center gap-4 px-5 py-3 text-left text-sm hover:bg-white/[0.03]">
                  <span className="w-14 shrink-0 text-xs tabular-nums text-muted">{new Date(it.createdAt).toLocaleTimeString(undefined, { timeStyle: "short" })}</span>
                  <span className="min-w-0 flex-1 truncate">
                    <span className="font-medium">{it.gameName}</span>
                    <span className="text-muted"> · {it.tag ?? (it.kind === "auto" ? "auto backup" : it.kind === "safety" ? "safety backup" : "manual backup")}</span>
                  </span>
                  {it.kind === "safety" && <Pill tone="warn">Safety</Pill>}
                  {it.encrypted && <Lock size={12} className="text-accent2-300" aria-label="Encrypted" />}
                  <span className="text-xs text-muted">{it.deviceName}</span>
                  <span className={clsx("w-36 text-right text-xs tabular-nums text-muted")}>{formatBytes(it.sizeBytes)} → {formatBytes(it.archiveBytes)}</span>
                  <ShieldCheck size={14} className="text-emerald-400/70" aria-label="SHA-256 recorded" />
                </button>
              ))}
            </Card>
          </section>
        ))}
      </div>
    </div>
  );
}
