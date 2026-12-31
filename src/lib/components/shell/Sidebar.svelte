<!--
  App sidebar (design B): section links, Preferences (opens the Preferences window) and the status card (./StatusCard.svelte, a lazy chunk: server, outputs, automation) at
  the bottom. It sits on the canvas (--bg) with no divider; the content is beside it.

  Labelled (icon + name, --sidebar-w) or folded (a --rail-w icon column): `sidebarLabelled` in
  ./sidebar-state.svelte.ts. The fold button (./SidebarFold.svelte) sits in the top bar beside the
  logo while labelled, and at the top of the folded rail; it works at every window width and is
  remembered (the
  project's ui-state: `sidebarFolded`, or `sidebarPinned` for unfolded, the old pin); with no
  choice yet the sidebar is labelled from SIDEBAR_WIDE_PX and folded below it. Ctrl+B and View ›
  Panels › Sidebar do the same (`shell.pin`).

  Folded, hovering or keyboard-focusing an icon shows its name in ONE tooltip beside the rail
  (aria-hidden: the link's aria-label carries the name), and the rail's fold button too. The
  tooltip lives outside the rail, which clips horizontally so it can never grow a horizontal scrollbar; it is placed from the hovered
  row's box, read on hover only. Nothing runs at rest; the width rule is one matchMedia listener.

  The active section (aria-current="page") is neutral: a raised surface (--surface-1), full-strength
  text and a semibold label, never cyan (design B: cyan is TAKE only). The fold button is a neutral
  icon button; aria-expanded carries the state.

  Up/Down/Home/End move focus between the links; Tab works as usual.
  No props.
-->
<script module lang="ts">
  import { SIDEBAR_WIDE_PX } from "./sidebar-state.svelte";
  /** From this window width an unchosen sidebar is labelled. */
  export const WIDE_PX = SIDEBAR_WIDE_PX;
</script>

<script lang="ts">
  import { page } from "$app/state";
  import Settings from "lucide-svelte/icons/settings";
  import { uiState } from "$lib/stores/uiState.svelte";
  import { keysFor } from "$lib/commands/bindings.svelte";
  import { ariaKeys } from "$lib/commands/keys";
  import { isAdvanced } from "$lib/stores/mode.svelte";
  import { NAV_ITEMS, SETTINGS_COMMAND, SETTINGS_HREF, isActive, showPreferences, type NavIcon } from "./nav";
  import SidebarFold from "./SidebarFold.svelte";
  import { sidebarLabelled, sidebarWindow } from "./sidebar-state.svelte";

  /** `command`: its keys (after the user's bindings) are the link's aria-keyshortcuts. */
  type Row = { idx: string; href: string; label: string; icon: NavIcon; command: string; advanced?: boolean };

  const ROWS: Row[] = NAV_ITEMS.map((item, i) => ({
    idx: String(i),
    href: item.href,
    label: item.label,
    icon: item.icon,
    command: item.id,
    advanced: item.advanced,
  }));
  /** Simple mode hides Flows. */
  const shown = $derived(isAdvanced() ? ROWS : ROWS.filter((r) => !r.advanced));
  const PREFS_ROW: Row = {
    idx: "prefs",
    href: SETTINGS_HREF,
    label: "Preferences",
    icon: Settings,
    command: SETTINGS_COMMAND,
  };

  $effect(() => {
    if (typeof window.matchMedia !== "function") return;
    const mq = window.matchMedia(`(min-width: ${WIDE_PX}px)`);
    sidebarWindow.wide = mq.matches;
    const onChange = (e: MediaQueryListEvent) => (sidebarWindow.wide = e.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  });
  /** Icon + name rows (else icons with tooltips). */
  const labelled = $derived(sidebarLabelled(uiState.value, sidebarWindow.wide));

  /** The status card: a lazy chunk, so the shell doesn't carry the outputs logic. */
  const loadStatus = () => import("./StatusCard.svelte");
  const pathname = $derived(page.url.pathname);

  let root: HTMLElement | undefined = $state();
  /** The folded rail's tooltip: the hovered / focused row's name and its centre line. */
  let tip = $state<{ text: string; y: number; x: number; focus: boolean } | null>(null);

  function showTip(e: Event & { currentTarget: HTMLElement }, text: string) {
    if (labelled || !root) return;
    const focus = e.type === "focus";
    // Only keyboard focus shows it; a click's focus doesn't.
    if (focus && !e.currentTarget.matches(":focus-visible")) return;
    const r = e.currentTarget.getBoundingClientRect();
    const box = root.getBoundingClientRect();
    tip = { text, y: r.top - box.top + r.height / 2, x: r.right - box.left, focus };
  }
  function hideTip() {
    tip = null;
  }
  // Folding or unfolding never leaves a tooltip behind.
  $effect(() => {
    void labelled;
    tip = null;
  });

  function onArrowKeydown(e: KeyboardEvent & { currentTarget: HTMLAnchorElement }) {
    if (e.key === "Escape" && tip) {
      hideTip();
      return;
    }
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
    const nav = e.currentTarget.closest("[data-navroot]");
    if (!nav) return;
    const links = [...nav.querySelectorAll<HTMLAnchorElement>("a[data-nav]")];
    const i = links.indexOf(e.currentTarget);
    e.preventDefault();
    const n = links.length;
    const next =
      e.key === "Home" ? 0 : e.key === "End" ? n - 1 : (i + (e.key === "ArrowDown" ? 1 : -1) + n) % n;
    links[next].focus();
  }

  /** Preferences is a window of its own: the link opens it instead of navigating. */
  function onPrefsClick(e: MouseEvent) {
    e.preventDefault();
    hideTip();
    showPreferences();
  }
</script>

{#snippet link(row: Row)}
  {@const active = isActive(pathname, row.href)}
  <a
    data-nav
    data-idx={row.idx}
    href={row.href}
    class="item vf"
    aria-current={active ? "page" : undefined}
    aria-keyshortcuts={keysFor(row.command).map(ariaKeys).join(" ") || undefined}
    aria-label={labelled ? undefined : row.label}
    onkeydown={onArrowKeydown}
    onclick={row === PREFS_ROW ? onPrefsClick : hideTip}
    onpointerenter={(e) => showTip(e, row.label)}
    onpointerleave={hideTip}
    onfocus={(e) => showTip(e, row.label)}
    onblur={hideTip}
  >
    <span class="icon"><row.icon size={18} aria-hidden="true" /></span>
    {#if labelled}<span class="label">{row.label}</span>{/if}
  </a>
{/snippet}

<div bind:this={root} class="sidebar" data-mode={labelled ? "labelled" : "folded"}>
  <nav class="rail" class:labelled aria-label="Main" data-navroot>
    {#if !labelled}
      <div class="fold">
        <SidebarFold
          labelled={false}
          tooltip="none"
          onclick={hideTip}
          onpointerenter={(e: PointerEvent & { currentTarget: HTMLElement }) => showTip(e, "Unfold sidebar")}
          onpointerleave={hideTip}
          onfocus={(e: FocusEvent & { currentTarget: HTMLElement }) => showTip(e, "Unfold sidebar")}
          onblur={hideTip}
        />
      </div>
    {/if}
    <ul class="list">
      {#each shown as row (row.idx)}
        <li>{@render link(row)}</li>
      {/each}
    </ul>
    <div class="foot">
      {@render link(PREFS_ROW)}
    </div>
    {#await loadStatus() then Status}<Status.default {labelled} />{/await}
  </nav>
  {#if tip}
    <div class="tip" class:focus={tip.focus} aria-hidden="true" style:top="{tip.y}px" style:left="{tip.x + 6}px">
      {tip.text}
    </div>
  {/if}
</div>

<style>
  /* The grid cell. Overflow stays visible here so the folded rail's tooltip can extend over the
     content. */
  .sidebar {
    position: relative;
    z-index: 3;
    min-width: 0;
    min-height: 0;
  }

  .rail {
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
    padding: var(--s-2) var(--s-3) var(--s-4);
    height: 100%;
    background: var(--bg);
    /* Never a horizontal scrollbar: clip sideways; scroll vertically only in a tiny window.
       (overflow-x: clip next to overflow-y: auto computes to hidden anyway; neither shows a bar.) */
    overflow-x: hidden;
    overflow-y: auto;
  }
  .rail:not(.labelled) {
    padding-inline: var(--s-2);
  }

  .list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 0;
    list-style: none;
  }

  .foot {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin-top: auto;
  }

  /* A row: 38 px high (design B). Folded, the icon is centred in the rail; labelled, it sits
     --s-3 in, with the name after it. */
  .item {
    --vf-radius: var(--r-control);
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    height: 38px;
    border-radius: var(--r-control);
    color: var(--text-muted);
    font-weight: 500;
    text-decoration: none;
    white-space: nowrap;
  }
  .labelled .item {
    justify-content: flex-start;
    gap: var(--s-3);
    padding: 0 var(--s-3);
  }
  .icon {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
  }
  .label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .item:hover {
    background: var(--surface-1);
    color: var(--text);
  }
  /* Active: neutral (a raised surface, full-strength semibold text); never cyan. */
  .item[aria-current="page"],
  .item[aria-current="page"]:hover {
    background: var(--surface-1);
    color: var(--text);
    font-weight: 600;
  }

  /* Folded: the fold button sits at the top of the rail, under the logo, above Dashboard. */
  .fold {
    display: flex;
    justify-content: center;
  }

  /* The folded rail's name tooltip: the look of IconButton's, beside the hovered row. */
  .tip {
    position: absolute;
    z-index: 50;
    width: max-content;
    max-width: 240px;
    padding: var(--s-1) var(--s-2);
    border-radius: var(--r-control);
    background: var(--surface-3);
    box-shadow: inset 0 0 0 1px var(--line-strong);
    color: var(--text);
    font-family: var(--font-body);
    font-size: var(--fs-sm);
    line-height: 1.35;
    white-space: nowrap;
    pointer-events: none;
    transform: translateY(-50%);
    animation: tip-in var(--dur-fast) var(--ease) var(--delay-tooltip) both;
  }
  .tip.focus {
    animation-delay: 0s;
  }
  @keyframes tip-in {
    from {
      opacity: 0;
      translate: -4px 0;
    }
    to {
      opacity: 1;
      translate: 0 0;
    }
  }
</style>
