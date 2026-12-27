//! `docs/control-api.fixture.json`: the protocol's constants and one real example of every message
//! and command, generated from this code. Clients (the Companion module) test against it, so a
//! protocol change shows up as a diff of that file. Regenerate with
//! `UPDATE_CONTROL_FIXTURE=1 cargo test control_api_fixture`.

use super::*;
use crate::core::control_api::commands::{ACTIONS, FEATURES, REFUSALS};
use crate::core::control_api::{close, CLIENTS_MAX, PROTOCOL, SUBPROTOCOL};
use crate::server::control as srv;

/// Every action with example arguments (screen / layer / flow ids are this test's; they are
/// replaced by readable placeholders in the file).
fn examples(
    e: &Env,
    timer: &str,
    cue: &str,
    source: &str,
    flow: &str,
) -> Vec<(&'static str, Value)> {
    let l1 = e.key("l1");
    let l2 = e.key("l2");
    let m1 = e.key("m1");
    vec![
        ("take", json!({"layer": l1})),
        ("clear", json!({"layer": l1})),
        ("toggle", json!({"layer": l1})),
        ("update", json!({"layer": l1})),
        (
            "set_fields",
            json!({"layer": l1, "values": {"name": "Ingrid Vale"}, "take": true}),
        ),
        ("run_cue", json!({"cue": cue})),
        ("go_next", json!({})),
        ("clear_screen", json!({"screen": e.screen})),
        ("clear_all", json!({})),
        ("panic", json!({})),
        ("source_step", json!({"source": source, "dir": "next"})),
        ("media", json!({"layer": m1, "op": "seek", "sec": 0.0})),
        (
            "set_level",
            json!({"layer": l1, "target": "opacity", "value": 0.5}),
        ),
        (
            "studio_take",
            json!({"screen": e.screen, "transition": "cut"}),
        ),
        ("timer", json!({"layer": l2, "field": timer, "op": "start"})),
        ("automation", json!({"off": "toggle"})),
        ("run_flow", json!({"flow": flow, "value": "Home 2–1"})),
    ]
}

#[test]
fn control_api_fixture() {
    let e = env();
    e.enable();
    add_audio_layer(&e);
    let tree0 = e.tree();
    let l2 = e.key("l2");
    let tid = tree0["layers"][&l2]["template"]
        .as_str()
        .unwrap()
        .to_string();
    let timer = tree0["templates"][&tid]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["type"] == "timer")
        .unwrap()["key"]
        .as_str()
        .unwrap()
        .to_string();
    let n = |id: &str, kind| FlowNode {
        id: id.into(),
        position: NodePos::default(),
        kind,
    };
    let flow = |name: &str, kind| {
        e.st.create_flow(NewFlow {
            name: name.into(),
            armed: true,
            retrigger: Retrigger::Restart,
            origin: None,
            nodes: vec![n("t", kind)],
            edges: vec![],
        })
        .unwrap()
        .flow
        .id
    };
    let cue = flow("Open", NodeKind::Cue { label: None });
    let close = flow("Close", NodeKind::Cue { label: None });
    let api_flow = flow("Goal", NodeKind::Rest {});
    let mut doc = e.st.create_source("Guests").unwrap();
    *doc.meta.kind.table_mut().unwrap().rows = ["Ingrid Vale", "Kari Nordmann"]
        .iter()
        .map(|v| Fields::from([("text".to_string(), v.to_string())]))
        .collect();
    let source = e.st.save_source(doc).unwrap().id;

    // Every example runs (Studio take needs Studio mode: refused with its own code here).
    let ex = examples(&e, &timer, &cue, &source, &api_flow);
    let actions: Vec<&str> = ex.iter().map(|(a, _)| *a).collect();
    assert_eq!(actions, ACTIONS, "one example per action, in ACTIONS order");
    for (action, args) in &ex {
        match e.cmd(action, args.clone()) {
            Ok(()) => {}
            Err(r) if *action == "studio_take" && r.code == "not_studio" => {}
            Err(r) => panic!("{action} {args}: {r:?}"),
        }
    }
    // Back to a calm state for the snapshot: nothing on air, automation on.
    e.cmd("clear_all", json!({})).unwrap();
    e.cmd("timer", json!({"layer": l2, "field": timer, "op": "reset"}))
        .unwrap();
    e.cmd("automation", json!({"off": false})).unwrap();
    std::thread::sleep(Duration::from_millis(50));

    let before = e.tree();
    let mut sub = e.st.live().as_run().subscribe(None);
    e.st.live().show(&e.screen, "l1").unwrap();
    let after = e.tree();
    // The as-run messages: the take above, then a subscription that missed it.
    let mut as_run: Value = serde_json::from_str(&sub.rx.try_recv().unwrap().json).unwrap();
    let run_id = e.st.live().as_run().run_id().to_string();
    let seq = as_run["seq"].as_u64().unwrap();
    let since = crate::core::as_run::Since {
        run_id: run_id.clone(),
        seq: seq - 1,
    };
    let (subscribed, _) = e.st.control_api_subscribe(Some(&since));
    let mut subscribed: Value = serde_json::from_str(&subscribed).unwrap();
    // Readable sequence numbers (the examples above made events too).
    as_run["seq"] = json!(1042);
    subscribed["next"] = json!(1043);
    for x in subscribed["on_air"].as_array_mut().unwrap() {
        x["seq"] = json!(1042);
    }
    let outputs = {
        use crate::core::as_run::{browser_output, Output};
        let dl = Output {
            id: "o_dl1".into(),
            name: "DeckLink Duo 2 (1)".into(),
            kind: "decklink",
            screen: Some(e.screen.clone()),
            delay_us: Some(80_000),
        };
        json!({"t": "outputs", "at_us": 0, "outputs": [dl, browser_output()]})
    };
    let project_id = e.st.project_cloud_id().and_then(|(_, id)| id).unwrap();
    let ops = state::diff(&before, &after);

    let mut welcome = e.st.control_api_welcome();
    welcome["now"] = json!(1_792_000_000_000u64);
    welcome["version"] = json!("1.0.0");
    let commands: Vec<Value> = ex
        .iter()
        .enumerate()
        .map(|(i, (a, args))| {
            json!({"t": "command", "corr": format!("c{}", i + 1), "action": a, "args": args})
        })
        .collect();
    let refusals: serde_json::Map<String, Value> = REFUSALS
        .iter()
        .map(|(c, s)| (c.to_string(), json!(s)))
        .collect();
    let fixture = json!({
        "about": "Generated by `cargo test control_api_fixture` (src-tauri/src/core/control_api/tests/fixture.rs) from the Control API's code; regenerate with UPDATE_CONTROL_FIXTURE=1. The contract for clients such as the Companion module: protocol constants, limits, close codes, refusal codes with their REST status, and real messages (ids replaced by readable placeholders: screen s1main01ab, layers <screen>.l1 lower third, .l2 scoreboard, .m1 audio; source guests0001; cue cue0000001; API call flow goal000001). docs/CONTROL_API.md describes them.",
        "protocol": PROTOCOL,
        "subprotocol": SUBPROTOCOL,
        "features": FEATURES,
        "actions": ACTIONS,
        "limits": {
            "clients": CLIENTS_MAX,
            "helloWaitMs": srv::HELLO_WAIT.as_millis() as u64,
            "commandsWaiting": srv::QUEUE_MAX,
            "commandsPerSecond": srv::COMMANDS_PER_SEC,
            "clientMessageBytes": srv::CLIENT_MSG_MAX,
            "authFailuresPerMinute": srv::AUTH_FAILURES_MAX,
            "diffGapMs": crate::core::control_api::feed::DIFF_GAP.as_millis() as u64,
            "keepaliveSeconds": crate::server::PING_INTERVAL.as_secs(),
            "asRunKeepSeconds": crate::core::as_run::KEEP.as_secs(),
            "asRunKeepMax": crate::core::as_run::KEEP_MAX,
        },
        "closeCodes": {
            "goingAway": close::GOING_AWAY,
            "badMessage": close::BAD_MESSAGE,
            "tokenChanged": close::TOKEN_CHANGED,
            "disconnected": close::DISCONNECTED,
            "clientLimit": close::CLIENT_LIMIT,
            "turnedOff": close::TURNED_OFF,
        },
        "refusals": refusals,
        "guard": {"origin": 403, "token": 401, "disabled": 503, "rate_limited": 429, "busy": 503},
        "messages": {
            "hello": {"t": "hello", "protocol": PROTOCOL, "client": "companion-module-kinetra-graphics/1.0.0"},
            "welcome": welcome,
            "snapshot": {"t": "snapshot", "seq": 0, "state": before},
            "diff": {"t": "diff", "seq": 1, "cause": "c1", "ops": ops},
            "commands": commands,
            "resultOk": {"t": "result", "corr": "c1", "ok": true},
            "resultRefused": {"t": "result", "corr": "c2", "ok": false, "code": "not_found", "message": "That graphic doesn't exist."},
            "resync": {"t": "resync"},
            "subscribe": {"t": "subscribe", "stream": "as_run", "since": {"run_id": run_id, "seq": 1041}},
            "subscribed": subscribed,
            "asRun": as_run,
            "outputs": outputs,
            "clock": {"t": "clock", "corr": "k1"},
            "clockReply": {"t": "clock", "corr": "k1", "at_us": 0, "mono_us": 0},
        },
        "render": render_fixture(),
    });

    // Readable, stable placeholders for the random ids, then keys sorted again (maps were
    // ordered by the random ids) and times pinned.
    let mut text = serde_json::to_string(&fixture).unwrap();
    let lt = tree0["layers"][e.key("l1")]["template"]
        .as_str()
        .unwrap()
        .to_string();
    for (from, to) in [
        (e.screen.as_str(), "s1main01ab"),
        (source.as_str(), "guests0001"),
        (cue.as_str(), "cue0000001"),
        (close.as_str(), "cue0000002"),
        (api_flow.as_str(), "goal000001"),
        (tid.as_str(), "scoreboard"),
        (lt.as_str(), "lowerthird"),
        (run_id.as_str(), "k7Q2mX0a1b"),
        (project_id.as_str(), "01938f2a-6b1c-7d3e-8f40-5a6b7c8d9e0f"),
    ] {
        text = text.replace(from, to);
    }
    let mut v: Value = serde_json::from_str(&text).unwrap();
    stabilize(&mut v, None);
    let mut text = serde_json::to_string_pretty(&v).unwrap();
    text.push('\n');

    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/control-api.fixture.json");
    if std::env::var("UPDATE_CONTROL_FIXTURE").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &text).unwrap();
    }
    let have = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        have == text,
        "docs/control-api.fixture.json is out of date: UPDATE_CONTROL_FIXTURE=1 cargo test control_api_fixture"
    );
}

/// Sorts every object's keys and pins media playback times (`playback.at`), as-run times and
/// template revisions, so the file doesn't change between runs. Only values of the pinned kind are
/// replaced: a revision is a string and a time a number, so a key that merely shares the name
/// (the `template_rev` refusal's HTTP status, 409) stays as it is.
fn stabilize(v: &mut Value, key: Option<&str>) {
    match v {
        Value::Object(m) => {
            let mut entries: Vec<(String, Value)> = std::mem::take(m).into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            for (k, mut x) in entries {
                if key == Some("playback") && k == "at" {
                    x = json!(1_792_000_000_000u64);
                }
                // As-run times and revisions differ per run (and per font build).
                match k.as_str() {
                    "at_us" if x.is_u64() => x = json!(1_792_000_000_123_456u64),
                    "mono_us" if x.is_u64() => x = json!(81_234_567_890u64),
                    "template_rev" if x.is_string() => x = json!("9f2c41e07ab35d1c"),
                    _ => {}
                }
                stabilize(&mut x, Some(&k));
                m.insert(k, x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| stabilize(x, key)),
        _ => {}
    }
}

#[test]
fn stabilize_pins_revisions_and_times_but_keeps_statuses_with_the_same_name() {
    let mut v = json!({
        "as_run": {"template_rev": "0123456789abcdef", "at_us": 5, "mono_us": 6},
        "refusals": {"template_rev": 409, "at_us": "text"},
    });
    stabilize(&mut v, None);
    assert_eq!(v["as_run"]["template_rev"], json!("9f2c41e07ab35d1c"));
    assert_eq!(v["as_run"]["at_us"], json!(1_792_000_000_123_456u64));
    assert_eq!(v["as_run"]["mono_us"], json!(81_234_567_890u64));
    assert_eq!(v["refusals"]["template_rev"], json!(409));
    assert_eq!(v["refusals"]["at_us"], json!("text"));
}

#[test]
fn the_fixture_lists_every_render_refusal_with_its_status() {
    let mut v = json!({ "render": render_fixture() });
    stabilize(&mut v, None);
    for (code, status) in crate::core::render_jobs::REFUSALS {
        assert_eq!(v["render"]["refusals"][*code], json!(*status), "{code}");
    }
}

/// The render routes (`core::render_jobs`, `server::control::render`): the feature, routes,
/// limits, refusals and the frame stream's messages.
fn render_fixture() -> Value {
    use crate::core::render_jobs::{
        end_json, error_json, hold_json, warning_json, EndInfo, Rate, Size, CLIENT_JOB_MAX,
        DISK_CHECK, IN_FLIGHT_MAX, JOBS_KEPT, MIN_FREE_BYTES, QUEUE_MAX, REFUSALS, SIZE_MAX,
        STEADY,
    };
    let info = EndInfo {
        rate: Rate { num: 25, den: 1 },
        size: Size {
            width: 1920,
            height: 1080,
        },
        template: "lowerthird".into(),
        template_rev: "9f2c41e05b7d3a18".into(),
    };
    let parse = |t: String| serde_json::from_str::<Value>(&t).unwrap();
    let mut end = parse(end_json(250, &info));
    end["kinetra"] = json!("1.0.0");
    let refusals: serde_json::Map<String, Value> = REFUSALS
        .iter()
        .map(|(c, s)| (c.to_string(), json!(s)))
        .collect();
    let job = "r_7f3a0c91d2";
    let client_job = "20261218-201503/g17";
    json!({
        "feature": "render",
        "routes": {
            "submit": "POST /api/render",
            "list": "GET /api/render",
            "job": "GET /api/render/{job}",
            "cancel": "DELETE /api/render/{job}",
            "frames": "GET /api/render/{job}/frames (WebSocket)",
        },
        "limits": {
            "framesInFlight": IN_FLIGHT_MAX,
            "jobsWaiting": QUEUE_MAX,
            "jobsKept": JOBS_KEPT,
            "minFreeBytes": MIN_FREE_BYTES,
            "diskCheckSeconds": DISK_CHECK.as_secs(),
            "steadySeconds": STEADY.as_secs(),
            "sizeMax": {"width": SIZE_MAX.0, "height": SIZE_MAX.1},
            "clientJobChars": CLIENT_JOB_MAX,
            "bodyBytes": srv::render::BODY_MAX,
        },
        "refusals": refusals,
        "jobErrors": ["stream", "disk_full", "failed", "invalid", "unsupported"],
        "messages": {
            "job": {
                "client_job": client_job,
                "project": "01938f2a-6b1c-7d3e-8f40-5a6b7c8d9e0f",
                "screen": "s1main01ab",
                "layer": "s1main01ab.l1",
                "template": "lowerthird",
                "template_rev": "9f2c41e05b7d3a18",
                "rate": {"num": 25, "den": 1},
                "size": {"width": 1920, "height": 1080},
                "first_frame_us": 12000,
                "start_at_us": 1_792_000_000_123_456u64,
                "frames": {"from": 0, "to": null},
                "events": [
                    {"t_us": 0, "kind": "in", "variant": "default", "opacity": 100,
                     "values": {"name": "Ingrid Vale", "title": "Host"}},
                    {"t_us": 4_200_000, "kind": "update", "variant": "default", "opacity": 100,
                     "values": {"name": "Ingrid Vale", "title": "Host, Nordlys Live"}},
                    {"t_us": 9_000_000, "kind": "out"}
                ],
            },
            "accepted": {"job": job, "client_job": client_job, "state": "queued", "frames_done": 0},
            "jobDone": {"job": job, "client_job": client_job, "state": "done", "frames_done": 250, "frames": 250},
            "jobFailed": {"job": job, "client_job": client_job, "state": "failed", "frames_done": 112,
                          "error": {"code": "stream", "message": "The frame stream closed before the job ended."}},
            "list": {"jobs": [{"job": job, "client_job": client_job, "state": "rendering", "frames_done": 40}]},
            "hold": parse(hold_json(250)),
            "warning": parse(warning_json(112, "The font \"ibm-plex-sans\" has changed since the show; today's version is used.")),
            "end": end,
            "error": parse(error_json("disk_full", "Less than 1 GB is free on the drive Kinetra renders on. Free some space and try again.")),
            "ack": {"t": "ack", "frame": 17},
            "render": {"t": "render", "at_us": 1_792_000_009_000_000u64, "job": job, "client_job": client_job, "state": "done", "frames_done": 250, "frames": 250},
        },
    })
}
