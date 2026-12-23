import { confirmAction } from "./Confirm";
import { fmtDateTime, fmtFull } from "../lib/format";
import clsx from "clsx";
import { AnimatePresence, motion } from "framer-motion";
import {
  Check, CloudUpload, Download, FolderDown, FileCog, FolderPlus, History, Loader2, Lock, MoreHorizontal, Pencil, Plus,
  RotateCcw, ScanSearch, ShieldAlert, ShieldCheck, Trash2, Upload, X,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api, pickPath, pickSavePath, revealPath } from "../lib/api";
import { formatBytes, formatPlaytime, timeAgo, useApp } from "../lib/store";
import type { Detection, Game, GamePath, PathKind, Snapshot } from "../lib/types";
import { Playthroughs } from "./Playthroughs";
import { CloudPill } from "./SyncBadge";
import { Modal } from "./Modal";
import { Button, Card, Input, Pill, Segmented, Toggle } from "./ui";

export function SavesPanel({ game }: { game: Game }) {
  const { toast, refreshGames, backupTick, openSettings } = useApp();
  const [paths, setPaths] = useState<GamePath[]>([]);
  const [snaps, setSnaps] = useState<Snapshot[]>([]);
  const [tag, setTag] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [blocked, setBlocked] = useState<string[] | null>(null);
  const [detect, setDetect] = useState(false);
  const [restoring, setRestoring] = useState<Snapshot | null>(null);

  const load = useCallback(async () => {
    const [p, s] = await Promise.all([api.listGamePaths(game.id), api.listSnapshots(game.id)]);
    setPaths(p);
    setSnaps(s);
  }, [game.id]);
  useEffect(() => { load().catch((e) => toast(String(e), "error")); }, [load, backupTick, toast]);

  const run = async <T,>(label: string, fn: () => Promise<T>): Promise<T | undefined> => {
    setBusy(label);
    try { return await fn(); } catch (e) { toast(String(e), "error"); } finally { setBusy(null); }
  };

  const backup = async (force = false) => {
    const o = await run("backup", () => api.backupNow(game.id, tag.trim() || null, force));
    if (!o) return;
    if (o.status === "blocked") { setBlocked(o.warnings); return; }
    setBlocked(null);
    if (o.status === "created") {
      setTag("");
      toast(`Snapshot saved · ${formatBytes(o.snapshot.sizeBytes)} → ${formatBytes(o.snapshot.archiveBytes)}${o.verified ? " · SHA-256 verified" : ""}${o.pruned ? ` · ${o.pruned} old pruned` : ""}`, "good");
    }
    await Promise.all([load(), refreshGames()]);
  };

  const addPath = async (kind: PathKind, directory: boolean) => {
    const p = await pickPath({ directory, title: kind === "save" ? "Choose a save folder" : "Choose a config file or folder" });
    if (p) await run("path", async () => setPaths(await api.addGamePath(game.id, kind, p)));
  };

  const importZip = async () => {
    const zip = await pickPath({ title: "Choose a ZIP to import" });
    if (!zip) return;
    const rep = await run("import", () => api.importSaveZip(game.id, zip, null));
    if (rep) {
      toast(`Imported ${rep.filesRestored} file(s)${rep.safetySnapshotId ? " · safety backup saved first" : ""}`, "good");
      await load();
    }
  };

  const saves = paths.filter((p) => p.kind === "save");
  const configs = paths.filter((p) => p.kind === "config");

  return (
    <div className="space-y-6">
      {/* ---------------- locations */}
      <div data-tour="save-paths">
      <Card>
        <div className="flex items-center gap-3 px-5 py-4">
          <div className="flex-1">
            <div className="text-sm font-medium">Save locations</div>
            <div className="text-xs text-muted">Saves sync everywhere. Configs (graphics, resolution) are kept separate so they never overwrite another machine's display settings.</div>
          </div>
          <Button size="sm" onClick={() => setDetect(true)}><ScanSearch size={14} />Detect</Button>
          <Button size="sm" onClick={() => addPath("save", true)}><FolderPlus size={14} />Save folder</Button>
          <Button size="sm" variant="ghost" onClick={() => addPath("config", false)}><FileCog size={14} />Config file</Button>
        </div>
        {paths.length === 0 && (
          <div className="px-5 py-6 text-center text-xs text-muted">
            No locations yet. <button className="text-accent-300 hover:underline" onClick={() => setDetect(true)}>Detect them with the Ludusavi database</button> or add a folder.
          </div>
        )}
        {[...saves, ...configs].map((p) => (
          <div key={p.id} className="flex items-center gap-3 px-5 py-3">
            <Segmented value={p.kind} onChange={async (k) => { await run("path", () => api.setGamePathKind(p.id, k)); load(); }}
              options={[{ value: "save", label: "Save" }, { value: "config", label: "Config" }]} />
            <span className={clsx("min-w-0 flex-1 truncate font-mono text-xs", p.exists ? "text-slate-300" : "text-slate-500 line-through")} title={p.path}>{p.path}</span>
            {!p.exists && <Pill tone="warn">Not found</Pill>}
            {p.origin === "ludusavi" && <Pill tone="info">Ludusavi</Pill>}
            <Button size="sm" variant="ghost" aria-label="Remove location" onClick={async () => { await run("path", () => api.removeGamePath(p.id)); load(); }}><X size={14} /></Button>
          </div>
        ))}
      </Card>
      </div>

      <Playthroughs game={game} hasPaths={paths.length > 0} onChanged={load} />

      {/* ---------------- backup bar */}
      <div className="flex items-center gap-3">
        <Input className="w-72" value={tag} onChange={(e) => setTag(e.target.value)} placeholder="Name this snapshot (optional)" maxLength={80}
          onKeyDown={(e) => e.key === "Enter" && backup()} />
        <Button variant="primary" onClick={() => backup()} disabled={!!busy || paths.length === 0}>
          {busy === "backup" ? <Loader2 size={15} className="animate-spin" /> : <CloudUpload size={15} />}Back up now
        </Button>
        <Button onClick={importZip} disabled={!!busy}><Upload size={15} />Import ZIP</Button>
        <div className="flex-1" />
        {game.lastBackupAt && <span className="text-xs text-muted">Last backup {timeAgo(game.lastBackupAt)}</span>}
      </div>

      <AnimatePresence>
        {blocked && (
          <motion.div initial={{ opacity: 0, height: 0 }} animate={{ opacity: 1, height: "auto" }} exit={{ opacity: 0, height: 0 }}
            className="overflow-hidden rounded-2xl bg-amber-400/[0.07] ring-1 ring-amber-400/25" role="alert">
            <div className="flex gap-3 p-4">
              <ShieldAlert size={18} className="mt-0.5 shrink-0 text-amber-300" />
              <div className="flex-1 space-y-1 text-sm">
                <div className="font-medium text-amber-100">Anti-Corruption Guard paused this backup</div>
                <ul className="list-disc space-y-0.5 pl-4 text-xs text-amber-200/80">{blocked.map((w) => <li key={w}>{w}</li>)}</ul>
                <p className="pt-1 text-xs text-amber-200/60">Your previous snapshots are untouched. Only continue if you meant to change these files.</p>
              </div>
              <div className="flex shrink-0 flex-col gap-2">
                <Button size="sm" variant="danger" onClick={() => backup(true)}>Back up anyway</Button>
                <Button size="sm" variant="ghost" onClick={() => setBlocked(null)}>Cancel</Button>
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* ---------------- timeline */}
      <div data-tour="timeline">
        <div className="mb-3 flex items-center gap-2 px-1">
          <History size={15} className="text-muted" />
          <h3 className="text-sm font-medium">Save Timeline</h3>
          <span className="text-xs text-slate-500">{snaps.length} snapshot{snaps.length === 1 ? "" : "s"}</span>
          <div className="flex-1" />
          <button className="text-xs text-muted hover:text-slate-200" onClick={() => openSettings("backups")}>Retention &amp; encryption</button>
        </div>
        {snaps.length === 0 ? (
          <Card><div className="px-5 py-8 text-center text-sm text-muted">No snapshots yet. Saves are backed up automatically when the game closes, or hit Back up now.</div></Card>
        ) : (
          <div className="relative space-y-2 pl-6">
            <div className="absolute bottom-3 left-[7px] top-3 w-px bg-white/10" />
            {snaps.map((s, i) => (
              <TimelineItem key={s.id} snap={s} latest={i === 0} onRestore={() => setRestoring(s)} onChanged={load} />
            ))}
          </div>
        )}
      </div>

      <DetectModal open={detect} onClose={() => setDetect(false)} game={game} existing={paths} onAdded={load} />
      <RestoreModal snap={restoring} hasConfigs={configs.length > 0} onClose={() => setRestoring(null)} onDone={load} />
    </div>
  );
}

function TimelineItem({ snap, latest, onRestore, onChanged }: { snap: Snapshot; latest: boolean; onRestore: () => void; onChanged: () => void }) {
  const toast = useApp((s) => s.toast);
  const [menu, setMenu] = useState(false);
  const [editing, setEditing] = useState(false);
  const [tag, setTag] = useState(snap.tag ?? "");
  const date = new Date(snap.createdAt);
  const title = snap.tag ?? (snap.kind === "auto" ? "Auto backup" : snap.kind === "safety" ? "Safety backup" : "Manual backup");

  const exportZip = async () => {
    setMenu(false);
    const safeName = title.replace(/[^\w\- ]+/g, "").trim() || "snapshot";
    const dest = await pickSavePath({ title: "Export snapshot as ZIP", defaultPath: `${safeName} ${date.toISOString().slice(0, 10)}.zip`, extension: "zip" });
    if (!dest) return;
    try { toast(`Exported ${await api.exportSnapshotZip(snap.id, dest)} files`, "good"); } catch (e) { toast(String(e), "error"); }
  };
  const copyOut = async () => {
    setMenu(false);
    toast("Copying to Downloads…");
    try {
      const c = await api.copySnapshotToFolder(snap.id);
      toast(`Copied ${c.files} file${c.files === 1 ? "" : "s"} to Downloads, all verified. Your current saves weren't touched.`, "good", { label: "Show", run: () => void revealPath(c.path) });
    } catch (e) { toast(String(e), "error"); }
  };
  const remove = async () => {
    setMenu(false);
    if (!(await confirmAction({ title: "Delete this snapshot?", body: `“${title}” from ${fmtDateTime(date)} will be gone for good. Your current save files aren't touched.`, action: "Delete", danger: true }))) return;
    try { await api.deleteSnapshot(snap.id); onChanged(); } catch (e) { toast(String(e), "error"); }
  };
  const saveTag = async () => {
    try { await api.tagSnapshot(snap.id, tag || null); setEditing(false); onChanged(); } catch (e) { toast(String(e), "error"); }
  };

  return (
    <motion.div layout initial={{ opacity: 0, x: -6 }} animate={{ opacity: 1, x: 0 }} className="relative">
      <span className={clsx("absolute -left-[22px] top-5 size-2.5 rounded-full ring-4 ring-base",
        snap.kind === "safety" ? "bg-amber-300" : latest ? "bg-gradient-to-br from-accent-300 to-accent2-400" : "bg-slate-500")} />
      <div className="group flex items-center gap-4 rounded-2xl pane px-5 py-3.5 ring-1 ring-line transition hover:ring-white/15">
        <div className="min-w-0 flex-1">
          {editing ? (
            <form className="flex items-center gap-2" onSubmit={(e) => { e.preventDefault(); saveTag(); }}>
              <Input autoFocus className="h-8 w-64" value={tag} onChange={(e) => setTag(e.target.value)} placeholder="Snapshot name" maxLength={80} />
              <Button size="sm" type="submit" aria-label="Save name"><Check size={13} /></Button>
              <Button size="sm" type="button" variant="ghost" aria-label="Cancel" onClick={() => setEditing(false)}><X size={13} /></Button>
            </form>
          ) : (
            <div className="flex items-center gap-2 text-sm font-medium">
              {title}
              {latest && <Pill tone="info">Latest</Pill>}
              {snap.kind === "safety" && <Pill tone="warn">Safety</Pill>}
              {snap.tag && snap.kind !== "safety" && <Pill>Kept</Pill>}
              {snap.encrypted && <Lock size={12} className="text-accent2-300" aria-label="Encrypted" />}
              <CloudPill state={snap.cloud} device={snap.deviceName} />
            </div>
          )}
          <div className="mt-0.5 flex flex-wrap items-center gap-x-3 text-xs text-muted">
            <span title={fmtFull(date)}>{fmtDateTime(date)}</span>
            <span>{snap.deviceName}</span>
            <span>{snap.fileCount} files · {formatBytes(snap.sizeBytes)} → {formatBytes(snap.archiveBytes)}</span>
            {snap.playtimeSeconds > 0 && <span>{formatPlaytime(snap.playtimeSeconds)} played</span>}
            <span className="flex items-center gap-1 font-mono text-[10px] text-slate-500" title={`SHA-256 ${snap.sha256}`}><ShieldCheck size={11} className="text-emerald-400/70" />{snap.sha256.slice(0, 10)}</span>
          </div>
        </div>
        <Button size="sm" onClick={onRestore}><RotateCcw size={13} />Restore</Button>
        <div className="relative">
          <Button size="sm" variant="ghost" aria-label="More actions" aria-expanded={menu} onClick={() => setMenu(!menu)}><MoreHorizontal size={15} /></Button>
          <AnimatePresence>
            {menu && (
              <>
                <div className="fixed inset-0 z-10" onClick={() => setMenu(false)} />
                <motion.div initial={{ opacity: 0, y: -4, scale: 0.97 }} animate={{ opacity: 1, y: 0, scale: 1 }} exit={{ opacity: 0, scale: 0.97 }}
                  className="glass absolute right-0 top-9 z-20 w-48 rounded-xl p-1 shadow-2xl" role="menu">
                  <MenuItem icon={<Pencil size={13} />} label={snap.tag && snap.kind !== "safety" ? "Rename" : "Name & keep"} onClick={() => { setMenu(false); setEditing(true); }} />
                  <MenuItem icon={<FolderDown size={13} />} label="Copy to Downloads" onClick={copyOut} />
                  <MenuItem icon={<Download size={13} />} label="Export ZIP…" onClick={exportZip} />
                  <MenuItem icon={<Trash2 size={13} />} label="Delete" danger onClick={remove} />
                </motion.div>
              </>
            )}
          </AnimatePresence>
        </div>
      </div>
    </motion.div>
  );
}

function MenuItem({ icon, label, onClick, danger }: { icon: React.ReactNode; label: string; onClick: () => void; danger?: boolean }) {
  return (
    <button role="menuitem" onClick={onClick}
      className={clsx("flex w-full items-center gap-2 rounded-lg px-3 py-2 text-left text-xs hover:bg-white/[0.07]", danger ? "text-rose-300" : "text-slate-200")}>
      {icon}{label}
    </button>
  );
}

function RestoreModal({ snap, hasConfigs, onClose, onDone }: { snap: Snapshot | null; hasConfigs: boolean; onClose: () => void; onDone: () => void }) {
  const toast = useApp((s) => s.toast);
  const running = useApp((s) => (snap ? !!s.running[snap.gameId] : false));
  const [includeConfigs, setIncludeConfigs] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => { setIncludeConfigs(false); }, [snap?.id]);

  const go = async () => {
    if (!snap) return;
    setBusy(true);
    try {
      const r = await api.restoreSnapshot(snap.id, includeConfigs);
      toast(`Restored ${r.filesRestored} file(s)${r.filesRemoved ? `, removed ${r.filesRemoved}` : ""}${r.safetySnapshotId ? " · your previous saves were kept as a safety backup" : ""}`, "good");
      onDone();
      onClose();
    } catch (e) { toast(String(e), "error"); } finally { setBusy(false); }
  };

  return (
    <Modal open={!!snap} onClose={onClose} title="Restore this snapshot?">
      {snap && (
        <div className="space-y-4 text-sm">
          <p className="leading-relaxed text-slate-300">
            Your current saves will be replaced with the snapshot from <span className="font-medium text-fg">{fmtDateTime(snap.createdAt)}</span> ({snap.deviceName}).
          </p>
          <div className="flex gap-3 rounded-xl bg-emerald-400/[0.06] p-3 text-xs text-emerald-100/80 ring-1 ring-emerald-400/20">
            <ShieldCheck size={16} className="shrink-0 text-emerald-300" />
            Every file is SHA-256 verified before anything changes, and a safety backup of your current saves is taken first — you can undo from the timeline.
          </div>
          {hasConfigs && (
            <div className="flex items-center gap-3 rounded-xl bg-black/20 px-4 py-3 ring-1 ring-line">
              <div className="flex-1">
                <div className="text-sm">Also restore configs</div>
                <div className="text-xs text-muted">Graphics and resolution settings. Usually best left as they are.</div>
              </div>
              <Toggle checked={includeConfigs} onChange={setIncludeConfigs} label="Also restore configs" />
            </div>
          )}
          {running && <p className="text-xs text-amber-300">The game is running — quit it first so it doesn't overwrite the restored saves.</p>}
          <div className="flex justify-end gap-2 pt-1">
            <Button variant="ghost" onClick={onClose}>Cancel</Button>
            <Button variant="primary" onClick={go} disabled={busy || running}>{busy ? <Loader2 size={15} className="animate-spin" /> : <RotateCcw size={15} />}Restore</Button>
          </div>
        </div>
      )}
    </Modal>
  );
}

function DetectModal({ open, onClose, game, existing, onAdded }: { open: boolean; onClose: () => void; game: Game; existing: GamePath[]; onAdded: () => void }) {
  const toast = useApp((s) => s.toast);
  const [det, setDet] = useState<Detection | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!open) return;
    setDet(null); setErr(null); setLoading(true);
    api.detectSavePaths(game.id)
      .then((d) => { setDet(d); setPicked(new Set(d.suggestions.filter((s) => s.exists && !existing.some((e) => e.path === s.path)).map((s) => s.path))); })
      .catch((e) => setErr(String(e)))
      .finally(() => setLoading(false));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, game.id]);

  const add = async () => {
    try {
      for (const s of det?.suggestions ?? []) if (picked.has(s.path)) await api.addGamePath(game.id, s.kind, s.path, "ludusavi");
      toast(`Added ${picked.size} location(s)`, "good");
      onAdded();
      onClose();
    } catch (e) { toast(String(e), "error"); }
  };

  return (
    <Modal open={open} onClose={onClose} title="Detect save locations" wide>
      {loading && <div className="flex items-center gap-2 py-6 text-sm text-muted"><Loader2 size={15} className="animate-spin" />Looking up {game.name} in the Ludusavi database…</div>}
      {err && <p className="py-2 text-sm text-rose-300">{err}</p>}
      {det && !det.manifestName && <p className="py-4 text-sm text-muted">{game.name} isn't in the Ludusavi database. Try the exact store title (rename the game), or add the folder manually.</p>}
      {det?.manifestName && (
        <div className="space-y-3">
          <p className="text-xs text-muted">Matched <span className="text-slate-200">{det.manifestName}</span>. Found locations are pre-selected.</p>
          <div className="max-h-80 space-y-1 overflow-y-auto">
            {det.suggestions.map((s) => {
              const already = existing.some((e) => e.path === s.path);
              return (
                <label key={s.path + s.kind} className={clsx("flex items-center gap-3 rounded-xl px-3 py-2.5", already ? "opacity-50" : "cursor-pointer hover:bg-white/[0.04]")}>
                  <input type="checkbox" className="size-4 accent-accent-400" disabled={already} checked={picked.has(s.path)}
                    onChange={(e) => { const n = new Set(picked); if (e.target.checked) n.add(s.path); else n.delete(s.path); setPicked(n); }} />
                  <Pill tone={s.kind === "save" ? "info" : "neutral"}>{s.kind === "save" ? "Save" : "Config"}</Pill>
                  <span className={clsx("min-w-0 flex-1 truncate font-mono text-xs", !s.exists && "text-slate-500")} title={`${s.path}\n${s.template}`}>{s.path}</span>
                  {already ? <Pill>Added</Pill> : s.exists ? <Pill tone="good">Found</Pill> : <Pill>Not created yet</Pill>}
                </label>
              );
            })}
            {det.suggestions.length === 0 && <p className="py-3 text-xs text-muted">No locations apply to this platform.</p>}
          </div>
          {det.unresolved.length > 0 && (
            <p className="text-[11px] text-slate-500">{det.unresolved.length} location(s) need the game's install folder — set the executable in Launch settings to resolve them.</p>
          )}
          <div className="flex justify-end gap-2 pt-2">
            <Button variant="ghost" onClick={onClose}>Cancel</Button>
            <Button variant="primary" onClick={add} disabled={picked.size === 0}><Plus size={15} />Add {picked.size || ""} location{picked.size === 1 ? "" : "s"}</Button>
          </div>
        </div>
      )}
    </Modal>
  );
}

