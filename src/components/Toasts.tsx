import clsx from "clsx";
import { AnimatePresence, motion } from "framer-motion";
import { AlertTriangle, Archive, CheckCircle2, Cloud, CloudOff, Info, Link2, ShieldAlert, ShieldCheck, Timer, X } from "lucide-react";
import { formatBytes, formatDuration, useApp } from "../lib/store";
import type { SessionSummary } from "../lib/types";

export function Toasts() {
  const { toasts, dropToast } = useApp();
  return (
    <div className="pointer-events-none fixed bottom-5 right-5 z-[75] flex w-80 flex-col gap-2">
      <AnimatePresence>
        {toasts.map((t) => (
          <motion.div key={t.id} layout initial={{ opacity: 0, y: 16, scale: 0.96 }} animate={{ opacity: 1, y: 0, scale: 1 }} exit={{ opacity: 0, x: 40 }}
            role={t.tone === "error" ? "alert" : "status"}
            className="glass pointer-events-auto flex items-start gap-3 rounded-2xl px-4 py-3 text-sm shadow-2xl">
            <span className={clsx("mt-0.5", t.tone === "error" ? "text-rose-300" : t.tone === "good" ? "text-emerald-300" : "text-accent-300")}>
              {t.tone === "error" ? <AlertTriangle size={16} /> : t.tone === "good" ? <CheckCircle2 size={16} /> : <Info size={16} />}
            </span>
            {t.summary ? <Summary s={t.summary} /> : (
              <div className="min-w-0 flex-1 leading-snug">{t.text}
                {t.action && <button onClick={() => { dropToast(t.id); t.action!.run(); }} className="mt-1.5 block text-[13px] font-medium text-accent-300 hover:text-accent-200">{t.action.label}</button>}
              </div>
            )}
            <button onClick={() => dropToast(t.id)} aria-label="Dismiss" className="text-muted hover:text-fg"><X size={14} /></button>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}

/** Post-session summary: playtime, backup size, integrity and where it syncs. */
function Summary({ s }: { s: SessionSummary }) {
  const b = s.backup;
  const snap = b?.status === "created" ? b.snapshot : null;
  return (
    <div className="min-w-0 flex-1">
      <p className="truncate font-medium leading-snug">{s.gameName}</p>
      <ul className="mt-1.5 space-y-1 text-[12px] text-slate-300">
        <Fact icon={<Timer size={12} />}>Played {formatDuration(s.durationSeconds)}</Fact>
        {s.backupError ? (
          <Fact icon={<ShieldAlert size={12} />} tone="bad">Backup failed — {s.backupError}</Fact>
        ) : snap ? (
          <>
            <Fact icon={<Archive size={12} />}>Saves {formatBytes(snap.sizeBytes)} → {formatBytes(snap.archiveBytes)} compressed</Fact>
            <Fact icon={b?.status === "created" && b.verified ? <ShieldCheck size={12} /> : <ShieldAlert size={12} />} tone={b?.status === "created" && b.verified ? "good" : "warn"}>
              {b?.status === "created" && b.verified ? "SHA-256 verified" : "SHA-256 not checked"}
            </Fact>
            <Fact icon={snap.cloud === "local" ? <CloudOff size={12} /> : <Cloud size={12} />} tone={snap.cloud === "queued" ? "warn" : undefined}>
              {snap.cloud === "uploaded" ? "Uploaded to the cloud" : snap.cloud === "queued" ? "Queued for upload" : "Stored on this device"}
            </Fact>
          </>
        ) : b?.status === "unchanged" ? (
          <Fact icon={<Archive size={12} />}>Saves unchanged — nothing new to back up</Fact>
        ) : b?.status === "blocked" ? (
          <Fact icon={<ShieldAlert size={12} />} tone="warn">Backup paused — review it in the Saves tab</Fact>
        ) : (
          <Fact icon={<Archive size={12} />}>No save locations set up</Fact>
        )}
        <Fact icon={<Link2 size={12} />} tone={s.pairedDevices.length ? "good" : undefined}>
          {s.pairedDevices.length ? `Sync Pair: ${s.pairedDevices.join(", ")}` : "Not shared in a Sync Pair"}
        </Fact>
      </ul>
    </div>
  );
}

function Fact({ icon, children, tone }: { icon: React.ReactNode; children: React.ReactNode; tone?: "good" | "warn" | "bad" }) {
  return (
    <li className="flex items-start gap-1.5">
      <span className={clsx("mt-[3px] shrink-0", tone === "good" ? "text-emerald-300" : tone === "warn" ? "text-amber-300" : tone === "bad" ? "text-rose-300" : "text-muted")}>{icon}</span>
      <span className="min-w-0 break-words">{children}</span>
    </li>
  );
}
