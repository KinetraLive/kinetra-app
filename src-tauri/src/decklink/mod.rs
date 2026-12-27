//! Blackmagic Design DeckLink output: plays frames from `crate::frames` out of a DeckLink card's
//! SDI / HDMI connectors, through the user's installed Blackmagic Desktop Video (never bundled).
//! Nothing is loaded or running until a DeckLink output is on, or Preferences lists the devices.
//!
//! - [`Backend`] / [`Port`]: the few things Kinetra asks of a card. [`native::Native`] is the
//!   C++ shim over the DeckLink API (`decklink/shim`, built where the `kinetra_decklink` cfg is
//!   set: Windows, macOS, Linux); [`mock::MockBackend`] is a card in memory for tests.
//! - [`sender::DeckLinkSender`]: one thread per output, lending card frames to its source's
//!   direct [`Outlet`] so each picture is read back straight into a card frame (pre-roll, repeats
//!   by rescheduling, fields woven in place, buffer control, counters). Every platform.
//! - `host` (Windows): the [`crate::core::decklink::DeckLinkHost`] the core drives, one frame
//!   source + sender per planned output. macOS lists cards but has no frames yet.
//!
//! The Desktop Video SDK's Include files are under the Boost Software License; Kinetra's
//! permission to use the DeckLink API with AGPL code is in LICENSE-EXCEPTION.md.
//!
//! [`Outlet`]: crate::frames::Outlet

use std::sync::Arc;

use crate::core::decklink::{default_mode, DECKLINK_UNAVAILABLE, DOWNLOAD_URL};
use crate::core::frame_out::Rows;
use crate::core::model::{
    DeckLinkDevice, DeckLinkInfo, DeckLinkKeying, DeckLinkMode, DeckLinkReference,
};

#[cfg(kinetra_decklink)]
pub mod ffi;
#[cfg(windows)]
pub mod host;
pub mod mock;
#[cfg(kinetra_decklink)]
pub mod native;
pub mod sender;

pub use sender::{DeckLinkSender, SenderConfig, SenderStats, PREROLL};

/// What went wrong with a card. `Display` is what the operator reads.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BackendError {
    #[error("Blackmagic Desktop Video is not installed")]
    Missing,
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Unsupported(String),
    #[error("{0}")]
    Failed(String),
    /// Every card frame is held or queued (nothing to lend this round).
    #[error("no free frame")]
    Busy,
}

/// How to open an output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortConfig {
    pub mode: DeckLinkMode,
    pub keying: DeckLinkKeying,
    pub key_level: u8,
    /// Card frames to allocate at most (made on first use).
    pub frames_max: u32,
}

/// What an open output plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortInfo {
    pub width: u32,
    pub height: u32,
    /// Interlaced: the upper field is shown first (1080i: yes).
    pub upper_first: bool,
}

/// A card frame the sender holds: `data` is its BGRA memory (`row_bytes` per row, `len` in all),
/// valid until the port closes. `handle` names it to the port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardFrame {
    pub handle: usize,
    pub data: *mut u8,
    pub len: usize,
    pub row_bytes: usize,
}

/// What the card did with a scheduled frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Completion {
    Completed,
    Late,
    Dropped,
    /// Flushed when playback stopped (not counted).
    Flushed,
}

/// Called on the card's thread for each completed frame. Must not block.
pub type OnCompleted = Arc<dyn Fn(Completion) + Send + Sync>;
/// Called on any thread; must not block.
pub type OnChanged = Arc<dyn Fn() + Send + Sync>;

/// One open output. Used only on the thread that opened it; dropping it stops playback, turns the
/// keyer and the output off, and no completion arrives after that.
pub trait Port {
    fn info(&self) -> PortInfo;
    /// A free card frame (made on first use, at most `PortConfig::frames_max`), held by the caller
    /// until [`Port::release`]. [`BackendError::Busy`] when every frame is held or queued.
    fn acquire(&mut self) -> Result<CardFrame, BackendError>;
    /// Schedules `frame` right after the previous one. The same frame may be scheduled again
    /// (a repeat: no copy); it is free again once released and every scheduling of it played.
    fn schedule(&mut self, frame: &CardFrame) -> Result<(), BackendError>;
    /// The caller is done with `frame` (it stays queued where it was scheduled).
    fn release(&mut self, frame: &CardFrame);
    /// After an underrun: the next frame goes `ahead` frames past what the card plays now.
    fn resync(&mut self, ahead: u32) -> Result<(), BackendError>;
    /// Starts playback (after the pre-roll).
    fn start(&mut self) -> Result<(), BackendError>;
    /// Frames queued on the card.
    fn buffered(&self) -> Result<u32, BackendError>;
    fn reference(&self) -> DeckLinkReference;
}

/// Device notifications while it lives.
pub trait Watch: Send {}

/// The DeckLink API (or a card in memory).
pub trait Backend: Send + Sync {
    /// The installed DeckLink API's version ("12.4.1"); [`BackendError::Missing`] without it.
    fn api_version(&self) -> Result<String, BackendError>;
    /// Devices that can play out, with the modes they play (fill only / keyed).
    fn devices(&self) -> Result<Vec<DeckLinkDevice>, BackendError>;
    /// Opens `device` (`DeckLinkDevice.id`).
    fn open(
        &self,
        device: &str,
        config: &PortConfig,
        completed: OnCompleted,
    ) -> Result<Box<dyn Port>, BackendError>;
    /// Calls `changed` when a device arrives or leaves (also once per device at the start).
    fn watch(&self, changed: OnChanged) -> Result<Box<dyn Watch>, BackendError>;
}

/// A backend for builds without the shim: Desktop Video is "not installed".
pub struct Absent;

impl Backend for Absent {
    fn api_version(&self) -> Result<String, BackendError> {
        Err(BackendError::Missing)
    }
    fn devices(&self) -> Result<Vec<DeckLinkDevice>, BackendError> {
        Err(BackendError::Missing)
    }
    fn open(&self, _: &str, _: &PortConfig, _: OnCompleted) -> Result<Box<dyn Port>, BackendError> {
        Err(BackendError::Missing)
    }
    fn watch(&self, _: OnChanged) -> Result<Box<dyn Watch>, BackendError> {
        Err(BackendError::Missing)
    }
}

/// This computer's DeckLink API (the shim where it's built).
pub fn system() -> Arc<dyn Backend> {
    #[cfg(kinetra_decklink)]
    {
        Arc::new(native::Native)
    }
    #[cfg(not(kinetra_decklink))]
    {
        Arc::new(Absent)
    }
}

/// DeckLink outputs can run on this computer (a frame source exists: Windows for now).
pub const AVAILABLE: bool = cfg!(windows);

/// What Preferences shows (`decklink_info`): whether outputs can run here, Desktop Video, the
/// devices and a new output's mode for `region`. Not `offered` (stable builds,
/// `core::decklink::OFFERED`): Desktop Video isn't loaded at all.
pub fn info(backend: &dyn Backend, region: Option<&str>, offered: bool) -> DeckLinkInfo {
    if !offered {
        return DeckLinkInfo {
            offered: false,
            available: false,
            installed: false,
            api_version: None,
            devices: Vec::new(),
            download_url: DOWNLOAD_URL.to_string(),
            default_mode: default_mode(region),
            message: None,
        };
    }
    let (installed, api_version, devices, message) = match backend.api_version() {
        Ok(v) => match backend.devices() {
            Ok(d) => (true, Some(v), d, None),
            Err(e) => {
                tracing::warn!("DeckLink: listing devices failed: {e}");
                (true, Some(v), Vec::new(), Some(e.to_string()))
            }
        },
        Err(BackendError::Missing) => (false, None, Vec::new(), None),
        Err(e) => {
            tracing::warn!("DeckLink: the API didn't answer: {e}");
            (false, None, Vec::new(), Some(e.to_string()))
        }
    };
    DeckLinkInfo {
        offered: true,
        available: AVAILABLE,
        installed,
        api_version,
        devices,
        download_url: DOWNLOAD_URL.to_string(),
        default_mode: default_mode(region),
        message: if AVAILABLE {
            message
        } else {
            Some(DECKLINK_UNAVAILABLE.to_string())
        },
    }
}

/// The rows of a card frame each capture fills: all of them, or for interlaced modes one field
/// per capture (the field shown first from the earlier capture).
pub fn field_rows(interlaced: bool, upper_first: bool) -> (Rows, Rows) {
    match (interlaced, upper_first) {
        (false, _) => (Rows::ALL, Rows::ALL),
        (true, true) => (Rows::field(0), Rows::field(1)),
        (true, false) => (Rows::field(1), Rows::field(0)),
    }
}

#[cfg(test)]
mod tests;
