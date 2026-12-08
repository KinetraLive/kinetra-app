// The commands Control (and its pop-outs) uses from other domains: screens, sources, templates and
// flows. Kept in one small module so /control doesn't load each domain's whole module (a module
// shared between routes ships every export any of them uses). The domain modules re-export these,
// so other callers keep importing from `$lib/api/screens`, `…/sources`, `…/templates`, `…/flows`.

import type {
  FlowInfo,
  ScreenDoc,
  ScreenState,
  SourceStep,
  SourceSummary,
  TemplateSummary,
  VariantTransition,
} from "../types";
import { call } from "./index";

// ---- Screens ----
export const getScreen = (id: string) => call<ScreenState>("get_screen", { id });
export const saveScreen = (doc: ScreenDoc) => call<ScreenState>("save_screen", { doc });
/**
 * Shows another variant of a layer's template. Saved to the screen; on air it follows the live
 * edit setting (onTake: staged; immediate: swapped with `transition`).
 */
export const setLayerVariant = (
  screenId: string,
  layerId: string,
  variant: string,
  transition: VariantTransition,
) => call<ScreenState>("set_layer_variant", { screenId, layerId, variant, transition });

// ---- Sources ----
/** Sorted by name, with `usedBy` (screen ids). */
export const listSources = () => call<SourceSummary[]>("list_sources");
/** Next/Prev (`{ to: "by", delta }`) or go to a row (`{ to: "index", index }`). */
export const stepSource = (id: string, step: SourceStep) =>
  call<SourceSummary>("step_source", { id, step });

// ---- Templates ----
export const listTemplates = () => call<TemplateSummary[]>("list_templates");

// ---- Flows ----
export const listFlows = () => call<FlowInfo[]>("list_flows");
export const getFlow = (id: string) => call<FlowInfo>("get_flow", { id });
/** Runs a flow from its Cue trigger; progress via the `flow-state` event. */
export const runFlow = (id: string, value?: string) =>
  call<void>("run_flow", { id, value: value ?? null });
export const stopFlow = (id: string) => call<void>("stop_flow", { id });
