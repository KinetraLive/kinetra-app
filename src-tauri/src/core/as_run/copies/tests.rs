//! Copies of aired templates: queued once per revision, written and read back exactly, refused
//! when changed or named by a path, and cleaned up after 90 days unless still in use.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use super::*;
use crate::core::as_run::template_rev;
use crate::core::live::{LiveState, TemplateDef};
use crate::core::live_hub::LiveHub;
use crate::core::protocol::FieldType;

const DAY_US: u64 = 24 * 3600 * 1_000_000;

fn font(slug: &str) -> Option<[u8; 32]> {
    Some([slug.len() as u8; 32])
}

fn def(css: &str) -> TemplateDef {
    TemplateDef {
        html: "<div class=\"root\"><span data-field=\"name\"></span></div>".into(),
        css: css.into(),
        motion_css: "@keyframes k-in{from{opacity:0}}".into(),
        fields: vec![FieldDef {
            key: "name".into(),
            label: "Name".into(),
            kind: FieldType::Text,
            default: String::new(),
            ..Default::default()
        }],
        design: Some(DesignSize { w: 800, h: 200 }),
        template_id: Some(Arc::from("lt")),
    }
}

fn look(css: &str, at_us: u64) -> AiredLook {
    let def = Arc::new(def(css));
    let mut vars = Fields::new();
    vars.insert("accent".into(), "#0a9cc4".into());
    vars.insert("font".into(), "\"IBM Plex Sans\", sans-serif".into());
    let rev = template_rev(&def, &vars, &font).unwrap();
    AiredLook {
        template: "lt".into(),
        rev,
        variant: "frame".into(),
        def,
        vars,
        at_us,
    }
}

fn project() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn a_copy_reads_back_as_the_look_that_aired_with_its_revision() {
    let p = project();
    let l = look(".root{color:red}", 5 * DAY_US);
    let w = write(
        p.path(),
        &l,
        Some(br#"{"schemaVersion":2,"name":"Lower third"}"#),
        &font,
    );
    assert_eq!(w.unwrap(), Written::Created);
    let dir = p.path().join(DIR).join("lt").join(&l.rev);
    for f in [
        "template.html",
        "template.css",
        "motion.css",
        "template.json",
        "aired.json",
    ] {
        assert!(dir.join(f).is_file(), "{f}");
    }
    let c = load(p.path(), "lt", &l.rev).expect("the copy loads");
    assert_eq!(c.def, *l.def);
    assert_eq!(c.vars, l.vars);
    assert_eq!(c.variant, "frame");
    assert_eq!(c.first_aired_at_us, 5 * DAY_US);
    // The font the look uses is recorded with its files' hash, and the copy hashes to its rev.
    assert!(c.fonts.contains_key("ibm-plex-sans"), "{:?}", c.fonts);
    let recorded = |s: &str| c.fonts.get(s).copied();
    assert_eq!(
        template_rev(&c.def, &c.vars, &recorded).as_deref(),
        Some(l.rev.as_str())
    );
}

#[test]
fn airing_again_moves_the_last_aired_time_only() {
    let p = project();
    let l = look(".root{}", 5 * DAY_US);
    write(p.path(), &l, None, &font).unwrap();
    let later = AiredLook {
        at_us: 9 * DAY_US,
        ..l.clone()
    };
    assert_eq!(
        write(p.path(), &later, None, &font).unwrap(),
        Written::Touched
    );
    assert_eq!(
        write(p.path(), &l, None, &font).unwrap(),
        Written::Unchanged
    );
    let c = load(p.path(), "lt", &l.rev).unwrap();
    assert_eq!(
        (c.first_aired_at_us, c.last_aired_at_us),
        (5 * DAY_US, 9 * DAY_US)
    );
}

#[test]
fn a_copy_changed_by_hand_or_incomplete_is_not_used() {
    let p = project();
    let l = look(".root{}", DAY_US);
    write(p.path(), &l, None, &font).unwrap();
    let dir = p.path().join(DIR).join("lt").join(&l.rev);
    std::fs::write(dir.join("template.css"), ".root{color:blue}").unwrap();
    assert!(load(p.path(), "lt", &l.rev).is_none());
    // Without aired.json the copy is incomplete; the next airing writes it whole again.
    std::fs::remove_file(dir.join("aired.json")).unwrap();
    assert!(load(p.path(), "lt", &l.rev).is_none());
    assert_eq!(write(p.path(), &l, None, &font).unwrap(), Written::Created);
    assert!(load(p.path(), "lt", &l.rev).is_some());
}

#[test]
fn names_from_outside_never_reach_a_path() {
    let p = project();
    let l = look(".root{}", DAY_US);
    write(p.path(), &l, None, &font).unwrap();
    assert!(load(p.path(), "../lt", &l.rev).is_none());
    assert!(load(p.path(), "lt", "../../project.json").is_none());
    assert!(load(p.path(), "lt", &l.rev.to_uppercase()).is_none());
    assert!(load(p.path(), "", &l.rev).is_none());
    let bad = AiredLook {
        template: "a/b".into(),
        ..l.clone()
    };
    assert!(write(p.path(), &bad, None, &font).is_err());
    assert!(valid_rev("9f2c41e07ab35d1c"));
    assert!(!valid_rev("9f2c41e"));
}

#[test]
fn font_changes_name_the_fonts_whose_files_differ_now() {
    let p = project();
    let l = look(".root{}", DAY_US);
    write(p.path(), &l, None, &font).unwrap();
    let c = load(p.path(), "lt", &l.rev).unwrap();
    assert!(c.font_changes(&font).is_empty());
    let swapped = |s: &str| {
        (s == "ibm-plex-sans")
            .then_some([7u8; 32])
            .or_else(|| font(s))
    };
    assert_eq!(c.font_changes(&swapped), vec!["ibm-plex-sans".to_string()]);
}

#[test]
fn the_sweep_removes_old_copies_that_nothing_uses() {
    let p = project();
    let now = 200 * DAY_US;
    let old_unused = look(".a{}", now - 91 * DAY_US);
    let old_used = look(".b{}", now - 120 * DAY_US);
    let recent = look(".c{}", now - 30 * DAY_US);
    for l in [&old_unused, &old_used, &recent] {
        write(p.path(), l, None, &font).unwrap();
    }
    let used: HashSet<String> = [format!("lt/{}", old_used.rev)].into();
    assert_eq!(sweep(p.path(), &used, now), 1);
    assert!(load(p.path(), "lt", &old_unused.rev).is_none());
    assert!(load(p.path(), "lt", &old_used.rev).is_some());
    assert!(load(p.path(), "lt", &recent.rev).is_some());
    // Nothing left of a template: its folder goes too.
    assert_eq!(sweep(p.path(), &HashSet::new(), now + 100 * DAY_US), 2);
    assert!(!p.path().join(DIR).join("lt").exists());
}

/// A hub with a user screen `main` (layers `a`, `b` of template `lt`), recording on, and a
/// copier that collects what it is handed.
fn hub_with_copier() -> (LiveHub, Arc<Mutex<Vec<AiredLook>>>) {
    let mut live = LiveState::with_test_screen();
    let mut main = live.screens[0].clone();
    main.info.id = "main".into();
    let mut d = (*main.layers[0].template).clone();
    d.template_id = Some(Arc::from("lt"));
    main.layers[0].template = Arc::new(d);
    main.layers[0].id = "a".into();
    let mut b = main.layers[0].clone();
    b.id = "b".into();
    main.layers.push(b);
    live.screens.push(main);
    let hub = LiveHub::new(live);
    let got: Arc<Mutex<Vec<AiredLook>>> = Arc::default();
    let sink = got.clone();
    hub.as_run()
        .set_copier(Arc::new(move |l| sink.lock().unwrap().push(l)));
    hub.set_as_run(true);
    (hub, got)
}

#[test]
fn each_revision_is_handed_over_once_when_it_first_goes_on_air() {
    let (hub, got) = hub_with_copier();
    let revs = || -> Vec<String> { got.lock().unwrap().iter().map(|l| l.rev.clone()).collect() };
    hub.show("main", "a").unwrap();
    assert_eq!(revs().len(), 1);
    let first = revs()[0].clone();
    assert_eq!(got.lock().unwrap()[0].template, "lt");
    // Again, and the same look on another layer: nothing new.
    hub.hide("main", "a").unwrap();
    hub.show("main", "a").unwrap();
    hub.show("main", "b").unwrap();
    assert_eq!(revs(), vec![first.clone()]);
    // The template edited on air: a new revision, handed over once.
    hub.with_layer_for_test("main", "a", |l| {
        let mut d = (*l.template).clone();
        d.css.push_str("\n.root{color:red}");
        l.template = Arc::new(d);
        l.template_rev += 1;
    });
    assert_eq!(revs().len(), 2);
    assert_ne!(revs()[1], first);
    // The built-in test screen's template has no id: never copied.
    hub.show(crate::core::live::TEST_SCREEN_ID, "l1").ok();
    assert_eq!(revs().len(), 2);
}

#[test]
fn recording_off_hands_over_nothing() {
    let (hub, got) = hub_with_copier();
    hub.set_as_run(false);
    hub.show("main", "a").unwrap();
    assert!(got.lock().unwrap().is_empty());
    // Switched on while it is on air: what is on air is handed over.
    hub.set_as_run(true);
    assert_eq!(got.lock().unwrap().len(), 1);
}
