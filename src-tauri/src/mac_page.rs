//! A page Kinetra draws but never shows (macOS): a `WKWebView` in a borderless window placed at
//! the desktop picture's level, behind it, so nobody sees it while WebKit keeps painting
//! (kinetra-private `docs/MACOS_PARITY_PLAN.md` §1: the "behindDesktop" placement, 60
//! requestAnimationFrame callbacks a second with WebKit's window occlusion detection off).
//!
//! What a page offers:
//! - its messages: the page's `webkit.messageHandlers.kinetra.postMessage(text)`, in order;
//! - [`HiddenPage::call`]: a JavaScript function of the page called with one JSON text;
//! - [`HiddenPage::snapshot`]: the page's picture (`WKWebView.takeSnapshot`, no Screen Recording
//!   permission) as premultiplied RGBA in sRGB, at the display's resolution.
//!
//! Render jobs snapshot it; NDI outputs capture its window with ScreenCaptureKit
//! (`crate::frames::mac_capture`). Each page
//! has its own non-persistent website data store (nothing written to disk). AppKit and WebKit
//! objects stay on the main thread ([`crate::mac_main`]); a [`HiddenPage`] is a handle any
//! thread may hold. Nothing exists until a page opens, and dropping the handle closes it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_void, CStr};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Mutex, Once, OnceLock};
use std::time::Duration;

use block2::RcBlock;
use objc2::encode::{Encode, Encoding};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyClass, AnyObject, NSObject, Sel};
use objc2::{define_class, msg_send, ClassType};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::mac_main;

/// How long the main thread may take to set a page up or answer a snapshot.
const MAIN_WAIT: Duration = Duration::from_secs(10);

// ---- C frameworks (declared by hand: a few functions each) ----

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    static kCGColorSpaceSRGB: *const c_void;
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
    fn CGColorSpaceRelease(cs: *mut c_void);
    fn CGWindowLevelForKey(key: i32) -> i32;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        info: u32,
    ) -> *mut c_void;
    fn CGContextRelease(ctx: *mut c_void);
    fn CGContextDrawImage(ctx: *mut c_void, rect: NSRect, image: *mut c_void);
    fn CGImageGetWidth(image: *mut c_void) -> usize;
    fn CGImageGetHeight(image: *mut c_void) -> usize;
}

#[link(name = "WebKit", kind = "framework")]
extern "C" {}
#[link(name = "AppKit", kind = "framework")]
extern "C" {}

extern "C" {
    fn objc_getProtocol(name: *const std::ffi::c_char) -> *mut c_void;
    fn class_addProtocol(cls: *mut c_void, protocol: *mut c_void) -> bool;
}

/// `kCGDesktopWindowLevelKey`.
const DESKTOP_LEVEL_KEY: i32 = 2;
/// `kCGImageAlphaPremultipliedLast`: RGBA bytes, premultiplied.
const RGBA_PREMULTIPLIED: u32 = 1;
/// `NSBitmapFormatAlphaNonpremultiplied`.
const ALPHA_NONPREMULTIPLIED: usize = 1 << 1;
/// `NSBitmapImageFileTypePNG`.
const FILE_TYPE_PNG: usize = 4;

/// `CGImageRef` as an Objective-C method returns it (an opaque struct pointer).
#[repr(transparent)]
#[derive(Clone, Copy)]
struct CgImage(*mut c_void);

// SAFETY: a pointer to the opaque `struct CGImage`, as `NSImage -CGImageForProposedRect:…`
// declares it.
unsafe impl Encode for CgImage {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}

// ---- Helpers ----

fn class(name: &CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name)
}

fn responds(obj: &AnyObject, sel: &CStr) -> bool {
    // SAFETY: `respondsToSelector:` on any NSObject.
    unsafe { msg_send![obj, respondsToSelector: Sel::register(sel)] }
}

fn rect(w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, h))
}

// ---- Messages from pages ----

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop, no ivars.
    #[unsafe(super(NSObject))]
    #[name = "KinetraPageMessages"]
    struct Messages;

    impl Messages {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive(&self, _ucc: *mut AnyObject, message: *mut AnyObject) {
            on_message(self as *const Self as usize, message);
        }
    }
);

/// Where each page's messages go, by its handler object's address.
fn sinks() -> &'static Mutex<HashMap<usize, Sender<String>>> {
    static SINKS: OnceLock<Mutex<HashMap<usize, Sender<String>>>> = OnceLock::new();
    SINKS.get_or_init(Mutex::default)
}

fn on_message(key: usize, message: *mut AnyObject) {
    if message.is_null() {
        return;
    }
    // SAFETY: a WKScriptMessage, on the main thread; `description` of an NSString is itself.
    let text = unsafe {
        let body: Option<Retained<AnyObject>> = msg_send![message, body];
        body.and_then(|b| {
            let d: Option<Retained<NSString>> = msg_send![&*b, description];
            d
        })
    };
    let Some(text) = text else { return };
    if let Some(tx) = sinks().lock().ok().and_then(|s| s.get(&key).cloned()) {
        let _ = tx.send(text.to_string());
    }
}

/// The handler class declares `WKScriptMessageHandler` (WebKit is loaded by then).
fn declare_protocol() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: runtime calls with a NUL-terminated name and a registered class.
        unsafe {
            let p = objc_getProtocol(c"WKScriptMessageHandler".as_ptr());
            if !p.is_null() {
                class_addProtocol((Messages::class() as *const AnyClass).cast_mut().cast(), p);
            }
        }
    });
}

// ---- Pages on the main thread ----

struct Objs {
    window: Retained<AnyObject>,
    web: Retained<AnyObject>,
    controller: Retained<AnyObject>,
    handler: Retained<AnyObject>,
}

thread_local! {
    /// The open pages (main thread only).
    static PAGES: RefCell<HashMap<u64, Objs>> = RefCell::default();
}

/// Sets a page up (main thread). Its messages go to `tx`.
fn build(url: &str, w: f64, h: f64, one_x: bool, tx: Sender<String>) -> Result<Objs, String> {
    declare_protocol();
    let missing = |n: &str| format!("{n} is missing on this Mac");
    let ns_window = class(c"NSWindow").ok_or_else(|| missing("AppKit"))?;
    let ns_color = class(c"NSColor").ok_or_else(|| missing("AppKit"))?;
    let config_class = class(c"WKWebViewConfiguration").ok_or_else(|| missing("WebKit"))?;
    let store_class = class(c"WKWebsiteDataStore").ok_or_else(|| missing("WebKit"))?;
    let web_class = class(c"WKWebView").ok_or_else(|| missing("WebKit"))?;
    let url_class = class(c"NSURL").ok_or_else(|| missing("Foundation"))?;
    let request_class = class(c"NSURLRequest").ok_or_else(|| missing("Foundation"))?;
    let number = class(c"NSNumber").ok_or_else(|| missing("Foundation"))?;
    // SAFETY: AppKit and WebKit on the main thread (the caller's), with their documented
    // argument types; the one private selector is checked with respondsToSelector first.
    unsafe {
        let window: objc2::rc::Allocated<AnyObject> = msg_send![ns_window, alloc];
        // NSWindowStyleMaskBorderless (0), NSBackingStoreBuffered (2).
        let window: Retained<AnyObject> = msg_send![
            window,
            initWithContentRect: rect(w, h),
            styleMask: 0usize,
            backing: 2usize,
            defer: false
        ];
        let _: () = msg_send![&*window, setReleasedWhenClosed: false];
        let _: () = msg_send![&*window, setOpaque: false];
        let clear: Retained<AnyObject> = msg_send![ns_color, clearColor];
        let _: () = msg_send![&*window, setBackgroundColor: &*clear];
        let _: () = msg_send![&*window, setHasShadow: false];
        let _: () = msg_send![&*window, setIgnoresMouseEvents: true];
        let _: () = msg_send![&*window, setExcludedFromWindowsMenu: true];
        // canJoinAllSpaces | stationary | ignoresCycle: on every Space, out of ⌘` and Mission
        // Control.
        let _: () = msg_send![&*window, setCollectionBehavior: 1usize | 16 | 64];

        let config: Retained<AnyObject> = msg_send![config_class, new];
        let store: Retained<AnyObject> = msg_send![store_class, nonPersistentDataStore];
        let _: () = msg_send![&*config, setWebsiteDataStore: &*store];
        if responds(&config, c"setMediaTypesRequiringUserActionForPlayback:") {
            // WKAudiovisualMediaTypeNone: the page may start its own videos.
            let _: () = msg_send![&*config, setMediaTypesRequiringUserActionForPlayback: 0usize];
        }
        let prefs: Retained<AnyObject> = msg_send![&*config, preferences];
        if responds(&prefs, c"setInactiveSchedulingPolicy:") {
            // WKInactiveSchedulingPolicyNone (macOS 14+): never throttled for being unseen.
            let _: () = msg_send![&*prefs, setInactiveSchedulingPolicy: 2isize];
        }
        let controller: Retained<AnyObject> = msg_send![&*config, userContentController];
        let handler: Retained<AnyObject> = msg_send![Messages::class(), new];
        let name = NSString::from_str("kinetra");
        let _: () = msg_send![&*controller, addScriptMessageHandler: &*handler, name: &*name];

        let web: objc2::rc::Allocated<AnyObject> = msg_send![web_class, alloc];
        let web: Retained<AnyObject> =
            msg_send![web, initWithFrame: rect(w, h), configuration: &*config];
        let no: Retained<AnyObject> = msg_send![number, numberWithBool: false];
        let key = NSString::from_str("drawsBackground");
        let _: () = msg_send![&*web, setValue: &*no, forKey: &*key];
        let _: () = msg_send![&*web, setWantsLayer: true];
        let objs = Objs {
            window,
            web,
            controller,
            handler,
        };
        // WebKit stops painting a window macOS reports as covered (and one behind the desktop
        // picture always is); this switch (private, macOS 10.13+) keeps it painting. Without it
        // the page would show a frozen picture, so it's refused instead.
        if !responds(&objs.web, c"_setWindowOcclusionDetectionEnabled:") {
            close_objs(&objs);
            return Err("this version of macOS can't draw a page Kinetra doesn't show".into());
        }
        let _: () = msg_send![&*objs.web, _setWindowOcclusionDetectionEnabled: false];
        // One pixel per CSS px on a Retina display too (private, macOS 10.13+): a quarter of the
        // pixels to paint, snapshot and convert. Missing = the display's scale; the snapshot is
        // then averaged down box by box (core::render::straight_bgra), same pixels, slower.
        if one_x && responds(&objs.web, c"_setOverrideDeviceScaleFactor:") {
            let _: () = msg_send![&*objs.web, _setOverrideDeviceScaleFactor: 1.0f64];
        }
        let _: () = msg_send![&*objs.window, setContentView: &*objs.web];
        let level = CGWindowLevelForKey(DESKTOP_LEVEL_KEY) as isize;
        let _: () = msg_send![&*objs.window, setLevel: level];
        let _: () = msg_send![&*objs.window, orderBack: null_mut::<AnyObject>()];

        let text = NSString::from_str(url);
        let ns_url: Option<Retained<AnyObject>> = msg_send![url_class, URLWithString: &*text];
        let Some(ns_url) = ns_url else {
            close_objs(&objs);
            return Err(format!("not a URL: {url}"));
        };
        let request: Retained<AnyObject> = msg_send![request_class, requestWithURL: &*ns_url];
        let _: Option<Retained<AnyObject>> = msg_send![&*objs.web, loadRequest: &*request];
        if let Ok(mut s) = sinks().lock() {
            s.insert(Retained::as_ptr(&objs.handler) as usize, tx);
        }
        Ok(objs)
    }
}

/// Takes a page down (main thread): its WebContent process ends with the web view.
fn close_objs(o: &Objs) {
    if let Ok(mut s) = sinks().lock() {
        s.remove(&(Retained::as_ptr(&o.handler) as usize));
    }
    // SAFETY: AppKit and WebKit on the main thread.
    unsafe {
        let name = NSString::from_str("kinetra");
        let _: () = msg_send![&*o.controller, removeScriptMessageHandlerForName: &*name];
        let _: () = msg_send![&*o.web, stopLoading];
        let _: () = msg_send![&*o.window, orderOut: null_mut::<AnyObject>()];
        let _: () = msg_send![&*o.window, setContentView: null_mut::<AnyObject>()];
        let _: () = msg_send![&*o.window, close];
    }
}

/// A snapshot's pixels: RGBA, premultiplied, sRGB, top row first.
pub struct Snapshot {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// An `NSImage` from a snapshot as [`Snapshot`] pixels (main thread).
fn pixels(image: *mut AnyObject) -> Result<Snapshot, String> {
    // SAFETY: an NSImage from WebKit; CoreGraphics draws it into our own buffer, which outlives
    // the context. The CGImage isn't ours to release ("Get" rule).
    unsafe {
        let cg: CgImage = msg_send![
            image,
            CGImageForProposedRect: null_mut::<NSRect>(),
            context: null_mut::<AnyObject>(),
            hints: null_mut::<AnyObject>()
        ];
        if cg.0.is_null() {
            return Err("the snapshot has no picture".into());
        }
        let (w, h) = (CGImageGetWidth(cg.0), CGImageGetHeight(cg.0));
        let mut rgba = vec![0u8; w * h * 4];
        // sRGB, so the numbers are the page's colors whatever the display's profile.
        let cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let ctx = CGBitmapContextCreate(
            rgba.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            cs,
            RGBA_PREMULTIPLIED,
        );
        CGColorSpaceRelease(cs);
        if ctx.is_null() {
            return Err("no drawing context for the snapshot".into());
        }
        CGContextDrawImage(
            ctx,
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w as f64, h as f64)),
            cg.0,
        );
        CGContextRelease(ctx);
        Ok(Snapshot {
            width: w as u32,
            height: h as u32,
            rgba,
        })
    }
}

fn take_snapshot(id: u64, tx: SyncSender<Result<Snapshot, String>>) {
    PAGES.with(|pages| {
        let pages = pages.borrow();
        let Some(o) = pages.get(&id) else {
            let _ = tx.send(Err("the page has closed".into()));
            return;
        };
        let Some(config_class) = class(c"WKSnapshotConfiguration") else {
            let _ = tx.send(Err("WebKit's snapshots are missing on this Mac".into()));
            return;
        };
        let slot = Cell::new(Some(tx));
        let block = RcBlock::new(move |image: *mut AnyObject, err: *mut AnyObject| {
            let Some(tx) = slot.take() else { return };
            let r = if image.is_null() {
                // SAFETY: an NSError or nil.
                let why: Option<Retained<NSString>> = if err.is_null() {
                    None
                } else {
                    unsafe { msg_send![err, localizedDescription] }
                };
                Err(why.map_or_else(|| "no snapshot".to_string(), |s| s.to_string()))
            } else {
                pixels(image)
            };
            let _ = tx.send(r);
        });
        // SAFETY: WebKit on the main thread; the block is copied by WebKit and called once.
        unsafe {
            let config: Retained<AnyObject> = msg_send![config_class, new];
            if responds(&config, c"setAfterScreenUpdates:") {
                // The picture after the page's latest paint, not an older one.
                let _: () = msg_send![&*config, setAfterScreenUpdates: true];
            }
            let _: () = msg_send![
                &*o.web,
                takeSnapshotWithConfiguration: &*config,
                completionHandler: &*block
            ];
        }
    });
}

// ---- The handle ----

/// A hidden page. Any thread may hold it; dropping it closes the page.
pub struct HiddenPage {
    id: u64,
    messages: Receiver<String>,
}

impl HiddenPage {
    /// Opens `url` in a page `width` × `height` points (CSS px). `one_x`: snapshots at one
    /// pixel per point where WebKit allows it, else at the display's scale.
    pub fn open(url: &str, width: u32, height: u32, one_x: bool) -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        let url = url.to_string();
        let built = mac_main::sync(MAIN_WAIT, move || {
            build(&url, f64::from(width), f64::from(height), one_x, tx).map(|objs| {
                PAGES.with(|p| p.borrow_mut().insert(id, objs));
            })
        })
        .ok_or("the main thread didn't answer")?;
        built?;
        Ok(Self { id, messages: rx })
    }

    /// The page's next message, waiting at most `timeout`.
    pub fn recv(&self, timeout: Duration) -> Result<String, mpsc::RecvTimeoutError> {
        self.messages.recv_timeout(timeout)
    }

    /// Calls `window.<function>(<json>)` in the page (in order with other calls).
    pub fn call(&self, function: &str, json: &str) {
        let literal = serde_json::to_string(json).unwrap_or_else(|_| "\"\"".into());
        let script = format!("window.{function}&&window.{function}({literal})");
        let id = self.id;
        mac_main::post(move || {
            PAGES.with(|pages| {
                let pages = pages.borrow();
                let Some(o) = pages.get(&id) else { return };
                let done = RcBlock::new(|_r: *mut AnyObject, _e: *mut AnyObject| {});
                let text = NSString::from_str(&script);
                // SAFETY: WebKit on the main thread.
                unsafe {
                    let _: () = msg_send![
                        &*o.web,
                        evaluateJavaScript: &*text,
                        completionHandler: &*done
                    ];
                }
            });
        });
    }

    /// The page's window number: the `windowID` ScreenCaptureKit lists it under
    /// (`crate::frames::mac_capture`).
    pub fn window_number(&self) -> Option<isize> {
        let id = self.id;
        mac_main::sync(MAIN_WAIT, move || {
            PAGES.with(|p| {
                p.borrow().get(&id).map(|o| {
                    // SAFETY: AppKit on the main thread.
                    let n: isize = unsafe { msg_send![&*o.window, windowNumber] };
                    n
                })
            })
        })
        .flatten()
    }

    /// The page's picture now, waiting at most `timeout`.
    pub fn snapshot(&self, timeout: Duration) -> Result<Snapshot, String> {
        let (tx, rx) = mpsc::sync_channel(1);
        let id = self.id;
        mac_main::post(move || take_snapshot(id, tx));
        rx.recv_timeout(timeout)
            .map_err(|_| "no snapshot in time".to_string())?
    }
}

impl Drop for HiddenPage {
    fn drop(&mut self) {
        let id = self.id;
        mac_main::post(move || {
            if let Some(o) = PAGES.with(|p| p.borrow_mut().remove(&id)) {
                close_objs(&o);
            }
        });
    }
}

// ---- PNG ----

/// A PNG of a `width` × `height` BGRA picture with straight alpha (AppKit's encoder, sRGB).
/// Any thread.
pub fn png(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    let (w, h) = (width as usize, height as usize);
    if bgra.len() < w * h * 4 {
        return Err("the picture is short".into());
    }
    let rep_class = class(c"NSBitmapImageRep").ok_or("AppKit is missing")?;
    let space_class = class(c"NSColorSpace").ok_or("AppKit is missing")?;
    let dict_class = class(c"NSDictionary").ok_or("Foundation is missing")?;
    autoreleasepool(|_| {
        // SAFETY: AppKit's bitmap and PNG encoding (thread-safe for our own reps); the rep's
        // buffer is `bytesPerRow × height` bytes, filled within its bounds.
        unsafe {
            let rep: objc2::rc::Allocated<AnyObject> = msg_send![rep_class, alloc];
            let space = NSString::from_str("NSCalibratedRGBColorSpace");
            let rep: Option<Retained<AnyObject>> = msg_send![
                rep,
                initWithBitmapDataPlanes: null_mut::<*mut u8>(),
                pixelsWide: w as isize,
                pixelsHigh: h as isize,
                bitsPerSample: 8isize,
                samplesPerPixel: 4isize,
                hasAlpha: true,
                isPlanar: false,
                colorSpaceName: &*space,
                bitmapFormat: ALPHA_NONPREMULTIPLIED,
                bytesPerRow: (w * 4) as isize,
                bitsPerPixel: 32isize
            ];
            let rep = rep.ok_or("no bitmap for the PNG")?;
            let data: *mut u8 = msg_send![&*rep, bitmapData];
            if data.is_null() {
                return Err("no bitmap for the PNG".to_string());
            }
            let out = std::slice::from_raw_parts_mut(data, w * h * 4);
            for (o, i) in out.chunks_exact_mut(4).zip(bgra.chunks_exact(4)) {
                o.copy_from_slice(&[i[2], i[1], i[0], i[3]]);
            }
            let srgb: Retained<AnyObject> = msg_send![space_class, sRGBColorSpace];
            let tagged: Option<Retained<AnyObject>> =
                msg_send![&*rep, bitmapImageRepByRetaggingWithColorSpace: &*srgb];
            let rep = tagged.unwrap_or(rep);
            let props: Retained<AnyObject> = msg_send![dict_class, dictionary];
            let png: Option<Retained<AnyObject>> =
                msg_send![&*rep, representationUsingType: FILE_TYPE_PNG, properties: &*props];
            let png = png.ok_or("PNG encoding failed")?;
            let len: usize = msg_send![&*png, length];
            let bytes: *const c_void = msg_send![&*png, bytes];
            if bytes.is_null() {
                return Err("PNG encoding failed".to_string());
            }
            Ok(std::slice::from_raw_parts(bytes.cast::<u8>(), len).to_vec())
        }
    })
}
