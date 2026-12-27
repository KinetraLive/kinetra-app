import { describe, expect, it } from "vitest";
import { tickStep, wheelFactor, zoomAround, zoomMax, ZOOM_MIN, type ZoomView } from "./zoom";

// A timeline whose names column ends at x 200 and whose container ends at x 1200: at 1× the track
// is 1000 px wide from x 200.
const fit: ZoomView = { zoom: 1, scrollLeft: 0, trackLeft: 200, trackWidth: 1000, visibleLeft: 200, visibleRight: 1200 };

/** The fraction of the phase under client x after the zoom (the track moved left by the scroll). */
function fractionAt(v: ZoomView, out: { zoom: number; scrollLeft: number }, x: number): number {
  const width = (v.trackWidth * out.zoom) / v.zoom;
  const left = v.trackLeft - (out.scrollLeft - v.scrollLeft);
  return (x - left) / width;
}

describe("timeline zoom", () => {
  it("keeps the time under the pointer where it is", () => {
    const out = zoomAround(fit, 4, 10, 450); // 25 % of the phase under the pointer
    expect(out.zoom).toBe(4);
    expect(fractionAt(fit, out, 450)).toBeCloseTo(0.25, 9);
    // Zoomed and scrolled already: in again, then out again, around another point.
    const v: ZoomView = { ...fit, zoom: 4, scrollLeft: out.scrollLeft, trackLeft: 200 - out.scrollLeft, trackWidth: 4000 };
    const f = (900 - v.trackLeft) / v.trackWidth;
    const inner = zoomAround(v, 8, 10, 900);
    expect(fractionAt(v, inner, 900)).toBeCloseTo(f, 9);
    const outer = zoomAround(v, 2, 10, 900);
    expect(fractionAt(v, outer, 900)).toBeCloseTo(f, 9);
  });

  it("clamps to 1× (the phase fits) and the phase's maximum", () => {
    expect(zoomAround(fit, 0.2, 10, 500)).toEqual({ zoom: ZOOM_MIN, scrollLeft: 0 });
    expect(zoomAround(fit, 50, 10, 500).zoom).toBe(10);
    // Zooming out to 1× scrolls back to the start.
    const v: ZoomView = { ...fit, zoom: 3, scrollLeft: 900, trackLeft: -700, trackWidth: 3000 };
    expect(zoomAround(v, 0.5, 10, 700)).toEqual({ zoom: 1, scrollLeft: 0 });
    // The maximum: at least 100 ms across the visible track, never below 1×.
    expect(zoomMax(1000)).toBe(10);
    expect(zoomMax(3000)).toBe(30);
    expect(zoomMax(50)).toBe(1);
  });

  it("over the names column it anchors at the visible start of the track", () => {
    const v: ZoomView = { ...fit, zoom: 2, scrollLeft: 500, trackLeft: -300, trackWidth: 2000 };
    const f = (200 - v.trackLeft) / v.trackWidth; // the time at the visible start
    const out = zoomAround(v, 4, 10, 80);
    expect(fractionAt(v, out, 200)).toBeCloseTo(f, 9);
  });

  it("wheel up and pinch out zoom in, down and pinch in zoom out; lines count as 16 px", () => {
    expect(wheelFactor({ deltaY: -100, deltaMode: 0 })).toBeGreaterThan(1);
    expect(wheelFactor({ deltaY: 100, deltaMode: 0 })).toBeLessThan(1);
    expect(wheelFactor({ deltaY: -3, deltaMode: 1 })).toBeCloseTo(wheelFactor({ deltaY: -48, deltaMode: 0 }), 12);
    // A pinch sends small steps: small changes.
    expect(wheelFactor({ deltaY: -2, deltaMode: 0 })).toBeCloseTo(1.005, 3);
    // In and out by the same amount come back.
    expect(wheelFactor({ deltaY: -100, deltaMode: 0 }) * wheelFactor({ deltaY: 100, deltaMode: 0 })).toBeCloseTo(1, 12);
  });

  it("ticks: 500 / 1000 ms at fit as before, finer when zoomed", () => {
    expect(tickStep(1000, 1)).toBe(500);
    expect(tickStep(6000, 1)).toBe(1000);
    expect(tickStep(1000, 4)).toBe(50);
    expect(tickStep(1000, 10)).toBe(20);
    expect(tickStep(3000, 2)).toBe(200);
  });
});
