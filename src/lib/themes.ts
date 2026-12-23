import type { ThemeId } from "./types";

/** Names and blurbs only. The colors live in index.css under [data-theme="…"], the single source for app and swatches. */
export const THEMES: { id: ThemeId; label: string; desc: string }[] = [
  { id: "midnight", label: "Midnight Navy", desc: "Deep navy, cobalt" },
  { id: "obsidian", label: "Obsidian Carbon", desc: "Neutral black, steel blue" },
  { id: "slate", label: "Deep Slate", desc: "Cool slate, sky" },
  { id: "nordic", label: "Nordic Forest", desc: "Charcoal green, emerald" },
  { id: "crimson", label: "Crimson Dusk", desc: "Warm charcoal, rose" },
];

let clearSwitching: ReturnType<typeof setTimeout> | undefined;

/** Point <html> at a theme + accent. Everything is CSS variables, so the whole app follows at once. */
export function applyTheme(theme: ThemeId, accent: string, glass: boolean, animate: boolean) {
  const root = document.documentElement;
  root.dataset.glass = glass ? "on" : "off";
  if (root.dataset.theme === theme && (root.dataset.accent ?? "auto") === accent) return;
  // Cross-fade colors for one switch only; a permanent transition would make hover states lag.
  if (animate && root.dataset.theme) {
    root.classList.add("theme-switching");
    clearTimeout(clearSwitching);
    clearSwitching = setTimeout(() => root.classList.remove("theme-switching"), 380);
  }
  root.dataset.theme = theme;
  if (accent === "auto") delete root.dataset.accent;
  else root.dataset.accent = accent;
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", getComputedStyle(root).getPropertyValue("--color-base").trim());
}
