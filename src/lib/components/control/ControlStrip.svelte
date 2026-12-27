<!--
  ControlStrip: the strip under Control's stage (single view) or its screen cards (grid view), in
  design B: the Cues card and, when the selected screen's layers are bound to sources, the sources
  card (a lazy chunk, loaded the first time a selected screen has bound sources) beside it. It is
  as tall as its content, up to 40 % of the column (the page's rules), or the height dragged on
  the divider above it; the cards' lists scroll inside. Collapsed, only the headers show (the
  toggle is in the Cues header). Height and collapse are this computer's (prefs.controlStrip).

  Right-click (or Shift+F10 / the menu key) on a cue opens its context menu (Assign MIDI…, Set
  hotkey; through LayerBody's chunk, as in the side panel).

  Props:
    ctl: ControlCtl
    collapsed: boolean
    oncollapse: (collapsed: boolean) => void
    el: HTMLElement | undefined   (bindable) the strip, for the divider
-->
<script lang="ts">
  import type { Component } from "svelte";
  import type { ControlCtl } from "./control.svelte";
  import CuesStrip from "./CuesStrip.svelte";
  import { lazy } from "./LayerRow.svelte";
  import PopOutButton from "./PopOutButton.svelte";
  import { loadSourcesStrip, type SourcesStripProps } from "./strips";

  let {
    ctl,
    collapsed = false,
    oncollapse,
    el = $bindable(),
  }: {
    ctl: ControlCtl;
    collapsed?: boolean;
    oncollapse?: (collapsed: boolean) => void;
    el?: HTMLElement | undefined;
  } = $props();

  const bound = $derived(ctl.screenSources.length > 0);
  let SourcesStrip = $state.raw<Component<SourcesStripProps> | null>(null);
  $effect(() => {
    if (!bound || SourcesStrip) return;
    let alive = true;
    loadSourcesStrip().then(
      (c) => alive && (SourcesStrip = c),
      () => {},
    );
    return () => {
      alive = false;
    };
  });
  const sel = $derived(ctl.selected);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={el}
  class="cstrip"
  class:two={bound && SourcesStrip}
  class:collapsed
  oncontextmenu={(e) => lazy.body?.sideMenu(e, ctl)}
  onkeydown={(e) => lazy.body?.sideMenu(e, ctl)}
>
  <CuesStrip {ctl} {collapsed} {oncollapse} both={!!(bound && SourcesStrip)} />
  {#if bound && SourcesStrip}
    <SourcesStrip
      sources={ctl.screenSources}
      onstep={ctl.step}
      onjump={(id, index) => ctl.stepTo(id, { to: "index", index })}
      autoOf={(s) => ctl.autoOf(s)}
      onauto={ctl.setAutoOn}
      onautosettings={ctl.setAutoSettings}
      onapi={ctl.putSource}
      {collapsed}
    >
      {#snippet actions()}{#if sel}<PopOutButton panel="sources" screen={sel.screen.id} name={sel.screen.name} />{/if}{/snippet}
    </SourcesStrip>
  {/if}
</div>

<style>
  /* A flex row: as tall as the taller card, clamped by the page's max-height, and the cards
     stretch to it (their lists scroll). */
  .cstrip {
    display: flex;
    gap: var(--card-gap);
    min-width: 0;
    min-height: 0;
  }
  .cstrip > :global(.card) {
    flex: 1 1 0;
  }
  .cstrip.two > :global(.card:first-child) {
    flex-grow: 1.2;
  }
  /* Cues without cues is one line beside the sources card, not a tall empty card. */
  .cstrip.two > :global(.card.slim) {
    flex: none;
    align-self: flex-start;
  }
  @container (max-width: 700px) {
    .cstrip.two {
      flex-direction: column;
    }
    .cstrip.two > :global(.card.slim) {
      align-self: stretch;
    }
  }
</style>
