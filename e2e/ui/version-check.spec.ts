// The built app never asks for SvelteKit's `_app/version.json`. Kinetra updates through its own
// updater, so SvelteKit's new-version checks are off: the hourly poll by `version.pollInterval: 0`
// (kit.config.js), the checks when a window gains focus or becomes visible by
// scripts/no-version-checks.mjs. SvelteKit skips them in dev builds, so this runs on the built app
// (the harness: `vite preview` of `pnpm build`, mock backend).

import { expect, test } from "../fixture";
import { mirrorScreens, open, screensScenario } from "./harness";

test("no version request on focus, on becoming visible, or over time", async ({ page, context, server }) => {
  const asked: string[] = [];
  page.on("request", (r) => {
    if (r.url().includes("version.json")) asked.push(r.url());
  });
  await page.clock.install();
  await mirrorScreens(page, context, server);
  await open(page, "/dashboard", screensScenario("dark"));
  await expect(page.locator("[data-nav]").first()).toBeVisible();

  // Focus and visibility, a few times each, as switching windows does.
  for (let i = 0; i < 3; i++) {
    await page.evaluate(() => {
      window.dispatchEvent(new Event("blur"));
      window.dispatchEvent(new Event("focus"));
      document.dispatchEvent(new Event("visibilitychange", { bubbles: true }));
    });
  }
  // A real focus change too: another tab in front, then this one again.
  const other = await context.newPage();
  await other.bringToFront();
  await page.bringToFront();
  await other.close();

  // Over time: past SvelteKit's default hourly poll, twice.
  await page.clock.fastForward("02:00:00");
  await page.clock.fastForward("02:00:00");

  // And across a page switch, which runs SvelteKit's router.
  await page.locator('[data-nav][href="/templates"]').first().click();
  await expect(page).toHaveURL(/\/templates$/);
  await page.waitForTimeout(500);

  expect(asked).toEqual([]);
});
