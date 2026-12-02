import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./app";
import { edit, path } from "./edit";
import type { ScreenInfo, WireLayer } from "./protocol";
import { Stage } from "./stage";

const screen: ScreenInfo = { id: "__preview", name: "Preview", width: 1920, height: 1080, background: "transparent" };

function layer(over: Partial<WireLayer> = {}): WireLayer {
  return {
    id: "template",
    z: 1,
    templateRev: 1,
    html: `<div class="root" data-anim="root"><div class="plate" data-anim="plate"><b>{{name}}</b></div><ul><li data-each="rows" data-anim="row">{{.t}}</li><li class="after">x</li></ul></div>`,
    css: "",
    fields: { name: "Ada", rows: JSON.stringify([{ t: "1" }, { t: "2" }, { t: "3" }]) },
    fieldTypes: { name: "text", rows: "list" },
    state: "in",
    ...over,
  };
}

/** A CSSAnimation stand-in (jsdom has neither the class nor getAnimations). */
class FakeAnim {
  currentTime: number | null = null;
  paused = false;
  constructor(readonly animationName: string, readonly effect: unknown) {}
  pause() {
    this.paused = true;
  }
  play() {
    this.paused = false;
  }
}

let anims: FakeAnim[] = [];
/** Message listeners each test's edit() added (removed after the test). */
const listeners: EventListener[] = [];
const add = window.addEventListener.bind(window);
const replies: unknown[] = [];
const fakeParent = { postMessage: (m: unknown) => replies.push(m) };

beforeEach(() => {
  document.body.replaceChildren();
  anims = [];
  replies.length = 0;
  vi.stubGlobal("CSSAnimation", FakeAnim);
  vi.stubGlobal("parent", fakeParent);
  (Element.prototype as unknown as { getAnimations: () => unknown[] }).getAnimations = () => anims;
  vi.spyOn(window, "addEventListener").mockImplementation((type: string, l: EventListenerOrEventListenerObject) => {
    if (type == "message") listeners.push(l as EventListener);
    add(type, l);
  });
});

afterEach(() => {
  for (const l of listeners.splice(0)) window.removeEventListener("message", l);
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  delete (Element.prototype as unknown as { getAnimations?: unknown }).getAnimations;
});

function setup() {
  const app = new App(new Stage(document.body));
  app.handle({ t: "snapshot", screen, layers: [layer()] });
  edit(app);
  const root = app.layers.get("template")!.root as HTMLElement;
  return { app, root };
}

const post = (data: unknown, source: unknown = fakeParent) =>
  window.dispatchEvent(new MessageEvent("message", { data, source: source as Window, origin: "http://tauri.localhost" }));

describe("edit chunk", () => {
  it("says it is ready", () => {
    setup();
    expect(replies).toContainEqual({ t: "ready" });
  });

  it("seeks: sets the root's state and pauses every CSS animation at the time", async () => {
    const { root } = setup();
    anims = [new FakeAnim("km-plate-in-opacity", {}), new FakeAnim("slide", {})];
    post({ t: "seek", state: "out", ms: 120 });
    expect(root.dataset.state).toBe("out");
    expect(anims.map((a) => [a.paused, a.currentTime])).toEqual([[true, 120], [true, 120]]);
    // Play runs on from there; pause stops again.
    post({ t: "play" });
    expect(anims.every((a) => !a.paused)).toBe(true);
    post({ t: "pause" });
    expect(anims.every((a) => a.paused)).toBe(true);
  });

  it("release hands the root back to the renderer's state, settled, and stops re-seeking", async () => {
    const { root } = setup();
    const fin = vi.fn();
    const a = Object.assign(new FakeAnim("km-plate-in-opacity", { getComputedTiming: () => ({ iterations: 1 }) }), { finish: fin });
    const loop = Object.assign(new FakeAnim("km-plate-hold-scale", { getComputedTiming: () => ({ iterations: Infinity }) }), { finish: vi.fn() });
    anims = [a, loop];
    post({ t: "seek", state: "out", ms: 40 });
    post({ t: "release" });
    expect(root.dataset.state).toBe("in");
    expect(fin).toHaveBeenCalled();
    expect(loop.finish).not.toHaveBeenCalled();
    expect(loop.paused).toBe(false);
    root.dataset.state = "in";
    await Promise.resolve();
    expect(root.dataset.state).toBe("in");
  });

  it("applies the last seek again when the renderer sets the state or recompiles", async () => {
    const { app, root } = setup();
    post({ t: "seek", state: "out", ms: 40 });
    root.dataset.state = "in"; // the renderer, after fonts loaded
    await Promise.resolve();
    expect(root.dataset.state).toBe("out");
    // A draft: a new rev compiles a new root, which gets the seek too.
    app.handle({ t: "layer", layer: layer({ templateRev: 2, html: `<div class="root2"><i data-anim="plate">x</i></div>` }) });
    await Promise.resolve();
    expect((app.layers.get("template")!.root as HTMLElement).dataset.state).toBe("out");
  });

  it("ignores messages from anyone but the embedding window", () => {
    const { root } = setup();
    post({ t: "seek", state: "out", ms: 0 }, window);
    post({ t: "seek", state: "out", ms: 0 }, null);
    expect(root.dataset.state).toBe("in");
    post({ t: "nope" });
    post("seek");
    expect(replies).toEqual([{ t: "ready" }]);
  });

  it("reports element boxes and the hand-written animations", () => {
    const { root } = setup();
    const plate = root.querySelector(".plate") as HTMLElement;
    // A probe animation holds a keyframe: here as inline style, which jsdom computes.
    const probes: unknown[] = [];
    (plate as unknown as { animate: (f: Keyframe[]) => { cancel(): void } }).animate = (f) => {
      probes.push(f[0]);
      plate.style.transform = String(f[0].transform ?? "");
      plate.style.opacity = String(f[0].opacity ?? "");
      return { cancel: () => plate.removeAttribute("style") };
    };
    const getKeyframes = () => [
      { computedOffset: 0, easing: "ease-out", transform: "translateY(10px)", opacity: "0" },
      { computedOffset: 1, easing: "ease-out", transform: "none" },
    ];
    anims = [
      new FakeAnim("km-plate-in-opacity", { target: plate, getTiming: () => ({ delay: 0, duration: 300, iterations: 1 }) }),
      new FakeAnim("bob", { target: plate, getKeyframes, getTiming: () => ({ delay: 100, duration: 500, iterations: Infinity, direction: "normal" }) }),
    ];
    post({ t: "report", id: 7 });
    const r = replies[replies.length - 1] as { id: number; els: { name: string }[]; anims: unknown[] };
    expect(r.id).toBe(7);
    expect(r.els.map((e) => e.name)).toEqual(["root", "plate", "row", "row", "row"]);
    expect(r.anims).toEqual([
      {
        name: "bob",
        el: "plate",
        path: [0],
        delay: 100,
        duration: 500,
        iterations: Infinity,
        dir: "normal",
        w: 0,
        h: 0,
        org: expect.any(String),
        kf: [
          { o: 0, e: "ease-out", tf: "translateY(10px)", op: 0 },
          { o: 1, e: "ease-out", tf: "none", op: null },
        ],
      },
    ]);
    expect(probes).toEqual([{ transform: "translateY(10px)", opacity: "0" }, { transform: "none" }]);
    expect(plate.getAttribute("style")).toBeNull();
  });

  it("picks the element under the point as a path in the source HTML", () => {
    const { app } = setup();
    const l = app.layers.get("template")!;
    const rows = l.root!.querySelectorAll("li[data-each]");
    (l.shadow as unknown as { elementFromPoint: () => Element }).elementFromPoint = () => rows[2];
    post({ t: "pick", x: 10, y: 20, id: 1 });
    expect(replies[replies.length - 1]).toEqual({ t: "pick", id: 1, path: [1, 0], name: "row" });
    (l.shadow as unknown as { elementFromPoint: () => Element }).elementFromPoint = () => l.root!.querySelector("b")!;
    post({ t: "pick", x: 10, y: 20, id: 2 });
    expect(replies[replies.length - 1]).toEqual({ t: "pick", id: 2, path: [0, 0], name: "plate" });
  });

  it("holds an override on the named elements until it is dropped", () => {
    const { root } = setup();
    const made: { el: Element; frames: unknown; cancel: () => void; paused: boolean }[] = [];
    (Element.prototype as unknown as { animate: unknown }).animate = function (this: Element, frames: unknown) {
      const a = { el: this, frames, paused: false, cancel: vi.fn(), pause() { this.paused = true; } };
      made.push(a);
      return a;
    };
    post({ t: "override", name: "plate", props: { translate: "10px 0px" } });
    expect(made.map((a) => [a.el, a.paused])).toEqual([[root.querySelector(".plate"), true]]);
    expect(made[0].frames).toEqual([{ translate: "10px 0px" }, { translate: "10px 0px" }]);
    post({ t: "override", name: "plate", props: null });
    expect(made[0].cancel).toHaveBeenCalled();
    delete (Element.prototype as unknown as { animate?: unknown }).animate;
  });
});

describe("path", () => {
  it("counts a run of data-each clones once, like the source", () => {
    const d = document.createElement("div");
    d.innerHTML = `<a></a><i data-each="r"></i><i data-each="r"></i><i data-each="r"></i><b></b><u data-each="s"></u><u data-each="s"></u>`;
    const [a, , , r3, b, , s2] = d.children;
    expect(path(a, d)).toEqual([0]);
    expect(path(r3, d)).toEqual([1]);
    expect(path(b, d)).toEqual([2]);
    expect(path(s2, d)).toEqual([3]);
    expect(path(document.createElement("p"), d)).toBeNull();
  });
});
