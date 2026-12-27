<!--
  OutdatedBrowsers: an amber notice per browser source connected on an outdated browser engine
  (Chromium below 105: OBS 30 and older, vMix's old engine), from the running server status. A
  lazy chunk: Control and the dashboard load it only while the list isn't empty; it goes away
  when those browser sources disconnect.

  Props:
    list: OutdatedRenderer[]               (outdatedOf(server.status))
    nameOf: (screenId) => string | null    a screen's name
-->
<script lang="ts">
  import TriangleAlert from "lucide-svelte/icons/triangle-alert";
  import type { OutdatedRenderer } from "$lib/types";
  import { outdatedText } from "./outdated";

  let { list, nameOf }: { list: readonly OutdatedRenderer[]; nameOf: (id: string) => string | null } = $props();
</script>

{#if list.length > 0}
  <div class="notice" role="status">
    {#each list as r (`${r.screen}:${r.chromium}`)}
      <p><TriangleAlert size={14} aria-hidden="true" />{outdatedText(r, nameOf(r.screen))}</p>
    {/each}
  </div>
{/if}

<style>
  .notice {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
    padding: var(--s-1) var(--s-3);
    border-bottom: 1px solid var(--line);
    background: var(--surface-1);
    color: var(--warning);
    font-size: var(--fs-sm);
  }
  p {
    display: flex;
    align-items: flex-start;
    gap: var(--s-1);
    margin: 0;
  }
  p :global(svg) {
    flex: none;
    margin-top: 2px;
  }
</style>
