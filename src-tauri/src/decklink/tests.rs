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
    assert_eq!(i.available, available());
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

/// A page drawing at half the card's rate: a new picture every second frame played. Right after
/// each new picture the sender tops the card's queue up to the pre-roll with repeats, so the card
/// never runs out while the sender waits for the next one (up to two frames: 80 ms at 1080p25).
/// The queue used to be topped up to 2 only: the rest came after that wait, and the card ran dry.
#[test]
fn a_page_slower_than_the_card_never_drains_it() {
    let r = start(DeckLinkMode::Hd1080p25, DeckLinkKeying::None).unwrap();
    let card = r.card();
    for i in 1..=PREROLL as u8 {
        r.feed(i);
    }
    until("started", || card.started.load(Ordering::SeqCst));
    let mut slowest = Duration::ZERO;
    for i in 0..8u8 {
        card.complete(2, Completion::Completed);
        r.feed(20 + i);
        let t = Instant::now();
        until("topped up to the pre-roll", || {
            card.buffered() >= PREROLL as usize
        });
        slowest = slowest.max(t.elapsed());
    }
    // At once, not after the sender's wait for the next picture (80 ms).
    assert!(
        slowest < Duration::from_millis(40),
        "topped up only after {slowest:?}"
    );
    assert_eq!(r.stats.underruns.load(Ordering::SeqCst), 0);
    assert!(r.stats.repeated.load(Ordering::SeqCst) > 0);
    assert!(
        card.made() <= (PREROLL + 4) as usize,
        "repeats make no frame"
    );
}

/// The first byte of the upper and the lower field of a scheduled card frame.
fn fields(rows: &[u8]) -> (u8, u8) {
    (rows[0], rows[1])
}

/// The tags new pictures brought, in the order the card got them (repeats left out): motion
/// must never go back to an older picture.
fn new_tags(frames: &[Vec<u8>], from: u8) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for rows in frames {
        let t = rows[0];
        if t >= from && out.last() != Some(&t) {
            out.push(t);
        }
    }
    out
}

#[test]
fn the_sender_looks_every_frame_and_a_half_and_tops_up_by_pass() {
    use super::sender::{top_up_to, wait_for, Pass};
    assert_eq!(wait_for(20_000), Duration::from_millis(30));
    assert_eq!(wait_for(40_000), Duration::from_millis(60));
    assert_eq!(top_up_to(Pass::Picture, 4), 4);
    assert_eq!(top_up_to(Pass::Waited, 4), 4);
    assert_eq!(top_up_to(Pass::FirstField, 4), 3);
    assert_eq!(top_up_to(Pass::FirstField, 1), 1);
}

#[test]
fn a_page_that_keeps_up_keeps_the_delay_at_the_preroll() {
    // 1080p25: a card frame is 40 ms, the sender waits 60 ms for a picture. Each picture here
    // comes a few ms after the card's tick, as from a page that keeps up.
    let r = start(DeckLinkMode::Hd1080p25, DeckLinkKeying::None).unwrap();
    let card = r.card();
    for i in 1..=PREROLL as u8 {
        r.feed(i);
    }
    until("started", || card.started.load(Ordering::SeqCst));
    let repeated = r.stats.repeated.load(Ordering::SeqCst);
    for t in 30..50u8 {
        assert_eq!(card.complete(1, Completion::Completed), 1);
        r.feed(t);
        until("scheduled", || {
            card.frames().last().map(|f| f[0]) == Some(t)
        });
        assert_eq!(
            card.buffered(),
            PREROLL as usize,
            "picture {t}: the delay stays at the pre-roll"
        );
    }
    assert_eq!(
        r.stats.repeated.load(Ordering::SeqCst),
        repeated,
        "no repeat while the page keeps up"
    );
}

#[test]
fn a_page_that_stops_drawing_keeps_three_frames_queued_and_moves_on_when_it_draws_again() {
    let r = start(DeckLinkMode::Hd720p50, DeckLinkKeying::None).unwrap();
    let card = r.card();
    for i in 1..=PREROLL as u8 {
        r.feed(i);
    }
    until("started", || card.started.load(Ordering::SeqCst));
    // The page stops drawing: the card keeps playing.
    for _ in 0..12 {
        assert_eq!(card.complete(1, Completion::Completed), 1);
        assert!(card.buffered() >= PREROLL as usize - 1, "never below three");
        until("topped up", || card.buffered() >= PREROLL as usize);
    }
    let frames = card.frames();
    assert!(
        frames.iter().rev().take(12).all(|f| f[0] == PREROLL as u8),
        "every repeat is the last picture"
    );
    assert_eq!(r.stats.underruns.load(Ordering::SeqCst), 0);
    // It draws again: every new picture reaches the card, in order.
    for t in 50..56u8 {
        card.complete(1, Completion::Completed);
        r.feed(t);
        until("scheduled", || card.frames().iter().any(|f| f[0] == t));
    }
    assert_eq!(new_tags(&card.frames(), 50), vec![50, 51, 52, 53, 54, 55]);
    assert!(card.buffered() <= PREROLL as usize + 2);
    assert_eq!(r.stats.underruns.load(Ordering::SeqCst), 0);
}

#[test]
fn a_1080i_first_field_without_its_second_repeats_the_last_whole_frame() {
    let r = start(DeckLinkMode::Hd1080i50, DeckLinkKeying::None).unwrap();
    let card = r.card();
    for i in 0..(PREROLL as u8 * 2) {
        r.feed(10 + i);
    }
    until("started", || card.started.load(Ordering::SeqCst));
    let last_whole = fields(card.frames().last().unwrap());
    assert_eq!(last_whole, (16, 17));
    let before = card.scheduled.load(Ordering::SeqCst);
    // The next frame's first field comes; its second doesn't.
    r.feed(40);
    for _ in 0..8 {
        assert_eq!(card.complete(1, Completion::Completed), 1);
        assert!(card.buffered() >= PREROLL as usize - 1, "never below three");
        until("topped up", || card.buffered() >= PREROLL as usize);
    }
    let added = (card.scheduled.load(Ordering::SeqCst) - before) as usize;
    assert!(added >= 8, "the card kept getting frames ({added})");
    let frames = card.frames();
    for rows in frames.iter().rev().take(added) {
        assert_eq!(
            fields(rows),
            last_whole,
            "a repeat is the last whole frame, never the half done one"
        );
        assert!(rows.iter().step_by(2).all(|v| *v == 16));
        assert!(rows.iter().skip(1).step_by(2).all(|v| *v == 17));
    }
    assert_eq!(r.stats.underruns.load(Ordering::SeqCst), 0);
    // The second field comes after all: the frame plays with its fields in order, and so do the
    // next ones.
    r.feed(41);
    until("the frame plays", || {
        card.frames().last().map(|f| fields(f)) == Some((40, 41))
    });
    for (a, b) in [(42u8, 43u8), (44, 45)] {
        card.complete(1, Completion::Completed);
        r.feed(a);
        r.feed(b);
        until("the next frame plays", || {
            card.frames().last().map(|f| fields(f)) == Some((a, b))
        });
    }
    let mut order: Vec<(u8, u8)> = card
        .frames()
        .iter()
        .map(|f| fields(f))
        .filter(|f| f.0 >= 40)
        .collect();
    // (Repeats of a frame while the test feeds the next one are fine.)
    order.dedup();
    assert_eq!(order, vec![(40, 41), (42, 43), (44, 45)]);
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

#[test]
fn decklink_runs_on_windows_and_on_macs_with_apple_silicon_and_macos_14() {
    use crate::ndi::System;
    let mac = |apple_silicon, macos_14| System::Mac {
        apple_silicon,
        macos_14,
    };
    assert_eq!(availability(System::Windows), (true, None));
    assert_eq!(availability(mac(true, true)), (true, None));
    assert_eq!(
        availability(mac(false, true)),
        (false, Some(MAC_NEEDS_APPLE_SILICON))
    );
    assert_eq!(availability(mac(true, false)), (false, Some(MAC_NEEDS_14)));
    // An Intel Mac on an older macOS hears about the chip first, as with NDI.
    assert_eq!(
        availability(mac(false, false)),
        (false, Some(MAC_NEEDS_APPLE_SILICON))
    );
    assert_eq!(
        availability(System::Other),
        (false, Some(crate::core::decklink::DECKLINK_UNAVAILABLE))
    );
    // The same limits as NDI on a Mac (canary builds).
    for system in [
        mac(true, true),
        mac(false, true),
        mac(true, false),
        System::Windows,
    ] {
        assert_eq!(
            availability(system).0,
            crate::ndi::availability(system, true).0,
            "{system:?}"
        );
    }
}

/// The probes' stand-in card plays queued frames on its own clock and reports what it played.
#[test]
fn the_stand_in_card_plays_frames_and_reports_their_pixels() {
    use super::stand_in::StandInBackend;
    let backend = StandInBackend::new(vec![(1, 0), (0, 1)]);
    let completions = Arc::new(AtomicUsize::new(0));
    let c = completions.clone();
    let config = PortConfig {
        mode: DeckLinkMode::Hd720p50,
        keying: DeckLinkKeying::None,
        key_level: 255,
        frames_max: 2,
    };
    let mut port = backend
        .open(
            "stand-in",
            &config,
            Arc::new(move |_| {
                c.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .unwrap();
    let info = port.info();
    assert_eq!((info.width, info.height), (1280, 720));
    let f = port.acquire().unwrap();
    assert_eq!(f.row_bytes, 1280 * 4);
    // SAFETY: the frame is held (acquired) and the card is not playing yet.
    let data = unsafe { std::slice::from_raw_parts_mut(f.data, f.len) };
    data[4..8].copy_from_slice(&[1, 2, 3, 4]);
    data[1280 * 4..1280 * 4 + 4].copy_from_slice(&[5, 6, 7, 8]);
    port.acquire().unwrap();
    assert_eq!(port.acquire().err(), Some(BackendError::Busy), "frames_max");
    port.schedule(&f).unwrap();
    assert_eq!(port.buffered().unwrap(), 1);
    port.start().unwrap();
    let t = Instant::now();
    while backend.played() == 0 && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(backend.played(), 1);
    assert_eq!(completions.load(Ordering::SeqCst), 1);
    assert_eq!(backend.seen(), Some(vec![[1, 2, 3, 4], [5, 6, 7, 8]]));
    assert_eq!(port.buffered().unwrap(), 0);
}

/// The probe's control: a generated picture source feeding the real sender and the stand-in card
/// on its clock, with the card's own timing kept.
#[test]
fn a_generated_source_plays_on_the_stand_in_card_and_it_times_itself() {
    use super::stand_in::{GeneratedSource, StandInBackend};
    use crate::core::frame_out::AlphaMode;
    let mode = DeckLinkMode::Hd720p50;
    let (w, h) = mode.size();
    // Premultiplied: half-transparent red everywhere.
    let picture = Arc::new([0u8, 0, 128, 128].repeat((w * h) as usize));
    let backend = StandInBackend::new(vec![(10, 10), (w - 1, h - 1)]);
    let outlet = Arc::new(Outlet::direct());
    let stats = Arc::new(SenderStats::default());
    let source = GeneratedSource::start(
        outlet.clone(),
        mode,
        stats.card.clone(),
        picture,
        AlphaMode::Straight,
        (1, 1),
    )
    .unwrap();
    let sender = DeckLinkSender::start(
        backend.clone(),
        "stand-in".into(),
        SenderConfig::new(mode, DeckLinkKeying::None, 255),
        outlet.clone(),
        stats.clone(),
        Arc::new(|| {}),
        Arc::new(|| {}),
    )
    .unwrap();
    until("playing", || backend.played() >= 10);
    backend.reset_timing();
    until("playing on", || backend.timing().ticks >= 10);
    let t = backend.timing();
    assert!(t.max_sender_gap_us > 0, "the sender's looks are timed");
    assert!(t.empties.len() as u64 <= t.empty);
    // Straight on the card: the red unpremultiplied.
    assert_eq!(backend.seen(), Some(vec![[0, 0, 255, 128]; 2]));
    assert!(stats.scheduled.load(Ordering::SeqCst) > 0);
    drop(sender);
    drop(source);
}
