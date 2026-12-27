//! The frame stream's credit and the job loop against a mock page: back-pressure, cancel, the
//! disk check, pausing while outputs fall behind, a closed stream, a whole job. The mock host is
//! shared with the app and server tests.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::*;
use crate::core::live::{FieldDef, TemplateDef};
use crate::core::protocol::{FieldType, Fields};
use crate::core::render::{EventKind, Page};

/// A render page that draws instantly: every frame changes (its `next` is the frame itself)
/// except before `still_until_ms` (a hold up to then), pictures carry the frame number, it shows
/// nothing from `empty_after_ms`, and fails from `fail_from_ms`. The shortest wait it was given
/// is in `shortest_wait` (ms).
pub(crate) struct MockPage {
    replies: VecDeque<String>,
    drawn: Arc<AtomicU64>,
    empty_after_ms: f64,
    still_until_ms: f64,
    fail_from_ms: f64,
    shortest_wait: Arc<AtomicU64>,
    w: u32,
    h: u32,
}

impl Page for MockPage {
    fn post(&mut self, json: &str) -> Result<(), RenderError> {
        let v: Value = serde_json::from_str(json).map_err(|e| RenderError::Page(e.to_string()))?;
        if v["t"] == "frame" {
            let k = v["k"].as_u64().unwrap_or(0);
            let at = v["at"].as_f64().unwrap_or(0.0);
            if at >= self.fail_from_ms {
                return Err(RenderError::Page("the mock page failed".into()));
            }
            self.drawn.fetch_add(1, Ordering::SeqCst);
            let next = if at < self.still_until_ms {
                self.still_until_ms
            } else {
                at
            };
            self.replies.push_back(
                json!({"t": "drawn", "k": k, "empty": at >= self.empty_after_ms, "next": next})
                    .to_string(),
            );
        }
        Ok(())
    }

    fn recv(&mut self, wait: Duration) -> Result<String, RenderError> {
        let ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
        self.shortest_wait.fetch_min(ms, Ordering::SeqCst);
        self.replies
            .pop_front()
            .ok_or(RenderError::Timeout("mock page"))
    }

    fn grab(&mut self, k: u64, _: Duration) -> Result<Vec<u8>, RenderError> {
        let mut v = vec![0u8; (self.w * self.h * 4) as usize];
        v[..8].copy_from_slice(&k.to_le_bytes());
        Ok(v)
    }

    fn encode_png(&mut self, _: u32, _: u32, bgra: &[u8]) -> Result<Vec<u8>, RenderError> {
        Ok(bgra[..8].to_vec())
    }
}

pub(crate) struct MockBackend {
    pub drawn: Arc<AtomicU64>,
    pub empty_after_ms: f64,
    pub still_until_ms: f64,
    pub fail_from_ms: f64,
    pub shortest_wait: Arc<AtomicU64>,
}

impl MockBackend {
    pub fn new(drawn: Arc<AtomicU64>, empty_after_ms: f64) -> Self {
        Self {
            drawn,
            empty_after_ms,
            still_until_ms: 0.0,
            fail_from_ms: f64::INFINITY,
            shortest_wait: Arc::new(AtomicU64::new(u64::MAX)),
        }
    }
}

impl Backend for MockBackend {
    fn open(&self, w: u32, h: u32) -> Result<Box<dyn Page>, RenderError> {
        Ok(Box::new(MockPage {
            replies: VecDeque::from(vec![json!({"t": "loaded"}).to_string()]),
            drawn: self.drawn.clone(),
            empty_after_ms: self.empty_after_ms,
            still_until_ms: self.still_until_ms,
            fail_from_ms: self.fail_from_ms,
            shortest_wait: self.shortest_wait.clone(),
            w,
            h,
        }))
    }
}

/// A [`RenderHost`] with the mock page, a settable free space and a count of opened pages.
pub(crate) struct MockHost {
    pub drawn: Arc<AtomicU64>,
    pub free: AtomicU64,
    pub opened: AtomicUsize,
    pub empty_after_ms: f64,
    pub still_until_ms: f64,
    pub fail_from_ms: f64,
}

impl MockHost {
    pub fn new(empty_after_ms: f64) -> Arc<Self> {
        Self::with(empty_after_ms, 0.0, f64::INFINITY)
    }

    /// Still (one hold) until `still_until_ms`, failing from `fail_from_ms`.
    pub fn with(empty_after_ms: f64, still_until_ms: f64, fail_from_ms: f64) -> Arc<Self> {
        Arc::new(Self {
            drawn: Arc::default(),
            free: AtomicU64::new(100 << 30),
            opened: AtomicUsize::new(0),
            empty_after_ms,
            still_until_ms,
            fail_from_ms,
        })
    }
}

impl RenderHost for MockHost {
    fn backend(&self, _: &str) -> Arc<dyn Backend> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        let mut b = MockBackend::new(self.drawn.clone(), self.empty_after_ms);
        b.still_until_ms = self.still_until_ms;
        b.fail_from_ms = self.fail_from_ms;
        Arc::new(b)
    }

    fn free_bytes(&self) -> Option<u64> {
        Some(self.free.load(Ordering::SeqCst))
    }
}

const R25: FrameRate = FrameRate { num: 25, den: 1 };

fn def() -> TemplateDef {
    TemplateDef {
        html: r#"<div class="lt">{{name}}</div>"#.into(),
        css: String::new(),
        motion_css: String::new(),
        fields: vec![FieldDef {
            key: "name".into(),
            label: "Name".into(),
            kind: FieldType::Text,
            default: String::new(),
            ..Default::default()
        }],
        design: None,
        template_id: Some("lt".into()),
    }
}

/// A lower third in at 0 and out at `out_ms` (the mock shows nothing 300 ms later).
fn job(out_ms: u64) -> Job {
    let ev = |t_us, kind| Event {
        t_us,
        kind,
        opacity: None,
        values: Fields::from([("name".to_string(), "Ada".to_string())]),
    };
    let script = super::script(
        (1920, 1080),
        LayerLive::new("l1", "Lower third", def()),
        &[ev(0, EventKind::In), ev(out_ms * 1000, EventKind::Out)],
        DEFAULT_HOLD_US,
    )
    .unwrap();
    Job {
        width: 256,
        height: 144,
        rate: R25,
        first_frame_us: 0,
        start_at_us: 1_792_000_000_000_000,
        script,
        from: 0,
        to: None,
    }
}

fn backend(out_ms: u64) -> (MockBackend, Arc<AtomicU64>) {
    let drawn = Arc::new(AtomicU64::new(0));
    (
        MockBackend::new(drawn.clone(), out_ms as f64 + 300.0),
        drawn,
    )
}

fn calm() -> Strain {
    Strain::default()
}

fn plenty() -> Option<u64> {
    Some(100 << 30)
}

fn watch<'a>(strain: &'a dyn Fn() -> Strain, free: &'a dyn Fn() -> Option<u64>) -> Watch<'a> {
    Watch {
        strain,
        free_bytes: free,
        steady: Duration::from_millis(300),
        disk_every: Duration::ZERO,
    }
}

/// Runs `job` on its own thread; what it sent so far is in the returned list. With `acking`, the
/// client takes every frame at once, so credit never holds the job back.
#[allow(clippy::type_complexity)]
fn spawn(
    job: Job,
    b: MockBackend,
    link: Arc<Link>,
    strain: Arc<dyn Fn() -> Strain + Send + Sync>,
    acking: bool,
) -> (Arc<Mutex<Vec<Out>>>, std::thread::JoinHandle<Ended>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let s = sent.clone();
    let h = std::thread::spawn(move || {
        let strain = move || strain();
        let w = watch(&strain, &plenty);
        let l = link.clone();
        let mut frame = 0u64;
        let mut send = |o: Out| {
            match &o {
                Out::Png(_) => frame += 1,
                Out::Hold { until } => frame = *until,
                _ => {}
            }
            if acking {
                l.ack(frame.saturating_sub(1));
            }
            s.lock().unwrap().push(o);
            true
        };
        run(&b, job, &link, &w, &mut send, &mut |_| {})
    });
    (sent, h)
}

fn frames_in(sent: &[Out]) -> usize {
    sent.iter()
        .filter(|o| matches!(o, Out::Png(_) | Out::Hold { .. }))
        .count()
}

fn wait_for(what: &str, f: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !f() {
        assert!(Instant::now() < until, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_client_that_never_acknowledges_gets_16_frames_and_one_ack_lets_one_more_through() {
    let (b, drawn) = backend(10_000);
    let link = Arc::new(Link::default());
    let (sent, h) = spawn(job(10_000), b, link.clone(), Arc::new(calm), false);
    wait_for("16 frames", || {
        frames_in(&sent.lock().unwrap()) == IN_FLIGHT_MAX
    });
    let drawn_then = drawn.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        frames_in(&sent.lock().unwrap()),
        IN_FLIGHT_MAX,
        "nothing more sent"
    );
    assert_eq!(
        drawn.load(Ordering::SeqCst),
        drawn_then,
        "nothing more rendered"
    );
    assert_eq!(link.in_flight(), IN_FLIGHT_MAX);

    link.ack(0);
    wait_for("one more", || {
        frames_in(&sent.lock().unwrap()) == IN_FLIGHT_MAX + 1
    });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        frames_in(&sent.lock().unwrap()),
        IN_FLIGHT_MAX + 1,
        "exactly one"
    );

    link.cancel();
    assert_eq!(h.join().unwrap(), Ended::Cancelled);
}

#[test]
fn acknowledged_frames_run_to_the_end_after_the_out() {
    let (b, _) = backend(1_000);
    let link = Arc::new(Link::default());
    let w = watch(&calm, &plenty);
    let mut sent = Vec::new();
    let l = link.clone();
    let mut frame = 0u64;
    let mut send = |o: Out| {
        match &o {
            Out::Png(_) => frame += 1,
            Out::Hold { until } => frame = *until,
            _ => {}
        }
        l.ack(frame.saturating_sub(1));
        sent.push(o);
        true
    };
    let ended = run(&b, job(1_000), &link, &w, &mut send, &mut |_| {});
    // 1.3 s at 25p: frames 0 to 32 show the graphic, frame 33 is the first empty one after it.
    assert_eq!(ended, Ended::Done { frames: 33 });
    assert!(matches!(sent.last(), Some(Out::End { frames: 33 })));
    assert_eq!(frames_in(&sent), 33);
}

#[test]
fn a_closed_stream_fails_the_job_with_stream() {
    let (b, _) = backend(1_000);
    let link = Link::default();
    let w = watch(&calm, &plenty);
    let ended = run(&b, job(1_000), &link, &w, &mut |_| false, &mut |_| {});
    assert!(
        matches!(ended, Ended::Failed(ref e) if e.code == "stream"),
        "{ended:?}"
    );
}

#[test]
fn a_full_disk_ends_the_job_with_disk_full() {
    let (b, _) = backend(1_000);
    let link = Link::default();
    let low = || Some(MIN_FREE_BYTES - 1);
    let w = watch(&calm, &low);
    let ended = run(&b, job(1_000), &link, &w, &mut |_| true, &mut |_| {});
    assert!(
        matches!(ended, Ended::Failed(ref e) if e.code == "disk_full"),
        "{ended:?}"
    );
}

#[test]
fn rendering_pauses_while_an_output_falls_behind_and_goes_on_once_steady() {
    let (b, drawn) = backend(10_000);
    let link = Arc::new(Link::default());
    let late = Arc::new(AtomicU64::new(0));
    let l2 = late.clone();
    let strain: Arc<dyn Fn() -> Strain + Send + Sync> = Arc::new(move || Strain {
        count: l2.load(Ordering::SeqCst),
        dropping: false,
    });
    let (sent, h) = spawn(job(10_000), b, link.clone(), strain, true);
    wait_for("a first frame", || frames_in(&sent.lock().unwrap()) >= 1);
    // An output reports a late frame: rendering stops until it has been steady for 300 ms.
    late.fetch_add(1, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(20));
    let paused_at = drawn.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        drawn.load(Ordering::SeqCst) <= paused_at + 1,
        "at most the frame in hand while paused"
    );
    // It keeps falling behind: the pause starts over.
    late.fetch_add(1, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(200));
    assert!(drawn.load(Ordering::SeqCst) <= paused_at + 1);
    // Steady again: rendering goes on.
    wait_for("rendering again", || {
        drawn.load(Ordering::SeqCst) > paused_at + 1
    });
    link.cancel();
    assert_eq!(h.join().unwrap(), Ended::Cancelled);
}

#[test]
fn a_dropping_ndi_output_pauses_rendering_until_it_stops() {
    let (b, drawn) = backend(10_000);
    let link = Arc::new(Link::default());
    let dropping = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let d2 = dropping.clone();
    let strain: Arc<dyn Fn() -> Strain + Send + Sync> = Arc::new(move || Strain {
        count: 0,
        dropping: d2.load(Ordering::SeqCst),
    });
    let (sent, h) = spawn(job(10_000), b, link.clone(), strain, true);
    wait_for("a first frame", || frames_in(&sent.lock().unwrap()) >= 1);
    dropping.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(20));
    let paused_at = drawn.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        drawn.load(Ordering::SeqCst) <= paused_at + 1,
        "paused while dropping"
    );
    dropping.store(false, Ordering::SeqCst);
    wait_for("rendering again", || {
        drawn.load(Ordering::SeqCst) > paused_at + 1
    });
    link.cancel();
    assert_eq!(h.join().unwrap(), Ended::Cancelled);
}

#[test]
fn acks_release_every_frame_up_to_the_one_named_and_holds_count_as_one() {
    let link = Link::default();
    link.sent(0);
    link.sent(1);
    link.sent(249); // a hold up to 250
    link.sent(250);
    assert_eq!(link.in_flight(), 4);
    link.ack(1);
    assert_eq!(link.in_flight(), 2);
    link.ack(200);
    assert_eq!(
        link.in_flight(),
        2,
        "a hold counts once all its frames are taken"
    );
    link.ack(250);
    assert_eq!(link.in_flight(), 0);
}

#[test]
fn refusals_have_their_http_status() {
    let s = |code| Refusal::new(code, "").status();
    assert_eq!(s("invalid"), 400);
    assert_eq!(s("not_found"), 404);
    assert_eq!(s("template_rev"), 409);
    assert_eq!(s("disk_full"), 507);
    assert_eq!(s("busy"), 503);
    assert_eq!(s("unsupported"), 501);
    assert_eq!(s("remote"), 403);
}

#[test]
fn stream_messages_have_the_spec_shapes() {
    let info = EndInfo {
        rate: Rate { num: 25, den: 1 },
        size: Size {
            width: 1920,
            height: 1080,
        },
        template: "lowerthird".into(),
        template_rev: "9f2c41e".into(),
    };
    let end: Value = serde_json::from_str(&end_json(250, &info)).unwrap();
    assert_eq!(end["t"], "end");
    assert_eq!(end["frames"], 250);
    assert_eq!(end["rate"], json!({"num": 25, "den": 1}));
    assert_eq!(end["size"], json!({"width": 1920, "height": 1080}));
    assert_eq!(end["alpha"], "straight");
    assert_eq!(end["template_rev"], "9f2c41e");
    assert_eq!(
        serde_json::from_str::<Value>(&hold_json(250)).unwrap(),
        json!({"t": "hold", "until": 250})
    );
    assert_eq!(
        serde_json::from_str::<Value>(&error_json("disk_full", "x")).unwrap(),
        json!({"t": "error", "code": "disk_full", "message": "x"})
    );
}

/// The frames `sent` covers so far (a PNG one, a hold up to its `until`).
fn covered(sent: &[Out]) -> u64 {
    sent.iter().fold(0, |f, o| match o {
        Out::Png(_) => f + 1,
        Out::Hold { until } => *until,
        _ => f,
    })
}

#[test]
fn an_ack_inside_a_hold_keeps_it_one_frame_in_flight_until_its_last_frame() {
    // An editing tool may ack part of a long hold about every 30 s (frame 500 of a hold up to 15000).
    let link = Link::default();
    link.sent(0);
    link.sent(14_999); // a hold up to 15000
    link.sent(15_000);
    link.ack(500);
    assert_eq!(
        link.in_flight(),
        2,
        "frame 0 taken, the hold still one frame"
    );
    link.ack(14_998);
    assert_eq!(link.in_flight(), 2);
    link.ack(14_999);
    assert_eq!(link.in_flight(), 1);
    link.ack(15_000);
    assert_eq!(link.in_flight(), 0);

    // The same through a job: an ack in the hold's middle leaves it in flight.
    let (mut b, _) = backend(10_000);
    b.still_until_ms = 6_000.0;
    let link = Arc::new(Link::default());
    let (sent, h) = spawn(job(10_000), b, link.clone(), Arc::new(calm), false);
    wait_for("16 frames", || link.in_flight() == IN_FLIGHT_MAX);
    assert!(matches!(
        sent.lock().unwrap().get(1),
        Some(Out::Hold { until: 150 })
    ));
    link.ack(75);
    assert_eq!(link.in_flight(), IN_FLIGHT_MAX - 1, "only frame 0 taken");
    link.ack(149);
    assert_eq!(link.in_flight(), IN_FLIGHT_MAX - 2, "the hold taken as one");
    link.cancel();
    assert_eq!(h.join().unwrap(), Ended::Cancelled);
}

#[test]
fn a_long_hold_then_more_than_16_frames_with_slow_acks_runs_to_the_end() {
    // Frame 0, a hold up to frame 150 (6 s), then 108 changing frames up to the out's end.
    let (mut b, _) = backend(10_000);
    b.still_until_ms = 6_000.0;
    let waits = b.shortest_wait.clone();
    let link = Arc::new(Link::default());
    let (sent, h) = spawn(job(10_000), b, link.clone(), Arc::new(calm), false);
    let mut stalls = 0;
    while !h.is_finished() {
        std::thread::sleep(Duration::from_millis(5));
        if link.in_flight() < IN_FLIGHT_MAX {
            continue;
        }
        // The client is slow: two long pauses with the window full, once right after the hold.
        if stalls < 2 {
            std::thread::sleep(Duration::from_millis(1500));
            stalls += 1;
        }
        let f = covered(&sent.lock().unwrap());
        link.ack(f - 1);
    }
    assert_eq!(h.join().unwrap(), Ended::Done { frames: 258 });
    let sent = sent.lock().unwrap();
    assert!(matches!(sent.last(), Some(Out::End { frames: 258 })));
    let holds: Vec<_> = sent
        .iter()
        .filter_map(|o| match o {
            Out::Hold { until } => Some(*until),
            _ => None,
        })
        .collect();
    assert_eq!(holds, vec![150]);
    assert_eq!(frames_in(&sent), 1 + 1 + 108);
    assert_eq!(stalls, 2);
    // Waiting for acks never eats into the page's own time limits: each wait for the page
    // starts after the credit is there.
    let shortest = Duration::from_millis(waits.load(Ordering::SeqCst));
    assert!(
        shortest + Duration::from_millis(500) >= crate::core::render::FRAME_TIMEOUT,
        "a page wait of {shortest:?}"
    );
}
