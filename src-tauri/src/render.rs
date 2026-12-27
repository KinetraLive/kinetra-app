//! Render pages on Windows (render jobs for editing tools; the shared driver is
//! [`crate::core::render`]). A page is the renderer at `/screen/__render?render=1` in its own
//! WebView2 environment, captured on the GPU like an NDI output's page
//! ([`crate::frames::capture`]), one row taller than the picture: the page writes the frame
//! number into that row, and a grab returns only a picture whose row says the frame asked for.
//! The converter turns the browser's premultiplied BGRA into straight alpha on the GPU; PNGs
//! come from Windows Imaging Component ([`crate::frames::png`]).
//!
//! Nothing exists until a job opens a page, and everything goes when the page drops. The
//! caller's thread should run below the outputs ([`below_outputs`]): a render gives way to
//! anything on air.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::core::frame_out::{AlphaMode, PixelFormat};
use crate::core::render::{read_mark, Backend, Page, RenderError, MARK_WIDTH, SCREEN_ID};
use crate::frames::capture::{Capture, CaptureOptions, Page as Source, BROWSER_ARGS};
use crate::frames::convert::{Collected, Converter};
use crate::frames::gpu::{self, Adapter, Gpu};
use crate::frames::png::Png;
use crate::frames::FrameError;

fn cap(e: FrameError) -> RenderError {
    RenderError::Capture(e.to_string())
}

/// Opens render pages from the output server at `base` (`http://127.0.0.1:<port>`).
pub struct WindowsBackend {
    pub base: String,
    /// The pages' WebView2 user data folder (their own environment, as the outputs' captures).
    pub data_dir: PathBuf,
}

impl WindowsBackend {
    pub fn url(&self) -> String {
        format!(
            "{}/screen/{SCREEN_ID}?render=1&audio=0",
            self.base.trim_end_matches('/')
        )
    }
}

impl Backend for WindowsBackend {
    fn open(&self, width: u32, height: u32) -> Result<Box<dyn Page>, RenderError> {
        open_page(&self.url(), width, height, &self.data_dir, None)
    }
}

/// A page at `url` captured like a render page (its frame number row under the picture), with
/// `init_script` run before the page's own (`examples/render_check`'s reference pages).
pub fn open_page(
    url: &str,
    width: u32,
    height: u32,
    data_dir: &std::path::Path,
    init_script: Option<String>,
) -> Result<Box<dyn Page>, RenderError> {
    if width < MARK_WIDTH || !width.is_multiple_of(2) || height == 0 {
        return Err(RenderError::Invalid(format!(
            "a render is at least {MARK_WIDTH} px wide, in even widths"
        )));
    }
    let gpu = gpu::shared(Adapter::Primary).map_err(cap)?;
    let (tx, rx) = std::sync::mpsc::channel();
    let capture = Capture::start(
        &gpu,
        CaptureOptions {
            page: Source::Url(url.to_string()),
            width,
            height: height + 1,
            data_dir: data_dir.to_path_buf(),
            follow_page: true,
            on_failed: None,
            // The captures' switches: plain sRGB whatever the monitor's color profile.
            browser_args: Some(BROWSER_ARGS.to_string()),
            language: None,
            on_message: Some(tx),
            init_script,
        },
    )
    .map_err(cap)?;
    let conv = Converter::new(
        &gpu.device,
        &capture.texture,
        width,
        height + 1,
        PixelFormat::Bgra,
        AlphaMode::Straight,
        [0, 0, 0],
    )
    .map_err(cap)?;
    let buf = vec![0; conv.frame_bytes()];
    Ok(Box::new(WinPage {
        conv,
        capture,
        gpu,
        rx,
        buf,
        png: None,
        width,
        height,
        seen: 0,
    }))
}

struct WinPage {
    // Dropped before the capture (its texture is the converter's source).
    conv: Converter,
    capture: Capture,
    gpu: Arc<Gpu>,
    rx: Receiver<String>,
    buf: Vec<u8>,
    /// Made on the first encode, on the render thread (WIC's factory belongs to its apartment).
    png: Option<Png>,
    width: u32,
    height: u32,
    /// The capture count already looked at.
    seen: u64,
}

impl Page for WinPage {
    fn post(&mut self, json: &str) -> Result<(), RenderError> {
        if self.capture.post(json.to_string()) {
            Ok(())
        } else {
            Err(RenderError::Capture("the render page has closed".into()))
        }
    }

    fn recv(&mut self, timeout: Duration) -> Result<String, RenderError> {
        self.rx.recv_timeout(timeout).map_err(|e| match e {
            RecvTimeoutError::Timeout => RenderError::Timeout("page"),
            RecvTimeoutError::Disconnected => {
                RenderError::Capture("the render page has closed".into())
            }
        })
    }

    fn grab(&mut self, k: u64, timeout: Duration) -> Result<Vec<u8>, RenderError> {
        use std::sync::atomic::Ordering;
        let deadline = Instant::now() + timeout;
        let picture = self.width as usize * self.height as usize * 4;
        let want = k as u32;
        loop {
            let n = self.capture.captured.load(Ordering::Acquire);
            if n != self.seen {
                self.seen = n;
                self.read(deadline)?;
                let row = &self.buf[picture..picture + MARK_WIDTH as usize * 4];
                if read_mark(row) == Some(want) {
                    return Ok(self.buf[..picture].to_vec());
                }
            }
            if Instant::now() >= deadline {
                return Err(RenderError::Timeout("capture"));
            }
            // Only while a job waits for its frame (a few ms): nothing at rest.
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn encode_png(&mut self, w: u32, h: u32, bgra: &[u8]) -> Result<Vec<u8>, RenderError> {
        let png = match &mut self.png {
            Some(p) => p,
            None => self.png.insert(Png::new().map_err(cap)?),
        };
        png.encode(w, h, w * 4, bgra).map_err(cap)
    }
}

impl WinPage {
    /// Converts the newest captured frame into `buf`, without holding the device while the GPU
    /// works (the outputs' clocks share it).
    fn read(&mut self, deadline: Instant) -> Result<(), RenderError> {
        let ctx = &self.gpu.context;
        if self.conv.submit(ctx).is_none() {
            // Every slot is busy with an older picture: collect it first.
            self.conv.collect(ctx, &mut self.buf).map_err(cap)?;
            self.conv
                .submit(ctx)
                .ok_or_else(|| RenderError::Capture("no free slot".into()))?;
        }
        let last = self.conv.last_seq();
        loop {
            match self.conv.collect(ctx, &mut self.buf).map_err(cap)? {
                Collected::Frame(s) if s == last => return Ok(()),
                Collected::Idle => return Err(RenderError::Capture("nothing to collect".into())),
                _ => {}
            }
            if Instant::now() >= deadline {
                return Err(RenderError::Timeout("conversion"));
            }
            std::thread::sleep(Duration::from_micros(250));
        }
    }
}

/// Render jobs on this computer (`core::render_jobs`): pages in their own WebView2 folder.
pub struct WindowsRenderHost {
    pub data_dir: PathBuf,
}

impl crate::core::render_jobs::RenderHost for WindowsRenderHost {
    fn backend(&self, base: &str) -> Arc<dyn Backend> {
        Arc::new(WindowsBackend {
            base: base.to_string(),
            data_dir: self.data_dir.clone(),
        })
    }

    fn free_bytes(&self) -> Option<u64> {
        free_bytes(&self.data_dir)
    }

    fn prepare_thread(&self) {
        below_outputs();
    }
}

/// Free bytes for this user on the drive holding `path` (or its nearest existing folder).
pub fn free_bytes(path: &std::path::Path) -> Option<u64> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let dir = path.ancestors().find(|p| p.is_dir())?;
    let mut free = 0u64;
    // SAFETY: a valid, NUL-terminated path and a pointer to a local.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir.as_os_str()), Some(&mut free), None, None) }
        .ok()?;
    Some(free)
}

/// Puts the calling thread below normal priority (no MMCSS): a render gives way to outputs.
pub fn below_outputs() {
    use windows::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
    };
    // SAFETY: the current thread's pseudo handle.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}
