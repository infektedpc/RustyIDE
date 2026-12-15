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
    // Toolbox expansion (Joel, 2026-12-12: "a lot more stuff in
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
        }
    }

    /// Every toolbox kind, in toolbox order (grouped by
    /// [`ControlKind::category`]).
    pub const ALL: [ControlKind; 19] = [
        ControlKind::Button,
        ControlKind::Label,
        ControlKind::TextBox,
        ControlKind::SearchBox,
        ControlKind::CheckBox,
        ControlKind::Toggler,
        ControlKind::RadioGroup,
        ControlKind::Dropdown,
        ControlKind::ListBox,
        ControlKind::Slider,
        ControlKind::SpinBox,
        ControlKind::ProgressBar,
        ControlKind::Spinner,
        ControlKind::Image,
        ControlKind::Divider,
        ControlKind::Panel,
        ControlKind::Frame,
        ControlKind::ScrollArea,
        ControlKind::Tabs,
    ];

    /// Toolbox category header this kind sits under.
    pub fn category(self) -> &'static str {
        match self {
            ControlKind::Button | ControlKind::Label => "Basic",
            ControlKind::TextBox | ControlKind::SearchBox => "Input",
            ControlKind::CheckBox
            | ControlKind::Toggler
            | ControlKind::RadioGroup
            | ControlKind::Dropdown
            | ControlKind::ListBox => "Choice",
            ControlKind::Slider | ControlKind::SpinBox => "Numeric",
            ControlKind::ProgressBar | ControlKind::Spinner => "Status",
            ControlKind::Image | ControlKind::Divider => "Display",
            ControlKind::Panel
            | ControlKind::Frame
            | ControlKind::ScrollArea
            | ControlKind::Tabs => "Containers",
        }
    }

    /// Small glyph shown before the toolbox label, so the
    /// nineteen items scan by shape as well as by name.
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
        }
    }

    /// Default item list for a fresh control of this kind
    /// (dropdown / radio / list options, tab page titles).
    pub fn default_items(self) -> Vec<String> {
        match self {
            ControlKind::Dropdown | ControlKind::RadioGroup | ControlKind::ListBox => {
                vec!["One".into(), "Two".into(), "Three".into()]
            }
            ControlKind::Tabs => vec!["First".into(), "Second".into()],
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
                | ControlKind::Tabs
        )
    }

    /// Whether this kind carries a numeric value + range.
    pub fn has_value(self) -> bool {
        matches!(
            self,
            ControlKind::Slider | ControlKind::ProgressBar | ControlKind::SpinBox
        )
    }

    /// Whether this kind carries a selected-item index.
    pub fn has_selected(self) -> bool {
        self.has_items()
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
        }
    }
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
            } else {
                0.0
            },
            min: 0.0,
            max: 100.0,
            step: 1.0,
            selected: 0,
            checked: false,
            path: String::new(),
            locked: false,
        }
    }

    /// The selected index clamped into the item list, or
    /// `None` when nothing is (or can be) selected.
    pub fn selected_index(&self) -> Option<usize> {
        if self.selected < 0 || self.items.is_empty() {
            None
        } else {
            Some((self.selected as usize).min(self.items.len() - 1))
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
}

/// Default background per control kind (Joel's Pluto palette).
pub fn default_bg(kind: ControlKind) -> String {
    match kind {
        ControlKind::Button => "#3E88FF".to_string(),
        ControlKind::Panel | ControlKind::Frame | ControlKind::ScrollArea | ControlKind::Tabs => {
            "#2E2E2E".to_string()
        }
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

/// Compact number for property fields: `50`, not `50.0`;
/// `0.5` stays `0.5`.
pub fn format_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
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
            next_id: 1,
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

    pub fn remove_control(&mut self, id: &str) -> bool {
        let before = self.controls.len();
        self.controls.retain(|c| c.id != id);
        self.controls.len() != before
    }

    /// Move a control, clamped so it stays on the form.
    pub fn move_control(&mut self, id: &str, x: i32, y: i32) -> bool {
        let (width, height) = (self.width, self.height);
        if let Some(c) = self.control_mut(id) {
            let (w, h) = (c.w, c.h);
            c.x = x.clamp(0, width.saturating_sub(w.min(width)) as i32);
            c.y = y.clamp(0, height.saturating_sub(h.min(height)) as i32);
            true
        } else {
            false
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
    /// be a trap). Handler stubs are NOT duplicated — the
    /// copy's name differs, so its handler is its own
    /// `<copy>_click`, created on double-click/Events.
    /// Returns the new control's id.
    pub fn duplicate_control(&mut self, id: &str) -> Option<String> {
        let source = self.control(id)?.clone();
        Some(self.insert_copy(source, 16, 16))
    }

    /// Paste copies of `sources` (internal clipboard),
    /// offset by (+16, +16) from their copied positions,
    /// fresh ids/names, unlocked. Returns the new ids in
    /// source order (z-order preserved: later sources land
    /// on top, as copied).
    pub fn paste_controls(&mut self, sources: &[Control]) -> Vec<String> {
        sources
            .iter()
            .map(|source| self.insert_copy(source.clone(), 16, 16))
            .collect()
    }

    fn insert_copy(&mut self, mut copy: Control, dx: i32, dy: i32) -> String {
        copy.name = self.unique_name_like(&copy.name.clone());
        copy.id = format!("c{}", self.next_id);
        self.next_id += 1;
        copy.locked = false;
        copy.x = (copy.x + dx).clamp(0, self.width.saturating_sub(copy.w.min(self.width)) as i32);
        copy.y = (copy.y + dy).clamp(
            0,
            self.height.saturating_sub(copy.h.min(self.height)) as i32,
        );
        let id = copy.id.clone();
        self.controls.push(copy);
        id
    }

    /// Z-order operations (Tier 1). Controls paint in Vec
    /// order, so later = on top. Each returns whether the
    /// order actually changed.
    pub fn bring_to_front(&mut self, id: &str) -> bool {
        let Some(pos) = self.controls.iter().position(|c| c.id == id) else {
            return false;
        };
        if pos + 1 == self.controls.len() {
            return false;
        }
        let control = self.controls.remove(pos);
        self.controls.push(control);
        true
    }

    pub fn send_to_back(&mut self, id: &str) -> bool {
        let Some(pos) = self.controls.iter().position(|c| c.id == id) else {
            return false;
        };
        if pos == 0 {
            return false;
        }
        let control = self.controls.remove(pos);
        self.controls.insert(0, control);
        true
    }

    pub fn bring_forward(&mut self, id: &str) -> bool {
        let Some(pos) = self.controls.iter().position(|c| c.id == id) else {
            return false;
        };
        if pos + 1 >= self.controls.len() {
            return false;
        }
        self.controls.swap(pos, pos + 1);
        true
    }

    pub fn send_backward(&mut self, id: &str) -> bool {
        let Some(pos) = self.controls.iter().position(|c| c.id == id) else {
            return false;
        };
        if pos == 0 {
            return false;
        }
        self.controls.swap(pos, pos - 1);
        true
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
    fn default_sizes_are_positive() {
        for kind in ControlKind::ALL {
            let (w, h) = kind.default_size();
            assert!(w > 0 && h > 0, "{kind:?}");
        }
    }

    #[test]
    fn toolbox_has_all_nineteen_kinds_grouped() {
        assert_eq!(ControlKind::ALL.len(), 19);
        let mut seen = std::collections::HashSet::new();
        for kind in ControlKind::ALL {
            assert!(seen.insert(kind.label()), "duplicate {}", kind.label());
            assert!(!kind.category().is_empty());
            assert!(!kind.glyph().is_empty());
        }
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
                "Containers"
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
}
