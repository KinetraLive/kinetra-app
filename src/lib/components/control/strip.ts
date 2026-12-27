// Control's strip under the stage (cues, sources): its height range and the divider's steps.
// Pure. The height is this computer's (`prefs.controlStrip`, model.rs `ControlStripPrefs`).

export const STRIP = {
  /** One header row: the least the strip can be (mirrors CONTROL_STRIP_HEIGHT's start). */
  min: 48,
  /** Mirrors CONTROL_STRIP_HEIGHT's end. */
  max: 4096,
  /** The least the stage (or the screen cards) keeps above the strip. */
  stage: 240,
  /** The divider's arrow-key step. */
  step: 16,
} as const;

/** The tallest the strip may be in a column `column` px tall (the divider's gap included). */
export const stripMax = (column: number, gap: number) => Math.max(STRIP.min, Math.round(column - STRIP.stage - gap));

export const clampStrip = (h: number, max: number) => Math.round(Math.min(max, Math.max(STRIP.min, h)));

/**
 * The height after a key on the divider, or null for other keys. The divider sits above the
 * strip: ↑ moves it up (a taller strip), ↓ shorter; Home / End go to the shortest / tallest.
 */
export function keyHeight(key: string, h: number, max: number): number | null {
  switch (key) {
    case "ArrowUp":
      return clampStrip(h + STRIP.step, max);
    case "ArrowDown":
      return clampStrip(h - STRIP.step, max);
    case "Home":
      return STRIP.min;
    case "End":
      return clampStrip(max, max);
    default:
      return null;
  }
}

/** The height while dragging: the start height plus how far the pointer moved up. */
export const dragHeight = (startHeight: number, startY: number, y: number, max: number) =>
  clampStrip(startHeight + (startY - y), max);
