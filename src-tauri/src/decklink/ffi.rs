//! The DeckLink shim's C ABI (`decklink/shim/kdl.h`; keep both in step).

use std::ffi::{c_char, c_void};

pub const KDL_OK: i32 = 0;
pub const KDL_E_MISSING: i32 = -1;
pub const KDL_E_NOT_FOUND: i32 = -2;
pub const KDL_E_UNSUPPORTED: i32 = -3;
pub const KDL_E_BUSY: i32 = -5;

pub const KDL_ID_MAX: usize = 64;
pub const KDL_NAME_MAX: usize = 256;

pub const KDL_COMPLETED: i32 = 0;
pub const KDL_LATE: i32 = 1;
pub const KDL_DROPPED: i32 = 2;
pub const KDL_FLUSHED: i32 = 3;

pub const KDL_REF_LOCKED: i32 = 1;
pub const KDL_REF_NOT_LOCKED: i32 = 2;

pub const KDL_KEY_NONE: i32 = 0;
pub const KDL_KEY_EXTERNAL: i32 = 1;
pub const KDL_KEY_INTERNAL: i32 = 2;

#[repr(C)]
pub struct KdlDevice {
    pub id: [c_char; KDL_ID_MAX],
    pub name: [c_char; KDL_NAME_MAX],
    pub model: [c_char; KDL_NAME_MAX],
    pub internal_keying: i32,
    pub external_keying: i32,
}

#[repr(C)]
pub struct KdlPort {
    _private: [u8; 0],
}

#[repr(C)]
pub struct KdlWatch {
    _private: [u8; 0],
}

pub type CompletedFn = extern "C" fn(ctx: *mut c_void, result: i32);
pub type ChangedFn = extern "C" fn(ctx: *mut c_void);

extern "C" {
    pub fn kdl_api_version(out: *mut c_char, cap: i32) -> i32;
    pub fn kdl_list(
        out: *mut KdlDevice,
        cap: i32,
        codes: *const u32,
        n_codes: i32,
        fill_ok: *mut u8,
        key_ok: *mut u8,
    ) -> i32;
    pub fn kdl_open(
        id: *const c_char,
        mode: u32,
        keying: i32,
        level: u8,
        frames_max: i32,
        completed: CompletedFn,
        ctx: *mut c_void,
        out: *mut *mut KdlPort,
        width: *mut i32,
        height: *mut i32,
        upper_first: *mut i32,
        err: *mut c_char,
        err_cap: i32,
    ) -> i32;
    pub fn kdl_acquire(
        p: *mut KdlPort,
        frame: *mut *mut c_void,
        data: *mut *mut u8,
        row_bytes: *mut i32,
    ) -> i32;
    pub fn kdl_schedule(p: *mut KdlPort, frame: *mut c_void) -> i32;
    pub fn kdl_release(p: *mut KdlPort, frame: *mut c_void);
    pub fn kdl_resync(p: *mut KdlPort, ahead: i32) -> i32;
    pub fn kdl_start(p: *mut KdlPort) -> i32;
    pub fn kdl_buffered(p: *mut KdlPort, n: *mut u32) -> i32;
    pub fn kdl_reference(p: *mut KdlPort) -> i32;
    pub fn kdl_close(p: *mut KdlPort);
    pub fn kdl_watch_start(changed: ChangedFn, ctx: *mut c_void, out: *mut *mut KdlWatch) -> i32;
    pub fn kdl_watch_stop(w: *mut KdlWatch);
}
