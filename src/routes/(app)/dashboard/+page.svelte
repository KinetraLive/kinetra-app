<!--
  Dashboard. Full width, two columns: the main column (a greeting with the project's name, path and
  created date under it; the pre-show check; then the screens as large live cards, or for an empty
  project two large create-actions) and a --surface-1 side column flush to the right edge (Getting
  started until its steps are done or it is hidden, recent templates once the project has content,
  news from kinetra.live, Discord and feedback). Below 1000px of content width the side column moves
  under the main one.

  The side column folds away (its Fold button; remembered on this computer, `prefs.dashboard`, open
  by default): the main column takes the width, and an Unfold button stays at the top right of the
  page. While Getting started still has steps left, that button carries a small mark.

  Empty vs data: the project is empty when it has no screens of its own (the live store minus the
  hidden test screen) and no templates (`listTemplates()`). Until both lists have loaded, neither
  state renders (no flash of the empty state). With templates but no screens: the screens block
  offers "Create your first screen" (opens the New screen dialog, a lazy chunk).

  The pre-show check, Getting started and the news card are lazy chunks. The greeting reads the
  signed-in account's first name from the license view (none: "Good morning" alone) and the part of
  the day from this computer's clock (re-read when the window gets focus; no timers).

  "Create a template" (empty state and the Recent templates panel) opens the New template gallery,
  a lazy chunk loaded on first use (GalleryLauncher).
-->
<script lang="ts">
  import FolderOpen from "lucide-svelte/icons/folder-open";
  import PanelRightClose from "lucide-svelte/icons/panel-right-close";
  import PanelRightOpen from "lucide-svelte/icons/panel-right-open";
  import LayoutTemplate from "lucide-svelte/icons/layout-template";
  import Monitor from "lucide-svelte/icons/monitor";
  import { on, toAppError } from "$lib/api";
  import { licenseView } from "$lib/api/license";
  import { live } from "$lib/stores/live.svelte";
  import { listPresets, listTemplates } from "$lib/api/templates";
  import IconButton from "$lib/components/IconButton.svelte";
  import Pending from "$lib/components/Pending.svelte";
  import CreateAction from "$lib/components/dashboard/CreateAction.svelte";
  import RecentTemplates from "$lib/components/dashboard/RecentTemplates.svelte";
  import ScreensGrid from "$lib/components/dashboard/ScreensGrid.svelte";
  import Community from "$lib/components/dashboard/Community.svelte";
  import { isEmptyProject, recentTemplates, userScreens } from "$lib/components/dashboard/data";
  import { greeting } from "$lib/components/dashboard/greeting";
  import { showStart, startSteps } from "$lib/components/dashboard/start";
  import { NewScreenLauncher } from "$lib/components/screens/new/launcher.svelte";
  import { GalleryLauncher } from "$lib/components/templates/gallery/launcher.svelte";
  import { revealInExplorer } from "$lib/projectFlow";
  import { revealLabel } from "$lib/platform";
  import { project } from "$lib/stores/project.svelte";
  import { prefs } from "$lib/stores/prefs.svelte";
  import { fetchKept, kept } from "$lib/stores/projectData";
  import { server } from "$lib/stores/output-server.svelte";
  import { toasts } from "$lib/stores/toasts.svelte";
  import { uiState } from "$lib/stores/uiState.svelte";
  import type { PresetInfo, TemplateSummary } from "$lib/types";

  $effect(() => server.watch());
  const status = $derived(server.status);

  const current = $derived(project.current);
  const dateFmt = new Intl.DateTimeFormat(undefined, { dateStyle: "long" });
  const created = $derived.by(() => {
    const d = current ? new Date(current.createdAt) : null;
    return d && !Number.isNaN(d.getTime()) ? dateFmt.format(d) : null;
  });

  /** All live screens; null until loaded. Reloaded when another project opens. */
  $effect(() => live.watch());
  const all = $derived(live.loaded ? live.list : null);
  /** The project's templates; null until loaded (a return visit starts from the kept list). */
  let templates = $state.raw<TemplateSummary[] | null>(kept("templates"));
  /** Built-in presets, only for the "From <preset>" origin labels (ids are the fallback). */
  let presets = $state.raw<PresetInfo[]>(kept("app:presets") ?? []);
  $effect(() => {
    const path = current?.path;
    if (!path) return;
    let alive = true;
    fetchKept("templates", listTemplates).then(
      (list) => {
        if (alive) templates = list;
      },
      (e: unknown) => {
        if (!alive) return;
        templates ??= [];
        toasts.push({ kind: "error", message: `Couldn't load templates: ${toAppError(e).message}` });
      },
    );
    fetchKept("app:presets", listPresets).then(
      (list) => {
        if (alive) presets = list;
      },
      () => {},
    );
    return () => {
      alive = false;
    };
  });

  const screens = $derived(all && templates ? userScreens(all) : null);
  const recent = $derived(templates ? recentTemplates(templates) : []);
  const empty = $derived(screens !== null && isEmptyProject(screens, templates ?? []));
  const newScreen = new NewScreenLauncher();
  const gallery = new GalleryLauncher();
  const selectedId = $derived(uiState.value?.control.selectedScreenId ?? null);

  /** The signed-in account's name (null: signed out or no name). */
  let accountName = $state<string | null>(null);
  $effect(() => {
    let alive = true;
    const off = on("license-changed", (v) => (accountName = v.account?.name ?? null));
    licenseView().then(
      (v) => {
        if (alive) accountName = v.account?.name ?? null;
      },
      () => {},
    );
    return () => {
      alive = false;
      off();
    };
  });
  /** The clock for the greeting, re-read on focus (the Dashboard stays open for hours). */
  let now = $state(new Date());
  const hello = $derived(greeting(now, accountName));

  const record = $derived(prefs.value?.gettingStarted);
  const steps = $derived(screens && templates ? startSteps(templates, screens, record) : null);
  const showSteps = $derived(steps !== null && showStart(steps, record));

  const sideFolded = $derived(prefs.value?.dashboard?.sideFolded ?? false);
  /** Something in the folded column wants a look: Getting started has steps left. */
  const sideNeedsLook = $derived(showSteps);

  async function setSideFolded(folded: boolean) {
    const p = prefs.value;
    if (!p) return;
    try {
      await prefs.update({ ...p, dashboard: folded ? { sideFolded: true } : undefined });
    } catch (e) {
      toasts.push({
        kind: "error",
        message: `${folded ? "Couldn't fold the overview" : "Couldn't unfold the overview"}: ${toAppError(e).message}`,
      });
    }
  }

  async function reveal() {
    if (!current) return;
    try {
      await revealInExplorer(current.path);
    } catch (e) {
      toasts.push({ kind: "error", message: `Couldn't show the folder: ${toAppError(e).message}` });
    }
  }
</script>

<svelte:head><title>{current?.name ?? "Dashboard"} · Kinetra</title></svelte:head>
<svelte:window onfocus={() => (now = new Date())} />

{#snippet screenIcon()}<Monitor size={22} />{/snippet}
{#snippet templateIcon()}<LayoutTemplate size={22} />{/snippet}

{#if current}
  <div class="frame">
    <div class="dash" class:folded={sideFolded}>
      <div class="main">
        {#if sideFolded}
          <div class="unfold">
            <IconButton
              label={sideNeedsLook ? "Unfold overview · Getting started has steps left" : "Unfold overview"}
              tooltip="left"
              aria-expanded="false"
              onclick={() => void setSideFolded(false)}
            >
              <PanelRightOpen size={16} />
              {#if sideNeedsLook}<span class="mark" data-mark aria-hidden="true"></span>{/if}
            </IconButton>
          </div>
        {/if}
        <header class="head">
          <h1>{hello}</h1>
          <div class="meta">
            <span class="name">{current.name}</span>
            <span class="path mono" title={current.path}>{current.path}</span>
            <IconButton label={revealLabel()} size="sm" onclick={reveal}>
              <FolderOpen size={14} />
            </IconButton>
            {#if created}<span class="created">Created {created}</span>{/if}
          </div>
        </header>

        {#if screens}
          {#await import("$lib/components/dashboard/PreShow.svelte") then { default: PreShow }}
            <PreShow {screens} {status} />
          {/await}
        {/if}

        {#if screens && empty}
          <section class="block" aria-label="Create">
            <div class="create-grid">
              <CreateAction
                onclick={newScreen.show}
                title="Create your first screen"
                description="One browser-source URL for OBS or vMix."
                icon={screenIcon}
              />
              <CreateAction
                onclick={gallery.show}
                title="Create your first template"
                description="Lower thirds and other graphics, ready-made or blank."
                icon={templateIcon}
              />
            </div>
          </section>
        {:else if screens}
          <section class="block" aria-labelledby="screens-h">
            <div class="block-head">
              <h2 id="screens-h" class="section-label">
                Screens <span class="count">{screens.length}</span>
              </h2>
            </div>
            {#if screens.length > 0}
              <ScreensGrid {screens} {status} {selectedId} />
            {:else}
              <div class="create-grid">
                <CreateAction
                  onclick={newScreen.show}
                  title="Create your first screen"
                  description="One browser-source URL for OBS or vMix."
                  icon={screenIcon}
                />
              </div>
            {/if}
          </section>
        {:else}
          <Pending height="240px" label="Loading screens" />
        {/if}

      </div>

      {#if !sideFolded}
      <aside class="side" aria-label="Project overview">
        <div class="side-bar">
          <IconButton label="Fold overview" tooltip="left" aria-expanded="true" onclick={() => void setSideFolded(true)}>
            <PanelRightClose size={16} />
          </IconButton>
        </div>
        {#if steps && showSteps}
          {#await import("$lib/components/dashboard/GettingStarted.svelte") then { default: GettingStarted }}
            <GettingStarted {steps} />
          {/await}
        {/if}
        {#if screens && !empty}
          <RecentTemplates templates={recent} {presets} oncreate={gallery.show} />
        {/if}
        {#if prefs.value?.news?.show ?? true}
          {#await import("$lib/components/dashboard/NewsCard.svelte") then { default: NewsCard }}
            <NewsCard />
          {/await}
        {/if}
        <Community />
      </aside>
      {/if}
    </div>
  </div>
{/if}

{#if gallery.component}
  {@const Gallery = gallery.component}
  <Gallery open={gallery.open} onclose={gallery.close} />
{/if}

{#if newScreen.component}
  {@const NewScreen = newScreen.component}
  <NewScreen open={newScreen.open} onclose={newScreen.close} names={screens?.map((s) => s.screen.name)} />
{/if}

<style>
  /* The size container for the two-column switch (a grid can't query its own width). */
  .frame {
    container-type: inline-size;
    /* The content pane's height (the shell grid gives it everything under the top bar), so the
       side column runs to the bottom edge. */
    min-height: calc(100dvh - var(--topbar-h));
    display: grid;
  }
  .dash {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 320px;
    min-height: 100%;
  }
  /* Folded: the main column takes the whole width. */
  .dash.folded {
    grid-template-columns: minmax(0, 1fr);
  }
  @container (max-width: 1000px) {
    .dash {
      grid-template-columns: minmax(0, 1fr);
    }
    .side {
      border-top: 1px solid var(--line);
      border-left: 0;
    }
  }

  .main {
    /* The pre-show card stacks its rows on a narrow column. */
    container: dash / inline-size;
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--s-7);
    min-width: 0;
    padding: var(--s-6);
  }
  /* The folded column's way back: the page's top right corner, beside the greeting. */
  .unfold {
    position: absolute;
    top: var(--s-5);
    right: var(--s-5);
  }
  /* "Something here wants a look": a small brand dot on the button's corner (never red). */
  .mark {
    position: absolute;
    top: 3px;
    right: 3px;
    width: 7px;
    height: 7px;
    border-radius: var(--r-dot);
    background: var(--accent);
  }
  .dash.folded .head {
    padding-right: var(--s-7);
  }
  .head {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
    min-width: 0;
  }
  .meta {
    display: flex;
    align-items: center;
    gap: var(--s-1);
    min-width: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .name {
    flex: none;
    margin-right: var(--s-2);
    color: var(--text);
    font-weight: 500;
  }
  .path {
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .created {
    flex: none;
    margin-left: var(--s-2);
  }

  .block {
    display: flex;
    flex-direction: column;
    gap: var(--s-3);
    min-width: 0;
  }
  .block-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-3);
  }
  .count {
    margin-left: var(--s-1);
    color: var(--text);
    font-weight: 400;
    letter-spacing: 0;
  }
  .create-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
    gap: var(--s-5);
    /* Room for the brackets, which sit --vf-gap outside each tile. */
    padding: var(--vf-gap);
  }

  .side {
    display: flex;
    flex-direction: column;
    min-width: 0;
    border-left: 1px solid var(--line);
    background: var(--surface-1);
  }
  /* Each card in the side column (the news card renders nothing while it has nothing to show). */
  .side > :global(*) {
    padding: var(--s-5);
  }
  .side > :global(* + *) {
    border-top: 1px solid var(--line);
  }
  /* The Fold button's row: small, and no line under it. */
  .side > .side-bar {
    display: flex;
    justify-content: flex-end;
    padding: var(--s-2) var(--s-3) 0;
  }
  .side > .side-bar + :global(*) {
    border-top: 0;
  }
</style>
