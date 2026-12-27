<!--
  CuesStrip: Control's cue buttons, one per flow with a Cue trigger (replaces the Macros strip).
  Flows run server-side; the running state follows `flow-state` (ctl.flows). Scoped to the selected
  screen: only cues with a node aimed at it (aimsAt), unless "Show all cues" is on (kept for the
  session). Without cues the card is one line: "No cues yet · New cue", or "No cues for this screen ·
  New cue · Show all cues"; with cues it is as tall as its list (the strip caps it; the list
  scrolls under the header). In Control's strip the header has a collapse toggle (the strip's
  headers only; this computer's, prefs.controlStrip); the pop-out has none.

  Design B: a card with the cues as a grid of buttons (no boxes of their own). Each cue is one
  button: Run, or Stop while it runs (Run again restarts or is ignored, per the flow); in it the
  label (the cue's label, else the flow's name), the NEXT badge, the mono hotkey badge and a state
  line (Running, Failed: …, "Ran 3 min ago", Not run yet, Disarmed). Edit (the lazy linear editor,
  "Edit cue"; a cue too complex for it says so there) and Set hotkey show on hover and focus; a cue
  from a newer app version has no Edit. "Set hotkey" waits for the next
  F-key (Shift allowed, Esc cancels), like layers; keys are "flow/<id>". A disarmed cue is disabled
  with the text "Disarmed" (arm it in Flows or under Automation). "New cue" opens the lazy linear editor.
  A "MIDI" chip shows when a MIDI control is assigned (the source in its tooltip). Right-click (or
  Shift+F10 / the menu key on the cue; the page's side panel handles it) opens the lazy context menu: Assign MIDI…, Remove MIDI,
  Set hotkey, Edit cue…, Edit in Flows, Duplicate and Delete…. "Next" marks the cue GO runs next (the one after the last cue run, from any path; the
  same cue remote users see as next; `remote.cues`, which the toolbar watches).

  Props:
    ctl: ControlCtl
    collapsed?: boolean                         only the header
    oncollapse?: (collapsed: boolean) => void   shows the toggle (Control's strip)
    both?: boolean                              the sources card is beside it (the toggle's name)
-->
<script lang="ts" module>
  /** "Show all cues" (session). */
  let all = $state(false);
</script>

<script lang="ts">
  const CUES_HELP = "A cue runs several steps from one button or F-key.";
  import ChevronDown from "lucide-svelte/icons/chevron-down";
  import Keyboard from "lucide-svelte/icons/keyboard";
  import Pencil from "lucide-svelte/icons/pencil";
  import Plus from "lucide-svelte/icons/plus";
  import Button from "$lib/components/Button.svelte";
  import IconButton from "$lib/components/IconButton.svelte";
  import { aimsAt, cueLabel, relTime } from "$lib/components/flows/flows.svelte";
  import type { ControlCtl } from "./control.svelte";
  import { flowHotkey, flowHotkeyKey } from "./hotkeys";
  import { remote } from "$lib/components/remote/state.svelte";
  import { lazy } from "./LayerRow.svelte";
  import PopOutButton from "./PopOutButton.svelte";

  let {
    ctl,
    collapsed = false,
    oncollapse,
    both = false,
  }: {
    ctl: ControlCtl;
    collapsed?: boolean;
    oncollapse?: (collapsed: boolean) => void;
    both?: boolean;
  } = $props();

  const uid = $props.id();
  const newCue = () => ctl.flowEditor.show({ mode: "new", kind: "cue" });
  const toggleAll = () => (all = !all);
  const cues = $derived(all ? ctl.flows.cues : ctl.flows.cues.filter((f) => ctl.selectedId !== null && aimsAt(f, ctl.selectedId)));
  const none = $derived(ctl.flows.loaded && ctl.flows.cues.length === 0);
  const noneHere = $derived(ctl.flows.loaded && !none && cues.length === 0);
  const what = $derived(both ? "cues and sources" : "cues");
</script>

<section class="card" class:collapsed class:slim={none || noneHere} aria-labelledby="{uid}-title">
  <header class="head" class:tog={!!oncollapse}>
    {#if oncollapse}
      <IconButton
        size="sm"
        label={collapsed ? `Expand ${what}` : `Collapse ${what}`}
        tooltip="right"
        aria-expanded={!collapsed}
        onclick={() => oncollapse(!collapsed)}
      >
        <span class="chev"><ChevronDown size={14} /></span>
      </IconButton>
    {/if}
    <h2 class="title" id="{uid}-title">Cues</h2>
    {#if none}
      <span class="none">No cues yet</span>
      <span class="sep" aria-hidden="true">·</span>
      <Button size="sm" variant="ghost" title={CUES_HELP} onclick={newCue}>New cue</Button>
    {:else if noneHere}
      <span class="none">No cues for this screen</span>
      <span class="sep" aria-hidden="true">·</span>
      <Button size="sm" variant="ghost" onclick={newCue}>New cue</Button>
      <Button size="sm" variant="ghost" onclick={toggleAll}>Show all cues</Button>
    {/if}
    <span class="spacer"></span>
    {#if cues.length > 0}
      <span class="acts">
        <Button size="sm" variant="ghost" aria-pressed={all} aria-label="Show all cues" onclick={toggleAll}>
          <span class="wide">Show all cues</span><span class="narrow" aria-hidden="true">All</span>
        </Button>
        <Button size="sm" variant="ghost" aria-label="New cue" onclick={newCue}>
          {#snippet icon()}<Plus size={14} />{/snippet}
          <span class="wide">New cue</span>
        </Button>
      </span>
    {/if}
    {#if ctl.selected}<PopOutButton panel="cues" screen={ctl.selected.screen.id} name={ctl.selected.screen.name} />{/if}
  </header>
  {#if !collapsed && cues.length > 0}
    <ul class="grid">
      {#each cues as f (f.id)}
        {@const key = flowHotkeyKey(f.id)}
        {@const label = cueLabel(f)}
        {@const hotkey = flowHotkey(ctl.ui.hotkeys, f.id)}
        {@const capturing = ctl.capturing === key}
        {@const failed = ctl.flows.failed.get(f.id)}
        {@const next = remote.cues.next === f.id}
        <li class="cue" class:next class:running={f.running} data-cue={f.id}>
          {#if capturing}
            <span class="capture" role="status">Press F1–F12 (Shift optional). Esc cancels.</span>
            <span class="cap-acts">
              {#if hotkey}
                <Button size="sm" variant="ghost" onclick={() => ctl.removeHotkey(key)} aria-label="Remove hotkey of {label}">
                  Remove
                </Button>
              {/if}
              <Button size="sm" variant="ghost" onclick={() => ctl.startCapture(key)}>Cancel</Button>
            </span>
          {:else}
            <!-- The whole cue is its button: Run, or Stop while it runs. -->
            <button
              type="button"
              class="go vf"
              disabled={!f.armed}
              aria-label="{f.running ? 'Stop' : 'Run'} {label}"
              onclick={() => (f.running ? ctl.flows.stop(f.id) : ctl.flows.run(f.id))}
            >
              <span class="top">
                <span class="name">{label}</span>
                {#if next}<span class="badge next" title="Next in the cue list">Next</span>{/if}
                {#if hotkey}<span class="badge mono" title="Hotkey">{hotkey}</span>{/if}
                {#if lazy.body}<lazy.body.MidiChip k={key} />{/if}
              </span>
              {#if !f.armed}
                <span class="line">Disarmed</span>
              {:else if f.running}
                <span class="line state" role="status">Running</span>
              {:else if failed}
                <span class="line failed" role="status">Failed{failed.message ? `: ${failed.message}` : ""}</span>
              {:else if f.lastFiredAt}
                <span class="line" title={f.lastFiredAt}>Ran {relTime(f.lastFiredAt)}</span>
              {:else}
                <span class="line">Not run yet</span>
              {/if}
            </button>
            <span class="hk">
              {#if !f.readOnly}
                <IconButton size="sm" label="Edit {label}" tooltip="left" onclick={() => ctl.flowEditor.show({ mode: "edit", id: f.id })}>
                  <Pencil size={14} />
                </IconButton>
              {/if}
              <IconButton size="sm" label="Set hotkey for {label}" tooltip="left" onclick={() => ctl.startCapture(key)}>
                <Keyboard size={14} />
              </IconButton>
            </span>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .card {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    border-radius: var(--r-panel);
    background: var(--surface-1);
  }
  /* The header shortens its buttons in a narrow card (below). Not in a slim card: that one is
     as wide as its content, which a width container would not be. */
  .card:not(.slim) > .head {
    container-type: inline-size;
  }
  .narrow {
    display: none;
  }
  @container (max-width: 360px) {
    .wide {
      display: none;
    }
    .narrow {
      display: inline;
    }
  }
  .head {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--s-1);
    min-width: 0;
    min-height: 48px;
    padding: 0 var(--s-2) 0 var(--s-4);
  }
  /* With the collapse toggle first, the title keeps the card's text edge. */
  /* One icon, turned to point right while collapsed. */
  .chev {
    display: inline-flex;
    transition: transform 160ms cubic-bezier(0.2, 0, 0, 1);
  }
  .collapsed .chev {
    transform: rotate(-90deg);
  }
  @media (prefers-reduced-motion: reduce) {
    .chev {
      transition: none;
    }
  }
  .head.tog {
    padding-left: var(--s-2);
  }
  .title {
    flex: none;
    margin: 0 var(--s-2) 0 0;
    font-size: var(--fs-md);
    font-weight: 600;
  }
  .none,
  .sep {
    flex: none;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    white-space: nowrap;
  }
  .spacer {
    flex: 1;
  }
  .acts {
    display: flex;
    gap: var(--s-1);
  }
  .acts :global([aria-pressed="true"]) {
    background: var(--selected-bg);
    box-shadow: inset 0 0 0 1px var(--selected-line);
    color: var(--text);
  }
  /* One surface: the cues are buttons without boxes of their own (design B). */
  /* The list scrolls under the header when the strip caps the card. */
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    align-content: start;
    gap: 2px var(--s-2);
    min-height: 0;
    margin: 0;
    padding: 0 var(--s-2) var(--s-3);
    overflow: auto;
    list-style: none;
  }
  .cue {
    position: relative;
    display: flex;
    min-width: 0;
    border-radius: var(--r-control);
  }
  .cue.next {
    background: var(--surface-2);
  }
  .go {
    --vf-radius: var(--r-control);
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: stretch;
    gap: 2px;
    min-width: 0;
    padding: 10px var(--s-3);
    border-radius: var(--r-control);
    text-align: left;
  }
  .go:hover:not(:disabled) {
    background: var(--surface-2);
  }
  .go:disabled {
    cursor: default;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .go:disabled .name {
    color: var(--text-muted);
    font-weight: 500;
  }
  .line {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 1.4em;
    overflow: hidden;
    padding-right: calc(2 * var(--control-h-sm) + 2px);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .state {
    color: var(--text);
  }
  .failed {
    color: var(--danger);
  }
  /* Edit and Set hotkey: on the cue's second line, shown on hover and focus (the context menu has
     them too). */
  .hk {
    display: flex;
    gap: 2px;
    position: absolute;
    right: var(--s-2);
    bottom: 6px;
    opacity: 0;
  }
  .cue:hover .hk,
  .hk:focus-within {
    opacity: 1;
  }
  .capture {
    flex: 1;
    min-width: 0;
    padding: 10px var(--s-3);
    color: var(--text);
    font-size: var(--fs-sm);
  }
  .cap-acts {
    display: flex;
    align-items: center;
    gap: var(--s-1);
    padding-right: var(--s-1);
  }
  .badge {
    flex: none;
    padding: 0 5px;
    border-radius: var(--r-sm);
    box-shadow: inset 0 0 0 1px var(--line-strong);
    color: var(--text);
    font-size: var(--fs-xs);
    font-weight: 600;
    line-height: 18px;
  }
  .badge.next {
    border-radius: var(--r-sm);
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
</style>
