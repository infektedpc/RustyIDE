//! Help menu content (Joel, 2026-12-15): the offline Help
//! reader carries ONLY the key points below — concise,
//! searchable, no network. The full help lives online
//! (`docs/HELP.md` in the repo, the source for the GitHub
//! wiki page) and Help > Online Help opens it in the
//! browser. About data lives here too so the dialog and
//! tests share one source of truth.

/// Full help online (GitHub wiki). The wiki's first page
/// must be created once through the GitHub web UI (the API
/// cannot create it); until then this URL lands on the
/// repository. `docs/HELP.md` is the page content.
/// Which Help dialog is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpDialog {
    /// Offline key-points reader (Help).
    KeyPoints,
    /// About RustyIDE.
    About,
}

pub const ONLINE_HELP_URL: &str = "https://github.com/infektedpc/RustyIDE/wiki";

pub const ABOUT_NAME: &str = "RustyIDE";
pub const ABOUT_TAGLINE: &str = "A Gambas-style visual Rust IDE — forms are .form.json, code is real Rust, Run builds and launches the project.";
/// Cargo workspace version (`version.workspace` in
/// `crates/rustide/Cargo.toml`).
pub const ABOUT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ABOUT_YEAR: &str = "2026";
/// As declared in the workspace `Cargo.toml`
/// (`license = "MIT OR Apache-2.0"`). There is no LICENSE
/// file in the repo yet — the About dialog says exactly
/// this, nothing invented.
pub const ABOUT_LICENSE: &str = "MIT OR Apache-2.0";
pub const ABOUT_CREDITS: &[&str] = &[
    "Joel — the IDE, the mockup, and the projects it serves",
    "Erin — direction, design corrections, and on-box proof",
    "Hello nurse — Erin's Muse",
    "Dr Useful — Joel's Muse",
];

/// One offline key-points section: heading + short lines.
pub struct HelpSection {
    pub title: &'static str,
    pub points: &'static [&'static str],
}

/// The whole offline reader. Key points only — the full
/// manual is online (see module docs).
pub const KEY_POINTS: &[HelpSection] = &[
    HelpSection {
        title: "One window",
        points: &[
            "One window: Explorer left, typed tabs across the top — FMain.form designer pane, FMain.class code pane.",
            "Designer button / Design rail / View > Open Designer opens the .form tab. Under code, toolbox + properties hide.",
            "Tabs are only as wide as their text; + sits right after the last tab.",
        ],
    },
    HelpSection {
        title: "Designer",
        points: &[
            "Right pane only: Toolbox | Properties | Links tabs. Links: control -> event -> handler, ⚠ unlinked (click creates stub in .class), touched controls as chips. Toolbox tab: categories + search + two-across grid, grouped, hover for description. Click a control, then click canvas. F6 Toolbox tab, F4 Properties tab; selecting a control keeps the current tab.",
            "Toolkit is automatic from the project (badge in designer title bar): GTK = just GTK tools (45), Qt = 48, COSMIC = all 50, TOK-UI = 37 (tok-ui primitives; WebView/FontChooser/ColorChooser among those with none yet). Show unsupported reveals greyed kinds with reasons. Switch in Project Properties.",
            "Drag to move, handles to resize; snap to grid + controls with alignment guides. Ctrl-click multi-selects, arrows nudge.",
            "Double-click a control to jump to its event handler in code (stub inserted if missing).",
            "Properties tab (right pane): control selected = its properties (incl. ToolTip, Tag, Border, Shortcut, Arrangement); nothing selected = the form itself. Bold label = changed from default.",
            "Rows under the canvas: Delete/Duplicate/Copy/Cut/Paste/Lock/Generate, Z-order, Grid snap/Undo/Redo/zoom Fit.",
            "Drop a control onto Panel/Frame/ScrollArea/Tabs to embed it; drag out to un-embed.",
            "Data & views in the Toolbox tab: GridView/TreeView/ListView/WebView/FileView/DirView/IconView — URL/folder/items in Properties. WebView is the Pluto embed seam on COSMIC (warned).",
            "Gambas look: raised buttons, sunken entries, caption frames, compound mini-buttons — designer paint only.",
        ],
    },
    HelpSection {
        title: "Code",
        points: &[
            "Code tabs across the top of the coding window; breadcrumb small at the strip's end.",
            "Code menu: Go to Definition (F12), Hover, Rename…, Format, Toggle Bookmark (Ctrl+F2), Toggle Breakpoint (F9).",
            "rust-analyzer gives diagnostics (Problems tab) and completions (. / :: trigger, Enter accepts) when connected — see status bar.",
            "Find/Replace Ctrl+F / Ctrl+H; project Search + Bookmarks in the bottom tabs. Save Ctrl+S.",
            "Breakpoint line number is red; bookmark is purple + ⚑.",
        ],
    },
    HelpSection {
        title: "Run / Build / Debug",
        points: &[
            "▶ Run / F5 is one Run/Stop toggle — ■ Stop while anything runs. No separate Stop button.",
            "Run rule (logged in Terminal first): no form open = cargo run; form in a Graphical project = regenerate UI + handler stubs, cargo run opens the window; form elsewhere = cargo run --bin <form>. Hand-written generated files are never overwritten.",
            "Tok: a Tok/tok-ui project (wizard) has no Cargo — form generates fmain.tui + fmain.js handlers (ui.on click, setInterval Timer), Run compiles with tokui to HTML+PPM preview. Open .tok files build/run with tokc (Build/Run); tokc/tokui errors land in Problems. Tools found via $TOKC/$TOKUI, PATH, or sibling tok-lang/tok-ui checkouts; missing tool logs where it looked.",
            "Debug: set breakpoints (F9) first, then Debug; F5 continue, F10 over, F11 into, Shift+F11 out.",
            "Package builds release + a .deb. Bottom tabs: Terminal | Tasks | Breakpoints | Problems | Debug | Profile | Translations | Search | Bookmarks.",
        ],
    },
    HelpSection {
        title: "Flex",
        points: &[
            "Flex tab edits .form.ron tree forms. No .form.ron yet = labelled sample login, not saved until you save it as a project form.",
            "Design: click node, edit in Flex Properties (undo history, saves to .form.ron).",
            "Preview: live widgets at Mobile/Tablet/Desktop/Fluid; state is ephemeral, handlers reported not run.",
        ],
    },
    HelpSection {
        title: "Git panel",
        points: &[
            "Source Control rail icon: branch, staged/changed/untracked, diffs, commit, history.",
            ".gitignore honoured; untracked folders collapse to one row; target/ summarised on one visible line, never staged by Stage-all.",
        ],
    },
    HelpSection {
        title: "Where files live",
        points: &[
            "Forms: forms/<Name>.form.json (flat) and forms/<Name>.form.ron (Flex). Generated UI: src/<form>_ui.rs or src/bin/<form>.rs. Handlers in src/main.rs are yours.",
            "rustide-breakpoints.json / rustide-bookmarks.json in the project. Settings: ~/.config/rustide/settings.ron.",
        ],
    },
    HelpSection {
        title: "Shortcuts",
        points: &[
            "Ctrl+N new project · Ctrl+O open folder · Ctrl+S save · Ctrl+Shift+S save as · Ctrl+Q quit.",
            "F5 run/stop · F9 breakpoint · F12 definition (code) / form↔code (designer) · Ctrl+F2 bookmark, F2 next.",
            "Ctrl+Z / Ctrl+Shift+Z undo/redo · Ctrl+F find · Ctrl+H replace · Ctrl+Shift+F project search.",
            "Designer: F4 Properties · F6 Toolbox · Ctrl+A select all · Esc clear · Delete removes · arrows nudge.",
            "Editor zoom Ctrl+ + / − / 0. Debug: F10 over · F11 into · Shift+F11 out.",
        ],
    },
    HelpSection {
        title: "Full help online",
        points: &[
            "This reader is key points only. Help > Online Help opens the full help (wiki) in your browser.",
        ],
    },
];

/// Sections matching a search query (case-insensitive,
/// title or any point). Empty query = everything. Pure,
/// unit-tested; the reader renders exactly this.
pub fn filter_sections(query: &str) -> Vec<&'static HelpSection> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return KEY_POINTS.iter().collect();
    }
    KEY_POINTS
        .iter()
        .filter(|s| {
            s.title.to_lowercase().contains(&q)
                || s.points.iter().any(|p| p.to_lowercase().contains(&q))
        })
        .collect()
}

/// Browser opener command for Online Help. `xdg-open` is
/// the freedesktop standard on both Wayland and X11
/// sessions; the caller logs the URL and any failure
/// visibly in the Terminal (never a silent nothing).
pub fn online_help_command() -> (&'static str, &'static str) {
    ("xdg-open", ONLINE_HELP_URL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_points_cover_the_asked_topics() {
        let titles: Vec<&str> = KEY_POINTS.iter().map(|s| s.title).collect();
        for want in [
            "Designer",
            "Code",
            "Run / Build / Debug",
            "Flex",
            "Git panel",
            "Shortcuts",
        ] {
            assert!(titles.contains(&want), "missing section {want}: {titles:?}");
        }
        let all: String = KEY_POINTS
            .iter()
            .flat_map(|s| s.points.iter().copied())
            .collect::<Vec<_>>()
            .join("\n");
        for needle in ["F12", "F9", "Ctrl+F2", ".form.json", "Online Help"] {
            assert!(all.contains(needle), "key points missing {needle}");
        }
        // Concise by contract: key points, not the manual.
        assert!(all.len() < 6000, "offline help grew to {} chars", all.len());
    }

    #[test]
    fn search_filters_sections() {
        assert_eq!(filter_sections("").len(), KEY_POINTS.len());
        assert_eq!(filter_sections("   ").len(), KEY_POINTS.len());
        let flex = filter_sections("flex");
        assert!(flex.iter().any(|s| s.title == "Flex"));
        assert!(filter_sections("zzzz-no-match").is_empty());
        assert!(filter_sections("F9")
            .iter()
            .any(|s| s.title == "Shortcuts" || s.title == "Code"));
    }

    #[test]
    fn about_data_is_complete_and_honest() {
        assert_eq!(ABOUT_NAME, "RustyIDE");
        assert_eq!(ABOUT_VERSION, "0.2.0");
        assert_eq!(ABOUT_YEAR, "2026");
        assert_eq!(ABOUT_LICENSE, "MIT OR Apache-2.0");
        let credits = ABOUT_CREDITS.join("\n");
        for who in ["Joel", "Erin", "Hello nurse", "Dr Useful"] {
            assert!(credits.contains(who), "credits missing {who}");
        }
        assert_eq!(
            online_help_command(),
            ("xdg-open", "https://github.com/infektedpc/RustyIDE/wiki")
        );
    }
}
