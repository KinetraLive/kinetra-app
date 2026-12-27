// Render mode with fonts that take real time to load: the layer plays in at its message's virtual
// time however long the load takes, never when the load happens to land (#61). A file of its own:
// `render()` replaces the page's timers and clock for good.
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import type { ScreenInfo, WireLayer } from "./protocol";
import { VClock, render } from "./render";

describe("render mode, fonts still loading", () => {
  const screen: ScreenInfo = { id: "__render", name: "Render", width: 1920, height: 1080, background: "transparent" };
  const layer: WireLayer = {
    id: "l1",
    z: 1,
    templateRev: 1,
    html: '<div class="lt"><span class="name">{{name}}</span></div>',
    css: '.lt{font-family:"IBM Plex Sans",sans-serif}',
    fields: { name: "Ada" },
    fieldTypes: { name: "text" },
    state: "out",
  };
  const real = { st: window.setTimeout, ct: window.clearTimeout, now: Date.now, pnow: performance.now };
  const had = Object.getOwnPropertyDescriptor(document, "fonts");
  const clock = new VClock();
  const out = () => (window as unknown as { __kinetraOut: Record<string, unknown>[] }).__kinetraOut;
  const send = (o: object) => (window as unknown as { __kinetraRender: (s: string) => void }).__kinetraRender(JSON.stringify(o));
  const reply = async (n: number) => {
    for (let i = 0; i < 600 && out().length < n; i++) await new Promise((r) => real.st(r, 5));
    return out()[n - 1];
  };
  const root = () => document.querySelector("div")?.querySelector("div")?.firstElementChild?.shadowRoot?.querySelector(".lt");
  let loads = 0;

  beforeAll(() => {
    // jsdom loads neither stylesheets nor fonts: the stylesheet "loads" 80 ms (real) after it is
    // linked, each face 80 ms after it is asked for.
    Object.defineProperty(document, "fonts", {
      configurable: true,
      value: {
        status: "loaded",
        ready: Promise.resolve(),
        load: () => (loads++, new Promise((r) => real.st(r, 80))),
      },
    });
    new MutationObserver(() => {
      for (const l of document.head.querySelectorAll<HTMLLinkElement>("link[data-font]"))
        if (!l.dataset.seen) {
          l.dataset.seen = "1";
          real.st(() => l.onload?.(new Event("load")), 80);
        }
    }).observe(document.head, { childList: true });
    render(clock);
  });
  afterAll(() => {
    window.setTimeout = real.st;
    window.clearTimeout = real.ct;
    Date.now = real.now;
    performance.now = real.pnow;
    if (had) Object.defineProperty(document, "fonts", had);
    else delete (document as unknown as { fonts?: unknown }).fonts;
    document.body.replaceChildren();
  });

  it("plays in at the message's time, with nothing left waiting on the font cap", async () => {
    send({ t: "job", w: 1920, h: 1080, start: 0 });
    send({
      t: "frame",
      k: 0,
      at: 0,
      msgs: [
        { at: 0, m: { t: "snapshot", screen, layers: [layer] } },
        { at: 0, m: { t: "state", layerId: "l1", state: "in" } },
      ],
    });
    const d = await reply(2);
    expect(root()?.getAttribute("data-state")).toBe("in");
    // Before the fix the layer still waited here, and `next` was the 1.5 s font cap.
    expect(d).toMatchObject({ t: "drawn", k: 0, empty: false, next: null });
    expect(loads).toBeGreaterThan(0);
  });
});
