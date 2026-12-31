<!--
  Preferences › Outputs (a lazy chunk; per machine, works without a project): the display map
  with "Identify displays", then the outputs with "Add output". While this section is shown the
  core watches for display changes (`watchDisplays`, counted; released on leave), so plugging a
  display in or out updates the map and the Display choices at once. Outputs are saved through
  the prefs store (optimistic; the core clamps and reconciles the windows). Status follows
  `outputs-changed`. Screens come from the open project (none: "Open a project to choose a
  screen"). Windows and macOS; NDI® outputs only where `ndiInfo` says they're available
  (Windows); DeckLink outputs where `decklinkInfo` says so (Windows; on a Mac the cards are listed
  with "DeckLink output on Mac needs the Mac capture"). Without Blackmagic Desktop Video the
  DeckLink part says so with Blackmagic's link and no Add button. The plan's output limit
  (`outputLimit`, `output-limit`): "1 of 2 in use" in the header, and under an output the limit
  kept off, why (turned on above the limit, or didn't start). No props.
-->
<script lang="ts">
  import ExternalLink from "lucide-svelte/icons/external-link";
  import Hint from "$lib/components/Hint.svelte";
  import HelpTip from "$lib/components/HelpTip.svelte";
  const NONE_HELP = "Show a screen on a display, as fill or key, or send it over NDI®.";
  import Plus from "lucide-svelte/icons/plus";
  import TriangleAlert from "lucide-svelte/icons/triangle-alert";
  import { onMount } from "svelte";
  import { on, toAppError } from "$lib/api";
  import { decklinkInfo, identifyDisplays, listOutputs, ndiInfo, outputLimit, outputTestPattern, watchDisplays } from "$lib/api/outputs";
  import { cloudLinks } from "$lib/api/license";
  import { openInBrowser } from "$lib/components/license/open";
  import { inUse, limitParts, refusalOf } from "$lib/components/outputs/limit";
  import { confirmCover } from "$lib/components/outputs/cover";
  import { listScreenDocs } from "$lib/api/screens";
  import Button from "$lib/components/Button.svelte";
  import SettingsSection from "$lib/components/SettingsSection.svelte";
  import AdvancedHint from "$lib/components/AdvancedHint.svelte";
  import { canAddDeckLink, canAddNdi, newDeckLinkOutput, newNdiOutput, newOutput } from "$lib/components/outputs/model";
  import { FEEDBACK_URL, NDI_TRADEMARK, NDI_URL, openExternal, openScreenRecording } from "$lib/components/outputs/ndi-links";
  import { isAdvanced } from "$lib/stores/mode.svelte";
  import { prefs } from "$lib/stores/prefs.svelte";
  import { project } from "$lib/stores/project.svelte";
  import { toasts } from "$lib/stores/toasts.svelte";
  import { OUTPUTS_MAX, type DeckLinkInfo, type DisplayInfo, type NdiInfo, type OutputConfig, type OutputLimitView, type OutputStatus, type TestPattern } from "$lib/types";
  import DeckLinkOutputRow from "../outputs/DeckLinkOutputRow.svelte";
  import DisplayMap from "../outputs/DisplayMap.svelte";
  import NdiOutputRow from "../outputs/NdiOutputRow.svelte";
  import OutputRow from "../outputs/OutputRow.svelte";

  let displays = $state.raw<readonly DisplayInfo[]>([]);
  let loaded = $state(false);
  let status = $state.raw<readonly OutputStatus[]>([]);
  let screens = $state.raw<readonly { id: string; name: string }[] | null>(null);
  let identifying = $state(false);
  let ndi = $state.raw<NdiInfo | null>(null);
  let decklink = $state.raw<DeckLinkInfo | null>(null);
  let refreshing = $state(false);
  let limit = $state.raw<OutputLimitView | null>(null);

  function upgrade(e: MouseEvent) {
    e.preventDefault();
    void cloudLinks().then((l) => openInBrowser(l.billing));
  }

  async function askDeckLink() {
    refreshing = true;
    try {
      decklink = await decklinkInfo();
    } catch (e) {
      toasts.push({ kind: "error", message: `Couldn't list the DeckLink devices: ${toAppError(e).message}` });
    } finally {
      refreshing = false;
    }
  }

  const outputs = $derived<readonly OutputConfig[]>(prefs.value?.outputs ?? []);

  onMount(() => {
    const offDisplays = on("displays-changed", (d) => {
      displays = d;
      loaded = true;
    });
    const offStatus = on("outputs-changed", (s) => (status = s));
    const offLimit = on("output-limit", (v) => (limit = v));
    outputLimit().then(
      (v) => (limit = v),
      () => {},
    );
    watchDisplays(true).then(
      (d) => {
        displays = d;
        loaded = true;
      },
      () => (loaded = true),
    );
    listOutputs().then(
      (s) => (status = s),
      () => {},
    );
    const askNdi = () =>
      ndiInfo().then(
        (i) => (ndi = i),
        () => {},
      );
    void askNdi();
    void askDeckLink();
    // Back from installing the NDI® Runtime or Desktop Video: asking again also starts outputs that
    // waited for it.
    const onFocus = () => {
      if (ndi && (!ndi.installed || ndi.screenRecording === false)) void askNdi();
      if (decklink && !decklink.installed) void askDeckLink();
    };
    window.addEventListener("focus", onFocus);
    return () => {
      window.removeEventListener("focus", onFocus);
      offDisplays();
      offStatus();
      offLimit();
      void watchDisplays(false).catch(() => {});
    };
  });

  // The open project's screens (none without a project).
  $effect(() => {
    const open = !!project.current;
    let alive = true;
    if (!open) screens = null;
    else
      listScreenDocs().then(
        (list) => alive && (screens = list.map((s) => ({ id: s.id, name: s.name }))),
        () => alive && (screens = []),
      );
    return () => {
      alive = false;
    };
  });

  async function save(next: OutputConfig[]) {
    const p = prefs.value;
    if (!p) return;
    try {
      await prefs.update({ ...p, outputs: next.length > 0 ? next : undefined });
    } catch (e) {
      toasts.push({ kind: "error", message: `Couldn't save the output: ${toAppError(e).message}` });
    }
  }

  /** "Turn on" next to an output held back so it doesn't cover Kinetra: the same warning. */
  async function turnOnCovered(e: MouseEvent, o: OutputConfig) {
    e.preventDefault();
    if (!(await confirmCover(o.id, o.name))) return;
    const now = prefs.value?.outputs ?? outputs;
    void save(now.map((x) => (x.id === o.id ? { ...x, enabled: true } : x)));
  }

  function add() {
    const o = newOutput(outputs, displays, screens?.[0]?.id ?? null);
    if (o) void save([...outputs, o]);
  }

  function addNdi() {
    if (!ndi) return;
    const o = newNdiOutput(outputs, screens?.[0] ?? null, ndi.defaultRate);
    if (o) void save([...outputs, o]);
  }

  function addDeckLink() {
    if (!decklink) return;
    const o = newDeckLinkOutput(outputs, screens?.[0] ?? null, decklink.devices, decklink.defaultMode);
    if (o) void save([...outputs, o]);
  }

  const hasNdi = $derived(outputs.some((o) => o.kind === "ndi"));
  const hasDeckLink = $derived(outputs.some((o) => o.kind === "decklink"));
  // Devices found but outputs can't run here (a Mac), or a listing problem.
  const deckLinkNote = $derived(decklink?.message ?? null);

  async function pattern(id: string, p: TestPattern | null) {
    // Pressed at once; `outputs-changed` confirms.
    status = status.some((s) => s.id === id)
      ? status.map((s) => (s.id === id ? { ...s, pattern: p } : s))
      : [...status, { id, state: "off", displayId: null, frameLocked: null, pattern: p, message: null }];
    try {
      await outputTestPattern(id, p);
    } catch (e) {
      toasts.push({ kind: "error", message: `Couldn't show the test pattern: ${toAppError(e).message}` });
      listOutputs().then(
        (s) => (status = s),
        () => {},
      );
    }
  }

  async function identify() {
    identifying = true;
    try {
      await identifyDisplays();
    } catch (e) {
      toasts.push({ kind: "error", message: `Couldn't identify the displays: ${toAppError(e).message}` });
    } finally {
      identifying = false;
    }
  }
</script>

<SettingsSection title="Displays">
  {#snippet actions()}
    <Button size="sm" disabled={displays.length === 0} loading={identifying} onclick={() => void identify()}>Identify displays</Button>
  {/snippet}
  {#if loaded && displays.length === 0}
    <p class="empty">No displays found.</p>
  {:else}
    <DisplayMap {displays} {outputs} {status} />
  {/if}
</SettingsSection>

<SettingsSection title="Outputs">
  {#snippet actions()}
    {#if limit && outputs.length > 0}<span class="in-use tnum" data-outputs-in-use>{inUse(limit)}</span>{/if}
    <Button size="sm" disabled={outputs.length >= OUTPUTS_MAX || displays.length === 0} onclick={add}>
      {#snippet icon()}<Plus size={14} />{/snippet}
      Add output
    </Button>
    {#if ndi?.available}
      <Button size="sm" disabled={!canAddNdi(outputs)} onclick={addNdi}>
        {#snippet icon()}<Plus size={14} />{/snippet}
        Add NDI® output
      </Button>
    {/if}
    {#if decklink?.offered && decklink.available && decklink.installed}
      <Button size="sm" disabled={!canAddDeckLink(outputs) || decklink.devices.length === 0} onclick={addDeckLink}>
        {#snippet icon()}<Plus size={14} />{/snippet}
        Add DeckLink output
      </Button>
    {/if}
  {/snippet}
  {#if outputs.length === 0}
    <p class="empty">No outputs yet.<HelpTip text={NONE_HELP} /></p>
    <Hint text={NONE_HELP} />
  {:else}
    <ul class="list" aria-label="Outputs">
      {#each outputs as o (o.id)}
        {#if o.kind === "decklink"}
          <DeckLinkOutputRow
            output={o}
            {outputs}
            status={status.find((s) => s.id === o.id)}
            {screens}
            devices={decklink?.devices ?? []}
            downloadUrl={decklink?.downloadUrl ?? ""}
            onsave={(next) => void save(next)}
          />
        {:else if o.kind === "ndi"}
          <NdiOutputRow
            output={o}
            {outputs}
            status={status.find((s) => s.id === o.id)}
            {screens}
            downloadUrl={ndi?.downloadUrl ?? NDI_URL}
            onsave={(next) => void save(next)}
          />
        {:else}
          <OutputRow
            output={o}
            {outputs}
            status={status.find((s) => s.id === o.id)}
            {displays}
            {screens}
            onsave={(next) => void save(next)}
            onpattern={(p) => void pattern(o.id, p)}
          />
        {/if}
        {@const refused = refusalOf(limit, o.id)}
        {#if refused && limit}
          {@const words = limitParts(limit)}
          <li class="limit" role="status" data-output-limit={refused.reason}>
            <TriangleAlert size={14} aria-hidden="true" />
            <span>
              {#if refused.reason === "cover"}Didn't start, so it doesn't cover Kinetra. <a class="link" href="#turn-on" onclick={(e) => void turnOnCovered(e, o)}>Turn on</a>{:else if refused.reason === "start" && !limit.free}Didn't start when Kinetra opened. Turn it on to start it.{:else}{#if refused.reason === "start"}{"Didn't start. "}{/if}{words.lead}{#if limit.upgradeTo}, or <a class="link" href="#upgrade" onclick={upgrade}>upgrade to Pro</a> for up to {limit.upgradeTo}{/if}.{/if}
            </span>
          </li>
        {/if}
      {/each}
    </ul>
  {/if}
  {#if hasNdi || ndi?.available || ndi?.note}
    <div class="ndi-foot">
      {#if hasNdi && !isAdvanced()}<AdvancedHint feature="More NDI® settings" />{/if}
      {#if ndi && !ndi.installed}
        <p class="note">
          NDI® outputs need the free NDI® Runtime.
          <a class="link" href={ndi.downloadUrl} onclick={(e) => void openExternal(e, ndi!.downloadUrl)}>Download</a>
        </p>
      {/if}
      {#if ndi?.note}
        <p class="note">{ndi.note}</p>
      {/if}
      {#if ndi?.available && ndi.screenRecording === false}
        <p class="note">
          Screen Recording is off for Kinetra.
          <a class="link" href="#screen-recording" onclick={(e) => void openScreenRecording(e)}>Open System Settings</a>
        </p>
      {/if}
      <p class="note">{NDI_TRADEMARK}</p>
    </div>
  {/if}
</SettingsSection>

{#if decklink?.offered && (decklink.available || decklink.installed || hasDeckLink || decklink.message)}
  <SettingsSection title="DeckLink" keep description="Experimental">
    {#snippet actions()}
      <a class="link feedback" href={FEEDBACK_URL} onclick={(e) => void openExternal(e, FEEDBACK_URL)}>
        Send feedback <ExternalLink size={12} aria-hidden="true" />
      </a>
      {#if decklink?.installed && decklink.available}
        <Button size="sm" loading={refreshing} onclick={() => void askDeckLink()}>Refresh</Button>
      {/if}
    {/snippet}
    <div class="dl" data-decklink>
      {#if !decklink.available}
        <!-- This computer can't play DeckLink outputs (a Mac without Apple silicon or macOS 14). -->
        <p class="note" data-decklink-unsupported>{deckLinkNote}</p>
      {:else if !decklink.installed}
        <p class="note" data-decklink-missing>
          Blackmagic Desktop Video is not installed.
          <a class="link" href={decklink.downloadUrl} onclick={(e) => void openExternal(e, decklink!.downloadUrl)}>Download</a>
        </p>
      {:else if decklink.devices.length === 0}
        <p class="note">No DeckLink devices found.</p>
      {:else}
        <ul class="devices" aria-label="DeckLink devices">
          {#each decklink.devices as d (d.id)}
            <li>
              <span class="dname">{d.name}</span>
              <span class="note">{[d.externalKeying && "External key", d.internalKeying && "Internal key"].filter(Boolean).join(" · ") || "Fill only"}</span>
            </li>
          {/each}
        </ul>
      {/if}
      {#if decklink.available && deckLinkNote}<p class="note">{deckLinkNote}</p>{/if}
    </div>
  </SettingsSection>
{/if}

<style>
  .list {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .in-use {
    color: var(--text-muted);
    font-size: var(--fs-sm);
    white-space: nowrap;
  }
  .limit {
    display: flex;
    gap: var(--s-2);
    align-items: baseline;
    padding: 0 0 var(--s-3) var(--s-5);
    color: var(--warning);
    font-size: var(--fs-sm);
  }
  .limit :global(svg) {
    flex: none;
    align-self: center;
  }
  .limit span {
    color: var(--text);
  }
  .empty {
    margin: 0;
    padding: var(--s-3) 0;
    border-top: 1px solid var(--line);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .ndi-foot {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
    padding-top: var(--s-2);
    border-top: 1px solid var(--line);
  }
  .note {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .link {
    color: var(--accent-text);
  }
  .feedback {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: var(--fs-sm);
    white-space: nowrap;
  }
  .dl {
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
    padding-top: var(--s-2);
    border-top: 1px solid var(--line);
  }
  .devices {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .devices li {
    display: flex;
    gap: var(--s-3);
    align-items: baseline;
    font-size: var(--fs-sm);
  }
</style>
