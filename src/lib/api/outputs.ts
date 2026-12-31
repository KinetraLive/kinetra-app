// Display outputs: displays, output status, test patterns. Configs live in prefs (`prefs.outputs`,
// saved with the prefs store); the core reconciles windows on every prefs change.

import type { DeckLinkInfo, DisplayInfo, NdiInfo, OutputLimitView, OutputStatus, TestPattern } from "../types";
import { call } from "./index";

/** The connected displays (enumerates now; cheap). */
export const listDisplays = () => call<DisplayInfo[]>("list_displays");
/** Counted: while ≥ 1 watcher, display changes are pushed as `displays-changed` even with no
 * output enabled (Preferences › Outputs). Returns the current list. */
export const watchDisplays = (on: boolean) => call<DisplayInfo[]>("watch_displays", { on });
/** Status of every configured output. */
export const listOutputs = () => call<OutputStatus[]>("list_outputs");
/** How many outputs run and may run at once (the plan's limit), and what it kept off. */
export const outputLimit = () => call<OutputLimitView>("output_limit");
/** Shows a test pattern on an output (and its key pair), or the screen again with null. Turns an
 * off output on for the pattern only (it goes off again with null). */
export const outputTestPattern = (id: string, pattern: TestPattern | null) =>
  call<void>("output_test_pattern", { id, pattern });
/** Shows each display's name and resolution full-screen for 3 s. */
export const identifyDisplays = () => call<void>("identify_displays");
/** Whether turning output `id` on would cover the display Kinetra's main window is on (the UI warns
 * first: `components/outputs/cover.ts`). */
export const outputWouldCover = (id: string) => call<boolean>("output_would_cover", { id });
/** The user confirmed the cover warning for `id`: turned on right after, it shows. */
export const outputCoverAccept = (id: string) => call<void>("output_cover_accept", { id });
/** Esc pressed (`true`) or released in this window: held 5 s, the outputs covering it turn off. */
export const outputEscape = (down: boolean) => call<void>("output_escape", { down });
/** Turns every output off (Output › All outputs off). */
export const allOutputsOff = () => call<void>("all_outputs_off");
/** Whether NDI outputs can run here, whether the NDI Runtime is installed, its download link and a
 * new NDI output's frame rate for this region. Cheap (a file check). */
export const ndiInfo = () => call<NdiInfo>("ndi_info");
/** macOS: System Settings › Privacy & Security › Screen Recording (NDI outputs need it). */
export const openScreenRecordingSettings = () => call<void>("open_screen_recording_settings");
/** Whether DeckLink outputs can run here, Blackmagic Desktop Video, the devices with their modes
 * and keyers, and a new output's video mode for this region. Lists the devices now (a few ms). */
export const decklinkInfo = () => call<DeckLinkInfo>("decklink_info");
