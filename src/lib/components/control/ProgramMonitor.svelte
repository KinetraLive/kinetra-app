<!--
  ProgramMonitor: Control's single view with Studio mode off (design B): the selected screen's
  Program alone, as large as the stage allows above the strip (--mon-h from the page × the
  screen's aspect). Header: tally dot, "Program", "2 on air", pop-out. A red tally line around the
  picture while anything is on air. One LivePreview (its visibility rules apply).

  Props:
    view: LiveScreenView   the selected screen
-->
<script lang="ts">
  import LivePreview from "$lib/components/LivePreview.svelte";
  import TallyDot from "$lib/components/TallyDot.svelte";
  import { screenUrl, server } from "$lib/stores/output-server.svelte";
  import type { LiveScreenView } from "$lib/types";
  import PopOutButton from "./PopOutButton.svelte";

  let { view }: { view: LiveScreenView } = $props();

  const onAir = $derived(view.layers.filter((l) => l.onAir).length);
</script>

{#snippet stopped()}Server not running{/snippet}

<section class="pgm" aria-label="Program" style:--ar={view.screen.width / view.screen.height}>
  <header class="mon-h">
    <TallyDot state={onAir > 0 ? "program" : "idle"} />
    <span class="name">Program</span>
    <span class="meta">{onAir} on air</span>
    <span class="spacer"></span>
    <PopOutButton panel="monitor" screen={view.screen.id} name={view.screen.name} />
  </header>
  <div class="mon" class:air={onAir > 0}>
    <LivePreview
      src={screenUrl(server.status, view.screen.id)}
      title="{view.screen.name} preview"
      width={view.screen.width}
      height={view.screen.height}
      children={server.status?.state === "running" ? undefined : stopped}
    />
  </div>
</section>

<style>
  .pgm {
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
    width: min(100%, calc(var(--mon-h, 60vh) * var(--ar)));
    margin: 0 auto;
  }
  .mon-h {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    height: 36px;
    min-width: 0;
  }
  .name {
    flex: none;
    font-family: var(--font-heading);
    font-size: var(--fs-label);
    font-weight: 700;
    letter-spacing: var(--tracking-label);
    text-transform: uppercase;
  }
  .meta {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    white-space: nowrap;
  }
  .spacer {
    flex: 1;
  }
  .mon {
    position: relative;
    overflow: hidden;
    border-radius: var(--r-control);
  }
  .mon::after {
    content: "";
    position: absolute;
    z-index: 1;
    inset: 0;
    border: 1px solid var(--line);
    border-radius: inherit;
    pointer-events: none;
  }
  .mon.air::after {
    border: 2px solid var(--program-line);
  }
</style>
