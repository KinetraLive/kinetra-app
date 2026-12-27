// Render mode (`?render=1`): Kinetra renders one graphic frame by frame for an editing tool
// (render jobs, `docs/CONTROL_API.md`). A lazy chunk: main.ts loads it only
// for that URL; OBS / vMix pages never do. The page opens no WebSocket: Kinetra (Rust) feeds it
// over the web view's own message bridge and captures each frame.
//
// Time is virtual. `Date.now`, `performance.now`, `setTimeout` and `clearTimeout` are replaced
// before anything runs, so clocks, timers and the renderer's own timeouts follow the frame's
// time, never the wall clock. CSS animations, transitions and Web Animations are paused and set
// to the frame's time, measured from when each started (the event or timer that made it).
// Template videos are paused and seeked. Nothing moves between two frames.
//
// Nothing may happen on the wall clock either: chunk, font and image loads finish before virtual time
// moves on (a layer waiting for its fonts plays in at its message's time, never when a load
// happens to land), and an animation that still appears between two frames is held before the
// frame is reported. Animations the page has cancelled (a look replaced by another, in → out)
// are dropped, never resumed. A load that hasn't finished LOAD_CAP (real) ms into a frame is given
// up for the rest of the job, with a warning naming it: the page goes on as the live page would
// without it (a fallback font after the font wait, no image). A failed load counts as finished.
//
// Messages (JSON strings both ways):
//   ← {t:"job", w, h, start}            the picture size (CSS px) and the epoch ms of time 0
//   ← {t:"frame", k, at, msgs:[{at,m}]} renderer messages due by `at` (ms after time 0, in
//                                       order), then frame k at `at`
//   → {t:"loaded"}                      the bridge is listening
//   → {t:"drawn", k, empty, next}       frame k is on screen: `empty` = no layer shows anything;
//                                       `next` = the earliest time the picture can change
//                                       (≤ at: every frame; null: never)
//   → {t:"warning", message}            something it gave up waiting for (see LOAD_CAP)
//   → {t:"error", message}
// Below the picture, one more row of pixels carries the frame number (MARK): the capture takes
// the picture whose row reads k, then crops the row off.
//
// The bridge: WebView2 (`chrome.webview`), WebKit (`webkit.messageHandlers.kinetra`), else the
// page's own `__kinetraRender(json)` in and `__kinetraOut` (an array) out, for tests.
import { App } from "./app";
import { fontsPending } from "./fonts";
import type { ServerMsg } from "./protocol";
import { Stage } from "./stage";

type Fn = (...a: unknown[]) => void;
interface Timer {
  id: number;
  at: number;
  f: Fn;
  a: unknown[];
}

/** Virtual time: `t` ms after time 0 (`base` epoch ms). Only the driver moves it. */
export class VClock {
  t = 0;
  base = 0;
  private q = new Map<number, Timer>();
  private n = 0;
  set(f: unknown, ms: unknown, a: unknown[]): number {
    if (typeof f != "function") return 0;
    const id = ++this.n;
    this.q.set(id, { id, at: this.t + Math.max(0, +(ms as number) || 0), f: f as Fn, a });
    return id;
  }
  clear(id: unknown) {
    this.q.delete(id as number);
  }
  /** The earliest pending timer (ties: the first set). */
  next(): Timer | undefined {
    let b: Timer | undefined;
    for (const x of this.q.values()) if (!b || x.at < b.at || (x.at == b.at && x.id < b.id)) b = x;
    return b;
  }
  /** Runs the earliest timer if it is due by `to` (time moves to it). False when none is. */
  step(to: number): boolean {
    const x = this.next();
    if (!x || x.at > to) return false;
    this.q.delete(x.id);
    this.t = Math.max(this.t, x.at);
    try {
      x.f(...x.a);
    } catch (e) {
      console.warn("renderer:", e);
    }
    return true;
  }
  now = () => this.base + this.t;
}

/** The frame-number row: 32 bits of k then 32 bits of ~k, 2 px a bit, white = 1. */
export const MARK_BITS = 64;
export function markPixels(k: number): Uint8ClampedArray<ArrayBuffer> {
  const px = new Uint8ClampedArray(new ArrayBuffer(MARK_BITS * 2 * 4));
  const lo = k >>> 0;
  for (let i = 0; i < MARK_BITS; i++) {
    const bit = i < 32 ? (lo >>> (31 - i)) & 1 : (~lo >>> (63 - i)) & 1;
    for (let j = 0; j < 2; j++) px.set([bit * 255, bit * 255, bit * 255, 255], (i * 2 + j) * 4);
  }
  return px;
}

type Out = (o: object) => void;

function bridge(on: (s: string) => void): Out {
  const w = window as unknown as Record<string, any>;
  w.__kinetraRender = on;
  const wv = w.chrome?.webview;
  if (wv) {
    wv.addEventListener("message", (e: MessageEvent) => on(String(e.data)));
    return (o) => wv.postMessage(JSON.stringify(o));
  }
  const wk = w.webkit?.messageHandlers?.kinetra;
  if (wk) return (o) => wk.postMessage(JSON.stringify(o));
  const list: object[] = (w.__kinetraOut = []);
  return (o) => list.push(o);
}

interface Due {
  at: number;
  m: ServerMsg;
}

/** `loadCap`: LOAD_CAP (tests shorten it). */
export function render(clock = new VClock(), loadCap = 8000) {
  const realTimeout = setTimeout.bind(window);
  const realNow = performance.now.bind(performance);
  const raf = requestAnimationFrame.bind(window);
  const wait = (ms = 0) => new Promise<void>((r) => realTimeout(r, ms));
  window.setTimeout = ((f: unknown, ms?: unknown, ...a: unknown[]) => clock.set(f, ms, a)) as typeof setTimeout;
  window.clearTimeout = ((id: unknown) => clock.clear(id)) as typeof clearTimeout;
  Date.now = clock.now;
  performance.now = () => clock.t;

  let app: App | undefined;
  let w = 0;
  let h = 0;
  let mark: CanvasRenderingContext2D | null = null;
  const pending: Due[] = [];
  /** Every animation seen, with the virtual time it started. */
  const born = new Map<Animation, number>();
  /** When each layer's root last went `in`. */
  const inAt = new Map<string, number>();
  /** The src each image was last decoded for. */
  const decoded = new WeakMap<HTMLImageElement, string>();
  /** Longest wait for loads in one frame (real ms): within Kinetra's 15 s for a frame. */
  const LOAD_CAP = loadCap;
  /** Loads given up (a promise, or an image's src). */
  const gaveUp = new Set<unknown>();
  /** When this frame stops waiting for loads (real ms). */
  let loadsUntil = 0;

  const anims = (): Animation[] => {
    const s = new Set(document.getAnimations?.() ?? []);
    for (const l of app?.layers.values() ?? []) for (const a of l.shadow?.getAnimations?.() ?? []) s.add(a);
    return [...s];
  };
  /** New animations started now; layers that went in or out now. */
  const tag = () => {
    for (const a of anims()) if (!born.has(a)) born.set(a, clock.t);
    for (const [id, l] of app?.layers ?? [])
      if (l.root?.getAttribute("data-state") == "in" && l.host.isConnected) {
        if (!inAt.has(id)) inAt.set(id, clock.t);
      } else inAt.delete(id);
  };
  /** Loads in flight: [key, what, promise]. Images count until decoded (a picture that changes
   *  when it lands); a failed one is done. */
  const loading = () => {
    const p: [unknown, string, Promise<unknown>][] = [];
    if (app?.busy) p.push([app.busy, "the renderer's code for images and video", app.busy]);
    for (const [q, what] of fontsPending) p.push([q, "the font " + what, q]);
    for (const l of app?.layers.values() ?? [])
      for (const i of l.shadow?.querySelectorAll("img") ?? []) {
        const src = i.getAttribute("src");
        if (src && decoded.get(i) !== src)
          p.push([src, "the image " + (src.startsWith("data:") ? "in the template" : src.slice(0, 120)), (i.decode?.() ?? Promise.resolve()).then(ok, ok).then(() => decoded.set(i, src))]);
      }
    return p.filter(([k]) => !gaveUp.has(k));
  };
  const ok = () => {};
  /** Lets the renderer finish what a change started (font and image loads, promise callbacks),
   *  all at the current virtual time. */
  const settle = async () => {
    for (let i = 0; i < 50; i++) {
      await wait();
      pin();
      const p = loading();
      if (!p.length) break;
      const left = loadsUntil - realNow();
      if (left > 0) {
        await Promise.race([Promise.all(p.map((x) => x[2])), wait(left)]);
        pin();
      } else
        for (const [k, what] of p) {
          gaveUp.add(k);
          send({ t: "warning", message: `Kinetra rendered without ${what}: it didn't load within ${LOAD_CAP / 1000} s.` });
        }
    }
    await document.fonts?.ready;
    pin();
    await wait();
    pin();
  };

  const advance = async (to: number) => {
    for (;;) {
      const x = clock.next();
      const m = pending[0];
      const ta = x && x.at <= to ? x.at : Infinity;
      const ma = m && m.at <= to ? m.at : Infinity;
      if (ta == Infinity && ma == Infinity) break;
      if (ma <= ta) {
        pending.shift();
        clock.t = Math.max(clock.t, ma);
        app?.handle(m.m);
      } else clock.step(to);
      pin();
      await settle();
    }
    clock.t = Math.max(clock.t, to);
  };

  /** Every animation held at the frame's time; finished ones fire their callbacks. Synchronous,
   *  so a new animation is held in the same task that made it: one the browser had a frame to
   *  start would run on the compositor in real time for a moment, and runs would differ. */
  const pin = () => {
    tag();
    for (const [a, b] of born) {
      const t = (a.effect as KeyframeEffect | null)?.target;
      // Gone, or cancelled by the page (its CSS rule no longer applies): pausing or finishing it
      // would bring it back, above whatever replaced it.
      if ((t && !t.isConnected) || a.playState == "idle") {
        born.delete(a);
        continue;
      }
      const ct = Math.max(0, clock.t - b) * (a.playbackRate || 1);
      const end = +(a.effect?.getComputedTiming().endTime ?? Infinity);
      // A paused animation never resolves `finished` (the renderer's out-animation waits on
      // it), so one that has reached its end is finished instead.
      if (ct >= end) {
        if (a.playState != "finished") a.finish();
        continue;
      }
      a.pause();
      if (a.currentTime !== ct) a.currentTime = ct;
    }
  };
  const hold = async () => {
    pin();
    await settle();
  };

  /** Template videos paused at the frame's time from when their layer went in. */
  const videos = async () => {
    for (const [id, l] of app?.layers ?? []) {
      const t0 = inAt.get(id);
      for (const v of l.shadow?.querySelectorAll("video") ?? []) {
        v.muted = true;
        v.pause();
        if (t0 === undefined || !(v.duration > 0)) continue;
        let s = (clock.t - t0) / 1000;
        s = v.loop ? s % v.duration : Math.min(s, v.duration);
        if (Math.abs(v.currentTime - s) > 0.0005) {
          const seeked = new Promise((r) => {
            v.addEventListener("seeked", r, { once: true });
            realTimeout(r, 2000);
          });
          v.currentTime = s;
          await seeked;
        }
      }
    }
  };

  /** Whether something still moves after now: an unfinished animation or a video on air. */
  const moving = () => {
    for (const [a, b] of born) {
      if (a.playState == "idle") continue;
      const end = a.effect?.getComputedTiming().endTime;
      if (end === undefined) continue;
      if (+end == Infinity || b + +end > clock.t + 0.001) return true;
    }
    for (const [id, l] of app?.layers ?? [])
      if (inAt.has(id))
        for (const v of l.shadow?.querySelectorAll("video") ?? [])
          if (v.duration > 0 && (v.loop || v.currentTime < v.duration)) return true;
    return false;
  };

  const handle = async (o: { t: string; [k: string]: any }) => {
    if (o.t == "job") {
      w = +o.w;
      h = +o.h;
      clock.base = +o.start || 0;
      const stage = new Stage(document.body);
      stage.el.style.height = h + "px";
      stage.fit = () => {
        if (!stage.w || !stage.h) return;
        const k = Math.min(w / stage.w, h / stage.h);
        stage.box.style.transform = `translate(${(w - stage.w * k) / 2}px,${(h - stage.h * k) / 2}px) scale(${k})`;
      };
      app = new App(stage);
      const c = document.createElement("canvas");
      c.width = MARK_BITS * 2;
      c.height = 1;
      c.style.cssText = `position:fixed;left:0;top:${h}px;width:${c.width}px;height:1px;z-index:2147483647`;
      document.body.append(c);
      mark = c.getContext("2d");
      return;
    }
    if (o.t != "frame") return;
    for (const d of o.msgs ?? []) pending.push({ at: +d.at, m: d.m });
    const at = +o.at;
    loadsUntil = realNow() + LOAD_CAP;
    await advance(at);
    // Held and drawn; anything that still started meanwhile is held too, and drawn again.
    for (let i = 0; i < 5; i++) {
      await hold();
      await videos();
      await new Promise((r) => raf(() => raf(r)));
      if (!anims().some((a) => !born.has(a) && a.playState != "idle")) break;
    }
    // The frame number goes on last: the capture takes the first picture carrying it, so a picture
    // from before the holds (an animation the compositor already moved) can't be taken for frame k.
    mark?.putImageData(new ImageData(markPixels(+o.k), MARK_BITS * 2, 1), 0, 0);
    const x = clock.next();
    send({
      t: "drawn",
      k: +o.k,
      empty: ![...(app?.layers.values() ?? [])].some((l) => l.host.isConnected),
      next: moving() ? at : x ? x.at : null,
    });
  };

  let chain = Promise.resolve();
  const send = bridge((s) => {
    chain = chain
      .then(() => handle(JSON.parse(s)))
      .catch((e) => send({ t: "error", message: String((e as Error)?.message || e) }));
  });
  document.documentElement.style.background = "transparent";
  send({ t: "loaded" });
}
