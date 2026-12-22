import clsx from "clsx";
import { AnimatePresence, motion } from "framer-motion";
import {
  AlertOctagon, ArrowRight, Check, ClipboardList, Cloud, Cpu, Eye, EyeOff, FileArchive, FileCog, FileText, FileWarning, HardDrive, History,
  KeyRound, Loader2, MonitorCog, RotateCcw, ScrollText, ShieldAlert, ShieldCheck, Sparkles, SquareTerminal, Stethoscope, Undo2, Wrench, X,
} from "lucide-react";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { api, pickSavePath } from "../lib/api";
import { formatBytes, formatDuration, useApp } from "../lib/store";
import type { AnalysisView, BundlePreview, ContextFile, ContextView, CrashSession, Fix, FixKind, FixPreview, FixResult, Level, RedactionReport } from "../lib/types";
import { PROVIDER_LABEL } from "../pages/CrashDoctor";
import { localTime } from "./CloudDialogs";
import { Modal } from "./Modal";
import { Button, Pill } from "./ui";

const REDACTION_LABEL: Record<string, [string, string]> = {
  paths: ["home path", "home paths"], usernames: ["account name", "account names"], emails: ["e-mail address", "e-mail addresses"], tokens: ["token", "tokens"],
  apiKeys: ["API key", "API keys"], cookies: ["cookie", "cookies"], secrets: ["secret", "secrets"], accountIds: ["account ID", "account IDs"],
};

export function redactionSummary(r: RedactionReport): string {
  const parts = Object.entries(r.counts).filter(([, n]) => n > 0).map(([k, n]) => `${n} ${REDACTION_LABEL[k]?.[n === 1 ? 0 : 1] ?? k}`);
  return parts.length ? parts.join(" · ") : "nothing sensitive found";
}
const total = (r: RedactionReport) => Object.values(r.counts).reduce((a, b) => a + b, 0);

const FILE_ICON: Record<ContextFile["kind"], ReactNode> = {
  session_log: <SquareTerminal size={14} />, crash_report: <FileWarning size={14} />, wine_log: <ScrollText size={14} />, config: <FileCog size={14} />,
};
const FILE_KIND: Record<ContextFile["kind"], string> = { session_log: "Game output", crash_report: "Crash report", wine_log: "Runner log", config: "Config" };

const FIX_ICON: Record<FixKind, ReactNode> = {
  config_edit: <FileCog size={15} />, launch_args: <SquareTerminal size={15} />, env_var: <KeyRound size={15} />, graphics_backend: <MonitorCog size={15} />,
  restore_snapshot: <History size={15} />, manual: <ClipboardList size={15} />,
};
const LEVEL_TONE: Record<Level, "good" | "warn" | "bad"> = { low: "good", medium: "warn", high: "bad" };

/** Right-hand drawer: what was collected, what would be sent, the diagnosis and its fixes. */
export function DoctorDrawer({ session, onClose }: { session: CrashSession | null; onClose: () => void }) {
  useEffect(() => {
    if (!session) return;
    const onKey = (e: KeyboardEvent) => {
      // Dialogs above the drawer handle their own Escape.
      if (e.key === "Escape" && !document.querySelector("[role=dialog][aria-modal=true]")) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [session, onClose]);

  return (
    <AnimatePresence>
      {session && (
        <>
          <motion.div key="scrim" className="fixed inset-0 z-40 bg-black/50 backdrop-blur-[2px]" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={onClose} />
          <motion.aside
            key="drawer"
            role="complementary"
            aria-label="Crash Doctor"
            data-drawer
            initial={{ x: "100%" }}
            animate={{ x: 0 }}
            exit={{ x: "100%" }}
            transition={{ type: "spring", stiffness: 380, damping: 38 }}
            className="fixed inset-y-0 right-0 z-40 flex w-[min(620px,100vw)] flex-col border-l border-white/10 bg-[#0d1018]/[0.97] shadow-2xl backdrop-blur-xl"
          >
            <DrawerBody key={session.id} session={session} onClose={onClose} />
          </motion.aside>
        </>
      )}
    </AnimatePresence>
  );
}

function DrawerBody({ session, onClose }: { session: CrashSession; onClose: () => void }) {
  const { toast, openSettings, settings } = useApp();
  const [view, setView] = useState<ContextView | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [showPayload, setShowPayload] = useState(false);
  const [analysis, setAnalysis] = useState<AnalysisView | null>(null);
  const [analyzing, setAnalyzing] = useState(false);
  const [analyzeError, setAnalyzeError] = useState<string | null>(null);
  const [fixIndex, setFixIndex] = useState<number | null>(null);
  const [applied, setApplied] = useState<Record<number, FixResult | "undone">>({});
  const [bundleOpen, setBundleOpen] = useState(false);

  const load = useCallback(() => {
    setView(null);
    setLoadError(null);
    api.crashContext(session.id).then(setView).catch((e) => setLoadError(String(e)));
  }, [session.id]);
  // Reload when the provider or redaction setting changes (the payload differs).
  useEffect(load, [load, settings?.ai.provider, settings?.ai.redactSecrets]);

  const analyze = async () => {
    setAnalyzing(true);
    setAnalyzeError(null);
    try {
      setAnalysis(await api.analyzeCrash(session.id));
      setApplied({});
    } catch (e) {
      setAnalyzeError(String(e));
    } finally {
      setAnalyzing(false);
    }
  };

  const undo = async (i: number, backupId: string) => {
    try {
      toast(await api.undoFix(backupId), "good");
      setApplied((a) => ({ ...a, [i]: "undone" }));
    } catch (e) {
      toast(String(e), "error");
    }
  };

  const ctx = view?.context;
  const exit = session.exitCode === null ? "Terminated by the system" : session.exitCode !== 0 ? `Exit code ${session.exitCode}` : "Closed right after launch";
  const ready = view && view.destination !== "none" && view.keyPresent;

  return (
    <>
      <header className="flex items-start gap-3 border-b border-white/[0.06] px-6 pb-4 pt-6">
        <div className="grid size-10 shrink-0 place-items-center rounded-xl bg-rose-400/10 text-rose-300 ring-1 ring-rose-400/20"><Stethoscope size={18} /></div>
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-lg font-semibold">{session.gameName}</h2>
          <p className="text-xs text-muted">
            {localTime(session.startedAt)} · {exit}{session.durationSeconds !== null && ` · ran ${formatDuration(session.durationSeconds)}`}
          </p>
        </div>
        <button onClick={onClose} aria-label="Close" className="grid size-8 place-items-center rounded-lg text-muted hover:bg-white/5 hover:text-slate-100"><X size={16} /></button>
      </header>

      <div className="flex-1 space-y-5 overflow-y-auto px-6 py-5">
        {loadError && <Notice tone="bad">{loadError}</Notice>}
        {!view && !loadError && (
          <div className="flex items-center gap-2 text-sm text-muted"><Loader2 size={15} className="animate-spin" />Collecting logs, crash reports and configs…</div>
        )}

        {view && ctx && (
          <>
            <PrivacyBadge view={view} show={showPayload} onToggle={() => setShowPayload((v) => !v)} />
            <AnimatePresence initial={false}>
              {showPayload && (
                <motion.div initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} className="overflow-hidden">
                  <div className="rounded-xl bg-black/40 ring-1 ring-white/5">
                    <div className="flex items-center justify-between border-b border-white/5 px-3 py-2 text-[11px] text-muted">
                      <span>{view.destination === "local" ? "Sent to Ollama on this device" : view.destination === "cloud" ? `Exactly what ${PROVIDER_LABEL[view.provider]} receives` : "What a provider would receive"}</span>
                      <span className="font-mono">{formatBytes(view.payload.text.length)} · sha256 {view.payload.sha256.slice(0, 12)}</span>
                    </div>
                    <pre className="max-h-80 select-text overflow-auto whitespace-pre-wrap break-all p-3 font-mono text-[11px] leading-relaxed text-slate-300">
                      <Highlighted text={view.payload.text} />
                    </pre>
                  </div>
                </motion.div>
              )}
            </AnimatePresence>

            <Section title="Collected on this device" right={<span className="text-[11px] text-muted">{ctx.files.length} files</span>}>
              <ul className="divide-y divide-white/[0.05] overflow-hidden rounded-xl bg-white/[0.02] ring-1 ring-white/[0.06]">
                {ctx.files.length === 0 && <li className="px-3 py-3 text-sm text-muted">No logs were captured for this session. Store launches (Steam, Epic) don't pass their output through Games Cloud.</li>}
                {ctx.files.map((f) => (
                  <li key={f.id} className="flex items-center gap-3 px-3 py-2.5" title={f.path}>
                    <span className={clsx("shrink-0", f.skipped ? "text-muted" : "text-accent-300")}>{FILE_ICON[f.kind]}</span>
                    <div className="min-w-0 flex-1">
                      <p className={clsx("truncate text-sm", f.skipped && "text-muted")}>{f.name}</p>
                      <p className="truncate text-[11px] text-muted">{FILE_KIND[f.kind]} · {f.skipped ?? (f.truncated ? `last ${formatBytes(f.includedBytes)} of ${formatBytes(f.sizeBytes)}` : formatBytes(f.includedBytes))}</p>
                    </div>
                    <span className="font-mono text-[10px] text-muted">{f.id}</span>
                  </li>
                ))}
              </ul>
              <div className="mt-2 flex flex-wrap gap-1.5 text-[11px]">
                <Fact icon={<Cpu size={11} />}>{ctx.system.osVersion || ctx.system.os} · {ctx.system.arch}</Fact>
                {ctx.system.gpu && <Fact icon={<MonitorCog size={11} />}>{ctx.system.gpu}</Fact>}
                {ctx.system.runner && <Fact icon={<Wrench size={11} />}>{ctx.system.runner}{ctx.system.wineVersion ? ` · ${ctx.system.wineVersion}` : ""}</Fact>}
                {ctx.system.graphicsBackend && <Fact icon={<MonitorCog size={11} />}>{ctx.system.graphicsBackend}</Fact>}
              </div>
            </Section>

            {!analysis && (
              <div className="rounded-2xl bg-white/[0.03] p-4 ring-1 ring-white/[0.06]">
                {view.destination === "none" ? (
                  <ActionRow icon={<Sparkles size={16} />} text="Choose an AI provider to get a diagnosis and suggested fixes." action={<Button size="sm" variant="primary" onClick={() => openSettings("ai")}>Set up AI</Button>} />
                ) : !view.keyPresent ? (
                  <ActionRow icon={<KeyRound size={16} />} text={`Add your ${PROVIDER_LABEL[view.provider]} API key to analyze crashes. It's stored in the OS keychain.`} action={<Button size="sm" variant="primary" onClick={() => openSettings("ai")}>Add key</Button>} />
                ) : (
                  <ActionRow
                    icon={view.destination === "local" ? <HardDrive size={16} /> : <Cloud size={16} />}
                    text={view.destination === "local"
                      ? `Analyze with ${view.model || "Ollama"} on this device. Nothing leaves your computer.`
                      : `Sends the ${formatBytes(view.payload.text.length)} redacted report above to ${PROVIDER_LABEL[view.provider]} (${view.model}).`}
                    action={
                      <Button variant="primary" onClick={analyze} disabled={analyzing || !ready}>
                        {analyzing ? <Loader2 size={15} className="animate-spin" /> : <Sparkles size={15} />}{analyzing ? "Analyzing…" : "Analyze"}
                      </Button>
                    }
                  />
                )}
                {analyzeError && <div className="mt-3"><Notice tone="bad">{analyzeError}</Notice></div>}
              </div>
            )}

            {analysis && (
              <motion.div initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} className="space-y-5">
                <Section
                  title="Diagnosis"
                  right={<span className="text-[11px] text-muted">{PROVIDER_LABEL[analysis.provider]} · {analysis.model}{analysis.payloadSha256 !== view.payload.sha256 && " · logs changed since preview"}</span>}
                >
                  <div className="rounded-xl bg-white/[0.03] p-4 ring-1 ring-white/[0.06]">
                    <div className="mb-2"><Pill tone={analysis.diagnosis.confidence === "high" ? "good" : analysis.diagnosis.confidence === "medium" ? "warn" : "neutral"}>{analysis.diagnosis.confidence} confidence</Pill></div>
                    <p className="text-sm leading-relaxed">{analysis.diagnosis.summary}</p>
                  </div>
                  {analysis.diagnosis.causes.length > 0 && (
                    <ol className="mt-3 space-y-2">
                      {analysis.diagnosis.causes.map((c, i) => (
                        <li key={i} className="rounded-xl px-1">
                          <p className="text-sm font-medium"><span className="mr-1.5 text-muted">{i + 1}.</span>{c.title}</p>
                          <p className="mt-0.5 text-[13px] leading-relaxed text-slate-300">{c.detail}</p>
                          {c.evidence && <code className="mt-1.5 block select-text overflow-x-auto whitespace-pre rounded-lg bg-black/40 px-2.5 py-1.5 font-mono text-[11px] text-amber-200/90">{c.evidence}</code>}
                        </li>
                      ))}
                    </ol>
                  )}
                </Section>

                <Section title="Suggested fixes" right={<span className="text-[11px] text-muted">Nothing changes until you approve it</span>}>
                  <div className="space-y-2">
                    {analysis.diagnosis.fixes.length === 0 && <p className="text-sm text-muted">No automatic fixes were suggested.</p>}
                    {analysis.diagnosis.fixes.map((f, i) => (
                      <FixCard key={i} fix={f} result={applied[i]} onReview={() => setFixIndex(i)} onUndo={(id) => undo(i, id)} />
                    ))}
                  </div>
                </Section>
                <button onClick={analyze} disabled={analyzing} className="flex items-center gap-1.5 text-xs text-muted hover:text-slate-200">
                  {analyzing ? <Loader2 size={12} className="animate-spin" /> : <RotateCcw size={12} />}Analyze again
                </button>
              </motion.div>
            )}
          </>
        )}
      </div>

      <footer className="flex items-center gap-2 border-t border-white/[0.06] px-6 py-3">
        <p className="flex-1 text-[11px] text-muted">Support Bundles are always sanitized.</p>
        <Button size="sm" variant="secondary" onClick={() => setBundleOpen(true)} disabled={!view}><FileArchive size={14} />Support Bundle…</Button>
      </footer>

      <FixDialog
        sessionId={session.id}
        index={fixIndex}
        onClose={() => setFixIndex(null)}
        onApplied={(i, r) => setApplied((a) => ({ ...a, [i]: r }))}
      />
      <BundleDialog open={bundleOpen} sessionId={session.id} gameName={session.gameName} onClose={() => setBundleOpen(false)} />
    </>
  );
}

// ---------------------------------------------------------------- privacy badge

function PrivacyBadge({ view, show, onToggle }: { view: ContextView; show: boolean; onToggle: () => void }) {
  const p = view.payload;
  const n = total(p.report);
  const local = view.destination === "local";
  const tone = p.redacted ? "good" : "warn";
  return (
    <div className={clsx("flex items-center gap-3 rounded-2xl p-3 ring-1", tone === "good" ? "bg-emerald-400/[0.06] ring-emerald-400/20" : "bg-amber-400/[0.06] ring-amber-400/20")}>
      <div className={clsx("grid size-9 shrink-0 place-items-center rounded-xl", tone === "good" ? "bg-emerald-400/10 text-emerald-300" : "bg-amber-400/10 text-amber-300")}>
        {p.redacted ? <ShieldCheck size={17} /> : <ShieldAlert size={17} />}
      </div>
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium">
          {p.redacted ? `Redaction ran · ${n} item${n === 1 ? "" : "s"} removed` : "Not redacted"}
          {local && <span className="ml-2 align-middle"><Pill tone="neutral"><HardDrive size={10} />Stays on this device</Pill></span>}
        </p>
        <p className="truncate text-[11px] text-muted">
          {p.redacted ? redactionSummary(p.report) : "Redaction is off for local Ollama. Cloud providers always get a redacted report."}
        </p>
      </div>
      <Button size="sm" variant="ghost" onClick={onToggle} aria-pressed={show}>
        {show ? <EyeOff size={14} /> : <Eye size={14} />}{show ? "Hide" : "Inspect"}
      </Button>
    </div>
  );
}

/** Highlight redaction placeholders so the user can see what was removed. */
function Highlighted({ text }: { text: string }) {
  const parts = text.split(/(<(?:user|email|redacted|api-key|secret|jwt|steam-id)>)/g);
  return <>{parts.map((p, i) => (i % 2 ? <mark key={i} className="rounded bg-emerald-400/15 px-0.5 text-emerald-200">{p}</mark> : p))}</>;
}

// ---------------------------------------------------------------- fixes

function FixCard({ fix, result, onReview, onUndo }: { fix: Fix; result?: FixResult | "undone"; onReview: () => void; onUndo: (backupId: string) => void }) {
  const done = result && result !== "undone";
  return (
    <div className={clsx("flex items-start gap-3 rounded-xl p-3 ring-1", done ? "bg-emerald-400/[0.05] ring-emerald-400/20" : "bg-white/[0.03] ring-white/[0.06]")}>
      <span className={clsx("mt-0.5 grid size-8 shrink-0 place-items-center rounded-lg", done ? "bg-emerald-400/10 text-emerald-300" : "bg-white/[0.05] text-accent-300")}>{done ? <Check size={15} /> : FIX_ICON[fix.kind]}</span>
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <p className="text-sm font-medium">{fix.title}</p>
          <Pill tone={LEVEL_TONE[fix.risk]}>{fix.risk} risk</Pill>
        </div>
        <p className="mt-0.5 text-[12px] leading-relaxed text-muted">{done ? result.message : result === "undone" ? "Undone — back to how it was." : fix.rationale}</p>
      </div>
      {done && result.backupId ? (
        <Button size="sm" variant="ghost" onClick={() => onUndo(result.backupId!)}><Undo2 size={13} />Undo</Button>
      ) : !done ? (
        <Button size="sm" variant="secondary" onClick={onReview}>{fix.kind === "manual" ? "View steps" : "Review"}<ArrowRight size={13} /></Button>
      ) : null}
    </div>
  );
}

function FixDialog({ sessionId, index, onClose, onApplied }: { sessionId: string; index: number | null; onClose: () => void; onApplied: (i: number, r: FixResult) => void }) {
  const { toast, refreshGames } = useApp();
  const [p, setP] = useState<FixPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [agreed, setAgreed] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setP(null);
    setError(null);
    setAgreed(false);
    if (index !== null) api.previewFix(sessionId, index).then(setP).catch((e) => setError(String(e)));
  }, [sessionId, index]);

  const apply = async () => {
    if (index === null || !p?.token) return;
    setBusy(true);
    try {
      const r = await api.applyFix(sessionId, index, p.token);
      onApplied(index, r);
      toast(r.message, "good");
      await refreshGames();
      if (p.kind === "restore_snapshot") useApp.setState({ backupTick: useApp.getState().backupTick + 1 });
      onClose();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const consent: Record<FixKind, string> = {
    config_edit: "I've reviewed this change. Games Cloud saves a copy of the original file first, so it can be undone.",
    launch_args: "I've reviewed this change. The previous launch settings are saved so it can be undone.",
    env_var: "I've reviewed this change. The previous launch settings are saved so it can be undone.",
    graphics_backend: "I've reviewed this change. The previous launch settings are saved so it can be undone.",
    restore_snapshot: "Replace my current saves with this backup. A safety snapshot of the current saves is taken first.",
    manual: "",
  };

  return (
    <Modal open={index !== null} onClose={onClose} title={p?.title ?? "Review fix"} wide>
      {!p && !error && <div className="flex items-center gap-2 text-sm text-muted"><Loader2 size={15} className="animate-spin" />Preparing preview…</div>}
      {p && (
        <div className="space-y-4">
          {p.target && <p className="break-all font-mono text-[11px] text-muted">{p.target}</p>}

          {p.diff.length > 0 && (
            <div className="max-h-[45vh] overflow-auto rounded-xl bg-black/40 font-mono text-[12px] ring-1 ring-white/5">
              {p.diff.map((l, i) =>
                l.tag === "skip" ? (
                  <div key={i} className="border-y border-white/5 bg-white/[0.02] px-3 py-0.5 text-center text-[10px] text-muted">⋯</div>
                ) : (
                  <div key={i} className={clsx("flex", l.tag === "insert" && "bg-emerald-400/10", l.tag === "delete" && "bg-rose-400/10")}>
                    <span className="w-10 shrink-0 select-none pr-2 text-right text-muted/60">{l.oldLine ?? ""}</span>
                    <span className="w-10 shrink-0 select-none pr-2 text-right text-muted/60">{l.newLine ?? ""}</span>
                    <span className={clsx("w-4 shrink-0 select-none", l.tag === "insert" ? "text-emerald-300" : l.tag === "delete" ? "text-rose-300" : "text-muted/40")}>
                      {l.tag === "insert" ? "+" : l.tag === "delete" ? "−" : " "}
                    </span>
                    <span className={clsx("whitespace-pre pr-3", l.tag === "insert" ? "text-emerald-100" : l.tag === "delete" ? "text-rose-100" : "text-slate-400")}>{l.text || " "}</span>
                  </div>
                ),
              )}
            </div>
          )}

          {p.changes.length > 0 && (
            <div className="overflow-hidden rounded-xl ring-1 ring-white/[0.06]">
              {p.changes.map((c) => (
                <div key={c.label} className="grid grid-cols-[140px_1fr] items-center gap-3 border-b border-white/[0.05] px-3 py-2.5 last:border-0">
                  <span className="text-xs text-muted">{c.label}</span>
                  <span className="flex flex-wrap items-center gap-2 font-mono text-[12px]">
                    <span className="rounded bg-rose-400/10 px-1.5 py-0.5 text-rose-200 line-through decoration-rose-300/50">{c.before || "(empty)"}</span>
                    <ArrowRight size={12} className="text-muted" />
                    <span className="rounded bg-emerald-400/10 px-1.5 py-0.5 text-emerald-200">{c.after || "(removed)"}</span>
                  </span>
                </div>
              ))}
            </div>
          )}

          {p.snapshot && (
            <div className="flex items-center gap-3 rounded-xl bg-white/[0.03] p-3 ring-1 ring-white/[0.06]">
              <History size={16} className="text-accent-300" />
              <div className="flex-1 text-sm">
                <p className="font-medium">Backup from {localTime(p.snapshot.createdAt)}</p>
                <p className="text-xs text-muted">{p.snapshot.fileCount} files · {formatBytes(p.snapshot.sizeBytes)} · {p.snapshot.deviceName}{p.snapshot.tag ? ` · “${p.snapshot.tag}”` : ""}</p>
              </div>
            </div>
          )}

          {p.steps.length > 0 && (
            <ol className="list-decimal space-y-1.5 pl-5 text-sm leading-relaxed text-slate-300">
              {p.steps.map((s, i) => <li key={i}>{s}</li>)}
            </ol>
          )}

          {p.blocked && <Notice tone="warn">{p.blocked}</Notice>}
          {error && <Notice tone="bad">{error}</Notice>}

          {p.token && !p.blocked && (
            <label className="flex cursor-pointer items-start gap-2.5 rounded-xl bg-white/[0.03] p-3 text-[13px] leading-relaxed ring-1 ring-white/[0.06]">
              <input type="checkbox" checked={agreed} onChange={(e) => setAgreed(e.target.checked)} className="mt-0.5 size-4 accent-[var(--color-accent-400)]" />
              <span>{consent[p.kind]}</span>
            </label>
          )}

          <div className="flex justify-end gap-2 pt-1">
            <Button variant="ghost" onClick={onClose}>{p.token && !p.blocked ? "Cancel" : "Close"}</Button>
            {p.token && !p.blocked && (
              <Button variant={p.kind === "restore_snapshot" ? "danger" : "primary"} onClick={apply} disabled={!agreed || busy}>
                {busy ? <Loader2 size={15} className="animate-spin" /> : <Check size={15} />}{p.kind === "restore_snapshot" ? "Restore saves" : "Apply fix"}
              </Button>
            )}
          </div>
        </div>
      )}
      {!p && error && <Notice tone="bad">{error}</Notice>}
    </Modal>
  );
}

// ---------------------------------------------------------------- support bundle

function BundleDialog({ open, sessionId, gameName, onClose }: { open: boolean; sessionId: string; gameName: string; onClose: () => void }) {
  const { toast } = useApp();
  const [prev, setPrev] = useState<BundlePreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!open) return;
    setPrev(null);
    setError(null);
    api.supportBundlePreview(sessionId).then(setPrev).catch((e) => setError(String(e)));
  }, [open, sessionId]);

  const save = async () => {
    const safe = gameName.replace(/[^\w.-]+/g, "-").replace(/^-|-$/g, "") || "game";
    const dest = await pickSavePath({ title: "Save Support Bundle", defaultPath: `${safe}-support-bundle.zip`, extension: "zip" });
    if (!dest) return;
    setSaving(true);
    try {
      const r = await api.exportSupportBundle(sessionId, dest.toLowerCase().endsWith(".zip") ? dest : `${dest}.zip`);
      toast(`Support Bundle saved · ${r.entries.length + 1} files, ${formatBytes(r.totalBytes)}`, "good");
      onClose();
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal open={open} onClose={onClose} title="Support Bundle" wide>
      <div className="space-y-4">
        <p className="text-sm leading-relaxed text-slate-300">
          A ZIP you can attach to a bug report or forum post. Every file is sanitized first — nothing is uploaded.
        </p>
        {!prev && !error && <div className="flex items-center gap-2 text-sm text-muted"><Loader2 size={15} className="animate-spin" />Preparing…</div>}
        {error && <Notice tone="bad">{error}</Notice>}
        {prev && (
          <>
            <div className="flex items-center gap-2 rounded-xl bg-emerald-400/[0.06] px-3 py-2 text-[12px] ring-1 ring-emerald-400/20">
              <ShieldCheck size={14} className="text-emerald-300" />
              <span>Redacted: {redactionSummary(prev.report)}</span>
            </div>
            <div className="max-h-[40vh] overflow-auto rounded-xl ring-1 ring-white/[0.06]">
              <table className="w-full text-left text-[12px]">
                <thead className="sticky top-0 bg-[#141823] text-[11px] text-muted">
                  <tr><th className="px-3 py-2 font-medium">File in ZIP</th><th className="px-3 py-2 font-medium">From</th><th className="px-3 py-2 text-right font-medium">Size</th><th className="px-3 py-2 text-right font-medium">Redacted</th></tr>
                </thead>
                <tbody className="divide-y divide-white/[0.05]">
                  <tr><td className="px-3 py-2 font-mono">README.txt</td><td className="px-3 py-2 text-muted">About this bundle</td><td className="px-3 py-2 text-right text-muted">&lt;1 KB</td><td className="px-3 py-2 text-right text-muted">—</td></tr>
                  {prev.entries.map((e) => (
                    <tr key={e.name}>
                      <td className="px-3 py-2 font-mono"><span className="flex items-center gap-1.5"><FileText size={12} className="shrink-0 text-muted" />{e.name}</span></td>
                      <td className="max-w-[220px] truncate px-3 py-2 text-muted" title={e.source}>{e.source}</td>
                      <td className="whitespace-nowrap px-3 py-2 text-right text-muted">{formatBytes(e.bytes)}</td>
                      <td className="px-3 py-2 text-right">{e.redactions ? <span className="text-emerald-300">{e.redactions}</span> : <span className="text-muted">0</span>}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </>
        )}
        <div className="flex items-center justify-end gap-2 pt-1">
          {prev && <span className="mr-auto text-xs text-muted">{prev.entries.length + 1} files · {formatBytes(prev.totalBytes)} before compression</span>}
          <Button variant="ghost" onClick={onClose}>Cancel</Button>
          <Button variant="primary" onClick={save} disabled={!prev || saving}>
            {saving ? <Loader2 size={15} className="animate-spin" /> : <FileArchive size={15} />}Save ZIP…
          </Button>
        </div>
      </div>
    </Modal>
  );
}

// ---------------------------------------------------------------- bits

function Section({ title, right, children }: { title: string; right?: ReactNode; children: ReactNode }) {
  return (
    <section>
      <div className="mb-2 flex items-center justify-between gap-3">
        <h3 className="text-[11px] font-semibold uppercase tracking-wider text-muted">{title}</h3>
        {right}
      </div>
      {children}
    </section>
  );
}

function Fact({ icon, children }: { icon: ReactNode; children: ReactNode }) {
  return <span className="inline-flex items-center gap-1 rounded-full bg-white/[0.04] px-2 py-0.5 text-slate-300 ring-1 ring-white/[0.06]"><span className="text-muted">{icon}</span>{children}</span>;
}

function ActionRow({ icon, text, action }: { icon: ReactNode; text: string; action: ReactNode }) {
  return (
    <div className="flex items-center gap-3">
      <span className="text-accent-300">{icon}</span>
      <p className="flex-1 text-[13px] leading-relaxed text-slate-300">{text}</p>
      {action}
    </div>
  );
}

function Notice({ tone, children }: { tone: "warn" | "bad"; children: ReactNode }) {
  return (
    <div role={tone === "bad" ? "alert" : "status"} className={clsx("flex items-start gap-2 rounded-xl px-3 py-2.5 text-[13px] leading-relaxed ring-1", tone === "bad" ? "bg-rose-400/[0.07] text-rose-200 ring-rose-400/20" : "bg-amber-400/[0.07] text-amber-200 ring-amber-400/20")}>
      <AlertOctagon size={14} className="mt-0.5 shrink-0" />
      <span>{children}</span>
    </div>
  );
}
