// Pop-out windows (src-tauri/src/popouts.rs): a page in its own window.
import { call } from "./index";
import type { PopoutInfo, PopSpec } from "../types";

/** Opens a pop-out showing `spec`; `title` is the page's name. Its window label. */
export const openPopout = (spec: PopSpec, title: string) => call<string>("open_popout", { spec, title });
export const listPopouts = () => call<PopoutInfo[]>("list_popouts");
export const closePopout = (label: string) => call<void>("close_popout", { label });
/** From a pop-out: the main window goes to `route`, this window closes. */
export const popIn = (route: string) => call<void>("pop_in", { route });
