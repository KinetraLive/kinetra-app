//! Frame outputs (NDI now, OMT later): the parts that don't touch the GPU or a library, shared by
//! the frame source (`crate::frames`) and its senders (`crate::ndi`).
//!
//! - [`FrameRate`]: the six output rates as exact fractions, and tick times without drift.
//! - [`PixelFormat`] / [`AlphaMode`]: what a frame holds and how its alpha is meant.
//! - [`Pool`]: reused frame buffers (one 1080p UYVA frame is 6.2 MB; allocating one per tick
//!   would churn the heap at 50–60 Hz).
//! - [`Mailbox`]: a one-slot, latest-wins hand-over between the output clock and a sender. The
//!   clock never waits on a sender; a frame the sender hasn't taken yet is replaced and counted
//!   as dropped.
//! - [`Lender`] / [`Lent`]: memory a sender lends its source to read a frame straight into (a
//!   DeckLink card frame), instead of a pooled frame and a second copy.
//! - [`FrameCounters`] / [`Samples`]: what happened, for status and measurements.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

/// An output frame rate, `num / den` frames per second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRate {
    pub num: u32,
    pub den: u32,
}

impl FrameRate {
    pub const R25: Self = Self { num: 25, den: 1 };
    pub const R29_97: Self = Self {
        num: 30000,
        den: 1001,
    };
    pub const R30: Self = Self { num: 30, den: 1 };
    pub const R50: Self = Self { num: 50, den: 1 };
    pub const R59_94: Self = Self {
        num: 60000,
        den: 1001,
    };
    pub const R60: Self = Self { num: 60, den: 1 };
    /// Every rate an output may use, slowest first.
    pub const ALL: [Self; 6] = [
        Self::R25,
        Self::R29_97,
        Self::R30,
        Self::R50,
        Self::R59_94,
        Self::R60,
    ];

    pub fn fps(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }

    /// The time of tick `index` after the first one, in ns. Computed from the index every time,
    /// so rounding never accumulates (29.97 stays exact over a day).
    pub fn tick_offset_ns(self, index: i64) -> i64 {
        (i128::from(index) * 1_000_000_000 * i128::from(self.den) / i128::from(self.num)) as i64
    }

    /// One frame's duration in ns (rounded down).
    pub fn period_ns(self) -> i64 {
        self.tick_offset_ns(1)
    }

    /// `"25"`, `"29.97"`, …, `"60"`: how the UI and logs write it.
    pub fn label(self) -> String {
        if self.den == 1 {
            self.num.to_string()
        } else {
            format!("{:.2}", self.fps())
        }
    }

    /// Parses a [`label`](Self::label) (also `"59.94"`-style input); only the six rates.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.label() == s.trim())
    }
}

/// What a frame's bytes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// 4:2:2 Y'CbCr (BT.709, limited range) in UYVY rows, then an 8-bit alpha plane: fill and
    /// key in one frame.
    Uyva,
    /// 4:2:2 Y'CbCr without alpha (composited over a background color).
    Uyvy,
    /// 8-bit BGRA (the fallback: the receiver side converts on the CPU).
    Bgra,
}

impl PixelFormat {
    /// Bytes per row of the first (or only) plane.
    pub fn stride(self, width: u32) -> usize {
        match self {
            Self::Uyva | Self::Uyvy => width as usize * 2,
            Self::Bgra => width as usize * 4,
        }
    }

    /// Bytes of one whole frame.
    pub fn frame_bytes(self, width: u32, height: u32) -> usize {
        let plane = self.stride(width) * height as usize;
        match self {
            Self::Uyva => plane + width as usize * height as usize,
            Self::Uyvy | Self::Bgra => plane,
        }
    }
}

/// How the color of a frame with alpha relates to its alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlphaMode {
    /// Color as if opaque; alpha separate (what most receivers assume).
    #[default]
    Straight,
    /// Color already multiplied by alpha (what the browser composites).
    Premultiplied,
}

/// Reused byte buffers of one size. Buffers come back when a [`PooledBuf`] drops; at most `keep`
/// are kept, more are freed.
pub struct Pool {
    size: usize,
    keep: usize,
    free: Mutex<Vec<Vec<u8>>>,
}

impl Pool {
    pub fn new(size: usize, keep: usize) -> Arc<Self> {
        Arc::new(Self {
            size,
            keep,
            free: Mutex::new(Vec::new()),
        })
    }

    /// A buffer of `size` bytes (contents undefined: the caller overwrites all of it).
    pub fn take(self: &Arc<Self>) -> PooledBuf {
        let reused = self.free.lock().ok().and_then(|mut f| f.pop());
        PooledBuf {
            buf: reused.unwrap_or_else(|| vec![0; self.size]),
            pool: Arc::downgrade(self),
        }
    }

    /// Frees the buffers waiting to be reused (the source went idle).
    pub fn trim(&self) {
        if let Ok(mut f) = self.free.lock() {
            *f = Vec::new();
        }
    }

    /// Buffers waiting to be reused (tests).
    pub fn idle(&self) -> usize {
        self.free.lock().map(|f| f.len()).unwrap_or(0)
    }
}

/// A buffer from a [`Pool`]; goes back to it on drop.
pub struct PooledBuf {
    buf: Vec<u8>,
    pool: Weak<Pool>,
}

impl std::ops::Deref for PooledBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.buf
    }
}

impl std::ops::DerefMut for PooledBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.buf
    }
}

impl Drop for PooledBuf {
    fn drop(&mut self) {
        if let Some(pool) = self.pool.upgrade() {
            if let Ok(mut free) = pool.free.lock() {
                if free.len() < pool.keep && self.buf.len() == pool.size {
                    free.push(std::mem::take(&mut self.buf));
                }
            }
        }
    }
}

/// One output frame, shared by every sender of a source (`Arc<Frame>`).
pub struct Frame {
    pub data: PooledBuf,
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub alpha: AlphaMode,
    pub rate: FrameRate,
    /// The output tick it was made for (0 = the first).
    pub tick: i64,
    /// When that tick was due, µs on the QPC clock.
    pub due_us: i64,
}

impl Frame {
    pub fn stride(&self) -> usize {
        self.format.stride(self.width)
    }
}

/// A one-slot, latest-wins hand-over. `put` never blocks; `take` waits up to a timeout.
pub struct Mailbox<T> {
    state: Mutex<(Option<T>, bool)>,
    ready: Condvar,
}

impl<T> Default for Mailbox<T> {
    fn default() -> Self {
        Self {
            state: Mutex::new((None, false)),
            ready: Condvar::new(),
        }
    }
}

impl<T> Mailbox<T> {
    /// Leaves `item` for the taker. Returns the item it replaced (not taken in time), or the item
    /// itself when the mailbox is closed.
    pub fn put(&self, item: T) -> Option<T> {
        let Ok(mut s) = self.state.lock() else {
            return Some(item);
        };
        if s.1 {
            return Some(item);
        }
        let old = s.0.replace(item);
        drop(s);
        self.ready.notify_one();
        old
    }

    /// The waiting item, waiting up to `timeout` for one. `None` on timeout or once closed and
    /// empty.
    pub fn take(&self, timeout: Duration) -> Option<T> {
        let deadline = Instant::now() + timeout;
        let mut s = self.state.lock().ok()?;
        loop {
            if let Some(item) = s.0.take() {
                return Some(item);
            }
            if s.1 {
                return None;
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            s = self.ready.wait_timeout(s, deadline - now).ok()?.0;
        }
    }

    /// Stops the hand-over: later `put`s are refused and a waiting `take` returns.
    pub fn close(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.1 = true;
            s.0 = None;
        }
        self.ready.notify_all();
    }

    /// Nothing waits to be taken.
    pub fn is_empty(&self) -> bool {
        self.state.lock().map(|s| s.0.is_none()).unwrap_or(true)
    }

    pub fn is_closed(&self) -> bool {
        self.state.lock().map(|s| s.1).unwrap_or(true)
    }
}

/// Rows of a frame to fill: every `step`th row from `first`. All rows, or one field of an
/// interlaced frame (every second row).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rows {
    pub first: usize,
    pub step: usize,
}

impl Rows {
    pub const ALL: Self = Self { first: 0, step: 1 };

    /// One field: rows `first`, `first + 2`, … (`first` 0 = the upper field).
    pub fn field(first: usize) -> Self {
        Self { first, step: 2 }
    }
}

/// Memory a sender lends its frame source so a picture is read back straight into it (a DeckLink
/// card frame): one copy, GPU read-back → card, and no pooled frame in between.
#[derive(Debug)]
pub struct Lent {
    ptr: *mut u8,
    len: usize,
    /// Bytes per row in the lent memory.
    pub stride: usize,
    pub height: usize,
    /// The rows to fill.
    pub rows: Rows,
    /// The sender's own handle for the memory.
    pub tag: usize,
}

// SAFETY: a `Lent` is the only way to the memory while it's lent (see `Lent::new`).
unsafe impl Send for Lent {}

impl Lent {
    /// # Safety
    /// `ptr..ptr + len` must stay valid, and must not be read or written other than through this
    /// `Lent`, until the lender has it back (`Lender::take_filled`, `Lender::close`).
    pub unsafe fn new(
        ptr: *mut u8,
        len: usize,
        stride: usize,
        height: usize,
        rows: Rows,
        tag: usize,
    ) -> Self {
        Self {
            ptr,
            len,
            stride,
            height,
            rows,
            tag,
        }
    }

    /// The same memory, to fill other rows (the second field into the frame holding the first).
    pub fn with_rows(mut self, rows: Rows) -> Self {
        self.rows = rows;
        self
    }

    /// Copies this lent's rows from a picture of `height` rows of `row` bytes, `pitch` bytes apart
    /// in `src` (a mapped GPU read-back). `false`, writing nothing, when the picture's size isn't
    /// the lent memory's.
    pub fn fill(&mut self, src: &[u8], pitch: usize, row: usize, height: usize) -> bool {
        if row != self.stride
            || height != self.height
            || pitch < row
            || self.stride * self.height > self.len
            || src.len() < pitch * height.saturating_sub(1) + row
            || self.rows.step == 0
        {
            return false;
        }
        // SAFETY: `Lent::new`'s contract; the bounds were checked above.
        let dst = unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) };
        for y in (self.rows.first..height).step_by(self.rows.step) {
            dst[y * self.stride..(y + 1) * self.stride]
                .copy_from_slice(&src[y * pitch..y * pitch + row]);
        }
        true
    }

    /// Writes this lent's rows with `write(y, row)`, each `row` being `stride` bytes of the lent
    /// memory, for a picture of `height` rows of `row_bytes` (a CPU conversion: macOS). `false`,
    /// writing nothing, when the picture's size isn't the lent memory's.
    pub fn fill_with(
        &mut self,
        row_bytes: usize,
        height: usize,
        mut write: impl FnMut(usize, &mut [u8]),
    ) -> bool {
        if row_bytes != self.stride
            || height != self.height
            || self.stride * self.height > self.len
            || self.rows.step == 0
        {
            return false;
        }
        // SAFETY: `Lent::new`'s contract; the bounds were checked above.
        let dst = unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) };
        for y in (self.rows.first..height).step_by(self.rows.step) {
            write(y, &mut dst[y * self.stride..(y + 1) * self.stride]);
        }
        true
    }
}

/// The hand-over of [`Lent`] memory between a sender and its frame source: the sender lends one
/// piece at a time, the source fills it on a tick with a new picture and gives it back. The source
/// fills nothing while the sender hasn't taken the last filled one (the GPU keeps only the newest
/// picture meanwhile), so neither ever waits on the other.
#[derive(Default)]
pub struct Lender {
    state: Mutex<LendState>,
    ready: Condvar,
}

#[derive(Default)]
struct LendState {
    empty: Option<Lent>,
    filled: Option<Lent>,
    writing: bool,
    closed: bool,
}

impl Lender {
    fn lock(&self) -> std::sync::MutexGuard<'_, LendState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Sender: the source has nothing to fill and nothing waits to be taken (lend now).
    pub fn needs(&self) -> bool {
        let s = self.lock();
        !s.closed && !s.writing && s.empty.is_none() && s.filled.is_none()
    }

    /// Sender: lends `l` to fill. Gives it back when closed or something is lent already.
    pub fn lend(&self, l: Lent) -> Result<(), Lent> {
        let mut s = self.lock();
        if s.closed || s.writing || s.empty.is_some() {
            return Err(l);
        }
        s.empty = Some(l);
        Ok(())
    }

    /// Source: the lent memory to fill now, if there is any and the last filled one was taken.
    pub fn take_empty(&self) -> Option<Lent> {
        let mut s = self.lock();
        if s.closed || s.filled.is_some() {
            return None;
        }
        let l = s.empty.take()?;
        s.writing = true;
        Some(l)
    }

    /// Source: done with `l`; `filled` = it holds a new picture (else it's lent again as it was).
    pub fn give(&self, l: Lent, filled: bool) {
        let mut s = self.lock();
        s.writing = false;
        if !s.closed {
            if filled {
                s.filled = Some(l);
            } else {
                s.empty = Some(l);
            }
        }
        drop(s);
        self.ready.notify_all();
    }

    /// Sender: a filled picture, waiting up to `timeout`. `None` on timeout or once closed.
    pub fn take_filled(&self, timeout: Duration) -> Option<Lent> {
        let deadline = Instant::now() + timeout;
        let mut s = self.lock();
        loop {
            if s.closed {
                return None;
            }
            if let Some(l) = s.filled.take() {
                return Some(l);
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            s = self
                .ready
                .wait_timeout(s, deadline - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }

    /// Ends the hand-over: nothing more is lent or filled. Waits until a fill in progress is done,
    /// so the lent memory can be freed once this returns.
    pub fn close(&self) {
        let mut s = self.lock();
        s.closed = true;
        s.empty = None;
        s.filled = None;
        while s.writing {
            s = self
                .ready
                .wait(s)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        drop(s);
        self.ready.notify_all();
    }

    pub fn is_closed(&self) -> bool {
        self.lock().closed
    }

    /// A filled picture waits for the sender.
    pub fn has_filled(&self) -> bool {
        self.lock().filled.is_some()
    }
}

/// A card's frame clock: the card's driver calls [`CardTicks::tick`] each time it finished a frame
/// (DeckLink `ScheduledFrameCompleted`); a frame source paced by the card waits on it. Never
/// blocks the caller beyond a short lock.
#[derive(Default)]
pub struct CardTicks {
    count: Mutex<u64>,
    ready: Condvar,
}

impl CardTicks {
    pub fn tick(&self) {
        if let Ok(mut c) = self.count.lock() {
            *c += 1;
        }
        self.ready.notify_all();
    }

    /// Ticks so far.
    pub fn count(&self) -> u64 {
        self.count.lock().map(|c| *c).unwrap_or(0)
    }

    /// Waits up to `timeout` for a tick after `seen`; the count then, `None` on timeout.
    pub fn wait_after(&self, seen: u64, timeout: Duration) -> Option<u64> {
        let deadline = Instant::now() + timeout;
        let mut c = self.count.lock().ok()?;
        loop {
            if *c > seen {
                return Some(*c);
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            c = self.ready.wait_timeout(c, deadline - now).ok()?.0;
        }
    }
}

/// Counters of one frame source (all monotonic; readers diff them).
#[derive(Default)]
pub struct FrameCounters {
    /// Output ticks handled.
    pub ticks: AtomicU64,
    /// Frames the page produced (captures).
    pub captured: AtomicU64,
    /// Ticks that reused the previous frame because the page drew nothing new (normal for still
    /// graphics).
    pub repeated: AtomicU64,
    /// Ticks that reused the previous frame because the GPU hadn't finished the new one.
    pub late: AtomicU64,
    /// Ticks whose clock woke more than one frame late (the machine was busy).
    pub missed: AtomicU64,
    /// Ticks skipped because no sender wanted frames (no receiver).
    pub idle: AtomicU64,
}

/// A snapshot of [`FrameCounters`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrameCountersView {
    pub ticks: u64,
    pub captured: u64,
    pub repeated: u64,
    pub late: u64,
    pub missed: u64,
    pub idle: u64,
}

impl FrameCounters {
    pub fn view(&self) -> FrameCountersView {
        let g = |a: &AtomicU64| a.load(Ordering::Relaxed);
        FrameCountersView {
            ticks: g(&self.ticks),
            captured: g(&self.captured),
            repeated: g(&self.repeated),
            late: g(&self.late),
            missed: g(&self.missed),
            idle: g(&self.idle),
        }
    }
}

/// Timing samples in µs for measurements; off (nothing kept) unless enabled. Capped so a
/// forgotten switch can't grow without bound (one hour at 60 Hz).
#[derive(Default)]
pub struct Samples {
    on: std::sync::atomic::AtomicBool,
    values: Mutex<Vec<u32>>,
}

const SAMPLES_MAX: usize = 216_000;

impl Samples {
    pub fn enable(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }

    pub fn push(&self, d: Duration) {
        if self.on.load(Ordering::Relaxed) {
            if let Ok(mut v) = self.values.lock() {
                if v.len() < SAMPLES_MAX {
                    v.push(d.as_micros().min(u128::from(u32::MAX)) as u32);
                }
            }
        }
    }

    /// Takes the samples so far (sorted ascending), leaving none.
    pub fn drain_sorted(&self) -> Vec<u32> {
        let mut v = self
            .values
            .lock()
            .map(|mut v| std::mem::take(&mut *v))
            .unwrap_or_default();
        v.sort_unstable();
        v
    }
}

/// Nearest-rank percentile of sorted values (`p` in 0..=1); `None` when empty.
pub fn percentile(sorted: &[u32], p: f64) -> Option<u32> {
    if sorted.is_empty() {
        return None;
    }
    let i = ((sorted.len() - 1) as f64 * p.clamp(0.0, 1.0)).round() as usize;
    Some(sorted[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_are_exact_fractions_without_drift() {
        assert_eq!(FrameRate::R50.period_ns(), 20_000_000);
        assert_eq!(FrameRate::R25.tick_offset_ns(25), 1_000_000_000);
        // 29.97 over 24 h: tick 2_589_408 (= 24 h × 30000/1001) lands on the day exactly.
        let day_ticks = 24 * 3600 * 30000 / 1001;
        let t = FrameRate::R29_97.tick_offset_ns(day_ticks);
        assert!((t - 86_400_000_000_000).abs() < FrameRate::R29_97.period_ns());
        // No accumulation: summing periods drifts, the index formula doesn't.
        let summed = FrameRate::R59_94.period_ns() * 1_000_000;
        assert_ne!(summed, FrameRate::R59_94.tick_offset_ns(1_000_000));
        assert_eq!(FrameRate::R59_94.tick_offset_ns(60_000), 1_001_000_000_000);
    }

    #[test]
    fn rate_labels_round_trip() {
        let labels: Vec<String> = FrameRate::ALL.iter().map(|r| r.label()).collect();
        assert_eq!(labels, ["25", "29.97", "30", "50", "59.94", "60"]);
        for r in FrameRate::ALL {
            assert_eq!(FrameRate::parse(&r.label()), Some(r));
        }
        assert_eq!(FrameRate::parse("24"), None);
        assert_eq!(FrameRate::parse(" 50 "), Some(FrameRate::R50));
    }

    #[test]
    fn frame_sizes() {
        assert_eq!(PixelFormat::Uyva.frame_bytes(1920, 1080), 1920 * 1080 * 3);
        assert_eq!(PixelFormat::Uyvy.frame_bytes(1920, 1080), 1920 * 1080 * 2);
        assert_eq!(PixelFormat::Bgra.frame_bytes(1920, 1080), 1920 * 1080 * 4);
        assert_eq!(PixelFormat::Uyva.stride(1280), 2560);
    }

    #[test]
    fn pool_reuses_up_to_keep() {
        let pool = Pool::new(16, 2);
        let (a, b, c) = (pool.take(), pool.take(), pool.take());
        assert_eq!(a.len(), 16);
        drop((a, b, c));
        assert_eq!(pool.idle(), 2);
        let d = pool.take();
        assert_eq!(pool.idle(), 1);
        pool.trim();
        assert_eq!(pool.idle(), 0);
        drop(pool);
        drop(d); // the pool is gone: the buffer is just freed
    }

    #[test]
    fn mailbox_keeps_only_the_latest() {
        let m = Mailbox::default();
        assert_eq!(m.put(1), None);
        assert_eq!(
            m.put(2),
            Some(1),
            "an untaken item is replaced and handed back"
        );
        assert_eq!(m.take(Duration::ZERO), Some(2));
        assert_eq!(m.take(Duration::from_millis(5)), None);
    }

    #[test]
    fn mailbox_close_wakes_the_taker_and_refuses_puts() {
        let m = Arc::new(Mailbox::default());
        let m2 = m.clone();
        let t = std::thread::spawn(move || m2.take(Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(20));
        m.close();
        assert_eq!(t.join().ok().flatten(), None::<i32>);
        assert_eq!(m.put(3), Some(3));
        assert!(m.is_closed());
    }

    #[test]
    fn mailbox_take_wakes_on_put() {
        let m = Arc::new(Mailbox::default());
        let m2 = m.clone();
        let t = std::thread::spawn(move || m2.take(Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(m.put(7), None);
        assert_eq!(t.join().ok().flatten(), Some(7));
    }

    #[test]
    fn samples_only_when_enabled() {
        let s = Samples::default();
        s.push(Duration::from_millis(1));
        assert!(s.drain_sorted().is_empty());
        s.enable(true);
        for ms in [3, 1, 2] {
            s.push(Duration::from_millis(ms));
        }
        let v = s.drain_sorted();
        assert_eq!(v, [1000, 2000, 3000]);
        assert_eq!(percentile(&v, 0.5), Some(2000));
        assert_eq!(percentile(&v, 0.99), Some(3000));
        assert_eq!(percentile(&[], 0.5), None);
    }

    fn lent(buf: &mut [u8], stride: usize, height: usize, rows: Rows) -> Lent {
        // SAFETY: the test keeps `buf` alive and untouched while lent.
        unsafe { Lent::new(buf.as_mut_ptr(), buf.len(), stride, height, rows, 7) }
    }

    #[test]
    fn a_lent_frame_takes_all_rows_or_one_field_and_refuses_another_size() {
        // A 2-pixel-wide, 4-row picture, rows padded to a pitch of 12 bytes (read-back style).
        let src: Vec<u8> = (0..4u8).flat_map(|y| [y + 1; 12]).collect();
        let mut card = vec![0u8; 8 * 4];
        assert!(lent(&mut card, 8, 4, Rows::ALL).fill(&src, 12, 8, 4));
        let rows: Vec<u8> = card.chunks(8).map(|r| r[0]).collect();
        assert_eq!(rows, [1, 2, 3, 4]);
        assert!(
            card.chunks(8).all(|r| r.iter().all(|v| *v == r[0])),
            "padding not copied"
        );

        // Fields: the upper rows from one capture, the lower from the next.
        let mut card = vec![0u8; 8 * 4];
        let a = vec![10u8; 12 * 4];
        let b = vec![20u8; 12 * 4];
        let l = lent(&mut card, 8, 4, Rows::field(0));
        let mut l = l;
        assert!(l.fill(&a, 12, 8, 4));
        let mut l = l.with_rows(Rows::field(1));
        assert!(l.fill(&b, 12, 8, 4));
        let rows: Vec<u8> = card.chunks(8).map(|r| r[0]).collect();
        assert_eq!(rows, [10, 20, 10, 20]);

        // Another size: nothing written.
        let mut card = vec![0u8; 8 * 4];
        assert!(!lent(&mut card, 8, 4, Rows::ALL).fill(&src, 12, 8, 3));
        assert!(!lent(&mut card, 8, 4, Rows::ALL).fill(&src, 12, 4, 4));
        assert!(!lent(&mut card[..16], 8, 4, Rows::ALL).fill(&src, 12, 8, 4));
        assert!(card.iter().all(|v| *v == 0));
    }

    #[test]
    fn the_lender_hands_one_frame_at_a_time_and_close_waits_for_a_fill() {
        let mut mem = vec![0u8; 16];
        let lender = Arc::new(Lender::default());
        assert!(lender.needs());
        assert!(lender.take_empty().is_none(), "nothing lent yet");
        lender.lend(lent(&mut mem, 8, 2, Rows::ALL)).unwrap();
        assert!(!lender.needs());
        assert!(
            lender.lend(lent(&mut mem, 8, 2, Rows::ALL)).is_err(),
            "one at a time"
        );
        let l = lender.take_empty().unwrap();
        assert!(lender.take_filled(Duration::ZERO).is_none());
        // Not filled (no new picture): lent again as it was.
        lender.give(l, false);
        let l = lender.take_empty().unwrap();
        lender.give(l, true);
        assert!(
            lender.take_empty().is_none(),
            "nothing to fill until the picture is taken"
        );
        assert_eq!(lender.take_filled(Duration::ZERO).unwrap().tag, 7);
        assert!(lender.needs());

        // Close waits for a fill in progress, then refuses everything.
        lender.lend(lent(&mut mem, 8, 2, Rows::ALL)).unwrap();
        let l = lender.take_empty().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let other = lender.clone();
        let t = std::thread::spawn(move || {
            other.close();
            tx.send(()).unwrap();
        });
        assert!(
            rx.recv_timeout(Duration::from_millis(50)).is_err(),
            "close waited"
        );
        lender.give(l, true);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        t.join().unwrap();
        assert!(lender.is_closed() && !lender.needs());
        assert!(lender.take_filled(Duration::ZERO).is_none());
        assert!(lender.lend(lent(&mut mem, 8, 2, Rows::ALL)).is_err());
    }
}
