// Screen CRUD and the layout editor's live drag.
// Split out of the core `$lib/api` so only the routes that use these commands load them.

import type {
  LiveLayerView,
  NewScreen,
  Rect,
  ScreenState,
  ScreenSummary,
  ScreenWithTemplates,
} from "../types";
import { call } from "./index";

// Control's commands live in ./control-calls.ts (so /control loads only those); re-exported here.
export { getScreen, saveScreen, setLayerVariant } from "./control-calls";

/** Newest first by `updatedAt`. */
export const listScreenDocs = () => call<ScreenSummary[]>("list_screen_docs");
/** The screen plus its layers' templates without their looks: the layout editor's one call. */
export const getScreenWithTemplates = (id: string) =>
  call<ScreenWithTemplates>("get_screen_with_templates", { id });
export const createScreen = (screen: NewScreen) => call<ScreenState>("create_screen", { screen });
/** Validates, writes, and applies the live rules (on-air layers follow `liveEdit`). */
export const renameScreen = (id: string, name: string) =>
  call<ScreenSummary>("rename_screen", { id, name });
export const duplicateScreen = (id: string, name: string) =>
  call<ScreenState>("duplicate_screen", { id, name });
export const deleteScreen = (id: string) => call<void>("delete_screen", { id });
/** While dragging: in memory + broadcast only, no disk write (save after the drop). */
export const setLayerRect = (screenId: string, layerId: string, rect: Rect) =>
  call<LiveLayerView>("set_layer_rect", { screenId, layerId, rect });
