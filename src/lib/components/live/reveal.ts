import { perf } from "$lib/perf/hooks";

/**
 * `{@attach revealOnLoad}` on a live preview iframe: hidden until its page has loaded. A preview
 * is a WebView2 renderer process of its own, and until the output page has painted, its frame can
 * show white (a white block over the tile for up to a second when a page with previews opens).
 * Hidden, the checkerboard behind it shows instead; the iframe still loads.
 */
export function revealOnLoad(el: HTMLIFrameElement) {
  perf.preview?.(el);
  el.style.visibility = "hidden";
  const show = () => {
    el.style.visibility = "";
  };
  el.addEventListener("load", show, { once: true });
  return () => el.removeEventListener("load", show);
}
