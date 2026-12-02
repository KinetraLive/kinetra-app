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
