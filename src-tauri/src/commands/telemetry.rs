//! Usage data (Preferences › Privacy and the prompt; see `core::telemetry`).

use tauri::State;

use crate::core::model::TelemetryView;
use crate::core::state::AppState;
use crate::error::AppResult;

/// Whether sharing is on and whether the prompt is due now.
#[tauri::command]
pub fn telemetry_view(state: State<'_, AppState>) -> TelemetryView {
    state.telemetry_view()
}

/// The user's answer: from the prompt ("Share usage data" / "Don't share"; closing it is
/// "Don't share") or Preferences › Privacy. Writes `telemetry.json`.
#[tauri::command]
pub async fn telemetry_set(state: State<'_, AppState>, on: bool) -> AppResult<TelemetryView> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || st.telemetry_set(on))
        .await
        .map_err(|e| crate::error::AppError::Internal(e.to_string()))
}
