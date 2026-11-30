import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

type Trace = (cmd: string, ms: number, reply: unknown) => void;
const api = vi.hoisted(() => ({
  trace: null as Trace | null,
  sent: [] as { name: string; ms: number; detail: string }[][],
}));

vi.mock("$lib/api", () => ({
  setCallTrace: (f: Trace | null) => (api.trace = f),
  call: vi.fn(async (cmd: string, args: { entries: { name: string; ms: number; detail: string }[] }) => {
    if (cmd === "perf_log") api.sent.push(args.entries);
    return null;
  }),
}));

describe("perf trace", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
    document.body.innerHTML = "";
  });

  it("records commands with their reply size and sends them in one batch, with no timer at rest", async () => {
    const { start } = await import("./trace");
    expect(vi.getTimerCount()).toBe(0);
    start();
    expect(vi.getTimerCount()).toBe(0);
    api.trace?.("list_templates", 12.34, [{ id: "a" }]);
    api.trace?.("get_prefs", 1, null);
    // perf_log itself is never recorded (it would feed itself).
    api.trace?.("perf_log", 1, null);
    expect(vi.getTimerCount()).toBe(1);
    await vi.advanceTimersByTimeAsync(2000);
    expect(api.sent).toEqual([
      [
        { name: "ipc list_templates", ms: 12.3, detail: "12 B" },
        { name: "ipc get_prefs", ms: 1, detail: "4 B" },
      ],
    ]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("ends a page's measurement when the user moves on before it settled", async () => {
    const { start } = await import("./trace");
    const { perf } = await import("./hooks");
    start();
    api.sent.length = 0;
    document.body.innerHTML = "<main></main>";
    perf.nav?.("/templates");
    perf.navigated?.();
    await vi.advanceTimersByTimeAsync(100);
    perf.nav?.("/sources");
    perf.navigated?.();
    await vi.advanceTimersByTimeAsync(2500);
    const lines = api.sent.flat().map((e) => `${e.name} ${e.detail.startsWith("left, ") ? "left" : "settled"}`);
    expect(lines).toEqual(["route /templates left", "route /sources settled"]);
    const first = api.sent.flat()[0];
    expect(first.ms).toBeGreaterThanOrEqual(100);
    expect(first.ms).toBeLessThan(200);
  });

  it("marks a preview frame warm when another one had already loaded", async () => {
    const { start } = await import("./trace");
    const { perf } = await import("./hooks");
    start();
    api.sent.length = 0;
    const a = document.createElement("iframe");
    const b = document.createElement("iframe");
    document.body.append(a, b);
    perf.preview?.(a);
    a.dispatchEvent(new Event("load"));
    perf.preview?.(b);
    b.dispatchEvent(new Event("load"));
    await vi.advanceTimersByTimeAsync(2000);
    expect(api.sent.flat().map((e) => `${e.name} ${e.detail}`)).toEqual(["preview load cold", "preview load warm"]);
  });
});
