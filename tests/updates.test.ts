import { beforeEach, expect, test, vi } from "vitest";

const relaunch = vi.fn(async () => {});
const check = vi.fn();
vi.mock("@tauri-apps/plugin-updater", () => ({ check }));
vi.mock("@tauri-apps/plugin-process", () => ({ relaunch }));

const fake = (over = {}) => ({
  version: "9.9.9", body: "notes",
  download: vi.fn(async (on: (e: unknown) => void) => {
    on({ event: "Started", data: { contentLength: 200 } });
    for (let i = 0; i < 4; i++) on({ event: "Progress", data: { chunkLength: 50 } });
    on({ event: "Finished" });
  }),
  install: vi.fn(async () => {}),
  ...over,
});

async function store() {
  vi.stubEnv("PROD", true);
  vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
  vi.resetModules();
  return (await import("../src/lib/updates")).useUpdates;
}

beforeEach(() => { vi.clearAllMocks(); });

test("downloads without restarting, then restarts only when asked", async () => {
  const u = fake(); check.mockResolvedValue(u);
  const s = await store();
  const seen: (number | null)[] = [];
  s.subscribe(({ state }) => { if (state.status === "downloading") seen.push(state.progress); });
  await s.getState().check();
  expect(s.getState().state.status).toBe("available");
  await s.getState().restart();
  expect(u.install).not.toHaveBeenCalled();
  await s.getState().download();
  expect(seen).toEqual([null, 0, 25, 50, 75, 100]);
  expect(s.getState().state).toMatchObject({ status: "ready", version: "9.9.9" });
  expect(u.install).not.toHaveBeenCalled();
  await s.getState().check(); // looking again must not throw the download away
  expect(s.getState().state.status).toBe("ready");
  await s.getState().restart();
  expect(u.install).toHaveBeenCalledOnce();
  expect(relaunch).toHaveBeenCalledOnce();
});

test("a failed download or install can be retried", async () => {
  const u = fake({ download: vi.fn(async () => { throw "offline"; }) }); check.mockResolvedValue(u);
  const s = await store();
  await s.getState().check();
  await s.getState().download();
  expect(s.getState().state).toMatchObject({ status: "failed", version: "9.9.9", error: "offline" });
  u.download.mockImplementation(async () => {});
  await s.getState().download();
  expect(s.getState().state.status).toBe("ready");
  u.install.mockRejectedValueOnce("no space");
  await s.getState().restart();
  expect(s.getState().state).toMatchObject({ status: "failed", version: "9.9.9" });
  await s.getState().download();
  expect(check).toHaveBeenCalledTimes(2);
  expect(s.getState().state.status).toBe("ready");
});

test("a failed check offers nothing to download", async () => {
  check.mockRejectedValue("offline");
  const s = await store();
  await s.getState().check();
  expect(s.getState().state).toMatchObject({ status: "failed", version: null });
  await s.getState().download();
  expect(s.getState().state.status).toBe("failed");
});
