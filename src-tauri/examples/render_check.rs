//! Checks render jobs against the normal `/screen` page in WebView2 (#61): every built-in preset
//! and look, and graphics as they aired (a project's as-run copies), rendered through the real
//! render page and `core::render`, compared with the live renderer's page at the same times.
//!
//! `cargo run --example render_check -- --presets [--only <preset>[/<look>]] [--save <folder>]`
//! `cargo run --example render_check -- --graphic <project> <template> <rev> <x,y,w,h> <fit|reflow>
//!     <out ms> <name> --out <folder>`
//!
//! - The reference: the normal `/screen/ref` page (the live renderer, untouched) with one script
//!   added before it runs, which only stops the page's clock: at each sample it pauses every
//!   animation at the sample's time from when it started, draws the frame number row and says
//!   so. Timers the page sets after the take are held, so nothing leaves early.
//! - Samples: the start, the in-animation (frames 1, 2, 3, 5, 8, 12), the steady part (2 s), the
//!   out-animation (its first 6 frames). A sample passes when at most 0.2 % of the pixels differ
//!   by more than 8 in any channel.
//! - Each job runs twice: both runs must give the same PNGs, byte for byte.
//! - Known differences (`KNOWN_PAGE`, `KNOWN_RUNS`), accepted by the owner on 2026-12-27, pass
//!   only exactly as listed: a named look, named frames, and a cap on where and how much.
//! - `--graphic` also writes every PNG the job sends and its messages (`messages.txt`); `--save`
//!   writes both pictures of each failing sample.
//! - Needs the renderer built (`pnpm --dir renderer build`). Windows only; by hand, like
//!   `render_probe` (WebView2 and a graphics card). Nothing shows on screen. Exit code 1 if a
//!   check fails.

#[cfg(not(windows))]
fn main() {
    eprintln!("render_check: Windows only");
}

#[cfg(windows)]
fn main() {
    check::main();
}

#[cfg(windows)]
mod check {
    use std::collections::{BTreeMap, HashMap};
    use std::net::SocketAddr;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use kinetra_lib::core::as_run::copies;
    use kinetra_lib::core::frame_out::FrameRate;
    use kinetra_lib::core::live::{LayerLive, LiveState, ScreenLive};
    use kinetra_lib::core::live_hub::LiveHub;
    use kinetra_lib::core::model::{BrandKit, ScreenDoc, TemplateSource};
    use kinetra_lib::core::protocol::{ContentSizing, FieldType, Fields, Rect, ScreenInfo};
    use kinetra_lib::core::render::{
        script, Backend, Event, EventKind, Job, Out, Page, RenderError, Renderer,
    };
    use kinetra_lib::core::{presets, screens, templates};
    use kinetra_lib::render::{below_outputs, open_page, WindowsBackend};
    use kinetra_lib::server::{serve_with, AssetDir};

    const W: u32 = 1920;
    const H: u32 = 1080;
    const RATE: FrameRate = FrameRate { num: 25, den: 1 };
    const FRAME_MS: u64 = 40;
    /// The out in a preset's job (ms after the in).
    const OUT_MS: u64 = 3000;
    const IN_SAMPLES: [u64; 7] = [0, 1, 2, 3, 5, 8, 12];
    const STEADY: u64 = 50;
    const OUT_SAMPLES: [u64; 6] = [0, 1, 2, 3, 4, 5];
    const START_AT_US: u64 = 1_792_000_000_000_000;

    /// Stops the normal page's clock on request (see the module docs). The page's own code runs
    /// unchanged; only this script is added before it.
    const FREEZE_JS: &str = r#"(() => {
  const H = __H__;
  // The capture is one row taller (the frame number row): the page fits the screen to H, as a
  // browser source of the screen's size does.
  Object.defineProperty(window, "innerHeight", { configurable: true, get: () => H });
  const realST = window.setTimeout.bind(window);
  let held = false;
  window.setTimeout = function (f, ms, ...a) { return held ? 0 : realST(f, ms, ...a); };
  const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  const roots = () => { const out = []; const walk = (n) => { for (const e of n.querySelectorAll("*")) if (e.shadowRoot) { out.push(e.shadowRoot); walk(e.shadowRoot); } }; walk(document); return out; };
  const all = () => { const s = new Set(document.getAnimations()); for (const r of roots()) for (const a of r.getAnimations()) s.add(a); return [...s]; };
  const state = () => { for (const r of roots()) { const e = r.querySelector("[data-state]"); if (e && e.getRootNode().host.isConnected) return e.getAttribute("data-state"); } return null; };
  const phase = new Map();
  const post = (o) => chrome.webview.postMessage(JSON.stringify(o));
  const mark = (k) => {
    if (k == null) return;
    let c = document.getElementById("__kmark");
    if (!c) { c = document.createElement("canvas"); c.id = "__kmark"; c.width = 128; c.height = 1; c.style.cssText = `position:fixed;left:0;top:${H}px;width:128px;height:1px;z-index:2147483647`; document.documentElement.append(c); }
    const g = c.getContext("2d"); const d = g.createImageData(128, 1); const lo = k >>> 0;
    for (let i = 0; i < 64; i++) { const bit = i < 32 ? (lo >>> (31 - i)) & 1 : (~lo >>> (63 - i)) & 1; for (let j = 0; j < 2; j++) { const o = (i * 2 + j) * 4; d.data[o] = d.data[o + 1] = d.data[o + 2] = bit * 255; d.data[o + 3] = 255; } }
    g.putImageData(d, 0, 0);
  };
  const freeze = (k, ph, ms, outAt) => {
    for (const a of all()) {
      if (a.playState == "idle") continue;
      if (!phase.has(a)) phase.set(a, ph);
      const t = phase.get(a) == "in" && ph == "out" ? outAt + ms : ms;
      // Past its end it finishes, as on air (a paused one keeps its own compositor layer).
      if (t >= a.effect.getComputedTiming().endTime) { if (a.playState != "finished") a.finish(); continue; }
      a.pause();
      a.currentTime = t;
    }
    mark(k);
  };
  // Frozen in the same task the graphic goes in or out, as the render page does: a frame later
  // the compositor may already have moved a new animation, and the picture would depend on timing.
  let outAt = 0;
  const setAttr = Element.prototype.setAttribute;
  Element.prototype.setAttribute = function (n, v) {
    setAttr.call(this, n, v);
    if (n === "data-state") freeze(null, v === "out" ? "out" : "in", 0, outAt);
  };
  chrome.webview.addEventListener("message", async (e) => {
    const o = JSON.parse(e.data);
    if (o.t == "hold") { held = true; outAt = o.outAt; post({ t: "held" }); return; }
    if (o.t == "wait") {
      for (let i = 0; i < 600 && state() != o.state; i++) await new Promise((r) => realST(r, 10));
      if (o.state == "out") freeze(0, "out", 0, o.outAt);
      await document.fonts.ready;
      await frames();
      post({ t: "state", state: state() });
      return;
    }
    if (o.t == "freeze") { freeze(o.k, o.phase, o.ms, o.outAt); await frames(); post({ t: "drawn", k: o.k }); }
  });
})();"#;

    struct Ctx {
        hub: Arc<LiveHub>,
        base: String,
        data_dir: PathBuf,
        failed: bool,
        /// `--save <folder>`: a failing sample's two pictures go there.
        save_fails: Option<PathBuf>,
    }

    /// One graphic to check.
    struct Case {
        name: String,
        layer: LayerLive,
        out_ms: u64,
        /// Where its PNGs and messages go (`--graphic`).
        save: Option<PathBuf>,
    }

    /// Keeps every picture the job grabbed (straight BGRA), by frame.
    struct Keep {
        page: Box<dyn Page>,
        kept: Arc<Mutex<BTreeMap<u64, Vec<u8>>>>,
    }

    impl Page for Keep {
        fn post(&mut self, json: &str) -> Result<(), RenderError> {
            self.page.post(json)
        }
        fn recv(&mut self, t: Duration) -> Result<String, RenderError> {
            self.page.recv(t)
        }
        fn grab(&mut self, k: u64, t: Duration) -> Result<Vec<u8>, RenderError> {
            let p = self.page.grab(k, t)?;
            self.kept.lock().expect("kept").insert(k, p.clone());
            Ok(p)
        }
        fn encode_png(&mut self, w: u32, h: u32, bgra: &[u8]) -> Result<Vec<u8>, RenderError> {
            self.page.encode_png(w, h, bgra)
        }
    }

    fn arg(args: &[String], k: &str) -> Option<String> {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    }

    fn rect(s: &str) -> Option<Rect> {
        let n: Vec<i64> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        (n.len() == 4).then(|| Rect {
            x: n[0] as i32,
            y: n[1] as i32,
            w: n[2] as u32,
            h: n[3] as u32,
        })
    }

    /// The job's outs and pictures.
    struct Run {
        outs: Vec<Out>,
        kept: BTreeMap<u64, Vec<u8>>,
    }

    fn render(ctx: &Ctx, case: &Case) -> Result<Run, String> {
        let events = [
            Event {
                t_us: 0,
                kind: EventKind::In,
                opacity: None,
                values: Fields::new(),
            },
            Event {
                t_us: case.out_ms * 1000,
                kind: EventKind::Out,
                opacity: None,
                values: Fields::new(),
            },
        ];
        let s =
            script((W, H), case.layer.clone(), &events, 10_000_000).map_err(|e| e.to_string())?;
        let backend = WindowsBackend {
            base: ctx.base.clone(),
            data_dir: ctx.data_dir.clone(),
        };
        let kept = Arc::new(Mutex::new(BTreeMap::new()));
        let page = Box::new(Keep {
            page: backend.open(W, H).map_err(|e| e.to_string())?,
            kept: kept.clone(),
        });
        let mut r = Renderer::start(
            page,
            Job {
                width: W,
                height: H,
                rate: RATE,
                first_frame_us: 0,
                start_at_us: START_AT_US,
                script: s,
                from: 0,
                to: None,
            },
        )
        .map_err(|e| e.to_string())?;
        let mut outs = Vec::new();
        while let Some(o) = r.next_out().map_err(|e| e.to_string())? {
            outs.push(o);
        }
        drop(r);
        let kept = std::mem::take(&mut *kept.lock().expect("kept"));
        Ok(Run { outs, kept })
    }

    /// The picture of frame `k`: the last PNG the job sent at or before it (held frames repeat
    /// it); one drawn empty is transparent.
    fn at(run: &Run, k: u64) -> Option<Vec<u8>> {
        let mut f = 0u64;
        let mut last = None;
        for o in &run.outs {
            match o {
                Out::Png(_) => {
                    if f > k {
                        break;
                    }
                    last = Some(f);
                    f += 1;
                }
                Out::Hold { until } => f = *until,
                _ => {}
            }
        }
        let f = last?;
        Some(
            run.kept
                .get(&f)
                .cloned()
                .unwrap_or_else(|| vec![0; W as usize * H as usize * 4]),
        )
    }

    /// What the job sent, one line per out.
    fn messages(outs: &[Out]) -> String {
        let mut s = String::new();
        let mut k = 0u64;
        for o in outs {
            match o {
                Out::Png(p) => {
                    s.push_str(&format!("png {k} ({} bytes)\n", p.len()));
                    k += 1;
                }
                Out::Hold { until } => {
                    s.push_str(&format!("hold until {until}\n"));
                    k = *until;
                }
                Out::Warning { frame, message } => {
                    s.push_str(&format!("warning {frame}: {message}\n"))
                }
                Out::End { frames } => s.push_str(&format!("end {frames}\n")),
            }
        }
        s
    }

    /// Accepted differences from the normal page: (look, frame, the only rows that may differ by
    /// more than 8). ticker/corporate's strap edges sit at a fractional pixel and are smoothed
    /// differently there (edge alpha 16 against 31); its text lines up exactly.
    const KNOWN_PAGE: &[(&str, u64, &[usize])] =
        &[("ticker/corporate", 50, &[932, 933, 1002, 1003])];

    /// Accepted differences between two runs: (look, frames first..=last, at most this many
    /// pixels differing at all per frame, by at most this much, all within rows y0..=y1).
    /// Graphics-card rounding at single pixels, not timing (which frames varies from run to run);
    /// the messages may differ only in the PNGs' byte counts.
    type KnownRun = (&'static str, (u64, u64), usize, u8, (usize, usize));
    const KNOWN_RUNS: &[KnownRun] = &[
        ("lower-third/pill", (0, u64::MAX), 4, 4, (0, H as usize)),
        // Its out-animation (frames 75..=80), inside the strap.
        ("ticker/inline", (75, 80), 100, 24, (930, 1005)),
    ];

    /// Rows holding a pixel that differs by more than 8.
    fn rows_over(a: &[u8], b: &[u8]) -> Vec<usize> {
        let mut rows = Vec::new();
        for (i, (x, y)) in a
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0)
            .enumerate()
        {
            if (0..4).any(|c| x[c].abs_diff(y[c]) > 8) {
                let r = i / W as usize;
                if rows.last() != Some(&r) {
                    rows.push(r);
                }
            }
        }
        rows
    }

    /// Pixels differing at all, the largest difference, and the rows they span.
    fn any_diff(a: &[u8], b: &[u8]) -> (usize, u8, usize, usize) {
        let (mut n, mut max, mut lo, mut hi) = (0, 0u8, usize::MAX, 0);
        for (i, (x, y)) in a
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0)
            .enumerate()
        {
            let d = (0..4).map(|c| x[c].abs_diff(y[c])).max().unwrap_or(0);
            if d > 0 {
                n += 1;
                max = max.max(d);
                let r = i / W as usize;
                lo = lo.min(r);
                hi = hi.max(r);
            }
        }
        (n, max, lo, hi)
    }

    /// Message lines without the PNGs' byte counts.
    fn shape(m: &str) -> String {
        m.lines()
            .map(|l| l.split(" (").next().unwrap_or(l))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Pixels differing by more than 8 in any channel (share of all), and the largest difference.
    fn diff(a: &[u8], b: &[u8]) -> (f64, u8) {
        let mut n = 0usize;
        let mut max = 0u8;
        for (x, y) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
            let d = (0..4).map(|i| x[i].abs_diff(y[i])).max().unwrap_or(0);
            max = max.max(d);
            if d > 8 {
                n += 1;
            }
        }
        (n as f64 / (a.len() / 4).max(1) as f64, max)
    }

    fn send(page: &mut Box<dyn Page>, json: String) -> Result<String, String> {
        page.post(&json).map_err(|e| e.to_string())?;
        page.recv(Duration::from_secs(15))
            .map_err(|e| e.to_string())
    }

    /// The normal page's pictures at the samples (frame → BGRA).
    fn reference(
        ctx: &Ctx,
        case: &Case,
        samples: &[(u64, &str)],
    ) -> Result<HashMap<u64, Vec<u8>>, String> {
        let id = case.layer.id.clone();
        let mut layer = case.layer.clone();
        layer.on_air = false;
        ctx.hub.reset(LiveState {
            screens: vec![ScreenLive {
                info: ScreenInfo {
                    id: "ref".into(),
                    name: "Reference".into(),
                    width: W,
                    height: H,
                    background: "transparent".into(),
                },
                layers: vec![layer],
                preview: Default::default(),
            }],
            studio: false,
        });
        let js = FREEZE_JS.replace("__H__", &H.to_string());
        let url = format!("{}/screen/ref?audio=0", ctx.base);
        let mut page = open_page(&url, W, H, &ctx.data_dir, Some(js)).map_err(|e| e.to_string())?;
        // The page loads and gets its snapshot (off air) before the take.
        std::thread::sleep(Duration::from_millis(1500));
        ctx.hub.show("ref", &id).map_err(|e| e.to_string())?;
        send(&mut page, r#"{"t":"wait","state":"in"}"#.into())?;
        send(
            &mut page,
            format!(r#"{{"t":"hold","outAt":{}}}"#, case.out_ms),
        )?;
        let mut out = HashMap::new();
        let mut hidden = false;
        for &(k, ph) in samples {
            let ms = k * FRAME_MS;
            if ph == "out" && !hidden {
                ctx.hub.hide("ref", &id).map_err(|e| e.to_string())?;
                send(
                    &mut page,
                    format!(r#"{{"t":"wait","state":"out","outAt":{}}}"#, case.out_ms),
                )?;
                hidden = true;
            }
            let rel = if ph == "out" {
                ms.saturating_sub(case.out_ms)
            } else {
                ms
            };
            send(
                &mut page,
                format!(
                    r#"{{"t":"freeze","k":{k},"phase":"{ph}","ms":{rel},"outAt":{}}}"#,
                    case.out_ms
                ),
            )?;
            out.insert(
                k,
                page.grab(k, Duration::from_secs(10))
                    .map_err(|e| e.to_string())?,
            );
        }
        Ok(out)
    }

    fn check(ctx: &mut Ctx, case: &Case) {
        let fail = |ctx: &mut Ctx, m: String| {
            println!("  FAIL {}: {m}", case.name);
            ctx.failed = true;
        };
        let a = match render(ctx, case) {
            Ok(r) => r,
            Err(e) => return fail(ctx, format!("render: {e}")),
        };
        let b = match render(ctx, case) {
            Ok(r) => r,
            Err(e) => return fail(ctx, format!("second render: {e}")),
        };
        let pngs = |r: &Run| -> Vec<Vec<u8>> {
            r.outs
                .iter()
                .filter_map(|o| match o {
                    Out::Png(p) => Some(p.clone()),
                    _ => None,
                })
                .collect()
        };
        let mut same = messages(&a.outs) == messages(&b.outs) && pngs(&a) == pngs(&b);
        let mut known_runs = false;
        if !same {
            if let Some(&(_, (f0, f1), cap, top, (y0, y1))) =
                KNOWN_RUNS.iter().find(|k| k.0 == case.name)
            {
                let ok = shape(&messages(&a.outs)) == shape(&messages(&b.outs))
                    && a.kept.len() == b.kept.len()
                    && a.kept.iter().all(|(k, p)| match b.kept.get(k) {
                        Some(q) if p == q => true,
                        Some(q) => {
                            let (n, max, lo, hi) = any_diff(p, q);
                            (f0..=f1).contains(k) && n <= cap && max <= top && lo >= y0 && hi <= y1
                        }
                        None => false,
                    });
                if ok {
                    same = true;
                    known_runs = true;
                }
            }
        }
        if !same {
            // Where: the first line of messages that differs, and the frames whose pictures do.
            let (ma, mb) = (messages(&a.outs), messages(&b.outs));
            let line = ma
                .lines()
                .zip(mb.lines())
                .find(|(x, y)| x != y)
                .map(|(x, y)| format!("messages \"{x}\" / \"{y}\""))
                .unwrap_or_default();
            let mut frames = Vec::new();
            for (k, p) in &a.kept {
                if let Some(q) = b.kept.get(k) {
                    if p != q {
                        let (share, max) = diff(p, q);
                        frames.push(format!("{k} ({:.3} %, max {max})", share * 100.0));
                        if let (Some(dir), Ok(mut png)) =
                            (&ctx.save_fails, kinetra_lib::frames::png::Png::new())
                        {
                            let _ = std::fs::create_dir_all(dir);
                            let name = case.name.replace('/', "-");
                            for (run, pic) in [("run1", p), ("run2", q)] {
                                if let Ok(b) = png.encode(W, H, W * 4, pic) {
                                    let _ = std::fs::write(
                                        dir.join(format!("{name}-{k:03}-{run}.png")),
                                        b,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            frames.truncate(6);
            fail(
                ctx,
                format!(
                    "two runs of the same job differ: {line}; frames {}",
                    frames.join(", ")
                ),
            );
        }
        if let Some(dir) = &case.save {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(dir.join("messages.txt"), messages(&a.outs));
            let mut k = 0u64;
            for o in &a.outs {
                match o {
                    Out::Png(p) => {
                        let _ = std::fs::write(dir.join(format!("frame-{k:05}.png")), p);
                        k += 1;
                    }
                    Out::Hold { until } => k = *until,
                    _ => {}
                }
            }
        }
        let out_k = case.out_ms / FRAME_MS;
        let mut samples: Vec<(u64, &str)> = IN_SAMPLES.iter().map(|&k| (k, "in")).collect();
        if STEADY < out_k {
            samples.push((STEADY, "in"));
        }
        samples.extend(OUT_SAMPLES.iter().map(|&k| (out_k + k, "out")));
        let reference = match reference(ctx, case, &samples) {
            Ok(r) => r,
            Err(e) => return fail(ctx, format!("reference page: {e}")),
        };
        let mut worst = (0.0f64, 0u8, 0u64);
        let mut bad = Vec::new();
        for (k, _) in &samples {
            let (Some(r), Some(p)) = (reference.get(k), at(&a, *k)) else {
                bad.push(format!("frame {k}: no picture"));
                continue;
            };
            let (share, max) = diff(&p, r);
            if share > worst.0 {
                worst = (share, max, *k);
            }
            let known = KNOWN_PAGE.iter().any(|&(name, f, rows)| {
                name == case.name && f == *k && rows_over(&p, r).iter().all(|y| rows.contains(y))
            });
            if share > 0.002 && known {
                println!(
                    "  note {}: frame {k}: {:.2} % of pixels differ (max {max}), only in the known rows",
                    case.name,
                    share * 100.0
                );
            } else if share > 0.002 {
                bad.push(format!(
                    "frame {k}: {:.2} % of pixels differ (max {max})",
                    share * 100.0
                ));
                if let Some(dir) = &ctx.save_fails {
                    let name = case.name.replace('/', "-");
                    let _ = std::fs::create_dir_all(dir);
                    if let Ok(mut png) = kinetra_lib::frames::png::Png::new() {
                        for (what, pic) in [("render", &p), ("page", r)] {
                            if let Ok(b) = png.encode(W, H, W * 4, pic) {
                                let _ = std::fs::write(
                                    dir.join(format!("{name}-{k:03}-{what}.png")),
                                    b,
                                );
                            }
                        }
                    }
                }
            }
        }
        if bad.is_empty() {
            println!(
                "  ok   {}: {} samples match the normal page (worst frame {}: {:.3} %), two runs identical: {}",
                case.name,
                samples.len(),
                worst.2,
                worst.0 * 100.0,
                match (same, known_runs) {
                    (true, false) => "yes",
                    (true, true) => "yes, but for the known pixels",
                    _ => "NO",
                }
            );
        } else {
            fail(ctx, bad.join("; "));
        }
    }

    /// Every look of every built-in preset, placed as a new layer would be, with sample values.
    fn preset_cases(project: &Path, only: Option<&str>) -> Vec<Case> {
        let mut out = Vec::new();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../presets/templates");
        for info in presets::list() {
            let (want_p, want_v) = match only.map(|o| o.split_once('/').unwrap_or((o, ""))) {
                Some((p, v)) => (Some(p), (!v.is_empty()).then_some(v)),
                None => (None, None),
            };
            if want_p.is_some_and(|p| p != info.id) {
                continue;
            }
            let doc = match templates::create(
                project,
                &info.id,
                &TemplateSource::Preset {
                    preset_id: info.id.clone(),
                },
            ) {
                Ok(d) => d,
                Err(e) => {
                    println!("  skip {}: {e}", info.id);
                    continue;
                }
            };
            let Ok(Some(loaded)) = screens::load_template(project, &doc.id, false) else {
                println!("  skip {}: doesn't load", info.id);
                continue;
            };
            let mut values: serde_json::Map<String, serde_json::Value> =
                std::fs::read_to_string(samples.join(&info.id).join("sample.json"))
                    .ok()
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default();
            // Clocks and timers standing still: the two pages' clocks are not the same.
            for f in &loaded.meta.fields {
                match f.kind {
                    FieldType::Clock => {
                        values.insert(f.key.clone(), "12:00".into());
                    }
                    FieldType::Timer => {
                        values.insert(
                            f.key.clone(),
                            r#"{"run":false,"at":0,"base":600000,"dir":"down","end":"stop"}"#
                                .into(),
                        );
                    }
                    _ => {}
                }
            }
            // Where a new layer of it goes (the layout editor's rule).
            let (r, sizing) = screens::place_layer(loaded.meta.design.as_ref(), W, H);
            let sizing = match sizing {
                Some(ContentSizing::Fit) => "fit",
                _ => "reflow",
            };
            for v in &loaded.variants {
                if want_v.is_some_and(|w| w != v.id) {
                    continue;
                }
                let screen = serde_json::json!({
                    "id": "ref",
                    "schemaVersion": 1,
                    "name": "Reference",
                    "width": W,
                    "height": H,
                    "background": "transparent",
                    "layers": [{
                        "id": "l1",
                        "name": info.id,
                        "kind": "template",
                        "templateId": doc.id,
                        "rect": r,
                        "fields": values,
                        "vars": {},
                        "variant": v.id,
                        "sizing": sizing,
                    }],
                    "updatedAt": "2026-12-25T00:00:00Z",
                });
                let Ok(sdoc) = serde_json::from_value::<ScreenDoc>(screen) else {
                    println!("  skip {}/{}: screen", info.id, v.id);
                    continue;
                };
                let mut map = screens::TemplateMap::new();
                map.insert(doc.id.clone(), loaded.clone());
                let (plan, _) =
                    screens::plan(&sdoc, &map, &Default::default(), &BrandKit::default());
                let Some(lp) = plan.layers.into_iter().next() else {
                    println!("  skip {}/{}: no layer", info.id, v.id);
                    continue;
                };
                out.push(Case {
                    name: format!("{}/{}", info.id, v.id),
                    layer: LayerLive::from_plan(lp, 0),
                    out_ms: OUT_MS,
                    save: None,
                });
            }
        }
        out
    }

    pub fn main() {
        let args: Vec<String> = std::env::args().collect();
        below_outputs();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("tokio");
        let listener = rt
            .block_on(tokio::net::TcpListener::bind(SocketAddr::from((
                [127, 0, 0, 1],
                0,
            ))))
            .expect("bind");
        let port = listener.local_addr().expect("port").port();
        let hub = Arc::new(LiveHub::default());
        let (stop, rx) = tokio::sync::oneshot::channel::<()>();
        let h2 = hub.clone();
        rt.spawn(async move {
            let shutdown = async move {
                let _ = rx.await;
            };
            if let Err(e) = serve_with(listener, h2, AssetDir::default(), None, shutdown).await {
                eprintln!("server: {e}");
            }
        });
        let tmp = tempfile::tempdir().expect("temp");
        let mut ctx = Ctx {
            hub,
            base: format!("http://127.0.0.1:{port}"),
            data_dir: tmp.path().join("webview"),
            failed: false,
            save_fails: arg(&args, "--save").map(PathBuf::from),
        };
        let mut cases = Vec::new();
        if let Some(i) = args.iter().position(|a| a == "--graphic") {
            let g = &args[i + 1..];
            if g.len() < 7 {
                eprintln!(
                    "--graphic <project> <template> <rev> <x,y,w,h> <fit|reflow> <out ms> <name>"
                );
                std::process::exit(2);
            }
            let Some(copy) = copies::load(Path::new(&g[0]), &g[1], &g[2]) else {
                eprintln!("no as-run copy of {} {} in {}", g[1], g[2], g[0]);
                std::process::exit(2);
            };
            let mut layer = LayerLive::new("l1", &g[6], copy.def.clone());
            layer.vars = copy.vars.clone();
            layer.variant = copy.variant.clone();
            layer.rect = rect(&g[3]);
            layer.sizing = if g[4] == "fit" {
                ContentSizing::Fit
            } else {
                ContentSizing::Reflow
            };
            let out = arg(&args, "--out").map(PathBuf::from);
            cases.push(Case {
                name: g[6].clone(),
                layer,
                out_ms: g[5].parse().unwrap_or(OUT_MS),
                save: out.map(|o| o.join(&g[6])),
            });
        }
        if args.iter().any(|a| a == "--presets") {
            let project = tmp.path().join("project");
            std::fs::create_dir_all(&project).expect("project");
            cases.extend(preset_cases(&project, arg(&args, "--only").as_deref()));
        }
        if cases.is_empty() {
            eprintln!("render_check: give --presets and/or --graphic (see the file's docs)");
            std::process::exit(2);
        }
        println!("render_check: {} graphics, 25p, {W}×{H}", cases.len());
        for c in &cases {
            check(&mut ctx, c);
        }
        let _ = stop.send(());
        println!("{}", if ctx.failed { "FAILED" } else { "all ok" });
        std::process::exit(i32::from(ctx.failed));
    }
}
