import { describe, expect, it } from "vitest";
import type { MotionDoc } from "$lib/types";
import {
  applyPreset,
  barOf,
  emptyDoc,
  inEnd,
  isEmptyDoc,
  moveBar,
  outEnd,
  presetLanes,
  presetOf,
  PRESETS,
  removeElement,
  renameElement,
  setStagger,
  snap,
  stretchBar,
} from "./model";

const plate = (doc: MotionDoc) => doc.elements.find((e) => e.name === "plate");

describe("presets", () => {
  it("make keys that keep the invariants: in ends at rest, out starts at rest", () => {
    for (const { id } of PRESETS) {
      for (const phase of ["in", "out"] as const) {
        const lanes = presetLanes(id, phase, "px");
        for (const keys of Object.values(lanes)) {
          expect(keys!.length).toBe(2);
          if (phase === "in") expect(keys![1].rest, id).toBe(true);
          else expect(keys![0].rest, id).toBe(true);
        }
        if (id === "none") expect(lanes).toEqual({});
      }
    }
  });

  it("slides travel 60 px or 30 % of the element's box", () => {
    expect(presetLanes("slide-left", "in", "px").x![0]).toEqual({ t: 0, v: -60, u: "px", ease: "out" });
    expect(presetLanes("slide-left", "in", "%").x![0]).toEqual({ t: 0, v: -30, u: "%", ease: "out" });
    expect(presetLanes("slide-left", "out", "px", 100, 300).x).toEqual([
      { t: 100, rest: true, ease: "in" },
      { t: 400, v: -60, u: "px" },
    ]);
    expect(presetLanes("wipe-right", "in", "px").clip![0].v).toEqual({ top: 0, right: 100, bottom: 0, left: 0 });
  });

  it("applying one records it, keeps an existing bar's timing, and None removes the phase", () => {
    let d = applyPreset(emptyDoc(), "plate", "in", "fade", "px");
    expect(barOf(plate(d), "in")).toEqual({ start: 0, end: 400 });
    expect(plate(d)!.origin).toEqual({ in: "fade" });
    expect(presetOf(plate(d), "in", "px")).toBe("fade");
    d = moveBar(d, "plate", "in", 200);
    // Moved, the keys are still the preset's.
    expect(presetOf(plate(d), "in", "px")).toBe("fade");
    d = applyPreset(d, "plate", "in", "pop", "px");
    expect(barOf(plate(d), "in")).toEqual({ start: 200, end: 600 });
    // Edited keys are Custom.
    const custom = structuredClone(d);
    custom.elements[0].phases.in!.lanes.opacity![0].v = 0.5;
    expect(presetOf(custom.elements[0], "in", "px")).toBeNull();
    d = applyPreset(d, "plate", "in", "none", "px");
    expect(d.elements).toEqual([]);
    expect(isEmptyDoc(d)).toBe(true);
  });
});

describe("bars", () => {
  const base = () => applyPreset(applyPreset(emptyDoc(), "plate", "in", "slide-left", "px"), "plate", "out", "fade", "px");

  it("move within 0 and the out cap", () => {
    expect(barOf(plate(moveBar(base(), "plate", "in", -50)), "in")).toEqual({ start: 0, end: 400 });
    expect(barOf(plate(moveBar(base(), "plate", "out", 5000)), "out")).toEqual({ start: 2700, end: 3000 });
    expect(outEnd(moveBar(base(), "plate", "out", 100))).toBe(400);
    expect(inEnd(base())).toBe(400);
  });

  it("stretch keeps each key's place and never makes two keys meet", () => {
    const d = stretchBar(base(), "plate", "in", 100, 900);
    expect(plate(d)!.phases.in!.lanes.x!.map((k) => k.t)).toEqual([100, 900]);
    const tiny = stretchBar(base(), "plate", "in", 50, 50);
    expect(plate(tiny)!.phases.in!.lanes.x!.map((k) => k.t)).toEqual([50, 52]);
    // Out never past the cap.
    expect(barOf(plate(stretchBar(base(), "plate", "out", 0, 9000)), "out")!.end).toBe(3000);
  });

  it("snap to frames", () => {
    expect(snap(33, 50)).toBe(40);
    expect(snap(17, 25)).toBe(0);
    expect(snap(21, 25)).toBe(40);
  });
});

describe("elements", () => {
  it("stagger, rename and remove", () => {
    let d = applyPreset(emptyDoc(), "row", "in", "fade", "%");
    d = setStagger(d, "row", 60);
    expect(d.elements[0].stagger).toEqual({ each: 60 });
    expect(setStagger(d, "row", 9999).elements[0].stagger).toEqual({ each: 2000 });
    expect(setStagger(d, "row", 0).elements[0].stagger).toBeUndefined();
    d = renameElement(d, "row", "item");
    expect(d.elements.map((e) => e.name)).toEqual(["item"]);
    expect(removeElement(d, "item").elements).toEqual([]);
  });
});
