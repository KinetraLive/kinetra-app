import { describe, expect, it } from "vitest";
import type { HandAnim, HandKeyframe } from "./bridge";
import { copyLanes, easeOf, parseMatrix } from "./takeover";

const anim = (kf: HandKeyframe[], extra: Partial<HandAnim> = {}): HandAnim => ({
  name: "a",
  el: null,
  path: [0],
  delay: 100,
  duration: 400,
  iterations: 1,
  dir: "normal",
  w: 200,
  h: 40,
  org: "100px 20px",
  kf,
  ...extra,
});
const OUT = "cubic-bezier(0, 0, 0.58, 1)";

describe("parseMatrix", () => {
  it("reads translate, uniform scale and rotation; refuses 3D, skew and flips", () => {
    expect(parseMatrix("none")).toEqual({ x: 0, y: 0, sx: 1, sy: 1, r: 0 });
    expect(parseMatrix("matrix(1, 0, 0, 1, 0, 24)")).toEqual({ x: 0, y: 24, sx: 1, sy: 1, r: 0 });
    expect(parseMatrix("matrix(0.98, 0, 0, 0.98, 0, 0)")).toMatchObject({ sx: 0.98, sy: 0.98 });
    const r = parseMatrix("matrix(0, 1, -1, 0, 0, 0)")!;
    expect(r.r).toBeCloseTo(90);
    expect(r.sx).toBeCloseTo(1);
    expect(parseMatrix("matrix(0, 0, 0, 1, 0, 0)")).toMatchObject({ sx: 0, sy: 1, r: 0 });
    expect(parseMatrix("matrix3d(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)")).toBeNull();
    expect(parseMatrix("matrix(1, 0, 0.5, 1, 0, 0)")).toBeNull();
    expect(parseMatrix("matrix(1, 0, 0, -1, 0, 0)")).toBeNull();
  });
});

describe("easeOf", () => {
  it("maps CSS timing functions to the nearest timeline easing", () => {
    expect(easeOf("linear")).toBe("linear");
    expect(easeOf("ease-out")).toBe("out");
    expect(easeOf("ease-in-out")).toBe("inOut");
    expect(easeOf("cubic-bezier(0.34, 1.56, 0.64, 1)")).toBe("backOut");
    expect(easeOf("cubic-bezier(0.4, 0, 1, 1)")).toBe("in");
    expect(easeOf("steps(4, end)")).toBe("hold");
    expect(easeOf("nonsense")).toBe("out");
  });
});

describe("copyLanes", () => {
  it("copies a rise (translateY + fade) into y and opacity lanes ending at rest", () => {
    const lanes = copyLanes(
      anim([
        { o: 0, e: OUT, tf: "matrix(1, 0, 0, 1, 0, 24)", op: 0 },
        { o: 0.5, e: "linear", tf: null, op: 0.5 },
        { o: 1, e: OUT, tf: "none", op: 1 },
      ]),
      "in",
      100,
      400,
      "px",
    )!;
    expect(lanes.x).toBeUndefined();
    expect(lanes.scale).toBeUndefined();
    expect(lanes.y).toEqual([
      { t: 100, v: 24, ease: "out" },
      { t: 500, rest: true },
    ]);
    expect(lanes.opacity).toEqual([
      { t: 100, v: 0, ease: "out" },
      { t: 300, v: 0.5, ease: "linear" },
      { t: 500, rest: true },
    ]);
  });

  it("writes x / y in % of the element's box for text elements", () => {
    const lanes = copyLanes(anim([{ o: 0, e: OUT, tf: "matrix(1, 0, 0, 1, -50, 10)", op: null }, { o: 1, e: OUT, tf: "none", op: null }]), "in", 0, 300, "%")!;
    expect(lanes.x![0]).toEqual({ t: 0, v: -25, u: "%", ease: "out" });
    expect(lanes.y![0]).toEqual({ t: 0, v: 25, u: "%", ease: "out" });
  });

  it("copies a scale-in and a rotation", () => {
    const lanes = copyLanes(anim([{ o: 0, e: OUT, tf: "matrix(0, 0.5, -0.5, 0, 0, 0)", op: null }, { o: 1, e: OUT, tf: "none", op: null }]), "in", 0, 400, "px")!;
    expect(lanes.scale![0].v).toBe(0.5);
    expect(lanes.rotate![0].v).toBe(90);
  });

  it("turns a one-axis grow (scaleX(0) from the left) into a clip from that side", () => {
    const lanes = copyLanes(
      anim([{ o: 0, e: "ease-out", tf: "matrix(0, 0, 0, 1, 0, 0)", op: null }, { o: 1, e: "ease-out", tf: "none", op: null }], { org: "0px 20px" }),
      "in",
      0,
      300,
      "px",
    )!;
    expect(lanes.scale).toBeUndefined();
    expect(lanes.clip).toEqual([
      { t: 0, v: { top: 0, right: 100, bottom: 0, left: 0 }, u: "%", ease: "out" },
      { t: 300, rest: true },
    ]);
    // From the center: both sides.
    const mid = copyLanes(anim([{ o: 0, e: OUT, tf: "matrix(1, 0, 0, 0, 0, 0)", op: null }, { o: 1, e: OUT, tf: "none", op: null }]), "in", 0, 300, "px")!;
    expect(mid.clip![0].v).toEqual({ top: 50, right: 0, bottom: 50, left: 0 });
  });

  it("an out starts at rest and fills a missing 0% (pl-out: 0%, 45% opaque, then fades)", () => {
    const lanes = copyLanes(
      anim([
        { o: 0, e: "linear", tf: null, op: 1 },
        { o: 0.45, e: "linear", tf: null, op: 1 },
        { o: 1, e: "linear", tf: null, op: 0 },
      ]),
      "out",
      0,
      320,
      "px",
    )!;
    expect(lanes.opacity).toEqual([
      { t: 0, rest: true, ease: "linear" },
      { t: 144, v: 1, ease: "linear" },
      { t: 320, v: 0 },
    ]);
    // Only a `to` keyframe: the start is the element's base.
    const fade = copyLanes(anim([{ o: 1, e: "ease-in", tf: null, op: 0 }]), "out", 0, 200, "px")!;
    expect(fade.opacity).toEqual([
      { t: 0, rest: true, ease: "in" },
      { t: 200, v: 0 },
    ]);
  });

  it("returns null when nothing can be copied (the caller fades)", () => {
    const tf = [{ o: 0, e: OUT, tf: "matrix3d(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)", op: null }, { o: 1, e: OUT, tf: "none", op: null }];
    expect(copyLanes(anim(tf), "in", 0, 300, "px")).toBeNull();
    expect(copyLanes(anim([{ o: 0, e: OUT, tf: null, op: 0 }, { o: 1, e: OUT, tf: null, op: 1 }], { dir: "reverse" }), "in", 0, 300, "px")).toBeNull();
    expect(copyLanes(anim([], {}), "in", 0, 300, "px")).toBeNull();
    expect(copyLanes(anim([{ o: 0, e: OUT, tf: null, op: 0 }, { o: 1, e: OUT, tf: null, op: 1 }], { kf: null }), "in", 0, 300, "px")).toBeNull();
  });
});
