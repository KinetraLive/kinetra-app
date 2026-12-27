<!--
  A small "?" beside a heading or label whose explanation is a tooltip (hover and keyboard focus;
  Esc hides it until the pointer or focus leaves). Shown only while "Show hints" is off; with hints
  on, the paired Hint shows the same text inline.

  Self-contained on purpose (not Tooltip.svelte): the Preferences window and Control's lazy chunks
  use it, and sharing Tooltip with them split it out of the app shell's chunk (+0.3 KB gz).

  Props:
    text: string
    placement?: "top" | "bottom"   (default "top")
-->
<script lang="ts">
  import { showHints } from "$lib/stores/prefs.svelte";

  let { text, placement = "top" }: { text: string; placement?: "top" | "bottom" } = $props();

  const id = $props.id();
  let dismissed = $state(false);
</script>

{#if !showHints()}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <span
    class="tip {placement}"
    class:dismissed
    onkeydown={(e) => e.key === "Escape" && (dismissed = true)}
    onpointerleave={() => (dismissed = false)}
    onfocusout={() => (dismissed = false)}
  >
    <button type="button" class="help vf" aria-label="Help" aria-describedby={id}>?</button>
    <span {id} role="tooltip" class="bubble">{text}</span>
  </span>
{/if}

<style>
  .tip {
    position: relative;
    display: inline-flex;
    vertical-align: middle;
    margin-left: var(--s-1);
  }
  .help {
    --vf-radius: var(--r-sm);
    display: inline-grid;
    place-items: center;
    width: 16px;
    height: 16px;
    padding: 0;
    border: 1px solid var(--line-strong);
    border-radius: var(--r-sm);
    background: none;
    color: var(--text-muted);
    font: 600 10.5px/1 var(--font-body);
    cursor: help;
  }
  .help:hover {
    color: var(--text);
  }
  /* A box only while shown, so at rest it adds no overflow to a clipping parent; aria-describedby
     still reads it while display: none. */
  .bubble {
    position: absolute;
    left: 50%;
    z-index: 50;
    display: none;
    width: max-content;
    max-width: 280px;
    padding: var(--s-1) var(--s-2);
    border-radius: var(--r-control);
    background: var(--surface-3);
    box-shadow: inset 0 0 0 1px var(--line-strong);
    color: var(--text);
    font: 400 var(--fs-sm) / 1.35 var(--font-body);
    letter-spacing: 0;
    text-transform: none;
    white-space: normal;
    transform: translateX(-50%);
    pointer-events: none;
  }
  .top > .bubble {
    bottom: calc(100% + 6px);
  }
  .bottom > .bubble {
    top: calc(100% + 6px);
  }
  .tip:hover > .bubble,
  .tip:has(:focus-visible) > .bubble {
    display: block;
  }
  .tip.dismissed > .bubble {
    display: none;
  }
</style>
