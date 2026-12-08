// Screenshots of both design directions: every screen in dark and light, Control with nothing on
// air and with the T-bar at 40 %, both states side by side, a close-up of the monitors with their
// edges marked and close-ups of the transition column (TAKE's tooltip, the transition popover, 40 %). Also checks at 1280, 1440 and 1920 px wide
// that Preview and Program are identical 16:9 boxes on one line, that the column between them is
// centered, spans their height and fits its contents (exits 1 if anything is off).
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
let page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
let n = 0;
let failed = 0;

/** The monitors' and the transition column's edges, in CSS px, and whether its contents fit. */
const measure = () =>
  page.evaluate(() => {
    const q = (sel) => document.querySelector(`#control ${sel}`);
    const box = (el) => { const b = el.getBoundingClientRect(); return { left: b.left, right: b.right, top: b.top, bottom: b.bottom, width: b.width, height: b.height }; };
    const ctl = q(".tctl");
    const kids = [...ctl.children].map((el) => el.getBoundingClientRect());
    return {
      pv: box(q(".monitor.pvw")),
      pg: box(q(".monitor.pgm")),
      col: box(q(".tcol")),
      fits: ctl.scrollHeight <= ctl.clientHeight + 0.5 && kids.every((k) => k.top >= ctl.getBoundingClientRect().top - 0.5 && k.bottom <= ctl.getBoundingClientRect().bottom + 0.5),
      spare: ctl.clientHeight - kids.reduce((a, k) => a + k.height, 0),
    };
  });

for (const [key, file] of Object.entries(DIRECTIONS)) {
  const shots = [];
  for (const screen of SCREENS) for (const theme of THEMES) shots.push({ screen, theme, air: "on" });
  for (const theme of THEMES) shots.push({ screen: "control", theme, air: "off" });
  for (const theme of THEMES) shots.push({ screen: "control", theme, air: "on", tbar: true });
  for (const { screen, theme, air, tbar } of shots) {
    await page.goto(url(file, `screen=${screen}&theme=${theme}&air=${air}${tbar ? "&tbar=40" : ""}&chrome=0`));
    await page.evaluate(() => document.fonts.ready);
    const suffix = air === "off" ? "-idle" : tbar ? "-tbar" : "";
    await page.screenshot({ path: join(out, `${key}-${screen}-${theme}${suffix}.png`) });
    n++;
  }

  // Alignment at every mocked width.
  for (const width of [1280, 1440, 1920]) {
    await page.setViewportSize({ width, height: width === 1920 ? 1080 : 900 });
    await page.goto(url(file, "screen=control&theme=dark&air=on&chrome=0"));
    await page.evaluate(() => document.fonts.ready);
    const m = await measure();
    const near = (x, y) => Math.abs(x - y) < 0.5;
    const gapL = m.col.left - m.pv.right;
    const gapR = m.pg.left - m.col.right;
    const ok =
      near(m.pv.top, m.pg.top) && near(m.pv.bottom, m.pg.bottom) && near(m.pv.width, m.pg.width) &&
      near(m.pv.height, m.pg.height) && near(m.pv.width / m.pv.height, 16 / 9) &&
      near(m.col.top, m.pv.top) && near(m.col.bottom, m.pv.bottom) && near(gapL, gapR) && m.fits;
    if (!ok) failed++;
    const f = (x) => x.toFixed(1);
    console.log(
      `${key} ${width}px: monitors ${f(m.pv.width)}×${f(m.pv.height)} (both), y ${f(m.pv.top)}..${f(m.pv.bottom)} / ${f(m.pg.top)}..${f(m.pg.bottom)}; ` +
        `column ${f(m.col.width)} wide, y ${f(m.col.top)}..${f(m.col.bottom)}, gaps ${f(gapL)} / ${f(gapR)}, ` +
        `contents ${m.fits ? "fit" : "OVERFLOW"} (${f(m.spare)} px spare) ` + (ok ? "OK" : "OFF"),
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

  // Close-up of the transition column at rest and mid-transition, at 2x.
  await page.close();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 });
  // At rest with the pointer on TAKE (its tooltip), with the transition popover open, and at 40 %.
  const VARIANTS = [{ suffix: "", q: "", hover: ".take-col" }, { suffix: "-pop", q: "&pop=1" }, { suffix: "-tbar", q: "&tbar=40" }];
  for (const theme of THEMES) {
    for (const v of VARIANTS) {
      await page.goto(url(file, `screen=control&theme=${theme}&air=on${v.q}&chrome=0`));
      await page.evaluate(() => document.fonts.ready);
      if (v.hover) await page.hover(`#control ${v.hover}`);
      const m = await measure();
      const clip = { x: m.col.left - 100, y: m.col.top - 60, width: m.col.width + 200, height: m.col.height + 60 + 72 };
      await page.screenshot({ path: join(out, `${key}-column-${theme}${v.suffix}.png`), clip });
      n++;
    }
  }
  await page.close();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });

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
