//! Keyframe timelines for template looks: `motion.json` (the source of truth, per look) compiled
//! to `motion.css` (plan: kinetra-private `docs/TIMELINE_PLAN.md`).
//!
//! # Where it runs
//! Only in editor-side commands (template saves, preview drafts, package imports, preset
//! updates). Loading a look for output reads `motion.css` from disk and [`join_css`] wraps the two
//! files in layers; nothing compiles on air.
//!
//! # The model
//! A look animates elements that carry `data-anim="<name>"`. Each element has up to three phases:
//! `in` (plays when the root turns `data-state="in"`), `hold` (a loop from the end of the in
//! phase) and `out`. A phase holds lanes (`x`, `y`, `scale`, `rotate`, `opacity`, `clip`); a lane
//! is a list of keys (time in ms from the phase start, a value or `rest`, the easing to the next
//! key).
//!
//! # The invariants (I1)
//! - An element's base styles are its settled state. In lanes end in a `rest` key, out lanes start
//!   with one, hold lanes start and end with one. A rest key at a rule's first or last stop omits
//!   the property there, so the browser animates from / to the computed base value (`clip`
//!   writes `inset(0 0 0 0)` instead: `none` doesn't interpolate).
//! - Fill modes are always written: in → `backwards` (the first key holds through delays and
//!   staggers), out → `forwards`, hold → `none`.
//! - A hold lane spans the whole hold length (keys become percentages of it), starts once the in
//!   phase has ended (`L_in`, the latest in key of the look) and loops; the out rule repeats the
//!   hold entries so the loop keeps running (never restarted or snapped) while the out plays.
//!
//! # Compiling
//! Lanes compile per CSS property: `x` and `y` share `translate`, the others have one each. One
//! `@keyframes km-<element>-<phase>-<property>` per element × phase × property; per-key easing
//! goes into the keyframe blocks (`animation-timing-function`). Where `x` and `y` change with
//! different curves between the same two stops, the stretch is sampled (≤ [`SAMPLES_MAX`] linear
//! stops); spring and bounce easing are sampled the same way, so every supported OBS / vMix plays
//! the same picture without `linear()`. Durations and delays are multiplied by `var(--speed, 1)`.
//! The output is deterministic (elements by name, properties in a fixed order).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

pub const MOTION_FILE: &str = "motion.json";
pub const MOTION_CSS_FILE: &str = "motion.css";
pub const MOTION_SCHEMA: u32 = 1;
/// `motion.json` at most this many bytes.
pub const MOTION_JSON_MAX: usize = 256 * 1024;
pub const ELEMENTS_MAX: usize = 64;
pub const KEYS_MAX: usize = 200;
pub const MARKERS_MAX: usize = 64;
/// The out phase ends within this many ms at speed 1 (the renderer's out cap).
pub const OUT_MAX_MS: u32 = 3000;
/// In keys at most this late (a sanity bound; the in phase has no cap).
pub const IN_MAX_MS: u32 = 60_000;
pub const HOLD_MIN_MS: u32 = 100;
pub const HOLD_MAX_MS: u32 = 60_000;
pub const STAGGER_MAX_MS: u32 = 2000;
/// Linear stops a sampled stretch (spring, bounce, mixed x / y curves) is cut into at most.
pub const SAMPLES_MAX: usize = 12;
const NAME_MAX: usize = 32;
const MARKER_NAME_MAX: usize = 40;
const ORIGIN_MAX: usize = 32;

// ---- Model (mirrored in src/lib/types.ts) ----------------------------------------------------

fn default_fps() -> u32 {
    50
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A look's timeline (`motion.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionDoc {
    pub schema_version: u32,
    /// For snapping and the frame readout only.
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<Marker>,
    #[serde(default)]
    pub elements: Vec<MotionElement>,
}

impl Default for MotionDoc {
    fn default() -> Self {
        Self {
            schema_version: MOTION_SCHEMA,
            fps: default_fps(),
            markers: Vec::new(),
            elements: Vec::new(),
        }
    }
}

impl MotionDoc {
    /// No element animates anything: the look has no motion files.
    pub fn is_empty(&self) -> bool {
        self.elements.iter().all(MotionElement::is_empty)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    pub id: String,
    pub name: String,
    pub phase: Phase,
    pub t: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    In,
    Hold,
    Out,
}

impl Phase {
    fn slug(self) -> &'static str {
        match self {
            Phase::In => "in",
            Phase::Hold => "hold",
            Phase::Out => "out",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionElement {
    /// The element's `data-anim` value.
    pub name: String,
    #[serde(default)]
    pub phases: ElementPhases,
    /// List rows: each row (`--i`, set by the renderer) starts `each` ms after the previous one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stagger: Option<Stagger>,
    /// Which preset generated a phase (Simple shows its name while the keys are unchanged).
    #[serde(default, skip_serializing_if = "Origin::is_empty")]
    pub origin: Origin,
}

impl MotionElement {
    fn is_empty(&self) -> bool {
        let p = &self.phases;
        p.enter.as_ref().is_none_or(|l| l.lanes.is_empty())
            && p.hold.as_ref().is_none_or(|l| l.lanes.is_empty())
            && p.exit.as_ref().is_none_or(|l| l.lanes.is_empty())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementPhases {
    #[serde(rename = "in", default, skip_serializing_if = "Option::is_none")]
    pub enter: Option<PhaseLanes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<HoldLanes>,
    #[serde(rename = "out", default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<PhaseLanes>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhaseLanes {
    #[serde(default)]
    pub lanes: BTreeMap<Lane, Vec<Key>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HoldLanes {
    /// One loop, in ms.
    pub length: u32,
    #[serde(default)]
    pub lanes: BTreeMap<Lane, Vec<Key>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Lane {
    X,
    Y,
    Scale,
    Rotate,
    Opacity,
    Clip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stagger {
    pub each: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Origin {
    #[serde(rename = "in", default, skip_serializing_if = "Option::is_none")]
    pub enter: Option<String>,
    #[serde(rename = "out", default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<String>,
}

impl Origin {
    fn is_empty(&self) -> bool {
        self.enter.is_none() && self.exit.is_none()
    }
}

/// One key: a time, and a value or `rest` (the element's base value).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Key {
    /// ms from the phase start.
    pub t: u32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub rest: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v: Option<KeyValue>,
    /// `x`, `y` and `clip` numbers: px (default) or % of the element's own box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub u: Option<Unit>,
    /// The easing from this key to the next (the last key's is ignored). Default: ease out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ease: Option<Ease>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeyValue {
    Num(f64),
    /// `calc(pct% + px px)`.
    Mixed {
        px: f64,
        pct: f64,
    },
    /// `inset()` per side, in the key's unit.
    Clip {
        top: f64,
        right: f64,
        bottom: f64,
        left: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    #[serde(rename = "px")]
    Px,
    #[serde(rename = "%")]
    Pct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ease {
    Linear,
    Ease,
    In,
    Out,
    InOut,
    BackOut,
    /// Keeps the value until the next key, then jumps.
    Hold,
    Spring,
    Bounce,
}

// ---- Errors ----------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum MotionError {
    #[error("this timeline was made by a newer version of Kinetra")]
    NewerVersion,
    #[error("{0}")]
    Invalid(String),
}

fn bad(msg: impl Into<String>) -> MotionError {
    MotionError::Invalid(msg.into())
}

// ---- Validation ------------------------------------------------------------------------------

/// `[a-z][a-z0-9-]{0,31}`.
pub fn is_anim_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= NAME_MAX
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

fn lane_name(l: Lane) -> &'static str {
    match l {
        Lane::X => "X",
        Lane::Y => "Y",
        Lane::Scale => "Scale",
        Lane::Rotate => "Rotation",
        Lane::Opacity => "Opacity",
        Lane::Clip => "Clip",
    }
}

fn phase_name(p: Phase) -> &'static str {
    match p {
        Phase::In => "In",
        Phase::Hold => "Hold",
        Phase::Out => "Out",
    }
}

/// Checks a timeline against the limits and the invariants. Errors name the element, phase and
/// lane in operator words.
pub fn validate(doc: &MotionDoc) -> Result<(), MotionError> {
    if doc.schema_version > MOTION_SCHEMA {
        return Err(MotionError::NewerVersion);
    }
    if doc.schema_version != MOTION_SCHEMA {
        return Err(bad("an unsupported timeline version"));
    }
    if !(1..=120).contains(&doc.fps) {
        return Err(bad("frame rate must be 1 to 120"));
    }
    if doc.elements.len() > ELEMENTS_MAX {
        return Err(bad(format!(
            "at most {ELEMENTS_MAX} animated elements per look"
        )));
    }
    if doc.markers.len() > MARKERS_MAX {
        return Err(bad(format!("at most {MARKERS_MAX} markers")));
    }
    let mut ids = std::collections::BTreeSet::new();
    for m in &doc.markers {
        if !is_anim_name(&m.id) || !ids.insert(m.id.as_str()) {
            return Err(bad(format!("marker id \"{}\" is invalid or taken", m.id)));
        }
        let n = m.name.trim().chars().count();
        if n == 0 || n > MARKER_NAME_MAX {
            return Err(bad(format!(
                "marker names must be 1 to {MARKER_NAME_MAX} characters"
            )));
        }
        if m.t > HOLD_MAX_MS.max(IN_MAX_MS) {
            return Err(bad(format!(
                "marker \u{201c}{}\u{201d} is too late",
                m.name
            )));
        }
    }
    let mut names = std::collections::BTreeSet::new();
    for e in &doc.elements {
        if !is_anim_name(&e.name) {
            return Err(bad(format!(
                "element name \"{}\": start with a lowercase letter, then up to 31 lowercase letters, digits or -",
                e.name
            )));
        }
        if !names.insert(e.name.as_str()) {
            return Err(bad(format!("element \"{}\" is listed twice", e.name)));
        }
        if let Some(s) = e.stagger {
            if s.each > STAGGER_MAX_MS {
                return Err(bad(format!(
                    "\u{201c}{}\u{201d}: stagger must be at most {} s",
                    e.name,
                    STAGGER_MAX_MS / 1000
                )));
            }
        }
        for o in [&e.origin.enter, &e.origin.exit].into_iter().flatten() {
            if o.is_empty()
                || o.len() > ORIGIN_MAX
                || !o.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            {
                return Err(bad(format!(
                    "\u{201c}{}\u{201d}: invalid preset name",
                    e.name
                )));
            }
        }
        if let Some(p) = &e.phases.enter {
            for (lane, keys) in &p.lanes {
                check_lane(&e.name, Phase::In, *lane, keys, None)?;
            }
        }
        if let Some(h) = &e.phases.hold {
            if !(HOLD_MIN_MS..=HOLD_MAX_MS).contains(&h.length) {
                return Err(bad(format!(
                    "\u{201c}{}\u{201d}: a hold loop lasts 0.1 to 60 s",
                    e.name
                )));
            }
            for (lane, keys) in &h.lanes {
                check_lane(&e.name, Phase::Hold, *lane, keys, Some(h.length))?;
            }
        }
        if let Some(p) = &e.phases.exit {
            for (lane, keys) in &p.lanes {
                check_lane(&e.name, Phase::Out, *lane, keys, None)?;
            }
        }
    }
    Ok(())
}

fn check_lane(
    el: &str,
    phase: Phase,
    lane: Lane,
    keys: &[Key],
    hold: Option<u32>,
) -> Result<(), MotionError> {
    let at = || {
        format!(
            "\u{201c}{el}\u{201d} {} {}",
            phase_name(phase),
            lane_name(lane)
        )
    };
    if keys.len() < 2 {
        return Err(bad(format!("{}: a lane needs at least two keys", at())));
    }
    if keys.len() > KEYS_MAX {
        return Err(bad(format!("{}: at most {KEYS_MAX} keys", at())));
    }
    for w in keys.windows(2) {
        if w[1].t <= w[0].t {
            return Err(bad(format!("{}: two keys at the same time", at())));
        }
    }
    let first = &keys[0];
    let last = &keys[keys.len() - 1];
    match phase {
        Phase::In => {
            if !last.rest {
                return Err(bad(format!("{}: must end at rest", at())));
            }
            if last.t > IN_MAX_MS {
                return Err(bad(format!("{}: keys must be within 60 s", at())));
            }
        }
        Phase::Out => {
            if !first.rest {
                return Err(bad(format!("{}: must start at rest", at())));
            }
            if last.t > OUT_MAX_MS {
                return Err(bad(format!(
                    "{}: the out animation must end within {} s",
                    at(),
                    OUT_MAX_MS / 1000
                )));
            }
        }
        Phase::Hold => {
            let len = hold.unwrap_or(0);
            if first.t != 0 || !first.rest || last.t != len || !last.rest {
                return Err(bad(format!(
                    "{}: a hold loop starts and ends at rest",
                    at()
                )));
            }
        }
    }
    for k in keys {
        if k.rest {
            continue;
        }
        let Some(v) = &k.v else {
            return Err(bad(format!("{}: a key without a value", at())));
        };
        check_value(lane, v, k.u).map_err(|m| bad(format!("{}: {m}", at())))?;
    }
    Ok(())
}

fn finite(v: f64, lo: f64, hi: f64) -> bool {
    v.is_finite() && (lo..=hi).contains(&v)
}

fn check_value(lane: Lane, v: &KeyValue, u: Option<Unit>) -> Result<(), String> {
    const LEN: f64 = 100_000.0;
    match (lane, v) {
        (Lane::X | Lane::Y, KeyValue::Num(n)) if finite(*n, -LEN, LEN) => Ok(()),
        (Lane::X | Lane::Y, KeyValue::Mixed { px, pct })
            if finite(*px, -LEN, LEN) && finite(*pct, -LEN, LEN) && u.is_none() =>
        {
            Ok(())
        }
        (Lane::Scale, KeyValue::Num(n)) if finite(*n, 0.0, 100.0) && u.is_none() => Ok(()),
        (Lane::Rotate, KeyValue::Num(n)) if finite(*n, -36_000.0, 36_000.0) && u.is_none() => {
            Ok(())
        }
        (Lane::Opacity, KeyValue::Num(n)) if finite(*n, 0.0, 1.0) && u.is_none() => Ok(()),
        (
            Lane::Clip,
            KeyValue::Clip {
                top,
                right,
                bottom,
                left,
            },
        ) if [top, right, bottom, left]
            .iter()
            .all(|s| finite(**s, -LEN, LEN)) =>
        {
            Ok(())
        }
        _ => Err("a value out of range".into()),
    }
}

/// `data-anim` names in a look's HTML.
pub fn anim_names(html: &str) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    let lower = html.to_ascii_lowercase();
    let b = html.as_bytes();
    let mut from = 0;
    while let Some(i) = lower[from..].find("data-anim") {
        let start = from + i;
        let mut j = start + "data-anim".len();
        from = j;
        // Only the attribute itself: `data-anim=`, not `data-animate`.
        let prev = start.checked_sub(1).map(|p| b[p]);
        if prev.is_some_and(|c| !(c.is_ascii_whitespace() || c == b'"' || c == b'\'')) {
            continue;
        }
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= b.len() || b[j] != b'=' {
            continue;
        }
        j += 1;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        let (q, s) = match b.get(j) {
            Some(&c @ (b'"' | b'\'')) => (Some(c), j + 1),
            Some(_) => (None, j),
            None => continue,
        };
        let mut e = s;
        while e < b.len()
            && match q {
                Some(q) => b[e] != q,
                None => !(b[e].is_ascii_whitespace() || b[e] == b'>' || b[e] == b'/'),
            }
        {
            e += 1;
        }
        let name = html[s..e].trim();
        if is_anim_name(name) {
            out.insert(name.to_string());
        }
        from = e;
    }
    out
}

/// Elements of `doc` whose name the HTML lacks (skipped by the compiler, listed in the editor).
pub fn orphans(doc: &MotionDoc, html: &str) -> Vec<String> {
    let names = anim_names(html);
    doc.elements
        .iter()
        .filter(|e| !e.is_empty() && !names.contains(&e.name))
        .map(|e| e.name.clone())
        .collect()
}

/// Names on list rows: `data-anim` elements that also carry `data-each`.
pub fn row_names(html: &str) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    let mut from = 0;
    while let Some(i) = html[from..].find('<') {
        let start = from + i;
        let Some(len) = html[start..].find('>') else {
            break;
        };
        let tag = &html[start..start + len + 1];
        from = start + len + 1;
        if tag.to_ascii_lowercase().contains("data-each") {
            if let Some(n) = anim_names(tag).into_iter().next() {
                out.insert(n);
            }
        }
    }
    out
}

// ---- Compiling -------------------------------------------------------------------------------

/// A compiled timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct Compiled {
    /// `motion.css` (empty when nothing animates).
    pub css: String,
    /// Element names missing from the HTML (skipped).
    pub orphans: Vec<String>,
}

/// Validates `doc` and compiles it against the look's HTML (see the module docs).
pub fn compile(doc: &MotionDoc, html: &str) -> Result<Compiled, MotionError> {
    compile_only(doc, html, None)
}

/// Detach to CSS: `element`'s compiled rules (every element's when `None`) as plain CSS for
/// `template.css` (`km-` names made plain, so they never collide with the timeline's), and the
/// timeline without them. Timings are the whole timeline's (a hold still starts where it did).
pub fn detach(
    doc: &MotionDoc,
    html: &str,
    element: Option<&str>,
) -> Result<(String, MotionDoc), MotionError> {
    let c = compile_only(doc, html, element)?;
    let css = c
        .css
        .lines()
        .filter(|l| !l.starts_with("/* Generated"))
        .collect::<Vec<_>>()
        .join(
            "
",
        )
        .replace("km-", "");
    let css = if css.trim().is_empty() {
        String::new()
    } else {
        format!(
            "/* Detached from the timeline */
{css}
"
        )
    };
    let mut rest = doc.clone();
    rest.elements
        .retain(|e| element.is_some_and(|n| e.name != n));
    Ok((css, rest))
}

fn compile_only(doc: &MotionDoc, html: &str, only: Option<&str>) -> Result<Compiled, MotionError> {
    validate(doc)?;
    let orphans = orphans(doc, html);
    let mut elements: Vec<&MotionElement> = doc
        .elements
        .iter()
        .filter(|e| !e.is_empty() && !orphans.contains(&e.name))
        .collect();
    elements.sort_by(|a, b| a.name.cmp(&b.name));
    // The hold starts when the in phase has ended (stagger offsets excluded).
    let l_in = elements
        .iter()
        .filter_map(|e| e.phases.enter.as_ref())
        .flat_map(|p| p.lanes.values())
        .filter_map(|k| k.last().map(|k| k.t))
        .max()
        .unwrap_or(0);
    let rows = row_names(html);
    let mut keyframes = String::new();
    let mut rules = String::new();
    for e in elements
        .into_iter()
        .filter(|e| only.is_none_or(|n| e.name == n))
    {
        let mut enter = Vec::new();
        let mut hold = Vec::new();
        let mut exit = Vec::new();
        if let Some(p) = &e.phases.enter {
            for g in groups(&p.lanes) {
                let r = rule(&g, None);
                enter.push(entry(e, Phase::In, &g, &r, &mut keyframes, l_in));
            }
        }
        if let Some(h) = &e.phases.hold {
            for g in groups(&h.lanes) {
                let r = rule(&g, Some(h.length));
                hold.push(entry(e, Phase::Hold, &g, &r, &mut keyframes, l_in));
            }
        }
        if let Some(p) = &e.phases.exit {
            for g in groups(&p.lanes) {
                let r = rule(&g, None);
                exit.push(entry(e, Phase::Out, &g, &r, &mut keyframes, l_in));
            }
        }
        let in_list: Vec<&Entry> = enter.iter().chain(hold.iter()).collect();
        let out_list: Vec<&Entry> = hold.iter().chain(exit.iter()).collect();
        let sel = |state: &str| {
            format!(
                "[data-state=\"{state}\"] [data-anim=\"{n}\"], [data-state=\"{state}\"][data-anim=\"{n}\"]",
                n = e.name
            )
        };
        if !in_list.is_empty() {
            write_rule(&mut rules, &sel("in"), &in_list);
        }
        if !out_list.is_empty() {
            write_rule(&mut rules, &sel("out"), &out_list);
        }
        // A list row removed on air (`data-row="out"`, the root still in) plays the out phase
        // from now: no stagger delay. The renderer detaches it when that ends.
        if !exit.is_empty() && rows.contains(&e.name) {
            let leaving: Vec<Entry> = exit
                .iter()
                .map(|x| Entry {
                    delay: ms_calc(x.start, None),
                    ..x.clone()
                })
                .collect();
            let list: Vec<&Entry> = hold.iter().chain(leaving.iter()).collect();
            let s = format!(
                "[data-state=\"in\"] [data-anim=\"{}\"][data-row=\"out\"]",
                e.name
            );
            write_rule(&mut rules, &s, &list);
        }
    }
    let css = if rules.is_empty() {
        String::new()
    } else {
        format!(
            "/* Generated by Kinetra from motion.json. Edit the timeline, not this file. */\n{keyframes}{rules}"
        )
    };
    Ok(Compiled { css, orphans })
}

/// The CSS a look ships: `template.css` byte for byte without motion; with motion, both files in
/// layers so the timeline's animation list wins over hand-written ones of any specificity.
pub fn join_css(template_css: &str, motion_css: &str) -> String {
    if motion_css.trim().is_empty() {
        return template_css.to_string();
    }
    format!(
        "@layer kinetra-template, kinetra-motion;\n@layer kinetra-template {{\n{template_css}\n}}\n@layer kinetra-motion {{\n{motion_css}\n}}\n"
    )
}

/// The CSS properties lanes compile to, in output order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prop {
    Translate,
    Scale,
    Rotate,
    Opacity,
    Clip,
}

impl Prop {
    fn slug(self) -> &'static str {
        match self {
            Prop::Translate => "translate",
            Prop::Scale => "scale",
            Prop::Rotate => "rotate",
            Prop::Opacity => "opacity",
            Prop::Clip => "clip",
        }
    }
}

/// One property's lanes (translate: x then y; others one).
struct Group<'a> {
    prop: Prop,
    lanes: Vec<(Lane, &'a [Key])>,
}

fn groups(lanes: &BTreeMap<Lane, Vec<Key>>) -> Vec<Group<'_>> {
    let mut out = Vec::new();
    let tr: Vec<(Lane, &[Key])> = [Lane::X, Lane::Y]
        .into_iter()
        .filter_map(|l| lanes.get(&l).map(|k| (l, k.as_slice())))
        .collect();
    if !tr.is_empty() {
        out.push(Group {
            prop: Prop::Translate,
            lanes: tr,
        });
    }
    for (lane, prop) in [
        (Lane::Scale, Prop::Scale),
        (Lane::Rotate, Prop::Rotate),
        (Lane::Opacity, Prop::Opacity),
        (Lane::Clip, Prop::Clip),
    ] {
        if let Some(k) = lanes.get(&lane) {
            out.push(Group {
                prop,
                lanes: vec![(lane, k.as_slice())],
            });
        }
    }
    out
}

/// A cubic-bezier timing function (P0 = 0,0 and P3 = 1,1).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bez(f64, f64, f64, f64);

const LINEAR: Bez = Bez(0.0, 0.0, 1.0, 1.0);

impl Bez {
    fn of(e: Ease) -> Bez {
        match e {
            Ease::Linear | Ease::Hold | Ease::Spring | Ease::Bounce => LINEAR,
            Ease::Ease => Bez(0.25, 0.1, 0.25, 1.0),
            Ease::In => Bez(0.42, 0.0, 1.0, 1.0),
            Ease::Out => Bez(0.0, 0.0, 0.58, 1.0),
            Ease::InOut => Bez(0.42, 0.0, 0.58, 1.0),
            Ease::BackOut => Bez(0.34, 1.56, 0.64, 1.0),
        }
    }

    fn coord(a: f64, b: f64, u: f64) -> f64 {
        let v = 1.0 - u;
        3.0 * v * v * u * a + 3.0 * v * u * u * b + u * u * u
    }

    fn x(self, u: f64) -> f64 {
        Self::coord(self.0, self.2, u)
    }

    fn y(self, u: f64) -> f64 {
        Self::coord(self.1, self.3, u)
    }

    /// The parameter where x = `t` (x is monotonic for x1, x2 in 0..=1).
    fn u_at(self, t: f64) -> f64 {
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..60 {
            let mid = (lo + hi) / 2.0;
            if self.x(mid) < t {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        (lo + hi) / 2.0
    }

    /// Progress at time fraction `t`.
    fn at(self, t: f64) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        self.y(self.u_at(t))
    }

    /// The part between time fractions `a` and `b`, renormalized to the unit square, or `None`
    /// when the progress doesn't move between them (it can't be expressed; sampled instead).
    fn sub(self, a: f64, b: f64) -> Option<Bez> {
        if a <= 0.0 && b >= 1.0 {
            return Some(self);
        }
        let (ua, ub) = (self.u_at(a), self.u_at(b));
        let p = [(0.0, 0.0), (self.0, self.1), (self.2, self.3), (1.0, 1.0)];
        // Split at ub (keep the left part), then at ua / ub of that part (keep the right).
        let left = split(p, ub).0;
        let q = if ub > 0.0 {
            split(left, ua / ub).1
        } else {
            left
        };
        let (x0, y0) = q[0];
        let (x3, y3) = q[3];
        let (dx, dy) = (x3 - x0, y3 - y0);
        if dx.abs() < 1e-9 || dy.abs() < 1e-9 {
            return None;
        }
        Some(Bez(
            (q[1].0 - x0) / dx,
            (q[1].1 - y0) / dy,
            (q[2].0 - x0) / dx,
            (q[2].1 - y0) / dy,
        ))
    }

    fn near(self, o: Bez) -> bool {
        (self.0 - o.0).abs() < 1e-4
            && (self.1 - o.1).abs() < 1e-4
            && (self.2 - o.2).abs() < 1e-4
            && (self.3 - o.3).abs() < 1e-4
    }

    fn css(self) -> String {
        if self.near(LINEAR) {
            return "linear".into();
        }
        format!(
            "cubic-bezier({}, {}, {}, {})",
            num(self.0),
            num(self.1),
            num(self.2),
            num(self.3)
        )
    }
}

type Pt = (f64, f64);

/// de Casteljau split of a cubic at `u`: (left, right).
fn split(p: [Pt; 4], u: f64) -> ([Pt; 4], [Pt; 4]) {
    let lerp = |a: Pt, b: Pt| (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u);
    let p01 = lerp(p[0], p[1]);
    let p12 = lerp(p[1], p[2]);
    let p23 = lerp(p[2], p[3]);
    let p012 = lerp(p01, p12);
    let p123 = lerp(p12, p23);
    let m = lerp(p012, p123);
    ([p[0], p01, p012, m], [m, p123, p23, p[3]])
}

fn spring(p: f64) -> f64 {
    let f = |p: f64| 1.0 - (-6.0 * p).exp() * (3.0 * std::f64::consts::PI * p).cos();
    f(p) / f(1.0)
}

fn bounce(p: f64) -> f64 {
    let (n, d) = (7.5625, 2.75);
    if p < 1.0 / d {
        n * p * p
    } else if p < 2.0 / d {
        let p = p - 1.5 / d;
        n * p * p + 0.75
    } else if p < 2.5 / d {
        let p = p - 2.25 / d;
        n * p * p + 0.9375
    } else {
        let p = p - 2.625 / d;
        n * p * p + 0.984375
    }
}

/// A lane point: time, value (component vector) and whether it is a rest key.
#[derive(Debug, Clone)]
struct LPt {
    t: f64,
    v: Vec<f64>,
    rest: bool,
    /// The curve from this point to the next.
    curve: Bez,
}

/// Components of a lane's value: x / y [px, pct]; scale, rotate, opacity [n]; clip
/// [top px, top %, right px, …].
fn rest_vec(lane: Lane) -> Vec<f64> {
    match lane {
        Lane::X | Lane::Y => vec![0.0, 0.0],
        Lane::Scale | Lane::Opacity => vec![1.0],
        Lane::Rotate => vec![0.0],
        Lane::Clip => vec![0.0; 8],
    }
}

fn len_vec(n: f64, u: Option<Unit>) -> [f64; 2] {
    match u {
        Some(Unit::Pct) => [0.0, n],
        _ => [n, 0.0],
    }
}

fn value_vec(lane: Lane, k: &Key) -> Vec<f64> {
    match (&k.v, k.rest) {
        (_, true) | (None, _) => rest_vec(lane),
        (Some(KeyValue::Num(n)), _) => match lane {
            Lane::X | Lane::Y => len_vec(*n, k.u).to_vec(),
            _ => vec![*n],
        },
        (Some(KeyValue::Mixed { px, pct }), _) => vec![*px, *pct],
        (
            Some(KeyValue::Clip {
                top,
                right,
                bottom,
                left,
            }),
            _,
        ) => [top, right, bottom, left]
            .iter()
            .flat_map(|s| len_vec(**s, k.u))
            .collect(),
    }
}

/// A lane as points with plain curves: spring and bounce are sampled into linear stretches, a
/// hold keeps the value until 1 ms before the next key.
fn points(lane: Lane, keys: &[Key]) -> Vec<LPt> {
    let mut out: Vec<LPt> = Vec::new();
    for (i, k) in keys.iter().enumerate() {
        let v = value_vec(lane, k);
        let t = f64::from(k.t);
        let ease = k.ease.unwrap_or(Ease::Out);
        let next = keys.get(i + 1);
        match (ease, next) {
            (Ease::Spring | Ease::Bounce, Some(n)) => {
                let nv = value_vec(lane, n);
                let span = f64::from(n.t) - t;
                let f: fn(f64) -> f64 = if ease == Ease::Spring { spring } else { bounce };
                out.push(LPt {
                    t,
                    v: v.clone(),
                    rest: k.rest,
                    curve: LINEAR,
                });
                for s in 1..SAMPLES_MAX {
                    let p = s as f64 / SAMPLES_MAX as f64;
                    let q = f(p);
                    out.push(LPt {
                        t: t + span * p,
                        v: v.iter().zip(&nv).map(|(a, b)| a + (b - a) * q).collect(),
                        rest: false,
                        curve: LINEAR,
                    });
                }
            }
            (Ease::Hold, Some(n)) if f64::from(n.t) - t > 1.0 => {
                out.push(LPt {
                    t,
                    v: v.clone(),
                    rest: k.rest,
                    curve: LINEAR,
                });
                out.push(LPt {
                    t: f64::from(n.t) - 1.0,
                    v,
                    rest: false,
                    curve: LINEAR,
                });
            }
            _ => out.push(LPt {
                t,
                v,
                rest: k.rest,
                curve: Bez::of(ease),
            }),
        }
    }
    out
}

/// A lane's value at time `t` (held before its first and after its last point) and whether it is
/// exactly a rest key there.
fn lane_at(pts: &[LPt], t: f64) -> (Vec<f64>, bool) {
    let first = &pts[0];
    let last = &pts[pts.len() - 1];
    if t <= first.t {
        return (first.v.clone(), first.rest);
    }
    if t >= last.t {
        return (last.v.clone(), last.rest);
    }
    for w in pts.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if (t - a.t).abs() < 1e-9 {
            return (a.v.clone(), a.rest);
        }
        if t > a.t && t < b.t {
            let p = a.curve.at((t - a.t) / (b.t - a.t));
            return (
                a.v.iter().zip(&b.v).map(|(x, y)| x + (y - x) * p).collect(),
                false,
            );
        }
    }
    (last.v.clone(), last.rest)
}

/// The segment of a lane that contains [a, b] (a and b are both in the union of key times).
fn lane_curve(pts: &[LPt], a: f64, b: f64) -> Option<Option<Bez>> {
    for w in pts.windows(2) {
        let (p, q) = (&w[0], &w[1]);
        if a >= p.t - 1e-9 && b <= q.t + 1e-9 {
            if p.v == q.v {
                // Constant here: it doesn't constrain the stop's easing.
                return None;
            }
            let span = q.t - p.t;
            return Some(p.curve.sub((a - p.t) / span, (b - p.t) / span));
        }
    }
    None
}

/// One keyframe stop: offset (0..=1), declaration (None = omitted: the base value), easing to
/// the next stop.
struct Stop {
    at: f64,
    decl: Option<String>,
    ease: Bez,
}

/// A compiled property rule: stops plus the timing in ms.
struct Rule {
    stops: Vec<Stop>,
    start: u32,
    span: u32,
}

fn rule(g: &Group, hold: Option<u32>) -> Rule {
    let lanes: Vec<(Lane, Vec<LPt>)> = g.lanes.iter().map(|(l, k)| (*l, points(*l, k))).collect();
    let (start, end) = match hold {
        Some(len) => (0.0, f64::from(len)),
        None => (
            lanes
                .iter()
                .map(|(_, p)| p[0].t)
                .fold(f64::INFINITY, f64::min),
            lanes
                .iter()
                .map(|(_, p)| p[p.len() - 1].t)
                .fold(0.0, f64::max),
        ),
    };
    let mut times: Vec<f64> = lanes
        .iter()
        .flat_map(|(_, p)| p.iter().map(|x| x.t))
        .collect();
    times.sort_by(f64::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    // Stops with their easing; a stretch where the changing lanes disagree is sampled.
    let mut at: Vec<(f64, Bez)> = Vec::new();
    for w in times.windows(2) {
        let (a, b) = (w[0], w[1]);
        let curves: Vec<Option<Bez>> = lanes
            .iter()
            .filter_map(|(_, p)| lane_curve(p, a, b))
            .collect();
        let shared = match curves.first() {
            None => Some(LINEAR),
            Some(Some(c)) if curves.iter().all(|o| o.is_some_and(|d| d.near(*c))) => Some(*c),
            _ => None,
        };
        match shared {
            Some(c) => at.push((a, c)),
            None => {
                let n = SAMPLES_MAX.min(((b - a) / 10.0).floor().max(1.0) as usize);
                for s in 0..n {
                    at.push((a + (b - a) * s as f64 / n as f64, LINEAR));
                }
            }
        }
    }
    if let Some(&t) = times.last() {
        at.push((t, LINEAR));
    }
    let span = (end - start).max(1.0);
    let n = at.len();
    let stops = at
        .into_iter()
        .enumerate()
        .map(|(i, (t, ease))| {
            let vals: Vec<(Lane, Vec<f64>, bool)> = lanes
                .iter()
                .map(|(l, p)| {
                    let (v, r) = lane_at(p, t);
                    (*l, v, r)
                })
                .collect();
            let all_rest = vals.iter().all(|(_, _, r)| *r);
            // Only a rule's first or last stop can be left out (the base value); in between
            // a left-out stop would just be skipped.
            let edge = i == 0 || i == n - 1;
            let decl = if all_rest && edge && g.prop != Prop::Clip {
                None
            } else {
                Some(declaration(g.prop, &vals))
            };
            Stop {
                at: (t - start) / span,
                decl,
                ease,
            }
        })
        .collect();
    Rule {
        stops,
        start: start.round() as u32,
        span: span.round() as u32,
    }
}

/// `-12.5`, `0`, `0.333` (at most 3 decimals, no trailing zeros, no `-0`).
fn num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    let r = if r == 0.0 { 0.0 } else { r };
    let mut s = format!("{r:.3}");
    while s.contains('.') && (s.ends_with('0') || s.ends_with('.')) {
        s.pop();
    }
    s
}

fn len_css(px: f64, pct: f64) -> String {
    let (px, pct) = (num(px), num(pct));
    match (px.as_str(), pct.as_str()) {
        (_, "0") => format!("{px}px"),
        ("0", _) => format!("{pct}%"),
        _ => {
            if let Some(neg) = px.strip_prefix('-') {
                format!("calc({pct}% - {neg}px)")
            } else {
                format!("calc({pct}% + {px}px)")
            }
        }
    }
}

fn declaration(prop: Prop, vals: &[(Lane, Vec<f64>, bool)]) -> String {
    let get = |l: Lane| {
        vals.iter()
            .find(|(x, _, _)| *x == l)
            .map(|(_, v, _)| v.clone())
            .unwrap_or_else(|| rest_vec(l))
    };
    match prop {
        Prop::Translate => {
            let (x, y) = (get(Lane::X), get(Lane::Y));
            format!("translate: {} {}", len_css(x[0], x[1]), len_css(y[0], y[1]))
        }
        Prop::Scale => format!("scale: {}", num(get(Lane::Scale)[0])),
        Prop::Rotate => format!("rotate: {}deg", num(get(Lane::Rotate)[0])),
        Prop::Opacity => format!("opacity: {}", num(get(Lane::Opacity)[0])),
        Prop::Clip => {
            let c = get(Lane::Clip);
            format!(
                "clip-path: inset({} {} {} {})",
                len_css(c[0], c[1]),
                len_css(c[2], c[3]),
                len_css(c[4], c[5]),
                len_css(c[6], c[7])
            )
        }
    }
}

/// One animation in an element's list.
#[derive(Clone)]
struct Entry {
    /// The first key's time (ms, before stagger).
    start: u32,
    name: String,
    duration: String,
    delay: String,
    ease: String,
    fill: &'static str,
    count: &'static str,
}

fn ms_calc(ms: u32, stagger: Option<Stagger>) -> String {
    match stagger {
        Some(s) if s.each > 0 => format!(
            "calc(({ms}ms + var(--i, 0) * {}ms) * var(--speed, 1))",
            s.each
        ),
        _ => format!("calc({ms}ms * var(--speed, 1))"),
    }
}

fn entry(
    e: &MotionElement,
    phase: Phase,
    g: &Group,
    r: &Rule,
    keyframes: &mut String,
    l_in: u32,
) -> Entry {
    let name = format!("km-{}-{}-{}", e.name, phase.slug(), g.prop.slug());
    let _ = writeln!(keyframes, "@keyframes {name} {{");
    for s in &r.stops {
        let pct = (s.at * 100.0 * 10_000.0).round() / 10_000.0;
        let mut pct = format!("{pct:.4}");
        while pct.contains('.') && (pct.ends_with('0') || pct.ends_with('.')) {
            pct.pop();
        }
        let mut body = Vec::new();
        if let Some(d) = &s.decl {
            body.push(d.clone());
        }
        body.push(format!("animation-timing-function: {}", s.ease.css()));
        let _ = writeln!(keyframes, "  {pct}% {{ {}; }}", body.join("; "));
    }
    let _ = writeln!(keyframes, "}}");
    // The first stop's easing also goes on the entry: when the first stop leaves the property
    // out, the browser builds that keyframe with the entry's timing function.
    let ease = r.stops.first().map_or(LINEAR, |s| s.ease).css();
    match phase {
        Phase::In => Entry {
            start: r.start,
            name,
            duration: ms_calc(r.span, None),
            delay: ms_calc(r.start, e.stagger),
            ease,
            fill: "backwards",
            count: "1",
        },
        Phase::Hold => Entry {
            start: 0,
            name,
            duration: ms_calc(r.span, None),
            delay: ms_calc(l_in, e.stagger),
            ease,
            fill: "none",
            count: "infinite",
        },
        Phase::Out => Entry {
            start: r.start,
            name,
            duration: ms_calc(r.span, None),
            delay: ms_calc(r.start, e.stagger),
            ease,
            fill: "forwards",
            count: "1",
        },
    }
}

fn write_rule(out: &mut String, selector: &str, list: &[&Entry]) {
    let join =
        |f: &dyn Fn(&Entry) -> String| list.iter().map(|e| f(e)).collect::<Vec<_>>().join(", ");
    let _ = writeln!(out, "{selector} {{");
    let _ = writeln!(out, "  animation-name: {};", join(&|e| e.name.clone()));
    let _ = writeln!(
        out,
        "  animation-duration: {};",
        join(&|e| e.duration.clone())
    );
    let _ = writeln!(out, "  animation-delay: {};", join(&|e| e.delay.clone()));
    let _ = writeln!(
        out,
        "  animation-timing-function: {};",
        join(&|e| e.ease.clone())
    );
    let _ = writeln!(
        out,
        "  animation-fill-mode: {};",
        join(&|e| e.fill.to_string())
    );
    let _ = writeln!(
        out,
        "  animation-iteration-count: {};",
        join(&|e| e.count.to_string())
    );
    let _ = writeln!(
        out,
        "  animation-direction: {};",
        join(&|_| "normal".to_string())
    );
    let _ = writeln!(
        out,
        "  animation-play-state: {};",
        join(&|_| "running".to_string())
    );
    let _ = writeln!(out, "}}");
}

#[cfg(test)]
mod tests;
