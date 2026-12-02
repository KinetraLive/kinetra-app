// Pop out this page (the top bar's button, the palette and View menu's "Pop out this page"): the
// page opens in its own window (src-tauri/src/popouts.rs). Control's parts pop out for one screen
// (`popOutPanel`: Monitor, Cues, Layers, Sources at /pop/<part>/<screen>). The API module loads on
// first use.

import { toAppError } from "$lib/api";
import { toasts } from "$lib/stores/toasts.svelte";
import type { PopPanel, PopSpec } from "$lib/types";
import { NAV_ITEMS, sectionRoot } from "./nav";

/** Pages with an item id after them; mirrors `core::views::ITEM_PAGES`. */
const ITEM_PAGES = ["/templates", "/screens", "/flows"];

/** Whether `pathname` is a page that can pop out (mirrors `core::views::valid_route`). */
export function canPopOut(pathname: string): boolean {
  if (NAV_ITEMS.some((i) => i.href === pathname)) return true;
  return ITEM_PAGES.some((p) => {
    const rest = pathname.startsWith(p + "/") ? pathname.slice(p.length + 1) : null;
    return !!rest && /^[A-Za-z0-9_-]{1,64}$/.test(rest);
  });
}

/** The page's name for its window title: its section's ("Screens" for a screen's layout). */
export function pageTitle(pathname: string): string {
  const root = sectionRoot(pathname);
  return NAV_ITEMS.find((i) => i.href === root)?.label ?? "Kinetra";
}

/** The parts of Control that pop out, by name. */
export const PANEL_NAMES: Record<PopPanel, string> = { monitor: "Monitor", cues: "Cues", layers: "Layers", sources: "Sources" };

/** A Control part's pop-out title: "<screen> · Layers". */
export const panelTitle = (panel: PopPanel, screenName: string) => `${screenName} · ${PANEL_NAMES[panel]}`;

/** The page Pop in goes to: the page itself, or Control for one of its parts. */
export function popInRoute(pathname: string): string {
  return pathname.startsWith("/pop/") ? "/control" : pathname;
}

async function open(spec: PopSpec, title: string): Promise<void> {
  try {
    const { openPopout } = await import("$lib/api/popouts");
    await openPopout(spec, title);
  } catch (e) {
    toasts.push({ kind: "error", message: toAppError(e).message });
  }
}

export async function popOutPage(pathname: string): Promise<void> {
  if (canPopOut(pathname)) await open({ kind: "page", route: pathname }, pageTitle(pathname));
}

/** Pops out one of Control's parts for a screen. */
export function popOutPanel(panel: PopPanel, screen: string, screenName: string): Promise<void> {
  return open({ kind: panel, screen }, panelTitle(panel, screenName));
}
