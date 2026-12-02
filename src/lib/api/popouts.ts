// Pop-out windows (src-tauri/src/popouts.rs): a page in its own window.
import { call } from "./index";
import type { PopoutInfo, PopSpec, Prefs } from "../types";

/** Opens a pop-out showing `spec`; `title` is the page's name. Its window label. */
export const openPopout = (spec: PopSpec, title: string) => call<string>("open_popout", { spec, title });
export const listPopouts = () => call<PopoutInfo[]>("list_popouts");
export const closePopout = (label: string) => call<void>("close_popout", { label });
/** From a pop-out: the main window goes to `route`, this window closes. */
export const popIn = (route: string) => call<void>("pop_in", { route });

/** Saves the desk (main window showing `mainRoute`, every pop-out) as a view: `id` updates that
 *  one. The stored prefs. */
export const saveView = (name: string, mainRoute: string, id?: string) =>
  call<Prefs>("save_view", { name, mainRoute, id: id ?? null });
/** Opens a saved view (replaces the open pop-outs, moves the main window). */
export const openView = (id: string) => call<void>("open_view", { id });
