//! No browser inside Kinetra's windows, in release builds: no Inspect, no browser right-click
//! menu (Back, Reload, Save as, Print), no browser shortcuts (F12, Ctrl+Shift+I/J/C, F5,
//! Ctrl+R, Ctrl+P, view source, find, zoom). Debug builds keep the developer tools.
//!
//! One plugin applies it to every webview Kinetra creates (main, Preferences, pop-outs, output
//! and identify windows), so a new window can't miss it:
//! - [`GUARD_JS`] (`lockdown.js`), injected natively into every frame: a right-click outside
//!   text fields and selected text shows no menu. Kinetra's own menus still get the event. On
//!   macOS this is all that's needed: WKWebView has no browser shortcuts of its own, and its
//!   inspector only exists when Tauri's `devtools` feature is compiled in (never: a test checks).
//! - Windows (`webview2::lock_down`): developer tools and browser shortcut keys off in WebView2's
//!   settings (the keys still reach the page, so Kinetra's own F1–F12 and Ctrl+P work), and its
//!   menu filtered by [`menu_plan`]: text fields keep undo, redo, cut, copy, paste and select
//!   all; selected text keeps Copy; anything else shows none.

use tauri::plugin::{Builder, TauriPlugin};

/// The injected right-click guard.
pub const GUARD_JS: &str = include_str!("lockdown.js");

/// Locked down in release builds only.
pub const LOCKED: bool = !cfg!(debug_assertions);

/// The edit commands a text field's right-click menu keeps (WebView2's item names).
pub const EDIT_ITEMS: &[&str] = &[
    "undo",
    "redo",
    "cut",
    "copy",
    "paste",
    "pasteAndMatchStyle",
    "selectAll",
];

/// The plugin that locks every webview down (a no-op in debug builds).
pub fn plugin() -> TauriPlugin<tauri::Wry> {
    let b = Builder::new("kinetra-lockdown");
    if !LOCKED {
        return b.build();
    }
    b.js_init_script_on_all_frames(GUARD_JS)
        .on_webview_ready(|w| crate::webview2::lock_down(&w))
        .build()
}

/// Which of a right-click menu's `items` (name, is a separator) to keep, in order; `None` shows
/// no menu. Separators stay only between kept items.
pub fn menu_plan(editable: bool, selection: bool, items: &[(String, bool)]) -> Option<Vec<usize>> {
    let allowed: &[&str] = if editable {
        EDIT_ITEMS
    } else if selection {
        &["copy"]
    } else {
        return None;
    };
    let mut keep = Vec::new();
    let mut separator = None;
    for (i, (name, is_separator)) in items.iter().enumerate() {
        if *is_separator {
            if !keep.is_empty() {
                separator = Some(i);
            }
            continue;
        }
        if allowed.contains(&name.as_str()) {
            if let Some(s) = separator.take() {
                keep.push(s);
            }
            keep.push(i);
        }
    }
    (!keep.is_empty()).then_some(keep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(names: &[&str]) -> Vec<(String, bool)> {
        names.iter().map(|n| (n.to_string(), *n == "-")).collect()
    }

    fn kept(editable: bool, selection: bool, names: &[&str]) -> Option<Vec<String>> {
        let items = menu(names);
        menu_plan(editable, selection, &items)
            .map(|keep| keep.into_iter().map(|i| items[i].0.clone()).collect())
    }

    #[test]
    fn a_right_click_outside_text_shows_no_browser_menu() {
        let page = [
            "back",
            "forward",
            "reload",
            "-",
            "saveAs",
            "print",
            "share",
            "-",
            "inspectElement",
        ];
        assert_eq!(kept(false, false, &page), None);
        // Nothing allowed in it: no menu either.
        assert_eq!(kept(true, false, &["reload", "-", "inspectElement"]), None);
    }

    #[test]
    fn selected_text_keeps_copy_only() {
        let sel = ["copy", "-", "searchWeb", "print", "-", "inspectElement"];
        assert_eq!(kept(false, true, &sel), Some(vec!["copy".to_string()]));
    }

    #[test]
    fn a_text_field_keeps_its_edit_commands_and_nothing_of_the_browser() {
        let field = [
            "emoji",
            "-",
            "undo",
            "redo",
            "-",
            "cut",
            "copy",
            "paste",
            "pasteAndMatchStyle",
            "-",
            "selectAll",
            "-",
            "spellCheck",
            "writingDirection",
            "-",
            "reload",
            "inspectElement",
        ];
        assert_eq!(
            kept(true, false, &field).unwrap(),
            [
                "undo",
                "redo",
                "-",
                "cut",
                "copy",
                "paste",
                "pasteAndMatchStyle",
                "-",
                "selectAll"
            ]
        );
    }

    #[test]
    fn the_guard_blocks_the_menu_outside_text_and_selections() {
        assert!(GUARD_JS.contains("\"contextmenu\""));
        assert!(GUARD_JS.contains("e.preventDefault()"));
        assert!(GUARD_JS.contains("HTMLTextAreaElement"));
    }

    #[test]
    fn only_release_builds_are_locked_down() {
        assert_eq!(LOCKED, !cfg!(debug_assertions));
    }

    /// Developer tools never reach a release build: Tauri's `devtools` feature stays off, no
    /// window config turns them on, nothing opens them, and every window gets the lockdown.
    #[test]
    fn release_builds_have_no_developer_tools_and_every_window_is_locked_down() {
        let cargo = include_str!("../Cargo.toml");
        let tauri = cargo
            .lines()
            .find(|l| l.trim_start().starts_with("tauri ="))
            .expect("the tauri dependency");
        assert!(!tauri.contains("devtools"), "{tauri}");
        for conf in [
            include_str!("../tauri.conf.json"),
            include_str!("../tauri.canary.conf.json"),
        ] {
            assert!(
                !conf.contains("\"devtools\""),
                "a window config sets devtools"
            );
        }
        let lib = include_str!("lib.rs");
        assert!(
            lib.contains(".plugin(lockdown::plugin())"),
            "lib.rs registers the lockdown"
        );
        for src in [lib, include_str!("outputs.rs"), include_str!("popouts.rs")] {
            assert!(!src.contains("open_devtools"));
            assert!(!src.contains(".devtools(true)"));
        }
    }
}
