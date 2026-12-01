//! The update popup's offer: an update the automatic check found (`src-tauri/src/updates.rs`)
//! is offered to the main window as `update-available`, **never while on air**: while anything is
//! on air in Program or an output shows, it waits and goes out once both are off (the same rule
//! as installing and as a license loss). The version whose popup was closed
//! (`prefs.updates.dismissed`, per machine) is never offered again; a newer one is.
//!
//! Costs nothing until the first offer: the change listener is added then, and is one atomic
//! load while nothing waits.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::core::events::names;
use crate::core::model::{UpdateCheck, UPDATE_VERSION_MAX};
use crate::core::state::{AppState, StateChange};

/// The test hook: `KINETRA_UPDATE_FEED=<url>` replaces this build's update feed, to try the
/// popup against a local `latest.json`. Debug builds only (`release_guard`,
/// `scripts/check-release-overrides.mjs`).
#[cfg(debug_assertions)]
pub fn update_test_feed() -> Option<String> {
    std::env::var("KINETRA_UPDATE_FEED")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

#[derive(Default)]
pub struct UpdateOffer {
    /// The last update found (with a version).
    found: Mutex<Option<UpdateCheck>>,
    /// Found but not offered yet (waiting for the show to end).
    pending: AtomicBool,
    /// The change listener was added.
    listening: AtomicBool,
}

fn not_dismissed(c: &UpdateCheck, dismissed: Option<&str>) -> bool {
    c.version.is_some() && c.version.as_deref() != dismissed
}

impl UpdateOffer {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<UpdateCheck>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps a found update; true when it may be offered (it has a version that isn't
    /// dismissed). An update without one is ignored.
    fn put(&self, check: UpdateCheck, dismissed: Option<&str>) -> bool {
        if !check.available || !not_dismissed(&check, dismissed) {
            return false;
        }
        *self.lock() = Some(check);
        self.pending.store(true, Ordering::SeqCst);
        true
    }

    /// The offer to send now: pending, off air and not dismissed. Clears `pending` (sent once).
    fn take_due(&self, on_air: bool, dismissed: Option<&str>) -> Option<UpdateCheck> {
        if on_air || !self.pending.load(Ordering::SeqCst) {
            return None;
        }
        if !self.pending.swap(false, Ordering::SeqCst) {
            return None;
        }
        self.current(on_air, dismissed)
    }

    /// The offer a window shows when it mounts: none while on air (it comes as an event later).
    fn current(&self, on_air: bool, dismissed: Option<&str>) -> Option<UpdateCheck> {
        if on_air {
            return None;
        }
        self.lock()
            .clone()
            .filter(|c| not_dismissed(c, dismissed))
            .map(|c| UpdateCheck { blocked: None, ..c })
    }

    /// Forgets the offer of `version` (closed).
    fn dismiss(&self, version: &str) {
        let mut g = self.lock();
        if g.as_ref().and_then(|c| c.version.as_deref()) == Some(version) {
            *g = None;
            self.pending.store(false, Ordering::SeqCst);
        }
    }
}

impl AppState {
    /// Whether an update may not be offered now: anything on air or an output showing.
    fn update_on_air(&self) -> bool {
        self.live().any_on_air() || self.any_output_showing()
    }

    fn update_dismissed(&self) -> Option<String> {
        self.prefs().updates.dismissed
    }

    /// An update the automatic check found: offered now when nothing is on air, else once the
    /// show ends. A dismissed version is ignored.
    pub fn update_offer(&self, check: UpdateCheck) {
        let o = self.update_offers();
        if !o.put(check, self.update_dismissed().as_deref()) {
            return;
        }
        if !o.listening.swap(true, Ordering::SeqCst) {
            self.add_change_listener(Arc::new(|st: &AppState, ch: StateChange<'_>| {
                if matches!(ch, StateChange::Live)
                    && st.update_offers().pending.load(Ordering::Relaxed)
                {
                    st.update_offer_settle();
                }
            }));
        }
        self.update_offer_settle();
    }

    /// Sends the waiting offer if nothing is on air any more. Called by the change listener and
    /// when outputs go dark; cheap when nothing waits.
    pub fn update_offer_settle(&self) {
        let o = self.update_offers();
        if !o.pending.load(Ordering::Relaxed) {
            return;
        }
        let Some(c) = o.take_due(self.update_on_air(), self.update_dismissed().as_deref()) else {
            return;
        };
        tracing::info!(
            "update offered: {}",
            c.version.as_deref().unwrap_or_default()
        );
        match serde_json::to_value(&c) {
            Ok(v) => self.events().emit(names::UPDATE_AVAILABLE, v),
            Err(e) => tracing::warn!("update-available not sent: {e}"),
        }
    }

    /// The offer to show now (a window that mounts after the event): none while on air or when
    /// dismissed.
    pub fn update_offer_current(&self) -> Option<UpdateCheck> {
        self.update_offers()
            .current(self.update_on_air(), self.update_dismissed().as_deref())
    }

    /// The popup of `version` was closed: never offer it again on this machine.
    pub fn update_dismiss(&self, version: &str) {
        let version: String = version.chars().take(UPDATE_VERSION_MAX).collect();
        self.update_offers().dismiss(&version);
        let mut prefs = self.prefs();
        prefs.updates.dismissed = Some(version);
        self.set_prefs(prefs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::events::EventSink;
    use serde_json::Value;

    fn found(v: &str) -> UpdateCheck {
        UpdateCheck {
            available: true,
            version: Some(v.into()),
            notes: Some("Notes".into()),
            date: None,
            blocked: Some("Take everything off air before installing.".into()),
        }
    }

    #[test]
    fn an_offer_waits_for_the_show_to_end_and_goes_out_once() {
        let o = UpdateOffer::default();
        assert!(o.put(found("0.2.0"), None));
        // On air: nothing now, nothing for a window that mounts.
        assert_eq!(o.take_due(true, None), None);
        assert_eq!(o.current(true, None), None);
        // Off air: once, without the stale "blocked".
        let c = o.take_due(false, None).unwrap();
        assert_eq!(c.version.as_deref(), Some("0.2.0"));
        assert_eq!(c.blocked, None);
        assert_eq!(o.take_due(false, None), None);
        // A window mounting later still gets it.
        assert_eq!(
            o.current(false, None).unwrap().version.as_deref(),
            Some("0.2.0")
        );
    }

    #[test]
    fn a_dismissed_version_is_never_offered_but_a_newer_one_is() {
        let o = UpdateOffer::default();
        assert!(!o.put(found("0.2.0"), Some("0.2.0")));
        assert_eq!(o.take_due(false, Some("0.2.0")), None);
        assert!(o.put(found("0.2.1"), Some("0.2.0")));
        assert_eq!(
            o.take_due(false, Some("0.2.0")).unwrap().version.as_deref(),
            Some("0.2.1")
        );
        o.dismiss("0.2.1");
        assert_eq!(o.current(false, None), None);
        // Nothing found, or no version: nothing to offer.
        let none = UpdateCheck {
            available: false,
            version: None,
            notes: None,
            date: None,
            blocked: None,
        };
        assert!(!o.put(none, None));
    }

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

    #[test]
    fn app_state_offers_off_air_and_remembers_the_dismissed_version() {
        let tmp = tempfile::tempdir().unwrap();
        let rec = Arc::new(Rec::default());
        let st = AppState::load(tmp.path().join("config"), rec.clone()).unwrap();
        st.update_offer(found("0.2.0"));
        let sent = rec.of(names::UPDATE_AVAILABLE);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["version"], "0.2.0");
        assert_eq!(sent[0]["blocked"], Value::Null);
        assert!(st.update_offer_current().is_some());

        st.update_dismiss("0.2.0");
        assert_eq!(st.prefs().updates.dismissed.as_deref(), Some("0.2.0"));
        assert_eq!(st.update_offer_current(), None);
        // The next check finds the same version: nothing; a newer one: offered.
        st.update_offer(found("0.2.0"));
        assert_eq!(rec.of(names::UPDATE_AVAILABLE).len(), 1);
        st.update_offer(found("0.2.1"));
        assert_eq!(rec.of(names::UPDATE_AVAILABLE).len(), 2);
    }

    #[test]
    fn a_settings_import_and_a_reset_keep_the_closed_version() {
        use crate::core::model::{ResetScope, SettingsSection};
        let tmp = tempfile::tempdir().unwrap();
        let st = AppState::load(
            tmp.path().join("config"),
            Arc::new(crate::core::events::NullSink),
        )
        .unwrap();
        st.update_dismiss("0.2.0");
        // A file from another computer that closed another version and turned checks off.
        let mut other = crate::core::model::Prefs::default();
        other.updates.auto_check = false;
        other.updates.dismissed = Some("0.1.0".into());
        let bytes =
            serde_json::to_vec(&crate::core::settings_io::export_value(&other, None).unwrap())
                .unwrap();
        let file = crate::core::settings_io::parse(&bytes).unwrap();
        crate::core::settings_io::apply(&st, &file, &[SettingsSection::Prefs]).unwrap();
        assert!(!st.prefs().updates.auto_check);
        assert_eq!(st.prefs().updates.dismissed.as_deref(), Some("0.2.0"));

        crate::core::reset::reset(&st, ResetScope::Preferences).unwrap();
        assert!(st.prefs().updates.auto_check);
        assert_eq!(st.prefs().updates.dismissed.as_deref(), Some("0.2.0"));
    }

    #[test]
    fn prefs_cap_the_dismissed_version_and_omit_the_defaults() {
        let mut p = crate::core::model::Prefs::default();
        p.updates.dismissed = Some("x".repeat(200));
        let p = crate::core::state::clamp_prefs(p);
        assert_eq!(
            p.updates.dismissed.as_deref().map(str::len),
            Some(UPDATE_VERSION_MAX)
        );
        let v = serde_json::to_value(crate::core::model::Prefs::default()).unwrap();
        assert!(v.get("updates").is_none());
        let back: crate::core::model::Prefs =
            serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(back.updates.auto_check);
    }
}
