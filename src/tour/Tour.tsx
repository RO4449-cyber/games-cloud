import clsx from "clsx";
import { AnimatePresence, motion } from "framer-motion";
import { ArrowLeft, ArrowRight, Check, Library, MousePointerClick, X } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { AppIcon } from "../components/Brand";
import { Modal } from "../components/Modal";
import { Button } from "../components/ui";
import { useApp } from "../lib/store";
import { holeFor, placeCard, type Box, type Size } from "./geometry";
import { SPOTS, STEPS } from "./spots";

export const BANNER_H = 36;
const CARD_W = 348;
/** How long to wait for a screen to appear before showing the card without a highlight. */
const FIND_MS = 1500;
const APP_DIALOG = "[role=dialog][aria-modal=true]";

const near = (a: Box | null, b: Box | null) =>
  a === b || (!!a && !!b && Math.abs(a.x - b.x) < 0.5 && Math.abs(a.y - b.y) < 0.5 && Math.abs(a.w - b.w) < 0.5 && Math.abs(a.h - b.h) < 0.5);

/** Scroll only the element's own scroll container: scrollIntoView would also shift fixed panels. */
function scrollToTarget(el: HTMLElement, smooth: boolean) {
  for (let p = el.parentElement; p; p = p.parentElement) {
    if (!/auto|scroll/.test(getComputedStyle(p).overflowY) || p.scrollHeight <= p.clientHeight + 1) continue;
    const e = el.getBoundingClientRect(), b = p.getBoundingClientRect();
    // Center it, or show its top when it's too tall to leave room for the card.
    const offset = e.height < b.height * 0.55 ? (b.height - e.height) / 2 : 20;
    p.scrollTo({ top: p.scrollTop + e.top - b.top - offset, behavior: smooth ? "smooth" : "auto" });
    return;
  }
}

export function Tour() {
  const index = useApp((s) => (s.sandbox ? s.tourSpot : null));
  return createPortal(<AnimatePresence>{index !== null && <TourOverlay key="tour" index={index} />}</AnimatePresence>, document.body);
}

function TourOverlay({ index }: { index: number }) {
  const { setTourSpot, exitTutorial } = useApp();
  const reduceMotion = useApp((s) => !!s.settings?.ui.reduceMotion) || matchMedia("(prefers-reduced-motion: reduce)").matches;
  const spot = SPOTS[index];
  const last = index === SPOTS.length - 1;
  const card = useRef<HTMLDivElement>(null);
  const next = useRef<HTMLButtonElement>(null);
  const [hole, setHole] = useState<Box | null>(null);
  const [size, setSize] = useState<Size>({ w: CARD_W, h: 260 });
  const [vp, setVp] = useState<Size>({ w: innerWidth, h: innerHeight });
  /** One of the app's own dialogs is open: step aside so it can be used, with a reminder in the banner. */
  const [dialog, setDialog] = useState(false);

  // Bring up the right screen. Layout effect: before paint, so the old screen isn't highlighted.
  useLayoutEffect(() => { spot.enter(); }, [spot]);
  useEffect(() => { next.current?.focus({ preventScroll: true }); }, [index]);

  // Follow the target every frame: it moves with page transitions, scrolling, loading data and resizes.
  useEffect(() => {
    let raf = 0;
    const started = performance.now();
    let el: HTMLElement | null = null;
    let foundAt = 0, height = 0;
    const tick = () => {
      const now = performance.now();
      const view = { w: innerWidth, h: innerHeight };
      setVp((v) => (v.w === view.w && v.h === view.h ? v : view));
      setDialog(!!document.querySelector(APP_DIALOG));
      const c = card.current;
      if (c) setSize((s) => (s.w === c.offsetWidth && s.h === c.offsetHeight ? s : { w: c.offsetWidth, h: c.offsetHeight }));

      const found = spot.target ? document.querySelector<HTMLElement>(`[data-tour="${spot.target}"]`) : null;
      if (found) {
        const r = found.getBoundingClientRect();
        if (found !== el) { el = found; foundAt = now; height = 0; }
        // Scroll again if it grows while its data is still loading.
        if (Math.abs(r.height - height) > 4 && now - foundAt < 1200) { height = r.height; scrollToTarget(found, !reduceMotion); }
        const h = holeFor({ x: r.x, y: r.y, w: r.width, h: r.height }, view, BANNER_H);
        setHole((p) => (near(p, h) ? p : h));
      } else if (!spot.target || now - started > FIND_MS) {
        setHole(null);
      }
      raf = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(raf);
  }, [spot, reduceMotion]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Still mounted for a moment while fading out after "Keep exploring"; Esc must not exit then.
      if (e.key === "Escape" && useApp.getState().tourSpot !== null && !document.querySelector(APP_DIALOG)) exitTutorial();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [exitTutorial]);

  const pos = placeCard(hole, size, vp, BANNER_H);
  const ease = { duration: reduceMotion ? 0 : 0.28, ease: [0.22, 1, 0.36, 1] as const };
  const siblings = SPOTS.filter((s) => s.step === spot.step);

  if (dialog) {
    return (
      <motion.div initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}
        style={{ height: BANNER_H }} className="pointer-events-none fixed left-24 top-0 z-[80] flex items-center gap-1.5 text-xs text-muted">
        <span className="tabular-nums text-accent-300">{spot.step}/{STEPS.length}</span>Close dialog to continue
      </motion.div>
    );
  }

  return (
    <motion.div initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.2 }}>
      {/* The dim is the hole's own shadow, so the highlighted element stays crisp and clickable. */}
      {hole ? (
        <>
          <motion.div aria-hidden initial={false} animate={{ left: hole.x, top: hole.y, width: hole.w, height: hole.h }} transition={ease}
            className="pointer-events-none fixed z-[65] rounded-xl shadow-[0_0_0_200vmax_rgb(0_0_0/0.62)] outline-2 outline-accent-500" />
          <Blocker style={{ left: 0, right: 0, top: 0, height: hole.y }} />
          <Blocker style={{ left: 0, right: 0, top: hole.y + hole.h, bottom: 0 }} />
          <Blocker style={{ left: 0, width: hole.x, top: hole.y, height: hole.h }} />
          <Blocker style={{ left: hole.x + hole.w, right: 0, top: hole.y, height: hole.h }} />
        </>
      ) : (
        <Blocker className="bg-black/[0.62]" style={{ inset: 0 }} />
      )}

      <motion.div ref={card} data-tour-card role="dialog" aria-modal="false" aria-label={`Tutorial: ${spot.title}`}
        initial={false} animate={{ left: pos.x, top: pos.y }} transition={ease}
        style={{ width: CARD_W, maxHeight: vp.h - BANNER_H - 32 }}
        className="glass fixed z-[80] overflow-y-auto rounded-xl p-5">
        <div className="flex items-center gap-2 text-[11px] text-faint">
          <span className="font-medium tabular-nums text-accent-300">{spot.step}/{STEPS.length}</span>
          <span className="min-w-0 flex-1 truncate">{STEPS[spot.step - 1]}</span>
          {siblings.length > 1 && (
            <span className="flex gap-1" aria-hidden>
              {siblings.map((s) => <span key={s.title} className={clsx("size-1.5 rounded-full transition-colors", s === spot ? "bg-accent-500" : "bg-slate-500/40")} />)}
            </span>
          )}
        </div>
        <div className="mt-2.5 h-[2px] overflow-hidden rounded-full bg-line">
          <motion.div className="h-full bg-accent-500" initial={false} animate={{ width: `${(spot.step / STEPS.length) * 100}%` }} transition={ease} />
        </div>

        <motion.div key={index} initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} transition={ease} aria-live="polite">
          {last && (
            <div className="mt-5 flex items-center gap-3">
              <AppIcon size={44} />
              <span className="grid size-7 place-items-center rounded-full bg-emerald-500/10 text-emerald-300 ring-1 ring-emerald-400/40"><Check size={15} /></span>
            </div>
          )}
          <h2 className="mt-4 text-[15px] font-semibold tracking-tight">{spot.title}</h2>
          <p className="mt-1.5 text-[13px] leading-relaxed text-muted">{spot.body}</p>
          {spot.legend && (
            <ul className="mt-3 space-y-1.5 text-xs">
              {spot.legend.map((l) => (
                <li key={l.label} className="flex items-center gap-2.5">
                  <span className={clsx("size-2 shrink-0 rounded-full", l.dot)} />
                  <span className="w-14 font-medium text-fg">{l.label}</span>
                  <span className="text-muted">{l.text}</span>
                </li>
              ))}
            </ul>
          )}
          {spot.tryIt && (
            <p className="mt-3 flex gap-2 rounded-lg bg-accent-500/[0.08] px-3 py-2 text-xs leading-relaxed text-fg">
              <MousePointerClick size={14} className="mt-0.5 shrink-0 text-accent-300" />{spot.tryIt}
            </p>
          )}
        </motion.div>

        {last ? (
          <div className="mt-5 space-y-2">
            <Button ref={next} variant="primary" className="w-full" onClick={() => { exitTutorial(); useApp.getState().setView("library"); }}><Library size={15} />Go to my library</Button>
            <div className="flex gap-2">
              <Button variant="ghost" size="sm" data-tour-back onClick={() => setTourSpot(index - 1)}><ArrowLeft size={13} />Back</Button>
              <Button variant="ghost" size="sm" className="flex-1" onClick={() => setTourSpot(null)}>Keep exploring the demo</Button>
            </div>
          </div>
        ) : (
          <div className="mt-5 flex items-center gap-2">
            <Button variant="ghost" size="sm" onClick={exitTutorial}>Skip</Button>
            <div className="flex-1" />
            <Button size="sm" data-tour-back disabled={index === 0} onClick={() => setTourSpot(index - 1)}><ArrowLeft size={13} />Back</Button>
            <Button ref={next} size="sm" variant="primary" onClick={() => setTourSpot(index + 1)}>Next<ArrowRight size={13} /></Button>
          </div>
        )}
      </motion.div>
    </motion.div>
  );
}

/** Swallows clicks outside the highlighted area. */
function Blocker({ style, className }: { style: React.CSSProperties; className?: string }) {
  return <div aria-hidden className={clsx("fixed z-[65]", className)} style={style} />;
}

/** Always visible while demo games are on screen. */
export function TutorialBanner() {
  const { exitTutorial, tourSpot, startTutorial } = useApp();
  return (
    <motion.div data-tauri-drag-region initial={{ y: -BANNER_H }} animate={{ y: 0 }} transition={{ duration: 0.25, ease: [0.22, 1, 0.36, 1] }}
      style={{ height: BANNER_H }}
      // Left padding clears the macOS window buttons.
      className="relative z-[70] flex shrink-0 items-center gap-3 glaze border-b border-line bg-surface-2/80 pl-24 pr-2 in-data-[lights=right]:pr-20 text-xs">
      <span className="pointer-events-none flex min-w-0 flex-1 items-center justify-center gap-2" role="status">
        <span className="size-1.5 shrink-0 rounded-full bg-accent-500" />
        <span className="truncate"><span className="font-medium text-fg">Tutorial Mode</span><span className="text-muted"> — Using demo games</span></span>
      </span>
      {tourSpot === null && <button onClick={startTutorial} className="h-6 rounded-md px-2 text-muted transition hover:bg-white/[0.06] hover:text-fg">Restart tour</button>}
      <button onClick={exitTutorial} className="flex h-6 items-center gap-1.5 rounded-md px-2 font-medium text-fg ring-1 ring-line-strong transition hover:bg-white/[0.06] active:scale-[0.98]"><X size={12} />Exit Tutorial</button>
    </motion.div>
  );
}

/** Shown once, right after the setup wizard. */
export function TutorialOffer() {
  const open = useApp((s) => s.tutorialOffer && !s.sandbox);
  const startTutorial = useApp((s) => s.startTutorial);
  const close = () => useApp.setState({ tutorialOffer: false });
  return (
    <Modal open={open} onClose={close} title="Take a quick tour?" bare>
      <div className="flex flex-col items-center pt-2 text-center">
        <AppIcon size={64} />
        <h2 className="mt-5 text-lg font-semibold tracking-tight">Take a quick tour?</h2>
        <p className="mt-2 text-[13px] leading-relaxed text-muted">
          Try backups, restores and the Crash Doctor on three demo games. Your own library and saves aren't touched, and you can leave at any time.
        </p>
        <Button autoFocus variant="primary" className="mt-6 w-full" onClick={startTutorial}>Start the tour</Button>
        <Button variant="ghost" className="mt-2 w-full" onClick={close}>Not now</Button>
        <p className="mt-3 text-[11px] text-faint">You can find it later under the ? in the sidebar.</p>
      </div>
    </Modal>
  );
}
