//! Looks with a timeline: `motion.json` + `motion.css` on disk, the layered join, packages.

use std::fs;

use serde_json::json;

use super::*;
use crate::core::motion::{self, MotionDoc};

fn project() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    fs::create_dir_all(t.path().join(TEMPLATES_DIR)).unwrap();
    t
}

const HTML: &str =
    "<div class=\"root\"><div class=\"plate\" data-anim=\"plate\">{{name}}</div></div>";
const CSS: &str = ".plate { background: black; }";

fn fade() -> MotionDoc {
    serde_json::from_value(json!({
        "schemaVersion": 1,
        "elements": [{"name": "plate", "phases": {"in": {"lanes": {
            "opacity": [{"t": 0, "v": 0}, {"t": 300, "rest": true}]
        }}}}]
    }))
    .unwrap()
}

fn blank(p: &Path) -> TemplateDoc {
    create(p, "Strap", &TemplateSource::Blank).unwrap()
}

fn vdir(p: &Path, id: &str, variant: &str) -> PathBuf {
    variant_dir(&template_dir(p, id).unwrap(), variant)
}

#[test]
fn a_look_without_motion_goes_on_air_exactly_as_its_css() {
    let tmp = project();
    let t = blank(tmp.path());
    let doc = save_variant(tmp.path(), &t.id, DEFAULT_VARIANT, HTML, CSS, Fields::new()).unwrap();
    let v = &doc.variants[0];
    assert_eq!((v.motion.as_ref(), v.motion_css.as_str()), (None, ""));
    assert_eq!(v.wire_css(), CSS);
    let loaded = crate::core::screens::LoadedTemplate::from_doc(&doc, false);
    assert_eq!(loaded.variants[0].def.wire_css(), CSS);
    assert!(!vdir(tmp.path(), &t.id, DEFAULT_VARIANT)
        .join(motion::MOTION_FILE)
        .exists());
}

#[test]
fn a_saved_timeline_is_compiled_written_and_joined_in_layers() {
    let tmp = project();
    let p = tmp.path();
    let t = blank(p);
    let doc = save_look(
        p,
        &t.id,
        DEFAULT_VARIANT,
        HTML,
        CSS,
        Fields::new(),
        Some(&fade()),
    )
    .unwrap();
    let v = &doc.variants[0];
    assert_eq!(v.motion.as_ref(), Some(&fade()));
    let compiled = motion::compile(&fade(), HTML).unwrap().css;
    assert_eq!(v.motion_css, compiled);
    let dir = vdir(p, &t.id, DEFAULT_VARIANT);
    assert_eq!(
        fs::read_to_string(dir.join(motion::MOTION_CSS_FILE)).unwrap(),
        compiled
    );
    let on_disk: MotionDoc =
        serde_json::from_str(&fs::read_to_string(dir.join(motion::MOTION_FILE)).unwrap()).unwrap();
    assert_eq!(on_disk, fade());
    // template.css stays hand-written; the wire CSS is both, layered.
    assert_eq!(fs::read_to_string(dir.join(CSS_FILE)).unwrap(), CSS);
    let wire = crate::core::screens::LoadedTemplate::from_doc(&doc, false).variants[0]
        .def
        .wire_css();
    assert_eq!(wire, motion::join_css(CSS, &compiled));
    assert!(wire.starts_with("@layer kinetra-template, kinetra-motion;"));
    // The card thumbnail plays it too.
    assert_eq!(look(p, &t.id).unwrap().css, wire);

    // A save without a timeline keeps it, and an HTML change recompiles it (here: an orphan).
    let doc = save_variant(
        p,
        &t.id,
        DEFAULT_VARIANT,
        "<div>{{name}}</div>",
        CSS,
        Fields::new(),
    )
    .unwrap();
    assert_eq!(doc.variants[0].motion.as_ref(), Some(&fade()));
    assert_eq!(doc.variants[0].motion_css, "");
    assert_eq!(
        orphans_of(&doc),
        [(DEFAULT_VARIANT.to_string(), "plate".to_string())]
    );
    // A whole-template save without timelines keeps them too.
    let mut whole = doc.clone();
    whole.variants[0].motion = None;
    whole.variants[0].html = HTML.into();
    let doc = save(p, whole).unwrap();
    assert_eq!(doc.variants[0].motion_css, compiled);

    // An empty timeline removes the files.
    let doc = save_look(
        p,
        &t.id,
        DEFAULT_VARIANT,
        HTML,
        CSS,
        Fields::new(),
        Some(&MotionDoc::default()),
    )
    .unwrap();
    assert_eq!(
        (
            doc.variants[0].motion.as_ref(),
            doc.variants[0].motion_css.as_str()
        ),
        (None, "")
    );
    assert!(!dir.join(motion::MOTION_FILE).exists());
    assert!(!dir.join(motion::MOTION_CSS_FILE).exists());
}

#[test]
fn an_invalid_timeline_writes_nothing() {
    let tmp = project();
    let p = tmp.path();
    let t = blank(p);
    let mut bad = fade();
    bad.elements[0]
        .phases
        .enter
        .as_mut()
        .unwrap()
        .lanes
        .values_mut()
        .next()
        .unwrap()[1]
        .rest = false;
    let err = save_look(
        p,
        &t.id,
        DEFAULT_VARIANT,
        HTML,
        CSS,
        Fields::new(),
        Some(&bad),
    )
    .unwrap_err();
    assert!(err.to_string().starts_with("Motion: "), "{err}");
    let doc = get(p, &t.id).unwrap();
    assert_ne!(doc.variants[0].html, HTML, "the look wasn't written either");
    assert_eq!(doc.variants[0].motion, None);
}

#[test]
fn a_timeline_from_a_newer_kinetra_is_never_overwritten() {
    let tmp = project();
    let p = tmp.path();
    let t = blank(p);
    save_look(
        p,
        &t.id,
        DEFAULT_VARIANT,
        HTML,
        CSS,
        Fields::new(),
        Some(&fade()),
    )
    .unwrap();
    let file = vdir(p, &t.id, DEFAULT_VARIANT).join(motion::MOTION_FILE);
    fs::write(&file, r#"{"schemaVersion": 9, "elements": []}"#).unwrap();
    let doc = get(p, &t.id).unwrap();
    assert_eq!(doc.variants[0].motion, None);
    // Its compiled CSS still goes on air.
    assert!(!doc.variants[0].motion_css.is_empty());
    let err = save_look(
        p,
        &t.id,
        DEFAULT_VARIANT,
        HTML,
        CSS,
        Fields::new(),
        Some(&fade()),
    )
    .unwrap_err();
    assert!(err.to_string().contains("newer version"), "{err}");
    assert!(fs::read_to_string(&file)
        .unwrap()
        .contains("\"schemaVersion\": 9"));
}

#[test]
fn copies_of_a_look_or_template_carry_the_timeline() {
    let tmp = project();
    let p = tmp.path();
    let t = blank(p);
    save_look(
        p,
        &t.id,
        DEFAULT_VARIANT,
        HTML,
        CSS,
        Fields::new(),
        Some(&fade()),
    )
    .unwrap();
    let two = create_variant(p, &t.id, DEFAULT_VARIANT, "Compact").unwrap();
    let compact = two.variants.iter().find(|v| v.name == "Compact").unwrap();
    assert_eq!(compact.motion.as_ref(), Some(&fade()));
    assert_eq!(compact.motion_css, two.variants[0].motion_css);
    let copy = duplicate(p, &t.id, "Strap 2").unwrap();
    assert!(copy
        .variants
        .iter()
        .all(|v| v.motion.as_ref() == Some(&fade()) && !v.motion_css.is_empty()));
    assert!(vdir(p, &copy.id, DEFAULT_VARIANT)
        .join(motion::MOTION_CSS_FILE)
        .is_file());
}

#[test]
fn packages_carry_the_timeline_and_import_recompiles_it() {
    let tmp = project();
    let p = tmp.path();
    let t = blank(p);
    let saved = save_look(
        p,
        &t.id,
        DEFAULT_VARIANT,
        HTML,
        CSS,
        Fields::new(),
        Some(&fade()),
    )
    .unwrap();
    let mut pkg = to_package(p, &t.id).unwrap();
    let file = &pkg["files"][DEFAULT_VARIANT];
    assert_eq!(
        serde_json::from_value::<MotionDoc>(file["motion"].clone()).unwrap(),
        fade()
    );
    assert_eq!(file["motionCss"], saved.variants[0].motion_css.as_str());

    // A tampered motionCss is ignored: the CSS on disk is compiled from `motion`.
    pkg["files"][DEFAULT_VARIANT]["motionCss"] = json!("@keyframes evil {}");
    let imported = import_package(p, &pkg, Some("Imported"), false, false).unwrap();
    assert_eq!(imported.variants[0].motion.as_ref(), Some(&fade()));
    assert_eq!(
        imported.variants[0].motion_css,
        saved.variants[0].motion_css
    );
    let back = get(p, &imported.id).unwrap();
    assert_eq!(back.variants[0].motion_css, saved.variants[0].motion_css);
    // Round trip: the same timeline in a second export.
    assert_eq!(
        to_package(p, &imported.id).unwrap()["files"][DEFAULT_VARIANT]["motion"],
        pkg["files"][DEFAULT_VARIANT]["motion"]
    );

    // Names the HTML lacks are reported (and skipped).
    let mut orphaned = pkg.clone();
    orphaned["files"][DEFAULT_VARIANT]["html"] = json!("<div>{{name}}</div>");
    let doc = import_package(p, &orphaned, Some("Orphaned"), false, false).unwrap();
    assert_eq!(
        orphans_of(&doc),
        [(DEFAULT_VARIANT.to_string(), "plate".to_string())]
    );
    assert_eq!(doc.variants[0].motion_css, "");

    // An invalid timeline refuses the whole package.
    let mut broken = pkg.clone();
    broken["files"][DEFAULT_VARIANT]["motion"] = json!({"schemaVersion": 1, "elements": [{"name": "plate", "phases": {"out": {"lanes": {"opacity": [{"t": 0, "rest": true}, {"t": 5000, "v": 0}]}}}}]});
    let n = list_uncached(p).unwrap().len();
    assert!(import_package(p, &broken, None, false, false).is_err());
    assert_eq!(list_uncached(p).unwrap().len(), n, "nothing written");
    // A package without timelines exports none.
    let plain = blank(p);
    let pkg = to_package(p, &plain.id).unwrap();
    assert!(pkg["files"][DEFAULT_VARIANT].get("motion").is_none());
}

#[test]
fn a_preview_draft_compiles_the_timeline_against_the_draft_html() {
    use crate::core::live::LayerLive;
    use crate::core::model::TemplateDraft;
    let tmp = project();
    let p = tmp.path();
    let t = blank(p);
    let doc = save_variant(p, &t.id, DEFAULT_VARIANT, HTML, CSS, Fields::new()).unwrap();
    let mut layer = LayerLive::new(
        "template",
        "Template",
        crate::core::live::TemplateDef {
            template_id: None,
            html: "<div></div>".into(),
            css: String::new(),
            motion_css: String::new(),
            fields: Vec::new(),
            design: None,
        },
    );
    crate::core::preview::load_template(&mut layer, &doc.meta, &doc.variants[0]).unwrap();
    let rev = layer.template_rev;
    crate::core::preview::apply_draft(
        &mut layer,
        TemplateDraft {
            motion: Some(fade()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        layer.template_rev,
        rev + 1,
        "a new timeline recompiles the layer"
    );
    let compiled = motion::compile(&fade(), HTML).unwrap().css;
    assert_eq!(layer.to_wire().css, motion::join_css(CSS, &compiled));
    // The same timeline again changes nothing.
    let msgs = crate::core::preview::apply_draft(
        &mut layer,
        TemplateDraft {
            motion: Some(fade()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(layer.template_rev, rev + 1);
    assert!(msgs
        .iter()
        .all(|m| !matches!(m, crate::core::protocol::ServerMsg::Layer { .. })));
    // An invalid one is refused and the layer keeps what it had.
    let mut bad = fade();
    bad.schema_version = 7;
    assert!(crate::core::preview::apply_draft(
        &mut layer,
        TemplateDraft {
            motion: Some(bad),
            ..Default::default()
        }
    )
    .is_err());
    assert_eq!(layer.template.motion_css, compiled);
}
