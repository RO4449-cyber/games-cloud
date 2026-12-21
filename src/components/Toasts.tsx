import clsx from "clsx";
import { AnimatePresence, motion } from "framer-motion";
import { AlertTriangle, CheckCircle2, Info, X } from "lucide-react";
import { useApp } from "../lib/store";

export function Toasts() {
  const { toasts, dropToast } = useApp();
  return (
    <div className="pointer-events-none fixed bottom-5 right-5 z-[60] flex w-80 flex-col gap-2">
      <AnimatePresence>
        {toasts.map((t) => (
          <motion.div key={t.id} layout initial={{ opacity: 0, y: 16, scale: 0.96 }} animate={{ opacity: 1, y: 0, scale: 1 }} exit={{ opacity: 0, x: 40 }}
            role={t.tone === "error" ? "alert" : "status"}
            className="glass pointer-events-auto flex items-start gap-3 rounded-2xl px-4 py-3 text-sm shadow-2xl">
            <span className={clsx("mt-0.5", t.tone === "error" ? "text-rose-300" : t.tone === "good" ? "text-emerald-300" : "text-accent-300")}>
              {t.tone === "error" ? <AlertTriangle size={16} /> : t.tone === "good" ? <CheckCircle2 size={16} /> : <Info size={16} />}
            </span>
            <span className="flex-1 leading-snug">{t.text}</span>
            <button onClick={() => dropToast(t.id)} aria-label="Dismiss" className="text-muted hover:text-slate-100"><X size={14} /></button>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}
