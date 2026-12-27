// Builds the soak show project (S1) with Kinetra's own code, through the fixture server, then
// copies it to --out. Usage:
//   node scripts/soak/make-project.mjs [--fixture <fixture_server.exe>] [--out <folder>] [--mock-port 7799]
// The fixture server: cargo build --release --example fixture_server (see README.md).
import { cp, mkdir, readdir, readFile, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { args, fixture, ROOT, sleep } from "./lib.mjs";

const a = args();
const exe = a.fixture ?? path.join(ROOT, "src-tauri", "target", "release", "examples", "fixture_server.exe");
const out = path.resolve(a.out ?? path.join(os.homedir(), "Documents", "Kinetra Soak Show"));
const mockPort = Number(a["mock-port"] ?? 7799);

if ((await readdir(out).catch(() => [])).length) {
  console.error(`${out} is not empty; pass another --out or remove it first.`);
  process.exit(1);
}

/** The screens and layers the driver expects (ids are fixed; driver.mjs uses them). */
export const SHOW = {
  main: "soakmain",
  news: "soaknews",
  sport: "soaksport",
  sponsors: "soakspons",
  studio: "soakstudio",
};

const fx = await fixture(exe);
const tpl = {};
for (const id of ["lower-third", "corner-bug", "ticker", "countdown", "scoreboard", "sponsor-slideshow", "fullscreen-title"]) {
  tpl[id] = await fx.cmd(`addtemplate ${id}`);
}

// Data: the mock API (driver.mjs serves it) and the sponsor rows.
const api = await fx.cmd(
  `apisource ${JSON.stringify({
    name: "Soak scores",
    kind: "api",
    request: { url: `http://127.0.0.1:${mockPort}/scores`, method: "GET", headers: [] },
    format: "json",
    mapping: {
      rows: "/items",
      columns: ["home", "home_score", "away", "away_score", "period"].map((key) => ({
        key,
        label: key,
        kind: "text",
        path: `/${key}`,
      })),
      csv: { header: true, delimiter: "auto" },
    },
    poll: { intervalMs: 5000, onlyWhenUsed: true, paused: false },
  })}`,
);
const sponsors = await fx.cmd(
  `addsource ${JSON.stringify({
    name: "Soak sponsors",
    columns: [
      { key: "logo", label: "Logo", kind: "image" },
      { key: "name", label: "Name" },
      { key: "tagline", label: "Tagline" },
      { key: "tier", label: "Tier" },
      { key: "duration", label: "Duration" },
    ],
    rows: ["Fjordline", "Nordvik Bank", "Aurora Energy", "Havbris", "Kystnett"].map((name, i) => ({
      logo: "",
      name,
      tagline: ["Proud partner", "Main sponsor", "Powering the event", "Official supplier", "Connectivity partner"][i],
      tier: i < 2 ? "gold" : "silver",
      duration: "",
    })),
  })}`,
);
await fx.cmd(`autoadvance ${sponsors} ${JSON.stringify({ everyMs: 6000, loop: true, transition: "update" })}`);

const timer = (base, dir) => JSON.stringify({ run: false, at: 0, base, dir, end: "stop" });
const layer = (id, name, templateId, design, fields, extra = {}) => ({
  id,
  name,
  kind: "template",
  templateId,
  rect: { x: design.x ?? 0, y: design.y ?? 0, w: design.w, h: design.h },
  sizing: design.sizing ?? "reflow",
  fields,
  vars: {},
  ...extra,
});
const screen = (id, name, layers) =>
  fx.cmd(
    `savescreen ${JSON.stringify({ id, name, width: 1920, height: 1080, background: "transparent", layers, updatedAt: "" })}`,
  );

await screen(SHOW.main, "Soak Main", [
  layer("lt", "Lower third", tpl["lower-third"], { x: 115, y: 783, w: 960, h: 200, sizing: "fit" }, {
    label: "Live",
    name: "Ingrid Vale",
    title: "Host",
  }),
  layer("bug", "Corner bug", tpl["corner-bug"], { x: 1584, y: 65, w: 240, h: 75, sizing: "fit" }, { text: "LIVE" }),
]);
await screen(SHOW.news, "Soak News", [
  layer("cd", "Countdown", tpl.countdown, { w: 1920, h: 1080 }, {
    title: "Doors open in",
    countdown: timer(10 * 3600_000, "down"),
    subtitle: "Soak test",
  }),
  layer("tick", "Ticker", tpl.ticker, { y: 932, w: 1920, h: 72 }, {
    label: "News",
    items: JSON.stringify(
      ["Soak test running", "Kinetra keeps the show on air", "Next update in five minutes", "Weather: clear skies"].map(
        (text) => ({ text }),
      ),
    ),
  }),
]);
await screen(SHOW.sport, "Soak Sport", [
  layer(
    "score",
    "Scoreboard",
    tpl.scoreboard,
    { x: 96, y: 65, w: 700, h: 68, sizing: "fit" },
    { home: "", home_score: "0", away: "", away_score: "0", period: "", clock: timer(0, "up") },
    {
      bindings: Object.fromEntries(
        ["home", "home_score", "away", "away_score", "period"].map((k) => [k, { sourceId: api, column: k }]),
      ),
    },
  ),
]);
await screen(SHOW.sponsors, "Soak Sponsors", [
  layer(
    "slides",
    "Sponsors",
    tpl["sponsor-slideshow"],
    { x: 1285, y: 594, w: 520, h: 400, sizing: "fit" },
    { label: "Thanks to", slides: "[]" },
    { bindings: { slides: { sourceId: sponsors, column: "" } } },
  ),
]);
await screen(SHOW.studio, "Soak Studio", [
  layer("title", "Title", tpl["fullscreen-title"], { w: 1920, h: 1080 }, {
    kicker: "Soak test",
    title: "Studio take",
    subtitle: "Every minute",
  }),
]);

// The lower third: take, 8 s on air, clear, 12 s pause, forever. Started by the driver (GO).
let x = 0;
const node = (id, type, config) => ({ id, type, config, position: { x: (x += 240), y: 0 } });
const ev = (from, port, to, toPort = "in") => ({
  id: `e-${from}-${port}-${to}`,
  from: { node: from, port },
  to: { node: to, port: toPort },
  kind: "event",
});
const flow = await fx.cmd(
  `saveflow ${JSON.stringify({
    name: "Soak lower third loop",
    armed: true,
    nodes: [
      node("cue", "trigger.cue", { label: null }),
      node("loop", "logic.repeat", { count: null, delayMs: 12000 }),
      node("take", "action.take", { screenId: SHOW.main, layerId: "lt", forMs: null }),
      node("hold", "logic.delay", { ms: 8000 }),
      node("clear", "action.clear", { screenId: SHOW.main, layerId: "lt" }),
    ],
    edges: [ev("cue", "fired", "loop"), ev("loop", "body", "take"), ev("take", "done", "hold"), ev("hold", "out", "clear")],
  })}`,
);

// Studio mode on: the driver cues and takes Soak Studio every minute.
await fx.cmd(
  `studio ${JSON.stringify({ enabled: true, previewAfterTake: "keep", transition: { kind: "crossfade", ms: 500 } })}`,
);

// Reopening the project flushes every coalesced write before the copy.
const dir = await fx.cmd("dir");
await fx.cmd(`openproject ${dir}`);
await sleep(500);
await mkdir(out, { recursive: true });
await cp(dir, out, { recursive: true, filter: (p) => !p.includes(`${path.sep}.backups`) });
await fx.quit();
const projectFile = path.join(out, "project.json");
const project = JSON.parse(await readFile(projectFile, "utf8"));
project.name = "Kinetra Soak Show";
await writeFile(projectFile, JSON.stringify(project, null, 2) + "\n");
console.log(JSON.stringify({ out, flow, api, sponsors, screens: SHOW }, null, 2));
