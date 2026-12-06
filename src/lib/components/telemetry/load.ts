// The one hook into the usage data prompt (main window, after first paint; called by
// stores/windows.ts): asks the core once and listens for `telemetry-changed`; the prompt's chunk
// loads only when the core says it's due (asked once, on a calm launch), and it shows once per
// session.

let started = false;
let shown = false;

/** Runs `fn` once no other dialog is open (What's new shows on the same first start). */
function whenNoDialog(fn: () => void) {
  const open = document.querySelector("dialog[open]");
  if (!open) return fn();
  open.addEventListener("close", () => whenNoDialog(fn), { once: true });
}

export function loadTelemetryPrompt(): Promise<void> {
  if (started) return Promise.resolve();
  started = true;
  return Promise.all([import("$lib/api"), import("$lib/api/telemetry")]).then(
    ([{ on }, { telemetryView }]) => {
      const show = (v: { ask: boolean } | null) => {
        if (!v?.ask || shown) return;
        shown = true;
        Promise.all([import("svelte"), import("./TelemetryPrompt.svelte")]).then(
          ([{ mount, unmount }, m]) =>
            whenNoDialog(() => {
              const app = mount(m.default, {
                target: document.body,
                props: { onclose: () => void unmount(app) },
              });
            }),
          () => void (shown = false),
        );
      };
      on("telemetry-changed", show);
      telemetryView().then(show, () => {});
    },
    () => void (started = false),
  );
}

/** Tests: start again. */
export function resetTelemetryPromptForTests() {
  started = false;
  shown = false;
}
