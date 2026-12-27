// NDI® links and the trademark line (NDI's SDK licensing asks for a link to ndi.video near every
// place NDI is chosen, and this notice near its first mention). Opened in the system browser.

import { toAppError } from "$lib/api";
import { toasts } from "$lib/stores/toasts.svelte";

export const NDI_URL = "https://ndi.video";
export const NDI_TRADEMARK = "NDI® is a registered trademark of Vizrt NDI AB.";
/** The public feedback board's new-suggestion page (DeckLink reports; no tracking added). */
export const FEEDBACK_URL = "https://feedback.kinetra.live/suggestions/new";

/** An NDI output's failure on a Mac without the Screen Recording permission (⇄ the core's
 * `SCREEN_RECORDING_OFF`, src-tauri/src/core/outputs.rs). */
export const SCREEN_RECORDING_OFF = "Screen Recording is off for Kinetra";

/** System Settings › Privacy & Security › Screen Recording (macOS). */
export async function openScreenRecording(e: Event): Promise<void> {
  e.preventDefault();
  try {
    const { openScreenRecordingSettings } = await import("$lib/api/outputs");
    await openScreenRecordingSettings();
  } catch (err) {
    toasts.push({ kind: "error", message: `Couldn't open System Settings: ${toAppError(err).message}` });
  }
}

/** Opens `url` in the browser (a link's click: the webview never navigates). */
export async function openExternal(e: Event, url: string): Promise<void> {
  e.preventDefault();
  try {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url);
  } catch (err) {
    toasts.push({ kind: "error", message: `Couldn't open the link: ${toAppError(err).message}` });
  }
}
