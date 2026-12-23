import clsx from "clsx";
import { Check, FolderPlus, Hash, Plus, X } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { useApp } from "../lib/store";
import type { Collection, Game } from "../lib/types";
import { confirmAction } from "./Confirm";
import { Modal } from "./Modal";
import { Button, Input } from "./ui";

const chip = "inline-flex h-7 items-center gap-1.5 rounded-full px-2.5 text-xs ring-1 transition active:scale-[0.97]";

/** Tags and collections of one game, on its page. */
export function Organize({ game }: { game: Game }) {
  const { organized, organize } = useApp();
  const tags = organized.tags[game.id] ?? [];
  const [text, setText] = useState("");
  const [naming, setNaming] = useState(false);
  const known = [...new Set(Object.values(organized.tags).flat())].filter((t) => !tags.some((x) => x.toLowerCase() === t.toLowerCase()));

  const add = async () => {
    const t = text.trim();
    if (t && (await organize(() => api.setTags(game.id, [...tags, ...t.split(",").map((x) => x.trim()).filter(Boolean)])))) setText("");
  };

  return (
    <div className="flex flex-wrap items-center gap-x-8 gap-y-3">
      <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Tags">
        {tags.map((t) => (
          <span key={t} className={clsx(chip, "bg-white/[0.06] pr-1 text-slate-200 ring-line")}>
            <Hash size={11} className="text-faint" />{t}
            <button aria-label={`Remove tag ${t}`} onClick={() => organize(() => api.setTags(game.id, tags.filter((x) => x !== t)))}
              className="grid size-5 place-items-center rounded-full text-faint hover:bg-white/10 hover:text-fg"><X size={11} /></button>
          </span>
        ))}
        <form onSubmit={(e) => { e.preventDefault(); void add(); }}>
          <Input className="w-32 !h-7 !rounded-full !text-xs" list="known-tags" value={text} onChange={(e) => setText(e.target.value)} onBlur={() => void add()} placeholder="Add a tag" aria-label="Add a tag" maxLength={40} />
          <datalist id="known-tags">{known.map((t) => <option key={t} value={t} />)}</datalist>
        </form>
      </div>
      <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Collections">
        {organized.collections.map((c) => {
          const on = c.gameIds.includes(game.id);
          return (
            <button key={c.id} aria-pressed={on} onClick={() => organize(() => api.setInCollection(c.id, game.id, !on))}
              className={clsx(chip, on ? "bg-accent-500/15 text-accent-300 ring-accent-500/30" : "text-muted ring-line hover:text-fg hover:ring-line-strong")}>
              {on ? <Check size={12} /> : <Plus size={12} />}{c.name}
            </button>
          );
        })}
        <button onClick={() => setNaming(true)} className={clsx(chip, "text-muted ring-line hover:text-fg hover:ring-line-strong")}><FolderPlus size={12} />New collection</button>
      </div>
      <CollectionDialog open={naming} onClose={() => setNaming(false)} collection={null} preset={[game.id]} />
    </div>
  );
}

/** Create a collection, or rename / refill / delete an existing one. */
export function CollectionDialog({ open, onClose, collection, preset = [] }: { open: boolean; onClose: () => void; collection: Collection | null; preset?: string[] }) {
  return (
    <Modal open={open} onClose={onClose} title={collection ? "Edit collection" : "New collection"}>
      <Form key={collection?.id ?? "new"} collection={collection} preset={preset} onClose={onClose} />
    </Modal>
  );
}

function Form({ collection, preset, onClose }: { collection: Collection | null; preset: string[]; onClose: () => void }) {
  const { games, organize, openCollection } = useApp();
  const [name, setName] = useState(collection?.name ?? "");
  const [picked, setPicked] = useState(() => new Set(collection?.gameIds ?? preset));
  const [busy, setBusy] = useState(false);
  const toggle = (id: string) => setPicked((p) => { const n = new Set(p); if (!n.delete(id)) n.add(id); return n; });

  const save = async () => {
    setBusy(true);
    const before = new Set(collection?.gameIds ?? []);
    const ok = await organize(async () => {
      let out = collection ? await api.renameCollection(collection.id, name) : await api.createCollection(name, null);
      const id = collection?.id ?? out.collections.find((c) => c.name.toLowerCase() === name.trim().split(/\s+/).join(" ").toLowerCase())!.id;
      for (const g of games) if (picked.has(g.id) !== before.has(g.id)) out = await api.setInCollection(id, g.id, picked.has(g.id));
      return out;
    });
    setBusy(false);
    if (ok) onClose();
  };
  const remove = async () => {
    if (!collection || !(await confirmAction({ title: `Delete ${collection.name}?`, body: "Only the collection goes away. Its games stay in your library.", action: "Delete", danger: true }))) return;
    if (await organize(() => api.deleteCollection(collection.id))) { openCollection(null); onClose(); }
  };

  return (
    <form onSubmit={(e) => { e.preventDefault(); void save(); }}>
      <Input autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="Cozy evenings" aria-label="Collection name" maxLength={40} />
      <div className="mt-4 max-h-72 space-y-0.5 overflow-y-auto rounded-xl bg-black/20 p-1.5 ring-1 ring-line" role="group" aria-label="Games">
        {games.length === 0 && <p className="px-3 py-6 text-center text-xs text-muted">Your library is empty.</p>}
        {games.map((g) => (
          <label key={g.id} className="flex cursor-pointer items-center gap-3 rounded-lg px-2.5 py-1.5 text-[13px] hover:bg-white/[0.05]">
            <input type="checkbox" checked={picked.has(g.id)} onChange={() => toggle(g.id)} className="size-4 accent-accent-500" />
            <span className="truncate">{g.name}</span>
          </label>
        ))}
      </div>
      <div className="mt-5 flex items-center gap-2">
        {collection && <Button type="button" variant="danger" onClick={remove}>Delete</Button>}
        <div className="flex-1" />
        <Button type="button" variant="ghost" onClick={onClose}>Cancel</Button>
        <Button type="submit" variant="primary" disabled={!name.trim() || busy}>{collection ? "Save" : "Create"}</Button>
      </div>
    </form>
  );
}

/** Ask for one line of text. */
export function NameDialog({ open, onClose, title, body, initial = "", placeholder, action, onSubmit }: {
  open: boolean; onClose: () => void; title: string; body?: string; initial?: string; placeholder?: string; action: string; onSubmit: (name: string) => Promise<boolean>;
}) {
  const [name, setName] = useState(initial);
  const [busy, setBusy] = useState(false);
  useEffect(() => { if (open) setName(initial); }, [open, initial]);
  return (
    <Modal open={open} onClose={onClose} title={title}>
      <form onSubmit={async (e) => { e.preventDefault(); setBusy(true); const ok = await onSubmit(name); setBusy(false); if (ok) onClose(); }}>
        {body && <p className="-mt-2 mb-4 text-[13px] leading-relaxed text-muted">{body}</p>}
        <Input autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder={placeholder} aria-label="Name" maxLength={40} />
        <div className="mt-5 flex justify-end gap-2">
          <Button type="button" variant="ghost" onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="primary" disabled={!name.trim() || busy}>{action}</Button>
        </div>
      </form>
    </Modal>
  );
}
