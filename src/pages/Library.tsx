import { AnimatePresence, motion } from "framer-motion";
import { Gamepad2, Loader2, Plus, ScanSearch, Search } from "lucide-react";
import { useMemo, useState } from "react";
import { AddGameDialog } from "../components/AddGameDialog";
import { GameCard } from "../components/GameCard";
import { Button } from "../components/ui";
import { useApp } from "../lib/store";

const TITLES = { library: "Library", favorites: "Favorites", recent: "Recently Played" } as const;

export function Library({ filter }: { filter: keyof typeof TITLES }) {
  const { games, search, setSearch, scanLibraries, scanning } = useApp();
  const [adding, setAdding] = useState(false);

  const shown = useMemo(() => {
    let list = games;
    if (filter === "favorites") list = list.filter((g) => g.favorite);
    if (filter === "recent") list = list.filter((g) => g.lastPlayedAt).sort((a, b) => b.lastPlayedAt!.localeCompare(a.lastPlayedAt!));
    const q = search.trim().toLowerCase();
    return q ? list.filter((g) => g.name.toLowerCase().includes(q)) : list;
  }, [games, filter, search]);

  return (
    <div className="relative flex h-full flex-col">
      <div className="ambient pointer-events-none absolute inset-x-0 top-0 h-72" />
      <header data-tauri-drag-region className="relative flex items-center gap-4 px-8 pb-6 pt-10">
        <div data-tauri-drag-region className="flex-1">
          <h1 className="text-2xl font-semibold tracking-tight">{TITLES[filter]}</h1>
          <p className="mt-0.5 text-sm text-muted">{shown.length} {shown.length === 1 ? "game" : "games"}</p>
        </div>
        <div className="relative w-64">
          <Search size={15} className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-slate-500" />
          <input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search library"
            className="h-10 w-full rounded-xl bg-white/[0.04] pl-9 pr-3 text-sm ring-1 ring-line placeholder:text-slate-500 focus:outline-none focus:ring-2 focus:ring-accent-400/50"
          />
        </div>
        <Button onClick={() => scanLibraries()} disabled={scanning} title="Find installed Steam, GOG and Epic games">
          {scanning ? <Loader2 size={15} className="animate-spin" /> : <ScanSearch size={15} />}
          {scanning ? "Scanning…" : "Scan Libraries"}
        </Button>
        <Button variant="primary" onClick={() => setAdding(true)}><Plus size={16} />Add Game</Button>
      </header>

      <div className="relative flex-1 overflow-y-auto px-8 pb-10 pt-1">
        {shown.length === 0 ? (
          <Empty filter={filter} searching={!!search.trim()} onAdd={() => setAdding(true)} onScan={() => scanLibraries()} scanning={scanning} />
        ) : (
          <motion.div layout className="grid grid-cols-[repeat(auto-fill,minmax(180px,1fr))] gap-5">
            <AnimatePresence mode="popLayout">
              {shown.map((g, i) => <GameCard key={g.id} game={g} index={i} />)}
            </AnimatePresence>
          </motion.div>
        )}
      </div>
      <AddGameDialog open={adding} onClose={() => setAdding(false)} />
    </div>
  );
}

function Empty({ filter, searching, onAdd, onScan, scanning }: { filter: string; searching: boolean; onAdd: () => void; onScan: () => void; scanning: boolean }) {
  const msg = searching ? "No games match your search." : filter === "favorites" ? "Star a game to pin it here." : filter === "recent" ? "Games you play will show up here." : "Your library is empty. Scan for installed Steam, GOG and Epic games, or add one yourself.";
  return (
    <motion.div initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} className="mx-auto mt-24 flex max-w-sm flex-col items-center text-center">
      <div className="mb-5 grid size-16 place-items-center rounded-2xl bg-gradient-to-br from-accent-400/20 to-accent2-500/20 ring-1 ring-white/10">
        <Gamepad2 size={28} className="text-accent-300" />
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
