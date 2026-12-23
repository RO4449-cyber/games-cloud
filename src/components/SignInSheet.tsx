import { AnimatePresence, motion } from "framer-motion";
import { AlertCircle, Cloud, Loader2, RotateCcw, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { useApp } from "../lib/store";
import type { GoogleStatus } from "../lib/types";
import { AppIcon } from "./Brand";
import { Modal } from "./Modal";
import { Button } from "./ui";

type Phase = "waiting" | "connected" | "syncing" | "done" | "error";

/**
 * Google sign-in as one calm sequence: a pulsing ring around the app icon while
 * the browser consent page is open, a drawn checkmark once the loopback redirect
 * lands, then a short "Syncing manifest…" step before it closes itself.
 */
export function SignInSheet() {
  const req = useApp((s) => s.signIn);
  const close = useApp((s) => s.closeSignIn);
  const [phase, setPhase] = useState<Phase>("waiting");
  const [status, setStatus] = useState<GoogleStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** Signed in, but backups still go to local storage (no Drive sync to run yet). */
  const [localOnly, setLocalOnly] = useState(false);
  const run = useRef(0);

  const start = useCallback(async () => {
    if (!req) return;
    const id = ++run.current;
    const live = () => run.current === id;
    setPhase("waiting");
    setError(null);
    try {
      const st = await api.googleSignIn(req.folderAccess);
      if (!live()) return;
      const app = useApp.getState();
      await app.reloadSettings();
      setStatus(st);
      setPhase("connected");
      await pause(900);
      // Pull the cloud manifest right away, but only once setup is finished
      // (inside the wizard the storage location isn't chosen yet).
      const cfg = useApp.getState().settings;
      const driveStorage = !!cfg && cfg.storage.kind !== "local";
      setLocalOnly(!driveStorage && !!cfg?.onboardingComplete);
      if (live() && cfg?.onboardingComplete && driveStorage) {
        setPhase("syncing");
        await Promise.all([useApp.getState().syncNow(), pause(700)]);
      }
      if (!live()) return;
      setPhase("done");
      req.onDone?.(st);
      // Still saving locally: leave the sheet up, it offers to switch to Drive.
      if (!driveStorage && cfg?.onboardingComplete) return;
      await pause(650);
      if (live()) close();
    } catch (e) {
      if (!live()) return;
      if (String(e).includes("cancelled")) return close();
      setError(String(e));
      setPhase("error");
    }
  }, [req, close]);

  // Start once per request (StrictMode re-runs effects; a second OAuth flow would race the first).
  const startedFor = useRef<typeof req>(null);
  useEffect(() => {
    if (req && startedFor.current !== req) {
      startedFor.current = req;
      void start();
    } else if (!req) {
      startedFor.current = null;
      run.current++;
      // Reset after the close animation so a reopened sheet never flashes the last run's state.
      const t = setTimeout(() => { setPhase("waiting"); setStatus(null); setError(null); }, 250);
      return () => clearTimeout(t);
    }
  }, [req, start]);

  // Unmounting (leaving the tutorial) ends the flow, including its timed steps.
  useEffect(() => () => { run.current++; }, []);

  const cancel = () => {
    run.current++;
    if (phase === "waiting") void api.googleCancelSignIn().catch(() => {});
    close();
  };

  return (
    <Modal open={!!req} onClose={cancel} title="Sign in with Google" bare>
      <div className="flex flex-col items-center pb-1 pt-3 text-center">
        <Emblem phase={phase} />
        <div className="mt-6 min-h-[64px]">
          <AnimatePresence mode="wait" initial={false}>
            <motion.div key={phase} initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -6 }} transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}>
              <h2 className="text-[15px] font-semibold tracking-tight">{TITLE[phase]}</h2>
              <p className="mt-1.5 text-[13px] leading-relaxed text-muted">
                {phase === "waiting" && "Finish in the browser window that just opened. Games Cloud picks it up automatically."}
                {phase === "connected" && (status?.email ? <>Signed in as <span className="text-fg">{status.email}</span></> : "Your Google account is linked.")}
                {phase === "syncing" && "Fetching the list of saves already in your Drive."}
                {phase === "done" && (localOnly ? "Backups still stay on this device. Store them in your Drive to have them on every computer." : "Your saves will sync after each session.")}
                {phase === "error" && error}
              </p>
            </motion.div>
          </AnimatePresence>
        </div>
        <div className="mt-5 flex h-9 items-center gap-2">
          {phase === "waiting" && <Button size="sm" variant="ghost" onClick={cancel}><X size={13} />Cancel</Button>}
          {phase === "done" && localOnly && (
            <>
              <Button size="sm" variant="ghost" onClick={close}>Not now</Button>
              <Button size="sm" variant="primary" onClick={async () => {
                const { saveSettings } = useApp.getState();
                await saveSettings((s) => ({ ...s, storage: { ...s.storage, kind: "drive_app_data", location: null } }));
                close();
                if (useApp.getState().settings?.storage.kind === "drive_app_data") void useApp.getState().syncNow();
              }}><Cloud size={13} />Use Google Drive</Button>
            </>
          )}
          {phase === "error" && (
            <>
              <Button size="sm" variant="ghost" onClick={cancel}>Close</Button>
              <Button size="sm" variant="primary" onClick={() => void start()}><RotateCcw size={13} />Try again</Button>
            </>
          )}
        </div>
      </div>
    </Modal>
  );
}

const TITLE: Record<Phase, string> = {
  waiting: "Waiting for Google…",
  connected: "Connected",
  syncing: "Syncing manifest…",
  done: "You're all set",
  error: "Couldn't sign in",
};

const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

function Emblem({ phase }: { phase: Phase }) {
  const ok = phase === "connected" || phase === "done";
  return (
    <div className="relative grid size-24 place-items-center">
      {/* Pulsing rings while we wait for the OAuth loopback. */}
      <AnimatePresence>
        {(phase === "waiting" || phase === "syncing") &&
          [0, 1].map((i) => (
            <motion.span
              key={`ring-${i}`}
              className="absolute inset-3 rounded-[22px] ring-1 ring-accent-500/60"
              initial={{ opacity: 0, scale: 1 }}
              animate={{ opacity: [0.7, 0], scale: [1, 1.45] }}
              exit={{ opacity: 0, transition: { duration: 0.2 } }}
              transition={{ duration: 2, repeat: Infinity, ease: "easeOut", delay: i * 1 }}
            />
          ))}
      </AnimatePresence>
      <AnimatePresence mode="wait" initial={false}>
        {ok ? (
          <motion.div
            key="ok"
            initial={{ scale: 0.6, opacity: 0 }}
            animate={{ scale: 1, opacity: 1 }}
            exit={{ scale: 0.9, opacity: 0 }}
            transition={{ type: "spring", stiffness: 380, damping: 22 }}
            className="grid size-[72px] place-items-center rounded-full bg-emerald-500/10 ring-1 ring-emerald-400/40"
          >
            <svg viewBox="0 0 24 24" className="size-9 text-emerald-300" fill="none" stroke="currentColor" strokeWidth={2.4} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
              <motion.path d="M5 12.5l4.5 4.5L19 7.5" initial={{ pathLength: 0 }} animate={{ pathLength: 1 }} transition={{ duration: 0.45, delay: 0.12, ease: "easeOut" }} />
            </svg>
          </motion.div>
        ) : phase === "error" ? (
          <motion.div key="err" initial={{ scale: 0.8, opacity: 0 }} animate={{ scale: 1, opacity: 1 }} exit={{ opacity: 0 }}
            className="grid size-[72px] place-items-center rounded-full bg-rose-500/10 text-rose-300 ring-1 ring-rose-400/30">
            <AlertCircle size={30} />
          </motion.div>
        ) : (
          <motion.div key="icon" className="relative" initial={{ scale: 0.9, opacity: 0 }} animate={{ scale: 1, opacity: 1 }} exit={{ scale: 0.85, opacity: 0 }} transition={{ duration: 0.25 }}>
            <AppIcon size={72} />
            {phase === "syncing" && (
              <span className="absolute -bottom-1 -right-1 grid size-6 place-items-center rounded-full bg-surface ring-1 ring-line">
                <Loader2 size={13} className="animate-spin text-accent-400" />
              </span>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
