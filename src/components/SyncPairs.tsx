import { confirmAction } from "./Confirm";
import clsx from "clsx";
import { AnimatePresence, motion } from "framer-motion";
import {
  ArrowRight, Check, FileMinus, FilePen, FilePlus, FileCheck2, FlaskConical, FolderOpen, Gamepad2, Link2, Loader2, Monitor, MonitorSmartphone,
  Plus, Trash2, Unlink,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api, pickPath } from "../lib/api";
import { formatBytes, timeAgo, useApp } from "../lib/store";
import type { CloudGame, DeviceInfo, DryRun, Mapping, MappingSuggestion, Pair, SharedGame } from "../lib/types";
import { localTime } from "./CloudDialogs";
import { Modal } from "./Modal";
import { Button, Card, Pill, Row, Toggle } from "./ui";

const PLATFORM: Record<string, string> = { macos: "macOS", windows: "Windows", linux: "Linux" };

/** Settings → Sync Pairs. */
export function SyncPairs({ cloudReady }: { cloudReady: boolean }) {
  const { settings, toast } = useApp();
  const [devices, setDevices] = useState<DeviceInfo[] | null>(null);
  const [pairs, setPairs] = useState<Pair[]>([]);
  const [editing, setEditing] = useState<{ pair: Pair; shared?: SharedGame } | null>(null);

  const load = async () => {
    try {
      const [d, p] = await Promise.all([api.listDevices(), api.listPairs()]);
      setDevices(d);
      setPairs(p);
    } catch (e) {
      toast(String(e), "error");
      setDevices([]);
    }
  };
  useEffect(() => { load(); }, []);

  const others = (devices ?? []).filter((d) => !d.isSelf);
  const unpaired = others.filter((d) => !pairs.some((p) => p.device.id === d.id));
  const pair = async (id: string) => { try { setPairs(await api.createPair(id)); } catch (e) { toast(String(e), "error"); } };
  const unpair = async (p: Pair) => {
    if (!(await confirmAction({ title: `Unpair ${p.device.name}?`, body: "Shared games stop syncing to and from it. No files are deleted.", action: "Unpair", danger: true }))) return;
    try { setPairs(await api.deletePair(p.id)); } catch (e) { toast(String(e), "error"); }
  };
  const unshare = async (p: Pair, g: SharedGame) => { try { setPairs(await api.unsharePairGame(p.id, g.gameId)); } catch (e) { toast(String(e), "error"); } };

  return (
    <>
      <section className="space-y-2">
        <h2 className="px-1 text-xs font-medium uppercase tracking-wider text-slate-500">This device</h2>
        <Card>
          <Row icon={<MonitorSmartphone size={17} />} title={settings?.deviceName ?? ""} desc={<span className="font-mono text-[11px]">{settings?.deviceId}</span>}>
            <Pill tone="good">This device</Pill>
          </Row>
        </Card>
      </section>

      {!cloudReady && (
        <div className="rounded-2xl bg-accent-400/[0.06] px-5 py-4 text-sm text-muted ring-1 ring-accent-400/20">
          Devices find each other through your cloud storage. Sign in with Google and choose Google Drive in <span className="text-slate-200">Account &amp; Cloud</span>, then sync once on each machine.
        </div>
      )}

      {pairs.map((p) => (
        <section key={p.id} data-tour="pair" className="space-y-2">
          <h2 className="flex items-center gap-2 px-1 text-xs font-medium uppercase tracking-wider text-slate-500">
            <Link2 size={12} />Paired with {p.device.name}
          </h2>
          <Card>
            <Row icon={<Monitor size={17} />} title={p.device.name} desc={`${PLATFORM[p.device.platform] ?? p.device.platform} · last seen ${timeAgo(p.device.lastSeen)}`}>
              <Button size="sm" variant="ghost" onClick={() => unpair(p)}><Unlink size={13} />Unpair</Button>
            </Row>
            {p.games.map((g) => (
              <div key={g.gameId} className="flex items-center gap-4 px-5 py-3">
                <div className="grid size-9 place-items-center rounded-xl bg-white/[0.05] text-accent-300"><Gamepad2 size={16} /></div>
                <div className="min-w-0 flex-1">
                  <div className="text-sm font-medium">{g.gameName}</div>
                  <div className="text-xs text-muted">
                    {Object.keys(g.mapping.roots).length} folder{Object.keys(g.mapping.roots).length === 1 ? "" : "s"} mapped
                    {g.mapping.includeConfigs ? " · configs included" : " · saves only"}
                  </div>
                </div>
                <Button size="sm" variant="secondary" onClick={() => setEditing({ pair: p, shared: g })}>Edit mapping</Button>
                <Button size="sm" variant="ghost" aria-label="Stop sharing" onClick={() => unshare(p, g)}><Trash2 size={13} /></Button>
              </div>
            ))}
            <div className="px-5 py-3">
              <Button size="sm" variant="secondary" onClick={() => setEditing({ pair: p })}><Plus size={13} />Share a game</Button>
            </div>
          </Card>
        </section>
      ))}

      <section className="space-y-2">
        <h2 className="px-1 text-xs font-medium uppercase tracking-wider text-slate-500">Other devices</h2>
        <Card>
          {devices === null && <div className="flex items-center gap-2 px-5 py-4 text-sm text-muted"><Loader2 size={14} className="animate-spin" />Looking for devices…</div>}
          {devices && unpaired.length === 0 && (
            <Row icon={<Link2 size={17} />} title={others.length ? "All devices are paired" : "No other devices yet"}
              desc="Sign in with the same Google account on your Mac and Windows PC and sync once — each device appears here." />
          )}
          {unpaired.map((d) => (
            <Row key={d.id} icon={<Monitor size={17} />} title={d.name} desc={`${PLATFORM[d.platform] ?? d.platform} · last seen ${timeAgo(d.lastSeen)}`}>
              <Button size="sm" variant="primary" onClick={() => pair(d.id)}><Link2 size={13} />Pair</Button>
            </Row>
          ))}
        </Card>
      </section>

      <ShareDialog edit={editing} onClose={() => setEditing(null)} onSaved={(p) => { setPairs(p); setEditing(null); }} />
    </>
  );
}

/** Pick a game, map the other device's folders to folders here, preview with a dry run. */
function ShareDialog({ edit, onClose, onSaved }: { edit: { pair: Pair; shared?: SharedGame } | null; onClose: () => void; onSaved: (p: Pair[]) => void }) {
  const { games, toast } = useApp();
  const [gameId, setGameId] = useState<string>("");
  const [cloudKey, setCloudKey] = useState<string>("");
  const [cloudGames, setCloudGames] = useState<CloudGame[]>([]);
  const [sugg, setSugg] = useState<MappingSuggestion | null>(null);
  const [mapping, setMapping] = useState<Mapping>({ roots: {}, includeConfigs: false });
  const [dry, setDry] = useState<DryRun | null>(null);
  const [busy, setBusy] = useState<"suggest" | "dry" | "save" | null>(null);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    if (!edit) return;
    setGameId(edit.shared?.gameId ?? "");
    setCloudKey(edit.shared?.cloudKey ?? "");
    setMapping(edit.shared?.mapping ?? { roots: {}, includeConfigs: false });
    setSugg(null); setDry(null); setErr(null);
    api.cloudGames().then(setCloudGames).catch(() => setCloudGames([]));
  }, [edit]);

  const suggest = async (gid: string, key: string) => {
    if (!edit || !gid) return;
    setBusy("suggest"); setErr(null); setDry(null);
    try {
      const s = await api.suggestPairMapping(gid, edit.pair.device.id, key || null);
      setSugg(s);
      // Pre-fill confident matches; keep anything the user already chose.
      setMapping((m) => {
        const roots = { ...m.roots };
        for (const r of s.roots) if (!roots[r.remotePathId] && r.localPath && r.confidence >= 0.6 && (r.kind === "save" || m.includeConfigs)) roots[r.remotePathId] = r.localPath;
        return { ...m, roots };
      });
    } catch (e) {
      setSugg(null);
      setErr(String(e));
    } finally {
      setBusy(null);
    }
  };
  useEffect(() => { if (edit && gameId) void suggest(gameId, cloudKey); }, [gameId, edit]);

  const choose = async (remoteId: string) => {
    const p = await pickPath({ directory: true, title: "Folder on this device" });
    if (p) { setMapping((m) => ({ ...m, roots: { ...m.roots, [remoteId]: p } })); setDry(null); }
  };
  const clear = (remoteId: string) => { setMapping((m) => { const roots = { ...m.roots }; delete roots[remoteId]; return { ...m, roots }; }); setDry(null); };
  const runDry = async () => {
    if (!edit) return;
    setBusy("dry"); setErr(null);
    try { setDry(await api.dryRunPair(gameId, edit.pair.device.id, cloudKey || null, mapping)); } catch (e) { setErr(String(e)); } finally { setBusy(null); }
  };
  const save = async () => {
    if (!edit) return;
    setBusy("save");
    try {
      onSaved(await api.sharePairGame(edit.pair.id, gameId, cloudKey || null, mapping));
      toast(`${games.find((g) => g.id === gameId)?.name} now syncs with ${edit.pair.device.name}`, "good");
    } catch (e) { setErr(String(e)); } finally { setBusy(null); }
  };

  const shareable = useMemo(() => games.filter((g) => edit?.shared?.gameId === g.id || !edit?.pair.games.some((s) => s.gameId === g.id)), [games, edit]);
  const mappedSaves = (sugg?.roots ?? []).filter((r) => r.kind === "save" && r.hasFiles).every((r) => mapping.roots[r.remotePathId]);

  return (
    <Modal wide open={!!edit} onClose={onClose} title={edit?.shared ? `Mapping — ${edit.shared.gameName}` : `Share a game with ${edit?.pair.device.name ?? ""}`}>
      <div className="max-h-[min(70vh,calc(100vh-var(--banner-h,0px)-224px))] space-y-5 overflow-y-auto pr-1">
        {!edit?.shared && (
          <label className="block space-y-1.5">
            <span className="text-xs font-medium text-muted">Game on this device</span>
            <select value={gameId} onChange={(e) => setGameId(e.target.value)}
              className="h-10 w-full rounded-xl bg-black/30 px-3 text-sm ring-1 ring-line focus:outline-none focus:ring-2 focus:ring-accent-400/60">
              <option value="">Choose a game…</option>
              {shareable.map((g) => <option key={g.id} value={g.id}>{g.name}</option>)}
            </select>
          </label>
        )}
        {gameId && (
          <label className="block space-y-1.5">
            <span className="text-xs font-medium text-muted">Same game in the cloud <span className="text-slate-600">(only if it's named differently on {edit?.pair.device.name})</span></span>
            <select value={cloudKey} onChange={(e) => { setCloudKey(e.target.value); void suggest(gameId, e.target.value); }}
              className="h-10 w-full rounded-xl bg-black/30 px-3 text-sm ring-1 ring-line focus:outline-none focus:ring-2 focus:ring-accent-400/60">
              <option value="">Match by name (default)</option>
              {cloudGames.map((c) => <option key={c.key} value={c.key}>{c.name}{c.devices.length ? ` — ${c.devices.join(", ")}` : ""}</option>)}
            </select>
          </label>
        )}

        {busy === "suggest" && <div className="flex items-center gap-2 text-sm text-muted"><Loader2 size={14} className="animate-spin" />Reading {edit?.pair.device.name}'s latest snapshot…</div>}
        {err && <div className="rounded-xl bg-rose-500/10 px-4 py-3 text-xs text-rose-200 ring-1 ring-rose-400/25">{err}</div>}

        {sugg && (
          <div className="space-y-2">
            <div className="flex items-center justify-between px-1">
              <span className="text-xs font-medium uppercase tracking-wider text-slate-500">Folders</span>
              <span className="text-[11px] text-slate-500">From {sugg.deviceName}'s snapshot · {localTime(sugg.createdAt)}</span>
            </div>
            <Card>
              {sugg.roots.map((r) => {
                const local = mapping.roots[r.remotePathId];
                const off = r.kind === "config" && !mapping.includeConfigs;
                return (
                  <div key={r.remotePathId} className={clsx("grid grid-cols-[1fr_auto_1fr] items-center gap-3 px-4 py-3", off && "opacity-50")}>
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5 text-[11px] text-muted">
                        <Pill tone={r.kind === "save" ? "good" : "neutral"}>{r.kind}</Pill>{edit?.pair.device.name}
                        {!r.hasFiles && <span className="text-slate-500">· empty</span>}
                      </div>
                      <div className="mt-1 truncate font-mono text-[11px] text-slate-300" title={r.remotePath}>{r.remotePath}</div>
                    </div>
                    <ArrowRight size={14} className="text-slate-500" />
                    <div className="min-w-0">
                      {off ? (
                        <div className="text-[11px] text-slate-500">Kept separate (config)</div>
                      ) : local ? (
                        <div className="flex items-center gap-1.5">
                          <div className="min-w-0 flex-1">
                            <div className="truncate font-mono text-[11px] text-fg" title={local}>{local}</div>
                            {r.localPath === local && <div className="text-[10px] text-emerald-300/80">{r.reason} · {Math.round(r.confidence * 100)}% match</div>}
                          </div>
                          <button className="text-[11px] text-muted hover:text-fg" onClick={() => choose(r.remotePathId)}>Change</button>
                          <button className="text-[11px] text-muted hover:text-rose-300" onClick={() => clear(r.remotePathId)}>Clear</button>
                        </div>
                      ) : (
                        <div className="flex items-center gap-2">
                          <Button size="sm" variant="secondary" onClick={() => choose(r.remotePathId)}><FolderOpen size={13} />Choose folder</Button>
                          {r.localPath && <button className="truncate text-[11px] text-accent-300 hover:underline" title={r.localPath}
                            onClick={() => { setMapping((m) => ({ ...m, roots: { ...m.roots, [r.remotePathId]: r.localPath! } })); setDry(null); }}>Use suggestion</button>}
                        </div>
                      )}
                    </div>
                  </div>
                );
              })}
              <Row title="Include config folders" desc="Graphics and controller settings usually differ between a Mac and a PC, so they're kept separate by default.">
                <Toggle checked={mapping.includeConfigs} onChange={(v) => { setMapping((m) => ({ ...m, includeConfigs: v })); setDry(null); }} label="Include configs" />
              </Row>
            </Card>
          </div>
        )}

        <AnimatePresence>{dry && <DryRunView dry={dry} />}</AnimatePresence>
      </div>

      <div className="mt-5 flex items-center gap-2 border-t border-line pt-4">
        <Button variant="secondary" disabled={!sugg || busy !== null} onClick={runDry}>
          {busy === "dry" ? <Loader2 size={15} className="animate-spin" /> : <FlaskConical size={15} />}Dry run
        </Button>
        <span className="text-[11px] text-slate-500">Preview what a sync would change. Nothing is written.</span>
        <div className="flex-1" />
        <Button variant="ghost" onClick={onClose}>Cancel</Button>
        <Button variant="primary" disabled={!gameId || !sugg || !mappedSaves || busy !== null} onClick={save}>
          {busy === "save" ? <Loader2 size={15} className="animate-spin" /> : <Check size={15} />}Save mapping
        </Button>
      </div>
    </Modal>
  );
}

const ACTION = {
  create: { icon: <FilePlus size={13} />, cls: "text-emerald-300", label: "New" },
  overwrite: { icon: <FilePen size={13} />, cls: "text-amber-300", label: "Overwrite" },
  unchanged: { icon: <FileCheck2 size={13} />, cls: "text-slate-500", label: "Same" },
  remove: { icon: <FileMinus size={13} />, cls: "text-rose-300", label: "Remove" },
} as const;

function DryRunView({ dry }: { dry: DryRun }) {
  return (
    <motion.div initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} className="space-y-2">
      <div className="flex items-center gap-2 px-1">
        <span className="text-xs font-medium uppercase tracking-wider text-slate-500">Dry run</span>
        {dry.ready ? <Pill tone="good">Ready to sync</Pill> : <Pill tone="warn">Some save folders aren't mapped</Pill>}
        <div className="flex-1" />
        <span className="flex gap-3 text-[11px] tabular-nums">
          <span className={ACTION.create.cls}>{dry.create} new</span>
          <span className={ACTION.overwrite.cls}>{dry.overwrite} overwrite</span>
          <span className={ACTION.remove.cls}>{dry.remove} remove</span>
          <span className={ACTION.unchanged.cls}>{dry.unchanged} same</span>
        </span>
      </div>
      <Card>
        {dry.roots.map((r) => (
          <div key={r.remotePath} className="px-4 py-3">
            <div className="flex items-center gap-2 text-[11px]">
              <Pill tone={r.kind === "save" ? "good" : "neutral"}>{r.kind}</Pill>
              <span className="truncate font-mono text-muted" title={r.localPath ?? r.remotePath}>{r.localPath ?? r.remotePath}</span>
            </div>
            {r.skipped ? (
              <div className="mt-1.5 text-xs text-slate-500">{r.skipped}</div>
            ) : (
              <ul className="mt-2 space-y-1">
                {r.files.map((f) => (
                  <li key={f.rel} className="flex items-center gap-2 text-xs">
                    <span className={ACTION[f.action].cls}>{ACTION[f.action].icon}</span>
                    <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-slate-300">{f.rel}</span>
                    <span className={clsx("w-16 text-right", ACTION[f.action].cls)}>{ACTION[f.action].label}</span>
                    <span className="w-16 text-right tabular-nums text-slate-500">{f.action === "remove" ? "" : formatBytes(f.size)}</span>
                  </li>
                ))}
              </ul>
            )}
          </div>
        ))}
      </Card>
      {dry.remove > 0 && <p className="px-1 text-[11px] text-slate-500">Removed files are kept in a safety snapshot taken right before any real sync.</p>}
    </motion.div>
  );
}
