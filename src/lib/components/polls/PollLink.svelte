<!--
  PollLink: where the audience votes. The code (large, mono), the short link with Copy, and the QR
  code (made locally by the core, the same one the graphics get) with Copy image (a 1024 px PNG,
  so it pastes crisply into slides). The QR's square and its button are there from the first frame
  (the code arrives a moment later from the core; codes already made are kept for the session),
  so nothing moves when it does.

  Props:
    poll: PollData
-->
<script lang="ts" module>
  /** Voting link → QR image (a data URL), made once per session. */
  const made = new Map<string, string>();
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import Copy from "lucide-svelte/icons/copy";
  import Button from "$lib/components/Button.svelte";
  import { pollQr } from "$lib/api/polls";
  import { copyWhenReady } from "$lib/clipboard";
  import { toasts } from "$lib/stores/toasts.svelte";
  import type { PollData } from "$lib/types";
  import { shortUrl } from "./model";

  let { poll }: { poll: PollData } = $props();

  // The starting value only (a code made earlier); the effect follows the poll from then on.
  let qr = $state(untrack(() => made.get(poll.url)) ?? "");
  $effect(() => {
    const url = poll.url;
    const known = made.get(url);
    if (known) {
      qr = known;
      return;
    }
    qr = "";
    let live = true;
    pollQr(url).then(
      (u) => {
        made.set(url, u);
        if (live) qr = u;
      },
      () => live && (qr = ""),
    );
    return () => (live = false);
  });

  async function copyLink() {
    try {
      await navigator.clipboard.writeText(poll.url);
      toasts.push({ kind: "success", message: "Voting link copied" });
    } catch {
      toasts.push({ kind: "error", message: "Couldn't copy the link" });
    }
  }

  /** The QR code as a 1024 px PNG. */
  async function qrPng(): Promise<Blob> {
    const img = new Image();
    img.src = qr;
    await img.decode();
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 1024;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("no canvas");
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(img, 0, 0, 1024, 1024);
    const blob = await new Promise<Blob | null>((r) => canvas.toBlob(r, "image/png"));
    if (!blob) throw new Error("no image");
    return blob;
  }

  /** The write starts inside the click and takes the image once drawn (macOS refuses a later one). */
  function copyImage() {
    copyWhenReady("image/png", qrPng()).then(
      () => toasts.push({ kind: "success", message: "QR code copied" }),
      () => toasts.push({ kind: "error", message: "Couldn't copy the QR code" }),
    );
  }
</script>

<section class="link" aria-label="Voting link">
  <div class="text">
    <span class="section-label">Vote at</span>
    <span class="code mono" aria-label="Code {poll.code.split('').join(' ')}">{poll.code}</span>
    <span class="url mono">{shortUrl(poll.url)}</span>
    <div class="actions">
      <Button size="sm" onclick={copyLink}>
        {#snippet icon()}<Copy size={14} />{/snippet}
        Copy link
      </Button>
      <Button size="sm" disabled={!qr} onclick={copyImage}>Copy QR image</Button>
    </div>
  </div>
  {#if qr}
    <img class="qr" src={qr} alt="QR code for {shortUrl(poll.url)}" width="144" height="144" />
  {:else}
    <span class="qr" aria-hidden="true"></span>
  {/if}
</section>

<style>
  .link {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-4);
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
    min-width: 0;
  }
  .code {
    font-size: 28px;
    font-weight: 600;
    letter-spacing: 0.08em;
  }
  .url {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s-2);
    margin-top: var(--s-2);
  }
  .qr {
    flex: none;
    width: 144px;
    height: 144px;
    border-radius: var(--r-control);
    image-rendering: pixelated;
  }
</style>
