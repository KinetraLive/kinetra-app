//! Screens (project `screens/<id>.json`): CRUD plus the layout editor's live drag.
//!
//! Disk work runs on the blocking pool (`super::project::blocking`); `set_layer_rect` is in memory
//! plus a broadcast and stays sync. Every command answers `noProject` when no project is open.
//!
//! Saving applies the live rules: off-air layers update the output now; on-air layers follow
//! `liveEdit` (`onTake` stages the change until the next `live_show`, `immediate` applies it).
//!
//! Error codes: `invalid` (validation, bad id), `notFound` (unknown screen or layer), `io`,
//! `newerVersion` (screen file from a newer Kinetra), `noProject`.

use tauri::State;

use crate::core::live::LiveLayerView;
use crate::core::model::{
    NewScreen, Rect, ScreenDoc, ScreenState, ScreenSummary, ScreenWithTemplates, VariantTransition,
};
use crate::core::state::AppState;
use crate::error::AppResult;

use super::project::blocking;

/// Newest first by `updatedAt` (cached; invalidated on write and by the watcher).
#[tauri::command]
pub async fn list_screen_docs(state: State<'_, AppState>) -> AppResult<Vec<ScreenSummary>> {
    let state = state.inner().clone();
    blocking(move || state.list_screen_docs()).await
}

#[tauri::command]
pub async fn get_screen(state: State<'_, AppState>, id: String) -> AppResult<ScreenState> {
    let state = state.inner().clone();
    blocking(move || state.get_screen(&id)).await
}

/// [`get_screen`] plus its layers' templates without their looks (`get_template_metas`), in one
/// call: the layout editor opens without a second round trip.
#[tauri::command]
pub async fn get_screen_with_templates(
    state: State<'_, AppState>,
    id: String,
) -> AppResult<ScreenWithTemplates> {
    let state = state.inner().clone();
    blocking(move || screen_with_templates(&state, &id)).await
}

fn screen_with_templates(state: &AppState, id: &str) -> AppResult<ScreenWithTemplates> {
    let screen = state.get_screen(id)?;
    let mut ids: Vec<String> = Vec::new();
    for t in crate::core::screens::template_ids(&screen.doc) {
        if !ids.iter().any(|x| x == t) {
            ids.push(t.to_string());
        }
    }
    ids.truncate(crate::core::templates::INFO_IDS_MAX);
    let dir = state.project_dir()?;
    let templates = state
        .templates()
        .infos(&dir, &ids)?
        .into_iter()
        .flatten()
        .collect();
    Ok(ScreenWithTemplates {
        state: screen,
        templates,
    })
}

/// Creates `screens/<new id>.json` with no layers and adds it to the live state.
#[tauri::command]
pub async fn create_screen(
    state: State<'_, AppState>,
    screen: NewScreen,
) -> AppResult<ScreenState> {
    let state = state.inner().clone();
    blocking(move || state.create_screen(&screen)).await
}

/// Validates, writes atomically, sets `updatedAt`, diffs against the live state and applies the
/// live rules (layers added/removed/reordered, template switched, fields, vars, rect).
#[tauri::command]
pub async fn save_screen(state: State<'_, AppState>, doc: ScreenDoc) -> AppResult<ScreenState> {
    let state = state.inner().clone();
    blocking(move || state.save_screen(doc)).await
}

#[tauri::command]
pub async fn rename_screen(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> AppResult<ScreenSummary> {
    let state = state.inner().clone();
    blocking(move || state.rename_screen(&id, &name)).await
}

/// Copies the screen with new screen and layer ids; every layer of the copy starts off air.
#[tauri::command]
pub async fn duplicate_screen(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> AppResult<ScreenState> {
    let state = state.inner().clone();
    blocking(move || state.duplicate_screen(&id, &name)).await
}

/// Deletes the file and drops the screen from the live state (its renderers get `unknownScreen`).
#[tauri::command]
pub async fn delete_screen(state: State<'_, AppState>, id: String) -> AppResult<()> {
    let state = state.inner().clone();
    blocking(move || state.delete_screen(&id)).await
}

/// While dragging: moves a layer's box in memory and broadcasts `rect` (no disk write; the editor
/// saves after the drop). Follows the live rules: an on-air layer under `onTake` is staged.
#[tauri::command]
pub fn set_layer_rect(
    state: State<'_, AppState>,
    screen_id: String,
    layer_id: String,
    rect: Rect,
) -> AppResult<LiveLayerView> {
    state.set_layer_rect(&screen_id, &layer_id, rect)
}

/// Shows another variant of a layer's template. Saved to the screen (coalesced, like Control
/// field edits); on air it follows `liveEdit` (`onTake`: staged for the next take; `immediate`:
/// swapped now with `transition`). `notFound` for an unknown screen, layer or variant; `invalid`
/// when the layer's template is missing. Returns the screen (document, live view, warnings).
#[tauri::command]
pub async fn set_layer_variant(
    state: State<'_, AppState>,
    screen_id: String,
    layer_id: String,
    variant: String,
    transition: VariantTransition,
) -> AppResult<ScreenState> {
    let state = state.inner().clone();
    blocking(move || state.set_layer_variant(&screen_id, &layer_id, &variant, transition))
        .await
        .inspect(|_| crate::core::telemetry::feature(crate::core::telemetry::Feature::Variants))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::core::events::NullSink;
    use crate::core::model::{ScreenLayer, ScreenLayerKind, TemplateSource};
    use crate::core::protocol::Fields;

    fn layer(id: &str, template_id: &str) -> ScreenLayer {
        ScreenLayer {
            id: id.into(),
            name: format!("Layer {id}"),
            rect: Rect {
                x: 0,
                y: 0,
                w: 1920,
                h: 1080,
            },
            kind: ScreenLayerKind::Template {
                template_id: template_id.into(),
                fields: Fields::new(),
                vars: Fields::new(),
                bindings: Default::default(),
                variant: None,
                sizing: None,
                opacity: None,
            },
            anchor: None,
        }
    }

    #[test]
    fn screen_with_templates_carries_each_template_once_without_looks() {
        let tmp = tempfile::tempdir().unwrap();
        let st = AppState::load(tmp.path().join("config"), Arc::new(NullSink)).unwrap();
        st.create_project(tmp.path(), "Show").unwrap();
        let dir = st.project_dir().unwrap();
        let a = st
            .templates()
            .create(&dir, "A", &TemplateSource::Blank)
            .unwrap();
        let b = st
            .templates()
            .create(&dir, "B", &TemplateSource::Blank)
            .unwrap();
        let mut doc: ScreenDoc = st
            .create_screen(&NewScreen {
                name: "Main".into(),
                width: 1920,
                height: 1080,
                background: "transparent".into(),
            })
            .unwrap()
            .doc;
        for (l, t) in [
            ("l1", &b.id),
            ("l2", &a.id),
            ("l3", &b.id),
            ("l4", &"gone000000".to_string()),
        ] {
            doc.meta.layers.push(layer(l, t));
        }
        let id = st.save_screen(doc).unwrap().doc.id;

        let got = screen_with_templates(&st, &id).unwrap();
        assert_eq!(got.state, st.get_screen(&id).unwrap());
        let ids: Vec<&str> = got.templates.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(
            ids,
            [b.id.as_str(), a.id.as_str()],
            "first-use order, once, missing left out"
        );
        assert_eq!(got.templates[1].meta, a.meta);
        let json = serde_json::to_value(&got).unwrap();
        assert!(
            json.get("doc").is_some() && json.get("live").is_some(),
            "flattened"
        );
        assert!(!json.to_string().contains("\"html\""), "no looks");
    }
}
