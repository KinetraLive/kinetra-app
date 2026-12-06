//! Templates (project `templates/<id>/`), built-in presets, and the editor's preview screen.
//!
//! Disk work runs on the blocking pool (`super::project::blocking`), and so do `preview_open` and
//! `preview_draft` (in arrival order); the other preview commands are in-memory + broadcast and
//! stay sync. Every command except `list_presets` answers `noProject` when no project is open.
//!
//! Error codes: `invalid` (validation, bad id), `notFound` (unknown template, variant or preset),
//! `io`, `newerVersion` (template.json from a newer Kinetra), `noProject`.
//!
//! Every write that changes how a template looks re-applies the screen layers using it by the
//! live rules (`AppState::template_saved`).

use tauri::State;

use crate::core::live::{LiveLayerView, PREVIEW_LAYER_ID, PREVIEW_SCREEN_ID};
use crate::core::model::{
    PresetInfo, TemplateDoc, TemplateDraft, TemplateInfo, TemplateLook, TemplateSource,
    TemplateSummary, TemplateUpdated,
};
use crate::core::protocol::Fields;
use crate::core::state::AppState;
use crate::core::templates::TemplateError;
use crate::core::{presets, preview};
use crate::error::AppResult;

use super::project::blocking;

/// Newest first by `updatedAt`. Reads `template.json` only (cached; invalidated on write).
#[tauri::command]
pub async fn list_templates(state: State<'_, AppState>) -> AppResult<Vec<TemplateSummary>> {
    let state = state.inner().clone();
    blocking(move || {
        let dir = state.project_dir()?;
        Ok(state.templates().list(&dir)?)
    })
    .await
}

#[tauri::command]
pub async fn get_template(state: State<'_, AppState>, id: String) -> AppResult<TemplateDoc> {
    let state = state.inner().clone();
    blocking(move || {
        let dir = state.project_dir()?;
        Ok(state.templates().get(&dir, &id)?)
    })
    .await
}

/// Templates without their looks (fields, variables, look names, design box), in the order asked;
/// `null` for an unknown or unreadable id. Reads `template.json` only. ≤ 256 ids.
#[tauri::command]
pub async fn get_template_metas(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> AppResult<Vec<Option<TemplateInfo>>> {
    let state = state.inner().clone();
    blocking(move || {
        let dir = state.project_dir()?;
        Ok(state.templates().infos(&dir, &ids)?)
    })
    .await
}

/// Each template's default look (fields, variables, the default variant's HTML, CSS and values),
/// in the order asked; `null` for an unknown or unreadable id. ≤ 256 ids. The Templates page's
/// card thumbnails.
#[tauri::command]
pub async fn template_looks(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> AppResult<Vec<Option<TemplateLook>>> {
    let state = state.inner().clone();
    blocking(move || {
        let dir = state.project_dir()?;
        Ok(state.templates().looks(&dir, &ids)?)
    })
    .await
}

/// Creates `templates/<new id>/` from a preset or blank. `name` is trimmed, 1..=100 chars.
#[tauri::command]
pub async fn create_template(
    state: State<'_, AppState>,
    name: String,
    source: TemplateSource,
) -> AppResult<TemplateDoc> {
    let state = state.inner().clone();
    blocking(move || {
        let dir = state.project_dir()?;
        let doc = state.templates().create(&dir, &name, &source)?;
        let (kind, from) = match &source {
            TemplateSource::Blank => (
                crate::core::telemetry::GraphicKind::Other,
                crate::core::telemetry::GraphicFrom::Blank,
            ),
            TemplateSource::Preset { preset_id } => (
                crate::core::telemetry::GraphicKind::of_preset(Some(preset_id)),
                crate::core::telemetry::GraphicFrom::Preset,
            ),
        };
        state.telemetry_graphic_created(kind, from);
        Ok(doc)
    })
    .await
}

/// Saves the shared parts (name, description, fields, variables, auto-out) and the looks and
/// variable defaults of the variants in `doc`. The variants list (which exist, names, default)
/// only changes through the variant commands: variants missing from `doc` are kept, unknown ids
/// ignored. Variant variable values the new definitions reject are dropped. Validates everything
/// before writing; writes only the files that changed, atomically; sets `updatedAt`. Returns the
/// saved document (every variant).
#[tauri::command]
pub async fn save_template(state: State<'_, AppState>, doc: TemplateDoc) -> AppResult<TemplateDoc> {
    let state = state.inner().clone();
    blocking(move || {
        let dir = state.project_dir()?;
        state.require_template_editable(&dir, &doc.id)?;
        let saved = state.templates().save(&dir, doc)?;
        // Screen layers using it follow (by the live-edit rules).
        state.template_saved(&saved);
        Ok(saved)
    })
    .await
}

/// Updates a template made from a built-in preset to the preset's latest look (its summary's
/// `presetUpdate`): a `pre-update` backup first, then the preset's looks replace the variants it
/// also ships; added variants, field values and overrides on screens are kept
/// (`core::template_update`). Screens using it follow by the live rules. `invalid` when it has
/// no update.
#[tauri::command]
pub async fn update_template_from_preset(
    state: State<'_, AppState>,
    id: String,
) -> AppResult<TemplateUpdated> {
    let state = state.inner().clone();
    blocking(move || {
        state.require_template_editable(&state.project_dir()?, &id)?;
        state.update_template_from_preset(&id)
    })
    .await
}

/// Undo of `update_template_from_preset`: template `id` as backup `backup` holds it. Screens
/// using it follow. `notFound` for an unknown backup, `invalid` when it has no copy of the
/// template.
#[tauri::command]
pub async fn undo_template_update(
    state: State<'_, AppState>,
    id: String,
    backup: String,
) -> AppResult<TemplateDoc> {
    let state = state.inner().clone();
    blocking(move || state.undo_template_update(&id, &backup)).await
}

/// Runs a variant operation and lets the screen layers using the template follow.
async fn variant_op(
    state: State<'_, AppState>,
    op: impl FnOnce(&AppState, &std::path::Path) -> AppResult<TemplateDoc> + Send + 'static,
) -> AppResult<TemplateDoc> {
    let state = state.inner().clone();
    blocking(move || {
        let dir = state.project_dir()?;
        let saved = op(&state, &dir)?;
        state.template_saved(&saved);
        Ok(saved)
    })
    .await
}

/// Saves one variant's look and variable defaults (strict: unknown variables or invalid values
/// are `invalid`). Writes only what changed. Returns the whole template.
#[tauri::command]
pub async fn save_template_variant(
    state: State<'_, AppState>,
    template_id: String,
    variant_id: String,
    html: String,
    css: String,
    vars: Fields,
    motion: Option<crate::core::motion::MotionDoc>,
) -> AppResult<TemplateDoc> {
    variant_op(state, move |st, dir| {
        st.require_template_editable(dir, &template_id)?;
        Ok(st.templates().save_look(
            dir,
            &template_id,
            &variant_id,
            &html,
            &css,
            vars,
            motion.as_ref(),
        )?)
    })
    .await
}

/// Duplicates `fromVariant` (look and variable defaults) as a new variant named `name` (trimmed,
/// 1..=40 characters, unique ignoring case; at most `TEMPLATE_VARIANTS_MAX` variants). Its id is a slug of the name.
#[tauri::command]
pub async fn create_template_variant(
    state: State<'_, AppState>,
    template_id: String,
    from_variant: String,
    name: String,
) -> AppResult<TemplateDoc> {
    variant_op(state, move |st, dir| {
        st.require_template_editable(dir, &template_id)?;
        Ok(st
            .templates()
            .create_variant(dir, &template_id, &from_variant, &name)?)
    })
    .await
}

#[tauri::command]
pub async fn rename_template_variant(
    state: State<'_, AppState>,
    template_id: String,
    variant_id: String,
    name: String,
) -> AppResult<TemplateDoc> {
    variant_op(state, move |st, dir| {
        st.require_template_editable(dir, &template_id)?;
        Ok(st
            .templates()
            .rename_variant(dir, &template_id, &variant_id, &name)?)
    })
    .await
}

/// Not the last variant (`invalid`). If it was the default, the first remaining one becomes the
/// default; layers showing it fall back to the default (`variantMissing` warning).
#[tauri::command]
pub async fn delete_template_variant(
    state: State<'_, AppState>,
    template_id: String,
    variant_id: String,
) -> AppResult<TemplateDoc> {
    variant_op(state, move |st, dir| {
        st.require_template_editable(dir, &template_id)?;
        Ok(st
            .templates()
            .delete_variant(dir, &template_id, &variant_id)?)
    })
    .await
}

#[tauri::command]
pub async fn set_default_template_variant(
    state: State<'_, AppState>,
    template_id: String,
    variant_id: String,
) -> AppResult<TemplateDoc> {
    variant_op(state, move |st, dir| {
        st.require_template_editable(dir, &template_id)?;
        Ok(st
            .templates()
            .set_default_variant(dir, &template_id, &variant_id)?)
    })
    .await
}

#[tauri::command]
pub async fn rename_template(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> AppResult<TemplateSummary> {
    let state = state.inner().clone();
    blocking(move || {
        let dir = state.project_dir()?;
        Ok(state.templates().rename(&dir, &id, &name)?)
    })
    .await
}

#[tauri::command]
pub async fn duplicate_template(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> AppResult<TemplateDoc> {
    let state = state.inner().clone();
    blocking(move || {
        let dir = state.project_dir()?;
        let doc = state.templates().duplicate(&dir, &id, &name)?;
        state.telemetry_graphic_created(
            crate::core::telemetry::GraphicKind::of_preset(
                doc.meta.preset.as_ref().map(|p| p.id.as_str()),
            ),
            crate::core::telemetry::GraphicFrom::Duplicate,
        );
        Ok(doc)
    })
    .await
}

#[tauri::command]
pub async fn delete_template(state: State<'_, AppState>, id: String) -> AppResult<()> {
    let state = state.inner().clone();
    blocking(move || {
        let dir = state.project_dir()?;
        state.templates().delete(&dir, &id)?;
        // Its screen layers become "template missing" (on-air ones animate out first).
        state.template_deleted(&id);
        Ok(())
    })
    .await
}

/// Async like every command that does real work: sync commands run on Tauri's main thread,
/// which every IPC request and reply passes through (the first call builds the cached list).
#[tauri::command]
pub async fn list_presets() -> AppResult<Vec<PresetInfo>> {
    blocking(|| Ok(presets::list())).await
}

/// The template code editor's "Format HTML and CSS": both pretty-printed
/// (`core::template_format`, the same code AI results go through). Pure: no project needed.
#[tauri::command]
pub async fn format_template_code(html: String, css: String) -> AppResult<FormattedCode> {
    blocking(move || {
        Ok(FormattedCode {
            html: crate::core::template_format::format_html(&html),
            css: crate::core::template_format::format_css(&css),
        })
    })
    .await
}

/// [`format_template_code`]'s answer.
#[derive(Debug, serde::Serialize)]
pub struct FormattedCode {
    pub html: String,
    pub css: String,
}

/// The Motion dock's "View generated CSS": a timeline compiled against the look's HTML (the
/// same compiler a save runs; editor-side, never on air). Pure: no project needed.
#[tauri::command]
pub async fn compile_motion(
    motion: crate::core::motion::MotionDoc,
    html: String,
) -> AppResult<CompiledMotion> {
    blocking(move || {
        let c = crate::core::motion::compile(&motion, &html).map_err(TemplateError::from)?;
        Ok(CompiledMotion {
            css: c.css,
            orphans: c.orphans,
        })
    })
    .await
}

/// [`compile_motion`]'s answer.
#[derive(Debug, serde::Serialize)]
pub struct CompiledMotion {
    pub css: String,
    pub orphans: Vec<String>,
}

/// The Motion dock's "Detach to CSS": `element`'s rules (all when absent) as plain CSS to add to
/// `template.css`, and the timeline without them. Pure: the editor applies both.
#[tauri::command]
pub async fn detach_motion(
    motion: crate::core::motion::MotionDoc,
    html: String,
    element: Option<String>,
) -> AppResult<DetachedMotion> {
    blocking(move || {
        let (css, motion) = crate::core::motion::detach(&motion, &html, element.as_deref())
            .map_err(TemplateError::from)?;
        Ok(DetachedMotion { css, motion })
    })
    .await
}

/// [`detach_motion`]'s answer.
#[derive(Debug, serde::Serialize)]
pub struct DetachedMotion {
    pub css: String,
    pub motion: crate::core::motion::MotionDoc,
}

/// The variant `want` names when the template has it, else the default (else the first).
fn look_of<'a>(
    doc: &'a TemplateDoc,
    want: Option<&str>,
) -> Result<&'a crate::core::model::VariantDoc, TemplateError> {
    let find = |id: &str| doc.variants.iter().find(|v| v.id == id);
    want.and_then(find)
        .or_else(|| find(&doc.meta.default_variant))
        .or_else(|| doc.variants.first())
        .ok_or(TemplateError::LastVariant)
}

/// Opens a template in the preview screen in ONE call (Templates page, template editor): loads
/// it (the draft's variant when it names one the template has, else the default), applies the
/// editor's unsaved `draft` (variant look, preview values, auto-out) and, with `show`, puts it
/// on air. One `layer` message, so the renderer compiles once. Ordered with [`preview_draft`].
#[tauri::command]
pub async fn preview_open(
    state: State<'_, AppState>,
    id: String,
    draft: Option<TemplateDraft>,
    show: bool,
) -> AppResult<LiveLayerView> {
    let _turn = DRAFTS.lock().await;
    let state = state.inner().clone();
    blocking(move || open_preview(&state, &id, draft, show)).await
}

fn open_preview(
    state: &AppState,
    id: &str,
    draft: Option<TemplateDraft>,
    show: bool,
) -> AppResult<LiveLayerView> {
    let dir = state.project_dir()?;
    let doc = state.templates().get(&dir, id)?;
    let variant = look_of(&doc, draft.as_ref().and_then(|d| d.variant.as_deref()))?;
    // A locked trial template previews as it goes on air: with the trial mark.
    let marked;
    let variant = if state.template_locked(doc.meta.ai_trial) {
        let (html, css) = crate::core::cloud::trial_mark::apply(&variant.html, &variant.css, true);
        marked = crate::core::model::VariantDoc {
            html,
            css,
            ..variant.clone()
        };
        &marked
    } else {
        variant
    };
    let view = state
        .live()
        .update_layer(PREVIEW_SCREEN_ID, PREVIEW_LAYER_ID, |l| {
            preview::open(l, &doc.meta, variant, draft)
        })?;
    if show {
        return set_preview_on_air(state, true);
    }
    Ok(view)
}

/// Applies unsaved editor changes to the preview layer. `invalid` if a variable value fails
/// validation (nothing is applied then).
///
/// Off the main thread (a draft re-validates up to 256 KB of HTML and CSS). Drafts still apply
/// in the order they arrive, as they did on the main thread: each takes [`DRAFTS`] (tokio's
/// mutex is fair: first come, first served) before its blocking work.
#[tauri::command]
pub async fn preview_draft(
    state: State<'_, AppState>,
    draft: TemplateDraft,
) -> AppResult<LiveLayerView> {
    let _turn = DRAFTS.lock().await;
    let state = state.inner().clone();
    blocking(move || apply_draft(&state, draft)).await
}

/// Orders [`preview_draft`] calls.
static DRAFTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn apply_draft(state: &AppState, draft: TemplateDraft) -> AppResult<LiveLayerView> {
    state.project_dir()?;
    Ok(state
        .live()
        .update_layer::<TemplateError>(PREVIEW_SCREEN_ID, PREVIEW_LAYER_ID, |l| {
            preview::apply_draft(l, draft)
        })?)
}

#[tauri::command]
pub fn preview_show(state: State<'_, AppState>) -> AppResult<LiveLayerView> {
    set_preview_on_air(&state, true)
}

#[tauri::command]
pub fn preview_hide(state: State<'_, AppState>) -> AppResult<LiveLayerView> {
    set_preview_on_air(&state, false)
}

fn set_preview_on_air(state: &AppState, on: bool) -> AppResult<LiveLayerView> {
    state.project_dir()?;
    let live = state.live();
    Ok(if on {
        live.show(PREVIEW_SCREEN_ID, PREVIEW_LAYER_ID)?
    } else {
        live.hide(PREVIEW_SCREEN_ID, PREVIEW_LAYER_ID)?
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::Value;

    use super::*;
    use crate::core::events::NullSink;
    use crate::core::protocol::Fields;
    use crate::error::AppError;

    fn json(m: &crate::core::live_hub::HubMsg) -> Value {
        serde_json::from_str(&m.json).unwrap()
    }

    #[test]
    fn preview_needs_a_project_and_follows_the_template() {
        let tmp = tempfile::tempdir().unwrap();
        let st = AppState::load(tmp.path().join("config"), Arc::new(NullSink)).unwrap();
        assert!(matches!(
            open_preview(&st, "x", None, false),
            Err(AppError::NoProject)
        ));
        assert!(matches!(
            apply_draft(&st, TemplateDraft::default()),
            Err(AppError::NoProject)
        ));
        assert!(matches!(
            set_preview_on_air(&st, true),
            Err(AppError::NoProject)
        ));

        st.create_project(tmp.path(), "Show").unwrap();
        let dir = st.project_dir().unwrap();
        let doc = st
            .templates()
            .create(&dir, "Lower", &TemplateSource::Blank)
            .unwrap();
        assert!(matches!(
            open_preview(&st, "nope", None, false),
            Err(AppError::NotFound(_))
        ));
        assert!(matches!(
            open_preview(&st, "../x", None, false),
            Err(AppError::Invalid(_))
        ));

        let mut rx = st.live().subscribe();
        let view = open_preview(&st, &doc.id, None, false).unwrap();
        assert!(!view.on_air);
        assert_eq!(view.fields["name"], "Name", "preview text is the label");
        let m = json(&rx.try_recv().unwrap());
        assert_eq!(m["t"], "layer");
        assert_eq!(m["layer"]["templateRev"], 2);

        let bad = TemplateDraft {
            variable_values: Some(Fields::from([("x".to_string(), "1".to_string())])),
            ..Default::default()
        };
        assert!(matches!(apply_draft(&st, bad), Err(AppError::Invalid(_))));
        assert!(rx.try_recv().is_err(), "invalid draft sends nothing");

        let draft = TemplateDraft {
            field_values: Some(Fields::from([("name".to_string(), "Ada".to_string())])),
            ..Default::default()
        };
        assert_eq!(apply_draft(&st, draft).unwrap().fields["name"], "Ada");
        assert_eq!(json(&rx.try_recv().unwrap())["t"], "fields");

        assert!(set_preview_on_air(&st, true).unwrap().on_air);
        assert!(!set_preview_on_air(&st, false).unwrap().on_air);

        // Closing the project drops the preview screen; reopening seeds a fresh one.
        st.close_project();
        assert!(!st.live().has_screen(PREVIEW_SCREEN_ID));
        st.open_project(&dir).unwrap();
        let view = st
            .live()
            .layer_view(PREVIEW_SCREEN_ID, PREVIEW_LAYER_ID)
            .unwrap();
        assert!(view.fields.is_empty() && !view.on_air);
    }

    #[test]
    fn preview_open_loads_applies_and_shows_in_one_step() {
        let tmp = tempfile::tempdir().unwrap();
        let st = AppState::load(tmp.path().join("config"), Arc::new(NullSink)).unwrap();
        assert!(matches!(
            open_preview(&st, "x", None, true),
            Err(AppError::NoProject)
        ));
        st.create_project(tmp.path(), "Show").unwrap();
        let dir = st.project_dir().unwrap();
        let doc = st
            .templates()
            .create(&dir, "Lower", &TemplateSource::Blank)
            .unwrap();
        let two = st
            .templates()
            .create_variant(&dir, &doc.id, &doc.meta.default_variant, "Compact")
            .unwrap();
        let compact = two.variants.iter().find(|v| v.name == "Compact").unwrap();
        st.templates()
            .save_variant(
                &dir,
                &doc.id,
                &compact.id,
                "<div class=\"c\">{{name}}</div>",
                "",
                Fields::new(),
            )
            .unwrap();

        let mut rx = st.live().subscribe();
        let draft = TemplateDraft {
            variant: Some(compact.id.clone()),
            field_values: Some(Fields::from([("name".to_string(), "Ada".to_string())])),
            auto_out_ms: Some(None),
            ..Default::default()
        };
        let view = open_preview(&st, &doc.id, Some(draft), true).unwrap();
        assert!(view.on_air);
        assert_eq!(view.fields["name"], "Ada");
        let layer = json(&rx.try_recv().unwrap());
        assert_eq!(layer["t"], "layer", "one layer message: {layer}");
        assert_eq!(layer["layer"]["html"], "<div class=\"c\">{{name}}</div>");
        assert_eq!(layer["layer"]["fields"]["name"], "Ada");
        assert_ne!(json(&rx.try_recv().unwrap())["t"], "layer");
        assert!(
            rx.try_recv().is_err(),
            "a layer message and the show, nothing more"
        );

        // An unsaved look in the draft wins over the saved one; without `show` it stays off air.
        let draft = TemplateDraft {
            html: Some("<p>{{name}}</p>".into()),
            ..Default::default()
        };
        let view = open_preview(&st, &doc.id, Some(draft), false).unwrap();
        assert!(!view.on_air);
        assert_eq!(view.fields["name"], "Name", "a fresh load: labels again");
        assert_eq!(
            json(&rx.try_recv().unwrap())["layer"]["html"],
            "<p>{{name}}</p>"
        );

        // A refused draft changes nothing and sends nothing.
        let before = st
            .live()
            .layer_view(PREVIEW_SCREEN_ID, PREVIEW_LAYER_ID)
            .unwrap();
        let bad = TemplateDraft {
            field_values: Some(Fields::from([("nope".to_string(), "1".to_string())])),
            ..Default::default()
        };
        assert!(open_preview(&st, &doc.id, Some(bad), true).is_err());
        assert!(rx.try_recv().is_err());
        assert_eq!(
            st.live()
                .layer_view(PREVIEW_SCREEN_ID, PREVIEW_LAYER_ID)
                .unwrap(),
            before
        );
    }

    #[test]
    fn template_cache_is_dropped_on_project_switch() {
        let tmp = tempfile::tempdir().unwrap();
        let st = AppState::load(tmp.path().join("config"), Arc::new(NullSink)).unwrap();
        st.create_project(tmp.path(), "One").unwrap();
        let one = st.project_dir().unwrap();
        st.templates()
            .create(&one, "A", &TemplateSource::Blank)
            .unwrap();
        assert_eq!(st.templates().list(&one).unwrap().len(), 1);
        assert!(st.templates().is_cached(&one));
        st.create_project(tmp.path(), "Two").unwrap();
        assert!(!st.templates().is_cached(&one));
        let two = st.project_dir().unwrap();
        assert!(st.templates().list(&two).unwrap().is_empty());
        st.close_project();
        assert!(!st.templates().is_cached(&two));
    }
}
