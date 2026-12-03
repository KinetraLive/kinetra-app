<!--
  What's new (main window, centered, modal; mounted on <body> by ./whats-new.ts): the notes of
  the update installed from Kinetra, shown once on its first start and never while anything is
  on air (the core decides). One paragraph per line of the notes; long notes scroll.

    What's new
    Kinetra 0.2.0
    ¶ Animate your templates on a timeline: …
    ¶ …
                                   [Dismiss]

  Dismiss (or Esc) clears it for good on this computer (`dismissWhatsNew`): it shows again only
  after the next installed update. A backdrop click does nothing, so the notes can't be lost by
  a stray click.

  Props:
    news: InstalledUpdate
    onclose: () => void    called after Dismiss (the host unmounts it)
-->
<script lang="ts">
  import { dismissWhatsNew } from "$lib/api/app";
  import Button from "$lib/components/Button.svelte";
  import type { InstalledUpdate } from "$lib/types";

  let { news, onclose }: { news: InstalledUpdate; onclose: () => void } = $props();

  const id = $props.id();
  let dialog = $state<HTMLDialogElement | undefined>();
  const paragraphs = $derived(
    news.notes
      .split(/\r?\n/)
      .map((p) => p.trim())
      .filter(Boolean),
  );

  $effect(() => {
    const d = dialog;
    if (!d || d.open) return;
    if (typeof d.showModal === "function") d.showModal();
    else d.setAttribute("open", "");
    d.querySelector<HTMLButtonElement>("[data-dismiss]")?.focus();
  });

  function dismiss() {
    dismissWhatsNew().catch(() => {});
    dialog?.close?.();
    onclose();
  }

  function onCancel(e: Event) {
    e.preventDefault();
    dismiss();
  }
</script>

<dialog bind:this={dialog} class="dialog" aria-labelledby="{id}-title" aria-describedby="{id}-version" oncancel={onCancel}>
  <header class="head">
    <h2 id="{id}-title" class="title">What's new</h2>
    <p id="{id}-version" class="version">Kinetra <span class="mono">{news.version}</span></p>
  </header>
  <div class="notes">
    {#each paragraphs as p, i (i)}
      <p>{p}</p>
    {/each}
  </div>
  <footer class="actions">
    <Button variant="primary" data-dismiss onclick={dismiss}>Dismiss</Button>
  </footer>
</dialog>

<style>
  .dialog {
    width: min(560px, calc(100vw - 2 * var(--s-6)));
    max-height: min(640px, calc(100vh - 2 * var(--s-6)));
    margin: auto;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: var(--r-panel);
    background: var(--surface-2);
    color: var(--text);
  }
  .dialog[open] {
    display: flex;
    flex-direction: column;
    animation: enter var(--dur) var(--ease);
  }
  .dialog::backdrop {
    background: var(--overlay);
    animation: fade var(--dur) var(--ease);
  }
  .head {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
    padding: var(--s-5) var(--s-5) var(--s-3);
  }
  .title {
    font-family: var(--font-heading);
    font-size: var(--fs-lg);
    font-weight: 600;
  }
  .version {
    color: var(--text-muted);
  }
  .notes {
    display: flex;
    flex-direction: column;
    gap: var(--s-3);
    min-height: 0;
    padding: 0 var(--s-5);
    overflow: auto;
    line-height: 1.5;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    padding: var(--s-4) var(--s-5) var(--s-5);
  }

  /* Slides only, never fades (as ConfirmDialog: opaque from its first frame). */
  @keyframes enter {
    from {
      transform: translateY(8px);
    }
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dialog[open],
    .dialog::backdrop {
      animation: none;
    }
  }
</style>
