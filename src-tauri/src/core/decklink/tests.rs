//! DeckLink outputs, pure part: the mode table, the plan, auto-start and alpha.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::core::model::{
    DeckLinkOutputSettings, OutputBackground, OutputDisplayRef, OutputMode, OutputState,
};
use crate::core::outputs::{clamp_outputs, status_on_air};

fn dl(id: &str, device: Option<&str>, screen: &str) -> OutputConfig {
    OutputConfig {
        id: id.into(),
        kind: OutputKind::DeckLink,
        name: format!("SDI {id}"),
        enabled: true,
        display: OutputDisplayRef::default(),
        screen_id: Some(screen.into()),
        mode: OutputMode::Fill,
        background: OutputBackground::Black,
        key_of: None,
        always_on_top: false,
        audio: None,
        ndi: None,
        decklink: Some(DeckLinkOutputSettings {
            device: device.map(str::to_string),
            device_name: device.map(|d| format!("DeckLink {d}")),
            ..DeckLinkOutputSettings::default()
        }),
    }
}

fn screens() -> HashMap<String, (u32, u32)> {
    HashMap::from([
        ("main".to_string(), (1920, 1080)),
        ("square".to_string(), (1080, 1080)),
    ])
}

#[test]
fn every_mode_has_a_unique_code_and_matching_numbers() {
    let mut codes = HashSet::new();
    for m in DeckLinkMode::ALL {
        assert!(codes.insert(m.code()), "{m:?}");
        assert_eq!(DeckLinkMode::from_code(m.code()), Some(m));
        // The serde name is the label.
        assert_eq!(
            serde_json::to_value(m).unwrap(),
            serde_json::Value::String(m.label().into())
        );
        let (w, h) = m.size();
        assert!(m.label().starts_with(&h.to_string()), "{m:?}");
        assert!(w * 9 == h * 16, "{m:?} is 16:9");
        let per = m.captures_per_frame();
        assert_eq!(per, if m.interlaced() { 2 } else { 1 });
        // Capture rate = per × frame rate (as rationals).
        let (f, c) = (m.frame_rate(), m.capture_rate());
        assert_eq!(
            u64::from(c.num) * u64::from(f.den),
            u64::from(per) * u64::from(f.num) * u64::from(c.den),
            "{m:?}"
        );
    }
    assert_eq!(DeckLinkMode::Hd1080i50.code(), u32::from_be_bytes(*b"Hi50"));
    assert_eq!(DeckLinkMode::from_code(0), None);
    assert_eq!(DeckLinkMode::Hd1080i5994.frame_rate(), FrameRate::R29_97);
    assert_eq!(DeckLinkMode::Hd1080i5994.capture_rate(), FrameRate::R59_94);
}

#[test]
fn new_outputs_default_to_1080i50_in_europe_else_1080i59_94() {
    assert_eq!(default_mode(Some("NO")), DeckLinkMode::Hd1080i50);
    assert_eq!(default_mode(Some("US")), DeckLinkMode::Hd1080i5994);
    assert_eq!(default_mode(None), DeckLinkMode::Hd1080i5994);
}

#[test]
fn a_planned_output_captures_the_screen_at_the_mode_size() {
    let server = ServerState::Running { port: 7771 };
    let sc = screens();
    let project = Some(PlanProject {
        server: &server,
        screens: &sc,
    });
    let mut a = dl("a", Some("dev-1"), "main");
    a.decklink.as_mut().unwrap().mode = DeckLinkMode::Hd720p50;
    let b = dl("b", Some("dev-2"), "square");
    let (plans, statuses) = plan_decklink(&[a, b], project, true);
    assert_eq!(plans.len(), 2);
    assert_eq!(
        plans[0].url,
        "http://127.0.0.1:7771/screen/main?output=a&bg=none&audio=0&cap=1"
    );
    assert_eq!((plans[0].width(), plans[0].height()), (1280, 720));
    assert_eq!(plans[0].device, "dev-1");
    assert_eq!(plans[0].device_name, "DeckLink dev-1");
    // Fill only is composited on black.
    assert_eq!(plans[0].alpha, AlphaMode::Premultiplied);
    assert_eq!(statuses.len(), 2);
    assert_eq!(statuses[0].1.state, OutputState::Showing);
    assert!(
        !statuses[0].1.decklink.unwrap().letterboxed,
        "16:9 into 16:9"
    );
    assert!(statuses[1].1.decklink.unwrap().letterboxed, "1:1 into 16:9");
}

#[test]
fn outputs_without_a_device_project_or_screen_say_why() {
    let server = ServerState::Running { port: 7771 };
    let sc = screens();
    let project = Some(PlanProject {
        server: &server,
        screens: &sc,
    });
    let mut off = dl("off", Some("d"), "main");
    off.enabled = false;
    let configs = [dl("none", None, "main"), dl("gone", Some("d"), "nope"), off];
    let (plans, st) = plan_decklink(&configs, project, true);
    assert!(plans.is_empty());
    assert_eq!(st[0].1.state, OutputState::Failed);
    assert_eq!(st[0].1.message.as_deref(), Some(NO_DEVICE));
    assert_eq!(st[1].1.state, OutputState::ScreenMissing);
    assert_eq!(st[2].1.state, OutputState::Off);
    // Every DeckLink status carries `decklink`; only playing ones count as on air.
    assert!(st.iter().all(|(_, s)| s.decklink.is_some()));
    assert!(st.iter().all(|(_, s)| !status_on_air(s)));

    let (plans, st) = plan_decklink(&configs[..1], None, true);
    assert!(plans.is_empty());
    assert_eq!(st[0].1.state, OutputState::NoProject);
}

#[test]
fn a_playing_output_is_on_air() {
    let server = ServerState::Running { port: 1 };
    let sc = screens();
    let (_, st) = plan_decklink(
        &[dl("a", Some("d"), "main")],
        Some(PlanProject {
            server: &server,
            screens: &sc,
        }),
        true,
    );
    assert!(status_on_air(&st[0].1));
}

#[test]
fn stable_builds_play_no_decklink_output_and_say_why() {
    let server = ServerState::Running { port: 1 };
    let sc = screens();
    let project = Some(PlanProject {
        server: &server,
        screens: &sc,
    });
    let mut off = dl("b", Some("e"), "main");
    off.enabled = false;
    let configs = [dl("a", Some("d"), "main"), off];
    // Canary: plays.
    let (plans, st) = plan_decklink(&configs, project, true);
    assert_eq!(plans.len(), 1);
    assert_eq!(st[0].1.state, OutputState::Showing);
    // Stable: nothing plays, nothing is on air, the enabled one says why, the other stays off.
    let (plans, st) = plan_decklink(&configs, project, false);
    assert!(plans.is_empty());
    assert_eq!(st[0].1.state, OutputState::Failed);
    assert_eq!(st[0].1.message.as_deref(), Some(DECKLINK_CANARY_ONLY));
    assert!(!status_on_air(&st[0].1));
    assert_eq!(st[1].1.state, OutputState::Off);
    // The build's own answer follows its channel.
    assert_eq!(OFFERED, crate::core::model::CANARY_BUILD);
}

#[test]
fn keyers_get_the_alpha_the_output_asks_for() {
    assert_eq!(
        alpha_for(DeckLinkKeying::None, false),
        AlphaMode::Premultiplied
    );
    assert_eq!(
        alpha_for(DeckLinkKeying::None, true),
        AlphaMode::Premultiplied
    );
    assert_eq!(
        alpha_for(DeckLinkKeying::External, false),
        AlphaMode::Straight
    );
    assert_eq!(
        alpha_for(DeckLinkKeying::Internal, false),
        AlphaMode::Straight
    );
    assert_eq!(
        alpha_for(DeckLinkKeying::External, true),
        AlphaMode::Premultiplied
    );
}

#[test]
fn outputs_without_auto_start_come_up_stopped() {
    let mut a = dl("a", Some("d1"), "main");
    a.decklink.as_mut().unwrap().auto_start = true;
    let b = dl("b", Some("d2"), "main");
    let mut list = vec![a, b];
    stop_unless_auto_start(&mut list);
    assert!(list[0].enabled);
    assert!(!list[1].enabled);
}

#[test]
fn clamping_keeps_four_one_per_device_and_clean_settings() {
    let mut list: Vec<OutputConfig> = (0..6)
        .map(|i| dl(&format!("o{i}"), Some(&format!("dev-{i}")), "main"))
        .collect();
    // A second output on dev-0 is turned off.
    list[1].decklink.as_mut().unwrap().device = Some("dev-0".into());
    list[2].display.id = "should-go".into();
    list[2].ndi = Some(Default::default());
    list[2].decklink.as_mut().unwrap().device_name = Some("  \u{7}Card  ".into());
    let out = clamp_outputs(list);
    assert_eq!(out.len(), DECKLINK_OUTPUTS_MAX_FOR_TESTS);
    assert!(out[0].enabled);
    assert!(!out[1].enabled, "one output per device");
    assert!(out[2].display.id.is_empty());
    assert!(out[2].ndi.is_none());
    assert_eq!(
        out[2].decklink.as_ref().unwrap().device_name.as_deref(),
        Some("Card")
    );
    // A missing settings block gets the defaults.
    let mut bare = dl("x", None, "main");
    bare.decklink = None;
    let out = clamp_outputs(vec![bare]);
    assert_eq!(
        out[0].decklink.as_ref().unwrap(),
        &DeckLinkOutputSettings::default()
    );
}

const DECKLINK_OUTPUTS_MAX_FOR_TESTS: usize = crate::core::model::DECKLINK_OUTPUTS_MAX;

#[test]
fn settings_parse_with_defaults_and_unknown_modes_drop_the_output() {
    let s: DeckLinkOutputSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(s, DeckLinkOutputSettings::default());
    assert_eq!(s.key_level, 255);
    let s: DeckLinkOutputSettings = serde_json::from_str(
        r#"{"device":"x","mode":"2160p59.94","keying":"internal","keyLevel":128,"premultiplied":true,"autoStart":true}"#,
    )
    .unwrap();
    assert_eq!(s.mode, DeckLinkMode::Uhd2160p5994);
    assert_eq!(s.keying, DeckLinkKeying::Internal);
    assert_eq!(s.key_level, 128);
    assert!(s.auto_start);
    assert!(serde_json::from_str::<DeckLinkOutputSettings>(r#"{"mode":"1080p24"}"#).is_err());
}

#[test]
fn the_memory_budget_is_per_resolution_and_output_count() {
    use DeckLinkMode::*;
    // The owner's numbers (2026-12-17).
    assert_eq!(memory_budget_mb(Hd1080i50, 1), Some(350.0));
    assert_eq!(memory_budget_mb(Hd720p5994, 1), Some(350.0));
    assert_eq!(memory_budget_mb(Hd1080p50, 2), Some(500.0));
    assert_eq!(memory_budget_mb(Hd1080p50, 4), Some(800.0));
    assert_eq!(memory_budget_mb(Uhd2160p50, 1), Some(750.0));
    assert_eq!(memory_budget_mb(Uhd2160p25, 2), Some(1250.0));
    // Not set: a third 2160p output (not measured), and nothing to measure.
    assert_eq!(memory_budget_mb(Uhd2160p50, 3), None);
    assert_eq!(memory_budget_mb(Hd1080p50, 0), None);
}
