import { Stethoscope, TriangleAlert } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { formatDuration, useApp } from "../lib/store";
import { Modal } from "./Modal";
import { Button } from "./ui";

/** Shown when a game exits non-zero or within 10s of launch. */
export function CrashPrompt() {
  const { crash, dismissCrash, openDoctor } = useApp();
  const [log, setLog] = useState<string | null>(null);

  useEffect(() => {
    setLog(null);
    if (crash?.logPath) api.readSessionLog(crash.sessionId).then(setLog).catch(() => setLog(null));
  }, [crash]);

  const tail = log?.trim().split("\n").slice(-8).join("\n");
  const reason = crash
    ? crash.exitCode === null ? "was terminated by the system" : crash.exitCode !== 0 ? `exited with code ${crash.exitCode}` : `closed after ${formatDuration(crash.durationSeconds)}`
    : "";

  return (
    <Modal open={!!crash} onClose={dismissCrash} title="Crash detected">
      {crash && (
        <div className="space-y-4">
          <div className="flex gap-3">
            <div className="grid size-10 shrink-0 place-items-center rounded-xl bg-amber-400/10 text-amber-300 ring-1 ring-amber-400/25"><TriangleAlert size={18} /></div>
            <p className="text-sm leading-relaxed">
              It looks like <span className="font-semibold">{crash.gameName}</span> crashed — it {reason}. Analyze the logs with the AI Crash Doctor?
            </p>
          </div>
          {tail && (
            <pre className="max-h-40 select-text overflow-auto whitespace-pre-wrap break-all rounded-xl bg-black/40 p-3 font-mono text-[11px] leading-relaxed text-slate-400 ring-1 ring-white/5">{tail}</pre>
          )}
          <div className="flex justify-end gap-2 pt-1">
            <Button variant="ghost" onClick={dismissCrash}>Dismiss</Button>
            <Button variant="primary" onClick={() => { const id = crash.sessionId; dismissCrash(); openDoctor(id); }}><Stethoscope size={16} />Analyze with Crash Doctor</Button>
          </div>
        </div>
      )}
    </Modal>
  );
}
