import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { TemplateLook } from "$lib/types";

const api = vi.hoisted(() => ({ getTemplateLook: vi.fn() }));
vi.mock("$lib/api/templates", () => api);
const thumbs = vi.hoisted(() => ({ renderThumb: vi.fn() }));
vi.mock("../editor/thumbs", () => thumbs);
vi.mock("../gallery/presets", () => ({ sampleValues: async () => ({ name: "Ada Lovelace" }) }));

import { FONT_WAIT_MS, startCardThumbs } from "./card-thumbs";
import { HOVER_DELAY_MS } from "../hover-preview";

/** A fake IntersectionObserver: `show(el)` reports el as visible to whoever observes it. */
const io = vi.hoisted(() => {
  const observers = new Set<{ cb: IntersectionObserverCallback; els: Set<Element> }>();
  class FakeIO {
    o: { cb: IntersectionObserverCallback; els: Set<Element> };
    constructor(cb: IntersectionObserverCallback) {
      this.o = { cb, els: new Set() };
      observers.add(this.o);
    }
    observe(el: Element) {
      this.o.els.add(el);
    }
    unobserve(el: Element) {
      this.o.els.delete(el);
    }
    disconnect() {
      observers.delete(this.o);
    }
  }
  const show = (...els: Element[]) => {
    for (const o of observers) {
      const seen = els.filter((e) => o.els.has(e));
      if (seen.length) o.cb(seen.map((target) => ({ target, isIntersecting: true }) as IntersectionObserverEntry), {} as IntersectionObserver);
    }
  };
  return { FakeIO, show, observers };
});

const look = (id: string, css = ""): TemplateLook => ({
  id,
  updatedAt: "r1",
  preset: null,
  variant: "default",
  fields: [],
  variables: [],
  vars: {},
  html: `<div>${id}</div>`,
  css,
});

let grid: HTMLElement;
let stop: () => void;

function card(id: string, rev = "r1"): HTMLElement {
  const c = document.createElement("div");
  c.dataset.templateId = id;
  c.innerHTML = `<span data-thumb="${id}" data-rev="${rev}"></span><span class="name">${id}</span>`;
  grid.append(c);
  return c;
}
const slot = (c: HTMLElement) => c.querySelector<HTMLElement>("[data-thumb]")!;
/** renderThumb calls for a slot: the `play` flag of each. */
const plays = (c: HTMLElement) => thumbs.renderThumb.mock.calls.filter((x) => x[0] === slot(c)).map((x) => !!x[4]?.play);

describe("card thumbnails", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal("IntersectionObserver", io.FakeIO);
    thumbs.renderThumb.mockReset();
    api.getTemplateLook.mockReset();
    api.getTemplateLook.mockImplementation(async (id: string) => look(id));
    grid = document.createElement("div");
    document.body.append(grid);
  });
  afterEach(() => {
    stop?.();
    grid.remove();
    document.head.querySelectorAll("link[data-template-font]").forEach((l) => l.remove());
    delete (document as { fonts?: unknown }).fonts;
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("draws each card once when it comes into view, frozen, a frame's budget at a time; redraws a changed template", async () => {
    const a = card("a");
    const b = card("b");
    stop = startCardThumbs(grid, { fontBase: () => null });
    expect(thumbs.renderThumb).not.toHaveBeenCalled();
    io.show(slot(a), slot(b));
    await vi.advanceTimersByTimeAsync(50);
    expect(plays(a)).toEqual([false]);
    expect(plays(b)).toEqual([false]);
    // Seen again: not drawn again (and not even observed any more).
    io.show(slot(a));
    await vi.advanceTimersByTimeAsync(50);
    expect(plays(a)).toEqual([false]);
    // The template changed: observed again and redrawn with the new look.
    api.getTemplateLook.mockImplementation(async (id: string) => ({ ...look(id), html: "<p>new</p>" }));
    slot(a).dataset.rev = "r2";
    await vi.advanceTimersByTimeAsync(0);
    io.show(slot(a));
    await vi.advanceTimersByTimeAsync(50);
    expect(plays(a)).toEqual([false, false]);
    expect(thumbs.renderThumb.mock.calls.at(-1)?.[1].html).toBe("<p>new</p>");
    // A card added later is observed too.
    const c = card("c");
    await vi.advanceTimersByTimeAsync(0);
    io.show(slot(c));
    await vi.advanceTimersByTimeAsync(50);
    expect(plays(c)).toEqual([false]);
  });

  it("asks for the visible cards' looks in one tick", async () => {
    const cards = ["x", "y", "z"].map((id) => card(id));
    stop = startCardThumbs(grid, { fontBase: () => null });
    io.show(...cards.map(slot));
    expect(api.getTemplateLook.mock.calls.map((x) => x[0])).toEqual(["x", "y", "z"]);
  });

  it("plays after the pointer rests 300 ms, one at a time, and leaving puts the frozen look back with no timer left", async () => {
    const a = card("a");
    const b = card("b");
    stop = startCardThumbs(grid, { fontBase: () => null });
    io.show(slot(a), slot(b));
    await vi.advanceTimersByTimeAsync(50);
    thumbs.renderThumb.mockClear();

    // Passing over a card plays nothing.
    slot(a).dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    await vi.advanceTimersByTimeAsync(HOVER_DELAY_MS - 1);
    a.querySelector(".name")!.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    grid.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    await vi.advanceTimersByTimeAsync(HOVER_DELAY_MS);
    expect(plays(a)).toEqual([]);

    // Resting plays it once.
    a.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    await vi.advanceTimersByTimeAsync(HOVER_DELAY_MS);
    expect(plays(a)).toEqual([true]);
    // Another card: the first is frozen again at once, the second plays after its delay.
    b.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    await vi.advanceTimersByTimeAsync(0);
    expect(plays(a)).toEqual([true, false]);
    await vi.advanceTimersByTimeAsync(HOVER_DELAY_MS);
    expect(plays(b)).toEqual([true]);
    // Leaving the grid: frozen, nothing scheduled.
    grid.dispatchEvent(new PointerEvent("pointerleave"));
    await vi.advanceTimersByTimeAsync(0);
    expect(plays(b)).toEqual([true, false]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("plays nothing with reduced motion", async () => {
    vi.stubGlobal("matchMedia", (q: string) => ({ matches: q.includes("reduce"), media: q }) as MediaQueryList);
    const a = card("a");
    stop = startCardThumbs(grid, { fontBase: () => null });
    a.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    await vi.advanceTimersByTimeAsync(HOVER_DELAY_MS * 3);
    expect(plays(a)).toEqual([]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("loads the template's curated fonts from the output server for the card that plays, waiting at most a moment", async () => {
    const load = vi.fn(async () => []);
    Object.defineProperty(document, "fonts", { value: { load }, configurable: true });
    api.getTemplateLook.mockImplementation(async (id: string) =>
      look(id, `.n{font-family:"Barlow"} .t{font:600 20px "Instrument Sans"}`),
    );
    const a = card("f");
    stop = startCardThumbs(grid, { fontBase: () => "http://127.0.0.1:7770" });
    a.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    await vi.advanceTimersByTimeAsync(0);
    const links = [...document.head.querySelectorAll<HTMLLinkElement>("link[data-template-font]")];
    // Barlow from the server; Instrument Sans is the app's own font and never redeclared.
    expect(links.map((l) => l.getAttribute("href"))).toEqual(["http://127.0.0.1:7770/fonts/barlow.css"]);
    // The stylesheet never loads here: it plays anyway once the font wait is over.
    await vi.advanceTimersByTimeAsync(HOVER_DELAY_MS);
    expect(plays(a)).toEqual([]);
    await vi.advanceTimersByTimeAsync(FONT_WAIT_MS);
    expect(plays(a)).toEqual([true]);
    expect(vi.getTimerCount()).toBe(0);
  });
});
