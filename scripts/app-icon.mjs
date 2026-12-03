// The Kinetra app icon: the Stagger mark (src/assets/brand/kinetra-symbol-for-dark-bg.svg) on the
// app's dark rounded square, drawn in the installed Edge (no image library), then every size made
// by `tauri icon`.
//
//   node scripts/app-icon.mjs
//
// Writes src-tauri/icons/kinetra-app-icon-1024.png and the sizes next to it. Run
// `pnpm run icon:canary` afterwards: the Canary icon is made from this one.

import { execSync } from "node:child_process";
import { readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "@playwright/test";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const iconDir = join(root, "src-tauri", "icons");
const master = join(iconDir, "kinetra-app-icon-1024.png");
const mark = readFileSync(join(root, "src", "assets", "brand", "kinetra-symbol-for-dark-bg.svg"), "utf8");
const before = new Set(readdirSync(iconDir));

const browser = await chromium.launch({ channel: "msedge" });
try {
  const page = await browser.newPage();
  const svg = `data:image/svg+xml;base64,${Buffer.from(mark).toString("base64")}`;
  const png = await page.evaluate(async (src) => {
    const size = 1024;
    const c = document.createElement("canvas");
    c.width = size;
    c.height = size;
    const g = c.getContext("2d");
    // The tile: the app's dark surface, corners like the platform icons (~22 %).
    g.fillStyle = "#101217";
    g.beginPath();
    g.roundRect(0, 0, size, size, size * 0.22);
    g.fill();
    // The mark: its bars span x 20–140, y 32.5–127.5 of a 160 box; 60 % of the tile wide, centered.
    const img = new Image();
    img.src = src;
    await img.decode();
    const scale = (size * 0.6) / 120;
    const x = size / 2 - 80 * scale;
    const y = size / 2 - 80 * scale;
    g.imageSmoothingQuality = "high";
    g.drawImage(img, x, y, 160 * scale, 160 * scale);
    return c.toDataURL("image/png").split(",")[1];
  }, svg);
  writeFileSync(master, Buffer.from(png, "base64"));
} finally {
  await browser.close();
}

execSync(`pnpm tauri icon "${master}" -o "${iconDir}"`, { cwd: root, stdio: "inherit" });
// Only the files that were there before (no android / ios folders).
for (const name of readdirSync(iconDir)) {
  if (!before.has(name)) rmSync(join(iconDir, name), { recursive: true, force: true });
}
console.log(`app icons in ${iconDir}`);
