//! RustyIDE colour themes (Settings round).
//!
//! The app crate turns a [`ThemeId`] into a real libcosmic theme
//! and paints its own surfaces (designer canvas, diffs, status
//! bars, DB grid, icon checkerboard) from the matching
//! [`ThemePalette`]. Keeping the palettes here, as plain hex
//! strings, means every role is defined for every theme at
//! compile time and the contrast pairs can be asserted
//! numerically in headless tests — the light theme in
//! particular must never put white text on an off-white
//! background (Joel cannot read that).
//!
//! Authored content is not themed: a form control's own
//! bg/fg colours, icon pixels and icon-editor swatches are
//! user data and stay exactly as authored in every theme.

use serde::{Deserialize, Serialize};

/// The themes Settings offers. `PlutoDark` is the default:
/// Erin's Pluto palette exactly (2026-12-13) — `#2E2E2E`
/// dark grey background/surfaces/canvas, `#434343` hover,
/// `#FFFFFF` text, `#3E88FF` accent, `#A1C0EB` secondary,
/// `#CF7DFF` highlight purple, `#232323` status bar. No
/// Ubuntu purple/orange anywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ThemeId {
    #[default]
    PlutoDark,
    PlutoLight,
    PlutoPurple,
    HighContrastDark,
}

impl ThemeId {
    /// Every theme, in Settings-dialog order.
    pub const ALL: [ThemeId; 4] = [
        ThemeId::PlutoDark,
        ThemeId::PlutoLight,
        ThemeId::PlutoPurple,
        ThemeId::HighContrastDark,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemeId::PlutoDark => "Pluto Dark",
            ThemeId::PlutoLight => "Pluto Light",
            ThemeId::PlutoPurple => "Pluto Purple",
            ThemeId::HighContrastDark => "High Contrast Dark",
        }
    }

    /// One plain line under the theme button in Settings.
    pub fn description(self) -> &'static str {
        match self {
            ThemeId::PlutoDark => "The current look: dark grey, Pluto blue accent.",
            ThemeId::PlutoLight => "Light surfaces, dark text, Pluto blue accent.",
            ThemeId::PlutoPurple => "Pluto Dark with the purple as the accent.",
            ThemeId::HighContrastDark => "Black surfaces, white text, stronger accents.",
        }
    }

    pub fn is_dark(self) -> bool {
        !matches!(self, ThemeId::PlutoLight)
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            ThemeId::PlutoDark => PLUTO_DARK,
            ThemeId::PlutoLight => PLUTO_LIGHT,
            ThemeId::PlutoPurple => PLUTO_PURPLE,
            ThemeId::HighContrastDark => HIGH_CONTRAST_DARK,
        }
    }
}

/// Every colour role the app paints itself. All roles are
/// `#RRGGBB` except the alpha roles, which pair with the hex
/// role named beside them. A theme that forgot a role would
/// not compile — that is the point of one struct.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemePalette {
    /// Window background (also the libcosmic theme's bg).
    pub background: &'static str,
    /// Primary container surface (panels, dialog).
    pub surface: &'static str,
    /// Secondary container surface.
    pub surface_alt: &'static str,
    /// Hover fill for app-painted interactive surfaces
    /// (title-bar pill tabs, "+" menus, menu items) and the
    /// selected pill tab's raised fill. Pluto: `#434343`.
    pub hover: &'static str,
    /// Panel borders / dividers (mockup resemblance round:
    /// the Git manager and interface mockups separate their
    /// regions with 1px lines, not gaps).
    pub border: &'static str,
    /// Main text on `background` / `surface`.
    pub text: &'static str,
    /// Secondary text on `background` / `surface`.
    pub muted_text: &'static str,
    /// Accent fills: selection, profile bar, suggested bits.
    pub accent: &'static str,
    /// Accent used as text on `background` (darker than
    /// `accent` in the light theme so it stays readable).
    pub accent_text: &'static str,
    /// Text on an `accent` fill.
    pub on_accent: &'static str,
    /// Glow-trail secondary used as text (BLOB cells, Git
    /// command lines, context preview).
    pub secondary_text: &'static str,
    /// Highlight used as text: warnings, errors, NULL cells,
    /// untranslated marks, empty-form hint.
    pub highlight: &'static str,
    /// Diff additions.
    pub diff_add: &'static str,
    /// Diff removals.
    pub diff_remove: &'static str,
    /// Diff hunk headers / meta lines.
    pub diff_meta: &'static str,
    /// Diff context lines.
    pub diff_context: &'static str,
    /// Status-bar background (main + designer windows).
    pub status_background: &'static str,
    /// Status-bar plain text.
    pub status_text: &'static str,
    /// Designer form background.
    pub canvas_background: &'static str,
    /// Designer dotted grid (with `canvas_grid_alpha`).
    pub canvas_grid: &'static str,
    pub canvas_grid_alpha: f32,
    /// Designer form border.
    pub canvas_border: &'static str,
    /// Designer form title-bar strip.
    pub canvas_title_background: &'static str,
    /// Designer form title-bar text.
    pub canvas_title_text: &'static str,
    /// Designer slider track.
    pub canvas_control_track: &'static str,
    /// Designer panel fill when the panel still has the
    /// default `#2E2E2E` bg (otherwise the authored bg wins).
    pub canvas_panel_default: &'static str,
    /// Unselected control border (with alpha).
    pub canvas_control_border: &'static str,
    pub canvas_control_border_alpha: f32,
    /// Control name tag text (with alpha).
    pub canvas_name_tag: &'static str,
    pub canvas_name_tag_alpha: f32,
    /// Form drop-shadow alpha (black in every theme).
    pub shadow_alpha: f32,
    /// Flex-canvas selection border / fill.
    pub selection: &'static str,
    /// Flex container guide outline (with alpha).
    pub container_guide: &'static str,
    pub container_guide_alpha: f32,
    /// Flex drop-insertion indicator.
    pub drop_indicator: &'static str,
    /// Icon-editor transparency checkerboard, light square.
    pub checker_light: &'static str,
    /// Icon-editor transparency checkerboard, dark square.
    pub checker_dark: &'static str,
    /// Icon-editor pixel grid (with alpha).
    pub icon_grid: &'static str,
    pub icon_grid_alpha: f32,
    /// Run button hover fill (Joel: green on hover, every
    /// theme) and its text colour.
    pub run_green: &'static str,
    pub on_run_green: &'static str,
    /// Stop button fill while something runs (Joel: the same
    /// button turns red) and its text colour.
    pub stop_red: &'static str,
    pub on_stop_red: &'static str,
}

const PLUTO_DARK: ThemePalette = ThemePalette {
    // Erin's Pluto palette exactly: flat #2E2E2E everywhere,
    // regions separated by 1px borders, #434343 on hover.
    background: "#2E2E2E",
    surface: "#2E2E2E",
    surface_alt: "#2E2E2E",
    hover: "#434343",
    border: "#3D3D3D",
    text: "#FFFFFF",
    muted_text: "#BEBEBE",
    accent: "#3E88FF",
    accent_text: "#3E88FF",
    on_accent: "#FFFFFF",
    secondary_text: "#A1C0EB",
    highlight: "#CF7DFF",
    diff_add: "#3E88FF",
    diff_remove: "#CF7DFF",
    diff_meta: "#A1C0EB",
    diff_context: "#FFFFFF",
    status_background: "#232323",
    status_text: "#FFFFFF",
    canvas_background: "#2E2E2E",
    canvas_grid: "#FFFFFF",
    canvas_grid_alpha: 0.24,
    canvas_border: "#A1C0EB",
    canvas_title_background: "#3E88FF",
    canvas_title_text: "#FFFFFF",
    canvas_control_track: "#4A4A4A",
    canvas_panel_default: "#3A3A3A",
    canvas_control_border: "#FFFFFF",
    canvas_control_border_alpha: 0.90,
    canvas_name_tag: "#FFFFFF",
    canvas_name_tag_alpha: 0.95,
    shadow_alpha: 0.35,
    selection: "#3E88FF",
    container_guide: "#808080",
    container_guide_alpha: 0.80,
    drop_indicator: "#00D973",
    checker_light: "#383838",
    checker_dark: "#292929",
    icon_grid: "#FFFFFF",
    icon_grid_alpha: 0.12,
    run_green: "#1E7B34",
    on_run_green: "#FFFFFF",
    stop_red: "#C62828",
    on_stop_red: "#FFFFFF",
};

const PLUTO_LIGHT: ThemePalette = ThemePalette {
    // Dark text on light surfaces everywhere; the accent fill
    // stays Pluto blue, accent *text* darkens to stay readable.
    background: "#F4F6F8",
    surface: "#FFFFFF",
    surface_alt: "#E8EEF5",
    hover: "#DCE6F2",
    border: "#C9D4E0",
    text: "#17202A",
    muted_text: "#435364",
    accent: "#3E88FF",
    accent_text: "#145FC0",
    on_accent: "#FFFFFF",
    secondary_text: "#3D5A80",
    highlight: "#7A2DB8",
    diff_add: "#145FC0",
    diff_remove: "#7A2DB8",
    diff_meta: "#3D5A80",
    diff_context: "#17202A",
    status_background: "#E2EAF2",
    status_text: "#17202A",
    canvas_background: "#F7F9FC",
    canvas_grid: "#17202A",
    canvas_grid_alpha: 0.24,
    canvas_border: "#145FC0",
    canvas_title_background: "#145FC0",
    canvas_title_text: "#FFFFFF",
    canvas_control_track: "#C9D4E0",
    canvas_panel_default: "#DCE6F2",
    canvas_control_border: "#17202A",
    canvas_control_border_alpha: 0.90,
    canvas_name_tag: "#17202A",
    canvas_name_tag_alpha: 0.95,
    shadow_alpha: 0.18,
    selection: "#145FC0",
    container_guide: "#435364",
    container_guide_alpha: 0.80,
    drop_indicator: "#007A3D",
    checker_light: "#FFFFFF",
    checker_dark: "#D9E1E8",
    icon_grid: "#17202A",
    icon_grid_alpha: 0.16,
    run_green: "#177245",
    on_run_green: "#FFFFFF",
    stop_red: "#C62828",
    on_stop_red: "#FFFFFF",
};

const PLUTO_PURPLE: ThemePalette = ThemePalette {
    // Pluto Dark with accent/highlight swapped: purple leads,
    // blue becomes the highlight (diff removals, NULLs).
    background: "#2E2E2E",
    surface: "#2E2E2E",
    surface_alt: "#2E2E2E",
    hover: "#434343",
    border: "#3D3D3D",
    text: "#FFFFFF",
    muted_text: "#BEBEBE",
    accent: "#CF7DFF",
    accent_text: "#CF7DFF",
    on_accent: "#2E2E2E",
    secondary_text: "#A1C0EB",
    highlight: "#7FB3FF",
    diff_add: "#CF7DFF",
    diff_remove: "#7FB3FF",
    diff_meta: "#A1C0EB",
    diff_context: "#FFFFFF",
    status_background: "#232323",
    status_text: "#FFFFFF",
    canvas_background: "#2E2E2E",
    canvas_grid: "#FFFFFF",
    canvas_grid_alpha: 0.24,
    canvas_border: "#A1C0EB",
    canvas_title_background: "#CF7DFF",
    canvas_title_text: "#2E2E2E",
    canvas_control_track: "#4A4A4A",
    canvas_panel_default: "#3A3A3A",
    canvas_control_border: "#FFFFFF",
    canvas_control_border_alpha: 0.90,
    canvas_name_tag: "#FFFFFF",
    canvas_name_tag_alpha: 0.95,
    shadow_alpha: 0.35,
    selection: "#CF7DFF",
    container_guide: "#808080",
    container_guide_alpha: 0.80,
    drop_indicator: "#00D973",
    checker_light: "#383838",
    checker_dark: "#292929",
    icon_grid: "#FFFFFF",
    icon_grid_alpha: 0.12,
    run_green: "#1E7B34",
    on_run_green: "#FFFFFF",
    stop_red: "#C62828",
    on_stop_red: "#FFFFFF",
};

const HIGH_CONTRAST_DARK: ThemePalette = ThemePalette {
    background: "#000000",
    surface: "#111111",
    surface_alt: "#1C1C1C",
    hover: "#333333",
    border: "#5A5A5A",
    text: "#FFFFFF",
    muted_text: "#E6E6E6",
    accent: "#7FB3FF",
    accent_text: "#8FC1FF",
    on_accent: "#000000",
    secondary_text: "#D6E7FA",
    highlight: "#E1A6FF",
    diff_add: "#8FC1FF",
    diff_remove: "#E1A6FF",
    diff_meta: "#D6E7FA",
    diff_context: "#FFFFFF",
    status_background: "#000000",
    status_text: "#FFFFFF",
    canvas_background: "#050505",
    canvas_grid: "#FFFFFF",
    canvas_grid_alpha: 0.38,
    canvas_border: "#FFFFFF",
    canvas_title_background: "#7FB3FF",
    canvas_title_text: "#000000",
    canvas_control_track: "#333333",
    canvas_panel_default: "#222222",
    canvas_control_border: "#FFFFFF",
    canvas_control_border_alpha: 1.0,
    canvas_name_tag: "#FFFFFF",
    canvas_name_tag_alpha: 1.0,
    shadow_alpha: 0.60,
    selection: "#7FB3FF",
    container_guide: "#FFFFFF",
    container_guide_alpha: 0.95,
    drop_indicator: "#00FF88",
    checker_light: "#2A2A2A",
    checker_dark: "#101010",
    icon_grid: "#FFFFFF",
    icon_grid_alpha: 0.30,
    run_green: "#00A651",
    on_run_green: "#000000",
    stop_red: "#FF5252",
    on_stop_red: "#000000",
};

/// Parse `#RRGGBB` into 0..=1 components; `None` on bad input.
pub fn parse_hex(hex: &str) -> Option<(f32, f32, f32)> {
    let hex = hex.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let part = |i: usize| {
        u8::from_str_radix(&hex[i..i + 2], 16)
            .ok()
            .map(|v| v as f32 / 255.0)
    };
    Some((part(0)?, part(2)?, part(4)?))
}

/// WCAG relative luminance of a `#RRGGBB` colour.
pub fn relative_luminance(hex: &str) -> Option<f32> {
    let (r, g, b) = parse_hex(hex)?;
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b))
}

/// WCAG contrast ratio between two `#RRGGBB` colours
/// (1.0 = identical, 21.0 = black on white).
pub fn contrast_ratio(a: &str, b: &str) -> Option<f32> {
    let (la, lb) = (relative_luminance(a)?, relative_luminance(b)?);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    Some((hi + 0.05) / (lo + 0.05))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roles(p: &ThemePalette) -> Vec<&'static str> {
        vec![
            p.background,
            p.surface,
            p.surface_alt,
            p.hover,
            p.border,
            p.text,
            p.muted_text,
            p.accent,
            p.accent_text,
            p.on_accent,
            p.secondary_text,
            p.highlight,
            p.diff_add,
            p.diff_remove,
            p.diff_meta,
            p.diff_context,
            p.status_background,
            p.status_text,
            p.canvas_background,
            p.canvas_grid,
            p.canvas_border,
            p.canvas_title_background,
            p.canvas_title_text,
            p.canvas_control_track,
            p.canvas_panel_default,
            p.canvas_control_border,
            p.canvas_name_tag,
            p.selection,
            p.container_guide,
            p.drop_indicator,
            p.checker_light,
            p.checker_dark,
            p.icon_grid,
            p.run_green,
            p.on_run_green,
            p.stop_red,
            p.on_stop_red,
        ]
    }

    #[test]
    fn every_theme_defines_every_role_as_valid_hex() {
        for theme in ThemeId::ALL {
            let palette = theme.palette();
            for role in roles(&palette) {
                assert!(
                    parse_hex(role).is_some(),
                    "{} role {role} is not #RRGGBB",
                    theme.label()
                );
            }
            for alpha in [
                palette.canvas_grid_alpha,
                palette.canvas_control_border_alpha,
                palette.canvas_name_tag_alpha,
                palette.shadow_alpha,
                palette.container_guide_alpha,
                palette.icon_grid_alpha,
            ] {
                assert!(
                    (0.0..=1.0).contains(&alpha),
                    "{} alpha {alpha} out of range",
                    theme.label()
                );
            }
        }
        // Labels are distinct (Settings buttons).
        let mut labels: Vec<&str> = ThemeId::ALL.iter().map(|t| t.label()).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), ThemeId::ALL.len());
    }

    #[test]
    fn designer_wireframe_chrome_is_visible_in_every_theme() {
        // Joel, 2026-12-23 (Gambas screenshot): every
        // control/container on the designer canvas gets a
        // visible wireframe outline + name label over a
        // dotted grid. Faint alphas made empty controls
        // vanish, so the designer-only chrome alphas have
        // floors in every theme.
        for theme in ThemeId::ALL {
            let p = theme.palette();
            assert!(
                p.canvas_grid_alpha >= 0.2,
                "{} grid too faint",
                theme.label()
            );
            assert!(
                p.canvas_control_border_alpha >= 0.85,
                "{} wireframe too faint",
                theme.label()
            );
            assert!(
                p.canvas_name_tag_alpha >= 0.9,
                "{} name tag too faint",
                theme.label()
            );
            assert!(
                p.container_guide_alpha >= 0.75,
                "{} container guide too faint",
                theme.label()
            );
        }
    }

    #[test]
    fn pluto_dark_is_erins_palette_exactly() {
        // Erin, 2026-12-13: background dark grey #2E2E2E,
        // hover #434343, white text, accent #3E88FF,
        // secondary #A1C0EB, highlight purple #CF7DFF.
        let p = ThemeId::PlutoDark.palette();
        assert_eq!(p.background, "#2E2E2E");
        assert_eq!(p.surface, "#2E2E2E");
        assert_eq!(p.surface_alt, "#2E2E2E");
        assert_eq!(p.canvas_background, "#2E2E2E");
        assert_eq!(p.hover, "#434343");
        assert_eq!(p.text, "#FFFFFF");
        assert_eq!(p.accent, "#3E88FF");
        assert_eq!(p.secondary_text, "#A1C0EB");
        assert_eq!(p.highlight, "#CF7DFF");
        assert_eq!(p.status_background, "#232323");
        assert_eq!(ThemeId::default(), ThemeId::PlutoDark);
        // Pluto Purple is Pluto Dark with the purple leading:
        // same surfaces, same hover.
        let purple = ThemeId::PlutoPurple.palette();
        assert_eq!(purple.background, "#2E2E2E");
        assert_eq!(purple.surface, "#2E2E2E");
        assert_eq!(purple.hover, "#434343");
        assert_eq!(purple.accent, "#CF7DFF");
    }

    #[test]
    fn every_theme_has_a_distinct_hover() {
        // Hover must read against every surface it can sit
        // on, in every theme — never the same colour as the
        // background or containers behind it.
        for theme in ThemeId::ALL {
            let p = theme.palette();
            for behind in [p.background, p.surface, p.surface_alt] {
                assert_ne!(
                    p.hover,
                    behind,
                    "{} hover {} vanishes on {behind}",
                    theme.label(),
                    p.hover
                );
            }
        }
    }

    #[test]
    fn text_pairs_have_real_contrast_in_every_theme() {
        // 4.5:1 is the WCAG AA bar for body text. Every pair
        // the app actually paints as text must clear it — in
        // the light theme most of all (no white-on-off-white).
        for theme in ThemeId::ALL {
            let p = theme.palette();
            let pairs = [
                ("text/background", p.text, p.background),
                ("text/surface", p.text, p.surface),
                ("text/hover", p.text, p.hover),
                ("muted/background", p.muted_text, p.background),
                ("accent_text/background", p.accent_text, p.background),
                ("accent_text/status", p.accent_text, p.status_background),
                ("secondary/background", p.secondary_text, p.background),
                ("highlight/background", p.highlight, p.background),
                ("highlight/canvas", p.highlight, p.canvas_background),
                ("diff_add/background", p.diff_add, p.background),
                ("diff_remove/background", p.diff_remove, p.background),
                ("diff_meta/background", p.diff_meta, p.background),
                ("diff_context/background", p.diff_context, p.background),
                ("status_text/status", p.status_text, p.status_background),
                ("on_run_green/run_green", p.on_run_green, p.run_green),
                ("on_stop_red/stop_red", p.on_stop_red, p.stop_red),
            ];
            for (name, fg, bg) in pairs {
                let ratio = contrast_ratio(fg, bg).unwrap();
                // One documented exception, same shape as the
                // canvas title below: Pluto Dark's accent text
                // is Erin's exact #3E88FF on her exact #2E2E2E
                // background — 3.99:1 by construction, and
                // neither colour may move. It still clears
                // 3.5:1, and every other pair in every theme
                // (Pluto Purple's accent included) clears AA.
                let bar = if theme == ThemeId::PlutoDark
                    && matches!(name, "accent_text/background" | "diff_add/background")
                {
                    3.5
                } else {
                    4.5
                };
                assert!(
                    ratio >= bar,
                    "{} {name}: {fg} on {bg} is only {ratio:.2}:1",
                    theme.label()
                );
            }
            // The designer title strip is the one exception:
            // Pluto Dark keeps Joel's exact current white-on-
            // #3E88FF strip (3.4:1, unchanged by design); every
            // other theme's strip clears AA.
            let title = contrast_ratio(p.canvas_title_text, p.canvas_title_background).unwrap();
            let bar = if theme == ThemeId::PlutoDark {
                3.0
            } else {
                4.5
            };
            assert!(
                title >= bar,
                "{} canvas title is only {title:.2}:1",
                theme.label()
            );
        }
    }

    #[test]
    fn light_theme_is_actually_light_with_dark_text() {
        let p = ThemeId::PlutoLight.palette();
        assert!(!ThemeId::PlutoLight.is_dark());
        assert!(relative_luminance(p.background).unwrap() > 0.8);
        assert!(relative_luminance(p.canvas_background).unwrap() > 0.8);
        assert!(relative_luminance(p.text).unwrap() < 0.05);
        // Accent fill is still Pluto blue.
        assert_eq!(p.accent, "#3E88FF");
    }

    #[test]
    fn contrast_ratio_sanity() {
        assert!((contrast_ratio("#000000", "#FFFFFF").unwrap() - 21.0).abs() < 0.1);
        assert!((contrast_ratio("#2E2E2E", "#2E2E2E").unwrap() - 1.0).abs() < 0.001);
        assert!(contrast_ratio("nope", "#FFFFFF").is_none());
    }
}
