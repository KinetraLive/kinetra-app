//! The as-run stream through the hub: events per change, Studio's Program-only rule, replay and
//! gaps, Clear all, and the template revision.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use super::*;
use crate::core::live::{FieldDef, LiveState};
use crate::core::live_hub::{LiveHub, StudioAction};
use crate::core::model::PreviewAfterTake;
use crate::core::protocol::{TakeTransition, TakeTransitionKind};

/// A hub with the test screen and a user screen `main` (layers `a`, `b` of template `lt`),
/// recording on.
fn hub(studio: bool) -> LiveHub {
    let mut live = LiveState::with_test_screen();
    let mut main = live.screens[0].clone();
    main.info.id = "main".into();
    main.info.name = "Main".into();
    let mut def = (*main.layers[0].template).clone();
    def.template_id = Some(Arc::from("lt"));
    main.layers[0].template = Arc::new(def);
    main.layers[0].id = "a".into();
    main.layers[0].name = "Guest".into();
    let mut b = main.layers[0].clone();
    b.id = "b".into();
    b.name = "Host".into();
    b.z = 1;
    main.layers.push(b);
    live.screens.push(main);
    live.studio = studio;
    let hub = LiveHub::new(live);
    hub.set_as_run(true);
    hub
}

fn next(rx: &mut tokio::sync::broadcast::Receiver<Arc<Item>>) -> Option<Value> {
    rx.try_recv()
        .ok()
        .map(|i| serde_json::from_str(&i.json).unwrap())
}

fn all(rx: &mut tokio::sync::broadcast::Receiver<Arc<Item>>) -> Vec<Value> {
    std::iter::from_fn(|| next(rx)).collect()
}

#[test]
fn two_takes_10_ms_apart_are_two_in_events_10_ms_apart() {
    let hub = hub(false);
    let mut sub = hub.as_run().subscribe(None);
    hub.show("main", "a").unwrap();
    std::thread::sleep(Duration::from_millis(10));
    hub.show("main", "b").unwrap();
    let ev = all(&mut sub.rx);
    assert_eq!(ev.len(), 2, "{ev:?}");
    assert_eq!(
        (ev[0]["kind"].as_str(), ev[1]["kind"].as_str()),
        (Some("in"), Some("in"))
    );
    assert_eq!(
        (ev[0]["layer"].as_str(), ev[1]["layer"].as_str()),
        (Some("main.a"), Some("main.b"))
    );
    assert_eq!(
        (ev[0]["seq"].as_u64(), ev[1]["seq"].as_u64()),
        (Some(1), Some(2))
    );
    let at = ev[1]["at_us"].as_u64().unwrap() - ev[0]["at_us"].as_u64().unwrap();
    let mono = ev[1]["mono_us"].as_u64().unwrap() - ev[0]["mono_us"].as_u64().unwrap();
    assert!((10_000..60_000).contains(&mono), "mono {mono}");
    assert!(at.abs_diff(mono) < 2_000, "wall {at} vs mono {mono}");
    let a = &ev[0];
    assert_eq!(a["t"], "as_run");
    assert_eq!(a["screen"], "main");
    assert_eq!(a["layer_name"], "Guest");
    assert_eq!(a["template"], "lt");
    assert_eq!(a["template_rev"].as_str().map(str::len), Some(16));
    assert_eq!(a["opacity"], 100);
    assert!(a["anim_ms"].is_null());
    assert_eq!(a["cause"], "operator");
    assert_eq!(
        a["values"]["name"],
        hub.layer_view("main", "a").unwrap().fields["name"]
    );
}

#[test]
fn an_edit_on_air_is_one_update_with_every_value_and_a_clear_is_out() {
    let hub = hub(false);
    hub.show("main", "a").unwrap();
    let mut sub = hub.as_run().subscribe(None);
    let mut f = hub.layer_view("main", "a").unwrap().fields;
    f.insert("name".into(), "Ingrid Vale".into());
    hub.set_fields("main", "a", f.clone()).unwrap();
    // The same values again: nothing.
    hub.set_fields("main", "a", f.clone()).unwrap();
    hub.hide("main", "a").unwrap();
    let ev = all(&mut sub.rx);
    let kinds: Vec<&str> = ev.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["update", "out"]);
    assert_eq!(ev[0]["values"]["name"], "Ingrid Vale");
    assert_eq!(
        ev[0]["values"].as_object().unwrap().len(),
        f.len(),
        "the full values"
    );
    assert_eq!(
        ev[1]["values"]["name"], "Ingrid Vale",
        "out says what went out"
    );
}

#[test]
fn clock_fields_are_left_out_of_values() {
    let mut live = LiveState::with_test_screen();
    let mut def = (*live.screens[0].layers[0].template).clone();
    def.fields.push(FieldDef {
        key: "time".into(),
        label: "Time".into(),
        kind: FieldType::Clock,
        default: "HH:mm".into(),
        ..Default::default()
    });
    live.screens[0].layers[0]
        .fields
        .insert("time".into(), "HH:mm".into());
    live.screens[0].layers[0].template = Arc::new(def);
    live.screens[0].info.id = "main".into();
    let hub = LiveHub::new(live);
    hub.set_as_run(true);
    let layer = hub.screen_view("main").unwrap().layers[0].id.clone();
    let mut sub = hub.as_run().subscribe(None);
    hub.show("main", &layer).unwrap();
    let ev = next(&mut sub.rx).unwrap();
    assert!(ev["values"].get("time").is_none(), "{ev}");
    assert!(ev["values"].get("name").is_some());
    assert!(
        ev.get("template").is_none(),
        "the built-in test template has no id"
    );
}

#[test]
fn studio_preview_sends_nothing_and_the_take_sends_in_with_programs_values() {
    let hub = hub(true);
    let mut sub = hub.as_run().subscribe(None);
    hub.studio_op(
        "main",
        StudioAction::Cue {
            layer_id: "a",
            visible: Some(true),
        },
    )
    .unwrap();
    assert!(
        next(&mut sub.rx).is_none(),
        "a cue into Preview is not on air"
    );
    let cut = TakeTransition {
        kind: TakeTransitionKind::Cut,
        ms: 300,
    };
    hub.studio_op(
        "main",
        StudioAction::Take {
            transition: cut,
            after: PreviewAfterTake::Keep,
        },
    )
    .unwrap();
    let ev = all(&mut sub.rx);
    assert_eq!(ev.len(), 1, "{ev:?}");
    assert_eq!(ev[0]["kind"], "in");
    assert_eq!(ev[0]["layer"], "main.a");
    let program = hub.layer_view("main", "a").unwrap();
    assert!(program.on_air);
    for (k, v) in &program.fields {
        assert_eq!(ev[0]["values"][k], v.as_str());
    }
}

#[test]
fn since_replays_exactly_the_missed_events() {
    let hub = hub(false);
    hub.show("main", "a").unwrap(); // 1
    let run = hub.as_run().run_id().to_string();
    hub.show("main", "b").unwrap(); // 2
    hub.hide("main", "a").unwrap(); // 3
    let sub = hub.as_run().subscribe(Some(&Since {
        run_id: run.clone(),
        seq: 1,
    }));
    assert!(!sub.gap);
    assert_eq!(sub.next, 4);
    let seqs: Vec<u64> = sub
        .replay
        .iter()
        .map(|i| {
            serde_json::from_str::<Value>(&i.json).unwrap()["seq"]
                .as_u64()
                .unwrap()
        })
        .collect();
    assert_eq!(seqs, [2, 3]);
    // What is on air now, as `in` entries with their original time.
    assert_eq!(sub.on_air.len(), 1);
    assert_eq!(sub.on_air[0].layer, "main.b");
    assert_eq!(sub.on_air[0].kind, Kind::In);
    assert_eq!(sub.on_air[0].seq, 2);

    // Up to date: nothing replayed. From the future: a gap.
    let sub = hub.as_run().subscribe(Some(&Since {
        run_id: run.clone(),
        seq: 3,
    }));
    assert!(!sub.gap && sub.replay.is_empty());
    let sub = hub.as_run().subscribe(Some(&Since {
        run_id: run,
        seq: 9,
    }));
    assert!(sub.gap && sub.replay.is_empty());
}

#[test]
fn events_past_the_buffer_are_a_gap() {
    let hub = hub(false);
    let run = hub.as_run().run_id().to_string();
    for _ in 0..=KEEP_MAX / 2 {
        hub.show("main", "a").unwrap();
        hub.hide("main", "a").unwrap();
    }
    assert_eq!(hub.as_run().held(), KEEP_MAX);
    let sub = hub.as_run().subscribe(Some(&Since {
        run_id: run.clone(),
        seq: 1,
    }));
    assert!(sub.gap);
    assert!(sub.replay.is_empty());
    // The newest ones are still there.
    let last = sub.next - 1;
    let sub = hub.as_run().subscribe(Some(&Since {
        run_id: run,
        seq: last - 5,
    }));
    assert!(!sub.gap);
    assert_eq!(sub.replay.len(), 5);
}

#[test]
fn a_restart_has_a_new_run_id_and_an_old_one_is_a_gap_even_when_its_seq_exists() {
    let first = hub(false);
    first.show("main", "a").unwrap();
    let old = first.as_run().run_id().to_string();
    drop(first);
    let second = hub(false);
    assert_ne!(second.as_run().run_id(), old);
    let id = second.as_run().run_id();
    assert!((6..=16).contains(&id.len()));
    assert!(id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
    second.show("main", "a").unwrap();
    second.show("main", "b").unwrap();
    let sub = second.as_run().subscribe(Some(&Since {
        run_id: old,
        seq: 1,
    }));
    assert!(sub.gap);
    assert!(sub.replay.is_empty());
}

#[test]
fn clear_all_sends_out_with_cause_clear_all_for_every_layer_on_air() {
    let hub = hub(false);
    hub.show("main", "a").unwrap();
    hub.show("main", "b").unwrap();
    hub.show("test", "test").ok();
    let mut sub = hub.as_run().subscribe(None);
    hub.panic();
    let ev = all(&mut sub.rx);
    let outs: Vec<(&str, &str)> = ev
        .iter()
        .map(|e| (e["layer"].as_str().unwrap(), e["cause"].as_str().unwrap()))
        .collect();
    assert_eq!(outs, [("main.a", "clear_all"), ("main.b", "clear_all")]);
    assert!(ev.iter().all(|e| e["kind"] == "out"));
    // The animated clear keeps the cause of whoever sent it.
    hub.show("main", "a").unwrap();
    let _api = cause_scope(Cause::Api);
    hub.clear("main").unwrap();
    let ev = all(&mut sub.rx);
    assert_eq!(ev.last().unwrap()["cause"], "api");
    assert_eq!(ev.last().unwrap()["kind"], "out");
}

#[test]
fn a_deleted_screen_is_gone_and_a_closed_project_is_out() {
    let hub = hub(false);
    hub.show("main", "a").unwrap();
    let mut sub = hub.as_run().subscribe(None);
    assert!(hub.remove_screen("main"));
    let ev = all(&mut sub.rx);
    assert_eq!(ev.len(), 1);
    assert_eq!(
        (ev[0]["kind"].as_str(), ev[0]["layer"].as_str()),
        (Some("gone"), Some("main.a"))
    );

    let hub = self::hub(false);
    hub.show("main", "b").unwrap();
    let mut sub = hub.as_run().subscribe(None);
    hub.reset(LiveState::with_test_screen());
    let ev = all(&mut sub.rx);
    assert_eq!(ev.len(), 1);
    assert_eq!(
        (ev[0]["kind"].as_str(), ev[0]["cause"].as_str()),
        (Some("out"), Some("other"))
    );
}

#[test]
fn off_records_nothing_and_on_starts_with_what_is_on_air() {
    let hub = hub(false);
    hub.set_as_run(false);
    hub.show("main", "a").unwrap();
    assert_eq!(hub.as_run().held(), 0);
    hub.set_as_run(true);
    let sub = hub.as_run().subscribe(None);
    assert_eq!(sub.on_air.len(), 1, "already on air");
    assert_eq!(sub.on_air[0].seq, 0);
    assert_eq!(sub.next, 1);
}

#[test]
fn a_subscriber_that_falls_behind_resumes_from_the_buffer() {
    let hub = hub(false);
    let sub = hub.as_run().subscribe(None);
    hub.show("main", "a").unwrap();
    hub.hide("main", "a").unwrap();
    let (missed, _rx) = hub.as_run().resume(sub.last_idx).unwrap();
    assert_eq!(missed.len(), 2);
    let (missed, _rx) = hub.as_run().resume(missed[1].idx).unwrap();
    assert!(missed.is_empty());
}

#[test]
fn outputs_changes_are_sent_in_order_with_the_events_and_replayed() {
    let hub = hub(false);
    let run = hub.as_run().run_id().to_string();
    let mut sub = hub.as_run().subscribe(None);
    hub.show("main", "a").unwrap();
    hub.as_run().set_outputs(vec![browser_output()]);
    hub.as_run().set_outputs(vec![browser_output()]); // unchanged: nothing
    hub.show("main", "b").unwrap();
    let ev = all(&mut sub.rx);
    let ts: Vec<&str> = ev.iter().map(|e| e["t"].as_str().unwrap()).collect();
    assert_eq!(ts, ["as_run", "outputs", "as_run"]);
    assert_eq!(ev[1]["outputs"][0]["kind"], "browser");
    assert!(ev[1]["outputs"][0]["delay_us"].is_null());
    let replay = hub
        .as_run()
        .subscribe(Some(&Since {
            run_id: run,
            seq: 1,
        }))
        .replay;
    assert_eq!(
        replay.len(),
        2,
        "the outputs message after seq 1, then seq 2"
    );
}

#[test]
fn frames_us_rounds_exact_rates() {
    use crate::core::frame_out::FrameRate;
    assert_eq!(frames_us(4, FrameRate::R50), 80_000);
    assert_eq!(frames_us(1, FrameRate::R25), 40_000);
    assert_eq!(frames_us(1, FrameRate::R59_94), 16_683);
    assert_eq!(frames_us(1, FrameRate { num: 60, den: 1 }), 16_667);
}

// ---- Template revision ----

fn def() -> TemplateDef {
    TemplateDef {
        template_id: Some(Arc::from("lt")),
        html: "<div class=\"r\">{{name}}</div>".into(),
        css: ".r { font-family: \"Barlow\", sans-serif; color: var(--c); }".into(),
        motion_css: String::new(),
        fields: vec![FieldDef {
            key: "name".into(),
            label: "Name".into(),
            ..Default::default()
        }],
        design: None,
    }
}

fn vars(c: &str) -> Fields {
    [("c".to_string(), c.to_string())].into_iter().collect()
}

fn fonts_v1(slug: &str) -> Option<[u8; 32]> {
    Some([slug.len() as u8; 32])
}

#[test]
fn template_rev_follows_the_css_the_variables_and_the_font_files() {
    let base = template_rev(&def(), &vars("#ff0000"), &fonts_v1).unwrap();
    assert_eq!(base.len(), 16);
    assert_eq!(
        template_rev(&def(), &vars("#ff0000"), &fonts_v1).unwrap(),
        base
    );

    let mut css = def();
    css.css.push_str(" .r { margin: 0; }");
    assert_ne!(
        template_rev(&css, &vars("#ff0000"), &fonts_v1).unwrap(),
        base,
        "CSS"
    );

    assert_ne!(
        template_rev(&def(), &vars("#00ff00"), &fonts_v1).unwrap(),
        base,
        "a style variable"
    );

    let barlow_v2 = |slug: &str| -> Option<[u8; 32]> {
        Some(if slug == "barlow" {
            [9; 32]
        } else {
            [slug.len() as u8; 32]
        })
    };
    assert_ne!(
        template_rev(&def(), &vars("#ff0000"), &barlow_v2).unwrap(),
        base,
        "a font file it uses"
    );
    let other_font_v2 = |slug: &str| -> Option<[u8; 32]> {
        Some(if slug == "archivo" {
            [9; 32]
        } else {
            [slug.len() as u8; 32]
        })
    };
    assert_eq!(
        template_rev(&def(), &vars("#ff0000"), &other_font_v2).unwrap(),
        base,
        "a font it doesn't use"
    );

    // Another template changing doesn't touch this one's revision (nothing of it is hashed);
    // another template id is another revision.
    let mut other = def();
    other.template_id = Some(Arc::from("other"));
    assert_ne!(
        template_rev(&other, &vars("#ff0000"), &fonts_v1).unwrap(),
        base
    );
    other.html.push_str("<b></b>");
    assert_eq!(
        template_rev(&def(), &vars("#ff0000"), &fonts_v1).unwrap(),
        base
    );

    let mut none = def();
    none.template_id = None;
    assert!(template_rev(&none, &vars("#ff0000"), &fonts_v1).is_none());
}

#[test]
fn a_template_edited_on_air_is_an_update_with_a_new_revision() {
    let hub = hub(false);
    hub.show("main", "a").unwrap();
    let mut sub = hub.as_run().subscribe(None);
    let before = sub.on_air[0].template_rev.clone().unwrap();
    // Another layer of another template changing doesn't touch it.
    hub.with_layer_for_test("main", "b", |l| {
        let mut d = (*l.template).clone();
        d.css.push_str(" .x{}");
        l.template = Arc::new(d);
    });
    hub.show("main", "a").ok();
    assert!(all(&mut sub.rx).iter().all(|e| e["layer"] != "main.a"));
    hub.with_layer_for_test("main", "a", |l| {
        let mut d = (*l.template).clone();
        d.css.push_str(" .y{}");
        l.template = Arc::new(d);
    });
    let ev = all(&mut sub.rx);
    assert_eq!(ev.len(), 1, "{ev:?}");
    assert_eq!(ev[0]["kind"], "update");
    assert_ne!(ev[0]["template_rev"].as_str().unwrap(), before);
}
