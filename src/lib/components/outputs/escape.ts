/**
 * Hold Esc for 5 seconds to turn off an output covering this window (`output_escape`; the core
 * finds the outputs over this window, shows "Keep holding Esc…" on them after 1 s and turns them off
 * at 5 s). Installed in every app window by the root layout: output windows never take the
 * keyboard, so Esc reaches the Kinetra window that was in front. Plain Esc only (Shift+Esc is Clear
 * all); never on key repeat; released on keyup, when the window loses focus or is hidden. It never
 * stops Esc from doing what it does in the page.
 */
type Send = (down: boolean) => Promise<unknown>;

const send: Send = async (down) => (await import("$lib/api/outputs")).outputEscape(down);

export function installEscapeHold(report: Send = send): () => void {
  let held = false;
  const release = () => {
    if (!held) return;
    held = false;
    report(false).catch(() => {});
  };
  const onDown = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    if (e.shiftKey || e.ctrlKey || e.altKey || e.metaKey) return release();
    if (e.repeat || held) return;
    held = true;
    report(true).catch(() => {});
  };
  const onUp = (e: KeyboardEvent) => {
    if (e.key === "Escape") release();
  };
  const onHidden = () => {
    if (document.visibilityState === "hidden") release();
  };
  window.addEventListener("keydown", onDown, true);
  window.addEventListener("keyup", onUp, true);
  window.addEventListener("blur", release);
  document.addEventListener("visibilitychange", onHidden);
  return () => {
    window.removeEventListener("keydown", onDown, true);
    window.removeEventListener("keyup", onUp, true);
    window.removeEventListener("blur", release);
    document.removeEventListener("visibilitychange", onHidden);
    release();
  };
}
