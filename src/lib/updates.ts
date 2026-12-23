// App updates from GitHub Releases. Kept apart from the app store on purpose: updates
// belong to the installed app, not to the library, so the tutorial never swaps them out.

import type { Update } from "@tauri-apps/plugin-updater";
import { create } from "zustand";
import { isTauri } from "./api";

type State =
  | { status: "idle" | "checking" | "current" }
  | { status: "available"; version: string; notes: string }
  | { status: "downloading"; version: string; notes: string; progress: number | null }
  | { status: "failed"; error: string };

export const useUpdates = create<{ state: State; install: () => Promise<void>; check: () => Promise<void> }>((set, get) => ({
  state: { status: "idle" },
  check: async () => {
    if (!canUpdate || ["checking", "downloading"].includes(get().state.status)) return;
    set({ state: { status: "checking" } });
    try {
      const { check } = await import("@tauri-apps/plugin-updater");
      found = await check();
      set({ state: found ? { status: "available", version: found.version, notes: found.body ?? "" } : { status: "current" } });
    } catch (e) {
      set({ state: { status: "failed", error: String(e) } });
    }
  },
  install: async () => {
    const s = get().state;
    if (!found || s.status !== "available") return;
    const { version, notes } = s;
    let total = 0, got = 0;
    set({ state: { status: "downloading", version, notes, progress: null } });
    try {
      // The download's signature is checked against the key built into the app before anything is replaced.
      await found.downloadAndInstall((e) => {
        if (e.event === "Started") total = e.data.contentLength ?? 0;
        if (e.event === "Progress") got += e.data.chunkLength;
        set({ state: { status: "downloading", version, notes, progress: total ? Math.min(100, Math.round((got / total) * 100)) : null } });
      });
      const { relaunch } = await import("@tauri-apps/plugin-process");
      await relaunch();
    } catch (e) {
      set({ state: { status: "failed", error: String(e) } });
    }
  },
}));

let found: Update | null = null;

/** Only installed builds update themselves; the dev build and the browser preview can't. */
export const canUpdate = isTauri && import.meta.env.PROD;
