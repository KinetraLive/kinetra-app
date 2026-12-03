// Take over: a hand-written CSS animation's keyframes (resolved by the preview's edit chunk) as
// timeline lanes, so the element keeps its movement. Transforms become x / y / scale / rotate;
// a one-axis scale (scaleX(0) "grow" bars) becomes a clip from the transform-origin; opacity
// stays opacity. What the timeline can't express (3D, skew, flips, both axes scaled apart,
// reversed or repeated animations) is left out; nothing usable at all → null (the caller fades).
import { MOTION_KEYS_MAX, type MotionEase, type MotionKey, type MotionLanes, type MotionUnit, type MotionValue } from "$lib/types";
import type { HandAnim, HandKeyframe } from "./bridge";
import type { EditPhase } from "./model";

/** A computed 2D transform's parts (rotation in degrees); null for 3D, skew or a flip. */
export interface Parts {
  x: number;
  y: number;
  sx: number;
  sy: number;
  r: number;
}

const ID: Parts = { x: 0, y: 0, sx: 1, sy: 1, r: 0 };
const EPS = 1e-3;

export function parseMatrix(tf: string): Parts | null {
  if (tf.trim() === "none") return ID;
  const m = /^matrix\(([^)]*)\)$/.exec(tf.trim());
  if (!m) return null;
  const n = m[1].split(",").map(Number);
  if (n.length !== 6 || n.some((v) => !Number.isFinite(v))) return null;
  const [a, b, c, d, x, y] = n;
  const sx = Math.hypot(a, b);
  let sy: number;
  let r: number;
  if (sx > 1e-6) {
    r = Math.atan2(b, a);
    sy = (a * d - b * c) / sx;
    // Skewed: the second column isn't perpendicular to the first.
    if (Math.abs((a * c + b * d) / (sx * sx)) > EPS) return null;
  } else {
    // The first column collapsed (scaleX(0)): the rotation comes from the second.
    sy = Math.hypot(c, d);
    r = sy > 1e-6 ? Math.atan2(-c, d) : 0;
  }
  if (sy < -1e-6) return null;
  return { x: x || 0, y: y || 0, sx, sy: Math.max(0, sy), r: (r * 180) / Math.PI || 0 };
}

const CURVES: [MotionEase, number[]][] = [
  ["linear", [0, 0, 1, 1]],
  ["ease", [0.25, 0.1, 0.25, 1]],
  ["in", [0.42, 0, 1, 1]],
  ["out", [0, 0, 0.58, 1]],
  ["inOut", [0.42, 0, 0.58, 1]],
  ["backOut", [0.34, 1.56, 0.64, 1]],
];
const NAMED: Record<string, number[]> = {
  linear: [0, 0, 1, 1],
  ease: [0.25, 0.1, 0.25, 1],
  "ease-in": [0.42, 0, 1, 1],
  "ease-out": [0, 0, 0.58, 1],
  "ease-in-out": [0.42, 0, 0.58, 1],
};

/** The timeline easing nearest to a CSS timing function (steps → hold). */
export function easeOf(css: string): MotionEase {
  const e = css.trim();
  if (e.startsWith("steps") || e === "step-start" || e === "step-end") return "hold";
  const p = NAMED[e] ?? /^cubic-bezier\(([^)]*)\)$/.exec(e)?.[1].split(",").map(Number);
  if (!p || p.length !== 4 || p.some((v) => !Number.isFinite(v))) return "out";
  let best: MotionEase = "out";
  let dist = Infinity;
  for (const [name, q] of CURVES) {
    const d = q.reduce((s, v, i) => s + (v - p[i]) ** 2, 0);
    if (d < dist) (dist = d), (best = name);
  }
  return best;
}

const round = (v: number, n: number) => Math.round(v * 10 ** n) / 10 ** n || 0;

type Frame = { o: number; e: string; v: MotionValue };

/** One lane's keys: a missing first / last keyframe is the element's base (rest), an in ends at
 *  rest and an out starts at rest; null when it never leaves its identity value. */
function lane(frames: Frame[], phase: EditPhase, at: (o: number) => number, u: MotionUnit | undefined, same: (v: MotionValue) => boolean): MotionKey[] | null {
  if (!frames.length || frames.every((f) => same(f.v))) return null;
  type Stop = { o: number; e: string; v: MotionValue | null };
  const stops: Stop[] = frames.map((f) => ({ ...f }));
  if (stops[0].o > 0) stops.unshift({ o: 0, e: stops[0].e, v: null });
  if (stops[stops.length - 1].o < 1) stops.push({ o: 1, e: "linear", v: null });
  if (phase === "in") stops[stops.length - 1].v = null;
  else stops[0].v = null;
  const keys: MotionKey[] = [];
  stops.forEach((s, i) => {
    const t = at(s.o);
    const last = i === stops.length - 1;
    const k: MotionKey = s.v === null ? { t, rest: true } : { t, v: s.v, ...(u ? { u } : {}) };
    if (!last) k.ease = easeOf(s.e);
    const prev = keys[keys.length - 1];
    if (prev && t <= prev.t) {
      // Two keyframes on one millisecond: the later wins (the last always stays).
      if (!last) return;
      keys.pop();
    }
    keys.push(k);
  });
  if (keys.length < 2 || keys.length > MOTION_KEYS_MAX || keys.every((k) => k.rest)) return null;
  return keys;
}

/** `a`'s keyframes as lanes over [start, start + len] of `phase`; null when none can be copied. */
export function copyLanes(a: HandAnim, phase: EditPhase, start: number, len: number, unit: MotionUnit): MotionLanes | null {
  const kf = a.kf;
  if (!kf?.length || (a.dir && a.dir !== "normal") || a.iterations !== 1) return null;
  const sorted = [...kf].sort((p, q) => p.o - q.o);
  const at = (o: number) => Math.round(start + Math.min(1, Math.max(0, o)) * len);
  const lanes: MotionLanes = {};
  const put = (name: keyof MotionLanes, keys: MotionKey[] | null) => {
    if (keys) lanes[name] = keys;
  };

  // Transform: every keyframe that sets it must decompose, or none of it is copied.
  const tf = sorted.filter((k): k is HandKeyframe & { tf: string } => k.tf != null).map((k) => ({ k, p: parseMatrix(k.tf) }));
  if (tf.length && tf.every((f) => f.p)) {
    const parts = tf.map((f) => ({ o: f.k.o, e: f.k.e, p: f.p! }));
    const pct = unit === "%";
    const len2 = (px: number, box: number | undefined) => (pct && box ? round((px / box) * 100, 2) : round(px, 2));
    const frames = (v: (p: Parts) => MotionValue): Frame[] => parts.map((f) => ({ o: f.o, e: f.e, v: v(f.p) }));
    const zero = (v: MotionValue) => v === 0;
    put("x", lane(frames((p) => len2(p.x, a.w)), phase, at, pct ? "%" : undefined, zero));
    put("y", lane(frames((p) => len2(p.y, a.h)), phase, at, pct ? "%" : undefined, zero));
    const uniform = parts.every((f) => Math.abs(f.p.sx - f.p.sy) < EPS);
    const flat = parts.every((f) => Math.abs(f.p.r) < 0.01);
    if (uniform) {
      put("scale", lane(frames((p) => round(p.sx, 4)), phase, at, undefined, (v) => v === 1));
      put("rotate", lane(frames((p) => round(p.r, 2)), phase, at, undefined, zero));
    } else if (flat && (parts.every((f) => Math.abs(f.p.sy - 1) < EPS) || parts.every((f) => Math.abs(f.p.sx - 1) < EPS))) {
      // One axis scaled: the same reveal as a clip growing out of the transform-origin.
      const across = parts.every((f) => Math.abs(f.p.sy - 1) < EPS);
      const [ox, oy] = (a.org ?? "").split(/\s+/).map(parseFloat);
      const frac = (o: number, box: number | undefined) => (Number.isFinite(o) && box ? Math.min(1, Math.max(0, o / box)) : 0.5);
      const f = across ? frac(ox, a.w) : frac(oy, a.h);
      const clip = (p: Parts): MotionValue => {
        const gone = (1 - Math.min(1, across ? p.sx : p.sy)) * 100;
        const lo = round(f * gone, 2);
        const hi = round((1 - f) * gone, 2);
        return across ? { top: 0, right: hi, bottom: 0, left: lo } : { top: lo, right: 0, bottom: hi, left: 0 };
      };
      const none = (v: MotionValue) => typeof v === "object" && "top" in v && !v.top && !v.right && !v.bottom && !v.left;
      put("clip", lane(frames(clip), phase, at, "%", none));
    }
  }

  const op = sorted.filter((k) => k.op != null && Number.isFinite(k.op));
  put("opacity", lane(op.map((k) => ({ o: k.o, e: k.e, v: round(Math.min(1, Math.max(0, k.op!)), 3) })), phase, at, undefined, (v) => v === 1));

  return Object.keys(lanes).length ? lanes : null;
}
