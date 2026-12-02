// The one hook into the update popup and What's new (main window, after first paint; called by
// stores/windows.ts): no static imports, so the window chunk carries only this import. Mounts the
// popup on <body> for the app's lifetime; it shows nothing until the automatic check offers an
// update (`update-available`, never while on air). What's new (./whats-new.ts) shows the notes
// of an update installed from Kinetra once, on its first start (`whats-new`, never on air).

let started = false;

export function loadUpdatePopup(): Promise<void> {
  if (started) return Promise.resolve();
  started = true;
  return Promise.all([import("svelte"), import("./UpdatePopup.svelte"), import("./whats-new")]).then(
    ([{ mount }, popup, news]) => {
      mount(popup.default, { target: document.body });
      news.startWhatsNew();
    },
    () => void (started = false),
  );
}
