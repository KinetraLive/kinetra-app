//! The update popup's offer: an update the automatic check found (`src-tauri/src/updates.rs`)
//! is offered to the main window as `update-available`, **never while on air**: while anything is
//! on air in Program or an output shows, it waits and goes out once both are off (the same rule
//! as installing and as a license loss). The version whose popup was closed
//! (`prefs.updates.dismissed`, per machine) is never offered again; a newer one is.
//!
//! What's new: an update installed from Kinetra saves its version and notes first
//! (`prefs.updates.installed`, `update_installing`). That version's first start
//! (`whats_new_start`) shows them once in the main window's What's new dialog (`whats-new`), by
//! the same rule: never while on air. Dismiss clears them (`whats_new_dismiss`), so nothing shows
//! again until the next installed update; starting any other version clears them too.
//!
//! Costs nothing until the first offer: the change listener is added then, and is one atomic
//! load while nothing waits.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::core::events::names;
use crate::core::model::{InstalledUpdate, UpdateCheck, UPDATE_NOTES_MAX, UPDATE_VERSION_MAX};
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
    /// What's new waits for the show to end.
    news_pending: AtomicBool,
    /// The running version, once `whats_new_start` found its notes saved.
    news_for: Mutex<Option<String>>,
}

/// One version, written with or without a leading "v".
fn same_version(a: &str, b: &str) -> bool {
    a.trim().trim_start_matches('v') == b.trim().trim_start_matches('v')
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
        self.update_listen();
        self.update_offer_settle();
    }

    /// The change listener (once): settles whatever waits when the live state changes.
    fn update_listen(&self) {
        if !self.update_offers().listening.swap(true, Ordering::SeqCst) {
            self.add_change_listener(Arc::new(|st: &AppState, ch: StateChange<'_>| {
                let o = st.update_offers();
                if matches!(ch, StateChange::Live)
                    && (o.pending.load(Ordering::Relaxed) || o.news_pending.load(Ordering::Relaxed))
                {
                    st.update_offer_settle();
                }
            }));
        }
    }

    /// Sends the waiting offer and What's new if nothing is on air any more. Called by the
    /// change listener and when outputs go dark; cheap when nothing waits.
    pub fn update_offer_settle(&self) {
        self.whats_new_settle();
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

    /// Kinetra is about to install `version`: its notes are saved for What's new on its first
    /// start (none without notes). The updater's exit hook flushes the prefs.
    pub fn update_installing(&self, version: &str, notes: Option<&str>) {
        let mut prefs = self.prefs();
        prefs.updates.installed =
            notes
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(|n| InstalledUpdate {
                    version: version.chars().take(UPDATE_VERSION_MAX).collect(),
                    notes: n.chars().take(UPDATE_NOTES_MAX).collect(),
                });
        self.set_prefs(prefs);
    }

    /// At start, with this build's version: notes saved for it are shown once nothing is on
    /// air; notes saved for another version (an install that didn't happen, or another
    /// version started since) are dropped.
    pub fn whats_new_start(&self, running: &str) {
        let Some(saved) = self.prefs().updates.installed else {
            return;
        };
        if !same_version(&saved.version, running) {
            tracing::info!(
                "what's new for {} dropped (running {running})",
                saved.version
            );
            return self.whats_new_dismiss();
        }
        let o = self.update_offers();
        *o.news_for.lock().unwrap_or_else(PoisonError::into_inner) = Some(running.to_string());
        o.news_pending.store(true, Ordering::SeqCst);
        self.update_listen();
        self.whats_new_settle();
    }

    /// What's new to show now (a window that mounts after the event): none while on air, before
    /// `whats_new_start` or after Dismiss.
    pub fn whats_new_current(&self) -> Option<InstalledUpdate> {
        self.whats_new_shown(self.update_on_air())
    }

    fn whats_new_shown(&self, on_air: bool) -> Option<InstalledUpdate> {
        if on_air {
            return None;
        }
        let running = self
            .update_offers()
            .news_for
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        self.prefs()
            .updates
            .installed
            .filter(|i| same_version(&i.version, &running))
    }

    fn whats_new_settle(&self) {
        if !self.update_offers().news_pending.load(Ordering::Relaxed) {
            return;
        }
        let Some(news) = self.whats_new_due(self.update_on_air()) else {
            return;
        };
        tracing::info!("what's new shown: {}", news.version);
        match serde_json::to_value(&news) {
            Ok(v) => self.events().emit(names::WHATS_NEW, v),
            Err(e) => tracing::warn!("whats-new not sent: {e}"),
        }
    }

    /// What's new to send now: waiting and off air. Clears the wait (sent once).
    fn whats_new_due(&self, on_air: bool) -> Option<InstalledUpdate> {
        let o = self.update_offers();
        if on_air || !o.news_pending.swap(false, Ordering::SeqCst) {
            return None;
        }
        self.whats_new_shown(false)
    }

    /// What's new was dismissed: it never shows again until the next installed update.
    pub fn whats_new_dismiss(&self) {
        let o = self.update_offers();
        o.news_pending.store(false, Ordering::SeqCst);
        *o.news_for.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let mut prefs = self.prefs();
        if prefs.updates.installed.take().is_some() {
            self.set_prefs(prefs);
        }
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

    fn state(rec: Arc<Rec>) -> (tempfile::TempDir, AppState) {
        let tmp = tempfile::tempdir().unwrap();
        let st = AppState::load(tmp.path().join("config"), rec).unwrap();
        (tmp, st)
    }

    #[test]
    fn whats_new_shows_once_on_the_installed_versions_first_start_and_dismiss_clears_it() {
        let rec = Arc::new(Rec::default());
        let (_tmp, st) = state(rec.clone());
        // Nothing saved: nothing shows.
        st.whats_new_start("0.2.0");
        assert_eq!(st.whats_new_current(), None);
        assert!(rec.of(names::WHATS_NEW).is_empty());

        st.update_installing(
            "0.2.0",
            Some(
                "  Timelines.
Better previews.
",
            ),
        );
        let saved = st.prefs().updates.installed.unwrap();
        assert_eq!(
            saved.notes,
            "Timelines.
Better previews."
        );
        // Not before the new version starts.
        assert_eq!(st.whats_new_current(), None);

        st.whats_new_start("v0.2.0");
        let sent = rec.of(names::WHATS_NEW);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["version"], "0.2.0");
        assert_eq!(
            sent[0]["notes"],
            "Timelines.
Better previews."
        );
        // A window that mounts later still gets it, until Dismiss.
        assert_eq!(st.whats_new_current().unwrap().version, "0.2.0");
        st.whats_new_dismiss();
        assert_eq!(st.whats_new_current(), None);
        assert_eq!(st.prefs().updates.installed, None);
        // The next start of the same version: nothing.
        st.whats_new_start("0.2.0");
        assert_eq!(rec.of(names::WHATS_NEW).len(), 1);
    }

    #[test]
    fn whats_new_waits_for_the_show_to_end_and_goes_out_once() {
        let rec = Arc::new(Rec::default());
        let (_tmp, st) = state(rec.clone());
        st.update_installing("0.2.0", Some("Notes"));
        // Started (off air here, so sent): mark it waiting again to drive the on-air rule.
        st.whats_new_start("0.2.0");
        st.update_offers()
            .news_pending
            .store(true, Ordering::SeqCst);
        assert_eq!(st.whats_new_shown(true), None);
        assert_eq!(st.whats_new_due(true), None);
        assert_eq!(st.whats_new_due(false).unwrap().version, "0.2.0");
        assert_eq!(st.whats_new_due(false), None);
    }

    #[test]
    fn whats_new_for_another_version_is_dropped_and_no_notes_saves_nothing() {
        let rec = Arc::new(Rec::default());
        let (_tmp, st) = state(rec.clone());
        st.update_installing("0.3.0", Some("Later"));
        // The install didn't happen: this computer still runs 0.2.0.
        st.whats_new_start("0.2.0");
        assert_eq!(st.prefs().updates.installed, None);
        assert!(rec.of(names::WHATS_NEW).is_empty());
        st.update_installing("0.3.0", None);
        assert_eq!(st.prefs().updates.installed, None);
        st.update_installing("0.3.0", Some("   "));
        assert_eq!(st.prefs().updates.installed, None);
    }

    #[test]
    fn a_settings_import_and_a_reset_keep_this_computers_whats_new() {
        use crate::core::model::{ResetScope, SettingsSection};
        let (_tmp, st) = state(Arc::new(Rec::default()));
        st.update_installing("0.2.0", Some("Mine"));
        let mut other = crate::core::model::Prefs::default();
        other.updates.installed = Some(InstalledUpdate {
            version: "0.1.0".into(),
            notes: "Theirs".into(),
        });
        let bytes =
            serde_json::to_vec(&crate::core::settings_io::export_value(&other, None).unwrap())
                .unwrap();
        let file = crate::core::settings_io::parse(&bytes).unwrap();
        crate::core::settings_io::apply(&st, &file, &[SettingsSection::Prefs]).unwrap();
        assert_eq!(st.prefs().updates.installed.unwrap().notes, "Mine");
        crate::core::reset::reset(&st, ResetScope::Preferences).unwrap();
        assert_eq!(st.prefs().updates.installed.unwrap().notes, "Mine");
    }

    #[test]
    fn prefs_cap_the_saved_notes() {
        let mut p = crate::core::model::Prefs::default();
        p.updates.installed = Some(InstalledUpdate {
            version: "v".repeat(200),
            notes: "n".repeat(UPDATE_NOTES_MAX + 10),
        });
        let p = crate::core::state::clamp_prefs(p);
        let i = p.updates.installed.unwrap();
        assert_eq!(i.version.len(), UPDATE_VERSION_MAX);
        assert_eq!(i.notes.len(), UPDATE_NOTES_MAX);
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
