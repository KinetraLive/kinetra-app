<!--
  Dashboard "From kinetra.live": the three newest posts from the website's news feed (title, date,
  category), each opening the post in the browser, plus "All news". The core fetches the feed in
  the background at most every 6 hours and keeps the last list for offline use (core/news.rs); this
  card only reads it, so it never slows the page. Hidden while there is nothing to show or while
  Preferences › General › Show news on Dashboard is off. A lazy chunk.
-->
<script lang="ts">
  import { newsGet, onNews } from "$lib/api/dashboard";
  import { openInBrowser } from "$lib/components/license/open";
  import { prefs } from "$lib/stores/prefs.svelte";
  import type { NewsItem } from "$lib/types";

  const ALL = "https://kinetra.live/news";
  const SITE = "https://kinetra.live/";

  const on = $derived(prefs.value?.news?.show ?? true);
  let items = $state.raw<NewsItem[]>([]);

  $effect(() => {
    if (!on) {
      items = [];
      return;
    }
    let alive = true;
    const off = onNews((v) => {
      if (alive) items = v?.items ?? [];
    });
    newsGet().then(
      (v) => {
        if (alive) items = v?.items ?? [];
      },
      () => {},
    );
    return () => {
      alive = false;
      off();
    };
  });

  const fmt = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
  function day(iso: string): string {
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? "" : fmt.format(d);
  }
  /** Only the website's own pages open (the core already drops other links). */
  function open(link: string) {
    if (link.startsWith(SITE)) void openInBrowser(link);
  }
  const uid = $props.id();
</script>

{#if on && items.length > 0}
  <section class="panel" aria-labelledby="{uid}-h">
    <h2 id="{uid}-h" class="section-label">From kinetra.live</h2>
    <ul class="list">
      {#each items as n (n.link)}
        <li>
          <button type="button" class="row vf" onclick={() => open(n.link)}>
            <span class="title">{n.title}</span>
            <span class="meta">
              <time datetime={n.date}>{day(n.date)}</time>{#if n.category}<span class="cat">{n.category}</span>{/if}
            </span>
          </button>
        </li>
      {/each}
    </ul>
    <button type="button" class="more vf" onclick={() => void openInBrowser(ALL)}>All news</button>
  </section>
{/if}

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
  }
  .list {
    margin: 0;
    padding: 0;
    list-style: none;
    border-bottom: 1px solid var(--line);
  }
  .row {
    --vf-radius: var(--r-control);
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 100%;
    padding: var(--s-2) 0;
    border-top: 1px solid var(--line);
    color: var(--text);
    text-align: left;
  }
  .row:hover .title {
    text-decoration: underline;
  }
  .title {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  .meta {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .cat::before {
    content: " · ";
    white-space: pre;
  }
  .more {
    --vf-radius: var(--r-control);
    align-self: flex-start;
    height: var(--control-h-sm);
    border-radius: var(--r-control);
    color: var(--accent-text);
    font-size: var(--fs-sm);
    font-weight: 500;
  }
  .more:hover {
    text-decoration: underline;
  }
</style>
