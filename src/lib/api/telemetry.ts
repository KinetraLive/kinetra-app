// Usage data (Preferences › Privacy and the prompt; see src-tauri core/telemetry.rs). Lazy:
// loaded by the prompt and the Privacy pane only.

import type { TelemetryView } from "../types";
import { call } from "./index";

/** Whether sharing is on and whether the prompt is due now. */
export const telemetryView = () => call<TelemetryView>("telemetry_view");
/** The user's answer ("Share usage data" = true; "Don't share" or closing the prompt = false). */
export const setTelemetry = (on: boolean) => call<TelemetryView>("telemetry_set", { on });
