<!--
  The Dashboard's pre-show check (a lazy chunk): one card that says at a glance whether the show is
  ready. Rows come from `preshow.ts` (the rules); this component only gathers what Kinetra already
  knows and listens for changes while the Dashboard shows: browser sources per screen
  (`screen-viewers`), outputs, data sources, the Control API, MIDI (only with mappings), OSC and
  cloud backup. Nothing polls.

  Levels: ok = green dot, check = amber dot, broken = red error text with a warning icon (no red
  dot: red is on air). The server row carries the output server's URL (copy), port and LAN.

  Props: screens (the user's screens), status (the output server).
-->
<script lang="ts">
  import Copy from "lucide-svelte/icons/copy";
  import TriangleAlert from "lucide-svelte/icons/triangle-alert";
  import { on } from "$lib/api";
  import { getControls } from "$lib/api/controls";
  import { controlApiView, onControlApi } from "$lib/api/control-api";
  import { listSources } from "$lib/api/control-calls";
  import { listMidiDevices, onMidiDevices, onOscStatus, oscStatus, watchMidiDevices } from "$lib/api/midi";
  import { listOutputs, outputLimit as getOutputLimit } from "$lib/api/outputs";
  import IconButton from "$lib/components/IconButton.svelte";
  import TallyDot from "$lib/components/TallyDot.svelte";
  import { cloud } from "$lib/components/cloud/state.svelte";
  import { outdatedOf } from "$lib/components/output-server/outdated";
  import { preferencesLink } from "$lib/components/settings/open";
  import { openInBrowser } from "$lib/components/license/open";
  import { live } from "$lib/stores/live.svelte";
  import { prefs } from "$lib/stores/prefs.svelte";
  import { project } from "$lib/stores/project.svelte";
  import { copyUrl, hostPort } from "$lib/stores/output-server.svelte";
  import type {
    ControlApiView,
    LiveScreenView,
    MidiDevice,
    OscStatus,
    OutputLimitView,
    OutputStatus,
    ServerStatus,
    SourceSummary,
  } from "$lib/types";
  import { overall, preShowRows, type PreShowRow } from "./preshow";
  import { viewers } from "./viewers.svelte";

  let { screens, status }: { screens: LiveScreenView[]; status: ServerStatus | null } = $props();
  const uid = $props.id();

  let outputStatus = $state.raw<OutputStatus[]>([]);
  let outputLimit = $state.raw<OutputLimitView | null>(null);
  let sources = $state.raw<SourceSummary[]>([]);
  let controlApi = $state.raw<ControlApiView | null>(null);
  let osc = $state.raw<OscStatus | null>(null);
  let named = $state.raw<string[] | null>(null);
  let devices = $state.raw<MidiDevice[]>([]);
  /** Relative times ("2 min ago") follow the clock only when something else changes or the window
   *  gets focus: no timer. */
  let now = $state(Date.now());

  const quiet = () => {};

  $effect(() => cloud.watch());
  $effect(() => viewers.watch());
  $effect(() => {
    const offs = [
      on("outputs-changed", (v) => (outputStatus = v)),
      on("output-limit", (v) => (outputLimit = v)),
      on("source-changed", (s) => {
        const i = sources.findIndex((x) => x.id === s.id);
        sources = i < 0 ? [...sources, s] : sources.map((x) => (x.id === s.id ? s : x));
        now = Date.now();
      }),
      on("project-files-changed", (c) => {
        if (c.kind === "source") listSources().then((l) => (sources = l), quiet);
      }),
      onControlApi((v) => (controlApi = v)),
      onOscStatus((v) => (osc = v)),
    ];
    listOutputs().then((v) => (outputStatus = v), quiet);
    getOutputLimit().then((v) => (outputLimit = v), quiet);
    listSources().then((v) => (sources = v), quiet);
    controlApiView().then((v) => (controlApi = v), quiet);
    oscStatus().then((v) => (osc = v), quiet);
    return () => offs.forEach((off) => off());
  });

  // MIDI only when the project has mappings: then the device list is watched while this shows.
  $effect(() => {
    if (!project.current?.path) return;
    let alive = true;
    let watching = false;
    let off: (() => void) | null = null;
    getControls().then(
      (doc) => {
        if (!alive || doc.mappings.length === 0) return;
        named = [...new Set(doc.mappings.map((m) => m.source.device).filter((d): d is string => !!d))];
        off = onMidiDevices((d) => (devices = d));
        watching = true;
        watchMidiDevices(true).catch(quiet);
        listMidiDevices().then((d) => (devices = d), quiet);
      },
      quiet,
    );
    return () => {
      alive = false;
      off?.();
      if (watching) watchMidiDevices(false).catch(quiet);
    };
  });

  const lanOn = $derived(project.current?.settings.lanAccess ?? false);
  const rows = $derived(
    preShowRows({
      now,
      server: status,
      lanOn,
      screens,
      viewers: viewers.counts,
      outputs: prefs.value?.outputs ?? [],
      outputLimit,
      outputStatus,
      sources,
      controlApi,
      midi: named ? { devices, named } : null,
      osc,
      cloud: cloud.view,
    }),
  );
  const summary = $derived(overall(rows));
  const port = $derived(
    status && status.state !== "stopped" ? status.port : (project.current?.settings.port ?? 7770),
  );

  // Outdated browser sources: the existing notice (names the screens, says what to update).
  const outdated = $derived(outdatedOf(status));
  let Outdated = $state<typeof import("$lib/components/output-server/OutdatedBrowsers.svelte").default | null>(null);
  $effect(() => {
    if (!outdated.length || Outdated) return;
    void import("$lib/components/output-server/OutdatedBrowsers.svelte").then((m) => (Outdated = m.default), quiet);
  });
  const screenName = (id: string) => live.screens.get(id)?.screen.name ?? null;

  function act(row: PreShowRow, e: MouseEvent) {
    const a = row.action;
    if (!a) return;
    if (a.kind === "copy") void copyUrl(a.url);
    else if (a.kind === "prefs") preferencesLink(a.section)(e);
    else if (a.href.startsWith("https://")) void openInBrowser(a.href);
  }
</script>

<svelte:window onfocus={() => (now = Date.now())} />

<section class="card" aria-labelledby="{uid}-h">
  <header class="head">
    <h2 id="{uid}-h" class="section-label">Pre-show check</h2>
    <span class="overall" role="status">
      <TallyDot state={summary.ready ? "preview" : "warning"} />{summary.text}
    </span>
  </header>
  <ul class="rows">
    {#each rows as row (row.id)}
      <li class="row" data-row={row.id} data-level={row.level}>
        <span class="mark">
          {#if row.level === "broken"}
            <TriangleAlert size={14} aria-label="Problem" />
          {:else}
            <TallyDot state={row.level === "ok" ? "preview" : "warning"} label={row.level === "ok" ? "OK" : "Check"} />
          {/if}
        </span>
        <span class="label">{row.label}</span>
        <span class="reason" class:err={row.level === "broken"}>{row.reason}</span>
        <span class="act">
          {#if row.id === "server" && row.action?.kind === "copy"}
            {@const url = row.action.url}
            <span class="url mono" title={url}>{hostPort(url)}</span>
            <IconButton label="Copy server URL" size="sm" tooltip="left" onclick={() => copyUrl(url)}>
              <Copy size={14} />
            </IconButton>
          {:else if row.id === "server"}
            <span class="url mono">Port {port}</span>
          {:else if row.action?.kind === "href" && !row.action.href.startsWith("https://")}
            <a class="link vf" href={row.action.href}>{row.action.label}</a>
          {:else if row.action}
            <button type="button" class="link vf" onclick={(e) => act(row, e)}>{row.action.label}</button>
          {/if}
        </span>
      </li>
    {/each}
  </ul>
  {#if outdated.length && Outdated}<Outdated list={outdated} nameOf={screenName} />{/if}
  <a class="more vf" href="/settings#server" onclick={preferencesLink("server")}>Server settings</a>
</section>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
    padding: var(--s-3) var(--s-4);
    border-radius: var(--r-panel);
    background: var(--surface-1);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-3);
  }
  .head h2 {
    margin: 0;
  }
  .overall {
    display: inline-flex;
    align-items: center;
    gap: var(--s-2);
    font-weight: 600;
  }
  .rows {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .row {
    display: grid;
    grid-template-columns: 16px minmax(8rem, 14rem) minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--s-3);
    min-height: var(--row-h);
    border-top: 1px solid var(--line);
  }
  .row:first-child {
    border-top: 0;
  }
  .mark {
    display: inline-flex;
    justify-content: center;
    color: var(--danger);
  }
  .label {
    min-width: 0;
    overflow: hidden;
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .reason {
    min-width: 0;
    overflow: hidden;
    color: var(--text-muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .reason.err {
    color: var(--danger);
  }
  .act {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    justify-self: end;
  }
  .url {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .link {
    padding: 0 var(--s-1);
    border: 0;
    border-radius: var(--r-sm);
    background: none;
    color: var(--accent-text);
    font: inherit;
    font-size: var(--fs-sm);
    text-decoration: none;
    white-space: nowrap;
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  .more {
    align-self: flex-start;
    color: var(--accent-text);
    font-size: var(--fs-sm);
    text-decoration: none;
  }
  .more:hover {
    text-decoration: underline;
  }
  @container dash (max-width: 560px) {
    .row {
      grid-template-columns: 16px minmax(0, 1fr) auto;
    }
    .reason {
      grid-column: 2 / 4;
      grid-row: 2;
      padding-bottom: var(--s-1);
    }
  }
</style>
