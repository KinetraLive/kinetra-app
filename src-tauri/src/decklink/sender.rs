//! One DeckLink output's player: a thread that opens the card's output, lends card frames to its
//! frame source (a direct [`Outlet`]: each new picture is read back from the GPU straight into a
//! card frame, one copy) and schedules them on the card (scheduled playback).
//!
//! - **Pre-roll:** the first [`PREROLL`] frames are queued before playback starts.
//! - **Pacing:** the card's frame-completed callbacks tick [`SenderStats::card`], which paces
//!   the frame source (`frames::clock::Pacing::Card`), so captures follow the card's own
//!   (maybe genlocked) clock. The source fills a lent frame only when the page drew something new.
//! - **Never stall:** the sender looks at the card's queue at least every one and a half card
//!   frames ([`wait_for`]), new picture or not, and tops it up with the last complete picture
//!   (the same card frame, no copy): to the pre-roll after a new picture or after waiting in
//!   vain, to one below it after a first field ([`top_up_to`]). A new picture is skipped above
//!   `PREROLL + 2`; empty (an underrun) → the schedule moves past the card's position.
//! - **Interlaced:** two captures (field rate) go into one card frame, each into its field's
//!   rows, the earlier one in the field shown first ([`super::field_rows`]).
//! - **Counters:** late and dropped frames as the card reports them; the reference status read
//!   once a second. Changes are announced with `notify` at most once a second.
//! - **Failure:** the card refusing frames or stopping its callbacks for 2 s ends the thread and
//!   calls `failed` (the host restarts the output; a missing device then says so).

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{
    field_rows, Backend, BackendError, CardFrame, Completion, OnChanged, PortConfig, PortInfo,
};
use crate::core::frame_out::{CardTicks, Lent};
use crate::core::model::{DeckLinkKeying, DeckLinkLive, DeckLinkMode, DeckLinkReference};
use crate::frames::Outlet;

/// Frames queued before playback starts.
pub const PREROLL: u32 = crate::core::decklink::PREROLL_FRAMES;
/// How long opening the card may take.
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// No callback for this long while playing: the card stopped.
const SILENT_FAIL: Duration = Duration::from_secs(2);
/// Scheduling failures in a row that end the output.
const SCHEDULE_FAILS_MAX: u32 = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SenderConfig {
    pub mode: DeckLinkMode,
    pub keying: DeckLinkKeying,
    pub key_level: u8,
    pub preroll: u32,
}

impl SenderConfig {
    pub fn new(mode: DeckLinkMode, keying: DeckLinkKeying, key_level: u8) -> Self {
        Self {
            mode,
            keying,
            key_level,
            preroll: PREROLL,
        }
    }
}

/// What one output does (shared with the host's `live`, which never waits).
#[derive(Default)]
pub struct SenderStats {
    /// The card's frame clock (one tick per completed frame).
    pub card: Arc<CardTicks>,
    pub running: AtomicBool,
    pub late: AtomicU64,
    pub dropped: AtomicU64,
    /// [`DeckLinkReference`] as 0 none, 1 locked, 2 not locked.
    reference: AtomicU8,
    /// Frames scheduled (repeats included).
    pub scheduled: AtomicU64,
    /// Source frames skipped because the card's queue was full.
    pub skipped: AtomicU64,
    /// The last frame scheduled again (no new one in time, or the queue ran low).
    pub repeated: AtomicU64,
    /// Underruns (the queue ran empty and the schedule moved on).
    pub underruns: AtomicU64,
}

impl SenderStats {
    pub fn live(&self) -> DeckLinkLive {
        DeckLinkLive {
            running: self.running.load(Ordering::Relaxed),
            reference: match self.reference.load(Ordering::Relaxed) {
                1 => DeckLinkReference::Locked,
                2 => DeckLinkReference::NotLocked,
                _ => DeckLinkReference::None,
            },
            late: self.late.load(Ordering::Relaxed),
            dropped: self.dropped.load(Ordering::Relaxed),
            letterboxed: false,
        }
    }

    fn set_reference(&self, r: DeckLinkReference) {
        let v = match r {
            DeckLinkReference::None => 0,
            DeckLinkReference::Locked => 1,
            DeckLinkReference::NotLocked => 2,
        };
        self.reference.store(v, Ordering::Relaxed);
    }
}

pub struct DeckLinkSender {
    pub stats: Arc<SenderStats>,
    pub info: PortInfo,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DeckLinkSender {
    /// Opens `device` on a new thread and plays what `outlet` hands out. Returns once the card's
    /// output is on (or failed to come on). `notify`: the live state changed (≤ 1/s); `failed`:
    /// the output stopped by itself (logged with the reason).
    pub fn start(
        backend: Arc<dyn Backend>,
        device: String,
        config: SenderConfig,
        outlet: Arc<Outlet>,
        stats: Arc<SenderStats>,
        notify: OnChanged,
        failed: OnChanged,
    ) -> Result<Self, BackendError> {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let thread = {
            let (stats, stop) = (stats.clone(), stop.clone());
            std::thread::Builder::new()
                .name("decklink".into())
                .spawn(move || {
                    let _boost = boost();
                    let player = Player {
                        backend,
                        device,
                        config,
                        outlet,
                        stats,
                        stop,
                        notify,
                        failed,
                    };
                    player.run(tx);
                })
                .map_err(|e| BackendError::Failed(e.to_string()))?
        };
        let info = match rx.recv_timeout(OPEN_TIMEOUT) {
            Ok(Ok(info)) => info,
            Ok(Err(e)) => {
                thread.join().ok();
                return Err(e);
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                return Err(BackendError::Failed(
                    "The DeckLink device didn't answer".into(),
                ));
            }
        };
        Ok(Self {
            stats,
            info,
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for DeckLinkSender {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.join().ok();
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn boost() -> Option<crate::frames::clock::Boost> {
    Some(crate::frames::clock::boost_thread())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn boost() -> Option<()> {
    None
}

/// What one pass of the sender's loop got from the frame source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pass {
    /// A complete new picture (progressive, or a 1080i frame's second field).
    Picture,
    /// A 1080i frame's first field: the frame isn't complete yet.
    FirstField,
    /// Nothing new within [`wait_for`].
    Waited,
}

/// How long the sender waits for a new picture before it looks at the card's queue anyway: one
/// card frame plus half a frame of grace. A page that keeps up hands over its picture a few ms
/// after each card tick; waiting exactly one frame would race that picture, and a repeat added
/// in the race, followed by the picture, would add a frame of delay.
pub(super) fn wait_for(frame_us: u64) -> Duration {
    Duration::from_micros(frame_us + frame_us / 2)
}

/// The queue length a pass tops up to with the last complete picture. After a first field it
/// stays one below the pre-roll: the second field is on its way, and a repeat now would push it
/// a frame later.
pub(super) fn top_up_to(pass: Pass, preroll: u32) -> u32 {
    match pass {
        Pass::Picture | Pass::Waited => preroll,
        Pass::FirstField => preroll.saturating_sub(1).max(1),
    }
}

struct Player {
    backend: Arc<dyn Backend>,
    device: String,
    config: SenderConfig,
    outlet: Arc<Outlet>,
    stats: Arc<SenderStats>,
    stop: Arc<AtomicBool>,
    notify: OnChanged,
    failed: OnChanged,
}

impl Player {
    fn run(self, opened: mpsc::Sender<Result<PortInfo, BackendError>>) {
        let Some(lender) = self.outlet.lender.as_ref() else {
            opened
                .send(Err(BackendError::Failed(
                    "The DeckLink output needs a direct outlet".into(),
                )))
                .ok();
            return;
        };
        let stats = self.stats.clone();
        let completed: super::OnCompleted = Arc::new(move |c| {
            match c {
                Completion::Late => {
                    stats.late.fetch_add(1, Ordering::Relaxed);
                }
                Completion::Dropped => {
                    stats.dropped.fetch_add(1, Ordering::Relaxed);
                }
                Completion::Completed | Completion::Flushed => {}
            }
            if c != Completion::Flushed {
                stats.card.tick();
            }
        });
        let preroll = self.config.preroll.max(1);
        let port_config = PortConfig {
            mode: self.config.mode,
            keying: self.config.keying,
            key_level: self.config.key_level,
            // The queue's ceiling (pre-roll + 3 distinct frames at most) and the one lent.
            frames_max: preroll + 4,
        };
        let mut port = match self.backend.open(&self.device, &port_config, completed) {
            Ok(p) => p,
            Err(e) => {
                opened.send(Err(e)).ok();
                return;
            }
        };
        let info = port.info();
        opened.send(Ok(info)).ok();
        tracing::info!(
            "DeckLink {}: {} {}×{}, keying {:?}",
            self.device,
            self.config.mode.label(),
            info.width,
            info.height,
            self.config.keying
        );

        let (first_rows, second_rows) = field_rows(self.config.mode.interlaced(), info.upper_first);
        let interlaced = self.config.mode.interlaced();
        let frame_us = (self.config.mode.frame_rate().period_ns() / 1000).max(1) as u64;
        let wait = wait_for(frame_us);
        // Card frames lent to the source (≤ 1) and the last complete picture (held for repeats).
        let mut lent: Vec<CardFrame> = Vec::new();
        let mut last: Option<CardFrame> = None;
        let mut started = false;
        let mut queued = 0u32;
        let mut fails = 0u32;
        let mut sent = self.stats.live();
        let mut next_check = Instant::now();
        let mut card_seen = (self.stats.card.count(), Instant::now());
        let failure: Option<String> = loop {
            if self.stop.load(Ordering::Relaxed) {
                break None;
            }
            // A card frame for the source's next picture.
            if lender.needs() {
                match port.acquire() {
                    Ok(f) => {
                        // SAFETY: the frame stays allocated until the port closes, which waits for
                        // the lender to close; the sender doesn't touch it while it's lent.
                        let l = unsafe {
                            Lent::new(
                                f.data,
                                f.len,
                                f.row_bytes,
                                info.height as usize,
                                first_rows,
                                f.handle,
                            )
                        };
                        if lender.lend(l).is_ok() {
                            lent.push(f);
                        } else {
                            port.release(&f);
                        }
                    }
                    Err(BackendError::Busy) => {}
                    Err(e) => {
                        fails += 1;
                        if fails == 1 {
                            tracing::warn!("DeckLink {}: {e}", self.device);
                        }
                    }
                }
            }
            let mut pass = Pass::Waited;
            let picture = match lender.take_filled(wait) {
                Some(l) => {
                    let Some(i) = lent.iter().position(|f| f.handle == l.tag) else {
                        continue;
                    };
                    let f = lent.swap_remove(i);
                    if interlaced && l.rows == first_rows {
                        // The first field is in: the second goes into the same frame. The half
                        // done frame is never scheduled; the queue is still topped up below.
                        if lender.lend(l.with_rows(second_rows)).is_ok() {
                            lent.push(f);
                        } else {
                            port.release(&f);
                        }
                        pass = Pass::FirstField;
                        None
                    } else {
                        pass = Pass::Picture;
                        Some(f)
                    }
                }
                None if lender.is_closed() => break None,
                None => None,
            };
            let buffered = if started {
                let b = port.buffered().unwrap_or(preroll);
                if b == 0 {
                    // The card ran out: the schedule moves past where it plays now.
                    self.stats.underruns.fetch_add(1, Ordering::Relaxed);
                    tracing::warn!("DeckLink {}: the card ran out of frames", self.device);
                    port.resync(preroll).ok();
                }
                b
            } else {
                0
            };
            match picture {
                Some(p) => {
                    // A new picture keeps the queue under pre-roll + 3 (else it's skipped).
                    if !started || buffered <= preroll + 2 {
                        if self.schedule(&mut *port, &p, &mut fails) && !started {
                            queued += 1;
                        }
                    } else {
                        self.stats.skipped.fetch_add(1, Ordering::Relaxed);
                    }
                    // It's the picture to repeat from now on.
                    if let Some(old) = last.replace(p) {
                        port.release(&old);
                    }
                }
                None if !started && pass == Pass::Waited => {
                    // Before playback: the pre-roll of a page that shows something still (never
                    // between the two fields of a 1080i frame).
                    if let Some(p) = last {
                        while queued < preroll && self.schedule(&mut *port, &p, &mut fails) {
                            self.stats.repeated.fetch_add(1, Ordering::Relaxed);
                            queued += 1;
                        }
                    }
                }
                None => {}
            }
            if !started && queued >= preroll {
                if let Err(e) = port.start() {
                    break Some(e.to_string());
                }
                started = true;
                self.stats.running.store(true, Ordering::Relaxed);
                card_seen = (self.stats.card.count(), Instant::now());
                (self.notify)();
            }
            if started {
                // The last complete picture again, so a page slower than the card (or one that
                // stopped drawing) never drains it. Never a half done 1080i frame.
                let buffered = port.buffered().unwrap_or(preroll);
                if let Some(p) = last {
                    for _ in buffered..top_up_to(pass, preroll) {
                        if self.schedule(&mut *port, &p, &mut fails) {
                            self.stats.repeated.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            }
            if fails >= SCHEDULE_FAILS_MAX {
                break Some("The DeckLink card stopped taking frames".into());
            }
            let now = Instant::now();
            if started {
                let count = self.stats.card.count();
                if count != card_seen.0 {
                    card_seen = (count, now);
                } else if now.duration_since(card_seen.1) >= SILENT_FAIL {
                    break Some("The DeckLink output stopped playing".into());
                }
            }
            if now >= next_check {
                next_check = now + Duration::from_secs(1);
                self.stats.set_reference(port.reference());
                let live = self.stats.live();
                if live != sent {
                    sent = live;
                    (self.notify)();
                }
            }
        };
        self.stats.running.store(false, Ordering::Relaxed);
        // The source writes into nothing after this, so the card frames can go with the port.
        lender.close();
        drop(port);
        if let Some(reason) = failure {
            tracing::error!("DeckLink {}: {reason}", self.device);
            (self.failed)();
        }
        (self.notify)();
    }

    /// Schedules one card frame; counts failures in a row (a busy card isn't one).
    fn schedule(&self, port: &mut dyn super::Port, f: &CardFrame, fails: &mut u32) -> bool {
        match port.schedule(f) {
            Ok(()) => {
                *fails = 0;
                self.stats.scheduled.fetch_add(1, Ordering::Relaxed);
                true
            }
            Err(BackendError::Busy) => {
                self.stats.skipped.fetch_add(1, Ordering::Relaxed);
                false
            }
            Err(e) => {
                *fails += 1;
                if *fails == 1 {
                    tracing::warn!("DeckLink {}: {e}", self.device);
                }
                false
            }
        }
    }
}
