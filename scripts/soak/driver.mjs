// Drives a soak run through the Control API and logs what happens to <out>/driver.jsonl.
//
//   node scripts/soak/driver.mjs --run S1 --hours 8 --out <folder> [--base http://127.0.0.1:7770]
//                                [--mock-port 7799] [--obs]
//   node scripts/soak/driver.mjs --run S2 --hours 4 --out <folder>
//
// S1 (show day) expects the project from make-project.mjs, open, with Studio mode on: it serves
// the mock API, puts the persistent graphics on air, starts both timers and the lower-third cue,
// then cues and takes Soak Studio every minute (each take's latency is measured on a renderer
// socket), checks the on-air state every 5 minutes, and at the end presses Clear all and checks
// that nothing is left on air. S2 adds 8 Control API WebSocket clients sending ~10 commands/s in
// all. --obs reads OBS's stats every minute through obs-websocket (its password is read from OBS's
// own config into memory, never logged).
//
// The token comes from the Windows Credential Manager (token.ps1) or KINETRA_TOKEN; it is never
// printed or written.
import { appendFileSync, mkdirSync, readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import http from "node:http";
import path from "node:path";
import { args, controlApi, controlToken, sleep } from "./lib.mjs";

const a = args();
const run = String(a.run ?? "S1").toUpperCase();
const base = String(a.base ?? "http://127.0.0.1:7770").replace(/\/$/, "");
const hours = Number(a.hours ?? 8);
const outDir = path.resolve(a.out ?? ".");
const mockPort = Number(a["mock-port"] ?? 7799);
const endAt = Date.now() + hours * 3600_000;
// For a quick try-out: seconds between Studio takes and between on-air checks.
const takeEvery = Number(a["take-every"] ?? 60) * 1000;
const checkEvery = Number(a["check-every"] ?? 300) * 1000;
mkdirSync(outDir, { recursive: true });
const logFile = path.join(outDir, "driver.jsonl");

const S = { main: "soakmain", news: "soaknews", sport: "soaksport", sponsors: "soakspons", studio: "soakstudio" };
const ON_AIR = [`${S.main}.bug`, `${S.news}.cd`, `${S.news}.tick`, `${S.sport}.score`, `${S.sponsors}.slides`];

function log(kind, data = {}) {
  appendFileSync(logFile, JSON.stringify({ t: new Date().toISOString(), kind, ...data }) + "\n");
}
let stopping = false;
process.on("SIGINT", () => (stopping = true));
process.on("SIGTERM", () => (stopping = true));
/** Sleeps until `ms` passed, the run's end, or Ctrl+C. */
async function wait(ms) {
  const until = Math.min(Date.now() + ms, endAt);
  while (!stopping && Date.now() < until) await sleep(Math.min(1000, until - Date.now()));
}

const api = controlApi(base, controlToken());
async function must(action, args) {
  const r = await api.command(action, args);
  if (r.status !== 200) log("cmd-error", { action, args, status: r.status, code: r.json?.code, message: r.json?.message });
  return r.status === 200;
}

// ---- mock API: one match whose score changes every 5 s -------------------------------------
function startMock() {
  const server = http.createServer((req, res) => {
    const n = Math.floor(Date.now() / 5000);
    const body = JSON.stringify({
      items: [
        { home: "Nordvik", home_score: String(n % 7), away: "Fjordby", away_score: String((n >> 3) % 5), period: `P${(n % 3) + 1}` },
      ],
    });
    res.writeHead(req.url?.startsWith("/scores") ? 200 : 404, { "Content-Type": "application/json" });
    res.end(body);
  });
  server.listen(mockPort, "127.0.0.1");
  return server;
}

// ---- renderer sockets: latency from a command to the first message on the screen's bus ------
function rendererSocket(screen) {
  const url = `${base.replace(/^http/, "ws")}/ws?screen=${screen}&mute=1`;
  const s = { waiters: [], ws: null, messages: 0, reconnects: 0 };
  const open = () => {
    const ws = new WebSocket(url);
    s.ws = ws;
    ws.onmessage = () => {
      s.messages++;
      const now = performance.now();
      for (const w of s.waiters.splice(0)) w(now);
    };
    ws.onclose = () => {
      if (stopping || s.closed) return;
      s.reconnects++;
      log("renderer-reconnect", { screen });
      setTimeout(open, 1000);
    };
    ws.onerror = () => {};
  };
  open();
  s.next = (timeoutMs = 5000) =>
    new Promise((resolve) => {
      const timer = setTimeout(() => resolve(null), timeoutMs);
      s.waiters.push((t) => (clearTimeout(timer), resolve(t)));
    });
  s.close = () => ((s.closed = true), s.ws?.close());
  return s;
}

/** Runs `fn` and returns ms until the next renderer message on `sock` (null: none in 5 s). */
async function timed(sock, fn) {
  await sleep(300); // let earlier messages settle
  const t0 = performance.now();
  const got = sock.next();
  const ok = await fn();
  const t1 = await got;
  return ok && t1 !== null ? Math.round((t1 - t0) * 100) / 100 : null;
}

// ---- OBS stats through obs-websocket 5 --------------------------------------------------------
async function obsStats() {
  const cfgPath = path.join(process.env.APPDATA ?? "", "obs-studio", "plugin_config", "obs-websocket", "config.json");
  let cfg = {};
  try {
    cfg = JSON.parse(readFileSync(cfgPath, "utf8"));
  } catch {
    return null;
  }
  if (cfg.server_enabled === false) return { error: "obs-websocket is off" };
  const port = cfg.server_port ?? 4455;
  return new Promise((resolve) => {
    const ws = new WebSocket(`ws://127.0.0.1:${port}`, "obswebsocket.json");
    const done = (v) => (clearTimeout(timer), ws.close(), resolve(v));
    const timer = setTimeout(() => done({ error: "timeout" }), 5000);
    ws.onerror = () => done({ error: "OBS not reachable" });
    ws.onmessage = (e) => {
      const m = JSON.parse(String(e.data));
      if (m.op === 0) {
        const d = { rpcVersion: 1 };
        const auth = m.d.authentication;
        if (auth) {
          const sha = (s) => createHash("sha256").update(s).digest("base64");
          d.authentication = sha(sha((cfg.server_password ?? "") + auth.salt) + auth.challenge);
        }
        ws.send(JSON.stringify({ op: 1, d }));
      } else if (m.op === 2) {
        ws.send(JSON.stringify({ op: 6, d: { requestType: "GetStats", requestId: "s" } }));
      } else if (m.op === 7) {
        const r = m.d.responseData ?? {};
        done({
          cpu: r.cpuUsage,
          mb: r.memoryUsage,
          fps: r.activeFps,
          renderMs: r.averageFrameRenderTime,
          renderSkipped: r.renderSkippedFrames,
          renderTotal: r.renderTotalFrames,
          outputSkipped: r.outputSkippedFrames,
          outputTotal: r.outputTotalFrames,
        });
      }
    };
  });
}

// ---- S1 ----------------------------------------------------------------------------------------
async function showDay() {
  const state = await api.state();
  if (!state) throw new Error("Control API: no state (is it on, with the soak project open?)");
  for (const id of Object.values(S)) if (!state.screens?.[id]) throw new Error(`screen ${id} missing: open the soak project`);
  if (!state.studio_mode) throw new Error("Studio mode is off: the soak project turns it on; switch it on in Control");
  const cue = Object.entries(state.cue_lists?.cues?.cues ?? {}).find(([, c]) => c.name === "Soak lower third loop")?.[0];
  if (!cue) throw new Error("cue 'Soak lower third loop' missing");

  for (const key of ON_AIR) if (!state.layers[key]?.on_air) await must("take", { layer: key });
  for (const screen of [S.main, S.news, S.sport, S.sponsors]) await must("studio_take", { screen, transition: "cut" });
  await must("timer", { layer: `${S.news}.cd`, field: "countdown", op: "start" });
  await must("timer", { layer: `${S.sport}.score`, field: "clock", op: "start" });
  if (!state.cue_lists.cues.cues[cue].running) await must("run_cue", { cue });
  log("show-started", { cue });

  const studio = rendererSocket(S.studio);
  await sleep(1000);
  let nextTake = Date.now();
  let nextCheck = Date.now() + checkEvery;
  let nextObs = a.obs ? Date.now() : Infinity;
  let titleOn = Boolean(state.layers[`${S.studio}.title`]?.on_air);
  while (!stopping && Date.now() < endAt) {
    if (Date.now() >= nextTake) {
      nextTake += takeEvery;
      const ok = await must(titleOn ? "clear" : "take", { layer: `${S.studio}.title` });
      const ms = await timed(studio, () => must("studio_take", { screen: S.studio, transition: "auto" }));
      titleOn = !titleOn;
      log("latency", { what: "studio_take", ms, ok });
    }
    if (Date.now() >= nextCheck) {
      nextCheck += checkEvery;
      const st = await api.state();
      const off = ON_AIR.filter((k) => !st?.layers?.[k]?.on_air);
      const running = st?.cue_lists?.cues?.cues?.[cue]?.running ?? null;
      log("check", { offAir: off, cueRunning: running, rendererMessages: studio.messages, reconnects: studio.reconnects });
    }
    if (Date.now() >= nextObs) {
      nextObs += 60_000;
      log("obs", (await obsStats()) ?? { error: "no obs-websocket config" });
    }
    await wait(Math.max(200, Math.min(nextTake, nextCheck, nextObs) - Date.now()));
  }
  studio.close();
}

// ---- S2: 8 WebSocket clients -------------------------------------------------------------------
function loadClient(i, totals) {
  let corr = 0;
  const pending = new Map();
  const ws = new WebSocket(`${base.replace(/^http/, "ws")}/api/control`, {
    protocols: ["kinetra-control-local.v1"],
    headers: { Authorization: `Bearer ${api.token}` },
  });
  const c = { ws, ready: false };
  ws.onopen = () => ws.send(JSON.stringify({ t: "hello", protocol: 1, client: `kinetra-soak/${i}` }));
  ws.onmessage = (e) => {
    const m = JSON.parse(String(e.data));
    if (m.t === "welcome") c.ready = true;
    else if (m.t === "diff" || m.t === "snapshot") totals[m.t]++;
    else if (m.t === "result") {
      const t0 = pending.get(m.corr);
      pending.delete(m.corr);
      totals[m.ok ? "ok" : "refused"]++;
      if (!m.ok) totals.codes[m.code] = (totals.codes[m.code] ?? 0) + 1;
      if (t0 !== undefined) totals.ms.push(performance.now() - t0);
    }
  };
  ws.onclose = (e) => {
    c.ready = false;
    if (!stopping && !c.closing) {
      totals.closes++;
      log("client-closed", { client: i, code: e.code });
    }
  };
  c.send = (action, args) => {
    if (!c.ready) return;
    const id = `c${i}-${++corr}`;
    pending.set(id, performance.now());
    totals.sent++;
    ws.send(JSON.stringify({ t: "command", corr: id, action, args }));
  };
  return c;
}

async function apiLoad() {
  const token = controlToken();
  api.token = token;
  const totals = () => ({ sent: 0, ok: 0, refused: 0, closes: 0, diff: 0, snapshot: 0, codes: {}, ms: [] });
  let t = totals();
  const clients = Array.from({ length: 8 }, (_, i) => loadClient(i, t));
  const pick = (n) => [
    () => ["set_fields", { layer: `${S.studio}.title`, values: { subtitle: `Load ${n}` } }],
    () => ["source_step", { source: Object.keys(stateCache.sources ?? {})[0], dir: "next" }],
    () => ["toggle", { layer: `${S.studio}.title` }],
    () => ["studio_take", { screen: S.studio, transition: "cut" }],
  ][n % 4]();
  let stateCache = (await api.state()) ?? {};
  let n = 0;
  let nextReport = Date.now() + 60_000;
  while (!stopping && Date.now() < endAt) {
    // ~10 commands a second in all, round robin over the clients.
    const c = clients[n % clients.length];
    const [action, args] = pick(n++);
    c.send(action, args);
    if (Date.now() >= nextReport) {
      nextReport += 60_000;
      const ms = t.ms.sort((x, y) => x - y);
      const q = (p) => (ms.length ? Math.round(ms[Math.min(ms.length - 1, Math.floor(p * ms.length))] * 100) / 100 : null);
      log("load", { ...t, ms: undefined, p50: q(0.5), p95: q(0.95), connected: clients.filter((x) => x.ready).length });
      const fresh = totals();
      Object.assign(t, fresh);
      stateCache = (await api.state()) ?? stateCache;
    }
    await sleep(100);
  }
  for (const c of clients) (c.closing = true), c.ws.close();
}

// ---- end: Clear all, then nothing may be on air -------------------------------------------------
async function finalCheck() {
  const r = await api.req("POST", "/api/panic");
  await sleep(1500);
  const st = await api.state();
  const left = Object.entries(st?.layers ?? {})
    .filter(([, l]) => l.on_air)
    .map(([k]) => k);
  log("clear-all", { status: r.status, leftOnAir: left, pass: r.status === 200 && left.length === 0 });
}

log("start", { run, base, hours });
const mock = run === "S1" || run === "S2" ? startMock() : null;
try {
  if (run === "S1") await showDay();
  else if (run === "S2") await Promise.all([showDay(), apiLoad()]);
  else throw new Error(`--run ${run}: S0 and S4 need no driver (record.ps1 only)`);
  if (!a["no-final"]) await finalCheck();
} catch (e) {
  log("error", { message: String(e?.message ?? e) });
  console.error(String(e?.message ?? e));
  process.exitCode = 1;
} finally {
  log("end", { stopped: stopping });
  mock?.close();
  setTimeout(() => process.exit(), 500); // open sockets mustn't keep it running
}
