// The hover preview's one rule, shared by the Templates page's cards and the New template
// gallery so they behave the same: a preview plays only after the pointer has rested on a card
// for HOVER_DELAY_MS (passing over a grid plays nothing), and never when the app UI should reduce
// motion (the static thumbnail stays). One plays at a time: each caller releases the previous
// one. A timer exists only while waiting; nothing runs at rest.

export const HOVER_DELAY_MS = 300;

/** False when the OS asks for reduced motion (the app UI respects it; on-air graphics don't). */
export function motionAllowed(): boolean {
  return !(typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches);
}

/** Runs `play` once the hover delay has passed, unless motion is reduced; returns the cancel. */
export function afterHoverDelay(play: () => void): () => void {
  if (!motionAllowed()) return () => {};
  const t = setTimeout(play, HOVER_DELAY_MS);
  return () => clearTimeout(t);
}
