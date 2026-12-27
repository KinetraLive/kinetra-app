//! A DeckLink card in memory: the [`Backend`] tests use (and nothing else), so the output logic,
//! pacing, modes and keying run in CI without a card or Desktop Video.
//!
//! The test drives the card: [`MockCard::complete`] finishes queued frames (calling the sender's
//! completion callback like the driver's thread would), [`MockBackend::unplug`] removes a device.
//! Each scheduled frame is recorded small: the first byte of every row (enough to see which
//! capture each field came from). Card frames are held and queued like the shim's: a frame is free
//! again once released and every scheduling of it completed.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{
    Backend, BackendError, CardFrame, Completion, OnChanged, OnCompleted, Port, PortConfig,
    PortInfo, Watch,
};
use crate::core::model::{DeckLinkDevice, DeckLinkKeying, DeckLinkMode, DeckLinkReference};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Frames kept per card (the newest).
const KEEP: usize = 64;

/// A device for tests: every mode, both keyers unless said otherwise.
pub fn device(id: &str, name: &str) -> DeckLinkDevice {
    DeckLinkDevice {
        id: id.into(),
        name: name.into(),
        model: "DeckLink Mock".into(),
        internal_keying: true,
        external_keying: true,
        modes: DeckLinkMode::ALL.to_vec(),
        key_modes: DeckLinkMode::ALL.to_vec(),
    }
}

pub struct MockBackend {
    me: std::sync::Weak<MockBackend>,
    /// `false`: Desktop Video "isn't installed".
    pub installed: AtomicBool,
    devices: Mutex<Vec<DeckLinkDevice>>,
    cards: Mutex<Vec<Arc<MockCard>>>,
    watchers: Mutex<Vec<(u64, OnChanged)>>,
    next_watch: AtomicU64,
    /// The next `open` fails with this.
    pub fail_open: Mutex<Option<BackendError>>,
}

impl MockBackend {
    pub fn new(devices: Vec<DeckLinkDevice>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            installed: AtomicBool::new(true),
            devices: Mutex::new(devices),
            cards: Mutex::new(Vec::new()),
            watchers: Mutex::new(Vec::new()),
            next_watch: AtomicU64::new(0),
            fail_open: Mutex::new(None),
        })
    }

    /// Every output opened so far, oldest first.
    pub fn cards(&self) -> Vec<Arc<MockCard>> {
        lock(&self.cards).clone()
    }

    /// The newest output opened on `device`.
    pub fn card(&self, device: &str) -> Option<Arc<MockCard>> {
        lock(&self.cards)
            .iter()
            .rev()
            .find(|c| c.device == device)
            .cloned()
    }

    pub fn plug(&self, d: DeckLinkDevice) {
        lock(&self.devices).push(d);
        self.changed();
    }

    pub fn unplug(&self, id: &str) {
        lock(&self.devices).retain(|d| d.id != id);
        for c in lock(&self.cards).iter().filter(|c| c.device == id) {
            c.gone.store(true, Ordering::SeqCst);
        }
        self.changed();
    }

    pub fn watchers(&self) -> usize {
        lock(&self.watchers).len()
    }

    fn changed(&self) {
        let w: Vec<OnChanged> = lock(&self.watchers)
            .iter()
            .map(|(_, f)| f.clone())
            .collect();
        for f in w {
            f();
        }
    }
}

impl Backend for MockBackend {
    fn api_version(&self) -> Result<String, BackendError> {
        if self.installed.load(Ordering::SeqCst) {
            Ok("12.0.0".into())
        } else {
            Err(BackendError::Missing)
        }
    }

    fn devices(&self) -> Result<Vec<DeckLinkDevice>, BackendError> {
        self.api_version()?;
        Ok(lock(&self.devices).clone())
    }

    fn open(
        &self,
        device: &str,
        config: &PortConfig,
        completed: OnCompleted,
    ) -> Result<Box<dyn Port>, BackendError> {
        self.api_version()?;
        if let Some(e) = lock(&self.fail_open).take() {
            return Err(e);
        }
        let Some(d) = lock(&self.devices).iter().find(|d| d.id == device).cloned() else {
            return Err(BackendError::NotFound(
                "The DeckLink device isn't connected".into(),
            ));
        };
        let keyed = config.keying != DeckLinkKeying::None;
        let ok = if keyed {
            d.key_modes.contains(&config.mode)
                && match config.keying {
                    DeckLinkKeying::Internal => d.internal_keying,
                    _ => d.external_keying,
                }
        } else {
            d.modes.contains(&config.mode)
        };
        if !ok {
            return Err(BackendError::Unsupported(if keyed {
                "The device can't key in this video mode".into()
            } else {
                "The device can't play this video mode".into()
            }));
        }
        let (width, height) = config.mode.size();
        let card = Arc::new(MockCard {
            device: device.into(),
            config: *config,
            info: PortInfo {
                width,
                height,
                upper_first: true,
            },
            completed,
            pool: Mutex::new(Vec::new()),
            queue: Mutex::new(VecDeque::new()),
            frames: Mutex::new(VecDeque::new()),
            scheduled: AtomicU64::new(0),
            started: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            gone: AtomicBool::new(false),
            resyncs: AtomicU32::new(0),
            reference: Mutex::new(DeckLinkReference::None),
            busy: AtomicBool::new(false),
        });
        lock(&self.cards).push(card.clone());
        Ok(Box::new(MockPort { card }))
    }

    fn watch(&self, changed: OnChanged) -> Result<Box<dyn Watch>, BackendError> {
        self.api_version()?;
        let id = self.next_watch.fetch_add(1, Ordering::SeqCst);
        lock(&self.watchers).push((id, changed));
        Ok(Box::new(MockWatch {
            backend: self.me.clone(),
            id,
        }))
    }
}

struct MockWatch {
    backend: std::sync::Weak<MockBackend>,
    id: u64,
}

impl Watch for MockWatch {}

impl Drop for MockWatch {
    fn drop(&mut self) {
        if let Some(b) = self.backend.upgrade() {
            lock(&b.watchers).retain(|(id, _)| *id != self.id);
        }
    }
}

/// One opened output.
pub struct MockCard {
    pub device: String,
    pub config: PortConfig,
    pub info: PortInfo,
    completed: OnCompleted,
    /// The card frames made so far.
    pool: Mutex<Vec<MockFrame>>,
    /// Scheduled, not completed (the card's queue): frame handles.
    queue: Mutex<VecDeque<usize>>,
    /// The newest scheduled frames: the first byte of each row.
    frames: Mutex<VecDeque<Vec<u8>>>,
    pub scheduled: AtomicU64,
    pub started: AtomicBool,
    pub closed: AtomicBool,
    /// Unplugged: scheduling fails.
    pub gone: AtomicBool,
    pub resyncs: AtomicU32,
    pub reference: Mutex<DeckLinkReference>,
    /// No frame is free (acquiring says busy).
    pub busy: AtomicBool,
}

struct MockFrame {
    data: Box<[u8]>,
    held: bool,
    queued: u32,
}

impl MockCard {
    pub fn buffered(&self) -> usize {
        lock(&self.queue).len()
    }

    /// The card finishes up to `n` queued frames with `result` (on the caller's thread, like the
    /// driver's). Returns how many it finished.
    pub fn complete(&self, n: usize, result: Completion) -> usize {
        let mut done = 0;
        for _ in 0..n {
            let Some(h) = lock(&self.queue).pop_front() else {
                break;
            };
            if let Some(f) = lock(&self.pool).get_mut(h) {
                f.queued = f.queued.saturating_sub(1);
            }
            (self.completed)(result);
            done += 1;
        }
        done
    }

    /// The newest scheduled frames (first byte of each row), oldest first.
    pub fn frames(&self) -> Vec<Vec<u8>> {
        lock(&self.frames).iter().cloned().collect()
    }

    /// Card frames made (never more than `PortConfig::frames_max`).
    pub fn made(&self) -> usize {
        lock(&self.pool).len()
    }
}

struct MockPort {
    card: Arc<MockCard>,
}

impl Port for MockPort {
    fn info(&self) -> PortInfo {
        self.card.info
    }

    fn acquire(&mut self) -> Result<CardFrame, BackendError> {
        let c = &self.card;
        if c.busy.load(Ordering::SeqCst) {
            return Err(BackendError::Busy);
        }
        let row = c.info.width as usize * 4;
        let mut pool = lock(&c.pool);
        let i = match pool.iter().position(|f| !f.held && f.queued == 0) {
            Some(i) => i,
            None if pool.len() < c.config.frames_max as usize => {
                pool.push(MockFrame {
                    data: vec![0xEEu8; row * c.info.height as usize].into_boxed_slice(),
                    held: false,
                    queued: 0,
                });
                pool.len() - 1
            }
            None => return Err(BackendError::Busy),
        };
        let f = &mut pool[i];
        f.held = true;
        Ok(CardFrame {
            handle: i,
            data: f.data.as_mut_ptr(),
            len: f.data.len(),
            row_bytes: row,
        })
    }

    fn schedule(&mut self, frame: &CardFrame) -> Result<(), BackendError> {
        let c = &self.card;
        if c.gone.load(Ordering::SeqCst) {
            return Err(BackendError::Failed(
                "The DeckLink device was removed".into(),
            ));
        }
        let row = c.info.width as usize * 4;
        let rows: Vec<u8> = {
            let mut pool = lock(&c.pool);
            let Some(f) = pool.get_mut(frame.handle) else {
                return Err(BackendError::Failed("no such frame".into()));
            };
            f.queued += 1;
            f.data.chunks(row).map(|r| r[0]).collect()
        };
        lock(&c.queue).push_back(frame.handle);
        let mut f = lock(&c.frames);
        f.push_back(rows);
        while f.len() > KEEP {
            f.pop_front();
        }
        c.scheduled.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn release(&mut self, frame: &CardFrame) {
        if let Some(f) = lock(&self.card.pool).get_mut(frame.handle) {
            f.held = false;
        }
    }

    fn resync(&mut self, _ahead: u32) -> Result<(), BackendError> {
        self.card.resyncs.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn start(&mut self) -> Result<(), BackendError> {
        self.card.started.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn buffered(&self) -> Result<u32, BackendError> {
        Ok(self.card.buffered() as u32)
    }

    fn reference(&self) -> DeckLinkReference {
        *lock(&self.card.reference)
    }
}

impl Drop for MockPort {
    fn drop(&mut self) {
        self.card.closed.store(true, Ordering::SeqCst);
        lock(&self.card.queue).clear();
    }
}
