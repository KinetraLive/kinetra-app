// Control's strip under the stage (cues, sources) sizes to its content, the stage or the screen
// cards take the rest (`pnpm shots:ui`). Without cues the Cues card is one line; with cues the strip
// is at most 40 % of the column and its lists scroll. The divider above it sets a height (saved on
// this computer, prefs.controlStrip; double-click fits again) and the Cues header collapses it to
// its headers. Checked at the window's minimum (1024 × 720) and on a large screen (2560 × 1440), in
// the grid and single views.

import type { Page } from "@playwright/test";
import { expect, test } from "../fixture";
import { mirrorScreens, open, screensScenario } from "./harness";
import type { MockScenario } from "./mock-tauri";

test.afterEach(async ({ context }) => {
  await context.unrouteAll({ behavior: "ignoreErrors" });
});

const SIZES = [
  [1024, 720],
  [2560, 1440],
] as const;

type Box = { x: number; y: number; width: number; height: number };

async function box(page: Page, selector: string): Promise<Box> {
  const b = await page.locator(selector).first().boundingBox();
  if (!b) throw new Error(`${selector} not laid out`);
  return b;
}

/** The column (.main), the box above the strip (tiles or stage), the strip and the Cues card. */
async function layout(page: Page, view: "grid" | "single") {
  const above = view === "grid" ? ".main.grid > .tiles" : ".main.single > .stage";
  return {
    column: await box(page, ".main"),
    above: await box(page, above),
    strip: await box(page, ".main > .cstrip"),
    cues: await box(page, ".cstrip > .card:first-child"),
  };
}

const stored = (page: Page) =>
  page.evaluate(async () => {
    const w = window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string) => Promise<{ controlStrip?: unknown }> } };
    return (await w.__TAURI_INTERNALS__.invoke("get_prefs")).controlStrip ?? null;
  });

function scenario(view: "grid" | "single", extra: Partial<MockScenario> = {}): MockScenario {
  return {
    ...screensScenario("dark"),
    prefsUiMode: "advanced",
    control: { selectedScreenId: "s1main01ab", gridColumns: 2, liveEdit: "onTake", view },
    ...extra,
  } as MockScenario;
}

for (const [width, height] of SIZES) {
  for (const view of ["grid", "single"] as const) {
    test(`no cues: one line, the ${view} view takes the rest at ${width}×${height}`, async ({ page, context, server }) => {
      await mirrorScreens(page, context, server);
      await page.setViewportSize({ width, height });
      // One screen without bound sources: the strip is the Cues line alone.
      await open(page, "/control", scenario(view, { flows: [], sourceDocs: [] } as Partial<MockScenario>));
      const cues = page.locator(".cstrip > .card").first();
      await expect(cues).toContainText("No cues yet");
      await expect(cues.getByRole("button", { name: "New cue" })).toBeVisible();
      await expect(async () => {
        const l = await layout(page, view);
        expect(l.cues.height, "the Cues card is one line").toBeLessThanOrEqual(56);
        // The stage or the tiles reach down to the strip (the divider's gap between them).
        expect(l.strip.y - (l.above.y + l.above.height)).toBeLessThanOrEqual(10);
        expect(l.strip.y + l.strip.height).toBeCloseTo(l.column.y + l.column.height, 0);
      }).toPass({ timeout: 3000 });
    });

    test(`cues: at most 40 % of the column, a dragged height is kept at ${width}×${height} (${view})`, async ({
      page,
      context,
      server,
    }) => {
      await mirrorScreens(page, context, server);
      await page.setViewportSize({ width, height });
      await open(page, "/control", scenario(view));
      await expect(page.locator(".cstrip [data-cue]").first()).toBeVisible();
      const before = await layout(page, view);
      expect(before.strip.height).toBeLessThanOrEqual(before.column.height * 0.4 + 1);

      // Drag the divider up: the strip grows by as much, the box above shrinks, and it's saved.
      const divider = page.getByRole("separator", { name: "Resize cues" });
      const d = await divider.boundingBox();
      if (!d) throw new Error("divider not laid out");
      const up = Math.min(120, before.above.height - 260);
      await page.mouse.move(d.x + d.width / 2, d.y + d.height / 2);
      await page.mouse.down();
      await page.mouse.move(d.x + d.width / 2, d.y + d.height / 2 - up, { steps: 6 });
      await page.mouse.up();
      await expect(async () => {
        const l = await layout(page, view);
        expect(Math.abs(l.strip.height - (before.strip.height + up))).toBeLessThanOrEqual(2);
        expect(Math.abs(l.above.height - (before.above.height - up))).toBeLessThanOrEqual(2);
      }).toPass({ timeout: 3000 });
      await expect.poll(() => stored(page)).toEqual({ height: Math.round(before.strip.height + up) });

      // Never past the stage's 240 px: a long drag stops there.
      const d2 = await divider.boundingBox();
      if (!d2) throw new Error("divider not laid out");
      await page.mouse.move(d2.x + d2.width / 2, d2.y + 2);
      await page.mouse.down();
      await page.mouse.move(d2.x + d2.width / 2, 0, { steps: 6 });
      await page.mouse.up();
      await expect(async () => {
        const l = await layout(page, view);
        expect(l.above.height).toBeGreaterThanOrEqual(239);
      }).toPass({ timeout: 3000 });

      // Double-click: fit to the content again (nothing stored).
      await divider.dblclick();
      await expect(async () => {
        const l = await layout(page, view);
        expect(Math.abs(l.strip.height - before.strip.height)).toBeLessThanOrEqual(2);
      }).toPass({ timeout: 3000 });
      await expect.poll(() => stored(page)).toBeNull();
    });

    test(`collapse: the strip is its headers, the ${view} view takes the rest at ${width}×${height}`, async ({
      page,
      context,
      server,
    }) => {
      await mirrorScreens(page, context, server);
      await page.setViewportSize({ width, height });
      await open(page, "/control", scenario(view));
      await expect(page.locator(".cstrip [data-cue]").first()).toBeVisible();
      const before = await layout(page, view);
      await page.getByRole("button", { name: /^Collapse cues/ }).click();
      await expect(page.locator(".cstrip [data-cue]")).toHaveCount(0);
      await expect(async () => {
        const l = await layout(page, view);
        expect(l.strip.height).toBeLessThanOrEqual(56);
        expect(l.above.height).toBeGreaterThan(before.above.height);
      }).toPass({ timeout: 3000 });
      await expect.poll(() => stored(page)).toEqual({ collapsed: true });
      await page.getByRole("button", { name: /^Expand cues/ }).click();
      await expect(page.locator(".cstrip [data-cue]").first()).toBeVisible();
      await expect.poll(() => stored(page)).toBeNull();
    });
  }

  test(`grid: a single screen fills the width and height left at ${width}×${height}`, async ({ page, context, server }) => {
    await mirrorScreens(page, context, server);
    await page.setViewportSize({ width, height });
    await open(page, "/control", {
      ...scenario("grid", { flows: [] }),
      control: {
        selectedScreenId: "s1main01ab",
        gridColumns: 3,
        liveEdit: "onTake",
        view: "grid",
        hiddenScreenIds: ["s2thirds01", "s3opener01", "s4confid01", "s5sports01"],
      },
    } as MockScenario);
    await expect(async () => {
      const tiles = await box(page, ".main.grid > .tiles");
      const thumb = await box(page, ".main.grid .thumb");
      // One column, and the picture bound by the width or the height left (16:9 kept).
      const wFit = Math.abs(thumb.width - (tiles.width - 60)) < 80;
      const hFit = tiles.y + tiles.height - (thumb.y + thumb.height) < 40;
      expect(wFit || hFit, `picture ${thumb.width}×${thumb.height} in ${tiles.width}×${tiles.height}`).toBe(true);
      expect(thumb.width / thumb.height).toBeCloseTo(16 / 9, 1);
    }).toPass({ timeout: 3000 });
  });
}

test("a saved height and collapse load from this computer's prefs", async ({ page, context, server }) => {
  await mirrorScreens(page, context, server);
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, "/control", scenario("grid", { controlStrip: { height: 300 } }));
  await expect(async () => {
    expect(Math.round((await box(page, ".main > .cstrip")).height)).toBe(300);
  }).toPass({ timeout: 3000 });
  await open(page, "/control", scenario("grid", { controlStrip: { height: 300, collapsed: true } }));
  await expect(page.getByRole("button", { name: /^Expand cues/ })).toBeVisible();
  await expect(page.locator(".cstrip [data-cue]")).toHaveCount(0);
  expect((await box(page, ".main > .cstrip")).height).toBeLessThanOrEqual(56);
});
