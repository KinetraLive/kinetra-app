// Timeline zoom for the Motion dock: Ctrl + wheel (and trackpad pinch, which arrives as a wheel
// event with ctrlKey) zooms the tracks horizontally around the pointer. Pure, so it is tested
// without layout.

/** 1 = the whole phase fits the visible track width. */
export const ZOOM_MIN = 1;

/** The most zoom for a phase of `range` ms: at least 100 ms always spans the visible track. */
export function zoomMax(range: number): number {
  return Math.max(ZOOM_MIN, range / 100);
}

/** A wheel event's zoom factor (deltaY in px; lines and pages converted). Up / pinch out = in. */
export function wheelFactor(e: { deltaY: number; deltaMode: number }): number {
  const dy = e.deltaMode === 1 ? e.deltaY * 16 : e.deltaMode === 2 ? e.deltaY * 400 : e.deltaY;
  return Math.exp(-dy * 0.0025);
}

export type ZoomView = {
  zoom: number;
  /** The scroll container's scrollLeft. */
  scrollLeft: number;
  /** The track's left edge in client px (moves with scrolling) and its full (zoomed) width. */
  trackLeft: number;
  trackWidth: number;
  /** Where the track is visible, in client px (right of the names column, inside the container). */
  visibleLeft: number;
  visibleRight: number;
};

/**
 * Zooms to `next` (clamped to ZOOM_MIN..max) keeping the time under client x `x` where it is.
 * A pointer over the names column anchors at the visible start of the track. Returns the new
 * zoom and the scrollLeft that keeps the anchor in place.
 */
export function zoomAround(v: ZoomView, next: number, max: number, x: number): { zoom: number; scrollLeft: number } {
  const zoom = Math.min(max, Math.max(ZOOM_MIN, next));
  if (zoom === v.zoom || v.trackWidth <= 0) return { zoom, scrollLeft: zoom === ZOOM_MIN ? 0 : v.scrollLeft };
  const ax = Math.min(v.visibleRight, Math.max(v.visibleLeft, x));
  const f = Math.min(1, Math.max(0, (ax - v.trackLeft) / v.trackWidth));
  const width = (v.trackWidth * zoom) / v.zoom;
  return { zoom, scrollLeft: Math.max(0, v.scrollLeft + v.trackLeft - ax + f * width) };
}

/** Ruler tick spacing: the old 500 / 1000 ms at fit, finer as the visible span shrinks. */
export function tickStep(range: number, zoom: number): number {
  if (zoom <= ZOOM_MIN) return range > 4000 ? 1000 : 500;
  const visible = range / zoom;
  return [10, 20, 50, 100, 200, 500, 1000, 2000].find((s) => visible / s <= 8) ?? 2000;
}
