//! Render jobs through the app (`core::render_jobs`): `features`, every refusal of
//! `POST /api/render`, the job list, taking a job's stream once, cancelling, and a revision
//! edited after the take rendering as it aired.

use std::sync::atomic::Ordering;

use super::*;
use crate::core::as_run::copies;
use crate::core::render_jobs::tests::MockHost;
use crate::core::render_jobs::{JobState, RenderHost, MIN_FREE_BYTES, QUEUE_MAX};

/// The revisions kept for template `tid`, oldest first by name.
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

/// The Control API on, the mock host set, and the lower third taken once (its copy kept).
/// Returns the template id and the revision that aired.
fn aired(e: &Env) -> (Arc<MockHost>, String, String) {
    e.st.control_api_set_enabled(true).unwrap();
    let host = MockHost::new(1300.0);
    e.st.set_render_host(Some(host.clone() as Arc<dyn RenderHost>));
    let tid = e.tree()["layers"][e.key("l1")]["template"]
        .as_str()
        .unwrap()
        .to_string();
    e.st.live().show(&e.screen, "l1").unwrap();
    wait_until("the copy", || kept(e, &tid).len() == 1);
    let rev = kept(e, &tid)[0].clone();
    (host, tid, rev)
}

fn project_id(e: &Env) -> String {
    e.st.project_cloud_id().and_then(|(_, id)| id).unwrap()
}

/// The variant the revision aired in, as the as-run `in` event names it.
fn variant_of(e: &Env, tid: &str, rev: &str) -> String {
    let p =
        e.st.project_dir()
            .unwrap()
            .join(copies::DIR)
            .join(tid)
            .join(rev)
            .join("aired.json");
    let v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    v["variant"].as_str().unwrap_or("").to_string()
}

fn body(e: &Env, tid: &str, rev: &str) -> Value {
    let variant = variant_of(e, tid, rev);
    json!({
        "client_job": "20261218-201503/g17",
        "project": project_id(e),
        "screen": e.screen,
        "layer": e.key("l1"),
        "template": tid,
        "template_rev": rev,
        "rate": {"num": 25, "den": 1},
        "size": {"width": 1920, "height": 1080},
        "first_frame_us": 12000,
        "start_at_us": 1_792_000_000_123_456u64,
        "events": [
            {"t_us": 0, "kind": "in", "variant": variant, "opacity": 100,
             "values": {"title": "Ingrid Vale"}},
            {"t_us": 4_200_000, "kind": "update", "variant": variant, "opacity": 100,
             "values": {"title": "Ingrid Vale, Nordlys Live"}},
            {"t_us": 9_000_000, "kind": "out"}
        ]
    })
}

fn submit(e: &Env, v: &Value) -> Result<crate::core::render_jobs::JobView, (&'static str, u16)> {
    e.st.render_submit(v.to_string().as_bytes())
        .map_err(|r| (r.code, r.status()))
}

#[test]
fn without_a_capture_there_is_no_render_feature_and_jobs_are_unsupported() {
    let e = env();
    assert!(!e.st.control_api_features().contains(&"render"));
    let r = e.st.render_submit(b"{}").unwrap_err();
    assert_eq!((r.code, r.status()), ("unsupported", 501));
    e.st.set_render_host(Some(MockHost::new(0.0) as Arc<dyn RenderHost>));
    assert!(e.st.control_api_features().contains(&"render"));
    assert!(e.st.control_api_welcome()["features"]
        .as_array()
        .unwrap()
        .contains(&json!("render")));
}

#[test]
fn a_job_is_queued_listed_streamed_once_and_cancelled() {
    let e = env();
    let (_, tid, rev) = aired(&e);
    let first = submit(&e, &body(&e, &tid, &rev)).unwrap();
    assert_eq!(first.state, JobState::Queued);
    assert_eq!(first.client_job, "20261218-201503/g17");
    assert!(first.job.starts_with("r_"));
    let second = submit(&e, &body(&e, &tid, &rev)).unwrap();
    let list = e.st.render_list();
    assert_eq!(
        list.iter().map(|j| j.job.as_str()).collect::<Vec<_>>(),
        [second.job.as_str(), first.job.as_str()],
        "newest first"
    );
    assert_eq!(e.st.render_job(&first.job), Some(first.clone()));
    assert!(e.st.render_job("r_nothing").is_none());

    // The stream takes the job once.
    let started = e.st.render_take(&first.job).unwrap().unwrap();
    assert_eq!(started.job.width, 1920);
    assert_eq!(started.job.first_frame_us, 12000);
    assert_eq!(started.info.template_rev, rev);
    assert_eq!(
        e.st.render_take(&first.job).unwrap().err().unwrap().code,
        "busy"
    );
    assert!(e.st.render_take("r_nothing").is_none());

    // Cancelling a queued job ends it at once; it can't stream any more.
    let c = e.st.render_cancel(&second.job).unwrap();
    assert_eq!(c.state, JobState::Cancelled);
    assert_eq!(
        e.st.render_take(&second.job).unwrap().err().unwrap().code,
        "busy"
    );
}

#[test]
fn every_refusal_of_a_job() {
    let e = env();
    let (host, tid, rev) = aired(&e);
    let ok = body(&e, &tid, &rev);
    let with = |path: &str, v: Value| {
        let mut b = ok.clone();
        b[path] = v;
        b
    };
    assert_eq!(submit(&e, &json!([1])).unwrap_err(), ("invalid", 400));
    assert_eq!(
        submit(&e, &with("project", json!("another-show"))).unwrap_err(),
        ("not_found", 404)
    );
    assert_eq!(
        submit(&e, &with("screen", json!("nope"))).unwrap_err(),
        ("not_found", 404)
    );
    assert_eq!(
        submit(&e, &with("layer", json!("nope"))).unwrap_err(),
        ("not_found", 404)
    );
    assert_eq!(
        submit(&e, &with("template", json!("nope"))).unwrap_err(),
        ("not_found", 404)
    );
    assert_eq!(
        submit(&e, &with("template_rev", json!("0123456789abcdef"))).unwrap_err(),
        ("template_rev", 409)
    );
    assert_eq!(
        submit(&e, &with("rate", json!({"num": 24, "den": 1}))).unwrap_err(),
        ("invalid", 400),
        "24 isn't one of the six"
    );
    assert_eq!(
        submit(&e, &with("size", json!({"width": 1080, "height": 1080}))).unwrap_err(),
        ("invalid", 400),
        "another shape"
    );
    assert_eq!(
        submit(&e, &with("size", json!({"width": 7680, "height": 4320}))).unwrap_err(),
        ("invalid", 400),
        "larger than 3840×2160"
    );
    assert_eq!(
        submit(&e, &with("first_frame_us", json!(40_000))).unwrap_err(),
        ("invalid", 400),
        "a whole frame at 25p"
    );
    assert_eq!(
        submit(&e, &with("frames", json!({"from": 100_000}))).unwrap_err(),
        ("invalid", 400),
        "after the graphic ends"
    );
    assert_eq!(
        submit(&e, &with("events", json!([{"t_us": 5, "kind": "in"}]))).unwrap_err(),
        ("invalid", 400),
        "the in is at 0"
    );
    let mut other_look = ok.clone();
    other_look["events"][1]["variant"] = json!("other");
    assert_eq!(submit(&e, &other_look).unwrap_err(), ("invalid", 400));
    add_audio_layer(&e);
    assert_eq!(
        submit(&e, &with("layer", json!(format!("{}.m1", e.screen)))).unwrap_err(),
        ("invalid", 400),
        "media layers later"
    );
    // A smaller picture of the same shape is fine.
    assert!(submit(&e, &with("size", json!({"width": 1280, "height": 720}))).is_ok());

    host.free.store(MIN_FREE_BYTES - 1, Ordering::SeqCst);
    assert_eq!(submit(&e, &ok).unwrap_err(), ("disk_full", 507));
    host.free.store(100 << 30, Ordering::SeqCst);

    while e
        .st
        .render_list()
        .iter()
        .filter(|j| j.state == JobState::Queued)
        .count()
        < QUEUE_MAX
    {
        submit(&e, &ok).unwrap();
    }
    assert_eq!(submit(&e, &ok).unwrap_err(), ("busy", 503));
}

#[test]
fn a_job_for_a_revision_edited_since_renders_it_as_it_aired() {
    let e = env();
    let (_, tid, rev) = aired(&e);
    let dir = e.st.project_dir().unwrap();
    e.st.live().hide(&e.screen, "l1").unwrap();
    let mut doc = e.st.templates().get(&dir, &tid).unwrap();
    for v in &mut doc.variants {
        v.css.push_str("\n.changed-after-air { color: red; }");
    }
    let saved = e.st.templates().save(&dir, doc).unwrap();
    e.st.template_saved(&saved);

    let job = submit(&e, &body(&e, &tid, &rev)).unwrap();
    let started = e.st.render_take(&job.job).unwrap().unwrap();
    let script = format!("{:?}", started.job.script.msgs);
    assert!(script.contains("Ingrid Vale"), "the job's values");
    assert!(
        !script.contains("changed-after-air"),
        "the look as it aired"
    );
}

#[test]
fn a_copied_project_accepts_a_job_naming_the_id_it_had() {
    let e = env();
    let (_, tid, rev) = aired(&e);
    let old = project_id(&e);
    let dir = e.st.project_dir().unwrap();
    e.st.set_project_cloud_id(&dir, "a-new-id".into()).unwrap();
    let mut b = body(&e, &tid, &rev);
    b["project"] = json!(old);
    assert!(submit(&e, &b).is_ok());
}
