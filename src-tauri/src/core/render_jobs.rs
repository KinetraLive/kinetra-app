//! Render jobs over the Control API (for editing tools; `docs/CONTROL_API.md` "Render jobs"):
//! the checks of `POST /api/render`, the job list, the frame
//! stream's credit (at most [`IN_FLIGHT_MAX`] frames sent or held and not yet acknowledged) and
//! the loop that renders one job with [`super::render::Renderer`].
//!
//! The transport (HTTP routes and the frame WebSocket) is `server::control::render`. A platform
//! that can capture pages sets a [`RenderHost`] (Windows: `src-tauri/src/render.rs`); without
//! one the routes answer `unsupported` and `features` has no `render`.
//!
//! Nothing runs at rest: a job is data until its stream opens; then one blocking thread renders
//! it (one job at a time, in the order the streams opened) and ends with it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::as_run::copies;
use super::frame_out::FrameRate;
use super::live::LayerLive;
use super::model::{ContentSizing, ScreenLayerKind};
use super::render::{
    frame_at, script, Backend, Event, Job, Out, RenderError, Renderer, DEFAULT_HOLD_US, MARK_WIDTH,
    OUT_LIMIT_US,
};
use super::state::AppState;

#[cfg(test)]
pub(crate) mod tests;

/// Frames sent or held and not yet acknowledged before rendering waits (a hold counts as one).
pub const IN_FLIGHT_MAX: usize = 16;
/// Jobs that may wait (`busy` beyond).
pub const QUEUE_MAX: usize = 200;
/// Jobs kept for `GET /api/render` (finished ones are dropped oldest first beyond this).
pub const JOBS_KEPT: usize = 1000;
/// Below this free on the render pages' drive a job is refused, and a running one ends.
pub const MIN_FREE_BYTES: u64 = 1 << 30;
/// After its last message (`end` or `error`) a frame stream stays open while the client reads
/// at its own pace; it closes once the client has sent nothing (text or binary) for this long.
pub const LINGER: Duration = Duration::from_secs(15 * 60);
/// How often a running job checks the free space.
pub const DISK_CHECK: Duration = Duration::from_secs(10);
/// Outputs must be steady this long before a paused render goes on.
pub const STEADY: Duration = Duration::from_secs(3);
/// The largest picture a job may ask for.
pub const SIZE_MAX: (u32, u32) = (3840, 2160);
/// `client_job` is at most this many characters.
pub const CLIENT_JOB_MAX: usize = 64;

/// The render routes' refusal codes and their HTTP status (`stream` only ever appears in a
/// failed job's `error`).
pub const REFUSALS: &[(&str, u16)] = &[
    ("invalid", 400),
    ("not_found", 404),
    ("template_rev", 409),
    ("disk_full", 507),
    ("busy", 503),
    ("unsupported", 501),
    ("remote", 403),
];

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One platform's page capture, as render jobs use it.
pub trait RenderHost: Send + Sync {
    /// Opens render pages from the output server at `base` (`http://127.0.0.1:<port>`).
    fn backend(&self, base: &str) -> Arc<dyn Backend>;
    /// Free bytes on the drive of the render pages' data folder (`None`: unknown).
    fn free_bytes(&self) -> Option<u64>;
    /// Called on the render thread before it starts (Windows: below the outputs' priority).
    fn prepare_thread(&self) {}
}

/// A refusal: a code from [`REFUSALS`] and words for people.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
    pub message: String,
}

impl Refusal {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn status(&self) -> u16 {
        REFUSALS
            .iter()
            .find(|(c, _)| *c == self.code)
            .map_or(500, |(_, s)| *s)
    }
}

fn invalid(m: impl Into<String>) -> Refusal {
    Refusal::new("invalid", m)
}

// ---- The request ------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
pub struct Rate {
    pub num: u32,
    pub den: u32,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct Frames {
    #[serde(default)]
    pub from: u64,
    #[serde(default)]
    pub to: Option<u64>,
}

/// `POST /api/render`'s body.
#[derive(Debug, Clone, Deserialize)]
pub struct JobRequest {
    #[serde(default)]
    pub client_job: String,
    pub project: String,
    pub screen: String,
    /// `<screen>.<layer>` (the as-run key) or the layer id.
    pub layer: String,
    pub template: String,
    pub template_rev: String,
    pub rate: Rate,
    pub size: Size,
    #[serde(default)]
    pub first_frame_us: u64,
    #[serde(default)]
    pub start_at_us: u64,
    #[serde(default)]
    pub frames: Option<Frames>,
    pub events: Vec<Value>,
    #[serde(default)]
    pub hold_us: Option<u64>,
}

// ---- Jobs -------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Queued,
    Rendering,
    Done,
    Failed,
    Cancelled,
}

impl JobState {
    fn finished(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JobError {
    pub code: String,
    pub message: String,
}

/// What `GET /api/render/{job}` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JobView {
    pub job: String,
    pub client_job: String,
    pub state: JobState,
    pub frames_done: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frames: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JobError>,
}

/// What `end` reports beside the frame count.
#[derive(Debug, Clone)]
pub struct EndInfo {
    pub rate: Rate,
    pub size: Size,
    pub template: String,
    pub template_rev: String,
}

struct Entry {
    view: JobView,
    /// Taken when the stream opens.
    job: Option<Job>,
    info: EndInfo,
    link: Arc<Link>,
}

/// The jobs of this Kinetra run, and the platform's capture.
#[derive(Default)]
pub struct RenderJobs {
    host: RwLock<Option<Arc<dyn RenderHost>>>,
    jobs: Mutex<VecDeque<Entry>>,
    /// One job renders at a time; streams wait here in the order they opened (tokio's mutex is
    /// fair).
    slot: tokio::sync::Mutex<()>,
    /// [`LINGER`] in ms, shorter in tests (0 = [`LINGER`]).
    linger_ms: AtomicU64,
}

impl RenderJobs {
    fn host(&self) -> Option<Arc<dyn RenderHost>> {
        self.host
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn with<R>(&self, id: &str, f: impl FnOnce(&mut Entry) -> R) -> Option<R> {
        lock(&self.jobs)
            .iter_mut()
            .find(|e| e.view.job == id)
            .map(f)
    }

    /// The fair slot a stream waits for before it renders.
    pub fn slot(&self) -> &tokio::sync::Mutex<()> {
        &self.slot
    }
}

// ---- The stream's credit ----------------------------------------------------------------------

/// Shared by the render thread and the stream: what is in flight, and cancelling.
#[derive(Default)]
pub struct Link {
    credit: Mutex<Credit>,
    cv: Condvar,
    cancel: AtomicBool,
}

#[derive(Default)]
struct Credit {
    /// The last frame each sent PNG or hold covers, oldest first.
    in_flight: VecDeque<u64>,
}

impl Link {
    /// `{"t":"ack","frame":n}`: every frame up to `n` is taken.
    pub fn ack(&self, frame: u64) {
        let mut c = lock(&self.credit);
        while c.in_flight.front().is_some_and(|f| *f <= frame) {
            c.in_flight.pop_front();
        }
        drop(c);
        self.cv.notify_all();
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.cv.notify_all();
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Frames in flight now.
    pub fn in_flight(&self) -> usize {
        lock(&self.credit).in_flight.len()
    }

    /// Waits until fewer than [`IN_FLIGHT_MAX`] are in flight (`false`: cancelled meanwhile).
    fn wait_room(&self) -> bool {
        let mut c = lock(&self.credit);
        loop {
            if self.cancelled() {
                return false;
            }
            if c.in_flight.len() < IN_FLIGHT_MAX {
                return true;
            }
            c = self
                .cv
                .wait_timeout(c, Duration::from_millis(200))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn sent(&self, last_frame: u64) {
        lock(&self.credit).in_flight.push_back(last_frame);
    }
}

// ---- Rendering one job ------------------------------------------------------------------------

/// What the outputs report: counters of late or dropped frames, and NDI's "dropping now".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Strain {
    pub count: u64,
    pub dropping: bool,
}

impl Strain {
    /// Whether an output fell behind since `before` (or is dropping now).
    pub fn worse_than(&self, before: &Strain) -> bool {
        self.dropping || self.count != before.count
    }
}

/// What a running job looks at between frames.
pub struct Watch<'a> {
    pub strain: &'a dyn Fn() -> Strain,
    pub free_bytes: &'a dyn Fn() -> Option<u64>,
    pub steady: Duration,
    pub disk_every: Duration,
}

/// How a job's render ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    Done { frames: u64 },
    Failed(JobError),
    Cancelled,
}

fn failed(code: &str, message: impl Into<String>) -> Ended {
    Ended::Failed(JobError {
        code: code.into(),
        message: message.into(),
    })
}

fn disk_full() -> Ended {
    failed(
        "disk_full",
        "Less than 1 GB is free on the drive Kinetra renders on. Free some space and try again.",
    )
}

/// Renders `job` on a page from `backend`: waits for credit before each step, pauses while the
/// outputs fall behind, checks the disk, and hands every [`Out`] to `send` (which returns
/// `false` once the stream is gone). `progress` gets the frames done after each PNG or hold.
pub fn run(
    backend: &dyn Backend,
    job: Job,
    link: &Link,
    watch: &Watch<'_>,
    send: &mut dyn FnMut(Out) -> bool,
    progress: &mut dyn FnMut(u64),
) -> Ended {
    let mut next = job.from;
    let page = match backend.open(job.width, job.height) {
        Ok(p) => p,
        Err(e) => return failed("failed", e.to_string()),
    };
    let mut r = match Renderer::start(page, job) {
        Ok(r) => r,
        Err(e) => return failed("failed", e.to_string()),
    };
    let mut last_disk = Instant::now();
    let mut strain = (watch.strain)();
    loop {
        if !link.wait_room() {
            return Ended::Cancelled;
        }
        if last_disk.elapsed() >= watch.disk_every {
            last_disk = Instant::now();
            if (watch.free_bytes)().is_some_and(|b| b < MIN_FREE_BYTES) {
                return disk_full();
            }
        }
        // Give way to the outputs: wait until they've been steady for a while.
        let now = (watch.strain)();
        if now.worse_than(&strain) {
            tracing::info!("render: an output fell behind; pausing");
            let mut quiet = Instant::now();
            let mut seen = now;
            while quiet.elapsed() < watch.steady {
                if link.cancelled() {
                    return Ended::Cancelled;
                }
                std::thread::sleep(Duration::from_millis(100).min(watch.steady));
                let s = (watch.strain)();
                if s.worse_than(&seen) {
                    quiet = Instant::now();
                }
                seen = s;
            }
            tracing::info!("render: outputs steady again; going on");
            strain = seen;
        } else {
            strain = now;
        }
        let out = match r.next_out() {
            Ok(Some(o)) => o,
            Ok(None) => return failed("failed", "The render ended without its last frame."),
            Err(RenderError::Invalid(m)) => return failed("invalid", m),
            Err(e) => return failed("failed", e.to_string()),
        };
        let end = match &out {
            Out::Png(_) => {
                link.sent(next);
                next += 1;
                None
            }
            Out::Hold { until } => {
                link.sent(until.saturating_sub(1));
                next = *until;
                None
            }
            Out::Warning { .. } => None,
            Out::End { frames } => Some(*frames),
        };
        if !send(out) {
            return failed("stream", "The frame stream closed before the job ended.");
        }
        if let Some(frames) = end {
            return Ended::Done { frames };
        }
        progress(next);
    }
}

// ---- AppState ---------------------------------------------------------------------------------

/// The Kinetra version `end` reports.
pub fn kinetra_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// A stream's job, taken from the list when its stream opens.
pub struct Started {
    pub id: String,
    pub job: Job,
    pub info: EndInfo,
    pub link: Arc<Link>,
}

impl AppState {
    fn render_jobs(&self) -> &RenderJobs {
        self.render_jobs_store()
    }

    /// Sets the platform's capture (`None`: rendering is unsupported here).
    pub fn set_render_host(&self, host: Option<Arc<dyn RenderHost>>) {
        *self
            .render_jobs()
            .host
            .write()
            .unwrap_or_else(PoisonError::into_inner) = host;
    }

    /// Whether this computer can render (`features` lists `render`).
    pub fn render_available(&self) -> bool {
        self.render_jobs().host().is_some()
    }

    /// The fair slot one rendering stream holds.
    pub fn render_slot(&self) -> &tokio::sync::Mutex<()> {
        self.render_jobs().slot()
    }

    /// How long a finished job's stream waits for the client ([`LINGER`]).
    pub fn render_linger(&self) -> Duration {
        match self.render_jobs().linger_ms.load(Ordering::Relaxed) {
            0 => LINGER,
            ms => Duration::from_millis(ms),
        }
    }

    /// Tests: a shorter [`LINGER`].
    #[cfg(test)]
    pub fn set_render_linger(&self, d: Duration) {
        let ms = u64::try_from(d.as_millis()).unwrap_or(u64::MAX).max(1);
        self.render_jobs().linger_ms.store(ms, Ordering::Relaxed);
    }

    /// `POST /api/render`: checks the job and queues it. Reads the screen and the template's
    /// copy (blocking pool).
    pub fn render_submit(&self, body: &[u8]) -> Result<JobView, Refusal> {
        let Some(host) = self.render_jobs().host() else {
            return Err(Refusal::new(
                "unsupported",
                "Graphics need Kinetra on Windows or macOS: this computer can't render them.",
            ));
        };
        let req: JobRequest = serde_json::from_slice(body)
            .map_err(|e| invalid(format!("The job isn't valid: {e}.")))?;
        let (job, info) = self.render_prepare(&req)?;
        if host.free_bytes().is_some_and(|b| b < MIN_FREE_BYTES) {
            return Err(Refusal::new(
                "disk_full",
                "Less than 1 GB is free on the drive Kinetra renders on.",
            ));
        }
        let mut jobs = lock(&self.render_jobs().jobs);
        let waiting = jobs
            .iter()
            .filter(|e| e.view.state == JobState::Queued)
            .count();
        if waiting >= QUEUE_MAX {
            return Err(Refusal::new(
                "busy",
                format!("{QUEUE_MAX} render jobs are waiting already."),
            ));
        }
        while jobs.len() >= JOBS_KEPT {
            match jobs.iter().position(|e| e.view.state.finished()) {
                Some(i) => {
                    jobs.remove(i);
                }
                None => break,
            }
        }
        let view = JobView {
            job: format!("r_{}", nanoid::nanoid!(10)),
            client_job: req.client_job.clone(),
            state: JobState::Queued,
            frames_done: 0,
            frames: None,
            error: None,
        };
        jobs.push_back(Entry {
            view: view.clone(),
            job: Some(job),
            info,
            link: Arc::new(Link::default()),
        });
        drop(jobs);
        self.render_announce(&view);
        Ok(view)
    }

    /// The checks of a job and what it renders.
    fn render_prepare(&self, req: &JobRequest) -> Result<(Job, EndInfo), Refusal> {
        if req.client_job.chars().count() > CLIENT_JOB_MAX {
            return Err(invalid(format!(
                "client_job is at most {CLIENT_JOB_MAX} characters."
            )));
        }
        let rate = FrameRate {
            num: req.rate.num,
            den: req.rate.den,
        };
        if !FrameRate::ALL.contains(&rate) {
            return Err(invalid(
                "The rate must be one of 25, 29.97, 30, 50, 59.94 or 60 frames a second.",
            ));
        }
        let (w, h) = (req.size.width, req.size.height);
        if w < MARK_WIDTH || h < 16 || w > SIZE_MAX.0 || h > SIZE_MAX.1 || w % 2 != 0 {
            return Err(invalid(format!(
                "The size must be an even width of {MARK_WIDTH} to {} and a height of 16 to {} pixels.",
                SIZE_MAX.0, SIZE_MAX.1
            )));
        }
        let frame_us = u64::from(rate.den) * 1_000_000 / u64::from(rate.num);
        if req.first_frame_us >= frame_us {
            return Err(invalid("first_frame_us must be less than one frame."));
        }
        if !self.project_accepts_id(&req.project) {
            return Err(Refusal::new(
                "not_found",
                "The show's project isn't the one open in Kinetra.",
            ));
        }
        let doc = self
            .screens()
            .doc(&req.screen)
            .ok_or_else(|| Refusal::new("not_found", "That screen doesn't exist."))?;
        let (sw, sh) = (doc.meta.width, doc.meta.height);
        // The same shape: the width may be off by less than one pixel.
        if (u64::from(w) * u64::from(sh)).abs_diff(u64::from(h) * u64::from(sw)) >= u64::from(sh) {
            return Err(invalid(format!(
                "The size must have the screen's shape ({sw}×{sh})."
            )));
        }
        let layer_id = req
            .layer
            .strip_prefix(&format!("{}.", req.screen))
            .unwrap_or(&req.layer);
        let layer = doc
            .meta
            .layers
            .iter()
            .find(|l| l.id == layer_id)
            .ok_or_else(|| Refusal::new("not_found", "That layer doesn't exist."))?;
        let sizing = match &layer.kind {
            ScreenLayerKind::Template { sizing, .. } => sizing.unwrap_or(ContentSizing::Reflow),
            ScreenLayerKind::Media { .. } => {
                return Err(invalid("Media layers can't be rendered yet."));
            }
        };
        let dir = self
            .project_dir()
            .map_err(|_| Refusal::new("not_found", "No project is open."))?;
        let Some(copy) = copies::load(&dir, &req.template, &req.template_rev) else {
            let known = self
                .templates()
                .list(&dir)
                .is_ok_and(|l| l.iter().any(|t| t.id == req.template));
            if !known {
                return Err(Refusal::new("not_found", "That template doesn't exist."));
            }
            return Err(Refusal::new(
                "template_rev",
                "Kinetra has no copy of the template as it aired (cleaned up, or a show from \
                 before Kinetra kept them).",
            ));
        };
        let mut events = Vec::with_capacity(req.events.len());
        for v in &req.events {
            let variant = v.get("variant").and_then(Value::as_str).unwrap_or("");
            if !variant.is_empty() && !copy.variant.is_empty() && variant != copy.variant {
                return Err(invalid(
                    "A change of look inside one graphic can't be rendered yet: its events \
                     name another variant than the template revision.",
                ));
            }
            let e: Event = serde_json::from_value(v.clone())
                .map_err(|e| invalid(format!("An event isn't valid: {e}.")))?;
            events.push(e);
        }
        let mut live = LayerLive::new(layer_id, &layer.name, copy.def.clone());
        live.vars = copy.vars.clone();
        live.variant = copy.variant.clone();
        live.rect = Some(layer.rect);
        live.sizing = sizing;
        let mut script = script(
            (sw, sh),
            live,
            &events,
            req.hold_us.unwrap_or(DEFAULT_HOLD_US),
        )
        .map_err(|e| invalid(e.to_string()))?;
        for slug in copy.font_changes(&super::as_run::font_digest) {
            script.warnings.push(format!(
                "The font \"{slug}\" has changed since the show; today's version is used."
            ));
        }
        let frames = req.frames.unwrap_or_default();
        let last_us = script
            .out_us
            .map_or(script.end_us, |o| o.saturating_add(OUT_LIMIT_US));
        if frames.from > frame_at(last_us, req.first_frame_us, rate) {
            return Err(invalid("frames.from is after the graphic ends."));
        }
        if frames.to.is_some_and(|to| to <= frames.from) {
            return Err(invalid("frames.to must come after frames.from."));
        }
        let job = Job {
            width: w,
            height: h,
            rate,
            first_frame_us: req.first_frame_us,
            start_at_us: req.start_at_us,
            script,
            from: frames.from,
            to: frames.to,
        };
        let info = EndInfo {
            rate: req.rate,
            size: req.size,
            template: req.template.clone(),
            template_rev: req.template_rev.clone(),
        };
        Ok((job, info))
    }

    pub fn render_job(&self, id: &str) -> Option<JobView> {
        self.render_jobs().with(id, |e| e.view.clone())
    }

    /// Newest first.
    pub fn render_list(&self) -> Vec<JobView> {
        lock(&self.render_jobs().jobs)
            .iter()
            .rev()
            .map(|e| e.view.clone())
            .collect()
    }

    /// `DELETE /api/render/{job}`: a queued job is cancelled at once; a rendering one stops (its
    /// stream ends).
    pub fn render_cancel(&self, id: &str) -> Option<JobView> {
        let view = self.render_jobs().with(id, |e| {
            e.link.cancel();
            if e.view.state == JobState::Queued {
                e.view.state = JobState::Cancelled;
                e.job = None;
            }
            e.view.clone()
        })?;
        self.render_announce(&view);
        Some(view)
    }

    /// Opens a job's stream: `None` when there's no such job, `Err` when it can't stream (it
    /// isn't waiting for its stream).
    pub fn render_take(&self, id: &str) -> Option<Result<Started, Refusal>> {
        self.render_jobs().with(id, |e| {
            if e.view.state != JobState::Queued {
                return Err(Refusal::new(
                    "busy",
                    "This job has its stream already, or has ended.",
                ));
            }
            match e.job.take() {
                Some(job) => Ok(Started {
                    id: id.to_string(),
                    job,
                    info: e.info.clone(),
                    link: e.link.clone(),
                }),
                None => Err(Refusal::new(
                    "busy",
                    "This job has its stream already, or has ended.",
                )),
            }
        })
    }

    /// The stream got the slot: the job renders now.
    pub fn render_started(&self, id: &str) {
        self.render_set(id, |v| v.state = JobState::Rendering);
    }

    /// Frames done so far (not announced: `GET` reads it).
    pub fn render_progress(&self, id: &str, frames_done: u64) {
        self.render_jobs()
            .with(id, |e| e.view.frames_done = frames_done);
    }

    /// The job ended (state, frames, error); announced to as-run subscribers, and one log line
    /// (the job id, state, frames and error code: no values, names or tokens).
    pub fn render_ended(&self, id: &str, ended: &Ended) {
        let (state, frames, code) = match ended {
            Ended::Done { frames } => ("done", Some(*frames), None),
            Ended::Failed(e) => ("failed", None, Some(e.code.as_str())),
            Ended::Cancelled => ("cancelled", None, None),
        };
        let frames = frames.or_else(|| self.render_jobs().with(id, |e| e.view.frames_done));
        tracing::info!(
            "render: job {id} {state}, {} frames{}",
            frames.unwrap_or(0),
            code.map(|c| format!(", error {c}")).unwrap_or_default()
        );
        self.render_set(id, |v| match ended {
            Ended::Done { frames } => {
                v.state = JobState::Done;
                v.frames = Some(*frames);
            }
            Ended::Failed(e) => {
                v.state = JobState::Failed;
                v.error = Some(e.clone());
            }
            Ended::Cancelled => v.state = JobState::Cancelled,
        });
    }

    fn render_set(&self, id: &str, f: impl FnOnce(&mut JobView)) {
        let view = self.render_jobs().with(id, |e| {
            f(&mut e.view);
            e.view.clone()
        });
        if let Some(v) = view {
            self.render_announce(&v);
        }
    }

    /// `{"t":"render",…}` to the as-run stream's subscribers (polling is enough; this is a
    /// courtesy).
    fn render_announce(&self, view: &JobView) {
        let mut msg = json!(view);
        if let Some(o) = msg.as_object_mut() {
            o.insert("t".into(), json!("render"));
            o.insert("at_us".into(), json!(super::as_run::now_us()));
        }
        self.live().as_run().send_extra(msg.to_string());
    }

    /// Renders a started job to the end on this (blocking) thread.
    pub fn render_run(&self, started: &Started, send: &mut dyn FnMut(Out) -> bool) -> Ended {
        let Some(host) = self.render_jobs().host() else {
            return failed("unsupported", "This computer can't render.");
        };
        let Some(port) = self.output_server_port() else {
            return failed("failed", "Kinetra's output server isn't running.");
        };
        host.prepare_thread();
        let backend = host.backend(&format!("http://127.0.0.1:{port}"));
        let strain = || self.outputs_strain();
        let free = || host.free_bytes();
        let watch = Watch {
            strain: &strain,
            free_bytes: &free,
            steady: STEADY,
            disk_every: DISK_CHECK,
        };
        let id = started.id.clone();
        let mut progress = |n: u64| self.render_progress(&id, n);
        run(
            backend.as_ref(),
            started.job.clone(),
            &started.link,
            &watch,
            send,
            &mut progress,
        )
    }
}

/// The stream's text messages.
pub fn hold_json(until: u64) -> String {
    json!({"t": "hold", "until": until}).to_string()
}

pub fn warning_json(frame: u64, message: &str) -> String {
    json!({"t": "warning", "frame": frame, "message": message}).to_string()
}

pub fn end_json(frames: u64, info: &EndInfo) -> String {
    json!({
        "t": "end",
        "frames": frames,
        "rate": info.rate,
        "size": info.size,
        "alpha": "straight",
        "template": info.template,
        "template_rev": info.template_rev,
        "kinetra": kinetra_version(),
    })
    .to_string()
}

pub fn error_json(code: &str, message: &str) -> String {
    json!({"t": "error", "code": code, "message": message}).to_string()
}
