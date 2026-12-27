// The template editor's side of the preview bridge (renderer `edit` chunk, `?edit=1`): scrub,
// play, report, pick and drag overrides over `postMessage`. The iframe is the output server's
// origin; only messages from that frame and origin are read. Part of the Motion dock's chunk.

import type { MotionDoc, MotionPhase } from "$lib/types";

export interface Seek {
  state: "in" | "out";
  ms: number;
}

/** When the hold starts: the latest in key of the look (stagger excluded), as core::motion. */
export function holdStart(doc: MotionDoc | null | undefined): number {
  let max = 0;
  for (const e of doc?.elements ?? [])
    for (const keys of Object.values(e.phases.in?.lanes ?? {})) max = Math.max(max, keys?.at(-1)?.t ?? 0);
  return max;
}

/** The renderer state and time that show `ms` into `phase` (a hold runs on the in state). */
export function seekFor(phase: MotionPhase, ms: number, doc: MotionDoc | null | undefined): Seek {
  if (phase === "out") return { state: "out", ms };
  return { state: "in", ms: phase === "hold" ? holdStart(doc) + ms : ms };
}

/** An element's box in the preview (viewport px) and its layout size (design px). */
export interface ElementBox {
  name: string;
  x: number;
  y: number;
  w: number;
  h: number;
  bw: number;
  bh: number;
}

/** A hand-written animation the preview plays (a locked bar). */
export interface HandAnim {
  name: string;
  el: string | null;
  path: number[] | null;
  delay: number;
  duration: number;
  iterations: number;
  /** animation-direction. */
  dir?: string;
  /** The element's layout size (what % of its own box is) and computed transform-origin. */
  w?: number;
  h?: number;
  org?: string;
  /** Its keyframes, resolved in the element: offset, easing to the next, computed transform
   *  (`matrix(…)` / `none`) and opacity, each null where the keyframe doesn't set it. */
  kf?: HandKeyframe[] | null;
}

export interface HandKeyframe {
  o: number;
  e: string;
  tf: string | null;
  op: number | null;
}

export interface Report {
  els: ElementBox[];
  anims: HandAnim[];
}

export interface Picked {
  path: number[] | null;
  name: string | null;
}

/** How long a report or pick may take before it counts as unanswered. */
export const REPLY_MS = 1000;

type Pending = { resolve: (v: unknown) => void; timer: ReturnType<typeof setTimeout> };

export class PreviewBridge {
  #frame: () => HTMLIFrameElement | null | undefined;
  #origin: () => string | null;
  #next = 1;
  #pending = new Map<number, Pending>();
  #onReady: () => void;
  #onKey: (key: " " | "m") => void;

  /** `frame`: the preview iframe; `origin`: the output server's origin (null while stopped);
   *  `onReady`: the edit chunk loaded (after every page load: seek again then); `onKey`:
   *  Space or M was pressed while the preview had focus. */
  constructor(
    frame: () => HTMLIFrameElement | null | undefined,
    origin: () => string | null,
    onReady: () => void = () => {},
    onKey: (key: " " | "m") => void = () => {},
  ) {
    this.#frame = frame;
    this.#origin = origin;
    this.#onReady = onReady;
    this.#onKey = onKey;
  }

  /** Starts listening; returns the stop. */
  connect(): () => void {
    const h = (e: MessageEvent) => this.#receive(e);
    addEventListener("message", h);
    return () => {
      removeEventListener("message", h);
      for (const p of this.#pending.values()) {
        clearTimeout(p.timer);
        p.resolve(null);
      }
      this.#pending.clear();
    };
  }

  #receive(e: MessageEvent) {
    const w = this.#frame()?.contentWindow;
    const origin = this.#origin();
    if (!w || e.source !== w || !origin || e.origin !== origin) return;
    const m = e.data as { t?: string; id?: number } | null;
    if (!m || typeof m !== "object") return;
    if (m.t === "ready") return this.#onReady();
    if (m.t === "key") return this.#onKey((m as { key?: unknown }).key === "m" ? "m" : " ");
    const p = typeof m.id === "number" ? this.#pending.get(m.id) : undefined;
    if (!p) return;
    clearTimeout(p.timer);
    this.#pending.delete(m.id!);
    p.resolve(m);
  }

  #post(m: Record<string, unknown>): boolean {
    const w = this.#frame()?.contentWindow;
    const origin = this.#origin();
    if (!w || !origin) return false;
    w.postMessage(m, origin);
    return true;
  }

  #ask<T>(m: Record<string, unknown>): Promise<T | null> {
    const id = this.#next++;
    return new Promise((resolve) => {
      if (!this.#post({ ...m, id })) return resolve(null);
      const timer = setTimeout(() => {
        this.#pending.delete(id);
        resolve(null);
      }, REPLY_MS);
      this.#pending.set(id, { resolve: resolve as (v: unknown) => void, timer });
    });
  }

  seek(s: Seek) {
    this.#post({ t: "seek", state: s.state, ms: s.ms });
  }
  /** The preview plays on by itself from the last seek at `rate` (no seek per frame). */
  play(rate = 1) {
    this.#post({ t: "play", rate });
  }
  pause() {
    this.#post({ t: "pause" });
  }
  /** Hands the preview back to the renderer (its own state, animations settled). */
  release() {
    this.#post({ t: "release" });
  }
  /** Hides the named elements in the preview (the eye); `[]` shows them all. */
  hide(names: readonly string[]) {
    this.#post({ t: "hide", names: [...names] });
  }
  /** Holds `props` (CSS property → value) on the named elements; `null` drops it. */
  override(name: string, props: Record<string, string> | null) {
    this.#post({ t: "override", name, props });
  }
  async report(): Promise<Report | null> {
    const r = await this.#ask<Report>({ t: "report" });
    return r ? { els: r.els ?? [], anims: r.anims ?? [] } : null;
  }
  async pick(x: number, y: number): Promise<Picked | null> {
    const r = await this.#ask<Picked>({ t: "pick", x, y });
    return r ? { path: r.path ?? null, name: r.name ?? null } : null;
  }
}
