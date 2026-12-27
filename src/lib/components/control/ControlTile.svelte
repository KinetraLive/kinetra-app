<!--
  ControlTile: one screen in the Control grid, a card (design B). Header: the on-air tally with
  text, the name (the select button; the whole card is its hit area: click / Enter / Space),
  "2 on air", in Studio mode what a take would do and a small TAKE (the studio chunk's
  StudioCard), Clear and pop-out. Under it the live Program of the REAL /screen/<id> (scaled from
  the native size over the checkerboard; a red tally line while anything is on air); in Studio
  mode the screen's Preview beside it (StudioCard; live only on the selected card, a placeholder
  on the others). Selected: --surface-2 and a neutral --selected-line; keyboard focus: the focus
  ring. The buttons sit above the hit area.

  The monitors are as wide as the card allows or as tall as the grid's row leaves (--rowh from
  ControlGrid, less the card's header and labels), whichever binds first, so the strip under the
  grid follows the cards.

  The grid decides whether the iframes exist (`live`, `previewLive`); the tile never creates one
  on its own.

  Props:
    view: LiveScreenView
    url: string | null        screen URL (null while the server isn't running)
    live: boolean             mount the Program iframe
    note: string | null       muted line over the checkerboard when not live
    width: number             Program box width in px (for the scale)
    selected: boolean
    studio?: StudioUi | null  the studio chunk while Studio mode is on (its card parts)
    ctl?: ControlCtl          for the studio parts (take)
    previewLive?: boolean     mount the Preview iframe (Studio mode)
    track: Attachment         observer registration for the Program box (from the grid)
    onselect: () => void
    onclear: () => void
-->
<script lang="ts">
  import { revealOnLoad } from "$lib/components/live/reveal";
  import PopOutButton from "./PopOutButton.svelte";
  import type { Attachment } from "svelte/attachments";
  import Button from "$lib/components/Button.svelte";
  import TallyDot from "$lib/components/TallyDot.svelte";
  import type { LiveScreenView } from "$lib/types";
  import { onAirCount, type ControlCtl } from "./control.svelte";

  type StudioUi = typeof import("./studio/ui.svelte");

  let {
    view,
    url,
    live,
    note,
    width,
    selected,
    studio = null,
    ctl,
    previewLive = false,
    track,
    onselect,
    onclear,
  }: {
    view: LiveScreenView;
    url: string | null;
    live: boolean;
    note: string | null;
    width: number;
    selected: boolean;
    studio?: StudioUi | null;
    ctl?: ControlCtl;
    previewLive?: boolean;
    track: Attachment<HTMLElement>;
    onselect: () => void;
    onclear: () => void;
  } = $props();

  const info = $derived(view.screen);
  const nativeW = $derived(info.width || 1920);
  const nativeH = $derived(info.height || 1080);
  const scale = $derived(width > 0 ? width / nativeW : 0);
  const count = $derived(onAirCount(view));
  const both = $derived(!!(studio && ctl));
</script>

<article
  class="tile vf"
  class:studio={both}
  data-selected={selected ? "" : undefined}
  data-screen={info.id}
  style:--ar={nativeW / nativeH}
>
  <div class="head">
    <TallyDot state={count > 0 ? "program" : "idle"} label={count > 0 ? "On air" : "Off air"} />
    <button type="button" class="pick" aria-pressed={selected} onclick={onselect}>{info.name}</button>
    <span class="count">{count} on air</span>
    <span class="spacer"></span>
    {#if studio && ctl}<studio.StudioCard {ctl} {view} part="head" {selected} />{/if}
    <span class="acts">
      <Button size="sm" disabled={count === 0} onclick={onclear} aria-label="Clear {info.name}">Clear</Button>
      <PopOutButton panel="monitor" screen={info.id} name={info.name} />
    </span>
  </div>
  <div class="tmons">
    {#if studio && ctl}
      <studio.StudioCard {ctl} {view} part="preview" {selected} {url} live={previewLive} {width} />
    {/if}
    <div class="tmon">
      {#if both}<span class="lbl"><TallyDot state={count > 0 ? "program" : "idle"} size={6} />Program</span>{/if}
      <div class="thumb checker" class:air={count > 0} style:aspect-ratio="{nativeW} / {nativeH}" {@attach track}>
        {#if live && url}
          <iframe
            src="{url}?mute=1"
            title="{info.name} preview"
            tabindex="-1"
            sandbox="allow-scripts allow-same-origin"
            {@attach revealOnLoad}
            style:width="{nativeW}px"
            style:height="{nativeH}px"
            style:transform="scale({scale})"
          ></iframe>
        {:else if note}
          <span class="note">{note}</span>
        {/if}
      </div>
    </div>
  </div>
</article>

<style>
  .tile {
    --vf-radius: var(--r-panel);
    /* Room under the header for the monitor labels (Studio mode). */
    --lbl: 0px;
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
    min-width: 0;
    padding: 0 var(--s-3) var(--s-3);
    border-radius: var(--r-panel);
    background: var(--surface-1);
    cursor: pointer;
  }
  .tile.studio {
    --lbl: 20px;
  }
  .tile[data-selected] {
    background: var(--surface-2);
    box-shadow: inset 0 0 0 1px var(--selected-line);
  }
  /* Keyboard focus on the select button draws the tile's focus ring. */
  .tile:has(.pick:focus-visible)::after {
    opacity: 1;
  }
  .pick:focus-visible {
    outline: none;
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-width: 0;
    min-height: 44px;
  }
  .pick {
    min-width: 0;
    overflow: hidden;
    color: var(--text);
    font-weight: 600;
    text-align: left;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* The whole tile is the select button's hit area. */
  .pick::before {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: var(--r-panel);
  }
  .count {
    font-variant-numeric: tabular-nums;
    flex: none;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    white-space: nowrap;
  }
  .spacer {
    flex: 1;
  }
  .acts {
    position: relative;
    z-index: 1;
    display: inline-flex;
    flex: none;
    gap: var(--s-1);
  }
  /* The head's studio parts (TAKE) sit above the hit area too. */
  .head :global(.take) {
    position: relative;
    z-index: 1;
  }
  /* The monitors: each as wide as its share of the card or as tall as the row leaves (× aspect). */
  .tmons {
    --n: 1;
    --mw: calc(var(--rowh, 100vh) * var(--ar));
    display: flex;
    justify-content: center;
    gap: var(--s-2);
    min-width: 0;
  }
  .studio .tmons {
    --n: 2;
    --mw: calc((var(--rowh, 100vh) - var(--lbl)) * var(--ar));
  }
  .tmon {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    max-width: var(--mw);
  }
  .lbl {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 16px;
    color: var(--text-muted);
    font-size: var(--fs-label);
    font-weight: 700;
    letter-spacing: var(--tracking-label);
    text-transform: uppercase;
  }
  .thumb {
    position: relative;
    overflow: hidden;
    border-radius: var(--r-control);
  }
  .thumb::after {
    content: "";
    position: absolute;
    z-index: 1;
    inset: 0;
    border: 1px solid var(--line);
    border-radius: inherit;
    pointer-events: none;
  }
  .thumb.air::after {
    border: 2px solid var(--program-line);
  }
  iframe {
    position: absolute;
    top: 0;
    left: 0;
    border: 0;
    background: transparent;
    /* Match the renderer's scheme, else the transparent output paints white in the dark theme. */
    color-scheme: light;
    transform-origin: 0 0;
    pointer-events: none;
  }
  .note {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
</style>
