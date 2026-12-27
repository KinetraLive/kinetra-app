<!--
  ControlLayers: the right panel for the selected screen (design B). Header: the screen name with
  "2 on air" (Studio: "· 1 cued"), Layout, pop-out. One LayerRow per layer front first (the reverse
  of the doc order), one line each. The selected layer (one per screen, ctl.expanded) shows its
  fields under the list: LayerBody (fields, variant, hotkey), as it is in Preview in Studio mode,
  with Studio's on-air strip while it is on air. Without layers: "Open layout editor". The
  Automation strip sits under this panel; cues and sources are in the strip under the stage
  (ControlStrip).

  Props:
    ctl: ControlCtl
    view: LiveScreenView   the selected screen
-->
<script lang="ts">
  import PencilRuler from "lucide-svelte/icons/pencil-ruler";
  import Button from "$lib/components/Button.svelte";
  import type { LiveScreenView } from "$lib/types";
  import { onAirCount, type ControlCtl } from "./control.svelte";
  import { hotkeyKey } from "./hotkeys";
  import LayerRow, { lazy } from "./LayerRow.svelte";
  import PopOutButton from "./PopOutButton.svelte";

  let { ctl, view }: { ctl: ControlCtl; view: LiveScreenView } = $props();

  const uid = $props.id();
  const id = $derived(view.screen.id);
  const rows = $derived([...view.layers].reverse());
  const count = $derived(onAirCount(view));
  /** Layers cued in or out in Preview (Studio mode), for the header's "· 1 cued". */
  const cued = $derived(ctl.studio.on ? (ctl.studio.ui?.previews.views.get(id)?.cues.filter((c) => c.visible !== null).length ?? 0) : 0);
  /** The selected layer (one per screen; ctl.expanded), whose fields show under the list. */
  const sel = $derived(rows.find((l) => ctl.expanded.has(hotkeyKey(id, l.id))) ?? null);
  /** The selected layer as the fields show it: in Studio mode, as it is in Preview. */
  const edited = $derived(sel && (ctl.studio.ui?.previews.views.get(id)?.layers.find((l) => l.id === sel.id) ?? sel));

  // While a layer here has several variants: "Switch <layer> to <variant>" in the palette (through
  // the rows' lazy chunk).
  const variants = $derived(rows.some((l) => (ctl.templateOf(l.id)?.variantCount ?? 0) > 1));
  $effect(() => {
    const body = lazy.body;
    if (variants && body) return body.registerVariantCommands(ctl, id);
  });
  // MIDI mappings (the rows' and cues' MIDI chips) while Control is open (lazy).
  $effect(() => lazy.body?.watchControls());

</script>

<section class="panel" aria-labelledby="{uid}-title">
  <header class="head">
    <div class="titles">
      <h2 class="title" id="{uid}-title">{view.screen.name}</h2>
      <span class="count">{count} on air{#if cued > 0} · {cued} cued{/if}</span>
    </div>
    <span class="spacer"></span>
    <Button size="sm" variant="ghost" href="/screens/{id}" aria-label="Open layout editor for {view.screen.name}">
      {#snippet icon()}<PencilRuler size={14} />{/snippet}
      Layout
    </Button>
    <PopOutButton panel="layers" screen={id} name={view.screen.name} />
  </header>

  {#if rows.length === 0}
    <div class="empty">
      <p>No layers on this screen yet.</p>
      <Button size="sm" variant="primary" href="/screens/{id}">
        {#snippet icon()}<PencilRuler size={14} />{/snippet}
        Open layout editor
      </Button>
    </div>
  {:else}
    <span class="section-label sub">Layers</span>
    <ul class="rows" aria-label="Layers of {view.screen.name}, front to back">
      {#each rows as layer (layer.id)}
        <LayerRow {ctl} screenId={id} {layer} controls="{uid}-fields" />
      {/each}
    </ul>
    {#if sel && edited}
      <div class="fields" data-fields={sel.id}>
        <span class="section-label sub">{sel.name}</span>
        {#if ctl.studio.on && ctl.studio.ui && sel.onAir}
          <ctl.studio.ui.StudioRow {ctl} screenId={id} layer={sel} part="onair" />
        {/if}
        {#if lazy.body}
          <lazy.body.default {ctl} screenId={id} layer={edited} id="{uid}-fields" />
        {/if}
      </div>
    {/if}
  {/if}

</section>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-height: calc(var(--row-h) + var(--s-2));
    padding: var(--s-1) var(--s-2) var(--s-1) var(--s-3);
    border-bottom: 1px solid var(--line);
  }
  .titles {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .title {
    min-width: 0;
    margin: 0;
    overflow: hidden;
    font-size: var(--fs-md);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    font-variant-numeric: tabular-nums;
    flex: none;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
  .spacer {
    flex: 1;
  }
  .sub {
    display: block;
    padding: var(--s-3) var(--s-3) 0;
  }
  .fields {
    border-top: 1px solid var(--line);
  }
  .rows {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: var(--s-2);
    list-style: none;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--s-2);
    padding: var(--s-4) var(--s-3);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .empty p {
    margin: 0;
  }
</style>
