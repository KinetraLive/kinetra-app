// Timeline (motion.json → motion.css) in the real renderer on Edge: the compiled CSS from the
// Rust compiler (`motiontemplate`), the layered join, and the editor's preview bridge (`?edit=1`,
// driven from a parent page over postMessage like the template editor). Plan:
// kinetra-private docs/TIMELINE_PLAN.md (slice 2).

import type { Frame, Page } from "@playwright/test";
import { expect, presetTest as test } from "./fixture";

const HTML = `<div class="root"><div class="plate" data-anim="plate"><span class="name">{{name}}</span></div><ul class="rows"><li class="row" data-each="rows" data-anim="row">{{.t}}</li></ul></div>`;
const CSS = `.root{position:absolute;left:100px;top:100px} .plate{width:400px;height:80px;background:#08f} .rows{margin:0;padding:0;list-style:none} .row{height:20px}`;
const FIELDS = [
  { key: "name", label: "Name", type: "text", default: "Ada" },
  { key: "rows", label: "Rows", type: "list", default: "", columns: [{ key: "t", label: "T" }] },
];
const ROWS = JSON.stringify([{ t: "one" }, { t: "two" }, { t: "three" }]);

/** Plate: a linear 1 s fade + a 100 px slide; rows: staggered 120 ms, each a 300 ms fade. */
const MOTION = {
  schemaVersion: 1,
  elements: [
    {
      name: "plate",
      phases: {
        in: {
          lanes: {
            opacity: [{ t: 0, v: 0, ease: "linear" }, { t: 1000, rest: true }],
            x: [{ t: 0, v: -100, ease: "linear" }, { t: 1000, rest: true }],
            clip: [{ t: 0, v: { top: 0, right: 100, bottom: 0, left: 0 }, u: "%", ease: "linear" }, { t: 1000, rest: true }],
          },
        },
        out: { lanes: { opacity: [{ t: 0, rest: true, ease: "linear" }, { t: 400, v: 0 }] } },
      },
    },
    {
      name: "row",
      stagger: { each: 120 },
      phases: { in: { lanes: { opacity: [{ t: 0, v: 0, ease: "linear" }, { t: 300, rest: true }] } } },
    },
  ],
};

async function load(cmd: (l: string) => Promise<string>, extra: { css?: string; motion?: unknown } = {}) {
  await cmd(`motiontemplate ${JSON.stringify({ html: HTML, css: extra.css ?? CSS, motion: extra.motion ?? MOTION, fields: FIELDS })}`);
  await cmd(`fields ${JSON.stringify({ name: "Ada", rows: ROWS })}`);
}

/** A parent page embedding the screen with the edit chunk, like the template editor does. */
async function embed(page: Page, base: string): Promise<Frame> {
  // The listener is in the page before the iframe loads, so "ready" can't come first.
  await page.setContent(
    `<script>window.__ready = false; window.__msgs = []; addEventListener("message", (e) => { window.__msgs.push(e.data); if (e.data && e.data.t === "ready") window.__ready = true; });</script>` +
      `<iframe id="f" style="width:1920px;height:1080px;border:0" src="${base}/screen/test?mute=1&edit=1"></iframe>`,
  );
  await page.waitForFunction(() => (window as unknown as { __ready: boolean }).__ready);
  const f = page.frames().find((x) => x.url().includes("/screen/test"));
  if (!f) throw new Error("no screen frame");
  return f;
}

const send = (page: Page, base: string, m: unknown) =>
  page.evaluate(
    ([m, origin]) => (document.getElementById("f") as HTMLIFrameElement).contentWindow!.postMessage(m, origin as string),
    [m, base] as const,
  );

/** Computed styles of the first element matching `sel` inside a layer's shadow root. */
const style = (f: Frame, sel: string, props: string[]) =>
  f.evaluate(
    ([sel, props]) => {
      for (const h of document.querySelectorAll("div")) {
        const el = h.shadowRoot?.querySelectorAll(sel as string);
        if (el?.length) {
          return [...el].map((e) => {
            const cs = getComputedStyle(e);
            return Object.fromEntries((props as string[]).map((p) => [p, cs.getPropertyValue(p)]));
          });
        }
      }
      return [];
    },
    [sel, props] as const,
  );

test("seeking shows the frame at that time, and a staggered row holds its first key through its delay", async ({ presetLive, page }) => {
  await load(presetLive.cmd);
  await presetLive.cmd("show");
  const f = await embed(page, presetLive.base);
  await send(page, presetLive.base, { t: "seek", state: "in", ms: 500 });
  await expect.poll(async () => Number((await style(f, ".plate", ["opacity"]))[0]?.opacity)).toBeCloseTo(0.5, 1);
  const [plate] = await style(f, ".plate", ["translate", "clip-path"]);
  expect(plate.translate).toBe("-50px");
  expect(plate["clip-path"]).toBe("inset(0px 50% 0px 0px)");
  // +60 ms: row 1 is fading in, row 3 (delay 240 ms) still at its first key, not at rest.
  await send(page, presetLive.base, { t: "seek", state: "in", ms: 60 });
  await expect.poll(async () => (await style(f, ".row", ["opacity"])).map((r) => Number(r.opacity))).toEqual([0.2, 0, 0]);
  // The out phase, seeked without the layer leaving.
  await send(page, presetLive.base, { t: "seek", state: "out", ms: 200 });
  await expect.poll(async () => Number((await style(f, ".plate", ["opacity"]))[0]?.opacity)).toBeCloseTo(0.5, 1);
  await page.waitForTimeout(500);
  expect(await style(f, ".plate", ["opacity"])).toHaveLength(1);
});

test("once in, the base styles rule: nothing stays offset, faded or clipped", async ({ presetLive, page }) => {
  await load(presetLive.cmd);
  await page.goto(`${presetLive.base}/screen/test`);
  await presetLive.cmd("show");
  await page.waitForTimeout(1600);
  const [plate] = await style(page.mainFrame(), ".plate", ["opacity", "translate", "clip-path"]);
  expect(plate).toEqual({ opacity: "1", translate: "none", "clip-path": "none" });
  expect((await style(page.mainFrame(), ".row", ["opacity"])).map((r) => r.opacity)).toEqual(["1", "1", "1"]);
});

test("the timeline beats a hand-written animation of any specificity and composes with transform", async ({ presetLive, page }) => {
  const css = `${CSS}
    .root[data-state="in"] .plate.plate { animation: hand 1s linear both; transform: rotate(10deg); }
    @keyframes hand { from { opacity: 0.3 } to { opacity: 0.3 } }`;
  await load(presetLive.cmd, { css });
  await presetLive.cmd("show");
  const f = await embed(page, presetLive.base);
  await send(page, presetLive.base, { t: "seek", state: "in", ms: 500 });
  await expect.poll(async () => Number((await style(f, ".plate", ["opacity"]))[0]?.opacity)).toBeCloseTo(0.5, 1);
  const [plate] = await style(f, ".plate", ["animation-name", "transform", "translate"]);
  expect(plate["animation-name"]).toBe("km-plate-in-translate, km-plate-in-opacity, km-plate-in-clip");
  // translate (the timeline) and transform (hand-written) both apply.
  expect(plate.translate).toBe("-50px");
  expect(plate.transform).toMatch(/^matrix\(0\.98/);
});

test("the report resolves a hand-written animation's keyframes (var, calc) for Take over", async ({ presetLive, page }) => {
  const css = `${CSS}
    .root { --u: 2px; --ease: cubic-bezier(0.2, 0, 0, 1) }
    .root[data-state="in"] .name { display: inline-block; animation: rise 400ms var(--ease) 100ms both }
    .root[data-state="in"] .plate { transform-origin: left center; animation: grow 300ms ease-out both }
    @keyframes rise { from { opacity: 0; transform: translateY(calc(12 * var(--u))) } to { opacity: 1; transform: none } }
    @keyframes grow { from { transform: scaleX(0) } to { transform: none } }`;
  await load(presetLive.cmd, { css, motion: { schemaVersion: 1, elements: [] } });
  await presetLive.cmd("show");
  await embed(page, presetLive.base);
  await send(page, presetLive.base, { t: "report", id: 42 });
  type Anim = { name: string; org: string; w: number; kf: { o: number; e: string; tf: string | null; op: number | null }[] };
  const report = async () =>
    page.evaluate(() => (window as unknown as { __msgs: { t: string; id?: number; anims?: unknown }[] }).__msgs.find((m) => m.t === "report" && m.id === 42)?.anims as Anim[] | undefined);
  await expect.poll(report).toBeTruthy();
  const anims = (await report())!;
  const rise = anims.find((a) => a.name === "rise")!;
  expect(rise.kf).toEqual([
    { o: 0, e: "cubic-bezier(0.2, 0, 0, 1)", tf: "matrix(1, 0, 0, 1, 0, 24)", op: 0 },
    { o: 1, e: "cubic-bezier(0.2, 0, 0, 1)", tf: "none", op: 1 },
  ]);
  const grow = anims.find((a) => a.name === "grow")!;
  expect(grow.kf[0].tf).toBe("matrix(0, 0, 0, 1, 0, 0)");
  expect(grow.org.startsWith("0px")).toBe(true);
  expect(grow.w).toBe(400);
  // The probes leave nothing behind: only the CSS animations remain.
  const left = await page.frames().find((x) => x.url().includes("/screen/test"))!.evaluate(() => document.getAnimations().filter((a) => !("animationName" in a)).length);
  expect(left).toBe(0);
});

test("PANIC takes a layer with a timeline off at once; a new look on air shows settled", async ({ presetLive, page }) => {
  await load(presetLive.cmd);
  await page.goto(`${presetLive.base}/screen/test`);
  await presetLive.cmd("show");
  await page.waitForTimeout(1200);
  // A different look while on air: its in-animation doesn't replay (settled at once).
  const other = { schemaVersion: 1, elements: [{ name: "plate", phases: { in: { lanes: { opacity: [{ t: 0, v: 0, ease: "linear" }, { t: 2000, rest: true }] } } } }] };
  await presetLive.cmd(`motiondraft ${JSON.stringify({ motion: other })}`);
  await page.waitForTimeout(150);
  expect((await style(page.mainFrame(), ".plate", ["opacity"]))[0].opacity).toBe("1");
  await presetLive.cmd("panic");
  await expect.poll(async () => (await style(page.mainFrame(), ".plate", ["opacity"])).length, { timeout: 500 }).toBe(0);
});

/** The left edge of `.plate` on every animation frame for `frames` frames, after `act`. */
async function sampleLeft(f: Frame, frames: number): Promise<number[]> {
  return f.evaluate(
    (n) =>
      new Promise<number[]>((resolve) => {
        const plate = () => {
          for (const h of document.querySelectorAll("div")) {
            const el = h.shadowRoot?.querySelector(".plate");
            if (el) return el;
          }
          return null;
        };
        const out: number[] = [];
        const step = () => {
          out.push(plate()?.getBoundingClientRect().left ?? NaN);
          if (out.length >= n) resolve(out);
          else requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      }),
    frames,
  );
}

const plateLeft = (f: Frame) =>
  f.evaluate(() => {
    for (const h of document.querySelectorAll("div")) {
      const el = h.shadowRoot?.querySelector(".plate");
      if (el) return el.getBoundingClientRect().left;
    }
    return NaN;
  });

// The plan's drag parity test: a drag in the editor's preview holds the element with an override;
// on release the keys the dock writes (the value at the playhead) compile, and the picture is the
// same before and after the hand-over, on every frame, for px and % lanes.
for (const c of [
  { unit: "px", before: { v: -100, u: "px", ease: "linear" }, at: { v: -20, u: "px" }, override: "-20px 0px" },
  { unit: "%", before: { v: -30, u: "%", ease: "out" }, at: { v: -10, u: "%" }, override: "-40px 0px" }, // 10 % of 400 px
] as const) {
  test(`drag parity (${c.unit}): the override and the compiled key show the element in the same place`, async ({ presetLive, page }) => {
    const motion = (x: unknown[]) => ({ schemaVersion: 1, elements: [{ name: "plate", phases: { in: { lanes: { x } } } }] });
    await load(presetLive.cmd, { motion: motion([{ t: 0, ...c.before }, { t: 1000, rest: true }]) });
    await presetLive.cmd("show");
    const f = await embed(page, presetLive.base);
    await send(page, presetLive.base, { t: "seek", state: "in", ms: 500 });
    await page.waitForTimeout(100);
    await send(page, presetLive.base, { t: "override", name: "plate", props: { translate: c.override } });
    await page.waitForTimeout(100);
    const held = await plateLeft(f);
    // Release: the dock's keys (a key at the playhead with the dragged value) compile...
    const frames = sampleLeft(f, 20);
    await presetLive.cmd(`motiondraft ${JSON.stringify({ motion: motion([{ t: 0, ...c.before }, { t: 500, ...c.at, ease: c.before.ease }, { t: 1000, rest: true }]) })}`);
    await page.waitForTimeout(80);
    // ...and the override goes once that draft is in.
    await send(page, presetLive.base, { t: "override", name: "plate", props: null });
    for (const x of await frames) expect(Math.abs(x - held), `frame at ${x}`).toBeLessThanOrEqual(0.5);
    expect(Math.abs((await plateLeft(f)) - held)).toBeLessThanOrEqual(0.5);
  });
}

// Hold loops: keys are percentages of the loop, so iteration 3 is in step with iteration 1, and
// the out rule keeps the loop running: going out never snaps it to rest.
const BREATHE = {
  schemaVersion: 1,
  elements: [
    {
      name: "plate",
      phases: {
        in: { lanes: { opacity: [{ t: 0, v: 0, ease: "linear" }, { t: 200, rest: true }] } },
        hold: { length: 1000, lanes: { scale: [{ t: 0, rest: true, ease: "inOut" }, { t: 500, v: 1.2, ease: "inOut" }, { t: 1000, rest: true }] } },
        out: { lanes: { opacity: [{ t: 0, rest: true, ease: "linear" }, { t: 600, v: 0 }] } },
      },
    },
  ],
};

test("a hold loop stays in step on later iterations", async ({ presetLive, page }) => {
  await load(presetLive.cmd, { motion: BREATHE });
  await presetLive.cmd("show");
  const f = await embed(page, presetLive.base);
  const scaleAt = async (ms: number) => {
    await send(page, presetLive.base, { t: "seek", state: "in", ms });
    await page.waitForTimeout(80);
    return Number((await style(f, ".plate", ["scale"]))[0].scale || 1);
  };
  // 200 ms in + 250 ms into iteration 1, and the same point of iteration 3.
  const first = await scaleAt(450);
  const third = await scaleAt(2450);
  expect(first).toBeGreaterThan(1.05);
  expect(Math.abs(third - first)).toBeLessThan(0.001);
});

test("going out keeps a hold loop running: no jump to rest", async ({ presetLive, page }) => {
  await load(presetLive.cmd, { motion: BREATHE });
  await page.goto(`${presetLive.base}/screen/test`);
  await presetLive.cmd("show");
  await page.waitForTimeout(1450); // mid-loop: the scale is well away from rest
  const sampling = page.evaluate(
    () =>
      new Promise<[number, number][]>((resolve) => {
        const out: [number, number][] = [];
        const step = (now: number) => {
          for (const h of document.querySelectorAll("div")) {
            const el = h.shadowRoot?.querySelector(".plate");
            if (el) out.push([now, Number(getComputedStyle(el).scale) || 1]);
          }
          if (out.length >= 40) resolve(out);
          else requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      }),
  );
  await page.waitForTimeout(150);
  await presetLive.cmd("hide");
  const s = await sampling;
  // The loop's steepest change is ~0.0006 per ms (0.2 over half of 1 s, ease in-out): anything
  // faster between two frames, however far apart they were, is a jump.
  const rates = s.slice(1).map(([t, v], i) => Math.abs(v - s[i][1]) / Math.max(1, t - s[i][0]));
  expect(Math.max(...rates)).toBeLessThan(0.001);
});

/** The plate's opacity in the frame on every frame for `n` frames: [time, opacity][]. */
const sampleOpacity = (f: Frame, n: number) =>
  f.evaluate(
    (n) =>
      new Promise<[number, number][]>((resolve) => {
        const out: [number, number][] = [];
        const step = (now: number) => {
          for (const h of document.querySelectorAll("div")) {
            const el = h.shadowRoot?.querySelector(".plate");
            if (el) out.push([now, Number(getComputedStyle(el).opacity)]);
          }
          if (out.length >= n) resolve(out);
          else requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      }),
    n,
  );

test("Play runs the preview by itself at the preview speed, smoothly; Pause holds it", async ({ presetLive, page }) => {
  await load(presetLive.cmd);
  await presetLive.cmd("show");
  const f = await embed(page, presetLive.base);
  await send(page, presetLive.base, { t: "seek", state: "in", ms: 0 });
  await expect.poll(async () => Number((await style(f, ".plate", ["opacity"]))[0]?.opacity)).toBe(0);
  // The plate fades in linearly over 1 s; at half speed that is 0.5 per second.
  await send(page, presetLive.base, { t: "play", rate: 0.5 });
  const s = await sampleOpacity(f, 30);
  // Every frame moves it on (no frame stuck on the one before), at the half-speed rate.
  const stuck = s.slice(1).filter(([, v], i) => v === s[i][1] && v < 1).length;
  expect(stuck, "frames that didn't move").toBeLessThanOrEqual(1);
  const rate = (s.at(-1)![1] - s[0][1]) / (s.at(-1)![0] - s[0][0]);
  expect(rate).toBeGreaterThan(0.0004);
  expect(rate).toBeLessThan(0.0006);
  await send(page, presetLive.base, { t: "pause" });
  // `send` only queues the message: read the held value once the preview has handled it. It
  // handles messages in order, so its answer to a report sent after the pause means it paused.
  await send(page, presetLive.base, { t: "report", id: 43 });
  await page.waitForFunction(() =>
    (window as unknown as { __msgs: { t?: string; id?: number }[] }).__msgs.some((m) => m?.t === "report" && m.id === 43),
  );
  const held = Number((await style(f, ".plate", ["opacity"]))[0].opacity);
  await page.waitForTimeout(200);
  expect(Number((await style(f, ".plate", ["opacity"]))[0].opacity)).toBe(held);
});

test("the eye hides a named element in the preview, through a recompile, until shown or released", async ({ presetLive, page }) => {
  await load(presetLive.cmd);
  await presetLive.cmd("show");
  const f = await embed(page, presetLive.base);
  await send(page, presetLive.base, { t: "seek", state: "in", ms: 1000 });
  await send(page, presetLive.base, { t: "hide", names: ["plate"] });
  await expect.poll(async () => (await style(f, ".plate", ["visibility"]))[0]?.visibility).toBe("hidden");
  expect((await style(f, ".row", ["visibility"])).map((r) => r.visibility)).toEqual(["visible", "visible", "visible"]);
  // A draft recompiles the layer: still hidden.
  const html = HTML.replace('<span class="name">', '<b class="added">new</b><span class="name">');
  await presetLive.cmd(`motiondraft ${JSON.stringify({ motion: MOTION, html })}`);
  await expect.poll(async () => (await style(f, ".added", ["visibility"])).length).toBe(1);
  expect((await style(f, ".plate", ["visibility"]))[0].visibility).toBe("hidden");
  await send(page, presetLive.base, { t: "hide", names: [] });
  await expect.poll(async () => (await style(f, ".plate", ["visibility"]))[0]?.visibility).toBe("visible");
  await send(page, presetLive.base, { t: "hide", names: ["plate"] });
  await send(page, presetLive.base, { t: "release" });
  await expect.poll(async () => (await style(f, ".plate", ["visibility"]))[0]?.visibility).toBe("visible");
});

test("Space and M in the preview go to the editor", async ({ presetLive, page }) => {
  await load(presetLive.cmd);
  await presetLive.cmd("show");
  await embed(page, presetLive.base);
  await page.locator("#f").click({ position: { x: 5, y: 5 } });
  await page.keyboard.press("Space");
  await page.keyboard.press("m");
  await expect
    .poll(() =>
      page.evaluate(() =>
        (window as unknown as { __msgs: { t?: string; key?: string }[] }).__msgs.filter((m) => m?.t === "key").map((m) => m.key),
      ),
    )
    .toEqual([" ", "m"]);
});
