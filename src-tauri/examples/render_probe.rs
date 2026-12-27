//! Measures and checks the render path (render jobs for editing tools) end to end on this
//! computer: the real render page (`?render=1`) in its own browser (Windows: a WebView2
//! environment captured on the GPU; macOS: a WKWebView behind the desktop picture, captured with
//! WebKit snapshots), converted to straight alpha and written as PNGs, driven by `core::render`.
//!
//! `cargo run --example render_probe [-- --out <folder>] [--seconds N]`
//!
//! - Needs the renderer built (`pnpm --dir renderer build`); serves it from its own output
//!   server on a free loopback port. Nothing shows on screen (the capture's window is
//!   off-screen and never shown on Windows, behind the desktop picture on macOS).
//! - Checks: the 400 ms slide is at exactly 200 ms on frame 5 at 25p, a 50 % white box is
//!   (255, 255, 255, 128) ± 1, the same job twice gives byte-identical PNGs, the graphic at rest
//!   is held (not rendered).
//! - Measures: frames a second and ms a frame with something moving on every frame (1080p50,
//!   `--seconds`, default 10), PNG sizes, and memory (this process + its browser's processes).
//! - `--out` writes the first job's PNGs there (`frame-00000.png`, …); nothing is written
//!   otherwise. Exit code 1 if a check fails.
//! - `--wait SECONDS` (e.g. 960 = 16 minutes) adds a slow client: a job with a hold, an update
//!   and an out-animation of 20 frames stops right after its first hold for that long (as while
//!   waiting for acks), then goes on; every PNG must match the same job rendered without the wait,
//!   byte for byte.
//!
//! By hand (Windows: needs WebView2 and a graphics card, like `ndi_probe`), or on a macOS runner
//! with `.github/workflows/macos-render.yml` (started by hand) or a tester's Mac (macOS 14+).

#[cfg(not(any(windows, target_os = "macos")))]
fn main() {
    eprintln!("render_probe: rendering needs Windows or macOS");
}

#[cfg(windows)]
fn main() {
    probe::main();
}

/// macOS: AppKit and WebKit need the main thread's run loop, so the probe runs on its own
/// thread while the main thread serves the run loop until it's done.
#[cfg(target_os = "macos")]
fn main() {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let d2 = done.clone();
    // SAFETY: AppKit set up on the main thread before anything else uses it.
    unsafe {
        let app: Retained<AnyObject> = msg_send![
            AnyClass::get(c"NSApplication").expect("AppKit"),
            sharedApplication
        ];
        // NSApplicationActivationPolicyAccessory: no Dock icon, no menu bar.
        let _: bool = msg_send![&*app, setActivationPolicy: 1isize];
    }
    std::thread::spawn(move || {
        probe::main();
        d2.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    while !done.load(std::sync::atomic::Ordering::SeqCst) {
        objc2::rc::autoreleasepool(|_| unsafe {
            let date: Retained<AnyObject> = msg_send![
                AnyClass::get(c"NSDate").expect("Foundation"),
                dateWithTimeIntervalSinceNow: 0.02f64
            ];
            let rl: Retained<AnyObject> = msg_send![
                AnyClass::get(c"NSRunLoop").expect("Foundation"),
                currentRunLoop
            ];
            let _: () = msg_send![&*rl, runUntilDate: &*date];
        });
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod probe {
    use std::collections::HashMap;
    use std::net::SocketAddr;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use kinetra_lib::core::frame_out::FrameRate;
    use kinetra_lib::core::live::{FieldDef, LayerLive, TemplateDef};
    use kinetra_lib::core::live_hub::LiveHub;
    use kinetra_lib::core::protocol::{FieldType, Fields};
    use kinetra_lib::core::render::{
        script, Backend, Event, EventKind, Job, Out, Page, RenderError, Renderer, DEFAULT_HOLD_US,
    };
    #[cfg(windows)]
    use kinetra_lib::render::{below_outputs, WindowsBackend};
    #[cfg(target_os = "macos")]
    use kinetra_lib::render_mac::{below_outputs, MacBackend};
    use kinetra_lib::server::{serve_with, AssetDir};
    #[cfg(windows)]
    use windows::Win32::Foundation::CloseHandle;
    #[cfg(windows)]
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    #[cfg(windows)]
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    #[cfg(windows)]
    use windows::Win32::System::Threading::*;

    const W: u32 = 1920;
    const H: u32 = 1080;

    fn arg(args: &[String], k: &str) -> Option<String> {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    }

    /// [`template`] at rest with an out-animation: the slide goes on to 800 px in 800 ms.
    fn template_with_out() -> TemplateDef {
        let mut t = template(false);
        t.css.push_str(
            ".root[data-state=\"out\"] .slide{animation:o 800ms linear both}\
             @keyframes o{from{transform:translateX(400px)}to{transform:translateX(800px)}}",
        );
        t
    }

    /// A slide (400 ms, linear, 0 → 400 px), a 50 % white box and a text, on a transparent page.
    fn template(endless: bool) -> TemplateDef {
        let slide = if endless {
            "animation:s 1s linear infinite"
        } else {
            "animation:s 400ms linear both"
        };
        TemplateDef {
            html: r#"<div class="root"><div class="slide"></div><div class="half"></div><div class="t">{{name}}</div></div>"#.into(),
            css: format!(
                ".root{{position:absolute;inset:0}}\
                 .slide{{position:absolute;left:0;top:100px;width:100px;height:100px;background:#f00;{slide}}}\
                 @keyframes s{{from{{transform:translateX(0)}}to{{transform:translateX(400px)}}}}\
                 .half{{position:absolute;left:600px;top:100px;width:100px;height:100px;background:rgba(255,255,255,.5)}}\
                 .t{{position:absolute;left:800px;top:100px;font:48px sans-serif;color:#fff}}"
            ),
            motion_css: String::new(),
            fields: vec![FieldDef {
                key: "name".into(),
                label: "Name".into(),
                kind: FieldType::Text,
                default: String::new(),
                ..Default::default()
            }],
            design: None,
            template_id: Some("probe".into()),
        }
    }

    fn event(t_us: u64, kind: EventKind) -> Event {
        named(t_us, kind, "Ingrid Vale")
    }

    fn named(t_us: u64, kind: EventKind, name: &str) -> Event {
        Event {
            t_us,
            kind,
            opacity: None,
            values: Fields::from([("name".to_string(), name.to_string())]),
        }
    }

    /// Keeps the grabbed pictures of some frames (straight BGRA).
    struct Spy {
        page: Box<dyn Page>,
        keep: Vec<u64>,
        kept: Arc<Mutex<HashMap<u64, Vec<u8>>>>,
    }

    impl Page for Spy {
        fn post(&mut self, json: &str) -> Result<(), RenderError> {
            self.page.post(json)
        }
        fn recv(&mut self, t: Duration) -> Result<String, RenderError> {
            self.page.recv(t)
        }
        fn grab(&mut self, k: u64, t: Duration) -> Result<Vec<u8>, RenderError> {
            let p = self.page.grab(k, t)?;
            if self.keep.contains(&k) {
                self.kept.lock().unwrap().insert(k, p.clone());
            }
            Ok(p)
        }
        fn encode_png(&mut self, w: u32, h: u32, b: &[u8]) -> Result<Vec<u8>, RenderError> {
            self.page.encode_png(w, h, b)
        }
    }

    struct Run {
        outs: Vec<Out>,
        drawn: u64,
        secs: f64,
    }

    fn render(
        page: Box<dyn Page>,
        rate: FrameRate,
        endless: bool,
        events: &[Event],
        to: Option<u64>,
    ) -> Run {
        render_with(page, rate, template(endless), events, to, None)
    }

    /// [`render`] with a template, stopping for `pause` right after the first hold (a client
    /// that takes that long to ack it).
    fn render_with(
        page: Box<dyn Page>,
        rate: FrameRate,
        def: TemplateDef,
        events: &[Event],
        to: Option<u64>,
        mut pause: Option<Duration>,
    ) -> Run {
        let layer = LayerLive::new("l1", "Probe", def);
        let s = script((W, H), layer, events, DEFAULT_HOLD_US).expect("script");
        let t = Instant::now();
        let mut r = Renderer::start(
            page,
            Job {
                width: W,
                height: H,
                rate,
                first_frame_us: 0,
                start_at_us: 1_792_000_000_000_000,
                script: s,
                from: 0,
                to,
            },
        )
        .expect("start");
        let mut outs = Vec::new();
        while let Some(o) = r.next_out().expect("render") {
            let hold = matches!(o, Out::Hold { .. });
            outs.push(o);
            if let (true, Some(p)) = (hold, pause.take()) {
                println!(
                    "     waiting {} s after the hold, like a slow client …",
                    p.as_secs()
                );
                std::thread::sleep(p);
            }
        }
        Run {
            outs,
            drawn: r.stats.drawn,
            secs: t.elapsed().as_secs_f64(),
        }
    }

    fn pngs(outs: &[Out]) -> Vec<&Vec<u8>> {
        outs.iter()
            .filter_map(|o| match o {
                Out::Png(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    fn px(p: &[u8], x: u32, y: u32) -> [u8; 4] {
        let i = ((y * W + x) * 4) as usize;
        [p[i], p[i + 1], p[i + 2], p[i + 3]]
    }

    #[cfg(windows)]
    fn process_tree(root: u32) -> Vec<u32> {
        let mut pairs = Vec::new();
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return vec![root];
            };
            let mut e = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    pairs.push((e.th32ProcessID, e.th32ParentProcessID));
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        let mut out = vec![root];
        let mut i = 0;
        while i < out.len() {
            let p = out[i];
            out.extend(
                pairs
                    .iter()
                    .filter(|(_, parent)| *parent == p)
                    .map(|(c, _)| *c),
            );
            i += 1;
        }
        out
    }

    #[cfg(windows)]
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

    /// (this process, its WebView2 processes) in MB.
    #[cfg(windows)]
    fn memory() -> (f64, f64) {
        let me = std::process::id();
        let tree = process_tree(me);
        let web: f64 = tree.iter().skip(1).map(|p| private_mb_of(*p)).sum();
        (private_mb_of(me), web)
    }

    /// (this process, WebKit's processes) in MB: resident memory from `ps` (macOS has no
    /// per-process private figure to read cheaply). WebKit's processes are every
    /// `com.apple.WebKit.*` process of this user, so run the probe with no Safari open.
    #[cfg(target_os = "macos")]
    fn memory() -> (f64, f64) {
        let me = std::process::id();
        let out = std::process::Command::new("ps")
            .args(["-x", "-o", "pid=,rss=,comm="])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        let (mut mine, mut web) = (0.0, 0.0);
        for line in out.lines() {
            let mut it = line.split_whitespace();
            let (Some(pid), Some(rss)) = (it.next(), it.next()) else {
                continue;
            };
            let comm: String = it.collect::<Vec<_>>().join(" ");
            let mb = rss.parse::<f64>().unwrap_or(0.0) / 1024.0;
            if pid.parse::<u32>().ok() == Some(me) {
                mine = mb;
            } else if comm.contains("com.apple.WebKit") {
                web += mb;
            }
        }
        (mine, web)
    }

    pub fn main() {
        let args: Vec<String> = std::env::args().collect();
        let out_dir = arg(&args, "--out").map(PathBuf::from);
        let seconds: u64 = arg(&args, "--seconds")
            .and_then(|s| s.parse().ok())
            .unwrap_or(10);
        let wait: Option<u64> = arg(&args, "--wait").and_then(|s| s.parse().ok());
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
        let (stop, rx) = tokio::sync::oneshot::channel::<()>();
        rt.spawn(async move {
            let shutdown = async move {
                let _ = rx.await;
            };
            if let Err(e) = serve_with(
                listener,
                Arc::new(LiveHub::default()),
                AssetDir::default(),
                None,
                shutdown,
            )
            .await
            {
                eprintln!("server: {e}");
            }
        });
        #[cfg(windows)]
        let tmp = tempfile::tempdir().expect("temp");
        #[cfg(windows)]
        let backend = WindowsBackend {
            base: format!("http://127.0.0.1:{port}"),
            data_dir: tmp.path().join("webview"),
        };
        #[cfg(target_os = "macos")]
        let backend = MacBackend {
            base: format!("http://127.0.0.1:{port}"),
            // `--native-scale`: the display's scale (2× on Retina), to compare with 1×.
            native_scale: args.iter().any(|a| a == "--native-scale"),
        };
        #[cfg(target_os = "macos")]
        {
            // The snapshot's size tells which scale WebKit drew at.
            let page = kinetra_lib::mac_page::HiddenPage::open(
                &backend.url(),
                W,
                H + 1,
                !backend.native_scale,
            )
            .expect("open");
            let snap = page.snapshot(Duration::from_secs(10)).expect("snapshot");
            println!(
                "     snapshot {}×{} for a {W}×{} page ({})",
                snap.width,
                snap.height,
                H + 1,
                if backend.native_scale {
                    "display scale"
                } else {
                    "1× asked"
                }
            );
        }
        let mut failed = Vec::new();
        let mut check = |ok: bool, what: String| {
            println!("{} {what}", if ok { "ok  " } else { "FAIL" });
            if !ok {
                failed.push(what);
            }
        };
        let (mem0, web0) = memory();

        // 1. Frame-exact time, alpha and holds: in at 0, out at 2 s (no out-animation), 25p.
        let r25 = FrameRate { num: 25, den: 1 };
        let events = [event(0, EventKind::In), event(2_000_000, EventKind::Out)];
        let kept = Arc::new(Mutex::new(HashMap::new()));
        let t = Instant::now();
        let page = backend.open(W, H).expect("open");
        let open_ms = t.elapsed().as_secs_f64() * 1000.0;
        let a = render(
            Box::new(Spy {
                page,
                keep: vec![5, 10],
                kept: kept.clone(),
            }),
            r25,
            false,
            &events,
            None,
        );
        {
            let kept = kept.lock().unwrap();
            let f5 = &kept[&5];
            check(
                px(f5, 250, 150) == [0, 0, 255, 255],
                format!(
                    "frame 5: the slide covers x 200–299 (at 250: {:?})",
                    px(f5, 250, 150)
                ),
            );
            check(
                px(f5, 195, 150)[3] == 0 && px(f5, 305, 150)[3] == 0,
                format!(
                    "frame 5: nothing at 195 or 305 ({:?}, {:?})",
                    px(f5, 195, 150),
                    px(f5, 305, 150)
                ),
            );
            let half = px(f5, 650, 150);
            check(
                half.iter()
                    .zip([255u8, 255, 255, 128])
                    .all(|(g, w)| g.abs_diff(w) <= 1),
                format!("50 % white is straight (255, 255, 255, 128) ± 1: {half:?}"),
            );
            check(
                px(&kept[&10], 450, 150) == [0, 0, 255, 255],
                "frame 10: the slide at rest at 400".into(),
            );
        }
        let ends = a.outs.last().cloned();
        check(
            ends == Some(Out::End { frames: 50 }),
            format!("ends after 2 s: {ends:?}"),
        );
        let a_pngs = pngs(&a.outs);
        check(
            a.drawn < 25,
            format!(
                "at rest the page isn't drawn every frame ({} drawn of 50)",
                a.drawn
            ),
        );
        println!(
            "     {} PNGs, {} frames drawn, page opened in {open_ms:.0} ms, sizes {} … {} bytes",
            a_pngs.len(),
            a.drawn,
            a_pngs.iter().map(|p| p.len()).min().unwrap_or(0),
            a_pngs.iter().map(|p| p.len()).max().unwrap_or(0)
        );
        if let Some(dir) = &out_dir {
            std::fs::create_dir_all(dir).expect("out folder");
            for (i, p) in a_pngs.iter().enumerate() {
                std::fs::write(dir.join(format!("frame-{i:05}.png")), p).expect("write");
            }
            println!("     PNGs in {}", dir.display());
        }

        // 2. The same job again: byte-identical.
        let b = render(backend.open(W, H).expect("open"), r25, false, &events, None);
        check(
            pngs(&b.outs) == a_pngs,
            "the same job twice gives byte-identical PNGs".into(),
        );

        // 3. Speed and memory: something moves on every frame, 1080p50.
        let r50 = FrameRate { num: 50, den: 1 };
        let frames = seconds * 50;
        let peak = Arc::new(Mutex::new((0.0f64, 0.0f64)));
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let sampler = {
            let (peak, done) = (peak.clone(), done.clone());
            std::thread::spawn(move || {
                while !done.load(std::sync::atomic::Ordering::Relaxed) {
                    let (m, w) = memory();
                    let mut p = peak.lock().unwrap();
                    p.0 = p.0.max(m);
                    p.1 = p.1.max(w);
                    drop(p);
                    std::thread::sleep(Duration::from_millis(500));
                }
            })
        };
        let c = render(
            backend.open(W, H).expect("open"),
            r50,
            true,
            &[event(0, EventKind::In)],
            Some(frames),
        );
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        sampler.join().ok();
        let c_pngs = pngs(&c.outs);
        let avg = c_pngs.iter().map(|p| p.len()).sum::<usize>() / c_pngs.len().max(1);
        let (pm, pw) = *peak.lock().unwrap();
        println!(
            "     1080p50, moving every frame: {} frames in {:.1} s = {:.1} frames/s ({:.1} ms a frame), PNG avg {} KB",
            c.drawn,
            c.secs,
            c.drawn as f64 / c.secs,
            c.secs * 1000.0 / c.drawn.max(1) as f64,
            avg / 1024
        );
        println!(
            "     memory: probe {mem0:.0} → peak {pm:.0} MB; browser {web0:.0} → peak {pw:.0} MB; render total peak {:.0} MB",
            pm + pw
        );
        check(
            c.drawn == frames,
            format!("every moving frame drawn ({} of {frames})", c.drawn),
        );
        // 4. A slow client (`--wait`): in at 0, a new name at 2 s, out at 3 s with a 20-frame
        //    out-animation, 25p; the render stops after its first hold for `wait` seconds.
        if let Some(wait) = wait {
            let events = [
                event(0, EventKind::In),
                named(2_000_000, EventKind::Update, "Ada Lind"),
                event(3_000_000, EventKind::Out),
            ];
            let reference = render_with(
                backend.open(W, H).expect("open"),
                r25,
                template_with_out(),
                &events,
                None,
                None,
            );
            let waited = render_with(
                backend.open(W, H).expect("open"),
                r25,
                template_with_out(),
                &events,
                None,
                Some(Duration::from_secs(wait)),
            );
            let shape = |outs: &[Out]| -> Vec<String> {
                outs.iter()
                    .map(|o| match o {
                        Out::Png(_) => "png".to_string(),
                        Out::Hold { until } => format!("hold {until}"),
                        Out::Warning { frame, .. } => format!("warning {frame}"),
                        Out::End { frames } => format!("end {frames}"),
                    })
                    .collect()
            };
            let after_hold = waited
                .outs
                .iter()
                .rev()
                .take_while(|o| !matches!(o, Out::Hold { .. }))
                .filter(|o| matches!(o, Out::Png(_)))
                .count();
            println!(
                "     slow client: {} messages, {after_hold} PNGs after the last hold, {:?}",
                waited.outs.len(),
                waited.outs.last()
            );
            println!("     messages: {}", shape(&waited.outs).join(", "));
            check(
                shape(&waited.outs) == shape(&reference.outs),
                "after the wait: the same frames, holds and end as without it".into(),
            );
            check(
                pngs(&waited.outs) == pngs(&reference.outs),
                format!("after waiting {wait} s the page draws every frame byte for byte the same"),
            );
            check(
                after_hold > 16,
                format!("an out-animation of more than 16 frames after the wait ({after_hold})"),
            );
        }
        let _ = stop.send(());
        if !failed.is_empty() {
            eprintln!("{} check(s) failed", failed.len());
            std::process::exit(1);
        }
    }
}
