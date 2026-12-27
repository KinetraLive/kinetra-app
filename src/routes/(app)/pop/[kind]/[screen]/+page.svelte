<!--
  One part of Control in its own window, for one screen (/pop/<part>/<screen>; opened by
  popOutPanel, src-tauri/src/popouts.rs). Its own ControlCtl, pinned to the screen (layout choices
  stay in this window), with Control's keys (layer and cue F-keys, Studio's TAKE) and Studio mode:
    monitor   the screen's Program filling the window (Studio mode: Preview and Program side by
              side), with the on-air tally line; nothing else
    cues      the cue buttons for the screen (Control's cue strip)
    layers    the layers with Take / Clear and their fields, and the bound sources (Control's right
              panel)
    sources   the sources the screen's layers are bound to (Prev / Next, auto-advance)
  A screen the open project doesn't have (another project, or deleted) says so, with Close.
  The header's name is "<screen> · <part>" (popTitle).
-->
<script lang="ts">
  import { untrack, type Component } from "svelte";
  import { page } from "$app/state";
  import { toAppError } from "$lib/api";
  import { closePopout } from "$lib/api/popouts";
  import { provideContext } from "$lib/commands/registry.svelte";
  import Button from "$lib/components/Button.svelte";
  import LivePreview from "$lib/components/LivePreview.svelte";
  import TallyDot from "$lib/components/TallyDot.svelte";
  import ControlLayers from "$lib/components/control/ControlLayers.svelte";
  import CuesStrip from "$lib/components/control/CuesStrip.svelte";
  import { lazy } from "$lib/components/control/LayerRow.svelte";
  import { ControlCtl, onAirCount } from "$lib/components/control/control.svelte";
  import { loadSourcesStrip, type SourcesStripProps } from "$lib/components/control/strips";
  import { cueLabel } from "$lib/components/flows/flows.svelte";
  import { panelTitle, PANEL_NAMES } from "$lib/components/shell/popout";
  import { popTitle } from "$lib/components/shell/pop-title.svelte";
  import { live } from "$lib/stores/live.svelte";
  import { screenUrl, server } from "$lib/stores/output-server.svelte";
  import { toasts } from "$lib/stores/toasts.svelte";
  import type { PopPanel } from "$lib/types";
  import { windowLabel } from "$lib/window-kind";

  const screenId = page.params.screen ?? "";
  const kind: PopPanel = page.params.kind && page.params.kind in PANEL_NAMES ? (page.params.kind as PopPanel) : "monitor";

  const ctl = new ControlCtl({ screen: screenId });
  $effect(() => ctl.connect());
  $effect(() => void ctl.loadDoc(ctl.selectedId));

  const view = $derived(live.screens.get(screenId) ?? null);
  const studio = ctl.studio;

  $effect(() => {
    popTitle.text = view ? panelTitle(kind, view.screen.name) : PANEL_NAMES[kind];
  });
  $effect(() => () => (popTitle.text = null));

  // Studio mode: its chunk and the screen's Preview, only while on (as on the Control page).
  $effect(() => {
    if (studio.on) void studio.loadUi();
  });
  $effect(() => studio.ui?.previews.watch());
  $effect(() => {
    if (studio.on) void studio.ui?.previews.load([screenId]);
  });
  $effect(() => {
    const ui = studio.ui;
    if (studio.on && ui && kind !== "monitor") return ui.registerStudioCommands(ctl);
  });
  // Layer and cue keys work in this window too (the same chunk as Control's).
  $effect(() => {
    if (kind === "monitor") return;
    let off = () => {};
    let alive = true;
    void import("$lib/components/control/commands.svelte").then((m) => {
      if (alive) off = untrack(() => m.watchControlCommands(ctl, cueLabel));
    });
    return () => {
      alive = false;
      off();
    };
  });
  $effect(() => {
    const patch = { screenId: ctl.selectedId, studio: studio.on };
    return untrack(() => provideContext(patch));
  });

  let SourcesStrip = $state.raw<Component<SourcesStripProps> | null>(null);
  $effect(() => {
    if (kind !== "sources" || SourcesStrip) return;
    let alive = true;
    loadSourcesStrip().then(
      (c) => alive && (SourcesStrip = c),
      () => {},
    );
    return () => {
      alive = false;
    };
  });

  const program = $derived(screenUrl(server.status, screenId));
  const running = $derived(server.status?.state === "running");
  const onAir = $derived(view ? onAirCount(view) > 0 : false);

  async function close() {
    try {
      await closePopout(windowLabel());
    } catch (e) {
      toasts.push({ kind: "error", message: toAppError(e).message });
    }
  }
</script>

<svelte:window onkeydown={ctl.keydown} />

{#snippet stopped()}Server not running{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="pop-panel"
  class:monitor={kind === "monitor"}
  role="region"
  aria-label={PANEL_NAMES[kind]}
  oncontextmenu={(e) => lazy.body?.sideMenu(e, ctl)}
  onkeydown={(e) => lazy.body?.sideMenu(e, ctl)}
>
  {#if !view}
    {#if live.loaded}
      <div class="missing">
        <p>This screen isn't in this project.</p>
        <Button size="sm" onclick={() => void close()}>Close</Button>
      </div>
    {/if}
  {:else if kind === "monitor"}
    <div class="stage" class:two={studio.on}>
      {#if studio.on}
        <section class="bus" aria-label="Preview">
          <span class="bus-label"><TallyDot state="preview" />Preview</span>
          <div class="fit">
            <div class="box vf vf-live" data-tally="preview" style:--ar={view.screen.width / view.screen.height}>
              <LivePreview src={program && `${program}/preview`} title="{view.screen.name} Preview" width={view.screen.width} height={view.screen.height} children={running ? undefined : stopped} />
            </div>
          </div>
        </section>
      {/if}
      <section class="bus" aria-label="Program">
        <span class="bus-label"><TallyDot state={onAir ? "program" : "idle"} />{onAir ? "On air" : "Program"}</span>
        <div class="fit">
          <div class="box vf vf-live" data-tally={onAir ? "program" : undefined} style:--ar={view.screen.width / view.screen.height}>
            <LivePreview src={program} title="{view.screen.name} Program" width={view.screen.width} height={view.screen.height} children={running ? undefined : stopped} />
          </div>
        </div>
      </section>
    </div>
  {:else if kind === "layers"}
    <ControlLayers {ctl} {view} />
  {:else if kind === "cues"}
    <CuesStrip {ctl} />
  {:else if ctl.screenSources.length === 0}
    <p class="none">No sources are linked to this screen.</p>
  {:else if SourcesStrip}
    <SourcesStrip
      sources={ctl.screenSources}
      onstep={ctl.step}
      onjump={(id, index) => ctl.stepTo(id, { to: "index", index })}
      autoOf={(s) => ctl.autoOf(s)}
      onauto={ctl.setAutoOn}
      onautosettings={ctl.setAutoSettings}
      onapi={ctl.putSource}
    />
  {/if}
</div>

{#if ctl.flowEditor.component && ctl.flowEditor.target}
  {@const Editor = ctl.flowEditor.component}
  {#key ctl.flowEditor.target}
    <Editor target={ctl.flowEditor.target} {ctl} onclose={ctl.flowEditor.close} />
  {/key}
{/if}

<style>
  .pop-panel {
    display: flex;
    flex-direction: column;
    min-height: calc(100dvh - var(--topbar-h));
  }
  .pop-panel.monitor {
    height: calc(100dvh - var(--topbar-h));
  }
  .stage {
    display: grid;
    flex: 1;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--s-3);
    min-height: 0;
    padding: var(--vf-room, var(--s-2));
  }
  .stage.two {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .bus {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  /* The picture fits the window both ways, letterboxed (the tally line on its box). */
  .fit {
    container-type: size;
    display: grid;
    flex: 1;
    place-items: center;
    min-height: 0;
  }
  .box {
    width: min(100cqw, calc(100cqh * var(--ar)));
  }
  .bus-label {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    padding: var(--s-1) 0;
    font-size: var(--fs-sm);
    font-weight: 600;
  }
  .missing,
  .none {
    display: grid;
    flex: 1;
    place-content: center;
    justify-items: center;
    gap: var(--s-3);
    margin: 0;
    color: var(--text-muted);
  }
</style>
