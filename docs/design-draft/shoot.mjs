// Screenshots of both design directions: every screen in dark and light, Control with nothing on
// air, both states side by side, and a close-up of the monitors with their edges marked. Also
// checks the monitor alignment at 1280, 1440 and 1920 px wide (exits 1 if it is off).
// Headless installed Edge, one page, one shot at a time.
//   node docs/design-draft/shoot.mjs <output folder>
import { chromium } from "@playwright/test";
import { mkdirSync } from "node:fs";
import { join, resolve, dirname } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const out = resolve(process.argv[2] ?? join(here, "shots"));
mkdirSync(out, { recursive: true });

const DIRECTIONS = { a: "direction-a-graphite.html", b: "direction-b-air.html" };
const SCREENS = ["control", "editor", "rundown", "settings"];
const THEMES = ["dark", "light"];
const url = (file, q) => `${pathToFileURL(join(here, file)).href}?${q}`;

const browser = await chromium.launch({ channel: "msedge", headless: true });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
let n = 0;
let failed = 0;

/** The monitors' and the transport row's edges, in CSS px. */
const measure = () =>
  page.evaluate(() => {
    const r = (sel) => document.querySelector(`#control ${sel}`).getBoundingClientRect();
    const pv = r(".monitor.pvw");
    const pg = r(".monitor.pgm");
    const row = document.querySelector("#control .deck, #control .transport");
    const first = row.firstElementChild.getBoundingClientRect();
    const take = r(".btn.take");
    return { pv, pg, rowLeft: first.left, takeRight: take.right };
  });

for (const [key, file] of Object.entries(DIRECTIONS)) {
  const shots = [];
  for (const screen of SCREENS) for (const theme of THEMES) shots.push({ screen, theme, air: "on" });
  for (const theme of THEMES) shots.push({ screen: "control", theme, air: "off" });
  for (const { screen, theme, air } of shots) {
    await page.goto(url(file, `screen=${screen}&theme=${theme}&air=${air}&chrome=0`));
    await page.evaluate(() => document.fonts.ready);
    await page.screenshot({ path: join(out, `${key}-${screen}-${theme}${air === "off" ? "-idle" : ""}.png`) });
    n++;
  }

  // Alignment at every mocked width.
  for (const width of [1280, 1440, 1920]) {
    await page.setViewportSize({ width, height: width === 1920 ? 1080 : 900 });
    await page.goto(url(file, "screen=control&theme=dark&air=on&chrome=0"));
    await page.evaluate(() => document.fonts.ready);
    const m = await measure();
    const near = (x, y) => Math.abs(x - y) < 0.5;
    const ok =
      near(m.pv.top, m.pg.top) && near(m.pv.bottom, m.pg.bottom) && near(m.pv.width, m.pg.width) &&
      near(m.pv.height, m.pg.height) && near(m.pv.width / m.pv.height, 16 / 9) &&
      near(m.rowLeft, m.pv.left) && near(m.takeRight, m.pg.right);
    if (!ok) failed++;
    const f = (x) => x.toFixed(1);
    console.log(
      `${key} ${width}px: Preview ${f(m.pv.width)}×${f(m.pv.height)} at y ${f(m.pv.top)}..${f(m.pv.bottom)}, ` +
        `Program ${f(m.pg.width)}×${f(m.pg.height)} at y ${f(m.pg.top)}..${f(m.pg.bottom)}, ` +
        `row left ${f(m.rowLeft)} / Preview left ${f(m.pv.left)}, TAKE right ${f(m.takeRight)} / Program right ${f(m.pg.right)} ` +
        (ok ? "OK" : "OFF"),
    );
  }
  await page.setViewportSize({ width: 1440, height: 900 });

  // Close-up of the monitors with guide lines on their edges.
  for (const theme of THEMES) {
    await page.goto(url(file, `screen=control&theme=${theme}&air=on&chrome=0`));
    await page.evaluate(() => document.fonts.ready);
    const m = await measure();
    await page.evaluate((m) => {
      const line = (css) => {
        const d = document.createElement("div");
        d.style.cssText = `position:fixed;z-index:999;background:#ff00ff;pointer-events:none;${css}`;
        document.body.append(d);
      };
      for (const x of [m.pv.left, m.pg.right]) line(`left:${x - 0.5}px;top:0;bottom:0;width:1px`);
      for (const y of [m.pv.top, m.pv.bottom]) line(`top:${y - 0.5}px;left:0;right:0;height:1px`);
    }, m);
    const clip = {
      x: m.pv.left - 24,
      y: m.pv.top - 52,
      width: m.pg.right - m.pv.left + 48,
      height: m.pv.bottom - m.pv.top + 52 + 100,
    };
    await page.screenshot({ path: join(out, `${key}-monitors-${theme}.png`), clip });
    n++;
  }

  // Both states side by side.
  await page.setViewportSize({ width: 1500, height: 520 });
  for (const theme of THEMES) {
    await page.goto(url("states.html", `dir=${key}&theme=${theme}`));
    await page.waitForLoadState("load");
    for (const frame of page.frames()) await frame.evaluate(() => document.fonts.ready);
    await page.screenshot({ path: join(out, `${key}-states-${theme}.png`) });
    n++;
  }
  await page.setViewportSize({ width: 1440, height: 900 });
}
await browser.close();
console.log(`${n} screenshots in ${out}`);
if (failed) {
  console.error(`${failed} alignment check(s) off`);
  process.exit(1);
}
