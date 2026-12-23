import { AnimatePresence, motion } from "framer-motion";
import { X } from "lucide-react";
import { useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";

/** Open dialogs, innermost last: Escape only closes the top one. */
const stack: symbol[] = [];

/** `flush` drops the padding too. `bare` drops the title row (the title is still the dialog's accessible name). */
export function Modal({ open, onClose, title, children, wide, bare, flush }: { open: boolean; onClose: () => void; title: string; children: ReactNode; wide?: boolean; bare?: boolean; flush?: boolean }) {
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    if (!open) return;
    const me = Symbol();
    stack.push(me);
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || stack[stack.length - 1] !== me) return;
      // Later listeners must not take the same key press as theirs.
      e.stopImmediatePropagation();
      close.current();
    };
    window.addEventListener("keydown", onKey);
    return () => { stack.splice(stack.indexOf(me), 1); window.removeEventListener("keydown", onKey); };
  }, [open]);

  // Portal to <body>: a transformed ancestor (e.g. the sliding Crash Doctor drawer)
  // would otherwise become the containing block for `position: fixed`.
  return createPortal(
    <AnimatePresence>
      {open && (
        <motion.div className="fixed inset-x-0 bottom-0 top-[var(--banner-h,0px)] z-50 grid place-items-center bg-base/55 p-6 backdrop-blur-[4px]" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onMouseDown={onClose}>
          <motion.div
            role="dialog"
            aria-modal="true"
            aria-label={title}
            initial={{ opacity: 0, y: 16, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 8, scale: 0.98 }}
            transition={{ type: "spring", stiffness: 420, damping: 34 }}
            onMouseDown={(e) => e.stopPropagation()}
            className={`glass w-full rounded-2xl ${flush ? "overflow-hidden !max-w-xl self-start mt-[12vh]" : "p-6"} ${wide ? "max-w-3xl" : bare ? "max-w-sm" : "max-w-md"}`}
          >
            {!bare && (
              <div className="mb-5 flex items-center justify-between">
                <h2 className="text-lg font-semibold tracking-tight">{title}</h2>
                <button onClick={onClose} aria-label="Close" className="grid size-8 place-items-center rounded-lg text-muted transition hover:bg-white/5 hover:text-fg active:scale-[0.96]"><X size={16} /></button>
              </div>
            )}
            {children}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>,
    document.body,
  );
}
