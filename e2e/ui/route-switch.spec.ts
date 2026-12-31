// Switching between Control and Polls: nothing moves while the next page appears (`pnpm shots:ui`).
// It once did: PANIC (now Clear all, in the Clear screen menu) widened when its key label arrived with the commands chunk (the toolbar slid
// left), Control's side panel grew as the template, source and flow lists came in, and the Polls
// page reflowed when the QR code arrived. Each switch here must cause no layout shift at all
// (the browser's layout-shift entries, which name what moved).

import type { Page } from "@playwright/test";
import { expect, test } from "../fixture";
import { mirrorScreens, open, pollsScenario, screensScenario, studioScenario } from "./harness";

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
  // The polls come from the server: a realistic round trip, so a page that waits for it shows.
  // With outputs: Control's outputs strip once appeared a moment after the page and pushed it down.
  const out = (id: string, name: string, kind: "display" | "ndi", screenId: string) => ({
    id, kind, name, enabled: true,
    display: kind === "ndi" ? { id: "", name: "", edidKey: "", width: 0, height: 0 } : { id: "d-" + id, name: "[Display]", edidKey: "d-" + id, width: 1920, height: 1080 },
    screenId, mode: "fill" as const, background: { kind: "black" as const }, keyOf: null, alwaysOnTop: false,
    ...(kind === "ndi" ? { ndi: { rate: "50", alpha: true, premultiplied: false, groups: null, bus: "program" } } : {}),
  });
  const disp = (id: string) => ({ id, name: "[Display]", edidKey: id, x: 0, y: 0, width: 1920, height: 1080, refreshHz: 60, primary: false, hasMainWindow: false });
  await open(page, "/control", {
    ...pollsScenario("dark"),
    slow: { list_polls: 400, polls_quota: 400 },
    displays: [disp("d-out1fill00")],
    outputs: [out("out1fill00", "Program fill", "display", "s1main01ab"), out("ndi1main00", "Kinetra Main", "ndi", "s1main01ab")] as never,
  });
  // Real motion settings (the harness opens with reduced motion, which hid an entry animation).
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await expect(page.getByRole("button", { name: "More clear options" }).first()).toBeVisible({ timeout: 15_000 });
  await page.waitForTimeout(1500);
  await observe(page);
  // The first visit waits for the server once.
  await go(page, "Polls");
  await go(page, "Control");
  for (let round = 1; round <= 2; round++) {
    const t0 = Date.now();
    await page.getByRole("link", { name: "Polls" }).first().click();
    // A return visit draws the page as it was left, before the server has answered (400 ms).
    await expect(page.getByRole("heading", { name: "Who wins tonight?" })).toBeVisible({ timeout: 200 });
    expect(Date.now() - t0, `round ${round}: the poll shows before the server answers`).toBeLessThan(400);
    await page.evaluate(() => ((window as unknown as { __shifts: string[] }).__shifts.length = 0));
    await page.waitForTimeout(1500);
    expect(await page.evaluate(() => [...(window as unknown as { __shifts: string[] }).__shifts]), `round ${round}: Control → Polls`).toEqual([]);
    await page.screenshot({ path: `review/route-switch/polls-${round}.png` });
    expect(await go(page, "Control"), `round ${round}: Polls → Control`).toEqual([]);
    await page.screenshot({ path: `review/route-switch/control-${round}.png` });
  }
});

test("Studio mode: nothing moves when switching between Control and Polls", async ({ page, context, server }) => {
  await mirrorScreens(page, context, server);
  const polls = pollsScenario("dark");
  // The Studio stage and row parts are a chunk: each visit once drew Control without them and
  // swapped them in a moment later.
  await open(page, "/control", { ...studioScenario("dark", "single"), polls: polls.polls, pollQuota: polls.pollQuota });
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await expect(page.getByRole("button", { name: "More clear options" }).first()).toBeVisible({ timeout: 15_000 });
  await page.waitForTimeout(1500);
  await observe(page);
  await go(page, "Polls");
  for (let round = 1; round <= 2; round++) {
    expect(await go(page, "Control"), `round ${round}: Polls → Control`).toEqual([]);
    await page.screenshot({ path: `review/route-switch/studio-control-${round}.png` });
    expect(await go(page, "Polls"), `round ${round}: Control → Polls`).toEqual([]);
  }
});

/**
 * What `main` shows: every box with its place and layout size (iframe contents left out), as
 * text. Sizes are layout sizes, so a running transform animation (a countdown bar) isn't a change.
 */
function layoutOf(): string {
  const main = document.querySelector("main");
  if (!main) return "";
  const out: string[] = [];
  const walk = (el: Element, depth: number) => {
    const r = el.getBoundingClientRect();
    const h = el instanceof HTMLElement;
    const w = h ? el.offsetWidth : r.width;
    const ht = h ? el.offsetHeight : r.height;
    if (w > 0 && ht > 0) {
      out.push(`${depth} ${el.tagName.toLowerCase()} ${Math.round(r.x)},${Math.round(r.y)} ${Math.round(w)}×${Math.round(ht)}`);
    }
    if (el.tagName !== "IFRAME") for (const c of el.children) walk(c, depth + 1);
  };
  walk(main, 0);
  return out.join("\n");
}

test("a return visit to every list page draws its final layout in the first frame, and nothing moves", async ({ page, context, server }) => {
  await mirrorScreens(page, context, server);
  // Every list command is slow: a page that waits for one shows it.
  const slow = Object.fromEntries(
    ["list_templates", "list_presets", "list_sources", "list_screen_docs", "list_flows", "list_recipe_instances", "get_template", "get_template_metas", "list_polls", "polls_quota"].map((c) => [c, 300]),
  );
  const polls = pollsScenario("dark");
  await page.addInitScript(`window.__layoutOf = ${layoutOf.toString()}`);
  await open(page, "/dashboard", { ...screensScenario("dark"), polls: polls.polls, pollQuota: polls.pollQuota, slow });
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await expect(page.getByRole("heading", { level: 1 }).first()).toBeVisible({ timeout: 15_000 });
  const ROUTES: [string, string][] = [
    ["Templates", "/templates"],
    ["Sources", "/sources"],
    ["Screens", "/screens"],
    ["Flows", "/flows"],
    ["Polls", "/polls"],
    ["Control", "/control"],
    ["Dashboard", "/dashboard"],
  ];
  await observe(page);
  // First visits: chunks and data load once.
  for (const [link] of ROUTES) await go(page, link);
  for (const [link, path] of ROUTES) {
    await page.evaluate(() => ((window as unknown as { __shifts: string[] }).__shifts.length = 0));
    await page.getByRole("link", { name: link }).first().click();
    // The first frame the new page is drawn in.
    await page.waitForFunction((p) => location.pathname === p, path);
    const first = await page.evaluate(
      () => new Promise<string>((r) => requestAnimationFrame(() => r((window as unknown as { __layoutOf: () => string }).__layoutOf()))),
    );
    await page.waitForTimeout(1200);
    const settled = await page.evaluate(layoutOf);
    expect(first, `${path}: the first frame is the final layout`).toBe(settled);
    expect(await page.evaluate(() => [...(window as unknown as { __shifts: string[] }).__shifts]), `${path}: layout shifts`).toEqual([]);
  }
});
