// Screenshots of both design directions: every screen in dark and light, plus Control with nothing
// on air. Headless installed Edge, one page, one shot at a time.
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

const browser = await chromium.launch({ channel: "msedge", headless: true });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
let n = 0;
for (const [key, file] of Object.entries(DIRECTIONS)) {
  const url = pathToFileURL(join(here, file)).href;
  const shots = [];
  for (const screen of SCREENS) for (const theme of THEMES) shots.push({ screen, theme, air: "on" });
  for (const theme of THEMES) shots.push({ screen: "control", theme, air: "off" });
  for (const { screen, theme, air } of shots) {
    await page.goto(`${url}?screen=${screen}&theme=${theme}&air=${air}&chrome=0`);
    await page.evaluate(() => document.fonts.ready);
    const name = `${key}-${screen}-${theme}${air === "off" ? "-idle" : ""}.png`;
    await page.screenshot({ path: join(out, name) });
    n++;
  }
}
await browser.close();
console.log(`${n} screenshots in ${out}`);
