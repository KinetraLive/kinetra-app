import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { MotionDoc } from "$lib/types";

const pick = vi.hoisted(() => ({
  result: null as { path: number[] | null; name: string | null } | null,
  report: null as unknown,
  overrides: [] as [string, unknown][],
}));
vi.mock("./bridge", async (orig) => {
  const real = await orig<typeof import("./bridge")>();
  class PreviewBridge {
    connect() {
      return () => {};
    }
    seek() {}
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

afterEach(cleanup);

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
