<!--
  StudioStage: Control's single view in Studio mode (lazy studio chunk; design B's monitor row).
  The screen tabs in the toolbar pick the screen. Preview | the take column | Program in one row,
  sized to the stage:
    Preview   the REAL renderer at /screen/<id>/preview, green tally line; its header says what a
              take would do ("2 in · 1 out · 1 updated", or "same as Program") and has Play in /
              Play out for every layer it shows (Preview only, nothing reaches Program)
    column    TAKE (its key, Ctrl+Enter, in the tooltip): Preview → Program with the transition below; Cut
              is instant, Auto plays each graphic's own out / in animations, Crossfade runs over
              its duration; disabled while the take would change nothing on air. The transition
              button opens a popover (Cut / Auto / Crossfade and the crossfade duration, ms, mono:
              the project's saved default, set_studio, the same one the settings popover edits).
              CUT: the same take as a cut (Ctrl+Shift+Enter). Beside them the T-bar at full
              height (see TBar)
    Program   /screen/<id>, red tally line while anything is on air; "2 on air"; pop-out
  Exactly two iframes, both through LivePreview (its visibility rules apply to each).

  Props:
    ctl: ControlCtl
    view: LiveScreenView    the selected screen
-->
<script lang="ts">
  import ChevronDown from "lucide-svelte/icons/chevron-down";
  import Button from "$lib/components/Button.svelte";
  import NumberInput from "$lib/components/NumberInput.svelte";
  import LivePreview from "$lib/components/LivePreview.svelte";
  import TallyDot from "$lib/components/TallyDot.svelte";
  import { floating } from "$lib/components/floating";
  import { toAppError } from "$lib/api";
  import { studioOp } from "$lib/api/live";
  import { keysFor } from "$lib/commands/bindings.svelte";
  import { previews } from "$lib/stores/preview.svelte";
  import { screenUrl, server } from "$lib/stores/output-server.svelte";
  import { toasts } from "$lib/stores/toasts.svelte";
  import type { LiveScreenView } from "$lib/types";
  import type { ControlCtl } from "../control.svelte";
  import PopOutButton from "../PopOutButton.svelte";
  import Segmented from "../Segmented.svelte";
  import { rehearse, summaryText, takeSummary } from "./ops";
  import TBar from "./TBar.svelte";
  import { TbarOps } from "./tbar";
  import { TAKE_KINDS, TAKE_MS, clampMs, kindLabel, transitionText } from "./transitions";

  let { ctl, view }: { ctl: ControlCtl; view: LiveScreenView } = $props();

  const uid = $props.id();
  const studio = $derived(ctl.studio);
  const id = $derived(view.screen.id);
  const pv = $derived(previews.views.get(id));
  const changes = $derived(pv?.cues.length ?? 0);
  /** What a take would do on air ("" = nothing). */
  const summary = $derived(summaryText(takeSummary(pv, view.layers)));
  /** The layers Preview shows (Play in / Play out play them all); media layers have no animation to rehearse. */
  const shown = $derived((pv?.layers ?? view.layers).filter((l) => l.onAir && !l.media).map((l) => l.id));
  const onAir = $derived(view.layers.filter((l) => l.onAir).length);
  const takeKey = $derived(keysFor("studio.take")[0] ?? "");
  const cutKey = $derived(keysFor("studio.cut")[0] ?? "");
  const running = $derived(server.status?.state === "running");
  const program = $derived(screenUrl(server.status, id));
  const preview = $derived(program && `${program}/preview`);
  const t = $derived(studio.transition);

  let busy = $state(false);
  let pop = $state(false);
  let transBtn: HTMLButtonElement | undefined = $state();
  let popEl: HTMLDivElement | undefined = $state();

  // One T-bar op queue per screen; a screen switch mid-drag aborts the old one.
  const ops = $derived.by(() => {
    const screenId = id;
    return new TbarOps((op) =>
      studioOp(screenId, op).then(
        (v) => previews.put(v),
        (e) => toasts.push({ kind: "error", message: `T-bar: ${toAppError(e).message}` }),
      ),
    );
  });
  $effect(() => {
    const o = ops;
    return () => o.dispose();
  });

  // The transition popover: the checked kind gets focus; a press outside closes it.
  $effect(() => {
    if (!pop) return;
    popEl?.querySelector<HTMLElement>("[aria-checked=true]")?.focus();
    const onDown = (e: PointerEvent) => {
      const at = e.target as Node;
      if (!popEl?.contains(at) && !transBtn?.contains(at)) pop = false;
    };
    window.addEventListener("pointerdown", onDown, true);
    return () => window.removeEventListener("pointerdown", onDown, true);
  });

  function popKey(e: KeyboardEvent) {
    if (e.key === "Escape" && !e.shiftKey) {
      e.preventDefault();
      e.stopPropagation();
      pop = false;
      transBtn?.focus();
    }
  }

  async function take(cut = false) {
    if (busy) return;
    busy = true;
    await studio.take(id, cut ? { kind: "cut", ms: t.ms } : null);
    busy = false;
  }
  const how = $derived(t.kind === "cut" ? "Cut · instant" : transitionText(t));
  /** The transition button's second line. */
  const detail = $derived(t.kind === "crossfade" ? `${t.ms} ms` : t.kind === "cut" ? "instant" : "animations");
</script>

{#snippet stopped()}Server not running{/snippet}

<div class="studio-stage">
  <div class="mons" style:--ar={view.screen.width / view.screen.height}>
    <section class="bus" aria-label="Preview">
      <header class="mon-h">
        <TallyDot state="preview" />
        <span class="name">Preview</span>
        <span class="meta">{changes === 0 ? "same as Program" : summary || "no change on air"}</span>
        <span class="spacer"></span>
        <span class="rehearse" role="group" aria-label="Rehearse in Preview" title="Preview only">
          <Button size="sm" disabled={!running || shown.length === 0} onclick={() => rehearse(id, shown, "in")}>Play in</Button>
          <Button size="sm" disabled={!running || shown.length === 0} onclick={() => rehearse(id, shown, "out")}>Play out</Button>
        </span>
      </header>
      <div class="mon pvw">
        <LivePreview
          src={preview}
          title="{view.screen.name} Preview"
          width={view.screen.width}
          height={view.screen.height}
          children={running ? undefined : stopped}
        />
      </div>
    </section>

    <div class="tcol" role="group" aria-label="Take">
      <div class="tctl">
        <button
          type="button"
          class="take vf"
          disabled={busy || !summary}
          aria-label="TAKE"
          aria-keyshortcuts={takeKey ? takeKey.replace("Ctrl", "Control") : undefined}
          title={summary ? `Preview to Program (${how})${takeKey ? ` · ${takeKey}` : ""}` : "Nothing to take"}
          onclick={() => take()}
        >
          <span class="tk">TAKE</span>
        </button>
        <button
          type="button"
          class="trans vf"
          class:open={pop}
          aria-haspopup="dialog"
          aria-expanded={pop}
          aria-controls={pop ? `${uid}-trans` : undefined}
          aria-label="Transition: {kindLabel(t.kind)}{t.kind === 'crossfade' ? `, ${t.ms} ms` : ''}"
          bind:this={transBtn}
          onclick={() => (pop = !pop)}
        >
          <span>{kindLabel(t.kind)}</span>
          <span class="detail" class:mono={t.kind === "crossfade"}>{detail}<ChevronDown size={12} /></span>
        </button>
        {#if pop}
          <div
            class="pop"
            id="{uid}-trans"
            role="dialog"
            aria-label="Transition"
            tabindex="-1"
            bind:this={popEl}
            onkeydown={popKey}
            {@attach floating(() => transBtn)}
          >
            <Segmented
              label="Transition"
              options={TAKE_KINDS}
              value={t.kind}
              onchange={(kind) => studio.setTransition({ ...t, kind })}
            />
            <div class="dur">
              <label for="{uid}-ms">Duration</label>
              <NumberInput
                id="{uid}-ms"
                aria-label="Crossfade duration"
                value={t.ms}
                min={TAKE_MS.min}
                max={TAKE_MS.max}
                step={50}
                digits={4}
                suffix="ms"
                disabled={t.kind !== "crossfade"}
                onchange={(ms) => studio.setTransition({ ...t, ms: clampMs(ms) })}
              />
            </div>
            <p class="hint">{how}</p>
          </div>
        {/if}
        <Button
          size="sm"
          disabled={busy || !summary}
          title={summary ? `Preview to Program as a cut${cutKey ? ` · ${cutKey}` : ""}` : "Nothing to take"}
          onclick={() => take(true)}
        >
          CUT
        </Button>
      </div>
      <div class="tb"><TBar value={pv?.tbar ?? null} {ops} /></div>
    </div>

    <section class="bus" aria-label="Program">
      <header class="mon-h">
        <TallyDot state={onAir > 0 ? "program" : "idle"} />
        <span class="name">Program</span>
        <span class="meta">{onAir} on air</span>
        <span class="spacer"></span>
        <PopOutButton panel="monitor" screen={id} name={view.screen.name} />
      </header>
      <div class="mon pgm" class:air={onAir > 0}>
        <LivePreview
          src={program}
          title="{view.screen.name} Program"
          width={view.screen.width}
          height={view.screen.height}
          children={running ? undefined : stopped}
        />
      </div>
    </section>
  </div>
</div>

<style>
  /* Preview | column | Program: each monitor as wide as half the row (minus the column) or the
     height the stage leaves × the aspect (--mon-h, set by the page), centred. Pure CSS, no
     measuring. The column takes no size of its own (contain: size) and stretches beside the
     monitors (under the headers), but never below what TAKE / transition / CUT need: with small
     monitors the row grows instead of the column overflowing onto the T-bar. The wrapper is the
     container the narrow layout asks (a container query can't restyle its own container). */
  .studio-stage {
    container-type: inline-size;
  }
  .mons {
    --tcol: 128px;
    --gap: 12px;
    --head: 36px;
    --w: min(calc((100% - var(--tcol) - 2 * var(--gap)) / 2), calc(var(--mon-h, 60vh) * var(--ar)));
    display: grid;
    grid-template-columns: var(--w) var(--tcol) var(--w);
    justify-content: center;
    column-gap: var(--gap);
  }
  .bus {
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
    min-width: 0;
  }
  .mon-h {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    height: var(--head);
    min-width: 0;
    font-size: var(--fs-sm);
  }
  .name {
    flex: none;
    font-family: var(--font-heading);
    font-size: var(--fs-label);
    font-weight: 700;
    letter-spacing: var(--tracking-label);
    text-transform: uppercase;
  }
  .meta {
    min-width: 0;
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .spacer {
    flex: 1;
  }
  .rehearse {
    display: flex;
    flex: none;
    gap: var(--s-1);
  }
  /* The monitor: the tally line drawn over the picture's edge (green Preview, red Program while
     anything is on air, a hairline otherwise). */
  .mon {
    position: relative;
    /* Nothing inside a monitor (the picture mid-transition) can size or move the stage. */
    contain: layout paint;
    overflow: hidden;
    border-radius: var(--r-control);
  }
  .mon::after {
    content: "";
    position: absolute;
    z-index: 1;
    inset: 0;
    border: 1px solid var(--line);
    border-radius: inherit;
    pointer-events: none;
  }
  .mon.pvw::after {
    border: 2px solid var(--preview-line);
  }
  .mon.pgm.air::after {
    border: 2px solid var(--program-line);
  }
  .tcol {
    contain: size;
    display: grid;
    grid-template-columns: minmax(0, 1fr) 44px;
    gap: var(--s-2);
    min-height: 148px;
    margin-top: calc(var(--head) + var(--s-2));
  }
  .tctl {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 6px;
    min-width: 0;
    min-height: 0;
  }
  .tctl :global(button) {
    width: 100%;
  }
  .take {
    --vf-radius: var(--r-panel);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    height: 60px;
    padding: 0 var(--s-1);
    border-radius: var(--r-panel);
    background: var(--accent);
    color: var(--accent-ink);
  }
  .take:hover:not(:disabled) {
    background: var(--accent-hover);
  }
  .take:disabled {
    opacity: 0.6;
  }
  .tk {
    font-family: var(--font-heading);
    font-size: 17px;
    font-weight: 700;
    letter-spacing: 0.08em;
    line-height: 1.1;
  }
  .trans {
    --vf-radius: var(--r-control);
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: var(--s-1) 2px;
    border-radius: var(--r-control);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--text);
    font-size: var(--fs-xs);
    font-weight: 500;
    line-height: 1.3;
  }
  .trans:hover,
  .trans.open {
    background: var(--surface-2);
    box-shadow: inset 0 0 0 1px var(--line-strong);
  }
  .detail {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    color: var(--text-muted);
  }
  .trans.open .detail :global(svg) {
    transform: rotate(180deg);
  }
  /* Top layer (floating.ts sets left / top); fixed + z-index where popovers don't exist. */
  .pop {
    position: fixed;
    z-index: 20;
    inset: auto;
    margin: 0;
    border: 0;
    display: flex;
    flex-direction: column;
    gap: var(--s-3);
    width: 16rem;
    padding: var(--s-3);
    border-radius: var(--r-panel);
    background: var(--surface-1);
    box-shadow: inset 0 0 0 1px var(--line-strong);
    color: var(--text);
  }
  .pop:focus {
    outline: none;
  }
  .pop :global(.seg) {
    display: flex;
  }
  .pop :global(.opt) {
    flex: 1;
  }
  .dur {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-3);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .hint {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
  .tb {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--s-1);
    min-height: 0;
  }
  .tb :global(.tbar) {
    width: 32px;
  }
  /* Narrow (the side panel dragged wide): the monitors stacked, the column between them at a fixed
     height, the T-bar still beside TAKE / CUT. */
  @container (max-width: 420px) {
    .mons {
      grid-template-columns: minmax(0, 1fr);
      row-gap: var(--s-3);
    }
    .tcol {
      height: 160px;
      margin-top: 0;
    }
  }
</style>
