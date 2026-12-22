import clsx from "clsx";
import { motion } from "framer-motion";
import { HardDriveUpload, Loader2, Play, Square, Star } from "lucide-react";
import { formatPlaytime, timeAgo, useApp } from "../lib/store";
import type { Game } from "../lib/types";
import { Cover } from "./Artwork";
import { PlatformBadge, SyncBadge } from "./SyncBadge";

/** One line of metadata: when it was last played (with total playtime), or that it never was. */
export function playLine(g: Pick<Game, "lastPlayedAt" | "playtimeSeconds">): string {
  if (!g.lastPlayedAt) return g.playtimeSeconds > 0 ? formatPlaytime(g.playtimeSeconds) : "Never played";
  const when = `Played ${timeAgo(g.lastPlayedAt).replace(/^Just now$/, "just now")}`;
  return g.playtimeSeconds > 0 ? `${when} · ${formatPlaytime(g.playtimeSeconds)}` : when;
}

export function GameCard({ game, index }: { game: Game; index: number }) {
  const { toggleFavorite, openGame, launch, stop, backupGame } = useApp();
  const running = useApp((s) => !!s.running[game.id]);
  const backingUp = useApp((s) => !!s.backingUp[game.id]);

  return (
    <motion.div
      layout
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, scale: 0.97 }}
      transition={{ duration: 0.22, delay: Math.min(index * 0.025, 0.25), ease: [0.22, 1, 0.36, 1] }}
      whileHover={{ y: -2, transition: { duration: 0.15 } }}
      whileTap={{ scale: 0.98 }}
      tabIndex={0}
      role="button"
      aria-label={`Open ${game.name}`}
      data-gamepad-focusable
      onClick={() => openGame(game.id)}
      onKeyDown={(e) => e.key === "Enter" && e.target === e.currentTarget && openGame(game.id)}
      className={clsx(
        "group relative cursor-pointer overflow-hidden rounded-xl bg-surface ring-1 transition-[box-shadow] duration-200 focus:outline-none focus-visible:ring-accent-500",
        running ? "ring-emerald-400/50" : "ring-line hover:ring-line-strong hover:shadow-[0_12px_32px_-12px_rgb(0_0_0/0.7)]",
      )}
    >
      <div className="relative aspect-[3/4] overflow-hidden bg-surface-2">
        <Cover game={game} className="size-full object-cover transition-transform duration-500 ease-out group-hover:scale-[1.03]" />
        <div className="pointer-events-none absolute inset-x-0 bottom-0 h-1/2 bg-gradient-to-t from-black/70 to-transparent opacity-0 transition-opacity duration-200 group-hover:opacity-100 group-focus-within:opacity-100" />
        <div className="absolute left-2.5 top-2.5">
          {running ? (
            <span className="frost inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-[11px] font-medium text-emerald-200">
              <span className="size-1.5 animate-pulse rounded-full bg-emerald-400" />Playing
            </span>
          ) : (
            <SyncBadge status={game.syncStatus} />
          )}
        </div>
        <button
          onClick={(e) => { e.stopPropagation(); toggleFavorite(game.id); }}
          aria-label={game.favorite ? "Unfavorite" : "Favorite"}
          className={clsx(
            "frost absolute right-2.5 top-2.5 grid size-7 place-items-center rounded-full transition active:scale-90",
            game.favorite ? "text-amber-300" : "text-slate-300 opacity-0 hover:text-white group-hover:opacity-100 group-focus-within:opacity-100",
          )}
        >
          <Star size={13} fill={game.favorite ? "currentColor" : "none"} />
        </button>

        {/* Frosted action bar */}
        <div
          className={clsx(
            "frost absolute inset-x-2 bottom-2 flex items-center gap-1 rounded-lg p-1 transition-all duration-200",
            running || backingUp ? "" : "translate-y-2 opacity-0 group-hover:translate-y-0 group-hover:opacity-100 group-focus-within:translate-y-0 group-focus-within:opacity-100",
          )}
        >
          {running ? (
            <button
              onClick={(e) => { e.stopPropagation(); stop(game.id); }}
              className="flex h-8 flex-1 items-center justify-center gap-1.5 rounded-md text-[13px] font-medium text-fg transition hover:bg-rose-500/20 hover:text-rose-200 active:scale-[0.97]"
            >
              <Square size={11} fill="currentColor" />Stop
            </button>
          ) : (
            <button
              onClick={(e) => { e.stopPropagation(); launch(game.id); }}
              className="flex h-8 flex-1 items-center justify-center gap-1.5 rounded-md bg-accent-500 text-[13px] font-medium text-white transition hover:bg-accent-600 active:scale-[0.97]"
            >
              <Play size={12} fill="currentColor" />Play
            </button>
          )}
          <button
            onClick={(e) => { e.stopPropagation(); void backupGame(game.id); }}
            disabled={backingUp}
            aria-label={`Back up ${game.name}`}
            title="Back up now"
            className="grid size-8 shrink-0 place-items-center rounded-md text-slate-200 transition hover:bg-white/10 hover:text-white active:scale-[0.94] disabled:opacity-70"
          >
            {backingUp ? <Loader2 size={14} className="animate-spin" /> : <HardDriveUpload size={14} />}
          </button>
        </div>
      </div>
      <div className="px-3 py-2.5">
        <div className="flex items-center gap-2">
          <div className="min-w-0 flex-1 truncate text-[13px] font-medium text-fg">{game.name}</div>
          <PlatformBadge source={game.source} />
        </div>
        <div className="mt-1 truncate text-[11px] text-faint">{playLine(game)}</div>
      </div>
    </motion.div>
  );
}
