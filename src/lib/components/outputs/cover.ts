/**
 * Covering Kinetra (`core::outputs`, "Covering Kinetra"): an output whose window fills the display
 * Kinetra's main window is on is shown only after a warning saying how to get out. One place for
 * every way the UI turns an output on (Preferences › Outputs, the Output menu, the palette and the
 * main window's notice). The core holds back a covering output turned on any other way.
 */
import { t } from "$lib/i18n";

export const COVER_TITLE = "This output will cover Kinetra";

/** "Program fills the display Kinetra is on. To turn it off, hold Esc for 5 seconds." */
export const coverMessage = (name: string): string =>
  `${name} ${t("fills the display Kinetra is on. To turn it off, hold Esc for 5 seconds.")}`;

/** Before turning output `id` on: when it would cover Kinetra, asks first and records the answer.
 * True when it may be turned on now. If the check itself fails it answers true: the core then
 * holds the output back with a notice instead of covering Kinetra. */
export async function confirmCover(id: string, name: string): Promise<boolean> {
  const api = await import("$lib/api/outputs");
  let covers = false;
  try {
    covers = await api.outputWouldCover(id);
  } catch {
    return true;
  }
  if (!covers) return true;
  const { ask } = await import("@tauri-apps/plugin-dialog");
  const ok = await ask(coverMessage(name), {
    title: t(COVER_TITLE),
    kind: "warning",
    okLabel: t("Turn on"),
    cancelLabel: t("Cancel"),
  });
  if (!ok) return false;
  await api.outputCoverAccept(id);
  return true;
}
