import { describe, expect, it } from "vitest";
import type { MotionDoc } from "$lib/types";
import { eased, keysOf, snapTo, valueAt, writeAt } from "./lanes";
import { addMarker, moveMarker, removeMarker, renameMarker } from "./model";

const doc = (): MotionDoc => ({
  schemaVersion: 1,
  fps: 50,
  elements: [{ name: "plate", phases: { in: { lanes: { x: [{ t: 0, v: -100, u: "px", ease: "out" }, { t: 400, rest: true }] } } } }],
});

describe("values at a time", () => {
  it("follow the easing core/motion.rs compiles", () => {
    expect(eased("linear", 0.25)).toBeCloseTo(0.25, 5);
    expect(eased("out", 0.5)).toBeGreaterThan(0.5);
    expect(eased("in", 0.5)).toBeLessThan(0.5);
    expect(eased("hold", 0.99)).toBe(0);
    expect(eased("spring", 1)).toBe(1);
    expect(eased("bounce", 1)).toBe(1);
    const keys = keysOf(doc(), "plate", "in", "x");
    expect(valueAt("x", keys, -5)).toEqual([-100]);
    expect(valueAt("x", keys, 900)).toEqual([0]);
    expect(valueAt("x", keys, 200)[0]).toBeCloseTo(-100 + 100 * eased("out", 0.5), 6);
  });
});

/** The drag parity rule, model side: what the dock writes at the playhead is what the playhead
 *  then shows (the preview e2e checks the picture). */
describe("writing at the playhead", () => {
  it("a dragged value lands exactly at the playhead: a new key, or the key already there", () => {
    const next = writeAt(doc(), "plate", "in", "x", 200, -20, "px", 50)!;
    expect(valueAt("x", keysOf(next, "plate", "in", "x"), 200)).toEqual([-20]);
    expect(keysOf(next, "plate", "in", "x").map((k) => k.t)).toEqual([0, 200, 400]);
    // Within half a frame of a key: that key changes.
    const again = writeAt(next, "plate", "in", "x", 205, 12, "px", 50)!;
    expect(keysOf(again, "plate", "in", "x").map((k) => [k.t, k.v])).toEqual([[0, -100], [200, 12], [400, undefined]]);
  });

  it("a lane the element lacks is created; a resting element can't be dragged", () => {
    const y = writeAt(doc(), "plate", "in", "y", 100, 30, "px", 50)!;
    expect(keysOf(y, "plate", "in", "y")).toEqual([{ t: 100, v: 30, u: "px", ease: "out" }, { t: 500, rest: true }]);
    expect(writeAt(doc(), "plate", "in", "x", 400, 5, "px", 50)).toBeNull();
    const out = writeAt(doc(), "plate", "out", "x", 200, 40, "px", 50)!;
    expect(keysOf(out, "plate", "out", "x")).toEqual([{ t: 0, rest: true, ease: "in" }, { t: 200, v: 40, u: "px" }]);
  });
});

describe("snapping and markers", () => {
  it("snaps within 6 px to the nearest candidate", () => {
    expect(snapTo(103, [100, 200], 1)).toBe(100);
    expect(snapTo(110, [100, 200], 1)).toBe(110);
    expect(snapTo(196, [100, 200, 197], 1)).toBe(197);
  });

  it("markers are added, moved, renamed and removed", () => {
    let d: MotionDoc = doc();
    const a = addMarker(d, "in", 120.4);
    expect(a.doc.markers).toEqual([{ id: "m1", name: "Marker 1", phase: "in", t: 120 }]);
    const b = addMarker(a.doc, "out", 50);
    expect(b.id).toBe("m2");
    d = moveMarker(b.doc, "m1", 300);
    d = renameMarker(d, "m1", "  names in  ");
    expect(d.markers![0]).toEqual({ id: "m1", name: "names in", phase: "in", t: 300 });
    expect(renameMarker(d, "m1", "   ").markers![0].name).toBe("names in");
    d = removeMarker(removeMarker(d, "m1"), "m2");
    expect(d.markers).toBeUndefined();
  });
});
