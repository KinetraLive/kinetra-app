// Perf mode's recorder (lazy; loaded only when `startup_report` says KINETRA_PERF=1). Records,
// and sends to the log in batches (`perf_log`, one line each):
//   ipc <command>     every command's round trip, with the reply's JSON size
//   route <path>      a page switch: the click → the last DOM change of the new page (quiet for
//                     400 ms, at most 5 s), with when it was first drawn, the commands it made
//                     and the layout shift; a click to another page before that ends it
//                     ("left": the time is then when the user moved on, not a settled page)
//   project open      the picker's open → the dashboard settled, the same way
//   preview load      a live preview iframe: creation → load; "warm" when another preview frame
//                     had already loaded (its renderer process existed), else "cold"
// Never values: command names, paths of app routes, sizes and times only. A batch goes out at
// most every 2 s, and only while records wait: no timer at rest.

import { call, setCallTrace } from "$lib/api";
import { perf } from "./hooks";

type Entry = { name: string; ms: number; detail: string };

const FLUSH_MS = 2000;
const QUIET_MS = 400;
const SETTLE_CAP_MS = 5000;

let buffer: Entry[] = [];
let timer: ReturnType<typeof setTimeout> | null = null;
let calls = 0;
let started = false;
/** Ends the page measurement still waiting to settle (a new click moved on). */
let leave: (() => void) | null = null;

const round = (ms: number) => Math.round(ms * 10) / 10;

function record(name: string, ms: number, detail = "") {
  buffer.push({ name, ms: round(ms), detail });
  timer ??= setTimeout(flush, FLUSH_MS);
}

function flush() {
  timer = null;
  const out = buffer.splice(0, 200);
  if (out.length > 0) void call("perf_log", { entries: out }).catch(() => {});
  if (buffer.length > 0) timer = setTimeout(flush, FLUSH_MS);
}

function size(reply: unknown): number {
  try {
    return reply === undefined ? 0 : (JSON.stringify(reply)?.length ?? 0);
  } catch {
    return -1;
  }
}

/**
 * From `t0` until the content pane has not changed for QUIET_MS (or SETTLE_CAP_MS): records
 * `name` with the time of the last change; `drawn` is filled in by the caller when known.
 */
function settle(name: string, t0: number, drawn: () => number | null): () => void {
  const pane = document.querySelector("main") ?? document.body;
  const calls0 = calls;
  let last = performance.now();
  let shift = 0;
  const mo = new MutationObserver(() => {
    last = performance.now();
    arm();
  });
  mo.observe(pane, { childList: true, subtree: true, characterData: true });
  let po: PerformanceObserver | null = null;
  try {
    po = new PerformanceObserver((l) => {
      for (const e of l.getEntries() as unknown as { value: number; hadRecentInput: boolean }[]) {
        if (!e.hadRecentInput) shift += e.value;
      }
    });
    po.observe({ type: "layout-shift" });
  } catch {
    po = null;
  }
  let quiet: ReturnType<typeof setTimeout> | null = null;
  const cap = setTimeout(done, SETTLE_CAP_MS);
  function arm() {
    if (quiet) clearTimeout(quiet);
    quiet = setTimeout(done, QUIET_MS);
  }
  let finished = false;
  function done(left = false) {
    if (finished) return;
    finished = true;
    if (leave === leaveThis) leave = null;
    if (quiet) clearTimeout(quiet);
    clearTimeout(cap);
    mo.disconnect();
    po?.disconnect();
    const d = drawn();
    record(
      name,
      last - t0,
      `${left ? "left, " : ""}drawn ${d === null ? "?" : round(d - t0)} ms, ${calls - calls0} calls, shift ${shift.toFixed(3)}`,
    );
  }
  const leaveThis = () => {
    last = performance.now();
    done(true);
  };
  arm();
  return leaveThis;
}

/** Starts recording (once). */
export function start() {
  if (started) return;
  started = true;

  setCallTrace((cmd, ms, reply) => {
    if (cmd === "perf_log") return;
    calls++;
    record(`ipc ${cmd}`, ms, `${size(reply)} B`);
  });

  let navAt: number | null = null;
  let navTo = "";
  let openAt: number | null = null;
  let drawnAt: number | null = null;

  perf.opening = () => {
    openAt = performance.now();
  };
  perf.nav = (to) => {
    leave?.();
    navAt = performance.now();
    navTo = to;
    drawnAt = null;
  };
  perf.navigated = () => {
    const opening = openAt;
    const t0 = opening ?? navAt;
    if (t0 === null) return;
    const name = opening !== null ? "project open" : `route ${navTo}`;
    openAt = null;
    navAt = null;
    drawnAt = null;
    // Drawn = the first frame after the new page rendered.
    requestAnimationFrame(() => {
      drawnAt = performance.now();
    });
    leave = settle(name, t0, () => drawnAt);
  };
  perf.preview = (el) => {
    const t0 = performance.now();
    const warm = [...document.querySelectorAll("iframe")].some(
      (f) => f !== el && f.dataset.loaded === "1",
    );
    el.addEventListener(
      "load",
      () => {
        el.dataset.loaded = "1";
        record("preview load", performance.now() - t0, warm ? "warm" : "cold");
      },
      { once: true },
    );
  };
}
