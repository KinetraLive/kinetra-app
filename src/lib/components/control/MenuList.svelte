<!--
  Menu's popup list (a lazy chunk: ./Menu.svelte loads it when the menu is first opened, or on
  hover / focus of its button). Plain items and checkbox items; ArrowUp/ArrowDown/Home/End move,
  Escape closes and refocuses the button, Tab closes.

  Props:
    id, label        the menu's id (the button's aria-controls) and accessible name
    items            MenuItem[]
    heading?         section label at the top
    align            which edge of the button the list lines up with
    onclose(refocus) close the menu (refocus: give the button focus back)
    onpick(item)     an item was chosen
-->
<script lang="ts">
  import Check from "lucide-svelte/icons/check";
  import type { MenuItem } from "./Menu.svelte";

  let {
    id,
    label,
    items,
    heading,
    align,
    onclose,
    onpick,
  }: {
    id: string;
    label: string;
    items: readonly MenuItem[];
    heading?: string;
    align: "start" | "end";
    onclose: (refocus: boolean) => void;
    onpick: (item: MenuItem) => void;
  } = $props();

  let menu: HTMLDivElement | undefined = $state();

  function onKey(e: KeyboardEvent) {
    const list = [...(menu?.querySelectorAll<HTMLButtonElement>("[role^=menuitem]:not(:disabled)") ?? [])];
    const i = list.indexOf(document.activeElement as HTMLButtonElement);
    let next = -1;
    if (e.key === "ArrowDown") next = (i + 1) % list.length;
    else if (e.key === "ArrowUp") next = (i - 1 + list.length) % list.length;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = list.length - 1;
    else if (e.key === "Escape" && !e.shiftKey) {
      e.preventDefault();
      e.stopPropagation();
      onclose(true);
      return;
    } else if (e.key === "Tab") {
      onclose(false);
      return;
    }
    if (next < 0) return;
    e.preventDefault();
    list[next]?.focus();
  }
</script>

<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="menu" class:end={align === "end"} {id} role="menu" aria-label={label} bind:this={menu} onkeydown={onKey}>
  {#if heading}<p class="heading section-label" aria-hidden="true">{heading}</p>{/if}
  {#each items as item (item.id)}
    <button
      type="button"
      class="item vf"
      class:danger={item.danger}
      role={item.checked === undefined ? "menuitem" : "menuitemcheckbox"}
      aria-checked={item.checked}
      tabindex="-1"
      disabled={item.disabled}
      onclick={() => onpick(item)}
    >
      {#if item.checked !== undefined}
        <span class="box" aria-hidden="true">{#if item.checked}<Check size={12} />{/if}</span>
      {/if}
      <span class="name">{item.label}</span>
      {#if item.meta}<span class="meta" class:mono={item.metaMono}>{item.meta}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .menu {
    position: absolute;
    z-index: 20;
    top: calc(100% + var(--s-1));
    left: 0;
    display: flex;
    flex-direction: column;
    width: max-content;
    min-width: 14rem;
    max-width: 22rem;
    max-height: 22rem;
    overflow: auto;
    padding: var(--s-1);
    border-radius: var(--r-panel);
    background: var(--surface-1);
    box-shadow: inset 0 0 0 1px var(--line-strong);
  }
  .menu.end {
    left: auto;
    right: 0;
  }
  .heading {
    padding: var(--s-1) var(--s-2);
  }
  .item {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-height: var(--row-h);
    padding: 0 var(--s-2);
    border-radius: var(--r-control);
    color: var(--text);
    text-align: left;
  }
  .item:hover:not(:disabled),
  .item:focus-visible {
    background: var(--surface-2);
  }
  .item.danger {
    color: var(--danger);
  }
  .item:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .box {
    display: inline-grid;
    place-items: center;
    flex: none;
    width: 16px;
    height: 16px;
    border-radius: 4px;
    box-shadow: inset 0 0 0 1px var(--line-strong);
    color: var(--accent-text);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
</style>
