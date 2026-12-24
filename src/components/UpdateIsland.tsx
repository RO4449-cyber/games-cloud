import { AnimatePresence, motion } from "framer-motion";
import { Download, Loader2, RefreshCw } from "lucide-react";
import type { ReactNode } from "react";
import { useApp } from "../lib/store";
import { useUpdates } from "../lib/updates";

const EASE = [0.22, 1, 0.36, 1] as const;

/**
 * Slides up from behind the account card while there is an update, and stays through
 * the whole update: download, rolling percentage, then "Restart" whenever it suits.
 */
export function UpdateIsland() {
  const { state, download, restart } = useUpdates();
  const playing = useApp((s) => Object.keys(s.running).length > 0);
  const { status } = state;
  const open = status === "available" || status === "downloading" || status === "ready" || status === "installing" || (status === "failed" && !!state.version);
  const version = "version" in state ? state.version : null;
  const progress = status === "downloading" ? state.progress : null;
  const busy = status === "downloading" || status === "installing";
  const ready = status === "ready";
  const failed = status === "failed";
  const blocked = ready && playing;

  const title = failed ? "Update failed" : ready || status === "installing" ? "Update ready" : status === "downloading" ? "Downloading" : "New update";
  const detail = blocked ? "Quit your game first" : `Version ${version}`;
  const action = failed ? "Retry" : ready ? "Restart" : "Download";
  const label = progress !== null ? `Downloading update, ${progress}%` : status === "installing" ? "Restarting to update" : busy ? "Starting the download"
    : failed ? "Retry the update" : ready ? `Restart to update to ${version}` : `Download version ${version}`;

  return (
    <AnimatePresence initial={false}>
      {open && (
        <motion.div
          key="island"
          className="-mb-2.5 overflow-hidden rounded-t-xl"
          initial={{ height: 0 }} animate={{ height: "auto" }} exit={{ height: 0 }}
          transition={{ duration: 0.5, ease: EASE }}
        >
          <motion.div
            className="gloss flex items-center gap-2 rounded-t-xl bg-accent-500 pb-[18px] pl-3 pr-2 pt-2 text-on-accent"
            initial={{ y: "70%", opacity: 0, filter: "blur(4px)" }}
            animate={{ y: 0, opacity: 1, filter: "blur(0px)" }}
            exit={{ y: "70%", opacity: 0, filter: "blur(4px)" }}
            transition={{ duration: 0.5, ease: EASE }}
          >
            <div className="min-w-0 flex-1" title={failed ? state.error : undefined}>
              <Swap id={title} className="text-xs font-semibold leading-4">{title}</Swap>
              <Swap id={detail} className="text-[11px] leading-4 opacity-80">{detail}</Swap>
            </div>
            <motion.button
              whileTap={{ scale: 0.96 }}
              onClick={() => void (ready ? restart() : download())}
              disabled={busy || blocked}
              aria-label={label}
              aria-busy={busy}
              className="flex h-7 shrink-0 items-center gap-1.5 rounded-lg bg-on-accent px-2.5 text-[11px] font-semibold text-accent-600 transition-opacity hover:opacity-90 disabled:opacity-100 disabled:hover:opacity-100 aria-[busy=false]:disabled:opacity-60"
            >
              <Swap id={busy ? "busy" : ready || failed ? "refresh" : "download"} spin>
                {busy ? <Loader2 size={13} className="animate-spin" /> : ready || failed ? <RefreshCw size={13} /> : <Download size={13} />}
              </Swap>
              <Swap id={progress !== null ? "progress" : busy ? status : action}>
                {progress !== null ? <Rolling value={progress} /> : status === "installing" ? "Restarting" : busy ? "Starting" : action}
              </Swap>
            </motion.button>
            {progress !== null && <span role="progressbar" aria-label="Update download" aria-valuenow={progress} aria-valuemin={0} aria-valuemax={100} className="sr-only" />}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

/** Old content lifts away and blurs out while the new content settles in from below. */
function Swap({ id, children, className = "", spin = false }: { id: string; children: ReactNode; className?: string; spin?: boolean }) {
  return (
    <span className={`relative block ${className}`}>
      <AnimatePresence mode="popLayout" initial={false}>
        <motion.span
          key={id}
          className="block truncate"
          initial={{ opacity: 0, filter: "blur(2px)", ...(spin ? { scale: 0.5 } : { y: 5 }) }}
          animate={{ opacity: 1, filter: "blur(0px)", ...(spin ? { scale: 1 } : { y: 0 }) }}
          exit={{ opacity: 0, filter: "blur(2px)", ...(spin ? { scale: 0.5 } : { y: -5 }) }}
          transition={{ duration: 0.2, ease: "easeInOut" }}
        >
          {children}
        </motion.span>
      </AnimatePresence>
    </span>
  );
}

/** Each digit rolls on its own, so 41 → 42 only moves the last one. */
function Rolling({ value }: { value: number }) {
  const digits = String(value).split("");
  return (
    <span className="flex justify-end tabular-nums" style={{ minWidth: "3.2ch" }}>
      {digits.map((d, i) => {
        const place = digits.length - i;
        return (
          <span key={place} className="relative inline-block">
            <AnimatePresence mode="popLayout" initial={false}>
              <motion.span
                key={d}
                className="inline-block"
                initial={{ y: 7, opacity: 0, filter: "blur(2px)" }}
                animate={{ y: 0, opacity: 1, filter: "blur(0px)" }}
                exit={{ y: -7, opacity: 0, filter: "blur(2px)" }}
                transition={{ duration: 0.25, ease: EASE }}
              >
                {d}
              </motion.span>
            </AnimatePresence>
          </span>
        );
      })}
      %
    </span>
  );
}
