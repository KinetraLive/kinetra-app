// Control's toolbar stays on one line at every supported window width (`pnpm shots:ui`): Clear screen
// and its menu (the bar's last control, which holds Clear all, the former PANIC) are never wrapped
// to a second line. Below its natural width the screen tabs scroll, then the bar collapses ("Clear
// screen" reads "Clear", then View moves into the "More" menu, which always holds Live edit and
// Columns). Checked at 1024 (the window's minimum), 1280 and 1440 px, in the grid and single
// views, with Studio mode off and on, and with remote control's chip in the top bar.

import type { Page } from "@playwright/test";
import { expect, test } from "../fixture";
import { mirrorScreens, open, screensScenario, studioScenario } from "./harness";
import type { MockScenario } from "./mock-tauri";

/** Clear screen, its menu and the bar: the menu button (the last control) sits on the bar's only
 *  row, inside the window; its menu ends with Clear all, inside the window too. */
async function oneLine(page: Page, width: number) {
  const menu = page.getByRole("button", { name: "More clear options" });
  await expect(menu).toBeVisible();
  const bar = page.locator(".bar").filter({ has: menu });
  // The bar settles within a frame or two of a size change (fonts, key labels): retried.
  await expect(async () => {
    const [m, c, b] = await Promise.all([
      menu.boundingBox(),
      page.getByRole("button", { name: /^Clear/ }).first().boundingBox(),
      bar.boundingBox(),
    ]);
    if (!m || !c || !b) throw new Error("toolbar not laid out");
    // Same row as Clear screen and inside the window.
    expect(Math.abs(m.y + m.height / 2 - (c.y + c.height / 2)), `the clear menu on another row at ${width} px`).toBeLessThan(4);
    expect(m.x + m.width, `the clear menu outside the window at ${width} px`).toBeLessThanOrEqual(width);
    // One row: the bar is no taller than one control row plus its padding.
    expect(b.height, `toolbar wraps at ${width} px`).toBeLessThan(c.height * 2);
    expect(await bar.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  }).toPass({ timeout: 3000 });
  // Clear all: the menu's last item, with its key, fully inside the window.
  await menu.click();
  const all = page.getByRole("menuitem", { name: /^Clear all/ });
  await expect(all).toContainText("Shift+Esc");
  const box = await all.boundingBox();
  if (!box) throw new Error("Clear all not laid out");
  expect(box.x, `Clear all cut off at ${width} px`).toBeGreaterThanOrEqual(0);
  expect(box.x + box.width, `Clear all cut off at ${width} px`).toBeLessThanOrEqual(width);
  await page.keyboard.press("Escape");
}

// Live previews may still be loading through the mirrored routes when a short test ends.
test.afterEach(async ({ context }) => {
  await context.unrouteAll({ behavior: "ignoreErrors" });
});

const remoteOn: Partial<MockScenario> = {
  remote: { on: true, state: "live", runId: "r", resumed: false, crew: [], hasShowId: true },
};

for (const width of [1024, 1280, 1440]) {
  for (const view of ["grid", "single"] as const) {
    test(`toolbar on one line at ${width} px, ${view} view`, async ({ page, context, server }) => {
      await mirrorScreens(page, context, server);
      await page.setViewportSize({ width, height: 900 });
      await open(page, "/control", { ...screensScenario("dark"), ...remoteOn, control: { selectedScreenId: "s1main01ab", view } });
      await expect(page.getByRole("button", { name: "Remote control: On" })).toBeVisible();
      await oneLine(page, width);
      // Whatever collapsed is still reachable: the More menu holds it, with Live edit.
      const collapse = Number(await page.locator(".bar[data-collapse]").getAttribute("data-collapse"));
      if (collapse < 2) await expect(page.getByRole("radiogroup", { name: "View" })).toBeVisible();
      await page.getByRole("button", { name: "More Control options" }).click();
      if (collapse >= 2) await expect(page.getByRole("menuitemcheckbox", { name: "Single view" })).toBeVisible();
      await expect(page.getByRole("menuitemcheckbox", { name: "Live edit: Immediate" })).toBeVisible();
      await page.keyboard.press("Escape");
    });
  }

  test(`toolbar on one line at ${width} px in Studio mode`, async ({ page, context, server }) => {
    await mirrorScreens(page, context, server);
    await page.setViewportSize({ width, height: 900 });
    await open(page, "/control", { ...studioScenario("dark", "grid"), ...remoteOn });
    await expect(page.getByRole("switch", { name: "Studio mode" })).toHaveAttribute("aria-checked", "true");
    await oneLine(page, width);
  });
}

test("at full width nothing collapses", async ({ page, context, server }) => {
  await mirrorScreens(page, context, server);
  await page.setViewportSize({ width: 1920, height: 1000 });
  await open(page, "/control", { ...screensScenario("dark"), control: { selectedScreenId: "s1main01ab" } });
  await expect(page.locator(".bar[data-collapse]")).toHaveAttribute("data-collapse", "0");
  await expect(page.getByRole("radiogroup", { name: "View" })).toBeVisible();
  await expect(page.locator(".bar").getByRole("button", { name: "Clear Main program" })).toHaveText(/Clear screen/);
});
