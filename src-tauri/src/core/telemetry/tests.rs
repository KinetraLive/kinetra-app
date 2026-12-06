//! Usage data: the allowlist and the file (pure), then the service through `AppState` against a
//! local mock of the relay (`GET /v1/app/config`, `POST /v1/telemetry`; no external network).
//! The counters are process-wide, so the service tests run one at a time (`SERIAL`).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::State as AxState;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Json;
use serde_json::{json, Value};

use super::*;
use crate::core::cloud::service::S_SESSION;
use crate::core::events::EventSink;
use crate::core::secrets::{MemorySecrets, SecretStore};

// ---- The relay's allowlist (kinetra-cloud `crates/core/src/telemetry.rs` `EVENTS`) ----------

const KINDS: &[&str] = &[
    "lower_third",
    "ticker",
    "full_screen",
    "bug",
    "scoreboard",
    "clock",
    "countdown",
    "other",
];
const FROMS: &[&str] = &["preset", "ai", "blank", "import", "duplicate"];
const OUTPUTS: &[&str] = &["ndi", "browser_source", "window", "sdi", "other"];
const FEATURES: &[&str] = &[
    "ai_generate",
    "ai_tweak",
    "cloud_backup",
    "cloud_restore",
    "polls",
    "remote_control",
    "collect",
    "data_source",
    "playlist",
    "timers",
    "variants",
    "button_panel",
    "preview",
    "templates_import",
    "templates_export",
];
const ERRORS: &[&str] = &[
    "crash",
    "panic",
    "output_failed",
    "render_failed",
    "gpu_lost",
    "network",
    "license",
    "update",
    "other",
];

/// Whether `name` with `props` passes the relay's list exactly (no other property, every value
/// of the listed type and set).
fn allowed(name: &str, props: &Map<String, Value>) -> bool {
    let only = |keys: &[&str]| props.keys().all(|k| keys.contains(&k.as_str()));
    let one_of = |k: &str, set: &[&str]| {
        props
            .get(k)
            .and_then(Value::as_str)
            .is_some_and(|v| set.contains(&v))
    };
    match name {
        "app_installed" => props.is_empty(),
        "app_started" => {
            only(&["launch_ms"])
                && props
                    .get("launch_ms")
                    .and_then(Value::as_u64)
                    .is_some_and(|v| v <= 600_000)
        }
        "first_graphic_created" => {
            only(&["kind", "from"]) && one_of("kind", KINDS) && one_of("from", FROMS)
        }
        "first_output_live" => only(&["output_type"]) && one_of("output_type", OUTPUTS),
        "feature_used" => {
            only(&["feature", "count"])
                && one_of("feature", FEATURES)
                && props
                    .get("count")
                    .and_then(Value::as_u64)
                    .is_some_and(|c| (1..=10_000).contains(&c))
        }
        "app_error" => {
            only(&["kind", "fatal"])
                && one_of("kind", ERRORS)
                && props.get("fatal").is_some_and(Value::is_boolean)
        }
        "update_installed" => {
            only(&["from_version"])
                && props
                    .get("from_version")
                    .and_then(Value::as_str)
                    .is_some_and(version_ok)
        }
        _ => false,
    }
}

/// Every event the app can build.
fn every_event() -> Vec<Event> {
    let kinds = [
        GraphicKind::LowerThird,
        GraphicKind::Ticker,
        GraphicKind::FullScreen,
        GraphicKind::Bug,
        GraphicKind::Scoreboard,
        GraphicKind::Countdown,
        GraphicKind::Other,
    ];
    let froms = [
        GraphicFrom::Preset,
        GraphicFrom::Ai,
        GraphicFrom::Blank,
        GraphicFrom::Duplicate,
    ];
    let mut out = vec![
        Event::AppInstalled,
        Event::AppStarted { launch_ms: 0 },
        Event::AppStarted {
            launch_ms: 9_999_999,
        },
        Event::UpdateInstalled {
            from_version: "0.1.0-canary.20261203.78".into(),
        },
    ];
    for kind in kinds {
        for from in froms {
            out.push(Event::FirstGraphicCreated { kind, from });
        }
    }
    for output_type in [
        OutputType::Window,
        OutputType::Ndi,
        OutputType::BrowserSource,
    ] {
        out.push(Event::FirstOutputLive { output_type });
    }
    for feature in Feature::ALL {
        for count in [0, 1, 50_000] {
            out.push(Event::FeatureUsed { feature, count });
        }
    }
    for kind in ErrorKind::ALL {
        for fatal in [false, true] {
            out.push(Event::AppError { kind, fatal });
        }
    }
    out
}

#[test]
fn every_event_the_app_can_build_is_on_the_relays_list() {
    for ev in every_event() {
        let props = ev.properties();
        assert!(allowed(ev.name(), &props), "{} {props:?}", ev.name());
    }
    // Counts and times are clamped into the relay's ranges.
    let p = Event::FeatureUsed {
        feature: Feature::Polls,
        count: 0,
    }
    .properties();
    assert_eq!(p["count"], 1);
    let p = Event::AppStarted {
        launch_ms: 9_999_999,
    }
    .properties();
    assert_eq!(p["launch_ms"], 600_000);
}

#[test]
fn preset_kinds_follow_the_library() {
    assert_eq!(
        GraphicKind::of_preset(Some("lower-third")),
        GraphicKind::LowerThird
    );
    assert_eq!(
        GraphicKind::of_preset(Some("classic-bar")),
        GraphicKind::LowerThird,
        "legacy lower thirds"
    );
    assert_eq!(GraphicKind::of_preset(Some("ticker")), GraphicKind::Ticker);
    assert_eq!(
        GraphicKind::of_preset(Some("fullscreen-title")),
        GraphicKind::FullScreen
    );
    assert_eq!(GraphicKind::of_preset(Some("corner-bug")), GraphicKind::Bug);
    assert_eq!(
        GraphicKind::of_preset(Some("scoreboard")),
        GraphicKind::Scoreboard
    );
    assert_eq!(
        GraphicKind::of_preset(Some("countdown")),
        GraphicKind::Countdown
    );
    for other in ["poll", "now-next", "sponsor-wall", "leaderboard", "nope"] {
        assert_eq!(
            GraphicKind::of_preset(Some(other)),
            GraphicKind::Other,
            "{other}"
        );
    }
    assert_eq!(GraphicKind::of_preset(None), GraphicKind::Other);
}

#[test]
fn versions_follow_the_relays_rule() {
    for ok in [
        "0.1.0",
        "1.22.333",
        "0.1.0-canary.20261203.78",
        "1.2.3-beta.4",
    ] {
        assert!(version_ok(ok), "{ok}");
    }
    for bad in [
        "",
        "1.2",
        "1.2.3.4",
        "v1.2.3",
        "1.2.3-",
        "1.2.3-beta_4",
        "1.2.3+build",
        "1234567.0.0",
        "1.2.3-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ] {
        assert!(!version_ok(bad), "{bad}");
    }
}

#[test]
fn the_envelope_has_only_the_relays_app_fields() {
    let app = app_info("0.1.0").expect("a known platform");
    let keys = ["version", "os", "os_version", "arch", "channel", "locale"];
    assert!(app
        .as_object()
        .unwrap()
        .keys()
        .all(|k| keys.contains(&k.as_str())));
    assert_eq!(app["channel"], "dev", "debug builds");
    assert_eq!(app["locale"], "en");
    if let Some(v) = app.get("os_version").and_then(Value::as_str) {
        assert!(v.bytes().all(|b| b.is_ascii_digit() || b == b'.'), "{v}");
    }
    assert!(app_info("not a version").is_none());
}

#[test]
fn install_ids_are_random_hex() {
    let a = new_install_id().unwrap();
    let b = new_install_id().unwrap();
    assert_eq!(a.len(), 32);
    assert!(a
        .bytes()
        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
    assert_ne!(a, b);
}

#[test]
fn asked_once_and_again_only_after_a_yes_to_an_older_text() {
    let c = |given, revision| Consent {
        given,
        revision,
        at: "2026-12-06T10:00:00Z".into(),
    };
    assert!(should_ask(None));
    assert!(!should_ask(Some(&c(false, REVISION))));
    assert!(!should_ask(Some(&c(true, REVISION))));
    assert!(!should_ask(Some(&c(false, 0))), "a no is never asked again");
    assert!(should_ask(Some(&c(true, 0))), "a yes to an older text");
}

#[test]
fn the_queue_keeps_500_events_of_the_last_7_days() {
    let now = 1_800_000_000;
    let at = |t: i64| {
        OffsetDateTime::from_unix_timestamp(t)
            .unwrap()
            .format(&Rfc3339)
            .unwrap()
    };
    let mut f = TelemetryFile::default();
    f.push(
        Queued::new(&Event::AppInstalled, &at(now - MAX_AGE_S - 1)),
        now,
    );
    assert!(f.queue.is_empty(), "older than 7 days");
    f.push(Queued::new(&Event::AppInstalled, "not a time"), now);
    assert!(f.queue.is_empty());
    for i in 0..(QUEUE_MAX + 20) {
        f.push(
            Queued::new(
                &Event::AppStarted {
                    launch_ms: i as u64,
                },
                &at(now),
            ),
            now,
        );
    }
    assert_eq!(f.queue.len(), QUEUE_MAX);
    assert_eq!(
        f.queue[0].properties["launch_ms"], 20,
        "the oldest went first"
    );
}

// ---- The service ---------------------------------------------------------------------------

static SERIAL: Mutex<()> = Mutex::new(());

#[derive(Default)]
struct Relay {
    /// `GET /v1/app/config` `telemetry` (None: answer 500).
    config: Option<bool>,
    /// `POST /v1/telemetry` reply's `enabled`.
    enabled: bool,
    configs: usize,
    /// (Authorization header, body) per POST.
    posts: Vec<(Option<String>, Value)>,
}

type Shared = Arc<Mutex<Relay>>;

async fn config(AxState(r): AxState<Shared>) -> axum::response::Response {
    let mut r = r.lock().unwrap();
    r.configs += 1;
    match r.config {
        Some(on) => {
            Json(json!({"paused": {}, "telemetry": on, "refresh_seconds": 60})).into_response()
        }
        None => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn telemetry(
    AxState(r): AxState<Shared>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> axum::response::Response {
    let mut r = r.lock().unwrap();
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let n = body["events"].as_array().map_or(0, Vec::len);
    r.posts.push((auth, body));
    let enabled = r.enabled;
    (
        StatusCode::ACCEPTED,
        Json(json!({"accepted": n, "dropped": 0, "enabled": enabled})),
    )
        .into_response()
}

#[derive(Default)]
struct Rec(Mutex<Vec<(String, Value)>>);
impl EventSink for Rec {
    fn emit(&self, event: &str, payload: Value) {
        self.0.lock().unwrap().push((event.to_string(), payload));
    }
}

struct Env {
    // Dropped in this order: the app, then the runtime, then the folder and the lock.
    st: AppState,
    rt: Option<tokio::runtime::Runtime>,
    relay: Shared,
    rec: Arc<Rec>,
    secrets: Arc<MemorySecrets>,
    _tmp: tempfile::TempDir,
    _serial: std::sync::MutexGuard<'static, ()>,
}

/// An app with Welcome done (`welcome`) or not, and the relay on.
fn env(welcome: bool) -> Env {
    let serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    SHARING.store(false, Ordering::SeqCst);
    clear_counters();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("config");
    std::fs::create_dir_all(&dir).unwrap();
    if welcome {
        std::fs::write(dir.join("license.json"), r#"{"welcomeDone": true}"#).unwrap();
    }
    let rec = Arc::new(Rec::default());
    let st = AppState::load(dir, rec.clone()).unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    st.live().set_runtime(rt.handle().clone());
    let relay: Shared = Arc::new(Mutex::new(Relay {
        config: Some(true),
        enabled: true,
        ..Relay::default()
    }));
    let app = axum::Router::new()
        .route("/v1/app/config", get(config))
        .route("/v1/telemetry", post(telemetry))
        .with_state(relay.clone());
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    rt.spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let secrets = Arc::new(MemorySecrets::default());
    st.cloud_service().set_test_env(&base, secrets.clone(), "m");
    st.cloud_init();
    Env {
        st,
        rt: Some(rt),
        relay,
        rec,
        secrets,
        _tmp: tmp,
        _serial: serial,
    }
}

impl Env {
    fn file(&self) -> TelemetryFile {
        lock(&self.st.tel().file).clone().unwrap()
    }

    fn posts(&self) -> Vec<(Option<String>, Value)> {
        self.relay.lock().unwrap().posts.clone()
    }

    fn configs(&self) -> usize {
        self.relay.lock().unwrap().configs
    }

    fn events_sent(&self) -> Vec<Value> {
        self.posts()
            .iter()
            .flat_map(|(_, b)| b["events"].as_array().cloned().unwrap_or_default())
            .collect()
    }

    fn sent(&self, event: &str) -> usize {
        self.events_sent()
            .iter()
            .filter(|v| v["event"] == event)
            .count()
    }

    fn asks(&self) -> usize {
        self.rec
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, p)| e == names::TELEMETRY_CHANGED && p["ask"] == true)
            .count()
    }

    /// Waits up to 5 s for `f`.
    fn wait(&self, what: &str, f: impl Fn(&Env) -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !f(self) {
            assert!(Instant::now() < end, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Lets the task run for a while (to show that nothing happens).
    fn idle(&self) {
        std::thread::sleep(Duration::from_millis(400));
    }

    fn task_done(&self) -> bool {
        !self.st.tel().running.load(Ordering::SeqCst)
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        // Stops the task (it ends when sharing is off) and the server.
        self.st.tel_with(|f| f.install_id = None);
        self.st.tel().wake.notify_one();
        SHARING.store(false, Ordering::SeqCst);
        if let Some(rt) = self.rt.take() {
            rt.shutdown_timeout(Duration::from_secs(1));
        }
    }
}

#[test]
fn nothing_before_consent() {
    let e = env(true);
    e.relay.lock().unwrap().config = Some(false);
    e.st.telemetry_start("0.1.0");
    // Everything is a no-op while sharing is off.
    feature(Feature::Polls);
    error(ErrorKind::Update);
    e.st.telemetry_record(Event::AppStarted { launch_ms: 5 });
    e.st.telemetry_app_started(5);
    e.wait("the config check", |e| e.configs() == 1 && e.task_done());
    let f = e.file();
    assert!(f.install_id.is_none() && f.queue.is_empty() && f.consent.is_none());
    assert_eq!(
        super::FEATURES[Feature::Polls.index()].load(Ordering::SeqCst),
        0
    );
    assert_eq!(
        super::ERRORS[ErrorKind::Update.index()].load(Ordering::SeqCst),
        0
    );
    assert!(e.posts().is_empty());
    assert_eq!(e.asks(), 0, "the server relays nothing: no prompt");
    assert!(!e.st.telemetry_view().ask);
}

#[test]
fn asked_on_a_calm_launch_after_welcome() {
    let e = env(true);
    e.st.telemetry_start("0.1.0");
    e.wait("the prompt", |e| e.asks() == 1);
    assert!(e.st.telemetry_view().ask);
    // "Don't share" (or closing it): nothing is kept or sent, and it's never asked again.
    let v = e.st.telemetry_set(false);
    assert!(!v.sharing && !v.ask);
    let f = e.file();
    assert!(f.install_id.is_none() && f.queue.is_empty());
    assert_eq!(f.consent.as_ref().map(|c| c.given), Some(false));
    e.idle();
    assert!(e.posts().is_empty());
    assert!(!should_ask(f.consent.as_ref()));
}

#[test]
fn not_asked_on_air_when_the_config_fails_or_before_welcome() {
    // On air when the answer arrives: next launch.
    let e = env(true);
    let obs = e.st.live().renderer_attach("main", true);
    e.st.telemetry_start("0.1.0");
    e.wait("the config check", |e| e.configs() == 1 && e.task_done());
    assert_eq!(e.asks(), 0);
    drop(obs);
    drop(e);
    // No answer from the server.
    let e = env(true);
    e.relay.lock().unwrap().config = None;
    e.st.telemetry_start("0.1.0");
    e.wait("the config check", |e| e.configs() == 1 && e.task_done());
    assert_eq!(e.asks(), 0);
    drop(e);
    // The launch where Welcome shows (a new user): no request at all.
    let e = env(false);
    e.st.telemetry_start("0.1.0");
    e.idle();
    assert_eq!(e.configs(), 0);
    assert_eq!(e.asks(), 0);
}

#[test]
fn sharing_sends_batches_to_the_relay_only() {
    let e = env(true);
    e.st.telemetry_start("0.1.0");
    e.wait("the prompt", |e| e.asks() == 1);
    e.secrets.set(S_SESSION, "kntr_s_test").unwrap();
    let v = e.st.telemetry_set(true);
    assert!(v.sharing && !v.ask);
    let id = e.file().install_id.unwrap();
    assert_eq!(id.len(), 32);
    e.wait("app_installed", |e| e.sent("app_installed") == 1);
    let (auth, body) = e.posts()[0].clone();
    assert_eq!(auth.as_deref(), Some("Bearer kntr_s_test"));
    assert_eq!(body["install_id"], id.as_str());
    assert_eq!(body["consent_revision"], REVISION);
    assert_eq!(body["app"]["version"], "0.1.0");
    let keys: Vec<&String> = body.as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 4, "{keys:?}");
    let ev = &body["events"][0];
    assert!(ev["id"].as_str().is_some_and(|s| s.len() == 36));
    e.wait("the queue to empty", |e| e.file().queue.is_empty());

    // The next events, all from the list.
    // (This existing user's milestones passed long ago; pretend the first graphic is new.)
    e.st.tel_with(|f| f.graphic_seen = false);
    e.st.telemetry_app_started(812);
    e.st.telemetry_graphic_created(GraphicKind::LowerThird, GraphicFrom::Preset);
    error(ErrorKind::OutputFailed);
    e.wait("the next batch", |e| {
        e.sent("app_started") == 1
            && e.sent("first_graphic_created") == 1
            && e.sent("app_error") == 1
    });
    for ev in e.events_sent() {
        let props = ev["properties"].as_object().cloned().unwrap_or_default();
        assert!(allowed(ev["event"].as_str().unwrap(), &props), "{ev}");
    }
    // At quit: the session's feature counts, and one last batch (called off the runtime).
    feature(Feature::Polls);
    feature(Feature::Polls);
    feature(Feature::Timers);
    std::thread::scope(|s| s.spawn(|| e.st.telemetry_quit()).join().unwrap());
    let sent = e.events_sent();
    let polls = sent
        .iter()
        .find(|v| v["event"] == "feature_used" && v["properties"]["feature"] == "polls")
        .expect("feature_used polls");
    assert!(polls["properties"]["count"].as_u64().unwrap() >= 2);
    assert!(sent
        .iter()
        .any(|v| v["event"] == "feature_used" && v["properties"]["feature"] == "timers"));
}

#[test]
fn turning_off_deletes_the_id_and_queue_and_on_again_makes_a_new_id() {
    let e = env(false);
    e.st.telemetry_start("0.1.0");
    // Not sent while on air: it waits in the queue.
    let obs = e.st.live().renderer_attach("main", true);
    e.st.telemetry_set(true);
    let first = e.file().install_id.unwrap();
    e.st.telemetry_record(Event::AppStarted { launch_ms: 1 });
    e.idle();
    assert!(e.posts().is_empty(), "nothing is sent while on air");
    assert_eq!(e.file().queue.len(), 2);
    e.st.telemetry_set(false);
    let f = e.file();
    assert!(f.install_id.is_none() && f.queue.is_empty());
    e.st.telemetry_record(Event::AppStarted { launch_ms: 1 });
    assert!(e.file().queue.is_empty(), "nothing is queued while off");
    drop(obs);
    e.st.telemetry_set(true);
    let second = e.file().install_id.unwrap();
    assert_ne!(first, second);
    e.wait("app_installed under the new id", |e| !e.posts().is_empty());
    assert!(e
        .posts()
        .iter()
        .all(|(auth, b)| auth.is_none() && b["install_id"] == second.as_str()));
}

#[test]
fn the_server_saying_no_stops_sending_and_clears_the_queue() {
    // `enabled: false` in the reply.
    let e = env(false);
    e.st.telemetry_start("0.1.0");
    e.relay.lock().unwrap().enabled = false;
    e.st.telemetry_set(true);
    e.wait("the first batch", |e| e.posts().len() == 1);
    e.wait("recording to stop", |_| !SHARING.load(Ordering::SeqCst));
    e.st.telemetry_record(Event::AppStarted { launch_ms: 1 });
    assert!(e.file().queue.is_empty());
    assert!(e.file().sharing(), "the user's answer stays");
    e.idle();
    assert_eq!(e.posts().len(), 1);
    drop(e);
    // `telemetry: false` in the config: nothing sent, the queue cleared.
    let e = env(false);
    e.st.telemetry_start("0.1.0");
    e.relay.lock().unwrap().config = Some(false);
    e.st.telemetry_set(true);
    e.wait("the config check", |e| e.configs() >= 1);
    e.wait("the queue to clear", |e| e.file().queue.is_empty());
    e.idle();
    assert!(e.posts().is_empty());
}

#[test]
fn a_reset_turns_sharing_off_without_asking_again() {
    use crate::core::model::ResetScope;
    let e = env(false);
    e.st.telemetry_start("0.1.0");
    e.st.telemetry_set(true);
    crate::core::reset::reset(&e.st, ResetScope::Preferences).unwrap();
    let f = e.file();
    assert!(!f.sharing() && f.install_id.is_none() && f.queue.is_empty());
    assert!(!should_ask(f.consent.as_ref()));
}

#[test]
fn milestones_happen_once_and_never_for_existing_users() {
    // A new user's first graphic before sharing: it passes unsent and never counts later.
    let e = env(false);
    e.st.telemetry_start("0.1.0");
    e.st.telemetry_graphic_created(GraphicKind::Ticker, GraphicFrom::Blank);
    assert!(e.file().graphic_seen);
    e.st.telemetry_set(true);
    e.st.telemetry_graphic_created(GraphicKind::Ticker, GraphicFrom::Blank);
    e.wait("app_installed", |e| e.sent("app_installed") == 1);
    e.idle();
    assert_eq!(e.sent("first_graphic_created"), 0);
    assert!(e
        .file()
        .queue
        .iter()
        .all(|q| q.event != "first_graphic_created"));
    drop(e);
    // While sharing: once.
    let e = env(false);
    e.st.telemetry_start("0.1.0");
    e.st.telemetry_set(true);
    e.st.telemetry_graphic_created(GraphicKind::Bug, GraphicFrom::Ai);
    e.st.telemetry_graphic_created(GraphicKind::Bug, GraphicFrom::Ai);
    e.wait("the batch", |e| e.sent("first_graphic_created") >= 1);
    e.idle();
    assert_eq!(e.sent("first_graphic_created"), 1);
    drop(e);
    // An existing user's first start with this version: both already happened.
    let e = env(true);
    e.relay.lock().unwrap().config = Some(false);
    e.st.telemetry_start("0.1.0");
    let f = e.file();
    assert!(f.graphic_seen && f.output_seen);
}

#[test]
fn a_crash_and_an_update_are_reported_at_the_next_start() {
    let e = env(true);
    let dir = e.st.config_dir().to_path_buf();
    let file = TelemetryFile {
        consent: Some(Consent {
            given: true,
            revision: REVISION,
            at: "2026-12-06T10:00:00Z".into(),
        }),
        install_id: new_install_id(),
        last_version: Some("0.0.9".into()),
        graphic_seen: true,
        output_seen: true,
        ..TelemetryFile::default()
    };
    persist::save(&dir, &file).unwrap();
    std::fs::write(dir.join(CRASH_FILE), b"1").unwrap();
    e.relay.lock().unwrap().config = None; // no answer: the events stay in the queue
    e.st.telemetry_start("0.1.0");
    assert!(!dir.join(CRASH_FILE).exists());
    let q = e.file().queue;
    assert!(q.iter().any(|q| q.event == "app_error"
        && q.properties["kind"] == "crash"
        && q.properties["fatal"] == true));
    assert!(q
        .iter()
        .any(|q| q.event == "update_installed" && q.properties["from_version"] == "0.0.9"));
    assert_eq!(e.file().last_version.as_deref(), Some("0.1.0"));
}

#[test]
fn not_sharing_the_crash_marker_and_version_are_just_tidied() {
    let e = env(true);
    let dir = e.st.config_dir().to_path_buf();
    persist::save(
        &dir,
        &TelemetryFile {
            last_version: Some("0.0.9".into()),
            consent: Some(Consent {
                given: false,
                revision: REVISION,
                at: "2026-12-06T10:00:00Z".into(),
            }),
            ..TelemetryFile::default()
        },
    )
    .unwrap();
    std::fs::write(dir.join(CRASH_FILE), b"1").unwrap();
    e.st.telemetry_start("0.1.0");
    assert!(!dir.join(CRASH_FILE).exists());
    let f = e.file();
    assert!(f.queue.is_empty());
    assert_eq!(f.last_version.as_deref(), Some("0.1.0"));
    e.idle();
    assert_eq!(e.configs(), 0, "answered: no request");
}
