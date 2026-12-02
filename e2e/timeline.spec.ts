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
  await page.setContent(`<iframe id="f" style="width:1920px;height:1080px;border:0" src="${base}/screen/test?mute=1&edit=1"></iframe>`);
  await page.evaluate(
    () =>
      new Promise<void>((resolve) =>
        addEventListener("message", (e) => (e.data as { t?: string })?.t === "ready" && resolve()),
      ),
  );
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

test("PANIC takes a layer with a timeline off at once; a new look on air shows settled", async ({ presetLive, page }) => {
  await load(presetLive.cmd);
  await page.goto(`${presetLive.base}/screen/test`);
  await presetLive.cmd("show");
  await page.waitForTimeout(1200);
  // A different look while on air: its in-animation doesn't replay (settled at once).
  const other = { schemaVersion: 1, elements: [{ name: "plate", phases: { in: { lanes: { opacity: [{ t: 0, v: 0, ease: "linear" }, { t: 2000, rest: true }] } } } }] };
  await load(presetLive.cmd, { motion: other });
  await page.waitForTimeout(150);
  expect((await style(page.mainFrame(), ".plate", ["opacity"]))[0].opacity).toBe("1");
  await presetLive.cmd("panic");
  await expect.poll(async () => (await style(page.mainFrame(), ".plate", ["opacity"])).length, { timeout: 500 }).toBe(0);
});
