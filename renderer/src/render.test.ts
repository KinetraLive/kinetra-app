import { afterAll, beforeAll, describe, expect, it } from "vitest";
import type { ScreenInfo, ServerMsg, WireLayer } from "./protocol";
import { MARK_BITS, VClock, markPixels, render } from "./render";

describe("VClock", () => {
  it("runs timers in time order, ties in the order they were set", () => {
    const c = new VClock();
    const seen: string[] = [];
    c.set(() => seen.push("b"), 20, []);
    c.set(() => seen.push("a"), 10, []);
    c.set(() => seen.push("c"), 20, []);
    while (c.step(100));
    expect(seen).toEqual(["a", "b", "c"]);
    expect(c.t).toBe(20);
  });

  it("runs only what is due by the target time, and a cleared timer never", () => {
    const c = new VClock();
    const seen: number[] = [];
    c.set((x: unknown) => seen.push(x as number), 5, [1]);
    const id = c.set(() => seen.push(2), 6, []);
    c.set(() => seen.push(3), 50, []);
    c.clear(id);
    while (c.step(40));
    expect(seen).toEqual([1]);
    expect(c.next()?.at).toBe(50);
  });

  it("a timer set by a timer counts from the time it runs", () => {
    const c = new VClock();
    let at = -1;
    c.set(() => c.set(() => (at = c.t), 30, []), 10, []);
    while (c.step(1000));
    expect(at).toBe(40);
  });

  it("now is the epoch base plus virtual time", () => {
    const c = new VClock();
    c.base = 1_700_000_000_000;
    c.t = 250;
    expect(c.now()).toBe(1_700_000_000_250);
  });
});

describe("markPixels", () => {
  it("writes k then its complement, 2 px a bit, white for 1", () => {
    const px = markPixels(5);
    expect(px.length).toBe(MARK_BITS * 2 * 4);
    const bit = (i: number) => px[i * 2 * 4] / 255;
    const bits = Array.from({ length: MARK_BITS }, (_, i) => bit(i));
    expect(bits.slice(0, 32).join("")).toBe((5).toString(2).padStart(32, "0"));
    expect(bits.slice(32).join("")).toBe((~5 >>> 0).toString(2));
    expect(px[3]).toBe(255);
    expect(px[4]).toBe(px[0]);
  });
});

describe("render mode", () => {
  const screen: ScreenInfo = { id: "__render", name: "Render", width: 1920, height: 1080, background: "transparent" };
  const layer: WireLayer = {
    id: "l1",
    z: 1,
    templateRev: 1,
    html: '<div class="lt"><span class="name">{{name}}</span></div>',
    css: "",
    fields: { name: "Ada" },
    fieldTypes: { name: "text" },
    state: "in",
  };
  const real = { st: window.setTimeout, ct: window.clearTimeout, now: Date.now, pnow: performance.now };
  const clock = new VClock();
  const out = () => (window as unknown as { __kinetraOut: Record<string, unknown>[] }).__kinetraOut;
  const send = (o: object) => (window as unknown as { __kinetraRender: (s: string) => void }).__kinetraRender(JSON.stringify(o));
  const reply = async (n: number) => {
    for (let i = 0; i < 400 && out().length < n; i++) await new Promise((r) => real.st(r, 5));
    return out()[n - 1];
  };
  const frame = (k: number, at: number, msgs: { at: number; m: ServerMsg }[] = []) => send({ t: "frame", k, at, msgs });
  const name = () => document.querySelector("div")?.querySelector("div")?.firstElementChild?.shadowRoot?.querySelector(".name")?.textContent;

  beforeAll(() => {
    render(clock);
  });
  afterAll(() => {
    window.setTimeout = real.st;
    window.clearTimeout = real.ct;
    Date.now = real.now;
    performance.now = real.pnow;
    document.body.replaceChildren();
  });

  it("says it is listening", () => {
    expect(out()[0]).toEqual({ t: "loaded" });
  });

  it("follows virtual time only: messages apply when their time is due", async () => {
    send({ t: "job", w: 1920, h: 1080, start: 1_000_000 });
    frame(0, 0, [
      { at: 0, m: { t: "snapshot", screen, layers: [layer] } },
      { at: 200, m: { t: "fields", layerId: "l1", fields: { name: "Grace" } } },
    ]);
    const d0 = await reply(2);
    expect(d0).toMatchObject({ t: "drawn", k: 0, empty: false });
    expect(name()).toBe("Ada");
    expect(Date.now()).toBe(1_000_000);
    expect(performance.now()).toBe(0);

    frame(1, 199.9);
    await reply(3);
    expect(name()).toBe("Ada");

    frame(2, 200);
    await reply(4);
    expect(name()).toBe("Grace");
    expect(Date.now()).toBe(1_000_200);
  });

  it("a timer the page set runs at its virtual time, between frames", async () => {
    let ranAt = -1;
    window.setTimeout(() => (ranAt = performance.now()), 100);
    frame(3, 250);
    const d = await reply(5);
    expect(ranAt).toBe(-1);
    expect(d).toMatchObject({ k: 3, next: 300 });
    frame(4, 400);
    await reply(6);
    expect(ranAt).toBe(300);
  });

  it("reports empty once the layer has gone out", async () => {
    frame(5, 1000, [{ at: 1000, m: { t: "state", layerId: "l1", state: "out" } }]);
    await reply(7);
    frame(6, 5000);
    const d = await reply(8);
    expect(d).toMatchObject({ t: "drawn", k: 6, empty: true, next: null });
  });
});
