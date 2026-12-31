//! The Mac NDI® probe: measures the whole macOS path on the computer it runs on, for testers and
//! the hand-started GitHub Mac runner (`examples/ndi_probe.rs` on macOS, and the Canary app's
//! hidden `--ndi-probe` flag, which writes the report and a picture to the Desktop).
//!
//! 1. **Capture:** a test page (transparent background, a 50 % red box, an opaque green box, a
//!    box moving on every frame) captured with ScreenCaptureKit and converted to BGRA with
//!    straight alpha: pictures per second, the clock's missed and late ticks, frames dropped
//!    before a sender took them, and the colors and alpha at known pixels.
//! 2. **NDI loopback** (only when the NDI Runtime is installed): the same page as UYVA through an
//!    NDI sender to a receiver in this process: frames received, NDI's drops, the green box's
//!    color after the round trip.
//!
//! 3. **DeckLink, with a stand-in card** (`--decklink` only): the same page captured at the card's
//!    pace and converted straight into card frames (`decklink::stand_in`: real card-sized
//!    frames played on their own clock), in 1080p50 straight, 1080p50 premultiplied and 1080i50:
//!    frames played, new pictures vs repeats, late / dropped / underruns, the colors and alpha
//!    the card got at known pixels, the card's own timing and the sender's longest gap. Then a
//!    control without page or capture (a generated picture). No Desktop Video or card needed.
//!
//! Memory (resident, this process + WebKit's processes) and CPU (this process + WebKit's) are
//! measured during each part. Must run off the main thread, which serves the run loop.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::core::frame_out::{AlphaMode, FrameRate, PixelFormat};
use crate::frames::{FrameSource, SourceConfig};

use super::recv::Receiver;
use super::sender::{NdiSender, SendMode};
use super::Runtime;

const W: u32 = 1920;
const H: u32 = 1080;

/// What to run.
#[derive(Debug, Clone)]
pub struct Options {
    /// Where the report and pictures go (none = report only).
    pub out_dir: Option<PathBuf>,
    /// Seconds measured per part (after 2 s of warm-up).
    pub secs: u64,
    pub rate: FrameRate,
    /// Pictures per second the capture must reach (none = reported only; the GitHub runner is a
    /// VM with a paravirtual GPU).
    pub min_fps: Option<f64>,
    /// Also run the DeckLink part with a stand-in card.
    pub decklink: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            out_dir: None,
            secs: 10,
            rate: FrameRate { num: 50, den: 1 },
            min_fps: None,
            decklink: false,
        }
    }
}

/// The probe's result: the report's lines and whether every check passed.
pub struct Outcome {
    pub report: String,
    pub passed: bool,
}

/// The test page, as a `data:` URL (nothing to serve).
fn test_page() -> String {
    let html = r#"<!doctype html><html><head><style>
html,body{margin:0;background:transparent;overflow:hidden;width:1920px;height:1080px}
#r{position:absolute;left:192px;top:108px;width:384px;height:216px;background:rgba(255,0,0,.5)}
#g{position:absolute;left:768px;top:108px;width:384px;height:216px;background:#00ff00}
#m{position:absolute;left:0;top:648px;width:192px;height:216px;background:#0000ff;animation:mv 2s linear infinite alternate}
@keyframes mv{to{transform:translateX(1536px)}}
</style></head><body><div id="r"></div><div id="g"></div><div id="m"></div></body></html>"#;
    let mut url = String::from("data:text/html;charset=utf-8,");
    for b in html.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// Pixels to check: (name, x, y, expected straight RGBA).
const CHECKS: [(&str, u32, u32, [u8; 4]); 3] = [
    ("50 % red box", 384, 216, [255, 0, 0, 128]),
    ("opaque green box", 960, 216, [0, 255, 0, 255]),
    ("transparent background", 1700, 500, [0, 0, 0, 0]),
];

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    if b[3] == 0 {
        return a[3] == 0;
    }
    a.iter()
        .zip(b)
        .all(|(x, y)| (*x as i32 - y as i32).abs() <= 3)
}

/// `ps` figures for this process and WebKit's: (resident MB, CPU seconds) each.
#[derive(Clone, Copy, Default)]
struct Usage {
    mine_mb: f64,
    web_mb: f64,
    mine_cpu: f64,
    web_cpu: f64,
}

fn usage() -> Usage {
    let me = std::process::id();
    let out = std::process::Command::new("ps")
        .args(["-x", "-o", "pid=,rss=,time=,comm="])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    // `time` is [[dd-]hh:]mm:ss.ss.
    let secs = |t: &str| -> f64 {
        let (days, rest) = t
            .split_once('-')
            .map_or((0.0, t), |(d, r)| (d.parse::<f64>().unwrap_or(0.0), r));
        let parts: Vec<f64> = rest.split(':').map(|p| p.parse().unwrap_or(0.0)).collect();
        let s = parts.iter().fold(0.0, |acc, p| acc * 60.0 + p);
        days * 86_400.0 + s
    };
    let mut u = Usage::default();
    for line in out.lines() {
        let mut it = line.split_whitespace();
        let (Some(pid), Some(rss), Some(time)) = (it.next(), it.next(), it.next()) else {
            continue;
        };
        let comm: String = it.collect::<Vec<_>>().join(" ");
        let mb = rss.parse::<f64>().unwrap_or(0.0) / 1024.0;
        if pid.parse::<u32>().ok() == Some(me) {
            u.mine_mb = mb;
            u.mine_cpu = secs(time);
        } else if comm.contains("com.apple.WebKit") {
            u.web_mb += mb;
            u.web_cpu += secs(time);
        }
    }
    u
}

/// Samples memory every half second until dropped; the peak total.
struct Peak {
    stop: Arc<AtomicBool>,
    peak: Arc<Mutex<(f64, f64)>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Peak {
    fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let peak = Arc::new(Mutex::new((0.0f64, 0.0f64)));
        let (s, p) = (stop.clone(), peak.clone());
        let thread = std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                let u = usage();
                if let Ok(mut p) = p.lock() {
                    p.0 = p.0.max(u.mine_mb);
                    p.1 = p.1.max(u.web_mb);
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        Self {
            stop,
            peak,
            thread: Some(thread),
        }
    }

    fn finish(mut self) -> (f64, f64) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.join().ok();
        }
        self.peak.lock().map(|p| *p).unwrap_or_default()
    }
}

struct Report {
    lines: Vec<String>,
    failed: usize,
}

impl Report {
    fn line(&mut self, s: String) {
        println!("{s}");
        self.lines.push(s);
    }

    fn check(&mut self, ok: bool, what: String) {
        if !ok {
            self.failed += 1;
        }
        self.line(format!("{} {what}", if ok { "ok  " } else { "FAIL" }));
    }
}

/// Runs the probe (off the main thread).
pub fn run(o: &Options) -> Outcome {
    let mut r = Report {
        lines: Vec::new(),
        failed: 0,
    };
    r.line(format!(
        "Kinetra NDI probe (macOS), {} {}, {}×{} at {}, {} s per part",
        env!("CARGO_PKG_VERSION"),
        if crate::core::model::CANARY_BUILD {
            "canary"
        } else {
            "stable"
        },
        W,
        H,
        o.rate.label(),
        o.secs
    ));
    r.line(format!("     system: {}", system_line()));
    if !crate::frames::mac_capture::screen_recording_allowed() {
        r.check(
            false,
            "Screen Recording is off for this app: turn it on in System Settings › Privacy & \
             Security › Screen Recording, quit, and run the probe again"
                .into(),
        );
        return finish(r, o);
    }
    conversion_part(&mut r, o);
    capture_part(&mut r, o);
    ndi_part(&mut r, o);
    if o.decklink {
        decklink_part(&mut r, o);
    }
    finish(r, o)
}

/// Part 0: the CPU conversion alone (the function the capture runs on every new picture), on a
/// 1920×1080 picture with mixed alpha, so its cost can be told apart from the capture rate.
fn conversion_part(r: &mut Report, o: &Options) {
    let (w, h) = (W as usize, H as usize);
    let mut src = vec![0u8; w * h * 4];
    for (i, px) in src.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        *px = [x as u8, y as u8, (x ^ y) as u8, ((x + y) / 8) as u8];
    }
    let budget_ms = 1000.0 / o.rate.fps();
    for (format, name) in [(PixelFormat::Uyva, "UYVA"), (PixelFormat::Bgra, "BGRA")] {
        let mut dst = vec![0u8; format.frame_bytes(W, H)];
        let mut times = Vec::with_capacity(100);
        for _ in 0..100 {
            let t = Instant::now();
            let ok = crate::core::frame_convert::convert(
                &src,
                w * 4,
                w,
                h,
                format,
                AlphaMode::Straight,
                [0, 0, 0],
                &mut dst,
            );
            times.push(t.elapsed().as_secs_f64() * 1000.0);
            std::hint::black_box(&dst);
            if !ok {
                r.check(false, format!("the {name} conversion runs"));
                return;
            }
        }
        let avg = times.iter().sum::<f64>() / times.len() as f64;
        let worst = times.iter().cloned().fold(0.0, f64::max);
        r.line(format!(
            "     CPU conversion to {name}, straight: {avg:.2} ms average, {worst:.2} ms worst              (100 frames; a tick is {budget_ms:.1} ms)"
        ));
    }
}

fn system_line() -> String {
    let out = std::process::Command::new("sw_vers")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).replace('\n', " "))
        .unwrap_or_default();
    format!("{} {}", out.trim(), std::env::consts::ARCH)
}

fn finish(mut r: Report, o: &Options) -> Outcome {
    let passed = r.failed == 0;
    r.line(if passed {
        "All checks passed.".into()
    } else {
        format!("{} check(s) failed.", r.failed)
    });
    let report = r.lines.join("\n");
    if let Some(dir) = &o.out_dir {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join("report.txt"), &report);
    }
    Outcome { report, passed }
}

fn start(format: PixelFormat, rate: FrameRate) -> Result<FrameSource, String> {
    FrameSource::start(
        SourceConfig {
            url: test_page(),
            width: W,
            height: H,
            rate,
            format,
            alpha: AlphaMode::Straight,
            background: [0, 0, 0],
        },
        None,
    )
    .map_err(|e| e.to_string())
}

fn cores(before: Usage, after: Usage, secs: f64) -> (f64, f64) {
    (
        (after.mine_cpu - before.mine_cpu) / secs,
        (after.web_cpu - before.web_cpu) / secs,
    )
}

/// Part 1: the capture, BGRA straight, read by a stand-in sender.
fn capture_part(r: &mut Report, o: &Options) {
    let peak = Peak::start();
    let opened = Instant::now();
    let source = match start(PixelFormat::Bgra, o.rate) {
        Ok(s) => s,
        Err(e) => {
            r.check(false, format!("the capture starts: {e}"));
            peak.finish();
            return;
        }
    };
    r.line(format!(
        "     capture started in {} ms",
        opened.elapsed().as_millis()
    ));
    let outlet = source.subscribe();
    std::thread::sleep(Duration::from_secs(2));
    while outlet.mailbox.take(Duration::ZERO).is_some() {}
    let c0 = source.counters();
    let u0 = usage();
    let t0 = Instant::now();
    let mut taken = 0u64;
    let mut last = None;
    while t0.elapsed() < Duration::from_secs(o.secs) {
        if let Some(f) = outlet.mailbox.take(Duration::from_millis(100)) {
            taken += 1;
            last = Some(f);
        }
    }
    let secs = t0.elapsed().as_secs_f64();
    let c1 = source.counters();
    let u1 = usage();
    let dropped = outlet.dropped.load(Ordering::Relaxed);
    let pictures = c1.captured.saturating_sub(c0.captured);
    let fps = pictures as f64 / secs;
    let ticks = c1.ticks.saturating_sub(c0.ticks);
    r.line(format!(
        "     capture: {pictures} pictures in {secs:.1} s = {fps:.1}/s; {taken} frames taken of {ticks} ticks; missed {}, late {}, repeated {}",
        c1.missed.saturating_sub(c0.missed),
        c1.late.saturating_sub(c0.late),
        c1.repeated.saturating_sub(c0.repeated)
    ));
    if let Some(min) = o.min_fps {
        r.check(
            fps >= min,
            format!("the page is captured at ≥ {min} pictures/s ({fps:.1})"),
        );
    }
    r.check(
        taken + 2 >= ticks,
        format!("a frame every tick ({taken} of {ticks})"),
    );
    r.check(
        dropped == 0,
        format!("no frame dropped before the sender ({dropped})"),
    );
    let late = c1.late.saturating_sub(c0.late) + c1.missed.saturating_sub(c0.missed);
    r.check(
        late * 100 <= ticks.max(1),
        format!("≤ 1 % late or missed ticks ({late} of {ticks})"),
    );
    match &last {
        Some(f) => {
            for (name, x, y, want) in CHECKS {
                let i = (y * W + x) as usize * 4;
                let px = &f.data[i..i + 4];
                let got = [px[2], px[1], px[0], px[3]];
                r.check(
                    near(got, want),
                    format!("{name}: {got:?} (want {want:?} ± 3)"),
                );
            }
            if let Some(dir) = &o.out_dir {
                match crate::mac_page::png(W, H, &f.data) {
                    Ok(png) => {
                        let path = dir.join("capture.png");
                        let _ = std::fs::create_dir_all(dir);
                        if std::fs::write(&path, png).is_ok() {
                            // The file name only: the folder holds the account name.
                            r.line("     picture: capture.png (next to this report)".into());
                        }
                    }
                    Err(e) => r.line(format!("     no picture: {e}")),
                }
            }
        }
        None => r.check(false, "a frame arrived".into()),
    }
    let (mine, web) = cores(u0, u1, secs);
    drop(source);
    let (pm, pw) = peak.finish();
    r.line(format!(
        "     CPU: {mine:.2} cores (Kinetra) + {web:.2} (WebKit); memory peak {pm:.0} + {pw:.0} = {:.0} MB",
        pm + pw
    ));
}

/// Part 3: DeckLink outputs with a stand-in card: the page captured at the card's pace and
/// converted on the CPU straight into card frames, as a DeckLink output on a Mac does. Then the
/// control: the same card and sender fed by a generated picture (no page, no capture), a new
/// picture every tick and on two of three ticks (about the capture's rate on the runner). Each run
/// reports the card's own timing (late ticks, runs-out) and the sender's longest gap.
fn decklink_part(r: &mut Report, o: &Options) {
    use crate::core::model::{DeckLinkKeying, DeckLinkMode};
    use crate::decklink::stand_in::{GeneratedSource, StandInBackend};
    use crate::decklink::{DeckLinkSender, SenderConfig, SenderStats};
    use crate::frames::clock::Pacing;
    use crate::frames::Outlet;
    #[derive(Clone, Copy)]
    enum Feed {
        Capture,
        /// A new picture on .0 of every .1 ticks.
        Generated(u32, u32),
    }
    r.line("     DeckLink, stand-in card (no Desktop Video needed):".into());
    let picture = Arc::new(generated_picture());
    for (mode, alpha, feed) in [
        (DeckLinkMode::Hd1080p50, AlphaMode::Straight, Feed::Capture),
        (
            DeckLinkMode::Hd1080p50,
            AlphaMode::Premultiplied,
            Feed::Capture,
        ),
        (DeckLinkMode::Hd1080i50, AlphaMode::Straight, Feed::Capture),
        (
            DeckLinkMode::Hd1080p50,
            AlphaMode::Straight,
            Feed::Generated(1, 1),
        ),
        (
            DeckLinkMode::Hd1080p50,
            AlphaMode::Straight,
            Feed::Generated(2, 3),
        ),
        (
            DeckLinkMode::Hd1080i50,
            AlphaMode::Straight,
            Feed::Generated(2, 3),
        ),
    ] {
        let name = format!(
            "{} {}, {}",
            mode.label(),
            match alpha {
                AlphaMode::Straight => "straight",
                AlphaMode::Premultiplied => "premultiplied",
            },
            match feed {
                Feed::Capture => "page capture".to_string(),
                Feed::Generated(1, 1) => "control: generated, every tick".to_string(),
                Feed::Generated(a, b) => format!("control: generated, {a} of {b} ticks"),
            }
        );
        let backend = StandInBackend::new(CHECKS.iter().map(|c| (c.1, c.2)).collect());
        let stats = Arc::new(SenderStats::default());
        let peak = Peak::start();
        let pacing = Pacing::Card {
            ticks: stats.card.clone(),
            per_frame: mode.captures_per_frame(),
        };
        // The capture source, or the generated one (held until the run ends).
        let (source, outlet, generated) = match feed {
            Feed::Capture => {
                let source = FrameSource::start_paced(
                    SourceConfig {
                        url: test_page(),
                        width: W,
                        height: H,
                        rate: mode.capture_rate(),
                        format: PixelFormat::Bgra,
                        alpha,
                        background: [0, 0, 0],
                    },
                    pacing,
                    None,
                );
                let source = match source {
                    Ok(s) => s,
                    Err(e) => {
                        r.check(false, format!("{name}: the capture starts: {e}"));
                        peak.finish();
                        continue;
                    }
                };
                std::thread::sleep(Duration::from_secs(2));
                let outlet = source.subscribe_direct();
                (Some(source), outlet, None)
            }
            Feed::Generated(a, b) => {
                let outlet = Arc::new(Outlet::direct());
                match GeneratedSource::start(
                    outlet.clone(),
                    mode,
                    stats.card.clone(),
                    picture.clone(),
                    alpha,
                    (a, b),
                ) {
                    Ok(g) => (None, outlet, Some(g)),
                    Err(e) => {
                        r.check(false, format!("{name}: the generated source starts: {e}"));
                        peak.finish();
                        continue;
                    }
                }
            }
        };
        let failed = Arc::new(AtomicBool::new(false));
        let f2 = failed.clone();
        let sender = DeckLinkSender::start(
            backend.clone(),
            "stand-in".into(),
            SenderConfig::new(mode, DeckLinkKeying::None, 255),
            outlet.clone(),
            stats.clone(),
            Arc::new(|| {}),
            Arc::new(move || f2.store(true, Ordering::SeqCst)),
        );
        let sender = match sender {
            Ok(s) => s,
            Err(e) => {
                r.check(false, format!("{name}: the stand-in card opens: {e}"));
                if let Some(s) = &source {
                    s.unsubscribe(&outlet);
                }
                peak.finish();
                continue;
            }
        };
        // Warm-up (pre-roll), then measure.
        std::thread::sleep(Duration::from_secs(2));
        let n = |a: &std::sync::atomic::AtomicU64| a.load(Ordering::Relaxed);
        let (p0, s0, rep0, u_0) = (
            backend.played(),
            n(&stats.scheduled),
            n(&stats.repeated),
            n(&stats.underruns),
        );
        let c0 = source.as_ref().map(|s| s.counters());
        backend.reset_timing();
        let u0 = usage();
        let t0 = Instant::now();
        std::thread::sleep(Duration::from_secs(o.secs));
        let secs = t0.elapsed().as_secs_f64();
        let timing = backend.timing();
        let u1 = usage();
        let c1 = source.as_ref().map(|s| s.counters());
        let played = backend.played() - p0;
        let scheduled = n(&stats.scheduled) - s0;
        let repeated = n(&stats.repeated) - rep0;
        let underruns = n(&stats.underruns) - u_0;
        let (late, dropped, skipped) = (n(&stats.late), n(&stats.dropped), n(&stats.skipped));
        let fps = mode.frame_rate().fps();
        let feed_line = match (&c0, &c1) {
            (Some(a), Some(b)) => format!(
                "capture {:.1} pictures/s, source late {}",
                b.captured.saturating_sub(a.captured) as f64 / secs,
                b.late.saturating_sub(a.late)
            ),
            _ => "no capture".into(),
        };
        r.line(format!(
            "     {name}: {played} frames played in {secs:.1} s ({:.1}/s of {fps}); {} new pictures, {repeated} repeats; {feed_line}; late {late}, dropped {dropped}, underruns {underruns}, skipped {skipped}",
            played as f64 / secs,
            scheduled.saturating_sub(repeated),
        ));
        let period_ms = 1000.0 / fps;
        r.line(format!(
            "       card clock: {} ticks, {} woke more than a frame ({period_ms:.0} ms) late, latest {:.1} ms; ran out {} times",
            timing.ticks,
            timing.late_ticks,
            timing.max_late_us as f64 / 1000.0,
            timing.empty
        ));
        r.line(format!(
            "       sender: longest gap between its looks at the queue {:.1} ms; {} gaps over two frames",
            timing.max_sender_gap_us as f64 / 1000.0,
            timing.sender_gaps_over_2_frames
        ));
        for e in timing.empties.iter().take(5) {
            r.line(format!(
                "       ran out: queue left before {}, this tick woke {:.1} ms late, sender last looked {:.1} ms and scheduled {:.1} ms before",
                e.queue_before,
                e.tick_late_us as f64 / 1000.0,
                e.since_look_us as f64 / 1000.0,
                e.since_schedule_us as f64 / 1000.0
            ));
        }
        r.check(
            !failed.load(Ordering::SeqCst),
            format!("{name}: the output keeps playing"),
        );
        r.check(
            played as f64 >= secs * fps * 0.95,
            format!("{name}: the card plays at its rate ({played} frames)"),
        );
        r.check(
            scheduled > repeated,
            format!(
                "{name}: new pictures reach the card ({} new)",
                scheduled.saturating_sub(repeated)
            ),
        );
        // The card's own count: ticks it had nothing to play. (The sender's underrun count is
        // every look that found the queue empty, which can come a tick before a real miss.)
        let ran_out = timing.empty;
        r.check(
            ran_out * 100 <= timing.ticks.max(1),
            format!(
                "{name}: the card ran out ≤ 1 % of its ticks ({ran_out} of {})",
                timing.ticks
            ),
        );
        match backend.seen() {
            Some(px) => {
                for ((what, _, _, straight), got) in CHECKS.iter().zip(px) {
                    let want = match alpha {
                        AlphaMode::Straight => *straight,
                        AlphaMode::Premultiplied => {
                            let a = straight[3] as u32;
                            let pm = |c: u8| ((c as u32 * a + 127) / 255) as u8;
                            [
                                pm(straight[0]),
                                pm(straight[1]),
                                pm(straight[2]),
                                straight[3],
                            ]
                        }
                    };
                    let got = [got[2], got[1], got[0], got[3]];
                    r.check(
                        near(got, want),
                        format!("{name}: {what} on the card: {got:?} (want {want:?} ± 3)"),
                    );
                }
            }
            None => r.check(false, format!("{name}: the card played a frame")),
        }
        let (mine, web) = cores(u0, u1, secs);
        drop(sender);
        drop(generated);
        if let Some(s) = source {
            s.unsubscribe(&outlet);
        }
        let (pm, pw) = peak.finish();
        r.line(format!(
            "       CPU {mine:.2} cores (Kinetra) + {web:.2} (WebKit); memory peak {pm:.0} + {pw:.0} = {:.0} MB",
            pm + pw
        ));
    }
}

/// The test page's picture without a page: premultiplied BGRA, the boxes where `CHECKS` looks.
fn generated_picture() -> Vec<u8> {
    let (w, h) = (W as usize, H as usize);
    let mut p = vec![0u8; w * h * 4];
    let mut fill = |x0: usize, y0: usize, bw: usize, bh: usize, px: [u8; 4]| {
        for y in y0..y0 + bh {
            for x in x0..x0 + bw {
                p[(y * w + x) * 4..][..4].copy_from_slice(&px);
            }
        }
    };
    // #r: 50 % red; #g: opaque green (as in `test_page`).
    fill(192, 108, 384, 216, [0, 0, 128, 128]);
    fill(768, 108, 384, 216, [0, 255, 0, 255]);
    p
}

/// Part 2: NDI from a UYVA source to a receiver in this process.
fn ndi_part(r: &mut Report, o: &Options) {
    let runtime = match Runtime::acquire() {
        Ok(rt) => rt,
        Err(e) => {
            r.line(format!("     NDI loopback skipped: {e}"));
            return;
        }
    };
    let peak = Peak::start();
    let source = match start(PixelFormat::Uyva, o.rate) {
        Ok(s) => s,
        Err(e) => {
            r.check(false, format!("the NDI capture starts: {e}"));
            peak.finish();
            return;
        }
    };
    let outlet = source.subscribe();
    let name = format!("Kinetra probe {}", std::process::id());
    let sender = match NdiSender::start(runtime.clone(), &name, None, outlet, SendMode::Async, None)
    {
        Ok(s) => s,
        Err(e) => {
            r.check(false, format!("the NDI sender starts: {e}"));
            peak.finish();
            return;
        }
    };
    let recv = match Receiver::connect(runtime.clone(), &name, false, Duration::from_secs(10)) {
        Ok(rx) => rx,
        Err(e) => {
            r.check(false, format!("a receiver finds the source: {e}"));
            peak.finish();
            return;
        }
    };
    let warm = Instant::now();
    while warm.elapsed() < Duration::from_secs(2) {
        let _ = recv.video(100);
    }
    let (_, dropped0) = recv.performance();
    let u0 = usage();
    let t0 = Instant::now();
    let mut got = 0u64;
    let mut green = None;
    let mut dropping = false;
    while t0.elapsed() < Duration::from_secs(o.secs) {
        if let Ok(Some(v)) = recv.video(100) {
            got += 1;
            if green.is_none() && v.frame.xres == W as i32 {
                let stride = v.frame.line_stride_in_bytes.max(0) as usize;
                let i = 216 * stride + 960 * 4;
                let d = v.data();
                if d.len() >= i + 4 {
                    green = Some([d[i + 2], d[i + 1], d[i], d[i + 3]]);
                }
            }
        }
        dropping |= sender.stats.dropping.load(Ordering::Relaxed);
    }
    let secs = t0.elapsed().as_secs_f64();
    let u1 = usage();
    let (_, dropped1) = recv.performance();
    let want = (secs * o.rate.fps()).round() as u64;
    r.line(format!(
        "     NDI: {got} frames received in {secs:.1} s (≈ {want} sent at {})",
        o.rate.label()
    ));
    r.check(
        got * 100 >= want * 98,
        format!("the receiver gets ≥ 98 % of the frames ({got} of ≈ {want})"),
    );
    r.check(
        dropped1 - dropped0 == 0,
        format!("NDI dropped no frames ({})", dropped1 - dropped0),
    );
    r.check(!dropping, "the sender never reported dropping".into());
    match green {
        // Information only: the NDI library's own decode to BGRA (on Apple, pure green comes out
        // as blue 9 although the raw values arrive exactly as sent; the raw check below counts).
        Some(g) => r.line(format!(
            "     green after NDI, decoded by the NDI library: {g:?}"
        )),
        None => r.check(false, "a full-size NDI frame arrived".into()),
    }
    raw_green(r, runtime, &name);
    let (mine, web) = cores(u0, u1, secs);
    drop(recv);
    drop(sender);
    drop(source);
    let (pm, pw) = peak.finish();
    r.line(format!(
        "     CPU: {mine:.2} cores (Kinetra, capture + SpeedHQ + receiver) + {web:.2} (WebKit); memory peak {pm:.0} + {pw:.0} = {:.0} MB",
        pm + pw
    ));
}

/// What pure green is as sent (our converter) and as it arrives raw (a second receiver asking for
/// UYVA as sent, decoded here with BT.709 limited range, the Windows probe's way), so a shift can be
/// told apart from the NDI library's own decode to BGRA (the check above).
fn raw_green(r: &mut Report, runtime: Arc<Runtime>, name: &str) {
    let mut sent = [0u8; 4];
    let ok = crate::core::frame_convert::convert(
        &[0, 255, 0, 255, 0, 255, 0, 255],
        8,
        2,
        1,
        PixelFormat::Uyvy,
        AlphaMode::Straight,
        [0, 0, 0],
        &mut sent,
    );
    if ok {
        r.line(format!(
            "     green as sent: Y {} Cb {} Cr {}",
            sent[1], sent[0], sent[2]
        ));
    }
    let recv = match Receiver::connect(runtime, name, true, Duration::from_secs(10)) {
        Ok(rx) => rx,
        Err(e) => {
            r.check(false, format!("a raw receiver finds the source: {e}"));
            return;
        }
    };
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(5) {
        let Ok(Some(v)) = recv.video(100) else {
            continue;
        };
        let f = &v.frame;
        if f.xres != W as i32 {
            continue;
        }
        if f.fourcc != super::ffi::FOURCC_UYVA && f.fourcc != super::ffi::FOURCC_UYVY {
            r.line(format!(
                "     raw receiver got fourcc {:#x}, not UYVA/UYVY",
                f.fourcc
            ));
            return;
        }
        let stride = f.line_stride_in_bytes.max(0) as usize;
        let q = 216 * stride + (960 / 2) * 4;
        let d = v.data();
        if d.len() < q + 4 {
            break;
        }
        let (cb, y, cr) = (d[q], d[q + 1], d[q + 2]);
        let u = (f32::from(cb) - 128.0) * 255.0 / 224.0;
        let w = (f32::from(cr) - 128.0) * 255.0 / 224.0;
        let yy = (f32::from(y) - 16.0) * 255.0 / 219.0;
        let c = |x: f32| x.round().clamp(0.0, 255.0) as u8;
        let rgb = [
            c(yy + 1.5748 * w),
            c(yy - 0.1873 * u - 0.4681 * w),
            c(yy + 1.8556 * u),
            255,
        ];
        r.line(format!("     green as received raw: Y {y} Cb {cb} Cr {cr}"));
        r.check(
            near(rgb, [0, 255, 0, 255]),
            format!(
                "the green box after NDI, raw UYVA decoded with BT.709: {:?}",
                &rgb[..3]
            ),
        );
        return;
    }
    r.check(false, "a full-size raw NDI frame arrived".into());
}

/// The Desktop folder for the app's `--ndi-probe` report.
pub fn desktop_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    let stamp = time::OffsetDateTime::now_utc().unix_timestamp();
    home.join("Desktop")
        .join(format!("Kinetra NDI probe {stamp}"))
}
