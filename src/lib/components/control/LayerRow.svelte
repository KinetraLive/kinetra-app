<!--
  LayerRow: one layer of the selected screen in the Control layers panel, one line (design B).

  The tally (with label), the name (a button: selects the layer, whose fields ControlLayers shows
  under the list; again unselects it), a mono hotkey badge, a "MIDI" chip when a MIDI control is
  assigned (the source in its tooltip) and one action: Take while off air, Clear while on air
  (with staged changes also Update, which takes them). A second line only for an unusual state:
  "Changes on next take", a media layer's file. Right-click (or Shift+F10 / the menu key on the row) opens the lazy context
  menu (the page's side panel handles it, through LayerBody's chunk: midi/eager.svelte.ts
  sideMenu): Assign MIDI…, Remove MIDI, Set hotkey.
  Studio mode: the studio chunk's StudioRow parts instead (PGM / PVW tallies, Play in / Play out,
  Cue in / Cue out, "Changes in preview" and "Program changed since cue").
  Media layers: the file name under the name and the transport (Play / Pause, Stop, Restart, times,
  readiness) from LayerBody's chunk (MediaTransport, mounted on every row: template layers with
  video / image fields get just the readiness chip, other layers nothing).

  Props:
    ctl: ControlCtl
    screenId: string
    layer: LiveLayerView
    controls: string   the fields' element id (the name button controls it while selected)
-->
<script module lang="ts">
  /** The expanded area's chunk (LayerBody, with Control's variant support), requested when
   *  Control loads; null until it arrives. */
  export const lazy = $state<{ body: typeof import("./LayerBody.svelte") | null }>({ body: null });
  import("./LayerBody.svelte").then(
    (m) => (lazy.body = m),
    () => {},
  );
</script>

<script lang="ts">
  import Button from "$lib/components/Button.svelte";
  import TallyDot from "$lib/components/TallyDot.svelte";
  import type { LiveLayerView } from "$lib/types";
  import type { ControlCtl } from "./control.svelte";
  import { hotkeyKey } from "./hotkeys";

  let { ctl, screenId, layer, controls }: { ctl: ControlCtl; screenId: string; layer: LiveLayerView; controls: string } =
    $props();

  const key = $derived(hotkeyKey(screenId, layer.id));
  const open = $derived(ctl.expanded.has(key));
  const hotkey = $derived(ctl.ui.hotkeys[key] ?? null);
  const template = $derived(ctl.templateOf(layer.id));
  /** Studio mode's row parts (null while off or loading). */
  const studio = $derived(ctl.studio.on ? ctl.studio.ui : null);
</script>

<li class="row" class:sel={open} data-layer={layer.id}>
  <div class="head">
    {#if studio}
      <studio.StudioRow {ctl} {screenId} {layer} part="tallies" />
    {:else}
      <TallyDot state={layer.onAir ? "program" : "idle"} label={layer.onAir ? "On air" : "Off air"} />
    {/if}
    <button
      type="button"
      class="names vf"
      aria-expanded={open}
      aria-controls={open ? controls : undefined}
      aria-label="Fields and hotkey of {layer.name}"
      title={template?.name}
      onclick={() => ctl.toggleExpanded(key)}
    >
      <span class="name">{layer.name}</span>
      {#if layer.media && lazy.body}<lazy.body.MediaTransport {ctl} {screenId} {layer} part="file" />{/if}
    </button>
    {#if hotkey}<span class="badge mono" title="Hotkey">{hotkey}</span>{/if}
    {#if lazy.body}<lazy.body.MidiChip k={key} />{/if}
    {#if lazy.body}<lazy.body.MediaTransport {ctl} {screenId} {layer} part="transport" />{/if}
    <span class="acts">
      {#if studio}
        <studio.StudioRow {ctl} {screenId} {layer} part="acts" />
      {:else if !ctl.studio.on}
        {#if !layer.onAir || layer.pending}
          <Button size="sm" variant="accent" onclick={() => ctl.take(screenId, layer.id)} aria-label="{layer.onAir ? 'Update' : 'Take'} {layer.name}">
            {layer.onAir ? "Update" : "Take"}
          </Button>
        {/if}
        {#if layer.onAir}
          <Button size="sm" onclick={() => ctl.clear(screenId, layer.id)} aria-label="Clear {layer.name}">Clear</Button>
        {/if}
      {/if}
    </span>
  </div>
  {#if studio}
    <studio.StudioRow {ctl} {screenId} {layer} part="notes" />
  {:else if layer.pending && !ctl.studio.on}<p class="pending">Changes on next take</p>{/if}
</li>

<style>
  .row {
    display: flex;
    flex-direction: column;
    border-radius: var(--r-control);
  }
  .row:hover,
  .row.sel {
    background: var(--surface-2);
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-height: 40px;
    padding: var(--s-1) var(--s-1) var(--s-1) var(--s-3);
  }
  /* The name is the row's select button: it takes the row's free width. */
  .names {
    --vf-radius: var(--r-sm);
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: flex-start;
    min-width: 0;
    min-height: var(--control-h-sm);
    justify-content: center;
    line-height: 1.25;
    text-align: left;
  }
  .name {
    max-width: 100%;
    overflow: hidden;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .badge {
    flex: none;
    padding: 0 5px;
    border-radius: var(--r-sm);
    box-shadow: inset 0 0 0 1px var(--line-strong);
    color: var(--text);
    font-size: var(--fs-xs);
    line-height: 18px;
  }
  .acts {
    display: inline-flex;
    flex: none;
    gap: var(--s-1);
  }
  /* An unusual state: a second line, neutral (design B). */
  .pending {
    margin: -6px 0 0;
    padding: 0 var(--s-2) var(--s-2) calc(var(--s-3) + 8px + var(--s-2));
    color: var(--text);
    font-size: var(--fs-sm);
  }
</style>
