import { BadgeCheck, Loader2, Search } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { useApp } from "../lib/store";
import type { Game, SgdbGame } from "../lib/types";
import { Modal } from "./Modal";
import { Button, Input } from "./ui";

/** Search SteamGridDB (with a key) or Steam (without) and apply a match's cover, hero and logo to a game. */
export function ArtworkPicker({ game, open, onClose }: { game: Game; open: boolean; onClose: () => void }) {
  const { replaceGame, toast } = useApp();
  const [term, setTerm] = useState(game.name);
  const [results, setResults] = useState<SgdbGame[] | null>(null);
  const [busy, setBusy] = useState<number | "search" | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const search = async (q = term) => {
    setBusy("search");
    setErr(null);
    try { setResults(await api.sgdbSearch(q)); } catch (e) { setErr(String(e)); setResults(null); } finally { setBusy(null); }
  };

  useEffect(() => {
    if (open) { setTerm(game.name); search(game.name); }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const apply = async (hit: SgdbGame) => {
    setBusy(hit.id);
    try {
      replaceGame(await api.sgdbApply(game.id, hit));
      toast(`Artwork updated from “${hit.name}”`, "good");
      onClose();
    } catch (e) { setErr(String(e)); } finally { setBusy(null); }
  };

  return (
    <Modal open={open} onClose={onClose} title="Find artwork">
      <form className="mb-4 flex gap-2" onSubmit={(e) => { e.preventDefault(); search(); }}>
        <Input value={term} onChange={(e) => setTerm(e.target.value)} placeholder="Game title" autoFocus />
        <Button type="submit" disabled={busy === "search" || !term.trim()}>
          {busy === "search" ? <Loader2 size={15} className="animate-spin" /> : <Search size={15} />}
        </Button>
      </form>
      {err && <p className="mb-3 text-xs text-rose-300">{err}</p>}
      <div className="max-h-72 space-y-1 overflow-y-auto">
        {results?.length === 0 && <p className="py-6 text-center text-xs text-muted">No matches. Try a shorter title.</p>}
        {results?.map((r) => (
          <button key={r.id} onClick={() => apply(r)} disabled={busy !== null}
            className="flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-left text-sm hover:bg-white/[0.06] disabled:opacity-50">
            <span className="flex-1 truncate">{r.name}</span>
            {r.verified && <BadgeCheck size={14} className="text-accent-300" aria-label="Verified" />}
            {r.releaseYear && <span className="text-xs tabular-nums text-muted">{r.releaseYear}</span>}
            {busy === r.id && <Loader2 size={14} className="animate-spin" />}
          </button>
        ))}
      </div>
      <p className="mt-4 text-[11px] text-slate-500">{results?.[0]?.source === "steam" ? "Artwork from Steam’s store. For more choice, add a free SteamGridDB key in Settings → UI & Controller." : "Artwork from SteamGridDB. The first matching cover, hero and logo are used."}</p>
    </Modal>
  );
}
