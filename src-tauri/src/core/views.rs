//! Pop-out windows and saved views: the pure parts. A pop-out shows one of the app's pages, or one
//! of Control's parts for a screen, in its own window (`src-tauri/src/popouts.rs` creates them).
//! A saved view (`prefs.views`, per computer) is the main window's page and place plus the
//! pop-outs with theirs; opening one keeps the pop-outs it has (moved, not reloaded), opens the
//! missing ones and closes the rest (`plan_open`). Places name their display and are matched like
//! display outputs (the id, then the EDID key with the same size); a missing display puts the
//! window on the main window's display, fitted and offset (`resolve_place`). Plan:
//! kinetra-private docs/VIEWS_PLAN.md.

use std::collections::HashSet;

use crate::core::model::{
    DisplayInfo, DisplayRef, PopSpec, PopoutInfo, SavedView, ViewsPrefs, WindowPlace,
};

/// Most pop-out windows open at once (each is a WebView2 renderer process).
pub const POPOUTS_MAX: usize = 8;
/// A pop-out's title (the page's name) length cap, in characters.
pub const POPOUT_TITLE_MAX: usize = 80;

/// The app's pages a pop-out may show.
const PAGES: &[&str] = &[
    "/dashboard",
    "/templates",
    "/sources",
    "/screens",
    "/flows",
    "/polls",
    "/control",
];
/// Pages with an item id after them (`/screens/<id>`).
const ITEM_PAGES: &[&str] = &["/templates", "/screens", "/flows"];

/// An id in a route: what the project's ids look like (nanoid), nothing that could leave the
/// path.
fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Whether `route` is one of the app's pages (a path only: no query, no fragment).
pub fn valid_route(route: &str) -> bool {
    if PAGES.contains(&route) {
        return true;
    }
    ITEM_PAGES.iter().any(|p| {
        route
            .strip_prefix(p)
            .and_then(|rest| rest.strip_prefix('/'))
            .is_some_and(valid_id)
    })
}

/// A Control panel's screen, and the panel's path segment.
fn panel(spec: &PopSpec) -> Option<(&'static str, &str)> {
    match spec {
        PopSpec::Page { .. } => None,
        PopSpec::Monitor { screen } => Some(("monitor", screen)),
        PopSpec::Cues { screen } => Some(("cues", screen)),
        PopSpec::Layers { screen } => Some(("layers", screen)),
        PopSpec::Sources { screen } => Some(("sources", screen)),
    }
}

/// Checks what a pop-out would show; the reason in words when it can't.
pub fn check_spec(spec: &PopSpec) -> Result<(), String> {
    match (spec, panel(spec)) {
        (PopSpec::Page { route }, _) if valid_route(route) => Ok(()),
        (PopSpec::Page { .. }, _) => Err("This page can't be popped out.".into()),
        (_, Some((_, screen))) if valid_id(screen) => Ok(()),
        _ => Err("This screen can't be popped out.".into()),
    }
}

/// The app route a pop-out loads: the page, or `/pop/<panel>/<screen>` (checked first).
pub fn spec_route(spec: &PopSpec) -> String {
    match (spec, panel(spec)) {
        (PopSpec::Page { route }, _) => route.clone(),
        (_, Some((kind, screen))) => format!("/pop/{kind}/{screen}"),
        _ => "/control".into(),
    }
}

/// Most saved views, and their name length.
pub const VIEWS_MAX: usize = 16;
pub const VIEW_NAME_MAX: usize = 40;
/// A saved window's sides (physical px).
const SIDE: std::ops::RangeInclusive<u32> = 200..=16384;
const POS: std::ops::RangeInclusive<i32> = -16384..=16384;
/// How far each window that lost its display is offset from the previous one.
pub const FALLBACK_STEP: i32 = 32;

/// A window's outer rect in desktop coordinates (physical px).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

fn clean_text(s: &str, max: usize) -> String {
    s.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}

fn clamp_place(mut p: WindowPlace) -> WindowPlace {
    p.w = p.w.clamp(*SIDE.start(), *SIDE.end());
    p.h = p.h.clamp(*SIDE.start(), *SIDE.end());
    p.x = p.x.clamp(*POS.start(), *POS.end());
    p.y = p.y.clamp(*POS.start(), *POS.end());
    if let Some(d) = &mut p.display {
        d.id = d.id.chars().take(512).collect();
        d.edid_key = d.edid_key.chars().take(64).collect();
    }
    p
}

/// `prefs.views` as stored: ids unique and path-safe, names 1–40, pages and parts checked (bad
/// windows dropped, a bad main page becomes the dashboard), places clamped, ≤ 16 views of ≤ 8
/// pop-outs, the startup view one that exists.
pub fn clamp_views(v: ViewsPrefs) -> ViewsPrefs {
    let mut ids = HashSet::new();
    let list: Vec<SavedView> = v
        .list
        .into_iter()
        .filter_map(|mut sv| {
            if !valid_id(&sv.id) || !ids.insert(sv.id.clone()) {
                return None;
            }
            sv.name = clean_text(&sv.name, VIEW_NAME_MAX);
            if sv.name.is_empty() {
                return None;
            }
            if !valid_route(&sv.main.route) {
                sv.main.route = "/dashboard".into();
            }
            sv.main.place = clamp_place(sv.main.place);
            sv.windows = sv
                .windows
                .into_iter()
                .filter(|w| check_spec(&w.spec).is_ok())
                .take(POPOUTS_MAX)
                .map(|mut w| {
                    w.title = clean_title(&w.title);
                    w.place = clamp_place(w.place);
                    w
                })
                .collect();
            Some(sv)
        })
        .take(VIEWS_MAX)
        .collect();
    let startup = v.startup.filter(|id| list.iter().any(|s| &s.id == id));
    ViewsPrefs { list, startup }
}

/// How a saved place names this display.
pub fn display_ref(d: &DisplayInfo) -> DisplayRef {
    DisplayRef {
        id: d.id.clone(),
        edid_key: d.edid_key.clone(),
        w: d.width,
        h: d.height,
    }
}

/// The display a saved place names: the same id, else the same monitor (EDID key) at the same
/// size, as display outputs match.
fn find_display<'a>(r: &DisplayRef, ds: &'a [DisplayInfo]) -> Option<&'a DisplayInfo> {
    ds.iter().find(|d| d.id == r.id).or_else(|| {
        ds.iter().find(|d| {
            !r.edid_key.is_empty() && d.edid_key == r.edid_key && d.width == r.w && d.height == r.h
        })
    })
}

/// Where a saved window goes now, and whether it lost its display. A lost one goes onto
/// `fallback` (the main window's display; else the primary, else the first), fitted and kept
/// fully on it, offset by `n` × [`FALLBACK_STEP`] so lost windows don't stack exactly.
pub fn resolve_place(
    p: &WindowPlace,
    ds: &[DisplayInfo],
    fallback: Option<&DisplayInfo>,
    n: i32,
) -> (Rect, bool) {
    if let Some(d) = p.display.as_ref().and_then(|r| find_display(r, ds)) {
        let rect = Rect {
            x: d.x + p.x,
            y: d.y + p.y,
            w: p.w,
            h: p.h,
        };
        return (rect, false);
    }
    let d = fallback
        .or_else(|| ds.iter().find(|d| d.primary))
        .or_else(|| ds.first());
    let Some(d) = d else {
        return (
            Rect {
                x: p.x,
                y: p.y,
                w: p.w,
                h: p.h,
            },
            true,
        );
    };
    let w = p.w.min(d.width.max(1));
    let h = p.h.min(d.height.max(1));
    let room_x = i32::try_from(d.width - w).unwrap_or(0);
    let room_y = i32::try_from(d.height - h).unwrap_or(0);
    let step = FALLBACK_STEP.saturating_mul(n.max(0));
    let x = (p.x.clamp(0, room_x) + step).clamp(0, room_x);
    let y = (p.y.clamp(0, room_y) + step).clamp(0, room_y);
    (
        Rect {
            x: d.x + x,
            y: d.y + y,
            w,
            h,
        },
        true,
    )
}

/// A window's place for a saved view: the display holding its centre (else the one it overlaps
/// most, else none) and the rect relative to it.
pub fn place_of(r: Rect, ds: &[DisplayInfo], maximized: bool, fullscreen: bool) -> WindowPlace {
    let (cx, cy) = (
        i64::from(r.x) + i64::from(r.w) / 2,
        i64::from(r.y) + i64::from(r.h) / 2,
    );
    let inside = |d: &DisplayInfo| {
        cx >= i64::from(d.x)
            && cx < i64::from(d.x) + i64::from(d.width)
            && cy >= i64::from(d.y)
            && cy < i64::from(d.y) + i64::from(d.height)
    };
    let overlap = |d: &DisplayInfo| {
        let w = (i64::from(r.x) + i64::from(r.w)).min(i64::from(d.x) + i64::from(d.width))
            - i64::from(r.x).max(i64::from(d.x));
        let h = (i64::from(r.y) + i64::from(r.h)).min(i64::from(d.y) + i64::from(d.height))
            - i64::from(r.y).max(i64::from(d.y));
        w.max(0) * h.max(0)
    };
    let d = ds.iter().find(|d| inside(d)).or_else(|| {
        ds.iter()
            .filter(|d| overlap(d) > 0)
            .max_by_key(|d| overlap(d))
    });
    clamp_place(match d {
        Some(d) => WindowPlace {
            display: Some(display_ref(d)),
            x: r.x - d.x,
            y: r.y - d.y,
            w: r.w,
            h: r.h,
            maximized,
            fullscreen,
        },
        None => WindowPlace {
            display: None,
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            maximized,
            fullscreen,
        },
    })
}

/// What opening a view does with the open pop-outs.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct OpenPlan {
    /// Open pop-outs the view has (label, the view's window index): moved, not reloaded.
    pub keep: Vec<(String, usize)>,
    /// The view's windows to open (indices).
    pub open: Vec<usize>,
    /// Open pop-outs the view doesn't have.
    pub close: Vec<String>,
}

/// Matches the open pop-outs to a view's windows by what they show (each used once).
pub fn plan_open(current: &[PopoutInfo], view: &SavedView) -> OpenPlan {
    let mut used = vec![false; current.len()];
    let mut plan = OpenPlan::default();
    for (i, w) in view.windows.iter().enumerate() {
        match current
            .iter()
            .enumerate()
            .find(|(j, c)| !used[*j] && c.spec == w.spec)
        {
            Some((j, c)) => {
                used[j] = true;
                plan.keep.push((c.label.clone(), i));
            }
            None => plan.open.push(i),
        }
    }
    plan.close = current
        .iter()
        .zip(&used)
        .filter(|(_, u)| !**u)
        .map(|(c, _)| c.label.clone())
        .collect();
    plan
}

/// A window title from the page's name: trimmed, capped, never empty.
pub fn clean_title(title: &str) -> String {
    let t: String = title
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(POPOUT_TITLE_MAX)
        .collect();
    if t.trim().is_empty() {
        "Kinetra".into()
    } else {
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{MainPlace, SavedPopout};

    fn display(id: &str, edid: &str, x: i32, w: u32, h: u32, primary: bool) -> DisplayInfo {
        DisplayInfo {
            id: id.into(),
            name: id.into(),
            edid_key: edid.into(),
            x,
            y: 0,
            width: w,
            height: h,
            refresh_hz: 60,
            primary,
            has_main_window: false,
            scaled: false,
        }
    }
    fn place(d: Option<&DisplayInfo>, x: i32, y: i32, w: u32, h: u32) -> WindowPlace {
        WindowPlace {
            display: d.map(display_ref),
            x,
            y,
            w,
            h,
            maximized: false,
            fullscreen: false,
        }
    }
    fn page(route: &str) -> PopSpec {
        PopSpec::Page {
            route: route.into(),
        }
    }
    fn view(id: &str, windows: Vec<PopSpec>) -> SavedView {
        SavedView {
            id: id.into(),
            name: format!("View {id}"),
            main: MainPlace {
                route: "/control".into(),
                place: place(None, 0, 0, 1200, 800),
            },
            windows: windows
                .into_iter()
                .map(|spec| SavedPopout {
                    spec,
                    title: "T".into(),
                    place: place(None, 0, 0, 800, 600),
                })
                .collect(),
        }
    }

    #[test]
    fn views_are_clamped_as_stored() {
        let mut bad = view("v1", vec![page("/control"), page("/nope")]);
        bad.main.route = "/preferences".into();
        bad.main.place.w = 5;
        let mut many = view("v2", (0..12).map(|_| page("/sources")).collect());
        many.name = "  x".repeat(30);
        let v = clamp_views(ViewsPrefs {
            list: vec![
                bad,
                many,
                view("v1", vec![]),
                view("../x", vec![]),
                SavedView {
                    name: "   ".into(),
                    ..view("v3", vec![])
                },
            ],
            startup: Some("gone".into()),
        });
        assert_eq!(v.list.len(), 2);
        assert_eq!(v.list[0].main.route, "/dashboard");
        assert_eq!(v.list[0].main.place.w, 200);
        assert_eq!(v.list[0].windows.len(), 1);
        assert_eq!(v.list[1].windows.len(), POPOUTS_MAX);
        assert_eq!(v.list[1].name.chars().count(), VIEW_NAME_MAX);
        assert_eq!(v.startup, None);
        let kept = clamp_views(ViewsPrefs {
            list: vec![view("a", vec![])],
            startup: Some("a".into()),
        });
        assert_eq!(kept.startup.as_deref(), Some("a"));
    }

    #[test]
    fn places_find_their_display_by_id_then_by_monitor() {
        let left = display("L", "DEL-1", 0, 1920, 1080, true);
        let right = display("R", "DEL-2", 1920, 2560, 1440, false);
        let p = place(Some(&right), 100, 50, 800, 600);
        let (r, lost) = resolve_place(&p, &[left.clone(), right.clone()], None, 0);
        assert!(!lost);
        assert_eq!((r.x, r.y, r.w, r.h), (2020, 50, 800, 600));
        // The same monitor in another port: matched by EDID and size.
        let moved = display("R2", "DEL-2", -2560, 2560, 1440, false);
        let (r, lost) = resolve_place(&p, &[left.clone(), moved], None, 0);
        assert!(!lost);
        assert_eq!(r.x, -2460);
        // Gone: onto the fallback, fitted, kept on it, offset per lost window.
        let big = place(Some(&right), 2000, 1000, 2400, 1300);
        let (r, lost) = resolve_place(&big, std::slice::from_ref(&left), Some(&left), 0);
        assert!(lost);
        assert_eq!((r.x, r.y, r.w, r.h), (0, 0, 1920, 1080));
        let small = place(Some(&right), 2000, 1000, 800, 600);
        let (a, _) = resolve_place(&small, std::slice::from_ref(&left), Some(&left), 0);
        let (b, _) = resolve_place(&small, std::slice::from_ref(&left), Some(&left), 1);
        assert_eq!((a.x, a.y), (1120, 480));
        assert_eq!((b.x, b.y), (1120, 480));
        let (c, _) = resolve_place(
            &place(Some(&right), 10, 10, 800, 600),
            std::slice::from_ref(&left),
            Some(&left),
            2,
        );
        assert_eq!((c.x, c.y), (74, 74));
    }

    #[test]
    fn a_window_is_saved_on_the_display_holding_its_centre() {
        let left = display("L", "", 0, 1920, 1080, true);
        let right = display("R", "", 1920, 1920, 1080, false);
        let ds = [left, right];
        let p = place_of(
            Rect {
                x: 1800,
                y: 100,
                w: 800,
                h: 600,
            },
            &ds,
            true,
            false,
        );
        assert_eq!(p.display.as_ref().map(|d| d.id.as_str()), Some("R"));
        assert_eq!((p.x, p.y, p.maximized), (-120, 100, true));
        let off = place_of(
            Rect {
                x: 9000,
                y: 9000,
                w: 800,
                h: 600,
            },
            &ds,
            false,
            false,
        );
        assert_eq!(off.display, None);
    }

    #[test]
    fn opening_a_view_keeps_matching_pop_outs_and_closes_the_rest() {
        let open = |label: &str, spec: PopSpec| PopoutInfo {
            label: label.into(),
            spec,
            title: "T".into(),
        };
        let mon = PopSpec::Monitor {
            screen: "s1".into(),
        };
        let current = [
            open("pop-a", page("/sources")),
            open("pop-b", mon.clone()),
            open("pop-c", page("/sources")),
        ];
        let v = view("v", vec![mon.clone(), page("/sources"), page("/control")]);
        let plan = plan_open(&current, &v);
        assert_eq!(
            plan.keep,
            vec![("pop-b".to_string(), 0), ("pop-a".to_string(), 1)]
        );
        assert_eq!(plan.open, vec![2]);
        assert_eq!(plan.close, vec!["pop-c".to_string()]);
    }

    #[test]
    fn routes_are_the_apps_pages_only() {
        for ok in [
            "/control",
            "/dashboard",
            "/screens/abc_DEF-123",
            "/templates/t1",
            "/flows/f",
        ] {
            assert!(valid_route(ok), "{ok}");
        }
        for bad in [
            "",
            "/",
            "/preferences",
            "/settings",
            "/control/",
            "/sources/x",
            "/screens/",
            "/screens/a/b",
            "/screens/..",
            "/screens/a?b=1",
            "https://example.com/control",
            "/control#x",
            &format!("/screens/{}", "a".repeat(65)),
        ] {
            assert!(!valid_route(bad), "{bad}");
        }
        assert!(check_spec(&PopSpec::Page {
            route: "/control".into()
        })
        .is_ok());
        assert!(check_spec(&PopSpec::Page { route: "/x".into() }).is_err());
    }

    #[test]
    fn panels_are_routes_under_pop_with_a_checked_screen() {
        let m = PopSpec::Monitor {
            screen: "s1".into(),
        };
        assert!(check_spec(&m).is_ok());
        assert_eq!(spec_route(&m), "/pop/monitor/s1");
        assert_eq!(
            spec_route(&PopSpec::Layers {
                screen: "a_b-C".into()
            }),
            "/pop/layers/a_b-C"
        );
        assert_eq!(
            spec_route(&PopSpec::Cues { screen: "x".into() }),
            "/pop/cues/x"
        );
        assert_eq!(
            spec_route(&PopSpec::Sources { screen: "x".into() }),
            "/pop/sources/x"
        );
        for bad in ["", "../x", "a/b", "a?b"] {
            assert!(check_spec(&PopSpec::Sources { screen: bad.into() }).is_err());
        }
        assert_eq!(
            spec_route(&PopSpec::Page {
                route: "/flows".into()
            }),
            "/flows"
        );
    }

    #[test]
    fn titles_are_trimmed_capped_and_never_empty() {
        assert_eq!(clean_title("  Control \n"), "Control");
        assert_eq!(clean_title(""), "Kinetra");
        assert_eq!(clean_title("a\u{7}b"), "ab");
        assert_eq!(clean_title(&"x".repeat(200)).len(), POPOUT_TITLE_MAX);
    }
}
