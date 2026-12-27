<!--
  The top bar's on-air chip (a lazy chunk of the top bar): what is on air in Program, on every app
  page.
    something on air   a red chip "ON AIR · 2 layers" (--tally-program fill, --tally-ink text)
    nothing on air     neutral text "Nothing on air"
    not loaded yet     nothing (no flash of "Nothing on air")
  A link to Control. Reads the live mirror (`live`, watched while mounted): no polling, and no work
  at rest. The hidden test screen doesn't count. In Studio mode this is Program, never Preview.
  The first slot of the planned status bar (docs/UI_DIRECTION.md 4.3).
-->
<script lang="ts" module>
  import type { LiveScreenView } from "$lib/types";
  import { TEST_SCREEN_ID } from "$lib/types";

  /** Layers on air in Program, and on how many screens (the hidden test screen left out). */
  export function onAirTotals(screens: readonly LiveScreenView[]): { layers: number; screens: number } {
    let layers = 0;
    let on = 0;
    for (const s of screens) {
      if (s.screen.id === TEST_SCREEN_ID) continue;
      let n = 0;
      for (const l of s.layers) if (l.onAir) n++;
      layers += n;
      if (n > 0) on++;
    }
    return { layers, screens: on };
  }
</script>

<script lang="ts">
  import { live } from "$lib/stores/live.svelte";

  $effect(() => live.watch());

  const totals = $derived(onAirTotals(live.list));
  const label = $derived(
    totals.layers === 0
      ? "Nothing on air. Open Control"
      : `On air: ${totals.layers} ${totals.layers === 1 ? "layer" : "layers"} on ${totals.screens} ${totals.screens === 1 ? "screen" : "screens"}. Open Control`,
  );
</script>

{#if live.loaded}
  <a class="onair vf" class:live={totals.layers > 0} href="/control" aria-label={label} title={label}>
    {#if totals.layers > 0}
      <span class="word">ON AIR</span> · <span class="tnum"
        >{totals.layers} {totals.layers === 1 ? "layer" : "layers"}</span
      >
    {:else}
      Nothing on air
    {/if}
  </a>
{/if}

<style>
  .onair {
    --vf-radius: var(--r-control);
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--s-1);
    height: var(--control-h);
    padding: 0 var(--s-3);
    border-radius: var(--r-control);
    background: var(--surface-1);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-decoration: none;
    white-space: nowrap;
  }
  .onair:hover {
    color: var(--text);
  }
  /* On air: the tally colour as a fill (status, never a button): --tally-ink on --tally-program is
     5.7:1, and the fill stands out from the top bar on the canvas (5.9:1 dark, 4.3:1 light). */
  .live {
    background: var(--tally-program);
    color: var(--tally-ink);
    font-weight: 600;
  }
  .live:hover {
    color: var(--tally-ink);
  }
  .word {
    letter-spacing: var(--tracking-label);
  }
</style>
