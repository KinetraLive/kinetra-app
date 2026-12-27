//! The Dashboard: browser sources per screen and the news card (`core::dashboard`, `core::news`).

use std::collections::BTreeMap;

use tauri::State;

use crate::core::news::NewsView;
use crate::core::state::AppState;
use crate::error::{AppError, AppResult};

/// Browser sources (OBS, vMix, a browser) connected to each user screen right now; screens with
/// none are left out. Changes arrive as `screen-viewers`.
#[tauri::command]
pub fn screen_viewers(state: State<'_, AppState>) -> BTreeMap<String, u32> {
    state.screen_viewers()
}

/// The cached news posts (empty while the setting is off or nothing is cached); starts one
/// background fetch when the copy is old. A fresh list arrives as `news-changed`.
#[tauri::command]
pub async fn news_get(state: State<'_, AppState>) -> AppResult<NewsView> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.news_get())
        .await
        .map_err(|e| AppError::Internal(e.to_string()))
}
