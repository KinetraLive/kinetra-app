//! Templates as they aired (`docs/kinetra-render-api.md`, "The template as it aired"): a copy of
//! every template revision that goes on air, so a render after the show uses the look that aired
//! even when the template was edited since.
//!
//! `<project>/as-run/templates/<template>/<rev>/` holds `template.html`, `template.css`,
//! `motion.css` (only with a timeline), the template's `template.json` as it was when copied
//! (for reading; the render needs nothing from it) and `aired.json`: the fields, design size,
//! resolved variables, the hashes of the font files and when the revision aired. `aired.json` is
//! written last, so a folder without it is incomplete and gets written again.
//!
//! Written the first time a revision goes on air in a session, off the live path (the as-run
//! stream only queues it, [`super::Copier`]); later sessions only move `lastAiredAtUs`. Part of
//! the project: cloud backup carries it; the watcher doesn't watch it. Copies last aired more
//! than [`KEEP_DAYS`] days ago that no layer uses now are removed when the project opens.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::core::fsx;
use crate::core::live::{FieldDef, TemplateDef};
use crate::core::protocol::{DesignSize, Fields};
use crate::core::state::WeakState;

/// The copies' folder, relative to the project.
pub const DIR: &str = "as-run/templates";
/// Copies last aired longer ago than this, and not used now, are removed.
pub const KEEP_DAYS: u64 = 90;
const KEEP_US: u64 = KEEP_DAYS * 24 * 3600 * 1_000_000;
const SCHEMA: u32 = 1;

/// A revision that went on air, as the live path hands it over (no I/O there).
#[derive(Debug, Clone)]
pub struct AiredLook {
    pub template: String,
    pub rev: String,
    pub variant: String,
    pub def: Arc<TemplateDef>,
    pub vars: Fields,
    pub at_us: u64,
}

/// `aired.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiredFile {
    pub schema_version: u32,
    pub template: String,
    pub rev: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub variant: String,
    pub fields: Vec<FieldDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<DesignSize>,
    /// The variables as CSS values (`--<key>` on the layer host).
    pub vars: Fields,
    /// Font slug → SHA-256 (hex) of its files when the revision aired.
    pub fonts: BTreeMap<String, String>,
    pub first_aired_at_us: u64,
    pub last_aired_at_us: u64,
    /// The Kinetra version that wrote the copy.
    pub kinetra: String,
}

/// A copy read back: the look to render and what it was rendered with.
#[derive(Debug, Clone)]
pub struct AiredCopy {
    pub def: TemplateDef,
    pub vars: Fields,
    pub variant: String,
    /// Font slug → its files' hash when the revision aired.
    pub fonts: BTreeMap<String, [u8; 32]>,
    pub first_aired_at_us: u64,
    pub last_aired_at_us: u64,
}

impl AiredCopy {
    /// The fonts whose files differ now from when the revision aired (`current` hashes them as
    /// this Kinetra has them): the render uses today's files and warns.
    pub fn font_changes(&self, current: &dyn Fn(&str) -> Option<[u8; 32]>) -> Vec<String> {
        self.fonts
            .iter()
            .filter(|(slug, hash)| current(slug).as_ref() != Some(*hash))
            .map(|(slug, _)| slug.clone())
            .collect()
    }
}

/// What [`write`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    Created,
    /// Already there: `lastAiredAtUs` moved.
    Touched,
    /// Already there and nothing to change.
    Unchanged,
}

/// A template id as Kinetra makes them (and nothing a path could misuse).
fn valid_template(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A revision as [`super::template_rev`] makes them: 16 lowercase hex characters.
pub fn valid_rev(rev: &str) -> bool {
    rev.len() == 16 && rev.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn hex(b: &[u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, what.to_string())
}

/// The copy's folder, checked to stay inside the project.
fn folder(project: &Path, template: &str, rev: &str) -> io::Result<PathBuf> {
    if !valid_template(template) || !valid_rev(rev) {
        return Err(bad("not a template revision"));
    }
    fsx::safe_join(project, &format!("{DIR}/{template}/{rev}"))
}

fn read_aired(dir: &Path) -> Option<AiredFile> {
    let bytes = std::fs::read(dir.join("aired.json")).ok()?;
    serde_json::from_slice::<AiredFile>(&bytes)
        .ok()
        .filter(|a| a.schema_version <= SCHEMA)
}

/// Writes the copy of `look` into `project` (or moves its `lastAiredAtUs`). `template_json` is
/// the template's `template.json` as it is now, `fonts` hashes a font's files.
pub fn write(
    project: &Path,
    look: &AiredLook,
    template_json: Option<&[u8]>,
    fonts: &dyn Fn(&str) -> Option<[u8; 32]>,
) -> io::Result<Written> {
    let dir = folder(project, &look.template, &look.rev)?;
    if let Some(mut a) = read_aired(&dir).filter(|a| a.rev == look.rev) {
        if look.at_us <= a.last_aired_at_us {
            return Ok(Written::Unchanged);
        }
        if a.schema_version < SCHEMA {
            return Ok(Written::Unchanged);
        }
        a.last_aired_at_us = look.at_us;
        fsx::write_json_atomic(&dir.join("aired.json"), &a)?;
        return Ok(Written::Touched);
    }
    std::fs::create_dir_all(&dir)?;
    let def = &look.def;
    fsx::write_bytes_atomic(&dir.join("template.html"), def.html.as_bytes())?;
    fsx::write_bytes_atomic(&dir.join("template.css"), def.css.as_bytes())?;
    if !def.motion_css.is_empty() {
        fsx::write_bytes_atomic(&dir.join("motion.css"), def.motion_css.as_bytes())?;
    }
    if let Some(j) = template_json {
        fsx::write_bytes_atomic(&dir.join("template.json"), j)?;
    }
    let aired = AiredFile {
        schema_version: SCHEMA,
        template: look.template.clone(),
        rev: look.rev.clone(),
        variant: look.variant.clone(),
        fields: def.fields.clone(),
        design: def.design,
        vars: look.vars.clone(),
        fonts: super::fonts_used(def, &look.vars)
            .filter_map(|slug| fonts(slug).map(|h| (slug.to_string(), hex(&h))))
            .collect(),
        first_aired_at_us: look.at_us,
        last_aired_at_us: look.at_us,
        kinetra: env!("CARGO_PKG_VERSION").to_string(),
    };
    fsx::write_json_atomic(&dir.join("aired.json"), &aired)?;
    Ok(Written::Created)
}

/// Reads the copy of `template` at `rev` back (`None`: there is none, it is incomplete, or it
/// doesn't hash to `rev`, i.e. it was changed by hand). Both come from outside (a render job):
/// they are checked before they reach a path.
pub fn load(project: &Path, template: &str, rev: &str) -> Option<AiredCopy> {
    let dir = folder(project, template, rev).ok()?;
    let a = read_aired(&dir).filter(|a| a.rev == rev && a.template == template)?;
    let read = |name: &str| std::fs::read_to_string(dir.join(name));
    let def = TemplateDef {
        html: read("template.html").ok()?,
        css: read("template.css").ok()?,
        motion_css: read("motion.css").unwrap_or_default(),
        fields: a.fields,
        design: a.design,
        template_id: Some(Arc::from(template)),
    };
    let fonts: BTreeMap<String, [u8; 32]> = a
        .fonts
        .iter()
        .filter_map(|(slug, h)| Some((slug.clone(), unhex(h)?)))
        .collect();
    let recorded = |slug: &str| fonts.get(slug).copied();
    if super::template_rev(&def, &a.vars, &recorded).as_deref() != Some(rev) {
        tracing::warn!("as-run copy {template}/{rev} doesn't match its revision; not used");
        return None;
    }
    Some(AiredCopy {
        def,
        vars: a.vars,
        variant: a.variant,
        fonts,
        first_aired_at_us: a.first_aired_at_us,
        last_aired_at_us: a.last_aired_at_us,
    })
}

/// Removes the copies last aired before `now_us` − [`KEEP_DAYS`] whose `<template>/<rev>` isn't
/// in `used` (what layers show now), and template folders left empty. Incomplete copies (no
/// `aired.json`) older than that by their folder's time go too. Returns how many it removed.
pub fn sweep(project: &Path, used: &HashSet<String>, now_us: u64) -> usize {
    let root = project.join(DIR);
    let Ok(templates) = std::fs::read_dir(&root) else {
        return 0;
    };
    let cutoff = now_us.saturating_sub(KEEP_US);
    let mut removed = 0;
    for t in templates.flatten() {
        let tdir = t.path();
        let tname = t.file_name().to_string_lossy().into_owned();
        if !tdir.is_dir() || !valid_template(&tname) {
            continue;
        }
        let Ok(revs) = std::fs::read_dir(&tdir) else {
            continue;
        };
        for r in revs.flatten() {
            let rdir = r.path();
            let rname = r.file_name().to_string_lossy().into_owned();
            if !rdir.is_dir() || !valid_rev(&rname) || used.contains(&format!("{tname}/{rname}")) {
                continue;
            }
            let last =
                read_aired(&rdir).map_or_else(|| folder_time_us(&rdir), |a| a.last_aired_at_us);
            if last >= cutoff {
                continue;
            }
            if fsx::ensure_inside(project, &rdir).is_err() {
                continue;
            }
            match fsx::remove_dir_all_own(&rdir) {
                Ok(()) => removed += 1,
                Err(e) => tracing::warn!("as-run copies: couldn't remove {tname}/{rname}: {e}"),
            }
        }
        if std::fs::read_dir(&tdir).is_ok_and(|mut d| d.next().is_none()) {
            let _ = std::fs::remove_dir(&tdir);
        }
    }
    removed
}

fn folder_time_us(dir: &Path) -> u64 {
    std::fs::metadata(dir)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX))
}

/// The [`super::Copier`] AppState installs: queues aired revisions and writes them on the
/// blocking pool (one worker at a time, none at rest).
pub(crate) fn copier(state: WeakState) -> super::Copier {
    let queue: Arc<Mutex<Vec<AiredLook>>> = Arc::default();
    let running = Arc::new(AtomicBool::new(false));
    Arc::new(move |look: AiredLook| {
        queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(look);
        if running.swap(true, Ordering::AcqRel) {
            return;
        }
        let Some(st) = state.upgrade() else {
            running.store(false, Ordering::Release);
            return;
        };
        let (queue, running, weak) = (queue.clone(), running.clone(), state.clone());
        let work = move || drain(&weak, &queue, &running);
        match st.live().runtime_handle() {
            Some(h) => {
                h.spawn_blocking(work);
            }
            None => {
                std::thread::spawn(work);
            }
        }
    })
}

fn drain(state: &WeakState, queue: &Mutex<Vec<AiredLook>>, running: &AtomicBool) {
    loop {
        let batch = std::mem::take(&mut *queue.lock().unwrap_or_else(PoisonError::into_inner));
        if batch.is_empty() {
            running.store(false, Ordering::Release);
            // A look queued between the take and the store would wait for the next one.
            let more = !queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty();
            if more && !running.swap(true, Ordering::AcqRel) {
                continue;
            }
            return;
        }
        let Some(st) = state.upgrade() else {
            running.store(false, Ordering::Release);
            return;
        };
        let Ok(project) = st.project_dir() else {
            continue;
        };
        for look in batch {
            // Template ids belong to one project: a look from a project closed meanwhile has no
            // template folder here.
            let tdir = project.join("templates").join(&look.template);
            if !valid_template(&look.template) || !tdir.is_dir() {
                continue;
            }
            let json = std::fs::read(tdir.join("template.json")).ok();
            match write(&project, &look, json.as_deref(), &super::font_digest) {
                Ok(Written::Created) => {
                    tracing::debug!("as-run: kept {}/{}", look.template, look.rev);
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(
                    "as-run: couldn't keep a copy of {}/{}: {e}",
                    look.template,
                    look.rev
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests;
