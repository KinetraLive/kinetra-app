//! A stand-in DeckLink card for probes: real card-sized frames, played on its own clock at the
//! video mode's frame rate (one completion per frame, like the driver's thread), and the pixels
//! of the last played frame at chosen points. No Desktop Video and no card needed, so a probe can
//! run the whole output path (capture → card frame → schedule) on a CI runner. Tests use
//! [`super::mock::MockBackend`] instead, which they drive by hand.
//!
//! It also times itself and its sender ([`Timing`]): how late each of its ticks woke, every time it
//! had nothing to play, and the gaps between the sender's looks at its queue. [`GeneratedSource`]
//! feeds a sender without a page or a capture, as the probe's control.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::{
    Backend, BackendError, CardFrame, Completion, OnChanged, OnCompleted, Port, PortConfig,
    PortInfo, Watch,
};
use crate::core::frame_convert::bgra_into;
use crate::core::frame_out::{AlphaMode, CardTicks};
use crate::core::model::{DeckLinkDevice, DeckLinkMode, DeckLinkReference};
use crate::frames::clock::{Pacing, SourceClock};
use crate::frames::Outlet;

/// Runs-out kept in [`Timing::empties`] (the first ones).
const EMPTIES_KEPT: usize = 20;

/// How the stand-in card and its sender kept time since [`StandInBackend::reset_timing`].
#[derive(Debug, Clone, Default)]
pub struct Timing {
    pub ticks: u64,
    /// Ticks that woke more than a frame late: after such a stall the card takes the frames it
    /// missed back to back (a real card plays on its hardware clock instead).
    pub late_ticks: u64,
    pub max_late_us: u64,
    /// Ticks with nothing queued: the card ran out.
    pub empty: u64,
    /// The fewest frames left queued just after a tick took one (`None`: no tick yet).
    pub min_queue: Option<u32>,
    /// The longest gap between two of the sender's looks at the queue (once per sender loop).
    pub max_sender_gap_us: u64,
    /// Sender gaps longer than two frames (the queue's margin after a top-up to the pre-roll is
    /// four).
    pub sender_gaps_over_2_frames: u64,
    pub empties: Vec<Empty>,
}

/// One time the card ran out.
#[derive(Debug, Clone, Copy)]
pub struct Empty {
    /// What was left in the queue after the tick before.
    pub queue_before: u32,
    /// How late this tick woke.
    pub tick_late_us: u64,
    /// Since the sender last looked at the queue.
    pub since_look_us: u64,
    /// Since the sender last scheduled a frame.
    pub since_schedule_us: u64,
}

/// What the card and the sender share for [`Timing`].
#[derive(Default)]
struct Clocks {
    timing: Timing,
    last_look: Option<Instant>,
    last_schedule: Option<Instant>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The stand-in card's backend. One port at a time.
pub struct StandInBackend {
    /// Where to read the played frames: (x, y) in card pixels.
    points: Vec<(u32, u32)>,
    seen: Arc<Mutex<Option<Vec<[u8; 4]>>>>,
    played: Arc<AtomicU64>,
    clocks: Arc<Mutex<Clocks>>,
}

impl StandInBackend {
    pub fn new(points: Vec<(u32, u32)>) -> Arc<Self> {
        Arc::new(Self {
            points,
            seen: Arc::default(),
            played: Arc::default(),
            clocks: Arc::default(),
        })
    }

    /// How the card and the sender kept time since the last reset.
    pub fn timing(&self) -> Timing {
        lock(&self.clocks).timing.clone()
    }

    /// Starts [`Timing`] over (after the warm-up).
    pub fn reset_timing(&self) {
        let mut c = lock(&self.clocks);
        c.timing = Timing::default();
        c.last_look = None;
    }

    /// The last played frame's BGRA at each point (none played yet: `None`).
    pub fn seen(&self) -> Option<Vec<[u8; 4]>> {
        lock(&self.seen).clone()
    }

    /// Frames the card played (completions).
    pub fn played(&self) -> u64 {
        self.played.load(Ordering::Relaxed)
    }
}

struct Card {
    width: u32,
    height: u32,
    period: Duration,
    frames_max: usize,
    pool: Mutex<Vec<Slot>>,
    queued: Mutex<VecDeque<usize>>,
    stop: AtomicBool,
    completed: OnCompleted,
    points: Vec<(u32, u32)>,
    seen: Arc<Mutex<Option<Vec<[u8; 4]>>>>,
    played: Arc<AtomicU64>,
    clocks: Arc<Mutex<Clocks>>,
}

/// A card frame: its memory, whether the sender holds it, and its schedulings still queued.
struct Slot {
    data: Box<[u8]>,
    held: bool,
    queued: u32,
}

struct StandInPort(Arc<Card>);

impl Port for StandInPort {
    fn info(&self) -> PortInfo {
        PortInfo {
            width: self.0.width,
            height: self.0.height,
            upper_first: true,
        }
    }

    fn acquire(&mut self) -> Result<CardFrame, BackendError> {
        let c = &self.0;
        let row = c.width as usize * 4;
        let mut pool = lock(&c.pool);
        let i = match pool.iter().position(|f| !f.held && f.queued == 0) {
            Some(i) => i,
            None if pool.len() < c.frames_max => {
                pool.push(Slot {
                    data: vec![0u8; row * c.height as usize].into_boxed_slice(),
                    held: false,
                    queued: 0,
                });
                pool.len() - 1
            }
            None => return Err(BackendError::Busy),
        };
        let f = &mut pool[i];
        f.held = true;
        Ok(CardFrame {
            handle: i,
            data: f.data.as_mut_ptr(),
            len: f.data.len(),
            row_bytes: row,
        })
    }

    fn schedule(&mut self, frame: &CardFrame) -> Result<(), BackendError> {
        let mut pool = lock(&self.0.pool);
        let f = pool.get_mut(frame.handle).ok_or(BackendError::Busy)?;
        f.queued += 1;
        drop(pool);
        lock(&self.0.queued).push_back(frame.handle);
        lock(&self.0.clocks).last_schedule = Some(Instant::now());
        Ok(())
    }

    fn release(&mut self, frame: &CardFrame) {
        if let Some(f) = lock(&self.0.pool).get_mut(frame.handle) {
            f.held = false;
        }
    }

    fn resync(&mut self, _: u32) -> Result<(), BackendError> {
        Ok(())
    }

    fn start(&mut self) -> Result<(), BackendError> {
        let c = self.0.clone();
        std::thread::Builder::new()
            .name("decklink-stand-in".into())
            .spawn(move || {
                let t0 = Instant::now();
                let mut n = 0u32;
                let mut left = 0u32;
                while !c.stop.load(Ordering::SeqCst) {
                    n += 1;
                    let due = t0 + c.period * n;
                    if let Some(d) = due.checked_duration_since(Instant::now()) {
                        std::thread::sleep(d);
                    }
                    let woke = Instant::now();
                    let late = woke.saturating_duration_since(due);
                    let mut q = lock(&c.queued);
                    let popped = q.pop_front();
                    let now_left = q.len() as u32;
                    drop(q);
                    {
                        let mut k = lock(&c.clocks);
                        let since = |t: Option<Instant>| {
                            t.map_or(0, |t| woke.saturating_duration_since(t).as_micros() as u64)
                        };
                        let (look, sched) = (since(k.last_look), since(k.last_schedule));
                        let t = &mut k.timing;
                        t.ticks += 1;
                        t.min_queue = Some(t.min_queue.map_or(now_left, |m| m.min(now_left)));
                        let late_us = late.as_micros() as u64;
                        t.max_late_us = t.max_late_us.max(late_us);
                        if late > c.period {
                            t.late_ticks += 1;
                        }
                        if popped.is_none() {
                            t.empty += 1;
                            if t.empties.len() < EMPTIES_KEPT {
                                t.empties.push(Empty {
                                    queue_before: left,
                                    tick_late_us: late_us,
                                    since_look_us: look,
                                    since_schedule_us: sched,
                                });
                            }
                        }
                    }
                    left = now_left;
                    let Some(h) = popped else {
                        continue;
                    };
                    let mut pool = lock(&c.pool);
                    if let Some(f) = pool.get_mut(h) {
                        f.queued = f.queued.saturating_sub(1);
                        let w = c.width as usize;
                        let px: Vec<[u8; 4]> = c
                            .points
                            .iter()
                            .map(|&(x, y)| {
                                let o = (y as usize * w + x as usize) * 4;
                                f.data
                                    .get(o..o + 4)
                                    .map_or([0; 4], |p| [p[0], p[1], p[2], p[3]])
                            })
                            .collect();
                        *lock(&c.seen) = Some(px);
                    }
                    drop(pool);
                    c.played.fetch_add(1, Ordering::Relaxed);
                    (c.completed)(Completion::Completed);
                }
            })
            .map_err(|e| BackendError::Failed(e.to_string()))?;
        Ok(())
    }

    fn buffered(&self) -> Result<u32, BackendError> {
        let now = Instant::now();
        let mut k = lock(&self.0.clocks);
        if let Some(prev) = k.last_look.replace(now) {
            let gap = now.saturating_duration_since(prev);
            k.timing.max_sender_gap_us = k.timing.max_sender_gap_us.max(gap.as_micros() as u64);
            if gap > self.0.period * 2 {
                k.timing.sender_gaps_over_2_frames += 1;
            }
        }
        drop(k);
        Ok(lock(&self.0.queued).len() as u32)
    }

    fn reference(&self) -> DeckLinkReference {
        DeckLinkReference::None
    }
}

impl Drop for StandInPort {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::SeqCst);
    }
}

struct NoWatch;
impl Watch for NoWatch {}

impl Backend for StandInBackend {
    fn api_version(&self) -> Result<String, BackendError> {
        Ok("stand-in".into())
    }

    fn devices(&self) -> Result<Vec<DeckLinkDevice>, BackendError> {
        Ok(Vec::new())
    }

    fn open(
        &self,
        _: &str,
        config: &PortConfig,
        completed: OnCompleted,
    ) -> Result<Box<dyn Port>, BackendError> {
        let (width, height) = config.mode.size();
        Ok(Box::new(StandInPort(Arc::new(Card {
            width,
            height,
            period: Duration::from_secs_f64(1.0 / config.mode.frame_rate().fps()),
            frames_max: config.frames_max as usize,
            pool: Mutex::new(Vec::new()),
            queued: Mutex::new(VecDeque::new()),
            stop: AtomicBool::new(false),
            completed,
            points: self.points.clone(),
            seen: self.seen.clone(),
            played: self.played.clone(),
            clocks: self.clocks.clone(),
        }))))
    }

    fn watch(&self, _: OnChanged) -> Result<Box<dyn Watch>, BackendError> {
        Ok(Box::new(NoWatch))
    }
}

/// A picture source without a page or a capture (the probe's control): on the card's clock, as a
/// capture source, it converts `picture` (premultiplied BGRA at the mode's size) straight into the
/// lent card frame, a new picture on `new.0` of every `new.1` ticks (`(1, 1)`: every tick).
/// [`Self::start_until`] stops after a number of pictures, like a page that stops drawing (an odd
/// number at 1080i: right after a frame's first field).
pub struct GeneratedSource {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl GeneratedSource {
    pub fn start(
        outlet: Arc<Outlet>,
        mode: DeckLinkMode,
        ticks: Arc<CardTicks>,
        picture: Arc<Vec<u8>>,
        alpha: AlphaMode,
        new: (u32, u32),
    ) -> Result<Self, String> {
        Self::start_until(outlet, mode, ticks, picture, alpha, new, None)
    }

    /// [`Self::start`], handing over no more pictures after `last` of them.
    pub fn start_until(
        outlet: Arc<Outlet>,
        mode: DeckLinkMode,
        ticks: Arc<CardTicks>,
        picture: Arc<Vec<u8>>,
        alpha: AlphaMode,
        new: (u32, u32),
        last: Option<u64>,
    ) -> Result<Self, String> {
        let (w, h) = mode.size();
        let (w, h) = (w as usize, h as usize);
        if picture.len() < w * h * 4 || new.1 == 0 {
            return Err("the picture doesn't fit the mode".into());
        }
        let mut clock = SourceClock::new(
            mode.capture_rate(),
            Pacing::Card {
                ticks,
                per_frame: mode.captures_per_frame(),
            },
        )?;
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let thread = std::thread::Builder::new()
            .name("decklink-generated".into())
            .spawn(move || {
                let Some(lender) = outlet.lender.as_ref() else {
                    return;
                };
                let mut given = 0u64;
                while !s.load(Ordering::Relaxed) {
                    let tick = clock.wait();
                    if last.is_some_and(|n| given >= n)
                        || tick.index.rem_euclid(i64::from(new.1)) >= i64::from(new.0)
                    {
                        continue;
                    }
                    let Some(mut lent) = lender.take_empty() else {
                        continue;
                    };
                    let ok = bgra_into(&picture, w * 4, w, h, alpha, &mut lent);
                    lender.give(lent, ok);
                    given += 1;
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for GeneratedSource {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.join().ok();
        }
    }
}
