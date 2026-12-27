<!--
  StripDivider: the gap between Control's stage (or screen cards) and the strip under it (cues,
  sources). Invisible at rest, a neutral line while hovered, focused or dragged, like the side
  panel's divider. Drag it (or focus it and use ↑ / ↓, 16 px a step; Home / End for the shortest /
  tallest) to set the strip's height; double-click it to fit the strip to its content again.
  The stage always keeps STRIP.stage px (strip.ts).

  Cheap while dragging: pointer moves are coalesced to one write per animation frame, and that
  write is only the `--strip-h` custom property on `target` (and aria-valuenow). The height is
  saved once, on release (keys: 400 ms after the last one), on this computer (prefs).

  Props:
    target: HTMLElement | undefined   the column holding the stage and the strip (`--strip-h`)
    strip: HTMLElement | undefined    the strip (its height is the start of a drag)
    height: number | null             the saved height (null = fit to content)
    oncommit: (height: number | null) => void
-->
<script lang="ts">
  import { STRIP, dragHeight, keyHeight, stripMax } from "./strip";

  let {
    target,
    strip,
    height,
    oncommit,
  }: {
    target: HTMLElement | undefined;
    strip: HTMLElement | undefined;
    height: number | null;
    oncommit: (height: number | null) => void;
  } = $props();

  let el: HTMLDivElement | undefined = $state();
  let dragging = $state(false);

  // Not reactive: the drag's working values.
  let shown: number | null = null;
  let start = { height: 0, y: 0 };
  let frame = 0;
  let keyTimer: ReturnType<typeof setTimeout> | undefined;

  const measure = () => (strip ? Math.round(strip.getBoundingClientRect().height) : (height ?? STRIP.min));
  const max = () => {
    const column = target?.getBoundingClientRect().height ?? 0;
    const gap = el?.getBoundingClientRect().height ?? 0;
    return stripMax(column, gap);
  };
  /** The height now: what the drag or keys last showed, else the strip's as laid out. */
  const current = () => shown ?? measure();

  function apply() {
    frame = 0;
    if (shown === null) return;
    target?.style.setProperty("--strip-h", `${shown}px`);
    el?.setAttribute("aria-valuenow", String(shown));
  }

  function show(h: number) {
    shown = h;
    if (!frame) frame = requestAnimationFrame(apply);
  }

  function commit() {
    if (frame) cancelAnimationFrame(frame);
    apply();
    const h = shown;
    shown = null;
    if (h !== null) oncommit(h);
  }

  function onpointerdown(e: PointerEvent) {
    if (e.button !== 0 || e.detail > 1) return;
    e.preventDefault();
    el?.focus({ preventScroll: true });
    el?.setPointerCapture?.(e.pointerId);
    start = { height: current(), y: e.clientY };
    dragging = true;
  }

  function onpointermove(e: PointerEvent) {
    if (dragging) show(dragHeight(start.height, start.y, e.clientY, max()));
  }

  function onpointerup(e: PointerEvent) {
    if (!dragging) return;
    dragging = false;
    el?.releasePointerCapture?.(e.pointerId);
    // A click without a move changes nothing.
    if (shown === null) return;
    commit();
  }

  function ondblclick() {
    shown = null;
    target?.style.removeProperty("--strip-h");
    oncommit(null);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const h = keyHeight(e.key, current(), max());
    if (h === null) return;
    e.preventDefault();
    show(h);
    clearTimeout(keyTimer);
    keyTimer = setTimeout(commit, 400);
  }

  function onblur() {
    if (keyTimer === undefined) return;
    clearTimeout(keyTimer);
    keyTimer = undefined;
    commit();
  }

  $effect(
    () => () => {
      if (frame) cancelAnimationFrame(frame);
      if (keyTimer !== undefined) {
        clearTimeout(keyTimer);
        commit();
      }
    },
  );
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  bind:this={el}
  class="sdivider"
  class:dragging
  role="separator"
  aria-orientation="horizontal"
  aria-label="Resize cues"
  aria-valuenow={height ?? undefined}
  aria-valuemin={STRIP.min}
  title="Drag to resize. Double-click to fit."
  tabindex="0"
  {onpointerdown}
  {onpointermove}
  {onpointerup}
  onpointercancel={onpointerup}
  {ondblclick}
  {onkeydown}
  {onblur}
></div>

<style>
  /* Fills the gap between the stage and the strip; the line shows only while it's used. */
  .sdivider {
    --vf-radius: var(--r-control);
    position: relative;
    z-index: 1;
    flex: none;
    height: var(--card-gap);
    cursor: row-resize;
    touch-action: none;
  }
  .sdivider::after {
    content: "";
    position: absolute;
    inset: calc(50% - 1px) var(--r-panel);
    border-radius: var(--r-sm);
  }
  .sdivider:hover::after,
  .sdivider.dragging::after,
  .sdivider:focus-visible::after {
    background: var(--line-strong);
  }
</style>
