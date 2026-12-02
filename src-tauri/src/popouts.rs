//! Pop-out windows: one of the app's pages in its own window (labels `pop-…`), created on
//! request and gone when closed. They share everything with the main window through the backend
//! (the same events and commands; the `default` capability lists `pop-*`) and never keep Kinetra
//! running: closing the main window exits and takes them along. `core::views` checks what they
//! show. No thread, no task: a list of the open ones and the window events. Plan:
//! kinetra-private docs/VIEWS_PLAN.md.

use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WebviewUrl, WebviewWindow};

use crate::commands::app::{apply_zoom, show_if_never_shown, MAIN_WINDOW};
use crate::core::events::names;
use crate::core::model::{PopSpec, PopoutInfo};
use crate::core::state::AppState;
use crate::core::views::{self, POPOUTS_MAX};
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
    views::check_spec(&spec).map_err(AppError::Invalid)?;
    let title = views::clean_title(&title);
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
    let mut builder = tauri::WebviewWindowBuilder::new(&app, &label, url)
        .title(format!("{title} · Kinetra"))
        .inner_size(POP_SIZE.0, POP_SIZE.1)
        .min_inner_size(POP_MIN_SIZE.0, POP_MIN_SIZE.1)
        .visible(false);
    builder = match cascade(&app, n) {
        Some((x, y)) => builder.position(x, y),
        None => builder.center(),
    };
    if crate::core::devprofile::windows_offscreen() {
        let (x, y) = crate::core::devprofile::OFFSCREEN_AT;
        builder = builder.position(f64::from(x), f64::from(y)).skip_taskbar(true);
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
    emit_changed(&app);
    show_if_never_shown(app, label.clone());
    Ok(label)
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
