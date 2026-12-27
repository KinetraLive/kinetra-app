// Summarizes one soak run folder (samples.csv from record.ps1, driver.jsonl from driver.mjs)
// into <dir>/report.md, with pass/fail per criterion of the soak plan:
//
//   node scripts/soak/report.mjs --dir <run folder> --run S0|S1|S2|S4 [--warmup-min 60]
//
// Criteria (README.md): after the warm-up, memory (app + WebView2) grows < 20 MB per 8 h, handles
// < 200 and threads < 10 per 8 h; idle runs (S0, S4) average < 0.5 % CPU; S1/S2 show no CPU
// upward trend (last hour ≤ first hour × 1.1 + 0.2 points); no app restart; no output page
// recreated; a take reaches the renderer in ≤ 50 ms at the end and within 10 % (or 3 ms) of the
// start (medians); Clear all leaves nothing on air. Log warnings and errors are listed for review.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { args } from "./lib.mjs";

const a = args();
const dir = path.resolve(a.dir ?? ".");
const run = String(a.run ?? "S1").toUpperCase();
const warmupMs = Number(a["warmup-min"] ?? (run === "S0" ? 10 : 60)) * 60_000;
const idle = run === "S0" || run === "S4";

// ---- input ---------------------------------------------------------------------------------
const [header, ...lines] = readFileSync(path.join(dir, "samples.csv"), "utf8").trim().split(/\r?\n/);
const cols = header.split(",");
const rows = lines.map((l) => {
  const v = l.split(",");
  const r = {};
  cols.forEach((c, i) => (r[c] = c === "time" ? Date.parse(v[i]) : v[i] === "" ? null : Number(v[i])));
  return r;
});
const events = existsSync(path.join(dir, "driver.jsonl"))
  ? readFileSync(path.join(dir, "driver.jsonl"), "utf8")
      .trim()
      .split(/\r?\n/)
      .filter(Boolean)
      .map((l) => JSON.parse(l))
  : [];

// ---- helpers -------------------------------------------------------------------------------
const H8 = 8 * 3600_000;
const nums = (xs) => xs.filter((x) => typeof x === "number" && Number.isFinite(x));
const mean = (xs) => (xs.length ? xs.reduce((s, x) => s + x, 0) / xs.length : null);
const quantile = (xs, q) => {
  const s = [...xs].sort((x, y) => x - y);
  return s.length ? s[Math.min(s.length - 1, Math.floor(q * s.length))] : null;
};
/** Least-squares slope of `key` over time, in units per 8 h. */
function slope8h(rs, key) {
  const pts = rs.filter((r) => r[key] !== null).map((r) => [r.time, r[key]]);
  if (pts.length < 3) return null;
  const mx = mean(pts.map((p) => p[0]));
  const my = mean(pts.map((p) => p[1]));
  let num = 0;
  let den = 0;
  for (const [x, y] of pts) {
    num += (x - mx) * (y - my);
    den += (x - mx) ** 2;
  }
  return den ? (num / den) * H8 : null;
}
const f = (x, d = 1) => (x === null || x === undefined ? "–" : Number(x).toFixed(d));
const results = [];
const check = (name, pass, detail) => results.push({ name, pass, detail });

// ---- samples -------------------------------------------------------------------------------
const t0 = rows[0]?.time ?? 0;
const tEnd = rows.at(-1)?.time ?? 0;
const settled = rows.filter((r) => r.time - t0 >= warmupMs && r.app_pid !== null);
const missing = rows.filter((r) => r.app_pid === null).length;
const gaps = rows.slice(1).filter((r, i) => r.time - rows[i].time > 90_000).length;
const restarts = rows.at(-1)?.app_restarts ?? 0;

check("App ran the whole time", missing === 0 && restarts === 0, `${missing} samples without the app, ${restarts} restarts`);
const mem = slope8h(settled, "total_mb");
check("Memory flat (< 20 MB per 8 h)", mem !== null && mem < 20, `${f(mem)} MB per 8 h (app ${f(slope8h(settled, "app_mb"))}, WebView2 ${f(slope8h(settled, "wv_mb"))})`);
const handles = (slope8h(settled, "app_handles") ?? 0) + (slope8h(settled, "wv_handles") ?? 0);
check("Handles flat (< 200 per 8 h)", settled.length > 2 && handles < 200, `${f(handles)} per 8 h`);
const threads = (slope8h(settled, "app_threads") ?? 0) + (slope8h(settled, "wv_threads") ?? 0);
check("Threads flat (< 10 per 8 h)", settled.length > 2 && threads < 10, `${f(threads)} per 8 h`);

const cpu = nums(settled.map((r) => r.total_cpu));
if (idle) {
  check("Idle CPU < 0.5 % on average", cpu.length > 0 && mean(cpu) < 0.5, `${f(mean(cpu), 3)} % (p95 ${f(quantile(cpu, 0.95), 3)} %)`);
} else {
  const hour = (from, to) => nums(settled.filter((r) => r.time >= from && r.time < to).map((r) => r.total_cpu));
  const s0 = settled[0]?.time ?? 0;
  const first = mean(hour(s0, s0 + 3600_000));
  const last = mean(hour(tEnd - 3600_000, tEnd + 1));
  check("No CPU upward trend", first !== null && last !== null && last <= first * 1.1 + 0.2, `first hour ${f(first, 2)} %, last hour ${f(last, 2)} %`);
}

const pageFailed = rows.at(-1)?.page_failed ?? 0;
check("No output page recreated", pageFailed === 0, `${pageFailed} "page failed" lines in the log`);
if (cols.includes("ndi_dropping")) {
  const drops = rows.at(-1)?.ndi_dropping ?? 0;
  check("NDI never dropped frames", drops === 0, `${drops} times an NDI output started dropping frames`);
}

// ---- driver ----------------------------------------------------------------------------------
if (!idle) {
  const lat = events.filter((e) => e.kind === "latency");
  const ms = (from, to) => nums(lat.filter((e) => Date.parse(e.t) >= from && Date.parse(e.t) < to).map((e) => e.ms));
  const start = ms(t0, t0 + 3600_000);
  const end = ms(tEnd - 3600_000, tEnd + 1);
  const p0 = quantile(start, 0.5);
  const p1 = quantile(end, 0.5);
  const lost = lat.filter((e) => e.ms === null).length;
  check(
    "Take latency ≤ 50 ms and within 10 % of the start",
    p0 !== null && p1 !== null && p1 <= 50 && p1 <= Math.max(p0 * 1.1, p0 + 3),
    `median ${f(p0, 1)} ms in the first hour, ${f(p1, 1)} ms in the last (p95 ${f(quantile(start, 0.95), 1)} → ${f(quantile(end, 0.95), 1)} ms); ${lost} of ${lat.length} takes got no message within 5 s`,
  );
  const clear = events.findLast((e) => e.kind === "clear-all");
  check("Clear all leaves nothing on air", clear?.pass === true, clear ? `left on air: ${clear.leftOnAir.join(", ") || "none"}` : "not run");
  const offs = events.filter((e) => e.kind === "check" && e.offAir.length);
  check("Persistent graphics stayed on air", offs.length === 0, offs.length ? `${offs.length} checks found something off air, first at ${offs[0].t}: ${offs[0].offAir.join(", ")}` : "every 5-minute check passed");
  const errors = events.filter((e) => e.kind === "cmd-error" || e.kind === "error" || e.kind === "renderer-reconnect" || e.kind === "client-closed");
  check("Driver saw no refusals or drops", errors.length === 0, errors.length ? `${errors.length}: ${[...new Set(errors.map((e) => e.code ?? e.kind))].join(", ")}` : "none");
  const obs = events.filter((e) => e.kind === "obs" && e.renderTotal !== undefined);
  if (obs.length >= 2) {
    const [o0, o1] = [obs[0], obs.at(-1)];
    check("OBS skipped no frames", o1.renderSkipped - o0.renderSkipped === 0 && o1.outputSkipped - o0.outputSkipped === 0, `render skipped ${o1.renderSkipped - o0.renderSkipped}, output skipped ${o1.outputSkipped - o0.outputSkipped}; average render ${f(o1.renderMs, 2)} ms`);
  }
  if (run === "S2") {
    const load = events.filter((e) => e.kind === "load");
    const sum = (k) => load.reduce((s, e) => s + (e[k] ?? 0), 0);
    const p95 = nums(load.map((e) => e.p95));
    check("Control API load answered", sum("sent") > 0 && sum("closes") === 0, `${sum("sent")} sent, ${sum("ok")} ok, ${sum("refused")} refused, ${sum("closes")} disconnects; result p95 up to ${f(Math.max(...p95, 0), 1)} ms`);
  }
}

// ---- report ------------------------------------------------------------------------------------
const issues = existsSync(path.join(dir, "log-issues.txt"))
  ? readFileSync(path.join(dir, "log-issues.txt"), "utf8").trim().split(/\r?\n/).filter(Boolean)
  : [];
const distinct = new Map();
for (const l of issues) {
  const key = l.replace(/^\S+\s+/, "").replace(/\d+/g, "#").slice(0, 160);
  distinct.set(key, (distinct.get(key) ?? 0) + 1);
}
const hours = (tEnd - t0) / 3600_000;
const last = settled.at(-1) ?? {};
const md = [
  `# Soak ${run}: ${results.every((r) => r.pass) ? "PASS" : "FAIL"}`,
  "",
  `${new Date(t0).toISOString()} → ${new Date(tEnd).toISOString()} (${f(hours, 2)} h, ${rows.length} samples, ${gaps} gaps over 90 s, warm-up ${warmupMs / 60_000} min)`,
  `At the end: ${f(last.total_mb)} MB (app ${f(last.app_mb)}, WebView2 ${f(last.wv_mb)} in ${last.wv_count ?? "–"} processes), ${last.app_handles ?? "–"} + ${last.wv_handles ?? "–"} handles, ${last.app_threads ?? "–"} + ${last.wv_threads ?? "–"} threads.`,
  "",
  "| Check | Result | Detail |",
  "|---|---|---|",
  ...results.map((r) => `| ${r.name} | ${r.pass ? "pass" : "**FAIL**"} | ${r.detail} |`),
  "",
  `## Log: ${rows.at(-1)?.log_warn ?? 0} warnings, ${rows.at(-1)?.log_error ?? 0} errors`,
  "",
  ...(distinct.size ? [...distinct].sort((x, y) => y[1] - x[1]).map(([k, n]) => `- ${n}× \`${k}\``) : ["None."]),
  "",
];
writeFileSync(path.join(dir, "report.md"), md.join("\n"));
console.log(md.join("\n"));
process.exitCode = results.every((r) => r.pass) ? 0 : 1;
