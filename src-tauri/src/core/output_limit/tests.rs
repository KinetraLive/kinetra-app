use serde_json::json;

use super::*;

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

fn on(list: &[OutputConfig]) -> Vec<&str> {
    list.iter()
        .filter(|c| c.enabled)
        .map(|c| c.id.as_str())
        .collect()
}

#[test]
fn limits_per_plan() {
    assert_eq!(
        Tier::of(true).limit(),
        8,
        "Pro, the trial, Team, Enterprise"
    );
    assert_eq!(
        Tier::of(false).limit(),
        1,
        "Free, every account, old and new"
    );
    assert_eq!(FREE_OUTPUTS, 1);
    assert_eq!(PAID_OUTPUTS, 8);
    assert!(Tier::of(false).is_free());
    assert!(!Tier::of(true).is_free());
}

#[test]
fn free_runs_one_output_and_names_it() {
    // The rest of these tests use other limits: `admit` works the same at any limit.
    for kind in ["display", "ndi"] {
        let before = vec![out("a", "display", true), out("b", kind, false)];
        let mut after = before.clone();
        after[1].enabled = true;
        assert_eq!(
            admit(&before, &mut after, FREE_OUTPUTS),
            vec!["b"],
            "{kind}"
        );
        assert_eq!(on(&after), vec!["a"]);
        assert_eq!(running_names(&after), vec!["a"]);
    }
    // At launch the first in the list starts.
    let mut start = vec![
        out("a", "ndi", true),
        out("b", "display", true),
        out("c", "display", true),
    ];
    assert_eq!(admit(&[], &mut start, FREE_OUTPUTS), vec!["b", "c"]);
    // A fill and its key are one output, and DeckLink doesn't count.
    let mut pair = vec![
        out("f", "display", true),
        key("k", "f", true),
        out("x", "decklink", true),
    ];
    assert!(admit(&[], &mut pair, FREE_OUTPUTS).is_empty());
    assert_eq!(running_names(&pair), vec!["f"]);
}

#[test]
fn only_outputs_that_are_on_count() {
    let list = vec![
        out("a", "display", true),
        out("b", "ndi", true),
        out("c", "display", false),
        out("d", "ndi", false),
    ];
    assert_eq!(used(&list), 2);
}

#[test]
fn a_fill_and_its_key_count_as_one() {
    let list = vec![out("f", "display", true), key("k", "f", true)];
    assert_eq!(used(&list), 1);
    // A key whose fill is off shows alone: it counts.
    let list = vec![out("f", "display", false), key("k", "f", true)];
    assert_eq!(used(&list), 1);
    // A key with no fill.
    let mut k = key("k", "f", true);
    k.key_of = None;
    assert_eq!(used(&[k]), 1);
}

#[test]
fn decklink_outputs_dont_count_while_experimental() {
    const { assert!(!DECKLINK_COUNTS) };
    let list = vec![
        out("a", "display", true),
        out("b", "ndi", true),
        out("c", "decklink", true),
        out("d", "decklink", true),
    ];
    assert_eq!(used(&list), 2);
    let mut after = list.clone();
    after.push(out("e", "decklink", true));
    assert!(
        admit(&list, &mut after, 2).is_empty(),
        "a DeckLink output turns on at the limit"
    );
}

#[test]
fn turning_on_above_the_limit_is_refused_for_display_and_ndi() {
    for kind in ["display", "ndi"] {
        let before = vec![
            out("a", "display", true),
            out("b", "ndi", true),
            out("c", kind, false),
        ];
        let mut after = before.clone();
        after[2].enabled = true;
        assert_eq!(admit(&before, &mut after, 2), vec!["c"], "{kind}");
        assert_eq!(on(&after), vec!["a", "b"]);
    }
}

#[test]
fn turning_on_within_the_limit_is_fine() {
    let before = vec![out("a", "display", true), out("b", "ndi", false)];
    let mut after = before.clone();
    after[1].enabled = true;
    assert!(admit(&before, &mut after, 2).is_empty());
    assert_eq!(on(&after), vec!["a", "b"]);
}

#[test]
fn several_turned_on_at_once_start_in_list_order() {
    // Settings import or auto-start: nothing was on before.
    let mut after = vec![
        out("a", "ndi", true),
        out("b", "display", true),
        out("x", "decklink", true),
        out("c", "display", true),
        out("d", "ndi", true),
    ];
    assert_eq!(admit(&[], &mut after, 2), vec!["c", "d"]);
    assert_eq!(
        on(&after),
        vec!["a", "b", "x"],
        "DeckLink starts: it doesn't count"
    );
}

#[test]
fn outputs_that_were_on_stay_on_above_the_limit() {
    // A trial ended, or Pro lapsed, with four outputs running: nothing stops.
    let before: Vec<_> = ["a", "b", "c", "d"]
        .iter()
        .map(|id| out(id, "display", true))
        .collect();
    let mut after = before.clone();
    assert!(admit(&before, &mut after, 2).is_empty());
    assert_eq!(used(&after), 4);
    // A fifth is refused, and so is a new one after turning one off while still above.
    after.push(out("e", "ndi", true));
    assert_eq!(admit(&before, &mut after, 2), vec!["e"]);
    let mut fewer = before.clone();
    fewer[0].enabled = false;
    fewer.push(out("e", "ndi", true));
    assert_eq!(
        admit(&before, &mut fewer, 2),
        vec!["e"],
        "3 still on, the limit is 2"
    );
}

#[test]
fn a_key_for_a_fill_that_is_on_fits_at_the_limit() {
    let before = vec![
        out("a", "ndi", true),
        out("f", "display", true),
        key("k", "f", false),
    ];
    let mut after = before.clone();
    after[2].enabled = true;
    assert!(admit(&before, &mut after, 2).is_empty());
    assert_eq!(used(&after), 2);
}

#[test]
fn a_fill_and_key_turned_on_together_take_one_place() {
    let before = vec![
        out("a", "ndi", true),
        out("f", "display", false),
        key("k", "f", false),
    ];
    let mut after = before.clone();
    after[1].enabled = true;
    after[2].enabled = true;
    assert!(admit(&before, &mut after, 2).is_empty());
    assert_eq!(on(&after), vec!["a", "f", "k"]);
    // At the limit both are refused: a key alone isn't what was asked for.
    let before = vec![
        out("a", "ndi", true),
        out("b", "ndi", true),
        out("f", "display", false),
        key("k", "f", false),
    ];
    let mut after = before.clone();
    after[2].enabled = true;
    after[3].enabled = true;
    assert_eq!(admit(&before, &mut after, 2), vec!["f", "k"]);
}

#[test]
fn a_fill_for_a_key_that_shows_alone_fits_at_the_limit() {
    // The key counted alone; with its fill on, the pair still counts one.
    let before = vec![
        out("a", "ndi", true),
        out("f", "display", false),
        key("k", "f", true),
    ];
    let mut after = before.clone();
    after[1].enabled = true;
    assert!(admit(&before, &mut after, 2).is_empty());
    assert_eq!(used(&after), 2);
}

#[test]
fn turning_off_or_editing_is_never_refused() {
    let before = vec![
        out("a", "display", true),
        out("b", "display", true),
        out("c", "ndi", true),
    ];
    let mut after = before.clone();
    after[0].name = "Renamed".into();
    after[2].enabled = false;
    assert!(admit(&before, &mut after, 2).is_empty());
    assert_eq!(on(&after), vec!["a", "b"]);
}
