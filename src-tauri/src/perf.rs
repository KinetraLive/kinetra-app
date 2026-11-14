//! Startup timing and perf mode (kinetra-private `docs/PERF_PASS_PLAN.md`, phase 0).
//!
//! Every start writes ONE line once the main window has painted:
//! `startup: 642.0 ms to the first paint (process → run 21.3, setup 38.4 (…), setup → page
//! 401.2, page → shown 181.1)`. "page" is the webview's navigation start (the page's
//! `performance.timeOrigin`); the window shows after its first paint (`stores/windows.ts`). The
//! clocks are the system clock on both sides (the process creation time from Windows,
//! `SystemTime` here, `timeOrigin` in the page), so the steps line up to about a millisecond.
//!
//! Perf mode (`KINETRA_PERF=1`, [`perf::enabled`]): `startup_report` tells the page, which then
//! records IPC calls, page switches and preview loads and sends them in batches to
//! `perf_log`, one log line each. Without it the page records nothing.

use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tauri::WebviewWindow;

use crate::core::perf::{self, Phases};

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
    let shown_at = page.time_origin + page.shown_ms;
    let from = process_at.unwrap_or(run_at);
    let mut parts = Vec::new();
    if let Some(p) = process_at {
        parts.push(format!("process → run {:.1}", run_at - p));
    }
    let mut page_from = run_at;
    if let Some((steps, done)) = setup {
        parts.push(
            steps
                .line("setup")
                .replacen(": ", " ", 1)
                .replace(" ms", ""),
        );
        page_from = done;
    }
    parts.push(format!(
        "{} → page {:.1}",
        if setup.is_some() { "setup" } else { "run" },
        page.time_origin - page_from
    ));
    parts.push(format!("page → shown {:.1}", page.shown_ms));
    format!(
        "startup: {:.1} ms to the first paint ({})",
        shown_at - from,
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
            drop(g);
            tracing::info!("{line}");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_splits_the_way_to_the_first_paint() {
        let page = PageTiming {
            time_origin: 1_000_450.0,
            shown_ms: 180.0,
        };
        let line = startup_line(Some(1_000_000.0), 1_000_020.0, None, &page);
        assert_eq!(
            line,
            "startup: 630.0 ms to the first paint (process → run 20.0, run → page 430.0, page → shown 180.0)"
        );
    }

    #[test]
    fn with_setup_steps_the_page_counts_from_the_setup_end() {
        let page = PageTiming {
            time_origin: 1_000_100.0,
            shown_ms: 50.0,
        };
        let steps = Phases::start();
        let line = startup_line(None, 1_000_000.0, Some((&steps, 1_000_040.0)), &page);
        assert!(
            line.starts_with("startup: 150.0 ms to the first paint (setup 0.0"),
            "{line}"
        );
        assert!(
            line.ends_with("setup → page 60.0, page → shown 50.0)"),
            "{line}"
        );
    }

    #[test]
    fn records_are_clipped_and_control_characters_dropped() {
        assert_eq!(clip("a\nb\u{1b}c", 64), "abc");
        assert_eq!(clip(&"x".repeat(100), NAME_MAX).len(), NAME_MAX);
    }
}
