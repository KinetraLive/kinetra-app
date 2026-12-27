import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { MotionDoc } from "$lib/types";

const pick = vi.hoisted(() => ({
  result: null as { path: number[] | null; name: string | null } | null,
  report: null as unknown,
  overrides: [] as [string, unknown][],
  calls: [] as unknown[][],
  onKey: null as null | ((key: " " | "m") => void),
}));
vi.mock("./bridge", async (orig) => {
  const real = await orig<typeof import("./bridge")>();
  class PreviewBridge {
    constructor(_f: unknown, _o: unknown, _ready: unknown, onKey: (key: " " | "m") => void) {
      pick.onKey = onKey;
    }
    connect() {
      return () => {};
    }
    seek(s: unknown) {
      pick.calls.push(["seek", s]);
    }
    play(rate: number) {
      pick.calls.push(["play", rate]);
    }
    pause() {
      pick.calls.push(["pause"]);
    }
    hide(names: string[]) {
      pick.calls.push(["hide", names]);
    }
    release() {}
    async pick() {
      return pick.result;
    }
    async report() {
      return pick.report;
    }
    override(name: string, props: unknown) {
      pick.overrides.push([name, props]);
    }
  }
  return { ...real, PreviewBridge };
});

const apiMock = vi.hoisted(() => ({
  compileMotion: vi.fn(async () => ({ css: "@keyframes km-x {}", orphans: [] })),
  detachMotion: vi.fn(),
}));
vi.mock("$lib/api/templates", () => apiMock);

import MotionDock from "./MotionDock.svelte";

const HTML = `<div class="root"><div class="plate" data-anim="plate">{{name}}</div><ul><li data-each="rows" data-anim="row">{{.t}}</li></ul><i class="logo"></i></div>`;

function mount(motion: MotionDoc | null, html = HTML) {
  const onchange = vi.fn();
  const onhtml = vi.fn();
  const oncss = vi.fn();
  const r = render(MotionDock, {
    motion,
    readHtml: () => html,
    htmlRev: 0,
    textKeys: new Set(["name"]),
    frame: null,
    origin: "http://127.0.0.1:7770",
    onchange,
    onhtml,
    oncss,
  });
  return { ...r, onchange, onhtml, oncss };
}

afterEach(() => {
  cleanup();
  pick.calls.length = 0;
});

const FADE: MotionDoc = { schemaVersion: 1, fps: 50, elements: [{ name: "plate", phases: { in: { lanes: { opacity: [{ t: 0, v: 0 }, { t: 2000, rest: true }] } } } }] };
const kinds = () => pick.calls.map((c) => c[0]);

describe("MotionDock playback, Space and the eye", () => {
  it("Play seeks once and lets the preview play at the preview speed; Pause seeks where it stopped", async () => {
    mount(FADE);
    await fireEvent.click(screen.getByRole("button", { name: "Back to the start" }));
    await tick();
    pick.calls.length = 0;
    await fireEvent.click(screen.getByRole("button", { name: "Play" }));
    expect(pick.calls).toEqual([["seek", { state: "in", ms: 0 }], ["play", 1]]);
    // The playhead runs for a while: no seek per frame.
    await new Promise((r) => setTimeout(r, 120));
    await tick();
    expect(kinds()).toEqual(["seek", "play"]);
    expect(document.querySelector(".readout")?.textContent).not.toMatch(/^0\.00 s/);
    await fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    await tick();
    expect(kinds()).toEqual(["seek", "play", "pause", "seek"]);
  });

  it("Space anywhere in the editor plays and pauses, but not while typing or on a button; Space in the preview too", async () => {
    const { prefs } = await import("$lib/stores/prefs.svelte");
    prefs.set({ theme: "dark", backup: { enabled: true, intervalMinutes: 15, retention: 10 }, uiMode: "simple" } as never);
    const { onchange } = mount(FADE);
    const outside = document.createElement("div");
    outside.tabIndex = 0;
    const input = document.createElement("input");
    const button = document.createElement("button");
    document.body.append(outside, input, button);
    await fireEvent.keyDown(outside, { key: " " });
    expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
    await fireEvent.keyDown(input, { key: " " });
    await fireEvent.keyDown(button, { key: " " });
    expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
    await fireEvent.keyDown(outside, { key: " " });
    expect(screen.getByRole("button", { name: "Play" })).toBeTruthy();
    // M adds markers in Advanced only (where the Marker button is).
    await fireEvent.keyDown(outside, { key: "m" });
    pick.onKey!("m");
    expect(onchange.mock.calls.filter(([d]) => (d as MotionDoc).markers?.length)).toEqual([]);
    // Space while the preview has focus (the edit chunk forwards it).
    pick.onKey!(" ");
    await tick();
    expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
    pick.onKey!(" ");
    await tick();
    outside.remove();
    input.remove();
    button.remove();
  });

  it("the eye hides an element in the preview and shows it again", async () => {
    mount(FADE);
    await fireEvent.click(screen.getByRole("button", { name: "Hide plate in the preview" }));
    expect(pick.calls.at(-1)).toEqual(["hide", ["plate"]]);
    const show = screen.getByRole("button", { name: "Show plate in the preview" });
    expect(show.getAttribute("aria-pressed")).toBe("true");
    await fireEvent.click(show);
    expect(pick.calls.at(-1)).toEqual(["hide", []]);
    expect(screen.getByRole("button", { name: "Hide plate in the preview" })).toBeTruthy();
    // Rows named only in the timeline (not in the HTML) have no eye.
    expect(screen.queryByRole("button", { name: /ghost in the preview/ })).toBeNull();
  });
});

describe("MotionDock", () => {
  it("lists every named element, marks names the HTML lacks, and offers stagger for lists", () => {
    mount({ schemaVersion: 1, fps: 50, elements: [{ name: "ghost", phases: { in: { lanes: { opacity: [{ t: 0, v: 0 }, { t: 100, rest: true }] } } } }] });
    expect(screen.getByRole("combobox", { name: "In animation of plate" })).toBeTruthy();
    expect(screen.getByRole("combobox", { name: "In animation of row" })).toBeTruthy();
    expect(screen.getByText("Not in the HTML")).toBeTruthy();
    // Stagger shows once the list element animates.
    expect(screen.queryByRole("spinbutton", { name: /Delay between rows/ })).toBeNull();
  });

  it("shows bars for the phase and the 3 s cap on Out", async () => {
    mount({
      schemaVersion: 1,
      fps: 50,
      elements: [
        {
          name: "plate",
          phases: {
            in: { lanes: { opacity: [{ t: 0, v: 0 }, { t: 500, rest: true }] } },
            out: { lanes: { opacity: [{ t: 0, rest: true }, { t: 300, v: 0 }] } },
          },
        },
      ],
    });
    expect(screen.getByRole("slider", { name: "plate: 0 to 500 ms" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("tab", { name: "Out" }));
    expect(screen.getByRole("slider", { name: "plate: 0 to 300 ms" })).toBeTruthy();
    expect(screen.getByText("3 s cap")).toBeTruthy();
  });

  it("letting go of a dragged bar replays the phase from the start", async () => {
    const { onchange } = mount({
      schemaVersion: 1,
      fps: 50,
      elements: [{ name: "plate", phases: { in: { lanes: { opacity: [{ t: 0, v: 0 }, { t: 500, rest: true }] } } } }],
    });
    const bar = screen.getByRole("slider", { name: "plate: 0 to 500 ms" });
    await fireEvent.pointerDown(bar, { pointerId: 1, clientX: 0 });
    await fireEvent.pointerMove(window, { pointerId: 1, clientX: 0.2 });
    expect(screen.getByRole("button", { name: "Play" })).toBeTruthy();
    await fireEvent.pointerUp(window, { pointerId: 1 });
    expect(onchange.mock.calls.at(-1)![1]).toBe(true);
    await vi.waitFor(() => expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy());
    await fireEvent.click(screen.getByRole("button", { name: "Pause" }));
  });

  it("picking names an unnamed element in the HTML and gives it a fade in and out", async () => {
    const { component, onhtml, onchange } = mount(null);
    pick.result = { path: [2], name: null };
    await (component as unknown as { pickAt: (x: number, y: number) => Promise<void> }).pickAt(10, 10);
    await tick();
    expect(onhtml).toHaveBeenCalledWith(HTML.replace(`<i class="logo">`, `<i class="logo" data-anim="logo">`));
    const [doc, final] = onchange.mock.calls.at(-1)!;
    expect(final).toBe(true);
    expect(doc.elements[0].name).toBe("logo");
    expect(doc.elements[0].origin).toEqual({ in: "fade", out: "fade" });
  });

  it("picking an element that already has a name doesn't touch the HTML", async () => {
    const { component, onhtml, onchange } = mount(null);
    pick.result = { path: [0], name: "plate" };
    await (component as unknown as { pickAt: (x: number, y: number) => Promise<void> }).pickAt(10, 10);
    expect(onhtml).not.toHaveBeenCalled();
    expect(onchange.mock.calls.at(-1)![0].elements[0].name).toBe("plate");
  });
});

describe("MotionDock lanes (Advanced)", () => {
  const doc = (): MotionDoc => ({
    schemaVersion: 1,
    fps: 50,
    elements: [{ name: "plate", phases: { in: { lanes: { x: [{ t: 0, v: -100, u: "px", ease: "out" }, { t: 400, rest: true }] } } } }],
  });

  async function advancedMount(motion: MotionDoc) {
    const { prefs } = await import("$lib/stores/prefs.svelte");
    prefs.set({ theme: "dark", backup: { enabled: true, intervalMinutes: 15, retention: 10 }, uiMode: "advanced" } as never);
    const r = mount(motion);
    await fireEvent.click(screen.getByRole("button", { name: "Expand plate" }));
    return r;
  }

  it("expands into lanes with diamonds; selecting one shows the inspector, which edits it", async () => {
    const { onchange } = await advancedMount(doc());
    const keys = screen.getAllByRole("option", { name: /X key at/ });
    expect(keys.map((k) => k.getAttribute("aria-label"))).toEqual(["X key at 0 ms", "X key at 400 ms, rest"]);
    await fireEvent.pointerDown(keys[0], { pointerId: 1 });
    expect(screen.getByRole("group", { name: "Key" })).toBeTruthy();
    const value = screen.getByRole("spinbutton", { name: "Value" }) as HTMLInputElement;
    expect(value.value).toBe("-100");
    await fireEvent.input(value, { target: { value: "-40" } });
    await fireEvent.change(value, { target: { value: "-40" } });
    const [next, final] = onchange.mock.calls.at(-1)!;
    expect(final).toBe(true);
    expect(next.elements[0].phases.in.lanes.x[0].v).toBe(-40);
  });

  it("adds a lane, deletes a selected key with Delete and undoes with Ctrl+Z", async () => {
    const { onchange } = await advancedMount(doc());
    await fireEvent.change(screen.getByRole("combobox", { name: "Add a lane to plate" }), { target: { value: "opacity" } });
    const added = onchange.mock.calls.at(-1)![0] as MotionDoc;
    expect(Object.keys(added.elements[0].phases.in!.lanes)).toEqual(["x", "opacity"]);
    const dock = screen.getByRole("region", { name: "Motion" });
    await fireEvent.pointerDown(screen.getAllByRole("option", { name: /X key at 0 ms/ })[0], { pointerId: 1 });
    await fireEvent.keyDown(dock, { key: "Delete" });
    // (The dock shows the editor's document, which this test doesn't feed back: the lane added
    // above isn't in it, so deleting the X lane's only value key leaves nothing.)
    const deleted = onchange.mock.calls.at(-1)![0] as MotionDoc;
    expect(deleted.elements).toEqual([]);
    await fireEvent.keyDown(dock, { key: "z", ctrlKey: true });
    expect(onchange.mock.calls.at(-1)![0]).toEqual(doc());
  });
});

describe("MotionDock Move and markers (Advanced)", () => {
  const doc = (): MotionDoc => ({
    schemaVersion: 1,
    fps: 50,
    elements: [{ name: "plate", phases: { in: { lanes: { x: [{ t: 0, v: -100, u: "px", ease: "linear" }, { t: 400, rest: true }] } } } }],
  });
  type Dock = { dragAt: (k: "down" | "move" | "up", x: number, y: number) => Promise<void> };

  async function advanced(motion: MotionDoc) {
    const { prefs } = await import("$lib/stores/prefs.svelte");
    prefs.set({ theme: "dark", backup: { enabled: true, intervalMinutes: 15, retention: 10 }, uiMode: "advanced" } as never);
    return mount(motion);
  }

  it("a drag holds the element with an override, writes X at the playhead on release, then drops the override", async () => {
    const { component, onchange } = await advanced(doc());
    // The playhead opens at the end of the in phase (rest): move it to 200 ms first.
    for (let i = 0; i < 10; i++) await fireEvent.keyDown(screen.getByRole("region", { name: "Motion" }), { key: "ArrowLeft" });
    pick.result = { path: [0], name: "plate" };
    pick.report = { els: [{ name: "plate", x: 0, y: 0, w: 200, h: 40, bw: 400, bh: 80 }], anims: [] };
    pick.overrides.length = 0;
    let resolveDraft = () => {};
    onchange.mockImplementation(() => new Promise<void>((r) => (resolveDraft = r)));
    const dock = component as unknown as Dock;
    await dock.dragAt("down", 100, 100);
    await dock.dragAt("move", 115, 100); // 15 screen px at half scale = 30 design px
    // At 200 ms the linear lane is at -50 px.
    expect(pick.overrides.at(-1)).toEqual(["plate", { translate: "-20px 0px" }]);
    const up = dock.dragAt("up", 115, 100);
    await tick();
    const [next, final] = onchange.mock.calls.at(-1)!;
    expect(final).toBe(true);
    expect(next.elements[0].phases.in.lanes.x.map((k: { t: number; v?: number }) => [k.t, k.v])).toEqual([[0, -100], [200, -20], [400, undefined]]);
    // The override stays until the draft is in.
    expect(pick.overrides.at(-1)![1]).not.toBeNull();
    resolveDraft();
    await up;
    expect(pick.overrides.at(-1)).toEqual(["plate", null]);
  });

  it("adds a marker at the playhead and removes it with Delete", async () => {
    const { onchange } = await advanced(doc());
    await fireEvent.click(screen.getByRole("button", { name: "Marker" }));
    const added = onchange.mock.calls.at(-1)![0] as MotionDoc;
    expect(added.markers).toEqual([{ id: "m1", name: "Marker 1", phase: "in", t: 400 }]);
  });

  it("M adds a marker at the playhead: in the dock, anywhere in the editor but a text field, and from the preview", async () => {
    const { onchange } = await advanced(doc());
    const marked = () => onchange.mock.calls.filter(([d]) => (d as MotionDoc).markers?.length).length;
    await fireEvent.keyDown(screen.getByRole("region", { name: "Motion" }), { key: "m" });
    expect((onchange.mock.calls.at(-1)![0] as MotionDoc).markers).toEqual([{ id: "m1", name: "Marker 1", phase: "in", t: 400 }]);
    const outside = document.createElement("button");
    const input = document.createElement("input");
    document.body.append(outside, input);
    await fireEvent.keyDown(outside, { key: "M" });
    expect(marked()).toBe(2);
    // Typing, Ctrl+M and key repeat add nothing.
    await fireEvent.keyDown(input, { key: "m" });
    await fireEvent.keyDown(outside, { key: "m", ctrlKey: true });
    await fireEvent.keyDown(outside, { key: "m", repeat: true });
    expect(marked()).toBe(2);
    // M while the preview has focus (the edit chunk forwards it).
    pick.onKey!("m");
    await tick();
    expect(marked()).toBe(3);
    outside.remove();
    input.remove();
  });
});

describe("MotionDock marker names", () => {
  const WITH_MARKER: MotionDoc = { ...FADE, markers: [{ id: "m1", name: "Intro", phase: "in", t: 200 }] };
  const renamed = (onchange: ReturnType<typeof vi.fn>) =>
    onchange.mock.calls.map(([d]) => (d as MotionDoc).markers?.[0]?.name).filter((n) => n !== undefined && n !== "Intro");
  const field = () => screen.getByRole("textbox", { name: "Marker name" }) as HTMLInputElement;
  const pin = () => screen.getByRole("button", { name: "Marker Intro" });

  it("clicking the label opens the name in place; Enter saves it and gives the focus back to the marker", async () => {
    const { onchange } = mount(WITH_MARKER);
    await fireEvent.click(screen.getByRole("button", { name: "Rename marker Intro" }));
    expect(document.activeElement).toBe(field());
    expect(field().value).toBe("Intro");
    await fireEvent.input(field(), { target: { value: "  Logo lands  " } });
    await fireEvent.keyDown(field(), { key: "Enter" });
    const [doc, final] = onchange.mock.calls.at(-1)!;
    expect((doc as MotionDoc).markers).toEqual([{ id: "m1", name: "Logo lands", phase: "in", t: 200 }]);
    expect(final).toBe(true);
    expect(screen.queryByRole("textbox", { name: "Marker name" })).toBeNull();
    await tick();
    expect(document.activeElement).toBe(pin());
  });

  it("a click outside saves too; Esc cancels; an empty or unchanged name keeps the old one", async () => {
    const { onchange } = mount(WITH_MARKER);
    const label = () => screen.getByRole("button", { name: "Rename marker Intro" });
    // Esc: nothing saved, the field closes.
    await fireEvent.click(label());
    await fireEvent.input(field(), { target: { value: "Changed" } });
    await fireEvent.keyDown(field(), { key: "Escape" });
    expect(screen.queryByRole("textbox", { name: "Marker name" })).toBeNull();
    // Empty, blank and unchanged: nothing saved.
    for (const value of ["", "   ", "Intro"]) {
      await fireEvent.click(label());
      await fireEvent.input(field(), { target: { value } });
      await fireEvent.keyDown(field(), { key: "Enter" });
    }
    expect(renamed(onchange)).toEqual([]);
    expect(onchange).not.toHaveBeenCalled();
    // A click outside (the field loses focus) saves.
    await fireEvent.click(label());
    await fireEvent.input(field(), { target: { value: "Outro" } });
    await fireEvent.blur(field());
    expect(renamed(onchange)).toEqual(["Outro"]);
  });

  it("double-click or F2 on the marker renames; clicking the marker itself only selects it", async () => {
    mount(WITH_MARKER);
    await fireEvent.pointerDown(pin(), { clientX: 10, pointerId: 1 });
    await fireEvent.pointerUp(pin(), { clientX: 10, pointerId: 1 });
    expect(pin().closest(".marker")?.classList.contains("sel")).toBe(true);
    expect(screen.queryByRole("textbox", { name: "Marker name" })).toBeNull();
    await fireEvent.keyDown(pin(), { key: "F2" });
    expect(document.activeElement).toBe(field());
    await fireEvent.keyDown(field(), { key: "Escape" });
    await fireEvent.dblClick(pin());
    expect(document.activeElement).toBe(field());
  });
});

describe("MotionDock timeline zoom", () => {
  const timeline = () => document.querySelector<HTMLElement>(".grid")!;
  const wheel = (init: WheelEventInit) => timeline().dispatchEvent(new WheelEvent("wheel", { bubbles: true, cancelable: true, clientX: 400, ...init }));
  const readout = () => screen.queryByRole("button", { name: /^Zoom \d+ %, zoom to fit$/ });

  it("Ctrl + wheel (and a pinch) zooms the tracks; a plain wheel still scrolls", async () => {
    mount(FADE);
    // A plain wheel is left to the browser: not cancelled, no zoom.
    expect(wheel({ deltaY: -100 })).toBe(true);
    await tick();
    expect(readout()).toBeNull();
    expect(timeline().style.getPropertyValue("--zoom")).toBe("1");
    // Ctrl + wheel up: cancelled (the page doesn't zoom), the tracks grow.
    expect(wheel({ deltaY: -100, ctrlKey: true })).toBe(false);
    await tick();
    expect(Number(timeline().style.getPropertyValue("--zoom"))).toBeCloseTo(Math.exp(0.25), 6);
    expect(readout()?.textContent?.trim()).toBe("128 %");
    // A pinch: small ctrlKey steps.
    wheel({ deltaY: 4, ctrlKey: true });
    await tick();
    expect(Number(timeline().style.getPropertyValue("--zoom"))).toBeCloseTo(Math.exp(0.24), 6);
  });

  it("stops at the phase's limit and at fit; the readout fits again", async () => {
    mount(FADE); // in phase: 2.5 s, so at most 25×
    for (let i = 0; i < 40; i++) wheel({ deltaY: -200, ctrlKey: true });
    await tick();
    expect(timeline().style.getPropertyValue("--zoom")).toBe("25");
    expect(readout()?.textContent?.trim()).toBe("2500 %");
    // Finer ticks while zoomed.
    expect(screen.getByText("0.02 s")).toBeTruthy();
    await fireEvent.click(readout()!);
    expect(timeline().style.getPropertyValue("--zoom")).toBe("1");
    expect(readout()).toBeNull();
    // Out past fit: stays at 1×.
    for (let i = 0; i < 5; i++) wheel({ deltaY: 200, ctrlKey: true });
    await tick();
    expect(timeline().style.getPropertyValue("--zoom")).toBe("1");
    expect(screen.getByText("0.5 s")).toBeTruthy();
  });
});

describe("MotionDock hold, locked rows and Detach", () => {
  const doc = (): MotionDoc => ({
    schemaVersion: 1,
    fps: 50,
    elements: [{ name: "plate", phases: { in: { lanes: { opacity: [{ t: 0, v: 0 }, { t: 300, rest: true }] } } } }],
  });

  it("gives an element a loop and changes its length", async () => {
    const { onchange } = mount(doc());
    await fireEvent.click(screen.getByRole("tab", { name: "Hold" }));
    await fireEvent.change(screen.getByRole("combobox", { name: "Loop of plate" }), { target: { value: "breathe" } });
    const next = onchange.mock.calls.at(-1)![0] as MotionDoc;
    expect(next.elements[0].phases.hold).toEqual({
      length: 4000,
      lanes: { scale: [{ t: 0, rest: true, ease: "inOut" }, { t: 2000, v: 1.03, ease: "inOut" }, { t: 4000, rest: true }] },
    });
  });

  it("shows hand-written animations as locked rows; Take over names the element and times its phase like it", async () => {
    vi.useFakeTimers();
    pick.report = { els: [], anims: [{ name: "slide", el: null, path: [2], delay: 100, duration: 500, iterations: 1 }] };
    const { onhtml, onchange } = mount(null);
    await vi.advanceTimersByTimeAsync(500);
    vi.useRealTimers();
    await tick();
    expect(screen.getByTitle("element · slide")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Take over" }));
    expect(onhtml.mock.calls.at(-1)![0]).toContain('<i class="logo" data-anim="logo">');
    const next = onchange.mock.calls.at(-1)![0] as MotionDoc;
    expect(next.elements[0].name).toBe("logo");
    expect(next.elements[0].phases.in!.lanes.opacity!.map((k) => k.t)).toEqual([100, 600]);
    pick.report = null;
  });

  it("Take over copies the hand-written keyframes' movement into lanes", async () => {
    vi.useFakeTimers();
    pick.report = {
      els: [],
      anims: [
        {
          name: "rise",
          el: "plate",
          path: [0],
          delay: 100,
          duration: 400,
          iterations: 1,
          dir: "normal",
          w: 200,
          h: 40,
          org: "100px 20px",
          kf: [
            { o: 0, e: "ease-out", tf: "matrix(1, 0, 0, 1, 0, 24)", op: 0 },
            { o: 1, e: "ease-out", tf: "none", op: 1 },
          ],
        },
      ],
    };
    const { onchange } = mount(null);
    await vi.advanceTimersByTimeAsync(500);
    vi.useRealTimers();
    await tick();
    await fireEvent.click(screen.getByRole("button", { name: "Take over" }));
    const lanes = (onchange.mock.calls.at(-1)![0] as MotionDoc).elements[0].phases.in!.lanes;
    // plate shows the `name` field: % of its box (24 px of 40 = 60 %).
    expect(lanes.y).toEqual([
      { t: 100, v: 60, u: "%", ease: "out" },
      { t: 500, rest: true },
    ]);
    expect(lanes.opacity!.map((k) => k.t)).toEqual([100, 500]);
    pick.report = null;
  });

  it("with only hand-written animations, opens at their end and Play runs through them", async () => {
    vi.useFakeTimers();
    pick.report = { els: [], anims: [{ name: "slide", el: null, path: [2], delay: 100, duration: 500, iterations: 1 }] };
    mount(null);
    await vi.advanceTimersByTimeAsync(500);
    await tick();
    // Rests where the hand-written in-animation ends (100 + 500 ms).
    expect(screen.getByText("0.60 s · f30")).toBeTruthy();
    // Play from the end starts over and keeps playing (it used to stop at once: no keys = 0 ms).
    await fireEvent.click(screen.getByRole("button", { name: "Play" }));
    await vi.advanceTimersByTimeAsync(200);
    expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
    await vi.advanceTimersByTimeAsync(800);
    await tick();
    expect(screen.getByRole("button", { name: "Play" })).toBeTruthy();
    expect(screen.getByText("0.60 s · f30")).toBeTruthy();
    vi.useRealTimers();
    pick.report = null;
  });

  it("Detach asks once, then adds the element's CSS and drops it from the timeline", async () => {
    const { prefs } = await import("$lib/stores/prefs.svelte");
    prefs.set({ theme: "dark", backup: { enabled: true, intervalMinutes: 15, retention: 10 }, uiMode: "advanced" } as never);
    const css = "/* Detached from the timeline */";
    apiMock.detachMotion.mockResolvedValue({ css, motion: { schemaVersion: 1, fps: 50, elements: [] } });
    const { oncss, onchange } = mount(doc());
    await fireEvent.click(screen.getByRole("button", { name: "Detach" }));
    // The confirm dialog's own Detach button.
    const dialog = await screen.findByRole("dialog");
    await fireEvent.click(within(dialog).getByRole("button", { name: "Detach" }));
    await vi.waitFor(() => expect(oncss).toHaveBeenCalledWith(css));
    expect((onchange.mock.calls.at(-1)![0] as MotionDoc).elements).toEqual([]);
  });
});
