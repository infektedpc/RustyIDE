//! tok-ui visual identity (Erin, 2026-12-16: RustyIDE
//! first, then identity; palette direction same day:
//! "vibrant blues and purples for highlighted items,
//! softer ones for accent color and greys to black for
//! dark mode, same for light mode except that's whites
//! to dark greys"), refined same day: "active selected
//! whatever should always be a softer color so hover
//! over is the vibrant color and greyed outline is the
//! non active color".
//!
//! One source of truth for the tokens; full spec in
//! `docs/TOK-UI-IDENTITY.md`, icon in
//! `docs/assets/tok-ui-icon.svg`. Purple means tok-ui;
//! blue stays Pluto/RustyIDE chrome. Highlighted/selected
//! items get the vibrant pair, accents the softer pair.

/// Wordmark: always lowercase, hyphen kept.
pub const TOK_UI_WORDMARK: &str = "tok-ui";
/// Designer-header badge (uppercase badge convention).
pub const TOK_UI_BADGE: &str = "TOK-UI";

/// State rule (Erin): non-active = greyed outline,
/// active/selected = softer colour, hover = vibrant.
/// Vibrant hover purple.
pub const TOK_UI_HOVER_PURPLE: &str = "#B44DFF";
/// Vibrant hover blue.
pub const TOK_UI_HOVER_BLUE: &str = "#3E88FF";
/// Softer active/selected purple (house highlight):
/// TOK-UI badge, canvas title strip, selected items,
/// glyphs/headings on dark.
pub const TOK_UI_PURPLE: &str = "#CF7DFF";
/// Softer active/selected blue (Pluto secondary):
/// selected items, guides, secondary marks on dark.
pub const TOK_UI_SECONDARY: &str = "#A1C0EB";
/// Non-active greyed outline (dark mode).
pub const TOK_UI_OUTLINE_DARK: &str = "#5A5A5A";
/// Non-active greyed outline (light mode).
pub const TOK_UI_OUTLINE_LIGHT: &str = "#B9C0CA";
/// Text on vibrant hover fills: near-black (contrast
/// 4.7:1 on the purple, 5.3:1 on the blue; white fails).
pub const TOK_UI_ON_HOVER: &str = "#161616";
/// Text on the softer purple: dark grey (5.2:1).
pub const TOK_UI_ON_PURPLE: &str = "#2E2E2E";

/// Corner radius (px) for badges/cards/buttons/tabs.
/// Erin, 2026-12-17: step away from the pill/capsule
/// look — lessen corner roundness to ~4px.
pub const TOK_UI_RADIUS: f32 = 4.0;
/// Spacing scale (px): tight / base / roomy.
pub const TOK_UI_SPACE: [f32; 3] = [4.0, 8.0, 16.0];

/// One mode's surface/text/accent tokens. Dark runs
/// greys to black; light runs whites to dark greys
/// (Erin). Vibrant highlights are shared across modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokUiMode {
    /// Deepest surface (dark: near-black; light: white).
    pub deep: &'static str,
    /// Base surface.
    pub surface: &'static str,
    /// Raised control face / hover.
    pub raised: &'static str,
    /// Primary text.
    pub text: &'static str,
    /// Secondary text.
    pub muted: &'static str,
    /// Softer accent purple, readable in this mode.
    pub accent_purple: &'static str,
    /// Softer accent blue, readable in this mode.
    pub accent_blue: &'static str,
}

/// Dark mode: greys to black.
pub const TOK_UI_DARK: TokUiMode = TokUiMode {
    deep: "#161616",
    surface: "#2E2E2E",
    raised: "#434343",
    text: "#FFFFFF",
    muted: "#BEBEBE",
    accent_purple: TOK_UI_PURPLE,
    accent_blue: TOK_UI_SECONDARY,
};

/// Light mode: whites to dark greys; accents deepen a
/// step so the softer pair stays readable on white.
pub const TOK_UI_LIGHT: TokUiMode = TokUiMode {
    deep: "#FFFFFF",
    surface: "#F4F6F8",
    raised: "#E4E7EC",
    text: "#2B2B2B",
    muted: "#5A5A5A",
    accent_purple: "#9B4DCA",
    accent_blue: "#2F6FD0",
};

/// Every identity colour token, for tests/docs parity.
pub const TOK_UI_TOKENS: [(&str, &str); 12] = [
    ("hover-purple", TOK_UI_HOVER_PURPLE),
    ("hover-blue", TOK_UI_HOVER_BLUE),
    ("accent-purple", TOK_UI_PURPLE),
    ("accent-blue", TOK_UI_SECONDARY),
    ("on-hover", TOK_UI_ON_HOVER),
    ("on-purple", TOK_UI_ON_PURPLE),
    ("dark-deep", TOK_UI_DARK.deep),
    ("dark-surface", TOK_UI_DARK.surface),
    ("dark-raised", TOK_UI_DARK.raised),
    ("light-deep", TOK_UI_LIGHT.deep),
    ("light-surface", TOK_UI_LIGHT.surface),
    ("light-text", TOK_UI_LIGHT.text),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tok_ui_identity_tokens_follow_erin_palette() {
        assert_eq!(TOK_UI_WORDMARK, "tok-ui");
        assert_eq!(TOK_UI_BADGE, "TOK-UI");
        // Softer pair active/selected, vibrant pair hover,
        // greyed outline non-active.
        assert_eq!(TOK_UI_HOVER_PURPLE, "#B44DFF");
        assert_eq!(TOK_UI_HOVER_BLUE, "#3E88FF");
        assert_eq!(TOK_UI_PURPLE, "#CF7DFF");
        assert_eq!(TOK_UI_SECONDARY, "#A1C0EB");
        assert_eq!(TOK_UI_ON_HOVER, "#161616");
        assert_eq!(TOK_UI_OUTLINE_DARK, "#5A5A5A");
        assert_eq!(TOK_UI_OUTLINE_LIGHT, "#B9C0CA");
        // Dark: greys to black. Light: whites to dark greys.
        assert_eq!(TOK_UI_DARK.deep, "#161616");
        assert_eq!(TOK_UI_DARK.surface, "#2E2E2E");
        assert_eq!(TOK_UI_DARK.raised, "#434343");
        assert_eq!(TOK_UI_LIGHT.deep, "#FFFFFF");
        assert_eq!(TOK_UI_LIGHT.text, "#2B2B2B");
        assert_eq!(TOK_UI_LIGHT.muted, "#5A5A5A");
        for (_, hex) in TOK_UI_TOKENS {
            assert_eq!(hex.len(), 7, "{hex}");
            assert!(hex.starts_with('#'));
            assert!(hex[1..].chars().all(|c| c.is_ascii_hexdigit()));
        }
        assert_eq!(TOK_UI_RADIUS, 4.0);
        assert_eq!(TOK_UI_SPACE, [4.0, 8.0, 16.0]);
    }
}
