//! The as-run stream (`docs/CONTROL_API.md` "As-run stream"): what went on and off Program,
//! when, with which values, for editing and recording tools. One opt-in, read-only stream on
//! the Control API's WebSocket.
//!
//! # Where events come from
//! The hub's notifier calls [`AsRun::observe`] after every change of a screen, with the state lock
//! held (so events are in the order the changes happened). Each on-air layer of the screen is
//! compared with what this module last saw of it (`shadow`): a new one is `in`, a changed one
//! (values, variant, opacity, template revision, media file or playback) `update`, one that left
//! Program `out`, one whose layer or screen is gone `gone`. Program only: Studio's Preview never
//! counts. Every path (commands, automation, flows, takes, T-bar commits, file reloads) goes
//! through the notifier, so none is missed.
//!
//! # Cause
//! The thread that makes a change says why with [`cause_scope`] (a thread-local, restored on
//! drop). Nothing set = `operator` (the app's commands); automation, flows, the Control API,
//! Clear all and file reloads set their own.
//!
//! # Replay
//! Every event gets `seq` (+1 per event within this [`AsRun::run_id`], new per process start).
//! The last [`KEEP`] / [`KEEP_MAX`] entries (events and `outputs` messages) are kept in memory so a
//! client that reconnects with `since` gets what it missed; anything older is a `gap`.
//!
//! # Cost
//! Off (the Control API is off): one atomic load per change. On: a compare per on-air layer of
//! the changed screen and a serialized message per event; no tasks, no timers.

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::sync::broadcast;

use crate::core::live::{is_reserved_screen, LayerLive, LiveState, TemplateDef};
use crate::core::model::TEMPLATE_FONTS;
use crate::core::protocol::{FieldType, Fields, MediaKind, MediaPlayback};

/// How long events are kept for `since`.
pub const KEEP: Duration = Duration::from_secs(600);
/// Most entries kept for `since`.
pub const KEEP_MAX: usize = 10_000;
/// Messages a subscriber may fall behind before it resumes from the buffer.
const CHANNEL: usize = 1024;

// ---- Cause ---------------------------------------------------------------------------------

/// Why a change happened (`cause` of an event).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    /// Someone in the app: Control, hotkeys, MIDI, OSC, the palette, remote control.
    #[default]
    Operator,
    /// A Control API command.
    Api,
    /// A cue flow (started by a person from any path).
    Cue,
    /// Timers, auto-out, auto-advance, data sources, automatic flow triggers.
    Automation,
    /// Clear all (PANIC): everything off air at once.
    ClearAll,
    /// A path that can't tell: a file changed on disk, a project opened or closed.
    Other,
}

thread_local! {
    static CAUSE: Cell<Cause> = const { Cell::new(Cause::Operator) };
}

/// Restores the previous cause when dropped (see [`cause_scope`]).
#[must_use]
pub struct CauseScope {
    prev: Cause,
}

impl Drop for CauseScope {
    fn drop(&mut self) {
        CAUSE.with(|c| c.set(self.prev));
    }
}

/// Changes made on this thread until the scope drops have `cause`.
pub fn cause_scope(cause: Cause) -> CauseScope {
    CAUSE.with(|c| CauseScope {
        prev: c.replace(cause),
    })
}

/// The cause of changes made on this thread now.
pub fn current_cause() -> Cause {
    CAUSE.with(Cell::get)
}

// ---- Clocks --------------------------------------------------------------------------------

/// Wall clock, epoch µs.
pub fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX))
}

/// Monotonic clock, µs since an arbitrary start (the first call in this process).
pub fn mono_us() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let start = *START.get_or_init(Instant::now);
    u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX)
}

// ---- Template revision ---------------------------------------------------------------------

/// Hashes a font family's files (its CSS and every face), or `None` when they aren't there.
pub type FontDigest = fn(&str) -> Option<[u8; 32]>;

static FONT_DIGEST: RwLock<Option<FontDigest>> = RwLock::new(None);

/// Installs how font files are hashed (the output server, which holds the renderer bundle).
pub fn set_font_digest(f: FontDigest) {
    *FONT_DIGEST.write().unwrap_or_else(PoisonError::into_inner) = Some(f);
}

pub(crate) fn font_digest(slug: &str) -> Option<[u8; 32]> {
    let f = *FONT_DIGEST.read().unwrap_or_else(PoisonError::into_inner);
    f.and_then(|f| f(slug))
}

/// The curated fonts a look may use: those whose family name appears in its markup, its CSS or a
/// variable's value (a font variable's value is the family's CSS stack).
pub(crate) fn fonts_used<'a>(
    def: &'a TemplateDef,
    vars: &'a Fields,
) -> impl Iterator<Item = &'static str> + 'a {
    TEMPLATE_FONTS.iter().filter_map(move |(name, slug, _)| {
        let named = def.html.contains(name)
            || def.css.contains(name)
            || def.motion_css.contains(name)
            || vars.values().any(|v| v.contains(name));
        named.then_some(*slug)
    })
}

/// What decides a template layer's picture: the template (its id, markup, CSS, timeline, fields
/// and design size), the variable values it resolves to on its screen (styles, brand kit, layer
/// overrides) and the files of the fonts it uses. 16 hex characters; `None` without a template
/// id (built-in test and preview templates). Changes when any of these changes, and only then.
pub fn template_rev(
    def: &TemplateDef,
    vars: &Fields,
    fonts: &dyn Fn(&str) -> Option<[u8; 32]>,
) -> Option<String> {
    let id = def.template_id.as_deref()?;
    let mut h = Sha256::new();
    let mut put = |b: &[u8]| {
        h.update((b.len() as u64).to_le_bytes());
        h.update(b);
    };
    put(b"kinetra-template-rev-1");
    put(id.as_bytes());
    put(def.html.as_bytes());
    put(def.css.as_bytes());
    put(def.motion_css.as_bytes());
    for f in &def.fields {
        put(f.key.as_bytes());
        put(format!("{:?}", f.kind).as_bytes());
    }
    if let Some(d) = def.design {
        put(format!("{}x{}", d.w, d.h).as_bytes());
    }
    for (k, v) in vars {
        put(k.as_bytes());
        put(v.as_bytes());
    }
    for slug in fonts_used(def, vars) {
        put(slug.as_bytes());
        put(&fonts(slug).unwrap_or_default());
    }
    let digest = h.finalize();
    Some(digest[..8].iter().map(|b| format!("{b:02x}")).collect())
}

// ---- Events --------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    In,
    Update,
    Out,
    Gone,
}

/// A media layer's file, instead of `template` / `values`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MediaRef {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// The playback position when the change was applied.
    pub pos_ms: u64,
}

/// One `as_run` message.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    pub t: &'static str,
    pub seq: u64,
    pub at_us: u64,
    pub mono_us: u64,
    pub kind: Kind,
    pub screen: String,
    pub layer: String,
    pub layer_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template_rev: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<Fields>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaRef>,
    pub opacity: u8,
    /// The in (or out) animation's length. Kinetra doesn't know CSS animation lengths yet:
    /// always `null` for now.
    pub anim_ms: Option<u32>,
    pub cause: Cause,
}

/// A running output and how long a picture takes from `at_us` to leaving it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Output {
    pub id: String,
    pub name: String,
    /// `ndi | decklink | display | browser`.
    pub kind: &'static str,
    pub screen: Option<String>,
    pub delay_us: Option<u64>,
}

/// The browser-source entry: OBS and vMix render the pages themselves, so the delay is unknown.
pub fn browser_output() -> Output {
    Output {
        id: "browser".into(),
        name: "Browser sources".into(),
        kind: "browser",
        screen: None,
        delay_us: None,
    }
}

/// What an on-air layer shows, for comparing (`update` when it changes).
#[derive(Debug, Clone, PartialEq)]
struct Look {
    template: Option<String>,
    rev: Option<String>,
    variant: Option<String>,
    values: Option<Fields>,
    media: Option<(String, &'static str)>,
    playback: Option<MediaPlayback>,
    opacity: u8,
}

/// What the stream last saw of an on-air layer.
struct Aired {
    name: String,
    look: Look,
    /// For reusing `look.rev` while the template and variables are unchanged.
    def: Arc<TemplateDef>,
    vars: Fields,
    in_at_us: u64,
    in_mono_us: u64,
    in_seq: u64,
}

fn media_kind(k: MediaKind) -> &'static str {
    match k {
        MediaKind::Image => "image",
        MediaKind::Video => "video",
        MediaKind::Audio => "audio",
    }
}

/// Program values without clock fields (their value is a display format, not data).
fn values_of(l: &LayerLive) -> Fields {
    let clocks: Vec<&str> = l
        .template
        .fields
        .iter()
        .filter(|f| f.kind == FieldType::Clock)
        .map(|f| f.key.as_str())
        .collect();
    l.fields
        .iter()
        .filter(|(k, _)| !clocks.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn look_of(l: &LayerLive, prev: Option<&Aired>) -> Look {
    if let Some(m) = &l.media {
        return Look {
            template: None,
            rev: None,
            variant: None,
            values: None,
            media: Some((m.config.asset.clone(), media_kind(m.kind))),
            playback: Some(l.playback),
            opacity: l.opacity,
        };
    }
    let rev = match prev {
        Some(a) if Arc::ptr_eq(&a.def, &l.template) && a.vars == l.vars => a.look.rev.clone(),
        _ => template_rev(&l.template, &l.vars, &font_digest),
    };
    Look {
        template: l.template.template_id.as_deref().map(str::to_string),
        rev,
        variant: (!l.variant.is_empty()).then(|| l.variant.clone()),
        values: Some(values_of(l)),
        media: None,
        playback: None,
        opacity: l.opacity,
    }
}

// ---- The stream ----------------------------------------------------------------------------

/// What a subscriber receives: one serialized message, with its place in the buffer.
#[derive(Debug)]
pub struct Item {
    pub idx: u64,
    pub json: Arc<str>,
}

struct Entry {
    item: Arc<Item>,
    /// Events: their seq. `outputs` messages: the seq of the last event before them.
    seq: u64,
    event: bool,
    at: Instant,
}

/// Where a client was: `since` of `subscribe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Since {
    pub run_id: String,
    pub seq: u64,
}

/// The answer to `subscribe`: what to send first, then `rx`.
pub struct Subscription {
    pub gap: bool,
    pub next: u64,
    pub outputs: Vec<Output>,
    pub on_air: Vec<Event>,
    /// Missed messages (events and `outputs`), in order, before the live ones.
    pub replay: Vec<Arc<Item>>,
    pub rx: broadcast::Receiver<Arc<Item>>,
    /// The `idx` of the last message the client has (replayed, or before the subscription).
    pub last_idx: u64,
}

#[derive(Default)]
struct Inner {
    /// The last event's seq (0: none yet).
    seq: u64,
    /// The last entry's index (events and `outputs` messages).
    idx: u64,
    ring: VecDeque<Entry>,
    /// The highest event seq no longer in `ring` (0: none dropped).
    dropped_seq: u64,
    /// The highest entry index no longer in `ring`.
    dropped_idx: u64,
    shadow: HashMap<(String, String), Aired>,
    outputs: Vec<Output>,
    /// `<template>/<rev>` already handed to the copier since the project opened.
    copied: HashSet<String>,
}

/// Keeps a copy of a revision that went on air (`copies`). Called with the live state lock
/// held: it only queues, the writing happens elsewhere.
pub type Copier = Arc<dyn Fn(copies::AiredLook) + Send + Sync>;

/// The as-run stream of one process run (one per live hub).
pub struct AsRun {
    run_id: String,
    on: AtomicBool,
    inner: Mutex<Inner>,
    tx: broadcast::Sender<Arc<Item>>,
    copier: RwLock<Option<Copier>>,
}

impl Default for AsRun {
    fn default() -> Self {
        Self::new()
    }
}

/// What [`AsRun::resume`] gives back: the missed messages and a fresh receiver.
pub type Resumed = (Vec<Arc<Item>>, broadcast::Receiver<Arc<Item>>);

impl AsRun {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(CHANNEL);
        Self {
            run_id: nanoid::nanoid!(10),
            on: AtomicBool::new(false),
            inner: Mutex::new(Inner::default()),
            tx,
            copier: RwLock::new(None),
        }
    }

    /// New every process start (random, `[A-Za-z0-9_-]`, 10 characters).
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Acquire)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Installs what keeps the copies of aired revisions (AppState, at start).
    pub fn set_copier(&self, c: Copier) {
        *self.copier.write().unwrap_or_else(PoisonError::into_inner) = Some(c);
    }

    fn has_copier(&self) -> bool {
        self.copier
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Queues `l`'s revision for a copy the first time it goes on air since the project opened.
    fn note_aired(
        g: &mut Inner,
        look: &Look,
        l: &LayerLive,
        at_us: u64,
        out: &mut Option<Vec<copies::AiredLook>>,
    ) {
        let (Some(out), Some(template), Some(rev)) = (out.as_mut(), &look.template, &look.rev)
        else {
            return;
        };
        if g.copied.insert(format!("{template}/{rev}")) {
            out.push(copies::AiredLook {
                template: template.clone(),
                rev: rev.clone(),
                variant: l.variant.clone(),
                def: l.template.clone(),
                vars: l.vars.clone(),
                at_us,
            });
        }
    }

    fn deliver(&self, looks: Option<Vec<copies::AiredLook>>) {
        let Some(looks) = looks.filter(|v| !v.is_empty()) else {
            return;
        };
        let c = self
            .copier
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(c) = c {
            looks.into_iter().for_each(|l| c(l));
        }
    }

    /// Starts or stops recording (the Control API turned on or off). Starting takes what is on
    /// air now as already on (their `on_air` entries carry this moment); stopping forgets the
    /// buffer, so a later `since` gets `gap`. Caller holds the live state lock.
    pub(crate) fn set_on(&self, on: bool, state: &LiveState) {
        let mut copies = self.has_copier().then(Vec::new);
        let mut guard = self.lock();
        let g = &mut *guard;
        if self.on.swap(on, Ordering::AcqRel) == on {
            return;
        }
        g.shadow.clear();
        g.copied.clear();
        g.dropped_seq = g.seq;
        g.dropped_idx = g.idx;
        g.ring.clear();
        if !on {
            return;
        }
        let (at, mono) = (now_us(), mono_us());
        for s in state
            .screens
            .iter()
            .filter(|s| !is_reserved_screen(&s.info.id))
        {
            for l in s.layers.iter().filter(|l| l.on_air) {
                let look = look_of(l, None);
                Self::note_aired(g, &look, l, at, &mut copies);
                g.shadow.insert(
                    (s.info.id.clone(), l.id.clone()),
                    Aired {
                        name: l.name.clone(),
                        look,
                        def: l.template.clone(),
                        vars: l.vars.clone(),
                        in_at_us: at,
                        in_mono_us: mono,
                        in_seq: 0,
                    },
                );
            }
        }
        drop(guard);
        self.deliver(copies);
    }

    /// After a change of `screen_id` (gone from `state` = deleted): its events. Caller holds the
    /// live state lock.
    pub(crate) fn observe(&self, state: &LiveState, screen_id: &str) {
        if !self.is_on() || is_reserved_screen(screen_id) {
            return;
        }
        self.observe_screen(state, screen_id, Kind::Gone);
    }

    /// The whole state was replaced (a project opened or closed): layers of screens that are no
    /// longer there go `out` (not deleted), then every screen is observed.
    pub(crate) fn observe_reset(&self, state: &LiveState) {
        if !self.is_on() {
            return;
        }
        let _c = cause_scope(Cause::Other);
        let screens: Vec<String> = {
            let mut g = self.lock();
            g.copied.clear();
            let mut ids: Vec<String> = g.shadow.keys().map(|(s, _)| s.clone()).collect();
            ids.sort();
            ids.dedup();
            ids
        };
        for id in screens {
            self.observe_screen(state, &id, Kind::Out);
        }
        for s in &state.screens {
            self.observe(state, &s.info.id);
        }
    }

    /// `missing`: the kind for layers whose screen or layer is no longer in `state`.
    fn observe_screen(&self, state: &LiveState, screen_id: &str, missing: Kind) {
        let cause = current_cause();
        let (at, mono) = (now_us(), mono_us());
        let screen = state.screen(screen_id);
        let mut copies = self.has_copier().then(Vec::new);
        let mut guard = self.lock();
        let g = &mut *guard;
        if let Some(s) = screen {
            for l in s.layers.iter().filter(|l| l.on_air) {
                let key = (screen_id.to_string(), l.id.clone());
                let prev = g.shadow.get(&key);
                let look = look_of(l, prev);
                match prev {
                    None => {
                        let seq = g.seq + 1;
                        let ev = event(Kind::In, seq, at, mono, screen_id, l, &look, cause);
                        Self::note_aired(g, &look, l, at, &mut copies);
                        g.shadow.insert(
                            key,
                            Aired {
                                name: l.name.clone(),
                                look,
                                def: l.template.clone(),
                                vars: l.vars.clone(),
                                in_at_us: at,
                                in_mono_us: mono,
                                in_seq: seq,
                            },
                        );
                        self.push_event(g, &ev);
                    }
                    Some(a) if a.look != look => {
                        let seq = g.seq + 1;
                        let ev = event(Kind::Update, seq, at, mono, screen_id, l, &look, cause);
                        Self::note_aired(g, &look, l, at, &mut copies);
                        if let Some(a) = g.shadow.get_mut(&key) {
                            a.look = look;
                            a.name = l.name.clone();
                            a.def = l.template.clone();
                            a.vars = l.vars.clone();
                        }
                        self.push_event(g, &ev);
                    }
                    Some(_) => {}
                }
            }
        }
        let mut left: Vec<(String, String)> = g
            .shadow
            .keys()
            .filter(|(s, l)| {
                s == screen_id
                    && !screen.is_some_and(|sc| sc.layers.iter().any(|x| x.id == *l && x.on_air))
            })
            .cloned()
            .collect();
        left.sort_by_key(|k| g.shadow.get(k).map_or(0, |a| a.in_seq));
        for key in left {
            let Some(a) = g.shadow.remove(&key) else {
                continue;
            };
            let layer = screen.and_then(|s| s.layers.iter().find(|l| l.id == key.1));
            let kind = if layer.is_some() { Kind::Out } else { missing };
            let seq = g.seq + 1;
            let ev = Event {
                t: "as_run",
                seq,
                at_us: at,
                mono_us: mono,
                kind,
                screen: key.0.clone(),
                layer: crate::core::remote::state::local_key(&key.0, &key.1),
                layer_name: layer.map_or(a.name, |l| l.name.clone()),
                template: a.look.template,
                template_rev: a.look.rev,
                variant: a.look.variant,
                values: a.look.values,
                media: a.look.media.map(|(name, kind)| MediaRef {
                    pos_ms: layer
                        .and_then(|l| l.media.as_ref().map(|m| m.position(&l.playback, at / 1000)))
                        .or(a.look.playback.map(|p| p.pos_ms))
                        .unwrap_or(0),
                    name,
                    kind,
                }),
                opacity: a.look.opacity,
                anim_ms: None,
                cause,
            };
            self.push_event(g, &ev);
        }
        drop(guard);
        self.deliver(copies);
    }

    fn push_event(&self, g: &mut Inner, ev: &Event) {
        let Ok(json) = serde_json::to_string(ev) else {
            tracing::error!("serializing an as-run event failed");
            return;
        };
        g.seq = ev.seq;
        self.push(g, json, true);
    }

    fn push(&self, g: &mut Inner, json: String, event: bool) {
        g.idx += 1;
        let item = Arc::new(Item {
            idx: g.idx,
            json: Arc::from(json),
        });
        g.ring.push_back(Entry {
            item: item.clone(),
            seq: g.seq,
            event,
            at: Instant::now(),
        });
        while g.ring.len() > KEEP_MAX || g.ring.front().is_some_and(|e| e.at.elapsed() > KEEP) {
            if let Some(e) = g.ring.pop_front() {
                if e.event {
                    g.dropped_seq = e.seq;
                }
                g.dropped_idx = e.item.idx;
            }
        }
        // An error only means nobody is subscribed.
        let _ = self.tx.send(item);
    }

    /// The running outputs changed (or not: only a change sends `outputs`).
    pub fn set_outputs(&self, outputs: Vec<Output>) {
        let mut guard = self.lock();
        let g = &mut *guard;
        if g.outputs == outputs {
            return;
        }
        g.outputs = outputs;
        if !self.is_on() {
            return;
        }
        let msg = serde_json::json!({"t": "outputs", "at_us": now_us(), "outputs": g.outputs});
        self.push(g, msg.to_string(), false);
    }

    /// Another message for subscribers (render jobs' `render`), kept with the events like
    /// `outputs`. Nothing while the stream is off.
    pub fn send_extra(&self, json: String) {
        if !self.is_on() {
            return;
        }
        let mut guard = self.lock();
        self.push(&mut guard, json, false);
    }

    /// The running outputs (`welcome`, `subscribed`).
    pub fn outputs(&self) -> Vec<Output> {
        self.lock().outputs.clone()
    }

    /// `subscribe`: what is on air now, what the client missed since `since` (or `gap`), and the
    /// live messages after them. Nothing is lost or repeated between the replay and `rx`.
    pub fn subscribe(&self, since: Option<&Since>) -> Subscription {
        let g = self.lock();
        let rx = self.tx.subscribe();
        let mut on_air: Vec<Event> = g
            .shadow
            .iter()
            .map(|((screen, layer), a)| Event {
                t: "as_run",
                seq: a.in_seq,
                at_us: a.in_at_us,
                mono_us: a.in_mono_us,
                kind: Kind::In,
                screen: screen.clone(),
                layer: crate::core::remote::state::local_key(screen, layer),
                layer_name: a.name.clone(),
                template: a.look.template.clone(),
                template_rev: a.look.rev.clone(),
                variant: a.look.variant.clone(),
                values: a.look.values.clone(),
                media: a.look.media.clone().map(|(name, kind)| MediaRef {
                    name,
                    kind,
                    pos_ms: a.look.playback.map_or(0, |p| p.pos_ms),
                }),
                opacity: a.look.opacity,
                anim_ms: None,
                cause: Cause::Other,
            })
            .collect();
        on_air.sort_by(|a, b| (a.in_order(), &a.layer).cmp(&(b.in_order(), &b.layer)));
        let (gap, replay) = match since {
            None => (false, Vec::new()),
            Some(s) if s.run_id != self.run_id || s.seq > g.seq || s.seq < g.dropped_seq => {
                (true, Vec::new())
            }
            Some(s) => (
                false,
                g.ring
                    .iter()
                    .filter(|e| {
                        if e.event {
                            e.seq > s.seq
                        } else {
                            e.seq >= s.seq
                        }
                    })
                    .map(|e| e.item.clone())
                    .collect(),
            ),
        };
        Subscription {
            gap,
            next: g.seq + 1,
            outputs: g.outputs.clone(),
            on_air,
            last_idx: g.idx,
            replay,
            rx,
        }
    }

    /// A subscriber fell behind its channel: the messages after `last_idx` from the buffer and a
    /// fresh receiver, or `None` when they are no longer held (the client gets `gap`).
    pub fn resume(&self, last_idx: u64) -> Option<Resumed> {
        let g = self.lock();
        if last_idx < g.dropped_idx {
            return None;
        }
        let rx = self.tx.subscribe();
        let missed = g
            .ring
            .iter()
            .filter(|e| e.item.idx > last_idx)
            .map(|e| e.item.clone())
            .collect();
        Some((missed, rx))
    }

    /// Tests: entries held.
    #[cfg(test)]
    pub(crate) fn held(&self) -> usize {
        self.lock().ring.len()
    }
}

impl Event {
    /// `on_air` order: by when each went on (seeded layers first).
    fn in_order(&self) -> (u64, u64) {
        (self.seq, self.at_us)
    }
}

#[allow(clippy::too_many_arguments)]
fn event(
    kind: Kind,
    seq: u64,
    at: u64,
    mono: u64,
    screen_id: &str,
    l: &LayerLive,
    look: &Look,
    cause: Cause,
) -> Event {
    Event {
        t: "as_run",
        seq,
        at_us: at,
        mono_us: mono,
        kind,
        screen: screen_id.to_string(),
        layer: crate::core::remote::state::local_key(screen_id, &l.id),
        layer_name: l.name.clone(),
        template: look.template.clone(),
        template_rev: look.rev.clone(),
        variant: look.variant.clone(),
        values: look.values.clone(),
        media: look.media.clone().map(|(name, kind)| MediaRef {
            name,
            kind,
            pos_ms: l
                .media
                .as_ref()
                .map_or(0, |m| m.position(&l.playback, at / 1000)),
        }),
        opacity: look.opacity,
        anim_ms: None,
        cause,
    }
}

/// `frames` frames at `rate`, in µs (rounded).
pub fn frames_us(frames: u64, rate: crate::core::frame_out::FrameRate) -> u64 {
    let (num, den) = (u64::from(rate.num), u64::from(rate.den));
    if num == 0 {
        return 0;
    }
    (frames * den * 1_000_000 + num / 2) / num
}

pub mod copies;
#[cfg(test)]
mod tests;
