// Keeps this window's copies of prefs, UI state and the open project in step with the other app
// window (main ⇄ Preferences). The backend sends each change to every app window except the one
// whose command caused it, so applying it with `set` never echoes an optimistic write back.
// Also the root layout's other window chores (`startWindow`): showing the window after the first
// paint (then reporting when, for the startup line in the log), and loading the main window's
// native menu. One lazy chunk, loaded at mount (the picker's
// budget: one dynamic import in the layout instead of three).

import { call, on, toAppError } from "$lib/api";
import { installEscapeHold } from "$lib/components/outputs/escape";
import { loadMenu } from "$lib/commands/menu/load";
import { loadLicense } from "$lib/components/license/load";
import { loadTelemetryPrompt } from "$lib/components/telemetry/load";
import { loadUpdateDialog } from "$lib/components/updates/load";
import { prefs } from "./prefs.svelte";
import { project, uiState } from "./project.svelte";
import { toasts } from "./toasts.svelte";

export function syncWindows(): () => void {
  const offs = [
    on("prefs-changed", (p) => prefs.set(p)),
    on("ui-state-changed", (u) => uiState.set(u)),
    on("project-changed", (p) => {
      // Preferences: settings, move, import, reset; main: open, close. The UI state arrives as
      // `ui-state-changed`; it is reloaded here too when the project itself changed, whatever
      // order the events come in.
      const prev = project.current;
      project.current = p;
      if (!p) uiState.set(null);
      else if (!prev || prev.path !== p.path)
        uiState.load().catch((e: unknown) => {
          toasts.push({ kind: "error", message: `Couldn't load the project's layout: ${toAppError(e).message}` });
        });
    }),
  ];
  return () => {
    for (const off of offs) off();
  };
}

/**
 * Tells the backend when this window showed (its startup line in the log, `src-tauri/src/perf.rs`).
 * The answer is whether perf mode is on (KINETRA_PERF=1): then the recorder loads (lazy).
 */
function reportStartup(shownMs: number) {
  call<boolean>("startup_report", { timing: { timeOrigin: performance.timeOrigin, shownMs } })
    .then((on) => (on ? import("$lib/perf/trace").then((m) => m.start()) : undefined))
    .catch(() => {});
}

/**
 * The root layout's window setup (every window, at mount): starts the cross-window sync and
 * requests the window module. `show` (after the first paint) shows the window and, in the main
 * window, loads the native menu (lazy, for the app's lifetime). Errors (e.g. a plain browser) are
 * ignored.
 */
export function startWindow(): { stop: () => void; show: () => void } {
  const stopSync = syncWindows();
  // Hold Esc 5 s: turns off an output covering this window (every app window, the picker too).
  const stopEscape = installEscapeHold();
  const stop = () => {
    stopSync();
    stopEscape();
  };
  const windowApi = import("@tauri-apps/api/window");
  windowApi.catch(() => {});
  return {
    stop,
    show: () =>
      void windowApi
        .then(({ getCurrentWindow }) => {
          const w = getCurrentWindow();
          if (w.label === "main") {
            void loadMenu();
            // Licensing: welcome screen, sign-in, notices (a lazy chunk on <body>).
            void loadLicense();
            // Open at start: the marked view, once the first project is open (lazy).
            void import("$lib/components/views/startup.svelte").then((m) => m.startViews());
            // "New update available" (a lazy chunk on <body>; only when an update is offered).
            void loadUpdateDialog();
            // Usage data: the prompt (a lazy chunk; only when the core says it is due).
            void loadTelemetryPrompt();
          }
          const shownMs = performance.now();
          return w.show().then(() => reportStartup(shownMs));
        })
        .catch(() => {}),
  };
}
