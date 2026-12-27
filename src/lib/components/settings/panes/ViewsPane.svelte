<!--
  Preferences > Views (lazy): the saved views on this computer (`prefs.views`): rename, Open at
  start (at most one: it opens when Kinetra starts, once the first project is open), Open, Delete.
  Views are saved from the main window (View › Views › Save view…, the palette), which knows its
  page. No props.
-->
<script lang="ts">
  import Hint from "$lib/components/Hint.svelte";
  import HelpTip from "$lib/components/HelpTip.svelte";
  const NONE_HELP = "Arrange your windows, then choose View › Views › Save view… in the main window.";
  import { toAppError } from "$lib/api";
  import { openView } from "$lib/api/popouts";
  import Button from "$lib/components/Button.svelte";
  import SettingsSection from "$lib/components/SettingsSection.svelte";
  import Switch from "$lib/components/Switch.svelte";
  import { prefs } from "$lib/stores/prefs.svelte";
  import { toasts } from "$lib/stores/toasts.svelte";
  import { VIEW_NAME_MAX, type SavedView, type ViewsPrefs } from "$lib/types";

  const views = $derived(prefs.value?.views ?? { list: [], startup: null });

  async function save(next: ViewsPrefs, what: string) {
    const p = prefs.value;
    if (!p) return;
    try {
      await prefs.update({ ...p, views: next });
    } catch (e) {
      toasts.push({ kind: "error", message: `Couldn't ${what}: ${toAppError(e).message}` });
    }
  }

  function rename(v: SavedView, name: string) {
    const n = name.trim();
    if (!n || n === v.name) return;
    void save({ ...views, list: views.list.map((x) => (x.id === v.id ? { ...x, name: n } : x)) }, "rename the view");
  }

  const setStartup = (v: SavedView, on: boolean) =>
    void save({ ...views, startup: on ? v.id : views.startup === v.id ? null : views.startup }, "change Open at start");

  const remove = (v: SavedView) =>
    void save(
      { list: views.list.filter((x) => x.id !== v.id), startup: views.startup === v.id ? null : views.startup },
      "delete the view",
    );

  async function open(v: SavedView) {
    try {
      await openView(v.id);
    } catch (e) {
      toasts.push({ kind: "error", message: toAppError(e).message });
    }
  }

  const windows = (v: SavedView) => (v.windows.length === 1 ? "1 pop-out" : `${v.windows.length} pop-outs`);
</script>

<SettingsSection title="Views">
  {#if views.list.length === 0}
    <p class="empty">No saved views.<HelpTip text={NONE_HELP} /></p>
    <Hint text={NONE_HELP} />
  {:else}
    <ul class="list" aria-label="Saved views">
      {#each views.list as v (v.id)}
        <li class="row">
          <input
            class="name"
            aria-label="Name of {v.name}"
            value={v.name}
            maxlength={VIEW_NAME_MAX}
            onchange={(e) => rename(v, e.currentTarget.value)}
          />
          <span class="count">{windows(v)}</span>
          <Switch label="Open at start" checked={views.startup === v.id} onchange={(on) => setStartup(v, on)} />
          <Button size="sm" onclick={() => void open(v)}>Open</Button>
          <Button size="sm" variant="danger" onclick={() => remove(v)} aria-label="Delete {v.name}">Delete</Button>
        </li>
      {/each}
    </ul>
  {/if}
</SettingsSection>

<style>
  .empty {
    margin: 0;
    color: var(--text-muted);
  }
  .list {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--s-3);
    min-height: var(--row-h);
    padding: var(--s-1) 0;
    border-bottom: 1px solid var(--line);
  }
  .name {
    flex: 1;
    min-width: 0;
    height: var(--control-h-sm);
    padding: 0 var(--s-2);
    border: 1px solid var(--line);
    border-radius: var(--r-control);
    background: var(--surface-1);
    color: var(--text);
    font: inherit;
  }
  .count {
    color: var(--text-muted);
    font-size: var(--fs-sm);
    white-space: nowrap;
  }
</style>
