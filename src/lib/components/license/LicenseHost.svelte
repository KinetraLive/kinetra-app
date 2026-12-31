<!--
  Everything licensing shows by itself (main window, mounted once on <body> by load.ts):
  - the first-launch Welcome screen;
  - sign-in progress started elsewhere (a modal with the code);
  - a quiet notice bar: reduced mode, a change waiting for the show to end, a wrong clock, a
    license that couldn't be saved;
  - "Pro is active on <computer>. Move Pro here?" and the seats-full choices;
  - the Pro trial popups (started, ends soon, ended; each once, never while on air);
  - the Beta Ended screen (signed end message), only when nothing is on air: beta and canary
    builds stay blocked there ("Download the stable version"); stable builds can Continue (Free);
  - on Kinetra Free, a quiet notice when outputs didn't start at launch because of the plan's
    output limit ("Kinetra Free runs 1 output at a time, so Stage didn't start."), with Upgrade to
    Pro and Dismiss; never a dialog.
  Display only: the core decides and gates; nothing here sets license state.
-->
<script lang="ts">
  import Button from "$lib/components/Button.svelte";
  import { cloudLinks, licenseActivate, licenseDeactivate, licenseMoveHere, licenseTrialDismiss, signInCancel } from "$lib/api/license";
  import { toasts } from "$lib/stores/toasts.svelte";
  import { trialCopy } from "./trial";
  import { openInBrowser } from "./open";
  import { cloudMessage, saveFailedText } from "./messages";
  import { on, openPreferences } from "$lib/api";
  import { outputLimit } from "$lib/api/outputs";
  import { coverNotice, coveringRefusals, notStartedNotice } from "$lib/components/outputs/limit";
  import { prefs } from "$lib/stores/prefs.svelte";
  import type { OutputLimitView } from "$lib/types";
  import AiJobsChip from "$lib/components/ai/AiJobsChip.svelte";
  import SignInCode from "./SignInCode.svelte";
  import Welcome from "./Welcome.svelte";
  import { license } from "./state.svelte";

  const v = $derived(license.view);

  /** The bar's text, or null. */
  const notice = $derived.by(() => {
    if (!v) return null;
    if (v.notice?.kind === "clockWrong") {
      const m = Math.abs(v.notice.minutes);
      const off = m >= 120 ? `${Math.round(m / 60)} hours` : `${m} min`;
      return `Your computer's date or time is wrong (${off} off). Fix it so Kinetra can check your license.`;
    }
    if (v.notice?.kind === "saveFailed") return saveFailedText(v.notice);
    if (v.pending) {
      const why =
        v.status === "expired"
          ? v.plan === "trial"
            ? "Your Pro trial ended."
            : "Your Pro subscription ended."
          : v.status === "revoked"
            ? "Your license was revoked. Contact hello@kinetra.live."
            : "Your license changed.";
      return `${why} Kinetra keeps running until you end the show.`;
    }
    if (v.status === "reduced") return "Kinetra needs to connect to check your license. Pro features are limited until it does.";
    if (v.status === "clockTampered") return "Your computer's clock is behind. Pro features return after Kinetra connects.";
    return null;
  });

  const blocked = $derived(v?.upgradeBlocked ?? null);
  /** The blocked license's name ("Kinetra Team"), "Pro" until the server names it. */
  const blockedName = $derived(v?.licenses.find((l) => l.id === blocked?.license_id)?.plan_name?.trim() || "Pro");
  const blockedKey = $derived(blocked ? blocked.activations.map((a) => a.id).join(",") : "");
  const showMove = $derived(!!blocked && blocked.activations.length > 0 && license.dismissed.movePro !== blockedKey);

  const seats = $derived(v?.notice?.kind === "seatsFull" ? v.notice : null);
  const seatsKey = $derived(seats ? seats.code + seats.activations.map((a) => a.id).join(",") : "");
  const showSeats = $derived(!!seats && license.dismissed.seats !== seatsKey);

  const beta = $derived(v?.beta?.ended && !v.onAir && !license.dismissed.beta ? v.beta : null);

  /** The trial popup due now; waits behind the welcome, sign-in and the other dialogs. */
  let closedTrial = $state<string | null>(null);
  const trialKind = $derived(
    v?.trial?.show && v.trial.show !== closedTrial && !v.welcome && v.signin.state === "idle" && !beta && !showMove && !showSeats
      ? v.trial.show
      : null,
  );
  const trial = $derived(trialKind && v?.trial ? trialCopy(v.trial) : null);
  let trialCard = $state<HTMLElement | null>(null);
  $effect(() => {
    if (trial) trialCard?.querySelector<HTMLElement>("[data-trial-close]")?.focus();
  });

  function closeTrial(upgrade = false) {
    const kind = trialKind;
    if (!kind) return;
    closedTrial = kind;
    if (upgrade) void cloudLinks().then((l) => openInBrowser(l.billing));
    licenseTrialDismiss(kind).catch((e) => {
      closedTrial = null;
      toasts.push({ kind: "error", message: `Couldn't close the message: ${cloudMessage(e)}` });
    });
  }

  /** The plan's output limit: outputs held back at launch get a quiet notice (until dismissed). */
  let limit = $state.raw<OutputLimitView | null>(null);
  let limitDismissed = $state<string | null>(null);
  $effect(() => {
    const off = on("output-limit", (x) => (limit = x));
    outputLimit().then(
      (x) => (limit = x),
      () => {},
    );
    return off;
  });
  const outputsNotice = $derived(notStartedNotice(limit));
  const showOutputsNotice = $derived(!!outputsNotice && limitDismissed !== outputsNotice && !v?.welcome);
  const upgradeOutputs = () => void cloudLinks().then((l) => openInBrowser(l.billing));

  /** Outputs held back so they don't cover Kinetra (any plan): Turn on asks first, like
   * everywhere; several open Preferences › Outputs. */
  let coverDismissed = $state<string | null>(null);
  const coverText = $derived(coverNotice(limit));
  const covering = $derived(coveringRefusals(limit));
  const showCover = $derived(!!coverText && coverDismissed !== coverText && !v?.welcome);
  async function turnOnCovered() {
    if (covering.length !== 1) return void openPreferences("outputs");
    const r = covering[0];
    const [{ confirmCover }, { patchOutput }] = await Promise.all([import("$lib/components/outputs/cover"), import("$lib/components/outputs/labels")]);
    if (!(await confirmCover(r.id, r.name))) return;
    const p = prefs.value;
    if (!p?.outputs) return;
    try {
      await prefs.update({ ...p, outputs: patchOutput(p.outputs, r.id, { enabled: true }) });
    } catch (e) {
      toasts.push({ kind: "error", message: `Couldn't turn on ${r.name}: ${cloudMessage(e)}` });
    }
  }

  let busy = $state(false);
  async function act(label: string, f: () => Promise<void>) {
    busy = true;
    await license.run(label, f);
    busy = false;
  }
  const name = (n: string | null) => n || "another computer";
</script>

{#if v?.welcome}
  <Welcome signin={v.signin} />
{:else if v && v.signin.state !== "idle"}
  <div class="scrim" role="dialog" aria-modal="true" aria-label="Sign in to Kinetra">
    <div class="card">
      <h2>Sign in to Kinetra</h2>
      <SignInCode signin={v.signin} onretry={() => void license.signIn()} oncancel={() => void signInCancel()} />
    </div>
  </div>
{/if}

{#if beta}
  <div class="beta" role="dialog" aria-modal="true" aria-labelledby="beta-title">
    <div class="beta-body">
      {#each beta.endMessage as line, i (i)}
        {#if i === 0}<h1 id="beta-title">{line}</h1>{:else}<p>{line}</p>{/if}
      {/each}
      {#if beta.blocking}
        <Button variant="primary" onclick={() => void cloudLinks().then((l) => openInBrowser(l.download))}>Download the stable version</Button>
      {:else}
        <Button onclick={() => (license.dismissed.beta = true)}>Continue</Button>
      {/if}
    </div>
  </div>
{/if}

{#if trial}
  <div
    class="scrim"
    role="dialog"
    aria-modal="true"
    aria-labelledby="trial-title"
    aria-describedby="trial-body"
    tabindex="-1"
    onkeydown={(e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        closeTrial();
      }
    }}
  >
    <div class="card" bind:this={trialCard}>
      <h2 id="trial-title">{trial.title}</h2>
      <p id="trial-body" class="muted">{trial.body}</p>
      <div class="row">
        {#if trial.upgrade}
          <Button variant="primary" onclick={() => closeTrial(true)}>Upgrade to Pro</Button>
          <Button variant="ghost" data-trial-close onclick={() => closeTrial()}>{trial.close}</Button>
        {:else}
          <Button variant="primary" data-trial-close onclick={() => closeTrial()}>{trial.close}</Button>
        {/if}
      </div>
    </div>
  </div>
{/if}

{#if showMove && blocked}
  <div class="scrim" role="dialog" aria-modal="true" aria-labelledby="move-title">
    <div class="card">
      {#if blocked.activations.length === 1}
        <h2 id="move-title">{blockedName} is active on {name(blocked.activations[0].machine_name)}. Move {blockedName} here?</h2>
        <p class="muted">{blockedName} stops on that computer; it keeps the free license.</p>
        <div class="row">
          <Button variant="primary" disabled={busy} onclick={() => void act(`Couldn't move ${blockedName}`, () => licenseMoveHere(blocked.activations[0].id))}>
            Move {blockedName} here
          </Button>
          <Button variant="ghost" onclick={() => (license.dismissed.movePro = blockedKey)}>Not now</Button>
        </div>
      {:else}
        <h2 id="move-title">{blockedName} is in use on other computers. Move it here?</h2>
        <ul>
          {#each blocked.activations as a (a.id)}
            <li>
              <span>{name(a.machine_name)}</span>
              <Button size="sm" disabled={busy} onclick={() => void act(`Couldn't move ${blockedName}`, () => licenseMoveHere(a.id))}>Move {blockedName} here</Button>
            </li>
          {/each}
        </ul>
        <div class="row"><Button variant="ghost" onclick={() => (license.dismissed.movePro = blockedKey)}>Not now</Button></div>
      {/if}
    </div>
  </div>
{/if}

{#if showSeats && seats}
  <div class="scrim" role="dialog" aria-modal="true" aria-labelledby="seats-title">
    <div class="card">
      {#if seats.code === "backup_in_use"}
        <h2 id="seats-title">This license already has a backup computer</h2>
      {:else if seats.code === "backup_not_included"}
        <h2 id="seats-title">This plan doesn't include a backup computer</h2>
        {#if seats.activations.length > 0}<p class="muted">Free a computer to use this one instead.</p>{/if}
      {:else}
        <h2 id="seats-title">All computers on this license are in use</h2>
      {/if}
      <ul>
        {#each seats.activations as a (a.id)}
          <li>
            <span>{name(a.machine_name)}{a.slot === "backup" ? " (backup)" : ""}</span>
            <Button
              size="sm"
              variant="danger"
              disabled={busy}
              onclick={() =>
                void act("Couldn't switch computers", async () => {
                  await licenseDeactivate(a.id);
                  await licenseActivate(seats.code === "backup_in_use" ? "backup" : "main");
                })}
            >
              Deactivate and use this computer
            </Button>
          </li>
        {/each}
      </ul>
      <div class="row">
        {#if seats.backup}
          <Button disabled={busy} onclick={() => void act("Couldn't use this computer as backup", () => licenseActivate("backup"))}>Use as backup</Button>
        {/if}
        <Button variant="ghost" onclick={() => (license.dismissed.seats = seatsKey)}>Not now</Button>
      </div>
    </div>
  </div>
{/if}

<AiJobsChip />

{#if (notice && !v?.welcome) || showOutputsNotice || showCover}
  <div class="notices">
    {#if showCover}
      <div class="notice outputs" role="status" data-outputs-covering>
        <span>{coverText}</span>
        <Button variant="primary" size="sm" onclick={() => void turnOnCovered()}>{covering.length === 1 ? "Turn on" : "Show outputs"}</Button>
        <Button variant="ghost" size="sm" onclick={() => (coverDismissed = coverText)}>Dismiss</Button>
      </div>
    {/if}
    {#if showOutputsNotice}
      <div class="notice outputs" role="status" data-outputs-not-started>
        <span>{outputsNotice}</span>
        <Button variant="primary" size="sm" onclick={upgradeOutputs}>Upgrade to Pro</Button>
        <Button variant="ghost" size="sm" onclick={() => (limitDismissed = outputsNotice)}>Dismiss</Button>
      </div>
    {/if}
    {#if notice && !v?.welcome}<div class="notice" role="status">{notice}</div>{/if}
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 950;
    display: grid;
    place-items: center;
    padding: var(--s-6);
    background: color-mix(in srgb, var(--bg) 70%, transparent);
  }
  .card {
    display: grid;
    gap: var(--s-3);
    width: min(460px, 100%);
    padding: var(--s-5);
    border-radius: var(--r-panel);
    background: var(--surface-1);
    box-shadow: inset 0 0 0 1px var(--line);
  }
  h2 {
    margin: 0;
    font-family: var(--font-heading);
    font-size: var(--fs-lg);
    font-weight: 600;
  }
  p {
    margin: 0;
  }
  .muted {
    color: var(--text-muted);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s-2);
  }
  ul {
    display: grid;
    gap: var(--s-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-3);
  }
  .beta {
    position: fixed;
    inset: 0;
    z-index: 980;
    display: grid;
    place-items: center;
    background: var(--bg);
  }
  .beta-body {
    display: grid;
    justify-items: center;
    gap: var(--s-3);
    text-align: center;
  }
  .beta h1 {
    margin: 0;
    font-family: var(--font-heading);
    font-size: var(--fs-title);
    font-weight: 600;
  }
  .beta p {
    color: var(--text-muted);
    font-size: var(--fs-lg);
  }
  .notices {
    position: fixed;
    bottom: var(--s-4);
    left: 50%;
    z-index: 800;
    display: grid;
    justify-items: center;
    gap: var(--s-2);
    max-width: min(720px, calc(100vw - 32px));
    transform: translateX(-50%);
  }
  .notice {
    padding: var(--s-2) var(--s-3);
    border-radius: var(--r-control);
    background: var(--surface-2);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--text);
    font-size: var(--fs-sm);
  }
  .notice.outputs {
    display: flex;
    align-items: center;
    gap: var(--s-2);
  }
  .notice.outputs span {
    margin-right: var(--s-1);
  }
</style>
