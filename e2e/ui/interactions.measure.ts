// Interactions (`pnpm perf:ui`; kinetra-private docs/PERF_PASS_PLAN.md, phase 0): the built app
// with the mock backend, the real renderer through the fixture server. Loads the picker and the
// app cold (browser cache off), then opens every route twice (first visit, return visit) and
// records per visit: ms to the last DOM change ("settled"), layout shift, long tasks, preview
// iframe loads, and every IPC call (command, reply size). It runs twice: instant IPC and 20 ms
// added per call; the difference / 20 ms ≈ how many calls a page waits for one after another.
// The mock answers at once, so these are the frontend's own costs; the real app adds the Rust
// side (startup and open lines in the log, perf mode for the rest). Results: review/perf/.

import type { Page } from "@playwright/test";
import { test } from "../fixture";
import { mirrorScreens, pollsScenario, screensScenario } from "./harness";
import { installMockTauri, type MockScenario } from "./mock-tauri";
import { mkdirSync, writeFileSync } from "node:fs";

test.use({ viewport: { width: 1440, height: 900 } });
test.setTimeout(600_000);

const OUT = "review/perf/interactions.json";

function wrapIpc(latency: number) {
  const w = window as unknown as {
    __ipc: { cmd: string; t0: number; t1: number; size: number }[];
    __TAURI_INTERNALS__: { invoke: (c: string, a?: unknown) => Promise<unknown> };
  };
  w.__ipc = [];
  const i = w.__TAURI_INTERNALS__;
  const orig = i.invoke.bind(i);
  i.invoke = async (cmd: string, args?: unknown) => {
    const t0 = performance.now();
    if (latency && !cmd.startsWith("plugin:")) await new Promise((r) => setTimeout(r, latency));
    const r = await orig(cmd, args);
    let size = 0;
    try {
      size = JSON.stringify(r ?? null).length;
    } catch {}
    w.__ipc.push({ cmd, t0, t1: performance.now(), size });
    return r;
  };
}

async function openWith(page: Page, path: string, s: MockScenario, latency: number) {
  await page.emulateMedia({ colorScheme: s.theme, reducedMotion: "no-preference" });
  await page.addInitScript(installMockTauri, s);
  await page.addInitScript(wrapIpc, latency);
  await page.goto(path);
}

/** Time from now until the content pane stops changing (last childList/text mutation), first change, shifts, long tasks. */
function watch(page: Page, trigger: string | null, ms = 1500) {
  return page.evaluate(
    ({ trigger, ms }) =>
      new Promise<Record<string, unknown>>((resolve) => {
        const w = window as unknown as { __ipc: { cmd: string; t0: number; t1: number; size: number }[] };
        const ipcFrom = w.__ipc.length;
        const t0 = performance.now();
        let first = -1;
        let last = 0;
        let mutations = 0;
        let shift = 0;
        const longs: number[] = [];
        let iframeLoads = 0;
        let lastIframe = -1;
        const mo = new MutationObserver((recs) => {
          const t = performance.now() - t0;
          mutations += recs.length;
          if (first < 0) first = t;
          last = t;
        });
        mo.observe(document.body, { childList: true, subtree: true, characterData: true });
        const po = new PerformanceObserver((l) => {
          for (const e of l.getEntries() as unknown as { entryType: string; value?: number; duration: number; hadRecentInput?: boolean }[]) {
            if (e.entryType === "layout-shift" && !e.hadRecentInput) shift += e.value ?? 0;
            if (e.entryType === "longtask") longs.push(Math.round(e.duration));
          }
        });
        po.observe({ type: "layout-shift", buffered: false });
        po.observe({ type: "longtask", buffered: false });
        const onload = (e: Event) => {
          if ((e.target as Element)?.tagName === "IFRAME") {
            iframeLoads++;
            lastIframe = performance.now() - t0;
          }
        };
        document.addEventListener("load", onload, true);
        if (trigger) {
          const a = document.createElement("a");
          a.href = trigger;
          document.body.append(a);
          a.click();
          a.remove();
        }
        setTimeout(() => {
          mo.disconnect();
          po.disconnect();
          document.removeEventListener("load", onload, true);
          const calls = w.__ipc.slice(ipcFrom).filter((c) => !c.cmd.startsWith("plugin:"));
          const listens = w.__ipc.slice(ipcFrom).filter((c) => c.cmd.startsWith("plugin:event|listen")).length;
          resolve({
            firstChangeMs: Math.round(first),
            settledMs: Math.round(last),
            mutations,
            shift: Number(shift.toFixed(4)),
            longTasks: longs,
            iframeLoads,
            lastIframeMs: Math.round(lastIframe),
            ipc: calls.length,
            ipcBytes: calls.reduce((n, c) => n + c.size, 0),
            listens,
            cmds: calls.map((c) => `${c.cmd}:${c.size}@${Math.round(c.t0 - t0)}-${Math.round(c.t1 - t0)}`),
          });
        }, ms);
      }),
    { trigger, ms },
  );
}

const results: Record<string, unknown> = {};

for (const latency of [0, 20]) {
  test(`cold load and route switches, IPC latency ${latency} ms`, async ({ page, context, server }) => {
    const cdp = await context.newCDPSession(page);
    await cdp.send("Network.enable");
    await cdp.send("Network.setCacheDisabled", { cacheDisabled: true });
    const r: Record<string, unknown> = {};

    // Picker cold load.
    await openWith(page, "/", { ...screensScenario("dark"), noProject: true, recents: [
      { path: "C:/Shows/Evening", name: "Evening news", lastOpenedAt: new Date().toISOString(), missing: false },
    ] }, latency);
    await page.getByText("Evening news").first().waitFor();
    r.picker = await page.evaluate(() => {
      const nav = performance.getEntriesByType("navigation")[0] as PerformanceNavigationTiming;
      const paint = performance.getEntriesByType("paint").map((p) => `${p.name}:${Math.round(p.startTime)}`);
      const js = performance.getEntriesByType("resource").filter((e) => e.name.endsWith(".js")) as PerformanceResourceTiming[];
      const w = window as unknown as { __ipc: { cmd: string; t1: number }[] };
      return {
        domContentLoaded: Math.round(nav.domContentLoadedEventEnd),
        paint,
        jsFiles: js.length,
        jsBytes: js.reduce((n, e) => n + e.encodedBodySize, 0),
        lastJsEnd: Math.round(Math.max(...js.map((e) => e.responseEnd))),
        ipcBeforeVisible: w.__ipc.filter((c) => !c.cmd.startsWith("plugin:")).map((c) => `${c.cmd}@${Math.round(c.t1)}`),
      };
    });

    // App cold load with a project open (a webview reload; also what follows open_project).
    const page2 = await context.newPage();
    const cdp2 = await context.newCDPSession(page2);
    await cdp2.send("Network.enable");
    await cdp2.send("Network.setCacheDisabled", { cacheDisabled: true });
    const scenario = { ...screensScenario("dark"), polls: pollsScenario("dark").polls, pollQuota: pollsScenario("dark").pollQuota };
    await mirrorScreens(page2, context, server);
    await openWith(page2, "/dashboard", scenario, latency);
    await page2.getByRole("heading", { level: 1 }).first().waitFor();
    r.dashboardCold = await page2.evaluate(() => {
      const js = performance.getEntriesByType("resource").filter((e) => e.name.endsWith(".js")) as PerformanceResourceTiming[];
      const w = window as unknown as { __ipc: { cmd: string; size: number; t1: number }[] };
      const calls = w.__ipc.filter((c) => !c.cmd.startsWith("plugin:"));
      return {
        h1VisibleMs: Math.round(performance.now()),
        jsFiles: js.length,
        jsBytes: js.reduce((n, e) => n + e.encodedBodySize, 0),
        ipc: calls.length,
        ipcBytes: calls.reduce((n, c) => n + c.size, 0),
        cmds: calls.map((c) => `${c.cmd}:${c.size}@${Math.round(c.t1)}`),
      };
    });
    await page2.waitForTimeout(1500);

    const tid = scenario.templates?.[0]?.id ?? "";
    const ROUTES = ["/templates", `/templates/${tid}`, "/sources", "/screens", "/screens/s1main01ab", "/flows", "/polls", "/control", "/dashboard"];
    const first: Record<string, unknown> = {};
    for (const route of ROUTES) first[route] = await watch(page2, route);
    r.firstVisit = first;
    // The browser cache back on for return visits (chunks loaded once, as in the app).
    await cdp2.send("Network.setCacheDisabled", { cacheDisabled: false });
    const again: Record<string, unknown> = {};
    for (const route of ROUTES) again[route] = await watch(page2, route);
    r.returnVisit = again;
    // Control ↔ Polls ↔ Templates, three rounds (return visits).
    const loops: unknown[] = [];
    for (let i = 0; i < 3; i++) for (const route of ["/polls", "/control", "/templates", "/control"]) loops.push({ route, ...(await watch(page2, route, 1200)) });
    r.loops = loops;
    results[`latency${latency}`] = r;
    mkdirSync("review/perf", { recursive: true });
    writeFileSync(OUT, JSON.stringify(results, null, 2));
    type Visit = { settledMs: number; shift: number; ipc: number; ipcBytes: number; lastIframeMs: number };
    console.log(`IPC latency ${latency} ms: route, first visit / return visit settled (ms), shift, calls, reply bytes, last preview load`);
    for (const route of ROUTES) {
      const a = first[route] as Visit;
      const b = again[route] as Visit;
      console.log(
        `  ${route.padEnd(26)} ${String(a.settledMs).padStart(4)} / ${String(b.settledMs).padStart(4)}  shift ${b.shift}  ${b.ipc} calls  ${b.ipcBytes} B  preview ${b.lastIframeMs}`,
      );
    }
  });
}
