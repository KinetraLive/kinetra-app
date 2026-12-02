// The Motion dock's model operations (pure; mirrors the rules of core/motion.rs): presets that
// generate editable keys, phase bars (move, stretch), stagger, element list. Never compiles: the
// core does that from the document the editor sends.

import {
  MOTION_MARKERS_MAX,
  MOTION_OUT_MAX_MS,
  MOTION_SCHEMA,
  MOTION_STAGGER_MAX_MS,
  type MotionDoc,
  type MotionElement,
  type MotionKey,
  type MotionLane,
  type MotionLanes,
  type MotionMarker,
  type MotionUnit,
} from "$lib/types";

export type EditPhase = "in" | "out";

export function emptyDoc(fps = 50): MotionDoc {
  return { schemaVersion: MOTION_SCHEMA, fps, elements: [] };
}

/** An element animates nothing (no lanes in any phase). */
export function isEmptyElement(e: MotionElement): boolean {
  const n = (l?: MotionLanes) => Object.keys(l ?? {}).length;
  return n(e.phases.in?.lanes) + n(e.phases.hold?.lanes) + n(e.phases.out?.lanes) === 0;
}

export function isEmptyDoc(d: MotionDoc | null | undefined): boolean {
  return !d || d.elements.every(isEmptyElement);
}

// ---- Presets -----------------------------------------------------------------------------------

export type PresetId =
  | "none"
  | "fade"
  | "slide-left"
  | "slide-right"
  | "slide-up"
  | "slide-down"
  | "rise"
  | "pop"
  | "wipe-left"
  | "wipe-right"
  | "wipe-up"
  | "wipe-down"
  | "spin";

export const PRESETS: { id: PresetId; label: string }[] = [
  { id: "none", label: "None" },
  { id: "fade", label: "Fade" },
  { id: "slide-left", label: "Slide from left" },
  { id: "slide-right", label: "Slide from right" },
  { id: "slide-up", label: "Slide from below" },
  { id: "slide-down", label: "Slide from above" },
  { id: "rise", label: "Rise" },
  { id: "pop", label: "Pop" },
  { id: "wipe-right", label: "Wipe left to right" },
  { id: "wipe-left", label: "Wipe right to left" },
  { id: "wipe-down", label: "Wipe top to bottom" },
  { id: "wipe-up", label: "Wipe bottom to top" },
  { id: "spin", label: "Spin" },
];

export const presetLabel = (id: string | undefined) => PRESETS.find((p) => p.id === id)?.label ?? "Custom";

/** Default lengths: in 400 ms, out 300 ms. */
export const IN_MS = 400;
export const OUT_MS = 300;

/**
 * The lanes a preset makes for one phase, from `start` for `len` ms. In lanes go from the offset
 * to rest, out lanes from rest to the offset (the invariants). `unit`: how far slides travel
 * (60 px, or 30 % of the element's own box).
 */
export function presetLanes(id: PresetId, phase: EditPhase, unit: MotionUnit, start = 0, len = phase === "in" ? IN_MS : OUT_MS): MotionLanes {
  if (id === "none") return {};
  const end = start + len;
  const far = unit === "%" ? 30 : 60;
  const near = unit === "%" ? 10 : 20;
  const ease = phase === "in" ? "out" : "in";
  // In: [offset → rest]; out: [rest → offset].
  const lane = (v: MotionKey["v"], u?: MotionUnit, e: MotionKey["ease"] = ease): MotionKey[] =>
    phase === "in"
      ? [{ t: start, v, ...(u ? { u } : {}), ease: e }, { t: end, rest: true }]
      : [{ t: start, rest: true, ease: e }, { t: end, v, ...(u ? { u } : {}) }];
  const fade = { opacity: lane(0) };
  const inset = (side: "top" | "right" | "bottom" | "left") => ({
    clip: lane({ top: 0, right: 0, bottom: 0, left: 0, [side]: 100 }, "%"),
  });
  // Where the element is while away: for an out, the same side it came from.
  switch (id) {
    case "fade":
      return fade;
    case "slide-left":
      return { x: lane(-far, unit), ...fade };
    case "slide-right":
      return { x: lane(far, unit), ...fade };
    case "slide-up":
      return { y: lane(far, unit), ...fade };
    case "slide-down":
      return { y: lane(-far, unit), ...fade };
    case "rise":
      return { y: lane(near, unit), ...fade };
    case "pop":
      return { scale: lane(0.6, undefined, phase === "in" ? "backOut" : "in"), ...fade };
    case "wipe-right":
      return inset("right");
    case "wipe-left":
      return inset("left");
    case "wipe-down":
      return inset("bottom");
    case "wipe-up":
      return inset("top");
    case "spin":
      return { rotate: lane(-90), scale: lane(0.5), ...fade };
  }
}

/** Puts `preset` on `name`'s phase (keeping its timing when it already has a bar). */
export function applyPreset(doc: MotionDoc, name: string, phase: EditPhase, preset: PresetId, unit: MotionUnit): MotionDoc {
  const el = doc.elements.find((e) => e.name === name) ?? { name, phases: {} };
  const bar = barOf(el, phase);
  const lanes = presetLanes(preset, phase, unit, bar?.start ?? 0, bar ? bar.end - bar.start : undefined);
  const phases = { ...el.phases };
  if (Object.keys(lanes).length) phases[phase] = { lanes };
  else delete phases[phase];
  const origin = { ...el.origin };
  if (preset === "none") delete origin[phase];
  else origin[phase] = preset;
  const next: MotionElement = { ...el, phases, ...(Object.keys(origin).length ? { origin } : { origin: undefined }) };
  if (!next.origin) delete next.origin;
  return putElement(doc, next);
}

/** The preset a phase still is (its keys are exactly the preset's, at any timing), else null. */
export function presetOf(el: MotionElement | undefined, phase: EditPhase, unit: MotionUnit): PresetId | null {
  const id = el?.origin?.[phase] as PresetId | undefined;
  const lanes = el?.phases[phase]?.lanes;
  if (!el || !lanes || Object.keys(lanes).length === 0) return "none";
  if (!id) return null;
  const bar = barOf(el, phase)!;
  const want = presetLanes(id, phase, unit, bar.start, bar.end - bar.start);
  return sameLanes(lanes, want) ? id : null;
}

function sameLanes(a: MotionLanes, b: MotionLanes): boolean {
  const ka = Object.keys(a).sort();
  const kb = Object.keys(b).sort();
  if (ka.join() !== kb.join()) return false;
  return ka.every((k) => JSON.stringify(a[k as MotionLane]) === JSON.stringify(b[k as MotionLane]));
}

// ---- Bars --------------------------------------------------------------------------------------

export interface Bar {
  start: number;
  end: number;
}

/** A phase's extent: from its earliest to its latest key over every lane (null without lanes). */
export function barOf(el: MotionElement | undefined, phase: EditPhase): Bar | null {
  const lanes = el?.phases[phase]?.lanes;
  let start = Infinity;
  let end = -Infinity;
  for (const keys of Object.values(lanes ?? {})) {
    if (!keys?.length) continue;
    start = Math.min(start, keys[0].t);
    end = Math.max(end, keys[keys.length - 1].t);
  }
  return Number.isFinite(start) ? { start, end } : null;
}

function mapTimes(lanes: MotionLanes, f: (t: number) => number): MotionLanes {
  const out: MotionLanes = {};
  for (const [k, keys] of Object.entries(lanes)) {
    let prev = -1;
    out[k as MotionLane] = (keys ?? []).map((key) => {
      // Strictly increasing whole milliseconds, whatever the rounding did.
      const t = Math.max(prev + 1, Math.round(f(key.t)));
      prev = t;
      return { ...key, t };
    });
  }
  return out;
}

/** The latest a phase may end: out within the cap; in within 60 s. */
export const phaseMax = (phase: EditPhase) => (phase === "out" ? MOTION_OUT_MAX_MS : 60_000);

/** Moves a phase's bar to start at `start` (clamped so it starts ≥ 0 and ends within the cap). */
export function moveBar(doc: MotionDoc, name: string, phase: EditPhase, start: number): MotionDoc {
  const el = doc.elements.find((e) => e.name === name);
  const bar = barOf(el, phase);
  if (!el || !bar) return doc;
  const len = bar.end - bar.start;
  const s = Math.round(Math.min(Math.max(0, start), phaseMax(phase) - len));
  if (s === bar.start) return doc;
  const lanes = mapTimes(el.phases[phase]!.lanes, (t) => t - bar.start + s);
  return putElement(doc, { ...el, phases: { ...el.phases, [phase]: { lanes } } });
}

/** Stretches a phase's bar to [start, end] (keys keep their place in it; ≥ 1 ms per key gap). */
export function stretchBar(doc: MotionDoc, name: string, phase: EditPhase, start: number, end: number): MotionDoc {
  const el = doc.elements.find((e) => e.name === name);
  const bar = barOf(el, phase);
  if (!el || !bar) return doc;
  const keys = Math.max(...Object.values(el.phases[phase]!.lanes).map((k) => k?.length ?? 0));
  const s = Math.round(Math.max(0, Math.min(start, end)));
  const e = Math.round(Math.min(phaseMax(phase), Math.max(end, s + keys)));
  if (s === bar.start && e === bar.end) return doc;
  const old = Math.max(1, bar.end - bar.start);
  const lanes = mapTimes(el.phases[phase]!.lanes, (t) => s + ((t - bar.start) * (e - s)) / old);
  return putElement(doc, { ...el, phases: { ...el.phases, [phase]: { lanes } } });
}

/** Snaps a time to the frame grid (`fps`). */
export function snap(ms: number, fps: number): number {
  const f = 1000 / Math.max(1, fps);
  return Math.round(Math.round(ms / f) * f);
}

// ---- Elements ----------------------------------------------------------------------------------

/** Replaces (or adds) the element; drops elements that animate nothing. */
export function putElement(doc: MotionDoc, el: MotionElement): MotionDoc {
  const has = doc.elements.some((e) => e.name === el.name);
  const elements = has ? doc.elements.map((e) => (e.name === el.name ? el : e)) : [...doc.elements, el];
  return { ...doc, elements: elements.filter((e) => !isEmptyElement(e) || e.stagger) };
}

/** List rows start `each` ms apart (0 = together). */
export function setStagger(doc: MotionDoc, name: string, each: number): MotionDoc {
  const el = doc.elements.find((e) => e.name === name);
  if (!el) return doc;
  const ms = Math.round(Math.min(Math.max(0, each), MOTION_STAGGER_MAX_MS));
  const next = { ...el };
  if (ms > 0) next.stagger = { each: ms };
  else delete next.stagger;
  return putElement(doc, next);
}

/** Renames an element (its HTML name changed with it). */
export function renameElement(doc: MotionDoc, from: string, to: string): MotionDoc {
  return { ...doc, elements: doc.elements.map((e) => (e.name === from ? { ...e, name: to } : e)) };
}

export function removeElement(doc: MotionDoc, name: string): MotionDoc {
  return { ...doc, elements: doc.elements.filter((e) => e.name !== name) };
}

/** When the out ends at speed 1 (the 3 s cap applies to it). */
export function outEnd(doc: MotionDoc): number {
  return Math.max(0, ...doc.elements.map((e) => barOf(e, "out")?.end ?? 0));
}

/** When the in ends (the hold starts there). */
export function inEnd(doc: MotionDoc): number {
  return Math.max(0, ...doc.elements.map((e) => barOf(e, "in")?.end ?? 0));
}

// ---- Markers -----------------------------------------------------------------------------------

/** Adds a marker at `t` in `phase` ("Marker 1", "Marker 2", …); returns the doc and its id. */
export function addMarker(doc: MotionDoc, phase: MotionMarker["phase"], t: number): { doc: MotionDoc; id: string } {
  const list = doc.markers ?? [];
  let n = 1;
  while (list.some((m) => m.id === `m${n}`)) n++;
  const id = `m${n}`;
  const marker: MotionMarker = { id, name: `Marker ${n}`, phase, t: Math.max(0, Math.round(t)) };
  return { doc: { ...doc, markers: [...list, marker].slice(0, MOTION_MARKERS_MAX) }, id };
}

export function moveMarker(doc: MotionDoc, id: string, t: number): MotionDoc {
  return { ...doc, markers: (doc.markers ?? []).map((m) => (m.id === id ? { ...m, t: Math.max(0, Math.round(t)) } : m)) };
}

export function renameMarker(doc: MotionDoc, id: string, name: string): MotionDoc {
  const n = name.trim().slice(0, 40);
  if (!n) return doc;
  return { ...doc, markers: (doc.markers ?? []).map((m) => (m.id === id ? { ...m, name: n } : m)) };
}

export function removeMarker(doc: MotionDoc, id: string): MotionDoc {
  const markers = (doc.markers ?? []).filter((m) => m.id !== id);
  const { markers: _, ...rest } = doc;
  return markers.length ? { ...rest, markers } : rest;
}

// ---- Hold loops --------------------------------------------------------------------------------

export type LoopId = "none" | "breathe" | "float" | "pulse" | "sway";
export const LOOPS: { id: LoopId; label: string }[] = [
  { id: "none", label: "No loop" },
  { id: "breathe", label: "Breathe" },
  { id: "float", label: "Float" },
  { id: "pulse", label: "Pulse" },
  { id: "sway", label: "Sway" },
];
export const HOLD_MS = 4000;

/** A loop's lanes over `length` ms: rest, the peak at half, rest (seamless iterations). */
export function loopLanes(id: LoopId, length: number, unit: MotionUnit): MotionLanes {
  const half = Math.round(length / 2);
  const k = (v: number, u?: MotionUnit): MotionKey[] => [
    { t: 0, rest: true, ease: "inOut" },
    { t: half, v, ...(u ? { u } : {}), ease: "inOut" },
    { t: length, rest: true },
  ];
  switch (id) {
    case "none":
      return {};
    case "breathe":
      return { scale: k(1.03) };
    case "float":
      return { y: k(unit === "%" ? -4 : -6, unit) };
    case "pulse":
      return { opacity: k(0.75) };
    case "sway":
      return { rotate: k(2) };
  }
}

/** The loop a hold still is (its keys exactly the loop's), else null. */
export function loopOf(el: MotionElement | undefined, unit: MotionUnit): LoopId | null {
  const h = el?.phases.hold;
  if (!h || !Object.keys(h.lanes).length) return "none";
  return LOOPS.find((l) => l.id !== "none" && sameLanes(h.lanes, loopLanes(l.id, h.length, unit)))?.id ?? null;
}

export function applyLoop(doc: MotionDoc, name: string, id: LoopId, unit: MotionUnit): MotionDoc {
  const el = doc.elements.find((e) => e.name === name) ?? { name, phases: {} };
  const length = el.phases.hold?.length ?? HOLD_MS;
  const lanes = loopLanes(id, length, unit);
  const phases = { ...el.phases };
  if (Object.keys(lanes).length) phases.hold = { length, lanes };
  else delete phases.hold;
  return putElement(doc, { ...el, phases });
}

/** A new loop length: every hold key keeps its place in the loop. */
export function setHoldLength(doc: MotionDoc, name: string, length: number): MotionDoc {
  const el = doc.elements.find((e) => e.name === name);
  const h = el?.phases.hold;
  if (!el || !h) return doc;
  const len = Math.round(Math.min(Math.max(length, 100), 60_000));
  const lanes = mapTimes(h.lanes, (t) => (t * len) / h.length);
  // The ends stay exactly at 0 and the length.
  for (const keys of Object.values(lanes)) if (keys?.length) keys[keys.length - 1].t = len;
  return putElement(doc, { ...el, phases: { ...el.phases, hold: { length: len, lanes } } });
}

/** Take over a hand-written animation: the element gets a timeline phase with the same timing
 *  and, through `copy` (its keyframes as lanes), the same movement; a fade when nothing can be
 *  copied (the layer order then makes the timeline win). */
export function takeOver(
  doc: MotionDoc,
  name: string,
  phase: EditPhase,
  delay: number,
  duration: number,
  unit: MotionUnit,
  copy?: (start: number, len: number) => MotionLanes | null,
): MotionDoc {
  const start = Math.max(0, Math.round(delay));
  const len = Math.max(1, Math.round(duration));
  const capped = phase === "out" ? Math.min(len, MOTION_OUT_MAX_MS - Math.min(start, MOTION_OUT_MAX_MS - 1)) : len;
  const el = doc.elements.find((e) => e.name === name) ?? { name, phases: {} };
  const from = phase === "out" ? Math.min(start, MOTION_OUT_MAX_MS - capped) : start;
  const lanes = copy?.(from, capped) ?? presetLanes("fade", phase, unit, from, capped);
  const next: MotionElement = { ...el, phases: { ...el.phases, [phase]: { lanes } } };
  const origin = { ...el.origin };
  delete origin[phase];
  if (Object.keys(origin).length) next.origin = origin;
  else delete next.origin;
  return putElement(doc, next);
}
