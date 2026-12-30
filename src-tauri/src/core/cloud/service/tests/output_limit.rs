//! The plan's output limit with real licenses (`core::output_limit`): Free 1 (every account),
//! paid plans 8, only checked when an output is turned on; outputs held back at launch never
//! change what the user set up.

use serde_json::json;

use super::*;
use crate::core::model::{OutputConfig, OutputLimitView, OutputRefusal, Prefs};

fn trial() -> LicenseClaims {
    claims("trial", &[CORE_APP, PRO_AI])
}

fn with(e: &Env, c: LicenseClaims) {
    e.signed_in();
    e.reply("/v1/license/activate", vec![token_reply(c)]);
    e.sync();
}

fn out(id: &str, kind: &str, on: bool) -> OutputConfig {
    serde_json::from_value(json!({"id": id, "kind": kind, "name": id, "enabled": on}))
        .expect("an output")
}

fn key(id: &str, of: &str, on: bool) -> OutputConfig {
    serde_json::from_value(
        json!({"id": id, "kind": "display", "name": id, "enabled": on, "mode": "key", "keyOf": of}),
    )
    .expect("a key output")
}

fn set(e: &Env, outputs: Vec<OutputConfig>) -> Vec<String> {
    let p = e.st.set_prefs(Prefs {
        outputs,
        ..e.st.prefs()
    });
    on(&p.outputs)
}

/// Turns output `id` on (the Preferences switch), returns what's on after.
fn turn_on(e: &Env, id: &str) -> Vec<String> {
    let mut list = e.st.prefs().outputs;
    list.iter_mut()
        .filter(|c| c.id == id)
        .for_each(|c| c.enabled = true);
    set(e, list)
}

fn turn_off(e: &Env, id: &str) -> Vec<String> {
    let mut list = e.st.prefs().outputs;
    list.iter_mut()
        .filter(|c| c.id == id)
        .for_each(|c| c.enabled = false);
    set(e, list)
}

fn on(list: &[OutputConfig]) -> Vec<String> {
    list.iter()
        .filter(|c| c.enabled)
        .map(|c| c.id.clone())
        .collect()
}

fn view(e: &Env) -> OutputLimitView {
    e.st.output_limit_view()
}

fn refused(e: &Env) -> Vec<(String, OutputRefusal)> {
    view(e)
        .refused
        .into_iter()
        .map(|r| (r.id, r.reason))
        .collect()
}

/// What prefs.json says is on, once written.
fn saved_on(e: &Env) -> Vec<String> {
    e.st.flush_all();
    let text = std::fs::read_to_string(e.st.config_dir().join("prefs.json")).expect("prefs.json");
    let file: Value = serde_json::from_str(&text).expect("json");
    file["outputs"]
        .as_array()
        .expect("outputs")
        .iter()
        .filter(|c| c["enabled"] == json!(true))
        .map(|c| c["id"].as_str().expect("id").to_string())
        .collect()
}

/// Kinetra opening with `outputs` saved: prefs as loaded, then the limit before anything starts.
fn launch(e: &Env, outputs: Vec<OutputConfig>) {
    e.st.put_outputs_for_tests(outputs);
    e.st.outputs_start_limit();
}

#[test]
fn free_runs_one_output_and_names_it_when_another_is_turned_on() {
    for kind in ["display", "ndi"] {
        let e = env();
        with(&e, free());
        set(&e, vec![out("a", "display", true), out("b", kind, false)]);
        let v = view(&e);
        assert_eq!(
            (v.used, v.limit, v.free, v.upgrade_to),
            (1, 1, true, Some(8)),
            "{kind}"
        );
        assert_eq!(turn_on(&e, "b"), ["a"], "a second {kind} output");
        assert_eq!(refused(&e), [("b".to_string(), OutputRefusal::TurnOn)]);
        // The message names what runs, so it's easy to switch; nothing is switched off for them.
        assert_eq!(view(&e).running, ["a"]);
        assert_eq!(on(&e.st.prefs().outputs), ["a"]);
        // Turning it off makes room; the note goes with the next change.
        turn_off(&e, "a");
        assert!(refused(&e).is_empty());
        assert_eq!(turn_on(&e, "b"), ["b"]);
        assert_eq!(view(&e).running, ["b"]);
    }
    // No license at all is Free too.
    let e = env();
    set(&e, vec![out("a", "display", true), out("b", "ndi", false)]);
    assert_eq!(turn_on(&e, "b"), ["a"]);
    // Setting up more than the limit is fine: only what's on counts.
    let many: Vec<_> = (0..6)
        .map(|i| out(&format!("o{i}"), "display", false))
        .collect();
    assert!(set(&e, many).is_empty());
    assert_eq!(e.st.prefs().outputs.len(), 6);
}

#[test]
fn decklink_outputs_and_key_pairs_dont_take_a_place() {
    let e = env();
    with(&e, free());
    set(
        &e,
        vec![
            out("f", "display", true),
            key("k", "f", false),
            out("d", "decklink", false),
            out("d2", "decklink", false),
        ],
    );
    assert_eq!(turn_on(&e, "k"), ["f", "k"], "the key of a fill that's on");
    assert_eq!(
        turn_on(&e, "d"),
        ["f", "k", "d"],
        "DeckLink while experimental"
    );
    assert_eq!(turn_on(&e, "d2"), ["f", "k", "d", "d2"]);
    assert_eq!(view(&e).used, 1);
    assert_eq!(view(&e).running, ["f"]);
}

#[test]
fn pro_and_the_trial_run_eight() {
    for (plan, c) in [("pro", pro()), ("trial", trial())] {
        let e = env();
        with(&e, c);
        let all: Vec<_> = (0..4)
            .map(|i| out(&format!("d{i}"), "display", true))
            .chain((0..4).map(|i| out(&format!("n{i}"), "ndi", true)))
            .chain([out("x", "ndi", false)])
            .collect();
        assert_eq!(set(&e, all).len(), 8, "{plan}");
        let v = view(&e);
        assert_eq!(
            (v.used, v.limit, v.free, v.upgrade_to),
            (8, 8, false, None),
            "{plan}"
        );
        assert_eq!(turn_on(&e, "x").len(), 8, "a ninth is refused ({plan})");
    }
}

#[test]
fn a_trial_ending_never_stops_running_outputs() {
    let e = env();
    with(&e, trial());
    let four: Vec<_> = (0..4)
        .map(|i| out(&format!("o{i}"), "display", true))
        .collect();
    set(&e, [four, vec![out("x", "ndi", false)]].concat());
    // The trial ends: the refresh puts this computer on Free.
    e.reply("/v1/license/refresh", vec![token_reply(free())]);
    e.sync();
    wait_until("Free applied", || !e.pro_ok());
    assert_eq!(
        on(&e.st.prefs().outputs),
        ["o0", "o1", "o2", "o3"],
        "nothing stops"
    );
    let v = view(&e);
    assert_eq!((v.used, v.limit), (4, 1));
    // A new one is refused, also after turning one off (3 still on).
    assert_eq!(turn_on(&e, "x"), ["o0", "o1", "o2", "o3"]);
    turn_off(&e, "o0");
    assert_eq!(turn_on(&e, "o0"), ["o1", "o2", "o3"]);
    // Upgrading lifts it at once.
    e.reply("/v1/license/refresh", vec![token_reply(pro())]);
    e.sync();
    assert_eq!(turn_on(&e, "x"), ["o1", "o2", "o3", "x"]);
}

#[test]
fn a_paying_customer_offline_keeps_eight_while_the_saved_license_is_valid() {
    // No internet, or our server down: both are a failed refresh. The saved token decides:
    // full access for 30 days after the last refresh, reduced for 14 more (Pro's limits kept),
    // then Free. Every restart evaluates the saved token on this computer.
    let e = env();
    with(&e, pro());
    let saved: Vec<_> = (0..9)
        .map(|i| out(&format!("o{i}"), "display", true))
        .collect();
    e.st.cloud_service()
        .set_test_env("http://127.0.0.1:9", e.secrets.clone(), MACHINE);
    assert!(!e.sync());
    for (day, status) in [
        (1, "active"),
        (29, "active"),
        (31, "reduced"),
        (43, "reduced"),
    ] {
        e.st.cloud_service().set_test_now(T0 + day * DAY);
        e.restart();
        assert_eq!(e.st.license_view().status, status, "day {day}");
        launch(&e, saved.clone());
        assert_eq!(
            on(&e.st.prefs().outputs).len(),
            8,
            "day {day}: 8 start after a restart"
        );
        assert_eq!(view(&e).limit, 8, "day {day}");
    }
    // Offline too long: Free. What runs keeps running; a new one is refused.
    e.st.cloud_service().set_test_now(T0 + 45 * DAY);
    e.restart();
    assert!(!e.pro_ok());
    assert_eq!(on(&e.st.prefs().outputs).len(), 8, "nothing stops");
    assert_eq!(view(&e).limit, 1);
    assert_eq!(turn_on(&e, "o8").len(), 8);
    // The next launch on Free starts the first only.
    launch(&e, saved);
    assert_eq!(on(&e.st.prefs().outputs), ["o0"]);
}

#[test]
fn starting_above_the_limit_starts_the_first_and_changes_nothing_saved() {
    let e = env();
    with(&e, free());
    launch(
        &e,
        vec![
            out("a", "ndi", true),
            out("dl", "decklink", true),
            out("b", "display", true),
            out("c", "display", true),
            out("off", "display", false),
        ],
    );
    assert_eq!(
        on(&e.st.prefs().outputs),
        ["a", "dl"],
        "the first starts, DeckLink too"
    );
    assert_eq!(
        refused(&e),
        [
            ("b".to_string(), OutputRefusal::Start),
            ("c".to_string(), OutputRefusal::Start),
        ]
    );
    assert_eq!(e.st.held_outputs(), ["b", "c"]);
    // Nothing the user set up changed: the saved settings still start them.
    assert_eq!(saved_on(&e), ["a", "dl", "b", "c"]);
    assert_eq!(on(&e.st.prefs_as_saved().outputs), ["a", "dl", "b", "c"]);
    // Other changes keep it that way.
    let mut list = e.st.prefs().outputs;
    list[4].name = "Renamed".into();
    set(&e, list);
    assert_eq!(saved_on(&e), ["a", "dl", "b", "c"]);
    // Turning one on while "a" runs: refused, naming "a"; still saved on.
    assert_eq!(turn_on(&e, "b"), ["a", "dl"]);
    assert_eq!(view(&e).running, ["a"]);
    assert_eq!(saved_on(&e), ["a", "dl", "b", "c"]);
    // Switching: turn "a" off, then "b" on.
    turn_off(&e, "a");
    assert_eq!(turn_on(&e, "b"), ["dl", "b"]);
    assert_eq!(e.st.held_outputs(), ["c"]);
    assert_eq!(refused(&e), [("c".to_string(), OutputRefusal::Start)]);
    assert_eq!(saved_on(&e), ["dl", "b", "c"]);
    // Removing a held output removes it.
    let list: Vec<_> =
        e.st.prefs()
            .outputs
            .into_iter()
            .filter(|c| c.id != "c")
            .collect();
    set(&e, list);
    assert!(e.st.held_outputs().is_empty());
    assert!(refused(&e).is_empty());
    // Within the limit nothing is held.
    let e = env();
    with(&e, free());
    launch(&e, vec![out("a", "ndi", true), out("b", "display", false)]);
    assert_eq!(on(&e.st.prefs().outputs), ["a"]);
    assert!(refused(&e).is_empty());
    assert!(e.st.held_outputs().is_empty());
}

#[test]
fn an_upgrade_while_running_starts_nothing_by_itself() {
    let e = env();
    with(&e, free());
    launch(
        &e,
        vec![
            out("a", "display", true),
            out("b", "ndi", true),
            out("c", "display", true),
        ],
    );
    assert_eq!(on(&e.st.prefs().outputs), ["a"]);
    // Upgrade while Kinetra runs.
    e.reply("/v1/license/refresh", vec![token_reply(pro())]);
    e.sync();
    assert!(e.pro_ok());
    assert_eq!(on(&e.st.prefs().outputs), ["a"], "nothing starts by itself");
    let v = view(&e);
    assert_eq!((v.limit, v.free), (8, false));
    assert_eq!(v.refused.len(), 2, "still listed as not started");
    // Other changes don't start them either.
    let mut list = e.st.prefs().outputs;
    list[0].name = "Program".into();
    set(&e, list);
    assert_eq!(on(&e.st.prefs().outputs), ["a"]);
    // They start when the user turns them on…
    assert_eq!(turn_on(&e, "b"), ["a", "b"]);
    // …or the next time Kinetra opens: still saved on.
    assert_eq!(saved_on(&e), ["a", "b", "c"]);
}

#[test]
fn turning_every_output_off_forgets_the_held_ones() {
    let e = env();
    with(&e, free());
    launch(&e, vec![out("a", "display", true), out("b", "ndi", true)]);
    assert_eq!(e.st.held_outputs(), ["b"]);
    e.st.all_outputs_off();
    assert!(e.st.held_outputs().is_empty());
    assert!(saved_on(&e).is_empty());
}

#[test]
fn settings_import_and_every_other_path_go_through_the_limit() {
    // Importing settings sets prefs like Preferences does: what it turns on is admitted in list
    // order.
    let e = env();
    with(&e, free());
    let imported: Vec<_> = (0..4)
        .map(|i| out(&format!("o{i}"), "display", true))
        .collect();
    assert_eq!(set(&e, imported), ["o0"]);
    assert_eq!(refused(&e).len(), 3);
}
