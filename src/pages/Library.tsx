import { AnimatePresence, motion } from "framer-motion";
import { Pencil, Gamepad2, HardDriveUpload, Loader2, Play, Plus, ScanSearch, Search, Square } from "lucide-react";
import clsx from "clsx";
import { useEffect, useMemo, useState } from "react";
import { AddGameDialog } from "../components/AddGameDialog";
import { Art, fallbackBackground } from "../components/Artwork";
import { GameCard, playLine } from "../components/GameCard";
import { CollectionDialog } from "../components/Organize";
import { Button, Segmented } from "../components/ui";
import { useApp } from "../lib/store";
import type { Game } from "../lib/types";

const TITLES = { library: "Library", favorites: "Favorites", recent: "Recently Played" } as const;

const QUICK: Record<string, (g: Game) => boolean> = {
  "Not played": (g) => !g.lastPlayedAt && g.playtimeSeconds === 0,
  "Not backed up": (g) => !g.lastBackupAt,
};

export function Library({ filter }: { filter: keyof typeof TITLES }) {
  const { games, search, setSearch, scanLibraries, scanning, backupAll, backingUpAll } = useApp();
  const sort = useApp((s) => s.settings?.library.sort) ?? "recent";
  const saveSettings = useApp((s) => s.saveSettings);
  const [adding, setAdding] = useState(false);
  const { organized, collectionId } = useApp();
  const collection = filter === "library" ? organized.collections.find((c) => c.id === collectionId) ?? null : null;
  const [editing, setEditing] = useState(false);
  const [on, setOn] = useState<string[]>([]);
  useEffect(() => setOn([]), [collectionId]);

  const pool = useMemo(() => {
    let list = games;
    if (filter === "favorites") list = list.filter((g) => g.favorite);
    if (filter === "recent") list = list.filter((g) => g.lastPlayedAt).sort((a, b) => b.lastPlayedAt!.localeCompare(a.lastPlayedAt!));
    if (collection) list = list.filter((g) => collection.gameIds.includes(g.id));
    return list;
  }, [games, filter, collection]);

  // Quick filters: only the ones that would change something, plus the tags in view.
  const chips = useMemo(() => [
    ...Object.entries(QUICK).filter(([, test]) => { const n = pool.filter(test).length; return n > 0 && n < pool.length; }).map(([label, test]) => ({ id: `!${label}`, label, test })),
    ...[...new Set(pool.flatMap((g) => organized.tags[g.id] ?? []).map((t) => t.toLowerCase()))].sort().map((t) => ({
      id: t, label: `#${t}`, test: (g: Game) => !!organized.tags[g.id]?.some((x) => x.toLowerCase() === t),
    })),
  ], [pool, organized.tags]);

  const shown = useMemo(() => {
    let list = pool;
    for (const c of chips) if (on.includes(c.id)) list = list.filter(c.test);
    const q = search.trim().toLowerCase();
    if (q) list = list.filter((g) => g.name.toLowerCase().includes(q) || organized.tags[g.id]?.some((t) => t.toLowerCase().includes(q.replace(/^#/, ""))));
    // "recent" is the backend's own order: favorites, then last played.
    if (filter !== "recent" && sort === "name") list = [...list].sort((a, b) => a.name.localeCompare(b.name, "en", { numeric: true }));
    if (filter !== "recent" && sort === "playtime") list = [...list].sort((a, b) => b.playtimeSeconds - a.playtimeSeconds);
    return list;
  }, [pool, chips, on, organized.tags, filter, search, sort]);
  // Only with something to jump back into, and enough games that it isn't just the same card twice.
  const last = useMemo(() => games.filter((g) => g.lastPlayedAt).sort((a, b) => b.lastPlayedAt!.localeCompare(a.lastPlayedAt!))[0], [games]);
  const showLast = filter === "library" && !collection && !on.length && !search.trim() && last && games.length > 1;

  return (
    <div className="relative flex h-full flex-col">
      <header data-tauri-drag-region className="relative flex items-center gap-2.5 px-8 pb-6 pt-10">
        <div data-tauri-drag-region className="mr-auto min-w-0 shrink-0 pr-2">
          <div className="flex items-center gap-1.5">
            <h1 className="max-w-56 truncate text-2xl font-semibold tracking-tight">{collection?.name ?? TITLES[filter]}</h1>
            {collection && <button onClick={() => setEditing(true)} aria-label="Edit collection" title="Edit collection" className="grid size-7 place-items-center rounded-lg text-faint transition hover:bg-white/[0.06] hover:text-fg active:scale-95"><Pencil size={14} /></button>}
          </div>
          <p className="mt-0.5 text-[13px] text-faint">{shown.length} {shown.length === 1 ? "game" : "games"}</p>
        </div>
        <div className="relative w-56 min-w-32 shrink">
          <Search size={14} className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-faint" />
          <input
            data-library-search
            aria-label="Search library"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search library"
            className="h-9 w-full rounded-lg bg-white/[0.05] pl-8 pr-3 text-[13px] ring-1 ring-line transition placeholder:text-faint focus:outline-none focus:ring-accent-500/70"
          />
        </div>
        <div data-tour="library-actions" className="flex shrink-0 items-center gap-2.5">
          <Button className="shrink-0" onClick={() => scanLibraries()} disabled={scanning} title="Find installed Steam, GOG and Epic games">
            {scanning ? <Loader2 size={15} className="animate-spin" /> : <ScanSearch size={15} />}
            {scanning ? "Scanning…" : "Scan Libraries"}
          </Button>
          <Button className="w-9 shrink-0 !px-0" onClick={() => backupAll()} disabled={backingUpAll || games.length === 0} title={backingUpAll ? "Backing up…" : "Back up all games now"} aria-label="Back up all">
            {backingUpAll ? <Loader2 size={15} className="animate-spin" /> : <HardDriveUpload size={15} />}
          </Button>
        </div>
        <Button className="shrink-0" variant="primary" onClick={() => setAdding(true)}><Plus size={15} />Add Game</Button>
      </header>

      <div className="relative flex-1 overflow-y-auto px-8 pb-10 pt-1">
        {collection && pool.length === 0 ? (
          <div className="mx-auto mt-24 max-w-sm text-center text-sm leading-relaxed text-muted">
            <p>This collection is empty.</p>
            <Button className="mt-5" variant="primary" onClick={() => setEditing(true)}><Plus size={15} />Choose games</Button>
          </div>
        ) : shown.length === 0 && !on.length ? (
          <Empty filter={filter} searching={!!search.trim()} onAdd={() => setAdding(true)} onScan={() => scanLibraries()} scanning={scanning} />
        ) : (
          <>
          {showLast && <ContinuePlaying game={last} />}
          {(filter !== "recent" || chips.length > 0) && pool.length > 1 && (
            <div className="mb-3 flex items-start gap-4">
              <div className="flex min-w-0 flex-1 flex-wrap gap-1.5" role="group" aria-label="Filters">
                {chips.map((c) => {
                  const active = on.includes(c.id);
                  return (
                    <button key={c.id} aria-pressed={active} onClick={() => setOn(active ? on.filter((x) => x !== c.id) : [...on, c.id])}
                      className={clsx("h-7 rounded-full px-2.5 text-xs ring-1 transition active:scale-[0.97]", active ? "bg-accent-500/15 text-accent-300 ring-accent-500/30" : "text-muted ring-line hover:text-fg hover:ring-line-strong")}>{c.label}</button>
                  );
                })}
              </div>
              {filter !== "recent" && <Segmented value={sort} onChange={(v) => saveSettings((s) => ({ ...s, library: { ...s.library, sort: v } }))}
                options={[{ value: "recent", label: "Recent" }, { value: "name", label: "A–Z" }, { value: "playtime", label: "Most played" }]} />}
            </div>
          )}
          {shown.length === 0 && <p className="mt-16 text-center text-sm text-muted">No games match these filters.</p>}
          <motion.div layout className="grid grid-cols-[repeat(auto-fill,minmax(176px,1fr))] gap-4">
            <AnimatePresence mode="popLayout">
              {shown.map((g, i) => <GameCard key={g.id} game={g} index={i} />)}
            </AnimatePresence>
          </motion.div>
          </>
        )}
      </div>
      {collection && <CollectionDialog open={editing} onClose={() => setEditing(false)} collection={collection} />}
      <AddGameDialog open={adding} onClose={() => setAdding(false)} />
    </div>
  );
}

/** A wide glass card to get straight back into the last game. */
function ContinuePlaying({ game }: { game: Game }) {
  const { openGame, launch, stop } = useApp();
  const running = useApp((s) => !!s.running[game.id]);
  return (
    <section aria-label="Continue playing" className="pane relative mb-6 h-40 overflow-hidden rounded-2xl ring-1 ring-line">
      <Art url={game.heroUrl ?? game.coverUrl} className="absolute inset-0 size-full object-cover" fallback={<div className="absolute inset-0" style={{ background: fallbackBackground(game.name) }} />} />
      <div className="absolute inset-0 bg-gradient-to-r from-base/85 via-base/35 to-transparent" />
      <div aria-hidden className="glare-still pointer-events-none absolute inset-0" />
      <div className="frost absolute bottom-3 left-3 flex max-w-[calc(100%-1.5rem)] items-center gap-5 rounded-xl py-3 pl-4 pr-3">
        <button onClick={() => openGame(game.id)} className="min-w-0 text-left">
          <div className="text-[11px] font-medium text-slate-300">{running ? "Playing now" : "Continue playing"}</div>
          <div className="mt-0.5 truncate text-lg font-semibold leading-tight tracking-tight text-white">{game.name}</div>
          <div className="mt-0.5 truncate text-xs text-slate-300">{playLine(game)}</div>
        </button>
        {running ? <Button variant="danger" onClick={() => stop(game.id)}><Square size={12} fill="currentColor" />Stop</Button>
          : <Button variant="primary" onClick={() => launch(game.id)}><Play size={13} fill="currentColor" />Play</Button>}
      </div>
    </section>
  );
}

function Empty({ filter, searching, onAdd, onScan, scanning }: { filter: string; searching: boolean; onAdd: () => void; onScan: () => void; scanning: boolean }) {
  const msg = searching ? "No games match your search." : filter === "favorites" ? "Star a game to pin it here." : filter === "recent" ? "Games you play will show up here." : "Your library is empty. Scan for installed Steam, GOG and Epic games, or add one yourself.";
  return (
    <motion.div initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} className="mx-auto mt-24 flex max-w-sm flex-col items-center text-center">
      <div className="mb-5 grid size-14 place-items-center rounded-xl glaze bg-white/[0.06] ring-1 ring-line">
        <Gamepad2 size={24} className="text-muted" />
      </div>
      <p className="text-sm leading-relaxed text-muted">{msg}</p>
      {filter === "library" && !searching && (
        <div className="mt-6 flex gap-2">
          <Button variant="primary" onClick={onScan} disabled={scanning}>{scanning ? <Loader2 size={16} className="animate-spin" /> : <ScanSearch size={16} />}Scan Libraries</Button>
          <Button onClick={onAdd}><Plus size={16} />Add Game</Button>
        </div>
      )}
    </motion.div>
  );
}
