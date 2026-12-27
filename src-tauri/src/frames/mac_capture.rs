//! A page captured with ScreenCaptureKit (macOS 14+): the renderer in a [`HiddenPage`] (a window
//! behind the desktop picture that WebKit keeps painting), streamed by `SCStream` as BGRA with
//! premultiplied alpha at the output's size (kinetra-private `docs/MACOS_PARITY_PLAN.md` §1.3,
//! route A; the spike's "behindDesktop" placement).
//!
//! ScreenCaptureKit hands each new picture to [`StreamOutput`] on its own queue; the newest one is
//! kept ([`MacCapture::latest`]) and every older one released at once (holding buffers stalls the
//! stream). It sends nothing while the page doesn't change; the source's clock repeats the last
//! picture. A stream that stops with an error (the page's process gone, the window closed) calls
//! the capture's `on_failed`, as a WebView2 process failure does on Windows.
//!
//! Needs the Screen Recording permission ([`screen_recording_allowed`]); the user grants it in
//! System Settings › Privacy & Security › Screen Recording. Nothing exists until a capture starts.

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::encode::{Encode, Encoding};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, Sel};
use objc2::{define_class, msg_send, AllocAnyThread, ClassType};
use objc2_foundation::NSString;

use super::FrameError;
use crate::core::frame_out::FrameRate;
use crate::mac_page::HiddenPage;

/// The callback for a stream that stopped by itself (a WebView2 process failure on Windows).
pub type OnFailed = Arc<dyn Fn() + Send + Sync>;

/// How long ScreenCaptureKit may take to list windows or start a stream.
const SCK_WAIT: Duration = Duration::from_secs(10);
/// How long a new window may take to appear among the shareable windows.
const WINDOW_WAIT: Duration = Duration::from_secs(3);

// ---- C frameworks (declared by hand: a few functions each) ----

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    static kCGColorSpaceSRGB: *const c_void;
}

#[link(name = "CoreMedia", kind = "framework")]
extern "C" {
    fn CMSampleBufferGetImageBuffer(sample: *mut c_void) -> *mut c_void;
}

#[link(name = "CoreVideo", kind = "framework")]
extern "C" {
    fn CVPixelBufferRetain(pb: *mut c_void) -> *mut c_void;
    fn CVPixelBufferRelease(pb: *mut c_void);
    fn CVPixelBufferLockBaseAddress(pb: *mut c_void, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(pb: *mut c_void, flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddress(pb: *mut c_void) -> *mut u8;
    fn CVPixelBufferGetBytesPerRow(pb: *mut c_void) -> usize;
    fn CVPixelBufferGetWidth(pb: *mut c_void) -> usize;
    fn CVPixelBufferGetHeight(pb: *mut c_void) -> usize;
}

#[link(name = "ScreenCaptureKit", kind = "framework")]
extern "C" {}

#[link(name = "objc")]
extern "C" {
    fn objc_msgSend();
    fn objc_getProtocol(name: *const c_char) -> *mut c_void;
    fn class_addProtocol(cls: *mut c_void, protocol: *mut c_void) -> bool;
}

/// `kCVPixelFormatType_32BGRA`.
const BGRA: u32 = 0x4247_5241;
/// `kCVPixelBufferLock_ReadOnly`.
const LOCK_READ_ONLY: u64 = 1;
/// `SCStreamOutputTypeScreen`.
const OUTPUT_SCREEN: isize = 0;

#[repr(C)]
#[derive(Clone, Copy)]
struct CMTime {
    value: i64,
    timescale: i32,
    flags: u32,
    epoch: i64,
}

// SAFETY: CMTime's C layout (CoreMedia/CMTime.h).
unsafe impl Encode for CMTime {
    const ENCODING: Encoding = Encoding::Struct(
        "?",
        &[
            Encoding::LongLong,
            Encoding::Int,
            Encoding::UInt,
            Encoding::LongLong,
        ],
    );
}

/// A `CFStringRef` as Objective-C methods take it (`^{__CFString=}`).
#[repr(transparent)]
#[derive(Clone, Copy)]
struct CfString(*const c_void);

// SAFETY: a pointer to the opaque `struct __CFString`.
unsafe impl Encode for CfString {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("__CFString", &[]));
}

fn class(name: &CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name)
}

fn responds(obj: &AnyObject, sel: &CStr) -> bool {
    // SAFETY: NSObject's respondsToSelector:.
    unsafe { msg_send![obj, respondsToSelector: Sel::register(sel)] }
}

fn error_text(err: *mut AnyObject) -> String {
    if err.is_null() {
        return "unknown error".into();
    }
    // SAFETY: an NSError.
    let s: Option<Retained<NSString>> = unsafe { msg_send![err, localizedDescription] };
    s.map_or_else(|| "unknown error".into(), |s| s.to_string())
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- Permission ----

/// Kinetra may record the screen now (a check only: macOS shows nothing).
pub fn screen_recording_granted() -> bool {
    // SAFETY: CoreGraphics; no arguments.
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Kinetra may record the screen (System Settings › Privacy & Security › Screen Recording). Asks
/// macOS once per run when it may not: macOS shows its prompt the first time, and afterwards
/// opens nothing (the user turns it on in System Settings, then reopens Kinetra).
pub fn screen_recording_allowed() -> bool {
    if screen_recording_granted() {
        return true;
    }
    static ASKED: Once = Once::new();
    ASKED.call_once(|| {
        crate::mac_main::post(|| {
            // SAFETY: as above; shows macOS' prompt at most once.
            unsafe { CGRequestScreenCaptureAccess() };
        });
    });
    false
}

/// Opens System Settings › Privacy & Security › Screen Recording.
pub fn open_screen_recording_settings() {
    crate::mac_main::post(|| {
        let (Some(ws), Some(url_class)) = (class(c"NSWorkspace"), class(c"NSURL")) else {
            return;
        };
        let text = NSString::from_str(
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        );
        // SAFETY: AppKit on the main thread.
        unsafe {
            let url: Option<Retained<AnyObject>> = msg_send![url_class, URLWithString: &*text];
            if let Some(url) = url {
                let ws: Retained<AnyObject> = msg_send![ws, sharedWorkspace];
                let _: bool = msg_send![&*ws, openURL: &*url];
            }
        }
    });
}

// ---- Pixel buffers ----

/// A captured picture: a retained `CVPixelBuffer` (BGRA, premultiplied).
pub struct PixelBuffer(*mut c_void);

// SAFETY: CVPixelBuffers are reference counted and may be retained, locked read-only and read on
// any thread.
unsafe impl Send for PixelBuffer {}
unsafe impl Sync for PixelBuffer {}

impl PixelBuffer {
    /// Retains `pb` (a `CVPixelBufferRef`).
    fn retain(pb: *mut c_void) -> Self {
        // SAFETY: a valid CVPixelBuffer from ScreenCaptureKit.
        Self(unsafe { CVPixelBufferRetain(pb) })
    }

    /// Calls `f(bytes, bytes per row, width, height)` with the picture locked for reading.
    pub fn read<R>(&self, f: impl FnOnce(&[u8], usize, usize, usize) -> R) -> Option<R> {
        // SAFETY: locked read-only around the read; the slice ends at the last row's pixels.
        unsafe {
            if CVPixelBufferLockBaseAddress(self.0, LOCK_READ_ONLY) != 0 {
                return None;
            }
            let (w, h) = (
                CVPixelBufferGetWidth(self.0),
                CVPixelBufferGetHeight(self.0),
            );
            let bpr = CVPixelBufferGetBytesPerRow(self.0);
            let base = CVPixelBufferGetBaseAddress(self.0);
            let r = if base.is_null() || w == 0 || h == 0 || bpr < w * 4 {
                None
            } else {
                let bytes = std::slice::from_raw_parts(base, bpr * (h - 1) + w * 4);
                Some(f(bytes, bpr, w, h))
            };
            CVPixelBufferUnlockBaseAddress(self.0, LOCK_READ_ONLY);
            r
        }
    }
}

impl Clone for PixelBuffer {
    fn clone(&self) -> Self {
        Self::retain(self.0)
    }
}

impl Drop for PixelBuffer {
    fn drop(&mut self) {
        // SAFETY: balanced with the retain in `retain`.
        unsafe { CVPixelBufferRelease(self.0) };
    }
}

// ---- The stream's output ----

/// What one stream's output object feeds.
#[derive(Default)]
struct Sink {
    latest: Mutex<Option<PixelBuffer>>,
    captured: AtomicU64,
    /// Set by [`MacCapture`]'s drop: a stop from then on is ours, not a failure.
    closing: AtomicBool,
    on_failed: Mutex<Option<OnFailed>>,
}

/// Output objects (by address) → their sinks.
fn sinks() -> &'static Mutex<HashMap<usize, Arc<Sink>>> {
    static S: OnceLock<Mutex<HashMap<usize, Arc<Sink>>>> = OnceLock::new();
    S.get_or_init(Mutex::default)
}

fn sink_of(output: &StreamOutput) -> Option<Arc<Sink>> {
    lock(sinks())
        .get(&(output as *const StreamOutput as usize))
        .cloned()
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop.
    #[unsafe(super(NSObject))]
    #[name = "KinetraStreamOutput"]
    struct StreamOutput;

    impl StreamOutput {
        /// SCStreamOutput: a new picture (or an "idle" sample without one).
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn did_output(&self, _stream: *mut AnyObject, sample: *mut c_void, kind: isize) {
            if kind != OUTPUT_SCREEN || sample.is_null() {
                return;
            }
            // SAFETY: the sample buffer ScreenCaptureKit passes; the image buffer isn't ours
            // ("Get" rule), so it's retained to keep.
            let pb = unsafe { CMSampleBufferGetImageBuffer(sample) };
            if pb.is_null() {
                return;
            }
            if let Some(s) = sink_of(self) {
                let old = lock(&s.latest).replace(PixelBuffer::retain(pb));
                s.captured.fetch_add(1, Ordering::Relaxed);
                drop(old);
            }
        }

        /// SCStreamDelegate: the stream stopped by itself.
        #[unsafe(method(stream:didStopWithError:))]
        fn did_stop(&self, _stream: *mut AnyObject, err: *mut AnyObject) {
            let Some(s) = sink_of(self) else { return };
            if s.closing.load(Ordering::Relaxed) {
                return;
            }
            tracing::warn!("NDI capture: the stream stopped: {}", error_text(err));
            let f = lock(&s.on_failed).clone();
            if let Some(f) = f {
                f();
            }
        }
    }
);

/// Declares the output's protocols (ScreenCaptureKit may check them), once.
fn declare_protocols() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let cls = StreamOutput::class() as *const AnyClass as *mut c_void;
        for name in [c"SCStreamOutput", c"SCStreamDelegate"] {
            // SAFETY: the runtime's protocol lookup; adding a protocol to our own class.
            unsafe {
                let proto = objc_getProtocol(name.as_ptr());
                if !proto.is_null() {
                    class_addProtocol(cls, proto);
                }
            }
        }
    });
}

/// An Objective-C object moved between threads. ScreenCaptureKit's objects may be used on any
/// thread; AppKit and WebKit objects stay in [`HiddenPage`].
struct Shared(Retained<AnyObject>);
// SAFETY: see above (SCStream, SCContentFilter, SCShareableContent and our output object).
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

/// Waits for a completion handler's result.
fn wait<T>(rx: &mpsc::Receiver<T>, what: &str) -> Result<T, FrameError> {
    rx.recv_timeout(SCK_WAIT)
        .map_err(|_| FrameError::WebView(format!("{what}: no answer from ScreenCaptureKit")))
}

/// The shareable window with `number`, retried while a new window isn't listed yet.
fn find_window(number: isize) -> Result<Shared, FrameError> {
    let content_class = class(c"SCShareableContent")
        .ok_or_else(|| FrameError::WebView("no ScreenCaptureKit".into()))?;
    let deadline = Instant::now() + WINDOW_WAIT;
    loop {
        let (tx, rx) = mpsc::sync_channel::<Result<Shared, String>>(1);
        let slot = Cell::new(Some(tx));
        let block = RcBlock::new(move |content: *mut AnyObject, err: *mut AnyObject| {
            let Some(tx) = slot.take() else { return };
            // SAFETY: an SCShareableContent or nil, retained to keep past the block.
            let r = match unsafe { Retained::retain(content) } {
                Some(c) => Ok(Shared(c)),
                None => Err(error_text(err)),
            };
            let _ = tx.send(r);
        });
        // SAFETY: ScreenCaptureKit; the block is copied and called once.
        unsafe {
            let _: () = msg_send![
                content_class,
                getShareableContentExcludingDesktopWindows: false,
                onScreenWindowsOnly: false,
                completionHandler: &*block
            ];
        }
        let content = wait(&rx, "listing windows")?
            .map_err(|e| FrameError::WebView(format!("listing windows: {e}")))?;
        // SAFETY: SCShareableContent's windows (an NSArray of SCWindow).
        unsafe {
            let windows: Retained<AnyObject> = msg_send![&*content.0, windows];
            let n: usize = msg_send![&*windows, count];
            for i in 0..n {
                let w: Retained<AnyObject> = msg_send![&*windows, objectAtIndex: i];
                let id: u32 = msg_send![&*w, windowID];
                if i64::from(id) == number as i64 {
                    return Ok(Shared(w));
                }
            }
        }
        if Instant::now() >= deadline {
            return Err(FrameError::WebView(
                "the capture page's window isn't listed by ScreenCaptureKit".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ---- The capture ----

/// A page captured with ScreenCaptureKit. Dropping it stops the stream and closes the page.
pub struct MacCapture {
    sink: Arc<Sink>,
    stream: Shared,
    output: Shared,
    // Closed after the stream has stopped (field order). Only kept alive: the mutex makes the
    // capture shareable between threads (the page holds a channel receiver).
    _page: std::sync::Mutex<HiddenPage>,
}

impl MacCapture {
    /// Opens `url` as a `width` × `height` page and streams it at up to `rate`. Call
    /// [`screen_recording_allowed`] first: without the permission the stream refuses to start.
    pub fn start(
        url: &str,
        width: u32,
        height: u32,
        rate: FrameRate,
        on_failed: Option<OnFailed>,
    ) -> Result<Self, FrameError> {
        let stream_class =
            class(c"SCStream").ok_or_else(|| FrameError::WebView("no ScreenCaptureKit".into()))?;
        let filter_class = class(c"SCContentFilter")
            .ok_or_else(|| FrameError::WebView("no ScreenCaptureKit".into()))?;
        let config_class = class(c"SCStreamConfiguration")
            .ok_or_else(|| FrameError::WebView("no ScreenCaptureKit".into()))?;
        declare_protocols();
        // One pixel per CSS px: the page draws at the output's size, and ScreenCaptureKit scales
        // a Retina window's backing down to it.
        let page = HiddenPage::open(url, width, height, true).map_err(FrameError::WebView)?;
        let number = page
            .window_number()
            .ok_or_else(|| FrameError::WebView("the capture page has no window".into()))?;
        let window = find_window(number)?;

        let sink = Arc::new(Sink {
            on_failed: Mutex::new(on_failed),
            ..Sink::default()
        });
        // SAFETY: ScreenCaptureKit's documented API, sent with the types its headers declare;
        // the output object outlives the stream (both held by the capture).
        unsafe {
            let filter: objc2::rc::Allocated<AnyObject> = msg_send![filter_class, alloc];
            let filter: Retained<AnyObject> =
                msg_send![filter, initWithDesktopIndependentWindow: &*window.0];
            let config: Retained<AnyObject> = msg_send![config_class, new];
            let _: () = msg_send![&*config, setWidth: width as usize];
            let _: () = msg_send![&*config, setHeight: height as usize];
            let _: () = msg_send![&*config, setPixelFormat: BGRA];
            // At most one picture per output frame (SCK sends only when the page changes).
            let interval = CMTime {
                value: i64::from(rate.den),
                timescale: rate.num as i32,
                flags: 1,
                epoch: 0,
            };
            let _: () = msg_send![&*config, setMinimumFrameInterval: interval];
            let _: () = msg_send![&*config, setShowsCursor: false];
            // Two held by the source (the newest and one being converted) + three for SCK.
            let _: () = msg_send![&*config, setQueueDepth: 5isize];
            if responds(&config, c"setColorSpaceName:") {
                // The page's colors as numbers, whatever the display's profile (issue #49).
                let _: () = msg_send![&*config, setColorSpaceName: CfString(kCGColorSpaceSRGB)];
            }
            if responds(&config, c"setShouldBeOpaque:") {
                let _: () = msg_send![&*config, setShouldBeOpaque: false];
            }
            if responds(&config, c"setIgnoreShadowsSingleWindow:") {
                let _: () = msg_send![&*config, setIgnoreShadowsSingleWindow: true];
            }
            let output: Retained<StreamOutput> = msg_send![StreamOutput::alloc(), init];
            let output: Retained<AnyObject> = Retained::into_super(Retained::into_super(output));
            lock(sinks()).insert(Retained::as_ptr(&output) as usize, sink.clone());
            let stream: objc2::rc::Allocated<AnyObject> = msg_send![stream_class, alloc];
            let stream: Retained<AnyObject> = msg_send![
                stream,
                initWithFilter: &*filter,
                configuration: &*config,
                delegate: &*output
            ];
            let capture = Self {
                sink,
                stream: Shared(stream),
                output: Shared(output),
                _page: std::sync::Mutex::new(page),
            };
            // addStreamOutput:type:sampleHandlerQueue:error: (`type` is a Rust keyword, so the
            // message is sent with its C signature; a nil queue = ScreenCaptureKit's own).
            type AddOutput = unsafe extern "C" fn(
                *mut AnyObject,
                Sel,
                *mut AnyObject,
                isize,
                *mut c_void,
                *mut *mut AnyObject,
            ) -> Bool;
            let add: AddOutput = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let mut err: *mut AnyObject = null_mut();
            let ok = add(
                Retained::as_ptr(&capture.stream.0) as *mut AnyObject,
                Sel::register(c"addStreamOutput:type:sampleHandlerQueue:error:"),
                Retained::as_ptr(&capture.output.0) as *mut AnyObject,
                OUTPUT_SCREEN,
                null_mut(),
                &mut err,
            );
            if !ok.as_bool() {
                return Err(FrameError::WebView(format!(
                    "the capture stream refused its output: {}",
                    error_text(err)
                )));
            }
            let (tx, rx) = mpsc::sync_channel::<Option<String>>(1);
            let slot = Cell::new(Some(tx));
            let block = RcBlock::new(move |err: *mut AnyObject| {
                if let Some(tx) = slot.take() {
                    let _ = tx.send((!err.is_null()).then(|| error_text(err)));
                }
            });
            let _: () = msg_send![&*capture.stream.0, startCaptureWithCompletionHandler: &*block];
            if let Some(e) = wait(&rx, "starting the capture")? {
                return Err(FrameError::WebView(format!(
                    "the capture didn't start: {e}"
                )));
            }
            Ok(capture)
        }
    }

    /// The newest picture, if one arrived.
    pub fn latest(&self) -> Option<PixelBuffer> {
        lock(&self.sink.latest).clone()
    }

    /// Pictures received so far.
    pub fn captured(&self) -> u64 {
        self.sink.captured.load(Ordering::Relaxed)
    }
}

impl Drop for MacCapture {
    fn drop(&mut self) {
        self.sink.closing.store(true, Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        let slot = Cell::new(Some(tx));
        let block = RcBlock::new(move |_err: *mut AnyObject| {
            if let Some(tx) = slot.take() {
                let _ = tx.send(());
            }
        });
        // SAFETY: ScreenCaptureKit; the block is copied and called once.
        unsafe {
            let _: () = msg_send![&*self.stream.0, stopCaptureWithCompletionHandler: &*block];
        }
        let _ = rx.recv_timeout(Duration::from_secs(2));
        lock(sinks()).remove(&(Retained::as_ptr(&self.output.0) as usize));
        lock(&self.sink.latest).take();
    }
}
