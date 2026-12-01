// The one hook into the update popup (main window, after first paint; called by
// stores/windows.ts): no static imports, so the window chunk carries only this import. Mounts the
// popup on <body> for the app's lifetime; it shows nothing until the automatic check offers an
// update (`update-available`, never while on air).

let started = false;

export function loadUpdatePopup(): Promise<void> {
  if (started) return Promise.resolve();
  started = true;
  return Promise.all([import("svelte"), import("./UpdatePopup.svelte")]).then(
    ([{ mount }, popup]) => {
      mount(popup.default, { target: document.body });
    },
    () => void (started = false),
  );
}
