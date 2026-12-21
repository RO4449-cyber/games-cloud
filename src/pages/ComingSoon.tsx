import { motion } from "framer-motion";
import type { ReactNode } from "react";
import { Pill } from "../components/ui";

export function ComingSoon({ title, phase, icon, children }: { title: string; phase: number; icon: ReactNode; children: ReactNode }) {
  return (
    <div className="flex h-full flex-col">
      <header data-tauri-drag-region className="px-8 pb-6 pt-10">
        <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
      </header>
      <motion.div initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} className="mx-auto mt-16 flex max-w-md flex-col items-center text-center">
        <div className="mb-5 grid size-16 place-items-center rounded-2xl bg-white/[0.04] text-accent-300 ring-1 ring-white/10">{icon}</div>
        <Pill tone="info">Arrives in Phase {phase}</Pill>
        <p className="mt-4 text-sm leading-relaxed text-muted">{children}</p>
      </motion.div>
    </div>
  );
}
