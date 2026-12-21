import { AnimatePresence, motion } from "framer-motion";
import { Gamepad2, Plus, Search } from "lucide-react";
import { useMemo, useState } from "react";
import { AddGameDialog } from "../components/AddGameDialog";
import { GameCard } from "../components/GameCard";
import { Button } from "../components/ui";
import { useApp } from "../lib/store";

const TITLES = { library: "Library", favorites: "Favorites", recent: "Recently Played" } as const;

export function Library({ filter }: { filter: keyof typeof TITLES }) {
  const { games, search, setSearch } = useApp();
  const [adding, setAdding] = useState(false);

  const shown = useMemo(() => {
    let list = games;
    if (filter === "favorites") list = list.filter((g) => g.favorite);
    if (filter === "recent") list = list.filter((g) => g.lastPlayedAt).sort((a, b) => b.lastPlayedAt!.localeCompare(a.lastPlayedAt!));
    const q = search.trim().toLowerCase();
    return q ? list.filter((g) => g.name.toLowerCase().includes(q)) : list;
  }, [games, filter, search]);

  return (
    <div className="flex h-full flex-col">
      <header data-tauri-drag-region className="flex items-center gap-4 px-8 pb-6 pt-10">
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
            className="h-10 w-full rounded-xl bg-white/[0.04] pl-9 pr-3 text-sm ring-1 ring-line placeholder:text-slate-500 focus:outline-none focus:ring-2 focus:ring-sky-400/50"
          />
        </div>
        <Button variant="primary" onClick={() => setAdding(true)}><Plus size={16} />Add Game</Button>
      </header>

      <div className="flex-1 overflow-y-auto px-8 pb-10">
        {shown.length === 0 ? (
          <Empty filter={filter} searching={!!search.trim()} onAdd={() => setAdding(true)} />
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

function Empty({ filter, searching, onAdd }: { filter: string; searching: boolean; onAdd: () => void }) {
  const msg = searching ? "No games match your search." : filter === "favorites" ? "Star a game to pin it here." : filter === "recent" ? "Games you play will show up here." : "Your library is empty. Add your first game to start backing up its saves.";
  return (
    <motion.div initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} className="mx-auto mt-24 flex max-w-sm flex-col items-center text-center">
      <div className="mb-5 grid size-16 place-items-center rounded-2xl bg-gradient-to-br from-sky-400/20 to-violet-500/20 ring-1 ring-white/10">
        <Gamepad2 size={28} className="text-sky-300" />
      </div>
      <p className="text-sm leading-relaxed text-muted">{msg}</p>
      {filter === "library" && !searching && <Button variant="primary" className="mt-6" onClick={onAdd}><Plus size={16} />Add Game</Button>}
    </motion.div>
  );
}
