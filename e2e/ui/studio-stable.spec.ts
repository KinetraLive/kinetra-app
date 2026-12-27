// The studio stage never moves (Control, single view, Studio mode): Preview's and Program's monitor
// rects and the stage's scroll size stay exactly the same before, during and after a T-bar drag
// (aborted and committed), a TAKE with the project's transition and a CUT, and the stage never
// overflows (no scrollbar). One sampler reads them every frame for the whole test; any change fails
// it. The take column's buttons fit in it, clear of the T-bar. Mock backend, real renderer
// (harness.ts), at a roomy and at the minimum window size.

import type { Page } from "@playwright/test";
import { expect, test } from "../fixture";
import { mirrorScreens, open, studioScenario } from "./harness";

/** Starts the per-frame sampler; returns the first reading (the baseline). */
async function watch(page: Page): Promise<string> {
  return page.evaluate(() => {
    const st = document.querySelector<HTMLElement>(".stage");
    if (!st) throw new Error("no stage");
    const rect = (sel: string) => {
      const el = st.querySelector(sel);
      if (!el) return "missing";
      const b = el.getBoundingClientRect();
      return [b.x, b.y, b.width, b.height].map((v) => v.toFixed(1)).join(",");
    };
    const read = () =>
      `pvw ${rect(".mon.pvw")} pgm ${rect(".mon.pgm")} scroll ${st.scrollWidth}x${st.scrollHeight} ` +
      `client ${st.clientWidth}x${st.clientHeight} top ${st.scrollTop}`;
    const s = { base: read(), changed: [] as string[], over: [] as string[], frames: 0 };
    (window as unknown as { __stage: typeof s }).__stage = s;
    const tick = () => {
      s.frames++;
      const now = read();
      if (now !== s.base && s.changed.length < 5) s.changed.push(now);
      if (st.scrollHeight > st.clientHeight || st.scrollWidth > st.clientWidth) {
        if (s.over.length < 5) s.over.push(now);
      }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
    return s.base;
  });
}

/** Fails on any frame (so far) whose reading differed from the baseline or overflowed. */
async function expectStill(page: Page, step: string) {
  type Stage = { base: string; changed: string[]; over: string[]; frames: number };
  const s = await page.evaluate(() => (window as unknown as { __stage: Stage }).__stage);
  expect(s.frames, `${step}: sampler ran`).toBeGreaterThan(0);
  expect(s.over, `${step}: the stage overflowed (baseline ${s.base})`).toEqual([]);
  expect(s.changed, `${step}: the stage moved (baseline ${s.base})`).toEqual([]);
}

/** TAKE, the transition button and CUT fit inside the take column, above or beside the T-bar. */
async function expectColumnFits(page: Page) {
  const bad = await page.evaluate(() => {
    const box = (el: Element | null) => el?.getBoundingClientRect();
    const col = box(document.querySelector(".tcol"));
    const bar = box(document.querySelector(".tbar"));
    const out: string[] = [];
    if (!col || !bar) return ["missing column or T-bar"];
    for (const el of document.querySelectorAll(".tctl > button, .tctl > .btn")) {
      const b = box(el);
      if (!b) continue;
      const name = el.textContent?.trim().split(/\s+/)[0] ?? "?";
      if (b.top < col.top - 0.5 || b.bottom > col.bottom + 0.5) out.push(`${name} outside the column`);
      const overlaps = b.left < bar.right + 6 && b.right > bar.left - 6 && b.top < bar.bottom && b.bottom > bar.top;
      if (overlaps) out.push(`${name} under the T-bar`);
    }
    return out;
  });
  expect(bad).toEqual([]);
}

/** Drags the T-bar from the bottom through `stops` (0..1), then releases at `end`. */
async function drag(page: Page, stops: number[], end: number) {
  const bar = page.getByRole("slider", { name: "T-bar" });
  const b = await bar.boundingBox();
  if (!b) throw new Error("no T-bar");
  // p = 1 lands above the track (clamped to 100 %), p = 0 below it.
  const y = (p: number) => (p >= 1 ? b.y - 4 : p <= 0 ? b.y + b.height + 4 : b.y + b.height * (1 - p));
  const x = b.x + b.width / 2;
  await page.mouse.move(x, b.y + b.height - 2);
  await page.mouse.down();
  for (const p of stops) {
    await page.mouse.move(x, y(p), { steps: 4 });
    await page.waitForTimeout(150);
    const off = async () => Math.abs(Number(await bar.getAttribute("aria-valuenow")) - p * 100);
    await expect.poll(off).toBeLessThanOrEqual(3);
  }
  await page.mouse.move(x, y(end), { steps: 4 });
  await page.mouse.up();
}

const SIZES = [
  { width: 1440, height: 900 },
  { width: 1024, height: 720 },
];

for (const size of SIZES) {
  test(`the studio stage stays put at ${size.width}×${size.height}`, async ({ page, context, server }) => {
    await page.setViewportSize(size);
    await mirrorScreens(page, context, server);
    await open(page, "/control", studioScenario("dark", "single"));
    const pgm = page.frameLocator('iframe[title="Main program Program"]');
    await expect(pgm.locator('[data-state="in"]').first()).toBeAttached({ timeout: 15_000 });
    await page.waitForTimeout(800);
    await expectColumnFits(page);
    await watch(page);
    const take = page.getByRole("button", { name: "TAKE", exact: true });
    const cut = page.getByRole("button", { name: "CUT", exact: true });

    // A drag through the range, released at the bottom: aborted, Program unchanged.
    await drag(page, [0.1, 0.34, 0.7, 0.95], 0);
    await page.waitForTimeout(600);
    await expectStill(page, "T-bar drag, aborted");

    // TAKE with the project's transition, watched until it has settled.
    await expect(take).toBeEnabled();
    await take.click();
    await expect(take).toBeDisabled();
    await page.waitForTimeout(1500);
    await expectStill(page, "TAKE");

    // CUT: cue the strap out again, cut.
    await page.getByRole("button", { name: "Cue out Breaking strap" }).click();
    await expect(cut).toBeEnabled();
    await cut.click();
    await expect(cut).toBeDisabled();
    await page.waitForTimeout(800);
    await expectStill(page, "CUT");

    // A T-bar drag all the way up: the take commits.
    await page.getByRole("button", { name: "Cue in Breaking strap" }).click();
    await expect(take).toBeEnabled();
    await drag(page, [0.2, 0.5, 0.8], 1);
    await expect(take).toBeDisabled();
    await page.waitForTimeout(1500);
    await expectStill(page, "T-bar drag, committed");
  });
}
