<!--
  The app frame. A grid: the top bar across the full width, below it the sidebar and the content.
  Design B: the top bar and the sidebar sit on the canvas (--bg) with no dividers. The sidebar
  column (--nav-w, which the top bar also reads) is --rail-w (folded to icons) or --sidebar-w
  (labelled): `data-sidebar` is "open" (unfolded by the user), "folded" (folded by the user) or
  "auto" (no choice: labelled from 1600 px, SIDEBAR_WIDE_PX in ./sidebar.svelte.ts).

  Owns the shell's ONE keydown listener, on window in the capture phase so it runs before any
  element (CodeMirror included): every key goes through the command registry and the binding table
  ($lib/commands: runShortcut). A key that ran a command (or hit a conflict) is consumed: default
  prevented and propagation stopped, so an editor never also acts on it. Nothing runs while the
  palette is open (it handles its own keys, Esc included). Ctrl+K / Ctrl+P / Ctrl+Shift+P are the
  default keys of "palette.open", which opens the command palette (a lazy chunk, loaded on first
  open). Registers the shell's commands (navigation, theme, sidebar fold, Turn automation on / off, Apply
  style…) and
  provides the command context's `route` and `project`. Shows `flow-log` toasts (a Log action's "Toast") on every
  page, and `control-conflict` toasts (a MIDI input assigned twice ran nothing; links to Preferences >
  MIDI & OSC). Automation on / off shows in the sidebar's status card. On a route change the content scrolls
  back to the top and nothing animates: no page entry, and while the switch settles
  (SWITCH_STILL_MS) <html data-switching> turns off every CSS transition and animation in the app
  (owner's decision 2026-11-14; previews are iframes and keep theirs). The page goes
  through SimpleGate (Simple mode shows a hint instead of /flows).
  In a pop-out window (`$lib/window-kind`: a page in its own window) there is no sidebar and no
  top bar: PopHeader (a lazy chunk: the page's name and Pop in) takes the top bar's place, and when
  the project changes a page of the old project's item goes to its section. The main window
  follows a pop-out's Pop in (`navigate`).

  Props:
    children?: Snippet   the routed page
-->
<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { afterNavigate, beforeNavigate, goto } from "$app/navigation";
  import { page } from "$app/state";
  import { on, openPreferences, toAppError } from "$lib/api";
  import {
    provideContext,
    registerCommands,
    routeOf,
    runShortcut,
    setFollowUpOpener,
  } from "$lib/commands/registry.svelte";
  import { conflictText } from "$lib/components/midi/source";
  import { perf } from "$lib/perf/hooks";
  import { uiMode } from "$lib/stores/mode.svelte";
  import { project } from "$lib/stores/project.svelte";
  import { toasts } from "$lib/stores/toasts.svelte";
  import { uiState } from "$lib/stores/uiState.svelte";
  import { shellCommands } from "./commands";
  import Sidebar from "./Sidebar.svelte";
  import SimpleGate from "./SimpleGate.svelte";
  import TopBar from "./TopBar.svelte";
  import { remote } from "$lib/components/remote/state.svelte";
  import { setRemote } from "$remote";
  import { history as cloudHistory } from "$cloud";
  import { isPopout } from "$lib/window-kind";
  import { sectionRoot } from "./nav";

  let { children }: { children?: Snippet } = $props();

  /** A pop-out window: the page alone (no sidebar, no top bar). */
  const pop = isPopout();
  const popHeader = pop ? import("./PopHeader.svelte") : null;

  let content: HTMLElement | undefined = $state();
  let pageEl: HTMLElement | undefined = $state();
  /** How long after a page switch nothing animates (data arriving a moment later included). */
  const SWITCH_STILL_MS = 600;
  /** The user's sidebar choice: unfolded, folded, or none (follows the window width). */
  const sidebarMode = $derived(
    uiState.value?.sidebarPinned ? "open" : uiState.value?.sidebarFolded ? "folded" : "auto",
  );
  const automationOff = $derived(uiState.value?.control.automationOff ?? false);

  async function toggleAutomation() {
    const v = uiState.value;
    if (v) await uiState.update({ ...v, control: { ...v.control, automationOff: !v.control.automationOff } });
  }

  /** Remote control on / off (the palette); refusals (Pro, sign-in) are a toast. */
  async function toggleRemote() {
    if (!setRemote) return;
    try {
      await setRemote(!(remote.view?.on ?? false));
    } catch (e) {
      toasts.push({ kind: "error", message: toAppError(e).message });
    }
  }

  type PaletteT = typeof import("$lib/commands/palette/Palette.svelte").default;
  let Palette = $state<PaletteT | null>(null);
  let paletteOpen = $state(false);
  /** Open straight into this command's follow-up step (its key was pressed). */
  let followUp = $state<string | undefined>(undefined);

  async function openPalette(step?: string) {
    if (paletteOpen) return;
    try {
      Palette ??= (await import("$lib/commands/palette/Palette.svelte")).default;
      followUp = step;
      paletteOpen = true;
    } catch (e) {
      commandFailed(e);
    }
  }

  function commandFailed(e: unknown) {
    toasts.push({ kind: "error", message: toAppError(e).message });
  }

  // Capture phase on window: before CodeMirror or any page handler sees the key.
  onMount(() => {
    const onkeydown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || paletteOpen) return;
      if (runShortcut(e)) {
        e.preventDefault();
        e.stopPropagation();
      }
    };
    window.addEventListener("keydown", onkeydown, true);
    return () => window.removeEventListener("keydown", onkeydown, true);
  });

  $effect(() => provideContext({ route: routeOf(page.url.pathname), project: project.current !== null }));

  // A key bound to a command with a follow-up step opens the palette (it shows the step).
  onMount(() => {
    setFollowUpOpener((id) => void openPalette(id));
    return () => setFollowUpOpener(null);
  });

  // A flow's Log action with "Toast" on: shown on every page (the server throttles it).
  // Simple / Advanced on <html>: `.advanced-only` (app.css) hides small links in Simple mode for free.
  $effect(() => {
    document.documentElement.dataset.uiMode = uiMode();
  });

  onMount(() => on("flow-log", (l) => toasts.push({ kind: "info", message: l.message })));
  // A MIDI input assigned to several actions ran nothing (the core sends it ≤ 1 per 2 s per source).
  onMount(() =>
    on("control-conflict", (c) =>
      toasts.push({
        kind: "error",
        message: conflictText(c.source, c.mappingIds.length),
        timeoutMs: 6000,
        action: { label: "MIDI & OSC", run: () => void openPreferences("midi").catch(commandFailed) },
      }),
    ),
  );

  onMount(() =>
    registerCommands(
      shellCommands({
        openPalette: () => void openPalette(),
        go: (href) => void goto(href),
        toggleAutomation: () => void toggleAutomation(),
        automationOff: () => automationOff,
        toggleRemote: setRemote ? () => void toggleRemote() : undefined,
        remoteOn: () => remote.view?.on ?? false,
        openHistory: cloudHistory?.open,
        historyReady: cloudHistory?.ready,
      }),
    ),
  );

  // Main: a pop-out's Pop in brings its page here.
  onMount(() => (pop ? undefined : on("navigate", ({ route }) => void goto(route))));
  // A pop-out: another project's item page goes to its section (as switching does in main).
  let shownPath: string | null | undefined;
  $effect(() => {
    const path = project.current?.path ?? null;
    if (!pop) return;
    if (shownPath !== undefined && path && path !== shownPath) {
      const root = sectionRoot(page.url.pathname);
      if (root !== page.url.pathname) void goto(root);
    }
    if (path) shownPath = path;
  });

  // Page switches don't animate: from the click until the new page has settled, every CSS
  // transition and animation in the app is off (app.css `[data-switching]`).
  let still: ReturnType<typeof setTimeout> | undefined;
  const root = () => (typeof document === "undefined" ? null : document.documentElement);
  beforeNavigate(({ from, to }) => {
    if (!to || from?.url.pathname === to.url.pathname) return;
    perf.nav?.(to.url.pathname);
    clearTimeout(still);
    root()?.setAttribute("data-switching", "");
  });
  // The content pane scrolls, not the window, so SvelteKit's scroll reset doesn't reach it.
  afterNavigate(({ from, to }) => {
    if (from?.url.pathname === to?.url.pathname) return;
    if (content) content.scrollTop = 0;
    perf.navigated?.();
    clearTimeout(still);
    still = setTimeout(() => root()?.removeAttribute("data-switching"), SWITCH_STILL_MS);
  });
  $effect(() => () => {
    clearTimeout(still);
    root()?.removeAttribute("data-switching");
  });
</script>

<div class="shell" class:pop data-sidebar={sidebarMode}>
  <div class="top">
    {#if popHeader}
      {#await popHeader then { default: PopHeader }}<PopHeader pathname={page.url.pathname} />{/await}
    {:else}
      <TopBar />
    {/if}
  </div>
  {#if !pop}<Sidebar />{/if}
  <main class="content" bind:this={content}>
    <!-- .page clips vertically; only .page-inner moves, so the entry slide never changes the
         scrollable height (a moving min-height:100% box briefly overflowed by --page-shift, a
         scrollbar appeared for one animation and the whole page jumped sideways). -->
    <div class="page">
      <div class="page-inner" bind:this={pageEl}>
        <SimpleGate path={page.url.pathname}>{@render children?.()}</SimpleGate>
      </div>
    </div>
  </main>
</div>

{#if Palette && paletteOpen}
  <Palette onclose={() => (paletteOpen = false)} {followUp} />
{/if}

<style>
  .shell {
    --nav-w: var(--rail-w);
    display: grid;
    grid-template-columns: var(--nav-w) minmax(0, 1fr);
    grid-template-rows: var(--topbar-h) minmax(0, 1fr);
    height: 100%;
    background: var(--bg);
  }
  /* Folding changes the column instantly (no width animation). */
  .shell[data-sidebar="open"] {
    --nav-w: var(--sidebar-w);
  }
  /* SIDEBAR_WIDE_PX: with no choice, labelled from 1600 px. */
  @media (min-width: 1600px) {
    .shell[data-sidebar="auto"] {
      --nav-w: var(--sidebar-w);
    }
  }
  .shell.pop {
    grid-template-columns: minmax(0, 1fr);
  }
  .top {
    display: grid;
    grid-column: 1 / -1;
    min-width: 0;
    /* Above the sidebar's tooltip and the content, so the project menu overlaps both. */
    position: relative;
    z-index: 4;
  }
  .content {
    min-width: 0;
    overflow: auto;
    overscroll-behavior: contain;
    /* Reserve the scrollbar's space so pages that scroll and pages that don't have the same
       width: navigating between them never shifts the layout sideways. */
    scrollbar-gutter: stable;
    background: var(--bg);
  }
  .page {
    display: grid;
    min-height: 100%;
    /* Clipped vertically (never grows the scroll area); horizontal overflow stays visible. */
    overflow-x: visible;
    overflow-y: clip;
  }
  .page-inner {
    min-width: 0;
  }
</style>
