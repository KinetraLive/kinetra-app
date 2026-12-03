<!--
  The update popup (main window, bottom-right corner, mounted on <body> by ./load.ts): shown when
  the automatic check offers an update (`update-available`, or `updateOffer()` at mount; the core
  never offers while anything is on air or an output shows, and never a version that was closed).

    Kinetra 0.2.0 is available        [x]
    [Update now]  [View changes]

  Update now installs and restarts (the Updater of Preferences › About, its own instance: the
  same progress, the same refusal while on air). View changes opens the download page in the
  browser. X closes it for this version on this computer (`dismissUpdate`). It never takes focus
  when it appears. While shown, it lifts the toasts above itself (`--toast-offset`). No props.
-->
<script lang="ts">
  import Download from "lucide-svelte/icons/download";
  import ExternalLink from "lucide-svelte/icons/external-link";
  import X from "lucide-svelte/icons/x";
  import { on } from "$lib/api";
  import { dismissUpdate, updateOffer } from "$lib/api/app";
  import { cloudLinks } from "$lib/api/license";
  import Button from "$lib/components/Button.svelte";
  import IconButton from "$lib/components/IconButton.svelte";
  import ProgressBar from "$lib/components/ProgressBar.svelte";
  import { openInBrowser } from "$lib/components/license/open";
  import { formatBytePair } from "$lib/components/settings/format";
  import { Updater } from "$lib/components/settings/updates.svelte";
  import type { UpdateCheck } from "$lib/types";

  /** Where View changes goes when the backend can't be asked (`config::DOWNLOAD_URL`). */
  const DOWNLOAD_URL = "https://kinetra.live/download";

  const updater = new Updater();
  let offer = $state.raw<UpdateCheck | null>(null);
  let el = $state<HTMLElement | null>(null);

  const st = $derived(updater.state);
  const shown = $derived(offer !== null && (st.kind === "available" || st.kind === "installing"));

  const progressText = $derived.by(() => {
    if (st.kind !== "installing") return "";
    const p = st.progress;
    if (p?.phase === "install") return "Installing…";
    if (p && p.total) return `Downloading ${formatBytePair(p.downloaded, p.total)}`;
    return "Downloading…";
  });

  function take(c: UpdateCheck | null) {
    if (!c?.available || !c.version) return;
    if (updater.busy) return;
    offer = c;
    updater.offer(c);
  }

  $effect(() => {
    const off = on("update-available", take);
    updateOffer().then(take, () => {});
    return off;
  });

  // Toasts stack above the popup while it shows (measured after each change of its contents:
  // install progress, an error).
  $effect(() => {
    void st;
    const root = document.documentElement;
    const h = shown && el ? el.offsetHeight : 0;
    root.style.setProperty("--toast-offset", h > 0 ? `calc(${h}px + var(--s-2))` : "0px");
    return () => root.style.setProperty("--toast-offset", "0px");
  });

  function dismiss() {
    const v = offer?.version;
    offer = null;
    if (v) dismissUpdate(v).catch(() => {});
  }

  async function viewChanges() {
    let url = DOWNLOAD_URL;
    try {
      url = (await cloudLinks()).download || DOWNLOAD_URL;
    } catch {
      // The constant above.
    }
    await openInBrowser(url);
  }
</script>

{#if shown && offer}
  <section class="popup" aria-labelledby="update-popup-title" bind:this={el}>
    <div class="head">
      <p id="update-popup-title" class="title" role="status">
        Kinetra <span class="mono">{offer.version}</span> is available
      </p>
      {#if st.kind !== "installing"}
        <IconButton label="Dismiss" size="sm" tooltip="none" onclick={dismiss}>
          <X size={14} />
        </IconButton>
      {/if}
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
      <div class="actions">
        <Button
          size="sm"
          variant="primary"
          disabled={!!st.check.blocked}
          aria-describedby={st.check.blocked ? "update-popup-blocked" : undefined}
          onclick={() => updater.install()}
        >
          {#snippet icon()}<Download size={14} />{/snippet}
          Update now
        </Button>
        <Button size="sm" variant="ghost" onclick={viewChanges}>
          {#snippet icon()}<ExternalLink size={14} />{/snippet}
          View changes
        </Button>
      </div>
      {#if st.check.blocked}
        <p id="update-popup-blocked" class="muted">{st.check.blocked}</p>
      {/if}
      {#if st.installError}<p class="error" role="alert">{st.installError}</p>{/if}
    {/if}
  </section>
{/if}

<style>
  .popup {
    position: fixed;
    right: var(--s-4);
    bottom: var(--s-4);
    z-index: 100;
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
    width: min(380px, calc(100vw - 2 * var(--s-4)));
    padding: var(--s-2) var(--s-2) var(--s-3) var(--s-3);
    border-radius: var(--r-panel);
    background: var(--surface-2);
    box-shadow: inset 0 0 0 1px var(--line-strong);
    color: var(--text);
    animation: popup-in var(--dur-slow) var(--ease) both;
  }
  @keyframes popup-in {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .popup {
      animation: none;
    }
  }
  .head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--s-2);
  }
  .title {
    margin: 0;
    padding-top: 2px;
    font-weight: 600;
    font-size: var(--fs-md);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s-2);
  }
  .progress {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
    font-size: var(--fs-sm);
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
</style>
