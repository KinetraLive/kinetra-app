//! Display outputs (see `core::outputs`): displays, statuses, test patterns, Identify. Output
//! configs are saved through the prefs store (`set_prefs` with `Prefs.outputs`, clamped); every
//! change reconciles the windows.
//!
//! Enumerating displays reads the registry, and Identify creates windows (which must never
//! happen on the main thread from a command), so these run on the blocking pool.

use tauri::State;

use crate::core::model::{DisplayInfo, OutputLimitView, OutputStatus, TestPattern};
use crate::core::state::AppState;
use crate::error::AppResult;

use super::project::blocking;

/// The connected displays (enumerated now).
#[tauri::command]
pub async fn list_displays(state: State<'_, AppState>) -> AppResult<Vec<DisplayInfo>> {
    let state = state.inner().clone();
    blocking(move || Ok(state.list_displays())).await
}

/// Opens (`true`) or closes (`false`) a display watch (counted; Preferences › Outputs): while
/// one is open, display changes are pushed as `displays-changed`. Returns the displays now.
#[tauri::command]
pub async fn watch_displays(state: State<'_, AppState>, on: bool) -> AppResult<Vec<DisplayInfo>> {
    let state = state.inner().clone();
    blocking(move || Ok(state.watch_displays(on))).await
}

/// Every configured output's status.
#[tauri::command]
pub async fn list_outputs(state: State<'_, AppState>) -> AppResult<Vec<OutputStatus>> {
    let state = state.inner().clone();
    blocking(move || Ok(state.list_outputs())).await
}

/// How many outputs run and may run at once, and the outputs the limit kept off.
#[tauri::command]
pub async fn output_limit(state: State<'_, AppState>) -> AppResult<OutputLimitView> {
    let state = state.inner().clone();
    blocking(move || Ok(state.output_limit_view())).await
}

/// Shows a test pattern on an output and its key pair, or the screen again (`null`). An off
/// output shows while its pattern does.
#[tauri::command]
pub async fn output_test_pattern(
    state: State<'_, AppState>,
    id: String,
    pattern: Option<TestPattern>,
) -> AppResult<()> {
    let state = state.inner().clone();
    blocking(move || state.output_test_pattern(&id, pattern)).await
}

/// Shows each display's name, resolution and refresh rate full-screen for 3 s.
#[tauri::command]
pub async fn identify_displays(state: State<'_, AppState>) -> AppResult<()> {
    let state = state.inner().clone();
    blocking(move || state.identify_displays()).await
}

/// Whether NDI outputs can run here, whether the NDI Runtime is installed (a file check; nothing
/// is loaded), its download link and a new output's frame rate for the system's region. Found
/// after an output failed without it: that output starts.
#[tauri::command]
pub async fn ndi_info(state: State<'_, AppState>) -> AppResult<crate::ndi::NdiInfo> {
    let state = state.inner().clone();
    blocking(move || {
        let info = crate::ndi::info();
        if info.installed {
            state.outputs_ndi_runtime_found();
        }
        if info.screen_recording == Some(true) {
            state.outputs_screen_recording_allowed();
        }
        Ok(info)
    })
    .await
}

/// Opens System Settings › Privacy & Security › Screen Recording (macOS: NDI outputs need it);
/// nothing elsewhere.
#[tauri::command]
pub async fn open_screen_recording_settings() -> AppResult<()> {
    #[cfg(target_os = "macos")]
    crate::frames::mac_capture::open_screen_recording_settings();
    Ok(())
}

/// Whether DeckLink outputs can run here, Blackmagic Desktop Video, the devices with their modes
/// and keyers, and a new output's video mode for the system's region. Desktop Video found after
/// an output failed without it: that output starts.
#[tauri::command]
pub async fn decklink_info(
    state: State<'_, AppState>,
) -> AppResult<crate::core::model::DeckLinkInfo> {
    let state = state.inner().clone();
    blocking(move || {
        let region = crate::ndi::system_region();
        let info = crate::decklink::info(
            &*crate::decklink::system(),
            region.as_deref(),
            crate::core::decklink::OFFERED,
        );
        if info.installed {
            state.outputs_decklink_found();
        }
        Ok(info)
    })
    .await
}

/// Whether turning output `id` on would cover the display Kinetra's main window is on (the UI
/// warns first).
#[tauri::command]
pub async fn output_would_cover(state: State<'_, AppState>, id: String) -> AppResult<bool> {
    let state = state.inner().clone();
    blocking(move || Ok(state.output_would_cover(&id))).await
}

/// The user confirmed the warning for output `id`: turned on now, it may cover Kinetra.
#[tauri::command]
pub async fn output_cover_accept(state: State<'_, AppState>, id: String) -> AppResult<()> {
    let state = state.inner().clone();
    blocking(move || {
        state.output_cover_accept(&id);
        Ok(())
    })
    .await
}

/// Esc pressed (`down`) or released in this window: held for 5 s, the outputs covering it turn
/// off (`AppState::outputs_escape`).
#[tauri::command]
pub async fn output_escape(
    window: tauri::Window,
    state: State<'_, AppState>,
    down: bool,
) -> AppResult<()> {
    let at = if down { window_center(&window) } else { None };
    let state = state.inner().clone();
    blocking(move || {
        state.outputs_escape(at, down);
        Ok(())
    })
    .await
}

/// A window's center in display coordinates (Windows: physical pixels; macOS: points), as
/// `DisplayInfo` and the output windows' plans use them. None while minimized.
fn window_center(w: &tauri::Window) -> Option<(f64, f64)> {
    if w.is_minimized().unwrap_or(false) {
        return None;
    }
    let pos = w.outer_position().ok()?;
    let size = w.outer_size().ok()?;
    #[cfg(target_os = "macos")]
    {
        let scale = w.scale_factor().ok()?;
        let (pos, size) = (pos.to_logical::<f64>(scale), size.to_logical::<f64>(scale));
        Some((pos.x + size.width / 2.0, pos.y + size.height / 2.0))
    }
    #[cfg(not(target_os = "macos"))]
    Some((
        f64::from(pos.x) + f64::from(size.width) / 2.0,
        f64::from(pos.y) + f64::from(size.height) / 2.0,
    ))
}

/// Turns every output off (Output › All outputs off).
#[tauri::command]
pub async fn all_outputs_off(state: State<'_, AppState>) -> AppResult<()> {
    let state = state.inner().clone();
    blocking(move || {
        state.all_outputs_off();
        Ok(())
    })
    .await
}
