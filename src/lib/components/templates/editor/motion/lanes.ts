// Keyframe lanes (the Motion dock's Advanced level): pure operations on keys that keep the
// timeline's invariants (core/motion.rs): keys strictly increasing in time; an in lane ends at
// rest, an out lane starts at rest, a hold lane starts at 0 and ends at its length, both at rest;
// out keys within 3 s; at least two keys per lane (a lane that would have fewer goes).

import {
  MOTION_IN_MAX_MS,
  MOTION_OUT_MAX_MS,
  type MotionDoc,
  type MotionEase,
  type MotionElement,
  type MotionKey,
  type MotionLane,
  type MotionPhase,
  type MotionUnit,
  type MotionValue,
} from "$lib/types";
import { putElement } from "./model";

export interface KeyRef {
  el: string;
  phase: MotionPhase;
  lane: MotionLane;
  i: number;
}

export const refId = (r: KeyRef) => `${r.el}|${r.phase}|${r.lane}|${r.i}`;
export function parseRef(id: string): KeyRef {
  const [el, phase, lane, i] = id.split("|");
  return { el, phase: phase as MotionPhase, lane: lane as MotionLane, i: Number(i) };
}

export const LANES: { id: MotionLane; label: string }[] = [
  { id: "x", label: "X" },
  { id: "y", label: "Y" },
  { id: "scale", label: "Scale" },
  { id: "rotate", label: "Rotation" },
  { id: "opacity", label: "Opacity" },
  { id: "clip", label: "Clip" },
];
export const laneLabel = (l: MotionLane) => LANES.find((x) => x.id === l)!.label;
export const hasUnit = (l: MotionLane) => l === "x" || l === "y" || l === "clip";

export const EASES: { id: MotionEase; label: string }[] = [
  { id: "linear", label: "Linear" },
  { id: "ease", label: "Ease" },
  { id: "in", label: "Ease in" },
  { id: "out", label: "Ease out" },
  { id: "inOut", label: "Ease in-out" },
  { id: "backOut", label: "Back out" },
  { id: "spring", label: "Spring" },
  { id: "bounce", label: "Bounce" },
  { id: "hold", label: "Hold" },
];

type Clip = { top: number; right: number; bottom: number; left: number };

/** A lane's base value as a number (or per side for clip): what `rest` means numerically. */
export function restValue(l: MotionLane): MotionValue {
  if (l === "clip") return { top: 0, right: 0, bottom: 0, left: 0 };
  return l === "scale" || l === "opacity" ? 1 : 0;
}

/** A key's value as numbers (rest → the base value; mixed px/% → its % part plus px). */
function nums(l: MotionLane, k: MotionKey): number[] {
  const v = k.rest || k.v === undefined ? restValue(l) : k.v;
  if (typeof v === "number") return [v];
  if ("px" in v) return [v.pct + v.px]; // only for interpolating a new key's start value
  return [v.top, v.right, v.bottom, v.left];
}

function fromNums(l: MotionLane, n: number[]): MotionValue {
  const r = (x: number) => Math.round(x * 1000) / 1000;
  return l === "clip" ? { top: r(n[0]), right: r(n[1]), bottom: r(n[2]), left: r(n[3]) } : r(n[0]);
}

function lanesOf(el: MotionElement, phase: MotionPhase) {
  return el.phases[phase]?.lanes ?? {};
}

function withLane(doc: MotionDoc, name: string, phase: MotionPhase, lane: MotionLane, keys: MotionKey[] | null): MotionDoc {
  const el = doc.elements.find((e) => e.name === name) ?? { name, phases: {} };
  const lanes = { ...lanesOf(el, phase) };
  if (keys && keys.length >= 2) lanes[lane] = keys;
  else delete lanes[lane];
  const phases = { ...el.phases };
  if (phase === "hold") {
    const length = el.phases.hold?.length ?? 4000;
    if (Object.keys(lanes).length) phases.hold = { length, lanes };
    else delete phases.hold;
  } else if (Object.keys(lanes).length) phases[phase] = { lanes };
  else delete phases[phase];
  // Hand edits make the phase custom.
  const origin = { ...el.origin };
  if (phase !== "hold") delete origin[phase];
  const next: MotionElement = { ...el, phases };
  if (Object.keys(origin).length) next.origin = origin;
  else delete next.origin;
  return putElement(doc, next);
}

/** The keys of a lane (empty when it doesn't exist). */
export function keysOf(doc: MotionDoc, name: string, phase: MotionPhase, lane: MotionLane): MotionKey[] {
  const el = doc.elements.find((e) => e.name === name);
  return (el && lanesOf(el, phase)[lane]) ?? [];
}

/** May key `i` of a lane with `n` keys move in time / stop being rest / be deleted? */
export function pinned(phase: MotionPhase, i: number, n: number): { time: boolean; rest: boolean } {
  if (phase === "hold") return { time: i === 0 || i === n - 1, rest: i === 0 || i === n - 1 };
  if (phase === "in") return { time: false, rest: i === n - 1 };
  return { time: false, rest: i === 0 };
}

const maxT = (phase: MotionPhase, holdLen: number) => (phase === "out" ? MOTION_OUT_MAX_MS : phase === "hold" ? holdLen : MOTION_IN_MAX_MS);

function holdLength(doc: MotionDoc, name: string) {
  return doc.elements.find((e) => e.name === name)?.phases.hold?.length ?? 4000;
}

/** A new lane: from its offset to rest (in), rest to offset (out), rest–value–rest (hold). */
export function addLane(doc: MotionDoc, name: string, phase: MotionPhase, lane: MotionLane, at: number, unit: MotionUnit): MotionDoc {
  if (keysOf(doc, name, phase, lane).length) return doc;
  const u = hasUnit(lane) ? { u: unit } : {};
  const v = restValue(lane);
  const t0 = Math.max(0, Math.round(at));
  let keys: MotionKey[];
  if (phase === "hold") {
    const len = holdLength(doc, name);
    keys = [{ t: 0, rest: true, ease: "inOut" }, { t: Math.round(len / 2), v, ...u, ease: "inOut" }, { t: len, rest: true }];
  } else if (phase === "in") {
    keys = [{ t: t0, v, ...u, ease: "out" }, { t: t0 + 400, rest: true }];
  } else {
    const s = Math.min(t0, MOTION_OUT_MAX_MS - 300);
    keys = [{ t: s, rest: true, ease: "in" }, { t: s + 300, v, ...u }];
  }
  return withLane(doc, name, phase, lane, keys);
}

export function removeLane(doc: MotionDoc, name: string, phase: MotionPhase, lane: MotionLane): MotionDoc {
  return withLane(doc, name, phase, lane, null);
}

/** Adds a key at `t` inside a lane's span, with the value the lane has there (linear). Returns
 *  the document and the new key, or null when `t` is outside the span or on a key. */
export function addKey(doc: MotionDoc, name: string, phase: MotionPhase, lane: MotionLane, t: number): { doc: MotionDoc; ref: KeyRef } | null {
  const keys = keysOf(doc, name, phase, lane);
  const at = Math.round(t);
  const i = keys.findIndex((k) => k.t > at);
  if (i <= 0 || keys[i - 1].t === at) return null;
  const a = keys[i - 1];
  const b = keys[i];
  const p = (at - a.t) / (b.t - a.t);
  const na = nums(lane, a);
  const nb = nums(lane, b);
  const u = hasUnit(lane) ? { u: a.u ?? b.u ?? ("px" as MotionUnit) } : {};
  const key: MotionKey = { t: at, v: fromNums(lane, na.map((x, j) => x + (nb[j] - x) * p)), ...u, ease: a.ease ?? "out" };
  const next = [...keys.slice(0, i), key, ...keys.slice(i)];
  return { doc: withLane(doc, name, phase, lane, next), ref: { el: name, phase, lane, i } };
}

/** Changes one key (time within its neighbours; rest only where allowed). */
export function setKey(doc: MotionDoc, r: KeyRef, patch: Partial<MotionKey>): MotionDoc {
  const keys = keysOf(doc, r.el, r.phase, r.lane);
  const k = keys[r.i];
  if (!k) return doc;
  const pin = pinned(r.phase, r.i, keys.length);
  const next: MotionKey = { ...k, ...patch };
  if (patch.t !== undefined) {
    const lo = r.i > 0 ? keys[r.i - 1].t + 1 : 0;
    const hi = r.i < keys.length - 1 ? keys[r.i + 1].t - 1 : maxT(r.phase, holdLength(doc, r.el));
    next.t = pin.time ? k.t : Math.round(Math.min(hi, Math.max(lo, patch.t)));
  }
  if (pin.rest) {
    next.rest = true;
    delete next.v;
    delete next.u;
  } else if (patch.rest === true) {
    delete next.v;
    delete next.u;
  } else if (patch.rest === false || patch.v !== undefined) {
    delete next.rest;
    if (next.v === undefined) next.v = restValue(r.lane);
    if (hasUnit(r.lane) && !next.u && typeof next.v === "number") next.u = "px";
  }
  if (!next.rest) delete next.rest;
  return withLane(doc, r.el, r.phase, r.lane, keys.map((x, j) => (j === r.i ? next : x)));
}

/** Moves keys by `dt` ms as a group per lane, never past a neighbour that isn't moving, never
 *  outside the phase; pinned keys stay. */
export function moveKeys(doc: MotionDoc, refs: KeyRef[], dt: number): MotionDoc {
  const byLane = new Map<string, KeyRef[]>();
  for (const r of refs) {
    const id = `${r.el}|${r.phase}|${r.lane}`;
    byLane.set(id, [...(byLane.get(id) ?? []), r]);
  }
  let out = doc;
  for (const list of byLane.values()) {
    const { el, phase, lane } = list[0];
    const keys = keysOf(out, el, phase, lane);
    const moving = new Set(list.map((r) => r.i).filter((i) => !pinned(phase, i, keys.length).time));
    if (!moving.size) continue;
    // The largest shift (toward dt) every moving key can take.
    let d = Math.round(dt);
    const top = maxT(phase, holdLength(out, el));
    keys.forEach((k, i) => {
      if (!moving.has(i)) return;
      const prev = i > 0 && !moving.has(i - 1) ? keys[i - 1].t + 1 : 0;
      const next = i < keys.length - 1 && !moving.has(i + 1) ? keys[i + 1].t - 1 : top;
      d = Math.min(Math.max(d, prev - k.t), next - k.t);
    });
    if (!d) continue;
    out = withLane(out, el, phase, lane, keys.map((k, i) => (moving.has(i) ? { ...k, t: k.t + d } : k)));
  }
  return out;
}

/** Deletes keys; a lane left with fewer than two keys goes. A required rest key (an in lane's
 *  last, an out lane's first, a hold's ends) is kept; the lane's last key turns rest when it was
 *  deleted out from under an in lane. */
export function deleteKeys(doc: MotionDoc, refs: KeyRef[]): MotionDoc {
  const byLane = new Map<string, Set<number>>();
  for (const r of refs) {
    const id = `${r.el}|${r.phase}|${r.lane}`;
    byLane.set(id, (byLane.get(id) ?? new Set()).add(r.i));
  }
  let out = doc;
  for (const [id, del] of byLane) {
    const [el, phase, lane] = id.split("|") as [string, MotionPhase, MotionLane];
    const keys = keysOf(out, el, phase, lane);
    const kept = keys.filter((_, i) => !del.has(i) || pinned(phase, i, keys.length).rest);
    out = withLane(out, el, phase, lane, kept.length >= 2 ? kept : null);
  }
  return out;
}

/** Converts a value between px and % of the element's box (`size`: its width for x, height for
 *  y; clip: [width, height]) so nothing moves. */
export function convertUnit(lane: MotionLane, v: MotionValue, to: MotionUnit, size: { w: number; h: number }): MotionValue {
  const r = (x: number) => Math.round(x * 1000) / 1000;
  const conv = (n: number, len: number) => (len > 0 ? (to === "%" ? (n * 100) / len : (n * len) / 100) : n);
  if (typeof v === "number") return r(conv(v, lane === "y" ? size.h : size.w));
  if ("px" in v) {
    const len = lane === "y" ? size.h : size.w;
    return to === "%" ? r(v.pct + conv(v.px, len)) : r(v.px + (v.pct * len) / 100);
  }
  const c = v as Clip;
  return { top: r(conv(c.top, size.h)), right: r(conv(c.right, size.w)), bottom: r(conv(c.bottom, size.h)), left: r(conv(c.left, size.w)) };
}

/** Copied keys: times relative to the earliest. */
export interface Copied {
  lane: MotionLane;
  phase: MotionPhase;
  keys: MotionKey[];
}

export function copyKeys(doc: MotionDoc, refs: KeyRef[]): Copied[] {
  const t0 = Math.min(...refs.map((r) => keysOf(doc, r.el, r.phase, r.lane)[r.i]?.t ?? Infinity));
  const by = new Map<string, Copied>();
  for (const r of [...refs].sort((a, b) => a.i - b.i)) {
    const k = keysOf(doc, r.el, r.phase, r.lane)[r.i];
    if (!k) continue;
    const id = `${r.phase}|${r.lane}`;
    const c = by.get(id) ?? { lane: r.lane, phase: r.phase, keys: [] };
    c.keys.push({ ...k, t: k.t - t0 });
    by.set(id, c);
  }
  return [...by.values()];
}

/** Pastes copied keys onto `name` at `at`: each key replaces a key at the same time, else is
 *  inserted inside the lane's span (keys outside a span, or into lanes it lacks, are skipped).
 *  The invariants decide over a pasted value on a pinned rest key. */
export function pasteKeys(doc: MotionDoc, name: string, clip: Copied[], at: number): MotionDoc {
  let out = doc;
  for (const c of clip) {
    for (const k of c.keys) {
      const t = Math.round(at + k.t);
      const keys = keysOf(out, name, c.phase, c.lane);
      if (keys.length < 2) continue;
      const same = keys.findIndex((x) => x.t === t);
      if (same >= 0) {
        out = setKey(out, { el: name, phase: c.phase, lane: c.lane, i: same }, k.rest ? { rest: true } : { v: k.v, u: k.u, ease: k.ease, rest: false });
        continue;
      }
      const added = addKey(out, name, c.phase, c.lane, t);
      if (!added) continue;
      out = setKey(added.doc, added.ref, k.rest ? { rest: true, ease: k.ease } : { v: k.v, u: k.u, ease: k.ease });
    }
  }
  return out;
}

/** Undo / redo of whole documents (the dock's own history; ≤ 100 steps). */
export class History {
  #past: MotionDoc[] = [];
  #future: MotionDoc[] = [];
  push(before: MotionDoc) {
    this.#past.push(before);
    if (this.#past.length > 100) this.#past.shift();
    this.#future = [];
  }
  undo(current: MotionDoc): MotionDoc | null {
    const d = this.#past.pop();
    if (d) this.#future.push(current);
    return d ?? null;
  }
  redo(current: MotionDoc): MotionDoc | null {
    const d = this.#future.pop();
    if (d) this.#past.push(current);
    return d ?? null;
  }
}

// ---- Values at a time (the drag in the preview starts from what the playhead shows) ------------

type Bez = [number, number, number, number];
const BEZ: Record<string, Bez> = {
  linear: [0, 0, 1, 1],
  ease: [0.25, 0.1, 0.25, 1],
  in: [0.42, 0, 1, 1],
  out: [0, 0, 0.58, 1],
  inOut: [0.42, 0, 0.58, 1],
  backOut: [0.34, 1.56, 0.64, 1],
};

function coord(a: number, b: number, u: number) {
  const v = 1 - u;
  return 3 * v * v * u * a + 3 * v * u * u * b + u * u * u;
}

/** Progress at time fraction `p` of a segment with `ease` (as core/motion.rs compiles it). */
export function eased(ease: MotionEase | undefined, p: number): number {
  if (p <= 0) return 0;
  if (p >= 1) return 1;
  const e = ease ?? "out";
  if (e === "hold") return 0;
  if (e === "spring") {
    const f = (x: number) => 1 - Math.exp(-6 * x) * Math.cos(3 * Math.PI * x);
    return f(p) / f(1);
  }
  if (e === "bounce") {
    const n = 7.5625;
    const d = 2.75;
    if (p < 1 / d) return n * p * p;
    if (p < 2 / d) return n * (p - 1.5 / d) ** 2 + 0.75;
    if (p < 2.5 / d) return n * (p - 2.25 / d) ** 2 + 0.9375;
    return n * (p - 2.625 / d) ** 2 + 0.984375;
  }
  const [x1, y1, x2, y2] = BEZ[e];
  let lo = 0;
  let hi = 1;
  for (let i = 0; i < 50; i++) {
    const mid = (lo + hi) / 2;
    if (coord(x1, x2, mid) < p) lo = mid;
    else hi = mid;
  }
  return coord(y1, y2, (lo + hi) / 2);
}

/** A lane's value at `t` in its own unit (held before its first and after its last key;
 *  `x` / `y` as one number in the unit of the keys around `t`). */
export function valueAt(lane: MotionLane, keys: MotionKey[], t: number): number[] {
  if (!keys.length) return nums(lane, { t: 0, rest: true });
  if (t <= keys[0].t) return nums(lane, keys[0]);
  for (let i = 1; i < keys.length; i++) {
    const a = keys[i - 1];
    const b = keys[i];
    if (t < b.t) {
      const p = eased(a.ease, (t - a.t) / (b.t - a.t));
      const na = nums(lane, a);
      const nb = nums(lane, b);
      return na.map((x, j) => x + (nb[j] - x) * p);
    }
  }
  return nums(lane, keys[keys.length - 1]);
}

/** Sets a lane's value at `t`: the key there (within half a frame), else a new key inside the
 *  span, else a new lane holding it. `null` when `t` is a rest key the invariants keep (the
 *  element rests there: its CSS decides, not the timeline). */
export function writeAt(doc: MotionDoc, name: string, phase: MotionPhase, lane: MotionLane, t: number, v: number, unit: MotionUnit, fps: number): MotionDoc | null {
  const keys = keysOf(doc, name, phase, lane);
  const half = 500 / Math.max(1, fps);
  const u = hasUnit(lane) ? { u: unit } : {};
  const at = keys.findIndex((k) => Math.abs(k.t - t) <= half);
  if (at >= 0) {
    if (pinned(phase, at, keys.length).rest) return null;
    return setKey(doc, { el: name, phase, lane, i: at }, { v, ...u, rest: false });
  }
  if (keys.length) {
    const added = addKey(doc, name, phase, lane, t);
    return added ? setKey(added.doc, added.ref, { v, ...u }) : null;
  }
  // No lane yet: from this value to rest (in), from rest to it (out).
  if (phase === "hold") return null;
  const t0 = Math.round(t);
  const lanes: MotionKey[] =
    phase === "in"
      ? [{ t: t0, v, ...u, ease: "out" }, { t: t0 + 400, rest: true }]
      : [{ t: Math.max(0, t0 - 300), rest: true, ease: "in" }, { t: t0, v, ...u }];
  return withLane(doc, name, phase, lane, lanes);
}

/** Snaps `t` to the nearest candidate within `px` pixels (`msPerPx` at the current zoom). */
export function snapTo(t: number, candidates: number[], msPerPx: number, px = 6): number {
  let best = t;
  let dist = px * msPerPx;
  for (const c of candidates) {
    const d = Math.abs(c - t);
    if (d <= dist) {
      dist = d;
      best = c;
    }
  }
  return best;
}
