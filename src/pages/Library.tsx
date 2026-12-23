import { AnimatePresence, motion } from "framer-motion";
import { Gamepad2, HardDriveUpload, Loader2, Play, Plus, ScanSearch, Search, Square } from "lucide-react";
import { useMemo, useState } from "react";
import { AddGameDialog } from "../components/AddGameDialog";
import { Art, fallbackBackground } from "../components/Artwork";
import { GameCard, playLine } from "../components/GameCard";
import { Button, Segmented } from "../components/ui";
import { useApp } from "../lib/store";
import type { Game } from "../lib/types";

const TITLES = { library: "Library", favorites: "Favorites", recent: "Recently Played" } as const;

export function Library({ filter }: { filter: keyof typeof TITLES }) {
  const { games, search, setSearch, scanLibraries, scanning, backupAll, backingUpAll } = useApp();
  const sort = useApp((s) => s.settings?.library.sort) ?? "recent";
  const saveSettings = useApp((s) => s.saveSettings);
  const [adding, setAdding] = useState(false);

  const shown = useMemo(() => {
    let list = games;
    if (filter === "favorites") list = list.filter((g) => g.favorite);
    if (filter === "recent") list = list.filter((g) => g.lastPlayedAt).sort((a, b) => b.lastPlayedAt!.localeCompare(a.lastPlayedAt!));
    const q = search.trim().toLowerCase();
    if (q) list = list.filter((g) => g.name.toLowerCase().includes(q));
    // "recent" is the backend's own order: favorites, then last played.
    if (filter !== "recent" && sort === "name") list = [...list].sort((a, b) => a.name.localeCompare(b.name, "en", { numeric: true }));
    if (filter !== "recent" && sort === "playtime") list = [...list].sort((a, b) => b.playtimeSeconds - a.playtimeSeconds);
    return list;
  }, [games, filter, search, sort]);
  // Only with something to jump back into, and enough games that it isn't just the same card twice.
  const last = useMemo(() => games.filter((g) => g.lastPlayedAt).sort((a, b) => b.lastPlayedAt!.localeCompare(a.lastPlayedAt!))[0], [games]);
  const showLast = filter === "library" && !search.trim() && last && games.length > 1;

  return (
    <div className="relative flex h-full flex-col">
      <header data-tauri-drag-region className="relative flex items-center gap-2.5 px-8 pb-6 pt-10">
        <div data-tauri-drag-region className="mr-auto min-w-0 shrink-0 pr-2">
          <h1 className="text-2xl font-semibold tracking-tight">{TITLES[filter]}</h1>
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
        {shown.length === 0 ? (
          <Empty filter={filter} searching={!!search.trim()} onAdd={() => setAdding(true)} onScan={() => scanLibraries()} scanning={scanning} />
        ) : (
          <>
          {showLast && <ContinuePlaying game={last} />}
          {filter !== "recent" && shown.length > 1 && (
            <div className="mb-3 flex items-center justify-end">
              <Segmented value={sort} onChange={(v) => saveSettings((s) => ({ ...s, library: { ...s.library, sort: v } }))}
                options={[{ value: "recent", label: "Recent" }, { value: "name", label: "A–Z" }, { value: "playtime", label: "Most played" }]} />
            </div>
          )}
          <motion.div layout className="grid grid-cols-[repeat(auto-fill,minmax(176px,1fr))] gap-4">
            <AnimatePresence mode="popLayout">
              {shown.map((g, i) => <GameCard key={g.id} game={g} index={i} />)}
            </AnimatePresence>
          </motion.div>
          </>
        )}
      </div>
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
