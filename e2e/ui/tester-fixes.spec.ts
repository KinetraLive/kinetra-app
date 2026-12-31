// Three tester fixes, checked and pictured in the UI harness (`pnpm shots:ui`), dark and light, at
// the window's minimum (1024×720) and at 1920×1080:
// - the New template gallery: a style name on a card picks that card in that style;
// - the sidebar's fold button (every width) and its name tooltips while folded;
// - the Dashboard's side column folded away, with the way back (and its mark).
// Control's monitors keep their size: their boxes (single and grid view, the sidebar left as it
// comes) are written to control.json for a before / after comparison. PNGs and the JSON go to
// review/tester-fixes/<SHOT_TAG or "after">/ (gitignored). The spec runs on older code too, where
// the new buttons don't exist yet: those steps are skipped there.

import type { Page } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "../fixture";
import { STYLES, loadTemplates, mirrorScreens, open, routeOutput, screensScenario, studioScenario } from "./harness";
import type { MockScenario } from "./mock-tauri";

const TAG = process.env.SHOT_TAG ?? "after";
const DIR = join("review", "tester-fixes", TAG);
mkdirSync(DIR, { recursive: true });
const shot = (page: Page, name: string) => page.screenshot({ path: join(DIR, `${name}.png`) });
const SIZES = [
  { width: 1024, height: 720 },
  { width: 1920, height: 1080 },
];
/** Lets tooltips (their delay) and live previews settle before a picture. */
const settle = (page: Page, ms = 700) => page.waitForTimeout(ms);

test.afterEach(async ({ context }) => {
  await context.unrouteAll({ behavior: "ignoreErrors" });
});

for (const theme of ["dark", "light"] as const) {
  for (const size of SIZES) {
    const tag = `${theme}-${size.width}`;

    test(`sidebar and Dashboard, ${tag}`, async ({ page, context, server }) => {
      await mirrorScreens(page, context, server);
      await page.setViewportSize(size);
      await open(page, "/dashboard", screensScenario(theme));
      await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
      await settle(page, 1200);
      await page.mouse.move(size.width - 4, size.height - 4);
      await shot(page, `${tag}-1-dashboard`);

      // The sidebar as it comes: folded below 1600 px, labelled from it. Hover a section.
      await page.locator(".sidebar .rail").getByRole("link", { name: "Control", exact: true }).hover();
      await settle(page);
      await shot(page, `${tag}-2-sidebar-hover`);

      const fold = page.getByRole("button", { name: /^(Fold|Unfold) sidebar$/ });
      if ((await fold.count()) > 0) {
        await fold.click();
        await page.locator(".sidebar .rail").getByRole("link", { name: "Templates", exact: true }).hover();
        await settle(page);
        await shot(page, `${tag}-3-sidebar-toggled`);
        // The fold button names itself too.
        await page.getByRole("button", { name: /^(Fold|Unfold) sidebar$/ }).hover();
        await settle(page);
        await shot(page, `${tag}-4-sidebar-fold-button`);
        // Back to how it came, for the Dashboard pictures.
        await page.getByRole("button", { name: /^(Fold|Unfold) sidebar$/ }).click();
      }

      const foldSide = page.getByRole("button", { name: "Fold overview" });
      if ((await foldSide.count()) > 0) {
        await foldSide.click();
        await expect(page.getByRole("complementary", { name: "Project overview" })).toHaveCount(0);
        await page.mouse.move(size.width / 2, size.height - 4);
        await settle(page, 1000);
        await shot(page, `${tag}-5-dashboard-folded`);
        await page.getByRole("button", { name: /^Unfold overview/ }).hover();
        await settle(page);
        await shot(page, `${tag}-6-dashboard-unfold-tooltip`);
      }
    });

    test(`gallery style names, ${tag}`, async ({ page, context, server }) => {
      await server.cmd("clear");
      await routeOutput(context, server, new Set());
      await page.exposeFunction("__kinetraFixture", (line: string) => server.cmd(line));
      await page.setViewportSize(size);
      const data = loadTemplates();
      const scenario: MockScenario = {
        theme,
        screens: [],
        lanAccess: false,
        selectedScreenId: null,
        testOnAir: false,
        templates: data.templates,
        presets: data.presets,
        styles: STYLES,
      };
      await open(page, "/templates", scenario);
      await page.getByRole("button", { name: "New template" }).click();
      const dialog = page.getByRole("dialog");
      await expect(dialog.getByRole("heading", { name: "New template" })).toBeVisible();
      const card = dialog.getByRole("option", { name: /^Lower third/ });
      const names = card.locator(".style");
      await expect(names.first()).toBeVisible();
      await card.hover();
      await settle(page, 900);
      await shot(page, `${tag}-7-gallery-hover`);
      // Click the third style name on the card.
      await names.nth(2).click();
      await settle(page, 1200);
      await shot(page, `${tag}-8-gallery-style-picked`);
    });
  }
}

/** Control's stage and monitor boxes, per view and width (the sidebar as it comes). */
test("Control's monitors: sizes for the before / after comparison", async ({ page, context, server }) => {
  await mirrorScreens(page, context, server);
  const out: Record<string, unknown> = {};
  for (const size of SIZES) {
    for (const view of ["single", "grid"] as const) {
      await page.setViewportSize(size);
      await open(page, "/control", studioScenario("dark", view));
      await expect(page.locator(".mon").first()).toBeVisible();
      await settle(page, 1200);
      out[`${size.width}-${view}`] = await page.evaluate(() =>
        [...document.querySelectorAll(".mon")].map((el) => {
          const b = el.getBoundingClientRect();
          return [b.x, b.y, b.width, b.height].map((v) => Math.round(v * 10) / 10).join(",");
        }),
      );
      await shot(page, `control-${size.width}-${view}`);
    }
  }
  writeFileSync(join(DIR, "control.json"), JSON.stringify(out, null, 2));
});
