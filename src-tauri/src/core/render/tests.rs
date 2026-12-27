use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::*;
use crate::core::live::{FieldDef, TemplateDef};
use crate::core::protocol::FieldType;
use crate::core::protocol::LayerState;

const R25: FrameRate = FrameRate { num: 25, den: 1 };
const R2997: FrameRate = FrameRate {
    num: 30000,
    den: 1001,
};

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

fn values(name: &str) -> Fields {
    Fields::from([("name".to_string(), name.to_string())])
}

fn ev(t_us: u64, kind: EventKind, name: Option<&str>) -> Event {
    Event {
        t_us,
        kind,
        opacity: None,
        values: name.map(values).unwrap_or_default(),
    }
}

// ---- Time ------------------------------------------------------------------------------------

#[test]
fn frame_times_come_from_the_frame_number() {
    assert_eq!(frame_ms(0, 5, R25), 200.0, "25p frame 5 = 200 ms");
    assert_eq!(frame_ms(12_000, 0, R25), 12.0);
    assert_eq!(
        frame_ms(0, 30, R2997),
        1001.0,
        "29.97 frame 30 = 1001 ms, not 1000"
    );
    // Never by adding frames up: frame 899 100 of 29.97 (a 8.3 hour show) is still exact.
    assert_eq!(frame_ms(0, 899_100, R2997), 29_999_970.0);
    assert!(due(200_000, 0, 5, R25));
    assert!(!due(200_001, 0, 5, R25));
    assert!(due(1_001_000, 0, 30, R2997));
    assert!(!due(1_001_000, 0, 29, R2997));
    // 29.97 frame 1 is at 33 366.67 µs: an event at 33 367 µs belongs to frame 2.
    assert!(!due(33_367, 0, 1, R2997));
    assert!(due(33_367, 0, 2, R2997));
    assert_eq!(frame_at(4_200_000, 0, R25), 105);
    assert_eq!(frame_at(4_200_001, 0, R25), 106);
    assert_eq!(frame_at(0, 12_000, R25), 0);
    assert_eq!(frame_at(33_367, 0, R2997), 2);
    assert_eq!(frame_at_ms(1001.0, 0, R2997), 30);
    assert_eq!(frame_at_ms(frame_ms(0, 1, R2997), 0, R2997), 1);
    assert_eq!(frame_at_ms(1000.5, 0, R25), 26);
}

// ---- The frame-number row --------------------------------------------------------------------

/// The row as the page draws it (`renderer/src/render.ts` `markPixels`), in BGRA.
fn mark_row(k: u32) -> Vec<u8> {
    let bits = (u64::from(k) << 32) | u64::from(!k);
    let mut row = Vec::new();
    for i in 0..MARK_BITS {
        let v = if bits >> (63 - i) & 1 == 1 { 255 } else { 0 };
        for _ in 0..2 {
            row.extend([v, v, v, 255]);
        }
    }
    row.extend(vec![0u8; 64]);
    row
}

#[test]
fn the_frame_number_row_reads_back() {
    for k in [0, 1, 5, 1234, u32::MAX - 1, u32::MAX] {
        assert_eq!(read_mark(&mark_row(k)), Some(k), "{k}");
    }
    // A row without the check bits (or the picture under it) isn't a frame number.
    let mut bad = mark_row(7);
    bad[(MARK_BITS - 1) * 8 + 1] ^= 255;
    assert_eq!(read_mark(&bad), None);
    assert_eq!(
        read_mark(&vec![0; MARK_WIDTH as usize * 4]),
        None,
        "transparent"
    );
    assert_eq!(read_mark(&mark_row(3)[..40]), None, "short");
}

// ---- Script ----------------------------------------------------------------------------------

#[test]
fn a_script_draws_the_screen_takes_the_layer_in_and_follows_its_events() {
    let layer = LayerLive::new("l1", "Lower third", def());
    let s = script(
        (1920, 1080),
        layer,
        &[
            ev(0, EventKind::In, Some("Ada")),
            Event {
                opacity: Some(60),
                ..ev(4_200_000, EventKind::Update, Some("Grace"))
            },
            ev(9_000_000, EventKind::Out, None),
        ],
        DEFAULT_HOLD_US,
    )
    .unwrap();
    assert!(s.warnings.is_empty());
    assert_eq!(s.out_us, Some(9_000_000));
    let kinds: Vec<(u64, &str)> = s
        .msgs
        .iter()
        .map(|m| {
            let t = match &m.msg {
                ServerMsg::Snapshot { .. } => "snapshot",
                ServerMsg::State { state, .. } if *state == LayerState::In => "in",
                ServerMsg::State { .. } => "out",
                ServerMsg::Fields { .. } => "fields",
                ServerMsg::Layer { .. } => "layer",
                _ => "other",
            };
            (m.t_us, t)
        })
        .collect();
    assert_eq!(
        kinds,
        [
            (0, "snapshot"),
            (0, "in"),
            (4_200_000, "fields"),
            (4_200_000, "layer"),
            (9_000_000, "out")
        ]
    );
    let ServerMsg::Snapshot { screen, layers } = &s.msgs[0].msg else {
        unreachable!()
    };
    assert_eq!(
        (screen.id.as_str(), screen.width, screen.background.as_str()),
        (SCREEN_ID, 1920, "transparent")
    );
    assert_eq!(
        layers[0].fields.get("name").map(String::as_str),
        Some("Ada")
    );
    assert_eq!(
        layers[0].state,
        LayerState::Out,
        "drawn off air, then taken in"
    );
    let ServerMsg::Fields { fields, .. } = &s.msgs[2].msg else {
        unreachable!()
    };
    assert_eq!(fields, &values("Grace"));
}

#[test]
fn a_script_without_an_out_ends_after_the_hold_and_drops_unknown_fields() {
    let layer = LayerLive::new("l1", "Lower third", def());
    let mut first = ev(0, EventKind::In, Some("Ada"));
    first.values.insert("gone".into(), "x".into());
    let s = script(
        (1920, 1080),
        layer,
        &[first, ev(2_000_000, EventKind::Update, Some("Ada"))],
        5_000_000,
    )
    .unwrap();
    assert_eq!(s.out_us, None);
    assert_eq!(s.end_us, 7_000_000);
    assert_eq!(s.warnings.len(), 1);
    assert!(s.warnings[0].contains("\"gone\""), "{:?}", s.warnings);
    // The same values again change nothing on air.
    assert_eq!(s.msgs.len(), 2);
}

#[test]
fn a_script_refuses_events_out_of_shape() {
    let l = || LayerLive::new("l1", "L", def());
    let bad = |events: &[Event]| script((1920, 1080), l(), events, DEFAULT_HOLD_US).is_err();
    assert!(bad(&[]));
    assert!(bad(&[ev(5, EventKind::In, None)]), "the in is at 0");
    assert!(bad(&[ev(0, EventKind::Update, None)]), "the in comes first");
    assert!(bad(&[
        ev(0, EventKind::In, None),
        ev(9, EventKind::Update, None),
        ev(5, EventKind::Update, None)
    ]));
    assert!(bad(&[
        ev(0, EventKind::In, None),
        ev(9, EventKind::Out, None),
        ev(10, EventKind::Update, None)
    ]));
    assert!(bad(&[
        ev(0, EventKind::In, None),
        ev(9, EventKind::In, None)
    ]));
}

// ---- The driver ------------------------------------------------------------------------------

/// What the mock page draws.
#[derive(Clone, Copy)]
enum Look {
    /// A lower third: a 1 s in-animation, a 1 s out-animation, the text in between.
    LowerThird,
    /// A clock: the picture changes once a second, nothing moves in between.
    Clock,
    /// An endless animation that comes to rest after 1 s (the page can't tell it has).
    Endless,
}

#[derive(Default)]
struct Log {
    drawn: Vec<u64>,
    grabbed: Vec<u64>,
}

/// A page that follows the protocol of `renderer/src/render.ts`: it applies the messages, keeps
/// virtual time, and draws a picture that is a pure function of what shows.
struct Mock {
    look: Look,
    replies: VecDeque<String>,
    name: String,
    in_at: Option<f64>,
    out_at: Option<f64>,
    picture: Option<u64>,
    log: Arc<Mutex<Log>>,
    fail_at: Option<u64>,
    /// Frames before whose `drawn` the page sends a warning.
    warn_at: Vec<(u64, &'static str)>,
}

impl Mock {
    fn new(look: Look) -> (Self, Arc<Mutex<Log>>) {
        let log = Arc::new(Mutex::new(Log::default()));
        let m = Self {
            look,
            replies: VecDeque::from(["{\"t\":\"loaded\"}".to_string()]),
            name: String::new(),
            in_at: None,
            out_at: None,
            picture: None,
            log: log.clone(),
            fail_at: None,
            warn_at: Vec::new(),
        };
        (m, log)
    }

    fn apply(&mut self, at: f64, m: &Value) {
        match m["t"].as_str() {
            Some("snapshot") => {
                self.name = m["layers"][0]["fields"]["name"]
                    .as_str()
                    .unwrap_or("")
                    .into();
            }
            Some("state") if m["state"] == "in" => self.in_at = Some(at),
            Some("state") => self.out_at = Some(at),
            Some("fields") => {
                if let Some(n) = m["fields"]["name"].as_str() {
                    self.name = n.into();
                }
            }
            _ => {}
        }
    }

    /// (picture or None = empty, next change in ms or None).
    fn draw(&self, t: f64) -> (Option<u64>, Option<f64>) {
        let Some(i) = self.in_at else {
            return (None, None);
        };
        let name = fnv(self.name.as_bytes());
        match self.look {
            Look::LowerThird => {
                if let Some(o) = self.out_at {
                    if t >= o + 1000.0 {
                        return (None, None);
                    }
                    return (
                        Some(name ^ (((t - o).floor() as u64 + 7) * 0x9e37)),
                        Some(t),
                    );
                }
                if t < i + 1000.0 {
                    (
                        Some(name ^ (((1000.0 - (t - i)).floor() as u64 + 7) * 0x9e37)),
                        Some(t),
                    )
                } else {
                    // At rest; the out-animation's first frame looks the same.
                    (Some(name ^ (7 * 0x9e37)), None)
                }
            }
            Look::Clock => {
                let s = (t / 1000.0).floor();
                (Some(s as u64 + 1), Some((s + 1.0) * 1000.0))
            }
            Look::Endless => (Some(t.min(1000.0).floor() as u64 + 1), Some(t)),
        }
    }
}

impl Page for Mock {
    fn post(&mut self, json: &str) -> Result<(), RenderError> {
        let v: Value = serde_json::from_str(json).unwrap();
        if v["t"] != "frame" {
            return Ok(());
        }
        let k = v["k"].as_u64().unwrap();
        if self.fail_at == Some(k) {
            self.replies
                .push_back(r#"{"t":"error","message":"boom"}"#.into());
            return Ok(());
        }
        let at = v["at"].as_f64().unwrap();
        for m in v["msgs"].as_array().unwrap() {
            self.apply(m["at"].as_f64().unwrap(), &m["m"]);
        }
        self.log.lock().unwrap().drawn.push(k);
        for (_, m) in self.warn_at.iter().filter(|w| w.0 == k) {
            self.replies
                .push_back(serde_json::json!({"t": "warning", "message": m}).to_string());
        }
        let (pic, next) = self.draw(at);
        self.picture = pic;
        self.replies.push_back(
            serde_json::json!({"t": "drawn", "k": k, "empty": pic.is_none(), "next": next})
                .to_string(),
        );
        Ok(())
    }

    fn recv(&mut self, _: Duration) -> Result<String, RenderError> {
        self.replies.pop_front().ok_or(RenderError::Timeout("test"))
    }

    fn grab(&mut self, k: u64, _: Duration) -> Result<Vec<u8>, RenderError> {
        self.log.lock().unwrap().grabbed.push(k);
        let p = self.picture.expect("grab of an empty frame");
        Ok(p.to_le_bytes().repeat(4))
    }

    fn encode_png(&mut self, _: u32, _: u32, bgra: &[u8]) -> Result<Vec<u8>, RenderError> {
        Ok(bgra[..8].to_vec())
    }
}

fn job(
    look: Look,
    events: &[Event],
    rate: FrameRate,
    from: u64,
    to: Option<u64>,
) -> (Renderer, Arc<Mutex<Log>>) {
    let s = script(
        (1920, 1080),
        LayerLive::new("l1", "L", def()),
        events,
        DEFAULT_HOLD_US,
    )
    .unwrap();
    let (page, log) = Mock::new(look);
    let r = Renderer::start(
        Box::new(page),
        Job {
            width: 4,
            height: 1,
            rate,
            first_frame_us: 0,
            start_at_us: 1_792_000_000_000_000,
            script: s,
            from,
            to,
        },
    )
    .unwrap();
    (r, log)
}

fn run(r: &mut Renderer) -> Vec<Out> {
    let mut out = Vec::new();
    while let Some(o) = r.next_out().unwrap() {
        out.push(o);
    }
    out
}

/// One picture per frame, holds expanded (what an editing tool hands its encoder).
fn expand(out: &[Out], from: u64) -> Vec<Vec<u8>> {
    let mut frames: Vec<Vec<u8>> = Vec::new();
    for o in out {
        match o {
            Out::Png(p) => frames.push(p.clone()),
            Out::Hold { until } => {
                let last = frames.last().unwrap().clone();
                while from + (frames.len() as u64) < *until {
                    frames.push(last.clone());
                }
            }
            Out::End { frames: n } => assert_eq!(frames.len() as u64, *n),
            Out::Warning { .. } => {}
        }
    }
    frames
}

fn lower_third_10s() -> Vec<Event> {
    vec![
        ev(0, EventKind::In, Some("Ada")),
        ev(10_000_000, EventKind::Out, None),
    ]
}

#[test]
fn a_lower_third_sends_its_animations_and_holds_the_rest() {
    let (mut r, log) = job(Look::LowerThird, &lower_third_10s(), R25, 0, None);
    let out = run(&mut r);
    let pngs = out.iter().filter(|o| matches!(o, Out::Png(_))).count();
    // In: frames 0–24 move, frame 25 is the text at rest; out: frames 251–274 move (250 looks
    // like the rest); frame 275 is empty and ends the job.
    assert_eq!(pngs, 50);
    assert_eq!(out.last(), Some(&Out::End { frames: 275 }));
    assert!(
        matches!(out[0], Out::Png(_)),
        "the first message is a picture"
    );
    assert!(out.contains(&Out::Hold { until: 251 }), "{out:?}");
    let log = log.lock().unwrap();
    // Nothing is rendered inside the hold: 26 in, then 250 (the out), 251–274 and 275.
    assert_eq!(log.drawn.len(), 26 + 1 + 24 + 1);
    assert!(!log.drawn.iter().any(|k| (26..250).contains(k)));
    assert_eq!(expand(&out, 0).len(), 275);
}

#[test]
fn a_clock_is_rendered_once_a_second() {
    let events = [
        ev(0, EventKind::In, Some("Ada")),
        ev(5_000_000, EventKind::Out, None),
    ];
    let (mut r, log) = job(Look::Clock, &events, R25, 0, Some(125));
    let out = run(&mut r);
    let pngs = out.iter().filter(|o| matches!(o, Out::Png(_))).count();
    assert_eq!(pngs, 5);
    assert_eq!(log.lock().unwrap().drawn, [0, 25, 50, 75, 100]);
    assert_eq!(
        out.iter().filter(|o| matches!(o, Out::Hold { .. })).count(),
        5
    );
    assert_eq!(out.last(), Some(&Out::End { frames: 125 }));
}

#[test]
fn an_endless_animation_at_rest_is_held_by_its_pixels() {
    let events = [ev(0, EventKind::In, None)];
    let (mut r, log) = job(Look::Endless, &events, R25, 0, Some(100));
    let out = run(&mut r);
    let pngs = out.iter().filter(|o| matches!(o, Out::Png(_))).count();
    assert_eq!(pngs, 26, "1 s of movement, then the same picture");
    assert_eq!(
        log.lock().unwrap().drawn.len(),
        100,
        "the page can't tell; every frame is drawn"
    );
    assert_eq!(out[out.len() - 2], Out::Hold { until: 100 });
}

#[test]
fn parts_give_the_same_pictures_as_a_whole_render() {
    let events = [
        ev(0, EventKind::In, Some("Ada")),
        ev(15_000_000, EventKind::Update, Some("Grace")),
        ev(30_000_000, EventKind::Out, None),
    ];
    let whole = expand(&run(&mut job(Look::LowerThird, &events, R25, 0, None).0), 0);
    let a = expand(
        &run(&mut job(Look::LowerThird, &events, R25, 0, Some(400)).0),
        0,
    );
    let b = expand(
        &run(&mut job(Look::LowerThird, &events, R25, 400, None).0),
        400,
    );
    assert_eq!(a.len(), 400);
    assert_eq!([a, b].concat(), whole);
}

#[test]
fn an_update_shows_from_the_first_frame_at_or_after_it() {
    let events = [
        ev(0, EventKind::In, Some("Ada")),
        ev(4_200_000, EventKind::Update, Some("Grace")),
    ];
    let (mut r, log) = job(Look::LowerThird, &events, R25, 0, Some(110));
    let frames = expand(&run(&mut r), 0);
    assert_eq!(frames[104], frames[30], "4.16 s: still Ada at rest");
    assert_ne!(frames[105], frames[104], "4.2 s: Grace");
    assert!(log.lock().unwrap().drawn.contains(&105));
}

#[test]
fn a_graphic_without_an_out_ends_after_its_hold() {
    let events = [ev(0, EventKind::In, Some("Ada"))];
    let out = run(&mut job(Look::LowerThird, &events, R25, 0, None).0);
    assert_eq!(out.last(), Some(&Out::End { frames: 250 }), "10 s at 25p");
}

#[test]
fn warnings_follow_the_first_picture() {
    let mut first = ev(0, EventKind::In, Some("Ada"));
    first.values.insert("gone".into(), "x".into());
    let out = run(&mut job(Look::LowerThird, &[first], R25, 0, Some(3)).0);
    assert!(matches!(out[0], Out::Png(_)));
    assert!(matches!(&out[1], Out::Warning { frame: 0, message } if message.contains("gone")));
}

#[test]
fn a_warning_from_the_page_reaches_the_job_once_even_on_a_held_frame() {
    let s = script(
        (1920, 1080),
        LayerLive::new("l1", "L", def()),
        &lower_third_10s(),
        DEFAULT_HOLD_US,
    )
    .unwrap();
    let (mut page, _) = Mock::new(Look::LowerThird);
    // The same one on frames 2, 3 and 275 goes out once, with frame 2's picture. Another one on
    // frame 275 (drawn empty: the out has ended, no picture follows) goes out before the end.
    page.warn_at = vec![
        (2, "a font"),
        (3, "a font"),
        (275, "a font"),
        (275, "an image"),
    ];
    let mut r = Renderer::start(
        Box::new(page),
        Job {
            width: 4,
            height: 1,
            rate: R25,
            first_frame_us: 0,
            start_at_us: 0,
            script: s,
            from: 0,
            to: None,
        },
    )
    .unwrap();
    let out = run(&mut r);
    let warnings: Vec<_> = out
        .iter()
        .filter_map(|o| match o {
            Out::Warning { frame, message } => Some((*frame, message.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        warnings,
        vec![(2, "a font".to_string()), (274, "an image".to_string())]
    );
    assert!(matches!(out.last(), Some(Out::End { frames: 275 })));
}

#[test]
fn a_page_error_fails_the_job() {
    let s = script(
        (1920, 1080),
        LayerLive::new("l1", "L", def()),
        &lower_third_10s(),
        DEFAULT_HOLD_US,
    )
    .unwrap();
    let (mut page, _) = Mock::new(Look::LowerThird);
    page.fail_at = Some(3);
    let mut r = Renderer::start(
        Box::new(page),
        Job {
            width: 4,
            height: 1,
            rate: R25,
            first_frame_us: 0,
            start_at_us: 0,
            script: s,
            from: 0,
            to: None,
        },
    )
    .unwrap();
    let err = loop {
        match r.next_out() {
            Ok(Some(_)) => {}
            Ok(None) => panic!("ended"),
            Err(e) => break e,
        }
    };
    assert_eq!(err, RenderError::Page("boom".into()));
}

#[test]
fn a_job_needs_a_size_a_rate_and_a_sane_part() {
    let s = || {
        script(
            (1920, 1080),
            LayerLive::new("l1", "L", def()),
            &lower_third_10s(),
            DEFAULT_HOLD_US,
        )
        .unwrap()
    };
    let start = |w, rate, from, to| {
        Renderer::start(
            Box::new(Mock::new(Look::LowerThird).0),
            Job {
                width: w,
                height: 1,
                rate,
                first_frame_us: 0,
                start_at_us: 0,
                script: s(),
                from,
                to,
            },
        )
        .is_err()
    };
    assert!(start(0, R25, 0, None));
    assert!(start(4, FrameRate { num: 0, den: 1 }, 0, None));
    assert!(start(4, R25, 10, Some(10)));
    assert!(!start(4, R25, 10, Some(11)));
}

#[test]
fn the_page_gets_the_job_and_frames_with_their_messages() {
    struct Spy(Mock, Arc<Mutex<Vec<String>>>);
    impl Page for Spy {
        fn post(&mut self, json: &str) -> Result<(), RenderError> {
            self.1.lock().unwrap().push(json.to_string());
            self.0.post(json)
        }
        fn recv(&mut self, t: Duration) -> Result<String, RenderError> {
            self.0.recv(t)
        }
        fn grab(&mut self, k: u64, t: Duration) -> Result<Vec<u8>, RenderError> {
            self.0.grab(k, t)
        }
        fn encode_png(&mut self, w: u32, h: u32, b: &[u8]) -> Result<Vec<u8>, RenderError> {
            self.0.encode_png(w, h, b)
        }
    }
    let sent = Arc::new(Mutex::new(Vec::new()));
    let s = script(
        (1920, 1080),
        LayerLive::new("l1", "L", def()),
        &lower_third_10s(),
        DEFAULT_HOLD_US,
    )
    .unwrap();
    let mut r = Renderer::start(
        Box::new(Spy(Mock::new(Look::LowerThird).0, sent.clone())),
        Job {
            width: 1920,
            height: 1080,
            rate: R2997,
            first_frame_us: 12_000,
            start_at_us: 1_792_000_000_123_456,
            script: s,
            from: 30,
            to: Some(32),
        },
    )
    .unwrap();
    while r.next_out().unwrap().is_some() {}
    let sent = sent.lock().unwrap();
    let job: Value = serde_json::from_str(&sent[0]).unwrap();
    assert_eq!(job["t"], "job");
    assert_eq!(
        (job["w"].as_u64(), job["h"].as_u64()),
        (Some(1920), Some(1080))
    );
    assert_eq!(job["start"].as_f64(), Some(1_792_000_000_123.456));
    let f: Value = serde_json::from_str(&sent[1]).unwrap();
    assert_eq!(f["k"], 30);
    assert_eq!(f["at"].as_f64(), Some(1013.0), "12 ms + 30 frames of 29.97");
    let kinds: Vec<&str> = f["msgs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["m"]["t"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        ["snapshot", "state"],
        "everything due by the first frame"
    );
    assert_eq!(sent.len(), 2, "frame 31 is at rest: held, not drawn");
}

#[test]
fn fnv_tells_pictures_apart() {
    assert_eq!(
        fnv(&[1, 2, 3, 4, 5, 6, 7, 8, 9]),
        fnv(&[1, 2, 3, 4, 5, 6, 7, 8, 9])
    );
    assert_ne!(fnv(&[0; 16]), fnv(&[0; 24]));
    assert_ne!(
        fnv(&[0, 0, 0, 0, 0, 0, 0, 1]),
        fnv(&[0, 0, 0, 0, 0, 0, 1, 0])
    );
}

#[test]
fn a_snapshot_becomes_straight_bgra_at_the_job_size() {
    // 1 × 1 from 1 × 1: 50 % white premultiplied (128, 128, 128, 128) is straight (255, 255, 255,
    // 128), stored B, G, R, A; fully transparent stays 0.
    assert_eq!(
        straight_bgra(&[128, 128, 128, 128], 1, 1, 1, 1),
        Some(vec![255, 255, 255, 128])
    );
    assert_eq!(
        straight_bgra(&[0, 0, 0, 0], 1, 1, 1, 1),
        Some(vec![0, 0, 0, 0])
    );
    // Pure red and green keep their channels in BGRA order.
    assert_eq!(
        straight_bgra(&[255, 0, 0, 255, 0, 255, 0, 255], 2, 1, 2, 1),
        Some(vec![0, 0, 255, 255, 0, 255, 0, 255])
    );
}

#[test]
fn a_retina_snapshot_is_averaged_box_by_box() {
    // 2 × 2 device pixels per CSS px: two opaque white and two clear average to 50 % white.
    let rgba = [
        255, 255, 255, 255, 0, 0, 0, 0, //
        255, 255, 255, 255, 0, 0, 0, 0,
    ];
    assert_eq!(
        straight_bgra(&rgba, 2, 2, 1, 1),
        Some(vec![255, 255, 255, 128])
    );
    // A frame-number row 2 device pixels tall stays a clean row: no bleed from the row above.
    let mut big = vec![0u8; 4 * 4 * 4];
    for x in 0..4 {
        for y in 2..4 {
            let i = (y * 4 + x) * 4;
            big[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    let out = straight_bgra(&big, 4, 4, 2, 2).unwrap();
    assert_eq!(&out[0..8], &[0; 8], "the picture row stays clear");
    assert_eq!(&out[8..16], &[255; 8], "the mark row stays white");
}

#[test]
fn a_snapshot_of_another_size_is_sampled_and_short_bytes_are_refused() {
    let rgba: Vec<u8> = (0..3 * 3).flat_map(|i| [i as u8, 0, 0, 255]).collect();
    let out = straight_bgra(&rgba, 3, 3, 2, 2).unwrap();
    assert_eq!(out.len(), 2 * 2 * 4);
    assert_eq!(out[2], 0, "the top left pixel");
    assert_eq!(straight_bgra(&[0; 4], 2, 2, 1, 1), None);
}
