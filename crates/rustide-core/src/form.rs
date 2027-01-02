//! Form model: a Gambas-style form (`.form.json`) holding the controls
//! placed on the design canvas. Serialises to JSON so a form file is
//! plain text a user can read, diff and hand-edit.

use serde::{Deserialize, Serialize};

/// Kinds of control the toolbox can place on a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlKind {
    Button,
    Label,
    TextBox,
    CheckBox,
    Slider,
    Panel,
    // Toolbox expansion (2026-12-12: "a lot more stuff in
    // the toolbox" / "i want all of those").
    Dropdown,
    Toggler,
    RadioGroup,
    ProgressBar,
    Spinner,
    Image,
    Divider,
    SearchBox,
    SpinBox,
    ListBox,
    Tabs,
    ScrollArea,
    Frame,
    // Toolbox batch 1 (Tier 2 Stage 5, 2026-12-15).
    TextArea,
    Timer,
    DateBox,
    ColorButton,
    FileChooser,
    MenuButton,
    Toolbar,
    StatusBar,
    PasswordBox,
    // Gap controls batch 1 (Grid/Tree chosen,
    // 2026-12-16): Gambas data/view controls.
    GridView,
    TreeView,
    ListView,
    // Gap controls batch 2 (more gap controls chosen,
    // controls, 2026-12-16): Gambas drawing/layout/
    // editable-input controls.
    DrawingArea,
    HBox,
    VBox,
    Splitter,
    Spring,
    ComboBox,
    ValueBox,
    MaskBox,
    TimeBox,
    // Gap controls batch 3 (keep trucking,
    // 2026-12-16): WebView flagship + file/chooser/
    // expander/icon/label/button-box controls.
    WebView,
    FileView,
    DirView,
    FontChooser,
    ColorChooser,
    Expander,
    IconView,
    URLLabel,
    LCDLabel,
    ButtonBox,
}

impl ControlKind {
    /// Default size a fresh control of this kind is placed with.
    pub fn default_size(self) -> (u32, u32) {
        match self {
            ControlKind::Button => (120, 36),
            ControlKind::Label => (120, 24),
            ControlKind::TextBox => (180, 32),
            ControlKind::CheckBox => (140, 28),
            ControlKind::Slider => (180, 28),
            ControlKind::Panel => (200, 150),
            ControlKind::Dropdown => (180, 36),
            ControlKind::Toggler => (160, 32),
            ControlKind::RadioGroup => (180, 96),
            ControlKind::ProgressBar => (200, 24),
            ControlKind::Spinner => (48, 48),
            ControlKind::Image => (160, 120),
            ControlKind::Divider => (200, 12),
            ControlKind::SearchBox => (200, 36),
            ControlKind::SpinBox => (160, 36),
            ControlKind::ListBox => (200, 140),
            ControlKind::Tabs => (320, 200),
            ControlKind::ScrollArea => (240, 180),
            ControlKind::Frame => (240, 180),
            ControlKind::TextArea => (240, 120),
            // Non-visual: the chip size is designer-only.
            ControlKind::Timer => (120, 36),
            ControlKind::DateBox => (200, 36),
            ControlKind::ColorButton => (160, 36),
            ControlKind::FileChooser => (260, 36),
            ControlKind::MenuButton => (140, 36),
            ControlKind::Toolbar => (320, 40),
            ControlKind::StatusBar => (320, 28),
            ControlKind::PasswordBox => (180, 32),
            ControlKind::GridView => (360, 200),
            ControlKind::TreeView => (280, 220),
            ControlKind::ListView => (340, 200),
            ControlKind::DrawingArea => (320, 220),
            ControlKind::HBox => (320, 80),
            ControlKind::VBox => (200, 240),
            ControlKind::Splitter => (360, 220),
            ControlKind::Spring => (80, 24),
            ControlKind::ComboBox => (200, 36),
            ControlKind::ValueBox => (160, 36),
            ControlKind::MaskBox => (200, 36),
            ControlKind::TimeBox => (140, 36),
            ControlKind::WebView => (420, 300),
            ControlKind::FileView => (320, 220),
            ControlKind::DirView => (280, 220),
            ControlKind::FontChooser => (240, 36),
            ControlKind::ColorChooser => (240, 36),
            ControlKind::Expander => (300, 160),
            ControlKind::IconView => (340, 220),
            ControlKind::URLLabel => (240, 24),
            ControlKind::LCDLabel => (180, 40),
            ControlKind::ButtonBox => (320, 44),
        }
    }

    /// Default caption text for a fresh control of this kind.
    pub fn default_text(self) -> &'static str {
        match self {
            ControlKind::Button => "Button",
            ControlKind::Label => "Label",
            ControlKind::TextBox => "",
            ControlKind::CheckBox => "CheckBox",
            ControlKind::Slider => "",
            ControlKind::Panel => "",
            ControlKind::Dropdown => "",
            ControlKind::Toggler => "Toggler",
            ControlKind::RadioGroup => "",
            ControlKind::ProgressBar => "",
            ControlKind::Spinner => "",
            ControlKind::Image => "",
            ControlKind::Divider => "",
            ControlKind::SearchBox => "Search",
            ControlKind::SpinBox => "Value",
            ControlKind::ListBox => "",
            ControlKind::Tabs => "",
            ControlKind::ScrollArea => "Scroll area content\nLine two\nLine three\nLine four\nLine five\nLine six\nLine seven\nLine eight",
            ControlKind::Frame => "Frame",
            ControlKind::TextArea => "",
            ControlKind::Timer => "",
            // Empty date = generated calendar opens on today.
            ControlKind::DateBox => "",
            ControlKind::ColorButton => "Colour",
            ControlKind::FileChooser => "Choose file…",
            ControlKind::MenuButton => "Menu",
            ControlKind::Toolbar => "",
            ControlKind::StatusBar => "Ready",
            // Never an authored initial password.
            ControlKind::PasswordBox => "",
            ControlKind::GridView | ControlKind::TreeView | ControlKind::ListView => "",
            ControlKind::DrawingArea
            | ControlKind::HBox
            | ControlKind::VBox
            | ControlKind::Splitter
            | ControlKind::Spring => "",
            ControlKind::ComboBox => "One",
            ControlKind::ValueBox => "",
            ControlKind::MaskBox => "",
            ControlKind::TimeBox => "12:00",
            ControlKind::WebView => "",
            ControlKind::FileView | ControlKind::DirView | ControlKind::IconView => "",
            ControlKind::FontChooser => "Sans 12",
            ControlKind::ColorChooser => "Colour",
            ControlKind::Expander => "Details",
            ControlKind::URLLabel => "Visit website",
            ControlKind::LCDLabel => "12:00:00",
            ControlKind::ButtonBox => "",
        }
    }

    /// Default placeholder for a fresh control of this kind
    /// (TextArea / PasswordBox; empty for the rest).
    pub fn default_placeholder(self) -> &'static str {
        match self {
            ControlKind::TextArea => "Type here…",
            ControlKind::PasswordBox => "Password",
            _ => "",
        }
    }

    /// Every toolbox kind, in toolbox order (grouped by
    /// [`ControlKind::category`]).
    pub const ALL: [ControlKind; 50] = [
        ControlKind::Button,
        ControlKind::Label,
        ControlKind::TextBox,
        ControlKind::SearchBox,
        ControlKind::TextArea,
        ControlKind::PasswordBox,
        ControlKind::DateBox,
        ControlKind::ComboBox,
        ControlKind::MaskBox,
        ControlKind::TimeBox,
        ControlKind::FileChooser,
        ControlKind::FontChooser,
        ControlKind::ColorChooser,
        ControlKind::CheckBox,
        ControlKind::Toggler,
        ControlKind::RadioGroup,
        ControlKind::Dropdown,
        ControlKind::ListBox,
        ControlKind::ColorButton,
        ControlKind::Slider,
        ControlKind::SpinBox,
        ControlKind::ValueBox,
        ControlKind::ProgressBar,
        ControlKind::Spinner,
        ControlKind::Image,
        ControlKind::Divider,
        ControlKind::DrawingArea,
        ControlKind::URLLabel,
        ControlKind::LCDLabel,
        ControlKind::Panel,
        ControlKind::Frame,
        ControlKind::ScrollArea,
        ControlKind::HBox,
        ControlKind::VBox,
        ControlKind::Splitter,
        ControlKind::Spring,
        ControlKind::Tabs,
        ControlKind::Expander,
        ControlKind::ButtonBox,
        ControlKind::MenuButton,
        ControlKind::Toolbar,
        ControlKind::StatusBar,
        ControlKind::Timer,
        ControlKind::GridView,
        ControlKind::TreeView,
        ControlKind::ListView,
        ControlKind::WebView,
        ControlKind::FileView,
        ControlKind::DirView,
        ControlKind::IconView,
    ];

    /// The most-common controls shown on the designer side
    /// Toolbox (2026-12-16: only the most common on
    /// the side panel, everything else in the big All Tools
    /// window). Twelve, paired two-across down the side;
    /// every kind here is also in [`ControlKind::ALL`] and
    /// in the All Tools groups — nothing is side-only.
    pub const COMMON: [ControlKind; 12] = [
        ControlKind::Button,
        ControlKind::Label,
        ControlKind::TextBox,
        ControlKind::TextArea,
        ControlKind::CheckBox,
        ControlKind::RadioGroup,
        ControlKind::Dropdown,
        ControlKind::ListBox,
        ControlKind::Image,
        ControlKind::Panel,
        ControlKind::Frame,
        ControlKind::Tabs,
    ];

    /// All Tools window groups (2026-12-16): every
    /// kind exactly once, grouped Gambas-style by family.
    /// Groups grow as gap controls land (GridView, TreeView,
    /// DrawingArea, WebView…); the side panel stays at the
    /// twelve most common.
    pub const ALL_TOOLS_GROUPS: [(&'static str, &'static [ControlKind]); 7] = [
        (
            "Basic",
            &[
                ControlKind::Button,
                ControlKind::Label,
                ControlKind::Image,
                ControlKind::Divider,
                ControlKind::Spinner,
                ControlKind::ProgressBar,
                ControlKind::DrawingArea,
                ControlKind::URLLabel,
                ControlKind::LCDLabel,
            ],
        ),
        (
            "Input",
            &[
                ControlKind::TextBox,
                ControlKind::PasswordBox,
                ControlKind::TextArea,
                ControlKind::SearchBox,
                ControlKind::SpinBox,
                ControlKind::Slider,
                ControlKind::DateBox,
                ControlKind::ColorButton,
                ControlKind::FileChooser,
                ControlKind::ComboBox,
                ControlKind::ValueBox,
                ControlKind::MaskBox,
                ControlKind::TimeBox,
                ControlKind::FontChooser,
                ControlKind::ColorChooser,
            ],
        ),
        (
            "Choice",
            &[
                ControlKind::CheckBox,
                ControlKind::Toggler,
                ControlKind::RadioGroup,
                ControlKind::Dropdown,
                ControlKind::ListBox,
            ],
        ),
        (
            "Containers",
            &[
                ControlKind::Panel,
                ControlKind::Frame,
                ControlKind::Tabs,
                ControlKind::ScrollArea,
                ControlKind::HBox,
                ControlKind::VBox,
                ControlKind::Splitter,
                ControlKind::Spring,
                ControlKind::Expander,
                ControlKind::ButtonBox,
            ],
        ),
        (
            "Menus & bars",
            &[
                ControlKind::MenuButton,
                ControlKind::Toolbar,
                ControlKind::StatusBar,
            ],
        ),
        (
            "Data & views",
            &[
                ControlKind::GridView,
                ControlKind::TreeView,
                ControlKind::ListView,
                ControlKind::WebView,
                ControlKind::FileView,
                ControlKind::DirView,
                ControlKind::IconView,
            ],
        ),
        ("Non-visual", &[ControlKind::Timer]),
    ];

    /// One-line description shown beside the name in the
    /// All Tools window, so a kind is recognisable before
    /// it is placed. Also searched by the All Tools filter.
    pub fn description(self) -> &'static str {
        match self {
            ControlKind::Button => "Push button that fires Click",
            ControlKind::Label => "Static text",
            ControlKind::TextBox => "Single-line text entry",
            ControlKind::CheckBox => "On/off check with a label",
            ControlKind::Slider => "Draggable value slider",
            ControlKind::Panel => "Container that holds other controls",
            ControlKind::Dropdown => "Pick one item from a drop-down list",
            ControlKind::Toggler => "On/off switch",
            ControlKind::RadioGroup => "Pick one of a set of radio options",
            ControlKind::ProgressBar => "Shows progress towards done",
            ControlKind::Spinner => "Animated busy indicator",
            ControlKind::Image => "Picture",
            ControlKind::Divider => "Horizontal separator line",
            ControlKind::SearchBox => "Text entry with a search glyph",
            ControlKind::SpinBox => "Numeric entry with up/down steppers",
            ControlKind::ListBox => "Scrollable list, pick one item",
            ControlKind::Tabs => "Tabbed pages that hold controls",
            ControlKind::ScrollArea => "Scrollable block of text",
            ControlKind::Frame => "Captioned container that holds controls",
            ControlKind::TextArea => "Multi-line text entry",
            ControlKind::Timer => "Fires on an interval, invisible at runtime",
            ControlKind::DateBox => "Date entry with a calendar picker",
            ControlKind::ColorButton => "Button that picks a colour",
            ControlKind::FileChooser => "Button that picks a file",
            ControlKind::MenuButton => "Button that opens a menu of items",
            ControlKind::Toolbar => "Row of tool buttons",
            ControlKind::StatusBar => "Status text bar for the form bottom",
            ControlKind::PasswordBox => "Masked password entry",
            ControlKind::GridView => "Data grid: columns, rows, cell selection",
            ControlKind::TreeView => "Hierarchical tree, expand and collapse nodes",
            ControlKind::ListView => "Multi-column list with header, row selection",
            ControlKind::DrawingArea => "Paint surface, Draw event paints it",
            ControlKind::HBox => "Horizontal layout box, children flow in a row",
            ControlKind::VBox => "Vertical layout box, children flow in a column",
            ControlKind::Splitter => "Two panes with a draggable divider",
            ControlKind::Spring => "Flexible spacer that pushes siblings apart",
            ControlKind::ComboBox => "Editable combo entry with completion list",
            ControlKind::ValueBox => "Formatted numeric entry with range",
            ControlKind::MaskBox => "Text entry constrained by an input mask",
            ControlKind::TimeBox => "Time entry HH:MM with steppers",
            ControlKind::WebView => "Embedded web page (Pluto flagship, URL property)",
            ControlKind::FileView => "File list for a folder, pick a file",
            ControlKind::DirView => "Folder tree, pick a directory",
            ControlKind::FontChooser => "Button that picks a font family and size",
            ControlKind::ColorChooser => "Colour picker with swatch and hex value",
            ControlKind::Expander => "Collapsible captioned container",
            ControlKind::IconView => "Grid of icons with labels, pick one",
            ControlKind::URLLabel => "Clickable link label that opens a URL",
            ControlKind::LCDLabel => "Seven-segment style numeric readout",
            ControlKind::ButtonBox => "Row of dialog buttons (OK, Cancel, Apply)",
        }
    }

    /// All Tools groups filtered by a search query: a kind
    /// matches when every whitespace-separated word of the
    /// query appears (case-insensitively) in its label,
    /// description or group name. Empty query = everything.
    /// Groups with no matches are dropped, so the window
    /// never shows a heading over nothing.
    pub fn all_tools_filtered(query: &str) -> Vec<(&'static str, Vec<ControlKind>)> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(|word| word.to_lowercase())
            .collect();
        ControlKind::ALL_TOOLS_GROUPS
            .iter()
            .filter_map(|(group, kinds)| {
                let matched: Vec<ControlKind> = kinds
                    .iter()
                    .copied()
                    .filter(|kind| {
                        let haystack = format!("{} {} {}", kind.label(), kind.description(), group)
                            .to_lowercase();
                        words.iter().all(|word| haystack.contains(word))
                    })
                    .collect();
                (!matched.is_empty()).then_some((*group, matched))
            })
            .collect()
    }

    /// Toolbox category header this kind sits under.
    pub fn category(self) -> &'static str {
        match self {
            ControlKind::Button | ControlKind::Label => "Basic",
            ControlKind::TextBox
            | ControlKind::SearchBox
            | ControlKind::TextArea
            | ControlKind::PasswordBox
            | ControlKind::DateBox
            | ControlKind::ComboBox
            | ControlKind::MaskBox
            | ControlKind::TimeBox
            | ControlKind::FileChooser => "Input",
            ControlKind::CheckBox
            | ControlKind::Toggler
            | ControlKind::RadioGroup
            | ControlKind::Dropdown
            | ControlKind::ListBox
            | ControlKind::ColorButton => "Choice",
            ControlKind::Slider | ControlKind::SpinBox | ControlKind::ValueBox => "Numeric",
            ControlKind::ProgressBar | ControlKind::Spinner => "Status",
            ControlKind::Image | ControlKind::Divider | ControlKind::DrawingArea => "Display",
            ControlKind::Panel
            | ControlKind::Frame
            | ControlKind::ScrollArea
            | ControlKind::HBox
            | ControlKind::VBox
            | ControlKind::Splitter
            | ControlKind::Spring
            | ControlKind::Tabs => "Containers",
            ControlKind::MenuButton | ControlKind::Toolbar | ControlKind::StatusBar => {
                "Bars & Menus"
            }
            ControlKind::Timer => "Non-visual",
            ControlKind::GridView
            | ControlKind::TreeView
            | ControlKind::ListView
            | ControlKind::WebView
            | ControlKind::FileView
            | ControlKind::DirView
            | ControlKind::IconView => "Data & views",
            ControlKind::FontChooser | ControlKind::ColorChooser => "Input",
            ControlKind::Expander | ControlKind::ButtonBox => "Containers",
            ControlKind::URLLabel | ControlKind::LCDLabel => "Display",
        }
    }

    /// Toolbox icon glyph (2026-12-17: Gambas-style
    /// icon-only toolbox, name on hover). Every kind has
    /// its own glyph — pairwise distinct, test-asserted —
    /// so the dense grid scans by shape alone.
    pub fn glyph(self) -> &'static str {
        match self {
            ControlKind::Button => "▭",
            ControlKind::Label => "T",
            ControlKind::TextBox => "⌨",
            ControlKind::SearchBox => "⌕",
            ControlKind::CheckBox => "☑",
            ControlKind::Toggler => "◐",
            ControlKind::RadioGroup => "◉",
            ControlKind::Dropdown => "▾",
            ControlKind::ListBox => "☰",
            ControlKind::Slider => "─●─",
            ControlKind::SpinBox => "↕",
            ControlKind::ProgressBar => "▰",
            ControlKind::Spinner => "◌",
            ControlKind::Image => "▣",
            ControlKind::Divider => "―",
            ControlKind::Panel => "▢",
            ControlKind::Frame => "⊞",
            ControlKind::ScrollArea => "⇕",
            ControlKind::Tabs => "▤",
            ControlKind::TextArea => "≣",
            ControlKind::Timer => "◷",
            ControlKind::DateBox => "▦",
            ControlKind::ColorButton => "●",
            ControlKind::FileChooser => "⇪",
            ControlKind::MenuButton => "☰▾",
            ControlKind::Toolbar => "⊟",
            ControlKind::StatusBar => "▁",
            ControlKind::PasswordBox => "•••",
            ControlKind::GridView => "▥",
            ControlKind::TreeView => "⤷☰",
            ControlKind::ListView => "☰▤",
            ControlKind::DrawingArea => "✎▢",
            ControlKind::HBox => "▭▭▭",
            ControlKind::VBox => "☷",
            ControlKind::Splitter => "◫",
            ControlKind::Spring => "⇔",
            ControlKind::ComboBox => "⌨▾",
            ControlKind::ValueBox => "#.00",
            ControlKind::MaskBox => "▦-▦",
            ControlKind::TimeBox => "◷:",
            ControlKind::WebView => "◎▭",
            ControlKind::FileView => "▤☰",
            ControlKind::DirView => "▸▢",
            ControlKind::FontChooser => "Aa",
            ControlKind::ColorChooser => "◑",
            ControlKind::Expander => "▾▢",
            ControlKind::IconView => "▦▦",
            ControlKind::URLLabel => "↗",
            ControlKind::LCDLabel => "88:88",
            ControlKind::ButtonBox => "▭▭",
        }
    }

    /// Hover tooltip for the icon-only toolbox: name +
    /// description, since the grid itself shows no text
    /// labels (2026-12-17).
    pub fn toolbox_tooltip(self) -> String {
        format!("{} — {}", self.label(), self.description())
    }

    /// Default item list for a fresh control of this kind
    /// (dropdown / radio / list options, tab page titles).
    pub fn default_items(self) -> Vec<String> {
        match self {
            ControlKind::Dropdown
            | ControlKind::RadioGroup
            | ControlKind::ListBox
            | ControlKind::ComboBox => {
                vec!["One".into(), "Two".into(), "Three".into()]
            }
            ControlKind::Tabs => vec!["First".into(), "Second".into()],
            ControlKind::MenuButton => vec!["One".into(), "Two".into(), "Three".into()],
            ControlKind::Toolbar => vec!["New".into(), "Open".into(), "Save".into()],
            ControlKind::FileView => vec![
                "readme.txt".into(),
                "notes.md".into(),
                "photo.png".into(),
                "main.rs".into(),
            ],
            ControlKind::DirView => vec!["Documents".into(), "Pictures".into(), "Projects".into()],
            ControlKind::IconView => vec![
                "Home".into(),
                "Files".into(),
                "Settings".into(),
                "Help".into(),
            ],
            ControlKind::ButtonBox => {
                vec!["OK".into(), "Cancel".into(), "Apply".into()]
            }
            _ => Vec::new(),
        }
    }

    /// Whether this kind carries an editable item list.
    pub fn has_items(self) -> bool {
        matches!(
            self,
            ControlKind::Dropdown
                | ControlKind::RadioGroup
                | ControlKind::ListBox
                | ControlKind::ComboBox
                | ControlKind::Tabs
                | ControlKind::MenuButton
                | ControlKind::Toolbar
                | ControlKind::FileView
                | ControlKind::DirView
                | ControlKind::IconView
                | ControlKind::ButtonBox
        )
    }

    /// Default column headers (GridView / ListView).
    pub fn default_columns(self) -> Vec<String> {
        match self {
            ControlKind::GridView => vec!["Name".into(), "Value".into(), "Notes".into()],
            ControlKind::ListView => vec!["Name".into(), "Size".into(), "Modified".into()],
            _ => Vec::new(),
        }
    }

    /// Default data rows (GridView / ListView), one
    /// `Vec` of cells per row, parallel to the columns.
    pub fn default_rows(self) -> Vec<Vec<String>> {
        match self {
            ControlKind::GridView => vec![
                vec!["Alpha".into(), "1".into(), "First".into()],
                vec!["Beta".into(), "2".into(), "Second".into()],
                vec!["Gamma".into(), "3".into(), "Third".into()],
            ],
            ControlKind::ListView => vec![
                vec!["readme.txt".into(), "2 KB".into(), "Today".into()],
                vec!["notes.md".into(), "5 KB".into(), "Yesterday".into()],
                vec!["photo.png".into(), "1.2 MB".into(), "Last week".into()],
            ],
            _ => Vec::new(),
        }
    }

    /// Default tree (TreeView): nested nodes, expanded.
    pub fn default_nodes(self) -> Vec<TreeNode> {
        if self != ControlKind::TreeView {
            return Vec::new();
        }
        vec![
            TreeNode::new(
                "Documents",
                vec![
                    TreeNode::leaf("Report.txt"),
                    TreeNode::new("Projects", vec![TreeNode::leaf("RustyIDE")]),
                ],
            ),
            TreeNode::new("Pictures", vec![TreeNode::leaf("photo.png")]),
            TreeNode::leaf("readme.txt"),
        ]
    }

    /// Whether this kind is a Gambas data/view control
    /// (gap batch 1): GridView, TreeView, ListView.
    pub fn is_data_view(self) -> bool {
        matches!(
            self,
            ControlKind::GridView | ControlKind::TreeView | ControlKind::ListView
        )
    }

    /// Whether this kind is non-visual at runtime (Timer):
    /// the canvas chip is designer-only, generated code
    /// wires behaviour (a subscription) with no view layer,
    /// and it cannot be embedded in a container.
    pub fn is_non_visual(self) -> bool {
        matches!(self, ControlKind::Timer)
    }

    /// Whether Tab can land on this kind in the generated
    /// program (Tier 2 Stage 6 tab-order editor): interactive
    /// controls yes; labels, containers, display-only kinds
    /// and the non-visual Timer no. Toolbar/StatusBar are
    /// bars of buttons/text with no single focus target in
    /// the generated code, so they are not in the order.
    pub fn is_focusable(self) -> bool {
        matches!(
            self,
            ControlKind::Button
                | ControlKind::TextBox
                | ControlKind::SearchBox
                | ControlKind::TextArea
                | ControlKind::PasswordBox
                | ControlKind::DateBox
                | ControlKind::FileChooser
                | ControlKind::CheckBox
                | ControlKind::Toggler
                | ControlKind::RadioGroup
                | ControlKind::Dropdown
                | ControlKind::ListBox
                | ControlKind::ColorButton
                | ControlKind::Slider
                | ControlKind::SpinBox
                | ControlKind::Tabs
                | ControlKind::MenuButton
                | ControlKind::GridView
                | ControlKind::TreeView
                | ControlKind::ListView
                | ControlKind::DrawingArea
                | ControlKind::ComboBox
                | ControlKind::ValueBox
                | ControlKind::MaskBox
                | ControlKind::TimeBox
                | ControlKind::WebView
                | ControlKind::FileView
                | ControlKind::DirView
                | ControlKind::FontChooser
                | ControlKind::ColorChooser
                | ControlKind::Expander
                | ControlKind::IconView
                | ControlKind::URLLabel
                | ControlKind::ButtonBox
        )
    }

    /// Whether this kind can hold child controls (Tier 2
    /// real flat containers, 2026-12-15): Panel, Frame and
    /// Tabs. ScrollArea sits in the toolbox Containers
    /// group but its content is authored text, so it cannot
    /// be a parent — it can still be a child.
    pub fn is_container(self) -> bool {
        matches!(
            self,
            ControlKind::Panel
                | ControlKind::Frame
                | ControlKind::Tabs
                | ControlKind::HBox
                | ControlKind::VBox
                | ControlKind::Splitter
                | ControlKind::Expander
        )
    }

    /// Layout container with an implied flow direction
    /// (gap batch 2): HBox rows, VBox columns, Splitter
    /// two panes. Arrangement property is redundant here.
    pub fn is_layout_box(self) -> bool {
        matches!(
            self,
            ControlKind::HBox | ControlKind::VBox | ControlKind::Splitter
        )
    }

    /// Whether this kind carries a numeric value + range.
    pub fn has_value(self) -> bool {
        matches!(
            self,
            ControlKind::Slider
                | ControlKind::ProgressBar
                | ControlKind::SpinBox
                | ControlKind::ValueBox
        )
    }

    /// Whether this kind carries a selected-item index.
    pub fn has_selected(self) -> bool {
        // MenuButton / Toolbar carry items but no selected
        // index — their Click handler receives the index.
        matches!(
            self,
            ControlKind::Dropdown
                | ControlKind::RadioGroup
                | ControlKind::ListBox
                | ControlKind::Tabs
                | ControlKind::GridView
                | ControlKind::TreeView
                | ControlKind::ListView
                | ControlKind::ComboBox
                | ControlKind::FileView
                | ControlKind::DirView
                | ControlKind::IconView
        )
    }

    /// Whether this kind shows authored text whose font the
    /// designer/codegen can style (Tier 2 font editor).
    /// Kinds whose text is drawn by a libcosmic widget with
    /// no font hook (checkbox label, dropdown, spin button…)
    /// still carry the fields — canvas shows size/bold —
    /// but generated code flags the limit with a NOTE.
    pub fn has_font(self) -> bool {
        !matches!(
            self,
            ControlKind::Slider
                | ControlKind::ProgressBar
                | ControlKind::Spinner
                | ControlKind::Image
                | ControlKind::Divider
                | ControlKind::DrawingArea
                | ControlKind::Spring
                | ControlKind::Timer
                | ControlKind::WebView
                | ControlKind::IconView
        )
    }

    /// Short label used in the toolbox and the tree.
    pub fn label(self) -> &'static str {
        match self {
            ControlKind::Button => "Button",
            ControlKind::Label => "Label",
            ControlKind::TextBox => "TextBox",
            ControlKind::CheckBox => "CheckBox",
            ControlKind::Slider => "Slider",
            ControlKind::Panel => "Panel",
            ControlKind::Dropdown => "Dropdown",
            ControlKind::Toggler => "Toggler",
            ControlKind::RadioGroup => "RadioGroup",
            ControlKind::ProgressBar => "ProgressBar",
            ControlKind::Spinner => "Spinner",
            ControlKind::Image => "Image",
            ControlKind::Divider => "Divider",
            ControlKind::SearchBox => "SearchBox",
            ControlKind::SpinBox => "SpinBox",
            ControlKind::ListBox => "ListBox",
            ControlKind::Tabs => "Tabs",
            ControlKind::ScrollArea => "ScrollArea",
            ControlKind::Frame => "Frame",
            ControlKind::TextArea => "TextArea",
            ControlKind::Timer => "Timer",
            ControlKind::DateBox => "DateBox",
            ControlKind::ColorButton => "ColorButton",
            ControlKind::FileChooser => "FileChooser",
            ControlKind::MenuButton => "MenuButton",
            ControlKind::Toolbar => "Toolbar",
            ControlKind::StatusBar => "StatusBar",
            ControlKind::PasswordBox => "PasswordBox",
            ControlKind::GridView => "GridView",
            ControlKind::TreeView => "TreeView",
            ControlKind::ListView => "ListView",
            ControlKind::DrawingArea => "DrawingArea",
            ControlKind::HBox => "HBox",
            ControlKind::VBox => "VBox",
            ControlKind::Splitter => "Splitter",
            ControlKind::Spring => "Spring",
            ControlKind::ComboBox => "ComboBox",
            ControlKind::ValueBox => "ValueBox",
            ControlKind::MaskBox => "MaskBox",
            ControlKind::TimeBox => "TimeBox",
            ControlKind::WebView => "WebView",
            ControlKind::FileView => "FileView",
            ControlKind::DirView => "DirView",
            ControlKind::FontChooser => "FontChooser",
            ControlKind::ColorChooser => "ColorChooser",
            ControlKind::Expander => "Expander",
            ControlKind::IconView => "IconView",
            ControlKind::URLLabel => "URLLabel",
            ControlKind::LCDLabel => "LCDLabel",
            ControlKind::ButtonBox => "ButtonBox",
        }
    }

    /// Events the Properties Events list offers for this kind
    /// (Tier 1, 2026-12-13), Gambas-style names. The first is
    /// the default event (double-click target, wired by
    /// codegen for kinds that emit a message); the rest
    /// insert a handler stub named `<control>_<event>` —
    /// generated code does not call those yet, same honesty
    /// rule as the KDE/GNOME templates.
    pub fn events(self) -> &'static [&'static str] {
        match self {
            ControlKind::Button => &["Click", "MouseEnter", "MouseLeave"],
            ControlKind::Label => &["Click", "MouseEnter", "MouseLeave"],
            ControlKind::TextBox | ControlKind::SearchBox => {
                &["Change", "Activate", "KeyPress", "GotFocus", "LostFocus"]
            }
            ControlKind::CheckBox | ControlKind::Toggler => &["Toggle", "Click"],
            ControlKind::Slider | ControlKind::SpinBox => &["Change", "Click"],
            ControlKind::Dropdown | ControlKind::RadioGroup | ControlKind::ListBox => {
                &["Change", "Click", "Activate"]
            }
            ControlKind::Tabs => &["Change", "Click"],
            ControlKind::Panel | ControlKind::Frame | ControlKind::ScrollArea => {
                &["Click", "MouseEnter", "MouseLeave"]
            }
            ControlKind::ProgressBar | ControlKind::Spinner | ControlKind::Divider => &["Click"],
            ControlKind::Image => &["Click", "MouseEnter", "MouseLeave"],
            ControlKind::TextArea | ControlKind::PasswordBox => {
                &["Change", "Activate", "KeyPress", "GotFocus", "LostFocus"]
            }
            ControlKind::Timer => &["Timer"],
            ControlKind::DateBox => &["Change", "Click", "GotFocus", "LostFocus"],
            ControlKind::ColorButton | ControlKind::FileChooser => &["Change", "Click"],
            ControlKind::MenuButton | ControlKind::Toolbar | ControlKind::StatusBar => {
                &["Click", "MouseEnter", "MouseLeave"]
            }
            ControlKind::GridView | ControlKind::ListView => &["Select", "Activate", "Click"],
            ControlKind::TreeView => &["Select", "Activate", "Expand", "Collapse"],
            ControlKind::DrawingArea => &["Draw", "Click", "MouseEnter", "MouseLeave"],
            ControlKind::HBox | ControlKind::VBox | ControlKind::Spring => &["Click"],
            ControlKind::Splitter => &["Change", "Click"],
            ControlKind::ComboBox => &["Change", "Activate", "Click", "GotFocus", "LostFocus"],
            ControlKind::ValueBox | ControlKind::MaskBox | ControlKind::TimeBox => {
                &["Change", "Activate", "GotFocus", "LostFocus"]
            }
            ControlKind::WebView => &["Load", "Click", "TitleChange"],
            ControlKind::FileView | ControlKind::DirView | ControlKind::IconView => {
                &["Select", "Activate", "Click"]
            }
            ControlKind::FontChooser | ControlKind::ColorChooser => &["Change", "Click"],
            ControlKind::Expander => &["Toggle", "Click"],
            ControlKind::URLLabel => &["Click", "MouseEnter", "MouseLeave"],
            ControlKind::LCDLabel => &["Click"],
            ControlKind::ButtonBox => &["Click", "MouseEnter", "MouseLeave"],
        }
    }
}

/// Gambas `Border` property (property additions,
/// 2026-12-16): the frame drawn around a control.
/// `None` is the default every older form loads with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BorderStyle {
    #[default]
    None,
    Plain,
    Sunken,
    Raised,
}

impl BorderStyle {
    pub const ALL: [BorderStyle; 4] = [
        BorderStyle::None,
        BorderStyle::Plain,
        BorderStyle::Sunken,
        BorderStyle::Raised,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BorderStyle::None => "None",
            BorderStyle::Plain => "Plain",
            BorderStyle::Sunken => "Sunken",
            BorderStyle::Raised => "Raised",
        }
    }

    pub fn is_none(&self) -> bool {
        matches!(self, BorderStyle::None)
    }
}

/// Gambas container `Arrangement` (property additions,
/// 2026-12-16): children of a Panel/Frame flow in a row
/// or column with the container's Spacing/Padding instead
/// of sitting at absolute offsets. `None` (default, every
/// older form) keeps absolute positioning. Tabs keeps
/// per-page absolute children — arrangement there is
/// warned about, not faked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Arrangement {
    #[default]
    None,
    Horizontal,
    Vertical,
}

impl Arrangement {
    pub const ALL: [Arrangement; 3] = [
        Arrangement::None,
        Arrangement::Horizontal,
        Arrangement::Vertical,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Arrangement::None => "None",
            Arrangement::Horizontal => "Horizontal",
            Arrangement::Vertical => "Vertical",
        }
    }

    pub fn is_none(&self) -> bool {
        matches!(self, Arrangement::None)
    }
}

/// Gambas selection mode for data/view controls
/// (gap batch 1, 2026-12-16). `Single` is the default
/// every older form loads with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SelectionMode {
    #[default]
    Single,
    Multiple,
    None,
}

impl SelectionMode {
    pub const ALL: [SelectionMode; 3] = [
        SelectionMode::Single,
        SelectionMode::Multiple,
        SelectionMode::None,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SelectionMode::Single => "Single",
            SelectionMode::Multiple => "Multiple",
            SelectionMode::None => "None",
        }
    }

    pub fn is_single(&self) -> bool {
        matches!(self, SelectionMode::Single)
    }
}

/// One TreeView node: a label, whether it starts
/// expanded, and its children (recursive, so the
/// `.form.json` reads like the tree it draws).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreeNode {
    pub label: String,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub expanded: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TreeNode>,
}

fn is_true(value: &bool) -> bool {
    *value
}

impl TreeNode {
    pub fn new(label: impl Into<String>, children: Vec<TreeNode>) -> Self {
        Self {
            label: label.into(),
            expanded: true,
            children,
        }
    }

    pub fn leaf(label: impl Into<String>) -> Self {
        Self::new(label, Vec::new())
    }
}

/// One visible TreeView row after flattening: depth,
/// label, and whether it has children / is expanded.
/// Canvas, codegen and the selection index all count
/// these rows, so they cannot drift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRow {
    pub depth: usize,
    pub label: String,
    pub has_children: bool,
    pub expanded: bool,
}

/// Flatten tree nodes to the rows a viewer shows:
/// children appear only under an expanded parent.
pub fn visible_tree_rows(nodes: &[TreeNode]) -> Vec<TreeRow> {
    flatten_tree(nodes, true)
}

/// Flatten every node regardless of expanded state —
/// the index space generated expand/collapse state
/// (a `Vec<bool>` per node) is keyed by.
pub fn flatten_tree_nodes(nodes: &[TreeNode]) -> Vec<TreeRow> {
    flatten_tree(nodes, false)
}

fn flatten_tree(nodes: &[TreeNode], respect_expanded: bool) -> Vec<TreeRow> {
    fn walk(nodes: &[TreeNode], depth: usize, respect_expanded: bool, out: &mut Vec<TreeRow>) {
        for node in nodes {
            out.push(TreeRow {
                depth,
                label: node.label.clone(),
                has_children: !node.children.is_empty(),
                expanded: node.expanded,
            });
            if node.expanded || !respect_expanded {
                walk(&node.children, depth + 1, respect_expanded, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(nodes, 0, respect_expanded, &mut out);
    out
}

/// One control placed on a form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Control {
    /// Stable id, unique within the form (e.g. `c1`, `c2`).
    pub id: String,
    pub kind: ControlKind,
    /// Unique name used in generated code, e.g. `Button1`.
    pub name: String,
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub visible: bool,
    pub enabled: bool,
    /// Background colour as `#RRGGBB`.
    pub bg: String,
    /// Foreground (text) colour as `#RRGGBB`.
    pub fg: String,
    /// Item list: dropdown / radio / list options, tab page
    /// titles. Empty for kinds without items. `serde(default)`
    /// so `.form.json` files written before the toolbox
    /// expansion still load.
    #[serde(default)]
    pub items: Vec<String>,
    /// Tab page bodies, parallel to `items` (Tabs only).
    #[serde(default)]
    pub page_texts: Vec<String>,
    /// Numeric value: slider / progress percent / spin box.
    #[serde(default)]
    pub value: f64,
    /// Numeric range low (slider / progress / spin box).
    #[serde(default)]
    pub min: f64,
    /// Numeric range high. Defaults to 100 so pre-expansion
    /// sliders (generated as `0.0..=100.0`) keep their range.
    #[serde(default = "default_max")]
    pub max: f64,
    /// Spin-box step (slider step is not modelled).
    #[serde(default = "default_step")]
    pub step: f64,
    /// Selected item index (dropdown / radio / list / tabs);
    /// -1 means nothing selected.
    #[serde(default)]
    pub selected: i32,
    /// Checked state (check box / toggler).
    #[serde(default)]
    pub checked: bool,
    /// Image file path (Image only), relative to the project
    /// or absolute. Empty means no image chosen yet.
    #[serde(default)]
    pub path: String,
    /// Designer lock (Tier 1, 2026-12-13): a locked control
    /// cannot be moved, resized or deleted in the designer
    /// until unlocked. Designer-only state — generated code
    /// ignores it. `serde(default)` so older forms load.
    #[serde(default)]
    pub locked: bool,
    /// Parent container id (Tier 2 real flat containers):
    /// the Panel/Frame/Tabs this control is embedded in,
    /// `None` = directly on the form. Coordinates stay
    /// ABSOLUTE form coordinates (the model choice: every
    /// existing drag/resize/align/guide/codegen path keeps
    /// working unchanged, Properties X/Y stay form-space,
    /// and the parent-relative offset is computed where it
    /// is needed — canvas clipping and generated code).
    /// `serde(default)` + skip-when-None so pre-container
    /// `.form.json` files load and re-save without churn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Tab page this control sits on when its parent is a
    /// Tabs control (0-based, parallel to the parent's
    /// `items`); meaningless for other parents, kept 0.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub tab_page: usize,
    /// Font editor (Tier 2 property editors, 2026-12-15):
    /// family name (empty = theme/form font), size in pt
    /// (0 = theme/form size), bold / italic. All
    /// `serde(default)` + skip-when-default so older
    /// `.form.json` files load and re-save without churn.
    /// Family is a plain name: the generated program asks
    /// libcosmic/iced for that family, so it must be
    /// installed on the machine running it or iced falls
    /// back to the theme font (flagged in Properties).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub font_family: String,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub font_size: u32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub font_bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub font_italic: bool,
    /// Toolbox batch 1 (Tier 2 Stage 5): placeholder text
    /// (TextArea / PasswordBox). Skip-when-empty so older
    /// `.form.json` files re-save without churn.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub placeholder: String,
    /// Chosen colour as `#RRGGBB` (ColorButton only; empty
    /// for other kinds). Distinct from `bg`, which styles
    /// the control chrome.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    /// File filter (FileChooser only): comma/space separated
    /// globs or extensions, e.g. `*.png, *.jpg` or `png jpg`.
    /// Empty means any file. See [`filter_globs`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub filter: String,
    /// Tick interval in milliseconds (Timer only; 0 in a
    /// hand-edited/older file means the 1000 ms default —
    /// see [`Control::effective_interval_ms`]).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub interval_ms: u32,
    /// Tab-order position (Tier 2 Stage 6): `None` = not
    /// explicitly ordered, so the control sorts after every
    /// ordered one in creation order — a form that never
    /// opened the tab-order editor tabs in creation order,
    /// exactly as before. The editor materialises 0..n on
    /// the first move. Only focusable kinds take part (see
    /// [`ControlKind::is_focusable`]); copies start unordered
    /// (they append to the end). `serde(default)` +
    /// skip-when-None so older `.form.json` files load and
    /// re-save without churn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_index: Option<u32>,
    /// Gambas uniform properties (property additions,
    /// 2026-12-16): hover tooltip text, free-form Tag
    /// user data, Border frame, keyboard Shortcut
    /// (authored text like menus, e.g. `Ctrl+S`; fires
    /// a Button's Click), and container Arrangement
    /// with Spacing/Padding. All `serde(default)` +
    /// skip-when-default so older `.form.json` files
    /// load and re-save without churn.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tooltip: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tag: String,
    #[serde(default, skip_serializing_if = "BorderStyle::is_none")]
    pub border: BorderStyle,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub shortcut: String,
    #[serde(default, skip_serializing_if = "Arrangement::is_none")]
    pub arrangement: Arrangement,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub spacing: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub padding: u32,
    /// Gap controls batch 1 (2026-12-16): GridView /
    /// ListView column headers and data rows (cells per
    /// row), TreeView nested nodes, header visibility
    /// and selection mode. All `serde(default)` +
    /// skip-when-default so older `.form.json` files
    /// load and re-save without churn. `selected`
    /// (above) is the selected row / visible tree row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<TreeNode>,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub show_header: bool,
    #[serde(default, skip_serializing_if = "SelectionMode::is_single")]
    pub selection_mode: SelectionMode,
    /// Gap controls batch 2 (2026-12-16): MaskBox input
    /// mask (`#` digit, `A` letter, `*` any, rest literal,
    /// e.g. `###-##-####`), ValueBox display format
    /// (e.g. `#,##0.00`, `%` suffix), Splitter pane ratio
    /// 0..1 and orientation. All serde-default +
    /// skip-when-default so older forms load/re-save
    /// without churn. ComboBox reuses items/text/selected,
    /// ValueBox value/min/max/step, TimeBox text HH:MM,
    /// DrawingArea bg, HBox/VBox spacing/padding.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mask: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub format: String,
    #[serde(default = "default_ratio", skip_serializing_if = "is_default_ratio")]
    pub ratio: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub split_vertical: bool,
    /// Gap controls batch 3 (2026-12-16): WebView page
    /// URL and URLLabel link target. FileView/DirView
    /// reuse `path` (folder) + items, FontChooser reuses
    /// font_family/font_size + text, ColorChooser reuses
    /// `color`, Expander reuses `checked` (expanded) and
    /// is a container, IconView/ButtonBox reuse items.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
}

fn default_ratio() -> f64 {
    0.5
}

fn is_default_ratio(value: &f64) -> bool {
    *value == 0.5
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Effective font for a control: its own fields win, then
/// the form's, then theme defaults (size 0 = theme size).
/// One definition shared by canvas paint, Properties and
/// codegen so the three cannot drift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveFont {
    pub family: String,
    pub size: u32,
    pub bold: bool,
    pub italic: bool,
}

impl EffectiveFont {
    pub fn is_default(&self) -> bool {
        self.family.is_empty() && self.size == 0 && !self.bold && !self.italic
    }
}

fn is_zero_usize(value: &usize) -> bool {
    *value == 0
}

/// Outcome of dropping a dragged control at a form point
/// (Tier 2 containers): what releasing the drag would do
/// to its parent link. The canvas paints this live (drop
/// highlight + label) and the app applies it on release,
/// so feedback and result cannot drift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropOutcome {
    /// Embed into this container, on this tab page
    /// (page is 0 unless the container is Tabs).
    Embed { parent: String, page: usize },
    /// Leave the current parent; land on the form.
    Unembed,
    /// Parent link already matches the drop point.
    Keep,
    /// Refused, with the plain-words reason to show.
    Refused(String),
}

fn default_max() -> f64 {
    100.0
}

fn default_step() -> f64 {
    1.0
}

impl Control {
    pub fn new(
        id: impl Into<String>,
        kind: ControlKind,
        name: impl Into<String>,
        x: i32,
        y: i32,
    ) -> Self {
        let (w, h) = kind.default_size();
        Self {
            id: id.into(),
            kind,
            name: name.into(),
            text: kind.default_text().to_string(),
            x,
            y,
            w,
            h,
            visible: true,
            enabled: true,
            bg: default_bg(kind),
            fg: "#FFFFFF".to_string(),
            items: kind.default_items(),
            page_texts: if kind == ControlKind::Tabs {
                vec!["First page".to_string(), "Second page".to_string()]
            } else {
                Vec::new()
            },
            value: if kind == ControlKind::ProgressBar {
                50.0
            } else if kind == ControlKind::ValueBox {
                12.5
            } else {
                0.0
            },
            min: 0.0,
            max: 100.0,
            step: 1.0,
            selected: 0,
            checked: kind == ControlKind::Expander,
            path: match kind {
                ControlKind::FileView | ControlKind::DirView => ".".to_string(),
                _ => String::new(),
            },
            locked: false,
            parent: None,
            tab_page: 0,
            font_family: if kind == ControlKind::FontChooser {
                "Sans".to_string()
            } else {
                String::new()
            },
            font_size: if kind == ControlKind::FontChooser {
                12
            } else {
                0
            },
            font_bold: false,
            font_italic: false,
            placeholder: kind.default_placeholder().to_string(),
            color: if matches!(kind, ControlKind::ColorButton | ControlKind::ColorChooser) {
                "#3E88FF".to_string()
            } else {
                String::new()
            },
            filter: String::new(),
            interval_ms: if kind == ControlKind::Timer { 1000 } else { 0 },
            tab_index: None,
            tooltip: String::new(),
            tag: String::new(),
            border: BorderStyle::None,
            shortcut: String::new(),
            arrangement: Arrangement::None,
            spacing: if matches!(kind, ControlKind::HBox | ControlKind::VBox) {
                8
            } else {
                0
            },
            padding: if matches!(kind, ControlKind::HBox | ControlKind::VBox) {
                8
            } else {
                0
            },
            columns: kind.default_columns(),
            rows: kind.default_rows(),
            nodes: kind.default_nodes(),
            show_header: true,
            selection_mode: SelectionMode::Single,
            mask: if kind == ControlKind::MaskBox {
                "###-##-####".to_string()
            } else {
                String::new()
            },
            format: if kind == ControlKind::ValueBox {
                "#,##0.00".to_string()
            } else {
                String::new()
            },
            ratio: 0.5,
            split_vertical: false,
            url: match kind {
                ControlKind::WebView => "https://example.com".to_string(),
                ControlKind::URLLabel => "https://example.com".to_string(),
                _ => String::new(),
            },
        }
    }

    /// Timer interval actually generated: 0 (older or
    /// hand-edited file) means 1000 ms, anything under
    /// 10 ms clamps to 10 ms so a typo cannot spin a core.
    pub fn effective_interval_ms(&self) -> u32 {
        if self.interval_ms == 0 {
            1000
        } else {
            self.interval_ms.max(10)
        }
    }

    /// The selected index clamped into the item list, or
    /// `None` when nothing is (or can be) selected.
    pub fn selected_index(&self) -> Option<usize> {
        // Data/view kinds select among rows / visible
        // tree rows; item kinds among items.
        let count = match self.kind {
            ControlKind::GridView | ControlKind::ListView => self.rows.len(),
            ControlKind::TreeView => visible_tree_rows(&self.nodes).len(),
            _ => self.items.len(),
        };
        if self.selected < 0 || count == 0 {
            None
        } else {
            Some((self.selected as usize).min(count - 1))
        }
    }

    /// The numeric value clamped into [min, max] (a reversed
    /// or empty range clamps to `min`, never panics).
    pub fn clamped_value(&self) -> f64 {
        if self.max > self.min {
            self.value.clamp(self.min, self.max)
        } else {
            self.min
        }
    }

    /// The event handler name Gambas would generate for this control's
    /// default event (a click), e.g. `Button1_Click`.
    pub fn default_event_name(&self) -> String {
        format!("{}_Click", self.name)
    }

    /// The parsed Shortcut property, `None` when blank
    /// or invalid (invalid is warned, never silent —
    /// see [`Form::property_warnings`]).
    pub fn parsed_shortcut(&self) -> Option<Shortcut> {
        parse_shortcut(&self.shortcut).ok().flatten()
    }
}

/// Default background per control kind (the Pluto palette).
pub fn default_bg(kind: ControlKind) -> String {
    match kind {
        ControlKind::Button => "#3E88FF".to_string(),
        ControlKind::Panel
        | ControlKind::Frame
        | ControlKind::ScrollArea
        | ControlKind::Tabs
        | ControlKind::Toolbar
        | ControlKind::StatusBar
        | ControlKind::GridView
        | ControlKind::TreeView
        | ControlKind::ListView
        | ControlKind::DrawingArea
        | ControlKind::HBox
        | ControlKind::VBox
        | ControlKind::Splitter
        | ControlKind::Spring
        | ControlKind::WebView
        | ControlKind::FileView
        | ControlKind::DirView
        | ControlKind::Expander
        | ControlKind::IconView
        | ControlKind::ButtonBox => "#2E2E2E".to_string(),
        ControlKind::LCDLabel => "#161616".to_string(),
        ControlKind::Slider | ControlKind::ProgressBar => "#A1C0EB".to_string(),
        _ => "#4A4A4A".to_string(),
    }
}

/// A form: the design surface plus its controls.
/// Parse the Properties/inspector item-list field: entries
/// separated by `|`, whitespace trimmed, empties dropped.
/// One definition shared by the flat Properties panel and the
/// flex inspector so the two designers cannot drift.
pub fn parse_items(text: &str) -> Vec<String> {
    text.split('|')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

/// Inverse of [`parse_items`] for display in the field.
pub fn format_items(items: &[String]) -> String {
    items.join(" | ")
}

/// Parse the Properties Columns field (GridView /
/// ListView): headers separated by `|`, like Items.
pub fn parse_columns(text: &str) -> Vec<String> {
    parse_items(text)
}

/// Inverse of [`parse_columns`].
pub fn format_columns(columns: &[String]) -> String {
    format_items(columns)
}

/// Parse the Properties Rows field (GridView /
/// ListView): rows separated by `;`, cells by `|`,
/// e.g. `Alpha | 1; Beta | 2`. Empty rows dropped;
/// a row may have fewer cells than columns (drawn
/// blank) — wider rows are warned, not truncated.
pub fn parse_rows(text: &str) -> Vec<Vec<String>> {
    text.split(';')
        .map(|row| {
            row.split('|')
                .map(|cell| cell.trim().to_string())
                .collect::<Vec<_>>()
        })
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .collect()
}

/// Inverse of [`parse_rows`].
pub fn format_rows(rows: &[Vec<String>]) -> String {
    rows.iter()
        .map(|row| row.join(" | "))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Parse the Properties Nodes field (TreeView):
/// entries separated by `;`, leading `-` per depth
/// level, e.g. `Documents; -Report.txt; -Projects;
/// --RustyIDE; Pictures`. Depth jumps clamp to one
/// level deeper than the previous entry, so a typo
/// nests visibly instead of vanishing. Parsed nodes
/// start expanded.
pub fn parse_nodes(text: &str) -> Vec<TreeNode> {
    fn insert(nodes: &mut Vec<TreeNode>, depth: usize, label: String) {
        if depth == 0 || nodes.is_empty() {
            nodes.push(TreeNode::leaf(label));
        } else {
            let parent = nodes.last_mut().unwrap();
            insert(&mut parent.children, depth - 1, label);
        }
    }
    let mut roots: Vec<TreeNode> = Vec::new();
    let mut last_depth: Option<usize> = None;
    for entry in text.split(';') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let depth = entry.chars().take_while(|c| *c == '-').count();
        let label = entry[depth..].trim().to_string();
        if label.is_empty() {
            continue;
        }
        let depth = match last_depth {
            None => 0,
            Some(last) => depth.min(last + 1),
        };
        insert(&mut roots, depth, label);
        last_depth = Some(depth);
    }
    roots
}

/// Inverse of [`parse_nodes`]: depth-first, one `-`
/// per level. (Expanded state is not in the text
/// form; re-parsing starts every node expanded.)
pub fn format_nodes(nodes: &[TreeNode]) -> String {
    fn walk(nodes: &[TreeNode], depth: usize, out: &mut Vec<String>) {
        for node in nodes {
            out.push(format!("{}{}", "-".repeat(depth), node.label));
            walk(&node.children, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, 0, &mut out);
    out.join("; ")
}

/// Parse an authored DateBox date, strictly `YYYY-MM-DD`
/// with a real calendar day (leap years honoured).
/// `None` for anything else — empty, free text, or an
/// impossible day like 2026-02-29. Shared by Properties
/// (the warning), canvas and codegen (the calendar's
/// initial month) so the three cannot drift.
pub fn parse_iso_date(text: &str) -> Option<(i32, u32, u32)> {
    let mut parts = text.trim().split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    if day == 0 || day > days {
        return None;
    }
    // Strict shape: 4-digit year, 2-digit month/day, so
    // `2026-1-5` is flagged in Properties instead of
    // silently differing from what the calendar emits.
    let trimmed = text.trim();
    if trimmed.len() != 10 {
        return None;
    }
    Some((year, month, day))
}

/// Parse a TimeBox time strictly `HH:MM` (24-hour,
/// optional `:SS`). `None` for anything else.
pub fn parse_time(text: &str) -> Option<(u32, u32, u32)> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    if parts
        .iter()
        .any(|p| p.len() != 2 || !p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let h: u32 = parts[0].parse().ok()?;
    let m: u32 = parts[1].parse().ok()?;
    let sec: u32 = if parts.len() == 3 {
        parts[2].parse().ok()?
    } else {
        0
    };
    (h < 24 && m < 60 && sec < 60).then_some((h, m, sec))
}

/// Does `text` satisfy a MaskBox mask? `#` digit, `A`
/// letter, `*` any non-space, other mask chars literal.
/// Length must match exactly.
pub fn mask_matches(mask: &str, text: &str) -> bool {
    let mut chars = text.chars();
    for m in mask.chars() {
        let Some(c) = chars.next() else { return false };
        let ok = match m {
            '#' => c.is_ascii_digit(),
            'A' => c.is_ascii_alphabetic(),
            '*' => !c.is_whitespace(),
            literal => c == literal,
        };
        if !ok {
            return false;
        }
    }
    chars.next().is_none()
}

/// Mask placeholder skeleton: slots as `_`, literals kept.
pub fn mask_skeleton(mask: &str) -> String {
    mask.chars()
        .map(|m| if matches!(m, '#' | 'A' | '*') { '_' } else { m })
        .collect()
}

/// Format a ValueBox value per its format string:
/// decimals = digits after `.` in the format, `,`
/// groups thousands, trailing `%` appends percent.
/// Empty format = plain number.
pub fn format_value(value: f64, format: &str) -> String {
    if format.trim().is_empty() {
        return format_number(value);
    }
    let decimals = format
        .split('.')
        .nth(1)
        .map(|tail| tail.chars().take_while(|c| *c == '0' || *c == '#').count())
        .unwrap_or(0);
    let raw = format!("{:.*}", decimals, value);
    let (sign, digits) = match raw.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", raw.as_str()),
    };
    let (int, frac) = match digits.split_once('.') {
        Some((i, f)) => (i.to_string(), format!(".{f}")),
        None => (digits.to_string(), String::new()),
    };
    let grouped = if format.contains(',') {
        let mut out = String::new();
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (int.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        out
    } else {
        int
    };
    let percent = if format.trim_end().ends_with('%') {
        "%"
    } else {
        ""
    };
    format!("{sign}{grouped}{frac}{percent}")
}

/// Completion candidates for a ComboBox: items starting
/// with the typed text (case-insensitive), typed text
/// itself excluded. Empty text = all items.
pub fn combo_completions(items: &[String], text: &str) -> Vec<String> {
    let needle = text.trim().to_lowercase();
    items
        .iter()
        .filter(|item| {
            needle.is_empty()
                || (item.to_lowercase().starts_with(&needle) && item.to_lowercase() != needle)
        })
        .cloned()
        .collect()
}

/// FileChooser filter text -> portal glob patterns.
/// Accepts `*.png, *.jpg`, `png jpg`, `.png;.jpg` alike:
/// a bare extension becomes `*.ext`, a pattern containing
/// `*` passes through. Empty/invalid entries are dropped;
/// an empty result means "any file".
pub fn filter_globs(filter: &str) -> Vec<String> {
    filter
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            if entry.contains('*') {
                entry.to_string()
            } else if let Some(ext) = entry.strip_prefix('.') {
                format!("*.{ext}")
            } else {
                format!("*.{entry}")
            }
        })
        .collect()
}

// ---------------------------------------------------------------------
// Colour math (Tier 2 property editors): pure hex <-> RGB <-> HSV,
// shared by the Properties picker, canvas and codegen. Invalid input
// is `None`, never a silently-wrong colour — callers show the reason.
// ---------------------------------------------------------------------

/// Parse `#RRGGBB`, `RRGGBB` or `#RGB` into (r, g, b) 0..=255.
/// Anything else (wrong length, non-hex, empty) is `None`.
pub fn parse_hex_color(text: &str) -> Option<(u8, u8, u8)> {
    let hex = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 => {
            let v = u32::from_str_radix(hex, 16).ok()?;
            Some((
                ((v >> 16) & 0xff) as u8,
                ((v >> 8) & 0xff) as u8,
                (v & 0xff) as u8,
            ))
        }
        3 => {
            let mut it = hex.chars().map(|c| c.to_digit(16).unwrap() as u8);
            let (r, g, b) = (it.next()?, it.next()?, it.next()?);
            Some((r * 17, g * 17, b * 17))
        }
        _ => None,
    }
}

/// Canonical `#RRGGBB` (uppercase, matching the swatches).
pub fn format_hex_color(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// RGB (0..=255) -> HSV: hue 0..360 degrees, saturation and
/// value 0..=1. Grey/black/white have hue 0, saturation 0.
pub fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let hue = if delta == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / delta) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let hue = if hue < 0.0 { hue + 360.0 } else { hue };
    let saturation = if max == 0.0 { 0.0 } else { delta / max };
    (hue, saturation, max)
}

/// HSV -> RGB (0..=255). Hue wraps, saturation/value clamp,
/// so slider input can never produce an invalid colour.
pub fn hsv_to_rgb(hue: f32, saturation: f32, value: f32) -> (u8, u8, u8) {
    let hue = hue.rem_euclid(360.0);
    let saturation = saturation.clamp(0.0, 1.0);
    let value = value.clamp(0.0, 1.0);
    let c = value * saturation;
    let x = c * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let m = value - c;
    let (r, g, b) = match hue {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let to_u8 = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (to_u8(r), to_u8(g), to_u8(b))
}

// ---------------------------------------------------------------------
// Items list editor ops (Tier 2): pure vec edits behind the
// Properties rows (add / remove / move), so undo and the
// Tabs page-text parallel list stay consistent. Each returns
// whether anything changed — a refused op is visible, never
// a silent nothing.
// ---------------------------------------------------------------------

/// Append a fresh item (`Item{n}`, first free number).
pub fn items_add(items: &mut Vec<String>) -> usize {
    let mut n = items.len() + 1;
    while items.iter().any(|i| i == &format!("Item{n}")) {
        n += 1;
    }
    items.push(format!("Item{n}"));
    items.len() - 1
}

/// Remove item `index`; `false` when out of range.
pub fn items_remove(items: &mut Vec<String>, index: usize) -> bool {
    if index >= items.len() {
        return false;
    }
    items.remove(index);
    true
}

/// Move item `index` by `delta` (-1/+1); `false` at the edge.
pub fn items_move(items: &mut [String], index: usize, delta: i32) -> bool {
    let target = index as i32 + delta;
    if index >= items.len() || target < 0 || target >= items.len() as i32 {
        return false;
    }
    items.swap(index, target as usize);
    true
}

/// Path to store for a picked file (Image Browse): relative
/// to `project_root` when the file lives inside it (so the
/// form travels with the project), else the path as picked.
/// Pure string/path math — no filesystem access.
pub fn stored_path_for(picked: &std::path::Path, project_root: Option<&std::path::Path>) -> String {
    if let Some(root) = project_root {
        if let Ok(relative) = picked.strip_prefix(root) {
            if !relative.as_os_str().is_empty() {
                return relative.to_string_lossy().into_owned();
            }
        }
    }
    picked.to_string_lossy().into_owned()
}

/// Compact number for property fields: `50`, not `50.0`;
/// `0.5` stays `0.5`.
pub fn format_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// Intersect two `(x, y, w, h)` rects; `None` when the
/// overlap is empty. The container-clip primitive.
pub fn intersect_rect(
    a: (i32, i32, u32, u32),
    b: (i32, i32, u32, u32),
) -> Option<(i32, i32, u32, u32)> {
    let x0 = a.0.max(b.0);
    let y0 = a.1.max(b.1);
    let x1 = (a.0 + a.2 as i32).min(b.0 + b.2 as i32);
    let y1 = (a.1 + a.3 as i32).min(b.1 + b.3 as i32);
    if x1 <= x0 || y1 <= y0 {
        None
    } else {
        Some((x0, y0, (x1 - x0) as u32, (y1 - y0) as u32))
    }
}

/// One top-level menu on a form (Tier 2 menu editor,
/// 2026-12-15): `File`, `Edit`, … with its items in order.
/// The generated program puts these in the window header as a
/// native libcosmic menu bar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormMenu {
    pub label: String,
    #[serde(default)]
    pub items: Vec<MenuItem>,
}

impl FormMenu {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            items: Vec::new(),
        }
    }
}

/// One menu entry. `separator` entries draw a divider and
/// ignore the other fields. An entry with `children` is a
/// submenu (one nesting level: children of children are not
/// modelled — the editor offers no `+Sub` on a child, and
/// codegen flattens nothing silently: a hand-edited deeper
/// tree still generates, recursively, but the editor only
/// edits the first level). `shortcut` is the authored text
/// (`Ctrl+O`, `Ctrl+Shift+S`, `F5`); [`parse_shortcut`]
/// validates it and codegen wires the parsed form, so a
/// typo shows as a warning instead of vanishing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MenuItem {
    pub label: String,
    #[serde(default)]
    pub shortcut: String,
    #[serde(default)]
    pub separator: bool,
    #[serde(default)]
    pub checkable: bool,
    /// Initial tick for a checkable item; the generated
    /// program flips it on each click.
    #[serde(default)]
    pub checked: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub children: Vec<MenuItem>,
}

fn default_true() -> bool {
    true
}

impl MenuItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            shortcut: String::new(),
            separator: false,
            checkable: false,
            checked: false,
            enabled: true,
            children: Vec::new(),
        }
    }

    pub fn separator() -> Self {
        Self {
            separator: true,
            ..Self::new("")
        }
    }

    pub fn is_submenu(&self) -> bool {
        !self.children.is_empty()
    }

    /// The parsed shortcut, `None` when blank or invalid
    /// (invalid is reported by [`Form::menu_warnings`]).
    pub fn parsed_shortcut(&self) -> Option<Shortcut> {
        parse_shortcut(&self.shortcut).ok().flatten()
    }
}

/// A parsed keyboard shortcut: modifiers plus one key.
/// `key` is canonical — a single character upper-cased for
/// letters (`O`, `=`, `1`) or a named key (`F5`, `Delete`,
/// `ArrowUp`) — so `Ctrl+o` and `Ctrl+O` compare equal and
/// duplicate detection cannot be dodged by case.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_key: bool,
    pub key: String,
}

impl Shortcut {
    /// Canonical display: `Ctrl+Shift+O`, `Alt+F4`, `F5`.
    pub fn format(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.super_key {
            parts.push("Super");
        }
        parts.push(&self.key);
        parts.join("+")
    }

    pub fn has_modifier(&self) -> bool {
        self.ctrl || self.alt || self.shift || self.super_key
    }

    /// Whether `key` is a named (non-character) key, for
    /// codegen's `keyboard::Key::Named(...)` emission.
    pub fn is_named_key(&self) -> bool {
        self.key.chars().count() > 1
    }
}

/// Named keys a shortcut may use (canonical spelling).
const NAMED_KEYS: &[&str] = &[
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "F13",
    "F14",
    "F15",
    "F16",
    "F17",
    "F18",
    "F19",
    "F20",
    "F21",
    "F22",
    "F23",
    "F24",
    "Escape",
    "Enter",
    "Tab",
    "Space",
    "Backspace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
];

/// Parse authored shortcut text. Blank is `Ok(None)` (no
/// shortcut); anything else must be `Modifier+…+Key` with
/// modifiers Ctrl/Alt/Shift/Super (aliases Control, Option,
/// Cmd/Meta/Win accepted) and one key: a single character
/// or a named key (`F5`, `Delete`, `Up` for ArrowUp, …).
/// Errors are plain words for the editor's warning list.
pub fn parse_shortcut(text: &str) -> Result<Option<Shortcut>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let mut shortcut = Shortcut {
        ctrl: false,
        alt: false,
        shift: false,
        super_key: false,
        key: String::new(),
    };
    let parts: Vec<&str> = text.split('+').map(str::trim).collect();
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            return Err(format!("shortcut '{text}' has an empty part"));
        }
        let lower = part.to_ascii_lowercase();
        let modifier = match lower.as_str() {
            "ctrl" | "control" => Some(&mut shortcut.ctrl),
            "alt" | "option" => Some(&mut shortcut.alt),
            "shift" => Some(&mut shortcut.shift),
            "super" | "meta" | "cmd" | "command" | "win" | "logo" => Some(&mut shortcut.super_key),
            _ => None,
        };
        if let Some(flag) = modifier {
            if i + 1 == parts.len() {
                return Err(format!("shortcut '{text}' ends with a modifier, no key"));
            }
            if *flag {
                return Err(format!("shortcut '{text}' repeats '{part}'"));
            }
            *flag = true;
            continue;
        }
        if i + 1 != parts.len() {
            return Err(format!(
                "shortcut '{text}': '{part}' is not a modifier (Ctrl/Alt/Shift/Super)"
            ));
        }
        // The key itself.
        let alias = match lower.as_str() {
            "esc" => Some("Escape"),
            "return" => Some("Enter"),
            "del" => Some("Delete"),
            "ins" => Some("Insert"),
            "up" => Some("ArrowUp"),
            "down" => Some("ArrowDown"),
            "left" => Some("ArrowLeft"),
            "right" => Some("ArrowRight"),
            "pgup" => Some("PageUp"),
            "pgdn" | "pgdown" => Some("PageDown"),
            _ => None,
        };
        if let Some(named) = alias {
            shortcut.key = named.to_string();
        } else if let Some(named) = NAMED_KEYS
            .iter()
            .find(|named| named.eq_ignore_ascii_case(part))
        {
            shortcut.key = named.to_string();
        } else if part.chars().count() == 1 {
            let ch = part.chars().next().unwrap();
            shortcut.key = ch.to_ascii_uppercase().to_string();
        } else {
            return Err(format!(
                "shortcut '{text}': unknown key '{part}' (one character, or F5/Delete/Enter/…)"
            ));
        }
    }
    if shortcut.key.is_empty() {
        return Err(format!("shortcut '{text}' has no key"));
    }
    Ok(Some(shortcut))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Form {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Window title shown in the designer title strip and
    /// generated program header. Empty = fall back to `name`.
    #[serde(default)]
    pub title: String,
    /// Form background `#RRGGBB`. Empty = theme canvas colour.
    #[serde(default)]
    pub bg: String,
    pub controls: Vec<Control>,
    /// Top-level menus (Tier 2 menu editor). `serde(default)`
    /// so `.form.json` files written before menus existed
    /// load with none.
    #[serde(default)]
    pub menus: Vec<FormMenu>,
    /// Form-wide font defaults (Tier 2 font editor): a
    /// control field left at its default inherits these.
    /// Same serde rules as the control fields.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub font_family: String,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub font_size: u32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub font_bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub font_italic: bool,
    /// Next control number, so names stay unique even after deletes.
    #[serde(default)]
    pub next_id: u32,
}

impl Form {
    pub fn new(name: impl Into<String>, width: u32, height: u32) -> Self {
        Self {
            name: name.into(),
            width,
            height,
            title: String::new(),
            bg: String::new(),
            controls: Vec::new(),
            menus: Vec::new(),
            font_family: String::new(),
            font_size: 0,
            font_bold: false,
            font_italic: false,
            next_id: 1,
        }
    }

    /// Effective font for `control` (control > form > theme).
    pub fn effective_font(&self, control: &Control) -> EffectiveFont {
        EffectiveFont {
            family: if control.font_family.trim().is_empty() {
                self.font_family.clone()
            } else {
                control.font_family.clone()
            },
            size: if control.font_size == 0 {
                self.font_size
            } else {
                control.font_size
            },
            bold: control.font_bold || self.font_bold,
            italic: control.font_italic || self.font_italic,
        }
    }

    /// Add a control of `kind` at (x, y). The name is auto-generated
    /// (`Button1`, `Button2`, ...) and guaranteed unique.
    pub fn add_control(&mut self, kind: ControlKind, x: i32, y: i32) -> &Control {
        let n = self.next_id;
        self.next_id += 1;
        let name = format!("{}{}", kind.label(), self.next_number(kind));
        let id = format!("c{n}");
        let mut control = Control::new(id, kind, name, x, y);
        // Clamp the WHOLE control inside the form, not just its
        // top-left corner: the old clamp (x <= width-8) let a wide
        // control placed near the edge stick out past the form, and
        // the canvas then painted it over the neighbouring panels
        // (2026-12-08 resize bug: a Slider placed at x=600 painted
        // 140px past the 640px form as a giant bar).
        let max_x = self.width.saturating_sub(control.w) as i32;
        let max_y = self.height.saturating_sub(control.h) as i32;
        control.x = control.x.clamp(0, max_x.max(0));
        control.y = control.y.clamp(0, max_y.max(0));
        self.controls.push(control);
        self.controls.last().unwrap()
    }

    fn next_number(&self, kind: ControlKind) -> u32 {
        let prefix = kind.label();
        let mut max = 0;
        for c in &self.controls {
            if c.kind == kind {
                if let Some(n) = c
                    .name
                    .strip_prefix(prefix)
                    .and_then(|s| s.parse::<u32>().ok())
                {
                    max = max.max(n);
                }
            }
        }
        max + 1
    }

    pub fn control(&self, id: &str) -> Option<&Control> {
        self.controls.iter().find(|c| c.id == id)
    }

    pub fn control_mut(&mut self, id: &str) -> Option<&mut Control> {
        self.controls.iter_mut().find(|c| c.id == id)
    }

    /// Remove a control AND its whole subtree (Tier 2
    /// containers, Gambas-like: deleting a Panel deletes
    /// the controls embedded in it, one undo entry in the
    /// app). Returns the removed ids, root first; empty
    /// when `id` does not exist.
    pub fn remove_subtree(&mut self, id: &str) -> Vec<String> {
        if self.control(id).is_none() {
            return Vec::new();
        }
        let mut removed = vec![id.to_string()];
        removed.extend(self.descendants(id));
        self.controls.retain(|c| !removed.contains(&c.id));
        removed
    }

    pub fn remove_control(&mut self, id: &str) -> bool {
        !self.remove_subtree(id).is_empty()
    }

    /// Move a control, clamped so it stays on the form.
    /// Embedded children move with it by the same delta
    /// (Tier 2 containers) — except a locked child's whole
    /// subtree, which stays put: lock means "do not move",
    /// and a grandchild stays with its locked parent.
    pub fn move_control(&mut self, id: &str, x: i32, y: i32) -> bool {
        let (width, height) = (self.width, self.height);
        let Some(c) = self.control_mut(id) else {
            return false;
        };
        let (w, h) = (c.w, c.h);
        let nx = x.clamp(0, width.saturating_sub(w.min(width)) as i32);
        let ny = y.clamp(0, height.saturating_sub(h.min(height)) as i32);
        let (dx, dy) = (nx - c.x, ny - c.y);
        c.x = nx;
        c.y = ny;
        if dx != 0 || dy != 0 {
            self.shift_descendants(id, dx, dy);
        }
        true
    }

    /// Shift every unlocked descendant of `id` by a delta,
    /// not descending into a locked child (its subtree
    /// stays with it). The parent-drag / align cascade.
    pub fn shift_descendants(&mut self, id: &str, dx: i32, dy: i32) {
        let children: Vec<String> = self
            .children_of(id)
            .iter()
            .filter(|c| !c.locked)
            .map(|c| c.id.clone())
            .collect();
        for child in children {
            if let Some(c) = self.control_mut(&child) {
                c.x += dx;
                c.y += dy;
            }
            self.shift_descendants(&child, dx, dy);
        }
    }

    /// Set a control's rect from a resize drag, clamped so
    /// the whole control stays on the form and never reaches
    /// zero size — the same bounds rule as `move_control`.
    /// The drag math itself (handles, snap, minimum size)
    /// lives in `layout::resize_rect`.
    pub fn resize_control(&mut self, id: &str, x: i32, y: i32, w: u32, h: u32) -> bool {
        let (width, height) = (self.width, self.height);
        if let Some(c) = self.control_mut(id) {
            c.w = w.max(1).min(width.max(1));
            c.h = h.max(1).min(height.max(1));
            c.x = x.clamp(0, width.saturating_sub(c.w) as i32);
            c.y = y.clamp(0, height.saturating_sub(c.h) as i32);
            true
        } else {
            false
        }
    }

    /// Title to display: authored title, else the form name.
    pub fn display_title(&self) -> &str {
        if self.title.trim().is_empty() {
            &self.name
        } else {
            &self.title
        }
    }

    /// A name based on `base` that no control uses yet:
    /// `Button1` -> `Button2`, `Save` -> `Save2`, then 3, 4…
    /// (duplicate/paste naming, Tier 1). The trailing number
    /// of `base` is incremented when present so copies of
    /// `Button1` do not become `Button12`.
    pub fn unique_name_like(&self, base: &str) -> String {
        let stem_end = base.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        let stem = if stem_end == 0 {
            base
        } else {
            &base[..stem_end]
        };
        let mut n: u32 = base[stem_end..].parse().unwrap_or(1);
        loop {
            n += 1;
            let candidate = format!("{stem}{n}");
            if !self.controls.iter().any(|c| c.name == candidate) {
                return candidate;
            }
        }
    }

    /// Duplicate a control (Ctrl+D): copy offset by
    /// (+16, +16) clamped inside the form, fresh id and
    /// unique name, unlocked (a copy you cannot move would
    /// be a trap). A container duplicates its whole
    /// subtree (Tier 2): children get fresh ids/names and
    /// point at the copied container, keeping their
    /// relative positions; duplicating a child keeps the
    /// copy in the same parent. Handler stubs are NOT
    /// duplicated — the copy's name differs, so its handler
    /// is its own `<copy>_click`, created on
    /// double-click/Events. Returns the new root's id.
    pub fn duplicate_control(&mut self, id: &str) -> Option<String> {
        let root = self.control(id)?.clone();
        let subtree = self.subtree_ids(id);
        let sources: Vec<Control> = self
            .controls
            .iter()
            .filter(|c| subtree.contains(&c.id))
            .cloned()
            .collect();
        let parent = root.parent.clone();
        self.insert_copies(&sources, &[(id.to_string(), parent)])
            .into_iter()
            .next()
    }

    /// Duplicate several controls at once: a selected
    /// container already copies its children, so selected
    /// descendants of another selected control are not
    /// copied twice. Returns the new roots' ids.
    pub fn duplicate_controls(&mut self, ids: &[String]) -> Vec<String> {
        let roots: Vec<String> = ids
            .iter()
            .filter(|id| {
                !ids.iter()
                    .any(|other| other != *id && self.is_descendant_of(id, other))
            })
            .cloned()
            .collect();
        roots
            .iter()
            .filter_map(|id| self.duplicate_control(id))
            .collect()
    }

    /// Paste copies of `sources` (internal clipboard),
    /// offset by (+16, +16) from their copied positions,
    /// fresh ids/names, unlocked. Parent links inside the
    /// copied set are remapped to the copies (pasting a
    /// Panel pastes its children into the new Panel); a
    /// copied root whose parent was not copied lands on
    /// the form. Returns the new roots' ids in source
    /// order.
    pub fn paste_controls(&mut self, sources: &[Control]) -> Vec<String> {
        let source_ids: Vec<&str> = sources.iter().map(|c| c.id.as_str()).collect();
        let roots: Vec<(String, Option<String>)> = sources
            .iter()
            .filter(|c| {
                c.parent
                    .as_deref()
                    .is_none_or(|parent| !source_ids.contains(&parent))
            })
            .map(|c| (c.id.clone(), None))
            .collect();
        self.insert_copies(sources, &roots)
    }

    /// Shared duplicate/paste: insert copies of `sources`
    /// (z-order preserved) shifted by one rigid delta —
    /// (+16, +16) clamped so the whole copied bounding
    /// box stays on the form, so a container and its
    /// children keep their relative layout at the edge
    /// instead of piling up. `roots` names the source ids
    /// that are copy roots and the parent each root copy
    /// gets; non-root parent links remap through the
    /// old-id -> new-id map. Returns new root ids.
    fn insert_copies(
        &mut self,
        sources: &[Control],
        roots: &[(String, Option<String>)],
    ) -> Vec<String> {
        if sources.is_empty() {
            return Vec::new();
        }
        let left = sources.iter().map(|c| c.x).min().unwrap_or(0);
        let top = sources.iter().map(|c| c.y).min().unwrap_or(0);
        let right = sources.iter().map(|c| c.x + c.w as i32).max().unwrap_or(0);
        let bottom = sources.iter().map(|c| c.y + c.h as i32).max().unwrap_or(0);
        let clamp_delta = |want: i32, lo: i32, hi: i32| {
            if lo <= hi {
                want.clamp(lo, hi)
            } else {
                lo
            }
        };
        let dx = clamp_delta(16, -left, self.width as i32 - right);
        let dy = clamp_delta(16, -top, self.height as i32 - bottom);
        let mut id_map: Vec<(String, String)> = Vec::new();
        for source in sources {
            let mut copy = source.clone();
            copy.name = self.unique_name_like(&source.name);
            copy.id = format!("c{}", self.next_id);
            self.next_id += 1;
            copy.locked = false;
            // A copy appends to the tab order instead of
            // duplicating the source's position.
            copy.tab_index = None;
            copy.x += dx;
            copy.y += dy;
            id_map.push((source.id.clone(), copy.id.clone()));
            self.controls.push(copy);
        }
        // Second pass: parent links (a child may precede
        // its parent in z-order, so ids must all exist).
        for source in sources {
            let new_id = id_map
                .iter()
                .find(|(old, _)| *old == source.id)
                .map(|(_, new)| new.clone())
                .unwrap_or_default();
            let parent = match roots.iter().find(|(root, _)| *root == source.id) {
                Some((_, parent)) => parent.clone(),
                None => source.parent.as_ref().and_then(|parent| {
                    id_map
                        .iter()
                        .find(|(old, _)| old == parent)
                        .map(|(_, new)| new.clone())
                }),
            };
            if let Some(copy) = self.control_mut(&new_id) {
                copy.parent = parent;
                if copy.parent.is_none() {
                    copy.tab_page = 0;
                }
            }
        }
        roots
            .iter()
            .filter_map(|(root, _)| {
                id_map
                    .iter()
                    .find(|(old, _)| old == root)
                    .map(|(_, new)| new.clone())
            })
            .collect()
    }

    /// Z-order operations (Tier 1). Controls paint in Vec
    /// order, so later = on top. A container moves as a
    /// block with its subtree (Tier 2), preserving the
    /// subtree's internal order — bringing a Panel to the
    /// front must not paint it over its own children.
    /// Each returns whether the order actually changed.
    fn move_subtree_block(&mut self, id: &str, to_front: bool) -> bool {
        let subtree = self.subtree_ids(id);
        if subtree.is_empty() {
            return false;
        }
        let block: Vec<Control> = self
            .controls
            .iter()
            .filter(|c| subtree.contains(&c.id))
            .cloned()
            .collect();
        let rest: Vec<Control> = self
            .controls
            .iter()
            .filter(|c| !subtree.contains(&c.id))
            .cloned()
            .collect();
        let new_order: Vec<Control> = if to_front {
            rest.into_iter().chain(block).collect()
        } else {
            block.into_iter().chain(rest).collect()
        };
        if new_order == self.controls {
            return false;
        }
        self.controls = new_order;
        true
    }

    pub fn bring_to_front(&mut self, id: &str) -> bool {
        self.move_subtree_block(id, true)
    }

    pub fn send_to_back(&mut self, id: &str) -> bool {
        self.move_subtree_block(id, false)
    }

    /// Swap the subtree block with the neighbouring
    /// control outside it (`forward` = towards the front).
    fn swap_subtree_block(&mut self, id: &str, forward: bool) -> bool {
        let subtree = self.subtree_ids(id);
        let positions: Vec<usize> = self
            .controls
            .iter()
            .enumerate()
            .filter(|(_, c)| subtree.contains(&c.id))
            .map(|(i, _)| i)
            .collect();
        let (Some(&first), Some(&last)) = (positions.first(), positions.last()) else {
            return false;
        };
        // The neighbour to swap with: the first control
        // outside the subtree past the block's edge.
        let neighbour = if forward {
            (last + 1..self.controls.len()).find(|&i| !subtree.contains(&self.controls[i].id))
        } else {
            (0..first)
                .rev()
                .find(|&i| !subtree.contains(&self.controls[i].id))
        };
        let Some(neighbour) = neighbour else {
            return false;
        };
        let block: Vec<Control> = self
            .controls
            .iter()
            .filter(|c| subtree.contains(&c.id))
            .cloned()
            .collect();
        let mut rest: Vec<Control> = self
            .controls
            .iter()
            .filter(|c| !subtree.contains(&c.id))
            .cloned()
            .collect();
        let neighbour_id = self.controls[neighbour].id.clone();
        let rest_pos = rest
            .iter()
            .position(|c| c.id == neighbour_id)
            .expect("neighbour is outside the subtree");
        let insert_at = if forward { rest_pos + 1 } else { rest_pos };
        for (offset, control) in block.into_iter().enumerate() {
            rest.insert(insert_at + offset, control);
        }
        if rest == self.controls {
            return false;
        }
        self.controls = rest;
        true
    }

    pub fn bring_forward(&mut self, id: &str) -> bool {
        self.swap_subtree_block(id, true)
    }

    pub fn send_backward(&mut self, id: &str) -> bool {
        self.swap_subtree_block(id, false)
    }

    /// Rename a control; fails when the name is taken or empty.
    pub fn rename_control(&mut self, id: &str, new_name: &str) -> Result<(), String> {
        let new_name = new_name.trim();
        if new_name.is_empty() {
            return Err("name must not be empty".to_string());
        }
        if self
            .controls
            .iter()
            .any(|c| c.id != id && c.name == new_name)
        {
            return Err(format!("a control named '{new_name}' already exists"));
        }
        match self.control_mut(id) {
            Some(c) => {
                c.name = new_name.to_string();
                Ok(())
            }
            None => Err(format!("no control '{id}'")),
        }
    }

    // ---- Containers (Tier 2 real flat containers) -------
    // Parent link + absolute form coordinates (see
    // `Control::parent`). Every walk here is cycle-safe:
    // a hand-edited `.form.json` with a parent cycle must
    // degrade to a validation error, never hang the IDE.

    /// Direct children of `id`, in z-order.
    pub fn children_of(&self, id: &str) -> Vec<&Control> {
        self.controls
            .iter()
            .filter(|c| c.parent.as_deref() == Some(id))
            .collect()
    }

    /// Every descendant of `id` (children, grandchildren,
    /// …), depth-first in z-order. Cycle-safe.
    pub fn descendants(&self, id: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack: Vec<String> = self
            .children_of(id)
            .iter()
            .rev()
            .map(|c| c.id.clone())
            .collect();
        while let Some(child) = stack.pop() {
            if child == id || out.contains(&child) {
                continue;
            }
            out.push(child.clone());
            for grandchild in self.children_of(&child).iter().rev() {
                stack.push(grandchild.id.clone());
            }
        }
        out
    }

    /// `id` plus its descendants; empty when `id` is gone.
    pub fn subtree_ids(&self, id: &str) -> Vec<String> {
        if self.control(id).is_none() {
            return Vec::new();
        }
        let mut ids = vec![id.to_string()];
        ids.extend(self.descendants(id));
        ids
    }

    /// Ancestor chain of `id`, nearest parent first.
    /// Stops at a missing parent or a cycle.
    pub fn ancestors(&self, id: &str) -> Vec<&Control> {
        let mut out: Vec<&Control> = Vec::new();
        let mut current = self.control(id).and_then(|c| c.parent.clone());
        while let Some(parent_id) = current {
            if parent_id == id || out.iter().any(|c| c.id == parent_id) {
                break;
            }
            match self.control(&parent_id) {
                Some(parent) => {
                    current = parent.parent.clone();
                    out.push(parent);
                }
                None => break,
            }
        }
        out
    }

    /// Nesting depth: 0 on the form, 1 in a container, …
    pub fn depth(&self, id: &str) -> usize {
        self.ancestors(id).len()
    }

    /// Whether `id` is inside `ancestor`'s subtree
    /// (strictly below it, not the ancestor itself).
    pub fn is_descendant_of(&self, id: &str, ancestor: &str) -> bool {
        id != ancestor && self.ancestors(id).iter().any(|c| c.id == ancestor)
    }

    /// Whether the control actually shows on the canvas:
    /// itself and every ancestor visible, and at each
    /// Tabs ancestor the control sits on the selected
    /// page. A hidden Panel hides its children; a Tabs
    /// child shows only on its page.
    pub fn is_effectively_visible(&self, id: &str) -> bool {
        let Some(control) = self.control(id) else {
            return false;
        };
        if !control.visible {
            return false;
        }
        // Walk up keeping the child-on-the-path, so each
        // Tabs ancestor checks that child's page.
        let mut child = control;
        let mut seen = vec![id.to_string()];
        while let Some(parent_id) = &child.parent {
            if seen.contains(parent_id) {
                return false;
            }
            seen.push(parent_id.clone());
            let Some(parent) = self.control(parent_id) else {
                return true; // orphan: shows as a root
            };
            if !parent.visible {
                return false;
            }
            if parent.kind == ControlKind::Tabs
                && child.tab_page != parent.selected_index().unwrap_or(0)
            {
                return false;
            }
            child = parent;
        }
        true
    }

    /// Whether the control and every ancestor are
    /// `visible`, ignoring Tabs pages — codegen's rule:
    /// children of every tab page are generated (shown
    /// conditionally), but a hidden container's whole
    /// subtree is omitted, handlers included.
    pub fn is_visible_in_tree(&self, id: &str) -> bool {
        match self.control(id) {
            Some(control) => control.visible && self.ancestors(id).iter().all(|a| a.visible),
            None => false,
        }
    }

    /// The part of a control that can paint / be hit: its
    /// rect intersected with every ancestor's rect and
    /// the form. `None` when effectively hidden or fully
    /// clipped away by its container.
    pub fn visible_rect(&self, id: &str) -> Option<(i32, i32, u32, u32)> {
        if !self.is_effectively_visible(id) {
            return None;
        }
        let control = self.control(id)?;
        let mut rect = (control.x, control.y, control.w, control.h);
        for ancestor in self.ancestors(id) {
            rect = intersect_rect(rect, (ancestor.x, ancestor.y, ancestor.w, ancestor.h))?;
        }
        intersect_rect(rect, (0, 0, self.width, self.height))
    }

    /// Position relative to the parent container (or the
    /// form origin when unembedded) — the offset codegen
    /// pads by inside the generated container widget.
    pub fn relative_position(&self, id: &str) -> (i32, i32) {
        match self.control(id) {
            Some(control) => match control
                .parent
                .as_deref()
                .and_then(|parent| self.control(parent))
            {
                Some(parent) => (control.x - parent.x, control.y - parent.y),
                None => (control.x, control.y),
            },
            None => (0, 0),
        }
    }

    /// Why `child` cannot embed into `parent`, or `Ok`
    /// when it can. Plain words: the app shows the reason
    /// verbatim, so a refused embed is never silent.
    pub fn can_embed(&self, child: &str, parent: &str) -> Result<(), String> {
        let Some(child_control) = self.control(child) else {
            return Err(format!("no control '{child}' to embed"));
        };
        let Some(parent_control) = self.control(parent) else {
            return Err(format!("no container '{parent}' to embed into"));
        };
        if child == parent {
            return Err(format!(
                "{} cannot be embedded into itself",
                child_control.name
            ));
        }
        if !parent_control.kind.is_container() {
            return Err(format!(
                "{} is a {} — only Panel, Frame, Tabs, HBox, VBox and Splitter can hold controls",
                parent_control.name,
                parent_control.kind.label()
            ));
        }
        if child_control.kind.is_non_visual() {
            return Err(format!(
                "{} is a Timer — non-visual controls live on the form and cannot be embedded",
                child_control.name
            ));
        }
        if self.is_descendant_of(parent, child) {
            return Err(format!(
                "{} is inside {} — a container cannot be embedded into its own child",
                parent_control.name, child_control.name
            ));
        }
        if child_control.locked {
            return Err(format!(
                "{} is locked — unlock it (Ctrl+L) before embedding",
                child_control.name
            ));
        }
        if parent_control.locked {
            return Err(format!(
                "{} is locked — unlock it (Ctrl+L) before embedding into it",
                parent_control.name
            ));
        }
        if let Some(current) = child_control
            .parent
            .as_deref()
            .and_then(|id| self.control(id))
        {
            if current.id != parent && current.locked {
                return Err(format!(
                    "{} is locked inside {} — unlock {} before moving it out",
                    child_control.name, current.name, current.name
                ));
            }
        }
        Ok(())
    }

    /// Embed `child` into `parent` (on tab `page` when
    /// the parent is Tabs; page is clamped into range).
    /// The child's subtree moves to the front of z-order
    /// so it paints above its new parent. `Ok(false)`
    /// when it was already there.
    pub fn embed(&mut self, child: &str, parent: &str, page: usize) -> Result<bool, String> {
        self.can_embed(child, parent)?;
        let page = match self.control(parent) {
            Some(p) if p.kind == ControlKind::Tabs && !p.items.is_empty() => {
                page.min(p.items.len() - 1)
            }
            // Splitter panes ride tab_page: 0 first, 1 second.
            Some(p) if p.kind == ControlKind::Splitter => page.min(1),
            _ => 0,
        };
        let already = self
            .control(child)
            .is_some_and(|c| c.parent.as_deref() == Some(parent) && c.tab_page == page);
        if already {
            return Ok(false);
        }
        if let Some(c) = self.control_mut(child) {
            c.parent = Some(parent.to_string());
            c.tab_page = page;
        }
        self.bring_to_front(child);
        Ok(true)
    }

    /// Un-embed `child` back onto the form (position
    /// unchanged — coordinates are absolute). `Ok(false)`
    /// when it was not embedded.
    pub fn unembed(&mut self, child: &str) -> Result<bool, String> {
        let Some(control) = self.control(child) else {
            return Err(format!("no control '{child}' to un-embed"));
        };
        if control.parent.is_none() {
            return Ok(false);
        }
        if control.locked {
            return Err(format!(
                "{} is locked — unlock it (Ctrl+L) before un-embedding",
                control.name
            ));
        }
        if let Some(parent) = control.parent.as_deref().and_then(|id| self.control(id)) {
            if parent.locked {
                return Err(format!(
                    "{} is locked inside {} — unlock {} before moving it out",
                    control.name, parent.name, parent.name
                ));
            }
        }
        if let Some(c) = self.control_mut(child) {
            c.parent = None;
            c.tab_page = 0;
        }
        Ok(true)
    }

    /// Move a Tabs child to another page of its parent.
    pub fn set_tab_page(&mut self, child: &str, page: usize) -> Result<bool, String> {
        let Some(control) = self.control(child) else {
            return Err(format!("no control '{child}'"));
        };
        let Some(parent) = control
            .parent
            .as_deref()
            .and_then(|id| self.control(id))
            .filter(|p| p.kind == ControlKind::Tabs)
        else {
            return Err(format!(
                "{} is not inside a Tabs control, so it has no page",
                control.name
            ));
        };
        if page >= parent.items.len().max(1) {
            return Err(format!(
                "{} has {} {}, so there is no page {}",
                parent.name,
                parent.items.len(),
                if parent.items.len() == 1 {
                    "page"
                } else {
                    "pages"
                },
                page + 1
            ));
        }
        if control.tab_page == page {
            return Ok(false);
        }
        if let Some(c) = self.control_mut(child) {
            c.tab_page = page;
        }
        Ok(true)
    }

    /// Clamp embedded children's tab pages into range
    /// after a Tabs page list shrinks: a child on a
    /// removed page lands on the last remaining page
    /// instead of pointing past the end.
    pub fn clamp_tab_children(&mut self, tabs_id: &str) {
        let pages = self
            .control(tabs_id)
            .filter(|p| p.kind == ControlKind::Tabs)
            .map(|p| p.items.len())
            .unwrap_or(0);
        let last = pages.saturating_sub(1);
        for child in self.controls.iter_mut() {
            if child.parent.as_deref() == Some(tabs_id) && child.tab_page > last {
                child.tab_page = last;
            }
        }
    }

    /// Innermost effectively-visible container under a
    /// form point (deepest nesting wins, then topmost
    /// z-order), ignoring `exclude` itself — the drop
    /// target / toolbox-placement parent. A descendant of
    /// `exclude` still counts as found here; callers that
    /// embed use [`Form::drop_outcome_at`], which refuses
    /// the cycle visibly.
    pub fn container_at_point(&self, fx: f32, fy: f32, exclude: Option<&str>) -> Option<&Control> {
        self.controls
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.kind.is_container()
                    && Some(c.id.as_str()) != exclude
                    && fx >= c.x as f32
                    && fx < c.x as f32 + c.w as f32
                    && fy >= c.y as f32
                    && fy < c.y as f32 + c.h as f32
                    && self.is_effectively_visible(&c.id)
                    && self.visible_rect(&c.id).is_some_and(|(x, y, w, h)| {
                        fx >= x as f32
                            && fx < x as f32 + w as f32
                            && fy >= y as f32
                            && fy < y as f32 + h as f32
                    })
            })
            .max_by_key(|(index, c)| (self.depth(&c.id), *index))
            .map(|(_, c)| c)
    }

    /// What releasing a drag of `child` at form point
    /// (`fx`, `fy`) would do to its parent link. The
    /// cursor point decides (not the control's centre):
    /// drop onto a container embeds, drop outside every
    /// container un-embeds, drop onto an own descendant
    /// or into/out of a locked container is refused with
    /// the reason. The canvas paints this during the drag.
    pub fn drop_outcome_at(&self, child: &str, fx: f32, fy: f32) -> DropOutcome {
        let Some(control) = self.control(child) else {
            return DropOutcome::Keep;
        };
        match self.container_at_point(fx, fy, Some(child)) {
            Some(target) => {
                if self.is_descendant_of(&target.id, child) {
                    return DropOutcome::Refused(format!(
                        "{} is inside {} — a container cannot be embedded into its own child",
                        target.name, control.name
                    ));
                }
                let page = if target.kind == ControlKind::Tabs {
                    target.selected_index().unwrap_or(0)
                } else if target.kind == ControlKind::Splitter {
                    // Pane by drop point vs the divider.
                    let ratio = target.ratio.clamp(0.05, 0.95) as f32;
                    if target.split_vertical {
                        usize::from(fy >= target.y as f32 + target.h as f32 * ratio)
                    } else {
                        usize::from(fx >= target.x as f32 + target.w as f32 * ratio)
                    }
                } else {
                    0
                };
                if control.parent.as_deref() == Some(target.id.as_str()) && control.tab_page == page
                {
                    return DropOutcome::Keep;
                }
                match self.can_embed(child, &target.id) {
                    Ok(()) => DropOutcome::Embed {
                        parent: target.id.clone(),
                        page,
                    },
                    Err(reason) => DropOutcome::Refused(reason),
                }
            }
            None => {
                if control.parent.is_none() {
                    DropOutcome::Keep
                } else if control.locked {
                    DropOutcome::Refused(format!(
                        "{} is locked — unlock it (Ctrl+L) before un-embedding",
                        control.name
                    ))
                } else if let Some(parent) = control
                    .parent
                    .as_deref()
                    .and_then(|id| self.control(id))
                    .filter(|p| p.locked)
                {
                    DropOutcome::Refused(format!(
                        "{} is locked inside {} — unlock {} before moving it out",
                        control.name, parent.name, parent.name
                    ))
                } else {
                    DropOutcome::Unembed
                }
            }
        }
    }

    /// Apply a [`DropOutcome`] for `child`. Returns a
    /// plain-words log line; `Keep` returns `None`.
    pub fn apply_drop_outcome(&mut self, child: &str, outcome: &DropOutcome) -> Option<String> {
        let name = self.control(child)?.name.clone();
        match outcome {
            DropOutcome::Keep => None,
            DropOutcome::Refused(reason) => Some(format!("Not embedded: {reason}.")),
            DropOutcome::Unembed => match self.unembed(child) {
                Ok(true) => Some(format!("Un-embedded {name} onto the form.")),
                Ok(false) => None,
                Err(reason) => Some(format!("Not un-embedded: {reason}.")),
            },
            DropOutcome::Embed { parent, page } => {
                let parent_name = self
                    .control(parent)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| parent.clone());
                let page_note = self
                    .control(parent)
                    .filter(|p| p.kind == ControlKind::Tabs)
                    .and_then(|p| p.items.get(*page))
                    .map(|title| format!(" (page '{title}')"))
                    .unwrap_or_default();
                match self.embed(child, parent, *page) {
                    Ok(true) => Some(format!(
                        "Embedded {name} in {parent_name}{page_note} — it now moves with {parent_name}."
                    )),
                    Ok(false) => None,
                    Err(reason) => Some(format!("Not embedded: {reason}.")),
                }
            }
        }
    }

    /// Hierarchy-list order: roots in z-order, each
    /// followed depth-first by its children (z-order),
    /// with nesting depth for indentation. Orphans and
    /// cycle members are appended as roots so no control
    /// ever vanishes from the list.
    pub fn hierarchy_order(&self) -> Vec<(String, usize)> {
        let mut out: Vec<(String, usize)> = Vec::new();
        let roots: Vec<String> = self
            .controls
            .iter()
            .filter(|c| {
                c.parent
                    .as_deref()
                    .is_none_or(|parent| self.control(parent).is_none())
            })
            .map(|c| c.id.clone())
            .collect();
        for root in &roots {
            self.push_hierarchy(root, 0, &mut out);
        }
        for control in &self.controls {
            if !out.iter().any(|(id, _)| *id == control.id) {
                self.push_hierarchy(&control.id.clone(), 0, &mut out);
            }
        }
        out
    }

    fn push_hierarchy(&self, id: &str, depth: usize, out: &mut Vec<(String, usize)>) {
        if out.iter().any(|(seen, _)| seen == id) {
            return;
        }
        out.push((id.to_string(), depth));
        for child in self.children_of(id) {
            let child_id = child.id.clone();
            self.push_hierarchy(&child_id, depth + 1, out);
        }
    }

    // ---- Tab order (Tier 2 Stage 6) ----------------------
    // Pure order ops over the focusable controls. Default
    // (no `tab_index` anywhere) is creation order — the
    // `controls` Vec order a control was added in, which
    // z-order moves can later change; the editor's first
    // move materialises explicit indices so the order then
    // survives z-order changes.

    /// Focusable control ids in tab order: explicitly
    /// ordered controls by `tab_index` first, then unordered
    /// ones in creation (Vec) order. Non-focusable kinds
    /// never appear, whatever a hand-edited file says.
    pub fn tab_order(&self) -> Vec<String> {
        let mut focusable: Vec<(usize, &Control)> = self
            .controls
            .iter()
            .enumerate()
            .filter(|(_, c)| c.kind.is_focusable())
            .collect();
        focusable.sort_by_key(|(creation, c)| (c.tab_index.unwrap_or(u32::MAX), *creation));
        focusable.into_iter().map(|(_, c)| c.id.clone()).collect()
    }

    /// 1-based tab position of a control, for the canvas
    /// number badges and the editor rows. `None` for
    /// non-focusable / unknown controls.
    pub fn tab_position(&self, id: &str) -> Option<usize> {
        self.tab_order()
            .iter()
            .position(|seen| seen == id)
            .map(|pos| pos + 1)
    }

    /// Move a control one step in the tab order
    /// (`delta` −1 = earlier, +1 = later), materialising
    /// explicit `tab_index` values for every focusable
    /// control. Returns `false` when nothing moved (already
    /// at that end, non-focusable, or unknown id) so the UI
    /// can log the reason instead of a silent nothing.
    pub fn move_tab_order(&mut self, id: &str, delta: i32) -> bool {
        let mut order = self.tab_order();
        let Some(pos) = order.iter().position(|seen| seen == id) else {
            return false;
        };
        let target = pos as i32 + delta.signum();
        if delta == 0 || target < 0 || target as usize >= order.len() {
            return false;
        }
        order.swap(pos, target as usize);
        for (index, member) in order.iter().enumerate() {
            if let Some(c) = self.control_mut(member) {
                c.tab_index = Some(index as u32);
            }
        }
        true
    }

    // ---- Menus (Tier 2 menu editor) ----------------------
    // Index-addressed (menu, item, child) like the editor
    // rows; every op reports whether it changed anything so
    // the UI can log a visible reason instead of a silent
    // nothing, and only real changes earn an undo entry.

    /// Append a menu labelled `Menu{n}` (first free number).
    /// Returns its index.
    pub fn add_menu(&mut self) -> usize {
        let mut n = self.menus.len() + 1;
        while self.menus.iter().any(|m| m.label == format!("Menu{n}")) {
            n += 1;
        }
        self.menus.push(FormMenu::new(format!("Menu{n}")));
        self.menus.len() - 1
    }

    /// Append an item labelled `Item{n}` to menu `mi`.
    pub fn add_menu_item(&mut self, mi: usize) -> Option<usize> {
        let menu = self.menus.get_mut(mi)?;
        let label = next_item_label(&menu.items);
        menu.items.push(MenuItem::new(label));
        Some(menu.items.len() - 1)
    }

    /// Append a child to item `(mi, ii)`, making it a
    /// submenu. Separators cannot hold children.
    pub fn add_submenu_item(&mut self, mi: usize, ii: usize) -> Option<usize> {
        let item = self.menus.get_mut(mi)?.items.get_mut(ii)?;
        if item.separator {
            return None;
        }
        let label = next_item_label(&item.children);
        item.children.push(MenuItem::new(label));
        Some(item.children.len() - 1)
    }

    pub fn remove_menu(&mut self, mi: usize) -> bool {
        if mi < self.menus.len() {
            self.menus.remove(mi);
            true
        } else {
            false
        }
    }

    /// Remove item `(mi, ii)`, or child `ci` of it when
    /// `ci` is `Some`.
    pub fn remove_menu_item(&mut self, mi: usize, ii: usize, ci: Option<usize>) -> bool {
        let Some(menu) = self.menus.get_mut(mi) else {
            return false;
        };
        match ci {
            None => {
                if ii < menu.items.len() {
                    menu.items.remove(ii);
                    true
                } else {
                    false
                }
            }
            Some(ci) => match menu.items.get_mut(ii) {
                Some(item) if ci < item.children.len() => {
                    item.children.remove(ci);
                    true
                }
                _ => false,
            },
        }
    }

    /// Swap menu `mi` with its neighbour (`delta` -1/+1).
    pub fn move_menu(&mut self, mi: usize, delta: i32) -> bool {
        move_in_vec(&mut self.menus, mi, delta)
    }

    /// Swap an item (or child) with its neighbour in the
    /// same list.
    pub fn move_menu_item(&mut self, mi: usize, ii: usize, ci: Option<usize>, delta: i32) -> bool {
        let Some(menu) = self.menus.get_mut(mi) else {
            return false;
        };
        match ci {
            None => move_in_vec(&mut menu.items, ii, delta),
            Some(ci) => match menu.items.get_mut(ii) {
                Some(item) => move_in_vec(&mut item.children, ci, delta),
                None => false,
            },
        }
    }

    pub fn menu_item(&self, mi: usize, ii: usize, ci: Option<usize>) -> Option<&MenuItem> {
        let item = self.menus.get(mi)?.items.get(ii)?;
        match ci {
            None => Some(item),
            Some(ci) => item.children.get(ci),
        }
    }

    pub fn menu_item_mut(
        &mut self,
        mi: usize,
        ii: usize,
        ci: Option<usize>,
    ) -> Option<&mut MenuItem> {
        let item = self.menus.get_mut(mi)?.items.get_mut(ii)?;
        match ci {
            None => Some(item),
            Some(ci) => item.children.get_mut(ci),
        }
    }

    /// Every actionable menu entry (not a separator, not a
    /// submenu parent) with its menu, in display order —
    /// the set codegen wires to handlers and shortcuts.
    pub fn menu_actions(&self) -> Vec<(&FormMenu, &MenuItem)> {
        let mut out = Vec::new();
        for menu in &self.menus {
            collect_menu_actions(menu, &menu.items, &mut out);
        }
        out
    }

    /// Hard menu errors: empty labels, unparseable or
    /// duplicated shortcuts. Part of [`Form::validate`].
    pub fn menu_errors(&self) -> Vec<String> {
        let mut errors = Vec::new();
        let mut seen: Vec<(Shortcut, String)> = Vec::new();
        for menu in &self.menus {
            if menu.label.trim().is_empty() {
                errors.push("a menu has an empty label".to_string());
            }
            check_menu_items(&menu.label, &menu.items, &mut seen, &mut errors);
        }
        errors
    }

    /// Everything the menu editor should show as a warning:
    /// the hard errors plus soft ones (empty menu, a
    /// shortcut on a submenu parent or separator that will
    /// not fire, a bare-letter shortcut). Visible, never
    /// silent — codegen still emits the menu, wiring the
    /// first of any duplicated shortcut.
    pub fn menu_warnings(&self) -> Vec<String> {
        let mut warnings = self.menu_errors();
        for menu in &self.menus {
            if menu.items.is_empty() {
                warnings.push(format!(
                    "menu '{}' has no items yet — Add item, or it opens empty",
                    menu.label
                ));
            }
            warn_menu_items(&menu.label, &menu.items, &mut warnings);
        }
        warnings
    }

    /// Warnings for the Gambas uniform properties
    /// (ToolTip/Tag/Border/Shortcut/Arrangement): an
    /// invalid or duplicated shortcut, a shortcut that
    /// cannot fire (only a Button's Click dispatches),
    /// arrangement where it cannot apply. Visible in
    /// Properties and embedded in generated code —
    /// never silent.
    pub fn property_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        let mut claimed: Vec<(Shortcut, String)> = Vec::new();
        for menu in &self.menus {
            fn claim(items: &[MenuItem], claimed: &mut Vec<(Shortcut, String)>) {
                for item in items {
                    if item.enabled {
                        if let Some(shortcut) = item.parsed_shortcut() {
                            claimed.push((shortcut, format!("menu '{}'", item.label)));
                        }
                    }
                    claim(&item.children, claimed);
                }
            }
            claim(&menu.items, &mut claimed);
        }
        for c in &self.controls {
            if !c.shortcut.trim().is_empty() {
                match parse_shortcut(&c.shortcut) {
                    Err(error) => warnings.push(format!(
                        "{} Shortcut '{}' is invalid ({error}) — it will not fire",
                        c.name, c.shortcut
                    )),
                    Ok(Some(shortcut)) => {
                        if c.kind != ControlKind::Button {
                            warnings.push(format!(
                                "{} Shortcut '{}' will not fire — only a Button's Click can be shortcut-fired; use a menu shortcut for other actions",
                                c.name, c.shortcut
                            ));
                        } else if !c.enabled {
                            warnings.push(format!(
                                "{} Shortcut '{}' will not fire while the button is disabled",
                                c.name, c.shortcut
                            ));
                        } else if let Some((_, owner)) =
                            claimed.iter().find(|(taken, _)| *taken == shortcut)
                        {
                            warnings.push(format!(
                                "{} Shortcut '{}' duplicates {owner} — the first claim wins, this one will not fire",
                                c.name, c.shortcut
                            ));
                        } else {
                            claimed.push((shortcut, c.name.clone()));
                        }
                    }
                    Ok(None) => {}
                }
            }
            if !c.arrangement.is_none() {
                if c.kind == ControlKind::Tabs {
                    warnings.push(format!(
                        "{} Arrangement {} is ignored — Tabs children stay absolute per page",
                        c.name,
                        c.arrangement.label()
                    ));
                } else if c.kind.is_layout_box() {
                    warnings.push(format!(
                        "{} Arrangement {} is redundant — {} already flows its children; Spacing/Padding apply",
                        c.name,
                        c.arrangement.label(),
                        c.kind.label()
                    ));
                } else if !c.kind.is_container() {
                    warnings.push(format!(
                        "{} Arrangement {} is ignored — only Panel/Frame arrange their children",
                        c.name,
                        c.arrangement.label()
                    ));
                }
            } else if (c.spacing > 0 || c.padding > 0)
                && c.kind.is_container()
                && !c.kind.is_layout_box()
            {
                warnings.push(format!(
                    "{} Spacing/Padding have no effect while Arrangement is None",
                    c.name
                ));
            }
            if matches!(c.kind, ControlKind::GridView | ControlKind::ListView) {
                if c.columns.is_empty() {
                    warnings.push(format!(
                        "{} has no columns — add headers in Properties > Columns or the grid draws empty",
                        c.name
                    ));
                }
                if let Some((index, row)) = c
                    .rows
                    .iter()
                    .enumerate()
                    .find(|(_, row)| row.len() > c.columns.len())
                {
                    warnings.push(format!(
                        "{} row {} has {} cells for {} columns — extra cells are not drawn",
                        c.name,
                        index + 1,
                        row.len(),
                        c.columns.len()
                    ));
                }
            }
            if c.kind == ControlKind::TreeView && c.nodes.is_empty() {
                warnings.push(format!(
                    "{} has no nodes — add them in Properties > Nodes or the tree draws empty",
                    c.name
                ));
            }
            if c.kind == ControlKind::TimeBox && parse_time(&c.text).is_none() {
                warnings.push(format!(
                    "{} time '{}' is not HH:MM (24-hour) — generated code keeps the text and warns",
                    c.name, c.text
                ));
            }
            if c.kind == ControlKind::MaskBox {
                if c.mask.trim().is_empty() {
                    warnings.push(format!(
                        "{} has no Mask — it behaves as a plain TextBox until a mask is set",
                        c.name
                    ));
                } else if !c.text.is_empty() && !mask_matches(&c.mask, &c.text) {
                    warnings.push(format!(
                        "{} text '{}' does not match mask '{}' ({})",
                        c.name,
                        c.text,
                        c.mask,
                        mask_skeleton(&c.mask)
                    ));
                }
            }
            if c.kind == ControlKind::ValueBox && c.max <= c.min {
                warnings.push(format!(
                    "{} range {}..{} is empty — value clamps to {}",
                    c.name, c.min, c.max, c.min
                ));
            }
            if c.kind == ControlKind::Splitter && !(0.05..=0.95).contains(&c.ratio) {
                warnings.push(format!(
                    "{} Ratio {} is outside 0.05..0.95 — one pane will be nearly hidden",
                    c.name, c.ratio
                ));
            }
            if c.kind == ControlKind::ComboBox && c.items.is_empty() {
                warnings.push(format!(
                    "{} has no completion items — add them in Properties > Items",
                    c.name
                ));
            }
            if matches!(c.kind, ControlKind::WebView | ControlKind::URLLabel) {
                let url = c.url.trim();
                if url.is_empty() {
                    warnings.push(format!(
                        "{} has no URL — set Properties > URL or it opens nothing",
                        c.name
                    ));
                } else if !(crate::helpers::external_url_ok(url) || url.starts_with("about:")) {
                    // Same predicate the generated seams
                    // enforce at runtime (case-insensitive
                    // scheme, real host, no whitespace or
                    // backslashes) — the designer must not
                    // bless a URL Go will refuse, or flag
                    // one it opens. `about:` stays allowed
                    // for the GTK live page only.
                    warnings.push(format!(
                        "{} URL '{}' has no http(s) scheme with a host — generated code keeps it and warns",
                        c.name, c.url
                    ));
                }
            }
            if matches!(
                c.kind,
                ControlKind::FileView
                    | ControlKind::DirView
                    | ControlKind::IconView
                    | ControlKind::ButtonBox
            ) && c.items.is_empty()
            {
                warnings.push(format!(
                    "{} has no items — add them in Properties > Items or it draws empty",
                    c.name
                ));
            }
            if c.kind == ControlKind::ColorChooser
                && !c.color.is_empty()
                && parse_hex_color(&c.color).is_none()
            {
                warnings.push(format!(
                    "{} colour '{}' is not #RRGGBB — generated code falls back and warns",
                    c.name, c.color
                ));
            }
            if c.kind.is_non_visual() && !c.tooltip.trim().is_empty() {
                warnings.push(format!(
                    "{} ToolTip will not show — a Timer has no visible widget",
                    c.name
                ));
            }
        }
        warnings
    }

    /// Reflow a Panel/Frame's children per its
    /// Arrangement (Gambas behaviour): children keep
    /// their sizes and z-order, laid out from the
    /// container's top-left + Padding, separated by
    /// Spacing. No-op for Arrangement::None / Tabs /
    /// non-containers. Returns true when it moved
    /// anything. The designer calls this when
    /// Arrangement/Spacing/Padding changes so the
    /// canvas matches the generated row/column.
    pub fn apply_arrangement(&mut self, container_id: &str) -> bool {
        let Some(container) = self.control(container_id).cloned() else {
            return false;
        };
        let direction = match container.kind {
            ControlKind::HBox => Arrangement::Horizontal,
            ControlKind::VBox => Arrangement::Vertical,
            ControlKind::Panel | ControlKind::Frame => container.arrangement,
            _ => return false,
        };
        if direction.is_none() {
            return false;
        }
        let child_ids: Vec<String> = self
            .controls
            .iter()
            .filter(|c| c.parent.as_deref() == Some(container_id))
            .map(|c| c.id.clone())
            .collect();
        let pad = container.padding as i32;
        let spacing = container.spacing as i32;
        let (mut cursor_x, mut cursor_y) = (container.x + pad, container.y + pad);
        let mut moved = false;
        // Spring children absorb the leftover main-axis
        // space (split evenly), Gambas-style.
        let springs = child_ids
            .iter()
            .filter(|id| {
                self.control(id)
                    .is_some_and(|c| c.kind == ControlKind::Spring)
            })
            .count() as i32;
        let spring_extra = if springs > 0 {
            let fixed: i32 = child_ids
                .iter()
                .filter_map(|id| self.control(id))
                .filter(|c| c.kind != ControlKind::Spring)
                .map(|c| match direction {
                    Arrangement::Horizontal => c.w as i32,
                    _ => c.h as i32,
                })
                .sum();
            let gaps = spacing * (child_ids.len().saturating_sub(1) as i32);
            let room = match direction {
                Arrangement::Horizontal => container.w as i32,
                _ => container.h as i32,
            } - pad * 2
                - fixed
                - gaps;
            (room / springs).max(8)
        } else {
            0
        };
        for id in child_ids {
            let Some(child) = self.control_mut(&id) else {
                continue;
            };
            if child.x != cursor_x || child.y != cursor_y {
                child.x = cursor_x;
                child.y = cursor_y;
                moved = true;
            }
            if child.kind == ControlKind::Spring && spring_extra > 0 {
                match direction {
                    Arrangement::Horizontal if child.w != spring_extra as u32 => {
                        child.w = spring_extra as u32;
                        moved = true;
                    }
                    Arrangement::Vertical if child.h != spring_extra as u32 => {
                        child.h = spring_extra as u32;
                        moved = true;
                    }
                    _ => {}
                }
            }
            match direction {
                Arrangement::Horizontal => cursor_x += child.w as i32 + spacing,
                Arrangement::Vertical => cursor_y += child.h as i32 + spacing,
                Arrangement::None => {}
            }
        }
        moved
    }

    /// Validate the whole form: unique names, controls in bounds.
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        let mut names = std::collections::HashSet::new();
        for c in &self.controls {
            if !names.insert(c.name.clone()) {
                errors.push(format!("duplicate control name '{}'", c.name));
            }
            if c.x < 0 || c.y < 0 || c.x as u32 + c.w > self.width || c.y as u32 + c.h > self.height
            {
                errors.push(format!(
                    "control '{}' is outside the form ({}+{} > {})",
                    c.name, c.x, c.w, self.width
                ));
            }
            if c.w == 0 || c.h == 0 {
                errors.push(format!("control '{}' has zero size", c.name));
            }
            if c.kind.is_non_visual() && c.parent.is_some() {
                errors.push(format!(
                    "control '{}' is a Timer — non-visual controls cannot be embedded",
                    c.name
                ));
            }
            if let Some(parent_id) = &c.parent {
                match self.control(parent_id) {
                    None => errors.push(format!(
                        "control '{}' names missing parent '{parent_id}'",
                        c.name
                    )),
                    Some(parent) if !parent.kind.is_container() => errors.push(format!(
                        "control '{}' is embedded in '{}', a {} — only Panel, Frame, Tabs, HBox, VBox and Splitter can hold controls",
                        c.name,
                        parent.name,
                        parent.kind.label()
                    )),
                    Some(parent) => {
                        if parent.kind == ControlKind::Splitter && c.tab_page >= 2 {
                            errors.push(format!(
                                "control '{}' is on pane {} of '{}', a Splitter has 2 panes",
                                c.name,
                                c.tab_page + 1,
                                parent.name
                            ));
                        }
                        if parent.kind == ControlKind::Tabs
                            && c.tab_page >= parent.items.len().max(1)
                        {
                            errors.push(format!(
                                "control '{}' is on page {} of '{}', which has {} pages",
                                c.name,
                                c.tab_page + 1,
                                parent.name,
                                parent.items.len()
                            ));
                        }
                    }
                }
                if self.is_descendant_of(parent_id, &c.id) || parent_id == &c.id {
                    errors.push(format!(
                        "control '{}' is embedded in its own subtree (parent cycle)",
                        c.name
                    ));
                }
            }
        }
        errors.extend(self.menu_errors());
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}

/// First free `Item{n}` label among `items`.
fn next_item_label(items: &[MenuItem]) -> String {
    let mut n = items.len() + 1;
    while items.iter().any(|i| i.label == format!("Item{n}")) {
        n += 1;
    }
    format!("Item{n}")
}

/// Swap `index` with its neighbour; false at the ends.
fn move_in_vec<T>(vec: &mut [T], index: usize, delta: i32) -> bool {
    let target = index as i32 + delta;
    if index >= vec.len() || target < 0 || target as usize >= vec.len() {
        return false;
    }
    vec.swap(index, target as usize);
    true
}

fn collect_menu_actions<'a>(
    menu: &'a FormMenu,
    items: &'a [MenuItem],
    out: &mut Vec<(&'a FormMenu, &'a MenuItem)>,
) {
    for item in items {
        if item.separator {
            continue;
        }
        if item.is_submenu() {
            collect_menu_actions(menu, &item.children, out);
        } else {
            out.push((menu, item));
        }
    }
}

fn check_menu_items(
    menu_label: &str,
    items: &[MenuItem],
    seen: &mut Vec<(Shortcut, String)>,
    errors: &mut Vec<String>,
) {
    for item in items {
        if item.separator {
            continue;
        }
        if item.label.trim().is_empty() {
            errors.push(format!("an item in menu '{menu_label}' has an empty label"));
        }
        // A submenu parent's shortcut never fires (clicking
        // opens the submenu), so it neither errors nor
        // claims the key; menu_warnings says so.
        if !item.is_submenu() {
            match parse_shortcut(&item.shortcut) {
                Ok(Some(shortcut)) => {
                    if let Some((_, first)) = seen.iter().find(|(s, _)| *s == shortcut) {
                        errors.push(format!(
                            "shortcut {} is used by both '{first}' and '{}' — only the first fires",
                            shortcut.format(),
                            item.label
                        ));
                    } else {
                        seen.push((shortcut, item.label.clone()));
                    }
                }
                Ok(None) => {}
                Err(e) => errors.push(format!("item '{}': {e}", item.label)),
            }
        }
        check_menu_items(menu_label, &item.children, seen, errors);
    }
}

fn warn_menu_items(menu_label: &str, items: &[MenuItem], warnings: &mut Vec<String>) {
    for item in items {
        if item.separator {
            if !item.shortcut.trim().is_empty() {
                warnings.push(format!(
                    "separator in menu '{menu_label}' has shortcut '{}' — separators never fire",
                    item.shortcut.trim()
                ));
            }
            continue;
        }
        if item.is_submenu() {
            if !item.shortcut.trim().is_empty() {
                warnings.push(format!(
                    "'{}' is a submenu — its shortcut '{}' will not fire; put shortcuts on its items",
                    item.label,
                    item.shortcut.trim()
                ));
            }
            if !item.enabled || item.checkable {
                warnings.push(format!(
                    "'{}' is a submenu — Enabled/Checkable do not apply to submenu parents and are ignored",
                    item.label
                ));
            }
        } else if let Some(shortcut) = item.parsed_shortcut() {
            if !item.enabled {
                warnings.push(format!(
                    "'{}' is disabled — its shortcut {} will not fire until it is enabled",
                    item.label,
                    shortcut.format()
                ));
            } else if !shortcut.has_modifier() && !shortcut.is_named_key() {
                warnings.push(format!(
                    "'{}' shortcut {} has no modifier — it only fires when no text field is capturing keys",
                    item.label,
                    shortcut.format()
                ));
            }
        }
        warn_menu_items(menu_label, &item.children, warnings);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_controls_get_unique_names() {
        let mut f = Form::new("FMain", 640, 480);
        let b1 = f.add_control(ControlKind::Button, 10, 10).name.clone();
        let b2 = f.add_control(ControlKind::Button, 10, 60).name.clone();
        let l1 = f.add_control(ControlKind::Label, 10, 110).name.clone();
        assert_eq!(b1, "Button1");
        assert_eq!(b2, "Button2");
        assert_eq!(l1, "Label1");
    }

    #[test]
    fn add_control_clamps_to_form() {
        let mut f = Form::new("FMain", 100, 100);
        let c = f.add_control(ControlKind::Button, 500, 500);
        assert!(c.x < 100 && c.y < 100);
    }

    #[test]
    fn add_control_keeps_the_whole_control_inside_the_form() {
        // Regression for the 2026-12-08 resize bug: a wide control
        // clicked near the form edge used to stick out past it and
        // paint over the neighbouring panels.
        let mut f = Form::new("FMain", 640, 480);
        let c = f.add_control(ControlKind::Slider, 600, 460);
        assert!(c.x + c.w as i32 <= 640, "right edge {}", c.x + c.w as i32);
        assert!(c.y + c.h as i32 <= 480, "bottom edge {}", c.y + c.h as i32);
        let c2 = f.add_control(ControlKind::Panel, 600, 400);
        assert!(c2.x + c2.w as i32 <= 640);
        assert!(c2.y + c2.h as i32 <= 480);
        assert!(f.validate().is_ok());
    }

    #[test]
    fn remove_control() {
        let mut f = Form::new("FMain", 640, 480);
        let id = f.add_control(ControlKind::Button, 0, 0).id.clone();
        assert!(f.remove_control(&id));
        assert!(!f.remove_control(&id));
        assert!(f.controls.is_empty());
    }

    #[test]
    fn move_control_clamps() {
        let mut f = Form::new("FMain", 640, 480);
        let id = f.add_control(ControlKind::Button, 10, 10).id.clone();
        assert!(f.move_control(&id, 9999, -5));
        let c = f.control(&id).unwrap();
        assert!(c.x + c.w as i32 <= 640);
        assert_eq!(c.y, 0);
    }

    #[test]
    fn move_missing_control_fails() {
        let mut f = Form::new("FMain", 640, 480);
        assert!(!f.move_control("nope", 0, 0));
    }

    #[test]
    fn rename_rejects_duplicates_and_empty() {
        let mut f = Form::new("FMain", 640, 480);
        let a = f.add_control(ControlKind::Button, 0, 0).id.clone();
        let b = f.add_control(ControlKind::Button, 0, 40).id.clone();
        assert!(f.rename_control(&b, "Button1").is_err());
        assert!(f.rename_control(&b, "  ").is_err());
        assert!(f.rename_control(&b, "OkButton").is_ok());
        assert_eq!(f.control(&a).unwrap().name, "Button1");
        assert_eq!(f.control(&b).unwrap().name, "OkButton");
    }

    #[test]
    fn validate_ok_and_out_of_bounds() {
        let mut f = Form::new("FMain", 640, 480);
        f.add_control(ControlKind::Button, 10, 10);
        assert!(f.validate().is_ok());
        // Hand-place a control outside the form.
        let mut bad = f.clone();
        bad.controls[0].x = 700;
        assert!(bad.validate().is_err());
    }

    #[test]
    fn validate_duplicate_names() {
        let mut f = Form::new("FMain", 640, 480);
        f.add_control(ControlKind::Button, 0, 0);
        let mut dup = f.clone();
        dup.controls
            .push(Control::new("c99", ControlKind::Label, "Button1", 0, 50));
        assert!(dup.validate().is_err());
    }

    #[test]
    fn json_round_trip() {
        let mut f = Form::new("FMain", 640, 480);
        f.add_control(ControlKind::Button, 20, 20);
        f.add_control(ControlKind::TextBox, 20, 70);
        let json = f.to_json().unwrap();
        let back = Form::from_json(&json).unwrap();
        assert_eq!(f, back);
    }

    #[test]
    fn json_bad_input_errors() {
        assert!(Form::from_json("{not json").is_err());
    }

    #[test]
    fn default_event_name() {
        let c = Control::new("c1", ControlKind::Button, "Button1", 0, 0);
        assert_eq!(c.default_event_name(), "Button1_Click");
    }

    #[test]
    fn toolbox_split_common_and_all_tools_groups() {
        // 2026-12-16: side Toolbox shows only the
        // most common; All Tools shows everything grouped.
        assert_eq!(ControlKind::COMMON.len(), 12);
        for kind in ControlKind::COMMON {
            assert!(ControlKind::ALL.contains(&kind), "{kind:?}");
        }
        // No duplicates on the side panel.
        let mut common = ControlKind::COMMON.to_vec();
        common.sort_by_key(|kind| kind.label());
        common.dedup();
        assert_eq!(common.len(), 12);
        // All Tools covers every kind exactly once.
        let grouped: Vec<ControlKind> = ControlKind::ALL_TOOLS_GROUPS
            .iter()
            .flat_map(|(_, kinds)| kinds.iter().copied())
            .collect();
        assert_eq!(grouped.len(), ControlKind::ALL.len());
        for kind in ControlKind::ALL {
            assert_eq!(
                grouped.iter().filter(|k| **k == kind).count(),
                1,
                "{kind:?} must appear exactly once in All Tools"
            );
            assert!(!kind.description().is_empty(), "{kind:?}");
        }
        let group_names: Vec<&str> = ControlKind::ALL_TOOLS_GROUPS
            .iter()
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(
            group_names,
            [
                "Basic",
                "Input",
                "Choice",
                "Containers",
                "Menus & bars",
                "Data & views",
                "Non-visual"
            ]
        );
    }

    #[test]
    fn all_tools_search_filters_live() {
        let flat = |query: &str| -> Vec<ControlKind> {
            ControlKind::all_tools_filtered(query)
                .into_iter()
                .flat_map(|(_, kinds)| kinds)
                .collect()
        };
        // Empty / blank query: everything, groups intact.
        assert_eq!(flat("").len(), 50);
        assert_eq!(flat("   ").len(), 50);
        assert_eq!(ControlKind::all_tools_filtered("").len(), 7);
        // Label match, case-insensitive.
        assert_eq!(flat("timer"), [ControlKind::Timer]);
        assert_eq!(flat("TEXTBOX"), [ControlKind::TextBox]);
        // Description words match too ("password" is only
        // in PasswordBox's label+description; "calendar"
        // only in DateBox's description).
        assert_eq!(flat("calendar"), [ControlKind::DateBox]);
        // Multi-word: every word must match.
        assert_eq!(
            flat("text entry"),
            [
                ControlKind::TextBox,
                ControlKind::TextArea,
                ControlKind::SearchBox,
                ControlKind::MaskBox
            ]
        );
        assert!(flat("text zzz").is_empty());
        // Group name matches the whole group, and empty
        // groups are dropped from the result.
        let containers = ControlKind::all_tools_filtered("containers");
        assert_eq!(containers.len(), 1);
        assert_eq!(containers[0].0, "Containers");
        assert_eq!(containers[0].1.len(), 10);
        // No match at all: no groups (window shows its
        // "no tools match" line instead of bare headings).
        assert!(ControlKind::all_tools_filtered("zzzz").is_empty());
    }

    #[test]
    fn default_sizes_are_positive() {
        for kind in ControlKind::ALL {
            let (w, h) = kind.default_size();
            assert!(w > 0 && h > 0, "{kind:?}");
        }
    }

    #[test]
    fn toolbox_has_all_fifty_kinds_grouped() {
        assert_eq!(ControlKind::ALL.len(), 50);
        let mut seen = std::collections::HashSet::new();
        for kind in ControlKind::ALL {
            assert!(seen.insert(kind.label()), "duplicate {}", kind.label());
            assert!(!kind.category().is_empty());
            assert!(!kind.glyph().is_empty());
        }
        // Icon-only toolbox: glyphs pairwise distinct, so
        // shape alone tells kinds apart; tooltip carries
        // the name the grid no longer shows.
        let glyphs: std::collections::HashSet<&str> =
            ControlKind::ALL.iter().map(|k| k.glyph()).collect();
        assert_eq!(glyphs.len(), ControlKind::ALL.len());
        for kind in ControlKind::ALL {
            let tip = kind.toolbox_tooltip();
            assert!(tip.starts_with(kind.label()), "{kind:?}: {tip}");
            assert!(tip.contains(kind.description()), "{kind:?}: {tip}");
        }
        assert_eq!(
            ControlKind::Button.toolbox_tooltip(),
            "Button — Push button that fires Click"
        );
        // Categories appear in contiguous runs in toolbox order.
        let cats: Vec<&str> = ControlKind::ALL.iter().map(|k| k.category()).collect();
        let mut runs: Vec<&str> = Vec::new();
        for c in cats {
            if runs.last() != Some(&c) {
                runs.push(c);
            }
        }
        assert_eq!(
            runs,
            vec![
                "Basic",
                "Input",
                "Choice",
                "Numeric",
                "Status",
                "Display",
                "Containers",
                "Bars & Menus",
                "Non-visual",
                "Data & views"
            ]
        );
    }

    #[test]
    fn new_controls_carry_their_defaults() {
        let dd = Control::new("c1", ControlKind::Dropdown, "Dropdown1", 0, 0);
        assert_eq!(dd.items, vec!["One", "Two", "Three"]);
        assert_eq!(dd.selected_index(), Some(0));
        let pb = Control::new("c2", ControlKind::ProgressBar, "ProgressBar1", 0, 0);
        assert_eq!(pb.value, 50.0);
        assert_eq!(pb.clamped_value(), 50.0);
        let tabs = Control::new("c3", ControlKind::Tabs, "Tabs1", 0, 0);
        assert_eq!(tabs.items.len(), tabs.page_texts.len());
        let spin = Control::new("c4", ControlKind::SpinBox, "SpinBox1", 0, 0);
        assert_eq!((spin.min, spin.max, spin.step), (0.0, 100.0, 1.0));
    }

    #[test]
    fn toolbox_batch1_defaults() {
        let area = Control::new("c1", ControlKind::TextArea, "TextArea1", 0, 0);
        assert_eq!((area.w, area.h), (240, 120));
        assert_eq!(area.placeholder, "Type here…");
        assert!(area.text.is_empty());
        let timer = Control::new("c2", ControlKind::Timer, "Timer1", 0, 0);
        assert_eq!(timer.interval_ms, 1000);
        assert_eq!(timer.effective_interval_ms(), 1000);
        assert!(timer.kind.is_non_visual());
        assert!(!timer.kind.has_font());
        let date = Control::new("c3", ControlKind::DateBox, "DateBox1", 0, 0);
        assert!(date.text.is_empty(), "empty date = today at runtime");
        let colour = Control::new("c4", ControlKind::ColorButton, "ColorButton1", 0, 0);
        assert_eq!(colour.color, "#3E88FF");
        assert_eq!(colour.text, "Colour");
        let chooser = Control::new("c5", ControlKind::FileChooser, "FileChooser1", 0, 0);
        assert_eq!(chooser.text, "Choose file…");
        assert!(chooser.path.is_empty() && chooser.filter.is_empty());
        let menu = Control::new("c6", ControlKind::MenuButton, "MenuButton1", 0, 0);
        assert_eq!(menu.items, vec!["One", "Two", "Three"]);
        assert!(menu.kind.has_items() && !menu.kind.has_selected());
        let toolbar = Control::new("c7", ControlKind::Toolbar, "Toolbar1", 0, 0);
        assert_eq!(toolbar.items, vec!["New", "Open", "Save"]);
        let status = Control::new("c8", ControlKind::StatusBar, "StatusBar1", 0, 0);
        assert_eq!(status.text, "Ready");
        let password = Control::new("c9", ControlKind::PasswordBox, "PasswordBox1", 0, 0);
        assert_eq!(password.placeholder, "Password");
        assert!(password.text.is_empty(), "no authored initial password");
        for kind in [
            ControlKind::TextArea,
            ControlKind::Timer,
            ControlKind::DateBox,
            ControlKind::ColorButton,
            ControlKind::FileChooser,
            ControlKind::MenuButton,
            ControlKind::Toolbar,
            ControlKind::StatusBar,
            ControlKind::PasswordBox,
        ] {
            assert!(!kind.is_container(), "{kind:?} must not hold children");
            assert!(!kind.events().is_empty(), "{kind:?} needs events");
        }
        assert_eq!(ControlKind::Timer.events(), &["Timer"]);
        assert_eq!(ControlKind::TextArea.events()[0], "Change");
        assert_eq!(ControlKind::MenuButton.events()[0], "Click");
    }

    #[test]
    fn batch1_kinds_round_trip_and_old_json_loads() {
        let mut form = Form::new("FMain", 800, 600);
        for kind in ControlKind::ALL {
            form.add_control(kind, 10, 10);
        }
        let json = form.to_json().unwrap();
        let back = Form::from_json(&json).unwrap();
        assert_eq!(back.controls.len(), 50);
        for (a, b) in form.controls.iter().zip(&back.controls) {
            assert_eq!(a.kind, b.kind);
            assert_eq!(a.placeholder, b.placeholder);
            assert_eq!(a.color, b.color);
            assert_eq!(a.interval_ms, b.interval_ms);
        }
        // A pre-batch form file (no placeholder/color/
        // filter/interval keys) still loads.
        let old = r##"{"name":"FMain","width":640,"height":480,"controls":[
            {"id":"c1","kind":"Button","name":"Button1","text":"Go","x":1,"y":2,
             "w":120,"h":36,"visible":true,"enabled":true,"bg":"#3E88FF","fg":"#FFFFFF"}
        ],"next_id":2}"##;
        let loaded = Form::from_json(old).unwrap();
        assert_eq!(loaded.controls[0].placeholder, "");
        assert_eq!(loaded.controls[0].interval_ms, 0);
        // Untouched batch-1 defaults do not churn old files:
        // a fresh Button serialises without the new keys.
        let mut plain = Form::new("FMain", 640, 480);
        plain.add_control(ControlKind::Button, 10, 10);
        let json = plain.to_json().unwrap();
        assert!(!json.contains("placeholder"), "{json}");
        assert!(!json.contains("interval_ms"), "{json}");
    }

    #[test]
    fn gap_controls_defaults_parse_format_round_trip() {
        let grid = Control::new("c1", ControlKind::GridView, "GridView1", 0, 0);
        assert_eq!(grid.columns, vec!["Name", "Value", "Notes"]);
        assert_eq!(grid.rows.len(), 3);
        assert!(grid.show_header);
        assert_eq!(grid.selection_mode, SelectionMode::Single);
        assert_eq!(grid.selected_index(), Some(0));
        assert_eq!(grid.kind.events(), &["Select", "Activate", "Click"]);
        let tree = Control::new("c2", ControlKind::TreeView, "TreeView1", 0, 0);
        assert_eq!(visible_tree_rows(&tree.nodes).len(), 7);
        assert_eq!(flatten_tree_nodes(&tree.nodes).len(), 7);
        assert_eq!(
            format_nodes(&tree.nodes),
            "Documents; -Report.txt; -Projects; --RustyIDE; Pictures; -photo.png; readme.txt"
        );
        assert_eq!(parse_nodes(&format_nodes(&tree.nodes)), tree.nodes);
        // Collapsed parent hides children from visible rows.
        let mut collapsed = tree.clone();
        collapsed.nodes[0].expanded = false;
        assert_eq!(visible_tree_rows(&collapsed.nodes).len(), 4);
        assert_eq!(flatten_tree_nodes(&collapsed.nodes).len(), 7);
        // Depth jumps clamp; rows/columns text formats.
        let clamped = parse_nodes("Root; ---Deep; -Child");
        assert_eq!(format_nodes(&clamped), "Root; -Deep; -Child");
        assert_eq!(
            parse_rows("Alpha | 1; Beta | 2"),
            vec![
                vec!["Alpha".to_string(), "1".to_string()],
                vec!["Beta".to_string(), "2".to_string()]
            ]
        );
        assert_eq!(
            format_rows(&grid.rows),
            "Alpha | 1 | First; Beta | 2 | Second; Gamma | 3 | Third"
        );
        assert_eq!(
            parse_columns("A | B"),
            vec!["A".to_string(), "B".to_string()]
        );
        // Round-trip + duplicate carries data; old JSON loads.
        let mut form = Form::new("FMain", 900, 600);
        for kind in [
            ControlKind::GridView,
            ControlKind::TreeView,
            ControlKind::ListView,
        ] {
            form.add_control(kind, 10, 10);
        }
        form.controls[0].selection_mode = SelectionMode::Multiple;
        form.controls[0].show_header = false;
        let back = Form::from_json(&form.to_json().unwrap()).unwrap();
        assert_eq!(back.controls[0].columns, form.controls[0].columns);
        assert_eq!(back.controls[0].rows, form.controls[0].rows);
        assert_eq!(back.controls[0].selection_mode, SelectionMode::Multiple);
        assert!(!back.controls[0].show_header);
        assert_eq!(back.controls[1].nodes, form.controls[1].nodes);
        let dup = form
            .duplicate_control(&form.controls[1].id.clone())
            .unwrap();
        assert_eq!(form.control(&dup).unwrap().nodes, form.controls[1].nodes);
        let old = r##"{"name":"FMain","width":640,"height":480,"controls":[
            {"id":"c1","kind":"Button","name":"Button1","text":"Go","x":1,"y":2,
             "w":120,"h":36,"visible":true,"enabled":true,"bg":"#3E88FF","fg":"#FFFFFF"}
        ],"next_id":2}"##;
        let loaded = Form::from_json(old).unwrap();
        assert!(loaded.controls[0].columns.is_empty());
        assert!(loaded.controls[0].show_header);
        assert_eq!(loaded.controls[0].selection_mode, SelectionMode::Single);
        // Warnings: wide row, empty columns/nodes.
        let mut bad = Form::new("FMain", 900, 600);
        let id = bad.add_control(ControlKind::GridView, 10, 10).id.clone();
        bad.control_mut(&id).unwrap().rows =
            vec![vec!["a".into(), "b".into(), "c".into(), "d".into()]];
        assert!(bad
            .property_warnings()
            .iter()
            .any(|w| w.contains("extra cells")));
    }

    #[test]
    fn parse_iso_date_and_filter_globs() {
        assert_eq!(parse_iso_date("2026-12-15"), Some((2026, 12, 15)));
        assert_eq!(parse_iso_date("2024-02-29"), Some((2024, 2, 29)));
        assert_eq!(parse_iso_date("2026-02-29"), None, "not a leap year");
        assert_eq!(parse_iso_date("2026-13-01"), None);
        assert_eq!(parse_iso_date("2026-1-5"), None, "strict shape");
        assert_eq!(parse_iso_date(""), None);
        assert_eq!(parse_iso_date("next Tuesday"), None);
        assert_eq!(
            filter_globs("*.png, *.jpg"),
            vec!["*.png".to_string(), "*.jpg".to_string()]
        );
        assert_eq!(
            filter_globs("png jpg;.gif"),
            vec![
                "*.png".to_string(),
                "*.jpg".to_string(),
                "*.gif".to_string()
            ]
        );
        assert!(filter_globs("").is_empty());
        assert!(filter_globs("  , ; ").is_empty());
    }

    #[test]
    fn timer_cannot_embed_but_toolbar_can() {
        let mut form = Form::new("FMain", 640, 480);
        let panel = form.add_control(ControlKind::Panel, 10, 10).id.clone();
        let timer = form.add_control(ControlKind::Timer, 20, 20).id.clone();
        let err = form.embed(&timer, &panel, 0).unwrap_err();
        assert!(err.contains("non-visual"), "{err}");
        let toolbar = form.add_control(ControlKind::Toolbar, 20, 60).id.clone();
        assert!(form.embed(&toolbar, &panel, 0).unwrap());
        // Effective interval: 0 = default, tiny clamps.
        let mut t = Control::new("cx", ControlKind::Timer, "Timer9", 0, 0);
        t.interval_ms = 0;
        assert_eq!(t.effective_interval_ms(), 1000);
        t.interval_ms = 1;
        assert_eq!(t.effective_interval_ms(), 10);
    }

    #[test]
    fn every_kind_json_round_trips() {
        let mut f = Form::new("FMain", 2000, 2000);
        for (i, kind) in ControlKind::ALL.iter().enumerate() {
            f.add_control(*kind, 10, 10 + i as i32 * 60);
        }
        let json = f.to_json().unwrap();
        let back = Form::from_json(&json).unwrap();
        assert_eq!(f, back);
    }

    #[test]
    fn items_field_parse_format_round_trip() {
        assert_eq!(parse_items("One | Two|Three "), vec!["One", "Two", "Three"]);
        assert_eq!(parse_items(""), Vec::<String>::new());
        assert_eq!(parse_items(" | | "), Vec::<String>::new());
        assert_eq!(
            format_items(&["One".to_string(), "Two".to_string()]),
            "One | Two"
        );
        assert_eq!(format_number(50.0), "50");
        assert_eq!(format_number(0.5), "0.5");
        assert_eq!(format_number(-3.0), "-3");
    }

    #[test]
    fn pre_expansion_json_still_loads_with_sane_defaults() {
        // A .form.json written before items/value/etc. existed.
        let json = r##"{
            "name": "FMain", "width": 640, "height": 480,
            "controls": [{
                "id": "c1", "kind": "Slider", "name": "Slider1",
                "text": "", "x": 10, "y": 10, "w": 180, "h": 28,
                "visible": true, "enabled": true,
                "bg": "#A1C0EB", "fg": "#FFFFFF"
            }],
            "next_id": 2
        }"##;
        let f = Form::from_json(json).unwrap();
        let c = &f.controls[0];
        assert_eq!((c.min, c.max, c.step, c.value), (0.0, 100.0, 1.0, 0.0));
        assert!(c.items.is_empty() && !c.checked && c.path.is_empty());
    }

    #[test]
    fn duplicate_and_paste_get_unique_names_offset_and_unlocked() {
        let mut f = Form::new("FMain", 640, 480);
        let id = f.add_control(ControlKind::Button, 100, 100).id.clone();
        f.control_mut(&id).unwrap().locked = true;
        let copy_id = f.duplicate_control(&id).unwrap();
        let copy = f.control(&copy_id).unwrap();
        assert_eq!(copy.name, "Button2");
        assert_eq!((copy.x, copy.y), (116, 116));
        assert!(!copy.locked, "copies are unlocked");
        assert_ne!(copy.id, id);
        // Duplicate again: next free number, no collision.
        let copy2 = f.duplicate_control(&id).unwrap();
        assert_eq!(f.control(&copy2).unwrap().name, "Button3");
        // Paste preserves order and renames custom names.
        f.rename_control(&id, "Save").unwrap();
        let sources = vec![
            f.control(&id).unwrap().clone(),
            f.control(&copy_id).unwrap().clone(),
        ];
        let pasted = f.paste_controls(&sources);
        assert_eq!(f.control(&pasted[0]).unwrap().name, "Save2");
        assert_eq!(f.control(&pasted[1]).unwrap().name, "Button4");
        assert!(f.validate().is_ok());
        assert!(f.duplicate_control("nope").is_none());
    }

    #[test]
    fn z_order_operations_move_in_vec_order() {
        let mut f = Form::new("FMain", 640, 480);
        let a = f.add_control(ControlKind::Button, 0, 0).id.clone();
        let b = f.add_control(ControlKind::Label, 0, 40).id.clone();
        let c = f.add_control(ControlKind::TextBox, 0, 80).id.clone();
        let order = |f: &Form| f.controls.iter().map(|x| x.id.clone()).collect::<Vec<_>>();
        assert!(f.bring_forward(&a));
        assert_eq!(order(&f), vec![b.clone(), a.clone(), c.clone()]);
        assert!(f.bring_to_front(&b));
        assert_eq!(order(&f), vec![a.clone(), c.clone(), b.clone()]);
        assert!(!f.bring_to_front(&b), "already front");
        assert!(!f.bring_forward(&b));
        assert!(f.send_backward(&b));
        assert_eq!(order(&f), vec![a.clone(), b.clone(), c.clone()]);
        assert!(f.send_to_back(&c));
        assert_eq!(order(&f), vec![c, a.clone(), b]);
        assert!(!f.send_to_back(&order(&f)[0].clone()));
        assert!(!f.bring_to_front("nope"));
    }

    #[test]
    fn form_title_bg_and_locked_default_in_old_json() {
        let json = r##"{"name":"FMain","width":640,"height":480,"controls":[],"next_id":1}"##;
        let f = Form::from_json(json).unwrap();
        assert_eq!(f.display_title(), "FMain");
        assert!(f.bg.is_empty());
        let mut f = f;
        f.title = "Hello".into();
        assert_eq!(f.display_title(), "Hello");
        for kind in ControlKind::ALL {
            assert!(!kind.events().is_empty(), "{kind:?} has events");
        }
    }

    #[test]
    fn selected_and_value_clamp_honestly() {
        let mut dd = Control::new("c1", ControlKind::ListBox, "ListBox1", 0, 0);
        dd.selected = 99;
        assert_eq!(dd.selected_index(), Some(2));
        dd.selected = -1;
        assert_eq!(dd.selected_index(), None);
        dd.items.clear();
        dd.selected = 0;
        assert_eq!(dd.selected_index(), None);
        let mut spin = Control::new("c2", ControlKind::SpinBox, "SpinBox1", 0, 0);
        spin.value = 250.0;
        assert_eq!(spin.clamped_value(), 100.0);
        spin.min = 10.0;
        spin.max = 5.0;
        assert_eq!(spin.clamped_value(), 10.0);
    }

    fn menu_form() -> Form {
        let mut f = Form::new("FMain", 640, 480);
        let mut file = FormMenu::new("File");
        let mut open = MenuItem::new("Open…");
        open.shortcut = "Ctrl+O".into();
        file.items.push(open);
        file.items.push(MenuItem::separator());
        let mut quit = MenuItem::new("Quit");
        quit.shortcut = "Ctrl+Q".into();
        file.items.push(quit);
        let mut view = FormMenu::new("View");
        let mut wrap = MenuItem::new("Word Wrap");
        wrap.checkable = true;
        wrap.checked = true;
        view.items.push(wrap);
        let mut recent = MenuItem::new("Recent");
        recent.children.push(MenuItem::new("a.txt"));
        view.items.push(recent);
        f.menus = vec![file, view];
        f
    }

    #[test]
    fn menus_round_trip_and_old_json_loads_without_them() {
        let f = menu_form();
        let back = Form::from_json(&f.to_json().unwrap()).unwrap();
        assert_eq!(f, back);
        assert!(back.menus[0].items[1].separator);
        assert!(back.menus[1].items[1].is_submenu());
        // Pre-menu .form.json: no menus field at all.
        let old = Form::from_json(
            r##"{"name":"FMain","width":640,"height":480,"controls":[],"next_id":1}"##,
        )
        .unwrap();
        assert!(old.menus.is_empty());
        // Sparse menu JSON: defaults fill enabled=true etc.
        let sparse = Form::from_json(
            r##"{"name":"FMain","width":640,"height":480,"controls":[],
                 "menus":[{"label":"File","items":[{"label":"Open"}]}]}"##,
        )
        .unwrap();
        let item = &sparse.menus[0].items[0];
        assert!(item.enabled && !item.separator && !item.checkable);
        assert!(item.shortcut.is_empty() && item.children.is_empty());
    }

    #[test]
    fn shortcut_parse_format_and_rejections() {
        let s = parse_shortcut("Ctrl+O").unwrap().unwrap();
        assert!(s.ctrl && !s.alt && s.key == "O");
        assert_eq!(s.format(), "Ctrl+O");
        // Case and aliases canonicalise; equality is honest.
        assert_eq!(
            parse_shortcut("control+shift+s").unwrap().unwrap(),
            parse_shortcut("Ctrl+Shift+S").unwrap().unwrap()
        );
        assert_eq!(
            parse_shortcut("Cmd+Q").unwrap().unwrap().format(),
            "Super+Q"
        );
        assert_eq!(parse_shortcut("F5").unwrap().unwrap().format(), "F5");
        assert_eq!(parse_shortcut("alt+up").unwrap().unwrap().key, "ArrowUp");
        assert_eq!(parse_shortcut("Ctrl+=").unwrap().unwrap().key, "=");
        assert_eq!(parse_shortcut("  ").unwrap(), None);
        for bad in [
            "Ctrl+",
            "Ctrl",
            "Hyper+O",
            "Ctrl+Ctrl+O",
            "Ctrl+Banana",
            "O+P",
            "+O",
        ] {
            assert!(parse_shortcut(bad).is_err(), "{bad} must be rejected");
        }
    }

    #[test]
    fn menu_edit_ops_add_move_remove() {
        let mut f = Form::new("FMain", 640, 480);
        let mi = f.add_menu();
        assert_eq!(f.menus[mi].label, "Menu1");
        let a = f.add_menu_item(mi).unwrap();
        let b = f.add_menu_item(mi).unwrap();
        assert_eq!(f.menus[mi].items[a].label, "Item1");
        assert_eq!(f.menus[mi].items[b].label, "Item2");
        assert!(f.move_menu_item(mi, b, None, -1));
        assert_eq!(f.menus[mi].items[0].label, "Item2");
        assert!(!f.move_menu_item(mi, 0, None, -1), "already first");
        // Submenu child, then reorder inside it.
        let c = f.add_submenu_item(mi, 0).unwrap();
        let d = f.add_submenu_item(mi, 0).unwrap();
        assert!(f.menus[mi].items[0].is_submenu());
        assert!(f.move_menu_item(mi, 0, Some(d), -1));
        assert_eq!(f.menu_item(mi, 0, Some(c)).unwrap().label, "Item2");
        // Separators refuse children.
        f.menus[mi].items[1].separator = true;
        assert!(f.add_submenu_item(mi, 1).is_none());
        assert!(f.remove_menu_item(mi, 0, Some(0)));
        assert!(f.remove_menu_item(mi, 1, None));
        assert!(!f.remove_menu_item(mi, 9, None));
        let m2 = f.add_menu();
        assert!(f.move_menu(m2, -1));
        assert!(!f.move_menu(0, -1));
        assert!(f.remove_menu(0));
        assert!(!f.remove_menu(9));
        assert!(f.add_menu_item(9).is_none());
    }

    #[test]
    fn menu_warnings_cover_empty_duplicate_and_dead_shortcuts() {
        let mut f = menu_form();
        assert!(f.menu_warnings().is_empty(), "{:?}", f.menu_warnings());
        assert!(f.validate().is_ok());
        // Duplicate shortcut, dodging by case.
        f.menus[1].items[0].shortcut = "ctrl+o".into();
        let warnings = f.menu_warnings();
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("Ctrl+O") && w.contains("Open") && w.contains("Word Wrap")),
            "{warnings:?}"
        );
        assert!(f.validate().is_err());
        // Empty labels, invalid shortcut, empty menu,
        // submenu-parent shortcut.
        f.menus[1].items[0].shortcut = "Ctrl+Banana".into();
        f.menus[1].items[1].shortcut = "Ctrl+R".into();
        f.menus.push(FormMenu::new(""));
        f.menus[0].items[0].label = "  ".into();
        let warnings = f.menu_warnings();
        assert!(
            warnings.iter().any(|w| w.contains("empty label")),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("unknown key")),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("no items")),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("submenu")),
            "{warnings:?}"
        );
        // Actions skip separators and submenu parents.
        let labels: Vec<&str> = f
            .menu_actions()
            .iter()
            .map(|(_, item)| item.label.as_str())
            .collect();
        assert_eq!(labels, vec!["  ", "Quit", "Word Wrap", "a.txt"]);
    }

    // ---- Tier 2 real flat containers --------------------

    fn nested_form() -> (Form, String, String, String, String) {
        // Panel1 (100,100,200x150) > Frame1 > Button1,
        // plus a loose Label1.
        let mut f = Form::new("FMain", 640, 480);
        let panel = f.add_control(ControlKind::Panel, 100, 100).id.clone();
        let frame = f.add_control(ControlKind::Frame, 120, 120).id.clone();
        let button = f.add_control(ControlKind::Button, 140, 160).id.clone();
        let label = f.add_control(ControlKind::Label, 400, 400).id.clone();
        f.embed(&frame, &panel, 0).unwrap();
        f.embed(&button, &frame, 0).unwrap();
        (f, panel, frame, button, label)
    }

    #[test]
    fn embed_unembed_and_cycle_refusals() {
        let (mut f, panel, frame, button, label) = nested_form();
        assert_eq!(f.depth(&button), 2);
        assert_eq!(f.descendants(&panel), vec![frame.clone(), button.clone()]);
        assert!(f.is_descendant_of(&button, &panel));
        assert!(!f.is_descendant_of(&panel, &button));
        // Cycle: Panel into its own descendant, and into itself.
        let err = f.embed(&panel, &frame, 0).unwrap_err();
        assert!(err.contains("own child"), "{err}");
        assert!(f.embed(&panel, &panel, 0).is_err());
        // Non-container parent refused.
        let err = f.embed(&label, &button, 0).unwrap_err();
        assert!(
            err.contains("only Panel, Frame, Tabs, HBox, VBox and Splitter"),
            "{err}"
        );
        // Already embedded there: no-op, not an error.
        assert_eq!(f.embed(&button, &frame, 0), Ok(false));
        // Un-embed keeps absolute position.
        assert_eq!(f.unembed(&button), Ok(true));
        let c = f.control(&button).unwrap();
        assert_eq!((c.x, c.y, c.parent.as_deref()), (140, 160, None));
        assert_eq!(f.unembed(&button), Ok(false));
        assert!(f.validate().is_ok());
    }

    #[test]
    fn children_move_with_parent_locked_child_stays() {
        let (mut f, panel, frame, button, _label) = nested_form();
        f.move_control(&panel, 150, 130);
        assert_eq!(
            (f.control(&frame).unwrap().x, f.control(&frame).unwrap().y),
            (170, 150)
        );
        assert_eq!(
            (f.control(&button).unwrap().x, f.control(&button).unwrap().y),
            (190, 190)
        );
        // Locked child subtree stays put when parent moves.
        f.control_mut(&frame).unwrap().locked = true;
        f.move_control(&panel, 100, 100);
        assert_eq!(f.control(&frame).unwrap().x, 170);
        assert_eq!(
            f.control(&button).unwrap().x,
            190,
            "grandchild stays with locked parent"
        );
        // Relative position is the codegen offset (the
        // locked period changed the offset, and moving the
        // parent again preserves the new one).
        f.control_mut(&frame).unwrap().locked = false;
        f.move_control(&panel, 100, 100);
        assert_eq!(f.relative_position(&frame), (70, 50));
    }

    #[test]
    fn clip_rect_and_effective_visibility() {
        let (mut f, panel, _frame, button, _label) = nested_form();
        // Button sticking out of the Panel's right/bottom.
        f.control_mut(&button).unwrap().x = 280;
        f.control_mut(&button).unwrap().y = 240;
        // Panel is (100,100,200x150): visible part 20x10.
        assert_eq!(f.visible_rect(&button), Some((280, 240, 20, 10)));
        // Fully outside the container: clipped away.
        f.control_mut(&button).unwrap().x = 400;
        assert_eq!(f.visible_rect(&button), None);
        // Hidden parent hides the subtree.
        f.control_mut(&button).unwrap().x = 140;
        f.control_mut(&panel).unwrap().visible = false;
        assert!(!f.is_effectively_visible(&button));
        assert_eq!(f.visible_rect(&button), None);
        assert_eq!(intersect_rect((0, 0, 10, 10), (20, 20, 5, 5)), None);
        assert_eq!(
            intersect_rect((0, 0, 10, 10), (5, 5, 10, 10)),
            Some((5, 5, 5, 5))
        );
    }

    #[test]
    fn tabs_children_live_on_pages() {
        let mut f = Form::new("FMain", 640, 480);
        let tabs = f.add_control(ControlKind::Tabs, 50, 50).id.clone();
        let first = f.add_control(ControlKind::Button, 70, 100).id.clone();
        let second = f.add_control(ControlKind::Label, 70, 100).id.clone();
        f.embed(&first, &tabs, 0).unwrap();
        f.embed(&second, &tabs, 1).unwrap();
        assert!(f.is_effectively_visible(&first));
        assert!(
            !f.is_effectively_visible(&second),
            "page 2 hidden while page 1 selected"
        );
        f.control_mut(&tabs).unwrap().selected = 1;
        assert!(!f.is_effectively_visible(&first));
        assert!(f.is_effectively_visible(&second));
        assert_eq!(f.set_tab_page(&first, 1), Ok(true));
        assert!(f.set_tab_page(&first, 5).is_err());
        assert!(f.validate().is_ok());
    }

    #[test]
    fn delete_and_duplicate_subtree() {
        let (mut f, panel, frame, button, label) = nested_form();
        // Duplicate the Panel: whole subtree, fresh ids/names,
        // children point at the copies, relative layout kept.
        let copy_panel = f.duplicate_control(&panel).unwrap();
        assert_eq!(f.controls.len(), 7);
        let copies = f.descendants(&copy_panel);
        assert_eq!(copies.len(), 2);
        let copy_frame = f.children_of(&copy_panel)[0].id.clone();
        let copy_button = f.children_of(&copy_frame)[0].id.clone();
        assert_ne!(copy_button, button);
        assert_eq!(f.control(&copy_panel).unwrap().name, "Panel2");
        assert_eq!(f.control(&copy_button).unwrap().name, "Button2");
        assert_eq!(f.relative_position(&copy_button), (20, 40));
        assert_eq!(f.control(&copy_panel).unwrap().parent, None);
        // Duplicating a child keeps it in the same parent.
        let copy_child = f.duplicate_control(&button).unwrap();
        assert_eq!(
            f.control(&copy_child).unwrap().parent.as_deref(),
            Some(frame.as_str())
        );
        // Delete the original Panel: children go with it.
        let removed = f.remove_subtree(&panel);
        assert_eq!(
            removed.len(),
            4,
            "panel + frame + button + duplicated child"
        );
        assert!(f.control(&frame).is_none() && f.control(&button).is_none());
        assert!(f.control(&label).is_some() && f.control(&copy_panel).is_some());
        assert!(f.validate().is_ok());
    }

    #[test]
    fn paste_remaps_parent_links() {
        let (f, panel, _frame, button, _label) = nested_form();
        let subtree = f.subtree_ids(&panel);
        let sources: Vec<Control> = f
            .controls
            .iter()
            .filter(|c| subtree.contains(&c.id))
            .cloned()
            .collect();
        let mut g = f.clone();
        let roots = g.paste_controls(&sources);
        assert_eq!(roots.len(), 1);
        assert_eq!(g.descendants(&roots[0]).len(), 2);
        assert!(g.validate().is_ok());
        // Pasting a lone child lands it on the form.
        let lone = vec![f.control(&button).unwrap().clone()];
        let roots = g.paste_controls(&lone);
        assert_eq!(g.control(&roots[0]).unwrap().parent, None);
    }

    #[test]
    fn drop_outcome_embed_unembed_refused() {
        let (mut f, panel, frame, button, label) = nested_form();
        // Loose label dropped onto the Panel embeds; onto
        // the Frame (innermost) embeds there instead.
        assert_eq!(
            f.drop_outcome_at(&label, 110.0, 110.0),
            DropOutcome::Embed {
                parent: panel.clone(),
                page: 0
            }
        );
        assert_eq!(
            f.drop_outcome_at(&label, 130.0, 130.0),
            DropOutcome::Embed {
                parent: frame.clone(),
                page: 0
            }
        );
        // Button dropped inside its own parent: keep.
        assert_eq!(f.drop_outcome_at(&button, 150.0, 170.0), DropOutcome::Keep);
        // Button dropped on empty form: un-embed.
        assert_eq!(
            f.drop_outcome_at(&button, 500.0, 60.0),
            DropOutcome::Unembed
        );
        // Panel dropped onto its own child Frame: refused.
        match f.drop_outcome_at(&panel, 130.0, 130.0) {
            DropOutcome::Refused(reason) => assert!(reason.contains("own child"), "{reason}"),
            other => panic!("expected refusal, got {other:?}"),
        }
        // Locked container refuses embed; locked parent
        // refuses un-embed.
        f.control_mut(&panel).unwrap().locked = true;
        match f.drop_outcome_at(&label, 110.0, 110.0) {
            DropOutcome::Refused(reason) => assert!(reason.contains("locked"), "{reason}"),
            other => panic!("expected refusal, got {other:?}"),
        }
        match f.drop_outcome_at(&frame, 500.0, 60.0) {
            DropOutcome::Refused(reason) => assert!(reason.contains("locked"), "{reason}"),
            other => panic!("expected refusal, got {other:?}"),
        }
        // Apply path logs plain words.
        f.control_mut(&panel).unwrap().locked = false;
        let outcome = f.drop_outcome_at(&label, 110.0, 110.0);
        let log = f.apply_drop_outcome(&label, &outcome).unwrap();
        assert!(log.contains("Embedded Label1 in Panel1"), "{log}");
    }

    #[test]
    fn hierarchy_order_nests_and_never_drops() {
        let (mut f, panel, frame, button, label) = nested_form();
        assert_eq!(
            f.hierarchy_order(),
            vec![
                (panel.clone(), 0),
                (frame.clone(), 1),
                (button.clone(), 2),
                (label.clone(), 0),
            ]
        );
        // Hand-edited cycle: validation flags it, hierarchy
        // still lists everyone, walks terminate.
        f.control_mut(&panel).unwrap().parent = Some(button.clone());
        assert!(f.validate().is_err());
        assert_eq!(f.hierarchy_order().len(), 4);
        assert!(!f.descendants(&panel).is_empty());
    }

    #[test]
    fn nested_json_round_trip_and_old_json_defaults() {
        let (f, _panel, _frame, _button, _label) = nested_form();
        let json = f.to_json().unwrap();
        assert!(json.contains("\"parent\""), "{json}");
        assert_eq!(Form::from_json(&json).unwrap(), f);
        // Pre-container JSON: no parent field at all.
        let old = r##"{
            "name": "FMain", "width": 640, "height": 480,
            "controls": [{
                "id": "c1", "kind": "Panel", "name": "Panel1",
                "text": "", "x": 10, "y": 10, "w": 200, "h": 150,
                "visible": true, "enabled": true,
                "bg": "#2E2E2E", "fg": "#FFFFFF"
            }],
            "next_id": 2
        }"##;
        let loaded = Form::from_json(old).unwrap();
        assert_eq!(loaded.controls[0].parent, None);
        assert_eq!(loaded.controls[0].tab_page, 0);
        // Re-saving an unembedded control adds no parent churn.
        assert!(!loaded.to_json().unwrap().contains("\"parent\""));
    }

    #[test]
    fn colour_hex_rgb_hsv_round_trips_and_invalid() {
        assert_eq!(parse_hex_color("#3E88FF"), Some((0x3E, 0x88, 0xFF)));
        assert_eq!(parse_hex_color("3e88ff"), Some((0x3E, 0x88, 0xFF)));
        assert_eq!(parse_hex_color("#38F"), Some((0x33, 0x88, 0xFF)));
        for bad in [
            "", "#", "#12", "#12345", "#1234567", "#GGGGGG", "blue", "#3E88FZ",
        ] {
            assert_eq!(parse_hex_color(bad), None, "{bad}");
        }
        assert_eq!(format_hex_color(0x3E, 0x88, 0xFF), "#3E88FF");
        assert_eq!(format_hex_color(0, 0, 0), "#000000");
        // HSV round trip within rounding for a spread of colours.
        for (r, g, b) in [
            (255, 0, 0),
            (0, 255, 0),
            (0, 0, 255),
            (62, 136, 255),
            (128, 128, 128),
            (0, 0, 0),
            (255, 255, 255),
            (229, 72, 77),
            (48, 164, 108),
        ] {
            let (h, sat, v) = rgb_to_hsv(r, g, b);
            let back = hsv_to_rgb(h, sat, v);
            assert!(
                (back.0 as i32 - r as i32).abs() <= 1,
                "{r},{g},{b} -> {back:?}"
            );
            assert!(
                (back.1 as i32 - g as i32).abs() <= 1,
                "{r},{g},{b} -> {back:?}"
            );
            assert!(
                (back.2 as i32 - b as i32).abs() <= 1,
                "{r},{g},{b} -> {back:?}"
            );
        }
        assert_eq!(rgb_to_hsv(255, 0, 0), (0.0, 1.0, 1.0));
        assert_eq!(hsv_to_rgb(360.0, 1.0, 1.0), (255, 0, 0)); // hue wraps
        assert_eq!(hsv_to_rgb(-120.0, 2.0, 2.0), (0, 0, 255)); // clamps
    }

    #[test]
    fn items_ops_and_stored_path() {
        let mut items = vec!["One".to_string(), "Item3".to_string()];
        assert_eq!(items_add(&mut items), 2);
        assert_eq!(items[2], "Item4"); // Item3 taken, first free wins
        assert!(items_move(&mut items, 2, -1));
        assert_eq!(items, vec!["One", "Item4", "Item3"]);
        assert!(!items_move(&mut items, 0, -1)); // edge: refused
        assert!(!items_move(&mut items, 9, 1));
        assert!(items_remove(&mut items, 1));
        assert!(!items_remove(&mut items, 9));
        assert_eq!(items, vec!["One", "Item3"]);
        use std::path::Path;
        assert_eq!(
            stored_path_for(Path::new("/proj/assets/icon.png"), Some(Path::new("/proj"))),
            "assets/icon.png"
        );
        assert_eq!(
            stored_path_for(Path::new("/else/icon.png"), Some(Path::new("/proj"))),
            "/else/icon.png"
        );
        assert_eq!(stored_path_for(Path::new("/a/b.png"), None), "/a/b.png");
    }

    #[test]
    fn font_fields_default_inherit_and_round_trip() {
        let mut f = Form::new("FMain", 640, 480);
        let id = f.add_control(ControlKind::Label, 10, 10).id.clone();
        // Defaults: no font keys in JSON (no churn for old forms).
        let json = f.to_json().unwrap();
        assert!(!json.contains("font_"), "{json}");
        assert!(f.effective_font(f.control(&id).unwrap()).is_default());
        // Form font inherits; control fields win per-field.
        f.font_family = "DejaVu Sans".into();
        f.font_size = 16;
        f.font_bold = true;
        let eff = f.effective_font(f.control(&id).unwrap());
        assert_eq!(
            (eff.family.as_str(), eff.size, eff.bold, eff.italic),
            ("DejaVu Sans", 16, true, false)
        );
        f.control_mut(&id).unwrap().font_size = 20;
        f.control_mut(&id).unwrap().font_italic = true;
        let eff = f.effective_font(f.control(&id).unwrap());
        assert_eq!((eff.size, eff.bold, eff.italic), (20, true, true));
        let back = Form::from_json(&f.to_json().unwrap()).unwrap();
        assert_eq!(back, f);
        assert!(ControlKind::Label.has_font() && !ControlKind::Image.has_font());
    }

    #[test]
    fn tab_order_defaults_to_creation_order_focusable_only() {
        let mut f = Form::new("FMain", 640, 480);
        let b = f.add_control(ControlKind::Button, 10, 10).id.clone();
        let label = f.add_control(ControlKind::Label, 10, 60).id.clone();
        let text = f.add_control(ControlKind::TextBox, 10, 100).id.clone();
        let timer = f.add_control(ControlKind::Timer, 10, 150).id.clone();
        // Creation order, Label/Timer excluded.
        assert_eq!(f.tab_order(), vec![b.clone(), text.clone()]);
        assert_eq!(f.tab_position(&b), Some(1));
        assert_eq!(f.tab_position(&text), Some(2));
        assert_eq!(f.tab_position(&label), None);
        assert_eq!(f.tab_position(&timer), None);
        // No tab_index in the JSON until the editor moves one:
        // older files load and re-save without churn.
        assert!(!f.to_json().unwrap().contains("tab_index"));
        // Move TextBox earlier: indices materialise, order flips.
        assert!(f.move_tab_order(&text, -1));
        assert_eq!(f.tab_order(), vec![text.clone(), b.clone()]);
        assert_eq!(f.control(&text).unwrap().tab_index, Some(0));
        assert_eq!(f.control(&b).unwrap().tab_index, Some(1));
        // Ends and non-focusable refuse (caller logs the reason).
        assert!(!f.move_tab_order(&text, -1));
        assert!(!f.move_tab_order(&b, 1));
        assert!(!f.move_tab_order(&label, 1));
        assert!(!f.move_tab_order("nope", 1));
        // A fresh control appends; a duplicate appends too
        // (never two controls at one position).
        let check = f.add_control(ControlKind::CheckBox, 10, 200).id.clone();
        assert_eq!(f.tab_order(), vec![text.clone(), b.clone(), check]);
        let copy = f.duplicate_control(&text).unwrap();
        assert_eq!(f.tab_position(&copy), Some(4));
        assert_eq!(f.control(&copy).unwrap().tab_index, None);
        // Round-trip keeps the explicit order.
        let back = Form::from_json(&f.to_json().unwrap()).unwrap();
        assert_eq!(back.tab_order(), f.tab_order());
        // Z-order moves no longer disturb an explicit order.
        let mut g = f.clone();
        g.bring_to_front(&text);
        assert_eq!(g.tab_order(), f.tab_order());
    }

    #[test]
    fn gambas_properties_round_trip_old_json_and_duplicate() {
        // Old form (no new keys) loads with defaults and
        // re-saves without the new keys (no churn).
        let old = r##"{"name":"FMain","width":640,"height":480,"controls":[
            {"id":"c1","kind":"Button","name":"Button1","text":"Go","x":1,"y":2,
             "w":120,"h":36,"visible":true,"enabled":true,"bg":"#3E88FF","fg":"#FFFFFF"}
        ],"next_id":2}"##;
        let loaded = Form::from_json(old).unwrap();
        let c = &loaded.controls[0];
        assert_eq!(c.tooltip, "");
        assert_eq!(c.tag, "");
        assert_eq!(c.border, BorderStyle::None);
        assert_eq!(c.shortcut, "");
        assert_eq!(c.arrangement, Arrangement::None);
        assert_eq!((c.spacing, c.padding), (0, 0));
        let json = loaded.to_json().unwrap();
        for key in [
            "tooltip",
            "tag",
            "border",
            "shortcut",
            "arrangement",
            "spacing",
            "padding",
        ] {
            assert!(!json.contains(key), "{key} churned old file: {json}");
        }
        // Authored values round-trip; duplicate/paste carry them.
        let mut f = Form::new("FMain", 640, 480);
        let id = f.add_control(ControlKind::Button, 10, 10).id.clone();
        {
            let c = f.control_mut(&id).unwrap();
            c.tooltip = "Save it".into();
            c.tag = "row-7".into();
            c.border = BorderStyle::Sunken;
            c.shortcut = "Ctrl+S".into();
        }
        let back = Form::from_json(&f.to_json().unwrap()).unwrap();
        assert_eq!(back.controls[0].tooltip, "Save it");
        assert_eq!(back.controls[0].tag, "row-7");
        assert_eq!(back.controls[0].border, BorderStyle::Sunken);
        assert_eq!(back.controls[0].shortcut, "Ctrl+S");
        let copy = f.duplicate_control(&id).unwrap();
        let copy = f.control(&copy).unwrap();
        assert_eq!(copy.tooltip, "Save it");
        assert_eq!(copy.tag, "row-7");
        assert_eq!(copy.border, BorderStyle::Sunken);
        assert_eq!(copy.shortcut, "Ctrl+S");
        let pasted = f.paste_controls(&[f.controls[0].clone()]);
        assert_eq!(f.control(&pasted[0]).unwrap().tag, "row-7");
    }

    #[test]
    fn property_warnings_and_arrangement_reflow() {
        let mut f = Form::new("FMain", 640, 480);
        let panel = f.add_control(ControlKind::Panel, 20, 20).id.clone();
        let a = f.add_control(ControlKind::Button, 200, 200).id.clone();
        let b = f.add_control(ControlKind::Label, 300, 300).id.clone();
        f.embed(&a, &panel, 0).unwrap();
        f.embed(&b, &panel, 0).unwrap();
        {
            let p = f.control_mut(&panel).unwrap();
            p.arrangement = Arrangement::Vertical;
            p.spacing = 6;
            p.padding = 10;
            p.w = 300;
            p.h = 300;
        }
        assert!(f.apply_arrangement(&panel));
        let (ax, ay, ah) = {
            let c = f.control(&a).unwrap();
            (c.x, c.y, c.h as i32)
        };
        assert_eq!((ax, ay), (30, 30), "padding inset");
        let bc = f.control(&b).unwrap();
        assert_eq!((bc.x, bc.y), (30, 30 + ah + 6), "spacing flow");
        assert!(!f.apply_arrangement(&panel), "already flowed");
        // Warnings: invalid, non-Button, duplicate, Tabs arrangement.
        f.control_mut(&a).unwrap().shortcut = "Ctrl+S".into();
        let other = f.add_control(ControlKind::Button, 10, 400).id.clone();
        f.control_mut(&other).unwrap().shortcut = "Ctrl+S".into();
        f.control_mut(&b).unwrap().shortcut = "Banana+Q".into();
        let warnings = f.property_warnings();
        assert!(
            warnings.iter().any(|w| w.contains("duplicates")),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("invalid")),
            "{warnings:?}"
        );
        f.control_mut(&b).unwrap().shortcut = "Ctrl+L".into();
        let warnings = f.property_warnings();
        assert!(
            warnings.iter().any(|w| w.contains("only a Button")),
            "{warnings:?}"
        );
    }

    #[test]
    fn gap_batch2_helpers_layout_and_round_trip() {
        // Helpers: time, mask, value format, completion.
        assert_eq!(parse_time("09:30"), Some((9, 30, 0)));
        assert_eq!(parse_time("24:00"), None);
        assert_eq!(parse_time("9:30"), None);
        assert!(mask_matches("###-AA", "123-ab"));
        assert!(!mask_matches("###-AA", "12a-ab"));
        assert_eq!(mask_skeleton("###-AA"), "___-__");
        assert_eq!(format_value(1234.5, "#,##0.00"), "1,234.50");
        assert_eq!(format_value(42.0, "0%"), "42%");
        assert_eq!(format_value(-1.23456, "0.00"), "-1.23");
        let items = vec!["One".to_string(), "Ones".to_string(), "Two".to_string()];
        assert_eq!(combo_completions(&items, "one"), vec!["Ones".to_string()]);
        assert_eq!(combo_completions(&items, "").len(), 3);

        // Defaults + round-trip, old JSON without new fields.
        let mut f = Form::new("FMain", 900, 600);
        for kind in [
            ControlKind::DrawingArea,
            ControlKind::HBox,
            ControlKind::VBox,
            ControlKind::Splitter,
            ControlKind::Spring,
            ControlKind::ComboBox,
            ControlKind::ValueBox,
            ControlKind::MaskBox,
            ControlKind::TimeBox,
        ] {
            f.add_control(kind, 10, 10);
        }
        let json = f.to_json().unwrap();
        let back = Form::from_json(&json).unwrap();
        assert_eq!(back.controls.len(), 9);
        assert_eq!(back.controls[7].mask, "###-##-####");
        assert_eq!(back.controls[6].format, "#,##0.00");
        assert_eq!(back.controls[8].text, "12:00");
        // Strip new fields: still loads with defaults.
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        for control in value["controls"].as_array_mut().unwrap() {
            let object = control.as_object_mut().unwrap();
            object.remove("mask");
            object.remove("format");
            object.remove("ratio");
            object.remove("split_vertical");
        }
        let stripped = value.to_string();
        let old = Form::from_json(&stripped).unwrap();
        assert!(old.controls[7].mask.is_empty());

        // HBox reflow with Spring absorbing leftover.
        let mut f = Form::new("FMain", 900, 600);
        let hbox = f.add_control(ControlKind::HBox, 0, 0).id.clone();
        f.control_mut(&hbox).unwrap().w = 400;
        let a = f.add_control(ControlKind::Button, 0, 0).id.clone();
        let spring = f.add_control(ControlKind::Spring, 0, 0).id.clone();
        let b = f.add_control(ControlKind::Button, 0, 0).id.clone();
        for id in [&a, &spring, &b] {
            f.embed(id, &hbox, 0).unwrap();
        }
        assert!(f.apply_arrangement(&hbox));
        let spring_w = f.control(&spring).unwrap().w;
        assert!(spring_w > 80, "spring expanded: {spring_w}");
        assert_eq!(f.control(&a).unwrap().x, 8, "padding");
        assert!(f.control(&b).unwrap().x > f.control(&spring).unwrap().x);

        // Splitter panes by drop point + validate.
        let mut f = Form::new("FMain", 900, 600);
        let split = f.add_control(ControlKind::Splitter, 0, 0).id.clone();
        let btn = f.add_control(ControlKind::Button, 300, 10).id.clone();
        match f.drop_outcome_at(&btn, 300.0, 50.0) {
            DropOutcome::Embed { parent, page } => {
                assert_eq!(parent, split);
                assert_eq!(page, 1, "right of divider = pane 2");
            }
            other => panic!("{other:?}"),
        }
        f.embed(&btn, &split, 5).unwrap();
        assert_eq!(f.control(&btn).unwrap().tab_page, 1, "pane clamped");
        assert!(f.validate().is_ok(), "{:?}", f.validate());

        // Warnings visible, never silent.
        let mut f = Form::new("FMain", 640, 480);
        let t = f.add_control(ControlKind::TimeBox, 10, 10).id.clone();
        f.control_mut(&t).unwrap().text = "25:99".into();
        let m = f.add_control(ControlKind::MaskBox, 10, 60).id.clone();
        f.control_mut(&m).unwrap().text = "abc".into();
        let warnings = f.property_warnings();
        assert!(
            warnings.iter().any(|w| w.contains("not HH:MM")),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("does not match mask")),
            "{warnings:?}"
        );
    }

    #[test]
    fn gap_batch3_kinds_defaults_warnings_round_trip() {
        assert_eq!(ControlKind::ALL.len(), 50);
        let mut f = Form::new("FMain", 800, 600);
        for kind in [
            ControlKind::WebView,
            ControlKind::FileView,
            ControlKind::DirView,
            ControlKind::FontChooser,
            ControlKind::ColorChooser,
            ControlKind::Expander,
            ControlKind::IconView,
            ControlKind::URLLabel,
            ControlKind::LCDLabel,
            ControlKind::ButtonBox,
        ] {
            f.add_control(kind, 10, 10);
        }
        let web = f
            .controls
            .iter()
            .find(|c| c.kind == ControlKind::WebView)
            .unwrap();
        assert_eq!(web.url, "https://example.com");
        assert!(
            f.controls
                .iter()
                .find(|c| c.kind == ControlKind::Expander)
                .unwrap()
                .checked
        );
        assert!(ControlKind::Expander.is_container());
        let json = serde_json::to_string(&f).unwrap();
        let back: Form = serde_json::from_str(&json).unwrap();
        assert_eq!(back.controls.len(), 10);
        // Old form without url field loads.
        let old = json.replace(",\"url\":\"https://example.com\"", "");
        let back_old: Form = serde_json::from_str(&old).unwrap();
        assert!(back_old
            .controls
            .iter()
            .all(|c| c.url.is_empty() || c.kind == ControlKind::URLLabel));
        // Warnings: bad url + empty items.
        let id = f.controls[0].id.clone();
        f.control_mut(&id).unwrap().url = "example".into();
        let fid = f.controls[1].id.clone();
        f.control_mut(&fid).unwrap().items.clear();
        let warnings = f.property_warnings();
        assert!(
            warnings.iter().any(|w| w.contains("no http(s) scheme")),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("has no items")),
            "{warnings:?}"
        );
        // Groups cover all exactly once.
        let grouped: Vec<_> = ControlKind::ALL_TOOLS_GROUPS
            .iter()
            .flat_map(|(_, k)| k.iter().copied())
            .collect();
        assert_eq!(grouped.len(), 50);
    }
}
