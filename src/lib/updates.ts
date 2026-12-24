// App updates from GitHub Releases. Kept apart from the app store on purpose: updates
// belong to the installed app, not to the library, so the tutorial never swaps them out.

import type { Update } from "@tauri-apps/plugin-updater";
import { create } from "zustand";
import { isTauri } from "./api";

type Found = { version: string; notes: string };
export type UpdateState =
  | { status: "idle" | "checking" | "current" }
  | ({ status: "available" | "ready" | "installing" } & Found)
  | ({ status: "downloading"; progress: number | null } & Found)
  /** `version` is null when only looking for an update failed. */
  | { status: "failed"; error: string; version: string | null };

/** Two steps on purpose: the download never interrupts anything, the restart is a separate click. */
export const useUpdates = create<{ state: UpdateState; check: () => Promise<void>; download: () => Promise<void>; restart: () => Promise<void> }>((set, get) => ({
  state: { status: "idle" },
  check: async () => {
    if (!canUpdate || ["checking", "downloading", "ready", "installing"].includes(get().state.status)) return;
    set({ state: { status: "checking" } });
    try {
      const { check } = await import("@tauri-apps/plugin-updater");
      found = await check();
      set({ state: found ? { status: "available", version: found.version, notes: found.body ?? "" } : { status: "current" } });
    } catch (e) {
      set({ state: { status: "failed", error: String(e), version: null } });
    }
  },
  download: async () => {
    const s = get().state;
    if (s.status !== "available" && !(s.status === "failed" && s.version)) return;
    let info: Found = { version: s.version!, notes: s.status === "available" ? s.notes : "" };
    let total = 0, got = 0, shown: number | null = null;
    set({ state: { status: "downloading", ...info, progress: null } });
    try {
      if (!found) {
        const { check } = await import("@tauri-apps/plugin-updater");
        found = await check();
        if (!found) return set({ state: { status: "current" } });
        info = { version: found.version, notes: found.body ?? "" };
      }
      // The download's signature is checked against the key built into the app before anything is replaced.
      await found.download((e) => {
        if (e.event === "Started") total = e.data.contentLength ?? 0;
        if (e.event === "Progress") got += e.data.chunkLength;
        const progress = total ? Math.min(100, Math.round((got / total) * 100)) : null;
        if (progress === shown) return;
        shown = progress;
        set({ state: { status: "downloading", ...info, progress } });
      });
      set({ state: { status: "ready", ...info } });
    } catch (e) {
      set({ state: { status: "failed", error: String(e), version: info.version } });
    }
  },
  restart: async () => {
    const s = get().state;
    if (!found || s.status !== "ready") return;
    set({ state: { ...s, status: "installing" } });
    try {
      // On Windows the installer closes the app itself, so nothing after this line runs there.
      await found.install();
      const { relaunch } = await import("@tauri-apps/plugin-process");
      await relaunch();
    } catch (e) {
      found = null; // The downloaded copy is used up; trying again starts with a fresh one.
      set({ state: { status: "failed", error: String(e), version: s.version } });
    }
  },
}));

let found: Update | null = null;

/** Only installed builds update themselves; the dev build and the browser preview can't. */
export const canUpdate = isTauri && import.meta.env.PROD;
