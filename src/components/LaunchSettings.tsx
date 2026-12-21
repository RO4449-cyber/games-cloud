import { FolderOpen, Minus, Plus, Save } from "lucide-react";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { api, pickPath } from "../lib/api";
import { useApp } from "../lib/store";
import type { Bottle, Game, GameSource, GameUpdate, GraphicsBackend } from "../lib/types";
import { Button, Input, Segmented } from "./ui";

export const BACKENDS: { value: GraphicsBackend | ""; label: string }[] = [
  { value: "", label: "Bottle default" },
  { value: "d3dmetal", label: "D3DMetal" },
  { value: "dxvk", label: "DXVK" },
  { value: "dxmt", label: "DXMT" },
  { value: "wined3d", label: "WineD3D" },
];

function toUpdate(g: Game): GameUpdate {
  return {
    name: g.name, source: g.source, execPath: g.execPath, workingDir: g.workingDir, launchArgs: g.launchArgs, env: g.env,
    bottleId: g.bottleId, graphicsBackend: g.graphicsBackend, steamAppId: g.steamAppId,
  };
}

export function Field({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <label className="block space-y-1.5">
      <span className="text-xs font-medium text-muted">{label}{hint && <span className="ml-1 text-slate-600">{hint}</span>}</span>
      {children}
    </label>
  );
}

export function PathInput({ value, onChange, placeholder, directory }: { value: string; onChange: (v: string) => void; placeholder?: string; directory?: boolean }) {
  return (
    <div className="flex gap-2">
      <Input value={value} onChange={(e) => onChange(e.target.value)} placeholder={placeholder} spellCheck={false} />
      <Button type="button" onClick={async () => { const p = await pickPath({ directory, defaultPath: value || undefined }); if (p) onChange(p); }} aria-label="Browse">
        <FolderOpen size={15} />
      </Button>
    </div>
  );
}

export function LaunchSettings({ game }: { game: Game }) {
  const { updateGame, toast } = useApp();
  const [u, setU] = useState<GameUpdate>(() => toUpdate(game));
  const [envRows, setEnvRows] = useState<[string, string][]>(() => Object.entries(game.env));
  const [bottles, setBottles] = useState<Bottle[]>([]);
  const [saving, setSaving] = useState(false);

  useEffect(() => { setU(toUpdate(game)); setEnvRows(Object.entries(game.env)); }, [game]);
  useEffect(() => { api.listBottles().then(setBottles).catch(() => {}); }, []);

  const env = useMemo(() => Object.fromEntries(envRows.filter(([k]) => k.trim())), [envRows]);
  const dirty = JSON.stringify({ ...u, env }) !== JSON.stringify(toUpdate(game));
  const set = <K extends keyof GameUpdate>(k: K, v: GameUpdate[K]) => setU((x) => ({ ...x, [k]: v }));
  const bottle = bottles.find((b) => b.id === u.bottleId);

  const save = async () => {
    setSaving(true);
    try { await updateGame(game.id, { ...u, env }); toast("Launch settings saved", "good"); }
    catch (e) { toast(String(e), "error"); }
    finally { setSaving(false); }
  };

  return (
    <form className="space-y-5" onSubmit={(e) => { e.preventDefault(); save(); }}>
      <div className="grid grid-cols-2 gap-4">
        <Field label="Name"><Input value={u.name} onChange={(e) => set("name", e.target.value)} /></Field>
        <Field label="Source">
          <div><Segmented value={u.source} onChange={(v: GameSource) => set("source", v)}
            options={[{ value: "local", label: "Local" }, { value: "steam", label: "Steam" }, { value: "gog", label: "GOG" }, { value: "epic", label: "Epic" }, { value: "wine", label: "Wine" }]} /></div>
        </Field>
      </div>

      {u.source === "steam" && (
        <Field label="Steam App ID" hint="— from the store URL, e.g. 413150">
          <Input value={u.steamAppId ?? ""} inputMode="numeric" onChange={(e) => set("steamAppId", e.target.value.replace(/\D/g, "") || null)} placeholder="413150" />
        </Field>
      )}

      {u.source === "wine" && (
        <div className="grid grid-cols-2 gap-4">
          <Field label="Bottle">
            <select value={u.bottleId ?? ""} onChange={(e) => set("bottleId", e.target.value || null)}
              className="h-10 w-full rounded-xl bg-black/30 px-3 text-sm ring-1 ring-white/10 focus:outline-none focus:ring-2 focus:ring-accent-400/60">
              <option value="">Choose a bottle…</option>
              {bottles.map((b) => <option key={b.id} value={b.id}>{b.name} ({b.kind.replace("_", " ")})</option>)}
            </select>
          </Field>
          <Field label="Graphics backend">
            <select value={u.graphicsBackend ?? ""} onChange={(e) => set("graphicsBackend", (e.target.value || null) as GraphicsBackend | null)}
              className="h-10 w-full rounded-xl bg-black/30 px-3 text-sm ring-1 ring-white/10 focus:outline-none focus:ring-2 focus:ring-accent-400/60">
              {BACKENDS.map((b) => <option key={b.value} value={b.value}>{b.label}{!b.value && bottle?.graphicsBackend ? ` (${bottle.graphicsBackend})` : ""}</option>)}
            </select>
          </Field>
          {bottle && !bottle.runner && <p className="col-span-2 -mt-2 text-xs text-amber-300">No Wine runner found for this bottle — launching will fail until {bottle.kind === "crossover" ? "CrossOver" : bottle.kind === "whisky" ? "Whisky" : "Wine"} is installed.</p>}
        </div>
      )}

      <Field label={u.source === "wine" ? "Windows executable" : "Executable"} hint={u.source === "steam" ? "— optional; lets us track playtime" : u.source === "wine" ? "— C:\\… path or a file inside the bottle" : undefined}>
        <PathInput value={u.execPath ?? ""} onChange={(v) => set("execPath", v || null)}
          placeholder={u.source === "wine" ? "C:\\Program Files\\Game\\game.exe" : "/Applications/Game.app or C:\\Games\\game.exe"} />
      </Field>

      <div className="grid grid-cols-2 gap-4">
        <Field label="Working directory" hint="(optional)">
          <PathInput directory value={u.workingDir ?? ""} onChange={(v) => set("workingDir", v || null)} placeholder="Defaults to the executable's folder" />
        </Field>
        <Field label="Launch arguments" hint="(optional)">
          <Input value={u.launchArgs} onChange={(e) => set("launchArgs", e.target.value)} placeholder='-windowed --profile "Main"' spellCheck={false} />
        </Field>
      </div>

      <div className="space-y-2">
        <div className="flex items-center justify-between">
          <span className="text-xs font-medium text-muted">Environment variables</span>
          <Button type="button" size="sm" variant="ghost" onClick={() => setEnvRows([...envRows, ["", ""]])}><Plus size={13} />Add</Button>
        </div>
        {envRows.length === 0 && <p className="text-xs text-slate-600">None. e.g. DXVK_HUD=fps or MTL_HUD_ENABLED=1</p>}
        {envRows.map(([k, v], i) => (
          <div key={i} className="flex gap-2">
            <Input className="w-56 font-mono text-xs" value={k} placeholder="NAME" spellCheck={false}
              onChange={(e) => setEnvRows(envRows.map((r, j) => (j === i ? [e.target.value.replace(/\s/g, ""), r[1]] : r)))} />
            <Input className="font-mono text-xs" value={v} placeholder="value" spellCheck={false}
              onChange={(e) => setEnvRows(envRows.map((r, j) => (j === i ? [r[0], e.target.value] : r)))} />
            <Button type="button" variant="ghost" aria-label="Remove variable" onClick={() => setEnvRows(envRows.filter((_, j) => j !== i))}><Minus size={14} /></Button>
          </div>
        ))}
      </div>

      <div className="flex justify-end gap-2 border-t border-line pt-4">
        <Button type="button" variant="ghost" disabled={!dirty} onClick={() => { setU(toUpdate(game)); setEnvRows(Object.entries(game.env)); }}>Revert</Button>
        <Button type="submit" variant="primary" disabled={!dirty || saving || !u.name.trim()}><Save size={15} />Save</Button>
      </div>
    </form>
  );
}
