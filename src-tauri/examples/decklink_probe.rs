//! DeckLink output memory probe (Windows developer machines; never in CI; needs no card and no
//! Desktop Video): the real frame pipeline (page → GPU capture → BGRA → `DeckLinkSender`) into a
//! stand-in card that holds real frame buffers, like Desktop Video's `CreateVideoFrame` does in
//! Kinetra's process, and completes one frame per card frame. Nothing appears on screen.
//!
//! ```text
//! cargo run --example decklink_probe -- [--mode 1080p50|1080i50|2160p50|…] [--outputs 1|2] [--secs N] [--check]
//! ```
//!
//! The report gives the DeckLink memory budget (`core::decklink::memory_budget_mb`) beside each
//! playing step and whether it was kept, and the colors of a pure green and a pure red block as
//! they reached the card; `--check` exits with an error when a step is over or a color is off
//! by more than 3.
//!
//! Prints one JSON report: private memory of this process and of the capture's WebView2
//! processes before, while playing and after stopping, and the sender's counters.
//!
//! `--timing [--secs N]` instead checks the sender's timing against the shared stand-in card
//! (`decklink::stand_in`, which times its own clock) for N seconds per case (default 60): a
//! generated picture every tick (1080p50), on 2 of 3 ticks (1080p50, 1080i50), one that stops
//! right after a 1080i frame's first field, and the page capture (1080p50, 1080i50). It reports
//! the card's own run-outs, its clock's lateness, repeats and the lowest queue; with the card's
//! clock on time any run-out fails it.

#[cfg(not(windows))]
fn main() {
    eprintln!("decklink_probe runs on Windows only");
}

#[cfg(windows)]
fn main() {
    if let Err(e) = probe::main() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod probe {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use kinetra_lib::core::decklink::memory_budget_mb;
    use kinetra_lib::core::frame_out::{AlphaMode, PixelFormat};
    use kinetra_lib::core::model::{
        DeckLinkDevice, DeckLinkKeying, DeckLinkMode, DeckLinkReference,
    };
    use kinetra_lib::decklink::stand_in::{GeneratedSource, StandInBackend};
    use kinetra_lib::decklink::{
        Backend, BackendError, CardFrame, Completion, DeckLinkSender, OnChanged, OnCompleted, Port,
        PortConfig, PortInfo, SenderConfig, SenderStats, Watch,
    };
    use kinetra_lib::frames::clock::Pacing;
    use kinetra_lib::frames::{Adapter, FrameSource, Outlet, Page, SourceConfig};
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::*;

    fn arg(args: &[String], k: &str) -> Option<String> {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    }

    /// Transparent page with a moving bar, a 50 % block and pure green / red blocks (changes every
    /// frame).
    const PAGE: &str = r#"<!doctype html><html><head><style>
html,body{margin:0;background:transparent;overflow:hidden}
#r{position:absolute;left:10%;top:10%;width:20%;height:20%;background:rgba(255,0,0,0.5)}
#g{position:absolute;left:10%;top:40%;width:15%;height:15%;background:rgb(0,255,0)}
#p{position:absolute;left:30%;top:40%;width:15%;height:15%;background:rgb(255,0,0)}
#m{position:absolute;left:0;top:80%;width:10%;height:8%;background:#1e90ff;will-change:transform}
</style></head><body><div id="r"></div><div id="g"></div><div id="p"></div><div id="m"></div><script>
const m=document.getElementById('m');
function f(t){m.style.transform=`translateX(${(t/4)%(innerWidth*0.9)}px)`;requestAnimationFrame(f)}
requestAnimationFrame(f);
</script></body></html>"#;

    // ---------------------------------------------------------------------------------------------
    // A stand-in card: real buffers (as many as the sender asks for), one completion per frame.

    /// The last completed frame's RGB at the green and the red block's centers.
    static SEEN: Mutex<Option<([u8; 3], [u8; 3])>> = Mutex::new(None);

    struct Card {
        width: u32,
        height: u32,
        period: Duration,
        frames_max: usize,
        pool: Mutex<Vec<Slot>>,
        queued: Mutex<VecDeque<usize>>,
        started: AtomicBool,
        stop: AtomicBool,
        completed: OnCompleted,
    }

    /// A card frame: its memory, held by the sender, schedulings queued.
    struct Slot(Box<[u8]>, bool, u32);

    struct ProbePort(Arc<Card>);

    impl Port for ProbePort {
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
            let mut pool = c.pool.lock().unwrap();
            let i = match pool.iter().position(|f| !f.1 && f.2 == 0) {
                Some(i) => i,
                None if pool.len() < c.frames_max => {
                    pool.push(Slot(
                        vec![0u8; row * c.height as usize].into_boxed_slice(),
                        false,
                        0,
                    ));
                    pool.len() - 1
                }
                None => return Err(BackendError::Busy),
            };
            let f = &mut pool[i];
            f.1 = true;
            Ok(CardFrame {
                handle: i,
                data: f.0.as_mut_ptr(),
                len: f.0.len(),
                row_bytes: row,
            })
        }
        fn schedule(&mut self, frame: &CardFrame) -> Result<(), BackendError> {
            self.0.pool.lock().unwrap()[frame.handle].2 += 1;
            self.0.queued.lock().unwrap().push_back(frame.handle);
            Ok(())
        }
        fn release(&mut self, frame: &CardFrame) {
            self.0.pool.lock().unwrap()[frame.handle].1 = false;
        }
        fn resync(&mut self, _: u32) -> Result<(), BackendError> {
            Ok(())
        }
        fn start(&mut self) -> Result<(), BackendError> {
            let c = self.0.clone();
            c.started.store(true, Ordering::SeqCst);
            std::thread::spawn(move || {
                let t0 = Instant::now();
                let mut n = 0u32;
                while !c.stop.load(Ordering::SeqCst) {
                    n += 1;
                    let at = t0 + c.period * n;
                    if let Some(d) = at.checked_duration_since(Instant::now()) {
                        std::thread::sleep(d);
                    }
                    let done = c.queued.lock().unwrap().pop_front();
                    if let Some(h) = done {
                        let mut pool = c.pool.lock().unwrap();
                        pool[h].2 -= 1;
                        let (w, hh) = (c.width as usize, c.height as usize);
                        let px = |fx: f64| {
                            let (x, y) = ((w as f64 * fx) as usize, (hh as f64 * 0.475) as usize);
                            let o = (y * w + x) * 4;
                            let b = &pool[h].0;
                            [b[o + 2], b[o + 1], b[o]]
                        };
                        *SEEN.lock().unwrap() = Some((px(0.175), px(0.375)));
                        drop(pool);
                        (c.completed)(Completion::Completed);
                    }
                }
            });
            Ok(())
        }
        fn buffered(&self) -> Result<u32, BackendError> {
            Ok(self.0.queued.lock().unwrap().len() as u32)
        }
        fn reference(&self) -> DeckLinkReference {
            DeckLinkReference::None
        }
    }

    impl Drop for ProbePort {
        fn drop(&mut self) {
            self.0.stop.store(true, Ordering::SeqCst);
        }
    }

    struct ProbeBackend;
    struct NoWatch;
    impl Watch for NoWatch {}

    impl Backend for ProbeBackend {
        fn api_version(&self) -> Result<String, BackendError> {
            Ok("probe".into())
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
            let fps = config.mode.frame_rate().fps();
            Ok(Box::new(ProbePort(Arc::new(Card {
                width,
                height,
                period: Duration::from_secs_f64(1.0 / fps),
                frames_max: config.frames_max as usize,
                pool: Mutex::new(Vec::new()),
                queued: Mutex::new(VecDeque::new()),
                started: AtomicBool::new(false),
                stop: AtomicBool::new(false),
                completed,
            }))))
        }
        fn watch(&self, _: OnChanged) -> Result<Box<dyn Watch>, BackendError> {
            Ok(Box::new(NoWatch))
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Memory

    fn private_mb_of(pid: u32) -> f64 {
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return 0.0;
            };
            let mut m = PROCESS_MEMORY_COUNTERS_EX {
                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
                ..Default::default()
            };
            let _ =
                GetProcessMemoryInfo(h, (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast(), m.cb);
            let _ = CloseHandle(h);
            m.PrivateUsage as f64 / 1_048_576.0
        }
    }

    /// The msedgewebview2 processes under this process (browser, renderer, GPU, utility).
    fn webview_pids() -> Vec<u32> {
        let me = std::process::id();
        let mut procs = Vec::new();
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return Vec::new();
            };
            let mut e = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    let n = e
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(e.szExeFile.len());
                    let name = String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase();
                    procs.push((e.th32ProcessID, e.th32ParentProcessID, name));
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        let mut tree = vec![me];
        let mut out = Vec::new();
        loop {
            let more: Vec<u32> = procs
                .iter()
                .filter(|(p, parent, n)| {
                    tree.contains(parent) && !tree.contains(p) && n == "msedgewebview2.exe"
                })
                .map(|(p, _, _)| *p)
                .collect();
            if more.is_empty() {
                break;
            }
            tree.extend(&more);
            out.extend(more);
        }
        out
    }

    fn snapshot(step: &str) -> String {
        let me = private_mb_of(std::process::id());
        let wv: f64 = webview_pids().into_iter().map(private_mb_of).sum();
        format!(
            r#"{{"step":"{step}","processMb":{me:.1},"webview2Mb":{wv:.1},"totalMb":{:.1}}}"#,
            me + wv
        )
    }

    /// How a timing case gets its pictures.
    enum Feed {
        /// A generated picture on `.0` of every `.1` ticks, no more after `.2` of them.
        Generated(u32, u32, Option<u64>),
        /// The page, captured on the GPU (the Windows output path).
        Capture,
    }

    fn timing(args: &[String]) -> Result<(), String> {
        let secs: u64 = arg(args, "--secs")
            .and_then(|s| s.parse().ok())
            .unwrap_or(60);
        let warm = Duration::from_secs(3);
        // 101 pictures: two seconds at 1080i50's field rate, the last one a frame's first field.
        let cases = [
            (
                "1080p50, generated every tick",
                DeckLinkMode::Hd1080p50,
                Feed::Generated(1, 1, None),
            ),
            (
                "1080p50, generated on 2 of 3 ticks",
                DeckLinkMode::Hd1080p50,
                Feed::Generated(2, 3, None),
            ),
            (
                "1080i50, generated on 2 of 3 ticks",
                DeckLinkMode::Hd1080i50,
                Feed::Generated(2, 3, None),
            ),
            (
                "1080i50, stops drawing right after a first field",
                DeckLinkMode::Hd1080i50,
                Feed::Generated(1, 1, Some(101)),
            ),
            (
                "1080p50, page capture",
                DeckLinkMode::Hd1080p50,
                Feed::Capture,
            ),
            (
                "1080i50, page capture",
                DeckLinkMode::Hd1080i50,
                Feed::Capture,
            ),
        ];
        let mut fails = Vec::new();
        for (name, mode, feed) in cases {
            let (w, h) = mode.size();
            let backend = StandInBackend::new(Vec::new());
            let stats = Arc::new(SenderStats::default());
            let pacing = Pacing::Card {
                ticks: stats.card.clone(),
                per_frame: mode.captures_per_frame(),
            };
            let (source, outlet, generated) = match feed {
                Feed::Capture => {
                    let source = FrameSource::start_paced(
                        SourceConfig {
                            page: Page::Html(PAGE.into()),
                            width: w,
                            height: h,
                            rate: mode.capture_rate(),
                            format: PixelFormat::Bgra,
                            alpha: AlphaMode::Straight,
                            background: [0, 0, 0],
                            data_dir: std::env::temp_dir().join("kinetra-decklink-probe-webview"),
                            adapter: Adapter::Primary,
                            follow_page: true,
                            browser_args: None,
                            language: None,
                        },
                        pacing,
                        None,
                    )
                    .map_err(|e| format!("{name}: {e}"))?;
                    std::thread::sleep(Duration::from_secs(3));
                    let outlet = source.subscribe_direct();
                    (Some(source), outlet, None)
                }
                Feed::Generated(a, b, last) => {
                    // A 50 % red picture, premultiplied, at the mode's size.
                    let px = (w * h) as usize;
                    let picture: Vec<u8> = [0u8, 0, 128, 128].repeat(px);
                    let outlet = Arc::new(Outlet::direct());
                    let g = GeneratedSource::start_until(
                        outlet.clone(),
                        mode,
                        stats.card.clone(),
                        Arc::new(picture),
                        AlphaMode::Straight,
                        (a, b),
                        last,
                    )?;
                    (None, outlet, Some(g))
                }
            };
            let sender = DeckLinkSender::start(
                backend.clone(),
                "stand-in".into(),
                SenderConfig::new(mode, DeckLinkKeying::None, 255),
                outlet.clone(),
                stats.clone(),
                Arc::new(|| {}),
                Arc::new(|| eprintln!("sender failed")),
            )
            .map_err(|e| format!("{name}: {e}"))?;
            std::thread::sleep(warm);
            let n = |a: &std::sync::atomic::AtomicU64| a.load(Ordering::Relaxed);
            let (p0, r0, u0) = (backend.played(), n(&stats.repeated), n(&stats.underruns));
            backend.reset_timing();
            let t0 = Instant::now();
            std::thread::sleep(Duration::from_secs(secs));
            let took = t0.elapsed().as_secs_f64();
            let t = backend.timing();
            let played = backend.played() - p0;
            let fps = mode.frame_rate();
            let period_ms = 1000.0 * f64::from(fps.den) / f64::from(fps.num);
            println!(
                "{name}: {played} frames played in {took:.1} s ({:.2}/s); the card ran out {} times of {} ticks; its clock: latest {:.2} ms, {} ticks more than a frame ({period_ms:.0} ms) late; repeats {}; lowest queue {}; the sender's longest gap {:.1} ms; sender underruns {}",
                played as f64 / took,
                t.empty,
                t.ticks,
                t.max_late_us as f64 / 1000.0,
                t.late_ticks,
                n(&stats.repeated) - r0,
                t.min_queue.map_or("-".into(), |q| q.to_string()),
                t.max_sender_gap_us as f64 / 1000.0,
                n(&stats.underruns) - u0,
            );
            for e in &t.empties {
                println!(
                    "  ran out: queue left before {}, this tick {:.2} ms late, the sender looked {:.1} ms and scheduled {:.1} ms before",
                    e.queue_before,
                    e.tick_late_us as f64 / 1000.0,
                    e.since_look_us as f64 / 1000.0,
                    e.since_schedule_us as f64 / 1000.0
                );
            }
            if t.empty > 0 {
                fails.push(format!("{name}: ran out {} times", t.empty));
            }
            drop(sender);
            if let Some(s) = source {
                s.unsubscribe(&outlet);
            }
            drop(generated);
            std::thread::sleep(Duration::from_millis(500));
        }
        if fails.is_empty() {
            println!("ok: the card never ran out");
            Ok(())
        } else {
            Err(fails.join("; "))
        }
    }

    pub fn main() -> Result<(), String> {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--timing") {
            return timing(&args);
        }
        let mode_name = arg(&args, "--mode").unwrap_or_else(|| "1080p50".into());
        let mode: DeckLinkMode = serde_json::from_str(&format!("\"{mode_name}\""))
            .map_err(|_| format!("unknown --mode {mode_name}"))?;
        let outputs: usize = arg(&args, "--outputs")
            .and_then(|s| s.parse().ok())
            .unwrap_or(1);
        let secs: u64 = arg(&args, "--secs")
            .and_then(|s| s.parse().ok())
            .unwrap_or(10);
        let backend: Arc<dyn Backend> = Arc::new(ProbeBackend);
        let mut steps = vec![snapshot("start")];
        let mut over = Vec::new();
        let mut running = Vec::new();
        for i in 0..outputs {
            let stats = Arc::new(SenderStats::default());
            let (w, h) = mode.size();
            let source = FrameSource::start_paced(
                SourceConfig {
                    page: Page::Html(PAGE.into()),
                    width: w,
                    height: h,
                    rate: mode.capture_rate(),
                    format: PixelFormat::Bgra,
                    alpha: AlphaMode::Straight,
                    background: [0, 0, 0],
                    data_dir: std::env::temp_dir().join("kinetra-decklink-probe-webview"),
                    adapter: Adapter::Primary,
                    follow_page: true,
                    browser_args: None,
                    language: None,
                },
                Pacing::Card {
                    ticks: stats.card.clone(),
                    per_frame: mode.captures_per_frame(),
                },
                None,
            )
            .map_err(|e| e.to_string())?;
            std::thread::sleep(Duration::from_secs(3));
            steps.push(snapshot(&format!(
                "output {} capture started, no card yet",
                i + 1
            )));
            let outlet = source.subscribe_direct();
            let sender = DeckLinkSender::start(
                backend.clone(),
                format!("probe-{i}"),
                SenderConfig::new(mode, DeckLinkKeying::None, 255),
                outlet.clone(),
                stats.clone(),
                Arc::new(|| {}),
                Arc::new(|| eprintln!("sender failed")),
            )
            .map_err(|e| e.to_string())?;
            std::thread::sleep(Duration::from_secs(secs));
            let me = private_mb_of(std::process::id());
            let wv: f64 = webview_pids().into_iter().map(private_mb_of).sum();
            let total = me + wv;
            let budget = memory_budget_mb(mode, i + 1);
            if budget.is_some_and(|b| total > b) {
                over.push(format!("{} output(s): {total:.0} MB", i + 1));
            }
            steps.push(format!(
                r#"{{"step":"{} output(s) playing {mode_name}","processMb":{me:.1},"webview2Mb":{wv:.1},"totalMb":{total:.1},"budgetMb":{},"withinBudget":{}}}"#,
                i + 1,
                budget.map_or("null".into(), |b| format!("{b:.0}")),
                budget.map_or("null".into(), |b| (total <= b).to_string()),
            ));
            running.push((source, outlet, sender, stats));
        }
        let counters: Vec<String> = running
            .iter()
            .map(|(_, _, _, s)| {
                format!(
                    r#"{{"scheduled":{},"repeated":{},"skipped":{},"late":{},"dropped":{},"underruns":{}}}"#,
                    s.scheduled.load(Ordering::Relaxed),
                    s.repeated.load(Ordering::Relaxed),
                    s.skipped.load(Ordering::Relaxed),
                    s.late.load(Ordering::Relaxed),
                    s.dropped.load(Ordering::Relaxed),
                    s.underruns.load(Ordering::Relaxed),
                )
            })
            .collect();
        for (source, outlet, sender, _) in running {
            drop(sender);
            source.unsubscribe(&outlet);
            drop(source);
        }
        std::thread::sleep(Duration::from_secs(3));
        steps.push(snapshot("stopped"));
        let (w, h) = mode.size();
        let frame = PixelFormat::Bgra.frame_bytes(w, h) as f64 / 1_048_576.0;
        let near = |c: [u8; 3], t: [u8; 3]| c.iter().zip(t).all(|(a, b)| a.abs_diff(b) <= 3);
        let seen = *SEEN.lock().unwrap();
        let colors_ok = seen.is_some_and(|(g, r)| near(g, [0, 255, 0]) && near(r, [255, 0, 0]));
        let colors = seen.map_or("null".to_string(), |(g, r)| {
            format!(r#"{{"green":{g:?},"red":{r:?},"ok":{colors_ok}}}"#)
        });
        println!(
            r#"{{"mode":"{mode_name}","outputs":{outputs},"bgraFrameMb":{frame:.1},"steps":[{}],"senders":[{}],"colors":{colors}}}"#,
            steps.join(","),
            counters.join(",")
        );
        if args.iter().any(|a| a == "--check") {
            if !colors_ok {
                over.push(format!("pure green / red reached the card wrong: {colors}"));
            }
            if !over.is_empty() {
                return Err(format!("check failed: {}", over.join(", ")));
            }
        }
        Ok(())
    }
}
