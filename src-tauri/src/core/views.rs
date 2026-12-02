//! Pop-out windows and (later) saved views: the pure checks. A pop-out shows one of the app's
//! pages in its own window (`src-tauri/src/popouts.rs` creates them). Plan: kinetra-private
//! docs/VIEWS_PLAN.md.

use crate::core::model::PopSpec;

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
