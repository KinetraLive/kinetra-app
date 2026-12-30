//! A frame source on macOS: one page captured with ScreenCaptureKit ([`MacCapture`]), converted
//! on the CPU at a fixed rate ([`crate::core::frame_convert`]) and handed to its senders. The same
//! shape as Windows' `source.rs`: the clock thread wakes on each tick and never waits on anything
//! else; a new picture is converted into a pooled frame, nothing new repeats the last one, and
//! each outlet gets the newest frame in a latest-wins mailbox.
//!
//! Apple silicon reads the capture's buffer straight from unified memory, so there is no GPU
//! conversion or read-back. While no outlet is wanted (no NDI receiver) nothing is converted.
//! While a source runs the app holds an activity (`NSProcessInfo`), so App Nap can't slow the
//! clock of an app with no visible window.
//!
//! A direct outlet ([`FrameSource::subscribe_direct`], a DeckLink card) works as on Windows: its
//! sender lends memory (a card frame) and each new picture is converted straight into it (BGRA,
//! only the lent rows: one field of an interlaced frame), so no pooled frame exists. Nothing new,
//! or nothing lent yet → nothing handed out (the sender plays its last picture again), and the
//! picture waits for the next tick. A source with a direct outlet serves only that outlet; the
//! card's frame clock paces it ([`FrameSource::start_paced`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::NSString;

use super::clock::{boost_thread, Pacing, SourceClock};
use super::mac_capture::MacCapture;
pub use super::mac_capture::OnFailed;
use super::outlet::Outlet;
use super::FrameError;
use crate::core::frame_convert::{bgra_into, convert};
use crate::core::frame_out::{
    AlphaMode, Frame, FrameCounters, FrameCountersView, FrameRate, PixelFormat, Pool,
};

/// What a source captures and makes.
#[derive(Debug, Clone)]
pub struct SourceConfig {
    /// The renderer page (`http://127.0.0.1:<port>/screen/<id>?audio=0&cap=1`).
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub rate: FrameRate,
    pub format: PixelFormat,
    pub alpha: AlphaMode,
    /// `Uyvy` frames are composited over this color.
    pub background: [u8; 3],
}

pub struct FrameSource {
    pub config: SourceConfig,
    pub counters: Arc<FrameCounters>,
    outlets: Arc<Mutex<Vec<Arc<Outlet>>>>,
    stop: Arc<AtomicBool>,
    clock: Option<std::thread::JoinHandle<()>>,
    // Dropped after the clock thread has stopped (field order).
    capture: Option<Arc<MacCapture>>,
    _activity: Activity,
}

impl FrameSource {
    /// Starts capturing and ticking on its own timer. `on_failed`: the capture stream stopped by
    /// itself.
    pub fn start(config: SourceConfig, on_failed: Option<OnFailed>) -> Result<Self, FrameError> {
        Self::start_paced(config, Pacing::Timer, on_failed)
    }

    /// [`FrameSource::start`], ticking on `pacing` (a DeckLink card's frame clock).
    pub fn start_paced(
        config: SourceConfig,
        pacing: Pacing,
        on_failed: Option<OnFailed>,
    ) -> Result<Self, FrameError> {
        let capture = Arc::new(MacCapture::start(
            &config.url,
            config.width,
            config.height,
            config.rate,
            on_failed,
        )?);
        let counters = Arc::new(FrameCounters::default());
        let outlets: Arc<Mutex<Vec<Arc<Outlet>>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let ticker = SourceClock::new(config.rate, pacing)
            .map_err(|e| FrameError::WebView(e.to_string()))?;
        let clock = {
            let job = ClockJob {
                capture: capture.clone(),
                ticker,
                counters: counters.clone(),
                outlets: outlets.clone(),
                stop: stop.clone(),
                pool: Pool::new(config.format.frame_bytes(config.width, config.height), 6),
                config: config.clone(),
            };
            std::thread::Builder::new()
                .name("frames-clock".into())
                .spawn(move || job.run())
                .map_err(|e| FrameError::WebView(e.to_string()))?
        };
        Ok(Self {
            config,
            counters,
            outlets,
            stop,
            clock: Some(clock),
            capture: Some(capture),
            _activity: Activity::begin("Kinetra is sending a video output"),
        })
    }

    /// A new outlet: frames from the next tick on.
    pub fn subscribe(&self) -> Arc<Outlet> {
        let o = Arc::new(Outlet::default());
        if let Ok(mut v) = self.outlets.lock() {
            v.push(o.clone());
        }
        o
    }

    /// A direct outlet: its sender lends the memory each new picture is converted into (BGRA
    /// only). The source then serves only this outlet.
    pub fn subscribe_direct(&self) -> Arc<Outlet> {
        let o = Arc::new(Outlet::direct());
        if let Ok(mut v) = self.outlets.lock() {
            v.push(o.clone());
        }
        o
    }

    /// Stops feeding `outlet` and closes it.
    pub fn unsubscribe(&self, outlet: &Arc<Outlet>) {
        if let Ok(mut v) = self.outlets.lock() {
            v.retain(|o| !Arc::ptr_eq(o, outlet));
        }
        outlet.close();
    }

    pub fn counters(&self) -> FrameCountersView {
        self.counters.view()
    }
}

impl Drop for FrameSource {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.clock.take() {
            t.join().ok();
        }
        if let Ok(v) = self.outlets.lock() {
            for o in v.iter() {
                o.close();
            }
        }
        self.capture.take();
    }
}

struct ClockJob {
    capture: Arc<MacCapture>,
    ticker: SourceClock,
    counters: Arc<FrameCounters>,
    outlets: Arc<Mutex<Vec<Arc<Outlet>>>>,
    stop: Arc<AtomicBool>,
    pool: Arc<Pool>,
    config: SourceConfig,
}

impl ClockJob {
    fn run(mut self) {
        let _boost = boost_thread();
        let period_us = self.config.rate.period_ns() / 1000;
        let (w, h) = (self.config.width as usize, self.config.height as usize);
        let mut seen = 0u64;
        let mut last: Option<Arc<Frame>> = None;
        let mut idle = false;
        let mut warned_size = false;
        while !self.stop.load(Ordering::Relaxed) {
            let tick = self.ticker.wait();
            let c = &self.counters;
            c.ticks.fetch_add(1, Ordering::Relaxed);
            if tick.late_us > period_us {
                c.missed.fetch_add(1, Ordering::Relaxed);
            }
            let now_captured = self.capture.captured();
            c.captured.store(now_captured, Ordering::Relaxed);
            let (wanted, direct) = self
                .outlets
                .lock()
                .map(|o| {
                    (
                        o.iter().any(|o| o.wanted.load(Ordering::Relaxed)),
                        o.iter().find(|o| o.lender.is_some()).cloned(),
                    )
                })
                .unwrap_or((true, None));
            if !wanted {
                // Nobody receives: nothing converted or handed out (a stale frame never reaches
                // the next receiver).
                if !idle {
                    idle = true;
                    self.pool.trim();
                    last = None;
                }
                c.idle.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            if idle {
                // Awake: convert what the page shows now, even if it drew nothing new.
                idle = false;
                seen = u64::MAX;
            }
            if let Some(lender) = direct.as_ref().and_then(|o| o.lender.as_ref()) {
                // Straight into the sender's memory, only when it has some lent and took the
                // last picture; otherwise the newest picture waits for the next tick.
                if now_captured == seen {
                    continue;
                }
                let Some(mut lent) = lender.take_empty() else {
                    continue;
                };
                let mut filled = false;
                if let Some(pb) = self.capture.latest() {
                    let alpha = self.config.alpha;
                    let ok = pb.read(|src, stride, sw, sh| {
                        (sw, sh) == (w, h) && bgra_into(src, stride, w, h, alpha, &mut lent)
                    });
                    if ok == Some(true) {
                        seen = now_captured;
                        filled = true;
                    } else if ok == Some(false) && !warned_size {
                        warned_size = true;
                        tracing::warn!(
                            "frames: the capture doesn't fit the sender's {w}×{h} frame"
                        );
                    }
                }
                lender.give(lent, filled);
                if super::clock::now_us() - tick.due_us > period_us {
                    c.late.fetch_add(1, Ordering::Relaxed);
                }
                continue;
            }
            let mut fresh = None;
            if now_captured != seen {
                if let Some(pb) = self.capture.latest() {
                    seen = now_captured;
                    let mut buf = self.pool.take();
                    let ok = pb.read(|src, stride, sw, sh| {
                        if (sw, sh) != (w, h) {
                            if !warned_size {
                                warned_size = true;
                                tracing::warn!(
                                    "frames: the capture is {sw}×{sh}, the output {w}×{h}"
                                );
                            }
                            return false;
                        }
                        convert(
                            src,
                            stride,
                            w,
                            h,
                            self.config.format,
                            self.config.alpha,
                            self.config.background,
                            &mut buf[..],
                        )
                    });
                    if ok == Some(true) {
                        fresh = Some(Arc::new(Frame {
                            data: buf,
                            width: self.config.width,
                            height: self.config.height,
                            format: self.config.format,
                            alpha: self.config.alpha,
                            rate: self.config.rate,
                            tick: tick.index,
                            due_us: tick.due_us,
                        }));
                    }
                }
            } else if last.is_some() {
                c.repeated.fetch_add(1, Ordering::Relaxed);
            }
            if let Some(f) = fresh {
                last = Some(f);
            }
            // A conversion that ran past the next tick made this frame late.
            if super::clock::now_us() - tick.due_us > period_us {
                c.late.fetch_add(1, Ordering::Relaxed);
            }
            if let Some(f) = &last {
                if let Ok(outlets) = self.outlets.lock() {
                    for o in outlets.iter() {
                        if o.mailbox.put(f.clone()).is_some() {
                            o.dropped.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            }
        }
    }
}

/// An `NSProcessInfo` activity: no App Nap or timer coalescing while it lives.
struct Activity(Option<Shared>);

struct Shared(Retained<AnyObject>);
// SAFETY: NSProcessInfo's activity tokens may be ended on any thread.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

/// `NSActivityUserInitiated | NSActivityLatencyCritical`.
const ACTIVITY: u64 = 0x00FF_FFFF | 0xFF_0000_0000;

impl Activity {
    fn begin(reason: &str) -> Self {
        let Some(cls) = objc2::runtime::AnyClass::get(c"NSProcessInfo") else {
            return Self(None);
        };
        let reason = NSString::from_str(reason);
        // SAFETY: Foundation; the token is retained until `endActivity:`.
        let token: Option<Retained<AnyObject>> = unsafe {
            let info: Retained<AnyObject> = msg_send![cls, processInfo];
            msg_send![&*info, beginActivityWithOptions: ACTIVITY, reason: &*reason]
        };
        Self(token.map(Shared))
    }
}

impl Drop for Activity {
    fn drop(&mut self) {
        let Some(t) = self.0.take() else { return };
        let Some(cls) = objc2::runtime::AnyClass::get(c"NSProcessInfo") else {
            return;
        };
        // SAFETY: as in `begin`.
        unsafe {
            let info: Retained<AnyObject> = msg_send![cls, processInfo];
            let _: () = msg_send![&*info, endActivity: &*t.0];
        }
    }
}
