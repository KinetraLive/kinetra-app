//! The DeckLink outputs' host (Windows and macOS): one frame source and one [`DeckLinkSender`] per planned
//! DeckLink output (`core::decklink::plan_decklink`), started and stopped by reconciles on the
//! blocking pool, like the NDI host.
//!
//! - The source captures the screen at the video mode's size and the capture rate (the field
//!   rate for interlaced modes) in BGRA, paced by the card ([`Pacing::Card`]).
//! - Before a capture starts, the device and mode are checked against the card's list, so a
//!   missing device or an unsupported mode says so without starting anything.
//! - Device arrivals and removals (watched while any output is planned) and an output that stops
//!   by itself ask the core for a reconcile; the next `apply` stops outputs whose device left and
//!   retries failed ones.
//! - A capture page that keeps crashing, or a card that keeps stopping: 3 restarts a minute, as
//!   NDI (`ndi::host::allow_restart`).
//!
//! **macOS** (Experimental, Canary builds, Apple silicon, macOS 14+, as NDI): the source captures a
//! hidden page with ScreenCaptureKit and converts each picture on the CPU straight into the card
//! frame (`frames::mac_source`). It needs the Screen Recording permission; without it the output
//! reports [`SCREEN_RECORDING_OFF`]. The WebView2 environment options below are Windows'.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Instant;

use super::{Backend, BackendError, DeckLinkSender, OnChanged, SenderConfig, SenderStats, Watch};
use crate::core::decklink::{DeckLinkHost, DeckLinkPlan, DECKLINK_MISSING};
use crate::core::frame_out::PixelFormat;
use crate::core::model::{DeckLinkDevice, DeckLinkKeying, DeckLinkLive};
#[cfg(target_os = "macos")]
use crate::core::outputs::SCREEN_RECORDING_OFF;
use crate::frames::clock::Pacing;
#[cfg(windows)]
use crate::frames::{Adapter, Page};
use crate::frames::{FrameSource, Outlet, SourceConfig};
use crate::ndi::host::{allow_restart, AppEnvironment};

/// The failure reported for an output whose page kept crashing.
pub const PAGE_CRASHING: &str = "The DeckLink output page keeps crashing";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One running output. Dropped in field order: the sender stops first, then the source.
struct Running {
    plan: DeckLinkPlan,
    sender: Option<DeckLinkSender>,
    outlet: Arc<Outlet>,
    source: Option<FrameSource>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(s) = self.source.take() {
            s.unsubscribe(&self.outlet);
        }
    }
}

/// Tests: takes each output's direct outlet in place of a frame source.
#[cfg(test)]
type TestSource = Arc<dyn Fn(Arc<Outlet>) + Send + Sync>;

pub struct DeckLinkOutputs {
    me: Weak<Self>,
    backend: Arc<dyn Backend>,
    /// The capture pages' WebView2 user data folder (Windows).
    #[cfg_attr(not(windows), allow(dead_code))]
    data_dir: PathBuf,
    /// Share the app's browser process when possible (Windows).
    #[cfg_attr(not(windows), allow(dead_code))]
    app_env: Option<AppEnvironment>,
    #[cfg_attr(not(windows), allow(dead_code))]
    own_env: AtomicBool,
    /// The live state changed (never blocks).
    notify: OnChanged,
    /// Asks the core for a reconcile (never blocks).
    restart: OnChanged,
    running: Mutex<HashMap<String, Running>>,
    stats: Mutex<HashMap<String, Arc<SenderStats>>>,
    /// Outputs whose page failed or whose card stopped since the last `apply`.
    crashed: Mutex<HashSet<String>>,
    restarts: Mutex<HashMap<String, VecDeque<Instant>>>,
    gave_up: Mutex<HashMap<String, DeckLinkPlan>>,
    /// Devices arrived or left since the last `apply`.
    devices_changed: Arc<AtomicBool>,
    watch: Mutex<Option<Box<dyn Watch>>>,
    /// Tests: no page or capture; each output's direct outlet goes to this instead.
    #[cfg(test)]
    test_source: Mutex<Option<TestSource>>,
}

impl DeckLinkOutputs {
    pub fn new(
        backend: Arc<dyn Backend>,
        data_dir: PathBuf,
        app_env: Option<AppEnvironment>,
        notify: OnChanged,
        restart: OnChanged,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            backend,
            data_dir,
            app_env,
            own_env: AtomicBool::new(false),
            notify,
            restart,
            running: Mutex::new(HashMap::new()),
            stats: Mutex::new(HashMap::new()),
            crashed: Mutex::new(HashSet::new()),
            restarts: Mutex::new(HashMap::new()),
            gave_up: Mutex::new(HashMap::new()),
            devices_changed: Arc::new(AtomicBool::new(false)),
            watch: Mutex::new(None),
            #[cfg(test)]
            test_source: Mutex::new(None),
        })
    }

    /// Watches for devices while outputs are planned (none otherwise).
    fn set_watching(&self, on: bool) {
        let mut w = lock(&self.watch);
        if on && w.is_none() {
            let (flag, restart) = (self.devices_changed.clone(), self.restart.clone());
            match self.backend.watch(Arc::new(move || {
                flag.store(true, Ordering::SeqCst);
                restart();
            })) {
                Ok(watch) => *w = Some(watch),
                Err(e) => tracing::debug!("DeckLink: no device notifications: {e}"),
            }
        } else if !on {
            w.take();
        }
    }

    fn start(&self, plan: &DeckLinkPlan, devices: &[DeckLinkDevice]) -> Result<Running, String> {
        let label = if plan.device_name.is_empty() {
            "The DeckLink device".to_string()
        } else {
            plan.device_name.clone()
        };
        let Some(dev) = devices.iter().find(|d| d.id == plan.device) else {
            return Err(format!("{label} isn't connected"));
        };
        let keyed = plan.keying != DeckLinkKeying::None;
        match plan.keying {
            DeckLinkKeying::External if !dev.external_keying => {
                return Err(format!("{} has no external keyer", dev.name))
            }
            DeckLinkKeying::Internal if !dev.internal_keying => {
                return Err(format!("{} has no internal keyer", dev.name))
            }
            _ => {}
        }
        let modes = if keyed { &dev.key_modes } else { &dev.modes };
        if !modes.contains(&plan.mode) {
            return Err(format!(
                "{} can't play {}{}",
                dev.name,
                plan.mode.label(),
                if keyed { " with keying" } else { "" }
            ));
        }

        let stats = Arc::new(SenderStats::default());
        let (me, id) = (self.me.clone(), plan.id.clone());
        let on_failed: crate::frames::OnFailed = Arc::new(move || {
            crate::core::telemetry::error(crate::core::telemetry::ErrorKind::OutputFailed);
            if let Some(me) = me.upgrade() {
                lock(&me.crashed).insert(id.clone());
                (me.restart)();
            }
        });
        let pacing = Pacing::Card {
            ticks: stats.card.clone(),
            per_frame: plan.mode.captures_per_frame(),
        };
        #[cfg(test)]
        if let Some(feed) = lock(&self.test_source).clone() {
            let outlet = Arc::new(Outlet::direct());
            feed(outlet.clone());
            return self.start_sender(plan, None, outlet, stats);
        }
        #[cfg(target_os = "macos")]
        let source = {
            if !crate::frames::mac_capture::screen_recording_allowed() {
                return Err(SCREEN_RECORDING_OFF.to_string());
            }
            FrameSource::start_paced(
                SourceConfig {
                    url: plan.url.clone(),
                    width: plan.width(),
                    height: plan.height(),
                    rate: plan.mode.capture_rate(),
                    format: PixelFormat::Bgra,
                    alpha: plan.alpha,
                    background: [0, 0, 0],
                },
                pacing,
                Some(on_failed),
            )
            .map_err(|e| format!("Couldn't start: {e}"))?
        };
        #[cfg(windows)]
        let config = |env: Option<&AppEnvironment>| SourceConfig {
            page: Page::Url(plan.url.clone()),
            width: plan.width(),
            height: plan.height(),
            rate: plan.mode.capture_rate(),
            format: PixelFormat::Bgra,
            alpha: plan.alpha,
            background: [0, 0, 0],
            data_dir: env.map_or_else(|| self.data_dir.clone(), |e| e.data_dir.clone()),
            adapter: Adapter::Primary,
            follow_page: true,
            browser_args: env.map(|e| e.browser_args.clone()),
            language: env.map(|e| e.language.clone()),
        };
        #[cfg(windows)]
        let shared = self
            .app_env
            .as_ref()
            .filter(|_| !self.own_env.load(Ordering::Relaxed));
        #[cfg(windows)]
        let source = match shared {
            Some(env) => match FrameSource::start_paced(
                config(Some(env)),
                pacing.clone(),
                Some(on_failed.clone()),
            ) {
                Ok(s) => Ok(s),
                Err(e) => {
                    tracing::warn!(
                        "DeckLink capture can't share the app's WebView2 ({e}); using its own"
                    );
                    self.own_env.store(true, Ordering::Relaxed);
                    FrameSource::start_paced(config(None), pacing, Some(on_failed))
                }
            },
            None => FrameSource::start_paced(config(None), pacing, Some(on_failed)),
        }
        .map_err(|e| format!("Couldn't start: {e}"))?;
        let outlet = source.subscribe_direct();
        self.start_sender(plan, Some(source), outlet, stats)
    }

    /// The output's sender on `outlet` (fed by `source`).
    fn start_sender(
        &self,
        plan: &DeckLinkPlan,
        source: Option<FrameSource>,
        outlet: Arc<Outlet>,
        stats: Arc<SenderStats>,
    ) -> Result<Running, String> {
        let (me, id) = (self.me.clone(), plan.id.clone());
        let failed: OnChanged = Arc::new(move || {
            if let Some(me) = me.upgrade() {
                lock(&me.crashed).insert(id.clone());
                (me.restart)();
            }
        });
        let sender = DeckLinkSender::start(
            self.backend.clone(),
            plan.device.clone(),
            SenderConfig::new(plan.mode, plan.keying, plan.key_level),
            outlet.clone(),
            stats,
            self.notify.clone(),
            failed,
        );
        let sender = match sender {
            Ok(s) => s,
            Err(e) => {
                match &source {
                    Some(s) => s.unsubscribe(&outlet),
                    None => outlet.close(),
                }
                return Err(match e {
                    BackendError::Missing => DECKLINK_MISSING.to_string(),
                    e => e.to_string(),
                });
            }
        };
        Ok(Running {
            plan: plan.clone(),
            sender: Some(sender),
            outlet,
            source,
        })
    }
}

impl DeckLinkHost for DeckLinkOutputs {
    fn apply(&self, plans: &[DeckLinkPlan]) -> HashMap<String, String> {
        self.set_watching(!plans.is_empty());
        let mut running = lock(&self.running);
        {
            let mut gave_up = lock(&self.gave_up);
            gave_up.retain(|_, plan| plans.contains(plan));
            lock(&self.restarts)
                .retain(|id, _| gave_up.contains_key(id) || plans.iter().any(|p| p.id == *id));
        }
        let crashed: HashSet<String> = std::mem::take(&mut *lock(&self.crashed));
        let needs_devices = self.devices_changed.swap(false, Ordering::SeqCst)
            || plans.iter().any(|p| !running.contains_key(&p.id))
            || !crashed.is_empty();
        // The devices now (one enumeration per apply that starts something or follows a change).
        let devices = if needs_devices {
            match self.backend.devices() {
                Ok(d) => Some(d),
                Err(BackendError::Missing) => {
                    running.clear();
                    lock(&self.stats).clear();
                    return plans
                        .iter()
                        .map(|p| (p.id.clone(), DECKLINK_MISSING.to_string()))
                        .collect();
                }
                Err(e) => {
                    tracing::warn!("DeckLink: listing devices failed: {e}");
                    None
                }
            }
        } else {
            None
        };
        // Stop what is gone, changed, crashed, or whose device left.
        let stale: Vec<String> = running
            .iter()
            .filter(|(id, r)| {
                crashed.contains(*id)
                    || !plans.iter().any(|p| p.id == **id && p == &r.plan)
                    || devices
                        .as_ref()
                        .is_some_and(|d| !d.iter().any(|d| d.id == r.plan.device))
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in stale {
            lock(&self.stats).remove(&id);
            running.remove(&id);
        }
        let devices = devices.unwrap_or_default();
        let mut failures = HashMap::new();
        for p in plans {
            if running.contains_key(&p.id) {
                continue;
            }
            if lock(&self.gave_up).contains_key(&p.id) {
                failures.insert(p.id.clone(), PAGE_CRASHING.to_string());
                continue;
            }
            if crashed.contains(&p.id) {
                let again = allow_restart(
                    lock(&self.restarts).entry(p.id.clone()).or_default(),
                    Instant::now(),
                );
                tracing::warn!(
                    "DeckLink output {}: stopped; {}",
                    p.id,
                    if again { "restarting it" } else { "giving up" }
                );
                if !again {
                    lock(&self.gave_up).insert(p.id.clone(), p.clone());
                    failures.insert(p.id.clone(), PAGE_CRASHING.to_string());
                    continue;
                }
            }
            match self.start(p, &devices) {
                Ok(r) => {
                    if let Some(s) = &r.sender {
                        lock(&self.stats).insert(p.id.clone(), s.stats.clone());
                    }
                    tracing::info!(
                        "DeckLink output {} playing {} on {}",
                        p.id,
                        p.mode.label(),
                        p.device
                    );
                    running.insert(p.id.clone(), r);
                }
                Err(e) => {
                    failures.insert(p.id.clone(), e);
                }
            }
        }
        failures
    }

    fn live(&self) -> HashMap<String, DeckLinkLive> {
        lock(&self.stats)
            .iter()
            .map(|(id, s)| (id.clone(), s.live()))
            .collect()
    }

    fn close_all(&self) {
        lock(&self.stats).clear();
        lock(&self.running).clear();
        lock(&self.watch).take();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    use super::*;
    use crate::core::frame_out::AlphaMode;
    use crate::core::model::DeckLinkMode;
    use crate::decklink::mock::{device, MockBackend};
    use crate::decklink::PREROLL;

    fn until(what: &str, mut ok: impl FnMut() -> bool) {
        let t = Instant::now();
        while !ok() {
            assert!(t.elapsed() < Duration::from_secs(5), "timed out: {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// As the frame source: one picture into the lent card frame, once the sender lends one.
    fn feed(outlet: &Outlet, tag: u8) {
        let lender = outlet.lender.as_ref().unwrap();
        let mut l = None;
        until("a card frame is lent", || {
            l = lender.take_empty();
            l.is_some()
        });
        let mut l = l.unwrap();
        let (row, h) = (l.stride, l.height);
        assert!(l.fill(&vec![tag; row * h], row, row, h));
        lender.give(l, true);
        until("the sender takes the picture", || !lender.has_filled());
    }

    fn plan() -> DeckLinkPlan {
        DeckLinkPlan {
            id: "o1".into(),
            name: "SDI".into(),
            device: "card-1".into(),
            device_name: "DeckLink Mini Monitor".into(),
            url: "http://127.0.0.1:7770/screen/s1?cap=1".into(),
            mode: DeckLinkMode::Hd720p50,
            keying: DeckLinkKeying::None,
            key_level: 255,
            alpha: AlphaMode::Premultiplied,
        }
    }

    /// A card unplugged while it plays: the output stops and says the card isn't connected;
    /// plugged back in, the watcher asks for a reconcile and the output plays again on it.
    #[test]
    fn an_unplugged_card_plays_again_when_plugged_back_in() {
        let backend = MockBackend::new(vec![device("card-1", "DeckLink Mini Monitor")]);
        let reconciles = Arc::new(AtomicUsize::new(0));
        let r = reconciles.clone();
        let host = DeckLinkOutputs::new(
            backend.clone(),
            std::env::temp_dir(),
            None,
            Arc::new(|| {}),
            Arc::new(move || {
                r.fetch_add(1, Ordering::SeqCst);
            }),
        );
        let outlets: Arc<Mutex<Vec<Arc<Outlet>>>> = Arc::default();
        let o = outlets.clone();
        *lock(&host.test_source) = Some(Arc::new(move |outlet| lock(&o).push(outlet)));
        let newest = || lock(&outlets).last().cloned().unwrap();
        let plans = [plan()];

        // Playing.
        assert!(host.apply(&plans).is_empty());
        for i in 0..PREROLL as u8 {
            feed(&newest(), i);
        }
        let first = backend.card("card-1").unwrap();
        until("playing", || first.started.load(Ordering::SeqCst));
        assert!(host.live()["o1"].running);
        assert_eq!(
            backend.watchers(),
            1,
            "devices watched while an output is planned"
        );

        // Unplugged: the watcher asks for a reconcile, which stops the output and says why.
        backend.unplug("card-1");
        assert!(reconciles.load(Ordering::SeqCst) >= 1);
        let failures = host.apply(&plans);
        assert_eq!(
            failures.get("o1").map(String::as_str),
            Some("DeckLink Mini Monitor isn't connected")
        );
        until("the old card closed", || {
            first.closed.load(Ordering::SeqCst)
        });
        assert!(!host.live().contains_key("o1"));
        assert!(newest().is_closed(), "the old source fills nothing more");

        // Plugged back in: asked again, and the next reconcile plays on the card again.
        let before = reconciles.load(Ordering::SeqCst);
        backend.plug(device("card-1", "DeckLink Mini Monitor"));
        assert!(reconciles.load(Ordering::SeqCst) > before);
        assert!(host.apply(&plans).is_empty());
        assert_eq!(backend.cards().len(), 2, "opened again");
        for i in 0..PREROLL as u8 {
            feed(&newest(), 10 + i);
        }
        let second = backend.card("card-1").unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
        until("playing again", || second.started.load(Ordering::SeqCst));
        assert!(host.live()["o1"].running);

        host.close_all();
        until("closed", || second.closed.load(Ordering::SeqCst));
        assert_eq!(backend.watchers(), 0);
    }
}
