// Templates page card thumbnails and hover preview (`pnpm perf:ui`; kinetra-private
// docs/PERF_PASS_PLAN.md, phase 3b): the built app with the mock backend. Measures, in Edge:
//   - cold (the app's own start included) and on a return visit (the warm app drawing every
//     visible card into fresh cards): until every visible thumbnail is drawn, the longest frame
//     gap and long tasks (target: none on the return visit);
//   - hover: from the end of the 300 ms delay to the playing look's first frame (target ≤ 16 ms).
// Results: review/perf/card-thumbs.json.

import { expect } from "@playwright/test";
import { test } from "../fixture";
import { screensScenario } from "./harness";
import { installMockTauri } from "./mock-tauri";
import { mkdirSync, writeFileSync } from "node:fs";

test.use({ viewport: { width: 1440, height: 900 } });

const OUT = "review/perf/card-thumbs.json";
const HOVER_DELAY_MS = 300;

test("card thumbnails: draw cost and hover to first frame", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "dark", reducedMotion: "no-preference" });
  await page.addInitScript(() => {
    const w = window as unknown as { __longs: number[]; __gaps: number[] };
    w.__longs = [];
    w.__gaps = [];
    new PerformanceObserver((l) => {
      for (const e of l.getEntries()) w.__longs.push(Math.round(e.duration));
    }).observe({ type: "longtask", buffered: true });
    let last = performance.now();
    const tick = (t: number) => {
      w.__gaps.push(t - last);
      last = t;
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  const allDrawn = () =>
    page.waitForFunction(() => {
      const slots = [...document.querySelectorAll<HTMLElement>("[data-thumb]")].filter((s) => {
        const r = s.getBoundingClientRect();
        return r.bottom > 0 && r.top < innerHeight;
      });
      const done = slots.filter((s) => s.shadowRoot?.querySelector(".layer")?.shadowRoot?.childElementCount);
      return slots.length > 0 && done.length === slots.length ? { visible: slots.length, at: Math.round(performance.now()) } : null;
    });
  const frames = () =>
    page.evaluate(() => {
      const w = window as unknown as { __longs: number[]; __gaps: number[] };
      const r = { longTasks: [...w.__longs], maxFrameGapMs: Math.round(Math.max(0, ...w.__gaps.slice(1)) * 10) / 10 };
      w.__longs.length = 0;
      w.__gaps.length = 0;
      return r;
    });
  await page.addInitScript(installMockTauri, screensScenario("dark"));
  await page.goto("/templates");
  const cards = page.getByRole("option");
  await expect(cards.first()).toBeVisible();

  // Cold: every visible slot drawn (a shadow root with the template inside).
  const draw = (await (await allDrawn()).jsonValue()) as { visible: number; at: number };
  await page.waitForTimeout(500);
  const cold = await frames();

  // Return visit: another page, then back (client-side), warm app, fresh cards.
  const go = (href: string) =>
    page.evaluate((h) => {
      const a = document.createElement("a");
      a.href = h;
      document.body.append(a);
      a.click();
      a.remove();
    }, href);
  await go("/sources");
  await page.getByRole("heading", { name: "Sources" }).waitFor();
  await page.waitForTimeout(500);
  await frames();
  const t0 = await page.evaluate(() => performance.now());
  await go("/templates");
  const again = (await (await allDrawn()).jsonValue()) as { visible: number; at: number };
  await page.waitForTimeout(300);
  const warm = await frames();

  // Hover the second card; time from its pointerover to the playing look's first frame.
  const target = cards.nth(1);
  const armed = page.evaluate(
    (id) =>
      new Promise<{ overAt: number; playedAt: number; frameAt: number }>((resolve) => {
        const card = document.querySelector<HTMLElement>(`[data-template-id="${id}"]`)!;
        const inner = card.querySelector<HTMLElement>("[data-thumb]")!.shadowRoot!.querySelector(".layer")!.shadowRoot!;
        let overAt = 0;
        card.addEventListener("pointerover", () => (overAt ||= performance.now()), { capture: true });
        const mo = new MutationObserver(() => {
          if (!overAt) return;
          mo.disconnect();
          const playedAt = performance.now();
          requestAnimationFrame((frameAt) => resolve({ overAt, playedAt, frameAt }));
        });
        mo.observe(inner, { childList: true });
      }),
    await target.getAttribute("data-template-id"),
  );
  const box = (await target.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 3);
  const hover = await armed;
  const playMs = hover.playedAt - hover.overAt - HOVER_DELAY_MS;
  const frameMs = hover.frameAt - hover.overAt - HOVER_DELAY_MS;

  const result = {
    visibleCards: draw.visible,
    cold: { allVisibleDrawnMs: draw.at, ...cold },
    returnVisit: { allVisibleDrawnMs: Math.round(again.at - t0), ...warm },
    hoverDelayEndToDrawMs: Math.round(playMs * 10) / 10,
    hoverDelayEndToFirstFrameMs: Math.round(frameMs * 10) / 10,
  };
  mkdirSync("review/perf", { recursive: true });
  writeFileSync(OUT, JSON.stringify(result, null, 2));
  console.log(JSON.stringify(result));
});
