<!--
  ControlToolbar: the Control page's bar (design B: a card on the canvas).
    View Single | Grid · in the single view the screen tabs (ScreenTabs) · Show or hide screens (an
    icon menu) · More (Live edit On take / Immediate outside Studio mode, Columns in the grid view)
    · Studio mode (a switch; its settings button comes with the studio chunk) · Automation (a
    switch, on = running; while off, an amber pill) · Clear screen (the selected screen, animated) + its menu:
    "Clear every screen" (animated) and, last, "Clear all" (was PANIC: every screen off air at once,
    no animation, no confirm; destructive, with its key, Shift+Esc unless rebound, which works from
    anywhere in Control).
  Every choice is written to the project's ui-state through the controller.

  One line, always: Clear screen never wraps. The screen tabs give up their width first (they scroll);
  when the rest still doesn't fit the bar collapses step by step: (1) "Clear screen" reads "Clear",
  (2) View moves into the More menu. The fit is measured only when the bar's width or what it
  holds changes (one ResizeObserver; layout reads then, never at rest).

  Props:
    ctl: ControlCtl
-->
<script lang="ts">
  import Eraser from "lucide-svelte/icons/eraser";
  import EyeOff from "lucide-svelte/icons/eye-off";
  import Button from "$lib/components/Button.svelte";
  import type { ControlView, LiveEdit } from "$lib/types";
  import { GRID_COLUMNS, onAirCount, type ControlCtl } from "./control.svelte";
  import { PANIC_KEYS } from "./hotkeys";
  import { keysFor } from "$lib/commands/bindings.svelte";
  import { shortKeys } from "$lib/commands/keys";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import Segmented from "./Segmented.svelte";
  import ScreenTabs from "./ScreenTabs.svelte";
  import Ellipsis from "lucide-svelte/icons/ellipsis";
  import { tick } from "svelte";

  let { ctl }: { ctl: ControlCtl } = $props();

  /** How far the bar has collapsed (see the header): 0 = everything shows. */
  let level = $state(0);
  const MAX_LEVEL = 2;
  let bar: HTMLDivElement | undefined = $state();
  let fitting = false;
  /** A fit was asked for while one ran: run again when it ends. */
  let again = false;
  /** Finds the smallest collapse level at which the bar fits on one line. */
  async function fit() {
    if (!bar) return;
    if (fitting) {
      again = true;
      return;
    }
    fitting = true;
    try {
      do {
        again = false;
        for (let l = 0; l <= MAX_LEVEL; l++) {
          level = l;
          await tick();
          if (!bar || bar.scrollWidth <= bar.clientWidth) break;
        }
      } while (again);
      fittedWidth = bar?.clientWidth ?? 0;
      observe();
    } finally {
      fitting = false;
    }
  }
  /** The bar's width at the last fit: wider again lets collapsed controls come back. */
  let fittedWidth = 0;
  let ro: ResizeObserver | undefined;
  $effect(() => {
    if (!bar) return;
    let frame = 0;
    // The bar and its controls: a control growing (a key label, the studio menu, fonts) re-fits
    // when the bar then overflows; the bar growing re-fits so collapsed controls can come back.
    // Collapsing only shrinks the controls, so a fit never triggers another.
    ro = new ResizeObserver(() => {
      if (!bar) return;
      if (bar.scrollWidth <= bar.clientWidth && bar.clientWidth <= fittedWidth + 1) return;
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => void fit());
    });
    observe();
    return () => {
      ro?.disconnect();
      ro = undefined;
      cancelAnimationFrame(frame);
    };
  });
  function observe() {
    if (!bar || !ro) return;
    ro.observe(bar);
    for (const c of bar.children) ro.observe(c);
  }
  // What the bar holds changes its width too (and so do the web fonts, once they are in).
  $effect(() => {
    void [ctl.ui.view, ctl.studio.on, ctl.studio.ui, ctl.ui.automationOff, ctl.screens.length];
    void fit();
  });
  $effect(() => {
    let alive = true;
    void document.fonts?.ready.then(() => {
      if (alive) void fit();
    });
    return () => {
      alive = false;
    };
  });


  const uid = $props.id();
  /** PANIC's key (Shift+Escape unless rebound in Keyboard shortcuts), known before the commands
   *  chunk registers it, so PANIC is drawn at its final width from the first frame. */
  const panicKey = $derived(keysFor("live.panic", PANIC_KEYS)[0] ?? null);

  const VIEWS: { value: ControlView; label: string }[] = [
    { value: "single", label: "Single" },
    { value: "grid", label: "Grid" },
  ];
  const EDITS: { value: LiveEdit; label: string }[] = [
    { value: "onTake", label: "On take" },
    { value: "immediate", label: "Immediate" },
  ];

  const hiddenCount = $derived(ctl.screens.filter((s) => ctl.hidden.has(s.screen.id)).length);
  const screenItems = $derived<MenuItem[]>([
    ...ctl.screens.map((s) => ({
      id: s.screen.id,
      label: s.screen.name,
      checked: !ctl.hidden.has(s.screen.id),
      meta: `${s.screen.width}×${s.screen.height}`,
      metaMono: true,
      onselect: () => ctl.setHidden(s.screen.id, !ctl.hidden.has(s.screen.id)),
    })),
    ...(hiddenCount > 0 ? [{ id: "__all", label: "Show all screens", onselect: ctl.showAll }] : []),
  ]);
  const anyOnAir = $derived(ctl.screens.some((s) => onAirCount(s) > 0));
  const clearItems = $derived<MenuItem[]>([
    { id: "every", label: "Clear every screen", disabled: !anyOnAir, onselect: ctl.clearEvery },
    // Always enabled: an emergency control is there to press, whatever Control thinks is on air.
    {
      id: "all",
      label: "Clear all",
      meta: panicKey ? shortKeys(panicKey) : undefined,
      metaMono: true,
      danger: true,
      onselect: ctl.panic,
    },
  ]);
  const sel = $derived(ctl.selected);
  const studio = $derived(ctl.studio);

  /** Live edit (outside Studio mode), Columns (grid view) and, collapsed, View. */
  const moreItems = $derived<MenuItem[]>([
    ...(level >= 2
      ? VIEWS.map((v) => ({
          id: `view-${v.value}`,
          label: `${v.label} view`,
          checked: ctl.ui.view === v.value,
          onselect: () => ctl.setView(v.value),
        }))
      : []),
    ...(!studio.on
      ? EDITS.map((e) => ({
          id: `edit-${e.value}`,
          label: `Live edit: ${e.label}`,
          checked: ctl.ui.liveEdit === e.value,
          onselect: () => ctl.setLiveEdit(e.value),
        }))
      : []),
    ...(ctl.ui.view === "grid"
      ? Array.from({ length: GRID_COLUMNS.max - GRID_COLUMNS.min + 1 }, (_, i) => GRID_COLUMNS.min + i).map((n) => ({
          id: `cols-${n}`,
          label: `${n} ${n === 1 ? "column" : "columns"}`,
          checked: ctl.ui.gridColumns === n,
          onselect: () => ctl.setColumns(n),
        }))
      : []),
  ]);
  const editHint = $derived(ctl.ui.liveEdit === "onTake" ? "Live edit: edits to on-air layers wait for Take" : "Live edit: edits go to air at once");
</script>

<div class="bar" bind:this={bar} data-collapse={level}>
  {#if level < 2}
    <Segmented label="View" options={VIEWS} value={ctl.ui.view} onchange={ctl.setView} />
  {/if}

  {#if ctl.ui.view === "single"}
    <ScreenTabs screens={ctl.visible} selectedId={ctl.selectedId} onselect={ctl.select} />
  {/if}

  <Menu
    label={hiddenCount > 0 ? `Show or hide screens (${hiddenCount} hidden)` : "Show or hide screens"}
    heading="Shown in Control"
    items={screenItems}
    disabled={ctl.screens.length === 0}
  >
    {#snippet icon()}<EyeOff size={14} />{/snippet}
  </Menu>
  {#if moreItems.length > 0}
    <span class="more" title={studio.on ? undefined : editHint}>
      <Menu label="More Control options" items={moreItems}>
        {#snippet icon()}<Ellipsis size={14} />{/snippet}
      </Menu>
    </span>
  {/if}

  <span class="spacer"></span>

  <span class="group tight">
    <span class="sw" title={studio.on ? "Edits go to Preview; TAKE puts them on air" : undefined}>
      <label for="{uid}-studio">Studio</label>
      <button
        id="{uid}-studio"
        type="button"
        role="switch"
        class="switch vf"
        aria-label="Studio mode"
        aria-checked={studio.on}
        onclick={studio.toggle}
      >
        <span class="thumb" aria-hidden="true"></span>
      </button>
    </span>
    {#if studio.ui}<studio.ui.StudioSettingsMenu {studio} />{/if}
  </span>

  <span class="sep" aria-hidden="true"></span>

  <!-- The Switch component's look, inline: this bar is in the route's initial chunk. -->
  <span class="auto" class:off={ctl.ui.automationOff} title="Off stops automatic triggers; cues and hotkeys still work">
    <label for="{uid}-auto" id="{uid}-auto-label">Automation</label>
    <button
      id="{uid}-auto"
      type="button"
      role="switch"
      class="switch vf"
      aria-labelledby="{uid}-auto-label"
      aria-checked={!ctl.ui.automationOff}
      onclick={() => ctl.setAutomationOff(!ctl.ui.automationOff)}
    >
      <span class="thumb" aria-hidden="true"></span>
    </button>
  </span>

  <span class="group tight">
    <Button
      disabled={!sel || onAirCount(sel) === 0}
      onclick={() => sel && ctl.clearScreen(sel.screen.id)}
      aria-label={sel ? `Clear ${sel.screen.name}` : "Clear screen"}
    >
      {#snippet icon()}<Eraser size={14} />{/snippet}
      {level >= 1 ? "Clear" : "Clear screen"}
    </Button>
    <Menu label="More clear options" items={clearItems} align="end" />
  </span>
</div>

<style>
  /* A card on the canvas (design B). */
  .bar {
    display: flex;
    flex: none;
    flex-wrap: nowrap;
    min-width: 0;
    align-items: center;
    gap: var(--s-2);
    min-height: calc(var(--control-h) + var(--s-4));
    padding: var(--s-2);
    border-radius: var(--r-panel);
    background: var(--surface-1);
  }
  .group {
    display: inline-flex;
    align-items: center;
    gap: var(--s-2);
  }
  .group.tight {
    gap: var(--s-1);
  }
  .bar > :global(*) {
    flex-shrink: 0;
  }
  /* The screen tabs give up their width first (they scroll). */
  .bar > .spacer,
  .bar > :global(.tabs) {
    flex-shrink: 1;
  }
  .sep {
    width: 1px;
    height: var(--s-4);
    background: var(--line);
  }
  .spacer {
    flex: 1;
    min-width: 0;
  }
  .auto {
    display: inline-flex;
    align-items: center;
    height: var(--control-h);
    padding: 0 var(--s-2);
    border-radius: var(--r-control);
    font-size: var(--fs-sm);
  }
  .auto,
  .sw {
    gap: var(--s-2);
  }
  .sw {
    display: inline-flex;
    align-items: center;
    padding-left: var(--s-2);
    color: var(--text-muted);
    font-weight: 500;
  }
  .auto {
    color: var(--text-muted);
    font-weight: 500;
  }

  .auto.off {
    color: var(--warning);
    box-shadow: inset 0 0 0 1px var(--warning);
  }
  /* Neutral switches (design B): on = a light track in the dark theme, a dark one in the light. */
  .switch {
    --vf-radius: var(--r-round);
    position: relative;
    width: 34px;
    height: 20px;
    border-radius: var(--r-round);
    background: var(--surface-3);
    box-shadow: inset 0 0 0 1px var(--line-control);
  }
  .switch[aria-checked="true"] {
    background: var(--text);
    box-shadow: none;
  }
  .thumb {
    position: absolute;
    top: 4px;
    left: 4px;
    width: 12px;
    height: 12px;
    border-radius: var(--r-round);
    background: var(--text-muted);
    transition: transform var(--dur) var(--ease);
  }
  .switch[aria-checked="true"] .thumb {
    background: var(--surface-1);
    transform: translateX(14px);
  }
</style>
