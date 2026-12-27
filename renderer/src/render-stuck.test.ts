// Render mode with loads that never finish or fail (#61): the job never hangs. A load still
// running LOAD_CAP into a frame is given up with a warning naming it, and the page goes on as the
// live page would; a failed load counts as finished. A file of its own: `render()` replaces the
// page's timers and clock for good.
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import type { ScreenInfo, WireLayer } from "./protocol";
import { VClock, render } from "./render";

const CAP = 300;

describe("render mode, loads that never finish or fail", () => {
  const screen: ScreenInfo = { id: "__render", name: "Render", width: 1920, height: 1080, background: "transparent" };
  const stuck: WireLayer = {
    id: "l1",
    z: 1,
    templateRev: 1,
    html: '<div class="lt"><span class="name">{{name}}</span></div>',
    css: '.lt{font-family:"Oswald",sans-serif}',
    fields: { name: "Ada" },
    fieldTypes: { name: "text" },
    state: "out",
  };
  const broken: WireLayer = {
    id: "l2",
    z: 2,
    templateRev: 1,
    html: '<div class="b"><img class="i" src="{{logo}}"></div>',
    css: "",
    fields: { logo: "/assets/missing.png" },
    fieldTypes: { logo: "image" },
    state: "out",
  };
  const real = { st: window.setTimeout, ct: window.clearTimeout, now: Date.now, pnow: performance.now };
  const had = Object.getOwnPropertyDescriptor(document, "fonts");
  const hadDecode = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, "decode");
  const clock = new VClock();
  const out = () => (window as unknown as { __kinetraOut: Record<string, unknown>[] }).__kinetraOut;
  const send = (o: object) => (window as unknown as { __kinetraRender: (s: string) => void }).__kinetraRender(JSON.stringify(o));
  const drawn = async (k: number) => {
    for (let i = 0; i < 2000; i++) {
      const d = out().find((r) => r.t == "drawn" && r.k == k);
      if (d) return d;
      await new Promise((r) => real.st(r, 5));
    }
    throw new Error(`frame ${k} never drawn`);
  };
  const warnings = () => out().filter((r) => r.t == "warning").map((r) => String(r.message));
  const shadow = (cls: string) =>
    [...(document.querySelector("div")?.querySelector("div")?.children ?? [])]
      .map((h) => h.shadowRoot?.querySelector(cls))
      .find(Boolean);
  let decodes = 0;

  beforeAll(async () => {
    // The image field makes the page load the lazy media chunk. Load it here first, so the 300 ms
    // limit below measures only the font and image, not the chunk's first import under load.
    await import("./media");
    // The Oswald face never loads; its stylesheet does. The missing image fails at once.
    Object.defineProperty(document, "fonts", {
      configurable: true,
      value: { status: "loading", ready: Promise.resolve(), load: () => new Promise(() => {}) },
    });
    new MutationObserver(() => {
      for (const l of document.head.querySelectorAll<HTMLLinkElement>("link[data-font]"))
        if (!l.dataset.seen) {
          l.dataset.seen = "1";
          // At once (a microtask), not on a real timer: under a loaded machine a timer could
          // fire after the 300 ms limit and the stylesheet would be given up as well.
          queueMicrotask(() => l.onload?.(new Event("load")));
        }
    }).observe(document.head, { childList: true });
    Object.defineProperty(HTMLImageElement.prototype, "decode", {
      configurable: true,
      value: () => (decodes++, Promise.reject(new Error("EncodingError"))),
    });
    render(clock, CAP);
  });
  afterAll(() => {
    window.setTimeout = real.st;
    window.clearTimeout = real.ct;
    Date.now = real.now;
    performance.now = real.pnow;
    if (had) Object.defineProperty(document, "fonts", had);
    else delete (document as unknown as { fonts?: unknown }).fonts;
    if (hadDecode) Object.defineProperty(HTMLImageElement.prototype, "decode", hadDecode);
    else delete (HTMLImageElement.prototype as unknown as { decode?: unknown }).decode;
    document.body.replaceChildren();
  });

  it("a failed image counts as loaded: no wait, no warning", async () => {
    send({ t: "job", w: 1920, h: 1080, start: 0 });
    const t0 = real.now();
    send({
      t: "frame",
      k: 0,
      at: 0,
      msgs: [
        { at: 0, m: { t: "snapshot", screen, layers: [broken] } },
        { at: 0, m: { t: "state", layerId: "l2", state: "in" } },
      ],
    });
    await drawn(0);
    expect(real.now() - t0).toBeLessThan(CAP);
    expect(decodes).toBeGreaterThan(0);
    expect(warnings()).toEqual([]);
  });

  it("a font that never loads: the job goes on after the limit, names it, and plays in after the font wait as on air", async () => {
    send({
      t: "frame",
      k: 1,
      at: 40,
      msgs: [
        { at: 40, m: { t: "snapshot", screen, layers: [broken, stuck] } },
        { at: 40, m: { t: "state", layerId: "l1", state: "in" } },
      ],
    });
    const d1 = await drawn(1);
    expect(warnings()).toHaveLength(1);
    expect(warnings()[0]).toContain('"Oswald"');
    expect(warnings()[0]).toContain(`${CAP / 1000} s`);
    // Still waiting for its font, as on air: the font wait (1.5 s) ends at 1540.
    expect(shadow(".lt")?.getAttribute("data-state")).not.toBe("in");
    expect(d1.next).toBe(1540);
    // Given up for good: the next frames don't wait for it again, and say nothing more.
    const t0 = real.now();
    send({ t: "frame", k: 39, at: 1560, msgs: [] });
    await drawn(39);
    expect(real.now() - t0).toBeLessThan(CAP);
    expect(shadow(".lt")?.getAttribute("data-state")).toBe("in");
    expect(warnings()).toHaveLength(1);
  });
});
