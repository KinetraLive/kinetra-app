// Browser sources connected per screen (`screen_viewers` / `screen-viewers`), mirrored only while
// something on the Dashboard shows them (counted `watch()`); nothing polls.

import { onScreenViewers, screenViewers } from "$lib/api/dashboard";
import type { ScreenViewers } from "$lib/types";

class ViewersMirror {
  counts = $state.raw<ScreenViewers>({});
  #refs = 0;
  #off: (() => void) | null = null;

  watch(): () => void {
    if (this.#refs++ === 0) {
      this.#off = onScreenViewers((v) => (this.counts = v ?? {}));
      screenViewers().then(
        (v) => (this.counts = v ?? {}),
        () => {},
      );
    }
    let done = false;
    return () => {
      if (done) return;
      done = true;
      if (--this.#refs === 0) {
        this.#off?.();
        this.#off = null;
      }
    };
  }
}

export const viewers = new ViewersMirror();
