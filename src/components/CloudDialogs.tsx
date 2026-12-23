import { fmtDateTime } from "../lib/format";
import { motion } from "framer-motion";
import { Clock, Cloud, HardDrive, KeyRound, Laptop, Link2, Loader2, LogIn, Monitor, Timer } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import { formatBytes, formatPlaytime, timeAgo, useApp } from "../lib/store";
import type { Attention, GoogleStatus, Resolution, Side } from "../lib/types";
import { Modal } from "./Modal";
import { Button, Input, Pill } from "./ui";

/** Local-time label for a UTC timestamp from the backend. */
export const localTime = (iso: string | null) =>
  iso ? fmtDateTime(iso) : "Unknown";

// ------------------------------------------------------------------ Google sign-in

/** Sign-in button: opens the animated sign-in sheet, which drives the browser OAuth flow. */
export function GoogleSignInButton({ folderAccess = false, label, onDone, size = "md", variant = "primary" }: {
  folderAccess?: boolean; label?: string; onDone?: (s: GoogleStatus) => void; size?: "sm" | "md" | "lg"; variant?: "primary" | "secondary";
}) {
  const startSignIn = useApp((s) => s.startSignIn);
  const busy = useApp((s) => !!s.signIn);
  return (
    <Button size={size} variant={variant} disabled={busy} onClick={() => startSignIn({ folderAccess, onDone })}>
      <LogIn size={size === "sm" ? 13 : 15} />{label ?? "Sign in with Google"}
    </Button>
  );
}

export function useGoogleStatus() {
  const [st, setSt] = useState<GoogleStatus | null>(null);
  const refresh = () => api.googleStatus().then(setSt).catch(() => {});
  // Signing in can happen elsewhere too (the sidebar), so follow the account in settings.
  const account = useApp((s) => s.settings?.googleEmail);
  useEffect(() => { refresh(); }, [account]);
  return [st, refresh, setSt] as const;
}

// ------------------------------------------------------------------ attention / conflict modal

/** The modal for a game that needs the user: a conflict, a missing mapping or a Vault Key. */
export function AttentionModal() {
  const { attentionGameId, openAttention, games, toast, refreshGames, openSettings } = useApp();
  const game = games.find((g) => g.id === attentionGameId);
  const [att, setAtt] = useState<Attention | null>(null);
  const [busy, setBusy] = useState<Resolution | "key" | null>(null);
  const [key, setKey] = useState("");

  useEffect(() => {
    setAtt(null);
    setKey("");
    if (attentionGameId) api.cloudAttention(attentionGameId).then(setAtt).catch(() => setAtt(null));
  }, [attentionGameId]);

  const close = () => openAttention(null);
  const resolve = async (choice: Resolution) => {
    if (!game) return;
    setBusy(choice);
    try {
      const r = await api.resolveConflict(game.id, choice);
      toast(choice === "use_cloud" ? `${game.name}: using ${att?.cloud?.deviceName ?? "the cloud"}'s save — yours is kept as a safety snapshot` : `${game.name}: kept this device's save${r.action === "queued" ? " (queued for upload)" : " and uploaded it"}`, "good");
      await refreshGames();
      close();
    } catch (e) {
      toast(String(e), "error");
    } finally {
      setBusy(null);
    }
  };
  const importKey = async () => {
    setBusy("key");
    try {
      const st = await api.vaultImport(key, true);
      toast(`Vault Key ${st.fingerprint} imported — syncing`, "good");
      close();
      void useApp.getState().syncNow();
    } catch (e) {
      toast(String(e), "error");
    } finally {
      setBusy(null);
    }
  };

  const title = att?.kind === "needs_key" ? "Encrypted saves" : att?.kind === "needs_mapping" ? "Map save folders" : "Which save do you want to keep?";
  return (
    <Modal wide={att?.kind === "conflict"} open={!!attentionGameId} onClose={close} title={title}>
      {!att ? (
        <div className="flex items-center gap-2 py-6 text-sm text-muted">
          {game?.syncStatus === "conflict" || game?.syncStatus === "error" ? <><Loader2 size={14} className="animate-spin" />Loading…</> : "Nothing needs your attention for this game."}
        </div>
      ) : att.kind === "conflict" ? (
        <>
          <p className="mb-5 text-sm leading-relaxed text-muted">
            <span className="font-medium text-fg">{game?.name}</span> — {att.message}. The save you don't pick isn't lost: it stays in the Save Timeline.
          </p>
          <div className="grid grid-cols-2 gap-4">
            <SideCard side={att.local} title="This device" icon={<Laptop size={16} />} other={att.cloud}
              action={<Button variant="secondary" className="w-full" disabled={!!busy} onClick={() => resolve("keep_local")}>
                {busy === "keep_local" ? <Loader2 size={15} className="animate-spin" /> : <HardDrive size={15} />}Keep this device's
              </Button>} />
            <SideCard side={att.cloud} title="Cloud" icon={<Cloud size={16} />} other={att.local}
              action={<Button variant="primary" className="w-full" disabled={!!busy} onClick={() => resolve("use_cloud")}>
                {busy === "use_cloud" ? <Loader2 size={15} className="animate-spin" /> : <Cloud size={15} />}Use {att.cloud?.deviceName ?? "cloud"}'s
              </Button>} />
          </div>
          <p className="mt-4 text-center text-[11px] text-slate-500">Times are shown in your local time zone.</p>
        </>
      ) : att.kind === "needs_key" ? (
        <div className="space-y-4">
          <p className="text-sm leading-relaxed text-muted">{att.message}.</p>
          <div className="flex items-center gap-2 rounded-xl bg-white/[0.04] px-4 py-3 text-xs ring-1 ring-line">
            <KeyRound size={14} className="text-accent2-300" />Needed key fingerprint
            <span className="ml-auto font-mono text-fg">{att.keyFingerprint ?? "?"}</span>
          </div>
          <p className="text-xs text-muted">On the other device: Settings → Backups &amp; Security → Export Vault Key, then paste it here.</p>
          <Input value={key} onChange={(e) => setKey(e.target.value)} placeholder="GCVK1:…" className="font-mono text-xs" autoFocus />
          <div className="flex justify-end gap-2">
            <Button variant="ghost" onClick={close}>Later</Button>
            <Button variant="primary" disabled={!key.trim() || busy === "key"} onClick={importKey}>
              {busy === "key" ? <Loader2 size={15} className="animate-spin" /> : <KeyRound size={15} />}Import key &amp; sync
            </Button>
          </div>
        </div>
      ) : (
        <div className="space-y-4">
          <p className="text-sm leading-relaxed text-muted">{att.message}.</p>
          {att.cloud && <SideCard side={att.cloud} title="Newer in the cloud" icon={<Cloud size={16} />} />}
          <div className="flex justify-end gap-2">
            <Button variant="ghost" onClick={close}>Later</Button>
            <Button variant="primary" onClick={() => { close(); openSettings("pairs"); }}>
              <Link2 size={15} />Open Sync Pairs
            </Button>
          </div>
        </div>
      )}
    </Modal>
  );
}

function SideCard({ side, title, icon, other, action }: { side: Side | null; title: string; icon: ReactNode; other?: Side | null; action?: ReactNode }) {
  if (!side) return null;
  const newer = !!other?.modifiedAt && !!side.modifiedAt && side.modifiedAt > other.modifiedAt;
  const more = !!other && side.playtimeSeconds > other.playtimeSeconds;
  return (
    <motion.div initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} className="flex flex-col gap-4 rounded-2xl bg-white/[0.03] p-4 ring-1 ring-line">
      <div className="flex items-center gap-2 text-sm font-medium">
        <span className="grid size-8 place-items-center rounded-lg bg-white/[0.06] text-accent-300">{icon}</span>
        <div className="min-w-0">
          <div>{title}</div>
          <div className="flex items-center gap-1 truncate text-xs font-normal text-muted"><Monitor size={11} />{side.deviceName}</div>
        </div>
      </div>
      <dl className="space-y-2 text-xs">
        <Fact label="Last changed" value={localTime(side.modifiedAt)} sub={timeAgo(side.modifiedAt)} badge={newer && <Pill tone="info">Newer</Pill>} icon={<Clock size={12} />} />
        <Fact label="Playtime" value={formatPlaytime(side.playtimeSeconds)} badge={more && <Pill tone="info">More</Pill>} icon={<Timer size={12} />} />
        <Fact label="Size" value={formatBytes(side.sizeBytes)} icon={<HardDrive size={12} />} />
      </dl>
      {action && <div className="mt-auto">{action}</div>}
    </motion.div>
  );
}

function Fact({ label, value, sub, badge, icon }: { label: string; value: string; sub?: string; badge?: ReactNode; icon: ReactNode }) {
  return (
    <div className="flex items-start gap-2">
      <span className="mt-0.5 text-slate-500">{icon}</span>
      <dt className="whitespace-nowrap text-muted">{label}</dt>
      <dd className="ml-auto flex flex-col items-end text-right tabular-nums">
        <span className="flex items-center gap-1.5 whitespace-nowrap text-fg">{badge}{value}</span>
        {sub && <span className="text-[11px] text-slate-500">{sub}</span>}
      </dd>
    </div>
  );
}
