<!--
  MotionDock: the template editor's timeline for the active look (a lazy chunk; Simple level:
  bars and presets). Plan: kinetra-private docs/TIMELINE_PLAN.md §10.

  Header: Play / Pause (Space anywhere in the template editor while the dock is open, also with
  the preview focused; not while typing or on a control Space presses), Restart, the phase (In | Hold | Out), the playhead readout (seconds and
  frame), the preview speed, and "Animate…" (pick an element in the preview to name and animate
  it). Body: one row per element (every `data-anim` element of the look and every element the
  timeline names; names the HTML lacks are marked "Not in the HTML"), each with the phase's
  preset and one bar: drag it to move, drag an edge to stretch (keys keep their place); letting
  go plays the phase once from the start. List elements get "each" (stagger). The ruler scrubs;
  the Out phase shows the 3 s cap. Play runs to the phase's last key or hand-written animation.

  Advanced adds keyframe lanes: expand an element (▸) into its lanes (Add lane…, remove), keys
  as diamonds (◆ value, ◇ rest): click to select (Shift adds), drag to move (frame snap, Shift
  free), drag on a lane's empty part to box-select; the Inspector edits the one selected key
  (time, value, px | % converted with the element's box from the preview, easing, Rest). Keys
  (dock focused): Space play, ← → a frame (Shift ten), Home / End, K add a key at the playhead
  on the selected lane, M a marker, Delete, F9 easy ease, Ctrl+C / Ctrl+V, Ctrl+Z / Ctrl+Shift+Z.
  Move (Advanced): drag an element in the preview to set its X / Y at the playhead. While dragging
  the preview holds the element with an override (no compile); on release the keys are written,
  ONE draft compiles, and the override goes once that draft is in, so the picture never jumps.
  Markers: Marker or M (anywhere in the editor but a text field, also from the preview and while
  playing) adds one at the playhead; drag its pin on the ruler; click its label (or double-click /
  F2 on the pin) to rename inline: Enter or a click outside saves, Esc cancels, an empty name keeps
  the old one; select and Delete to remove. Zoom: Ctrl + wheel or a trackpad pinch over the
  timeline zooms the tracks around the pointer (zoom.ts; 1× = the phase fits, at most 100 ms
  across); the timeline then scrolls sideways under the names, and the "N %" button fits again. Keys, bars and markers snap to frames, then within 6 px to markers, the
  playhead and other keys (Shift: no snapping).
  Hold: a loop per element (Breathe, Float, Pulse, Sway; lanes in Advanced) and its length.
  Hand-written animations the preview plays show as locked rows; Take over names the element and
  gives it a timeline phase with the same timing and movement (takeover.ts: its keyframes as
  lanes, else a fade). Advanced: CSS shows the generated CSS
  (read-only); Detach moves an element's rules into template.css as plain CSS (asks once).

  Each row has an eye: it hides that element in the preview while you work (never saved, never
  on air); closing the dock shows everything again.

  The preview follows the playhead through the renderer's edit chunk (PreviewBridge): scrubbing
  seeks it; Play seeks once and lets the preview play by itself at the preview speed (its
  compositor runs the animations, so no message per frame), and the playhead follows the same
  clock; closing the dock hands it back (release). Changes go to
  `onchange` at most 8 times a second while dragging, plus one on release.

  Props:
    motion: MotionDoc | null           the active look's timeline
    readHtml: () => string             the look's current HTML (names, lists)
    htmlRev: number                    bumped when the HTML changed
    textKeys: ReadonlySet<string>      text / multiline field keys (their elements default to %)
    frame: HTMLIFrameElement | null    the preview iframe
    origin: string | null              the output server's origin (null while stopped)
    picking: boolean                   (bindable) waiting for a click in the preview
    moving: boolean                    (bindable) Move: drags in the preview set X / Y
    onchange: (doc: MotionDoc, final: boolean) => void | Promise<unknown>   (resolves once the
                                       preview has the draft)
    onhtml: (html: string) => void     the HTML with an element named
    oncss: (css: string) => void       CSS to add to template.css (Detach)
  Exported: pickAt(x, y)               a click in the preview (screen px) while picking
            dragAt(kind, x, y)         the drag layer's pointer events while moving
-->
<script lang="ts" module>
  /** Detach asks once per app session. */
  let detachAsked = false;
</script>

<script lang="ts">
  import Hint from "$lib/components/Hint.svelte";
  import HelpTip from "$lib/components/HelpTip.svelte";
  const EMPTY_HELP = "Click Animate… and pick a part of the graphic to give it motion.";
  import { flushSync, onMount, tick, untrack } from "svelte";
  import Crosshair from "lucide-svelte/icons/crosshair";
  import Eye from "lucide-svelte/icons/eye";
  import EyeOff from "lucide-svelte/icons/eye-off";
  import Code from "lucide-svelte/icons/code";
  import Flag from "lucide-svelte/icons/flag";
  import Lock from "lucide-svelte/icons/lock";
  import Move from "lucide-svelte/icons/move";
  import Pause from "lucide-svelte/icons/pause";
  import Play from "lucide-svelte/icons/play";
  import ChevronDown from "lucide-svelte/icons/chevron-down";
  import ChevronRight from "lucide-svelte/icons/chevron-right";
  import RotateCcw from "lucide-svelte/icons/rotate-ccw";
  import X from "lucide-svelte/icons/x";
  import Button from "$lib/components/Button.svelte";
  import IconButton from "$lib/components/IconButton.svelte";
  import NumberInput from "$lib/components/NumberInput.svelte";
  import Select from "$lib/components/Select.svelte";
  import { compileMotion, detachMotion } from "$lib/api/templates";
  import ConfirmDialog from "$lib/components/ConfirmDialog.svelte";
  import { isAdvanced } from "$lib/stores/mode.svelte";
  import { isTyping } from "$lib/commands/keys";
  import { MOTION_OUT_MAX_MS, type MotionDoc, type MotionKey, type MotionLane, type MotionPhase, type MotionUnit } from "$lib/types";
  import Inspector from "./Inspector.svelte";
  import {
    addKey,
    addLane,
    convertUnit,
    copyKeys,
    deleteKeys,
    hasUnit,
    History,
    keysOf,
    LANES,
    laneLabel,
    moveKeys,
    parseRef,
    pasteKeys,
    refId,
    removeLane,
    setKey,
    snapTo,
    valueAt,
    writeAt,
    type Copied,
    type KeyRef,
  } from "./lanes";
  import { PreviewBridge, seekFor, type HandAnim } from "./bridge";
  import { copyLanes } from "./takeover";
  import { tickStep, wheelFactor, zoomAround, zoomMax, ZOOM_MIN } from "./zoom";
  import { animElements, atPath, rootOf, setAnimName, suggestName } from "./html";
  import {
    addMarker,
    applyLoop,
    applyPreset,
    LOOPS,
    loopOf,
    setHoldLength,
    takeOver,
    type LoopId,
    barOf,
    moveMarker,
    removeMarker,
    renameMarker,
    emptyDoc,
    inEnd,
    moveBar,
    outEnd,
    presetOf,
    PRESETS,
    setStagger,
    snap,
    stretchBar,
    type EditPhase,
    type PresetId,
  } from "./model";

  let {
    motion,
    readHtml,
    htmlRev,
    textKeys,
    frame,
    origin,
    picking = $bindable(false),
    moving = $bindable(false),
    onchange,
    onhtml,
    oncss,
  }: {
    motion: MotionDoc | null;
    readHtml: () => string;
    htmlRev: number;
    textKeys: ReadonlySet<string>;
    frame: HTMLIFrameElement | null;
    origin: string | null;
    picking?: boolean;
    moving?: boolean;
    onchange: (doc: MotionDoc, final: boolean) => void | Promise<unknown>;
    onhtml: (html: string) => void;
    oncss: (css: string) => void;
  } = $props();

  const uid = $props.id();
  /** The document shown: a drag's working copy, else the editor's. */
  let working = $state.raw<MotionDoc | null>(null);
  const doc = $derived(working ?? motion ?? emptyDoc());
  const fps = $derived(doc.fps || 50);

  let phase = $state<MotionPhase>("in");
  let ms = $state(0);
  let playing = $state(false);
  let speed = $state("1");

  // ---- Elements ------------------------------------------------------------------------------
  const html = $derived.by(() => {
    void htmlRev;
    return readHtml();
  });
  const inHtml = $derived(animElements(html, textKeys));
  const rows = $derived.by(() => {
    const names = new Map(inHtml.map((e) => [e.name, e]));
    const out = inHtml.map((e) => ({ name: e.name, list: e.list, unit: (e.pct ? "%" : "px") as MotionUnit, orphan: false }));
    for (const e of doc.elements)
      if (!names.has(e.name)) out.push({ name: e.name, list: !!e.stagger, unit: "px", orphan: true });
    return out;
  });

  // ---- Time ----------------------------------------------------------------------------------
  const holdLen = $derived(Math.max(0, ...doc.elements.map((e) => e.phases.hold?.length ?? 0)));
  /** Hand-written animations the preview plays in this phase (locked rows; from its report). */
  let hand = $state.raw<HandAnim[]>([]);
  /** Where the template's own (hand-written) animations of this phase end. */
  const handEnd = $derived(Math.max(0, ...hand.map((a) => a.delay + a.duration * (Number.isFinite(a.iterations) ? a.iterations : 1))));
  /** The in phase ends at its last key or the hand-written in-animation, whichever is later. */
  const inStop = $derived(Math.max(inEnd(doc), phase === "in" ? handEnd : 0));
  const range = $derived(
    phase === "out" ? MOTION_OUT_MAX_MS : phase === "hold" ? Math.max(holdLen, 1000) : Math.max(1000, Math.ceil((inStop + 200) / 500) * 500),
  );
  /** Where playing stops: the phase's last key or hand-written animation (a hold loops). */
  const playEnd = $derived(phase === "out" ? Math.max(outEnd(doc), handEnd) : phase === "in" ? inStop : holdLen);
  // Zoom (Ctrl + wheel / pinch over the timeline): the tracks are `zoom` × the visible width and
  // the timeline scrolls sideways; 1 = the whole phase fits. Kept within the phase's limit.
  let zoomWanted = $state(ZOOM_MIN);
  const zoom = $derived(Math.min(zoomWanted, zoomMax(range)));
  let grid: HTMLElement | undefined = $state();
  const ticks = $derived.by(() => {
    const step = tickStep(range, zoom);
    return Array.from({ length: Math.floor(range / step) + 1 }, (_, i) => i * step);
  });
  $effect(() => {
    const g = grid;
    if (!g) return;
    // Not passive: a Ctrl + wheel must not zoom the page.
    const h = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return; // a plain wheel scrolls as before
      e.preventDefault();
      zoomTo(zoom * wheelFactor(e), e.clientX);
    };
    g.addEventListener("wheel", h, { passive: false });
    return () => g.removeEventListener("wheel", h);
  });
  /** Zooms keeping the time under client x where it is (the scroll follows in the same frame). */
  function zoomTo(next: number, x: number) {
    const g = grid;
    const ruler = g?.querySelector<HTMLElement>(".ruler");
    const names = g?.querySelector<HTMLElement>(".head-cell");
    if (!g || !ruler || !names) return;
    const r = ruler.getBoundingClientRect();
    const gr = g.getBoundingClientRect();
    const v = { zoom, scrollLeft: g.scrollLeft, trackLeft: r.left, trackWidth: r.width, visibleLeft: names.getBoundingClientRect().right, visibleRight: gr.right };
    const out = zoomAround(v, next, zoomMax(range), x);
    if (out.zoom === zoom) return;
    flushSync(() => (zoomWanted = out.zoom));
    g.scrollLeft = out.scrollLeft;
  }
  const frameNo = $derived(Math.round((ms * fps) / 1000));

  // ---- The preview ---------------------------------------------------------------------------
  const bridge = new PreviewBridge(
    () => frame,
    () => origin,
    () => {
      // A (re)loaded preview: where the playhead is, playing on if it was, the hidden elements.
      bridge.seek(seekFor(phase, ms, doc));
      if (playing) bridge.play(Number(speed));
      bridge.hide([...hidden]);
    },
    (key) => (key === "m" ? markKey() : toggle()),
  );
  onMount(() => {
    const off = bridge.connect();
    window.addEventListener("keydown", onWindowKey);
    // Opening shows the end of the in phase: the graphic as it rests on air.
    ms = inEnd(doc);
    bridge.seek(seekFor(phase, ms, doc));
    return () => {
      window.removeEventListener("keydown", onWindowKey);
      cancelAnimationFrame(raf);
      bridge.release();
      off();
    };
  });
  // Seek whenever the playhead, the phase or the timeline changes (a draft recompiles; the
  // chunk seeks again by itself after that). Not while playing: the preview runs on its own
  // clock then; stopping seeks to where the playhead stopped.
  $effect(() => {
    const at = seekFor(phase, ms, doc);
    if (!playing) bridge.seek(at);
  });
  // A new speed while playing: on from here at that speed.
  $effect(() => {
    const rate = Number(speed);
    if (!untrack(() => playing)) return;
    bridge.seek(untrack(() => seekFor(phase, ms, doc)));
    bridge.play(rate);
  });

  // ---- The eye: elements hidden in the preview (this session, never saved) ---------------------
  let hidden = $state.raw<ReadonlySet<string>>(new Set());
  function toggleHidden(name: string) {
    const n = new Set(hidden);
    if (n.has(name)) n.delete(name);
    else n.add(name);
    hidden = n;
    bridge.hide([...n]);
  }

  /** Space anywhere in the editor plays / pauses, M adds a marker (Advanced); the dock's own keys
   *  handle both inside the dock. */
  function onWindowKey(e: KeyboardEvent) {
    const m = e.key === "m" || e.key === "M";
    if ((e.key !== " " && !m) || e.repeat || e.ctrlKey || e.altKey || e.metaKey || e.defaultPrevented) return;
    const t = e.target instanceof Element ? e.target : null;
    if (isTyping(e.target) || t?.closest(".dock, dialog, [role=dialog], [role=menu], [role=listbox]")) return;
    if (document.querySelector("dialog[open]")) return;
    if (m) {
      if (!advanced) return;
      e.preventDefault();
      return markKey();
    }
    // A focused control that Space presses keeps it.
    if (t?.closest("button, a[href], summary, select, [role=button], [role=switch], [role=checkbox], [role=radio], [role=tab], [role=slider], [role=option], [role=menuitem]")) return;
    e.preventDefault();
    toggle();
  }

  let raf = 0;
  function toggle() {
    if (playing) return stop();
    if (ms >= playEnd && phase !== "hold") ms = 0;
    bridge.seek(seekFor(phase, ms, doc));
    bridge.play(Number(speed));
    playing = true;
    let last = performance.now();
    const step = (now: number) => {
      ms += (now - last) * Number(speed);
      last = now;
      if (phase !== "hold" && ms >= playEnd) {
        ms = playEnd;
        return stop();
      }
      if (phase === "hold" && holdLen > 0) ms %= holdLen;
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
  }
  function stop() {
    if (playing) bridge.pause();
    playing = false;
    cancelAnimationFrame(raf);
  }
  function restart() {
    stop();
    ms = 0;
  }
  function setPhase(p: MotionPhase) {
    stop();
    phase = p;
    ms = 0;
  }

  // ---- Editing -------------------------------------------------------------------------------
  let lastSent = 0;
  const history = new History();
  /** The document a drag started from (its undo step). */
  let dragBase: MotionDoc | null = null;
  /** A change: drafts ≤ 8/s while dragging, always the final one (one undo step each). */
  function emit(next: MotionDoc, final: boolean) {
    if (final) {
      const before = dragBase ?? motion ?? emptyDoc();
      if (before !== next) history.push(before);
      dragBase = null;
    } else if (!dragBase) dragBase = doc;
    working = final ? null : next;
    const now = performance.now();
    if (final || now - lastSent >= 125) {
      lastSent = now;
      return onchange(next, final);
    }
  }

  /** Frame snap, then markers / the playhead / other times within 6 px (Shift: none). */
  function snapT(t: number, e: { shiftKey: boolean }, width: number, others: number[] = []): number {
    if (e.shiftKey) return t;
    const marks = (doc.markers ?? []).filter((m) => m.phase === phase).map((m) => m.t);
    return snapTo(snap(t, fps), [...marks, ms, ...others], range / Math.max(1, width));
  }
  /** Every key time of the phase (snap targets), except the ones moving. */
  function keyTimes(skip: Set<string>): number[] {
    const out: number[] = [];
    for (const e of doc.elements)
      for (const [lane, keys] of Object.entries(e.phases[phase]?.lanes ?? {}))
        keys?.forEach((k, i) => skip.has(refId({ el: e.name, phase, lane: lane as MotionLane, i })) || out.push(k.t));
    return out;
  }

  function preset(name: string, p: EditPhase, id: PresetId, unit: MotionUnit) {
    emit(applyPreset(doc, name, p, id, unit), true);
  }

  type Drag = { name: string; mode: "move" | "start" | "end"; x0: number; width: number; bar: { start: number; end: number }; base: MotionDoc };
  let drag: Drag | null = null;

  function down(e: PointerEvent, name: string, mode: Drag["mode"]) {
    if (phase === "hold") return;
    const el = doc.elements.find((x) => x.name === name);
    const bar = barOf(el, phase);
    const track = (e.currentTarget as HTMLElement).closest(".track") as HTMLElement | null;
    if (!bar || !track) return;
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    drag = { name, mode, x0: e.clientX, width: track.getBoundingClientRect().width, bar, base: doc };
  }
  function move(e: PointerEvent) {
    if (!drag || phase === "hold") return;
    const p = phase;
    const { bar, base, name } = drag;
    const raw = ((e.clientX - drag.x0) / Math.max(1, drag.width)) * range;
    const edge = drag.mode === "end" ? bar.end : bar.start;
    const dt = snapT(edge + raw, e, drag.width, keyTimes(new Set())) - edge;
    const next =
      drag.mode === "move"
        ? moveBar(base, name, p, bar.start + dt)
        : drag.mode === "start"
          ? stretchBar(base, name, p, Math.min(bar.start + dt, bar.end - 1), bar.end)
          : stretchBar(base, name, p, bar.start, Math.max(bar.end + dt, bar.start + 1));
    emit(next, false);
  }
  function up() {
    if (!drag) return;
    drag = null;
    if (!working) return;
    const sent = emit(working, true);
    // Letting go of a bar plays the phase once from the start, once the preview has the timing.
    void Promise.resolve(sent).then(replay, replay);
  }
  function replay() {
    if (phase === "hold" || drag) return;
    stop();
    ms = 0;
    toggle();
  }

  /** Scrubbing on the ruler or an empty part of a track. */
  function scrub(e: PointerEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const at = (x: number) => {
      const t = ((x - r.left) / Math.max(1, r.width)) * range;
      ms = Math.max(0, Math.min(range, e.shiftKey ? t : snap(t, fps)));
    };
    stop();
    at(e.clientX);
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture?.(e.pointerId);
    const mv = (ev: PointerEvent) => at(ev.clientX);
    const done = () => {
      el.removeEventListener("pointermove", mv);
      el.removeEventListener("pointerup", done);
      el.removeEventListener("pointercancel", done);
    };
    el.addEventListener("pointermove", mv);
    el.addEventListener("pointerup", done);
    el.addEventListener("pointercancel", done);
  }

  function onkeydown(e: KeyboardEvent) {
    const t = e.target as HTMLElement;
    if (t.closest("input, select, textarea, [role=listbox]")) return;
    const frameMs = 1000 / fps;
    if (e.key === " ") {
      e.preventDefault();
      toggle();
    } else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      e.preventDefault();
      stop();
      const d = (e.key === "ArrowLeft" ? -1 : 1) * frameMs * (e.shiftKey ? 10 : 1);
      ms = Math.max(0, Math.min(range, snap(ms + d, fps)));
    } else if (e.key === "Home") {
      ms = 0;
    } else if (e.key === "End") {
      ms = playEnd;
    } else if (e.key === "F2" && markerSel && markers.some((m) => m.id === markerSel)) {
      e.preventDefault();
      startRename(markerSel);
    } else if (advanced) {
      keyCommand(e);
    }
  }

  // ---- Lanes (Advanced) ------------------------------------------------------------------------
  const advanced = $derived(isAdvanced());
  let expanded = $state.raw<ReadonlySet<string>>(new Set());
  let selected = $state.raw<ReadonlySet<string>>(new Set());
  /** The lane K adds keys to (the last one clicked). */
  let focusLane = $state<{ el: string; lane: MotionLane } | null>(null);
  let clipboard: Copied[] = [];
  const refs = $derived([...selected].map(parseRef));
  const one = $derived.by(() => {
    if (refs.length !== 1) return null;
    const r = refs[0];
    const keys = keysOf(doc, r.el, r.phase, r.lane);
    return keys[r.i] ? { ref: r, key: keys[r.i], count: keys.length } : null;
  });
  // A selection from another phase (or keys that are gone) is dropped.
  $effect(() => {
    const keep = refs.filter((r) => r.phase === phase && keysOf(doc, r.el, r.phase, r.lane)[r.i]);
    if (keep.length !== refs.length) selected = new Set(keep.map(refId));
  });

  const lanesOf = (name: string) => {
    const el = doc.elements.find((e) => e.name === name);
    const lanes = el?.phases[phase]?.lanes ?? {};
    return LANES.filter((l) => lanes[l.id]?.length).map((l) => l.id);
  };
  function toggleRow(name: string) {
    const n = new Set(expanded);
    if (n.has(name)) n.delete(name);
    else n.add(name);
    expanded = n;
  }
  function unitOf(name: string): MotionUnit {
    return rows.find((r) => r.name === name)?.unit ?? "px";
  }

  function keyDown(e: PointerEvent, r: KeyRef) {
    e.stopPropagation();
    focusLane = { el: r.el, lane: r.lane };
    const id = refId(r);
    if (e.shiftKey) {
      const n = new Set(selected);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      selected = n;
      return;
    }
    if (!selected.has(id)) selected = new Set([id]);
    const track = (e.currentTarget as HTMLElement).closest(".track") as HTMLElement | null;
    if (!track) return;
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    keyDrag = { x0: e.clientX, width: track.getBoundingClientRect().width, base: doc, refs: [...selected].map(parseRef) };
  }
  let keyDrag: { x0: number; width: number; base: MotionDoc; refs: KeyRef[] } | null = null;
  function keyMove(e: PointerEvent) {
    if (!keyDrag) return;
    const raw = ((e.clientX - keyDrag.x0) / Math.max(1, keyDrag.width)) * range;
    // The first moving key snaps; the others keep their distance to it.
    const first = keyDrag.refs[0];
    const t0 = keysOf(keyDrag.base, first.el, first.phase, first.lane)[first.i]?.t ?? 0;
    const dt = snapT(t0 + raw, e, keyDrag.width, keyTimes(new Set(keyDrag.refs.map(refId)))) - t0;
    emit(moveKeys(keyDrag.base, keyDrag.refs, dt), false);
  }
  function keyUp() {
    if (!keyDrag) return;
    keyDrag = null;
    if (working) emit(working, true);
  }

  /** Box select on a lane's empty part (Shift adds). */
  function laneDown(e: PointerEvent, el: string, lane: MotionLane) {
    focusLane = { el, lane };
    const box = e.currentTarget as HTMLElement;
    const r = box.getBoundingClientRect();
    const tAt = (x: number) => ((x - r.left) / Math.max(1, r.width)) * range;
    const t0 = tAt(e.clientX);
    const start = e.shiftKey ? new Set(selected) : new Set<string>();
    box.setPointerCapture?.(e.pointerId);
    const apply = (x: number) => {
      const [a, b] = [Math.min(t0, tAt(x)), Math.max(t0, tAt(x))];
      const n = new Set(start);
      keysOf(doc, el, phase, lane).forEach((k, i) => {
        if (k.t >= a && k.t <= b) n.add(refId({ el, phase, lane, i }));
      });
      selected = n;
    };
    apply(e.clientX);
    const mv = (ev: PointerEvent) => apply(ev.clientX);
    const done = () => {
      box.removeEventListener("pointermove", mv);
      box.removeEventListener("pointerup", done);
    };
    box.addEventListener("pointermove", mv);
    box.addEventListener("pointerup", done);
  }

  function patchKey(r: KeyRef, patch: Partial<MotionKey>) {
    emit(setKey(doc, r, patch), true);
  }

  /** px ⇄ % for every value key of the selected key's lane, against the element's box. */
  async function changeUnit(r: KeyRef, to: MotionUnit) {
    const rep = await bridge.report();
    const box = rep?.els.find((x) => x.name === r.el);
    const size = { w: box?.bw ?? 0, h: box?.bh ?? 0 };
    let next = doc;
    keysOf(doc, r.el, r.phase, r.lane).forEach((k, i) => {
      if (k.rest || k.v === undefined) return;
      next = setKey(next, { ...r, i }, { v: convertUnit(r.lane, k.v, to, size), u: to });
    });
    emit(next, true);
  }

  function keyCommand(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    if (k === "k" && !mod && focusLane && phase !== "hold") {
      e.preventDefault();
      const r = addKey(doc, focusLane.el, phase, focusLane.lane, ms);
      if (r) {
        emit(r.doc, true);
        selected = new Set([refId(r.ref)]);
      }
    } else if (k === "k" && !mod && focusLane) {
      e.preventDefault();
      const r = addKey(doc, focusLane.el, phase, focusLane.lane, ms);
      if (r) emit(r.doc, true);
    } else if (k === "m" && !mod && !e.altKey && !e.repeat) {
      e.preventDefault();
      newMarker();
    } else if ((e.key === "Delete" || e.key === "Backspace") && markerSel) {
      e.preventDefault();
      emit(removeMarker(doc, markerSel), true);
      markerSel = null;
    } else if ((e.key === "Delete" || e.key === "Backspace") && refs.length) {
      e.preventDefault();
      emit(deleteKeys(doc, refs), true);
      selected = new Set();
    } else if (e.key === "F9" && refs.length) {
      e.preventDefault();
      let next = doc;
      for (const r of refs) next = setKey(next, r, { ease: "inOut" });
      emit(next, true);
    } else if (mod && k === "c" && refs.length) {
      e.preventDefault();
      clipboard = copyKeys(doc, refs);
    } else if (mod && k === "v" && clipboard.length && (focusLane || refs[0])) {
      e.preventDefault();
      emit(pasteKeys(doc, focusLane?.el ?? refs[0].el, clipboard, ms), true);
    } else if (mod && k === "z") {
      e.preventDefault();
      const d = e.shiftKey ? history.redo(doc) : history.undo(doc);
      if (d) {
        working = null;
        onchange(d, true);
      }
    } else if (mod && k === "y") {
      e.preventDefault();
      const d = history.redo(doc);
      if (d) onchange(d, true);
    }
  }

  /** A click in the preview while picking: name the element (if it has no name yet) and give it
   *  a fade in and out to start from. */
  export async function pickAt(x: number, y: number) {
    picking = false;
    const p = await bridge.pick(x, y);
    if (!p?.path) return;
    const source = readHtml();
    const el = atPath(rootOf(source), p.path);
    if (!el) return;
    let name = el.attrs.get("data-anim")?.value ?? "";
    if (!name) {
      name = suggestName(el, new Set(rows.map((r) => r.name)));
      onhtml(setAnimName(source, el, name));
    }
    if (!doc.elements.some((e) => e.name === name)) {
      const unit: MotionUnit = el.attrs.has("data-each") || /\{\{/.test(el.text) ? "%" : "px";
      let next = applyPreset(doc, name, "in", "fade", unit);
      next = applyPreset(next, name, "out", "fade", unit);
      emit(next, true);
    }
  }

  // ---- Move in the preview ----------------------------------------------------------------------
  type PreviewDrag = { name: string; x0: number; y0: number; px: [number, number]; at: [number, number]; scale: number; bw: number; bh: number; units: [MotionUnit, MotionUnit]; ready: boolean };
  let pdrag: PreviewDrag | null = null;

  const unitOfLane = (name: string, lane: MotionLane) =>
    keysOf(doc, name, phase, lane).find((k) => k.u)?.u ?? unitOf(name);
  const toPx = (v: number, u: MotionUnit, len: number) => (u === "%" ? (v * len) / 100 : v);
  const fromPx = (px: number, u: MotionUnit, len: number) => (u === "%" ? (len > 0 ? (px * 100) / len : 0) : px);

  export async function dragAt(kind: "down" | "move" | "up", x: number, y: number) {
    if (kind === "down") {
      pdrag = null;
      if (phase === "hold") return;
      stop();
      const p = await bridge.pick(x, y);
      if (!p?.name) return;
      const rep = await bridge.report();
      const box = rep?.els.find((b) => b.name === p.name);
      if (!box) return;
      const units: [MotionUnit, MotionUnit] = [unitOfLane(p.name, "x"), unitOfLane(p.name, "y")];
      const vx = valueAt("x", keysOf(doc, p.name, phase, "x"), ms)[0];
      const vy = valueAt("y", keysOf(doc, p.name, phase, "y"), ms)[0];
      const px: [number, number] = [round(toPx(vx, units[0], box.bw)), round(toPx(vy, units[1], box.bh))];
      pdrag = { name: p.name, x0: x, y0: y, px, at: px, scale: box.bw > 0 ? box.w / box.bw : 1, bw: box.bw, bh: box.bh, units, ready: true };
      return;
    }
    const d = pdrag;
    if (!d?.ready) return;
    if (kind === "move") {
      d.at = [round(d.px[0] + (x - d.x0) / d.scale), round(d.px[1] + (y - d.y0) / d.scale)];
      bridge.override(d.name, { translate: `${d.at[0]}px ${d.at[1]}px` });
      return;
    }
    pdrag = null;
    const moved = d.at[0] !== d.px[0] || d.at[1] !== d.px[1];
    let next: MotionDoc | null = doc;
    if (moved) {
      if (d.at[0] !== d.px[0]) next = next && writeAt(next, d.name, phase, "x", ms, round(fromPx(d.at[0], d.units[0], d.bw)), d.units[0], fps);
      if (d.at[1] !== d.px[1]) next = next && writeAt(next, d.name, phase, "y", ms, round(fromPx(d.at[1], d.units[1], d.bh)), d.units[1], fps);
    }
    if (!moved || !next) {
      bridge.override(d.name, null);
      return;
    }
    // One draft; the override goes once the preview has it (and has re-seeked).
    await emit(next, true);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    bridge.override(d.name, null);
  }
  const round = (v: number) => Math.round(v * 1000) / 1000;

  // ---- Markers ----------------------------------------------------------------------------------
  let markerSel = $state<string | null>(null);
  let renaming = $state<string | null>(null);
  const markers = $derived((doc.markers ?? []).filter((m) => m.phase === phase));
  function newMarker() {
    const r = addMarker(doc, phase, ms);
    emit(r.doc, true);
    markerSel = r.id;
  }
  /** M (outside the dock or in the preview): a marker at the playhead, also while playing. */
  function markKey() {
    if (advanced) newMarker();
  }
  /** Click on a marker's label, double-click or F2 on a marker: its name becomes a text field. */
  function startRename(id: string) {
    markerSel = id;
    renaming = id;
  }
  /** Enter / a click outside saves (an empty or unchanged name keeps the old one), Esc cancels.
   *  Enter and Esc give the focus back to the marker. */
  function endRename(id: string, value: string | null, refocus: boolean) {
    if (renaming !== id) return;
    renaming = null;
    const old = (doc.markers ?? []).find((m) => m.id === id);
    const name = value?.trim().slice(0, 40) ?? "";
    if (old && name && name !== old.name) emit(renameMarker(doc, id, name), true);
    if (refocus) void tick().then(() => grid?.querySelector<HTMLElement>(`[data-marker="${CSS.escape(id)}"]`)?.focus());
  }
  const focusField = (el: HTMLInputElement) => {
    el.focus();
    el.select();
  };
  function markerDown(e: PointerEvent, id: string, t0: number) {
    e.stopPropagation();
    markerSel = id;
    const ruler = (e.currentTarget as HTMLElement).closest(".ruler") as HTMLElement | null;
    if (!ruler) return;
    const w = ruler.getBoundingClientRect().width;
    const x0 = e.clientX;
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    const el = e.currentTarget as HTMLElement;
    const base = doc;
    const mv = (ev: PointerEvent) => {
      const t = Math.max(0, Math.min(range, t0 + ((ev.clientX - x0) / Math.max(1, w)) * range));
      emit(moveMarker(base, id, ev.shiftKey ? t : snap(t, fps)), false);
    };
    const done = () => {
      el.removeEventListener("pointermove", mv);
      el.removeEventListener("pointerup", done);
      if (working) emit(working, true);
    };
    el.addEventListener("pointermove", mv);
    el.addEventListener("pointerup", done);
  }

  // ---- Hand-written animations (locked rows) -----------------------------------------------------
  let handTimer: ReturnType<typeof setTimeout> | undefined;
  /** Until the first report: the dock still rests on the in phase's end it opened at. */
  let firstReport = true;
  $effect(() => {
    void htmlRev;
    void phase;
    void origin;
    clearTimeout(handTimer);
    // After the preview has the look (and the dock's seek): what it plays besides the timeline.
    handTimer = setTimeout(async () => {
      const r = await bridge.report();
      const atRest = firstReport && phase === "in" && !playing && ms === inEnd(doc);
      firstReport = false;
      hand = r ? r.anims.filter((a) => Number.isFinite(a.duration) && Number.isFinite(a.delay)) : [];
      // Opening shows the graphic as it rests on air, also when only hand-written CSS animates it.
      if (atRest) ms = inStop;
    }, 400);
    return () => clearTimeout(handTimer);
  });

  function takeOverHand(a: HandAnim) {
    if (phase === "hold") return;
    let name = a.el;
    if (!name) {
      const source = readHtml();
      const el = a.path ? atPath(rootOf(source), a.path) : null;
      if (!el) return;
      name = suggestName(el, new Set(rows.map((r) => r.name)));
      onhtml(setAnimName(source, el, name));
    }
    const total = a.duration * (Number.isFinite(a.iterations) ? a.iterations : 1);
    const unit = unitOf(name);
    const p = phase;
    emit(takeOver(doc, name, p, a.delay, total, unit, (start, len) => copyLanes(a, p, start, len, unit)), true);
  }

  // ---- Generated CSS and Detach (Advanced) -------------------------------------------------------
  let cssOpen = $state(false);
  let cssText = $state("");
  $effect(() => {
    if (!cssOpen) return;
    const d = doc;
    const h = html;
    const timer = setTimeout(() => {
      compileMotion(d, h).then(
        (c) => (cssText = c.css || "/* Nothing animates yet. */"),
        (e) => (cssText = `/* ${String((e as { message?: string })?.message ?? e)} */`),
      );
    }, 150);
    return () => clearTimeout(timer);
  });

  let detaching = $state<string | null>(null);
  async function detach(name: string) {
    detaching = null;
    detachAsked = true;
    try {
      const r = await detachMotion(doc, readHtml(), name);
      if (r.css) oncss(r.css);
      emit(r.motion, true);
    } catch {
      // The timeline is unchanged; the save status shows real problems.
    }
  }
  function askDetach(name: string) {
    if (detachAsked) void detach(name);
    else detaching = name;
  }

  const loopOptions = LOOPS.map((l) => ({ value: l.id, label: l.label }));
  const presetOptions = PRESETS.map((p) => ({ value: p.id, label: p.label }));
  const pct = (t: number) => `${(Math.min(range, Math.max(0, t)) / range) * 100}%`;
</script>

<svelte:window
  onpointermove={(e) => (move(e), keyMove(e))}
  onpointerup={() => (up(), keyUp())}
/>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="dock" aria-labelledby="{uid}-h" {onkeydown}>
  <header class="bar">
    <h2 class="section-label" id="{uid}-h">Motion</h2>
    <IconButton label={playing ? "Pause" : "Play"} size="sm" onclick={toggle}>
      {#if playing}<Pause size={14} />{:else}<Play size={14} />{/if}
    </IconButton>
    <IconButton label="Back to the start" size="sm" onclick={restart}><RotateCcw size={14} /></IconButton>
    <div class="phases" role="tablist" aria-label="Phase">
      {#each [["in", "In"], ["hold", "Hold"], ["out", "Out"]] as [p, label] (p)}
        <button type="button" role="tab" class="vf" aria-selected={phase === p} onclick={() => setPhase(p as MotionPhase)}>{label}</button>
      {/each}
    </div>
    <span class="mono readout" aria-live="off">{(ms / 1000).toFixed(2)} s · f{frameNo}</span>
    <Select
      size="sm"
      aria-label="Preview speed"
      value={speed}
      options={[{ value: "0.25", label: "0.25×" }, { value: "0.5", label: "0.5×" }, { value: "1", label: "1×" }, { value: "2", label: "2×" }]}
      onchange={(v) => (speed = v)}
    />
    {#if zoom > ZOOM_MIN}
      <Button size="sm" variant="ghost" title="Zoom to fit (Ctrl + wheel zooms)" aria-label="Zoom {Math.round(zoom * 100)} %, zoom to fit" onclick={() => (zoomWanted = ZOOM_MIN)}>
        <span class="mono">{Math.round(zoom * 100)} %</span>
      </Button>
    {/if}
    <span class="grow"></span>
    {#if advanced}
      <Button size="sm" variant="ghost" title="Add a marker at the playhead (M)" onclick={newMarker}>
        {#snippet icon()}<Flag size={14} />{/snippet}
        Marker
      </Button>
      <Button size="sm" variant={cssOpen ? "primary" : "ghost"} aria-pressed={cssOpen} onclick={() => (cssOpen = !cssOpen)}>
        {#snippet icon()}<Code size={14} />{/snippet}
        CSS
      </Button>
      <Button size="sm" variant={moving ? "primary" : "ghost"} aria-pressed={moving} disabled={!origin || phase === "hold"} onclick={() => ((moving = !moving), (picking = false))}>
        {#snippet icon()}<Move size={14} />{/snippet}
        Move
      </Button>
    {/if}
    <Button size="sm" variant={picking ? "primary" : "ghost"} disabled={!origin} onclick={() => ((picking = !picking), (moving = false))}>
      {#snippet icon()}<Crosshair size={14} />{/snippet}
      {picking ? "Click an element in the preview" : "Animate…"}
    </Button>
  </header>

  <div class="grid" bind:this={grid} style:--zoom={zoom}>
    <div class="head-cell"></div>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="ruler track" onpointerdown={scrub}>
      {#each ticks as t (t)}
        <span class="tick mono" style:left={pct(t)}>{t / 1000} s</span>
      {/each}
      {#if phase === "out"}<span class="cap" title="Out animations end within 3 s">3 s cap</span>{/if}
      {#each markers as m (m.id)}
        <!-- The pin selects and drags; the label renames. -->
        <div class="marker" class:sel={markerSel === m.id} style:left={pct(m.t)}>
          <button
            type="button"
            class="pin vf"
            data-marker={m.id}
            aria-label="Marker {m.name}"
            title="{m.name} · {m.t} ms"
            onpointerdown={(e) => markerDown(e, m.id, m.t)}
            ondblclick={() => startRename(m.id)}
          ></button>
          {#if renaming === m.id}
            <input
              class="marker-name"
              aria-label="Marker name"
              value={m.name}
              maxlength="40"
              {@attach focusField}
              onpointerdown={(e) => e.stopPropagation()}
              onkeydown={(e) => {
                e.stopPropagation();
                if (e.key === "Enter") endRename(m.id, e.currentTarget.value, true);
                else if (e.key === "Escape") endRename(m.id, null, true);
              }}
              onblur={(e) => endRename(m.id, e.currentTarget.value, false)}
            />
          {:else}
            <button
              type="button"
              class="label vf"
              aria-label="Rename marker {m.name}"
              title="Click to rename"
              onpointerdown={(e) => e.stopPropagation()}
              onclick={() => startRename(m.id)}
            >{m.name}</button>
          {/if}
        </div>
      {/each}
      <span class="playhead" style:left={pct(ms)}></span>
    </div>

    {#each rows as r (r.name)}
      {@const el = doc.elements.find((e) => e.name === r.name)}
      {@const p = phase === "hold" ? null : (phase as EditPhase)}
      {@const bar = p ? barOf(el, p) : null}
      <div class="head-cell row-head" class:hidden={hidden.has(r.name)}>
        {#if !r.orphan}
          <IconButton
            size="sm"
            label="{hidden.has(r.name) ? 'Show' : 'Hide'} {r.name} in the preview"
            tooltip="right"
            pressed={hidden.has(r.name)}
            pressedFill={false}
            onclick={() => toggleHidden(r.name)}
          >
            {#if hidden.has(r.name)}<EyeOff size={14} />{:else}<Eye size={14} />{/if}
          </IconButton>
        {/if}
        {#if advanced && el}
          <button type="button" class="expand vf" aria-expanded={expanded.has(r.name)} aria-label="{expanded.has(r.name) ? 'Collapse' : 'Expand'} {r.name}" onclick={() => toggleRow(r.name)}>
            {#if expanded.has(r.name)}<ChevronDown size={14} />{:else}<ChevronRight size={14} />{/if}
          </button>
        {/if}
        <span class="name" title={r.name}>{r.name}</span>
        {#if r.orphan}
          <span class="orphan">Not in the HTML</span>
        {:else if p}
          <Select
            size="sm"
            aria-label="{p === 'in' ? 'In' : 'Out'} animation of {r.name}"
            value={presetOf(el, p, r.unit) ?? "custom"}
            options={presetOf(el, p, r.unit) ? presetOptions : [{ value: "custom", label: "Custom" }, ...presetOptions]}
            onchange={(v) => v !== "custom" && preset(r.name, p, v as PresetId, r.unit)}
          />
          {#if r.list && el}
            <NumberInput
              aria-label="Delay between rows of {r.name}"
              value={el.stagger?.each ?? 0}
              min={0}
              max={2000}
              step={10}
              digits={4}
              suffix="ms each"
              onchange={(v) => emit(setStagger(doc, r.name, v), true)}
            />
          {/if}
        {:else}
          <Select
            size="sm"
            aria-label="Loop of {r.name}"
            value={loopOf(el, r.unit) ?? "custom"}
            options={loopOf(el, r.unit) ? loopOptions : [{ value: "custom", label: "Custom" }, ...loopOptions]}
            onchange={(v) => v !== "custom" && emit(applyLoop(doc, r.name, v as LoopId, r.unit), true)}
          />
          {#if el?.phases.hold}
            <NumberInput
              aria-label="Loop length of {r.name}"
              value={el.phases.hold.length / 1000}
              min={0.1}
              max={60}
              step={0.1}
              digits={4}
              suffix="s"
              onchange={(s) => emit(setHoldLength(doc, r.name, s * 1000), true)}
            />
          {/if}
        {/if}
        {#if advanced && el && !r.orphan}
          <Button size="sm" variant="ghost" onclick={() => askDetach(r.name)}>Detach</Button>
        {/if}
      </div>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="track" onpointerdown={scrub}>
        {#if bar}
          <div
            class="span"
            role="slider"
            tabindex="-1"
            aria-label="{r.name}: {bar.start} to {bar.end} ms"
            aria-valuenow={bar.start}
            style:left={pct(bar.start)}
            style:width={pct(bar.end - bar.start)}
            onpointerdown={(e) => down(e, r.name, "move")}
          >
            <span class="edge start" onpointerdown={(e) => down(e, r.name, "start")}></span>
            <span class="edge end" onpointerdown={(e) => down(e, r.name, "end")}></span>
          </div>
        {:else if phase === "hold" && el?.phases.hold}
          <div class="span loop" style:left="0" style:width={pct(el.phases.hold.length)}></div>
        {/if}
        <span class="playhead" style:left={pct(ms)}></span>
      </div>
      {#if advanced && expanded.has(r.name)}
        {#each lanesOf(r.name) as lane (lane)}
          <div class="head-cell lane-head">
            <span class="lane-name">{laneLabel(lane)}</span>
            {#if hasUnit(lane)}<span class="muted small mono">{keysOf(doc, r.name, phase, lane).find((k) => k.u)?.u ?? "px"}</span>{/if}
            <span class="grow"></span>
            <IconButton label="Remove {laneLabel(lane)} from {r.name}" size="sm" onclick={() => emit(removeLane(doc, r.name, phase, lane), true)}><X size={12} /></IconButton>
          </div>
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="track lane" onpointerdown={(e) => laneDown(e, r.name, lane)}>
            {#each keysOf(doc, r.name, phase, lane) as k, i (i)}
              {@const id = refId({ el: r.name, phase, lane, i })}
              <span
                class="key"
                class:rest={k.rest}
                class:sel={selected.has(id)}
                role="option"
                tabindex="-1"
                aria-selected={selected.has(id)}
                aria-label="{laneLabel(lane)} key at {k.t} ms{k.rest ? ', rest' : ''}"
                style:left={pct(k.t)}
                onpointerdown={(e) => keyDown(e, { el: r.name, phase, lane, i })}
              ></span>
            {/each}
            <span class="playhead" style:left={pct(ms)}></span>
          </div>
        {/each}
        {@const missing = LANES.filter((l) => !lanesOf(r.name).includes(l.id))}
        {#if missing.length}
          <div class="head-cell lane-head">
            <Select
              size="sm"
              aria-label="Add a lane to {r.name}"
              value=""
              options={[{ value: "", label: "Add lane…" }, ...missing.map((l) => ({ value: l.id, label: l.label }))]}
              onchange={(l) => l && emit(addLane(doc, r.name, phase, l as MotionLane, phase === "hold" ? 0 : ms, unitOf(r.name)), true)}
            />
          </div>
          <div class="track lane"></div>
        {/if}
      {/if}
    {:else}
      <div class="empty muted"><p>No motion yet.<HelpTip text={EMPTY_HELP} /></p><Hint text={EMPTY_HELP} /></div>
    {/each}
    {#each hand as a, i (i)}
      <div class="head-cell row-head locked">
        <Lock size={12} aria-hidden="true" />
        <span class="name" title="{a.el ?? 'element'} · {a.name}">{a.el ?? "element"} · <span class="mono">{a.name}</span></span>
        {#if phase !== "hold"}
          <Button size="sm" variant="ghost" onclick={() => takeOverHand(a)}>Take over</Button>
        {/if}
      </div>
      <div class="track">
        <div class="span locked-span" style:left={pct(a.delay)} style:width={pct(a.duration * (Number.isFinite(a.iterations) ? a.iterations : 1))} title="Written in the template's CSS"></div>
      </div>
    {/each}
  </div>
  {#if advanced && cssOpen}
    <pre class="css mono" aria-label="Generated CSS">{cssText}</pre>
  {/if}
  {#if advanced && one}
    <Inspector
      key={one.key}
      ref={one.ref}
      count={one.count}
      {fps}
      onpatch={(p) => patchKey(one.ref, p)}
      onunit={(u) => void changeUnit(one.ref, u)}
    />
  {/if}
</section>

{#if detaching}
  <ConfirmDialog
    title="Detach to CSS?"
    message="“{detaching}” leaves the timeline: its animation is added to the template's CSS, where you edit it by hand. Undo with Ctrl+Z in the timeline and the CSS editor."
    confirmLabel="Detach"
    onconfirm={() => detaching && detach(detaching)}
    oncancel={() => (detaching = null)}
  />
{/if}

<style>
  .dock {
    display: flex;
    flex-direction: column;
    min-height: 0;
    border-top: 1px solid var(--line);
    background: var(--surface-1);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-height: var(--row-h);
    padding: var(--s-1) var(--s-3);
    border-bottom: 1px solid var(--line);
  }
  .phases {
    display: inline-flex;
    gap: 2px;
    padding: 2px;
    border-radius: var(--r-control);
    background: var(--surface-2);
  }
  .phases button {
    height: 22px;
    padding: 0 var(--s-2);
    border-radius: var(--r-control);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .phases button[aria-selected="true"] {
    background: var(--surface-3);
    color: var(--text);
  }
  .readout {
    min-width: 9ch;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .grow {
    flex: 1;
  }
  .grid {
    display: grid;
    grid-template-columns: minmax(12rem, 18rem) minmax(0, 1fr);
    overflow: auto;
    max-height: 16rem;
  }
  /* The names stay put while a zoomed timeline scrolls sideways under them. */
  .head-cell {
    position: sticky;
    left: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-height: var(--row-h);
    padding: 0 var(--s-3);
    border-bottom: 1px solid var(--line);
    border-right: 1px solid var(--line);
    background: var(--surface-1);
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }
  /* An element's name keeps its width (up to 7rem) beside the eye, the chevron and the preset:
     the preset menu gives way first. */
  .row-head:not(.locked) .name {
    flex: none;
    max-width: 7rem;
  }
  /* Hidden in the preview (the eye): the name dims. */
  .row-head.hidden .name {
    color: var(--text-muted);
  }
  .orphan {
    color: var(--warning);
    font-size: var(--fs-xs);
  }
  /* Zoomed: every track is `--zoom` × the visible width (the grid scrolls sideways). */
  .track {
    position: relative;
    width: calc(var(--zoom, 1) * 100%);
    min-height: var(--row-h);
    border-bottom: 1px solid var(--line);
    cursor: text;
    touch-action: none;
  }
  .ruler {
    min-height: 40px;
    cursor: ew-resize;
  }
  .tick {
    position: absolute;
    top: 4px;
    padding-left: 3px;
    border-left: 1px solid var(--line-strong);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    white-space: nowrap;
  }
  .cap {
    position: absolute;
    top: 4px;
    right: 4px;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
  /* A marker: the pin (its line and flag; select, drag) and the label beside it (rename). */
  .marker {
    position: absolute;
    bottom: 0;
    display: flex;
    align-items: flex-end;
    margin-left: -1px;
  }
  .pin {
    position: relative;
    flex: none;
    width: 8px;
    height: 22px;
    padding: 0;
    border: 0;
    border-left: 2px solid var(--warning);
    background: none;
    cursor: ew-resize;
  }
  .pin::before {
    content: "";
    position: absolute;
    top: 0;
    left: 0;
    width: 6px;
    height: 6px;
    border-radius: 0 var(--r-sm) var(--r-sm) 0;
    background: var(--warning);
  }
  .label {
    max-width: 8rem;
    padding: 0 4px;
    overflow: hidden;
    border: 0;
    border-radius: var(--r-sm);
    background: none;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-xs);
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: text;
  }
  .label:hover,
  .marker.sel .label {
    background: var(--surface-2);
  }
  .marker-name {
    width: 8rem;
    font-size: var(--fs-xs);
  }
  .playhead {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 1px;
    background: var(--accent);
    pointer-events: none;
  }
  .span {
    position: absolute;
    top: 6px;
    bottom: 6px;
    min-width: 6px;
    border-radius: var(--r-control);
    background: var(--selected-bg);
    box-shadow: inset 0 0 0 1px var(--accent);
    cursor: grab;
  }
  .span.loop {
    cursor: default;
    box-shadow: inset 0 0 0 1px var(--line-strong);
    background: var(--surface-2);
  }
  .edge {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 6px;
    cursor: ew-resize;
  }
  .edge.start {
    left: -3px;
  }
  .edge.end {
    right: -3px;
  }
  .expand {
    display: inline-grid;
    place-items: center;
    width: 20px;
    height: 20px;
    margin-left: -6px;
    border-radius: var(--r-control);
    color: var(--text-muted);
  }
  .lane-head {
    padding-left: var(--s-6);
    background: var(--surface-1);
  }
  .lane-name {
    font-size: var(--fs-sm);
  }
  .track.lane {
    background: var(--surface-1);
    cursor: crosshair;
  }
  .key {
    position: absolute;
    top: 50%;
    width: 10px;
    height: 10px;
    margin: -5px 0 0 -5px;
    transform: rotate(45deg);
    background: var(--text-muted);
    cursor: grab;
  }
  .key.rest {
    background: var(--surface-1);
    box-shadow: inset 0 0 0 1px var(--text-muted);
  }
  .key.sel {
    background: var(--accent);
  }
  .key.rest.sel {
    background: var(--surface-1);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .locked {
    color: var(--text-muted);
  }
  .locked-span {
    cursor: default;
    background: var(--surface-2);
    box-shadow: inset 0 0 0 1px var(--line-strong);
  }
  .css {
    max-height: 12rem;
    margin: 0;
    padding: var(--s-2) var(--s-3);
    overflow: auto;
    border-top: 1px solid var(--line);
    font-size: var(--fs-xs);
    white-space: pre;
  }
  .empty {
    grid-column: 1 / -1;
    margin: 0;
    padding: var(--s-3);
    font-size: var(--fs-sm);
  }
  .small {
    font-size: var(--fs-sm);
  }
</style>
