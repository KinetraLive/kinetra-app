// Open at start (Preferences › Views): the marked view opens once per app start, when the first
// project is open (pop-outs show project pages), after the main window has painted. Main window
// only (stores/windows.ts loads this lazily). Later project switches don't reopen it.

import { toAppError } from "$lib/api";
import { prefs } from "$lib/stores/prefs.svelte";
import { project } from "$lib/stores/project.svelte";
import { toasts } from "$lib/stores/toasts.svelte";

let started = false;

export function startViews(): () => void {
  if (started) return () => {};
  started = true;
  let done = false;
  return $effect.root(() => {
    $effect(() => {
      if (done || !project.current || !prefs.value) return;
      done = true;
      const id = prefs.value.views?.startup;
      if (!id) return;
      import("$lib/api/popouts")
        .then((m) => m.openView(id))
        .catch((e: unknown) => toasts.push({ kind: "error", message: `Couldn't open the view: ${toAppError(e).message}` }));
    });
  });
}

/** Tests: start again. */
export function resetViewsForTests() {
  started = false;
}
