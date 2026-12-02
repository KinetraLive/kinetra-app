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

/// Checks what a pop-out would show; the reason in words when it can't.
pub fn check_spec(spec: &PopSpec) -> Result<(), String> {
    match spec {
        PopSpec::Page { route } if valid_route(route) => Ok(()),
        PopSpec::Page { .. } => Err("This page can't be popped out.".into()),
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
    fn titles_are_trimmed_capped_and_never_empty() {
        assert_eq!(clean_title("  Control \n"), "Control");
        assert_eq!(clean_title(""), "Kinetra");
        assert_eq!(clean_title("a\u{7}b"), "ab");
        assert_eq!(clean_title(&"x".repeat(200)).len(), POPOUT_TITLE_MAX);
    }
}
