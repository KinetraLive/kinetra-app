<!--
  Release notes, one item per line (./notes.ts), per version newest first: the update dialog and
  Preferences › About. With one version and no date, no version heading (the caller names it).

  Props:
    releases: ReleaseNotes[]
    headingLevel?: 3 | 4   (default 3)
-->
<script lang="ts">
  import type { ReleaseNotes } from "$lib/types";
  import { noteItems, releaseDate } from "./notes";

  let { releases, headingLevel = 3 }: { releases: ReleaseNotes[]; headingLevel?: 3 | 4 } = $props();
  const id = $props.id();
  const tag = $derived(`h${headingLevel}`);
</script>

{#each releases as r, ri (r.version)}
  {@const items = noteItems(r.notes)}
  {@const date = releaseDate(r.date)}
  <section class="release" aria-labelledby={releases.length > 1 || date ? `${id}-${ri}` : undefined}>
    {#if releases.length > 1 || date}
      <svelte:element this={tag} id="{id}-{ri}" class="head">
        <span class="mono">{r.version}</span>{#if date}<span class="date">{date}</span>{/if}
      </svelte:element>
    {/if}
    {#if items.length}
      <ul>
        {#each items as item, i (i)}
          <li>{item}</li>
        {/each}
      </ul>
    {/if}
  </section>
{/each}

<style>
  .release {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: var(--s-2);
    margin: 0;
    font-size: var(--fs-md);
    font-weight: 600;
  }
  .date {
    color: var(--text-muted);
    font-weight: 400;
    font-size: var(--fs-sm);
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
    margin: 0;
    padding-left: var(--s-4);
    user-select: text;
  }
</style>
