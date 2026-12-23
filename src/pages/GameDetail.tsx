import { confirmAction } from "../components/Confirm";
import { fmtDateTime } from "../lib/format";
import clsx from "clsx";
import { motion } from "framer-motion";
import { ArrowLeft, Clock, FileText, GitCompare, Image, Play, Square, Star, Trash2, TriangleAlert, Wine } from "lucide-react";
import { useEffect, useState } from "react";
import { ArtworkPicker } from "../components/ArtworkPicker";
import { Art, fallbackBackground } from "../components/Artwork";
import { PlatformBadge, SyncBadge } from "../components/SyncBadge";
import { LaunchSettings } from "../components/LaunchSettings";
import { NotesPanel } from "../components/NotesPanel";
import { Organize } from "../components/Organize";
import { Modal } from "../components/Modal";
import { SavesPanel } from "../components/SavesPanel";
import { Button, Card, Pill, Segmented } from "../components/ui";
import { api } from "../lib/api";
import { formatDuration, formatPlaytime, timeAgo, useApp } from "../lib/store";
import type { Attention, PlaySession } from "../lib/types";

export function GameDetail() {
  const { games, gameId, running, prevView, setView, launch, stop, toggleFavorite, deleteGame, gameTab: tab, setGameTab: setTab } = useApp();
  const game = games.find((g) => g.id === gameId);
  const [sessions, setSessions] = useState<PlaySession[]>([]);
  const [art, setArt] = useState(false);
  const [log, setLog] = useState<{ title: string; text: string } | null>(null);
  const isRunning = !!(game && running[game.id]);

  // Reload sessions when the game changes or a run ends (playtime changes).
  useEffect(() => {
    if (game) api.listSessions(game.id).then(setSessions).catch(() => setSessions([]));
  }, [game?.id, game?.playtimeSeconds, isRunning]);

  if (!game) return null;

  const crashes = sessions.filter((s) => s.crashed).length;
  const openLog = async (s: PlaySession) => {
    try { setLog({ title: `Log — ${fmtDateTime(s.startedAt)}`, text: (await api.readSessionLog(s.id)) || "(empty — the game wrote nothing to stdout/stderr)" }); }
    catch (e) { setLog({ title: "Log", text: String(e) }); }
  };

  return (
    <div className="flex h-full flex-col overflow-y-auto">
      {/* hero */}
      <div className="relative h-72 shrink-0 overflow-hidden">
        <Art url={game.heroUrl} className="size-full object-cover" fallback={<div className="size-full" style={{ background: fallbackBackground(game.name) }} />} />
        <div className="absolute inset-0 bg-gradient-to-t from-base/90 via-base/30 to-transparent" />
        <div data-tauri-drag-region className="absolute inset-x-0 top-0 h-12" />
        <button onClick={() => setView(prevView)} className="glass absolute left-6 top-10 flex h-9 items-center gap-1.5 rounded-xl px-3 text-sm text-slate-200 hover:text-white">
          <ArrowLeft size={15} />Back
        </button>
        <div className="absolute inset-x-8 bottom-6 flex items-end gap-6">
          <div className="min-w-0 flex-1">
            <Art url={game.logoUrl} alt={game.name} className="max-h-24 max-w-sm object-contain drop-shadow-2xl"
              fallback={<h1 className="text-4xl font-bold tracking-tight drop-shadow-lg">{game.name}</h1>} />
            <div className="mt-3 flex flex-wrap items-center gap-2">
              <PlatformBadge source={game.source} className="py-1" />
              {game.origin === "scan" && <Pill>Found by library scan</Pill>}
              <SyncBadge status={game.syncStatus} />
              {isRunning && <Pill tone="good"><span className="size-1.5 animate-pulse rounded-full bg-emerald-300" />Playing</Pill>}
              {crashes > 0 && <Pill tone="warn"><TriangleAlert size={11} />{crashes} recent crash{crashes === 1 ? "" : "es"}</Pill>}
            </div>
          </div>
          <div className="flex items-center gap-2">
            <Button variant="ghost" aria-label={game.favorite ? "Unfavorite" : "Favorite"} onClick={() => toggleFavorite(game.id)} className={clsx(game.favorite && "!text-amber-300")}>
              <Star size={17} fill={game.favorite ? "currentColor" : "none"} />
            </Button>
            <Button variant="secondary" onClick={() => setArt(true)}><Image size={15} />Artwork</Button>
            {isRunning ? (
              <Button size="lg" variant="danger" onClick={() => stop(game.id)}><Square size={14} fill="currentColor" />Stop</Button>
            ) : (
              <motion.div whileTap={{ scale: 0.96 }}>
                <Button size="lg" variant="primary" onClick={() => launch(game.id)} className="px-8"><Play size={16} fill="currentColor" />Play</Button>
              </motion.div>
            )}
          </div>
        </div>
      </div>

      <div className="space-y-6 px-8 pb-10 pt-2">
        {(game.syncStatus === "conflict" || game.syncStatus === "error") && <AttentionBanner gameId={game.id} conflict={game.syncStatus === "conflict"} />}
        <div className="grid grid-cols-3 gap-4">
          <Stat label="Playtime" value={formatPlaytime(game.playtimeSeconds)} sub={game.steamSeconds > 0 ? "Includes your Steam hours" : undefined} />
          <Stat label="Last played" value={timeAgo(game.lastPlayedAt)} />
          <Stat label="Last backup" value={timeAgo(game.lastBackupAt)} sub={game.lastBackupAt ? undefined : "Add save locations in Saves & Timeline"} />
        </div>

        <Organize game={game} />

        <Segmented value={tab} onChange={setTab} options={[{ value: "overview", label: "Sessions" }, { value: "saves", label: "Saves & Timeline" }, { value: "notes", label: "Notes & Screenshots" }, { value: "launch", label: "Launch settings" }]} />

        {tab === "saves" ? (
          <SavesPanel game={game} />
        ) : tab === "notes" ? (
          <NotesPanel game={game} />
        ) : tab === "overview" ? (
          <Card>
            {sessions.length === 0 && <div className="px-5 py-8 text-center text-sm text-muted">No sessions yet. Hit Play — playtime and crashes are tracked automatically.</div>}
            {sessions.map((s) => (
              <div key={s.id} className="flex items-center gap-4 px-5 py-3 text-sm">
                <div className={clsx("grid size-8 place-items-center rounded-lg", s.crashed ? "bg-amber-400/10 text-amber-300" : "bg-white/[0.05] text-muted")}>
                  {s.crashed ? <TriangleAlert size={15} /> : <Clock size={15} />}
                </div>
                <div className="min-w-0 flex-1">
                  <div>{fmtDateTime(s.startedAt)}</div>
                  <div className="text-xs text-muted">
                    {!s.endedAt ? "In progress" : !s.tracked ? "Launched via store — not tracked" : formatDuration(Math.round((new Date(s.endedAt).getTime() - new Date(s.startedAt).getTime()) / 1000))}
                    {s.exitCode !== null && s.exitCode !== 0 && ` · exit code ${s.exitCode}`}
                  </div>
                </div>
                {s.crashed && <Pill tone="warn">Crashed</Pill>}
                {s.logPath && <Button size="sm" variant="ghost" onClick={() => openLog(s)}><FileText size={13} />Log</Button>}
              </div>
            ))}
          </Card>
        ) : (
          <Card className="p-6">
            {game.source === "wine" && !game.bottleId && (
              <div className="mb-5 flex items-center gap-2 rounded-xl bg-accent2-500/10 px-4 py-3 text-xs text-accent2-200 ring-1 ring-accent2-400/20">
                <Wine size={14} />Choose the bottle this game is installed in. Scan for bottles in Settings → Wine &amp; Paths.
              </div>
            )}
            <LaunchSettings game={game} />
          </Card>
        )}

        <div className="flex justify-end">
          <Button variant="ghost" className="text-rose-300 hover:text-rose-200" onClick={async () => {
            if (await confirmAction({ title: `Remove ${game.name}?`, body: "It leaves your library, along with its playtime and session history. Save files are not touched.", action: "Remove", danger: true })) void deleteGame(game.id);
          }}><Trash2 size={14} />Remove from library</Button>
        </div>
      </div>

      <ArtworkPicker game={game} open={art} onClose={() => setArt(false)} />
      <Modal wide open={!!log} onClose={() => setLog(null)} title={log?.title ?? ""}>
        <pre className="max-h-96 select-text overflow-auto whitespace-pre-wrap break-all rounded-xl bg-black/40 p-3 font-mono text-[11px] leading-relaxed text-slate-300">{log?.text}</pre>
      </Modal>
    </div>
  );
}

function AttentionBanner({ gameId, conflict }: { gameId: string; conflict: boolean }) {
  const openAttention = useApp((x) => x.openAttention);
  const [att, setAtt] = useState<Attention | null>(null);
  const syncStatus = useApp((x) => x.games.find((g) => g.id === gameId)?.syncStatus);
  useEffect(() => { api.cloudAttention(gameId).then(setAtt).catch(() => setAtt(null)); }, [gameId, syncStatus]);
  if (!att && !conflict) return null;
  return (
    <motion.div initial={{ opacity: 0, y: -6 }} animate={{ opacity: 1, y: 0 }}
      className={clsx("flex items-center gap-3 rounded-2xl px-5 py-3.5 text-sm ring-1", conflict ? "bg-rose-500/10 text-rose-100 ring-rose-400/30" : "bg-amber-400/10 text-amber-100 ring-amber-400/25")}>
      {conflict ? <GitCompare size={17} className="shrink-0 text-rose-300" /> : <TriangleAlert size={17} className="shrink-0 text-amber-300" />}
      <span className="min-w-0 flex-1">{att?.message ?? "Saves changed on two devices."}</span>
      <Button size="sm" variant={conflict ? "primary" : "secondary"} onClick={() => openAttention(gameId)}>
        {att?.kind === "needs_key" ? "Import key" : att?.kind === "needs_mapping" ? "Fix" : "Resolve"}
      </Button>
    </motion.div>
  );
}

function Stat({ label, value, sub }: { label: string; value: string; sub?: string }) {
  return (
    <div className="rounded-2xl pane px-5 py-4 ring-1 ring-line">
      <div className="text-xs text-muted">{label}</div>
      <div className="mt-1 text-lg font-semibold tabular-nums">{value}</div>
      {sub && <div className="mt-0.5 text-[11px] text-faint">{sub}</div>}
    </div>
  );
}

