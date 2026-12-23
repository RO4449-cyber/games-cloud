import clsx from "clsx";
import { Activity, ChartColumn, Clock, Dices, Folder, FolderSearch, Tv, Compass, CornerDownLeft, Gamepad2, HardDriveUpload, Play, RefreshCw, ScanSearch, Search, Settings, Star, Stethoscope } from "lucide-react";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { useApp } from "../lib/store";
import { Art } from "./Artwork";
import { Modal } from "./Modal";

interface Item { id: string; label: string; hint: string; icon: ReactNode; words?: string; run: () => void; alt?: { label: string; run: () => void } }

const SETTINGS_TABS = [["account", "Account & Cloud"], ["pairs", "Sync Pairs"], ["wine", "Wine & Paths"], ["backups", "Backups & Security"], ["ai", "AI Doctor"], ["ui", "Themes, UI & Controller"]] as const;
const isMac = typeof navigator !== "undefined" && /mac/i.test(navigator.userAgent);
export const MOD = isMac ? "⌘" : "Ctrl ";

/** ⌘K quick search: games, screens and actions. Also owns the app's keyboard shortcuts. */
export function Palette() {
  const open = useApp((s) => s.palette);
  const setOpen = useApp((s) => s.setPalette);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(isMac ? e.metaKey : e.ctrlKey) || e.altKey || e.shiftKey) return;
      const s = useApp.getState();
      const key = e.key.toLowerCase();
      if (!["k", "f", ","].includes(key)) return;
      // The tour, the setup wizard and open dialogs keep the keyboard to themselves.
      const dialog = !s.palette && document.querySelector('[role="dialog"][aria-modal="true"]');
      if (s.tourSpot !== null || !s.settings?.onboardingComplete || dialog) return;
      e.preventDefault();
      if (key === "k") s.setPalette(!s.palette);
      else {
        s.setPalette(false);
        if (key === ",") s.setView("settings");
        else {
          if (!["library", "favorites", "recent"].includes(s.view)) s.setView("library");
          // The search box may only appear after the page transition.
          let tries = 0;
          const focus = () => { const el = document.querySelector<HTMLInputElement>("[data-library-search]"); if (el) el.select(); else if (tries++ < 30) setTimeout(focus, 30); };
          focus();
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <Modal open={open} onClose={() => setOpen(false)} title="Quick search" bare flush>
      <Panel close={() => setOpen(false)} />
    </Modal>
  );
}

function Panel({ close }: { close: () => void }) {
  const { games, running, openGame, launch, setView, openSettings, scanLibraries, backupAll, syncNow, startTutorial, settings, setBigPicture, surprise, findSaves, organized, openCollection } = useApp();
  const [q, setQ] = useState("");
  const [at, setAt] = useState(0);

  const items = useMemo<Item[]>(() => [
    ...games.map((g): Item => ({
      id: g.id, label: g.name, hint: running[g.id] ? "Playing" : "Game",
      icon: <Art url={g.coverUrl} className="size-full object-cover" fallback={<Gamepad2 size={15} />} />,
      run: () => openGame(g.id), alt: running[g.id] ? undefined : { label: "Play", run: () => void launch(g.id) },
    })),
    { id: "v-lib", label: "Library", hint: "Go to", icon: <Gamepad2 size={15} />, run: () => openCollection(null) },
    ...organized.collections.map((c): Item => ({ id: `c-${c.id}`, label: c.name, hint: "Collection", words: "collection", icon: <Folder size={15} />, run: () => openCollection(c.id) })),
    { id: "v-fav", label: "Favorites", hint: "Go to", icon: <Star size={15} />, run: () => setView("favorites") },
    { id: "v-rec", label: "Recently Played", hint: "Go to", icon: <Clock size={15} />, run: () => setView("recent") },
    { id: "v-stat", label: "Play Stats", hint: "Go to", words: "playtime hours streak year review", icon: <ChartColumn size={15} />, run: () => setView("stats") },
    { id: "v-act", label: "Sync Activity", hint: "Go to", icon: <Activity size={15} />, run: () => setView("activity") },
    { id: "v-doc", label: "Crash Doctor", hint: "Go to", icon: <Stethoscope size={15} />, run: () => setView("doctor") },
    ...SETTINGS_TABS.map(([id, label]): Item => ({ id: `s-${id}`, label, hint: "Settings", words: "settings", icon: <Settings size={15} />, run: () => openSettings(id) })),
    { id: "a-big", label: "Big Picture", hint: "Action", words: "full screen controller tv", icon: <Tv size={15} />, run: () => setBigPicture(true) },
    { id: "a-rnd", label: "Surprise me", hint: "Action", words: "random pick what to play", icon: <Dices size={15} />, run: surprise },
    { id: "a-find", label: "Find save locations", hint: "Action", words: "detect saves ludusavi", icon: <FolderSearch size={15} />, run: () => void findSaves() },
    { id: "a-bak", label: "Back up all games", hint: "Action", icon: <HardDriveUpload size={15} />, run: () => void backupAll() },
    { id: "a-scan", label: "Scan libraries", hint: "Action", words: "steam gog epic import", icon: <ScanSearch size={15} />, run: () => void scanLibraries() },
    ...(settings && settings.storage.kind !== "local" ? [{ id: "a-sync", label: "Sync now", hint: "Action", words: "cloud drive", icon: <RefreshCw size={15} />, run: () => void syncNow() }] : []),
    { id: "a-tour", label: "Start the tutorial", hint: "Action", words: "help tour", icon: <Compass size={15} />, run: startTutorial },
  ], [games, running, settings, openGame, launch, setView, openSettings, scanLibraries, backupAll, syncNow, startTutorial, setBigPicture, surprise, findSaves, organized, openCollection]);

  const shown = useMemo(() => {
    const words = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const hit = items.filter((i) => { const t = `${i.label} ${i.words ?? ""}`.toLowerCase(); return words.every((w) => t.includes(w)); });
    // Names that start with the query first; otherwise keep the order above.
    const first = (i: Item) => (words[0] && i.label.toLowerCase().startsWith(words[0]) ? 0 : 1);
    return hit.sort((a, b) => first(a) - first(b)).slice(0, 40);
  }, [items, q]);
  const cur = Math.min(at, shown.length - 1);

  const go = (run: () => void) => { close(); run(); };
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (shown.length) setAt((cur + (e.key === "ArrowDown" ? 1 : -1) + shown.length) % shown.length);
    } else if (e.key === "Enter" && shown[cur]) {
      e.preventDefault();
      go((e.metaKey || e.ctrlKey) && shown[cur].alt ? shown[cur].alt.run : shown[cur].run);
    }
  };

  return (
    <div onKeyDown={onKeyDown}>
      <div className="flex items-center gap-3 border-b border-line px-4">
        <Search size={16} className="shrink-0 text-faint" />
        <input autoFocus value={q} onChange={(e) => { setQ(e.target.value); setAt(0); }} placeholder="Search games, settings and actions"
          role="combobox" aria-expanded aria-controls="palette-list" aria-activedescendant={shown[cur] && `palette-${shown[cur].id}`} aria-label="Quick search"
          className="h-13 min-w-0 flex-1 bg-transparent text-[15px] outline-none placeholder:text-faint focus-visible:outline-none" />
      </div>
      <ul id="palette-list" role="listbox" aria-label="Results" className="h-80 overflow-y-auto p-2">
        {shown.length === 0 && <li className="grid h-full place-items-center text-[13px] text-faint">Nothing matches “{q.trim()}”.</li>}
        {shown.map((i, n) => (
          <li key={i.id} id={`palette-${i.id}`} role="option" aria-selected={n === cur}
            ref={n === cur ? (el) => el?.scrollIntoView({ block: "nearest" }) : undefined}
            onMouseMove={() => n !== cur && setAt(n)} onClick={() => go(i.run)}
            className={clsx("flex cursor-pointer items-center gap-3 rounded-lg px-2.5 py-2 text-[13px]", n === cur ? "glaze bg-white/[0.08] text-fg" : "text-slate-300")}>
            <span className={clsx("grid size-7 shrink-0 place-items-center overflow-hidden rounded-md bg-white/[0.06]", n === cur ? "text-accent-300" : "text-faint")}>{i.icon}</span>
            <span className="min-w-0 flex-1 truncate">{i.label}</span>
            {n === cur && i.alt ? (
              <button onClick={(e) => { e.stopPropagation(); go(i.alt!.run); }} className="flex items-center gap-1 rounded-md px-2 py-0.5 text-xs text-accent-300 hover:bg-white/10">
                <Play size={10} fill="currentColor" />{i.alt.label}<span className="text-faint">{MOD}↵</span>
              </button>
            ) : <span className="text-xs text-faint">{i.hint}</span>}
            {n === cur && <CornerDownLeft size={13} className="text-faint" />}
          </li>
        ))}
      </ul>
    </div>
  );
}
