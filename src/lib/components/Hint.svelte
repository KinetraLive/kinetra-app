<!--
  A short helper line, shown only while "Show hints" is on (`showHints` in stores/prefs.svelte.ts). Pair it with a
  HelpTip carrying the same text next to the heading: exactly one of the two shows.

  Props:
    text: string
    class?: string   extra classes for spacing in the parent
    inline?: boolean a <span> (inside phrasing content) instead of a <p>
-->
<script lang="ts">
  import { showHints } from "$lib/stores/prefs.svelte";

  let { text, class: cls = "", inline = false }: { text: string; class?: string; inline?: boolean } = $props();
</script>

{#if showHints()}
  {#if inline}<span class="hint {cls}">{text}</span>{:else}<p class="hint {cls}">{text}</p>{/if}
{/if}

<style>
  .hint {
    margin: 0;
    max-width: 60ch;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    line-height: 1.4;
  }
</style>
