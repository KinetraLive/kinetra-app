<!--
  The usage data prompt (main window, centered, modal; mounted on <body> by ./load.ts once the
  core says it's due: asked once, on a calm launch, only while the server takes usage data).

    Help improve Kinetra
    Share usage data, such as which features you use and whether the app ran into problems.
    Never your templates, file names, text on your graphics, name or email. You can change
    this anytime in Preferences › Privacy.
                                       [Share usage data] [Don't share]

  The two answers look the same and neither has focus at first (the dialog does), so Enter
  answers nothing. Esc counts as "Don't share"; a backdrop click does nothing.

  Props:
    onclose: () => void    called after an answer (the host unmounts it)
-->
<script lang="ts">
  import { setTelemetry } from "$lib/api/telemetry";
  import Button from "$lib/components/Button.svelte";
  import { texts } from "./texts";

  let { onclose }: { onclose: () => void } = $props();

  const id = $props.id();
  let dialog = $state<HTMLDialogElement | undefined>();
  let answered = false;

  $effect(() => {
    const d = dialog;
    if (!d || d.open) return;
    if (typeof d.showModal === "function") d.showModal();
    else d.setAttribute("open", "");
    // Focus on the dialog itself, not on either answer.
    d.focus();
  });

  function answer(on: boolean) {
    if (answered) return;
    answered = true;
    setTelemetry(on).catch(() => {});
    dialog?.close?.();
    onclose();
  }

  function onCancel(e: Event) {
    e.preventDefault();
    answer(false);
  }
</script>

<dialog
  bind:this={dialog}
  class="dialog"
  tabindex="-1"
  aria-labelledby="{id}-title"
  aria-describedby="{id}-body"
  oncancel={onCancel}
>
  <h2 id="{id}-title" class="title">{texts.title}</h2>
  <p id="{id}-body" class="body">{texts.body}</p>
  <footer class="actions">
    <Button data-answer="share" onclick={() => answer(true)}>{texts.share}</Button>
    <Button data-answer="dont" onclick={() => answer(false)}>{texts.dontShare}</Button>
  </footer>
</dialog>

<style>
  .dialog {
    width: min(480px, calc(100vw - 2 * var(--s-6)));
    margin: auto;
    padding: var(--s-5);
    border: 1px solid var(--line);
    border-radius: var(--r-panel);
    background: var(--surface-2);
    color: var(--text);
  }
  .dialog:focus {
    outline: none;
  }
  .dialog[open] {
    display: flex;
    flex-direction: column;
    gap: var(--s-3);
    animation: enter var(--dur) var(--ease);
  }
  .dialog::backdrop {
    background: var(--overlay);
    animation: fade var(--dur) var(--ease);
  }
  .title {
    font-family: var(--font-heading);
    font-size: var(--fs-lg);
    font-weight: 600;
  }
  .body {
    line-height: 1.5;
  }
  .actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--s-2);
    padding-top: var(--s-2);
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
