//! Update checks with `tauri-plugin-updater`: by hand (Help › Check for updates, Preferences ›
//! About) and automatically (`start_auto_check`: 1–2 minutes after start, then about every 30 minutes,
//! while `prefs.updates.autoCheck` is on; release builds, or debug builds with
//! `KINETRA_UPDATE_CHECK=1`). An update found automatically is offered to the main window's
//! "New update available" dialog by `core::update_offer` (never while on air or during a
//! transition; a version the user chose to stay on never again, a newer one does). The dialog
//! lists the notes of every version newer than the running one: the feed's latest plus its
//! `history` (`{version, notes, pub_date}`, newest first, written by the release scripts;
//! `releases_of`). Nothing installs or restarts without the user's Update now. Installing saves
//! the version's notes for Preferences › About. Never blocking the UI. The feed follows the build
//! channel; the public key is in tauri.conf.json (`plugins.updater.pubkey`).
//!
//! Debug builds only: `KINETRA_UPDATE_FAKE=<file.json>` replaces the automatic check with that
//! file (the feed's shape; missing = up to date), read 5 s after start and then every 15 s, so
//! `scripts/fake-release.mjs` can make a release appear at any moment (also while on air).
//! Update now refuses a fake release.
//!
//! Errors reach the UI as `updateCheck` ("Couldn't check for updates. Try again later.", the real
//! error at debug in the log) or, from Install, `updateDownload` ("Couldn't download the update.
//! Try again later.", the real error as a warning); installing while anything is on air fails
//! with `onAir`.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, State, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::commands::app::build_info;
use crate::core::events::names;
use crate::core::live_hub::LiveHub;
use crate::core::model::{
    BuildChannel, InstalledUpdate, ReleaseNotes, UpdateCheck, UpdatePhase, UpdateProgress,
};
use crate::core::state::AppState;
use crate::core::version;
use crate::error::{AppError, AppResult};

const STABLE_FEED: &str = "https://download.kinetra.live/updates/latest.json";
const CANARY_FEED: &str = "https://download.kinetra.live/updates/latest-canary.json";
/// The whole check (request + body).
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// The installer download.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
/// `update-progress` at most every 100 ms (≤ 10/s).
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
/// The automatic check: the first 1–2 minutes after start (never during startup), then every
/// 25–35 minutes (owner 2026-12-08: 30 minutes with jitter, so installs that start together don't
/// all ask the feed at once); a failed check simply waits for the next round.
const AUTO_FIRST: Duration = Duration::from_secs(90);
const AUTO_FIRST_SPREAD: Duration = Duration::from_secs(30);
const AUTO_EVERY: Duration = Duration::from_secs(30 * 60);
const AUTO_EVERY_SPREAD: Duration = Duration::from_secs(5 * 60);
/// At most this many versions' notes in the dialog.
const RELEASES_MAX: usize = 20;

/// The update found by the last check, kept for `install_update`.
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<Update>>);

impl PendingUpdate {
    fn set(&self, u: Option<Update>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = u;
    }
    fn get(&self) -> Option<Update> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// The feed of a build channel.
pub fn feed_url(channel: BuildChannel) -> &'static str {
    match channel {
        BuildChannel::Stable => STABLE_FEED,
        BuildChannel::Canary => CANARY_FEED,
    }
}

/// Why an update can't install right now: anything on air in Program, or a display output
/// showing; `None` otherwise.
pub fn install_blocked(live: &LiveHub, outputs_showing: bool) -> Option<String> {
    install_error(live, outputs_showing).map(|e| e.to_string())
}

fn install_error(live: &LiveHub, outputs_showing: bool) -> Option<AppError> {
    if live.any_on_air() {
        Some(AppError::OnAir)
    } else if outputs_showing {
        Some(AppError::OutputsOn)
    } else {
        None
    }
}

fn check_failed(e: impl std::fmt::Display) -> AppError {
    tracing::debug!("update check failed: {e}");
    AppError::UpdateCheck
}

fn download_failed(e: impl std::fmt::Display) -> AppError {
    tracing::warn!("update download or install failed: {e}");
    crate::core::telemetry::error(crate::core::telemetry::ErrorKind::Update);
    AppError::UpdateDownload
}

/// The feed this build checks (debug builds: `KINETRA_UPDATE_FEED` when set).
fn feed() -> String {
    #[cfg(debug_assertions)]
    if let Some(f) = crate::core::update_offer::update_test_feed() {
        return f;
    }
    feed_url(build_info().0).to_string()
}

async fn check(app: &AppHandle) -> AppResult<Option<Update>> {
    let url = Url::parse(&feed()).map_err(check_failed)?;
    let handle = app.clone();
    let updater = app
        .updater_builder()
        // Windows exits with std::process::exit right after this (no Exit event): flush and stop
        // everything first, then what the plugin's default hook does.
        .on_before_exit(move || {
            crate::shutdown_services(&handle);
            handle.cleanup_before_exit();
        })
        .endpoints(vec![url])
        .map_err(check_failed)?
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(check_failed)?;
    // The request timeout covers the body too; this bounds anything else (DNS, TLS setup).
    match tokio::time::timeout(CHECK_TIMEOUT + Duration::from_secs(1), updater.check()).await {
        Ok(r) => r.map_err(check_failed),
        Err(_) => Err(check_failed("timed out")),
    }
}

fn text(v: Option<&str>) -> Option<String> {
    v.map(str::trim).filter(|t| !t.is_empty()).map(String::from)
}

/// The notes of every version newer than `current`, newest first: the latest (always first),
/// then the feed's `history` entries newer than `current` and older than the latest (anything
/// malformed skipped), at most `RELEASES_MAX`.
fn releases_from(
    latest: ReleaseNotes,
    history: Option<&serde_json::Value>,
    current: &str,
) -> Vec<ReleaseNotes> {
    let mut out = vec![latest];
    let mut older: Vec<ReleaseNotes> = history
        .and_then(|h| h.as_array())
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let v = text(e.get("version")?.as_str())?;
            Some(ReleaseNotes {
                notes: text(e.get("notes").and_then(|n| n.as_str())),
                date: text(e.get("pub_date").and_then(|n| n.as_str())),
                version: v,
            })
        })
        .filter(|r| {
            version::newer(&r.version, current) && version::newer(&out[0].version, &r.version)
        })
        .collect();
    older.sort_by(|a, b| {
        version::compare(&b.version, &a.version).unwrap_or(std::cmp::Ordering::Equal)
    });
    older.dedup_by(|a, b| a.version == b.version);
    out.extend(older);
    out.truncate(RELEASES_MAX);
    out
}

/// The dialog's versions for a found update.
fn releases_of(u: &Update, date: Option<String>) -> Vec<ReleaseNotes> {
    let latest = ReleaseNotes {
        version: u.version.clone(),
        notes: text(u.body.as_deref()),
        date,
    };
    releases_from(latest, u.raw_json.get("history"), &u.current_version)
}

/// What the UI is told about a check's result.
fn check_result(found: Option<&Update>, state: &AppState) -> UpdateCheck {
    match found {
        Some(u) => {
            let date = u.date.and_then(|d| {
                d.format(&time::format_description::well_known::Rfc3339)
                    .ok()
            });
            UpdateCheck {
                available: true,
                version: Some(u.version.clone()),
                notes: text(u.body.as_deref()),
                releases: releases_of(u, date.clone()),
                date,
                blocked: install_blocked(state.live(), state.any_output_showing()),
                current_version: Some(u.current_version.clone()),
            }
        }
        None => UpdateCheck {
            available: false,
            version: None,
            notes: None,
            date: None,
            blocked: None,
            current_version: None,
            releases: vec![],
        },
    }
}

/// A feed document (`{version, notes, pub_date, history}`) as the check would read it, for a
/// build running `current`: `None` when it isn't newer (or isn't a feed).
fn check_from_feed(doc: &serde_json::Value, current: &str) -> Option<UpdateCheck> {
    let v = text(doc.get("version")?.as_str())?;
    let v = v.trim_start_matches('v').to_string();
    if !version::newer(&v, current) {
        return None;
    }
    let latest = ReleaseNotes {
        version: v.clone(),
        notes: text(doc.get("notes").and_then(|n| n.as_str())),
        date: text(doc.get("pub_date").and_then(|n| n.as_str())),
    };
    Some(UpdateCheck {
        available: true,
        version: Some(v),
        notes: latest.notes.clone(),
        date: latest.date.clone(),
        blocked: None,
        current_version: Some(current.to_string()),
        releases: releases_from(latest, doc.get("history"), current),
    })
}

/// Debug builds: the fake release file (`KINETRA_UPDATE_FAKE`).
#[cfg(debug_assertions)]
fn fake_feed() -> Option<std::path::PathBuf> {
    crate::core::update_offer::update_test_fake()
}
#[cfg(not(debug_assertions))]
fn fake_feed() -> Option<std::path::PathBuf> {
    None
}

/// Debug builds: checks the fake release file every 15 s and offers what it holds (ONE task).
fn start_fake_check(app: AppHandle, file: std::path::PathBuf) {
    tracing::info!("update checks read a fake release: {}", file.display());
    let current = app.package_info().version.to_string();
    tauri::async_runtime::spawn(async move {
        let mut wait = Duration::from_secs(5);
        loop {
            tokio::time::sleep(wait).await;
            wait = Duration::from_secs(15);
            let Some(state) = app.try_state::<AppState>() else {
                continue;
            };
            let doc = std::fs::read(&file)
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
            if let Some(c) = doc.and_then(|d| check_from_feed(&d, &current)) {
                state.update_offer(c);
            }
        }
    });
}

/// Whether this build checks by itself: release builds; debug builds only with
/// `KINETRA_UPDATE_CHECK=1` (a dev build would otherwise offer every published version).
fn auto_check_allowed() -> bool {
    !cfg!(debug_assertions) || std::env::var("KINETRA_UPDATE_CHECK").is_ok_and(|v| v == "1")
}

/// `base` moved by up to `spread` either way; `j` in 0..=1 (0.5 = `base`, clamped).
fn jittered(base: Duration, spread: Duration, j: f64) -> Duration {
    let j = if j.is_finite() {
        j.clamp(0.0, 1.0)
    } else {
        0.5
    };
    (base + spread.mul_f64(2.0 * j)).saturating_sub(spread)
}

/// A value in 0..=1 from the OS RNG (0.5 if it fails).
fn jitter() -> f64 {
    let mut b = [0u8; 4];
    match getrandom::fill(&mut b) {
        Ok(()) => f64::from(u32::from_le_bytes(b)) / f64::from(u32::MAX),
        Err(_) => 0.5,
    }
}

/// Starts the automatic check: ONE sleeping tokio task for the app's lifetime (1–2 minutes after
/// start, then every 25–35 minutes; a failure stays silent). Each round reads
/// `prefs.updates.autoCheck`, so switching it off skips the next check.
pub fn start_auto_check(app: AppHandle) {
    if let Some(file) = fake_feed() {
        return start_fake_check(app, file);
    }
    if !auto_check_allowed() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut wait = jittered(AUTO_FIRST, AUTO_FIRST_SPREAD, jitter());
        loop {
            tokio::time::sleep(wait).await;
            wait = jittered(AUTO_EVERY, AUTO_EVERY_SPREAD, jitter());
            let Some(state) = app.try_state::<AppState>() else {
                continue;
            };
            if !state.prefs().updates.auto_check {
                continue;
            }
            // A failure is logged at debug by `check_failed`, never shown; the next round tries
            // again.
            if let Ok(found) = check(&app).await {
                let result = check_result(found.as_ref(), &state);
                tracing::info!(
                    "automatic update check: {}",
                    result.version.as_deref().unwrap_or("up to date")
                );
                if found.is_some() {
                    // Install and restart uses it, from the dialog or Preferences.
                    if let Some(p) = app.try_state::<PendingUpdate>() {
                        p.set(found);
                    }
                    state.update_offer(result);
                }
            }
        }
    });
}

/// The update to show in the dialog now (found by the automatic check, nothing on air, no
/// transition, newer than the version the user stays on), for a window that mounts after
/// `update-available`.
#[tauri::command]
pub fn update_offer(state: State<'_, AppState>) -> Option<UpdateCheck> {
    state.update_offer_current()
}

/// "Stay on this version" for `version`: the dialog shows again only for a newer one.
#[tauri::command]
pub fn dismiss_update(state: State<'_, AppState>, version: String) {
    state.update_dismiss(&version);
}

/// The notes of the version running now, when it was installed from Kinetra (Preferences ›
/// About).
#[tauri::command]
pub fn installed_notes(app: AppHandle, state: State<'_, AppState>) -> Option<InstalledUpdate> {
    state.installed_notes(&app.package_info().version.to_string())
}

/// Checks this build's channel feed.
#[tauri::command]
pub async fn check_for_update(
    app: AppHandle,
    state: State<'_, AppState>,
    pending: State<'_, PendingUpdate>,
) -> AppResult<UpdateCheck> {
    let found = check(&app).await?;
    let result = check_result(found.as_ref(), &state);
    tracing::info!(
        "update check: {}",
        result.version.as_deref().unwrap_or("up to date")
    );
    pending.set(found);
    Ok(result)
}

/// Downloads and installs the update of the last check (checking again when there was none),
/// then restarts. Refused with `onAir` while anything is on air, before and after the download.
#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    state: State<'_, AppState>,
    pending: State<'_, PendingUpdate>,
) -> AppResult<()> {
    if let Some(e) = install_error(state.live(), state.any_output_showing()) {
        return Err(e);
    }
    if fake_feed().is_some() && pending.get().is_none() {
        return Err(AppError::Invalid(
            "This is a test release (KINETRA_UPDATE_FAKE). Nothing to install.".into(),
        ));
    }
    let update = match pending.get() {
        Some(u) => u,
        None => match check(&app).await? {
            Some(u) => u,
            None => return Err(AppError::Invalid("Kinetra is up to date.".into())),
        },
    };
    let mut update = update;
    update.timeout = Some(DOWNLOAD_TIMEOUT);

    let mut downloaded: u64 = 0;
    let mut last: Option<Instant> = None;
    let progress = |downloaded: u64, total: Option<u64>, phase: UpdatePhase| {
        let p = UpdateProgress {
            downloaded,
            total,
            phase,
        };
        if let Err(e) = app.emit(names::UPDATE_PROGRESS, p) {
            tracing::debug!("update-progress not sent: {e}");
        }
    };
    let bytes = update
        .download(
            |chunk, total| {
                downloaded += chunk as u64;
                if last.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY) {
                    last = Some(Instant::now());
                    progress(downloaded, total, UpdatePhase::Download);
                }
            },
            || {},
        )
        .await
        .map_err(download_failed)?;
    // Something may have gone on air during the download.
    if let Some(e) = install_error(state.live(), state.any_output_showing()) {
        return Err(e);
    }
    progress(
        bytes.len() as u64,
        Some(bytes.len() as u64),
        UpdatePhase::Install,
    );
    tracing::info!("installing update {}", update.version);
    // Its notes, for Preferences › About on the new version.
    state.update_installing(&update.version, update.body.as_deref());
    // Windows: the installer starts and the process exits right after the updater's
    // on_before_exit hook (lib.rs flushes everything there). macOS: restart below.
    let installed = tauri::async_runtime::spawn_blocking(move || update.install(bytes))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;
    installed.map_err(download_failed)?;
    // The Exit event (lib.rs) flushes and stops the services on the way out.
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feeds_follow_the_channel() {
        assert_eq!(feed_url(BuildChannel::Stable), STABLE_FEED);
        assert_eq!(feed_url(BuildChannel::Canary), CANARY_FEED);
        for f in [STABLE_FEED, CANARY_FEED] {
            assert!(Url::parse(f).unwrap().scheme() == "https");
        }
    }

    #[test]
    fn the_automatic_check_runs_every_25_to_35_minutes_after_1_to_2_at_start() {
        let min = |m: u64| Duration::from_secs(m * 60);
        let every = |j| jittered(AUTO_EVERY, AUTO_EVERY_SPREAD, j);
        assert_eq!(every(0.0), min(25));
        assert_eq!(every(0.5), min(30));
        assert_eq!(every(1.0), min(35));
        let first = |j| jittered(AUTO_FIRST, AUTO_FIRST_SPREAD, j);
        assert_eq!(first(0.0), min(1));
        assert_eq!(first(1.0), min(2));
        // Out of range or not a number: clamped, never below 25 minutes or above 35.
        assert_eq!(every(-3.0), min(25));
        assert_eq!(every(7.0), min(35));
        assert_eq!(every(f64::NAN), min(30));
        for _ in 0..100 {
            let w = every(jitter());
            assert!(w >= min(25) && w <= min(35), "{w:?}");
        }
    }

    fn entry(v: &str, notes: &str) -> serde_json::Value {
        serde_json::json!({"version": v, "notes": notes, "pub_date": "2026-12-01T10:00:00Z"})
    }

    #[test]
    fn every_newer_version_is_listed_newest_first_from_the_feed_history() {
        let feed = serde_json::json!({
            "version": "0.4.0",
            "notes": "Timelines.\nBetter previews.",
            "pub_date": "2026-12-08T10:00:00Z",
            "history": [
                entry("0.2.0", "Old"),
                entry("0.3.1", "Fix B"),
                entry("0.4.0", "Duplicate of the latest"),
                entry("0.3.0", "Polls"),
                entry("0.1.0", "Running already"),
                {"notes": "no version"},
                entry("0.3.0", "Twice"),
            ],
        });
        let c = check_from_feed(&feed, "0.2.0").unwrap();
        assert_eq!(c.version.as_deref(), Some("0.4.0"));
        assert_eq!(c.current_version.as_deref(), Some("0.2.0"));
        let vs: Vec<_> = c.releases.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(vs, ["0.4.0", "0.3.1", "0.3.0"]);
        assert_eq!(
            c.releases[0].notes.as_deref(),
            Some("Timelines.\nBetter previews.")
        );
        assert_eq!(c.releases[1].date.as_deref(), Some("2026-12-01T10:00:00Z"));
        // An old feed without history: the latest only.
        let old = serde_json::json!({"version": "0.4.0", "notes": "Only this"});
        assert_eq!(check_from_feed(&old, "0.2.0").unwrap().releases.len(), 1);
        // On the latest, or newer: nothing.
        assert_eq!(check_from_feed(&old, "0.4.0"), None);
        assert_eq!(check_from_feed(&old, "0.5.0"), None);
    }

    #[test]
    fn the_dialog_lists_at_most_twenty_versions() {
        let history: Vec<_> = (1..40).map(|i| entry(&format!("0.3.{i}"), "n")).collect();
        let feed = serde_json::json!({"version": "0.4.0", "history": history});
        let c = check_from_feed(&feed, "0.2.0").unwrap();
        assert_eq!(c.releases.len(), RELEASES_MAX);
        assert_eq!(c.releases[1].version, "0.3.39");
    }

    #[test]
    fn install_is_blocked_while_on_air() {
        let mut live = crate::core::live::LiveState::with_test_screen();
        let mut main = live.screens[0].clone();
        main.info.id = "main".into();
        live.screens.push(main);
        let layer = live.screens[1].layers[0].id.clone();
        let hub = LiveHub::new(live);
        assert_eq!(install_blocked(&hub, false), None);
        assert_eq!(
            install_blocked(&hub, true).as_deref(),
            Some("Turn off the outputs before installing.")
        );
        assert_eq!(
            serde_json::to_value(AppError::OutputsOn).unwrap()["code"],
            "onAir"
        );
        hub.show("main", &layer).unwrap();
        assert_eq!(
            install_blocked(&hub, true).as_deref(),
            Some("Take everything off air before installing.")
        );
        let err = serde_json::to_value(AppError::OnAir).unwrap();
        assert_eq!(err["code"], "onAir");
        let err = serde_json::to_value(AppError::UpdateCheck).unwrap();
        assert_eq!(err["code"], "updateCheck");
        assert_eq!(
            err["message"],
            "Couldn't check for updates. Try again later."
        );
        let err = serde_json::to_value(AppError::UpdateDownload).unwrap();
        assert_eq!(err["code"], "updateDownload");
        assert_eq!(
            err["message"],
            "Couldn't download the update. Try again later."
        );
    }
}
