// Controller navigation (Web Gamepad API), standard mapping:
//   D-pad / left stick  move focus spatially between controls
//   A (0)               activate the focused control
//   B (1)               back: close the top dialog or drawer, or leave a game page
//   LB / RB (4 / 5)     previous / next sidebar section
//   Start (9)           open or close Big Picture; there, X (2) backs up and Y (3) favorites
// Focus stays inside the top-most dialog or drawer while one is open.

import { useEffect } from "react";
import { SPOTS } from "../tour/spots";
import { useApp, type View } from "./store";

const FOCUSABLE = 'button:not([disabled]), a[href], input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';
const SECTIONS: View[] = ["library", "favorites", "recent", "stats", "activity", "doctor", "settings"];
type Dir = "up" | "down" | "left" | "right";

function visible(el: HTMLElement): boolean {
  const r = el.getBoundingClientRect();
  if (r.width < 2 || r.height < 2) return false;
  const st = getComputedStyle(el);
  return st.visibility !== "hidden" && st.display !== "none" && !el.closest("[aria-hidden=true], [inert]");
}

/** During the tour, only its card and the highlighted element are reachable (as with the mouse). */
function tourCandidates(): HTMLElement[] | null {
  const card = document.querySelector<HTMLElement>("[data-tour-card]");
  if (!card) return null;
  const { tourSpot } = useApp.getState();
  const target = tourSpot === null ? null : document.querySelector<HTMLElement>(`[data-tour="${SPOTS[tourSpot]?.target}"]`);
  const inTarget = target ? [...(target.matches(FOCUSABLE) ? [target] : []), ...target.querySelectorAll<HTMLElement>(FOCUSABLE)] : [];
  return [...inTarget, ...card.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(visible);
}

/** The region navigation is confined to: top dialog, else open drawer, else the page. */
export function scope(): ParentNode {
  const dialogs = [...document.querySelectorAll<HTMLElement>("[role=dialog][aria-modal=true]")].filter(visible);
  if (dialogs.length) return dialogs[dialogs.length - 1];
  const drawer = document.querySelector<HTMLElement>("[data-drawer]");
  return drawer && visible(drawer) ? drawer : document;
}

export function candidates(root: ParentNode = scope()): HTMLElement[] {
  if (!document.querySelector("[role=dialog][aria-modal=true]")) {
    const tour = tourCandidates();
    if (tour) return tour;
  }
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(visible);
}

/** Best element in `dir` from `from`: nearest along the axis, penalising sideways drift. */
export function nextInDirection(from: DOMRect, dir: Dir, els: { el: HTMLElement; rect: DOMRect }[]): HTMLElement | null {
  const cx = from.left + from.width / 2;
  const cy = from.top + from.height / 2;
  let best: HTMLElement | null = null;
  let bestScore = Infinity;
  for (const { el, rect } of els) {
    const x = rect.left + rect.width / 2;
    const y = rect.top + rect.height / 2;
    const dx = x - cx;
    const dy = y - cy;
    let main: number, side: number;
    if (dir === "up") [main, side] = [-dy, Math.abs(dx)];
    else if (dir === "down") [main, side] = [dy, Math.abs(dx)];
    else if (dir === "left") [main, side] = [-dx, Math.abs(dy)];
    else [main, side] = [dx, Math.abs(dy)];
    if (main <= 1) continue;
    // Overlapping on the cross axis counts as "in line".
    const inLine = dir === "up" || dir === "down" ? rect.right > from.left && rect.left < from.right : rect.bottom > from.top && rect.top < from.bottom;
    const score = main + side * (inLine ? 0.5 : 2.5);
    if (score < bestScore) {
      bestScore = score;
      best = el;
    }
  }
  return best;
}

export function move(dir: Dir) {
  const els = candidates();
  if (!els.length) return;
  const active = document.activeElement as HTMLElement | null;
  if (!active || !els.includes(active)) {
    focus(els[0]);
    return;
  }
  const others = els.filter((e) => e !== active).map((el) => ({ el, rect: el.getBoundingClientRect() }));
  const next = nextInDirection(active.getBoundingClientRect(), dir, others);
  if (next) focus(next);
}

function focus(el: HTMLElement) {
  document.body.classList.add("gamepad-active");
  el.focus({ preventScroll: true });
  el.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "smooth" });
}

function back() {
  const app = useApp.getState();
  const dialogs = [...document.querySelectorAll<HTMLElement>("[role=dialog][aria-modal=true]")].filter(visible);
  const card = document.querySelector("[data-tour-card]");
  if (card && !dialogs.length) {
    card.querySelector<HTMLElement>("[data-tour-back]:not([disabled])")?.click();
    return;
  }
  if (dialogs.length || document.querySelector("[data-drawer]")) {
    // Modals and the drawer close on Escape.
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    return;
  }
  if (app.view === "game") app.setView(app.prevView);
}

function cycle(step: 1 | -1) {
  const app = useApp.getState();
  if (document.querySelector("[role=dialog][aria-modal=true], [data-drawer], [data-tour-card]")) return;
  const i = Math.max(0, SECTIONS.indexOf(app.view === "game" ? app.prevView : app.view));
  app.setView(SECTIONS[(i + step + SECTIONS.length) % SECTIONS.length]);
}

/** Big Picture, unless another dialog is on top of it. */
function bigPictureOnTop(): HTMLElement | null {
  const s = scope();
  return s instanceof HTMLElement && s.hasAttribute("data-big-picture") ? s : null;
}

function toggleBigPicture() {
  const app = useApp.getState();
  if (app.bigPicture ? !bigPictureOnTop() : document.querySelector("[role=dialog][aria-modal=true], [data-drawer], [data-tour-card]")) return;
  app.setBigPicture(!app.bigPicture);
}

function activate() {
  const el = document.activeElement as HTMLElement | null;
  if (!el || el === document.body) {
    const first = candidates()[0];
    if (first) focus(first);
    return;
  }
  el.click();
}

export function useGamepad(enabled: boolean) {
  useEffect(() => {
    if (!enabled || typeof navigator === "undefined" || !("getGamepads" in navigator)) return;
    let raf = 0;
    const prev = new Map<number, boolean[]>();
    const held: Record<string, number> = {};
    const REPEAT_FIRST = 380;
    const REPEAT_NEXT = 110;

    const onMouse = () => document.body.classList.remove("gamepad-active");
    const onConnect = (e: GamepadEvent) => useApp.getState().toast(`${e.gamepad.id.split("(")[0].trim() || "Controller"} connected — D-pad to move, A to select, B to go back`, "info");
    window.addEventListener("mousemove", onMouse);
    window.addEventListener("gamepadconnected", onConnect);

    const tick = (now: number) => {
      // The controller belongs to the game while one is in front. Forget what was held, so a button
      // pressed there doesn't count as a new press on the way back.
      const mine = document.hasFocus();
      for (const pad of navigator.getGamepads()) {
        if (!pad || !pad.connected) continue;
        if (!mine) { prev.set(pad.index, pad.buttons.map((b) => b.pressed)); continue; }
        const was = prev.get(pad.index) ?? [];
        const btn = (i: number) => !!pad.buttons[i]?.pressed;
        const pressed = (i: number) => btn(i) && !was[i];
        const [ax, ay] = [pad.axes[0] ?? 0, pad.axes[1] ?? 0];
        const dirs: Record<Dir, boolean> = {
          up: btn(12) || ay < -0.6,
          down: btn(13) || ay > 0.6,
          left: btn(14) || ax < -0.6,
          right: btn(15) || ax > 0.6,
        };
        for (const d of Object.keys(dirs) as Dir[]) {
          const k = `${pad.index}:${d}`;
          if (!dirs[d]) {
            delete held[k];
            continue;
          }
          if (held[k] === undefined) {
            move(d);
            held[k] = now + REPEAT_FIRST;
          } else if (now >= held[k]) {
            move(d);
            held[k] = now + REPEAT_NEXT;
          }
        }
        if (pressed(0)) activate();
        if (pressed(1)) back();
        if (pressed(2)) bigPictureOnTop()?.querySelector<HTMLElement>("[data-bp=backup]:not([disabled])")?.click();
        if (pressed(3)) bigPictureOnTop()?.querySelector<HTMLElement>("[data-bp=favorite]")?.click();
        if (pressed(9)) toggleBigPicture();
        if (pressed(4)) cycle(-1);
        if (pressed(5)) cycle(1);
        prev.set(pad.index, pad.buttons.map((b) => b.pressed));
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("mousemove", onMouse);
      window.removeEventListener("gamepadconnected", onConnect);
      document.body.classList.remove("gamepad-active");
    };
  }, [enabled]);
}
