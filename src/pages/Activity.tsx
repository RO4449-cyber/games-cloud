import clsx from "clsx";
import { motion } from "framer-motion";
import { Activity as ActivityIcon, CloudOff, Loader2, Lock, RefreshCw, RotateCw, ShieldCheck, Timer } from "lucide-react";
import { useEffect, useState } from "react";
import { localTime } from "../components/CloudDialogs";
import { CloudPill } from "../components/SyncBadge";
import { Button, Card, Pill } from "../components/ui";
import { api } from "../lib/api";
import { formatBytes, useApp } from "../lib/store";
import type { ActivityItem, QueueItem } from "../lib/types";

/** Every snapshot across all games, newest first. */
export function Activity() {
  const { backupTick, openGame, games, settings, syncing, syncNow, toast, refreshGames } = useApp();
  const [items, setItems] = useState<ActivityItem[] | null>(null);
  const [queue, setQueue] = useState<QueueItem[]>([]);
  const [retrying, setRetrying] = useState(false);
  const cloud = !!settings && settings.storage.kind !== "local";
  useEffect(() => {
    api.recentActivity(200).then(setItems).catch(() => setItems([]));
    api.syncQueue().then(setQueue).catch(() => setQueue([]));
  }, [backupTick]);
  const retry = async () => {
    setRetrying(true);
    try {
      const r = await api.retryQueue();
      toast(r.offline ? "Still offline — will keep retrying in the background" : `${r.uploaded} uploaded${r.remaining ? ` · ${r.remaining} still queued` : ""}`, r.offline ? "info" : "good");
      await refreshGames();
      useApp.setState({ backupTick: useApp.getState().backupTick + 1 });
    } catch (e) {
      toast(String(e), "error");
    } finally {
      setRetrying(false);
    }
  };

  const groups = new Map<string, ActivityItem[]>();
  for (const it of items ?? []) {
    const day = new Date(it.createdAt).toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric" });
    groups.set(day, [...(groups.get(day) ?? []), it]);
  }
  const total = (items ?? []).reduce((n, i) => n + i.archiveBytes, 0);

  return (
    <div className="flex h-full flex-col">
      <header data-tauri-drag-region className="flex items-end gap-4 px-8 pb-6 pt-10">
        <div className="flex-1">
          <h1 className="text-2xl font-semibold tracking-tight">Sync Activity</h1>
          <p className="mt-0.5 text-sm text-muted">{items ? `${items.length} snapshots · ${formatBytes(total)} stored` : "Loading…"}</p>
        </div>
        {cloud && (
          <Button variant="secondary" disabled={syncing} onClick={syncNow}>
            {syncing ? <Loader2 size={15} className="animate-spin" /> : <RefreshCw size={15} />}{syncing ? "Syncing…" : "Sync now"}
          </Button>
        )}
      </header>
      <div className="flex-1 space-y-6 overflow-y-auto px-8 pb-10">
        {queue.length > 0 && (
          <motion.section initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} className="space-y-2">
            <div className="flex items-center gap-2 px-1">
              <h2 className="text-xs font-medium uppercase tracking-wider text-amber-300/90">Offline queue</h2>
              <Pill tone="warn"><Timer size={10} />{queue.length} waiting</Pill>
              <div className="flex-1" />
              <Button size="sm" variant="secondary" disabled={retrying} onClick={retry}>
                {retrying ? <Loader2 size={13} className="animate-spin" /> : <RotateCw size={13} />}Retry now
              </Button>
            </div>
            <Card className="ring-amber-400/20">
              {queue.map((q) => (
                <div key={q.id} className="flex items-center gap-4 px-5 py-3 text-sm">
                  <div className={clsx("grid size-8 place-items-center rounded-lg", q.status === "failed" ? "bg-amber-400/10 text-amber-300" : "bg-white/[0.05] text-muted")}>
                    {q.status === "running" ? <Loader2 size={15} className="animate-spin" /> : q.status === "failed" ? <CloudOff size={15} /> : <Timer size={15} />}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="truncate"><span className="font-medium">{q.gameName}</span><span className="text-muted"> · backed up {localTime(q.createdAt)}</span></div>
                    <div className="truncate text-xs text-muted">
                      {q.status === "failed"
                        ? <>Attempt {q.attempts} failed{q.lastError ? ` — ${q.lastError}` : ""}{q.nextAttemptAt ? ` · next try ${new Date(q.nextAttemptAt).toLocaleTimeString(undefined, { timeStyle: "short" })}` : ""}</>
                        : q.status === "running" ? "Uploading…" : "Waiting to upload"}
                    </div>
                  </div>
                  <span className="text-xs tabular-nums text-muted">{formatBytes(q.archiveBytes)}</span>
                </div>
              ))}
            </Card>
            <p className="px-1 text-[11px] text-slate-500">These backups are safe on this device and restorable now. Failed uploads retry automatically with growing delays (30 s up to 1 h).</p>
          </motion.section>
        )}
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
                  {it.cloud !== "remote" && <CloudPill state={it.cloud} device={it.deviceName} />}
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
