//! Where one sender takes its frames from (every platform; the sources are per platform).

use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::Arc;

use crate::core::frame_out::{Frame, Lender, Mailbox};

/// Where one sender takes its frames from.
pub struct Outlet {
    pub mailbox: Mailbox<Arc<Frame>>,
    /// Frames replaced before this outlet's sender took them.
    pub dropped: AtomicU64,
    /// The sender wants frames (an NDI sender: a receiver is connected). While no outlet wants
    /// any, the source skips the GPU conversion and read-back and hands out nothing.
    pub wanted: AtomicBool,
    /// A direct outlet (a DeckLink card): the sender lends memory and each new picture is read
    /// back straight into it; nothing goes through `mailbox`. See [`Outlet::direct`].
    pub lender: Option<Lender>,
}

impl Default for Outlet {
    fn default() -> Self {
        Self {
            mailbox: Mailbox::default(),
            dropped: AtomicU64::new(0),
            wanted: AtomicBool::new(true),
            lender: None,
        }
    }
}

impl Outlet {
    /// An outlet whose sender lends the memory each picture is read into.
    pub fn direct() -> Self {
        Self {
            lender: Some(Lender::default()),
            ..Self::default()
        }
    }

    /// Closes the hand-over (the mailbox, and the lender once a fill in progress is done).
    pub fn close(&self) {
        self.mailbox.close();
        if let Some(l) = &self.lender {
            l.close();
        }
    }

    pub fn is_closed(&self) -> bool {
        self.mailbox.is_closed() || self.lender.as_ref().is_some_and(Lender::is_closed)
    }
}
