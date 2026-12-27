<!--
  StudioCard: a Control grid card's Studio mode parts (lazy studio chunk).
    head      what a take would do on this screen ("1 in · 1 updated") and a small TAKE, only while
              there is something to take; the selected screen's TAKE has its key (Ctrl+Enter) in the tooltip
    preview   the screen's Preview (/screen/<id>/preview, green tally line) beside its Program.
              Live only on the selected card (Control's grid keeps CONTROL_LIVE_CAP: Program on
              every card, at most cap − 1 of them, plus this one); the other cards show a neutral
              placeholder labeled "Preview", live as soon as their card is selected

  Props:
    ctl: ControlCtl
    view: LiveScreenView
    part: "head" | "preview"
    selected: boolean
    url?: string | null     the screen URL (preview part)
    live?: boolean          mount the Preview iframe (preview part; the grid decides)
    width?: number          the monitor box width in px (preview part, for the scale)
-->
<script lang="ts">
  import { revealOnLoad } from "$lib/components/live/reveal";
  import TallyDot from "$lib/components/TallyDot.svelte";
  import { keysFor } from "$lib/commands/bindings.svelte";
  import { previews } from "$lib/stores/preview.svelte";
  import type { LiveScreenView } from "$lib/types";
  import type { ControlCtl } from "../control.svelte";
  import { summaryText, takeSummary } from "./ops";

  let {
    ctl,
    view,
    part,
    selected,
    url = null,
    live = false,
    width = 0,
  }: {
    ctl: ControlCtl;
    view: LiveScreenView;
    part: "head" | "preview";
    selected: boolean;
    url?: string | null;
    live?: boolean;
    width?: number;
  } = $props();

  const id = $derived(view.screen.id);
  const summary = $derived(summaryText(takeSummary(previews.views.get(id), view.layers)));
  const takeKey = $derived(selected ? (keysFor("studio.take")[0] ?? "") : "");
  const nativeW = $derived(view.screen.width || 1920);
  const nativeH = $derived(view.screen.height || 1080);
  const scale = $derived(width > 0 ? width / nativeW : 0);
  let busy = $state(false);

  async function take() {
    if (busy) return;
    busy = true;
    await ctl.studio.take(id);
    busy = false;
  }
</script>

{#if part === "head"}
  {#if summary}
    <span class="pend">{summary}</span>
    <button
      type="button"
      class="take vf"
      disabled={busy}
      aria-label="Take the Preview of {view.screen.name}"
      aria-keyshortcuts={takeKey ? takeKey.replace("Ctrl", "Control") : undefined}
      title="Preview to Program{takeKey ? ` · ${takeKey}` : ''}"
      onclick={take}
    >
      TAKE
    </button>
  {/if}
{:else}
  <div class="tmon">
    <span class="lbl"><TallyDot state="preview" size={6} />Preview</span>
    <div
      class="mon checker"
      class:live={live && !!url}
      style:aspect-ratio="{nativeW} / {nativeH}"
      title={live ? undefined : "Select this screen to see its Preview live"}
    >
      {#if live && url}
        <iframe
          src="{url}/preview?mute=1"
          title="{view.screen.name} Preview"
          tabindex="-1"
          sandbox="allow-scripts allow-same-origin"
          {@attach revealOnLoad}
          style:width="{nativeW}px"
          style:height="{nativeH}px"
          style:transform="scale({scale})"
        ></iframe>
      {:else}
        <span class="ph">Preview</span>
      {/if}
    </div>
  </div>
{/if}

<style>
  .pend {
    flex: none;
    color: var(--text);
    font-size: var(--fs-sm);
    white-space: nowrap;
  }
  .take {
    --vf-radius: var(--r-control);
    position: relative;
    z-index: 1;
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 6px;
    height: var(--control-h-sm);
    padding: 0 var(--s-3);
    border-radius: var(--r-control);
    background: var(--accent);
    color: var(--accent-ink);
    font-size: var(--fs-sm);
    font-weight: 700;
    letter-spacing: 0.06em;
  }
  .take:hover:not(:disabled) {
    background: var(--accent-hover);
  }
  .take:disabled {
    opacity: 0.6;
  }
  .tmon {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    max-width: var(--mw, none);
  }
  .lbl {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 16px;
    color: var(--text-muted);
    font-size: var(--fs-label);
    font-weight: 700;
    letter-spacing: var(--tracking-label);
    text-transform: uppercase;
  }
  .mon {
    position: relative;
    overflow: hidden;
    border-radius: var(--r-control);
  }
  /* Not live: a neutral surface instead of the checkerboard. */
  .mon:not(.live) {
    background: var(--surface-3);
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
  .mon.live::after {
    border: 2px solid var(--preview-line);
  }
  iframe {
    position: absolute;
    top: 0;
    left: 0;
    border: 0;
    background: transparent;
    /* Match the renderer's scheme, else the transparent output paints white in the dark theme. */
    color-scheme: light;
    transform-origin: 0 0;
    pointer-events: none;
  }
  .ph {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
</style>
