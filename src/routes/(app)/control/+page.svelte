<!--
  Control: the operator view. Full width, pro-tool density.
    toolbar   view, columns, screens shown, live edit, Automation, Clear screen + its menu (Clear every screen, Clear all) (ControlToolbar)
    outputs   display outputs showing and their warnings (a lazy chunk, only while outputs exist)
    main      grid view: live tiles of the visible screens (≤ 6 iframes, the selected one first);
              single view: the selected screen's Program alone (ProgramMonitor; the screen tabs
              are in the toolbar)
  Design B: the toolbar, the stage and the side panel are cards on the canvas, --card-gap apart.
    strip     under the stage / the grid (ControlStrip): CUES aimed at the selected screen (Run /
              Stop, hotkeys; "Show all cues" for the whole project) and its sources card (rows,
              Prev / Next, auto-advance). As tall as its content (one line without cues), up to
              40 % of the column, then its lists scroll; the stage or the screen cards take the
              rest and scale their monitors to it. The divider above it (StripDivider) sets a
              height instead (double-click: fit again), and the Cues header collapses it to its
              headers; both are this computer's (prefs.controlStrip). The stage keeps ≥ 240 px.
    right     the selected screen, in operator terms: LAYERS (TAKE / CLEAR, fields, timers, hotkeys);
              AUTOMATION (a lazy chunk: one row
              per installed recipe of this screen with its operator panel and rules, the screen's
              other rules, and the recipes that need attention); "Manage in Flows →" at the bottom

  Hotkeys (this page only): F1–F12 (+Shift) toggle the mapped layer or run the mapped cue (again =
  restart, or ignored, per flow), Shift+Escape is Clear all; layer and cue keys are ignored while typing
  and on repeat. They are commands registered while the page is mounted (control/commands.svelte.ts:
  "live.toggle:<screen>/<layer>", "cue.go:<flow>", "live.panic", key scope "control"), run by the
  shell's keydown through the binding table. The page provides the command context's screen and
  Studio mode. All state and actions live in ControlCtl. The linear flow editor and the
  auto-advance settings popover are lazy chunks.

  Studio mode (Preview / Program, ControlCtl.studio): the single view becomes the studio stage (a
  lazy chunk: Preview and Program sized to the stage with TAKE / transition / CUT / T-bar between
  them; the side panel narrows to make room); layer rows cue layers into Preview; grid cards show the Preview
  beside the Program (live on the selected card) and a small TAKE while there is something to take; Ctrl+Enter takes the selected screen's Preview; turning it off with a pending Preview asks Take / Keep / Discard (a
  lazy dialog).

  The right panel is resizable: a divider between stage and panel (PanelDivider: drag, or ← / →,
  Home / End), 280–640 px, saved per project (`control.panelWidth`) on release; while dragging only
  the `--panel-w` custom property changes, once per frame. Below 900 px the layout stacks and the
  divider goes away.

  Performance: hidden screens render nothing (no iframe); grid iframes follow LiveThumbs; the
  single view has exactly one preview (two in Studio mode: Preview and Program); nothing runs at
  rest (edits debounce only while typing).
-->
<script lang="ts" module>
  /** The outputs strip (a lazy chunk), kept once loaded: a return visit draws it in the first
   *  frame instead of pushing the page down a moment later. */
  const outputsStrip = $state<{ C: typeof import("$lib/components/control/OutputsStrip.svelte").default | null }>({ C: null });
  /** The outdated-browser notice (a lazy chunk), kept once loaded. */
  const outdatedNotice = $state<{ C: typeof import("$lib/components/output-server/OutdatedBrowsers.svelte").default | null }>({ C: null });
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import Monitor from "lucide-svelte/icons/monitor";
  import Plus from "lucide-svelte/icons/plus";
  import Button from "$lib/components/Button.svelte";
  import ControlGrid from "$lib/components/control/ControlGrid.svelte";
  import ControlLayers from "$lib/components/control/ControlLayers.svelte";
  import ControlToolbar from "$lib/components/control/ControlToolbar.svelte";
  import ControlStrip from "$lib/components/control/ControlStrip.svelte";
  import { lazy } from "$lib/components/control/LayerRow.svelte";
  import LazyStrip from "$lib/components/control/LazyStrip.svelte";
  import ProgramMonitor from "$lib/components/control/ProgramMonitor.svelte";
  import { ControlCtl } from "$lib/components/control/control.svelte";
  import { loadAutomation } from "$lib/components/control/strips";
  import { cueLabel } from "$lib/components/flows/flows.svelte";
  import { NewScreenLauncher } from "$lib/components/screens/new/launcher.svelte";
  /** The empty states (no screens, every screen hidden): a lazy chunk, rarely shown. */
  const loadEmpty = () => import("$lib/components/EmptyState.svelte");
  import { provideContext, registerCommands } from "$lib/commands/registry.svelte";
  import { live } from "$lib/stores/live.svelte";
  import { prefs } from "$lib/stores/prefs.svelte";
  import { outdatedOf } from "$lib/components/output-server/outdated";
  import { server } from "$lib/stores/output-server.svelte";

  // The panel divider is its own chunk (requested at once; a plain line shows until it arrives).
  const dividerChunk = import("$lib/components/control/PanelDivider.svelte");
  // So is the strip's divider (a plain gap until it arrives).
  const stripDividerChunk = import("$lib/components/control/StripDivider.svelte");

  const ctl = new ControlCtl();
  const newScreen = new NewScreenLauncher();

  $effect(() => ctl.connect());
  $effect(() => void ctl.loadDoc(ctl.selectedId));

  const sel = $derived(ctl.selected);

  let body: HTMLDivElement | undefined = $state();
  let side: HTMLElement | undefined = $state();
  const panelWidth = $derived(ctl.ui.panelWidth ?? null);

  /** Saves a dragged width; afterwards the stored one (or the default) shows, even on failure. */
  async function commitPanel(w: number) {
    await ctl.setPanelWidth(w);
    const saved = ctl.ui.panelWidth;
    if (saved) body?.style.setProperty("--panel-w", `${saved}px`);
    else body?.style.removeProperty("--panel-w");
  }
  const studio = ctl.studio;

  // The strip under the stage: its height and collapse, this computer's (prefs.controlStrip).
  let column: HTMLDivElement | undefined = $state();
  let stripEl: HTMLElement | undefined = $state();
  const strip = $derived(prefs.value?.controlStrip ?? {});
  const stripHeight = $derived(strip.height ?? null);
  const folded = $derived(!!strip.collapsed);

  async function saveStrip(next: { height?: number; collapsed?: boolean }) {
    const p = prefs.value;
    if (!p) return;
    const controlStrip = { ...(next.height !== undefined && { height: next.height }), ...(next.collapsed && { collapsed: true }) };
    try {
      await prefs.update({ ...p, controlStrip: Object.keys(controlStrip).length ? controlStrip : undefined });
    } catch {
      // The store rolled back and said so; the stored height shows again.
    }
    const saved = prefs.value?.controlStrip?.height;
    if (saved) column?.style.setProperty("--strip-h", `${saved}px`);
    else column?.style.removeProperty("--strip-h");
  }
  const commitStrip = (height: number | null) => void saveStrip(height === null ? {} : { height });
  const foldStrip = (collapsed: boolean) =>
    void saveStrip({ ...(stripHeight !== null && { height: stripHeight }), collapsed });

  // The outputs strip's chunk, requested once this machine has outputs.
  $effect(() => {
    if (!prefs.value?.outputs?.length || outputsStrip.C) return;
    void import("$lib/components/control/OutputsStrip.svelte").then(
      (m) => (outputsStrip.C = m.default),
      () => {},
    );
  });

  // Browser sources on an outdated browser: the notice's chunk, only once one connects.
  const outdated = $derived(outdatedOf(server.status));
  $effect(() => {
    if (!outdated.length || outdatedNotice.C) return;
    void import("$lib/components/output-server/OutdatedBrowsers.svelte").then(
      (m) => (outdatedNotice.C = m.default),
      () => {},
    );
  });
  const screenName = (id: string) => ctl.screens.find((s) => s.screen.id === id)?.screen.name ?? null;

  // Studio mode: its chunk (stage, palette commands) and the screens' Previews, only while on.
  $effect(() => {
    if (studio.on) void studio.loadUi();
  });
  $effect(() => studio.ui?.previews.watch());
  $effect(() => {
    if (studio.on) void studio.ui?.previews.load(ctl.screens.map((s) => s.screen.id));
  });
  $effect(() => {
    const title = studio.on ? "Studio mode off" : "Studio mode on";
    return untrack(() =>
      registerCommands([{ id: "studio.toggle", title, section: "settings", keyScope: "control", run: studio.toggle }]),
    );
  });
  // The hotkey commands are a chunk of their own, requested at once (keys work once it is in).
  $effect(() => {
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
  $effect(() => {
    const ui = studio.ui;
    if (studio.on && ui) return ui.registerStudioCommands(ctl);
  });
</script>

{#snippet stripDivider()}
  {#if folded}
    <div class="sgap"></div>
  {:else}
    {#await stripDividerChunk}
      <div class="sgap"></div>
    {:then { default: StripDivider }}
      <StripDivider target={column} strip={stripEl} height={stripHeight} oncommit={commitStrip} />
    {/await}
  {/if}
{/snippet}

<svelte:head><title>Control · Kinetra</title></svelte:head>
<svelte:window onkeydown={ctl.keydown} />


<div class="control">
  <ControlToolbar {ctl} />
  {#if prefs.value?.outputs?.length}
    {#if outputsStrip.C}<outputsStrip.C {ctl} />{/if}
  {/if}
  {#if outdated.length && outdatedNotice.C}<outdatedNotice.C list={outdated} nameOf={screenName} />{/if}

  {#if live.loaded && ctl.screens.length === 0}
    <div class="center">
      {#await loadEmpty() then { default: EmptyState }}
      <EmptyState
        title="Create your first screen"
        description="One browser source in OBS or vMix."
      >
        {#snippet icon()}<Monitor size={20} />{/snippet}
        {#snippet actions()}
          <Button variant="primary" onclick={newScreen.show}>
            {#snippet icon()}<Plus size={14} />{/snippet}
            New screen
          </Button>
        {/snippet}
      </EmptyState>
      {/await}
    </div>
  {:else if live.loaded && ctl.visible.length === 0}
    <div class="center">
      {#await loadEmpty() then { default: EmptyState }}
      <EmptyState title="Every screen is hidden" description="Hidden screens stay on air.">
        {#snippet icon()}<Monitor size={20} />{/snippet}
        {#snippet actions()}
          <Button variant="primary" onclick={ctl.showAll}>Show screens</Button>
        {/snippet}
      </EmptyState>
      {/await}
    </div>
  {:else if ctl.visible.length > 0}
    <div
      class="body"
      class:studio={studio.on && ctl.ui.view === "single"}
      bind:this={body}
      style:--panel-w={panelWidth ? `${panelWidth}px` : undefined}
    >
      {#if ctl.ui.view === "grid"}
        <div
          class="main grid"
          class:folded
          bind:this={column}
          style:--strip-h={stripHeight ? `${stripHeight}px` : undefined}
        >
          <div class="tiles scroll">
          <ControlGrid
            screens={ctl.visible}
            columns={ctl.ui.gridColumns}
            selectedId={ctl.selectedId}
            status={server.status}
            studio={studio.on ? studio.ui : null}
            {ctl}
            onselect={ctl.select}
            onclear={ctl.clearScreen}
          />
          </div>
          {@render stripDivider()}
          <ControlStrip {ctl} collapsed={folded} oncollapse={foldStrip} bind:el={stripEl} />
        </div>
      {:else}
        <div
          class="main single"
          class:studio={studio.on}
          class:folded
          bind:this={column}
          style:--strip-h={stripHeight ? `${stripHeight}px` : undefined}
        >
          <div class="stage scroll">
            {#if sel && studio.on}
              {#if studio.ui}<studio.ui.StudioStage {ctl} view={sel} />{/if}
            {:else if sel}
              <ProgramMonitor view={sel} />
            {/if}
          </div>
          {@render stripDivider()}
          <ControlStrip {ctl} collapsed={folded} oncollapse={foldStrip} bind:el={stripEl} />
        </div>
      {/if}
      {#await dividerChunk}
        <div class="line"></div>
      {:then { default: PanelDivider }}
        <PanelDivider target={body} panel={side} width={panelWidth} controls="control-side" oncommit={(w) => void commitPanel(w)} />
      {/await}
      <!-- Right-click / Shift+F10 on a layer row or cue: its context menu (Assign MIDI…, lazy). -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <aside
        class="side scroll"
        id="control-side"
        aria-label="Selected screen"
        bind:this={side}
        oncontextmenu={(e) => lazy.body?.sideMenu(e, ctl)}
        onkeydown={(e) => lazy.body?.sideMenu(e, ctl)}
      >
        {#if sel}<ControlLayers {ctl} view={sel} />{/if}
        <LazyStrip label="Automation" load={loadAutomation} {ctl} />
        <a class="manage advanced-only" href="/flows">Manage in Flows →</a>
      </aside>
    </div>
  {/if}
</div>

{#if newScreen.component}
  {@const NewScreen = newScreen.component}
  <NewScreen open={newScreen.open} onclose={newScreen.close} names={ctl.screens.map((s) => s.screen.name)} />
{/if}

{#if studio.asking && studio.ui}
  <studio.ui.StudioExit screens={studio.asking} onchoose={studio.exit} />
{/if}

{#if ctl.flowEditor.component && ctl.flowEditor.target}
  {@const Editor = ctl.flowEditor.component}
  {#key ctl.flowEditor.target}
    <Editor target={ctl.flowEditor.target} {ctl} onclose={ctl.flowEditor.close} />
  {/key}
{/if}

<style>
  .control {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: var(--card-gap);
    height: calc(100dvh - var(--topbar-h));
    min-width: 0;
    padding: 0 var(--s-4) var(--s-4) 0;
  }
  .center {
    display: grid;
    flex: 1;
    place-items: center;
    padding: var(--s-6);
  }
  .body {
    display: grid;
    flex: 1;
    /* The panel: dragged (--panel-w, always leaving the stage 320px) or the default. */
    grid-template-columns: minmax(0, 1fr) var(--card-gap) var(--panel-w-or, minmax(20rem, 28rem));
    grid-template-rows: minmax(0, 1fr);
    min-height: 0;
  }
  .body[style*="--panel-w"] {
    --panel-w-or: min(var(--panel-w), calc(100cqw - 320px - var(--card-gap) - var(--s-4)));
  }
  .scroll {
    min-height: 0;
    overflow: auto;
  }
  /* The grid's tiles are cards of their own, on the canvas. */
  .main {
    min-width: 0;
  }
  /* The strip under the stage (or the grid) is as tall as its content, up to 40 % of the column
     (or the dragged --strip-h, always leaving the stage 240 px; collapsed: its headers); the
     stage or the tiles take the rest. The divider (or a plain gap) sits between them. */
  .single,
  .grid {
    /* The monitors' picture height: the stage's content box (a size container) less a monitor's
       header and its gap (ProgramMonitor, StudioStage). Resolved where it's used. */
    --mon-h: max(120px, calc(100cqh - 44px));
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .single > .stage,
  .grid > .tiles {
    flex: 1 1 0;
    min-height: 0;
    /* ControlGrid's --rowh and the monitors' --mon-h size to this box. */
    container-type: size;
  }
  .single > :global(.cstrip),
  .grid > :global(.cstrip) {
    flex: none;
    max-height: 40%;
  }
  .main[style*="--strip-h"] > :global(.cstrip) {
    height: clamp(48px, var(--strip-h), calc(100% - 240px - var(--card-gap)));
    max-height: none;
  }
  .main.folded > :global(.cstrip) {
    height: auto;
    max-height: none;
  }
  .sgap {
    flex: none;
    height: var(--card-gap);
  }
  .body.studio {
    grid-template-columns: minmax(0, 1fr) var(--card-gap) var(--panel-w-or, minmax(20rem, 24rem));
  }
  .stage,
  .side {
    min-width: 0;
    border-radius: var(--r-panel);
    background: var(--surface-1);
  }
  .stage {
    padding: var(--s-4);
  }
  .manage {
    display: block;
    padding: var(--s-2) var(--s-4) var(--s-4);
    color: var(--accent-text);
    font-size: var(--fs-sm);
  }
  @container (max-width: 900px) {
    .control {
      height: auto;
    }
    .body,
    .body.studio {
      grid-template-columns: minmax(0, 1fr);
    }
    .body {
      gap: var(--card-gap);
    }
    .body > :global(.divider),
    .line {
      display: none;
    }
    /* Stacked, the page scrolls: the cards and monitors size to the window instead, and the
       strip to its content (no divider). */
    .single,
    .grid {
      --mon-h: max(120px, calc(100dvh - var(--topbar-h) - 312px));
      gap: var(--card-gap);
    }
    .single > .stage,
    .grid > .tiles {
      flex: none;
      container-type: normal;
    }
    .main > :global(.sdivider),
    .sgap {
      display: none;
    }
    .main[style*="--strip-h"] > :global(.cstrip) {
      height: auto;
    }
  }
</style>
