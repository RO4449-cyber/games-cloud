import clsx from "clsx";
import { motion } from "framer-motion";
import { Bot, ChevronRight, CircleCheck, Cloud, HardDrive, Settings2, Stethoscope, TriangleAlert } from "lucide-react";
import { useEffect, useState } from "react";
import { Art, fallbackBackground } from "../components/Artwork";
import { DoctorDrawer } from "../components/DoctorDrawer";
import { Button, Pill, Segmented } from "../components/ui";
import { api } from "../lib/api";
import { formatDuration, timeAgo, useApp } from "../lib/store";
import type { AiProvider, CrashSession } from "../lib/types";

export const PROVIDER_LABEL: Record<AiProvider, string> = { none: "Off", openai: "OpenAI", anthropic: "Claude", gemini: "Gemini", ollama: "Ollama" };

export function CrashDoctor() {
  const { settings, games, doctorSessionId, openDoctor, openSettings, backupTick } = useApp();
  const [sessions, setSessions] = useState<CrashSession[] | null>(null);
  const [filter, setFilter] = useState<"crashes" | "all">("crashes");

  useEffect(() => {
    api.crashSessions().then(setSessions).catch(() => setSessions([]));
  }, [backupTick, games.length]);

  const provider = settings?.ai.provider ?? "none";
  const shown = (sessions ?? []).filter((s) => filter === "all" || s.crashed || (s.exitCode !== null && s.exitCode !== 0));
  const crashCount = (sessions ?? []).filter((s) => s.crashed).length;
  const open = sessions?.find((s) => s.id === doctorSessionId) ?? null;

  return (
    <div className="flex h-full flex-col">
      <header data-tauri-drag-region className="flex items-end gap-4 px-8 pb-6 pt-10">
        <div className="flex-1">
          <h1 className="text-2xl font-semibold tracking-tight">Crash Doctor</h1>
          <p className="mt-0.5 text-sm text-muted">
            {sessions ? `${crashCount} crash${crashCount === 1 ? "" : "es"} in your last ${sessions.length} sessions` : "Loading…"}
          </p>
        </div>
        <button onClick={() => openSettings("ai")} className="flex items-center gap-2 rounded-xl bg-white/[0.04] px-3 py-2 text-xs ring-1 ring-line hover:bg-white/[0.08]">
          {provider === "none" ? <Bot size={14} className="text-muted" /> : provider === "ollama" ? <HardDrive size={14} className="text-emerald-300" /> : <Cloud size={14} className="text-accent-300" />}
          <span>{provider === "none" ? "No AI provider" : `${PROVIDER_LABEL[provider]}${provider === "ollama" ? " · on this device" : " · redacted"}`}</span>
          <Settings2 size={13} className="text-muted" />
        </button>
      </header>

      <div className="flex-1 overflow-y-auto px-8 pb-10">
        {provider === "none" && (
          <motion.div initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} className="mb-5 flex items-center gap-4 rounded-2xl bg-accent-400/[0.07] p-4 ring-1 ring-accent-400/20">
            <div className="grid size-10 shrink-0 place-items-center rounded-xl bg-accent-400/10 text-accent-300"><Bot size={18} /></div>
            <p className="flex-1 text-sm leading-relaxed text-slate-300">
              Pick an AI provider to get diagnoses and one-click fixes. Use your own OpenAI, Claude or Gemini key, or run fully offline with Ollama.
              You can still review logs and export a Support Bundle without one.
            </p>
            <Button variant="primary" size="sm" onClick={() => openSettings("ai")}>Set up AI</Button>
          </motion.div>
        )}

        <div className="mb-4 flex items-center justify-between">
          <Segmented value={filter} onChange={setFilter} options={[{ value: "crashes", label: "Crashes" }, { value: "all", label: "All sessions" }]} />
        </div>

        {sessions && shown.length === 0 && (
          <div className="mx-auto mt-16 flex max-w-sm flex-col items-center text-center">
            <div className="mb-4 grid size-14 place-items-center rounded-2xl bg-emerald-400/10 text-emerald-300 ring-1 ring-emerald-400/20"><CircleCheck size={24} /></div>
            <p className="font-medium">{filter === "crashes" ? "No crashes recorded" : "No sessions yet"}</p>
            <p className="mt-1 text-sm text-muted">
              {filter === "crashes" ? "When a game exits with an error or closes within seconds of launching, it shows up here." : "Play a game from your library and its sessions appear here."}
            </p>
          </div>
        )}

        <div className="space-y-2">
          {shown.map((s, i) => {
            const g = games.find((x) => x.id === s.gameId);
            const bad = s.crashed || (s.exitCode !== null && s.exitCode !== 0);
            return (
              <motion.button
                key={s.id}
                data-tour={i === 0 ? "crash-row" : undefined}
                initial={{ opacity: 0, y: 6 }}
                animate={{ opacity: 1, y: 0 }}
                transition={{ delay: Math.min(i, 10) * 0.025 }}
                onClick={() => openDoctor(s.id)}
                className={clsx(
                  "flex w-full items-center gap-4 rounded-2xl pane p-3 text-left ring-1 ring-line transition-colors hover:bg-white/[0.05]",
                  doctorSessionId === s.id && "ring-accent-400/40",
                )}
              >
                <div className="h-14 w-10 shrink-0 overflow-hidden rounded-lg bg-white/5">{g && <Art url={g.coverUrl} className="size-full object-cover" fallback={<div className="size-full" style={{ background: fallbackBackground(g.name) }} />} />}</div>
                <div className="min-w-0 flex-1">
                  <p className="truncate font-medium">{s.gameName}</p>
                  <p className="mt-0.5 text-xs text-muted">
                    {timeAgo(s.endedAt ?? s.startedAt)}
                    {s.durationSeconds !== null && ` · ran ${formatDuration(s.durationSeconds)}`}
                    {!s.hasLog && " · no output captured"}
                  </p>
                </div>
                {bad ? (
                  <Pill tone="bad"><TriangleAlert size={11} />{s.exitCode === null ? "Terminated" : s.exitCode !== 0 ? `Exit ${s.exitCode}` : "Quick exit"}</Pill>
                ) : (
                  <Pill tone="good">Clean exit</Pill>
                )}
                <ChevronRight size={16} className="text-muted" />
              </motion.button>
            );
          })}
        </div>

        {sessions && sessions.length > 0 && (
          <p className="mt-6 flex items-center gap-2 text-xs text-muted">
            <Stethoscope size={13} />Logs, crash reports and small config files are read on this device. Nothing is sent until you press Analyze.
          </p>
        )}
      </div>

      <DoctorDrawer session={open} onClose={() => openDoctor(null)} />
    </div>
  );
}
