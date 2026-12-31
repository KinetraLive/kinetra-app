// The sidebar's labelled / folded state, shared by the sidebar, the shell's grid, the fold command
// and the native menu's check mark.
//
// Labelled (icon + name) when the user unfolded it (`uiState.sidebarPinned`, the old pin), folded
// to icons when the user folded it (`uiState.sidebarFolded`); with neither set (no choice yet), it
// follows the window: labelled from SIDEBAR_WIDE_PX, icons below it. Both are this project's
// ui-state, like the pin always was.

import type { UiState } from "$lib/types";

/** From this window width an unchosen sidebar is labelled (so Control's monitors keep their size
 * below it). AppShell's and TopBar's CSS use the same number. */
export const SIDEBAR_WIDE_PX = 1600;

/** The window is at least SIDEBAR_WIDE_PX wide: kept by the sidebar's one matchMedia listener. */
export const sidebarWindow = $state({ wide: false });

/** The sidebar shows names (else icons only). */
export function sidebarLabelled(ui: Pick<UiState, "sidebarPinned" | "sidebarFolded"> | null | undefined, wide: boolean): boolean {
  if (!ui) return wide;
  return ui.sidebarPinned || (!ui.sidebarFolded && wide);
}

/** The fold button's result: a labelled sidebar folds, a folded one unfolds, at any width. */
export function toggled(ui: UiState, wide: boolean): UiState {
  const fold = sidebarLabelled(ui, wide);
  return { ...ui, sidebarPinned: !fold, sidebarFolded: fold };
}
