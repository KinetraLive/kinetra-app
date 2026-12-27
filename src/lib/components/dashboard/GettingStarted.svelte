<!--
  Dashboard "Getting started": four steps that tick themselves (./start.ts), each with a link to its
  part of the docs' first-graphic guide (opens the browser). "Hide" is remembered per computer
  (prefs.gettingStarted.hidden). The page shows it only while a step is open and it isn't hidden;
  it is a lazy chunk.

  Props:
    steps: readonly StartStep[]
-->
<script lang="ts">
  import CircleCheck from "lucide-svelte/icons/circle-check";
  import Circle from "lucide-svelte/icons/circle";
  import { toAppError } from "$lib/api";
  import { openInBrowser } from "$lib/components/license/open";
  import { prefs } from "$lib/stores/prefs.svelte";
  import { toasts } from "$lib/stores/toasts.svelte";
  import type { StartStep } from "./start";

  let { steps }: { steps: readonly StartStep[] } = $props();
  const uid = $props.id();
  const done = $derived(steps.filter((s) => s.done).length);

  async function hide() {
    const p = prefs.value;
    if (!p) return;
    try {
      await prefs.update({ ...p, gettingStarted: { ...p.gettingStarted, hidden: true } });
    } catch (e) {
      toasts.push({ kind: "error", message: `Couldn't save the setting: ${toAppError(e).message}` });
    }
  }
</script>

<section class="panel" aria-labelledby="{uid}-h">
  <div class="head">
    <h2 id="{uid}-h" class="section-label">Getting started <span class="count">{done} of {steps.length}</span></h2>
    <button type="button" class="link vf" onclick={hide}>Hide</button>
  </div>
  <ol class="list">
    {#each steps as s (s.id)}
      <li class="row" data-done={s.done || undefined}>
        <span class="mark" aria-hidden="true">
          {#if s.done}<CircleCheck size={16} />{:else}<Circle size={16} />{/if}
        </span>
        <span class="label">{s.label}<span class="sr">{s.done ? " (done)" : ""}</span></span>
        <button type="button" class="link vf" onclick={() => void openInBrowser(s.href)} aria-label="How to: {s.label}">
          Guide
        </button>
      </li>
    {/each}
  </ol>
</section>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-3);
  }
  .count {
    margin-left: var(--s-1);
    color: var(--text-muted);
    font-weight: 400;
  }
  .list {
    margin: 0;
    padding: 0;
    list-style: none;
    border-bottom: 1px solid var(--line);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-height: var(--row-h);
    border-top: 1px solid var(--line);
  }
  .mark {
    display: inline-flex;
    flex: none;
    color: var(--text-muted);
  }
  .row[data-done] .mark {
    color: var(--accent-text);
  }
  .row[data-done] .label {
    color: var(--text-muted);
  }
  .label {
    flex: 1;
    min-width: 0;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .link {
    --vf-radius: var(--r-control);
    flex: none;
    height: var(--control-h-sm);
    border-radius: var(--r-control);
    color: var(--accent-text);
    font-size: var(--fs-sm);
    font-weight: 500;
  }
  .link:hover {
    text-decoration: underline;
  }
</style>
