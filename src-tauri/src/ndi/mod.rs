//! NDI® output: sends frames from `crate::frames` as NDI sources, through the user's installed
//! NDI Runtime (never bundled). Nothing is loaded or running until an NDI output is on.
//! Plan and licensing: kinetra-private `docs/NDI_OUTPUT_PLAN.md`.
//!
//! NDI® is a registered trademark of Vizrt NDI AB.

pub mod ffi;
#[cfg(any(windows, target_os = "macos"))]
pub mod host;
#[cfg(target_os = "macos")]
pub mod mac_probe;
pub mod recv;
pub mod runtime;
pub mod sender;

pub use runtime::Runtime;
pub use sender::{NdiSender, SendMode, SenderStats};

/// The system's region as an ISO country code ("NO"), from Windows' region setting (Settings ›
/// Time & language › Region; `HKCU\Control Panel\International\Geo` `Name`).
#[cfg(windows)]
pub fn system_region() -> Option<String> {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut buf = [0u16; 16];
    let mut len = std::mem::size_of_val(&buf) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\International\\Geo"),
            w!("Name"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    if r.is_err() {
        return None;
    }
    let n = (len as usize / 2).saturating_sub(1).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..n]);
    let s = s.trim_end_matches('\0').trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// The system's region as an ISO country code ("NO"), from macOS' region setting (System
/// Settings › General › Language & Region). `countryCode` rather than `regionCode` (macOS 14+):
/// Kinetra runs on macOS 11.
#[cfg(target_os = "macos")]
pub fn system_region() -> Option<String> {
    #[allow(deprecated)]
    let code = objc2_foundation::NSLocale::currentLocale().countryCode()?;
    let s = code.to_string();
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn system_region() -> Option<String> {
    None
}

/// The Mac note in Preferences › Outputs (Beta: Kinetra isn't signed yet, so macOS forgets the
/// permission with each update).
pub const MAC_NOTE: &str = "On a Mac, NDI® outputs need Screen Recording permission for Kinetra. macOS asks again after each Kinetra update.";
pub const MAC_NEEDS_APPLE_SILICON: &str = "NDI® output on a Mac needs Apple silicon.";
pub const MAC_NEEDS_14: &str = "NDI® output on a Mac needs macOS 14 or later.";

/// The system, for [`availability`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Windows,
    Mac { apple_silicon: bool, macos_14: bool },
    Other,
}

/// Whether NDI outputs can run, and the note Preferences shows (pure, so tests cover every
/// platform): Windows always; a Mac in Canary builds only (Beta), on Apple silicon with macOS 14
/// or later (ScreenCaptureKit's window capture with alpha, WebKit's scheduling policy).
pub fn availability(system: System, canary: bool) -> (bool, Option<&'static str>) {
    match system {
        System::Windows => (true, None),
        System::Mac { .. } if !canary => (false, None),
        System::Mac {
            apple_silicon: false,
            ..
        } => (false, Some(MAC_NEEDS_APPLE_SILICON)),
        System::Mac {
            macos_14: false, ..
        } => (false, Some(MAC_NEEDS_14)),
        System::Mac { .. } => (true, Some(MAC_NOTE)),
        System::Other => (false, None),
    }
}

/// This computer, for [`availability`].
#[cfg(windows)]
pub fn this_system() -> System {
    System::Windows
}

/// This computer, for [`availability`].
#[cfg(target_os = "macos")]
pub fn this_system() -> System {
    System::Mac {
        apple_silicon: cfg!(target_arch = "aarch64"),
        macos_14: macos_at_least(14),
    }
}

/// This computer, for [`availability`].
#[cfg(not(any(windows, target_os = "macos")))]
pub fn this_system() -> System {
    System::Other
}

/// NDI outputs can run on this computer (this build).
pub fn available() -> bool {
    availability(this_system(), crate::core::model::CANARY_BUILD).0
}

#[cfg(target_os = "macos")]
fn macos_at_least(major: isize) -> bool {
    use objc2::encode::{Encode, Encoding};
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    /// `NSOperatingSystemVersion`.
    #[repr(C)]
    struct OsVersion {
        major: isize,
        minor: isize,
        patch: isize,
    }
    // SAFETY: NSOperatingSystemVersion's C layout (three NSIntegers).
    unsafe impl Encode for OsVersion {
        const ENCODING: Encoding = Encoding::Struct(
            "?",
            &[Encoding::LongLong, Encoding::LongLong, Encoding::LongLong],
        );
    }
    let Some(cls) = AnyClass::get(c"NSProcessInfo") else {
        return false;
    };
    let v = OsVersion {
        major,
        minor: 0,
        patch: 0,
    };
    // SAFETY: Foundation's processInfo and isOperatingSystemAtLeastVersion: (macOS 10.10+).
    unsafe {
        let info: Retained<AnyObject> = msg_send![cls, processInfo];
        msg_send![&*info, isOperatingSystemAtLeastVersion: v]
    }
}

/// What Preferences needs to offer NDI outputs (`ndi_info`).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NdiInfo {
    /// NDI outputs can run on this system: Windows; a Mac in Canary builds (Beta).
    pub available: bool,
    /// A note for this system (the Mac's permission note, or why NDI can't run on this Mac).
    pub note: Option<&'static str>,
    /// macOS: Kinetra may record the screen (checked, never asked); `None` elsewhere or where NDI
    /// can't run.
    pub screen_recording: Option<bool>,
    /// The NDI Runtime is installed (its file exists; nothing is loaded).
    pub installed: bool,
    pub download_url: &'static str,
    /// A new output's frame rate for this region.
    pub default_rate: crate::core::model::NdiRate,
}

pub fn info() -> NdiInfo {
    let (available, note) = availability(this_system(), crate::core::model::CANARY_BUILD);
    #[cfg(target_os = "macos")]
    let screen_recording = available.then(crate::frames::mac_capture::screen_recording_granted);
    #[cfg(not(target_os = "macos"))]
    let screen_recording = None;
    NdiInfo {
        available,
        note,
        screen_recording,
        installed: runtime::find_installed().is_some(),
        download_url: runtime::DOWNLOAD_URL,
        default_rate: crate::core::outputs::default_ndi_rate(system_region().as_deref()),
    }
}

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum NdiError {
    #[error("the NDI Runtime isn't installed")]
    RuntimeMissing,
    #[error("the NDI Runtime couldn't be loaded: {0}")]
    Load(String),
    #[error("the NDI Runtime has no {0} (too old?)")]
    Symbol(&'static str),
    #[error("this processor can't run NDI")]
    CpuUnsupported,
    #[error("source names can't contain a null character")]
    Name,
    #[error("the NDI source couldn't be created")]
    SendCreate,
    #[error("NDI receive: {0}")]
    Find(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ndi_runs_on_windows_and_on_canary_macs_with_apple_silicon_and_macos_14() {
        let mac = |apple_silicon, macos_14| System::Mac {
            apple_silicon,
            macos_14,
        };
        for canary in [false, true] {
            assert_eq!(availability(System::Windows, canary), (true, None));
            assert_eq!(availability(System::Other, canary), (false, None));
        }
        // Stable builds: nothing on a Mac, not even a note.
        assert_eq!(availability(mac(true, true), false), (false, None));
        assert_eq!(availability(mac(true, true), true), (true, Some(MAC_NOTE)));
        assert_eq!(
            availability(mac(false, true), true),
            (false, Some(MAC_NEEDS_APPLE_SILICON))
        );
        assert_eq!(
            availability(mac(true, false), true),
            (false, Some(MAC_NEEDS_14))
        );
    }
}
