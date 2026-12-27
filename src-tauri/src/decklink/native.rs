//! [`Backend`] over the DeckLink shim (`decklink/shim`), which loads the DeckLink API of the
//! user's Blackmagic Desktop Video at run time.

use std::ffi::{c_char, c_void, CString};

use super::ffi::{self, KdlDevice, KdlPort, KdlWatch};
use super::{
    Backend, BackendError, CardFrame, Completion, OnChanged, OnCompleted, Port, PortConfig,
    PortInfo, Watch,
};
use crate::core::model::{DeckLinkDevice, DeckLinkKeying, DeckLinkMode, DeckLinkReference};

/// The most devices listed (a DeckLink 8K Pro has 4, a Duo 2 4; several cards fit).
const DEVICES_MAX: usize = 32;

pub struct Native;

fn text(buf: &[c_char]) -> String {
    let bytes: Vec<u8> = buf
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).trim().to_string()
}

fn error(code: i32, message: String) -> BackendError {
    match code {
        ffi::KDL_E_MISSING => BackendError::Missing,
        ffi::KDL_E_NOT_FOUND => BackendError::NotFound(message),
        ffi::KDL_E_UNSUPPORTED => BackendError::Unsupported(message),
        ffi::KDL_E_BUSY => BackendError::Busy,
        _ => BackendError::Failed(message),
    }
}

impl Backend for Native {
    fn api_version(&self) -> Result<String, BackendError> {
        let mut buf = [0 as c_char; 32];
        let r = unsafe { ffi::kdl_api_version(buf.as_mut_ptr(), buf.len() as i32) };
        if r != ffi::KDL_OK {
            return Err(error(r, "Couldn't read the DeckLink API version".into()));
        }
        Ok(text(&buf))
    }

    fn devices(&self) -> Result<Vec<DeckLinkDevice>, BackendError> {
        let codes: Vec<u32> = DeckLinkMode::ALL.iter().map(|m| m.code()).collect();
        let n = codes.len();
        let mut devs: Vec<KdlDevice> = (0..DEVICES_MAX)
            .map(|_| KdlDevice {
                id: [0; ffi::KDL_ID_MAX],
                name: [0; ffi::KDL_NAME_MAX],
                model: [0; ffi::KDL_NAME_MAX],
                internal_keying: 0,
                external_keying: 0,
            })
            .collect();
        let mut fill = vec![0u8; DEVICES_MAX * n];
        let mut key = vec![0u8; DEVICES_MAX * n];
        let count = unsafe {
            ffi::kdl_list(
                devs.as_mut_ptr(),
                DEVICES_MAX as i32,
                codes.as_ptr(),
                n as i32,
                fill.as_mut_ptr(),
                key.as_mut_ptr(),
            )
        };
        if count < 0 {
            return Err(error(count, "Couldn't list the DeckLink devices".into()));
        }
        Ok(devs
            .iter()
            .take(count as usize)
            .enumerate()
            .map(|(d, dev)| {
                let pick = |ok: &[u8]| -> Vec<DeckLinkMode> {
                    DeckLinkMode::ALL
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| ok[d * n + i] != 0)
                        .map(|(_, m)| *m)
                        .collect()
                };
                let name = text(&dev.name);
                DeckLinkDevice {
                    id: text(&dev.id),
                    model: text(&dev.model),
                    name: if name.is_empty() {
                        text(&dev.model)
                    } else {
                        name
                    },
                    internal_keying: dev.internal_keying != 0,
                    external_keying: dev.external_keying != 0,
                    modes: pick(&fill),
                    key_modes: pick(&key),
                }
            })
            .collect())
    }

    fn open(
        &self,
        device: &str,
        config: &PortConfig,
        completed: OnCompleted,
    ) -> Result<Box<dyn Port>, BackendError> {
        let id = CString::new(device)
            .map_err(|_| BackendError::NotFound("The DeckLink device isn't connected".into()))?;
        let keying = match config.keying {
            DeckLinkKeying::None => ffi::KDL_KEY_NONE,
            DeckLinkKeying::External => ffi::KDL_KEY_EXTERNAL,
            DeckLinkKeying::Internal => ffi::KDL_KEY_INTERNAL,
        };
        let ctx = Box::into_raw(Box::new(completed));
        let mut port: *mut KdlPort = std::ptr::null_mut();
        let (mut w, mut h, mut upper) = (0i32, 0i32, 0i32);
        let mut err = [0 as c_char; 256];
        let r = unsafe {
            ffi::kdl_open(
                id.as_ptr(),
                config.mode.code(),
                keying,
                config.key_level,
                config.frames_max as i32,
                on_completed,
                ctx.cast(),
                &mut port,
                &mut w,
                &mut h,
                &mut upper,
                err.as_mut_ptr(),
                err.len() as i32,
            )
        };
        if r != ffi::KDL_OK || port.is_null() {
            // No callback can run: the port was never made or is closed.
            drop(unsafe { Box::from_raw(ctx) });
            let msg = text(&err);
            return Err(error(
                r,
                if msg.is_empty() {
                    "Couldn't open the DeckLink output".into()
                } else {
                    msg
                },
            ));
        }
        Ok(Box::new(NativePort {
            port,
            ctx,
            info: PortInfo {
                width: w.max(0) as u32,
                height: h.max(0) as u32,
                upper_first: upper != 0,
            },
        }))
    }

    fn watch(&self, changed: OnChanged) -> Result<Box<dyn Watch>, BackendError> {
        let ctx = Box::into_raw(Box::new(changed));
        let mut w: *mut KdlWatch = std::ptr::null_mut();
        let r = unsafe { ffi::kdl_watch_start(on_changed, ctx.cast(), &mut w) };
        if r != ffi::KDL_OK || w.is_null() {
            drop(unsafe { Box::from_raw(ctx) });
            return Err(error(r, "Couldn't watch for DeckLink devices".into()));
        }
        Ok(Box::new(NativeWatch { w, ctx }))
    }
}

extern "C" fn on_completed(ctx: *mut c_void, result: i32) {
    // SAFETY: `ctx` is the port's boxed callback, freed only after `kdl_close` returned (after
    // which the shim calls back no more).
    let f = unsafe { &*(ctx as *const OnCompleted) };
    f(match result {
        ffi::KDL_LATE => Completion::Late,
        ffi::KDL_DROPPED => Completion::Dropped,
        ffi::KDL_FLUSHED => Completion::Flushed,
        _ => Completion::Completed,
    });
}

extern "C" fn on_changed(ctx: *mut c_void) {
    // SAFETY: as `on_completed`, with `kdl_watch_stop`.
    let f = unsafe { &*(ctx as *const OnChanged) };
    f();
}

struct NativePort {
    port: *mut KdlPort,
    ctx: *mut OnCompleted,
    info: PortInfo,
}

impl Port for NativePort {
    fn info(&self) -> PortInfo {
        self.info
    }

    fn acquire(&mut self) -> Result<CardFrame, BackendError> {
        let mut frame: *mut c_void = std::ptr::null_mut();
        let mut data: *mut u8 = std::ptr::null_mut();
        let mut row_bytes = 0i32;
        let r = unsafe { ffi::kdl_acquire(self.port, &mut frame, &mut data, &mut row_bytes) };
        if r != ffi::KDL_OK || data.is_null() || row_bytes <= 0 {
            return Err(error(r, "Couldn't get a DeckLink frame".into()));
        }
        Ok(CardFrame {
            handle: frame as usize,
            data,
            len: row_bytes as usize * self.info.height as usize,
            row_bytes: row_bytes as usize,
        })
    }

    fn schedule(&mut self, frame: &CardFrame) -> Result<(), BackendError> {
        let r = unsafe { ffi::kdl_schedule(self.port, frame.handle as *mut c_void) };
        if r != ffi::KDL_OK {
            return Err(error(r, "The DeckLink card refused a frame".into()));
        }
        Ok(())
    }

    fn release(&mut self, frame: &CardFrame) {
        unsafe { ffi::kdl_release(self.port, frame.handle as *mut c_void) };
    }

    fn resync(&mut self, ahead: u32) -> Result<(), BackendError> {
        let r = unsafe { ffi::kdl_resync(self.port, ahead as i32) };
        if r != ffi::KDL_OK {
            return Err(error(r, "Couldn't read the DeckLink playback time".into()));
        }
        Ok(())
    }

    fn start(&mut self) -> Result<(), BackendError> {
        let r = unsafe { ffi::kdl_start(self.port) };
        if r != ffi::KDL_OK {
            return Err(error(r, "Couldn't start DeckLink playback".into()));
        }
        Ok(())
    }

    fn buffered(&self) -> Result<u32, BackendError> {
        let mut n = 0u32;
        let r = unsafe { ffi::kdl_buffered(self.port, &mut n) };
        if r != ffi::KDL_OK {
            return Err(error(r, "Couldn't read the DeckLink buffer".into()));
        }
        Ok(n)
    }

    fn reference(&self) -> DeckLinkReference {
        match unsafe { ffi::kdl_reference(self.port) } {
            ffi::KDL_REF_LOCKED => DeckLinkReference::Locked,
            ffi::KDL_REF_NOT_LOCKED => DeckLinkReference::NotLocked,
            _ => DeckLinkReference::None,
        }
    }
}

impl Drop for NativePort {
    fn drop(&mut self) {
        unsafe {
            ffi::kdl_close(self.port);
            drop(Box::from_raw(self.ctx));
        }
    }
}

struct NativeWatch {
    w: *mut KdlWatch,
    ctx: *mut OnChanged,
}

// SAFETY: the shim's watch may be stopped from any thread.
unsafe impl Send for NativeWatch {}

impl Watch for NativeWatch {}

impl Drop for NativeWatch {
    fn drop(&mut self) {
        unsafe {
            ffi::kdl_watch_stop(self.w);
            drop(Box::from_raw(self.ctx));
        }
    }
}
