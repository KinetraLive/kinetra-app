// Switching between Control and Polls: nothing moves while the next page appears (`pnpm shots:ui`).
// It once did: PANIC widened when its key label arrived with the commands chunk (the toolbar slid
// left), Control's side panel grew as the template, source and flow lists came in, and the Polls
// page reflowed when the QR code arrived. Each switch here must cause no layout shift at all
// (the browser's layout-shift entries, which name what moved).

import type { Page } from "@playwright/test";
import { expect, test } from "../fixture";
import { mirrorScreens, open, pollsScenario } from "./harness";

test.use({ viewport: { width: 1440, height: 900 } });

/** Starts collecting layout shifts (once per page load). */
async function observe(page: Page) {
  await page.evaluate(() => {
    const w = window as unknown as { __shifts: string[] };
    w.__shifts = [];
    new PerformanceObserver((list) => {
      for (const e of list.getEntries() as unknown as { value: number; sources: { node?: Node; previousRect: DOMRectReadOnly; currentRect: DOMRectReadOnly }[] }[]) {
        const r = (q: DOMRectReadOnly) => `${Math.round(q.x)},${Math.round(q.y)} ${Math.round(q.width)}×${Math.round(q.height)}`;
        for (const s of e.sources) {
          const n = s.node as Element | undefined;
          const name = n ? `${n.nodeName.toLowerCase()}.${typeof n.className === "string" ? n.className.split(" ")[0] : ""}` : "?";
          w.__shifts.push(`${name} ${r(s.previousRect)} → ${r(s.currentRect)} (${e.value.toFixed(4)})`);
        }
      }
    }).observe({ type: "layout-shift" });
  });
}

/** Navigates by the sidebar link and returns what moved during the next 1.5 s. */
async function go(page: Page, link: string): Promise<string[]> {
  await page.evaluate(() => ((window as unknown as { __shifts: string[] }).__shifts.length = 0));
  await page.getByRole("link", { name: link }).first().click();
  await page.waitForTimeout(1500);
  return page.evaluate(() => [...(window as unknown as { __shifts: string[] }).__shifts]);
}

test("nothing moves when switching between Control and Polls", async ({ page, context, server }) => {
  await mirrorScreens(page, context, server);
  await open(page, "/control", pollsScenario("dark"));
  await expect(page.getByRole("button", { name: /^Panic/ }).first()).toBeVisible({ timeout: 15_000 });
  await page.waitForTimeout(1500);
  await observe(page);
  for (let round = 1; round <= 2; round++) {
    expect(await go(page, "Polls"), `round ${round}: Control → Polls`).toEqual([]);
    await page.screenshot({ path: `review/route-switch/polls-${round}.png` });
    expect(await go(page, "Control"), `round ${round}: Polls → Control`).toEqual([]);
    await page.screenshot({ path: `review/route-switch/control-${round}.png` });
  }
});
