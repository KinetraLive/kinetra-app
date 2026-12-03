<!--
  The Motion dock's key inspector (Advanced): the one selected key's time (ms, with its frame),
  value (per side for Clip), unit (px | %, converted so nothing moves), easing to the next key,
  and Rest where the key may be one. Presentational: changes go to `onpatch` / `onunit`.

  Props:
    key: MotionKey; ref: KeyRef; count: number (keys in its lane); fps: number
    onpatch: (patch: Partial<MotionKey>) => void
    onunit: (unit: MotionUnit) => void
-->
<script lang="ts">
  import NumberInput from "$lib/components/NumberInput.svelte";
  import Select from "$lib/components/Select.svelte";
  import Switch from "$lib/components/Switch.svelte";
  import type { MotionKey, MotionUnit } from "$lib/types";
  import { EASES, hasUnit, laneLabel, pinned, restValue, type KeyRef } from "./lanes";

  let {
    key,
    ref,
    count,
    fps,
    onpatch,
    onunit,
  }: {
    key: MotionKey;
    ref: KeyRef;
    count: number;
    fps: number;
    onpatch: (patch: Partial<MotionKey>) => void;
    onunit: (unit: MotionUnit) => void;
  } = $props();

  const pin = $derived(pinned(ref.phase, ref.i, count));
  const last = $derived(ref.i === count - 1);
  const v = $derived(key.rest || key.v === undefined ? restValue(ref.lane) : key.v);
  const num = $derived(typeof v === "number" ? v : "px" in v ? v.pct + v.px : 0);
  const unit = $derived(key.u ?? "px");
  const sides = ["top", "right", "bottom", "left"] as const;
  const scaleOf = (l: KeyRef["lane"]) => (l === "opacity" ? 100 : 1);
  const suffix = $derived(ref.lane === "rotate" ? "°" : ref.lane === "opacity" ? "%" : ref.lane === "scale" ? "×" : unit);
</script>

<div class="inspector" role="group" aria-label="Key">
  <span class="what">{ref.el} · {laneLabel(ref.lane)} · key at <span class="mono">f{Math.round((key.t * fps) / 1000)}</span></span>
  <NumberInput aria-label="Key time" value={key.t} min={0} max={60000} digits={5} suffix="ms" disabled={pin.time} onchange={(t) => onpatch({ t })} />
  {#if !key.rest}
    {#if ref.lane === "clip" && typeof v === "object" && !("px" in v)}
      {#each sides as s (s)}
        <NumberInput aria-label="Clip {s}" value={v[s]} step={0.1} digits={5} suffix={unit} onchange={(n) => onpatch({ v: { ...v, [s]: n } })} />
      {/each}
    {:else}
      <NumberInput
        aria-label="Value"
        value={Math.round(num * scaleOf(ref.lane) * 1000) / 1000}
        min={ref.lane === "opacity" ? 0 : ref.lane === "scale" ? 0 : -100000}
        max={ref.lane === "opacity" ? 100 : ref.lane === "scale" ? 100 : 100000}
        step={ref.lane === "scale" ? 0.01 : 0.1}
        digits={6}
        {suffix}
        onchange={(n) => onpatch({ v: n / scaleOf(ref.lane) })}
      />
    {/if}
    {#if hasUnit(ref.lane)}
      <div class="units" role="radiogroup" aria-label="Unit">
        {#each ["px", "%"] as u (u)}
          <button type="button" class="vf" role="radio" aria-checked={unit === u} onclick={() => unit !== u && onunit(u as MotionUnit)}>{u}</button>
        {/each}
      </div>
    {/if}
  {/if}
  {#if !last}
    <Select size="sm" aria-label="Easing to the next key" value={key.ease ?? "out"} options={EASES.map((e) => ({ value: e.id, label: e.label }))} onchange={(e) => onpatch({ ease: e as MotionKey["ease"] })} />
  {/if}
  <Switch label="Rest" checked={!!key.rest} disabled={pin.rest} onchange={(on) => onpatch({ rest: on })} />
</div>

<style>
  .inspector {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s-2);
    padding: var(--s-1) var(--s-3);
    border-top: 1px solid var(--line);
  }
  .what {
    font-size: var(--fs-sm);
    color: var(--text-muted);
  }
  .units {
    display: inline-flex;
    gap: 2px;
    padding: 2px;
    border-radius: var(--r-control);
    background: var(--surface-2);
  }
  .units button {
    height: 22px;
    min-width: 2.2rem;
    border-radius: var(--r-control);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .units button[aria-checked="true"] {
    background: var(--surface-3);
    color: var(--text);
  }
</style>
