//! The Dashboard's backend:
//!
//! - **Browser sources per screen** (`screen_viewers`, `screen-viewers`): OBS, vMix or a browser
//!   connected to each user screen right now (`LiveHub::screen_viewers`: not the app's previews,
//!   capture pages or Kinetra's own output windows). Sent only when a count changes, from the hub's
//!   renderers hook (a connection opening or closing); nothing polls.
//! - **Getting started** (`Prefs.gettingStarted`): the two steps the open project can't show by
//!   itself, recorded the first time they happen on this computer: a browser source connected
//!   (`connected`), a graphic went on air (`onAir`). Each costs one atomic load per live change
//!   until it is recorded, nothing after.
//! - The news card's state (`core::news`).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;

use crate::core::events::names;
use crate::core::model::GettingStartedPrefs;
use crate::core::news::News;
use crate::core::state::{AppState, StateChange};

/// Per-AppState Dashboard state (in `AppState`).
#[derive(Default)]
pub struct Dashboard {
    /// The last `screen-viewers` payload (`None` before the first).
    viewers: Mutex<Option<BTreeMap<String, u32>>>,
    /// Getting started's `connected` / `onAir` are recorded: the hooks stop looking.
    connected_done: AtomicBool,
    on_air_done: AtomicBool,
    pub(crate) news: News,
}

impl AppState {
    /// Serializes `value` and emits it (a failure is logged, never fatal).
    pub(crate) fn emit_value<T: Serialize>(&self, event: &str, value: &T) {
        match serde_json::to_value(value) {
            Ok(v) => self.events().emit(event, v),
            Err(e) => tracing::warn!("{event} not sent: {e}"),
        }
    }

    /// Hooks Getting started's "on air" step to live changes (once, at startup; the renderers
    /// hook in `cloud_gate_init` calls [`dashboard_viewers_changed`](Self::dashboard_viewers_changed)).
    pub fn dashboard_init(&self) {
        let gs = self.prefs().getting_started;
        let d = self.dashboard();
        d.connected_done.store(gs.connected, Ordering::Relaxed);
        d.on_air_done.store(gs.on_air, Ordering::Relaxed);
        self.add_change_listener(Arc::new(|st: &AppState, ch: StateChange<'_>| {
            if matches!(ch, StateChange::Live)
                && !st.dashboard().on_air_done.load(Ordering::Relaxed)
                && st.live().any_on_air()
            {
                st.getting_started_record(|g| &mut g.on_air, &st.dashboard().on_air_done);
            }
        }));
    }

    /// Browser sources connected to each user screen right now (screens with none left out).
    pub fn screen_viewers(&self) -> BTreeMap<String, u32> {
        self.live().screen_viewers()
    }

    /// A counted renderer connected or left: `screen-viewers` when a count changed, and Getting
    /// started's `connected` the first time a browser source is there.
    pub(crate) fn dashboard_viewers_changed(&self) {
        let now = self.live().screen_viewers();
        let changed = {
            let mut last = self
                .dashboard()
                .viewers
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let changed = last.as_ref() != Some(&now);
            *last = Some(now.clone());
            changed
        };
        if changed {
            self.emit_value(names::SCREEN_VIEWERS, &now);
        }
        if !now.is_empty() && !self.dashboard().connected_done.load(Ordering::Relaxed) {
            self.getting_started_record(|g| &mut g.connected, &self.dashboard().connected_done);
        }
    }

    /// Records one Getting started step in prefs (once; `done` keeps later calls cheap).
    fn getting_started_record(
        &self,
        field: fn(&mut GettingStartedPrefs) -> &mut bool,
        done: &AtomicBool,
    ) {
        if done.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut prefs = self.prefs();
        let step = field(&mut prefs.getting_started);
        if !*step {
            *step = true;
            self.set_prefs(prefs);
        }
    }
}

#[cfg(test)]
mod tests;
