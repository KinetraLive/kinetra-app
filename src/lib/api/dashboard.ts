// The Dashboard: browser sources per screen and the kinetra.live news card.
import { call, on } from "./index";
import type { NewsView, ScreenViewers } from "../types";

/** Browser sources connected to each screen right now (screens with none left out). */
export const screenViewers = () => call<ScreenViewers>("screen_viewers");
export const onScreenViewers = (h: (v: ScreenViewers) => void) => on("screen-viewers", h);

/** The cached news posts; a fresh list arrives later as `news-changed` when the copy was old. */
export const newsGet = () => call<NewsView>("news_get");
export const onNews = (h: (v: NewsView) => void) => on("news-changed", h);
