//! DeckLink: Preferences' info, and the sender against the mock card with the test as its frame
//! source (filling the card frames the sender lends): pre-roll, buffer control, repeats by
//! rescheduling, underruns, fields filled in place, counters, reference, failures.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::mock::{device, MockBackend};
use super::*;
use crate::core::frame_out::Lender;
use crate::frames::Outlet;

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let t = Instant::now();
    while !ok() {
        assert!(t.elapsed() < Duration::from_secs(5), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

struct Run {
    backend: Arc<MockBackend>,
    outlet: Arc<Outlet>,
    stats: Arc<SenderStats>,
    sender: Option<DeckLinkSender>,
    notified: Arc<AtomicUsize>,
    failed: Arc<AtomicUsize>,
}

fn start(mode: DeckLinkMode, keying: DeckLinkKeying) -> Result<Run, BackendError> {
    let backend = MockBackend::new(vec![device("card-1", "DeckLink Duo 2 (1)")]);
    start_on(backend, mode, keying)
}

fn start_on(
    backend: Arc<MockBackend>,
    mode: DeckLinkMode,
    keying: DeckLinkKeying,
) -> Result<Run, BackendError> {
    let outlet = Arc::new(Outlet::direct());
    let stats = Arc::new(SenderStats::default());
    let notified = Arc::new(AtomicUsize::new(0));
    let failed = Arc::new(AtomicUsize::new(0));
    let (n, f) = (notified.clone(), failed.clone());
    let sender = DeckLinkSender::start(
        backend.clone(),
        "card-1".into(),
        SenderConfig::new(mode, keying, 200),
        outlet.clone(),
        stats.clone(),
        Arc::new(move || {
            n.fetch_add(1, Ordering::SeqCst);
        }),
        Arc::new(move || {
            f.fetch_add(1, Ordering::SeqCst);
        }),
    )?;
    Ok(Run {
        backend,
        outlet,
        stats,
        sender: Some(sender),
        notified,
        failed,
    })
}

impl Run {
    fn card(&self) -> Arc<mock::MockCard> {
        self.backend.card("card-1").unwrap()
    }

    fn lender(&self) -> &Lender {
        self.outlet.lender.as_ref().unwrap()
    }

    /// As the frame source: fills the lent card frame's rows with `tag`, if one is lent within
    /// `within`, and waits until the sender took it.
    fn try_feed(&self, tag: u8, within: Duration) -> bool {
        let t = Instant::now();
        let mut l = loop {
            if let Some(l) = self.lender().take_empty() {
                break l;
            }
            if t.elapsed() >= within {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        let (row, h) = (l.stride, l.height);
        assert!(l.fill(&vec![tag; row * h], row, row, h));
        self.lender().give(l, true);
        until("the sender takes the picture", || {
            !self.lender().has_filled()
        });
        true
    }

    fn feed(&self, tag: u8) {
        assert!(
            self.try_feed(tag, Duration::from_secs(5)),
            "no card frame lent"
        );
    }
}

#[test]
fn info_lists_devices_or_says_desktop_video_is_missing() {
    let backend = MockBackend::new(vec![device("a", "DeckLink Mini Monitor 4K")]);
    let i = info(&*backend, Some("NO"), true);
    assert!(i.offered);
    assert!(i.installed);
    assert_eq!(i.api_version.as_deref(), Some("12.0.0"));
    assert_eq!(i.devices.len(), 1);
    assert_eq!(i.default_mode, DeckLinkMode::Hd1080i50);
    assert_eq!(i.available, AVAILABLE);
    assert_eq!(i.download_url, DOWNLOAD_URL);
    backend.installed.store(false, Ordering::SeqCst);
    let i = info(&*backend, Some("US"), true);
    assert!(!i.installed);
    assert!(i.devices.is_empty());
    assert_eq!(i.default_mode, DeckLinkMode::Hd1080i5994);
    // Without the shim: not installed, never a crash.
    assert!(!info(&Absent, None, true).installed);
}

#[test]
fn stable_builds_offer_no_decklink_and_never_ask_desktop_video() {
    let backend = MockBackend::new(vec![device("a", "DeckLink Mini Monitor 4K")]);
    let i = info(&*backend, Some("NO"), false);
    assert!(!i.offered && !i.available && !i.installed);
    assert!(i.devices.is_empty() && i.api_version.is_none() && i.message.is_none());
}

#[test]
fn opening_checks_the_device_mode_and_keyer() {
    let mut d = device("card-1", "DeckLink Mini Monitor");
    d.internal_keying = false;
    d.key_modes = vec![DeckLinkMode::Hd1080i50];
    d.modes.retain(|m| m.size().1 <= 1080);
    let backend = MockBackend::new(vec![d]);
    let e = |r: Result<Run, BackendError>| r.err().unwrap();
    assert!(matches!(
        e(start_on(
            backend.clone(),
            DeckLinkMode::Uhd2160p50,
            DeckLinkKeying::None
        )),
        BackendError::Unsupported(_)
    ));
    assert!(matches!(
        e(start_on(
            backend.clone(),
            DeckLinkMode::Hd1080i50,
            DeckLinkKeying::Internal
        )),
        BackendError::Unsupported(_)
    ));
    assert!(matches!(
        e(start_on(
            backend.clone(),
            DeckLinkMode::Hd720p50,
            DeckLinkKeying::External
        )),
        BackendError::Unsupported(_)
    ));
    let ok = start_on(
        backend.clone(),
        DeckLinkMode::Hd1080i50,
        DeckLinkKeying::External,
    )
    .unwrap();
    let card = ok.card();
    assert_eq!(card.config.keying, DeckLinkKeying::External);
    assert_eq!(card.config.key_level, 200);
    assert_eq!(card.config.frames_max, PREROLL + 4);
    drop(ok);
    assert!(
        card.closed.load(Ordering::SeqCst),
        "dropping the sender closes the card"
    );

    backend.installed.store(false, Ordering::SeqCst);
    assert_eq!(
        e(start_on(
            backend,
            DeckLinkMode::Hd1080i50,
            DeckLinkKeying::None
        )),
        BackendError::Missing
    );
}

#[test]
fn the_preroll_is_queued_before_playback_starts() {
    let r = start(DeckLinkMode::Hd720p50, DeckLinkKeying::None).unwrap();
    let card = r.card();
    for i in 1..=PREROLL as u8 {
        r.feed(i);
    }
    until("started", || card.started.load(Ordering::SeqCst));
    assert!(r.stats.running.load(Ordering::SeqCst));
    assert!(r.notified.load(Ordering::SeqCst) >= 1);
    // In order (a slow test machine may add repeats of a picture in between).
    let tags: Vec<u8> = card.frames().iter().map(|f| f[0]).collect();
    assert_eq!(tags[0], 1);
    assert!(tags.windows(2).all(|w| w[0] <= w[1]), "{tags:?}");
    assert!(tags.contains(&(PREROLL as u8)));
}

#[test]
fn a_still_page_fills_the_preroll_with_its_picture() {
    let r = start(DeckLinkMode::Hd720p50, DeckLinkKeying::None).unwrap();
    let card = r.card();
    r.feed(5);
    until("started", || card.started.load(Ordering::SeqCst));
    let tags: Vec<u8> = card.frames().iter().map(|f| f[0]).collect();
    assert_eq!(tags, vec![5; PREROLL as usize]);
    assert_eq!(
        card.made(),
        2,
        "one frame played again, one lent for the next picture"
    );
}

#[test]
fn a_full_card_queue_skips_frames_and_a_low_one_repeats() {
    let r = start(DeckLinkMode::Hd720p50, DeckLinkKeying::None).unwrap();
    let card = r.card();
    for i in 0..8 {
        r.feed(i);
    }
    until("started", || card.started.load(Ordering::SeqCst));
    // Nothing completes: the queue stops at pre-roll + 3, the next picture is skipped, and with
    // every card frame queued or held nothing more is lent.
    assert!(r.stats.skipped.load(Ordering::SeqCst) > 0);
    assert!(
        card.buffered() <= (PREROLL + 3) as usize,
        "{}",
        card.buffered()
    );
    assert!(
        !r.try_feed(30, Duration::from_millis(100)),
        "no frame free to lend"
    );
    assert_eq!(card.made(), (PREROLL + 4) as usize);

    // The card plays all but one: the sender tops the queue up with the last picture (the
    // skipped one), rescheduling it without a copy.
    let made = card.made();
    let n = card.buffered();
    card.complete(n - 1, Completion::Completed);
    until("topped up", || card.buffered() >= 2);
    assert!(r.stats.repeated.load(Ordering::SeqCst) > 0);
    assert_eq!(*card.frames().last().unwrap().first().unwrap(), 7);
    assert_eq!(card.made(), made, "repeats make no frame");
    // Frames played are lent again.
    r.feed(31);
}

#[test]
fn a_silent_source_repeats_the_last_frame_and_an_underrun_resyncs() {
    let r = start(DeckLinkMode::Hd720p50, DeckLinkKeying::None).unwrap();
    let card = r.card();
    for i in 1..=PREROLL as u8 {
        r.feed(i);
    }
    until("started", || card.started.load(Ordering::SeqCst));
    let before = card.scheduled.load(Ordering::SeqCst);
    // No new pictures: the last one is scheduled again, up to the pre-roll.
    card.complete(2, Completion::Completed);
    until("repeats", || card.scheduled.load(Ordering::SeqCst) > before);
    assert_eq!(
        *card.frames().last().unwrap().first().unwrap(),
        PREROLL as u8
    );
    until("back at the pre-roll", || {
        card.buffered() >= PREROLL as usize
    });
    // The card plays everything: an underrun moves the schedule on.
    // (Repeated: the sender may refill between the card emptying and its next look.)
    until("resynced", || {
        card.complete(64, Completion::Completed);
        std::thread::sleep(Duration::from_millis(5));
        card.resyncs.load(Ordering::SeqCst) > 0
    });
    assert!(r.stats.underruns.load(Ordering::SeqCst) > 0);
    assert!(card.made() <= (PREROLL + 4) as usize);
}

#[test]
fn completions_count_late_and_dropped_frames_and_tick_the_card_clock() {
    let r = start(DeckLinkMode::Hd720p50, DeckLinkKeying::None).unwrap();
    let card = r.card();
    for i in 0..PREROLL as u8 {
        r.feed(i);
    }
    until("started", || card.started.load(Ordering::SeqCst));
    let ticks = r.stats.card.count();
    card.complete(1, Completion::Late);
    card.complete(2, Completion::Dropped);
    card.complete(1, Completion::Flushed);
    assert_eq!(r.stats.card.count(), ticks + 3, "flushed frames don't tick");
    let live = r.stats.live();
    assert_eq!((live.late, live.dropped), (1, 2));
    assert!(live.running);
    // The reference is read once a second and announced on change.
    *card.reference.lock().unwrap() = DeckLinkReference::Locked;
    until("reference", || {
        r.stats.live().reference == DeckLinkReference::Locked
    });
    // Keep the card fed so it doesn't count as stopped.
    card.complete(1, Completion::Completed);
}

#[test]
fn interlaced_modes_fill_each_field_from_its_own_capture() {
    let r = start(DeckLinkMode::Hd1080i50, DeckLinkKeying::None).unwrap();
    let card = r.card();
    for i in 0..(PREROLL as u8 * 2) {
        r.feed(10 + i);
    }
    until("started", || card.started.load(Ordering::SeqCst));
    let frames = card.frames();
    assert_eq!(
        frames.len(),
        PREROLL as usize,
        "two captures per card frame"
    );
    for (k, rows) in frames.iter().enumerate() {
        let (a, b) = (10 + 2 * k as u8, 11 + 2 * k as u8);
        assert_eq!(rows.len(), 1080);
        assert!(
            rows.iter().step_by(2).all(|v| *v == a),
            "frame {k} upper field"
        );
        assert!(
            rows.iter().skip(1).step_by(2).all(|v| *v == b),
            "frame {k} lower field"
        );
    }
}

#[test]
fn field_rows_put_the_earlier_capture_in_the_field_shown_first() {
    assert_eq!(field_rows(false, true), (Rows::ALL, Rows::ALL));
    assert_eq!(field_rows(true, true), (Rows::field(0), Rows::field(1)));
    assert_eq!(field_rows(true, false), (Rows::field(1), Rows::field(0)));
}

#[test]
fn a_sender_without_a_direct_outlet_refuses_to_start() {
    let backend = MockBackend::new(vec![device("card-1", "DeckLink Duo 2 (1)")]);
    let r = DeckLinkSender::start(
        backend.clone(),
        "card-1".into(),
        SenderConfig::new(DeckLinkMode::Hd720p50, DeckLinkKeying::None, 255),
        Arc::new(Outlet::default()),
        Arc::new(SenderStats::default()),
        Arc::new(|| {}),
        Arc::new(|| {}),
    );
    assert!(matches!(r.err(), Some(BackendError::Failed(_))));
    assert!(
        backend.card("card-1").is_none(),
        "the card was never opened"
    );
}

#[test]
fn a_card_that_refuses_frames_ends_the_output_and_says_so() {
    let r = start(DeckLinkMode::Hd720p50, DeckLinkKeying::None).unwrap();
    let card = r.card();
    for i in 0..PREROLL as u8 {
        r.feed(i);
    }
    until("started", || card.started.load(Ordering::SeqCst));
    r.backend.unplug("card-1");
    // New pictures and repeats both fail until the sender gives up.
    let t = Instant::now();
    while r.failed.load(Ordering::SeqCst) == 0 {
        assert!(t.elapsed() < Duration::from_secs(10), "never failed");
        r.try_feed(7, Duration::from_millis(1));
    }
    until("stopped", || !r.stats.running.load(Ordering::SeqCst));
    until("closed", || card.closed.load(Ordering::SeqCst));
    assert!(r.lender().is_closed(), "the source fills nothing more");
}

#[test]
fn a_card_that_stops_calling_back_ends_the_output() {
    let r = start(DeckLinkMode::Hd720p50, DeckLinkKeying::None).unwrap();
    let card = r.card();
    for i in 0..PREROLL as u8 {
        r.feed(i);
    }
    until("started", || card.started.load(Ordering::SeqCst));
    // No completions at all for 2 s.
    let t = Instant::now();
    while r.failed.load(Ordering::SeqCst) == 0 {
        assert!(t.elapsed() < Duration::from_secs(6), "never failed");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(t.elapsed() >= Duration::from_millis(1500));
}

#[test]
fn dropping_the_sender_stops_the_thread_and_closes_the_card() {
    let mut r = start(DeckLinkMode::Hd720p50, DeckLinkKeying::None).unwrap();
    let card = r.card();
    r.sender.take();
    assert!(card.closed.load(Ordering::SeqCst));
    assert!(!r.stats.running.load(Ordering::SeqCst));
    assert_eq!(r.failed.load(Ordering::SeqCst), 0, "a stop isn't a failure");
}

/// The real shim on a machine without Desktop Video (CI, this PC): "not installed", no crash; with
/// it, a version and a device list.
#[cfg(kinetra_decklink)]
#[test]
fn the_shim_answers_with_or_without_desktop_video() {
    let n = native::Native;
    match n.api_version() {
        Ok(v) => {
            assert!(v.split('.').count() == 3, "{v}");
            n.devices().unwrap();
        }
        Err(e) => {
            assert_eq!(e, BackendError::Missing);
            assert_eq!(n.devices().unwrap_err(), BackendError::Missing);
            let done: OnCompleted = Arc::new(|_| {});
            let cfg = PortConfig {
                mode: DeckLinkMode::Hd1080i50,
                keying: DeckLinkKeying::None,
                key_level: 255,
                frames_max: 8,
            };
            assert_eq!(n.open("p1", &cfg, done).err(), Some(BackendError::Missing));
            assert_eq!(n.watch(Arc::new(|| {})).err(), Some(BackendError::Missing));
        }
    }
}
