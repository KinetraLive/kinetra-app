<!--
  Preferences › Outputs: one Blackmagic DeckLink output (SDI / HDMI out of a card; Windows). The
  head: a Start / stop switch, the name, its status (a red TallyDot "Playing" while the card plays,
  muted "Stopped", amber for problems) and Delete. While it plays: the video mode, "Reference:
  locked / not locked / none" and the late / dropped frame counts. Below: Screen, Device, Keying
  (only the keyers the device has), Video mode (only the modes the device plays with that keying),
  Key level (internal key), Fill alpha (keyers), Auto-start.

  Props:
    output: OutputConfig            kind "decklink"
    outputs: OutputConfig[]         all of them (edits)
    status?: OutputStatus
    screens: { id, name }[] | null  null while no project is open
    devices: DeckLinkDevice[]       connected devices (empty without Desktop Video)
    downloadUrl: string             Blackmagic's support page
    onsave: (next: OutputConfig[]) => void
-->
<script lang="ts">
  import ExternalLink from "lucide-svelte/icons/external-link";
  import TriangleAlert from "lucide-svelte/icons/triangle-alert";
  import Button from "$lib/components/Button.svelte";
  import Segmented from "$lib/components/control/Segmented.svelte";
  import Select from "$lib/components/Select.svelte";
  import Switch from "$lib/components/Switch.svelte";
  import TallyDot from "$lib/components/TallyDot.svelte";
  import StageTag from "./StageTag.svelte";
  import {
    DECKLINK_DEFAULTS,
    deviceOptions,
    fitMode,
    keyingOptions,
    modeOptions,
    patchOutput,
    referenceText,
    removeOutput,
    statusLine,
    withDeckLink,
  } from "$lib/components/outputs/model";
  import { SCREEN_RECORDING_OFF, openExternal, openScreenRecording } from "$lib/components/outputs/ndi-links";
  import { toasts } from "$lib/stores/toasts.svelte";
  import type { DeckLinkDevice, DeckLinkKeying, DeckLinkMode, DeckLinkOutputSettings, OutputConfig, OutputStatus } from "$lib/types";

  type Props = {
    output: OutputConfig;
    outputs: readonly OutputConfig[];
    status?: OutputStatus;
    screens: readonly { id: string; name: string }[] | null;
    devices: readonly DeckLinkDevice[];
    downloadUrl: string;
    onsave: (next: OutputConfig[]) => void;
  };
  let { output: o, outputs, status, screens, devices, downloadUrl, onsave }: Props = $props();

  const uid = $props.id();
  const ALPHA = [
    { value: "straight", label: "Straight" },
    { value: "premultiplied", label: "Premultiplied" },
  ] as const;

  const line = $derived(statusLine(o, status));
  const dl = $derived<DeckLinkOutputSettings>(o.decklink ?? DECKLINK_DEFAULTS);
  const device = $derived(devices.find((d) => d.id === dl.device));
  const live = $derived(status?.state === "showing" ? status.decklink : undefined);
  let name = $derived(o.name);
  // A number input binds a number (null while empty).
  let level = $derived<number | null>(dl.keyLevel);

  const patch = (p: Partial<OutputConfig>) => onsave(patchOutput(outputs, o.id, p));
  const setDl = (p: Partial<DeckLinkOutputSettings>) => patch(withDeckLink(o, p));

  function rename() {
    const next = name.trim().slice(0, 40);
    if (!next) {
      name = o.name;
      return;
    }
    if (outputs.some((c) => c.id !== o.id && c.name.toLowerCase() === next.toLowerCase())) {
      toasts.push({ kind: "error", message: `There is already an output named “${next}”.` });
      name = o.name;
      return;
    }
    if (next !== o.name) patch({ name: next });
  }

  function chooseDevice(id: string) {
    const d = devices.find((x) => x.id === id);
    if (!d) return;
    // A keyer the new device lacks falls back to Fill only; the mode follows what it plays.
    const keying: DeckLinkKeying = keyingOptions(d).some((k) => k.value === dl.keying) ? dl.keying : "none";
    setDl({ device: d.id, deviceName: d.name, keying, mode: fitMode(d, keying, dl.mode) });
  }

  function chooseKeying(k: DeckLinkKeying) {
    setDl({ keying: k, mode: fitMode(device, k, dl.mode) });
  }

  function saveLevel() {
    const n = level == null ? NaN : Math.round(Number(level));
    if (!Number.isFinite(n)) {
      level = dl.keyLevel;
      return;
    }
    const v = Math.min(255, Math.max(0, n));
    level = v;
    if (v !== dl.keyLevel) setDl({ keyLevel: v });
  }

  const screenOptions = $derived.by(() => {
    if (!screens) return [{ value: "", label: "Open a project to choose a screen" }];
    const opts = [{ value: "", label: "No screen" }, ...screens.map((s) => ({ value: s.id, label: s.name }))];
    if (o.screenId && !screens.some((s) => s.id === o.screenId)) opts.push({ value: o.screenId, label: "Screen not found" });
    return opts;
  });
  const keyings = $derived(keyingOptions(device));
  const modes = $derived(modeOptions(device, dl.keying, dl.mode));
</script>

<li class="output" data-output={o.id} data-kind="decklink" aria-labelledby="{uid}-name">
  <div class="head">
    <Switch label="Play {o.name} on its DeckLink device" hideLabel checked={o.enabled} onchange={(on) => patch({ enabled: on })} />
    <span class="field vf vf-within name">
      <input
        id="{uid}-name"
        type="text"
        aria-label="Output name"
        maxlength="40"
        spellcheck="false"
        autocomplete="off"
        bind:value={name}
        onchange={rename}
        onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      />
    </span>
    <span class="kind">DeckLink</span>
    <StageTag label="Experimental" />
    <span class="status {line.tone}" role="status">
      {#if line.tone === "program" || line.tone === "preview"}
        <TallyDot state={line.tone} />
      {:else if line.tone === "warning"}
        <TriangleAlert size={14} aria-hidden="true" />
      {/if}
      {line.text}
      {#if status?.state === "deckLinkMissing"}
        <a class="link" href={downloadUrl} onclick={(e) => void openExternal(e, downloadUrl)}>
          Download <ExternalLink size={12} aria-hidden="true" />
        </a>
      {:else if status?.state === "failed" && status.message === SCREEN_RECORDING_OFF}
        <a class="link" href="#screen-recording" onclick={(e) => void openScreenRecording(e)}>
          Open System Settings <ExternalLink size={12} aria-hidden="true" />
        </a>
      {/if}
    </span>
    <Button size="sm" variant="danger" onclick={() => onsave(removeOutput(outputs, o.id))}>Delete</Button>
  </div>

  {#if live?.running}
    <p class="live" data-live>
      <span class="mono">{dl.mode}</span>
      <span>Reference: {referenceText(live.reference).toLowerCase()}</span>
      <span class="tnum" class:warn={live.late > 0}>{live.late} late</span>
      <span class="tnum" class:warn={live.dropped > 0}>{live.dropped} dropped</span>
    </p>
  {/if}
  {#if live?.letterboxed}
    <p class="hint warning-text">
      <TriangleAlert size={14} aria-hidden="true" />
      The screen's shape differs from the video mode, so it plays letterboxed.
    </p>
  {/if}

  <div class="fields">
    <label class="lbl" for="{uid}-screen">Screen</label>
    <Select
      id="{uid}-screen"
      size="sm"
      disabled={!screens}
      value={screens ? (o.screenId ?? "") : ""}
      options={screenOptions}
      onchange={(v: string) => patch({ screenId: v || null })}
    />

    <label class="lbl" for="{uid}-device">Device</label>
    <Select id="{uid}-device" size="sm" value={dl.device ?? ""} options={deviceOptions(o, devices)} onchange={chooseDevice} />

    {#if keyings.length > 1 || dl.keying !== "none"}
      <span class="lbl">Keying</span>
      <span class="ctl">
        <Segmented
          label="Keying of {o.name}"
          options={keyings.some((k) => k.value === dl.keying) ? keyings : [...keyings, { value: dl.keying, label: dl.keying === "external" ? "External key" : "Internal key" }]}
          value={dl.keying}
          onchange={chooseKeying}
        />
      </span>
    {/if}

    <label class="lbl" for="{uid}-mode">Video mode</label>
    <Select id="{uid}-mode" size="sm" value={dl.mode} options={modes} onchange={(v: DeckLinkMode) => setDl({ mode: v })} />

    {#if dl.keying === "internal"}
      <label class="lbl" for="{uid}-level">Key level</label>
      <span class="ctl">
        <span class="field vf vf-within">
          <input
            id="{uid}-level"
            class="num tnum"
            type="number"
            min="0"
            max="255"
            step="1"
            bind:value={level}
            onchange={saveLevel}
            onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          />
        </span>
        <span class="note">0–255</span>
      </span>
    {/if}

    {#if dl.keying !== "none"}
      <span class="lbl">Fill alpha</span>
      <span class="ctl">
        <Segmented
          label="Fill alpha of {o.name}"
          options={ALPHA}
          value={dl.premultiplied ? "premultiplied" : "straight"}
          onchange={(v: "straight" | "premultiplied") => setDl({ premultiplied: v === "premultiplied" })}
        />
      </span>
    {/if}

    <label class="lbl" for="{uid}-auto">Auto-start</label>
    <span class="ctl">
      <Switch id="{uid}-auto" label="Start {o.name} with Kinetra" hideLabel checked={dl.autoStart} onchange={(on) => setDl({ autoStart: on })} />
    </span>
  </div>
</li>

<style>
  .output {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
    padding: var(--s-3) 0 var(--s-4);
    border-top: 1px solid var(--line);
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--s-3);
    min-width: 0;
  }
  .field {
    display: inline-flex;
    justify-self: start;
    border-radius: var(--r-control);
  }
  .field input {
    width: 14rem;
    height: var(--control-h-sm);
    padding: 0 var(--s-2);
    border: 0;
    border-radius: var(--r-control);
    background: var(--surface-2);
    box-shadow: inset 0 0 0 1px var(--line-strong);
    color: var(--text);
  }
  .field input.num {
    width: 5rem;
  }
  .name input {
    font-weight: 500;
  }
  .kind {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .status {
    display: inline-flex;
    flex: 1;
    align-items: center;
    gap: var(--s-2);
    min-width: 0;
    font-size: var(--fs-sm);
    white-space: nowrap;
  }
  .status.muted,
  .note {
    color: var(--text-muted);
  }
  .status.warning,
  .warning-text,
  .warn {
    color: var(--warning);
  }
  .note {
    font-size: var(--fs-sm);
  }
  .link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--accent-text);
    font-size: var(--fs-sm);
    white-space: nowrap;
  }
  .live,
  .hint {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s-1) var(--s-3);
    margin: 0;
    padding-left: calc(32px + var(--s-3));
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .hint {
    gap: var(--s-2);
  }
  .fields {
    display: grid;
    grid-template-columns: 8rem minmax(0, 1fr);
    align-items: center;
    gap: var(--s-2) var(--s-3);
    padding-left: calc(32px + var(--s-3));
  }
  .lbl {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .fields > :global(.wrap) {
    justify-self: start;
    min-width: 16rem;
    max-width: 100%;
  }
  .ctl {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s-2);
    min-width: 0;
  }
  @container (max-width: 560px) {
    .fields,
    .live,
    .hint {
      grid-template-columns: minmax(0, 1fr);
      padding-left: 0;
    }
  }
</style>
