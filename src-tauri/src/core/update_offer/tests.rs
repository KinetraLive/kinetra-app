use super::*;
use crate::core::events::EventSink;
use crate::core::model::LiveEdit;
use crate::core::model::ReleaseNotes;
use serde_json::Value;
use std::time::Instant;

fn found(v: &str) -> UpdateCheck {
    UpdateCheck {
        available: true,
        version: Some(v.into()),
        notes: Some("Notes".into()),
        date: None,
        blocked: Some("Take everything off air before installing.".into()),
        current_version: Some("0.1.0".into()),
        releases: vec![ReleaseNotes {
            version: v.into(),
            notes: Some("Notes".into()),
            date: None,
        }],
    }
}

fn nothing() -> UpdateCheck {
    UpdateCheck {
        available: false,
        version: None,
        notes: None,
        date: None,
        blocked: None,
        current_version: Some("0.1.0".into()),
        releases: vec![],
    }
}

// ---- The offer on its own ---------------------------------------------------------------------

#[test]
fn an_offer_waits_for_calm_and_goes_out_once() {
    let o = UpdateOffer::default();
    assert!(o.put(found("0.2.0"), None));
    for gate in [Gate::OnAir, Gate::Transition(Duration::from_secs(1))] {
        assert_eq!(o.take_due(gate, None), None);
        assert_eq!(o.current(gate, None), None);
    }
    // Calm: once, without the stale "blocked".
    let c = o.take_due(Gate::Calm, None).unwrap();
    assert_eq!(c.version.as_deref(), Some("0.2.0"));
    assert_eq!(c.blocked, None);
    assert_eq!(o.take_due(Gate::Calm, None), None);
    // A window mounting later still gets it.
    assert_eq!(
        o.current(Gate::Calm, None).unwrap().version.as_deref(),
        Some("0.2.0")
    );
    // The next check finds the same version while it shows: not sent again.
    assert!(!o.put(found("0.2.0"), None));
}

#[test]
fn a_showing_offer_is_withdrawn_when_it_stops_being_calm_and_waits_again() {
    let o = UpdateOffer::default();
    o.put(found("0.2.0"), None);
    o.take_due(Gate::Calm, None).unwrap();
    assert!(!o.withdraw(Gate::Calm));
    assert!(o.withdraw(Gate::OnAir));
    assert!(!o.withdraw(Gate::OnAir), "once");
    assert!(o.busy());
    assert_eq!(o.take_due(Gate::OnAir, None), None);
    assert!(o.take_due(Gate::Calm, None).is_some());
}

#[test]
fn the_version_the_user_stays_on_is_never_offered_but_a_newer_one_is() {
    let o = UpdateOffer::default();
    assert!(!o.put(found("0.2.0"), Some("0.2.0")));
    assert!(
        !o.put(found("0.1.9"), Some("0.2.0")),
        "older than the skipped one"
    );
    assert_eq!(o.take_due(Gate::Calm, Some("0.2.0")), None);
    assert!(o.put(found("0.2.1"), Some("0.2.0")));
    assert_eq!(
        o.take_due(Gate::Calm, Some("0.2.0"))
            .unwrap()
            .version
            .as_deref(),
        Some("0.2.1")
    );
    o.skip("0.2.1");
    assert_eq!(o.current(Gate::Calm, None), None);
    assert!(!o.busy());
    // Nothing found, or no version: nothing to offer.
    assert!(!o.put(nothing(), None));
}

#[test]
fn skipping_an_older_version_keeps_a_newer_offer() {
    let o = UpdateOffer::default();
    o.put(found("0.3.0"), None);
    o.skip("0.2.0");
    assert!(o.current(Gate::Calm, None).is_some());
}

// ---- AppState ---------------------------------------------------------------------------------

#[derive(Default)]
struct Rec(Mutex<Vec<(String, Value)>>);
impl EventSink for Rec {
    fn emit(&self, event: &str, payload: Value) {
        self.0.lock().unwrap().push((event.to_string(), payload));
    }
}
impl Rec {
    fn of(&self, event: &str) -> Vec<Value> {
        let g = self.0.lock().unwrap();
        g.iter()
            .filter(|(e, _)| e == event)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

fn state(rec: Arc<Rec>) -> (tempfile::TempDir, AppState) {
    let tmp = tempfile::tempdir().unwrap();
    let st = AppState::load(tmp.path().join("config"), rec).unwrap();
    (tmp, st)
}

/// A user screen with a layer (`main` / `clip`), off air.
fn with_screen(st: &AppState) {
    st.live()
        .apply_screen(
            crate::core::media::test_plan(crate::core::model::MediaEndAction::Hold, None),
            LiveEdit::Immediate,
        )
        .unwrap();
}

fn wait_until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(10), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn shown_at_launch_when_a_newer_version_exists() {
    let rec = Arc::new(Rec::default());
    let (_tmp, st) = state(rec.clone());
    // The first automatic check after start finds one.
    st.update_offer(found("0.2.0"));
    let sent = rec.of(names::UPDATE_AVAILABLE);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["version"], "0.2.0");
    assert_eq!(sent[0]["currentVersion"], "0.1.0");
    assert_eq!(sent[0]["releases"][0]["version"], "0.2.0");
    assert_eq!(sent[0]["blocked"], Value::Null);
    // The main window mounting after the event asks: the same offer.
    assert_eq!(
        st.update_offer_current().unwrap().version.as_deref(),
        Some("0.2.0")
    );
}

#[test]
fn shown_when_a_newer_version_appears_while_running() {
    let rec = Arc::new(Rec::default());
    let (_tmp, st) = state(rec.clone());
    st.update_offer(nothing());
    assert!(rec.of(names::UPDATE_AVAILABLE).is_empty());
    // A later check (half an hour on) finds a release.
    st.update_offer(found("0.2.0"));
    assert_eq!(rec.of(names::UPDATE_AVAILABLE).len(), 1);
    // And a newer one while the first still shows: offered too.
    st.update_offer(found("0.2.1"));
    let sent = rec.of(names::UPDATE_AVAILABLE);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["version"], "0.2.1");
}

#[test]
fn not_shown_on_the_latest_version() {
    let rec = Arc::new(Rec::default());
    let (_tmp, st) = state(rec.clone());
    st.update_offer(nothing());
    assert!(rec.of(names::UPDATE_AVAILABLE).is_empty());
    assert_eq!(st.update_offer_current(), None);
}

#[test]
fn stay_on_this_version_skips_it_until_a_newer_one() {
    let rec = Arc::new(Rec::default());
    let (_tmp, st) = state(rec.clone());
    st.update_offer(found("0.2.0"));
    st.update_dismiss("0.2.0");
    assert_eq!(st.prefs().updates.dismissed.as_deref(), Some("0.2.0"));
    assert_eq!(st.update_offer_current(), None);
    // Every later check finds the same version: nothing.
    st.update_offer(found("0.2.0"));
    st.update_offer(found("v0.2.0"));
    assert_eq!(rec.of(names::UPDATE_AVAILABLE).len(), 1);
    // A newer one: shown again.
    st.update_offer(found("0.2.1"));
    let sent = rec.of(names::UPDATE_AVAILABLE);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["version"], "0.2.1");
}

#[test]
fn a_skipped_version_stays_skipped_after_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config");
    {
        let st = AppState::load(config.clone(), Arc::new(Rec::default())).unwrap();
        st.update_dismiss("0.2.0");
        st.flush_all();
    }
    let rec = Arc::new(Rec::default());
    let st = AppState::load(config, rec.clone()).unwrap();
    st.update_offer(found("0.2.0"));
    assert!(rec.of(names::UPDATE_AVAILABLE).is_empty());
}

#[test]
fn not_shown_while_on_air_and_shown_right_after() {
    let rec = Arc::new(Rec::default());
    let (_tmp, st) = state(rec.clone());
    with_screen(&st);
    st.live().show("main", "clip").unwrap();
    st.update_offer(found("0.2.0"));
    assert!(rec.of(names::UPDATE_AVAILABLE).is_empty());
    assert_eq!(st.update_offer_current(), None);
    // Off air; the out-animation is over (no transition left): offered at once.
    st.live().hide("main", "clip").unwrap();
    st.live().set_transition_ago(None);
    st.update_offer_settle();
    let sent = rec.of(names::UPDATE_AVAILABLE);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["version"], "0.2.0");
}

#[test]
fn a_showing_dialog_closes_when_something_goes_on_air_and_comes_back_after() {
    let rec = Arc::new(Rec::default());
    let (_tmp, st) = state(rec.clone());
    with_screen(&st);
    st.update_offer(found("0.2.0"));
    assert_eq!(rec.of(names::UPDATE_AVAILABLE).len(), 1);
    // The change listener withdraws it as the layer goes on air.
    st.live().show("main", "clip").unwrap();
    assert_eq!(rec.of(names::UPDATE_WITHDRAWN).len(), 1);
    assert_eq!(st.update_offer_current(), None);
    st.live().hide("main", "clip").unwrap();
    st.live().set_transition_ago(None);
    st.update_offer_settle();
    assert_eq!(rec.of(names::UPDATE_AVAILABLE).len(), 2);
    assert_eq!(rec.of(names::UPDATE_WITHDRAWN).len(), 1);
}

#[test]
fn not_shown_during_a_transition_then_shown_when_it_ends() {
    let rec = Arc::new(Rec::default());
    let (_tmp, st) = state(rec.clone());
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    st.live().set_runtime(rt.handle().clone());
    with_screen(&st);
    st.live().show("main", "clip").unwrap();
    st.live().hide("main", "clip").unwrap();
    // Off air, but the out-animation runs (just under 0.3 s left of the 3.5 s cap).
    assert!(!st.live().any_on_air());
    st.live()
        .set_transition_ago(Some(fades_cap() - Duration::from_millis(300)));
    assert!(st.live().transition_left().is_some());
    st.update_offer(found("0.2.0"));
    assert!(rec.of(names::UPDATE_AVAILABLE).is_empty());
    assert_eq!(st.update_offer_current(), None);
    // One sleeping task offers it once the transition is over.
    wait_until("offered after the transition", || {
        rec.of(names::UPDATE_AVAILABLE).len() == 1
    });
    assert!(!st.update_offers().waiting.load(Ordering::SeqCst));
}

#[test]
fn a_transition_after_a_clear_on_a_reserved_screen_does_not_count() {
    let (_tmp, st) = state(Arc::new(Rec::default()));
    // The template editor's preview and the test screen are never "a transition".
    st.live()
        .show(
            crate::core::live::TEST_SCREEN_ID,
            crate::core::live::TEST_LAYER_ID,
        )
        .ok();
    assert_eq!(st.live().transition_left(), None);
}

fn fades_cap() -> Duration {
    Duration::from_millis(3500)
}

// ---- Notes for About, prefs -------------------------------------------------------------------

#[test]
fn installed_notes_show_while_that_version_runs() {
    let (_tmp, st) = state(Arc::new(Rec::default()));
    assert_eq!(st.installed_notes("0.2.0"), None);
    st.update_installing("0.2.0", Some("  Timelines.\nBetter previews.\n"));
    let saved = st.installed_notes("v0.2.0").unwrap();
    assert_eq!(saved.notes, "Timelines.\nBetter previews.");
    st.installed_notes_start("0.2.0");
    assert!(st.installed_notes("0.2.0").is_some(), "kept, no popup");
    assert_eq!(st.installed_notes("0.1.0"), None);
}

#[test]
fn installed_notes_for_another_version_are_dropped_and_no_notes_saves_nothing() {
    let (_tmp, st) = state(Arc::new(Rec::default()));
    st.update_installing("0.3.0", Some("Later"));
    // The install didn't happen: this computer still runs 0.2.0.
    st.installed_notes_start("0.2.0");
    assert_eq!(st.prefs().updates.installed, None);
    st.update_installing("0.3.0", None);
    assert_eq!(st.prefs().updates.installed, None);
    st.update_installing("0.3.0", Some("   "));
    assert_eq!(st.prefs().updates.installed, None);
}

#[test]
fn the_old_post_update_popup_event_is_gone() {
    // Starting the installed version sends nothing (the What's new popup was removed); the
    // notes are in Preferences › About.
    let rec = Arc::new(Rec::default());
    let (_tmp, st) = state(rec.clone());
    st.update_installing("0.2.0", Some("Notes"));
    st.installed_notes_start("0.2.0");
    let g = rec.0.lock().unwrap();
    assert!(
        g.iter().all(|(e, _)| e != "whats-new"),
        "no What's new event"
    );
}

#[test]
fn a_settings_import_and_a_reset_keep_the_skipped_version_and_the_notes() {
    use crate::core::model::{ResetScope, SettingsSection};
    let (_tmp, st) = state(Arc::new(Rec::default()));
    st.update_dismiss("0.2.0");
    st.update_installing("0.2.0", Some("Mine"));
    // A file from another computer that skipped another version and turned checks off.
    let mut other = crate::core::model::Prefs::default();
    other.updates.auto_check = false;
    other.updates.dismissed = Some("0.1.0".into());
    other.updates.installed = Some(InstalledUpdate {
        version: "0.1.0".into(),
        notes: "Theirs".into(),
    });
    let bytes =
        serde_json::to_vec(&crate::core::settings_io::export_value(&other, None).unwrap()).unwrap();
    let file = crate::core::settings_io::parse(&bytes).unwrap();
    crate::core::settings_io::apply(&st, &file, &[SettingsSection::Prefs]).unwrap();
    assert!(!st.prefs().updates.auto_check);
    assert_eq!(st.prefs().updates.dismissed.as_deref(), Some("0.2.0"));
    assert_eq!(st.prefs().updates.installed.unwrap().notes, "Mine");

    crate::core::reset::reset(&st, ResetScope::Preferences).unwrap();
    assert!(st.prefs().updates.auto_check);
    assert_eq!(st.prefs().updates.dismissed.as_deref(), Some("0.2.0"));
    assert_eq!(st.prefs().updates.installed.unwrap().notes, "Mine");
}

#[test]
fn prefs_cap_the_saved_notes_and_the_skipped_version() {
    let mut p = crate::core::model::Prefs::default();
    p.updates.installed = Some(InstalledUpdate {
        version: "v".repeat(200),
        notes: "n".repeat(UPDATE_NOTES_MAX + 10),
    });
    p.updates.dismissed = Some("x".repeat(200));
    let p = crate::core::state::clamp_prefs(p);
    let i = p.updates.installed.unwrap();
    assert_eq!(i.version.len(), UPDATE_VERSION_MAX);
    assert_eq!(i.notes.len(), UPDATE_NOTES_MAX);
    assert_eq!(
        p.updates.dismissed.as_deref().map(str::len),
        Some(UPDATE_VERSION_MAX)
    );
    let v = serde_json::to_value(crate::core::model::Prefs::default()).unwrap();
    assert!(v.get("updates").is_none());
    let back: crate::core::model::Prefs = serde_json::from_value(serde_json::json!({})).unwrap();
    assert!(back.updates.auto_check);
}
