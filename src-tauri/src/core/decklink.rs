//! DeckLink outputs, the pure part: the video modes (size, rate, Blackmagic's display mode code,
//! fields), what a DeckLink output plays ([`plan_decklink`]) and the host the app implements
//! ([`DeckLinkHost`], `src/decklink/`). Nothing here touches a card or a library, so it runs and is
//! tested on every platform.
//!
//! A DeckLink output is one capture of the screen at the video mode's size (letterboxed when the
//! screen's shape differs), converted to 8-bit BGRA and played out by the card. Interlaced modes
//! are rendered at the field rate and woven (two captures per card frame). Fill only composites
//! the graphics on black (premultiplied); with a keyer the fill's alpha is straight unless the
//! output asks for premultiplied (`DeckLinkOutputSettings.premultiplied`).

use std::collections::HashMap;

use super::frame_out::{AlphaMode, FrameRate};
use super::model::{
    DeckLinkKeying, DeckLinkLive, DeckLinkMode, OutputConfig, OutputKind, OutputState, OutputStatus,
};
use super::outputs::{enc, PlanProject, ServerState};

/// Where to get Blackmagic Desktop Video (the drivers and the DeckLink API).
pub const DOWNLOAD_URL: &str =
    "https://www.blackmagicdesign.com/support/family/capture-and-playback";
/// The host's failure for "Desktop Video isn't installed" (status `deckLinkMissing`).
pub const DECKLINK_MISSING: &str = "deckLinkMissing";
/// The status message where DeckLink outputs can't run (no frame capture here: a Mac without
/// Apple silicon or macOS 14; `decklink::availability` says which in Preferences).
pub const DECKLINK_UNAVAILABLE: &str =
    "DeckLink output on a Mac needs Apple silicon and macOS 14 or later";
/// The status message of an output without a device.
pub const NO_DEVICE: &str = "Choose a DeckLink device";
/// A saved DeckLink output in a stable build (settings imported from a canary build).
pub const DECKLINK_CANARY_ONLY: &str = "DeckLink output is only in canary builds for now";

/// DeckLink output is experimental: offered and played only in canary builds (owner,
/// 2026-12-18). Stable builds plan none, don't load Desktop Video and don't show it in
/// Preferences.
pub const OFFERED: bool = super::model::CANARY_BUILD;

/// Frames the sender queues on the card before playback starts: a picture leaves the card this
/// many frames after Kinetra makes it (the as-run stream's `delay_us`, measured).
pub const PREROLL_FRAMES: u32 = 4;

impl DeckLinkMode {
    /// Every mode Kinetra offers, in the order the UI lists them.
    pub const ALL: [Self; 18] = [
        Self::Hd1080i50,
        Self::Hd1080i5994,
        Self::Hd1080i60,
        Self::Hd1080p25,
        Self::Hd1080p2997,
        Self::Hd1080p30,
        Self::Hd1080p50,
        Self::Hd1080p5994,
        Self::Hd1080p60,
        Self::Hd720p50,
        Self::Hd720p5994,
        Self::Hd720p60,
        Self::Uhd2160p25,
        Self::Uhd2160p2997,
        Self::Uhd2160p30,
        Self::Uhd2160p50,
        Self::Uhd2160p5994,
        Self::Uhd2160p60,
    ];

    /// `"1080i50"`, `"2160p59.94"`: how the UI and logs write it (the serde name).
    pub fn label(self) -> &'static str {
        match self {
            Self::Hd1080i50 => "1080i50",
            Self::Hd1080i5994 => "1080i59.94",
            Self::Hd1080i60 => "1080i60",
            Self::Hd1080p25 => "1080p25",
            Self::Hd1080p2997 => "1080p29.97",
            Self::Hd1080p30 => "1080p30",
            Self::Hd1080p50 => "1080p50",
            Self::Hd1080p5994 => "1080p59.94",
            Self::Hd1080p60 => "1080p60",
            Self::Hd720p50 => "720p50",
            Self::Hd720p5994 => "720p59.94",
            Self::Hd720p60 => "720p60",
            Self::Uhd2160p25 => "2160p25",
            Self::Uhd2160p2997 => "2160p29.97",
            Self::Uhd2160p30 => "2160p30",
            Self::Uhd2160p50 => "2160p50",
            Self::Uhd2160p5994 => "2160p59.94",
            Self::Uhd2160p60 => "2160p60",
        }
    }

    /// Blackmagic's four-character display mode code (`BMDDisplayMode`, DeckLinkAPIModes.h).
    pub fn code(self) -> u32 {
        let c: &[u8; 4] = match self {
            Self::Hd1080i50 => b"Hi50",
            Self::Hd1080i5994 => b"Hi59",
            Self::Hd1080i60 => b"Hi60",
            Self::Hd1080p25 => b"Hp25",
            Self::Hd1080p2997 => b"Hp29",
            Self::Hd1080p30 => b"Hp30",
            Self::Hd1080p50 => b"Hp50",
            Self::Hd1080p5994 => b"Hp59",
            Self::Hd1080p60 => b"Hp60",
            Self::Hd720p50 => b"hp50",
            Self::Hd720p5994 => b"hp59",
            Self::Hd720p60 => b"hp60",
            Self::Uhd2160p25 => b"4k25",
            Self::Uhd2160p2997 => b"4k29",
            Self::Uhd2160p30 => b"4k30",
            Self::Uhd2160p50 => b"4k50",
            Self::Uhd2160p5994 => b"4k59",
            Self::Uhd2160p60 => b"4k60",
        };
        u32::from_be_bytes(*c)
    }

    /// The mode with this display mode code.
    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.code() == code)
    }

    /// The picture size in pixels.
    pub fn size(self) -> (u32, u32) {
        match self {
            Self::Hd720p50 | Self::Hd720p5994 | Self::Hd720p60 => (1280, 720),
            Self::Uhd2160p25
            | Self::Uhd2160p2997
            | Self::Uhd2160p30
            | Self::Uhd2160p50
            | Self::Uhd2160p5994
            | Self::Uhd2160p60 => (3840, 2160),
            _ => (1920, 1080),
        }
    }

    /// Two fields per frame (1080i).
    pub fn interlaced(self) -> bool {
        matches!(self, Self::Hd1080i50 | Self::Hd1080i5994 | Self::Hd1080i60)
    }

    /// Frames the card plays per second (for 1080i50: 25).
    pub fn frame_rate(self) -> FrameRate {
        match self {
            Self::Hd1080i50 | Self::Hd1080p25 | Self::Uhd2160p25 => FrameRate::R25,
            Self::Hd1080i5994 | Self::Hd1080p2997 | Self::Uhd2160p2997 => FrameRate::R29_97,
            Self::Hd1080i60 | Self::Hd1080p30 | Self::Uhd2160p30 => FrameRate::R30,
            Self::Hd1080p50 | Self::Hd720p50 | Self::Uhd2160p50 => FrameRate::R50,
            Self::Hd1080p5994 | Self::Hd720p5994 | Self::Uhd2160p5994 => FrameRate::R59_94,
            Self::Hd1080p60 | Self::Hd720p60 | Self::Uhd2160p60 => FrameRate::R60,
        }
    }

    /// The rate Kinetra captures the page at: the field rate for interlaced modes (two captures
    /// woven into each card frame), else the frame rate.
    pub fn capture_rate(self) -> FrameRate {
        match self {
            Self::Hd1080i50 => FrameRate::R50,
            Self::Hd1080i5994 => FrameRate::R59_94,
            Self::Hd1080i60 => FrameRate::R60,
            m => m.frame_rate(),
        }
    }

    /// Captures per card frame (2 for interlaced modes).
    pub fn captures_per_frame(self) -> u32 {
        if self.interlaced() {
            2
        } else {
            1
        }
    }
}

/// DeckLink memory budget (owner, 2026-12-17; separate from NDI's 250 / +100 MB): private
/// memory of Kinetra plus the capture's WebView2 processes, in MB, while the outputs play.
/// `examples/decklink_probe.rs` measures against it (`--check` fails when over).
pub mod budget {
    /// The first output in a 720p or 1080 (p or i) mode.
    pub const FIRST_HD_MB: f64 = 350.0;
    /// Each further 720p or 1080 output.
    pub const FURTHER_HD_MB: f64 = 150.0;
    /// One 2160p output.
    pub const FIRST_UHD_MB: f64 = 750.0;
    /// A second 2160p output (owner, 2026-12-17; measured +467 MB).
    pub const SECOND_UHD_MB: f64 = 500.0;
}

/// The memory budget for `outputs` outputs all in `mode` (MB); `None` where no limit is set
/// yet (no outputs, or a third 2160p output).
pub fn memory_budget_mb(mode: DeckLinkMode, outputs: usize) -> Option<f64> {
    match (mode.size().1 > 1080, outputs) {
        (_, 0) => None,
        (true, 1) => Some(budget::FIRST_UHD_MB),
        (true, 2) => Some(budget::FIRST_UHD_MB + budget::SECOND_UHD_MB),
        (true, _) => None,
        (false, n) => Some(budget::FIRST_HD_MB + budget::FURTHER_HD_MB * (n - 1) as f64),
    }
}

/// A new output's mode for the region (ISO country code): 1080i50 in 50 Hz countries (Europe and
/// most of the world outside the Americas and Japan's east), else 1080i59.94. Same split as NDI's
/// default rate.
pub fn default_mode(region: Option<&str>) -> DeckLinkMode {
    match super::outputs::default_ndi_rate(region) {
        super::model::NdiRate::R50 => DeckLinkMode::Hd1080i50,
        _ => DeckLinkMode::Hd1080i5994,
    }
}

/// A DeckLink output that should be playing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckLinkPlan {
    pub id: String,
    pub name: String,
    /// `DeckLinkDevice.id`.
    pub device: String,
    /// The device's name as remembered (for "not connected").
    pub device_name: String,
    /// The capture page: the screen letterboxed into the mode's size, transparent around it.
    pub url: String,
    pub mode: DeckLinkMode,
    pub keying: DeckLinkKeying,
    pub key_level: u8,
    /// Fill only: premultiplied (= composited on black); with a keyer: the output's setting.
    pub alpha: AlphaMode,
}

impl DeckLinkPlan {
    pub fn width(&self) -> u32 {
        self.mode.size().0
    }

    pub fn height(&self) -> u32 {
        self.mode.size().1
    }
}

/// Runs the DeckLink outputs (Windows: `src/decklink/host.rs`). Called on the blocking pool, one
/// call at a time.
pub trait DeckLinkHost: Send + Sync {
    /// Makes the running outputs exactly `plans` (a changed plan restarts that output). Returns
    /// the outputs that failed, with the error ([`DECKLINK_MISSING`] when Desktop Video isn't
    /// installed).
    fn apply(&self, plans: &[DeckLinkPlan]) -> HashMap<String, String>;
    /// What each running output's card does. Never waits for `apply`.
    fn live(&self) -> HashMap<String, DeckLinkLive>;
    /// Stops every output now (exit).
    fn close_all(&self);
}

/// The DeckLink outputs to play and every DeckLink output's status (index into `configs`).
/// `offered` = [`OFFERED`] (a parameter so tests cover both channels): when false nothing plays
/// and enabled outputs say why.
pub fn plan_decklink(
    configs: &[OutputConfig],
    project: Option<PlanProject<'_>>,
    offered: bool,
) -> (Vec<DeckLinkPlan>, Vec<(usize, OutputStatus)>) {
    let mut plans = Vec::new();
    let mut statuses = Vec::new();
    for (i, c) in configs.iter().enumerate() {
        if c.kind != OutputKind::DeckLink {
            continue;
        }
        let mut st = OutputStatus {
            id: c.id.clone(),
            state: OutputState::Off,
            display_id: None,
            frame_locked: None,
            pattern: None,
            message: None,
            ndi: None,
            // Always `Some` for DeckLink outputs: that is how `status_on_air` tells them apart.
            decklink: Some(DeckLinkLive::default()),
        };
        if c.enabled && !offered {
            st.state = OutputState::Failed;
            st.message = Some(DECKLINK_CANARY_ONLY.into());
        } else if c.enabled {
            let settings = c.decklink.clone().unwrap_or_default();
            match (project, settings.device.as_deref()) {
                (None, _) => st.state = OutputState::NoProject,
                (Some(_), None) => {
                    st.state = OutputState::Failed;
                    st.message = Some(NO_DEVICE.into());
                }
                (Some(p), Some(device)) => {
                    let screen = c
                        .screen_id
                        .as_deref()
                        .and_then(|s| p.screens.get(s).map(|wh| (s, *wh)));
                    match (p.server, screen) {
                        (_, None) => st.state = OutputState::ScreenMissing,
                        (ServerState::Failed { message }, _) => {
                            st.state = OutputState::Failed;
                            st.message = Some(message.clone());
                        }
                        // Starting: plays once the server listens, a moment later.
                        (ServerState::Starting | ServerState::Stopped, Some(_)) => {
                            st.state = OutputState::Showing;
                        }
                        (ServerState::Running { port }, Some((sid, (w, h)))) => {
                            let (mw, mh) = settings.mode.size();
                            plans.push(DeckLinkPlan {
                                id: c.id.clone(),
                                name: c.name.clone(),
                                device: device.to_string(),
                                device_name: settings.device_name.clone().unwrap_or_default(),
                                url: format!(
                                    "http://127.0.0.1:{port}/screen/{}?output={}&bg=none&audio=0&cap=1",
                                    enc(sid),
                                    enc(&c.id)
                                ),
                                mode: settings.mode,
                                keying: settings.keying,
                                key_level: settings.key_level,
                                alpha: alpha_for(settings.keying, settings.premultiplied),
                            });
                            st.state = OutputState::Showing;
                            st.decklink = Some(DeckLinkLive {
                                letterboxed: u64::from(w) * u64::from(mh)
                                    != u64::from(h) * u64::from(mw),
                                ..DeckLinkLive::default()
                            });
                        }
                    }
                }
            }
        }
        statuses.push((i, st));
    }
    (plans, statuses)
}

/// At app start: DeckLink outputs without Auto-start come up stopped (a card's output may feed a
/// switcher that is on air; it starts only when the operator says so). In memory: the next
/// prefs write stores it.
pub fn stop_unless_auto_start(outputs: &mut [OutputConfig]) {
    for c in outputs
        .iter_mut()
        .filter(|c| c.kind == OutputKind::DeckLink)
    {
        if !c.decklink.as_ref().is_some_and(|d| d.auto_start) {
            c.enabled = false;
        }
    }
}

/// The fill's alpha: fill only is composited on black (premultiplied is exactly that); a keyer
/// gets what the output asks for.
pub fn alpha_for(keying: DeckLinkKeying, premultiplied: bool) -> AlphaMode {
    match keying {
        DeckLinkKeying::None => AlphaMode::Premultiplied,
        _ if premultiplied => AlphaMode::Premultiplied,
        _ => AlphaMode::Straight,
    }
}

#[cfg(test)]
mod tests;
