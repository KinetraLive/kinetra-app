// Menus and popovers in Flows and Control's panels are never clipped (`pnpm shots:ui`). The flow
// inspector's "Connect to…" menu once opened inside the inspector, which scrolls (`overflow: auto`):
// lined up with its button's right edge it grew to the left and the inspector cut off the start of
// every item ("…ver on/off air: … › fired"). Each menu here opens from a scrolling panel (the
// inspector, the sources card, the toolbar); at every sample point across it the element on top is
// the menu itself, it stays inside the window, and long items keep their start (the end gets the
// ellipsis, the full text is the tooltip). At 1024 and 1440 px; screenshots into review/menus/.

import { mkdirSync } from "node:fs";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import type { FlowInfo } from "../../src/lib/types";
import { expect, test } from "../fixture";
import { m9Scenario, mirrorScreens, open, screensScenario, studioScenario } from "./harness";

const OUT = join(process.cwd(), "review", "menus", process.env.SHOT_SET ?? "after");
const THEME = process.env.SHOT_THEME === "light" ? "light" : "dark";
mkdirSync(OUT, { recursive: true });

const at = (x: number, y: number) => ({ x, y });

/** A flow whose nodes all describe themselves at length, wired into nothing yet: the Clear's
 * "Connect to… (in)" lists every one of their event outputs, each a long item. */
const LONG_FLOW: FlowInfo = {
  id: "flwlongnam",
  name: "Long labels",
  armed: false,
  retrigger: "restart",
  origin: null,
  nodes: [
    { id: "n1layer", type: "trigger.layer", config: { screenId: "s1main01ab", layerId: "l2guest", onAir: true }, position: at(0, 0) },
    { id: "n2cue", type: "trigger.cue", config: { label: "Next act after the long intermission and the sponsor reel" }, position: at(0, 200) },
    { id: "n3switch", type: "logic.switch", config: { cases: ["Headliner", "Support act"] }, position: at(260, 0) },
    { id: "n4take", type: "action.take", config: { screenId: "s1main01ab", layerId: "l2guest", forMs: 5000 }, position: at(260, 200) },
    {
      id: "n5log",
      type: "action.log",
      config: { message: "The headliner is on stage now, so the sponsor wall waits until the encore", toast: false },
      position: at(260, 400),
    },
    { id: "n6clear", type: "action.clear", config: { screenId: "s1main01ab", layerId: "l3bug" }, position: at(560, 200) },
  ],
  edges: [],
  lastFiredAt: null,
  updatedAt: new Date(Date.now() - 5 * 60_000).toISOString(),
  warnings: [],
  running: false,
  readOnly: false,
} as unknown as FlowInfo;

/** Sample points (5 × 5) inside the panel, clear of its rounded corners, and how many hit it. */
async function onTop(panel: Locator): Promise<{ hits: number; points: number }> {
  return panel.evaluate((el) => {
    const r = el.getBoundingClientRect();
    const inset = Math.max(4, Math.ceil(parseFloat(getComputedStyle(el).borderTopLeftRadius) * 0.3) + 1);
    let hits = 0;
    let points = 0;
    for (let i = 0; i < 5; i++) {
      for (let j = 0; j < 5; j++) {
        const x = r.left + inset + ((r.width - 2 * inset) * i) / 4;
        const y = r.top + inset + ((r.height - 2 * inset) * j) / 4;
        points++;
        const hit = document.elementFromPoint(x, y);
        if (hit && el.contains(hit)) hits++;
      }
    }
    return { hits, points };
  });
}

async function check(page: Page, panel: Locator, name: string) {
  await expect(panel).toBeVisible();
  await page.waitForTimeout(250);
  await page.screenshot({ path: join(OUT, `${name}.png`) });
  const box = (await panel.boundingBox())!;
  const view = page.viewportSize()!;
  const { hits, points } = await onTop(panel);
  expect(hits, `${name}: the panel is on top at every sample point`).toBe(points);
  expect(box.x, `${name}: inside the window (left)`).toBeGreaterThanOrEqual(0);
  expect(box.y, `${name}: inside the window (top)`).toBeGreaterThanOrEqual(0);
  expect(box.x + box.width, `${name}: inside the window (right)`).toBeLessThanOrEqual(view.width);
  expect(box.y + box.height, `${name}: inside the window (bottom)`).toBeLessThanOrEqual(view.height);
  expect(box.width, `${name}: at most 480 px wide`).toBeLessThanOrEqual(480);
}

/** Every item's text starts inside the menu (nothing cut at the start) and its tooltip is the full
 * label; returns the labels. */
async function itemsKeepTheirStart(menu: Locator): Promise<string[]> {
  return menu.evaluate((el) => {
    const m = el.getBoundingClientRect();
    return [...el.querySelectorAll<HTMLElement>("[role=menuitem]")].map((item) => {
      const name = item.querySelector<HTMLElement>(".name")!;
      const r = name.getBoundingClientRect();
      if (r.left < m.left || r.right > m.right) throw new Error(`"${item.title}" sticks out of the menu`);
      if (!item.title || !item.title.startsWith(name.textContent!.trim().slice(0, 10))) throw new Error(`"${name.textContent}" has no full-text tooltip`);
      return item.title;
    });
  });
}

for (const width of [1024, 1440]) {
  test.describe(`${width} px`, () => {
    test.beforeEach(async ({ page, context, server }) => {
      await page.setViewportSize({ width, height: 800 });
      await mirrorScreens(page, context, server, true);
    });

    test("flow inspector: Connect to… with long items opens whole, over the canvas", async ({ page }) => {
      const m = m9Scenario(THEME);
      await open(page, `/flows/${LONG_FLOW.id}`, { ...m, flows: [...(m.flows ?? []), LONG_FLOW] });
      const canvas = page.getByRole("application", { name: "Flow canvas" });
      await expect(canvas.locator(".svelte-flow__node")).toHaveCount(6, { timeout: 15_000 });
      await canvas.locator('[data-node="n6clear"]').click();
      const inspector = page.getByRole("complementary", { name: "Inspector" });
      await inspector.getByRole("button", { name: "Connect to… (in)" }).click();
      const menu = page.getByRole("menu", { name: "Connect to… (in)" });
      await check(page, menu, `${THEME}-${width}-connect-to`);
      const labels = await itemsKeepTheirStart(menu);
      expect(labels).toContain("Layer on/off air: Guest lower third goes on air › fired");
      expect(labels.some((l) => l.startsWith("Switch: 2 cases ›"))).toBe(true);
      expect(labels.some((l) => l.startsWith("Take: "))).toBe(true);
      // The menu is wider than the inspector: it reaches out over the canvas.
      const ib = (await inspector.boundingBox())!;
      expect((await menu.boundingBox())!.x).toBeLessThan(ib.x);

      // The same menu with its button moved to the window's left edge: it shifts right to stay inside.
      await page.keyboard.press("Escape");
      await inspector.evaluate((el) => {
        const r = el.getBoundingClientRect();
        el.style.transform = `translateX(${8 - r.left}px)`;
      });
      await inspector.getByRole("button", { name: "Connect to… (in)" }).click();
      await check(page, menu, `${THEME}-${width}-connect-to-left-edge`);
      await itemsKeepTheirStart(menu);

      // Escape closes it and gives focus back to its button.
      await page.keyboard.press("Escape");
      await expect(page.getByRole("menu")).toHaveCount(0);
      await expect(inspector.getByRole("button", { name: "Connect to… (in)" })).toBeFocused();
    });

    test("control: the sources card's Auto settings and the Clear screen menu open whole", async ({ page }) => {
      await open(page, "/control", {
        ...screensScenario(THEME),
        prefsUiMode: "advanced",
        control: { selectedScreenId: "s1main01ab", gridColumns: 2, liveEdit: "onTake", view: "single" },
      } as never);
      const gear = page.getByRole("button", { name: /^Auto-advance settings of / }).first();
      await gear.click();
      await check(page, page.getByRole("dialog", { name: /^Auto-advance · / }), `${THEME}-${width}-auto-settings`);
      await page.keyboard.press("Escape");
      await expect(page.getByRole("dialog", { name: /^Auto-advance · / })).toHaveCount(0);

      await page.getByRole("button", { name: "More clear options" }).click();
      await check(page, page.getByRole("menu", { name: "More clear options" }), `${THEME}-${width}-clear-menu`);
    });

    test("control: Studio mode's settings and the transition popover open whole", async ({ page }) => {
      await open(page, "/control", studioScenario(THEME, "single"));
      await page.getByRole("button", { name: "Studio mode settings" }).click();
      await check(page, page.getByRole("dialog", { name: "Studio mode" }), `${THEME}-${width}-studio-settings`);
      await page.keyboard.press("Escape");

      await page.getByRole("button", { name: /^Transition: / }).click();
      await check(page, page.getByRole("dialog", { name: "Transition" }), `${THEME}-${width}-transition`);
    });
  });
}
