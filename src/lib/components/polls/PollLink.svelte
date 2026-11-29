<!--
  PollLink: where the audience votes. The code (large, mono), the short link with Copy, and the QR
  code (made locally by the core, the same one the graphics get) with Copy image (a 1024 px PNG,
  so it pastes crisply into slides).

  Props:
    poll: PollData
-->
<script lang="ts">
  import Copy from "lucide-svelte/icons/copy";
  import Button from "$lib/components/Button.svelte";
  import { pollQr } from "$lib/api/polls";
  import { copyWhenReady } from "$lib/clipboard";
  import { toasts } from "$lib/stores/toasts.svelte";
  import type { PollData } from "$lib/types";
  import { shortUrl } from "./model";

  let { poll }: { poll: PollData } = $props();

  let qr = $state("");
  $effect(() => {
    const url = poll.url;
    let live = true;
    pollQr(url).then(
      (u) => live && (qr = u),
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
      {#if qr}
        <Button size="sm" onclick={copyImage}>Copy QR image</Button>
      {/if}
    </div>
  </div>
  {#if qr}
    <img class="qr" src={qr} alt="QR code for {shortUrl(poll.url)}" width="144" height="144" />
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
    border-radius: var(--r-control);
    image-rendering: pixelated;
  }
</style>
