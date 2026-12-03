<!--
  The template editor's stand-in for a template made with AI during the Pro trial while this
  computer has no Pro AI. Display only: the core refuses every edit on its own (`proRequired`).
  Says why, offers Upgrade to Pro (the account's billing page, like the trial popups) and calls
  `onunlock` once Pro AI is back (`license-changed`), so the editor opens without a reload.
  Lazy: TemplateEditor imports it only for such a template.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import ArrowLeft from "lucide-svelte/icons/arrow-left";
  import Lock from "lucide-svelte/icons/lock";
  import { on } from "$lib/api";
  import { cloudLinks } from "$lib/api/license";
  import Button from "$lib/components/Button.svelte";
  import { openInBrowser } from "$lib/components/license/open";

  let { name, onunlock }: { name: string; onunlock: () => void } = $props();

  onMount(() =>
    on("license-changed", (v) => {
      if (v.features.ai) onunlock();
    }),
  );

  function upgrade() {
    void cloudLinks().then((l) => openInBrowser(l.billing));
  }
</script>

<div class="locked">
  <header class="bar">
    <Button variant="ghost" size="sm" href="/templates">
      {#snippet icon()}<ArrowLeft size={14} />{/snippet}
      Templates
    </Button>
    <span class="sep" aria-hidden="true"></span>
    <span class="name">{name}</span>
  </header>
  <section class="body" aria-labelledby="trial-locked-title">
    <span class="icon" aria-hidden="true"><Lock size={20} /></span>
    <h1 id="trial-locked-title">Made with AI during your Pro trial</h1>
    <p>Upgrade to Pro to edit this template. It keeps working on your screens, with a trial mark on air.</p>
    <div class="row">
      <Button variant="primary" onclick={upgrade}>Upgrade to Pro</Button>
      <Button href="/templates">Back to templates</Button>
    </div>
  </section>
</div>

<style>
  .locked {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    height: calc(100dvh - var(--topbar-h));
  }
  .bar {
    display: flex;
    align-items: center;
    gap: var(--s-3);
    min-height: calc(var(--row-h) + var(--s-4));
    padding: var(--s-2) var(--s-4);
    border-bottom: 1px solid var(--line);
    background: var(--surface-1);
  }
  .sep {
    width: 1px;
    height: 20px;
    background: var(--line);
  }
  .name {
    font-family: var(--font-heading);
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .body {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--s-3);
    padding: var(--s-6) var(--s-4);
    text-align: center;
  }
  .icon {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    border-radius: 50%;
    background: var(--surface-2);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--text-muted);
  }
  h1 {
    margin: 0;
    font-family: var(--font-heading);
    font-size: var(--fs-lg);
    font-weight: 600;
  }
  p {
    max-width: 44ch;
    margin: 0;
    color: var(--text-muted);
  }
  .row {
    display: flex;
    gap: var(--s-2);
    margin-top: var(--s-2);
  }
</style>
