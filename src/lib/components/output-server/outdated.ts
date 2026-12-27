// Browser sources on an outdated browser engine (the output server lists them on the running
// status, `ServerStatus.outdatedRenderers`): the words shared by Control and the dashboard.
// Tiny on purpose: Control and the dashboard import it to decide whether to load the notice.

import type { OutdatedRenderer, ServerStatus } from "$lib/types";

/** The outdated browser sources connected now (empty unless the server runs). */
export function outdatedOf(status: ServerStatus | null): readonly OutdatedRenderer[] {
  return status?.state === "running" ? (status.outdatedRenderers ?? []) : [];
}

/** One notice line: the screen by name (else "A browser source"), the version, what to do. */
export function outdatedText(r: OutdatedRenderer, screenName: string | null): string {
  const who = screenName ? `The browser source for “${screenName}”` : "A browser source";
  return `${who} uses an old browser (Chromium ${r.chromium}): graphics may look wrong. Use OBS 31 or newer, or the newest browser engine in vMix.`;
}
