// Control's strip under the stage: the height math behind its divider (the layout itself, the
// drag, collapse and saving are checked in the UI harness, e2e/ui/control-strip.spec.ts).

import { describe, expect, it } from "vitest";
import { STRIP, clampStrip, dragHeight, keyHeight, stripMax } from "./strip";

describe("strip height math", () => {
  it("the tallest leaves the stage 240 px and the gap, never below one header", () => {
    expect(stripMax(800, 8)).toBe(552);
    expect(stripMax(200, 8)).toBe(STRIP.min);
    expect(STRIP).toMatchObject({ min: 48, max: 4096, stage: 240, step: 16 });
  });

  it("clamps between one header and the tallest, rounded", () => {
    expect(clampStrip(10, 500)).toBe(48);
    expect(clampStrip(300.6, 500)).toBe(301);
    expect(clampStrip(900, 500)).toBe(500);
  });

  it("keys: ↑ taller, ↓ shorter by 16, Home / End the limits, others ignored", () => {
    expect(keyHeight("ArrowUp", 200, 500)).toBe(216);
    expect(keyHeight("ArrowDown", 200, 500)).toBe(184);
    expect(keyHeight("ArrowUp", 495, 500)).toBe(500);
    expect(keyHeight("ArrowDown", 50, 500)).toBe(48);
    expect(keyHeight("Home", 200, 500)).toBe(48);
    expect(keyHeight("End", 200, 500)).toBe(500);
    expect(keyHeight("ArrowLeft", 200, 500)).toBeNull();
  });

  it("dragging up grows the strip, down shrinks it, clamped", () => {
    expect(dragHeight(200, 600, 500, 500)).toBe(300);
    expect(dragHeight(200, 600, 650, 500)).toBe(150);
    expect(dragHeight(200, 600, 0, 500)).toBe(500);
    expect(dragHeight(200, 600, 900, 500)).toBe(48);
  });
});
