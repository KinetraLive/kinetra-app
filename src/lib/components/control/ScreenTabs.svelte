<!--
  ScreenTabs: the single view's screen picker in Control's bar (design B), a horizontal listbox of
  pills: the name and, while the screen has layers on air, a red dot and the count ("Main program
  ● 2", read as "2 layers on air"). Nothing otherwise. The selected screen is a raised pill.
  Too many for the bar: the strip scrolls sideways and keeps the selected screen in view.

  Keyboard: Tab reaches the selected screen; ArrowLeft/ArrowRight (and Up/Down), Home/End select
  and move focus.

  Props:
    screens: LiveScreenView[]   visible screens, in order
    selectedId: string | null
    onselect: (id: string) => void
-->
<script lang="ts">
  import { tick } from "svelte";
  import type { LiveScreenView } from "$lib/types";
  import { onAirCount } from "./control.svelte";

  let {
    screens,
    selectedId,
    onselect,
  }: {
    screens: readonly LiveScreenView[];
    selectedId: string | null;
    onselect: (id: string) => void;
  } = $props();

  let list: HTMLUListElement | undefined = $state();
  const opt = (id: string) => list?.querySelector<HTMLElement>(`[data-screen="${CSS.escape(id)}"]`);

  // The selected screen stays in view when the strip scrolls (a selection from anywhere).
  $effect(() => {
    if (selectedId) opt(selectedId)?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  });

  async function onkeydown(e: KeyboardEvent) {
    const i = screens.findIndex((s) => s.screen.id === selectedId);
    let next = -1;
    if (e.key === "ArrowRight" || e.key === "ArrowDown") next = Math.min(screens.length - 1, i + 1);
    else if (e.key === "ArrowLeft" || e.key === "ArrowUp") next = Math.max(0, i - 1);
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = screens.length - 1;
    if (next < 0 || e.altKey || e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    const id = screens[next].screen.id;
    onselect(id);
    await tick();
    opt(id)?.focus();
  }
</script>

<ul class="tabs" role="listbox" aria-label="Screens" aria-orientation="horizontal" bind:this={list}>
  {#each screens as view (view.screen.id)}
    {@const id = view.screen.id}
    {@const n = onAirCount(view)}
    {@const sel = id === selectedId}
    <li
      class="tab vf"
      role="option"
      aria-selected={sel}
      tabindex={sel ? 0 : -1}
      data-screen={id}
      onclick={() => onselect(id)}
      {onkeydown}
    >
      <span class="name">{view.screen.name}</span>
      {#if n > 0}
        <span class="n" aria-label="{n} {n === 1 ? 'layer' : 'layers'} on air"><i aria-hidden="true"></i>{n}</span>
      {/if}
    </li>
  {/each}
</ul>

<style>
  .tabs {
    display: flex;
    flex: 0 1 auto;
    gap: var(--s-1);
    min-width: 0;
    margin: 0;
    padding: 2px;
    overflow-x: auto;
    list-style: none;
    scrollbar-width: none;
  }
  .tab {
    --vf-radius: var(--r-control);
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--s-2);
    height: var(--control-h);
    padding: 0 var(--s-3);
    border-radius: var(--r-control);
    color: var(--text-muted);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
  }
  .tab:hover {
    color: var(--text);
  }
  .tab[aria-selected="true"] {
    background: var(--surface-3);
    color: var(--text);
    font-weight: 600;
  }
  .n {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text);
    font: 500 var(--fs-label) var(--font-mono);
    font-variant-numeric: tabular-nums;
  }
  .n i {
    width: 6px;
    height: 6px;
    border-radius: var(--r-dot);
    background: var(--tally-program);
  }
</style>
