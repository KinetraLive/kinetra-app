<!--
  One settings row, two columns: label (13px) + muted description on the left, the control on the
  right (left-aligned in its column, so every control in a section lines up). A full-width 1px
  divider sits above each row. Use inside SettingsSection, which sets the columns
  (--settings-cols) and is the size container: below 560px the row stacks.

  Props:
    label: string
    description?: string an explanation: shown under the label while "Show hints" is on, else in
                         a "?" tooltip beside it
    keep?: boolean       the description is data or a consequence (network access, moving files,
                         resetting, memory, the plan): always shown under the label
    for?: string         id of the control; makes the label a real <label for>
    stacked?: boolean    the control spans the full width below the label (lists, text areas)
    children: Snippet    the control(s)
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import HelpTip from "$lib/components/HelpTip.svelte";
  import { showHints } from "$lib/stores/prefs.svelte";

  type Props = {
    label: string;
    description?: string;
    keep?: boolean;
    for?: string;
    stacked?: boolean;
    children: Snippet;
  };

  let { label, description, keep = false, for: forId, stacked = false, children }: Props = $props();
  const inline = $derived(!!description && (keep || showHints()));
</script>

<div class="settings-row" class:stacked>
  <div class="text">
    {#if forId}
      <label class="label" for={forId}>{label}</label>
    {:else}
      <span class="label">{label}</span>
    {/if}
    {#if description && !keep}<HelpTip text={description} />{/if}
    {#if inline}<p class="desc">{description}</p>{/if}
  </div>
  <div class="control">{@render children()}</div>
</div>

<style>
  .settings-row {
    display: grid;
    grid-template-columns: var(--settings-cols, minmax(220px, 5fr) minmax(0, 7fr));
    align-items: center;
    gap: var(--s-2) var(--s-6);
    min-height: calc(var(--row-h) + var(--s-4));
    padding: var(--s-2) 0;
    border-top: 1px solid var(--line);
  }
  .settings-row.stacked {
    grid-template-columns: minmax(0, 1fr);
    align-items: stretch;
  }
  .text {
    min-width: 0;
  }
  .label {
    display: inline;
    font-size: var(--fs-md);
    font-weight: 500;
    line-height: 1.35;
    color: var(--text);
  }
  .desc {
    margin: 2px 0 0;
    max-width: 60ch;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    line-height: 1.4;
  }
  .control {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-width: 0;
  }

  @container (max-width: 560px) {
    .settings-row {
      grid-template-columns: minmax(0, 1fr);
      align-items: start;
    }
  }
</style>
