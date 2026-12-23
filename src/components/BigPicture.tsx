import clsx from "clsx";
import { AnimatePresence, motion } from "framer-motion";
import { HardDriveUpload, Info, Loader2, Play, Square, Star, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { fmtTime } from "../lib/format";
import { move } from "../lib/gamepad";
import { useApp } from "../lib/store";
import { LogoMark } from "./Brand";
import { Art, Cover, fallbackBackground } from "./Artwork";
import { playLine } from "./GameCard";
import { PlatformBadge, SyncBadge } from "./SyncBadge";
import { Button } from "./ui";

const ARROWS = { ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right" } as const;

/** Full-screen library for the sofa: arrows or a controller to move, A / Enter to play. */
export function BigPicture() {
  const { games, running, backingUp, launch, stop, backupGame, toggleFavorite, openGame, setBigPicture } = useApp();
  const [id, setId] = useState<string | null>(games[0]?.id ?? null);
  const game = games.find((g) => g.id === id) ?? games[0];
  const row = useRef<HTMLDivElement>(null);
  const [now, setNow] = useState(() => new Date());
  const [pad, setPad] = useState(() => !!navigator.getGamepads?.().some(Boolean));

  useEffect(() => {
    const t = setInterval(() => setNow(new Date()), 5000);
    const on = () => setPad(true), off = () => setPad(!!navigator.getGamepads?.().some(Boolean));
    window.addEventListener("gamepadconnected", on);
    window.addEventListener("gamepaddisconnected", off);
    return () => { clearInterval(t); window.removeEventListener("gamepadconnected", on); window.removeEventListener("gamepaddisconnected", off); };
  }, []);

  useEffect(() => {
    row.current?.querySelector<HTMLElement>("button")?.focus({ preventScroll: true });
    const onKey = (e: KeyboardEvent) => {
      // A dialog on top (a crash, say) has the keyboard.
      if (document.querySelectorAll("[role=dialog][aria-modal=true]").length > 1) return;
      if (e.key === "Escape") { e.preventDefault(); setBigPicture(false); }
      const dir = ARROWS[e.key as keyof typeof ARROWS];
      if (dir) { e.preventDefault(); move(dir); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setBigPicture]);

  const isRunning = !!(game && running[game.id]);
  return (
    <motion.div role="dialog" aria-modal="true" aria-label="Big Picture" data-big-picture initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.25 }}
      className="fixed inset-x-0 bottom-0 top-[var(--banner-h,0px)] z-40 flex flex-col overflow-hidden bg-base">
      <AnimatePresence initial={false}>
        {game && (
          <motion.div key={game.id} aria-hidden className="absolute inset-0" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.45 }}>
            <Art url={game.heroUrl ?? game.coverUrl} className="size-full object-cover" fallback={<div className="size-full" style={{ background: fallbackBackground(game.name) }} />} />
          </motion.div>
        )}
      </AnimatePresence>
      <div aria-hidden className="absolute inset-0 bg-gradient-to-t from-base via-base/45 to-base/30" />
      <div aria-hidden className="absolute inset-0 bg-gradient-to-r from-base/75 to-transparent" />

      <header data-tauri-drag-region className="relative flex items-center gap-3 px-12 pt-10">
        <LogoMark size={26} /><span className="text-[16px] font-semibold tracking-tight">Games Cloud</span>
        <span className="ml-auto text-lg font-medium tabular-nums text-slate-200">{fmtTime(now)}</span>
        <Button aria-label="Leave Big Picture" title="Leave Big Picture" className="frost !size-10 !px-0" onClick={() => setBigPicture(false)}><X size={18} /></Button>
      </header>

      {!game ? (
        <div className="relative grid flex-1 place-items-center text-lg text-muted">Your library is empty. Add games first, then come back.</div>
      ) : (
        <>
          <section className="relative mt-auto px-12 pt-6">
            <Art url={game.logoUrl} alt={game.name} className="max-h-[18vh] max-w-lg object-contain object-left drop-shadow-2xl"
              fallback={<h1 className="max-w-4xl truncate pb-1 text-5xl font-bold tracking-tight drop-shadow-lg">{game.name}</h1>} />
            <div className="mt-4 flex items-center gap-3 text-[16px] text-slate-200">
              <PlatformBadge source={game.source} className="py-1" /><SyncBadge status={game.syncStatus} /><span>{isRunning ? "Playing now" : playLine(game)}</span>
            </div>
            <div className="mt-6 flex items-center gap-3">
              {isRunning ? <Button size="lg" variant="danger" className="!text-[16px]" onClick={() => stop(game.id)}><Square size={14} fill="currentColor" />Stop</Button>
                : <Button size="lg" variant="primary" className="px-9 !text-[16px]" onClick={() => launch(game.id)}><Play size={17} fill="currentColor" />Play</Button>}
              <Button size="lg" className="frost" data-bp="backup" disabled={!!backingUp[game.id]} onClick={() => void backupGame(game.id)}>
                {backingUp[game.id] ? <Loader2 size={17} className="animate-spin" /> : <HardDriveUpload size={17} />}Back up
              </Button>
              <Button size="lg" className={clsx("frost !w-11 !px-0", game.favorite && "!text-amber-300")} data-bp="favorite" aria-label={game.favorite ? "Unfavorite" : "Favorite"} onClick={() => toggleFavorite(game.id)}>
                <Star size={17} fill={game.favorite ? "currentColor" : "none"} />
              </Button>
              <Button size="lg" className="frost" onClick={() => { setBigPicture(false); openGame(game.id); }}><Info size={17} />Details</Button>
            </div>
          </section>

          <div ref={row} className="relative flex shrink-0 gap-5 overflow-x-auto px-12 pb-6 pt-8 [scrollbar-width:none]">
            {games.map((g) => {
              const on = g.id === game.id;
              return (
                <button key={g.id} aria-label={g.name} aria-current={on || undefined}
                  onFocus={(e) => { setId(g.id); e.currentTarget.scrollIntoView({ block: "nearest", inline: "center", behavior: "smooth" }); }}
                  // A real mouse click on another cover only selects it; Enter and A (detail 0) play.
                  onMouseDown={(e) => { e.currentTarget.dataset.was = String(on); }}
                  onClick={(e) => { if (e.detail > 0 && e.currentTarget.dataset.was !== "true") setId(g.id); else if (!running[g.id]) void launch(g.id); }}
                  className={clsx("relative aspect-[3/4] h-[clamp(9rem,26vh,17rem)] shrink-0 overflow-hidden rounded-xl transition duration-200", on ? "scale-105 ring-2 ring-white/90 shadow-2xl" : "opacity-70 ring-1 ring-line hover:opacity-100")}>
                  <Cover game={g} className="size-full object-cover" />
                  {running[g.id] && <span className="absolute left-2.5 top-2.5 size-2.5 animate-pulse rounded-full bg-emerald-400 ring-4 ring-base/60" />}
                </button>
              );
            })}
          </div>
        </>
      )}

      <footer className="relative flex items-center gap-6 px-12 pb-7 text-[13px] text-slate-300">
        {(pad ? [["A", "Play"], ["X", "Back up"], ["Y", "Favorite"], ["B", "Leave"]] : [["↵", "Play"], ["← →", "Choose"], ["↑", "Actions"], ["Esc", "Leave"]]).map(([k, t]) => (
          <span key={k} className="flex items-center gap-2"><kbd className="glaze grid h-6 min-w-6 place-items-center rounded-md bg-white/10 px-1.5 font-sans text-xs font-medium text-fg">{k}</kbd>{t}</span>
        ))}
      </footer>
    </motion.div>
  );
}
