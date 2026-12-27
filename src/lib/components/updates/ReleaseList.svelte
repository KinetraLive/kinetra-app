<!--
  Release notes (./notes.ts: items in New / Changed / Fixed groups, **bold** runs, web addresses
  as links opened in the browser, a footer line), per version newest first: the update dialog and Preferences › About. With one version and no date, no version heading (the caller names it).

  Props:
    releases: ReleaseNotes[]
    headingLevel?: 3 | 4   (default 3)
-->
<script lang="ts">
  import { toAppError } from "$lib/api";
  import { toasts } from "$lib/stores/toasts.svelte";
  import type { ReleaseNotes } from "$lib/types";
  import { noteGroups, releaseDate, type NoteRun } from "./notes";

  let { releases, headingLevel = 3 }: { releases: ReleaseNotes[]; headingLevel?: 3 | 4 } = $props();
  const id = $props.id();
  const tag = $derived(`h${headingLevel}`);

  /** A link in the notes opens in the browser; the webview never navigates. */
  async function openLink(e: MouseEvent, url: string) {
    e.preventDefault();
    try {
      const { openUrl } = await import("@tauri-apps/plugin-opener");
      await openUrl(url);
    } catch (err) {
      toasts.push({ kind: "error", message: `Couldn't open the link: ${toAppError(err).message}` });
    }
  }
</script>

{#snippet line(runs: NoteRun[])}
  {#each runs as run, k (k)}{#if run.href}<a class="link" class:bold={run.bold} href={run.href} onclick={(e) => void openLink(e, run.href!)}>{run.text}</a>{:else if run.bold}<strong>{run.text}</strong>{:else}{run.text}{/if}{/each}
{/snippet}

{#each releases as r, ri (r.version)}
  {@const groups = noteGroups(r.notes)}
  {@const date = releaseDate(r.date)}
  <section class="release" aria-labelledby={releases.length > 1 || date ? `${id}-${ri}` : undefined}>
    {#if releases.length > 1 || date}
      <svelte:element this={tag} id="{id}-{ri}" class="head">
        <span class="mono">{r.version}</span>{#if date}<span class="date">{date}</span>{/if}
      </svelte:element>
    {/if}
    {#each groups as g, gi (gi)}
      {#if g.footer}
        {#each g.items as runs, i (i)}
          <p class="footer">{@render line(runs)}</p>
        {/each}
      {:else}
        {#if g.title}<p class="group" id="{id}-{ri}-{gi}">{g.title}</p>{/if}
        <ul aria-labelledby={g.title ? `${id}-${ri}-${gi}` : undefined}>
          {#each g.items as runs, i (i)}
            <li>{@render line(runs)}</li>
          {/each}
        </ul>
      {/if}
    {/each}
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
  .group {
    margin: var(--s-1) 0 0;
    font-size: var(--fs-label);
    font-weight: 600;
    color: var(--text-muted);
  }
  strong,
  .bold {
    font-weight: 600;
  }
  .link {
    color: var(--accent-text);
  }
  .footer {
    margin: var(--s-1) 0 0;
    user-select: text;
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
