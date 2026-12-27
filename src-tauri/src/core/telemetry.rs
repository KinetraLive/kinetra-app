//! Opt-in usage data ("Share usage data", Preferences › Privacy; `TELEMETRY.md` at the repo root
//! lists everything that can be sent). The contract is kinetra-cloud `docs/APP_TELEMETRY.md`
//! (the relay `POST /v1/telemetry`, its allowlist) and `docs/APP_HANDOFF_TELEMETRY.md`.
//!
//! - **Off until the user says yes.** Before that, and after "Don't share", nothing is recorded,
//!   queued or sent and no install ID exists. The answer is kept in `telemetry.json` (config dir,
//!   this computer only: a settings import never brings another computer's answer; a settings
//!   reset turns sharing off).
//! - **Only to our relay** (api.kinetra.live), never to an analytics service directly, and only
//!   the events and values of [`Event`]: no names, paths, messages or any user text.
//! - **Never on air:** nothing is sent while anything is on air, an output shows or a browser
//!   source shows Program (`cloud_on_air`); the batch waits.
//! - **The prompt** is asked once, on a calm launch (nothing on air when the server's answer
//!   arrives) that started with Welcome already done (existing users: the first launch after
//!   this update; new users: the launch after the one where they finished Welcome), and only
//!   while `GET /v1/app/config` says `"telemetry": true`.
//! - **Costs:** no task at rest unless sharing is on (then one sleeping task, a batch every
//!   5 minutes, and no request while the queue is empty) or the prompt is due (one config
//!   request at start). Recording is an atomic load while sharing is off.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::core::events::names;
use crate::core::model::TelemetryView;
use crate::core::persist::{self, Store};
use crate::core::state::{AppState, StateChange};

/// The consent text's revision (the prompt and Preferences texts, `telemetry/texts.ts`). Bump it
/// only with a new text; people who said yes to an older one are asked again, never those who
/// said no.
pub const REVISION: u32 = 1;
/// Events kept on this computer at most (the oldest go first).
pub const QUEUE_MAX: usize = 500;
/// Events per request (the relay's limit).
pub const BATCH_MAX: usize = 50;
/// Events older than this are dropped (the relay refuses them).
pub const MAX_AGE_S: i64 = 7 * 86_400;
/// The task's first request waits this long (after the window shows; a calm start).
#[cfg(not(test))]
const START_DELAY: Duration = Duration::from_secs(10);
#[cfg(test)]
const START_DELAY: Duration = Duration::from_millis(10);
/// A batch every 5 minutes while sharing is on.
#[cfg(not(test))]
const SEND_EVERY: Duration = Duration::from_secs(300);
#[cfg(test)]
const SEND_EVERY: Duration = Duration::from_millis(100);
/// Failed requests back off from [`SEND_EVERY`] doubling to this.
#[cfg(not(test))]
const BACKOFF_MAX: Duration = Duration::from_secs(3600);
#[cfg(test)]
const BACKOFF_MAX: Duration = Duration::from_millis(400);
/// The batch at quit never delays quitting more than this.
pub const QUIT_BUDGET: Duration = Duration::from_secs(2);
/// More of one error kind in one session isn't recorded.
const ERRORS_PER_SESSION: u32 = 10;
const COUNT_MAX: u32 = 10_000;
const LAUNCH_MS_MAX: u64 = 600_000;
/// The relay's version format (`1.2.3`, `1.2.3-beta.4`), at most this long.
const VERSION_MAX: usize = 40;
/// The marker a fatal panic leaves for the next start (`app_error` `crash`).
const CRASH_FILE: &str = "telemetry-crash";

// ---- The allowlist (kinetra-cloud `crates/core/src/telemetry.rs` `EVENTS`) -------------------

/// `feature_used.feature`. The relay also knows `collect`, `playlist`, `templates_import` and
/// `templates_export`, which Kinetra doesn't have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    AiGenerate,
    AiTweak,
    CloudBackup,
    CloudRestore,
    Polls,
    RemoteControl,
    DataSource,
    Timers,
    Variants,
    ButtonPanel,
    Preview,
}

impl Feature {
    pub const ALL: [Feature; 11] = [
        Feature::AiGenerate,
        Feature::AiTweak,
        Feature::CloudBackup,
        Feature::CloudRestore,
        Feature::Polls,
        Feature::RemoteControl,
        Feature::DataSource,
        Feature::Timers,
        Feature::Variants,
        Feature::ButtonPanel,
        Feature::Preview,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Feature::AiGenerate => "ai_generate",
            Feature::AiTweak => "ai_tweak",
            Feature::CloudBackup => "cloud_backup",
            Feature::CloudRestore => "cloud_restore",
            Feature::Polls => "polls",
            Feature::RemoteControl => "remote_control",
            Feature::DataSource => "data_source",
            Feature::Timers => "timers",
            Feature::Variants => "variants",
            Feature::ButtonPanel => "button_panel",
            Feature::Preview => "preview",
        }
    }

    fn index(self) -> usize {
        Feature::ALL.iter().position(|f| *f == self).unwrap_or(0)
    }
}

/// `app_error.kind`. The relay also knows `render_failed`, `gpu_lost`, `network` and `other`,
/// which Kinetra doesn't report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The app stopped on an internal error last time (reported at the next start).
    Crash,
    /// A background part failed and the app went on (debug builds; release builds stop: crash).
    Panic,
    /// A display or NDI output page crashed.
    OutputFailed,
    /// An update couldn't be installed.
    Update,
    /// The license couldn't be saved.
    License,
}

impl ErrorKind {
    pub const ALL: [ErrorKind; 5] = [
        ErrorKind::Crash,
        ErrorKind::Panic,
        ErrorKind::OutputFailed,
        ErrorKind::Update,
        ErrorKind::License,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Crash => "crash",
            ErrorKind::Panic => "panic",
            ErrorKind::OutputFailed => "output_failed",
            ErrorKind::Update => "update",
            ErrorKind::License => "license",
        }
    }

    fn index(self) -> usize {
        ErrorKind::ALL.iter().position(|k| *k == self).unwrap_or(0)
    }
}

/// `first_graphic_created.kind` (the relay's `clock` isn't a Kinetra preset).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicKind {
    LowerThird,
    Ticker,
    FullScreen,
    Bug,
    Scoreboard,
    Countdown,
    Other,
}

impl GraphicKind {
    pub fn as_str(self) -> &'static str {
        match self {
            GraphicKind::LowerThird => "lower_third",
            GraphicKind::Ticker => "ticker",
            GraphicKind::FullScreen => "full_screen",
            GraphicKind::Bug => "bug",
            GraphicKind::Scoreboard => "scoreboard",
            GraphicKind::Countdown => "countdown",
            GraphicKind::Other => "other",
        }
    }

    /// The kind of a template made from built-in preset `id` (`presets/library.json`): the
    /// legacy lower thirds are lower thirds; now/next, slideshows, polls, sponsor walls and the
    /// one-offs are `other`, like blank and AI templates (`None`).
    pub fn of_preset(id: Option<&str>) -> Self {
        let Some(id) = id else {
            return GraphicKind::Other;
        };
        let lib = crate::core::presets::library();
        let Some(p) = lib.presets.iter().find(|p| p.id == id) else {
            return GraphicKind::Other;
        };
        match p.kind.as_deref() {
            Some("lowerThird") => GraphicKind::LowerThird,
            Some("ticker") => GraphicKind::Ticker,
            Some("title") => GraphicKind::FullScreen,
            Some("bug") => GraphicKind::Bug,
            Some("scoreboard") => GraphicKind::Scoreboard,
            Some("countdown") => GraphicKind::Countdown,
            None if p.legacy => GraphicKind::LowerThird,
            _ => GraphicKind::Other,
        }
    }
}

/// `first_graphic_created.from` (the relay's `import` isn't a Kinetra path).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicFrom {
    Preset,
    Ai,
    Blank,
    Duplicate,
}

impl GraphicFrom {
    pub fn as_str(self) -> &'static str {
        match self {
            GraphicFrom::Preset => "preset",
            GraphicFrom::Ai => "ai",
            GraphicFrom::Blank => "blank",
            GraphicFrom::Duplicate => "duplicate",
        }
    }
}

/// `first_output_live.output_type` (the relay's `sdi` and `other` aren't Kinetra outputs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputType {
    /// A display output window.
    Window,
    /// An NDI output with a receiver.
    Ndi,
    /// A DeckLink (SDI / HDMI) output playing.
    Sdi,
    /// OBS / vMix (a counted Program renderer).
    BrowserSource,
}

impl OutputType {
    pub fn as_str(self) -> &'static str {
        match self {
            OutputType::Window => "window",
            OutputType::Ndi => "ndi",
            OutputType::Sdi => "sdi",
            OutputType::BrowserSource => "browser_source",
        }
    }
}

/// Everything the app can send: the relay's events, with only the listed properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    AppInstalled,
    AppStarted {
        launch_ms: u64,
    },
    FirstGraphicCreated {
        kind: GraphicKind,
        from: GraphicFrom,
    },
    FirstOutputLive {
        output_type: OutputType,
    },
    FeatureUsed {
        feature: Feature,
        count: u32,
    },
    AppError {
        kind: ErrorKind,
        fatal: bool,
    },
    UpdateInstalled {
        from_version: String,
    },
}

impl Event {
    pub fn name(&self) -> &'static str {
        match self {
            Event::AppInstalled => "app_installed",
            Event::AppStarted { .. } => "app_started",
            Event::FirstGraphicCreated { .. } => "first_graphic_created",
            Event::FirstOutputLive { .. } => "first_output_live",
            Event::FeatureUsed { .. } => "feature_used",
            Event::AppError { .. } => "app_error",
            Event::UpdateInstalled { .. } => "update_installed",
        }
    }

    pub fn properties(&self) -> Map<String, Value> {
        let v = match self {
            Event::AppInstalled => json!({}),
            Event::AppStarted { launch_ms } => {
                json!({"launch_ms": (*launch_ms).min(LAUNCH_MS_MAX)})
            }
            Event::FirstGraphicCreated { kind, from } => {
                json!({"kind": kind.as_str(), "from": from.as_str()})
            }
            Event::FirstOutputLive { output_type } => json!({"output_type": output_type.as_str()}),
            Event::FeatureUsed { feature, count } => {
                json!({"feature": feature.as_str(), "count": (*count).clamp(1, COUNT_MAX)})
            }
            Event::AppError { kind, fatal } => json!({"kind": kind.as_str(), "fatal": fatal}),
            Event::UpdateInstalled { from_version } => json!({"from_version": from_version}),
        };
        match v {
            Value::Object(m) => m,
            _ => Map::new(),
        }
    }
}

/// The relay's version check: `1.2.3` or `1.2.3-beta.4` (≤ 40 characters).
pub fn version_ok(s: &str) -> bool {
    if s.len() > VERSION_MAX {
        return false;
    }
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit()))
        && pre.is_none_or(|p| {
            !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
        })
}

// ---- Counters (no app state needed: output hosts and the panic hook count too) -------------

/// Sharing is on (and the server hasn't said no): recording is allowed. One app per process.
static SHARING: AtomicBool = AtomicBool::new(false);
static FEATURES: [AtomicU32; 11] = [const { AtomicU32::new(0) }; 11];
static ERRORS: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
static CRASH_MARKER: OnceLock<PathBuf> = OnceLock::new();

/// Counts one use of `f` in this session (sent once, with the count, at quit).
pub fn feature(f: Feature) {
    if SHARING.load(Ordering::Relaxed) {
        let c = &FEATURES[f.index()];
        if c.load(Ordering::Relaxed) < COUNT_MAX {
            c.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Counts one problem of `kind` (sent with the next batch; at most 10 per kind per session).
pub fn error(kind: ErrorKind) {
    if SHARING.load(Ordering::Relaxed) {
        let c = &ERRORS[kind.index()];
        if c.load(Ordering::Relaxed) < ERRORS_PER_SESSION {
            c.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn clear_counters() {
    FEATURES.iter().for_each(|c| c.store(0, Ordering::Relaxed));
    ERRORS.iter().for_each(|c| c.store(0, Ordering::Relaxed));
}

/// The errors counted since the last call, as events.
fn take_errors() -> Vec<Event> {
    let mut out = Vec::new();
    for kind in ErrorKind::ALL {
        let n = ERRORS[kind.index()].swap(0, Ordering::Relaxed);
        for _ in 0..n.min(ERRORS_PER_SESSION) {
            out.push(Event::AppError { kind, fatal: false });
        }
    }
    out
}

/// The session's feature counts, as events (once, at quit).
fn take_features() -> Vec<Event> {
    Feature::ALL
        .iter()
        .filter_map(|&feature| {
            let count = FEATURES[feature.index()].swap(0, Ordering::Relaxed);
            (count > 0).then_some(Event::FeatureUsed { feature, count })
        })
        .collect()
}

/// Notes panics: in release builds a panic stops the app (`panic = "abort"`), so it leaves a
/// marker that the next start reports as `crash`; in debug builds it's counted as `panic`.
/// Nothing at all while sharing is off. Chains the previous hook. Call once, at startup.
pub fn install_panic_hook(config_dir: &Path) {
    let _ = CRASH_MARKER.set(config_dir.join(CRASH_FILE));
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if SHARING.load(Ordering::Relaxed) {
            if cfg!(panic = "abort") {
                if let Some(p) = CRASH_MARKER.get() {
                    let _ = std::fs::write(p, b"1");
                }
            } else {
                error(ErrorKind::Panic);
            }
        }
        prev(info);
    }));
}

// ---- The file ----------------------------------------------------------------------------

/// The user's answer (`telemetry.json` `consent`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Consent {
    pub given: bool,
    pub revision: u32,
    /// RFC 3339.
    pub at: String,
}

/// One event waiting to be sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Queued {
    /// A UUID made when it happened (the relay's dedupe key).
    pub id: String,
    pub event: String,
    /// RFC 3339.
    pub at: String,
    #[serde(default)]
    pub properties: Map<String, Value>,
}

impl Queued {
    fn new(ev: &Event, at: &str) -> Self {
        Queued {
            id: crate::core::remote::ids::uuid_v7(),
            event: ev.name().to_string(),
            at: at.to_string(),
            properties: ev.properties(),
        }
    }

    fn unix(&self) -> Option<i64> {
        OffsetDateTime::parse(&self.at, &Rfc3339)
            .ok()
            .map(|t| t.unix_timestamp())
    }
}

/// `telemetry.json` in the app config dir: this computer only, never in a project, an export or
/// a backup.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TelemetryFile {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent: Option<Consent>,
    /// 32 lowercase hex characters, made when sharing is turned on; gone when it's turned off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_id: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub queue: Vec<Queued>,
    /// The first graphic / first output on air already happened on this computer (set whether
    /// or not sharing is on; never sent).
    pub graphic_seen: bool,
    pub output_seen: bool,
    /// The version that ran last (`update_installed`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_version: Option<String>,
}

impl Store for TelemetryFile {
    const FILE: &'static str = "telemetry.json";
    const VERSION: u32 = 1;
}

impl TelemetryFile {
    fn sharing(&self) -> bool {
        self.install_id.is_some() && self.consent.as_ref().is_some_and(|c| c.given)
    }

    /// Adds an event, then drops events older than 7 days and the oldest past 500.
    fn push(&mut self, q: Queued, now: i64) {
        self.queue.push(q);
        self.prune(now);
    }

    fn prune(&mut self, now: i64) {
        self.queue
            .retain(|q| q.unix().is_some_and(|t| t >= now - MAX_AGE_S));
        if self.queue.len() > QUEUE_MAX {
            let extra = self.queue.len() - QUEUE_MAX;
            self.queue.drain(..extra);
        }
    }

    /// Sharing off: the answer stays, the ID and the queue go.
    fn turn_off(&mut self, at: &str) {
        self.consent = Some(Consent {
            given: false,
            revision: REVISION,
            at: at.to_string(),
        });
        self.install_id = None;
        self.queue.clear();
    }
}

/// Whether to ask: never answered, or said yes to an older text. Never after a no.
pub fn should_ask(consent: Option<&Consent>) -> bool {
    match consent {
        None => true,
        Some(c) => c.given && c.revision < REVISION,
    }
}

/// A new install ID: 16 bytes from the OS's secure random generator, as hex. `None` if the
/// generator fails (sharing then stays off).
pub fn new_install_id() -> Option<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// The release channel as the relay names it.
pub fn channel() -> &'static str {
    if cfg!(debug_assertions) {
        "dev"
    } else if crate::core::model::CANARY_BUILD {
        "nightly"
    } else if crate::core::cloud::config::beta_program().is_some() {
        "beta"
    } else {
        "stable"
    }
}

/// The envelope's `app` part; `None` on a platform the relay doesn't know (then nothing is sent).
pub fn app_info(version: &str) -> Option<Value> {
    let os = match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macos",
        "linux" => "linux",
        _ => return None,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        _ => return None,
    };
    if !version_ok(version) {
        return None;
    }
    let mut app = json!({"version": version, "os": os, "arch": arch, "channel": channel(),
                         "locale": "en"});
    if let Some(v) = os_version() {
        app["os_version"] = json!(v);
    }
    Some(app)
}

/// `10.0.26100` on Windows (from the registry: `GetVersionEx` lies to unmanifested callers).
#[cfg(windows)]
fn os_version() -> Option<String> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };
    let key = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let dword = |name: PCWSTR| -> Option<u32> {
        let mut v = 0u32;
        let mut size = 4u32;
        // SAFETY: the buffer is a u32 and `size` its length in bytes.
        let r = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key,
                name,
                RRF_RT_REG_DWORD,
                None,
                Some(&mut v as *mut u32 as *mut core::ffi::c_void),
                Some(&mut size),
            )
        };
        r.is_ok().then_some(v)
    };
    let major = dword(w!("CurrentMajorVersionNumber"))?;
    let minor = dword(w!("CurrentMinorVersionNumber"))?;
    let mut buf = [0u16; 32];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: the buffer is `size` bytes of UTF-16.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            Some(&mut size),
        )
    };
    if r.is_err() {
        return None;
    }
    let build: String = String::from_utf16_lossy(&buf)
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    (!build.is_empty() && build.len() <= 6).then(|| format!("{major}.{minor}.{build}"))
}

#[cfg(not(windows))]
fn os_version() -> Option<String> {
    None
}

fn now_unix() -> i64 {
    (crate::core::fsx::now_epoch_ms() / 1000) as i64
}

// ---- The service -------------------------------------------------------------------------

#[derive(Default)]
pub struct Telemetry {
    /// `None` until `telemetry_start` loaded it.
    file: Mutex<Option<TelemetryFile>>,
    /// The prompt shows (asked this launch, not answered yet).
    ask: AtomicBool,
    /// This launch may ask (Welcome was done when it started).
    eligible: AtomicBool,
    /// The server's last `telemetry` answer this session.
    server: Mutex<Option<bool>>,
    /// The sending task runs.
    running: AtomicBool,
    wake: tokio::sync::Notify,
    /// The app version (from `telemetry_start`).
    version: Mutex<String>,
    /// The output milestone listener was added.
    listening: AtomicBool,
    saving: AtomicBool,
    dirty: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What one sending round did.
#[derive(Debug, PartialEq, Eq)]
enum Round {
    /// Sent a batch; `true` when more are waiting.
    Sent(bool),
    /// Nothing to send (or nothing may be sent).
    Idle,
    /// On air: try again at the next tick.
    OnAir,
    /// Failed: back off (or wait this long: `Retry-After`).
    Failed(Option<Duration>),
}

impl AppState {
    fn tel(&self) -> &Telemetry {
        self.telemetry()
    }

    fn tel_with<R>(&self, f: impl FnOnce(&mut TelemetryFile) -> R) -> Option<R> {
        lock(&self.tel().file).as_mut().map(f)
    }

    fn tel_sharing(&self) -> bool {
        self.tel_with(|f| f.sharing()).unwrap_or(false)
    }

    /// Recording allowed: sharing on and the server hasn't said no this session.
    fn tel_recording(&self) -> bool {
        self.tel_sharing() && *lock(&self.tel().server) != Some(false)
    }

    fn tel_sync_flag(&self) {
        SHARING.store(self.tel_recording(), Ordering::SeqCst);
    }

    /// Loads `telemetry.json` and does the start's work: a crash marker, an update since the
    /// last start, the prompt's eligibility, the sending task. Call once, after `cloud_init`
    /// (Welcome's state) with this build's version.
    pub fn telemetry_start(&self, version: &str) {
        let dir = self.config_dir().to_path_buf();
        let (mut file, existed) = match persist::load_or_recover::<TelemetryFile>(&dir) {
            Ok((f, _)) => (f, dir.join(TelemetryFile::FILE).exists()),
            Err(e) => {
                tracing::warn!("telemetry.json: {e}");
                (TelemetryFile::default(), true)
            }
        };
        let welcome_done = self.cloud_welcome_done();
        let mut changed = false;
        // An existing user's first start with this feature: their first graphic and first
        // output happened long ago.
        if !existed && welcome_done {
            file.graphic_seen = true;
            file.output_seen = true;
            changed = true;
        }
        let sharing = file.sharing();
        let at = crate::core::fsx::now_rfc3339();
        let now = now_unix();
        let marker = dir.join(CRASH_FILE);
        if marker.exists() {
            if sharing {
                let ev = Event::AppError {
                    kind: ErrorKind::Crash,
                    fatal: true,
                };
                file.push(Queued::new(&ev, &at), now);
            }
            let _ = std::fs::remove_file(&marker);
            changed = true;
        }
        if file.last_version.as_deref() != Some(version) {
            if let Some(from) = file.last_version.as_deref().filter(|v| version_ok(v)) {
                if sharing {
                    let ev = Event::UpdateInstalled {
                        from_version: from.to_string(),
                    };
                    file.push(Queued::new(&ev, &at), now);
                }
            }
            file.last_version = Some(version.to_string());
            changed = true;
        }
        if sharing {
            let before = file.queue.len();
            file.prune(now);
            changed |= file.queue.len() != before;
        }
        let output_seen = file.output_seen;
        let due = should_ask(file.consent.as_ref());
        *lock(&self.tel().file) = Some(file);
        *lock(&self.tel().version) = version.to_string();
        self.tel().eligible.store(welcome_done, Ordering::SeqCst);
        self.tel_sync_flag();
        if changed {
            self.tel_save();
        }
        if !output_seen {
            self.tel_listen();
        }
        if sharing || (due && welcome_done) {
            self.tel_spawn();
        }
    }

    /// The view for Preferences and the prompt.
    pub fn telemetry_view(&self) -> TelemetryView {
        TelemetryView {
            sharing: self.tel_sharing(),
            ask: self.tel().ask.load(Ordering::SeqCst),
        }
    }

    fn tel_emit(&self) {
        match serde_json::to_value(self.telemetry_view()) {
            Ok(v) => self.events().emit(names::TELEMETRY_CHANGED, v),
            Err(e) => tracing::warn!("telemetry-changed not sent: {e}"),
        }
    }

    /// The user's answer, from the prompt (closing it = `false`) or Preferences. Turning it on
    /// makes a new install ID (and `app_installed`); turning it off deletes the ID and the queue.
    pub fn telemetry_set(&self, on: bool) -> TelemetryView {
        let at = crate::core::fsx::now_rfc3339();
        let now = now_unix();
        let installed = self.tel_with(|f| {
            if !on {
                f.turn_off(&at);
                return false;
            }
            let was = f.sharing();
            f.consent = Some(Consent {
                given: true,
                revision: REVISION,
                at: at.clone(),
            });
            if was {
                return false;
            }
            f.install_id = new_install_id();
            f.queue.clear();
            if f.install_id.is_none() {
                tracing::warn!("telemetry: no random numbers for an install ID; sharing stays off");
                f.consent = Some(Consent {
                    given: false,
                    revision: REVISION,
                    at: at.clone(),
                });
                return false;
            }
            f.push(Queued::new(&Event::AppInstalled, &at), now);
            true
        });
        self.tel().ask.store(false, Ordering::SeqCst);
        if !on {
            clear_counters();
        }
        self.tel_sync_flag();
        self.tel_save();
        tracing::info!(
            "usage data sharing {}",
            if on && installed.is_some() {
                "on"
            } else {
                "off"
            }
        );
        if self.tel_sharing() {
            self.tel_spawn();
        }
        self.tel().wake.notify_one();
        self.tel_emit();
        self.telemetry_view()
    }

    /// Settings reset: sharing off (the ID and queue deleted), without asking again.
    pub fn telemetry_reset(&self) {
        if lock(&self.tel().file).is_some() {
            self.telemetry_set(false);
        }
    }

    /// Queues `ev` (only while recording).
    pub fn telemetry_record(&self, ev: Event) {
        if !self.tel_recording() {
            return;
        }
        let at = crate::core::fsx::now_rfc3339();
        let now = now_unix();
        if self
            .tel_with(|f| f.push(Queued::new(&ev, &at), now))
            .is_some()
        {
            self.tel_save();
        }
    }

    /// The app's UI is ready, `launch_ms` after the process started.
    pub fn telemetry_app_started(&self, launch_ms: u64) {
        self.telemetry_record(Event::AppStarted { launch_ms });
    }

    /// A template was created: the first one on this computer is a milestone (sent only if
    /// sharing was on then).
    pub fn telemetry_graphic_created(&self, kind: GraphicKind, from: GraphicFrom) {
        let first = self
            .tel_with(|f| !std::mem::replace(&mut f.graphic_seen, true))
            .unwrap_or(false);
        if first {
            self.tel_save();
            self.telemetry_record(Event::FirstGraphicCreated { kind, from });
        }
    }

    /// The output milestone's listener (only until it happened).
    fn tel_listen(&self) {
        if !self.tel().listening.swap(true, Ordering::SeqCst) {
            self.add_change_listener(std::sync::Arc::new(|st: &AppState, ch: StateChange<'_>| {
                if matches!(ch, StateChange::Live) && st.tel().listening.load(Ordering::Relaxed) {
                    st.telemetry_output_check();
                }
            }));
        }
    }

    /// The first time graphics are on air through an output (a display output, an NDI output
    /// with a receiver, or a browser source showing Program). Called on live changes and when
    /// outputs change; cheap once it happened.
    pub fn telemetry_output_check(&self) {
        if !self.tel().listening.load(Ordering::Relaxed) || !self.live().any_on_air() {
            return;
        }
        let Some(kind) = self.tel_output_type() else {
            return;
        };
        let first = self
            .tel_with(|f| !std::mem::replace(&mut f.output_seen, true))
            .unwrap_or(false);
        self.tel().listening.store(false, Ordering::Relaxed);
        if first {
            self.tel_save();
            self.telemetry_record(Event::FirstOutputLive { output_type: kind });
        }
    }

    fn tel_output_type(&self) -> Option<OutputType> {
        let kinds = self.outputs_on_air_kinds();
        if kinds.ndi {
            Some(OutputType::Ndi)
        } else if kinds.sdi {
            Some(OutputType::Sdi)
        } else if kinds.window {
            Some(OutputType::Window)
        } else if self.live().program_renderers() > 0 {
            Some(OutputType::BrowserSource)
        } else {
            None
        }
    }

    /// Writes `telemetry.json` on the blocking pool, coalesced (inline without a runtime).
    fn tel_save(&self) {
        let t = self.tel();
        t.dirty.store(true, Ordering::SeqCst);
        if t.saving.swap(true, Ordering::SeqCst) {
            return;
        }
        let st = self.clone();
        let work = move || loop {
            let t = st.tel();
            t.dirty.store(false, Ordering::SeqCst);
            let snap = lock(&t.file).clone();
            if let Some(f) = snap {
                if let Err(e) = persist::save(st.config_dir(), &f) {
                    tracing::warn!("telemetry.json: {e}");
                }
            }
            t.saving.store(false, Ordering::SeqCst);
            if !t.dirty.load(Ordering::SeqCst) || t.saving.swap(true, Ordering::SeqCst) {
                break;
            }
        };
        match self.live().runtime_handle() {
            Some(h) => drop(h.spawn_blocking(work)),
            None => work(),
        }
    }

    /// Writes `telemetry.json` now (quit).
    fn tel_save_now(&self) {
        let snap = lock(&self.tel().file).clone();
        if let Some(f) = snap {
            if let Err(e) = persist::save(self.config_dir(), &f) {
                tracing::warn!("telemetry.json: {e}");
            }
        }
    }

    /// The one task: the prompt's config check (if due), then batches while sharing is on.
    fn tel_spawn(&self) {
        if self.tel().running.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(h) = self.live().runtime_handle() else {
            self.tel().running.store(false, Ordering::SeqCst);
            return;
        };
        let st = self.clone();
        h.spawn(async move {
            tokio::time::sleep(START_DELAY).await;
            st.tel_prompt_check().await;
            st.tel_run().await;
            st.tel().running.store(false, Ordering::SeqCst);
            // Turned on again while stopping.
            if st.tel_sharing() && !st.tel().running.load(Ordering::SeqCst) {
                st.tel_spawn();
            }
        });
    }

    /// Asks once this launch, if due, eligible, the server relays usage data and nothing is on
    /// air when its answer arrives. A failed request asks nothing.
    async fn tel_prompt_check(&self) {
        let due = self
            .tel_with(|f| should_ask(f.consent.as_ref()))
            .unwrap_or(false);
        if !due || !self.tel().eligible.load(Ordering::SeqCst) {
            return;
        }
        let Some((api, _)) = self.telemetry_client() else {
            return;
        };
        let on = match api.app_config().await {
            Ok(c) => c.telemetry,
            Err(_) => return,
        };
        *lock(&self.tel().server) = Some(on);
        self.tel_sync_flag();
        let still_due = self
            .tel_with(|f| should_ask(f.consent.as_ref()))
            .unwrap_or(false);
        if on && still_due && !self.cloud_on_air() {
            self.tel().ask.store(true, Ordering::SeqCst);
            tracing::info!("usage data: asking");
            self.tel_emit();
        }
    }

    async fn tel_run(&self) {
        let mut wait = Duration::ZERO;
        let mut backoff = SEND_EVERY;
        while self.tel_sharing() {
            if !wait.is_zero() {
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {}
                    _ = self.tel().wake.notified() => {}
                }
                if !self.tel_sharing() {
                    break;
                }
            }
            wait = match self.tel_round(None).await {
                Round::Sent(more) => {
                    backoff = SEND_EVERY;
                    if more {
                        Duration::from_secs(1)
                    } else {
                        SEND_EVERY
                    }
                }
                Round::Idle | Round::OnAir => SEND_EVERY,
                Round::Failed(after) => {
                    let w = after.unwrap_or(backoff).max(Duration::from_secs(1));
                    backoff = (backoff * 2).min(BACKOFF_MAX);
                    w
                }
            };
        }
    }

    /// One batch: counted errors queued, then (if off air, the queue isn't empty and the server
    /// relays usage data) up to 50 events sent. `timeout` bounds each request (quit).
    async fn tel_round(&self, timeout: Option<Duration>) -> Round {
        let errors = take_errors();
        if !errors.is_empty() {
            errors.into_iter().for_each(|ev| self.telemetry_record(ev));
        }
        if !self.tel_recording() {
            return Round::Idle;
        }
        let now = now_unix();
        let pending = self
            .tel_with(|f| {
                f.prune(now);
                !f.queue.is_empty()
            })
            .unwrap_or(false);
        if !pending {
            return Round::Idle;
        }
        if self.cloud_on_air() {
            return Round::OnAir;
        }
        let Some((api, session)) = self.telemetry_client() else {
            return Round::Failed(None);
        };
        let bounded = |d: Option<Duration>| d.unwrap_or(Duration::from_secs(30));
        let config = match tokio::time::timeout(bounded(timeout), api.app_config()).await {
            Ok(Ok(c)) => c,
            _ => return Round::Failed(None),
        };
        *lock(&self.tel().server) = Some(config.telemetry);
        if !config.telemetry {
            self.tel_stop_recording();
            return Round::Idle;
        }
        let version = lock(&self.tel().version).clone();
        let Some(app) = app_info(&version) else {
            return Round::Idle;
        };
        let Some((body, ids)) = self.tel_with(|f| {
            let batch: Vec<&Queued> = f.queue.iter().take(BATCH_MAX).collect();
            let revision = f.consent.as_ref().map(|c| c.revision).unwrap_or(REVISION);
            let body = json!({
                "install_id": f.install_id,
                "consent_revision": revision,
                "app": app,
                "events": batch,
            });
            let ids: Vec<String> = batch.iter().map(|q| q.id.clone()).collect();
            (body, ids)
        }) else {
            return Round::Idle;
        };
        let sent =
            tokio::time::timeout(bounded(timeout), api.telemetry(session.as_deref(), body)).await;
        match sent {
            Ok(Ok(reply)) => {
                tracing::debug!(
                    "usage data: {} sent, {} accepted, {} dropped",
                    ids.len(),
                    reply.accepted,
                    reply.dropped
                );
                let more = self
                    .tel_with(|f| {
                        f.queue.retain(|q| !ids.contains(&q.id));
                        !f.queue.is_empty()
                    })
                    .unwrap_or(false);
                self.tel_save();
                if !reply.enabled {
                    *lock(&self.tel().server) = Some(false);
                    self.tel_stop_recording();
                    return Round::Idle;
                }
                Round::Sent(more)
            }
            Ok(Err(crate::core::cloud::api::CallError::Api {
                status: 400, code, ..
            })) => {
                tracing::warn!("usage data: the relay refused a batch ({code}); dropped");
                self.tel_with(|f| f.queue.retain(|q| !ids.contains(&q.id)));
                self.tel_save();
                Round::Sent(false)
            }
            Ok(Err(crate::core::cloud::api::CallError::Api {
                retry_after: Some(s),
                ..
            })) => Round::Failed(Some(Duration::from_secs(s))),
            _ => Round::Failed(None),
        }
    }

    /// The server doesn't relay usage data: recording stops for this session and the queue is
    /// cleared; the user's answer stays.
    fn tel_stop_recording(&self) {
        self.tel_with(|f| f.queue.clear());
        clear_counters();
        self.tel_sync_flag();
        self.tel_save();
    }

    /// Quit: the session's feature counts and errors are queued and written; then one batch if
    /// it fits in [`QUIT_BUDGET`] (only from outside the async runtime, e.g. the Exit event).
    pub fn telemetry_quit(&self) {
        if lock(&self.tel().file).is_none() {
            return;
        }
        if self.tel_recording() {
            take_features()
                .into_iter()
                .chain(take_errors())
                .for_each(|ev| self.telemetry_record(ev));
        }
        self.tel_save_now();
        if !self.tel_recording()
            || self.tel_with(|f| f.queue.is_empty()).unwrap_or(true)
            || tokio::runtime::Handle::try_current().is_ok()
        {
            return;
        }
        let Some(h) = self.live().runtime_handle() else {
            return;
        };
        let st = self.clone();
        let _ = h.block_on(async move {
            tokio::time::timeout(QUIT_BUDGET, st.tel_round(Some(QUIT_BUDGET))).await
        });
        self.tel_save_now();
    }
}

#[cfg(test)]
mod tests;
