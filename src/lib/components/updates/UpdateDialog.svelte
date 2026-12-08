<!--
  "New update available" (main window, centered, modal; mounted on <body> by ./load.ts when the
  automatic check offers an update; the core never offers while anything is on air or a
  transition runs, nor the version the user chose to stay on).

    New update available
    Kinetra 0.4.0 · you have 0.2.0
    ┌ 0.4.0 · Dec 8, 2026 ──────────┐   one line per item; every version newer than the
    │ • Animate your templates…     │   running one, newest first; scrolls
    │ 0.3.1 · Nov 20, 2026          │
    │ • …                           │
    └───────────────────────────────┘
                [Stay on this version] [Update now]

  Update now = the existing install (download, signature check, install, restart; the Updater of
  Preferences › About, its own instance: the same progress and the same refusal while on air).
  Stay on this version = this version never offers again on this computer (`dismissUpdate`); a
  newer one does. Nothing installs or restarts without Update now. Esc and a backdrop click do
  nothing (two real choices, nothing to lose by a stray key). `update-withdrawn` (something went
  on air) closes it without an answer, unless it is installing; the core offers it again once it
  is calm. A newer offer while it shows replaces the one shown. It opens with focus on the dialog
  itself, so a stray Enter or Space can't choose for the operator (Tab reaches the notes and the
  buttons).

  Props:
    offer: UpdateCheck
    onclose: () => void    after an answer or a withdrawal (the host unmounts it)
-->
<script lang="ts">
  import { on } from "$lib/api";
  import { dismissUpdate } from "$lib/api/app";
  import Button from "$lib/components/Button.svelte";
  import ProgressBar from "$lib/components/ProgressBar.svelte";
  import { formatBytePair } from "$lib/components/settings/format";
  import { Updater } from "$lib/components/settings/updates.svelte";
  import type { ReleaseNotes, UpdateCheck } from "$lib/types";
  import ReleaseList from "./ReleaseList.svelte";

  let { offer, onclose }: { offer: UpdateCheck; onclose: () => void } = $props();

  const id = $props.id();
  const updater = new Updater();
  // svelte-ignore state_referenced_locally
  let shown = $state.raw<UpdateCheck>(offer);
  // svelte-ignore state_referenced_locally
  updater.offer(offer);
  let dialog = $state<HTMLDialogElement | undefined>();
  let closed = false;

  const st = $derived(updater.state);
  const installing = $derived(st.kind === "installing");
  const releases = $derived<ReleaseNotes[]>(
    shown.releases?.length
      ? shown.releases
      : [{ version: shown.version ?? "", notes: shown.notes, date: shown.date }],
  );

  const progressText = $derived.by(() => {
    if (st.kind !== "installing") return "";
    const p = st.progress;
    if (p?.phase === "install") return "Installing…";
    if (p && p.total) return `Downloading ${formatBytePair(p.downloaded, p.total)}`;
    return "Downloading…";
  });

  $effect(() => {
    const d = dialog;
    if (!d || d.open) return;
    if (typeof d.showModal === "function") d.showModal();
    else d.setAttribute("open", "");
    // The dialog itself, not a button: a stray Enter or Space can't choose for the operator.
    d.focus();
  });

  $effect(() => {
    const offs = [
      on("update-withdrawn", () => {
        if (!updater.busy) close();
      }),
      on("update-available", (c) => {
        if (updater.busy || !c?.available || !c.version) return;
        shown = c;
        updater.offer(c);
      }),
    ];
    return () => offs.forEach((off) => off());
  });

  function close() {
    if (closed) return;
    closed = true;
    dialog?.close?.();
    onclose();
  }

  function stay() {
    const v = shown.version;
    if (v) dismissUpdate(v).catch(() => {});
    close();
  }

  function onCancel(e: Event) {
    e.preventDefault();
  }
</script>

<dialog
  bind:this={dialog}
  class="dialog"
  tabindex="-1"
  aria-labelledby="{id}-title"
  aria-describedby="{id}-versions"
  oncancel={onCancel}
>
  <header class="head">
    <h2 id="{id}-title" class="title">New update available</h2>
    <p id="{id}-versions" class="versions">
      Kinetra <span class="mono">{shown.version}</span>{#if shown.currentVersion}{" · "}you have <span class="mono">{shown.currentVersion}</span>{/if}
    </p>
  </header>

  <!-- svelte-ignore a11y_no_noninteractive_tabindex (a scrolling region must be reachable by keyboard) -->
  <div class="notes" tabindex="0" role="region" aria-label="What's new">
    <ReleaseList {releases} />
  </div>

  {#if st.kind === "installing"}
    <div class="progress">
      <ProgressBar
        label="Installing the update"
        value={st.progress?.phase === "download" && st.progress.total ? st.progress.downloaded : undefined}
        max={st.progress?.total ?? 100}
        valueText={progressText}
      />
      <span class="muted tnum">{progressText}</span>
    </div>
  {:else if st.kind === "available"}
    {#if st.check.blocked}
      <p id="{id}-blocked" class="muted line">{st.check.blocked}</p>
    {/if}
    {#if st.installError}<p class="error line" role="alert">{st.installError}</p>{/if}
  {/if}

  <footer class="actions">
    <Button variant="secondary" disabled={installing} onclick={stay}>Stay on this version</Button>
    <Button
      variant="primary"
      disabled={installing || (st.kind === "available" && !!st.check.blocked)}
      aria-describedby={st.kind === "available" && st.check.blocked ? `${id}-blocked` : undefined}
      onclick={() => updater.install()}
    >
      Update now
    </Button>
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
  .dialog:focus {
    outline: none;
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
  .versions {
    color: var(--text-muted);
  }
  .notes {
    display: flex;
    flex-direction: column;
    gap: var(--s-4);
    min-height: 0;
    margin: 0 var(--s-5);
    padding: var(--s-3) var(--s-4);
    overflow: auto;
    border-radius: var(--r-control);
    background: var(--surface-1);
    box-shadow: inset 0 0 0 1px var(--line);
    line-height: 1.5;
  }
  .notes:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }
  .progress {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
    padding: var(--s-3) var(--s-5) 0;
    font-size: var(--fs-sm);
  }
  .line {
    padding: var(--s-3) var(--s-5) 0;
  }
  .muted {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .error {
    margin: 0;
    color: var(--danger);
    font-size: var(--fs-sm);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--s-2);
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
