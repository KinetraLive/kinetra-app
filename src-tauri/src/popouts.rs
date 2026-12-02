//! Pop-out windows: one of the app's pages in its own window (labels `pop-…`), created on
//! request and gone when closed. They share everything with the main window through the backend
//! (the same events and commands; the `default` capability lists `pop-*`) and never keep Kinetra
//! running: closing the main window exits and takes them along. `core::views` checks what they
//! show. No thread, no task: a list of the open ones and the window events. Plan:
//! kinetra-private docs/VIEWS_PLAN.md.

use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::json;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Runtime, State, WebviewUrl,
    WebviewWindow,
};

use crate::commands::app::{apply_zoom, show_if_never_shown, MAIN_WINDOW};
use crate::core::events::{names, with_origin};
use crate::core::model::{
    MainPlace, PopSpec, PopoutInfo, Prefs, SavedPopout, SavedView, WindowPlace,
};
use crate::core::state::AppState;
use crate::core::views::{self, Rect, POPOUTS_MAX};
use crate::error::{AppError, AppResult};

pub const POP_PREFIX: &str = "pop-";
/// Logical size of a new pop-out and its minimum.
const POP_SIZE: (f64, f64) = (1100.0, 740.0);
const POP_MIN_SIZE: (f64, f64) = (480.0, 320.0);
/// Each new pop-out opens this much further down-right from the main window's corner.
const CASCADE: f64 = 32.0;

pub fn is_pop_label(label: &str) -> bool {
    label.starts_with(POP_PREFIX)
}

/// The open pop-outs, in the order they opened.
#[derive(Default)]
pub struct Popouts(Mutex<Vec<PopoutInfo>>);

impl Popouts {
    fn lock(&self) -> MutexGuard<'_, Vec<PopoutInfo>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn list(&self) -> Vec<PopoutInfo> {
        self.lock().clone()
    }

    /// Takes a place for a new pop-out (never more than [`POPOUTS_MAX`]); its index.
    fn reserve(&self, info: PopoutInfo) -> Option<usize> {
        let mut g = self.lock();
        if g.len() >= POPOUTS_MAX {
            return None;
        }
        g.push(info);
        Some(g.len() - 1)
    }

    fn remove(&self, label: &str) -> bool {
        let mut g = self.lock();
        let before = g.len();
        g.retain(|p| p.label != label);
        g.len() != before
    }
}

fn emit_changed<R: Runtime>(app: &AppHandle<R>) {
    let list = app.state::<Popouts>().list();
    if let Err(e) = app.emit(names::POPOUTS_CHANGED, list) {
        tracing::warn!("popouts-changed not sent: {e}");
    }
}

/// A pop-out window was destroyed (closed by its X, Pop in, or the app exiting).
pub fn on_destroyed<R: Runtime>(app: &AppHandle<R>, label: &str) {
    if app.try_state::<Popouts>().is_some_and(|p| p.remove(label)) {
        emit_changed(app);
    }
}

/// Logical top-left of the `n`th pop-out: cascaded from the main window's corner.
fn cascade<R: Runtime>(app: &AppHandle<R>, n: usize) -> Option<(f64, f64)> {
    let main = app.get_webview_window(MAIN_WINDOW)?;
    let scale = main.scale_factor().ok()?;
    let pos = main.outer_position().ok()?.to_logical::<f64>(scale);
    let step = CASCADE * (n as f64 + 1.0);
    Some((pos.x + step, pos.y + step))
}

/// Opens a pop-out showing `spec` (`title`: the page's name); its label. Async: creating a
/// window from a sync command deadlocks on Windows.
#[tauri::command]
pub async fn open_popout(
    app: AppHandle,
    state: State<'_, AppState>,
    popouts: State<'_, Popouts>,
    spec: PopSpec,
    title: String,
) -> AppResult<String> {
    create(&app, &state, &popouts, spec, &title).map(|(label, _)| label)
}

/// Creates a pop-out window (hidden until its page has painted).
fn create(
    app: &AppHandle,
    state: &AppState,
    popouts: &Popouts,
    spec: PopSpec,
    title: &str,
) -> AppResult<(String, WebviewWindow)> {
    views::check_spec(&spec).map_err(AppError::Invalid)?;
    let title = views::clean_title(title);
    let label = format!("{POP_PREFIX}{}", nanoid::nanoid!(10));
    let info = PopoutInfo {
        label: label.clone(),
        spec: spec.clone(),
        title: title.clone(),
    };
    // Reserved before the window exists (never holding the lock while it is built: its events
    // come through the main thread, which takes the lock too).
    let Some(n) = popouts.reserve(info) else {
        return Err(AppError::Invalid(format!(
            "Up to {POPOUTS_MAX} windows can be popped out. Close one first."
        )));
    };
    let route = views::spec_route(&spec);
    let url = WebviewUrl::App(route.trim_start_matches('/').into());
    let mut builder = tauri::WebviewWindowBuilder::new(app, &label, url)
        .title(format!("{title} · Kinetra"))
        .inner_size(POP_SIZE.0, POP_SIZE.1)
        .min_inner_size(POP_MIN_SIZE.0, POP_MIN_SIZE.1)
        .visible(false);
    builder = match cascade(app, n) {
        Some((x, y)) => builder.position(x, y),
        None => builder.center(),
    };
    if crate::core::devprofile::windows_offscreen() {
        let (x, y) = crate::core::devprofile::OFFSCREEN_AT;
        builder = builder
            .position(f64::from(x), f64::from(y))
            .skip_taskbar(true);
    }
    let w = match builder.build() {
        Ok(w) => w,
        Err(e) => {
            popouts.remove(&label);
            return Err(e.into());
        }
    };
    apply_zoom(&w, state.prefs().zoom);
    tracing::info!("pop-out {label}: {route}");
    emit_changed(app);
    show_if_never_shown(app.clone(), label.clone());
    Ok((label, w))
}

// ---- Saved views ---------------------------------------------------------------------------------

/// A window's outer rect and state, for a saved view.
fn rect_of<R: Runtime>(w: &WebviewWindow<R>) -> Option<(Rect, bool, bool)> {
    let pos = w.outer_position().ok()?;
    let size = w.outer_size().ok()?;
    let rect = Rect {
        x: pos.x,
        y: pos.y,
        w: size.width,
        h: size.height,
    };
    Some((
        rect,
        w.is_maximized().unwrap_or(false),
        w.is_fullscreen().unwrap_or(false),
    ))
}

/// Puts a window at a rect (physical px), then maximizes or goes full screen as saved. Off-screen
/// probes (debug) stay where they are.
fn put<R: Runtime>(w: &WebviewWindow<R>, r: Rect, maximized: bool, fullscreen: bool) {
    if crate::core::devprofile::windows_offscreen() {
        return;
    }
    if w.is_fullscreen().unwrap_or(false) {
        let _ = w.set_fullscreen(false);
    }
    if w.is_maximized().unwrap_or(false) {
        let _ = w.unmaximize();
    }
    let _ = w.set_position(PhysicalPosition::new(r.x, r.y));
    let _ = w.set_size(PhysicalSize::new(r.w, r.h));
    if maximized {
        let _ = w.maximize();
    }
    if fullscreen {
        let _ = w.set_fullscreen(true);
    }
}

/// Saves the desk as a view: the main window (showing `main_route`) and every pop-out, each with
/// its display and place. `id` updates that view (its name too when `name` isn't empty); else a
/// new one. Returns the stored prefs.
#[tauri::command]
pub async fn save_view(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    popouts: State<'_, Popouts>,
    name: String,
    id: Option<String>,
    main_route: String,
) -> AppResult<Prefs> {
    let ds = state.list_displays();
    let main = app
        .get_webview_window(MAIN_WINDOW)
        .and_then(|w| rect_of(&w))
        .ok_or_else(|| AppError::Internal("The main window is gone".into()))?;
    let route = if views::valid_route(&main_route) {
        main_route
    } else {
        "/dashboard".into()
    };
    let windows: Vec<SavedPopout> = popouts
        .list()
        .into_iter()
        .filter_map(|p| {
            let (r, max, full) = app.get_webview_window(&p.label).and_then(|w| rect_of(&w))?;
            Some(SavedPopout {
                spec: p.spec,
                title: p.title,
                place: views::place_of(r, &ds, max, full),
            })
        })
        .collect();
    let main = MainPlace {
        route,
        place: views::place_of(main.0, &ds, main.1, main.2),
    };
    let name = name.trim().to_string();
    let mut prefs = state.prefs();
    match id.and_then(|id| prefs.views.list.iter_mut().find(|v| v.id == id)) {
        Some(v) => {
            if !name.is_empty() {
                v.name = name;
            }
            v.main = main;
            v.windows = windows;
        }
        None => {
            if name.is_empty() {
                return Err(AppError::Invalid("Name the view.".into()));
            }
            if prefs.views.list.len() >= views::VIEWS_MAX {
                return Err(AppError::Invalid(format!(
                    "Up to {} views. Delete one first.",
                    views::VIEWS_MAX
                )));
            }
            prefs.views.list.push(SavedView {
                id: nanoid::nanoid!(10),
                name,
                main,
                windows,
            });
        }
    }
    Ok(with_origin(window.label(), || state.set_prefs(prefs)))
}

/// Opens a saved view: pop-outs it has stay (moved), the missing ones open, the rest close; the
/// main window moves and goes to the saved page. A window whose display is gone goes onto the
/// main window's display.
#[tauri::command]
pub async fn open_view(
    app: AppHandle,
    state: State<'_, AppState>,
    popouts: State<'_, Popouts>,
    id: String,
) -> AppResult<()> {
    let view = state
        .prefs()
        .views
        .list
        .into_iter()
        .find(|v| v.id == id)
        .ok_or_else(|| AppError::Invalid("This view was deleted.".into()))?;
    let ds = state.list_displays();
    let home = ds.iter().find(|d| d.has_main_window);
    let plan = views::plan_open(&popouts.list(), &view);
    for label in &plan.close {
        if let Some(w) = app.get_webview_window(label) {
            w.destroy()?;
        }
    }
    let mut lost = 0;
    let mut place = |w: &WebviewWindow, p: &WindowPlace| {
        let (r, fell_back) = views::resolve_place(p, &ds, home, lost);
        if fell_back {
            lost += 1;
        }
        put(w, r, p.maximized, p.fullscreen);
    };
    for (label, i) in &plan.keep {
        if let Some(w) = app.get_webview_window(label) {
            place(&w, &view.windows[*i].place);
        }
    }
    for i in &plan.open {
        let saved = &view.windows[*i];
        let (_, w) = create(&app, &state, &popouts, saved.spec.clone(), &saved.title)?;
        place(&w, &saved.place);
    }
    if let Some(main) = app.get_webview_window(MAIN_WINDOW) {
        place(&main, &view.main.place);
        app.emit_to(
            MAIN_WINDOW,
            names::NAVIGATE,
            json!({ "route": view.main.route }),
        )?;
    }
    tracing::info!(
        "view opened: {} kept, {} opened, {} closed",
        plan.keep.len(),
        plan.open.len(),
        plan.close.len()
    );
    Ok(())
}

/// The open pop-outs.
#[tauri::command]
pub fn list_popouts(popouts: State<'_, Popouts>) -> Vec<PopoutInfo> {
    popouts.list()
}

/// Closes a pop-out (only `pop-…` windows).
#[tauri::command]
pub fn close_popout(app: AppHandle, label: String) -> AppResult<()> {
    if !is_pop_label(&label) {
        return Err(AppError::Invalid("Not a pop-out window.".into()));
    }
    if let Some(w) = app.get_webview_window(&label) {
        w.destroy()?;
    }
    Ok(())
}

/// Pop in: the main window goes to `route` and comes forward; the calling pop-out closes.
#[tauri::command]
pub fn pop_in(app: AppHandle, window: WebviewWindow, route: String) -> AppResult<()> {
    if !views::valid_route(&route) {
        return Err(AppError::Invalid("This page can't be shown.".into()));
    }
    app.emit_to(MAIN_WINDOW, names::NAVIGATE, json!({ "route": route }))?;
    if let Some(main) = app.get_webview_window(MAIN_WINDOW) {
        let _ = main.unminimize();
        main.show()?;
        main.set_focus()?;
    }
    if is_pop_label(window.label()) {
        window.destroy()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(label: &str) -> PopoutInfo {
        PopoutInfo {
            label: label.into(),
            spec: PopSpec::Page {
                route: "/control".into(),
            },
            title: "Control".into(),
        }
    }

    #[test]
    fn at_most_eight_and_removal_by_label() {
        let p = Popouts::default();
        for i in 0..POPOUTS_MAX {
            assert_eq!(p.reserve(info(&format!("pop-{i}"))), Some(i));
        }
        assert_eq!(p.reserve(info("pop-x")), None);
        assert!(p.remove("pop-3"));
        assert!(!p.remove("pop-3"));
        assert_eq!(p.list().len(), POPOUTS_MAX - 1);
        assert_eq!(p.reserve(info("pop-y")), Some(POPOUTS_MAX - 1));
        assert!(is_pop_label("pop-abc") && !is_pop_label("main") && !is_pop_label("prefs"));
    }
}
