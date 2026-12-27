//! Browser sources per screen and Getting started's recorded steps.

use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::core::events::{names, EventSink};
use crate::core::live_hub::RendererKind;
use crate::core::model::{LiveEdit, MediaEndAction};
use crate::core::state::{AppState, StateChange};

#[derive(Default)]
struct Rec(Mutex<Vec<(String, Value)>>);

impl EventSink for Rec {
    fn emit(&self, event: &str, payload: Value) {
        self.0.lock().unwrap().push((event.to_string(), payload));
    }
}

impl Rec {
    fn of(&self, event: &str) -> Vec<Value> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == event)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

fn state(dir: &Path) -> (AppState, Arc<Rec>) {
    let rec = Arc::new(Rec::default());
    let st = AppState::load(dir.join("config"), rec.clone()).unwrap();
    // What `cloud_gate_init` installs in the app.
    let weak = st.downgrade();
    st.live().set_renderers_hook(Arc::new(move || {
        if let Some(st) = weak.upgrade() {
            st.dashboard_viewers_changed();
        }
    }));
    st.dashboard_init();
    (st, rec)
}

#[test]
fn browser_sources_are_counted_per_screen_and_sent_on_change() {
    let tmp = tempfile::tempdir().unwrap();
    let (st, rec) = state(tmp.path());
    let hub = st.live();
    let obs = hub.renderer_attach_kind("s1", true, RendererKind::Viewer);
    let vmix = hub.renderer_attach_kind("s1", true, RendererKind::Viewer);
    let other = hub.renderer_attach_kind("s2", true, RendererKind::Viewer);
    assert_eq!(
        rec.of(names::SCREEN_VIEWERS).last(),
        Some(&json!({"s1": 2, "s2": 1}))
    );
    let sent = rec.of(names::SCREEN_VIEWERS).len();

    // Not browser sources: an app preview, an NDI capture page, Kinetra's own output window,
    // the template editor's preview screen.
    let preview = hub.renderer_attach_kind("s1", false, RendererKind::Viewer);
    let capture = hub.renderer_attach_kind("s1", true, RendererKind::Capture);
    let window = hub.renderer_attach_kind("s1", true, RendererKind::Window);
    let editor = hub.renderer_attach_kind("__preview", true, RendererKind::Viewer);
    assert_eq!(
        st.screen_viewers(),
        [("s1".to_string(), 2), ("s2".to_string(), 1)].into()
    );
    assert_eq!(rec.of(names::SCREEN_VIEWERS).len(), sent, "nothing changed");
    // ... but an output window is still on air for cloud backup.
    assert_eq!(hub.program_renderers(), 4);

    drop((preview, capture, window, editor));
    drop(vmix);
    assert_eq!(
        rec.of(names::SCREEN_VIEWERS).last(),
        Some(&json!({"s1": 1, "s2": 1}))
    );
    drop((obs, other));
    assert_eq!(rec.of(names::SCREEN_VIEWERS).last(), Some(&json!({})));
}

#[test]
fn the_first_browser_source_is_remembered_once() {
    let tmp = tempfile::tempdir().unwrap();
    let (st, rec) = state(tmp.path());
    let window = st
        .live()
        .renderer_attach_kind("s1", true, RendererKind::Window);
    assert!(
        !st.prefs().getting_started.connected,
        "an output window isn't OBS"
    );
    let obs = st
        .live()
        .renderer_attach_kind("s1", true, RendererKind::Viewer);
    assert!(st.prefs().getting_started.connected);
    let changes = rec.of(names::PREFS_CHANGED).len();
    drop(obs);
    let _again = st
        .live()
        .renderer_attach_kind("s1", true, RendererKind::Viewer);
    assert_eq!(rec.of(names::PREFS_CHANGED).len(), changes, "recorded once");
    drop(window);
}

#[test]
fn the_first_graphic_on_air_is_remembered() {
    let tmp = tempfile::tempdir().unwrap();
    let (st, _rec) = state(tmp.path());
    st.live()
        .apply_screen(
            crate::core::media::test_plan(MediaEndAction::Hold, Some(5000)),
            LiveEdit::OnTake,
        )
        .unwrap();
    st.notify_change(StateChange::Live);
    assert!(!st.prefs().getting_started.on_air);
    st.live().show("main", "clip").unwrap();
    st.notify_change(StateChange::Live);
    assert!(st.prefs().getting_started.on_air);
}

#[test]
fn recorded_steps_survive_an_older_copy_hide_and_a_reset() {
    let tmp = tempfile::tempdir().unwrap();
    let (st, _rec) = state(tmp.path());
    let window_copy = st.prefs();
    let obs = st
        .live()
        .renderer_attach_kind("s1", true, RendererKind::Viewer);
    // A window writes back the prefs it had before (e.g. a theme switch): the step stays done.
    let mut p = window_copy.clone();
    p.getting_started.hidden = true;
    let stored = st.set_prefs(p);
    assert!(stored.getting_started.connected && stored.getting_started.hidden);
    // Reset keeps this computer's record, like "Show hints".
    crate::core::reset::reset(&st, crate::core::model::ResetScope::Preferences).unwrap();
    let after = st.prefs().getting_started;
    assert!(after.connected && after.hidden);
    drop(obs);
}

#[test]
fn getting_started_and_news_prefs_round_trip_and_stay_out_of_exports() {
    let mut p = crate::core::model::Prefs::default();
    let text = serde_json::to_string(&p).unwrap();
    assert!(
        !text.contains("news") && !text.contains("gettingStarted"),
        "defaults omitted"
    );
    p.news.show = false;
    p.getting_started.connected = true;
    let back: crate::core::model::Prefs =
        serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert!(!back.news.show && back.getting_started.connected);
    // An old prefs.json: news on.
    let old: crate::core::model::Prefs = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
    assert!(old.news.show);

    // An export carries the news switch but not this computer's Getting started record.
    let tmp = tempfile::tempdir().unwrap();
    let (st, _rec) = state(tmp.path());
    st.set_prefs(p);
    let file = tmp.path().join("settings.json");
    crate::core::settings_io::export(&st, &file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"news\"") && !text.contains("gettingStarted"));
}
