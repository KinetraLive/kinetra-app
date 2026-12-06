//! Update checks with `tauri-plugin-updater`: by hand (Help › Check for updates, Preferences ›
//! About) and automatically (`start_auto_check`: about a minute after start, then every 12 hours,
//! while `prefs.updates.autoCheck` is on; release builds, or debug builds with
//! `KINETRA_UPDATE_CHECK=1`). An update found automatically is offered to the main window's popup
//! by `core::update_offer` (never while on air; a closed version never again); installing saves
//! its notes for What's new on the new version's first start. Never blocking the
//! UI. The feed follows the build channel; the public key is in tauri.conf.json
//! (`plugins.updater.pubkey`).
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
use crate::core::model::{BuildChannel, InstalledUpdate, UpdateCheck, UpdatePhase, UpdateProgress};
use crate::core::state::AppState;
use crate::error::{AppError, AppResult};

const STABLE_FEED: &str = "https://download.kinetra.live/updates/latest.json";
const CANARY_FEED: &str = "https://download.kinetra.live/updates/latest-canary.json";
/// The whole check (request + body).
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// The installer download.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
/// `update-progress` at most every 100 ms (≤ 10/s).
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
/// The automatic check: the first after start (never during startup), then every 12 hours; an
/// hour after a failed one.
const AUTO_FIRST: Duration = Duration::from_secs(60);
const AUTO_EVERY: Duration = Duration::from_secs(12 * 60 * 60);
const AUTO_RETRY: Duration = Duration::from_secs(60 * 60);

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

/// What the UI is told about a check's result.
fn check_result(found: Option<&Update>, state: &AppState) -> UpdateCheck {
    match found {
        Some(u) => UpdateCheck {
            available: true,
            version: Some(u.version.clone()),
            notes: u.body.clone().filter(|b| !b.trim().is_empty()),
            date: u.date.and_then(|d| {
                d.format(&time::format_description::well_known::Rfc3339)
                    .ok()
            }),
            blocked: install_blocked(state.live(), state.any_output_showing()),
        },
        None => UpdateCheck {
            available: false,
            version: None,
            notes: None,
            date: None,
            blocked: None,
        },
    }
}

/// Whether this build checks by itself: release builds; debug builds only with
/// `KINETRA_UPDATE_CHECK=1` (a dev build would otherwise offer every published version).
fn auto_check_allowed() -> bool {
    !cfg!(debug_assertions) || std::env::var("KINETRA_UPDATE_CHECK").is_ok_and(|v| v == "1")
}

/// Starts the automatic check: ONE sleeping tokio task for the app's lifetime (a minute after
/// start, then every 12 hours; an hour after a failure, which stays silent). Each round reads
/// `prefs.updates.autoCheck`, so switching it off skips the next check.
pub fn start_auto_check(app: AppHandle) {
    if !auto_check_allowed() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut wait = AUTO_FIRST;
        loop {
            tokio::time::sleep(wait).await;
            wait = AUTO_EVERY;
            let Some(state) = app.try_state::<AppState>() else {
                continue;
            };
            if !state.prefs().updates.auto_check {
                continue;
            }
            match check(&app).await {
                Ok(found) => {
                    let result = check_result(found.as_ref(), &state);
                    tracing::info!(
                        "automatic update check: {}",
                        result.version.as_deref().unwrap_or("up to date")
                    );
                    if found.is_some() {
                        // Install and restart uses it, from the popup or Preferences.
                        if let Some(p) = app.try_state::<PendingUpdate>() {
                            p.set(found);
                        }
                        state.update_offer(result);
                    }
                }
                // Logged at debug by `check_failed`; never shown.
                Err(_) => wait = AUTO_RETRY,
            }
        }
    });
}

/// The update to show in the popup now (found by the automatic check, nothing on air, not
/// closed), for a window that mounts after `update-available`.
#[tauri::command]
pub fn update_offer(state: State<'_, AppState>) -> Option<UpdateCheck> {
    state.update_offer_current()
}

/// The popup of `version` was closed: it never shows again on this computer (a newer one does).
#[tauri::command]
pub fn dismiss_update(state: State<'_, AppState>, version: String) {
    state.update_dismiss(&version);
}

/// What's new to show now: the notes of the update installed from Kinetra, on its first start,
/// nothing on air (a window that mounts after `whats-new`).
#[tauri::command]
pub fn whats_new(state: State<'_, AppState>) -> Option<InstalledUpdate> {
    state.whats_new_current()
}

/// What's new was dismissed: it doesn't show again until the next installed update.
#[tauri::command]
pub fn dismiss_whats_new(state: State<'_, AppState>) {
    state.whats_new_dismiss();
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
    // Its notes, for What's new on the new version's first start.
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
