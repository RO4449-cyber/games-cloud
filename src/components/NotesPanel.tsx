import { ChevronLeft, ChevronRight, FolderOpen, ImagePlus, Loader2, Trash2, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, isTauri, pickImages, revealPath } from "../lib/api";
import { fmtDateTime } from "../lib/format";
import { useApp } from "../lib/store";
import type { Game, Gallery, Screenshot } from "../lib/types";
import { Art } from "./Artwork";
import { confirmAction } from "./Confirm";
import { Button } from "./ui";

export function NotesPanel({ game }: { game: Game }) {
  return <div className="space-y-6"><Notes key={game.id} game={game} /><Shots key={`s-${game.id}`} game={game} /></div>;
}

function Notes({ game }: { game: Game }) {
  const toast = useApp((s) => s.toast);
  const [text, setText] = useState<string | null>(null);
  const [saved, setSaved] = useState(true);
  useEffect(() => { api.getNote(game.id).then(setText).catch((e) => toast(String(e), "error")); }, [game.id, toast]);

  // Saved as you type, never on a timer: the first write starts at once and later ones
  // queue behind it, so closing the page or starting the tutorial can't lose or misplace text.
  const queue = useRef<{ next: string | null; busy: boolean }>({ next: null, busy: false });
  const save = async (body: string) => {
    const q = queue.current;
    q.next = body;
    if (q.busy) return;
    q.busy = true;
    setSaved(false);
    try {
      while (q.next !== null) {
        const now = q.next;
        q.next = null;
        await api.setNote(game.id, now);
      }
      setSaved(true);
    } catch (e) {
      toast(`Couldn't save the note: ${e}`, "error");
    } finally {
      q.busy = false;
    }
  };

  return (
    <section>
      <div className="mb-2 flex items-center justify-between px-1">
        <h3 className="text-sm font-medium">Notes</h3>
        {text && <span className="text-xs text-faint" role="status">{saved ? "Saved" : "Saving…"}</span>}
      </div>
      <textarea value={text ?? ""} disabled={text === null} onChange={(e) => { setText(e.target.value); void save(e.target.value); }} maxLength={50_000} aria-label={`Notes for ${game.name}`}
        placeholder="Boss tactics, passwords, where you left off…"
        className="pane block min-h-40 w-full select-text resize-y rounded-xl p-4 text-[13px] leading-relaxed ring-1 ring-line placeholder:text-faint focus:outline-none focus:ring-accent-500/70" />
    </section>
  );
}

function Shots({ game }: { game: Game }) {
  const toast = useApp((s) => s.toast);
  const [shots, setShots] = useState<Screenshot[]>([]);
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  useEffect(() => { api.listScreenshots(game.id).then(setShots).catch((e) => toast(String(e), "error")); }, [game.id, toast]);
  const steam = !!game.steamAppId || (game.source === "steam" && !!game.storeId);

  const add = async (fn: () => Promise<Gallery | null>, none: string) => {
    setBusy(true);
    try {
      const g = await fn();
      if (!g) return;
      setShots(g.shots);
      toast(g.added ? `Added ${g.added} screenshot${g.added === 1 ? "" : "s"}` : none, g.added ? "good" : "info");
    } catch (e) {
      toast(String(e), "error");
      // Some may have been added before the one that failed.
      api.listScreenshots(game.id).then(setShots).catch(() => {});
    } finally {
      setBusy(false);
    }
  };
  const pick = () => add(async () => { const p = await pickImages(); return p.length ? api.addScreenshots(game.id, p) : null; }, "Those are already here");
  const remove = async (s: Screenshot) => {
    if (!(await confirmAction({ title: "Delete this screenshot?", body: "It's removed from Games Cloud. The original file isn't touched.", action: "Delete", danger: true }))) return;
    try {
      await api.deleteScreenshot(s.id);
      const left = shots.filter((x) => x.id !== s.id);
      setShots(left);
      setOpen((o) => (o === null || !left.length ? null : Math.min(o, left.length - 1)));
    } catch (e) { toast(String(e), "error"); }
  };

  return (
    <section>
      <div className="mb-2 flex items-center gap-2 px-1">
        <h3 className="flex-1 text-sm font-medium">Screenshots</h3>
        {steam && <Button size="sm" variant="ghost" disabled={busy} onClick={() => add(() => api.importSteamScreenshots(game.id), "No new Steam screenshots for this game")}>Get from Steam</Button>}
        <Button size="sm" disabled={busy} onClick={pick}>{busy ? <Loader2 size={14} className="animate-spin" /> : <ImagePlus size={14} />}Add</Button>
      </div>
      {shots.length === 0 ? (
        <div className="pane rounded-xl px-5 py-8 text-center text-sm text-muted ring-1 ring-line">No screenshots yet. {steam ? "Add images, or get the ones Steam took." : "Add images from your computer."}</div>
      ) : (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(200px,1fr))] gap-3">
          {shots.map((s, i) => (
            <button key={s.id} onClick={() => setOpen(i)} aria-label={`Open screenshot from ${fmtDateTime(s.takenAt)}`}
              className="group relative aspect-video overflow-hidden rounded-xl bg-surface-2 ring-1 ring-line transition hover:ring-line-strong active:scale-[0.98] focus-visible:ring-accent-500">
              <Art url={s.path} className="size-full object-cover transition-transform duration-500 group-hover:scale-[1.03]" fallback={<span className="text-xs text-muted">Image missing</span>} />
              <div aria-hidden className="glare pointer-events-none absolute inset-0" />
            </button>
          ))}
        </div>
      )}
      {open !== null && shots[open] && (
        <Lightbox shot={shots[open]} count={shots.length} index={open} go={(d) => setOpen((open + d + shots.length) % shots.length)} onClose={() => setOpen(null)} onDelete={() => remove(shots[open])} />
      )}
    </section>
  );
}

function Lightbox({ shot, count, index, go, onClose, onDelete }: { shot: Screenshot; count: number; index: number; go: (d: 1 | -1) => void; onClose: () => void; onDelete: () => void }) {
  const act = useRef({ go, onClose });
  act.current = { go, onClose };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // An open "Delete?" question sits on top and keeps the keyboard.
      if (document.querySelectorAll('[role="dialog"][aria-modal="true"]').length > 1) return;
      if (e.key === "Escape") { e.stopImmediatePropagation(); act.current.onClose(); }
      if (e.key === "ArrowLeft") act.current.go(-1);
      if (e.key === "ArrowRight") act.current.go(1);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  const btn = "frost grid size-9 place-items-center rounded-full text-slate-200 transition hover:text-white active:scale-95";
  return createPortal(
    <div role="dialog" aria-modal="true" aria-label="Screenshot" className="fixed inset-x-0 bottom-0 top-[var(--banner-h,0px)] z-40 flex flex-col bg-black/85 backdrop-blur-md" onClick={onClose}>
      <div className="flex items-center gap-2 px-6 pb-3 pt-10" onClick={(e) => e.stopPropagation()}>
        <span className="flex-1 text-[13px] text-slate-300">{fmtDateTime(shot.takenAt)}{count > 1 && ` · ${index + 1} of ${count}`}</span>
        {isTauri && <button className={btn} aria-label="Show in folder" title="Show in folder" onClick={() => void revealPath(shot.path)}><FolderOpen size={15} /></button>}
        <button className={btn} aria-label="Delete screenshot" title="Delete" onClick={onDelete}><Trash2 size={15} /></button>
        <button autoFocus className={btn} aria-label="Close" onClick={onClose}><X size={16} /></button>
      </div>
      <div className="flex min-h-0 flex-1 items-center gap-4 px-6 pb-8">
        {count > 1 && <button className={btn} aria-label="Previous" onClick={(e) => { e.stopPropagation(); go(-1); }}><ChevronLeft size={18} /></button>}
        <div className="flex h-full min-w-0 flex-1 items-center justify-center"><Art url={shot.path} className="max-h-full max-w-full rounded-lg object-contain" fallback={<span className="text-sm text-slate-400">This image is missing</span>} /></div>
        {count > 1 && <button className={btn} aria-label="Next" onClick={(e) => { e.stopPropagation(); go(1); }}><ChevronRight size={18} /></button>}
      </div>
    </div>,
    document.body,
  );
}
