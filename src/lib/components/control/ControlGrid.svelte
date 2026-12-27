<!--
  ControlGrid: the visible screens as cards (ControlTile) in `columns` columns.

  Performance (hard rule): iframes follow LiveThumbs: only while the card is on screen, the window
  is visible and the server runs, at most CONTROL_LIVE_CAP (6) at once, the selected screen first.
  In Studio mode every card shows its Program and the selected card also its Preview, within the
  same cap: Program on at most cap − 1 cards, plus the selected card's Preview (only while its
  Program is live); the other cards' Preview is a placeholder until selected. 4 screens = 5 live.
  Hidden screens are not passed in, so they have no card and no iframe.

  Sizing: the cards' monitors fit the columns' width or the rows' height, whichever binds first
  (--rowh: the height of the page's tiles box, a size container that takes what the strip under
  it leaves, split into its rows), keeping the screen's aspect. Never more columns than screens,
  so one or two screens fill the width as well.

  Props:
    screens: LiveScreenView[]   visible screens, in order
    columns: number             1–6
    selectedId: string | null
    status: ServerStatus | null
    studio?: StudioUi | null    the studio chunk while Studio mode is on
    ctl?: ControlCtl            for the studio parts
    onselect: (id: string) => void
    onclear: (id: string) => void
-->
<script lang="ts">
  import { LiveThumbs } from "$lib/components/live/thumbs.svelte";
  import { screenUrl } from "$lib/stores/output-server.svelte";
  import type { LiveScreenView, ServerStatus } from "$lib/types";
  import { CONTROL_LIVE_CAP, type ControlCtl } from "./control.svelte";
  import ControlTile from "./ControlTile.svelte";

  type StudioUi = typeof import("./studio/ui.svelte");

  let {
    screens,
    columns,
    selectedId,
    status,
    studio = null,
    ctl,
    onselect,
    onclear,
  }: {
    screens: readonly LiveScreenView[];
    columns: number;
    selectedId: string | null;
    status: ServerStatus | null;
    studio?: StudioUi | null;
    ctl?: ControlCtl;
    onselect: (id: string) => void;
    onclear: (id: string) => void;
  } = $props();

  const running = $derived(status?.state === "running");
  const thumbs = new LiveThumbs({
    order: () => screens.map((s) => s.screen.id),
    running: () => running,
    // Studio mode: one of the cap goes to the selected card's Preview.
    cap: () => (studio ? CONTROL_LIVE_CAP - 1 : CONTROL_LIVE_CAP),
    first: () => selectedId,
  });
  $effect(() => () => thumbs.destroy());
  const cols = $derived(Math.max(1, Math.min(columns, screens.length)));
  const rows = $derived(Math.max(1, Math.ceil(screens.length / cols)));
</script>

<ul class="grid" style:--cols={cols} style:--rows={rows} aria-label="Screens">
  {#each screens as view (view.screen.id)}
    {@const id = view.screen.id}
    <li>
      <ControlTile
        {view}
        url={screenUrl(status, id)}
        live={thumbs.live.has(id)}
        note={thumbs.note(id)}
        width={thumbs.box(id).w}
        selected={id === selectedId}
        {studio}
        {ctl}
        previewLive={!!studio && id === selectedId && thumbs.live.has(id)}
        track={thumbs.track(id)}
        onselect={() => onselect(id)}
        onclear={() => onclear(id)}
      />
    </li>
  {/each}
</ul>

<style>
  .grid {
    /* A card's monitor height: the tiles box (the page's size container) less the gaps, split
       into rows, less a card's header and padding. */
    --rowh: calc(
      (100cqh - 2 * var(--vf-room) - (var(--rows) - 1) * var(--card-gap)) / var(--rows) - 44px - var(--s-2) - var(--s-3)
    );
    display: grid;
    grid-template-columns: repeat(var(--cols), minmax(0, 1fr));
    align-content: start;
    gap: var(--card-gap);
    margin: 0;
    padding: var(--vf-room);
    list-style: none;
  }
  li {
    min-width: 0;
  }
</style>
