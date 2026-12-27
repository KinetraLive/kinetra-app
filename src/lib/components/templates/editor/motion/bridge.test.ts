import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MotionDoc } from "$lib/types";
import { PreviewBridge, REPLY_MS, holdStart, seekFor } from "./bridge";

const ORIGIN = "http://127.0.0.1:7770";

const doc: MotionDoc = {
  schemaVersion: 1,
  fps: 50,
  elements: [
    { name: "plate", phases: { in: { lanes: { x: [{ t: 0, v: -24 }, { t: 320, rest: true }] } } } },
    { name: "name", phases: { in: { lanes: { opacity: [{ t: 100, v: 0 }, { t: 450, rest: true }] } } } },
  ],
};

describe("seeking", () => {
  it("a hold runs on the in state from the end of the in phase", () => {
    expect(holdStart(doc)).toBe(450);
    expect(holdStart(null)).toBe(0);
    expect(seekFor("in", 80, doc)).toEqual({ state: "in", ms: 80 });
    expect(seekFor("hold", 80, doc)).toEqual({ state: "in", ms: 530 });
    expect(seekFor("out", 80, doc)).toEqual({ state: "out", ms: 80 });
  });
});

describe("PreviewBridge", () => {
  let frame: HTMLIFrameElement;
  let sent: { m: unknown; origin: string }[];
  let off: () => void;
  let ready: ReturnType<typeof vi.fn<() => void>>;
  let bridge: PreviewBridge;
  const win = () => frame.contentWindow!;
  const reply = (data: unknown, source: unknown = win(), origin = ORIGIN) =>
    window.dispatchEvent(new MessageEvent("message", { data, source: source as Window, origin }));

  beforeEach(() => {
    vi.useFakeTimers();
    frame = document.createElement("iframe");
    document.body.append(frame);
    sent = [];
    vi.spyOn(win(), "postMessage").mockImplementation(((m: unknown, origin: string) => sent.push({ m, origin })) as never);
    ready = vi.fn<() => void>();
    bridge = new PreviewBridge(() => frame, () => ORIGIN, ready);
    off = bridge.connect();
  });

  afterEach(() => {
    off();
    frame.remove();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("posts commands to the frame, addressed to the output server's origin", () => {
    bridge.seek({ state: "out", ms: 120 });
    bridge.play();
    bridge.override("plate", { translate: "4px 0px" });
    expect(sent).toEqual([
      { m: { t: "seek", state: "out", ms: 120 }, origin: ORIGIN },
      { m: { t: "play", rate: 1 }, origin: ORIGIN },
      { m: { t: "override", name: "plate", props: { translate: "4px 0px" } }, origin: ORIGIN },
    ]);
  });

  it("matches replies by id and only from the frame and origin", async () => {
    const r = bridge.report();
    const id = (sent[0].m as { id: number }).id;
    const answer = { t: "report", id, els: [{ name: "plate", x: 1, y: 2, w: 3, h: 4, bw: 3, bh: 4 }], anims: [] };
    reply(answer, window); // another window
    reply(answer, win(), "http://evil.example"); // another origin
    reply(answer);
    expect(await r).toEqual({ els: answer.els, anims: [] });
    reply({ t: "ready" });
    expect(ready).toHaveBeenCalledOnce();
  });

  it("an unanswered request resolves null after a while, and nothing posts while stopped", async () => {
    const p = bridge.pick(1, 2);
    vi.advanceTimersByTime(REPLY_MS + 1);
    expect(await p).toBeNull();
    const stopped = new PreviewBridge(() => frame, () => null);
    expect(await stopped.report()).toBeNull();
    stopped.seek({ state: "in", ms: 0 });
    expect(sent).toHaveLength(1);
  });
});
