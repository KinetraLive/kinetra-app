// Which app window this page runs in, synchronously (no import of the window module): Tauri puts
// the label in `__TAURI_INTERNALS__.metadata` before the page's scripts run. `main` outside Tauri
// (a plain browser, tests). Pop-out windows (`pop-…`, src-tauri/src/popouts.rs) show a page
// without the sidebar and top bar, and keep their own layout choices.

type Internals = { metadata?: { currentWindow?: { label?: string } } };

export function windowLabel(): string {
  const internals = (globalThis as { __TAURI_INTERNALS__?: Internals }).__TAURI_INTERNALS__;
  return internals?.metadata?.currentWindow?.label ?? "main";
}

export function isPopout(): boolean {
  return windowLabel().startsWith("pop-");
}
