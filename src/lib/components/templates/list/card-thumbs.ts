// The Templates page's card thumbnails (perf pass phase 3b; a lazy chunk the page loads once its
// grid shows). Every card holds an empty 16:9 slot (`[data-thumb]`, reserved from the first frame,
// so nothing moves). This module:
//   - draws each slot ONCE when it comes near the viewport: the template's default look by the
//     renderer's own `compile` (editor/thumbs.ts `renderThumb`, the same code OBS runs), frozen
//     settled, with the preset's sample data for a preset template. A few per frame, so a long
//     grid never makes a long task;
//   - plays the in-animation once when the pointer rests on a card (the shared hover rule: 300 ms,
//     never with reduced motion; keyboard focus doesn't play: the side pane shows the selection),
//     with the template's curated fonts loaded from the output server for it; leaving the card
//     puts the frozen look back at once. One plays at a time;
//   - redraws a slot whose template changed (`data-rev` = updatedAt).
// Looks come from `template_looks`, batched per tick, and are kept per template and updatedAt for
// the session (the open project's). At rest: no timer, no rAF, no IPC; the observers only wake on
// scroll, list changes and hover.

import { getTemplateLook } from "$lib/api/templates";
import { project } from "$lib/stores/project.svelte";
import type { TemplateLook } from "$lib/types";
import { faces } from "../../../../../renderer/src/fonts";
import { renderThumb } from "../editor/thumbs";
import { effectiveValues } from "../editor/variants";
import { sampleValues } from "../gallery/presets";
import { afterHoverDelay } from "../hover-preview";

/** A drawn look: what renderThumb needs, values included. */
interface Ready {
  look: TemplateLook;
  values: Record<string, string>;
}

/** Template id → its look for one updatedAt (one entry per template; a newer rev replaces it). */
const kept = new Map<string, { rev: string; ready: Promise<Ready | null> }>();
let keptFor: string | null = null;

function lookFor(id: string, rev: string): Promise<Ready | null> {
  const path = project.current?.path ?? null;
  if (path !== keptFor) {
    kept.clear();
    keptFor = path;
  }
  const k = kept.get(id);
  if (k && k.rev === rev) return k.ready;
  const ready = getTemplateLook(id).then(
    async (look): Promise<Ready> => ({
      look,
      values: look.preset ? await sampleValues(look.preset.id, look.variant, look.fields) : {},
    }),
    () => null,
  );
  kept.set(id, { rev, ready });
  return ready;
}

/** Families the app UI already bundles: never redeclared from the output server. */
const APP_FAMILIES = new Set(["instrument-sans", "ibm-plex-mono"]);
const sheets = new Map<string, Promise<unknown>>();

/** Loads the curated fonts a look uses (each stylesheet linked once into the app document). */
function loadFonts(r: Ready, base: string): Promise<unknown> {
  if (!document.fonts) return Promise.resolve();
  const vals = Object.values(effectiveValues(r.look.variables, r.look.vars));
  return Promise.all(
    faces(r.look.css, vals)
      .filter(([slug]) => !APP_FAMILIES.has(slug))
      .map(([slug, face]) => {
        let sheet = sheets.get(slug);
        if (!sheet) {
          const l = document.createElement("link");
          l.rel = "stylesheet";
          l.href = `${base}/fonts/${slug}.css`;
          l.dataset.templateFont = slug;
          sheet = new Promise((done) => (l.onload = l.onerror = done));
          sheets.set(slug, sheet);
          document.head.append(l);
        }
        return sheet.then(() => document.fonts.load(face)).catch(() => {});
      }),
  );
}

function draw(slot: HTMLElement, r: Ready, play: boolean) {
  const { look, values } = r;
  renderThumb(slot, look, look.fields, look.variables, { values, play });
}

/** The longest wait for fonts once the hover delay has passed (ms). */
export const FONT_WAIT_MS = 400;
/** Drawing budget per frame while slots wait (ms). */
const FRAME_BUDGET_MS = 8;

export interface CardThumbsOptions {
  /** The output server's base URL (fonts), or null while it isn't running. */
  fontBase: () => string | null;
}

/** Starts the thumbnails for `grid` (the listbox of cards); returns the stop. */
export function startCardThumbs(grid: HTMLElement, opts: CardThumbsOptions): () => void {
  const queue: [HTMLElement, Ready][] = [];
  let frame = 0;
  /** What each slot shows now (`<id>@<rev>`), so a changed template is redrawn. */
  const shown = new WeakMap<HTMLElement, string>();

  const keyOf = (slot: HTMLElement) => `${slot.dataset.thumb}@${slot.dataset.rev ?? ""}`;

  async function drawStatic(slot: HTMLElement) {
    const key = keyOf(slot);
    if (shown.get(slot) === key) return;
    const r = await lookFor(slot.dataset.thumb ?? "", slot.dataset.rev ?? "");
    if (!r || !slot.isConnected || keyOf(slot) !== key) return;
    queue.push([slot, r]);
    shown.set(slot, key);
    pump();
  }

  /** Draws waiting slots, a frame's budget at a time; no frame requested once the queue is empty. */
  function pump() {
    if (frame || queue.length === 0) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      const t0 = performance.now();
      while (queue.length && performance.now() - t0 < FRAME_BUDGET_MS) {
        const [slot, r] = queue.shift()!;
        if (slot.isConnected && playing !== slot) draw(slot, r, false);
      }
      pump();
    });
  }

  const io = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (!e.isIntersecting) continue;
        io.unobserve(e.target);
        void drawStatic(e.target as HTMLElement);
      }
    },
    { root: null, rootMargin: "200px" },
  );
  const observeAll = () => grid.querySelectorAll<HTMLElement>("[data-thumb]").forEach((s) => io.observe(s));
  observeAll();
  // New cards, and cards whose template changed: observed (again).
  const mo = new MutationObserver((recs) => {
    for (const r of recs) {
      if (r.type === "attributes" && r.target instanceof HTMLElement) io.observe(r.target);
      else
        for (const n of r.addedNodes)
          if (n instanceof HTMLElement) (n.matches("[data-thumb]") ? [n] : n.querySelectorAll<HTMLElement>("[data-thumb]")).forEach((s) => io.observe(s));
    }
  });
  mo.observe(grid, { childList: true, subtree: true, attributes: true, attributeFilter: ["data-rev"] });

  // ---- Hover ---------------------------------------------------------------------------------

  let hovered: HTMLElement | null = null;
  let playing: HTMLElement | null = null;
  let cancelDelay: (() => void) | null = null;
  let fontTimer: ReturnType<typeof setTimeout> | undefined;
  /** Bumped on every enter/leave: a late look or font load for an earlier hover does nothing. */
  let gen = 0;

  function leave() {
    gen++;
    cancelDelay?.();
    cancelDelay = null;
    clearTimeout(fontTimer);
    fontTimer = undefined;
    hovered = null;
    const s = playing;
    playing = null;
    if (!s) return;
    // The frozen look is back at once (the look is in memory: it was just played).
    const k = kept.get(s.dataset.thumb ?? "");
    void k?.ready.then((r) => r && s.isConnected && playing !== s && draw(s, r, false));
  }

  function enter(card: HTMLElement) {
    const slot = card.querySelector<HTMLElement>("[data-thumb]");
    hovered = card;
    if (!slot) return;
    const g = ++gen;
    const ready = lookFor(slot.dataset.thumb ?? "", slot.dataset.rev ?? "");
    // Fonts start loading at once, so they are usually in by the time the delay has passed.
    const base = opts.fontBase();
    const fonts = base ? ready.then((r) => r && loadFonts(r, base)) : Promise.resolve();
    cancelDelay = afterHoverDelay(() => {
      cancelDelay = null;
      const capped = new Promise((done) => (fontTimer = setTimeout(done, FONT_WAIT_MS)));
      void Promise.race([fonts, capped])
        .then(() => ready)
        .then((r) => {
          clearTimeout(fontTimer);
          fontTimer = undefined;
          if (g !== gen || !r || !slot.isConnected) return;
          playing = slot;
          draw(slot, r, true);
        });
    });
  }

  const onOver = (e: PointerEvent) => {
    const card = e.target instanceof Element ? e.target.closest<HTMLElement>("[data-template-id]") : null;
    if (card === hovered) return;
    leave();
    if (card) enter(card);
  };
  const onLeave = () => leave();
  grid.addEventListener("pointerover", onOver);
  grid.addEventListener("pointerleave", onLeave);

  return () => {
    leave();
    cancelAnimationFrame(frame);
    frame = 0;
    queue.length = 0;
    io.disconnect();
    mo.disconnect();
    grid.removeEventListener("pointerover", onOver);
    grid.removeEventListener("pointerleave", onLeave);
  };
}
