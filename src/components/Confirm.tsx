import { useEffect, useRef } from "react";
import { create } from "zustand";
import { Modal } from "./Modal";
import { Button } from "./ui";

interface Ask { title: string; body: string; action: string; danger?: boolean }
const useAsk = create<{ ask: (Ask & { answer: (ok: boolean) => void }) | null }>(() => ({ ask: null }));

/**
 * Ask before something that can't be undone. Never use window.confirm: Tauri's dialog
 * plugin replaces it with an async version, so `if (!confirm(…))` always goes ahead.
 */
export function confirmAction(ask: Ask): Promise<boolean> {
  useAsk.getState().ask?.answer(false);
  return new Promise((resolve) => {
    useAsk.setState({ ask: { ...ask, answer: (ok) => { useAsk.setState({ ask: null }); resolve(ok); } } });
  });
}

export function ConfirmHost() {
  const ask = useAsk((s) => s.ask);
  // Keep the text while the dialog animates out.
  const last = useRef(ask);
  if (ask) last.current = ask;
  const shown = last.current;
  // Entering or leaving the tutorial remounts the UI: an open question is a "no".
  useEffect(() => () => useAsk.getState().ask?.answer(false), []);
  return (
    <Modal open={!!ask} onClose={() => ask?.answer(false)} title={shown?.title ?? ""} bare>
      <h2 className="text-[15px] font-semibold tracking-tight">{shown?.title}</h2>
      <p className="mt-2 text-[13px] leading-relaxed text-muted">{shown?.body}</p>
      <div className="mt-6 flex justify-end gap-2">
        {/* Cancel has the focus, so a stray Enter never deletes anything. */}
        <Button autoFocus onClick={() => ask?.answer(false)}>Cancel</Button>
        <Button variant={shown?.danger ? "danger" : "primary"} onClick={() => ask?.answer(true)}>{shown?.action}</Button>
      </div>
    </Modal>
  );
}
