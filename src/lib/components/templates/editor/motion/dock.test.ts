import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { MotionDoc } from "$lib/types";

const pick = vi.hoisted(() => ({ result: null as { path: number[] | null; name: string | null } | null }));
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
  }
  return { ...real, PreviewBridge };
});

import MotionDock from "./MotionDock.svelte";

const HTML = `<div class="root"><div class="plate" data-anim="plate">{{name}}</div><ul><li data-each="rows" data-anim="row">{{.t}}</li></ul><i class="logo"></i></div>`;

function mount(motion: MotionDoc | null, html = HTML) {
  const onchange = vi.fn();
  const onhtml = vi.fn();
  const r = render(MotionDock, {
    motion,
    readHtml: () => html,
    htmlRev: 0,
    textKeys: new Set(["name"]),
    frame: null,
    origin: "http://127.0.0.1:7770",
    onchange,
    onhtml,
  });
  return { ...r, onchange, onhtml };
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
