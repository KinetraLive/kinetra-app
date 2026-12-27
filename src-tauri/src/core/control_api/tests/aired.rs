//! Templates as they aired, through the app: a take keeps a copy of the revision, a template
//! edited afterwards still loads as it aired, and a copied project accepts its old id.

use super::*;
use crate::core::as_run::copies;

/// The revisions kept for template `tid` (folder names under `as-run/templates/<tid>/`).
fn kept(e: &Env, tid: &str) -> Vec<String> {
    let dir = e.st.project_dir().unwrap().join(copies::DIR).join(tid);
    let mut revs: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .filter(|x| x.path().join("aired.json").is_file())
                .map(|x| x.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    revs.sort();
    revs
}

#[test]
fn a_template_edited_after_the_take_still_loads_as_it_aired() {
    let e = env();
    e.st.control_api_set_enabled(true).unwrap();
    let tid = e.tree()["layers"][e.key("l1")]["template"]
        .as_str()
        .unwrap()
        .to_string();
    let dir = e.st.project_dir().unwrap();
    // Nothing on air yet: no copies.
    assert!(kept(&e, &tid).is_empty());

    e.st.live().show(&e.screen, "l1").unwrap();
    wait_until("the first copy", || kept(&e, &tid).len() == 1);
    let first = kept(&e, &tid)[0].clone();
    let aired = copies::load(&dir, &tid, &first).expect("the copy loads");
    assert!(dir
        .join(copies::DIR)
        .join(&tid)
        .join(&first)
        .join("template.json")
        .is_file());

    // Edit every look of the template while it is off air, then take it again.
    e.st.live().hide(&e.screen, "l1").unwrap();
    let mut doc = e.st.templates().get(&dir, &tid).unwrap();
    for v in &mut doc.variants {
        v.css.push_str("\n.changed-after-air { color: red; }");
    }
    let saved = e.st.templates().save(&dir, doc).unwrap();
    e.st.template_saved(&saved);
    e.st.live().show(&e.screen, "l1").unwrap();
    wait_until("the second copy", || kept(&e, &tid).len() == 2);

    // The revision that aired first still loads exactly as it aired.
    let again = copies::load(&dir, &tid, &first).expect("the old copy still loads");
    assert_eq!(again.def, aired.def);
    assert!(!again.def.css.contains("changed-after-air"));
    let second = kept(&e, &tid).into_iter().find(|r| *r != first).unwrap();
    assert!(copies::load(&dir, &tid, &second)
        .unwrap()
        .def
        .css
        .contains("changed-after-air"));
}

#[test]
fn a_project_given_a_new_id_accepts_the_ids_it_had() {
    let e = env();
    let dir = e.st.project_dir().unwrap();
    e.st.set_project_cloud_id(&dir, "first".into()).unwrap();
    e.st.set_project_cloud_id(&dir, "second".into()).unwrap();
    e.st.set_project_cloud_id(&dir, "third".into()).unwrap();
    assert!(e.st.project_accepts_id("third"));
    assert!(e.st.project_accepts_id("second"));
    assert!(e.st.project_accepts_id("first"));
    assert!(!e.st.project_accepts_id("other"));
    // Setting the same id again records nothing.
    e.st.set_project_cloud_id(&dir, "third".into()).unwrap();
    let mut list = Vec::new();
    for i in 0..40 {
        crate::core::state::note_copied_from(&mut list, format!("id{i}"));
    }
    crate::core::state::note_copied_from(&mut list, "id39".into());
    assert_eq!(list.len(), crate::core::model::COPIED_FROM_MAX);
    assert_eq!(list.last().map(String::as_str), Some("id39"));
    assert_eq!(list.first().map(String::as_str), Some("id8"));
}
