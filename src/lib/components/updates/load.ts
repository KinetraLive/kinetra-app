// The one hook into the "New update available" dialog (main window, after first paint; called by
// stores/windows.ts): no static imports, so the window chunk carries only this function. It asks
// the core once and listens for `update-available` (the automatic check found a newer version;
// the core never offers while anything is on air or a transition runs, nor the version the user
// chose to stay on). The dialog's chunk loads only when there is an offer. `update-withdrawn`
// (something went on air) closes the dialog (it listens itself) or stops one still loading; the
// core offers it again once it is calm. It never opens over another dialog (Welcome, the usage
// data prompt).

import type { UpdateCheck } from "$lib/types";

let started = false;
/** An offer is loading or showing. */
let open = false;
/** Bumped by `update-withdrawn`: a dialog still loading for an older offer doesn't mount. */
let gen = 0;

/** Runs `fn` once no other dialog is open; `skip` instead when `still()` turns false. */
function whenNoDialog(fn: () => void, still: () => boolean, skip: () => void) {
  if (!still()) return skip();
  const d = document.querySelector("dialog[open]");
  if (!d) return fn();
  d.addEventListener("close", () => whenNoDialog(fn, still, skip), { once: true });
}

export function loadUpdateDialog(): Promise<void> {
  if (started) return Promise.resolve();
  started = true;
  return Promise.all([import("$lib/api"), import("$lib/api/app")]).then(
    ([{ on }, { updateOffer }]) => {
      const ask = () => void updateOffer().then(show, () => {});
      function show(c: UpdateCheck | null) {
        if (!c?.available || !c.version || open) return;
        open = true;
        const mine = ++gen;
        const offer = c;
        Promise.all([import("svelte"), import("./UpdateDialog.svelte")]).then(
          ([{ mount, unmount }, m]) =>
            whenNoDialog(
              () => {
                const app = mount(m.default, {
                  target: document.body,
                  props: {
                    offer,
                    onclose: () => {
                      void unmount(app);
                      open = false;
                    },
                  },
                });
              },
              () => gen === mine,
              // Withdrawn while loading: whatever is offered now (calm again) still shows.
              () => {
                open = false;
                ask();
              },
            ),
          () => void (open = false),
        );
      }
      on("update-withdrawn", () => void gen++);
      on("update-available", show);
      ask();
    },
    () => void (started = false),
  );
}

/** Tests: start again. */
export function resetUpdateDialogForTests() {
  started = false;
  open = false;
  gen = 0;
}
