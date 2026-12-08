<!--
  Menu: a toolbar menu button and its popup list (plain items and checkbox items). The list is a
  lazy chunk (./MenuList.svelte), loaded on hover / focus of the button or on the first open, so
  Control's first load carries only the button.

  Keyboard: Enter/Space/ArrowDown open on the first item, ArrowUp on the last; ArrowUp/ArrowDown/
  Home/End move; Escape closes and refocuses the button; Tab closes. A press outside closes it (the
  window listener exists only while open). Checkbox items keep the menu open.

  Props:
    label: string          accessible name of the button (and of the menu)
    text?: string          visible button text (omit for an icon-only button)
    icon?: Snippet         button icon
    items: MenuItem[]
    heading?: string       section label at the top of the menu
    align?: "start" | "end"   which edge of the button the menu lines up with (default "start")
    disabled?: boolean
-->
<script lang="ts" module>
  export interface MenuItem {
    id: string;
    label: string;
    /** A checkbox item (menuitemcheckbox) when set. */
    checked?: boolean;
    /** Detail on the right, e.g. a screen name or a resolution. */
    meta?: string;
    /** Show `meta` in the mono face (technical values only, e.g. a resolution). */
    metaMono?: boolean;
    disabled?: boolean;
    /** A destructive item (Delete…, Remove…): --danger text. */
    danger?: boolean;
    onselect: () => void;
  }

  type ListComponent = typeof import("./MenuList.svelte").default;
  let listChunk: Promise<ListComponent> | null = null;
  /** The popup list once its chunk has arrived: menus opened after that open in the same tick. */
  let loaded: ListComponent | null = null;
  /** Fetches the popup list's chunk, once for every menu (tests preload it with this). */
  export function loadMenuList(): Promise<ListComponent> {
    return (listChunk ??= import("./MenuList.svelte").then((m) => (loaded = m.default)));
  }
</script>

<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import ChevronDown from "lucide-svelte/icons/chevron-down";

  let {
    label,
    text,
    icon,
    items,
    heading,
    align = "start",
    disabled = false,
  }: {
    label: string;
    text?: string;
    icon?: Snippet;
    items: readonly MenuItem[];
    heading?: string;
    align?: "start" | "end";
    disabled?: boolean;
  } = $props();

  const uid = $props.id();
  let open = $state(false);
  let List: ListComponent | null = $state(loaded);
  let root: HTMLDivElement | undefined = $state();
  let button: HTMLButtonElement | undefined = $state();

  const all = () => [...(root?.querySelectorAll<HTMLButtonElement>("[role^=menuitem]:not(:disabled)") ?? [])];

  function preload() {
    if (!List) void loadMenuList().then((c) => (List = c));
  }

  async function show(last = false) {
    if (disabled) return;
    List ??= loaded ?? (await loadMenuList());
    open = true;
    await tick();
    const list = all();
    (last ? list.at(-1) : list[0])?.focus();
  }

  function close(refocus: boolean) {
    open = false;
    if (refocus) button?.focus();
  }

  function onButtonKey(e: KeyboardEvent) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      void show(e.key === "ArrowUp");
    }
  }

  function pick(item: MenuItem) {
    if (item.checked === undefined) close(true);
    item.onselect();
  }

  $effect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => {
      if (root && !root.contains(e.target as Node)) close(false);
    };
    window.addEventListener("pointerdown", onDown, true);
    return () => window.removeEventListener("pointerdown", onDown, true);
  });
</script>

<div class="wrap" bind:this={root}>
  <button
    bind:this={button}
    type="button"
    class="trigger vf"
    class:icon-only={!text}
    {disabled}
    aria-label={text ? undefined : label}
    aria-haspopup="menu"
    aria-expanded={open}
    aria-controls={open ? `${uid}-menu` : undefined}
    onclick={() => (open ? close(false) : void show())}
    onkeydown={onButtonKey}
    onpointerenter={preload}
    onfocus={preload}
  >
    {#if icon}<span class="glyph" aria-hidden="true">{@render icon()}</span>{/if}
    {#if text}<span>{text}</span>{/if}
    <span class="glyph chev" aria-hidden="true"><ChevronDown size={14} /></span>
  </button>

  {#if open && List}
    <List id="{uid}-menu" {label} {items} {heading} {align} onclose={close} onpick={pick} />
  {/if}
</div>

<style>
  .wrap {
    position: relative;
    display: inline-flex;
  }
  .trigger {
    --vf-radius: var(--r-control);
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    height: var(--control-h);
    padding: 0 var(--s-2) 0 var(--s-3);
    border-radius: var(--r-control);
    background: var(--surface-3);
    box-shadow: inset 0 0 0 1px var(--line-strong);
    color: var(--text);
    font-size: var(--fs-md);
    font-weight: 500;
    white-space: nowrap;
  }
  .trigger.icon-only {
    padding: 0 var(--s-2);
  }
  .trigger:hover:not(:disabled) {
    background: color-mix(in srgb, var(--text) 6%, var(--surface-3));
  }
  .trigger:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .glyph {
    display: inline-flex;
  }
  .chev {
    color: var(--text-muted);
  }
</style>
