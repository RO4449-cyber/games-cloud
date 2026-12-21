import clsx from "clsx";
import { motion } from "framer-motion";
import { Clock, Play, Square, Star } from "lucide-react";
import { formatPlaytime, timeAgo, useApp } from "../lib/store";
import type { Game } from "../lib/types";
import { Cover } from "./Artwork";
import { PlatformBadge, SyncBadge } from "./SyncBadge";
import { Pill } from "./ui";

export function GameCard({ game, index }: { game: Game; index: number }) {
  const { toggleFavorite, openGame, launch, stop } = useApp();
  const running = useApp((s) => !!s.running[game.id]);

  return (
    <motion.div
      layout
      initial={{ opacity: 0, y: 12, scale: 0.98 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, scale: 0.95 }}
      transition={{ duration: 0.25, delay: Math.min(index * 0.03, 0.3) }}
      whileHover={{ y: -6, scale: 1.015, transition: { type: "spring", stiffness: 380, damping: 24 } }}
      whileTap={{ scale: 0.985 }}
      tabIndex={0}
      role="button"
      aria-label={`Open ${game.name}`}
      data-gamepad-focusable
      onClick={() => openGame(game.id)}
      onKeyDown={(e) => e.key === "Enter" && e.target === e.currentTarget && openGame(game.id)}
      className={clsx(
        "group relative cursor-pointer overflow-hidden rounded-2xl bg-surface ring-1 transition-[box-shadow,--tw-ring-color] duration-300 focus:outline-none focus-visible:glow-accent",
        running
          ? "ring-emerald-400/60 shadow-[0_0_0_1px_rgb(52_211_153/0.35),0_14px_44px_-10px_rgb(52_211_153/0.55)]"
          : "ring-line hover:glow-accent hover:shadow-2xl",
      )}
    >
      <div className="relative aspect-[3/4] overflow-hidden">
        <Cover game={game} className="size-full object-cover transition-transform duration-500 group-hover:scale-105" />
        <div className="absolute inset-0 bg-gradient-to-t from-black/80 via-transparent to-transparent opacity-0 transition-opacity group-hover:opacity-100" />
        <div className="pointer-events-none absolute inset-0 bg-gradient-to-br from-white/[0.14] via-transparent to-transparent opacity-0 transition-opacity duration-300 group-hover:opacity-100" />
        <div className="absolute left-3 top-3">
          {running ? <Pill tone="good"><span className="size-1.5 animate-pulse rounded-full bg-emerald-300" />Playing</Pill> : <SyncBadge status={game.syncStatus} />}
        </div>
        <button
          onClick={(e) => { e.stopPropagation(); toggleFavorite(game.id); }}
          aria-label={game.favorite ? "Unfavorite" : "Favorite"}
          className={clsx("absolute right-3 top-3 grid size-8 place-items-center rounded-full bg-black/40 backdrop-blur transition", game.favorite ? "text-amber-300" : "text-white/70 opacity-0 group-hover:opacity-100")}
        >
          <Star size={15} fill={game.favorite ? "currentColor" : "none"} />
        </button>
        <div className={clsx("absolute inset-x-3 bottom-3 transition-all duration-200", running ? "" : "translate-y-3 opacity-0 group-hover:translate-y-0 group-hover:opacity-100")}>
          {running ? (
            <button onClick={(e) => { e.stopPropagation(); stop(game.id); }} className="flex h-9 w-full items-center justify-center gap-1.5 rounded-xl bg-black/60 text-sm font-semibold text-white ring-1 ring-white/15 backdrop-blur hover:bg-rose-500/80">
              <Square size={12} fill="currentColor" /> Stop
            </button>
          ) : (
            <button onClick={(e) => { e.stopPropagation(); launch(game.id); }} className="flex h-9 w-full items-center justify-center gap-1.5 rounded-xl bg-white text-sm font-semibold text-slate-950 hover:bg-accent-100">
              <Play size={14} fill="currentColor" /> Play
            </button>
          )}
        </div>
      </div>
      <div className="space-y-1 px-3.5 py-3">
        <div className="flex items-center gap-2">
          <div className="min-w-0 flex-1 truncate text-sm font-medium">{game.name}</div>
          <PlatformBadge source={game.source} />
        </div>
        <div className="flex items-center gap-3 text-[11px] text-muted">
          <span className="flex items-center gap-1"><Clock size={11} />{formatPlaytime(game.playtimeSeconds)}</span>
          <span>Played {timeAgo(game.lastPlayedAt)}</span>
        </div>
      </div>
    </motion.div>
  );
}
