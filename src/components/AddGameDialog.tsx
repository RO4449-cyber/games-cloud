import clsx from "clsx";
import { Loader2, Wine } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { useApp } from "../lib/store";
import type { Bottle, DiscoveredApp, GameSource } from "../lib/types";
import { Field, PathInput } from "./LaunchSettings";
import { Modal } from "./Modal";
import { Button, Input, Segmented } from "./ui";

const fileName = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? "";
const guessName = (p: string) => fileName(p).replace(/\.(app|exe|sh|x86_64)$/i, "").replace(/[_-]+/g, " ").trim();

export function AddGameDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { addGame, openGame } = useApp();
  const [name, setName] = useState("");
  const [source, setSource] = useState<GameSource>("local");
  const [execPath, setExecPath] = useState("");
  const [steamAppId, setSteamAppId] = useState("");
  const [bottles, setBottles] = useState<Bottle[]>([]);
  const [bottleId, setBottleId] = useState<string | null>(null);
  const [apps, setApps] = useState<DiscoveredApp[] | null>(null);
  const [scanning, setScanning] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (open) api.listBottles().then((b) => { setBottles(b); setBottleId((cur) => cur ?? b[0]?.id ?? null); }).catch(() => {});
  }, [open]);

  useEffect(() => {
    if (source !== "wine" || !bottleId) { setApps(null); return; }
    setScanning(true);
    api.discoverBottleApps(bottleId).then(setApps).catch(() => setApps([])).finally(() => setScanning(false));
  }, [source, bottleId]);

  const reset = () => { setName(""); setExecPath(""); setSteamAppId(""); setSource("local"); setErr(null); };

  const submit = async () => {
    setBusy(true);
    setErr(null);
    try {
      const g = await addGame({
        name, source, execPath: execPath.trim() || null, steamAppId: steamAppId || null, bottleId: source === "wine" ? bottleId : null,
      });
      reset();
      onClose();
      openGame(g.id);
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal open={open} onClose={onClose} title="Add a game" wide={source === "wine"}>
      <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); submit(); }}>
        <Field label="Source">
          <div><Segmented value={source} onChange={setSource} options={[
            { value: "local", label: "Local" }, { value: "steam", label: "Steam" }, { value: "gog", label: "GOG" }, { value: "wine", label: "Wine bottle" },
          ]} /></div>
        </Field>

        {source === "wine" && (
          <div className="space-y-3">
            {bottles.length === 0 ? (
              <p className="rounded-xl bg-accent2-500/10 px-4 py-3 text-xs text-accent2-200 ring-1 ring-accent2-400/20">No bottles yet. Scan in Settings → Wine &amp; Paths, or add a custom prefix there.</p>
            ) : (
              <div className="flex flex-wrap gap-2">
                {bottles.map((b) => (
                  <button type="button" key={b.id} onClick={() => setBottleId(b.id)}
                    className={clsx("flex items-center gap-2 rounded-xl px-3 py-2 text-xs ring-1 transition", bottleId === b.id ? "bg-accent2-500/15 text-accent2-100 ring-accent2-400/50" : "bg-white/[0.03] text-muted ring-white/10 hover:text-slate-200")}>
                    <Wine size={13} />{b.name}<span className="text-slate-500">{b.kind.replace("_", " ")}</span>
                  </button>
                ))}
              </div>
            )}
            {bottleId && (
              <div className="max-h-48 overflow-y-auto rounded-xl bg-black/20 ring-1 ring-white/[0.06]">
                {scanning && <div className="flex items-center gap-2 px-4 py-3 text-xs text-muted"><Loader2 size={13} className="animate-spin" />Looking for installed games…</div>}
                {!scanning && apps?.length === 0 && <div className="px-4 py-3 text-xs text-muted">No games found in this bottle. Enter the executable below.</div>}
                {!scanning && apps?.map((a) => (
                  <button type="button" key={a.exePath} onClick={() => { setName(a.name); setExecPath(a.windowsPath || a.exePath); }}
                    className={clsx("flex w-full items-center gap-3 px-4 py-2 text-left text-sm hover:bg-white/[0.05]", execPath === (a.windowsPath || a.exePath) && "bg-accent-400/[0.08]")}>
                    <span className="font-medium">{a.name}</span>
                    <span className="min-w-0 flex-1 truncate text-right font-mono text-[11px] text-slate-500" title={a.windowsPath}>{a.windowsPath}</span>
                  </button>
                ))}
              </div>
            )}
          </div>
        )}

        <Field label="Name">
          <Input autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="Stardew Valley" />
        </Field>

        {source === "steam" && (
          <Field label="Steam App ID" hint="— the number in the game's store URL">
            <Input value={steamAppId} inputMode="numeric" onChange={(e) => setSteamAppId(e.target.value.replace(/\D/g, ""))} placeholder="413150" />
          </Field>
        )}

        <Field label={source === "wine" ? "Windows executable" : "Executable or .app"} hint={source === "steam" ? "(optional — enables playtime tracking)" : source === "wine" ? undefined : "(you can set this later)"}>
          <PathInput value={execPath} onChange={(v) => { setExecPath(v); if (!name.trim()) setName(guessName(v)); }}
            placeholder={source === "wine" ? "C:\\Program Files\\Game\\game.exe" : "/Applications/Game.app or C:\\Games\\game.exe"} />
        </Field>

        {err && <p className="text-xs text-rose-300">{err}</p>}
        <div className="flex justify-end gap-2 pt-2">
          <Button type="button" variant="ghost" onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="primary" disabled={!name.trim() || busy || (source === "wine" && !bottleId)}>Add to Library</Button>
        </div>
      </form>
    </Modal>
  );
}
