//! The update dialog's offer: an update the automatic check found (`src-tauri/src/updates.rs`)
//! is offered to the main window as `update-available`, **never while anything is on air or a
//! transition runs**. "On air": a layer of a user screen in Program, or an output showing (the
//! rule installing follows). "A transition": a T-bar held, or less than 3.5 s since the last
//! animated Program message (`LiveHub::transition_left`). A version found meanwhile waits and is
//! offered as soon as it is calm; a dialog that shows when something goes on air is withdrawn
//! (`update-withdrawn`) and offered again afterwards.
//!
//! "Stay on this version" records the offered version (`prefs.updates.dismissed`, per machine):
//! the dialog shows again only for a newer version (`core::version::newer`).
//!
//! Installing (only ever from the user's Update now, `updates::install_update`) saves the
//! version's notes first (`prefs.updates.installed`); while that version runs, Preferences ›
//! About shows them (`installed_notes`). Starting another version drops them.
//!
//! Costs nothing until the first offer: the change listener is added then, and is one atomic load
//! while nothing waits or shows. A transition that delays an offer is waited out by ONE sleeping
//! task (a T-bar held: re-checked every 0.5 s).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::core::events::names;
use crate::core::model::{InstalledUpdate, UpdateCheck, UPDATE_NOTES_MAX, UPDATE_VERSION_MAX};
use crate::core::state::{AppState, StateChange};
use crate::core::version;

/// The test hook: `KINETRA_UPDATE_FEED=<url>` replaces this build's update feed, to try the
/// dialog against a local `latest.json`. Debug builds only (`release_guard`,
/// `scripts/check-release-overrides.mjs`).
#[cfg(debug_assertions)]
pub fn update_test_feed() -> Option<String> {
    std::env::var("KINETRA_UPDATE_FEED")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

/// The test hook: `KINETRA_UPDATE_FAKE=<file.json>` replaces the automatic check with that file
/// (`updates::start_fake_check`, `scripts/fake-release.mjs`). Debug builds only (`release_guard`,
/// `scripts/check-release-overrides.mjs`).
#[cfg(debug_assertions)]
pub fn update_test_fake() -> Option<std::path::PathBuf> {
    std::env::var_os("KINETRA_UPDATE_FAKE")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
}

/// When the dialog may show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gate {
    Calm,
    OnAir,
    /// A transition may still run for this long.
    Transition(Duration),
}

#[derive(Default)]
pub struct UpdateOffer {
    /// The last update found (with a version).
    found: Mutex<Option<UpdateCheck>>,
    /// Found but not offered yet (waiting for calm).
    pending: AtomicBool,
    /// Offered and not withdrawn or answered: the dialog shows it.
    shown: AtomicBool,
    /// The change listener was added.
    listening: AtomicBool,
    /// A task waits for a transition to end.
    waiting: AtomicBool,
}

/// One version, written with or without a leading "v".
fn same_version(a: &str, b: &str) -> bool {
    a.trim().trim_start_matches('v') == b.trim().trim_start_matches('v')
}

/// An offer of a version newer than the one the user chose to stay on.
fn offerable(c: &UpdateCheck, skipped: Option<&str>) -> bool {
    match (c.version.as_deref(), skipped) {
        (None, _) => false,
        (Some(_), None) => true,
        (Some(v), Some(s)) => version::newer(v, s),
    }
}

impl UpdateOffer {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<UpdateCheck>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps a found update; true when it must be offered (offerable, and not the version
    /// already waiting or showing). An update without a version is ignored.
    fn put(&self, check: UpdateCheck, skipped: Option<&str>) -> bool {
        if !check.available || !offerable(&check, skipped) {
            return false;
        }
        let mut g = self.lock();
        let same = g.as_ref().and_then(|c| c.version.as_deref()) == check.version.as_deref();
        *g = Some(check);
        if same && self.busy() {
            return false;
        }
        self.pending.store(true, Ordering::SeqCst);
        true
    }

    /// The offer to show now: calm and offerable, without the stale "blocked".
    fn current(&self, gate: Gate, skipped: Option<&str>) -> Option<UpdateCheck> {
        if gate != Gate::Calm {
            return None;
        }
        self.lock()
            .clone()
            .filter(|c| offerable(c, skipped))
            .map(|c| UpdateCheck { blocked: None, ..c })
    }

    /// The offer to send now: waiting, calm and offerable. Marks it shown (sent once).
    fn take_due(&self, gate: Gate, skipped: Option<&str>) -> Option<UpdateCheck> {
        if gate != Gate::Calm || !self.pending.swap(false, Ordering::SeqCst) {
            return None;
        }
        let c = self.current(gate, skipped);
        self.shown.store(c.is_some(), Ordering::SeqCst);
        c
    }

    /// The dialog must close (not calm any more): true when it showed; the offer waits again.
    fn withdraw(&self, gate: Gate) -> bool {
        if gate == Gate::Calm || !self.shown.swap(false, Ordering::SeqCst) {
            return false;
        }
        self.pending.store(true, Ordering::SeqCst);
        true
    }

    /// "Stay on this version" for `version`: its offer (or an older one) is dropped.
    fn skip(&self, version: &str) {
        let mut g = self.lock();
        if g.as_ref()
            .and_then(|c| c.version.as_deref())
            .is_some_and(|v| !version::newer(v, version))
        {
            *g = None;
            self.pending.store(false, Ordering::SeqCst);
            self.shown.store(false, Ordering::SeqCst);
        }
    }

    fn busy(&self) -> bool {
        self.pending.load(Ordering::Relaxed) || self.shown.load(Ordering::Relaxed)
    }
}

impl AppState {
    fn update_gate(&self) -> Gate {
        if self.live().any_on_air() || self.any_output_showing() {
            Gate::OnAir
        } else if let Some(left) = self.live().transition_left() {
            Gate::Transition(left)
        } else {
            Gate::Calm
        }
    }

    fn update_skipped(&self) -> Option<String> {
        self.prefs().updates.dismissed
    }

    /// An update the automatic check found: offered now when it is calm, else as soon as it is.
    /// The version the user stays on, or an older one, is ignored.
    pub fn update_offer(&self, check: UpdateCheck) {
        let o = self.update_offers();
        if !o.put(check, self.update_skipped().as_deref()) {
            return;
        }
        self.update_listen();
        self.update_offer_settle();
    }

    /// The change listener (once): settles the offer when the live state changes.
    fn update_listen(&self) {
        if !self.update_offers().listening.swap(true, Ordering::SeqCst) {
            self.add_change_listener(Arc::new(|st: &AppState, ch: StateChange<'_>| {
                if matches!(ch, StateChange::Live) && st.update_offers().busy() {
                    st.update_offer_settle();
                }
            }));
        }
    }

    /// Withdraws a showing dialog that may not show now, sends a waiting offer once it is calm,
    /// and waits out a transition. Called by the change listener, when outputs change and by the
    /// transition wait; cheap when nothing waits or shows.
    pub fn update_offer_settle(&self) {
        let o = self.update_offers();
        if !o.busy() {
            return;
        }
        let gate = self.update_gate();
        if o.withdraw(gate) {
            tracing::info!("update dialog withdrawn: on air or a transition began");
            self.events()
                .emit(names::UPDATE_WITHDRAWN, serde_json::Value::Null);
        }
        if let Gate::Transition(left) = gate {
            if o.pending.load(Ordering::SeqCst) {
                self.update_wait(left);
            }
            return;
        }
        let Some(c) = o.take_due(gate, self.update_skipped().as_deref()) else {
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

    /// One sleeping task settles again once the transition may be over.
    fn update_wait(&self, left: Duration) {
        let o = self.update_offers();
        if o.waiting.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(handle) = self.live().runtime_handle() else {
            o.waiting.store(false, Ordering::SeqCst);
            return;
        };
        let weak = self.downgrade();
        handle.spawn(async move {
            tokio::time::sleep(left + Duration::from_millis(20)).await;
            let Some(st) = weak.upgrade() else { return };
            st.update_offers().waiting.store(false, Ordering::SeqCst);
            st.update_offer_settle();
        });
    }

    /// The offer to show now (a window that mounts after the event): none while on air, during
    /// a transition or for the version the user stays on.
    pub fn update_offer_current(&self) -> Option<UpdateCheck> {
        let o = self.update_offers();
        let c = o.current(self.update_gate(), self.update_skipped().as_deref())?;
        o.pending.store(false, Ordering::SeqCst);
        o.shown.store(true, Ordering::SeqCst);
        Some(c)
    }

    /// "Stay on this version": the dialog shows again only for a newer version.
    pub fn update_dismiss(&self, version: &str) {
        let version: String = version.chars().take(UPDATE_VERSION_MAX).collect();
        self.update_offers().skip(&version);
        let mut prefs = self.prefs();
        prefs.updates.dismissed = Some(version);
        self.set_prefs(prefs);
    }

    /// Kinetra is about to install `version`: its notes are saved for Preferences › About (none
    /// without notes). The updater's exit hook flushes the prefs.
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

    /// At start, with this build's version: notes saved for another version (an install that
    /// didn't happen, or another version started since) are dropped.
    pub fn installed_notes_start(&self, running: &str) {
        let mut prefs = self.prefs();
        if prefs
            .updates
            .installed
            .as_ref()
            .is_some_and(|i| !same_version(&i.version, running))
        {
            tracing::info!("saved release notes dropped (running {running})");
            prefs.updates.installed = None;
            self.set_prefs(prefs);
        }
    }

    /// The notes of the version running now, when it was installed from Kinetra (Preferences ›
    /// About: "What's new in this version").
    pub fn installed_notes(&self, running: &str) -> Option<InstalledUpdate> {
        self.prefs()
            .updates
            .installed
            .filter(|i| same_version(&i.version, running))
    }
}

#[cfg(test)]
mod tests;
