//! Render pages on macOS (render jobs for editing tools; the shared driver is
//! [`crate::core::render`], the Windows backend `src-tauri/src/render.rs`). A page is the
//! renderer at `/screen/__render?render=1` in a [`HiddenPage`]: a WKWebView behind the desktop
//! picture, one row taller than the picture for the frame number. A grab takes WebKit snapshots
//! (no Screen Recording permission) until one shows the frame asked for, averages a Retina
//! snapshot down to the job's size and turns it into straight alpha
//! ([`crate::core::render::straight_bgra`]); PNGs come from AppKit ([`crate::mac_page::png`]).
//!
//! Nothing exists until a job opens a page, and everything goes when the page drops. The render
//! thread runs at utility QoS ([`below_outputs`]): a render gives way to anything on air.

use std::path::PathBuf;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Arc;
use std::time::{Duration, Instant};

use objc2::msg_send;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::NSString;

use crate::core::render::{
    read_mark, straight_bgra, Backend, Page, RenderError, MARK_WIDTH, SCREEN_ID,
};
use crate::mac_page::HiddenPage;

/// Opens render pages from the output server at `base` (`http://127.0.0.1:<port>`).
pub struct MacBackend {
    pub base: String,
    /// Draw at the display's scale (2× on Retina) instead of 1×: only for the probe's comparison.
    pub native_scale: bool,
}

impl MacBackend {
    pub fn url(&self) -> String {
        format!(
            "{}/screen/{SCREEN_ID}?render=1&audio=0",
            self.base.trim_end_matches('/')
        )
    }
}

impl Backend for MacBackend {
    fn open(&self, width: u32, height: u32) -> Result<Box<dyn Page>, RenderError> {
        if width < MARK_WIDTH || !width.is_multiple_of(2) || height == 0 {
            return Err(RenderError::Invalid(format!(
                "a render is at least {MARK_WIDTH} px wide, in even widths"
            )));
        }
        let page = HiddenPage::open(&self.url(), width, height + 1, !self.native_scale)
            .map_err(RenderError::Capture)?;
        Ok(Box::new(MacPage {
            page,
            width,
            height,
        }))
    }
}

struct MacPage {
    page: HiddenPage,
    width: u32,
    height: u32,
}

impl Page for MacPage {
    fn post(&mut self, json: &str) -> Result<(), RenderError> {
        // The page's input in WebKit (renderer/src/render.ts's bridge).
        self.page.call("__kinetraRender", json);
        Ok(())
    }

    fn recv(&mut self, timeout: Duration) -> Result<String, RenderError> {
        self.page.recv(timeout).map_err(|e| match e {
            RecvTimeoutError::Timeout => RenderError::Timeout("page"),
            RecvTimeoutError::Disconnected => {
                RenderError::Capture("the render page has closed".into())
            }
        })
    }

    fn grab(&mut self, k: u64, timeout: Duration) -> Result<Vec<u8>, RenderError> {
        let deadline = Instant::now() + timeout;
        let picture = self.width as usize * self.height as usize * 4;
        let want = k as u32;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(RenderError::Timeout("capture"));
            }
            let snap = self.page.snapshot(left).map_err(RenderError::Capture)?;
            let pic = straight_bgra(
                &snap.rgba,
                snap.width,
                snap.height,
                self.width,
                self.height + 1,
            )
            .ok_or_else(|| RenderError::Capture("the snapshot is short".into()))?;
            let row = &pic[picture..picture + MARK_WIDTH as usize * 4];
            if read_mark(row) == Some(want) {
                let mut pic = pic;
                pic.truncate(picture);
                return Ok(pic);
            }
            // Only while a job waits for its frame (a few ms): nothing at rest.
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn encode_png(&mut self, w: u32, h: u32, bgra: &[u8]) -> Result<Vec<u8>, RenderError> {
        crate::mac_page::png(w, h, bgra).map_err(RenderError::Capture)
    }
}

/// Render jobs on this Mac (the Control API's `render` feature).
pub struct MacRenderHost {
    /// Where the drive's free space is measured (the pages themselves write nothing).
    pub data_dir: PathBuf,
}

impl crate::core::render_jobs::RenderHost for MacRenderHost {
    fn backend(&self, base: &str) -> Arc<dyn Backend> {
        Arc::new(MacBackend {
            base: base.to_string(),
            native_scale: false,
        })
    }

    fn free_bytes(&self) -> Option<u64> {
        free_bytes(&self.data_dir)
    }

    fn prepare_thread(&self) {
        below_outputs();
    }
}

/// Free bytes on the volume holding `path` (or its nearest existing folder).
pub fn free_bytes(path: &std::path::Path) -> Option<u64> {
    let dir = path.ancestors().find(|p| p.is_dir())?;
    let fm_class = AnyClass::get(c"NSFileManager")?;
    autoreleasepool(|_| {
        // SAFETY: Foundation's file manager (thread-safe), with an NSString path and no error
        // out-pointer.
        unsafe {
            let fm: Retained<AnyObject> = msg_send![fm_class, defaultManager];
            let p = NSString::from_str(&dir.to_string_lossy());
            let attrs: Option<Retained<AnyObject>> = msg_send![
                &*fm,
                attributesOfFileSystemForPath: &*p,
                error: std::ptr::null_mut::<*mut AnyObject>()
            ];
            let key = NSString::from_str("NSFileSystemFreeSize");
            let n: Option<Retained<AnyObject>> = msg_send![&*attrs?, objectForKey: &*key];
            let v: u64 = msg_send![&*n?, unsignedLongLongValue];
            Some(v)
        }
    })
}

/// Puts the calling thread at utility QoS: a render gives way to outputs.
pub fn below_outputs() {
    extern "C" {
        fn pthread_set_qos_class_self_np(qos: u32, relative_priority: i32) -> i32;
    }
    /// `QOS_CLASS_UTILITY`.
    const UTILITY: u32 = 0x11;
    // SAFETY: changes only the calling thread's QoS.
    unsafe {
        pthread_set_qos_class_self_np(UTILITY, 0);
    }
}
