import clsx from "clsx";
import { GitBranch, Loader2, Pencil, Plus, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { timeAgo, useApp } from "../lib/store";
import type { Branch, Game } from "../lib/types";
import { confirmAction } from "./Confirm";
import { NameDialog } from "./Organize";
import { Button, Card, Pill } from "./ui";

/** Save branches: several named playthroughs, one in the save folder at a time. */
export function Playthroughs({ game, hasPaths, onChanged }: { game: Game; hasPaths: boolean; onChanged: () => void }) {
  const toast = useApp((s) => s.toast);
  const tick = useApp((s) => s.backupTick);
  const running = useApp((s) => !!s.running[game.id]);
  const [all, setAll] = useState<Branch[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [naming, setNaming] = useState<Branch | "new" | null>(null);
  // Keeps the dialog's text while it animates out.
  const [last, setLast] = useState<Branch | "new">("new");
  const ask = (b: Branch | "new") => { setLast(b); setNaming(b); };

  useEffect(() => { api.listBranches(game.id).then(setAll).catch((e) => toast(String(e), "error")); }, [game.id, tick, toast]);

  const run = async (id: string, fn: () => Promise<Branch[]>, done?: string) => {
    setBusy(id);
    try {
      setAll(await fn());
      if (done) toast(done, "good");
      onChanged();
      return true;
    } catch (e) {
      toast(String(e), "error");
      return false;
    } finally {
      setBusy(null);
    }
  };
  const switchTo = async (b: Branch) => {
    const cur = all.find((x) => x.active);
    if (await confirmAction({ title: `Switch to ${b.name}?`, body: `Your current saves are backed up${cur ? ` as ${cur.name}` : ""} first, then the saves from ${b.name} take their place.`, action: "Switch" }))
      await run(b.id, () => api.switchBranch(game.id, b.id), `Switched to ${b.name}`);
  };
  const remove = async (b: Branch) => {
    if (await confirmAction({ title: `Delete the playthrough ${b.name}?`, body: "Its last backup stays in the timeline, so you can still restore it.", action: "Delete", danger: true }))
      await run(b.id, () => api.deleteBranch(b.id));
  };

  return (
    <Card>
      <div className="flex items-center gap-3 px-5 py-4">
        <div className="flex-1">
          <div className="text-sm font-medium">Playthroughs</div>
          <div className="text-xs text-muted">{all.length ? "Switching backs up the saves you have now, then brings back the other ones." : "Keep separate runs of this game and switch between them. Nothing gets overwritten."}</div>
        </div>
        <Button size="sm" onClick={() => ask("new")} disabled={!hasPaths || running || !!busy} title={running ? "Quit the game first" : undefined}>
          {busy === "new" ? <Loader2 size={14} className="animate-spin" /> : <Plus size={14} />}New playthrough
        </Button>
      </div>
      {all.map((b) => (
        <div key={b.id} className="flex items-center gap-3 px-5 py-2.5">
          <GitBranch size={15} className={clsx(b.active ? "text-accent-400" : "text-faint")} />
          <span className="min-w-0 truncate text-sm">{b.name}</span>
          {b.active ? <Pill tone="info">Current</Pill> : <span className="text-xs text-muted">Saved {timeAgo(b.updatedAt).toLowerCase()}</span>}
          <div className="flex-1" />
          <Button size="sm" variant="ghost" aria-label={`Rename ${b.name}`} onClick={() => ask(b)}><Pencil size={13} /></Button>
          {(!b.active || all.length === 1) && <Button size="sm" variant="ghost" aria-label={`Delete ${b.name}`} onClick={() => remove(b)}><Trash2 size={13} /></Button>}
          {!b.active && (
            <Button size="sm" onClick={() => switchTo(b)} disabled={running || !!busy} title={running ? "Quit the game first" : undefined}>
              {busy === b.id && <Loader2 size={13} className="animate-spin" />}Switch
            </Button>
          )}
        </div>
      ))}
      <NameDialog open={!!naming} onClose={() => setNaming(null)} initial={last === "new" ? "" : last.name} placeholder="Evil run"
        title={last === "new" ? "New playthrough" : "Rename playthrough"} action={last === "new" ? "Create" : "Save"}
        body={last === "new" ? `It starts as a copy of your current saves, which are kept as ${all.find((b) => b.active)?.name ?? "Main"}. To begin from scratch, start a new game inside ${game.name}.` : undefined}
        onSubmit={(name) => (last === "new" ? run("new", () => api.createBranch(game.id, name), `Started ${name.trim()}`) : run(last.id, () => api.renameBranch(last.id, name)))} />
    </Card>
  );
}
