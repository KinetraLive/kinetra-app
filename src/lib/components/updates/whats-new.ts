// What's new after an update installed from Kinetra (main window; started by ./load.ts): asks
// once at start and listens for `whats-new` (the core sends it once nothing is on air); the
// dialog's chunk loads only when there is something to show, and it shows once per session.

import { on } from "$lib/api";
import { whatsNew } from "$lib/api/app";
import type { InstalledUpdate } from "$lib/types";

let shown = false;

export function startWhatsNew(): () => void {
  const show = (n: InstalledUpdate | null) => {
    if (!n?.notes.trim() || shown) return;
    shown = true;
    Promise.all([import("svelte"), import("./WhatsNew.svelte")]).then(
      ([{ mount, unmount }, m]) => {
        const app = mount(m.default, {
          target: document.body,
          props: { news: n, onclose: () => void unmount(app) },
        });
      },
      () => void (shown = false),
    );
  };
  const off = on("whats-new", show);
  whatsNew().then(show, () => {});
  return off;
}

/** Tests: forget that it showed. */
export function resetWhatsNewForTests() {
  shown = false;
}
