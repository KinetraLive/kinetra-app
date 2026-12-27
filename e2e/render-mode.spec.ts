// The render page (`/screen/__render?render=1`, render jobs for editing tools) in Edge against the
// real server: fed frame by frame through its test bridge (`__kinetraRender` in, `__kinetraOut`
// out), it shows each frame at exactly its virtual time: animations, clocks, updates and the
// out-animation never follow the wall clock. The Rust side (capture, PNG, holds) has its own
// tests and `render_probe`.

import type { Page } from "@playwright/test";
import { expect, test } from "./fixture";

const SCREEN = { id: "__render", name: "Render", width: 1920, height: 1080, background: "transparent" };
const CSS = `.root{position:absolute;inset:0}
.slide{position:absolute;left:0;top:0;width:100px;height:100px;background:#f00;animation:s 400ms linear both}
.long{position:absolute;left:0;top:200px;width:10px;height:10px;background:#0f0;animation:l 2s linear both}
@keyframes s{from{transform:translateX(0)}to{transform:translateX(400px)}}
@keyframes l{from{transform:translateX(0)}to{transform:translateX(2000px)}}
.root[data-state="out"]{animation:o 400ms linear both}
@keyframes o{to{opacity:0}}`;
const HTML = '<div class="root"><div class="slide"></div><div class="long"></div><b class="n">{{name}}</b><i class="c">{{clock}}</i></div>';

const layer = {
  id: "l1",
  z: 1,
  templateRev: 1,
  html: HTML,
  css: CSS,
  fields: { name: "Ada", clock: "HH:mm:ss" },
  fieldTypes: { name: "text", clock: "clock" },
  state: "out",
};

type Msg = { at: number; m: object };
type Reply = { t: string; k?: number; empty?: boolean; next?: number | null };

async function open(page: Page, base: string, start: number) {
  await page.goto(`${base}/screen/__render?render=1&audio=0`);
  await page.waitForFunction(() => (window as any).__kinetraOut?.[0]?.t === "loaded");
  await send(page, { t: "job", w: 1920, h: 1080, start });
}

function send(page: Page, o: object) {
  return page.evaluate((s) => (window as any).__kinetraRender(s), JSON.stringify(o));
}

/** Frame k at `at` ms with its messages; resolves with the page's `drawn` reply. */
async function frame(page: Page, k: number, at: number, msgs: Msg[] = []): Promise<Reply> {
  await send(page, { t: "frame", k, at, msgs });
  const h = await page.waitForFunction(
    (k) => ((window as any).__kinetraOut as Reply[]).find((r) => r.t === "drawn" && r.k === k),
    k,
  );
  return (await h.jsonValue()) as Reply;
}

const inMsgs: Msg[] = [
  { at: 0, m: { t: "snapshot", screen: SCREEN, layers: [layer] } },
  { at: 0, m: { t: "state", layerId: "l1", state: "in" } },
];

function shadow(page: Page, fn: string) {
  return page.evaluate((fn) => {
    const host = document.querySelector("div div > div") as HTMLElement;
    const r = host.shadowRoot!;
    return new Function("r", fn)(r);
  }, fn);
}

const x = (page: Page, sel: string) =>
  shadow(page, `return new DOMMatrix(getComputedStyle(r.querySelector("${sel}")).transform).m41`);
const text = (page: Page, sel: string) => shadow(page, `return r.querySelector("${sel}").textContent`);

test("25p frame 5 is exactly 200 ms: the slide and the clock", async ({ live, page }) => {
  // A second boundary 200 ms after the in: the clock turns over exactly at frame 5.
  const start = Date.UTC(2026, 11, 18, 19, 15, 2, 800);
  await open(page, live.base, start);
  const f0 = await frame(page, 0, 0, inMsgs);
  expect(f0).toMatchObject({ empty: false, next: 0 });
  expect(await x(page, ".slide")).toBe(0);
  const c0 = await text(page, ".c");
  await frame(page, 4, 160);
  expect(await x(page, ".slide")).toBeCloseTo(160, 3);
  expect(await text(page, ".c")).toBe(c0);
  await frame(page, 5, 200);
  expect(await x(page, ".slide")).toBeCloseTo(200, 3);
  const c5 = await text(page, ".c");
  expect(c5).not.toBe(c0);
  expect(Number(c5.slice(-2))).toBe((Number(c0.slice(-2)) + 1) % 60);
  // Wall-clock time passing changes nothing.
  await page.waitForTimeout(300);
  expect(await x(page, ".slide")).toBeCloseTo(200, 3);
  // Rest: the slide is done, the long one still moves.
  await frame(page, 10, 400);
  expect(await x(page, ".slide")).toBeCloseTo(400, 3);
  expect(await x(page, ".long")).toBeCloseTo(400, 3);
});

test("29.97 frame 30 is at 1001 ms", async ({ live, page }) => {
  await open(page, live.base, 0);
  await frame(page, 0, 0, inMsgs);
  // 30 × 1001/30000 s, as Rust computes it (`core::render::frame_ms`).
  await frame(page, 30, 1001);
  expect(await x(page, ".long")).toBeCloseTo(1001, 3);
});

test("an update shows from its time; the out-animation ends empty; next is the next change", async ({ live, page }) => {
  await open(page, live.base, 0);
  await frame(page, 0, 0, inMsgs);
  // 4.2 s at 25p: frame 105. Frame 104 is before it.
  const f104 = await frame(page, 104, 4160);
  // Nothing moves; the clock field's next tick (the next whole second) is the next change.
  expect(f104.next).toBeGreaterThan(4160);
  expect(f104.next).toBeLessThanOrEqual(5000);
  expect(await text(page, ".n")).toBe("Ada");
  await frame(page, 105, 4200, [{ at: 4200, m: { t: "fields", layerId: "l1", fields: { name: "Grace" } } }]);
  expect(await text(page, ".n")).toBe("Grace");
  // Out at 9 s, a 400 ms out-animation: still drawn at 9.36 s, empty at 9.4 s.
  const f234 = await frame(page, 234, 9360, [{ at: 9000, m: { t: "state", layerId: "l1", state: "out" } }]);
  expect(f234).toMatchObject({ empty: false, next: 9360 });
  const f235 = await frame(page, 235, 9400);
  expect(f235.empty).toBe(true);
});

test("a part starts mid-graphic exactly as a whole render shows that frame", async ({ live, page }) => {
  await open(page, live.base, 0);
  // Frame 30 of a part that starts there: everything before it applied at its own time.
  await frame(page, 30, 1200, [...inMsgs, { at: 1000, m: { t: "fields", layerId: "l1", fields: { name: "Grace" } } }]);
  expect(await x(page, ".slide")).toBeCloseTo(400, 3);
  expect(await x(page, ".long")).toBeCloseTo(1200, 3);
  expect(await text(page, ".n")).toBe("Grace");
});

test("the frame number row sits under the picture", async ({ live, page }) => {
  await open(page, live.base, 0);
  await frame(page, 5, 200, inMsgs);
  const row = await page.evaluate(() => {
    const c = [...document.querySelectorAll("canvas")].pop()!;
    const d = c.getContext("2d")!.getImageData(0, 0, c.width, 1).data;
    return { top: c.style.top, bits: Array.from({ length: 64 }, (_, i) => (d[i * 8] > 127 ? 1 : 0)).join("") };
  });
  expect(row.top).toBe("1080px");
  expect(row.bits.slice(0, 32)).toBe((5).toString(2).padStart(32, "0"));
  expect(row.bits.slice(32)).toBe((~5 >>> 0).toString(2));
});

// #61: every kind of animation follows the render clock, whatever the wall clock does meanwhile.
// The template uses a curated font and an image field, so the layer waits for its font and the
// renderer's media chunk first: both are slowed down here, as on a first load in WebView2.
const ALL_CSS = `@layer kinetra-template, kinetra-motion;
@layer kinetra-template {
.root{position:absolute;inset:0;font-family:"IBM Plex Sans",sans-serif}
.a,.d,.p,.lp,.t,.m{position:absolute;left:0;width:100px;height:20px;background:#f00}
.a{top:0;animation:s 400ms linear both}
.root[data-state="out"] .a{animation:o 400ms linear both}
.d{top:30px;animation:s 400ms 200ms linear both}
.p{top:60px;background:none}
.p::after{content:"";display:block;width:100px;height:20px;background:#00f;animation:s 400ms linear both}
.lp{top:90px;animation:s 1s linear infinite}
.t{top:120px;transform:translateX(0);transition:transform 400ms linear}
.root[data-state="out"] .t{transform:translateX(400px)}
.i{position:absolute;left:0;top:180px;width:40px;height:40px}
@keyframes s{from{transform:translateX(0)}to{transform:translateX(400px)}}
@keyframes o{from{transform:translateX(400px)}to{transform:translateX(800px)}}
}
@layer kinetra-motion { .m{top:150px;animation:s 400ms linear both} }`;
const ALL_HTML =
  '<div class="root"><div class="a"></div><div class="d"></div><div class="p"></div><div class="lp"></div><div class="t"></div><div class="m"></div><img class="i" src="{{logo}}"><b>{{name}}</b></div>';
const LOGO = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 4 4'%3E%3Crect width='4' height='4' fill='%230f0'/%3E%3C/svg%3E";
const allLayer = {
  id: "l1",
  z: 1,
  templateRev: 1,
  html: ALL_HTML,
  css: ALL_CSS,
  fields: { name: "Ada", logo: LOGO },
  fieldTypes: { name: "text", logo: "image" },
  state: "out",
};
const allIn: Msg[] = [
  { at: 0, m: { t: "snapshot", screen: SCREEN, layers: [allLayer] } },
  { at: 0, m: { t: "state", layerId: "l1", state: "in" } },
];
const allOut: Msg = { at: 3000, m: { t: "state", layerId: "l1", state: "out" } };

/** Fonts and the media chunk arrive `ms` (real) late. */
async function slow(page: Page, ms: number) {
  if (!ms) return;
  const late = async (r: import("@playwright/test").Route) => {
    await new Promise((res) => setTimeout(res, ms));
    await r.continue();
  };
  await page.route("**/fonts/**", late);
  await page.route("**/renderer/assets/media-*.js", late);
}

const xAfter = (page: Page, sel: string) =>
  shadow(page, `return new DOMMatrix(getComputedStyle(r.querySelector("${sel}"), "::after").transform).m41`);

test("slow fonts and chunks: the layer plays in at its message's time, not when they land", async ({ live, page }) => {
  await slow(page, 900);
  await open(page, live.base, 0);
  const f0 = await frame(page, 0, 0, allIn);
  // Before #61's fix: nothing moved yet (`next` was the 1.5 s font cap) and the in began at 1.5 s.
  expect(f0).toMatchObject({ empty: false, next: 0 });
  expect(await shadow(page, `return r.querySelector(".root").getAttribute("data-state")`)).toBe("in");
  await frame(page, 5, 200);
  expect(await x(page, ".a")).toBeCloseTo(200, 3);
});

test("every kind of animation is at the frame's time: delays, pseudo-elements, loops, motion layers, out and transitions", async ({
  live,
  page,
}) => {
  await slow(page, 600);
  await open(page, live.base, 0);
  await frame(page, 0, 0, allIn);
  await frame(page, 5, 200);
  expect(await x(page, ".a")).toBeCloseTo(200, 3);
  expect(await x(page, ".d")).toBeCloseTo(0, 3);
  expect(await xAfter(page, ".p")).toBeCloseTo(200, 3);
  expect(await x(page, ".lp")).toBeCloseTo(80, 3);
  expect(await x(page, ".m")).toBeCloseTo(200, 3);
  await frame(page, 10, 400);
  expect(await x(page, ".d")).toBeCloseTo(200, 3);
  expect(await x(page, ".lp")).toBeCloseTo(160, 3);
  // The out replaces `.a`'s in-animation on the same element: it must play, not stay at the
  // in's end (before the fix the cancelled in-animation came back on top and froze it at 400).
  const f80 = await frame(page, 80, 3200, [allOut]);
  expect(f80).toMatchObject({ empty: false, next: 3200 });
  expect(await x(page, ".a")).toBeCloseTo(600, 3);
  expect(await x(page, ".t")).toBeCloseTo(200, 3);
  expect(await x(page, ".lp")).toBeCloseTo(80, 3);
  await frame(page, 84, 3360);
  expect(await x(page, ".a")).toBeCloseTo(760, 3);
});

test("two runs give identical pictures however fast fonts and chunks load", async ({ live, page, browser }) => {
  const shots = async (p: Page, ms: number) => {
    await slow(p, ms);
    await open(p, live.base, 0);
    const out: Buffer[] = [];
    const steps: [number, Msg[]][] = [[0, allIn], [1, []], [3, []], [5, []], [12, []], [76, [allOut]], [78, []], [80, []]];
    for (const [k, msgs] of steps) {
      await frame(p, k, k * 40, msgs);
      out.push(await p.screenshot({ omitBackground: true, clip: { x: 0, y: 0, width: 1920, height: 1080 } }));
    }
    return out;
  };
  const a = await shots(page, 0);
  const other = await browser.newPage({ viewport: { width: 1920, height: 1080 } });
  const b = await shots(other, 900);
  await other.close();
  for (let i = 0; i < a.length; i++) expect(a[i].equals(b[i]), `picture ${i}`).toBe(true);
});
