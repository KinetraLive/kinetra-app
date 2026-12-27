//! Startup timing and perf mode (kinetra-private `docs/PERF_PASS_PLAN.md`, phase 0).
//!
//! Every start writes ONE line once the main window has painted:
//! `startup: 642.0 ms to the first paint, from the process start (run +21.3, setup 38.4 (…) until
//! +62.0, page starts +460.9)`: every mark counts from the process start (the page starts while
//! the setup hook still runs). "page" is the webview's navigation start (the page's
//! `performance.timeOrigin`); the window shows after its first paint (`stores/windows.ts`). The
//! clocks are the system clock on both sides (the process creation time from Windows,
//! `SystemTime` here, `timeOrigin` in the page), so the steps line up to about a millisecond.
//!
//! Perf mode (`KINETRA_PERF=1`, [`perf::enabled`]): `startup_report` tells the page, which then
//! records IPC calls, page switches and preview loads and sends them in batches to
//! `perf_log`, one log line each. Without it the page records nothing.
//!
//! Perf mode also watches Tauri's main thread, which every IPC request and reply passes through
//! on Windows (a busy main thread delays every call in flight):
//! - [`timed`] wraps the invoke handler: a command that keeps the main thread ≥ 2 ms is logged as
//!   `perf: main thread <cmd> <ms>` (sync commands run there in full; async ones only dispatch);
//! - [`start_heartbeat`]: a thread posts a no-op to the main thread every 50 ms and logs
//!   `perf: main thread stall <ms>` when it ran ≥ 16 ms late (menus, window messages, …).

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tauri::ipc::Invoke;
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use crate::core::perf::{self, Phases};

/// Commands that keep the main thread at least this long are logged (perf mode).
const MAIN_THREAD_LOG: Duration = Duration::from_millis(2);
/// Heartbeat period and the lateness that counts as a stall.
const HEARTBEAT: Duration = Duration::from_millis(50);
const STALL: Duration = Duration::from_millis(16);

/// The invoke handler, timed in perf mode (off: one cached bool check per call).
pub fn timed<R: Runtime>(
    handler: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if !perf::enabled() {
            return handler(invoke);
        }
        let cmd = invoke.message.command().to_string();
        let t = Instant::now();
        let handled = handler(invoke);
        let d = t.elapsed();
        if d >= MAIN_THREAD_LOG {
            tracing::info!("perf: main thread {cmd} {:.1} ms", perf::ms(d));
        }
        handled
    }
}

/// Perf mode only: the main-thread heartbeat (one thread, for the app's lifetime).
pub fn start_heartbeat<R: Runtime>(app: AppHandle<R>) {
    if !perf::enabled() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("perf-heartbeat".into())
        .spawn(move || loop {
            std::thread::sleep(HEARTBEAT);
            let (tx, rx) = std::sync::mpsc::channel();
            let sent = Instant::now();
            if app
                .run_on_main_thread(move || {
                    let _ = tx.send(sent.elapsed());
                })
                .is_err()
            {
                return; // the event loop is gone
            }
            match rx.recv_timeout(Duration::from_secs(10)) {
                Ok(late) if late >= STALL => {
                    tracing::info!("perf: main thread stall {:.1} ms", perf::ms(late));
                }
                Ok(_) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    tracing::info!("perf: main thread stall over 10 s");
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("perf: couldn't start the main-thread heartbeat: {e}");
    }
}

struct Marks {
    /// When `run()` began.
    run_at: SystemTime,
    /// When Windows created the process (None elsewhere, or if the call failed).
    process_at: Option<SystemTime>,
    /// The setup hook's steps and when it ended.
    setup: Option<(Phases, SystemTime)>,
    /// The main window's line is written once.
    reported: bool,
}

static MARKS: Mutex<Option<Marks>> = Mutex::new(None);

fn marks() -> std::sync::MutexGuard<'static, Option<Marks>> {
    MARKS.lock().unwrap_or_else(|e| e.into_inner())
}

/// At the top of `run()`.
pub fn run_started() {
    *marks() = Some(Marks {
        run_at: SystemTime::now(),
        process_at: process_created(),
        setup: None,
        reported: false,
    });
}

/// At the end of the setup hook, with its steps.
pub fn setup_done(steps: Phases) {
    if let Some(m) = marks().as_mut() {
        m.setup = Some((steps, SystemTime::now()));
    }
}

#[cfg(windows)]
fn process_created() -> Option<SystemTime> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: the pseudo handle of this process and four out-pointers to FILETIMEs on the stack.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    // FILETIME: 100 ns since 1601-01-01; the Unix epoch is 11 644 473 600 s later.
    let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    let unix_100ns = ticks.checked_sub(116_444_736_000_000_000)?;
    UNIX_EPOCH.checked_add(Duration::from_nanos(unix_100ns.saturating_mul(100)))
}

#[cfg(not(windows))]
fn process_created() -> Option<SystemTime> {
    None
}

/// The page's clock: `performance.timeOrigin` (ms since the Unix epoch) and `performance.now()`
/// when the window was shown after its first paint.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageTiming {
    time_origin: f64,
    shown_ms: f64,
}

fn epoch_ms(t: SystemTime) -> f64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// The startup line from the marks and the page's timing (pure; tested).
fn startup_line(
    process_at: Option<f64>,
    run_at: f64,
    setup: Option<(&Phases, f64)>,
    page: &PageTiming,
) -> String {
    // Every mark as ms since the process started (else since `run()`): the page starts loading
    // while the setup hook still runs, so differences between neighbours could be negative.
    let from = process_at.unwrap_or(run_at);
    let at = |t: f64| t - from;
    let mut parts = Vec::new();
    if process_at.is_some() {
        parts.push(format!("run +{:.1}", at(run_at)));
    }
    if let Some((steps, done)) = setup {
        let line = steps
            .line("setup")
            .replacen(": ", " ", 1)
            .replace(" ms", "");
        parts.push(format!("{line} until +{:.1}", at(done)));
    }
    parts.push(format!("page starts +{:.1}", at(page.time_origin)));
    let shown = at(page.time_origin + page.shown_ms);
    format!(
        "startup: {shown:.1} ms to the first paint, from the {} ({})",
        if process_at.is_some() {
            "process start"
        } else {
            "run"
        },
        parts.join(", ")
    )
}

/// Sent once by each app window after its first paint (`stores/windows.ts`). Writes the
/// startup line for the main window's first report; returns whether perf mode is on.
#[tauri::command]
pub async fn startup_report(window: WebviewWindow, timing: PageTiming) -> bool {
    if !timing.time_origin.is_finite() || !timing.shown_ms.is_finite() {
        return perf::enabled();
    }
    if window.label() == crate::commands::app::MAIN_WINDOW {
        let mut g = marks();
        if let Some(m) = g.as_mut().filter(|m| !m.reported) {
            m.reported = true;
            let line = startup_line(
                m.process_at.map(epoch_ms),
                epoch_ms(m.run_at),
                m.setup.as_ref().map(|(p, at)| (p, epoch_ms(*at))),
                &timing,
            );
            let from = m
                .process_at
                .map(epoch_ms)
                .unwrap_or_else(|| epoch_ms(m.run_at));
            drop(g);
            tracing::info!("{line}");
            // Usage data (only while sharing): the time to the first paint.
            let shown = timing.time_origin + timing.shown_ms - from;
            if let Some(state) = window.try_state::<crate::core::state::AppState>() {
                if shown.is_finite() && shown >= 0.0 {
                    state.telemetry_app_started(shown.round() as u64);
                }
            }
        }
    } else {
        tracing::info!(
            "{}: shown {:.1} ms after its page started",
            window.label(),
            timing.shown_ms
        );
    }
    perf::enabled()
}

/// One record from the page in perf mode: what (an IPC command, `route /control`,
/// `preview load`…), how long, and a short detail (sizes, warm or cold). Never values.
#[derive(Debug, Deserialize)]
pub struct PerfEntry {
    name: String,
    ms: f64,
    #[serde(default)]
    detail: String,
}

const ENTRIES_MAX: usize = 200;
const NAME_MAX: usize = 64;
const DETAIL_MAX: usize = 120;

fn clip(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

/// Perf mode only: one log line per record (≤ 200 per call; names and details clipped).
#[tauri::command]
pub async fn perf_log(entries: Vec<PerfEntry>) {
    if !perf::enabled() {
        return;
    }
    for e in entries.iter().take(ENTRIES_MAX) {
        if !e.ms.is_finite() {
            continue;
        }
        let detail = clip(&e.detail, DETAIL_MAX);
        tracing::info!(
            "perf: {} {:.1} ms{}{}",
            clip(&e.name, NAME_MAX),
            e.ms,
            if detail.is_empty() { "" } else { " " },
            detail
        );
    }
}

/// The only commands allowed to be sync (`pub fn`, so Tauri runs them on the main thread, which
/// every IPC request and reply passes through on Windows). Each was reviewed as in-memory and
/// quick. Anything that reads or writes files, parses embedded files, renders or validates
/// templates belongs in an `async` command with its work in `blocking` (CLAUDE.md "Rust").
/// A new sync command fails `sync_commands_are_reviewed` until it is added here on purpose.
#[cfg(test)]
const SYNC_ALLOWED: &[&str] = &[
    // app and windows (menu and window calls belong on the main thread)
    "app_info",
    "close_request_ack",
    "exit_app",
    "set_app_menu",
    "set_zoom",
    // pop-out windows: a list in memory, or window calls
    "close_popout",
    "list_popouts",
    "pop_in",
    "toggle_fullscreen",
    // cancels and flags
    "ai_cancel",
    "ai_jobs",
    "ai_limits",
    "cancel_import",
    "cancel_move",
    "cloud_links",
    "sign_in_cancel",
    "subscribe_flow_debug",
    "unsubscribe_flow_debug",
    // in-memory state (stores, coalesced writes)
    "current_project",
    "dismiss_update",
    "update_offer",
    "installed_notes",
    "telemetry_view",
    "get_controls",
    "get_panel",
    "get_prefs",
    "get_ui_state",
    "list_recents",
    "clear_recents",
    "remove_recent",
    "list_styles",
    "poll_source_for",
    "save_controls",
    "save_panel",
    "set_prefs",
    "set_ui_state",
    "screen_viewers",
    // live actions: in-memory, immediate (the operator's take / clear path)
    "list_screens",
    "live_clear",
    "live_clear_all",
    "live_hide",
    "live_panic",
    "live_screen",
    "live_set_fields",
    "live_show",
    "media_control",
    "osc_status",
    "preview_hide",
    "preview_show",
    "preview_view",
    "run_flow",
    "server_status",
    "set_layer_rect",
    "set_studio",
    "stop_flow",
    "studio_op",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `#[tauri::command] pub fn <name>` under `src/` (sync commands).
    fn sync_commands() -> Vec<String> {
        let mut out = Vec::new();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for entry in walkdir::WalkDir::new(root)
            .into_iter()
            .filter_map(Result::ok)
        {
            if entry.path().extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            let mut after_attr = false;
            for line in text.lines().map(str::trim) {
                if line == "#[tauri::command]" {
                    after_attr = true;
                    continue;
                }
                if after_attr {
                    if line.starts_with("#[") || line.starts_with("///") {
                        continue;
                    }
                    if let Some(rest) = line.strip_prefix("pub fn ") {
                        let name: String = rest
                            .chars()
                            .take_while(|c| c.is_alphanumeric() || *c == '_')
                            .collect();
                        out.push(name);
                    }
                    after_attr = false;
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn sync_commands_are_reviewed() {
        let found = sync_commands();
        assert!(
            found.len() > 10,
            "the scan found {} sync commands",
            found.len()
        );
        let unreviewed: Vec<&String> = found
            .iter()
            .filter(|c| !SYNC_ALLOWED.contains(&c.as_str()))
            .collect();
        assert!(
            unreviewed.is_empty(),
            "sync commands run on the main thread; make these async (work in `blocking`) or \
             review them into perf::SYNC_ALLOWED: {unreviewed:?}"
        );
        let stale: Vec<&&str> = SYNC_ALLOWED
            .iter()
            .filter(|c| !found.iter().any(|f| f == *c))
            .collect();
        assert!(
            stale.is_empty(),
            "no longer sync, remove from SYNC_ALLOWED: {stale:?}"
        );
    }

    #[test]
    fn marks_count_from_the_process_start() {
        let page = PageTiming {
            time_origin: 1_000_450.0,
            shown_ms: 180.0,
        };
        let line = startup_line(Some(1_000_000.0), 1_000_020.0, None, &page);
        assert_eq!(
            line,
            "startup: 630.0 ms to the first paint, from the process start (run +20.0, page starts +450.0)"
        );
    }

    #[test]
    fn a_page_starting_during_setup_reads_without_negative_steps() {
        // The page started at +60, before the setup hook ended at +90.
        let page = PageTiming {
            time_origin: 1_000_060.0,
            shown_ms: 50.0,
        };
        let steps = Phases::start();
        let line = startup_line(None, 1_000_000.0, Some((&steps, 1_000_090.0)), &page);
        assert_eq!(
            line,
            "startup: 110.0 ms to the first paint, from the run (setup 0.0 until +90.0, page starts +60.0)"
        );
    }

    #[test]
    fn records_are_clipped_and_control_characters_dropped() {
        assert_eq!(clip("a\nb\u{1b}c", 64), "abc");
        assert_eq!(clip(&"x".repeat(100), NAME_MAX).len(), NAME_MAX);
    }
}
