//! The "Kinetra Pro trial" mark on templates made with AI during the Pro trial
//! (`TemplateMeta::ai_trial`) while this computer has no Pro AI.
//!
//! Server-side only (zero renderer bytes): the mark is an element appended after the template's
//! root plus CSS that shows it only while the root is in (`data-state="in"`), so it appears and
//! leaves with the graphic. The renderer inserts the whole HTML fragment and treats only the first
//! element as the root, so the mark is a sibling of the root inside the layer's box: scaled with
//! the design box in fit sizing, at the layer's bottom right in reflow. Every declaration is
//! `!important`, so template rules such as `.root > *` neither hide nor move it.

/// Appended after the template's root element.
pub const MARK_HTML: &str = r#"<i data-kmark aria-hidden="true">Kinetra Pro trial</i>"#;

/// Appended to the look's CSS.
pub const MARK_CSS: &str = concat!(
    "[data-kmark]{display:none!important}",
    "[data-state=\"in\"]~[data-kmark]{display:block!important;position:absolute!important;",
    "inset:auto 8px 8px auto!important;z-index:2147483647!important;margin:0!important;",
    "padding:4px 10px!important;width:auto!important;height:auto!important;",
    "border-radius:999px!important;background:rgba(0,0,0,.6)!important;color:#fff!important;",
    "font:600 14px/1.2 system-ui,\"Segoe UI\",sans-serif!important;letter-spacing:.02em!important;",
    "font-style:normal!important;white-space:nowrap!important;opacity:1!important;",
    "visibility:visible!important;transform:none!important;filter:none!important;",
    "clip-path:none!important;animation:none!important;transition:none!important;",
    "pointer-events:none!important}",
);

/// A look's HTML and CSS with the mark when `mark`, else unchanged.
pub fn apply(html: &str, css: &str, mark: bool) -> (String, String) {
    if !mark {
        return (html.to_string(), css.to_string());
    }
    (format!("{html}{MARK_HTML}"), format!("{css}\n{MARK_CSS}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_only_when_asked_and_shows_only_while_in() {
        let (h, c) = apply("<div class=\"r\"></div>", ".r{}", false);
        assert_eq!(
            (h.as_str(), c.as_str()),
            ("<div class=\"r\"></div>", ".r{}")
        );
        let (h, c) = apply("<div class=\"r\"></div>", ".r{}", true);
        assert!(h.starts_with("<div class=\"r\"></div>") && h.ends_with(MARK_HTML));
        assert!(c.starts_with(".r{}\n"));
        // Hidden by default; shown only after a root that is in.
        assert!(c.contains("[data-kmark]{display:none!important}"));
        assert!(c.contains("[data-state=\"in\"]~[data-kmark]{display:block!important"));
        // Nothing the template hardening refuses (no URLs, imports, fonts).
        assert!(!c.contains("url(") && !c.contains("@import") && !c.contains("@font-face"));
        assert!(crate::core::templates::validate_css(&c).is_ok());
    }
}
