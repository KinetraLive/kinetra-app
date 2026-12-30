// The native menu sync (a lazy chunk; the root layout loads it after first paint, in the main
// window only). Registers the app commands (./commands.ts) and the "Open recent" and Output
// providers for the session, keeps the menu equal to `buildMenuSpec` of the current registry, bindings, context,
// recents, mode and cues, and runs menu clicks.
//
// One effect rebuilds the spec when anything it read changed (Svelte batches changes into one run
// per microtask); the JSON is compared with the last one sent and `set_app_menu` is called only on a
// change, so a route change or keystroke that doesn't change the menu sends nothing. The first spec
// goes out as soon as the recents are in (≤ 300 ms: the menu bar must not appear late, and is built
// once instead of again for Open recent); later ones wait until nothing changed for
// MENU_SETTLE_MS, so a page switch (route, then the page's own commands) sends one update, after the
// page has drawn, instead of two inside the switch (perf pass: menu calls hold Windows' main thread,
// which every IPC reply waits behind). A click is checked against the registry when it runs, so a
// menu that is a moment behind can't run anything it shouldn't.
//
// The window's close button (`close-requested`, sent only with a project open; the picker closes
// at once) is answered at once, then runs File › Exit (`app.exit`: asks first while anything is on
// air or outputs are showing). Without the answer the backend exits on a second close within 5 s.
//
// A click (`menu` { id }) runs the command through the registry's rules (`when`, `disabled`), like
// the palette but without recording Recent. Clear every screen and Clear all run at once, like their keys: an
// operator picking them from the Show menu means it (the palette's second Enter guards against a
// mistyped search, which a menu click isn't).

import { untrack } from "svelte";
import { on, toAppError } from "$lib/api";
import { closeRequestAck, setAppMenu } from "$lib/api/app";
import { runFlow } from "$lib/api/flows";
import { menuLabel } from "$lib/components/outputs/labels";
import { uiMode } from "$lib/stores/mode.svelte";
import { prefs } from "$lib/stores/prefs.svelte";
import { project, uiState } from "$lib/stores/project.svelte";
import { toasts } from "$lib/stores/toasts.svelte";
import { isMac } from "$lib/platform";
import { keysFor } from "../bindings.svelte";
import { commands, currentContext, getCommand, isAllowed, openFollowUp, registerCommands, registerProvider, type Command } from "../registry.svelte";
import { appCommands, OUTPUT_PREFIX, outputsProvider, recentsProvider, viewsProvider } from "./commands";
import { buildMenuSpec, type MenuInput } from "./spec";
import { sidebarLabelled, sidebarWindow } from "$lib/components/shell/sidebar-state.svelte";

/**
 * Show › Go on every page: Control registers its cues while it is mounted; on other pages the
 * menu keeps the open project's last cue items (title and order as Control had them; a click runs
 * `runFlow`, the action Control's GO uses). So a page switch doesn't change the menu, and the
 * native menu (main-thread work every IPC call waits behind) isn't touched at all (perf pass).
 */
let keptCues: { path: string; cues: Command[] } | null = null;

function keepCue(c: Command): Command {
  const flowId = c.id.slice("cue.go:".length);
  const params = c.params?.();
  return {
    id: c.id,
    title: c.title,
    params: () => params ?? {},
    section: c.section,
    icon: c.icon,
    defaultKeys: c.defaultKeys,
    live: true,
    run: () => runFlow(flowId).then(() => {}),
  };
}

/** The menu's cue items in this context (see `keptCues`). */
function menuCues(route: string | null, list: readonly Command[]): Command[] {
  const path = project.current?.path ?? null;
  const live = list.filter((c) => c.id.startsWith("cue.go:"));
  if (!path) return live;
  if (route === "control" || live.length > 0) {
    keptCues = { path, cues: live.map(keepCue) };
    return live;
  }
  return keptCues?.path === path ? keptCues.cues : live;
}

/** A kept cue item outside Control (its command isn't registered there). */
const keptCommand = (id: string) => keptCues?.cues.find((c) => c.id === id);

/** What `buildMenuSpec` reads, from the live registry and stores (reactive in an effect). */
export function menuInput(mac = isMac()): MenuInput {
  const ctx = currentContext();
  const list = commands();
  const recents = recentsProvider.items(ctx);
  const views = viewsProvider.items(ctx);
  const cues = menuCues(ctx.route, list);
  const byId = new Map<string, Command>();
  for (const c of list) byId.set(c.id, c);
  for (const c of recents) byId.set(c.id, c);
  for (const c of views) byId.set(c.id, c);
  for (const c of cues) if (!byId.has(c.id)) byId.set(c.id, c);
  const configs = prefs.value?.outputs ?? [];
  const outputs = outputsProvider.items(ctx).map((c) => {
    const o = configs.find((x) => OUTPUT_PREFIX + x.id === c.id);
    byId.set(c.id, c);
    return { id: c.id, text: o ? menuLabel(o) : c.id, checked: !!o?.enabled };
  });
  return {
    ctx,
    mac,
    command: (id) => byId.get(id),
    // Kept cues aren't registered outside Control: their own keys are the fallback.
    keys: (id) => keysFor(id, byId.get(id)?.defaultKeys),
    cues,
    recents,
    views,
    outputs,
    uiMode: uiMode(),
    sidebarOpen: sidebarLabelled(uiState.value, sidebarWindow.wide),
  };
}

/** Runs a menu item's command (see the header). True when it ran. */
export async function runMenuCommand(id: string): Promise<boolean> {
  const c = getCommand(id) ?? keptCommand(id);
  const ctx = currentContext();
  if (c?.next && !c.run && isAllowed(c, ctx)) return openFollowUp(c.id);
  if (!c?.run || !isAllowed(c, ctx)) return false;
  try {
    await c.run(ctx);
  } catch (e) {
    toasts.push({ kind: "error", message: toAppError(e).message });
  }
  return true;
}

let closing = false;

/** `close-requested`: answers the backend, then runs File › Exit (once at a time: a close while
 *  the question is up only answers). */
export async function onCloseRequested(): Promise<void> {
  await closeRequestAck().catch(() => {});
  if (closing) return;
  closing = true;
  try {
    await runMenuCommand("app.exit");
  } finally {
    closing = false;
  }
}

/** How long the menu waits for changes to stop before it is updated (after the first one). */
export const MENU_SETTLE_MS = 150;
/** The first menu waits for the recents this long at most. */
const FIRST_WAIT_MS = 300;

/** Starts the sync; returns the function that stops it (and unregisters the commands). */
export function startMenuSync(send: (spec: ReturnType<typeof buildMenuSpec>) => Promise<unknown> = setAppMenu): () => void {
  const offCommands = registerCommands(appCommands());
  const offRecents = registerProvider(recentsProvider);
  const offOutputs = registerProvider(outputsProvider);
  const offViews = registerProvider(viewsProvider);
  const offMenu = on("menu", ({ id }) => void runMenuCommand(id));
  const offClose = on("close-requested", () => void onCloseRequested());
  const offChecked = project.watchRecents();
  let last = "";
  let pending: { spec: ReturnType<typeof buildMenuSpec>; json: string } | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let sentOnce = false;
  /** The recents load the first spec waits for (so the menu is built once, with Open recent). */
  let recentsReady: Promise<unknown> = Promise.resolve();
  const flush = () => {
    timer = undefined;
    const p = pending;
    pending = null;
    if (!p || p.json === last) return;
    last = p.json;
    send(p.spec).catch(() => {
      // Not sent (no backend, or it failed): try again on the next change.
      if (last === p.json) last = "";
    });
  };
  const stop = $effect.root(() => {
    // Opening or closing a project reorders the recents: reload them.
    $effect(() => {
      void project.current?.path;
      recentsReady = untrack(() => project.loadRecentsIfStale().catch(() => {}));
    });
    $effect(() => {
      const spec = buildMenuSpec(menuInput());
      const json = JSON.stringify(spec);
      clearTimeout(timer);
      if (json === last) {
        pending = null;
        return;
      }
      pending = { spec, json };
      if (!sentOnce) {
        sentOnce = true;
        const capped = new Promise((r) => setTimeout(r, FIRST_WAIT_MS));
        void Promise.race([recentsReady, capped]).then(flush);
      } else timer = setTimeout(flush, MENU_SETTLE_MS);
    });
  });
  return () => {
    clearTimeout(timer);
    stop();
    offMenu();
    offClose();
    offChecked();
    offRecents();
    offOutputs();
    offViews();
    offCommands();
  };
}
