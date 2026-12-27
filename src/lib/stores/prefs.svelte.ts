// A namespace import, read at call time: the shell's key bindings import this store, and tests
// that mock $lib/api without the prefs commands must still load it.
import * as api from "$lib/api";
import type { Prefs } from "$lib/types";
import { SyncedStore } from "./synced.svelte";

/** App-wide preferences (`prefs.json` in the app config dir). Loaded once at startup. */
export const prefs = new SyncedStore<Prefs>(
  () => api.getPrefs(),
  (v) => api.setPrefs(v),
);

/**
 * "Show hints" (`prefs.hints`): the short helper lines under settings and panels. On, `Hint` shows a
 * line inline; off, `HelpTip` keeps the same text in a "?" tooltip. A new install shows them for its
 * first week (`autoUntilMs`, set by the core on the first start) unless the user set the switch
 * (Preferences › General, which saves it); an install from before hints existed loads them off.
 * Here rather than in a module of its own: every route has this store, and a separate chunk would
 * cost more than these lines. Reactive to prefs; the week's end applies on the next render.
 */
export function showHints(now: number = Date.now()): boolean {
  const h = prefs.value?.hints;
  if (!h) return false;
  return h.show ?? (h.autoUntilMs !== undefined && now < h.autoUntilMs);
}
