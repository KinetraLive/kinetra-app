import { describe, expect, it } from "vitest";
import type { MotionDoc } from "$lib/types";
import {
  addKey,
  addLane,
  convertUnit,
  copyKeys,
  deleteKeys,
  History,
  keysOf,
  moveKeys,
  parseRef,
  pasteKeys,
  pinned,
  refId,
  removeLane,
  setKey,
  type KeyRef,
} from "./lanes";
import { emptyDoc } from "./model";

const base = (): MotionDoc => ({
  schemaVersion: 1,
  fps: 50,
  elements: [
    {
      name: "plate",
      origin: { in: "fade" },
      phases: {
        in: { lanes: { x: [{ t: 0, v: -100, u: "px", ease: "linear" }, { t: 400, rest: true }] } },
        out: { lanes: { opacity: [{ t: 0, rest: true, ease: "in" }, { t: 300, v: 0 }] } },
      },
    },
  ],
});
const ref = (phase: KeyRef["phase"], lane: KeyRef["lane"], i: number): KeyRef => ({ el: "plate", phase, lane, i });
const times = (d: MotionDoc, phase: KeyRef["phase"], lane: KeyRef["lane"]) => keysOf(d, "plate", phase, lane).map((k) => k.t);

describe("keys", () => {
  it("refs round-trip", () => {
    expect(parseRef(refId(ref("in", "x", 1)))).toEqual(ref("in", "x", 1));
  });

  it("add a key inside the span with the value the lane has there; edits make the phase custom", () => {
    const r = addKey(base(), "plate", "in", "x", 100)!;
    expect(keysOf(r.doc, "plate", "in", "x")[1]).toEqual({ t: 100, v: -75, u: "px", ease: "linear" });
    expect(r.ref).toEqual(ref("in", "x", 1));
    expect(r.doc.elements[0].origin).toBeUndefined();
    expect(addKey(base(), "plate", "in", "x", 500)).toBeNull();
    expect(addKey(base(), "plate", "in", "x", 0)).toBeNull();
  });

  it("the required rest keys stay rest; times stay between neighbours", () => {
    let d = setKey(base(), ref("in", "x", 1), { rest: false, v: 5 });
    expect(keysOf(d, "plate", "in", "x")[1]).toEqual({ t: 400, rest: true });
    d = setKey(base(), ref("in", "x", 0), { t: 999 });
    expect(times(d, "in", "x")).toEqual([399, 400]);
    d = setKey(base(), ref("out", "opacity", 1), { t: 9999 });
    expect(times(d, "out", "opacity")).toEqual([0, 3000]);
    d = setKey(base(), ref("in", "x", 0), { rest: true });
    expect(keysOf(d, "plate", "in", "x")[0]).toEqual({ t: 0, rest: true, ease: "linear" });
    expect(pinned("hold", 0, 3)).toEqual({ time: true, rest: true });
  });

  it("move as a group, stopped by fixed neighbours and the phase bounds", () => {
    const d = addKey(base(), "plate", "in", "x", 200)!.doc;
    expect(times(moveKeys(d, [ref("in", "x", 1)], 500), "in", "x")).toEqual([0, 399, 400]);
    expect(times(moveKeys(d, [ref("in", "x", 0), ref("in", "x", 1)], -50), "in", "x")).toEqual([0, 200, 400]);
    expect(times(moveKeys(d, [ref("in", "x", 1), ref("in", "x", 2)], 100), "in", "x")).toEqual([0, 300, 500]);
    expect(times(moveKeys(base(), [ref("out", "opacity", 1)], 5000), "out", "opacity")).toEqual([0, 3000]);
  });

  it("delete: pinned rest keys stay; a lane under two keys goes", () => {
    const d = addKey(base(), "plate", "in", "x", 200)!.doc;
    expect(times(deleteKeys(d, [ref("in", "x", 1), ref("in", "x", 2)]), "in", "x")).toEqual([0, 400]);
    const gone = deleteKeys(base(), [ref("in", "x", 0)]);
    expect(keysOf(gone, "plate", "in", "x")).toEqual([]);
  });
});

describe("lanes", () => {
  it("add and remove keep the invariants per phase", () => {
    let d = addLane(emptyDoc(), "plate", "in", "y", 100, "%");
    expect(keysOf(d, "plate", "in", "y")).toEqual([{ t: 100, v: 0, u: "%", ease: "out" }, { t: 500, rest: true }]);
    d = addLane(d, "plate", "out", "scale", 2900, "px");
    expect(keysOf(d, "plate", "out", "scale")).toEqual([{ t: 2700, rest: true, ease: "in" }, { t: 3000, v: 1 }]);
    d = addLane(d, "plate", "hold", "rotate", 0, "px");
    expect(times(d, "hold", "rotate")).toEqual([0, 2000, 4000]);
    expect(d.elements[0].phases.hold!.length).toBe(4000);
    d = removeLane(removeLane(removeLane(d, "plate", "in", "y"), "plate", "out", "scale"), "plate", "hold", "rotate");
    expect(d.elements).toEqual([]);
  });
});

describe("units", () => {
  it("px and % convert against the element's box so nothing moves", () => {
    const box = { w: 400, h: 80 };
    expect(convertUnit("x", -100, "%", box)).toBe(-25);
    expect(convertUnit("x", -25, "px", box)).toBe(-100);
    expect(convertUnit("y", 50, "px", box)).toBe(40);
    expect(convertUnit("x", { px: 20, pct: 10 }, "px", box)).toBe(60);
    expect(convertUnit("clip", { top: 8, right: 100, bottom: 0, left: 0 }, "%", box)).toEqual({ top: 10, right: 25, bottom: 0, left: 0 });
  });
});

describe("copy, paste, history", () => {
  it("pastes copied keys at the playhead into the lanes it has", () => {
    const d = addKey(base(), "plate", "in", "x", 100)!.doc;
    const clip = copyKeys(d, [ref("in", "x", 1)]);
    expect(clip).toEqual([{ lane: "x", phase: "in", keys: [{ t: 0, v: -75, u: "px", ease: "linear" }] }]);
    const pasted = pasteKeys(d, "plate", clip, 300);
    expect(keysOf(pasted, "plate", "in", "x").map((k) => [k.t, k.v])).toEqual([[0, -100], [100, -75], [300, -75], [400, undefined]]);
  });

  it("undoes and redoes", () => {
    const h = new History();
    const a = base();
    const b = emptyDoc();
    h.push(a);
    expect(h.undo(b)).toBe(a);
    expect(h.redo(a)).toBe(b);
    expect(h.redo(b)).toBeNull();
  });
});
