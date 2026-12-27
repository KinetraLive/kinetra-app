//! Render jobs (for editing tools; `docs/CONTROL_API.md` "Render jobs"): one
//! graphic's time on air rendered frame by frame, as PNGs with straight alpha. This is the part
//! every platform shares:
//!
//! - frame times, computed exactly from the frame number ([`frame_ms`], [`due`]);
//! - the job's script: the renderer messages a page needs, built with the live rules' own ops
//!   ([`script`]), so a render draws what the outputs drew;
//! - the frame-number row under the picture ([`read_mark`]);
//! - the driver ([`Renderer`]): it feeds a render page (`?render=1`, `renderer/src/render.ts`)
//!   one frame at a time through a [`Page`], skips frames the page says can't change, and turns
//!   repeated pictures into holds.
//!
//! A platform supplies a [`Backend`] that opens pages: Windows captures a WebView2 page on the
//! GPU (`src-tauri/src/render.rs`), macOS takes WebKit snapshots of a page behind the desktop picture
//! (`src-tauri/src/render_mac.rs`). Nothing here runs unless a
//! job does: no task, thread or page at rest.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::json;

use super::frame_out::FrameRate;
use super::live::{LayerLive, LiveState, ScreenLive};
use super::protocol::{Fields, ScreenInfo, ServerMsg};

#[cfg(test)]
mod tests;

/// The screen id a render page shows (reserved: never listed, never a project screen).
pub const SCREEN_ID: &str = "__render";
/// How long a graphic with no `out` stays on after its last event (the spec's `hold_us`).
pub const DEFAULT_HOLD_US: u64 = 10_000_000;
/// After `out`, the out-animation ends by itself (the renderer caps it at 3 s); a job never runs
/// longer than this past `out`.
pub const OUT_LIMIT_US: u64 = 10_000_000;
/// Bits in the frame-number row: 32 of the frame number, then their complement.
pub const MARK_BITS: usize = 64;
/// The row's width in pixels (2 a bit).
pub const MARK_WIDTH: u32 = MARK_BITS as u32 * 2;

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum RenderError {
    /// The job can't be rendered as given.
    #[error("{0}")]
    Invalid(String),
    /// The page reported an error or answered nonsense.
    #[error("render page: {0}")]
    Page(String),
    /// The page or the capture didn't answer in time.
    #[error("render page didn't answer ({0})")]
    Timeout(&'static str),
    /// Capturing or encoding failed.
    #[error("render capture: {0}")]
    Capture(String),
}

// ---- Time -------------------------------------------------------------------------------------

/// Frame `k`'s time in ms after the `in`: `first_us + k × den/num` s, computed from `k`, never
/// by adding frames up.
pub fn frame_ms(first_us: u64, k: u64, rate: FrameRate) -> f64 {
    let num = rate.num as u128;
    let n = first_us as u128 * num + k as u128 * rate.den as u128 * 1_000_000;
    n as f64 / (num as f64 * 1000.0)
}

/// Whether something at `t_us` has happened by frame `k` (exact integer math).
pub fn due(t_us: u64, first_us: u64, k: u64, rate: FrameRate) -> bool {
    let num = rate.num as u128;
    t_us as u128 * num <= first_us as u128 * num + k as u128 * rate.den as u128 * 1_000_000
}

/// The first frame whose time is at or after `t_us`.
pub fn frame_at(t_us: u64, first_us: u64, rate: FrameRate) -> u64 {
    if t_us <= first_us {
        return 0;
    }
    let n = (t_us - first_us) as u128 * rate.num as u128;
    let d = rate.den as u128 * 1_000_000;
    n.div_ceil(d) as u64
}

/// The first frame whose time is at or after `ms` (a time the page reported; a nanosecond of
/// rounding is forgiven).
pub fn frame_at_ms(ms: f64, first_us: u64, rate: FrameRate) -> u64 {
    let per_frame_ms = rate.den as f64 * 1000.0 / rate.num as f64;
    let k = (ms - first_us as f64 / 1000.0) / per_frame_ms;
    (k - 1e-6).ceil().max(0.0) as u64
}

// ---- Script -----------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    In,
    Update,
    Out,
}

/// One as-run event of the graphic, its time relative to the `in`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Event {
    pub t_us: u64,
    pub kind: EventKind,
    /// 0–100; absent = unchanged.
    #[serde(default)]
    pub opacity: Option<u8>,
    /// Full values (not a diff), as in the as-run stream.
    #[serde(default)]
    pub values: Fields,
}

/// A renderer message due at `t_us` after the `in`.
#[derive(Debug, Clone, PartialEq)]
pub struct Timed {
    pub t_us: u64,
    pub msg: ServerMsg,
}

/// What the page is fed, and when the graphic ends.
#[derive(Debug, Clone)]
pub struct Script {
    /// In time order; the first ones (at 0) draw the screen and take the layer in.
    pub msgs: Vec<Timed>,
    /// When the `out` happens (the job ends once the page shows nothing after it).
    pub out_us: Option<u64>,
    /// Without an `out`: the job ends here, with no out-animation.
    pub end_us: u64,
    /// Things that make the render differ from what aired.
    pub warnings: Vec<String>,
}

/// Builds a job's script from the layer as it aired (its look, variables, rect and sizing; off
/// air, any field values) and its events. The screen is drawn transparent at its own size; only
/// this layer is on it.
pub fn script(
    screen: (u32, u32),
    layer: LayerLive,
    events: &[Event],
    hold_us: u64,
) -> Result<Script, RenderError> {
    let bad = |m: &str| Err(RenderError::Invalid(m.into()));
    let Some(first) = events.first() else {
        return bad("a job needs its events");
    };
    if first.kind != EventKind::In || first.t_us != 0 {
        return bad("the first event must be the `in`, at 0");
    }
    if events.windows(2).any(|w| w[1].t_us < w[0].t_us) {
        return bad("events must be in time order");
    }
    if events[1..].iter().any(|e| e.kind == EventKind::In) {
        return bad("a job has one `in`");
    }
    if let Some(i) = events.iter().position(|e| e.kind == EventKind::Out) {
        if i + 1 != events.len() {
            return bad("nothing can follow the `out`");
        }
    }
    let mut warnings = Vec::new();
    let mut known = |values: &Fields, layer: &LayerLive| -> Fields {
        let mut out = Fields::new();
        for (k, v) in values {
            if layer.template.has_field(k) {
                out.insert(k.clone(), v.clone());
            } else {
                let w =
                    format!("The template has no field \"{k}\" any more; its value is left out.");
                if !warnings.contains(&w) {
                    warnings.push(w);
                }
            }
        }
        out
    };

    let mut layer = layer;
    let id = layer.id.clone();
    layer.on_air = false;
    let first_values = known(&first.values, &layer);
    layer.fields.extend(first_values);
    if let Some(o) = first.opacity {
        layer.opacity = o.min(100);
    }
    let info = ScreenInfo {
        id: SCREEN_ID.into(),
        name: "Render".into(),
        width: screen.0,
        height: screen.1,
        background: "transparent".into(),
    };
    let mut state = LiveState {
        screens: vec![ScreenLive {
            info,
            layers: vec![layer],
            preview: Default::default(),
        }],
        studio: false,
    };
    let page = |e| RenderError::Invalid(format!("{e}"));
    let mut msgs = Vec::new();
    let at = |t_us, m: Vec<ServerMsg>, out: &mut Vec<Timed>| {
        out.extend(m.into_iter().map(|msg| Timed { t_us, msg }));
    };
    at(0, vec![state.screens[0].snapshot()], &mut msgs);
    at(0, state.show(SCREEN_ID, &id).map_err(page)?, &mut msgs);
    let mut out_us = None;
    for e in &events[1..] {
        match e.kind {
            EventKind::In => {}
            EventKind::Update => {
                let l = state.layer_mut(SCREEN_ID, &id).map_err(page)?;
                let values = known(&e.values, l);
                at(
                    e.t_us,
                    state.set_fields(SCREEN_ID, &id, values).map_err(page)?,
                    &mut msgs,
                );
                if let Some(o) = e.opacity.map(|o| o.min(100)) {
                    let l = state.layer_mut(SCREEN_ID, &id).map_err(page)?;
                    if l.opacity != o {
                        l.opacity = o;
                        let layer = l.to_wire();
                        at(e.t_us, vec![ServerMsg::Layer { layer }], &mut msgs);
                    }
                }
            }
            EventKind::Out => {
                at(e.t_us, state.hide(SCREEN_ID, &id).map_err(page)?, &mut msgs);
                out_us = Some(e.t_us);
            }
        }
    }
    let last = events.last().map_or(0, |e| e.t_us);
    Ok(Script {
        msgs,
        out_us,
        end_us: match out_us {
            Some(o) => o.saturating_add(OUT_LIMIT_US),
            None => last.saturating_add(hold_us),
        },
        warnings,
    })
}

// ---- The frame-number row --------------------------------------------------------------------

/// The frame number written in the row under the picture (BGRA pixels, at least
/// [`MARK_WIDTH`] of them), or `None` when the row doesn't hold one (an older picture, or the
/// page hasn't drawn it yet).
pub fn read_mark(row: &[u8]) -> Option<u32> {
    if row.len() < MARK_WIDTH as usize * 4 {
        return None;
    }
    let mut bits = 0u64;
    for i in 0..MARK_BITS {
        // The middle of each 2-pixel cell's first pixel; green, which no alpha mode changes for
        // opaque black and white.
        let px = &row[i * 2 * 4..i * 2 * 4 + 4];
        if px[3] < 128 {
            return None;
        }
        bits = bits << 1 | u64::from(px[1] > 127);
    }
    let (k, check) = ((bits >> 32) as u32, bits as u32);
    (check == !k).then_some(k)
}

// ---- Pixels from a snapshot --------------------------------------------------------------------

/// A snapshot's pixels (RGBA, premultiplied, `sw` × `sh`, top row first) as the picture a
/// [`Page::grab`] returns: `w` × `h` BGRA with straight alpha. A snapshot taken at a whole
/// multiple of the size (a Retina display draws 2 × 2 pixels per CSS px) is averaged down box
/// by box, in premultiplied values, so edges stay as smooth as the display drew them; any other
/// size is sampled at the nearest pixel. `None` when the bytes don't hold `sw` × `sh` pixels.
pub fn straight_bgra(rgba: &[u8], sw: u32, sh: u32, w: u32, h: u32) -> Option<Vec<u8>> {
    let (sw, sh, w, h) = (sw as usize, sh as usize, w as usize, h as usize);
    if w == 0 || h == 0 || sw == 0 || sh == 0 || rgba.len() < sw * sh * 4 {
        return None;
    }
    let mut out = vec![0u8; w * h * 4];
    let whole = sw % w == 0 && sh % h == 0 && sw / w == sh / h;
    for y in 0..h {
        for x in 0..w {
            let px = if whole {
                let s = sw / w;
                let mut sum = [0u32; 4];
                for dy in 0..s {
                    let row = (y * s + dy) * sw;
                    for dx in 0..s {
                        let i = (row + x * s + dx) * 4;
                        for c in 0..4 {
                            sum[c] += u32::from(rgba[i + c]);
                        }
                    }
                }
                let n = (s * s) as u32;
                sum.map(|v| ((v + n / 2) / n) as u8)
            } else {
                let i = ((y * sh / h) * sw + x * sw / w) * 4;
                [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
            };
            let [r, g, b, a] = px;
            let o = (y * w + x) * 4;
            out[o + 3] = a;
            if a > 0 {
                let un =
                    |c: u8| ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
                out[o] = un(b);
                out[o + 1] = un(g);
                out[o + 2] = un(r);
            }
        }
    }
    Some(out)
}

// ---- The driver ------------------------------------------------------------------------------

/// A render page, opened by a [`Backend`] at the job's size (its frame-number row below).
pub trait Page: Send {
    /// Sends a message to the page (JSON).
    fn post(&mut self, json: &str) -> Result<(), RenderError>;
    /// The page's next message (JSON), waiting at most `timeout`.
    fn recv(&mut self, timeout: Duration) -> Result<String, RenderError>;
    /// The picture of frame `k` once it's on screen: width × height BGRA, straight alpha, the
    /// frame-number row checked and cut off.
    fn grab(&mut self, k: u64, timeout: Duration) -> Result<Vec<u8>, RenderError>;
    /// A PNG of a width × height BGRA picture with straight alpha.
    fn encode_png(&mut self, w: u32, h: u32, bgra: &[u8]) -> Result<Vec<u8>, RenderError>;
}

/// Opens render pages (one platform's capture).
pub trait Backend: Send + Sync {
    /// A page `width` × `height` CSS px (the frame-number row is the backend's business).
    fn open(&self, width: u32, height: u32) -> Result<Box<dyn Page>, RenderError>;
}

/// One render job, ready to run.
#[derive(Debug, Clone)]
pub struct Job {
    pub width: u32,
    pub height: u32,
    pub rate: FrameRate,
    /// Frame 0's time after the `in` (0 ≤ x < one frame).
    pub first_frame_us: u64,
    /// The `in`'s wall clock (µs since the epoch): clocks and timers show the time they showed.
    pub start_at_us: u64,
    pub script: Script,
    /// The first frame to send (earlier frames are applied, not sent).
    pub from: u64,
    /// The frame to stop before (`None`: until the graphic ends).
    pub to: Option<u64>,
}

/// What the driver sends next, in order. Frame numbers are implicit: frames follow on from
/// `from`, each PNG the next frame and each hold the frames up to `until`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    Png(Vec<u8>),
    /// The frames from the next one up to `until` (excluded) repeat the last picture.
    Hold {
        until: u64,
    },
    Warning {
        frame: u64,
        message: String,
    },
    /// After the last frame: how many frames the job had.
    End {
        frames: u64,
    },
}

/// How long the page may take to start, and to draw one frame.
pub const LOAD_TIMEOUT: Duration = Duration::from_secs(20);
pub const FRAME_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Deserialize)]
struct Reply {
    t: String,
    #[serde(default)]
    k: Option<u64>,
    #[serde(default)]
    empty: bool,
    #[serde(default)]
    next: Option<f64>,
    #[serde(default)]
    message: Option<String>,
}

/// Counts, for tests and logs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Frames the page drew (rendered).
    pub drawn: u64,
    /// Frames captured from the screen (drawn and not empty).
    pub grabbed: u64,
    pub pngs: u64,
}

/// Runs one job on one page: call [`Renderer::next_out`] until it returns `None`. Each call does at
/// most one frame's work, so the caller paces it (back-pressure: the stream's acknowledgements).
pub struct Renderer {
    page: Box<dyn Page>,
    job: Job,
    k: u64,
    script_at: usize,
    /// Frames before this one are settled (sent or held).
    stop: Option<u64>,
    /// The hash of the last picture sent.
    last: Option<u64>,
    /// A run of repeated frames not yet announced: frames up to here (excluded) repeat.
    held_to: Option<u64>,
    queue: VecDeque<Out>,
    done: bool,
    empty_png: Option<Vec<u8>>,
    warnings: Vec<String>,
    /// Every page warning queued so far (each goes out once per job).
    warned: Vec<String>,
    pub stats: Stats,
}

impl Renderer {
    /// Waits for the page to load and gives it the job.
    pub fn start(mut page: Box<dyn Page>, job: Job) -> Result<Self, RenderError> {
        if job.width == 0 || job.height == 0 || job.rate.num == 0 || job.rate.den == 0 {
            return Err(RenderError::Invalid("a job needs a size and a rate".into()));
        }
        if job.to.is_some_and(|to| to <= job.from) {
            return Err(RenderError::Invalid(
                "`frames.to` must come after `frames.from`".into(),
            ));
        }
        let deadline = Instant::now() + LOAD_TIMEOUT;
        loop {
            let r = reply(&page.recv(left(deadline))?)?;
            if r.t == "loaded" {
                break;
            }
        }
        page.post(
            &json!({
                "t": "job",
                "w": job.width,
                "h": job.height,
                "start": job.start_at_us as f64 / 1000.0,
            })
            .to_string(),
        )?;
        let warnings = job.script.warnings.clone();
        Ok(Self {
            page,
            k: job.from,
            job,
            script_at: 0,
            stop: None,
            last: None,
            held_to: None,
            queue: VecDeque::new(),
            done: false,
            empty_png: None,
            warnings,
            warned: Vec::new(),
            stats: Stats::default(),
        })
    }

    /// The next thing to send, or `None` once the job has ended (after [`Out::End`]).
    pub fn next_out(&mut self) -> Result<Option<Out>, RenderError> {
        loop {
            if let Some(o) = self.queue.pop_front() {
                return Ok(Some(o));
            }
            if self.done {
                return Ok(None);
            }
            self.step()?;
        }
    }

    /// The frame the job stops before, as far as known: `to`, the end without an `out`, or
    /// the first empty frame after the `out` (found while rendering).
    fn limit(&self) -> u64 {
        let j = &self.job;
        let end = frame_at(j.script.end_us, j.first_frame_us, j.rate);
        [Some(end), j.to, self.stop]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(end)
    }

    fn finish(&mut self) {
        let end = self.limit().max(self.job.from);
        if let Some(h) = self.held_to.take() {
            self.queue.push_back(Out::Hold { until: h.min(end) });
        }
        // Warnings that came with held frames.
        let last = end.saturating_sub(1).max(self.job.from);
        for message in std::mem::take(&mut self.warnings) {
            self.queue.push_back(Out::Warning {
                frame: last,
                message,
            });
        }
        self.queue.push_back(Out::End {
            frames: end - self.job.from,
        });
        self.done = true;
    }

    /// Renders frame `k` and plans the next one.
    fn step(&mut self) -> Result<(), RenderError> {
        let k = self.k;
        if k >= self.limit() {
            self.finish();
            return Ok(());
        }
        let j = &self.job;
        let (first, rate) = (j.first_frame_us, j.rate);
        let at = frame_ms(first, k, rate);
        let mut msgs = Vec::new();
        while let Some(m) = j.script.msgs.get(self.script_at) {
            if !due(m.t_us, first, k, rate) {
                break;
            }
            msgs.push(json!({ "at": m.t_us as f64 / 1000.0, "m": m.msg }));
            self.script_at += 1;
        }
        self.page
            .post(&json!({ "t": "frame", "k": k, "at": at, "msgs": msgs }).to_string())?;
        let deadline = Instant::now() + FRAME_TIMEOUT;
        let drawn = loop {
            let r = reply(&self.page.recv(left(deadline))?)?;
            if r.t == "drawn" && r.k == Some(k) {
                break r;
            }
            // Something the page gave up waiting for (a font, an image, renderer code).
            if r.t == "warning" {
                if let Some(m) = r.message.filter(|m| !self.warned.contains(m)) {
                    self.warned.push(m.clone());
                    self.warnings.push(m);
                }
            }
        };
        self.stats.drawn += 1;
        let out_done = self
            .job
            .script
            .out_us
            .is_some_and(|o| due(o, first, k, rate));
        if out_done && drawn.empty {
            // The out-animation has ended: this frame and the rest show nothing.
            self.stop = Some(k);
            self.finish();
            return Ok(());
        }
        let (w, h) = (self.job.width, self.job.height);
        let pixels = if drawn.empty {
            None
        } else {
            self.stats.grabbed += 1;
            Some(self.page.grab(k, FRAME_TIMEOUT)?)
        };
        let hash = match &pixels {
            Some(p) => fnv(p),
            None => 0,
        };
        if self.last == Some(hash) {
            self.held_to = Some(k + 1);
        } else {
            if let Some(h) = self.held_to.take() {
                self.queue.push_back(Out::Hold { until: h });
            }
            let png = match pixels {
                Some(p) => self.page.encode_png(w, h, &p)?,
                None => match &self.empty_png {
                    Some(p) => p.clone(),
                    None => {
                        let p =
                            self.page
                                .encode_png(w, h, &vec![0; w as usize * h as usize * 4])?;
                        self.empty_png = Some(p.clone());
                        p
                    }
                },
            };
            self.stats.pngs += 1;
            self.queue.push_back(Out::Png(png));
            self.last = Some(hash);
            for message in std::mem::take(&mut self.warnings) {
                self.queue.push_back(Out::Warning { frame: k, message });
            }
        }

        // The next frame that can look different: the page's own next change, the next event,
        // or the end. Frames before it repeat this one without being rendered.
        let mut next = match drawn.next {
            None => u64::MAX,
            Some(ms) if ms <= at + 1e-6 => k + 1,
            Some(ms) => frame_at_ms(ms, first, rate).max(k + 1),
        };
        if let Some(m) = self.job.script.msgs.get(self.script_at) {
            next = next.min(frame_at(m.t_us, first, rate).max(k + 1));
        }
        let next = next.min(self.limit()).max(k + 1);
        if next > k + 1 {
            self.held_to = Some(next);
        }
        self.k = next;
        Ok(())
    }
}

fn left(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
}

fn reply(s: &str) -> Result<Reply, RenderError> {
    let r: Reply =
        serde_json::from_str(s).map_err(|e| RenderError::Page(format!("bad message ({e})")))?;
    if r.t == "error" {
        return Err(RenderError::Page(r.message.unwrap_or_default()));
    }
    Ok(r)
}

/// FNV-1a over 8-byte words (a frame is megabytes; same pixels, same hash).
pub fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let (words, rest) = bytes.as_chunks::<8>();
    for w in words {
        h = (h ^ u64::from_le_bytes(*w)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    for &b in rest {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^ bytes.len() as u64
}
