//! Work on the main thread (macOS): AppKit and WebKit objects live there, while render jobs (and,
//! later, NDI captures) run on their own threads. A closure goes to the main dispatch queue,
//! which the app's run loop serves; [`sync`] waits for its result with a timeout.
//!
//! Nothing runs at rest: each call is one queued closure.

use std::ffi::c_void;
use std::sync::mpsc;
use std::time::Duration;

// ---- libdispatch and pthread (declared by hand: libSystem, always linked) ----

#[repr(C)]
struct DispatchQueue {
    _private: [u8; 0],
}

extern "C" {
    /// The main queue (`dispatch_get_main_queue()` is a macro for its address).
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_async_f(
        queue: *const DispatchQueue,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
    fn pthread_main_np() -> i32;
}

type Job = Box<dyn FnOnce() + Send>;

extern "C" fn run_job(ctx: *mut c_void) {
    // SAFETY: `ctx` is the `Box<Job>` leaked by `post`, run exactly once.
    let job = unsafe { Box::from_raw(ctx.cast::<Job>()) };
    // A panic must not unwind into libdispatch.
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        objc2::rc::autoreleasepool(|_| job());
    }));
    if r.is_err() {
        tracing::error!("main thread: a queued task panicked");
    }
}

/// Whether the calling thread is the main thread.
pub fn is_main() -> bool {
    // SAFETY: no arguments, no state.
    unsafe { pthread_main_np() != 0 }
}

/// Runs `f` on the main thread, later (in order with other posts).
pub fn post(f: impl FnOnce() + Send + 'static) {
    let job: Box<Job> = Box::new(Box::new(f));
    // SAFETY: the main queue lives as long as the process; `run_job` takes the box back.
    unsafe {
        dispatch_async_f(
            std::ptr::addr_of!(_dispatch_main_q),
            Box::into_raw(job).cast(),
            run_job,
        );
    }
}

/// Runs `f` on the main thread and waits for its result, at most `timeout` (`None`: the main
/// thread didn't get to it in time). On the main thread itself it runs at once.
pub fn sync<R: Send + 'static>(
    timeout: Duration,
    f: impl FnOnce() -> R + Send + 'static,
) -> Option<R> {
    if is_main() {
        return Some(objc2::rc::autoreleasepool(|_| f()));
    }
    let (tx, rx) = mpsc::sync_channel(1);
    post(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(timeout).ok()
}
