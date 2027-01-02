//! Toolkit code generation (GTK/Qt Stage 1, 2026-12-15):
//! the same flat designer form (`.form.json`) generates a
//! GTK 4 program (gtk4-rs, the GNOME template's binding) or
//! a Qt Quick window (QML, the KDE template's cxx-qt + QML
//! shape), alongside the existing libcosmic generator in
//! [`crate::codegen`]. Controls keep their designed absolute
//! positions (GTK `Fixed`, QML `x`/`y`).
//!
//! Honesty rules, same as the rest of codegen: a control with
//! no Stage 1 mapping is never silently dropped — it becomes
//! a visible placeholder naming the control, and the warning
//! is returned to the caller to log, as well as embedded in
//! the generated source. Container nesting is flattened onto
//! the form surface in Stage 1 (children keep absolute form
//! coordinates) and warned about; form menus are not
//! generated yet and are warned about. Compile proof needs
//! system GTK 4 / Qt 6 libraries the sandbox lacks, so the
//! tests prove syntax (syn parse for Rust) and mapping, and
//! the on-box build is the remaining proof.

use crate::codegen::{snake_ident, GENERATED_PROGRAM_MARKER};
use crate::form::{
    filter_globs, flatten_tree_nodes, format_value, mask_skeleton, parse_iso_date, parse_time,
    BorderStyle, Control, ControlKind, Form, SelectionMode,
};
use crate::project::ProjectKind;
use std::collections::HashSet;

/// Which GUI toolkit a generated form program targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toolkit {
    Cosmic,
    Gtk,
    Qt,
    /// tok-ui component (`.tui`) + tok-js handlers — the
    /// Tok family's own UI target (2026-12-16).
    /// Syntax/API per `tok-ui/SPEC.md` + `runtime/`:
    /// 30 flow-layout primitives, `id=` binding,
    /// `ui.on(id, "click", fn)` in the runtime prelude.
    TokUi,
}

impl Toolkit {
    pub fn from_project_kind(kind: ProjectKind) -> Toolkit {
        match kind {
            ProjectKind::Kde => Toolkit::Qt,
            ProjectKind::Gnome => Toolkit::Gtk,
            ProjectKind::TokUi => Toolkit::TokUi,
            _ => Toolkit::Cosmic,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Toolkit::Cosmic => "COSMIC (libcosmic)",
            Toolkit::Gtk => "GTK 4 (gtk4-rs)",
            Toolkit::Qt => "Qt 6 (cxx-qt + QML)",
            Toolkit::TokUi => "tok-ui (Tok + tok-js)",
        }
    }

    /// Short badge shown in the designer header / form tab
    /// row (2026-12-16: the project's GUI toolkit is
    /// automatic, Gambas-style — a GTK project's form is a
    /// GTK form and its Toolbox shows just GTK tools).
    pub fn badge_label(self) -> &'static str {
        match self {
            Toolkit::Cosmic => "COSMIC",
            Toolkit::Gtk => "GTK",
            Toolkit::Qt => "Qt",
            Toolkit::TokUi => crate::identity::TOK_UI_BADGE,
        }
    }

    /// Identity accent for badge/canvas/wizard chrome:
    /// the softer active/selected purple (state rule
    /// rule: active softer, hover vibrant, non-active
    /// greyed outline). Only tok-ui carries its own.
    pub fn identity_accent(self) -> Option<&'static str> {
        match self {
            Toolkit::TokUi => Some(crate::identity::TOK_UI_PURPLE),
            _ => None,
        }
    }

    /// Vibrant hover accent (state rule above).
    pub fn hover_accent(self) -> Option<&'static str> {
        match self {
            Toolkit::TokUi => Some(crate::identity::TOK_UI_HOVER_PURPLE),
            _ => None,
        }
    }

    /// Project kind that selects this toolkit (Project
    /// Properties GUI toolkit picker).
    pub fn project_kind(self) -> ProjectKind {
        match self {
            Toolkit::Cosmic => ProjectKind::Graphical,
            Toolkit::Gtk => ProjectKind::Gnome,
            Toolkit::Qt => ProjectKind::Kde,
            Toolkit::TokUi => ProjectKind::TokUi,
        }
    }

    /// True when this toolkit has a real mapping for the
    /// kind (placeholder-only kinds are unsupported and
    /// hidden from the Toolbox by default).
    pub fn supports(self, kind: ControlKind) -> bool {
        control_mapping(kind, self).is_some()
    }

    /// Why a kind is unsupported here, for the greyed
    /// All Tools row / designer warning. `None` = supported.
    pub fn unsupported_reason(self, kind: ControlKind) -> Option<String> {
        if self.supports(kind) {
            return None;
        }
        Some(match (self, kind) {
            (Toolkit::TokUi, ControlKind::TextArea) => {
                "tok-ui input is single-line (no multiline primitive yet) — Generate emits a named placeholder".to_string()
            }
            (Toolkit::TokUi, ControlKind::PasswordBox) => {
                "tok-ui input has no password masking — Generate emits a named placeholder rather than showing the secret".to_string()
            }
            (Toolkit::TokUi, ControlKind::SpinBox) => {
                "tok-ui has no numeric stepper primitive yet — Generate emits a named placeholder".to_string()
            }
            (Toolkit::TokUi, ControlKind::Dropdown) => {
                "tok-ui menu is a static item list, not a drop-down selector — Generate emits a named placeholder".to_string()
            }
            (Toolkit::TokUi, ControlKind::DateBox) => {
                "tok-ui has no calendar/date primitive yet — Generate emits a named placeholder".to_string()
            }
            (Toolkit::TokUi, ControlKind::ColorButton) => {
                "tok-ui has no colour picker primitive yet — Generate emits a named placeholder".to_string()
            }
            (Toolkit::TokUi, ControlKind::DrawingArea) => {
                "tok-ui has no custom-paint primitive yet — Generate emits a named placeholder".to_string()
            }
            (Toolkit::TokUi, ControlKind::Splitter) => {
                "tok-ui flow layout has no draggable split primitive yet — Generate emits a named placeholder".to_string()
            }
            (Toolkit::TokUi, ControlKind::MaskBox) => {
                "tok-ui input has no mask validation yet — Generate emits a named placeholder rather than accepting unmasked text".to_string()
            }
            (Toolkit::TokUi, ControlKind::FileChooser) => {
                "tok-ui has no file picker primitive yet (runtime services own files) — Generate emits a named placeholder".to_string()
            }
            (Toolkit::Qt, ControlKind::WebView) => {
                "Qt WebView needs QtWebEngine, which is not in the KDE template — Generate emits an external-open seam placeholder panel (address + Go opens the system browser and fires Load, COSMIC seam semantics), not an embedded page".to_string()
            }
            (Toolkit::TokUi, ControlKind::WebView) => {
                "tok-ui has no webview/browser primitive yet (the Pluto embed seam is COSMIC-only) — Generate emits a named placeholder".to_string()
            }
            (Toolkit::TokUi, ControlKind::FontChooser) => {
                "tok-ui has no font picker primitive yet (type is the fixed monospace scale) — Generate emits a named placeholder".to_string()
            }
            (Toolkit::TokUi, ControlKind::ColorChooser) => {
                "tok-ui has no colour picker primitive yet — Generate emits a named placeholder".to_string()
            }
            _ => format!("no {} mapping yet — Generate emits a named placeholder", self.badge_label()),
        })
    }

    /// Every kind with a real mapping for this toolkit, in
    /// toolbox order. COSMIC supports all.
    pub fn supported_kinds(self) -> Vec<ControlKind> {
        ControlKind::ALL
            .into_iter()
            .filter(|kind| self.supports(*kind))
            .collect()
    }

    /// Side-panel common kinds supported here (twelve on
    /// COSMIC/GTK/Qt; ten on tok-ui — TextArea/Dropdown
    /// have no primitive yet and hide).
    pub fn common_kinds(self) -> Vec<ControlKind> {
        ControlKind::COMMON
            .into_iter()
            .filter(|kind| self.supports(*kind))
            .collect()
    }
}

/// One All Tools row after toolkit filtering: the kind and
/// whether the project toolkit supports it (unsupported
/// rows only appear with Show unsupported on, greyed and
/// not placeable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolRow {
    pub kind: ControlKind,
    pub supported: bool,
}

/// All Tools groups for a project toolkit (
/// 2026-12-16: "shows you just gtk tools to lessen all the
/// mess"): only kinds with a real mapping, unless
/// `show_unsupported` reveals the rest greyed. Search
/// applies within the filtered set, same word matching as
/// [`ControlKind::all_tools_filtered`].
pub fn all_tools_for_toolkit(
    toolkit: Toolkit,
    query: &str,
    show_unsupported: bool,
) -> Vec<(&'static str, Vec<ToolRow>)> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(|word| word.to_lowercase())
        .collect();
    ControlKind::ALL_TOOLS_GROUPS
        .iter()
        .filter_map(|(group, kinds)| {
            let matched: Vec<ToolRow> = kinds
                .iter()
                .copied()
                .filter(|kind| show_unsupported || toolkit.supports(*kind))
                .filter(|kind| {
                    let haystack =
                        format!("{} {} {}", kind.label(), kind.description(), group).to_lowercase();
                    words.iter().all(|word| haystack.contains(word))
                })
                .map(|kind| ToolRow {
                    kind,
                    supported: toolkit.supports(kind),
                })
                .collect();
            (!matched.is_empty()).then_some((*group, matched))
        })
        .collect()
}

/// Designer warnings for controls already on the form that
/// the project toolkit cannot map: named, with the reason,
/// never silently removed (Generate placeholder-warns too).
pub fn form_unsupported_warnings(form: &Form, toolkit: Toolkit) -> Vec<String> {
    form.controls
        .iter()
        .filter_map(|control| {
            toolkit.unsupported_reason(control.kind).map(|reason| {
                format!(
                    "{} ({}) is not supported by {}: {reason}. It stays on the form; switch toolkit or replace it.",
                    control.name,
                    control.kind.label(),
                    toolkit.badge_label()
                )
            })
        })
        .collect()
}

/// Generated source plus the warnings the caller must surface
/// (unsupported controls, flattened nesting, menus).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedToolkitForm {
    pub code: String,
    pub warnings: Vec<String>,
}

/// The widget a control kind maps to per toolkit, or `None`
/// when Stage 1 has no mapping (placeholder + warning).
/// COSMIC entries name the libcosmic widget the existing
/// generator emits, so the table is the whole mapping in one
/// place.
pub fn control_mapping(kind: ControlKind, toolkit: Toolkit) -> Option<&'static str> {
    use ControlKind::*;
    Some(match (toolkit, kind) {
        // GTK 4 (gtk4-rs).
        (Toolkit::Gtk, Button) => "gtk4::Button",
        (Toolkit::Gtk, Label) => "gtk4::Label",
        (Toolkit::Gtk, TextBox) => "gtk4::Entry",
        (Toolkit::Gtk, SearchBox) => "gtk4::SearchEntry",
        (Toolkit::Gtk, TextArea) => "gtk4::TextView",
        (Toolkit::Gtk, PasswordBox) => "gtk4::PasswordEntry",
        (Toolkit::Gtk, CheckBox) => "gtk4::CheckButton",
        (Toolkit::Gtk, Toggler) => "gtk4::Switch",
        (Toolkit::Gtk, Slider) => "gtk4::Scale",
        (Toolkit::Gtk, SpinBox) => "gtk4::SpinButton",
        (Toolkit::Gtk, ProgressBar) => "gtk4::ProgressBar",
        (Toolkit::Gtk, Spinner) => "gtk4::Spinner",
        (Toolkit::Gtk, Image) => "gtk4::Picture",
        (Toolkit::Gtk, Divider) => "gtk4::Separator",
        (Toolkit::Gtk, Panel) => "gtk4::Frame (unlabelled)",
        (Toolkit::Gtk, Frame) => "gtk4::Frame",
        (Toolkit::Gtk, ScrollArea) => "gtk4::ScrolledWindow",
        (Toolkit::Gtk, Tabs) => "gtk4::Notebook",
        (Toolkit::Gtk, Dropdown) => "gtk4::DropDown",
        (Toolkit::Gtk, ListBox) => "gtk4::ListBox",
        (Toolkit::Gtk, RadioGroup) => "gtk4::CheckButton group in a Box",
        (Toolkit::Gtk, DateBox) => "gtk4::Calendar",
        (Toolkit::Gtk, ColorButton) => "gtk4::ColorDialogButton",
        (Toolkit::Gtk, Toolbar) => "gtk4::Box of Buttons",
        (Toolkit::Gtk, StatusBar) => "gtk4::Label (status text)",
        (Toolkit::Gtk, Timer) => "glib::timeout_add_local",
        (Toolkit::Gtk, DrawingArea) => "gtk4::DrawingArea",
        (Toolkit::Gtk, HBox) => "gtk4::Box (horizontal)",
        (Toolkit::Gtk, VBox) => "gtk4::Box (vertical)",
        (Toolkit::Gtk, Splitter) => "gtk4::Paned",
        (Toolkit::Gtk, Spring) => "gtk4::Label (expanding spacer)",
        (Toolkit::Gtk, ComboBox) => "gtk4::ComboBoxText (entry + completion)",
        (Toolkit::Gtk, ValueBox) => "gtk4::SpinButton (formatted)",
        (Toolkit::Gtk, GridView) => "gtk4::TreeView (grid model)",
        (Toolkit::Gtk, TreeView) => "gtk4::TreeView (tree model)",
        (Toolkit::Gtk, ListView) => "gtk4::TreeView (list model)",
        (Toolkit::Gtk, FileView) => "gtk4::ListBox in ScrolledWindow (authored items)",
        (Toolkit::Gtk, DirView) => "gtk4::TreeView (folder model)",
        (Toolkit::Gtk, FontChooser) => "gtk4::FontDialogButton",
        (Toolkit::Gtk, ColorChooser) => "gtk4::ColorDialogButton",
        (Toolkit::Gtk, Expander) => "gtk4::Expander",
        (Toolkit::Gtk, IconView) => "gtk4::IconView",
        (Toolkit::Gtk, URLLabel) => "gtk4::LinkButton",
        (Toolkit::Gtk, LCDLabel) => "gtk4::Label (monospace)",
        (Toolkit::Gtk, ButtonBox) => "gtk4::Box of Buttons",
        (Toolkit::Gtk, MenuButton) => "gtk4::MenuButton + Popover of Buttons",
        (Toolkit::Gtk, MaskBox) => "gtk4::Entry (mask-validated)",
        (Toolkit::Gtk, TimeBox) => "gtk4::Entry + \u{2212}/+ steppers (HH:MM)",
        (Toolkit::Gtk, FileChooser) => "gtk4::Button + FileDialog (async open)",
        (Toolkit::Gtk, WebView) => "webkit6::WebView",
        // Qt Quick Controls (QML).
        (Toolkit::Qt, Button) => "Button",
        (Toolkit::Qt, Label) => "Label",
        (Toolkit::Qt, TextBox) => "TextField",
        (Toolkit::Qt, SearchBox) => "TextField (search placeholder)",
        (Toolkit::Qt, TextArea) => "TextArea",
        (Toolkit::Qt, PasswordBox) => "TextField (Password echo)",
        (Toolkit::Qt, CheckBox) => "CheckBox",
        (Toolkit::Qt, Toggler) => "Switch",
        (Toolkit::Qt, Slider) => "Slider",
        (Toolkit::Qt, SpinBox) => "SpinBox",
        (Toolkit::Qt, ProgressBar) => "ProgressBar",
        (Toolkit::Qt, Spinner) => "BusyIndicator",
        (Toolkit::Qt, Image) => "Image",
        (Toolkit::Qt, Divider) => "Rectangle (divider)",
        (Toolkit::Qt, Panel) => "Pane",
        (Toolkit::Qt, Frame) => "Frame",
        (Toolkit::Qt, ScrollArea) => "ScrollView + TextArea",
        (Toolkit::Qt, Tabs) => "TabBar",
        (Toolkit::Qt, Dropdown) => "ComboBox",
        (Toolkit::Qt, ListBox) => "ListView",
        (Toolkit::Qt, RadioGroup) => "Column of RadioButtons",
        (Toolkit::Qt, ColorButton) => "Button + ColorDialog",
        (Toolkit::Qt, FileChooser) => "Button + FileDialog",
        (Toolkit::Qt, MenuButton) => "Button + Menu",
        (Toolkit::Qt, Toolbar) => "Row of Buttons",
        (Toolkit::Qt, StatusBar) => "Label (status text)",
        (Toolkit::Qt, Timer) => "Timer",
        (Toolkit::Qt, DrawingArea) => "Canvas",
        (Toolkit::Qt, HBox) => "RowLayout",
        (Toolkit::Qt, VBox) => "ColumnLayout",
        (Toolkit::Qt, Splitter) => "SplitView",
        (Toolkit::Qt, Spring) => "Item (Layout.fillWidth spacer)",
        (Toolkit::Qt, ComboBox) => "ComboBox (editable)",
        (Toolkit::Qt, ValueBox) => "SpinBox (formatted)",
        (Toolkit::Qt, MaskBox) => "TextField (inputMask)",
        (Toolkit::Qt, TimeBox) => "TextField (inputMask 99:99)",
        (Toolkit::Qt, GridView) => "TableView",
        (Toolkit::Qt, TreeView) => "ListView (tree delegate)",
        (Toolkit::Qt, ListView) => "ListView (column delegate)",
        (Toolkit::Qt, FileView) => "ListView (authored file items)",
        (Toolkit::Qt, DirView) => "ListView (authored folder items)",
        (Toolkit::Qt, FontChooser) => "Button + FontDialog",
        (Toolkit::Qt, ColorChooser) => "Button + ColorDialog",
        (Toolkit::Qt, Expander) => "Frame + toggle collapsible",
        (Toolkit::Qt, IconView) => "GridView",
        (Toolkit::Qt, URLLabel) => "Label (rich-text link)",
        (Toolkit::Qt, LCDLabel) => "Label (monospace)",
        (Toolkit::Qt, ButtonBox) => "DialogButtonBox",
        (Toolkit::Qt, DateBox) => "Button + Popup calendar (composed, no extra import)",
        // WebView needs QtWebEngine, which the KDE
        // template lacks (import + QtWebEngine::initialize
        // before QGuiApplication, neither exposed by
        // cxx-qt-lib) — still unmapped (49/50), but the
        // placeholder is a working external-open seam
        // panel, warned at generation.
        (Toolkit::Qt, WebView) => return None,
        // tok-ui primitives (SPEC.md, 30 primitives).
        // Flow layout only — no absolute x/y; codegen
        // groups controls into rows by designed y.
        (Toolkit::TokUi, Button) => "button",
        (Toolkit::TokUi, Label) => "label",
        (Toolkit::TokUi, TextBox) => "input",
        (Toolkit::TokUi, SearchBox) => "input (search placeholder)",
        (Toolkit::TokUi, CheckBox) => "toggle (checkbox as on/off toggle)",
        (Toolkit::TokUi, Toggler) => "toggle",
        (Toolkit::TokUi, Slider) => "slider (0-100)",
        (Toolkit::TokUi, ProgressBar) => "progress (0-100)",
        (Toolkit::TokUi, Spinner) => "spinner",
        (Toolkit::TokUi, Image) => "image (PPM/PAM src)",
        (Toolkit::TokUi, Divider) => "divider",
        (Toolkit::TokUi, Panel) => "panel",
        (Toolkit::TokUi, Frame) => "card + caption label",
        (Toolkit::TokUi, ScrollArea) => "scroll",
        (Toolkit::TokUi, Tabs) => "tabs + tab",
        (Toolkit::TokUi, ListBox) => "list + item (sel)",
        (Toolkit::TokUi, RadioGroup) => "list + item (sel, single choice)",
        (Toolkit::TokUi, MenuButton) => "menu + item",
        (Toolkit::TokUi, Toolbar) => "row of button",
        (Toolkit::TokUi, StatusBar) => "dock + label",
        (Toolkit::TokUi, Timer) => "setInterval (tok-js handler file)",
        (Toolkit::TokUi, HBox) => "row",
        (Toolkit::TokUi, VBox) => "col",
        (Toolkit::TokUi, Spring) => "spacer",
        (Toolkit::TokUi, ComboBox) => "input + list (completion items)",
        (Toolkit::TokUi, ValueBox) => "input (formatted value, no stepper)",
        (Toolkit::TokUi, TimeBox) => "input (HH:MM text, no picker)",
        (Toolkit::TokUi, GridView) => "grid of label (header bold)",
        (Toolkit::TokUi, TreeView) => "list + item (indented)",
        (Toolkit::TokUi, ListView) => "grid of label (header bold)",
        (Toolkit::TokUi, FileView) => "list + item (sel)",
        (Toolkit::TokUi, DirView) => "list + item (indented folders)",
        (Toolkit::TokUi, Expander) => "card + toggle (collapsible panel)",
        (Toolkit::TokUi, IconView) => "grid of button (icon)",
        (Toolkit::TokUi, URLLabel) => "label (link text + URL)",
        (Toolkit::TokUi, LCDLabel) => "label (bold readout)",
        (Toolkit::TokUi, ButtonBox) => "row of button",
        (Toolkit::TokUi, TextArea)
        | (Toolkit::TokUi, PasswordBox)
        | (Toolkit::TokUi, SpinBox)
        | (Toolkit::TokUi, Dropdown)
        | (Toolkit::TokUi, DateBox)
        | (Toolkit::TokUi, ColorButton)
        | (Toolkit::TokUi, DrawingArea)
        | (Toolkit::TokUi, Splitter)
        | (Toolkit::TokUi, MaskBox)
        | (Toolkit::TokUi, FileChooser)
        | (Toolkit::TokUi, WebView)
        | (Toolkit::TokUi, FontChooser)
        | (Toolkit::TokUi, ColorChooser) => return None,
        // COSMIC (existing generator; table completeness).
        // WebView is the Pluto embed seam: a placeholder
        // panel showing the URL, warned at generation.
        (Toolkit::Cosmic, WebView) => "libcosmic panel (Pluto embed seam placeholder)",
        (Toolkit::Cosmic, _) => "libcosmic widget (codegen.rs)",
    })
}

/// QML kinds whose generated element carries a `font`
/// property (Qt Quick Controls base). Composites
/// (Column/Row), Image, Rectangle divider, BusyIndicator
/// and Timer have none — warned, not faked.
fn qml_font_applies(kind: ControlKind) -> bool {
    use ControlKind::*;
    matches!(
        kind,
        Button
            | Label
            | TextBox
            | SearchBox
            | TextArea
            | PasswordBox
            | CheckBox
            | Toggler
            | Slider
            | SpinBox
            | ProgressBar
            | Panel
            | Frame
            | Tabs
            | Dropdown
            | StatusBar
            | ColorButton
            | FileChooser
            | MenuButton
            | DateBox
            | ComboBox
            | ValueBox
            | MaskBox
            | TimeBox
            | TreeView
            | ListView
            | WebView
            | FileView
            | DirView
            | FontChooser
            | ColorChooser
            | Expander
            | URLLabel
            | LCDLabel
            | ButtonBox
    )
}

/// Warnings for generating `form` for `toolkit`: unsupported
/// visible controls, flattened container nesting, and form
/// menus (not generated in Stage 1). Empty = clean mapping.
pub fn generation_warnings(form: &Form, toolkit: Toolkit) -> Vec<String> {
    let mut warnings = Vec::new();
    for control in form.controls.iter().filter(|c| c.visible) {
        if control_mapping(control.kind, toolkit).is_none() {
            warnings.push(format!(
                "{} ({}) has no {} mapping yet — generated as a visible placeholder, not dropped.",
                control.name,
                control.kind.label(),
                toolkit.label()
            ));
        }
        if control.parent.is_some() {
            warnings.push(format!(
                "{} is nested in a container — {} Stage 1 flattens nesting onto the form surface at its absolute position.",
                control.name,
                toolkit.label()
            ));
        }
    }
    // Gambas uniform properties: core warnings (invalid/
    // duplicate/unfireable shortcut, misplaced
    // arrangement) apply to every toolkit; then the
    // toolkit-specific limits, visible never silent.
    warnings.extend(form.property_warnings());
    for control in form.controls.iter().filter(|c| c.visible) {
        if !control.arrangement.is_none()
            && matches!(control.kind, ControlKind::Panel | ControlKind::Frame)
        {
            warnings.push(format!(
                "{} Arrangement {} is not generated for {} in Stage 1 — children keep absolute positions (COSMIC generates the row/column).",
                control.name,
                control.arrangement.label(),
                toolkit.label()
            ));
        }
        if c_is_data_view_none(control) {
            warnings.push(format!(
                "{} SelectionMode is None — rows do not select and the Select handler is not called.",
                control.name
            ));
        }
        match toolkit {
            // GTK wires a Button's Shortcut on the window
            // (see gtk_code) — no warning, COSMIC/Qt parity.
            Toolkit::Gtk => {}
            Toolkit::Qt => {
                if !control.border.is_none() {
                    warnings.push(format!(
                        "{} Border {} is not generated for Qt in Stage 1 — QML controls style their own background (COSMIC/GTK draw it).",
                        control.name,
                        control.border.label()
                    ));
                }
                if !form.effective_font(control).is_default() && !qml_font_applies(control.kind) {
                    warnings.push(format!(
                        "{} Font is not generated for Qt — {} has no font property in QML.",
                        control.name,
                        control.kind.label()
                    ));
                }
            }
            Toolkit::TokUi => {
                if !control.tooltip.trim().is_empty() {
                    warnings.push(format!(
                        "{} ToolTip is not generated for tok-ui — .tui has no tooltip prop yet; it stays in the .form.json.",
                        control.name
                    ));
                }
                if !control.tag.is_empty() {
                    warnings.push(format!(
                        "{} Tag is not generated for tok-ui — .tui has no tag prop; it stays in the .form.json.",
                        control.name
                    ));
                }
                if !control.border.is_none() {
                    warnings.push(format!(
                        "{} Border {} is not generated for tok-ui — primitives carry their own Pluto-palette chrome.",
                        control.name,
                        control.border.label()
                    ));
                }
                if control.parsed_shortcut().is_some() {
                    warnings.push(format!(
                        "{} Shortcut '{}' is not wired for tok-ui — the runtime binds click/input/key globally, no per-control shortcut yet.",
                        control.name, control.shortcut
                    ));
                }
                if !form.effective_font(control).is_default() {
                    warnings.push(format!(
                        "{} Font is not generated for tok-ui — type is the fixed monospace scale (14/18/12).",
                        control.name
                    ));
                }
                if matches!(control.kind, ControlKind::Slider | ControlKind::ProgressBar)
                    && (control.min != 0.0 || control.max != 100.0)
                {
                    warnings.push(format!(
                        "{} range {}..{} is scaled to tok-ui 0-100.",
                        control.name, control.min, control.max
                    ));
                }
                if control.kind == ControlKind::Image
                    && !control.path.is_empty()
                    && !control.path.to_lowercase().ends_with(".ppm")
                    && !control.path.to_lowercase().ends_with(".pam")
                {
                    warnings.push(format!(
                        "{} image '{}' is not PPM/PAM — tok-ui decodes only PPM/PAM at compile time; convert it first.",
                        control.name, control.path
                    ));
                }
                if control.kind == ControlKind::CheckBox {
                    warnings.push(format!(
                        "{} CheckBox generates as a tok-ui toggle (on/off switch look, same checked state).",
                        control.name
                    ));
                }
                if control.kind == ControlKind::ValueBox {
                    warnings.push(format!(
                        "{} ValueBox generates as a tok-ui input showing {} — no stepper or range validation in the runtime yet.",
                        control.name,
                        format_value(control.clamped_value(), &control.format)
                    ));
                }
                if control.kind == ControlKind::TimeBox {
                    warnings.push(format!(
                        "{} TimeBox generates as a tok-ui input with HH:MM text — no time picker or validation in the runtime yet.",
                        control.name
                    ));
                }
                if control.kind == ControlKind::ComboBox {
                    warnings.push(format!(
                        "{} ComboBox completion items generate as a static tok-ui list under the input — picking does not fill the entry yet.",
                        control.name
                    ));
                }
                if control.kind == ControlKind::URLLabel {
                    warnings.push(format!(
                        "{} URLLabel generates as a tok-ui label showing the link text and URL — clicking fires the Click handler but does not open {} yet.",
                        control.name,
                        if control.url.trim().is_empty() { "(no URL set)" } else { control.url.trim() }
                    ));
                }
                if matches!(control.kind, ControlKind::FileView | ControlKind::DirView) {
                    warnings.push(format!(
                        "{} generates as a tok-ui list of its authored items — the folder {} is shown, not read from disk, by the .tui.",
                        control.name,
                        if control.path.trim().is_empty() { "(unset)" } else { control.path.trim() }
                    ));
                }
            }
            Toolkit::Cosmic => {
                if control.kind == ControlKind::WebView {
                    warnings.push(format!(
                        "{} WebView generates as a Pluto embed seam placeholder panel showing {} — no live page is embedded yet; the Load handler receives the URL.",
                        control.name,
                        if control.url.trim().is_empty() { "(no URL set)" } else { control.url.trim() }
                    ));
                }
            }
        }
    }
    if toolkit == Toolkit::TokUi && form.controls.iter().any(|c| c.visible) {
        warnings.push(
            "tok-ui is flow layout (no absolute x/y): controls are grouped into rows by designed y, widths/heights kept where the primitive takes w/h — exact canvas positions are approximated."
                .to_string(),
        );
    }
    if !form.menus.is_empty() {
        warnings.push(format!(
            "Form menus ({} top-level) are not generated for {} in Stage 1 — the menu editor data stays in the .form.json.",
            form.menus.len(),
            toolkit.label()
        ));
    }
    warnings
}

fn c_is_data_view_none(control: &Control) -> bool {
    control.kind.is_data_view() && control.selection_mode == SelectionMode::None
}

fn unique(base: String, used: &mut HashSet<String>) -> String {
    if used.insert(base.clone()) {
        return base;
    }
    for n in 2.. {
        let candidate = format!("{base}_{n}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!()
}

/// Handler name per visible control, deduped in form order —
/// the same scheme `codegen::form_handler_stubs` uses, so
/// stub insertion into `src/main.rs` matches the calls.
fn handler_names(form: &Form) -> Vec<String> {
    let mut used = HashSet::new();
    form.controls
        .iter()
        // A Timer is non-visual: hiding its designer chip
        // must not stop it generating (COSMIC parity).
        .filter(|c| c.visible || c.kind.is_non_visual())
        .map(|c| {
            unique(
                format!(
                    "{}_{}",
                    snake_ident(&c.name),
                    snake_ident(crate::codegen::default_event_name(c.kind))
                ),
                &mut used,
            )
        })
        .collect()
}

fn visible_controls(form: &Form) -> Vec<&Control> {
    form.controls
        .iter()
        .filter(|c| c.visible || c.kind.is_non_visual())
        .collect()
}

fn form_title(form: &Form) -> &str {
    if form.title.trim().is_empty() {
        &form.name
    } else {
        &form.title
    }
}

fn warning_comments(warnings: &[String], prefix: &str) -> String {
    warnings
        .iter()
        .map(|w| format!("{prefix} WARNING: {w}\n"))
        .collect()
}

// ---------------------------------------------------------------- GTK

/// Standalone GTK 4 program (`src/bin/<form>.rs` shape):
/// `main`, the window, and handler definitions.
pub fn form_to_gtk_program(form: &Form) -> GeneratedToolkitForm {
    gtk_code(form, false)
}

/// GTK UI module (`src/<form>_ui.rs`): `pub fn run()`, calls
/// handlers in the crate root (`crate::button1_click()`), so
/// they live in user-owned `src/main.rs` like COSMIC.
pub fn form_to_gtk_ui_module(form: &Form) -> GeneratedToolkitForm {
    gtk_code(form, true)
}

/// True when generating `form` for GTK emits webkit6 code
/// (a visible WebView) — Run/Generate then ensure the
/// webkit6 dependency, which the GNOME template omits so
/// WebView-free projects need no WebKitGTK dev libraries.
pub fn form_needs_webkit6(form: &Form) -> bool {
    form.controls
        .iter()
        .any(|c| c.visible && c.kind == ControlKind::WebView)
}

fn gtk_code(form: &Form, ui_module: bool) -> GeneratedToolkitForm {
    let warnings = generation_warnings(form, Toolkit::Gtk);
    let handlers = handler_names(form);
    let call = |handler: &str| {
        if ui_module {
            format!("crate::{handler}")
        } else {
            handler.to_string()
        }
    };
    let mut body = String::new();
    let mut used = HashSet::new();
    // Timer runtime control (flag + start/stop/running),
    // collected with the same deduped var the body uses.
    let mut timer_fns = String::new();
    // MaskBox/TimeBox helpers, emitted once when an enabled
    // box needs them (same helpers COSMIC codegen emits).
    let mut entry_helpers = String::new();
    let visible = visible_controls(form);
    if visible
        .iter()
        .any(|c| c.kind == ControlKind::MaskBox && c.enabled)
    {
        entry_helpers.push_str(
            "/// MaskBox prefix check: `#` digit, `A` letter, `*` any\n\
             /// non-space, other mask chars literal. Typing that\n\
             /// breaks the mask is refused, never silently stored.\n\
             fn mask_prefix_ok(mask: &str, value: &str) -> bool {\n    \
             let mut mask_chars = mask.chars();\n    \
             for c in value.chars() {\n        \
             let Some(m) = mask_chars.next() else { return false };\n        \
             let ok = match m {\n            \
             '#' => c.is_ascii_digit(),\n            \
             'A' => c.is_ascii_alphabetic(),\n            \
             '*' => !c.is_whitespace(),\n            \
             literal => c == literal,\n        \
             };\n        \
             if !ok { return false; }\n    \
             }\n    \
             true\n\
             }\n\n",
        );
    }
    if visible
        .iter()
        .any(|c| c.kind == ControlKind::TimeBox && c.enabled)
    {
        entry_helpers.push_str(
            "/// TimeBox stepper: add minutes to an `HH:MM` time,\n\
             /// wrapping at midnight; unparseable text resets\n\
             /// to 12:00 first (Properties warns about it).\n\
             fn step_time(text: &str, minutes: i32) -> String {\n    \
             let mut parts = text.split(':');\n    \
             let parsed = (|| {\n        \
             let h: i32 = parts.next()?.parse().ok()?;\n        \
             let m: i32 = parts.next()?.parse().ok()?;\n        \
             ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)\n    \
             })();\n    \
             let total = (parsed.unwrap_or(720) + minutes).rem_euclid(1440);\n    \
             format!(\"{:02}:{:02}\", total / 60, total % 60)\n\
             }\n\n",
        );
    }
    // Gambas Font/Border for GTK ride one CSS provider:
    // a class per styled control (font-family/size/
    // weight/style, border frame). ToolTip is the real
    // gtk_widget_set_tooltip_text.
    let mut css_rules: Vec<String> = Vec::new();
    for (control, handler) in visible.iter().zip(&handlers) {
        let var = unique(snake_ident(&control.name), &mut used);
        if control.kind == ControlKind::Timer {
            let flag = format!("{}_RUNNING", var.to_uppercase());
            let handler_call = call(handler);
            timer_fns.push_str(&format!(
                "/// `{}` Timer running flag (designer Enabled = initial state).\n\
                 static {flag}: std::sync::atomic::AtomicBool =\
                 std::sync::atomic::AtomicBool::new(false);\n\
                 /// Start the `{}` Timer (no-op if already running).\n\
                 pub fn {var}_start() {{\n    \
                 if !{flag}.swap(true, std::sync::atomic::Ordering::Relaxed) {{\n        \
                 gtk4::glib::timeout_add_local(std::time::Duration::from_millis({}), || {{\n            \
                 if {flag}.load(std::sync::atomic::Ordering::Relaxed) {{ {handler_call}(); gtk4::glib::ControlFlow::Continue }} else {{ gtk4::glib::ControlFlow::Break }}\n        \
                 }});\n    \
                 }}\n}}\n\
                 /// Stop the `{}` Timer (takes effect at the next tick).\n\
                 pub fn {var}_stop() {{ {flag}.store(false, std::sync::atomic::Ordering::Relaxed); }}\n\
                 /// Whether the `{}` Timer is currently running.\n\
                 pub fn {var}_running() -> bool {{ {flag}.load(std::sync::atomic::Ordering::Relaxed) }}\n\n",
                control.name,
                control.name,
                control.effective_interval_ms(),
                control.name,
                control.name,
            ));
        }
        body.push_str(&gtk_widget(control, &var, &call(handler)));
        if control.kind != ControlKind::Timer {
            body.push_str(&format!(
                "    {var}.set_size_request({}, {});\n    fixed.put(&{var}, {}.0, {}.0);\n",
                control.w, control.h, control.x, control.y
            ));
            if !control.enabled {
                body.push_str(&format!("    {var}.set_sensitive(false);\n"));
            }
            if !control.tooltip.trim().is_empty() {
                body.push_str(&format!(
                    "    {var}.set_tooltip_text(Some({:?}));\n",
                    control.tooltip
                ));
            }
            let font = form.effective_font(control);
            let mut rule = String::new();
            if !font.family.trim().is_empty() {
                rule.push_str(&format!(
                    "font-family: {:?}; ",
                    font.family.trim().replace('"', "")
                ));
            }
            if font.size > 0 {
                rule.push_str(&format!("font-size: {}pt; ", font.size));
            }
            if font.bold {
                rule.push_str("font-weight: bold; ");
            }
            if font.italic {
                rule.push_str("font-style: italic; ");
            }
            match control.border {
                BorderStyle::None => {}
                BorderStyle::Plain => rule.push_str("border: 1px solid #808080; "),
                BorderStyle::Sunken => rule.push_str("border: 2px inset #808080; "),
                BorderStyle::Raised => rule.push_str("border: 2px outset #808080; "),
            }
            if !rule.is_empty() {
                let class = format!("rustide-{var}");
                css_rules.push(format!(".{class} {{ {rule}}}"));
                body.push_str(&format!("    {var}.add_css_class({class:?});\n"));
            }
        }
    }
    if !css_rules.is_empty() {
        let css = css_rules.join("\n");
        body = format!(
            "    // Gambas Font/Border properties as GTK CSS.\n    \
             let provider = gtk4::CssProvider::new();\n    \
             provider.load_from_data({css:?});\n    \
             gtk4::style_context_add_provider_for_display(\n        \
             &gtk4::gdk::Display::default().expect(\"display\"),\n        \
             &provider,\n        \
             gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,\n    \
             );\n{body}"
        );
    }
    // Gambas Tag property as data (same shape as COSMIC).
    let tags: Vec<String> = form
        .controls
        .iter()
        .filter(|c| !c.tag.is_empty())
        .map(|c| format!("({:?}, {:?})", c.name, c.tag))
        .collect();
    let tags_const = if tags.is_empty() {
        String::new()
    } else {
        format!(
            "/// Gambas Tag property per control (Properties > Tag).\n#[allow(dead_code)]\nconst CONTROL_TAGS: &[(&str, &str)] = &[{}];\n\n",
            tags.join(", ")
        )
    };
    // FileChooser's picked-file path rides gio's FileExt;
    // import it only when an enabled chooser emits the
    // dialog closure, so other forms stay warning-free.
    let gio_import = if visible
        .iter()
        .any(|c| c.kind == ControlKind::FileChooser && c.enabled)
    {
        "use gtk4::gio::prelude::*;\n"
    } else {
        ""
    };
    // WebView's load_uri / connect_load_changed ride
    // webkit6's prelude; import it only when a visible
    // WebView emits them, so other forms neither warn
    // nor need the webkit6 dependency at all.
    let webkit_import = if form_needs_webkit6(form) {
        "use webkit6::prelude::*;\n"
    } else {
        ""
    };
    let webkit_note = if form_needs_webkit6(form) {
        "//! WebView needs the webkit6 crate + system WebKitGTK 6 dev libraries (`libwebkitgtk-6.0-dev`).\n"
    } else {
        ""
    };
    // Gambas Shortcut property for GTK: a Button's shortcut
    // fires its Click from anywhere in the window (COSMIC/
    // Qt parity), via one EventControllerKey on the window.
    // Claim order mirrors Form::property_warnings exactly —
    // enabled menu items claim first (menus themselves are
    // not generated for GTK yet, warned above), then enabled
    // Buttons in form order; a duplicate, disabled, or
    // non-Button shortcut never wires (the warning says so).
    // A hidden Button still claims (it is not generated, so
    // it cannot fire, and a visible duplicate stays silent
    // exactly as warned).
    let mut claimed: Vec<crate::form::Shortcut> = Vec::new();
    for menu in &form.menus {
        fn claim(items: &[crate::form::MenuItem], claimed: &mut Vec<crate::form::Shortcut>) {
            for item in items {
                if item.enabled {
                    if let Some(shortcut) = item.parsed_shortcut() {
                        claimed.push(shortcut);
                    }
                }
                claim(&item.children, claimed);
            }
        }
        claim(&menu.items, &mut claimed);
    }
    let mut shortcut_arms = String::new();
    for control in &form.controls {
        if control.kind != ControlKind::Button || !control.enabled {
            continue;
        }
        let Some(shortcut) = control.parsed_shortcut() else {
            continue;
        };
        if claimed.contains(&shortcut) {
            continue;
        }
        claimed.push(shortcut.clone());
        if !control.visible {
            continue;
        }
        let Some(handler) = visible
            .iter()
            .zip(&handlers)
            .find(|(c, _)| c.id == control.id)
            .map(|(_, handler)| call(handler))
        else {
            continue;
        };
        let mut mods: Vec<&str> = Vec::new();
        if shortcut.ctrl {
            mods.push("gtk4::gdk::ModifierType::CONTROL_MASK");
        }
        if shortcut.alt {
            mods.push("gtk4::gdk::ModifierType::ALT_MASK");
        }
        if shortcut.shift {
            mods.push("gtk4::gdk::ModifierType::SHIFT_MASK");
        }
        if shortcut.super_key {
            mods.push("gtk4::gdk::ModifierType::SUPER_MASK");
        }
        let mods = if mods.is_empty() {
            "gtk4::gdk::ModifierType::empty()".to_string()
        } else {
            mods.join(" | ")
        };
        // Named keys compare against the gdk keysym
        // constants; a single character compares against the
        // keyval's unicode, case-insensitively (Ctrl+s and
        // Ctrl+S are the same authored shortcut).
        let key_test = if shortcut.is_named_key() {
            let names: &[&str] = match shortcut.key.as_str() {
                "Escape" => &["Escape"],
                "Enter" => &["Return", "KP_Enter"],
                "Tab" => &["Tab"],
                "Space" => &["space"],
                "Backspace" => &["BackSpace"],
                "Delete" => &["Delete"],
                "Insert" => &["Insert"],
                "Home" => &["Home"],
                "End" => &["End"],
                "PageUp" => &["Page_Up"],
                "PageDown" => &["Page_Down"],
                "ArrowUp" => &["Up"],
                "ArrowDown" => &["Down"],
                "ArrowLeft" => &["Left"],
                "ArrowRight" => &["Right"],
                // F1..F24: the authored spelling is the
                // gdk keysym spelling.
                _ => &[],
            };
            if names.is_empty() {
                format!("keyval == gtk4::gdk::Key::{}", shortcut.key)
            } else {
                names
                    .iter()
                    .map(|name| format!("keyval == gtk4::gdk::Key::{name}"))
                    .collect::<Vec<_>>()
                    .join(" || ")
            }
        } else {
            let ch = shortcut.key.chars().next().unwrap_or('?');
            format!("matches!(keyval.to_unicode(), Some(c) if c.eq_ignore_ascii_case(&{ch:?}))")
        };
        shortcut_arms.push_str(&format!(
            "        // {} Shortcut property — {}\n        if mods == {mods} && ({key_test}) {{ {handler}(); return gtk4::glib::Propagation::Stop; }}\n",
            control.name,
            shortcut.format()
        ));
    }
    let shortcut_setup = if shortcut_arms.is_empty() {
        String::new()
    } else {
        format!(
            "    // Button Shortcut properties fire their Click\n    // window-wide; modifiers must match exactly (caps/\n    // num lock state is masked out before comparing).\n    {{\n        let keys = gtk4::EventControllerKey::new();\n        keys.connect_key_pressed(|_, keyval, _, state| {{\n            let mods = state & (gtk4::gdk::ModifierType::CONTROL_MASK | gtk4::gdk::ModifierType::ALT_MASK | gtk4::gdk::ModifierType::SHIFT_MASK | gtk4::gdk::ModifierType::SUPER_MASK);\n{shortcut_arms}            gtk4::glib::Propagation::Proceed\n        }});\n        window.add_controller(keys);\n    }}\n"
        )
    };
    let app_id = format!("com.example.{}", snake_ident(&form.name));
    let entry = if ui_module {
        format!(
            "pub fn run() -> gtk4::glib::ExitCode {{\n    let app = Application::builder().application_id({app_id:?}).build();\n    app.connect_activate(build_ui);\n    app.run()\n}}\n"
        )
    } else {
        format!(
            "fn main() -> gtk4::glib::ExitCode {{\n    let app = Application::builder().application_id({app_id:?}).build();\n    app.connect_activate(build_ui);\n    app.run()\n}}\n"
        )
    };
    let stubs = if ui_module {
        String::new()
    } else {
        let mut stubs = String::new();
        for stub in crate::codegen::form_handler_stubs(form) {
            // Menu stubs are not called by Stage 1 GTK code;
            // control stubs only, matched by handler name.
            if handlers.contains(&stub.0) {
                stubs.push_str(&stub.1);
                stubs.push('\n');
            }
        }
        stubs
    };
    let code = format!(
        "//! {marker} {form_name} for GTK 4 — do not edit; the designer regenerates it.\n\
         //! Build needs system GTK 4 dev libraries (`libgtk-4-dev`).\n{webkit_note}{warnings}\n\
         use gtk4::prelude::*;\n{gio_import}{webkit_import}\
         use gtk4::{{Application, ApplicationWindow, Box as GtkBox, Button, Calendar, CellRendererText, CheckButton, ColorDialog, ColorDialogButton, ComboBoxText, DrawingArea, DropDown, Entry, EntryCompletion, Expander, FileDialog, FileFilter, Fixed, FontDialog, FontDialogButton, Frame, GestureClick, HeaderBar, IconView, Label, LinkButton, ListBox, ListStore, MenuButton, Notebook, Orientation, Paned, PasswordEntry, Picture, Popover, ProgressBar, Scale, ScrolledWindow, SearchEntry, Separator, SpinButton, Spinner, Switch, TextView, TreeStore, TreeView, TreeViewColumn}};\n\n\
         {tags_const}{timer_fns}{entry_helpers}{entry}\n\
         fn build_ui(app: &Application) {{\n    let fixed = Fixed::new();\n{body}    let window = ApplicationWindow::builder().application(app).title({title:?}).default_width({w}).default_height({h}).child(&fixed).build();\n    window.set_titlebar(Some(&HeaderBar::new()));\n{shortcut_setup}    window.present();\n}}\n\n{stubs}",
        marker = GENERATED_PROGRAM_MARKER,
        form_name = form.name,
        warnings = warning_comments(&warnings, "//!"),
        title = form_title(form),
        w = form.width,
        h = form.height,
    );
    GeneratedToolkitForm { code, warnings }
}

fn gtk_widget(c: &Control, var: &str, handler: &str) -> String {
    use ControlKind::*;
    let text = &c.text;
    let connect = c.enabled;
    let mut s = String::new();
    match c.kind {
        Button => {
            s += &format!("    let {var} = Button::with_label({text:?});\n");
            if connect {
                s += &format!("    {var}.connect_clicked(|_| {handler}());\n");
            }
        }
        Label | StatusBar => {
            s += &format!(
                "    let {var} = Label::new(Some({text:?}));\n    {var}.set_xalign(0.0);\n"
            );
        }
        TextBox => {
            s += &format!("    let {var} = Entry::new();\n    {var}.set_text({text:?});\n");
            if connect {
                s += &format!("    {var}.connect_changed(|e| {handler}(e.text().as_str()));\n");
            }
        }
        SearchBox => {
            s += &format!(
                "    let {var} = SearchEntry::new();\n    {var}.set_placeholder_text(Some({text:?}));\n"
            );
            if connect {
                s += &format!(
                    "    {var}.connect_search_changed(|e| {handler}(e.text().as_str()));\n"
                );
            }
        }
        TextArea => {
            s += &format!(
                "    let {var} = TextView::new();\n    {var}.buffer().set_text({text:?});\n"
            );
            if connect {
                s += &format!(
                    "    {var}.buffer().connect_changed(|b| {handler}(&b.text(&b.start_iter(), &b.end_iter(), false)));\n"
                );
            }
        }
        PasswordBox => {
            s += &format!(
                "    let {var} = PasswordEntry::builder().show_peek_icon(true).placeholder_text({:?}).build();\n",
                if c.placeholder.is_empty() { "Password" } else { &c.placeholder }
            );
            if connect {
                s += &format!("    {var}.connect_changed(|e| {handler}(e.text().as_str()));\n");
            }
        }
        CheckBox => {
            s += &format!(
                "    let {var} = CheckButton::with_label({text:?});\n    {var}.set_active({});\n",
                c.checked
            );
            if connect {
                s += &format!("    {var}.connect_toggled(|b| {handler}(b.is_active()));\n");
            }
        }
        Toggler => {
            s += &format!(
                "    let {var} = Switch::new();\n    {var}.set_active({});\n",
                c.checked
            );
            if connect {
                s += &format!("    {var}.connect_active_notify(|sw| {handler}(sw.is_active()));\n");
            }
        }
        Slider => {
            s += &format!(
                "    let {var} = Scale::with_range(Orientation::Horizontal, {:?}, {:?}, 1.0);\n    {var}.set_value({:?});\n",
                c.min,
                c.max.max(c.min + 1.0),
                c.clamped_value()
            );
            if connect {
                s += &format!(
                    "    {var}.connect_value_changed(|sc| {handler}(sc.value() as f32));\n"
                );
            }
        }
        SpinBox => {
            s += &format!(
                "    let {var} = SpinButton::with_range({:?}, {:?}, {:?});\n    {var}.set_value({:?});\n",
                c.min,
                c.max.max(c.min + 1.0),
                if c.step > 0.0 { c.step } else { 1.0 },
                c.clamped_value()
            );
            if connect {
                s += &format!("    {var}.connect_value_changed(|sp| {handler}(sp.value()));\n");
            }
        }
        ProgressBar => {
            let fraction = if c.max > c.min {
                ((c.clamped_value() - c.min) / (c.max - c.min)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            s += &format!(
                "    let {var} = ProgressBar::new();\n    {var}.set_fraction({fraction:?});\n"
            );
        }
        Spinner => s += &format!("    let {var} = Spinner::new();\n    {var}.start();\n"),
        Image => {
            if c.path.is_empty() {
                s += &format!("    let {var} = Picture::new();\n");
            } else {
                s += &format!("    let {var} = Picture::for_filename({:?});\n", c.path);
            }
        }
        Divider => s += &format!("    let {var} = Separator::new(Orientation::Horizontal);\n"),
        Panel => s += &format!("    let {var} = Frame::new(None);\n"),
        Frame => s += &format!("    let {var} = Frame::new(Some({text:?}));\n"),
        ScrollArea => {
            s += &format!(
                "    let {var} = ScrolledWindow::new();\n    {var}.set_child(Some(&Label::new(Some({text:?}))));\n"
            );
        }
        Tabs => {
            s += &format!("    let {var} = Notebook::new();\n");
            for (i, item) in c.items.iter().enumerate() {
                let page = c.page_texts.get(i).map(String::as_str).unwrap_or("");
                s += &format!(
                    "    {var}.append_page(&Label::new(Some({page:?})), Some(&Label::new(Some({item:?}))));\n"
                );
            }
            if let Some(sel) = c.selected_index() {
                s += &format!("    {var}.set_current_page(Some({sel}));\n");
            }
            if connect {
                s += &format!(
                    "    {var}.connect_switch_page(|_, _, page| {handler}(page as usize));\n"
                );
            }
        }
        Dropdown => {
            let items: Vec<String> = c.items.iter().map(|i| format!("{i:?}")).collect();
            s += &format!(
                "    let {var} = DropDown::from_strings(&[{}]);\n",
                items.join(", ")
            );
            if let Some(sel) = c.selected_index() {
                s += &format!("    {var}.set_selected({sel});\n");
            }
            if connect {
                s += &format!(
                    "    {var}.connect_selected_notify(|d| {handler}(d.selected() as usize));\n"
                );
            }
        }
        ListBox => {
            s += &format!("    let {var} = ListBox::new();\n");
            for item in &c.items {
                s += &format!("    {var}.append(&Label::new(Some({item:?})));\n");
            }
            if connect {
                s += &format!(
                    "    {var}.connect_row_selected(|_, row| if let Some(row) = row {{ {handler}(row.index() as usize); }});\n"
                );
            }
        }
        RadioGroup => {
            s += &format!("    let {var} = GtkBox::new(Orientation::Vertical, 4);\n");
            for (i, item) in c.items.iter().enumerate() {
                let radio = format!("{var}_radio_{i}");
                s += &format!("    let {radio} = CheckButton::with_label({item:?});\n");
                if i > 0 {
                    s += &format!("    {radio}.set_group(Some(&{var}_radio_0));\n");
                }
                if c.selected_index() == Some(i) {
                    s += &format!("    {radio}.set_active(true);\n");
                }
                if connect {
                    s += &format!(
                        "    {radio}.connect_toggled(|b| if b.is_active() {{ {handler}({i}); }});\n"
                    );
                }
                s += &format!("    {var}.append(&{radio});\n");
            }
        }
        DateBox => {
            s += &format!("    let {var} = Calendar::new();\n");
            // Authored date first, handler second: selecting
            // the initial day must not fire Change at startup
            // (COSMIC opens on the authored date too).
            match parse_iso_date(&c.text) {
                Some((year, month, day)) => {
                    s += &format!(
                        "    if let Ok(date) = gtk4::glib::DateTime::from_local({year}, {month}, {day}, 0, 0, 0.0) {{ {var}.select_day(&date); }}\n"
                    );
                }
                None if !c.text.trim().is_empty() => {
                    s += &format!(
                        "    // NOTE: authored date {:?} is not YYYY-MM-DD — calendar opens on today.\n",
                        c.text.trim()
                    );
                }
                None => {}
            }
            if connect {
                s += &format!(
                    "    {var}.connect_day_selected(|cal| {handler}(cal.date().format(\"%Y-%m-%d\").map(|d| d.to_string()).as_deref().unwrap_or(\"\")));\n"
                );
            }
        }
        ColorButton => {
            s += &format!("    let {var} = ColorDialogButton::new(Some(ColorDialog::new()));\n");
            if connect {
                s += &format!(
                    "    {var}.connect_rgba_notify(|b| {{ let rgba = b.rgba(); {handler}(&format!(\"#{{:02X}}{{:02X}}{{:02X}}\", (rgba.red() * 255.0) as u8, (rgba.green() * 255.0) as u8, (rgba.blue() * 255.0) as u8)); }});\n"
                );
            }
        }
        Toolbar => {
            s += &format!("    let {var} = GtkBox::new(Orientation::Horizontal, 4);\n");
            for (i, item) in c.items.iter().enumerate() {
                let btn = format!("{var}_item_{i}");
                s += &format!("    let {btn} = Button::with_label({item:?});\n");
                if connect {
                    s += &format!("    {btn}.connect_clicked(|_| {handler}({i}));\n");
                }
                s += &format!("    {var}.append(&{btn});\n");
            }
        }
        Timer => {
            // Runtime start/stop lives in the flag + fns
            // gtk_code emits; here we only honour the
            // designer Enabled initial state.
            if c.enabled {
                s += &format!("    {var}_start();\n");
            } else {
                s += &format!(
                    "    // NOTE: Timer `{}` is disabled in the designer — starts stopped; call {var}_start() to run it.\n",
                    c.name
                );
            }
        }
        GridView | ListView => {
            // Real gtk4 TreeView over a ListStore of
            // string columns, in a ScrolledWindow.
            let types = vec!["String::static_type()"; c.columns.len().max(1)].join(", ");
            s += &format!("    let {var}_store = ListStore::new(&[{types}]);\n");
            for row in &c.rows {
                let cells = (0..c.columns.len().max(1))
                    .map(|col| {
                        format!(
                            "({col}, &{:?})",
                            row.get(col).map(String::as_str).unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                s += &format!("    {var}_store.insert_with_values(None, &[{cells}]);\n");
            }
            s += &format!("    let {var}_view = TreeView::with_model(&{var}_store);\n");
            s += &format!("    {var}_view.set_headers_visible({});\n", c.show_header);
            for (col, title) in c.columns.iter().enumerate() {
                s += &format!(
                    "    {{ let column = TreeViewColumn::new(); column.set_title({title:?}); let renderer = CellRendererText::new(); column.pack_start(&renderer, true); column.add_attribute(&renderer, \"text\", {col}); {var}_view.append_column(&column); }}\n"
                );
            }
            let mode = match c.selection_mode {
                SelectionMode::Single => "gtk4::SelectionMode::Single",
                SelectionMode::Multiple => "gtk4::SelectionMode::Multiple",
                SelectionMode::None => "gtk4::SelectionMode::None",
            };
            s += &format!("    {var}_view.selection().set_mode({mode});\n");
            if let Some(sel) = c.selected_index() {
                if c.selection_mode != SelectionMode::None {
                    s += &format!(
                        "    {var}_view.selection().select_path(&gtk4::TreePath::from_indices(&[{sel}]));\n"
                    );
                }
            }
            if connect && c.selection_mode != SelectionMode::None {
                s += &format!(
                    "    {var}_view.selection().connect_changed(|selection| if let Some((model, iter)) = selection.selected() {{ {handler}(model.path(&iter).indices()[0] as usize); }});\n"
                );
                s += &format!(
                    "    {var}_view.connect_row_activated(|_, path, _| println!(\"{{}} Activate: {{}}\", {:?}, path.indices()[0]));\n",
                    c.name
                );
            }
            s += &format!(
                "    let {var} = ScrolledWindow::new();\n    {var}.set_child(Some(&{var}_view));\n"
            );
        }
        TreeView => {
            // Real gtk4 TreeView over a TreeStore;
            // parents inserted before children so each
            // iter is in scope for its children.
            s += &format!("    let {var}_store = TreeStore::new(&[String::static_type()]);\n");
            fn emit_nodes(
                s: &mut String,
                var: &str,
                nodes: &[crate::form::TreeNode],
                parent: Option<&str>,
                counter: &mut usize,
            ) {
                for node in nodes {
                    let iter = format!("{var}_iter_{}", *counter);
                    *counter += 1;
                    let parent_arg = parent
                        .map(|p| format!("Some(&{p})"))
                        .unwrap_or_else(|| "None".to_string());
                    s.push_str(&format!(
                        "    let {iter} = {var}_store.insert_with_values({parent_arg}, None, &[(0, &{:?})]);\n",
                        node.label
                    ));
                    emit_nodes(s, var, &node.children, Some(&iter), counter);
                }
            }
            let mut counter = 0usize;
            emit_nodes(&mut s, var, &c.nodes, None, &mut counter);
            s += &format!("    let {var}_view = TreeView::with_model(&{var}_store);\n");
            s += &format!("    {var}_view.set_headers_visible({});\n", c.show_header);
            if c.show_header {
                s += &format!(
                    "    {{ let column = TreeViewColumn::new(); column.set_title({:?}); let renderer = CellRendererText::new(); column.pack_start(&renderer, true); column.add_attribute(&renderer, \"text\", 0); {var}_view.append_column(&column); }}\n",
                    if c.text.is_empty() { "Name" } else { &c.text }
                );
            } else {
                s += &format!(
                    "    {{ let column = TreeViewColumn::new(); let renderer = CellRendererText::new(); column.pack_start(&renderer, true); column.add_attribute(&renderer, \"text\", 0); {var}_view.append_column(&column); }}\n"
                );
            }
            let mode = match c.selection_mode {
                SelectionMode::Single => "gtk4::SelectionMode::Single",
                SelectionMode::Multiple => "gtk4::SelectionMode::Multiple",
                SelectionMode::None => "gtk4::SelectionMode::None",
            };
            s += &format!("    {var}_view.selection().set_mode({mode});\n");
            // Expand authored-open root nodes (nested
            // paths are sibling-indexed in GTK; roots
            // are exact, deeper state opens with them).
            for (index, node) in c.nodes.iter().enumerate() {
                if !node.children.is_empty() && node.expanded {
                    s += &format!(
                        "    {var}_view.expand_row(&gtk4::TreePath::from_indices(&[{index}]), true);\n"
                    );
                }
            }
            if connect && c.selection_mode != SelectionMode::None {
                s += &format!(
                    "    {var}_view.selection().connect_changed(|selection| if let Some((model, iter)) = selection.selected() {{ {handler}(model.path(&iter).indices()[0] as usize); }});\n"
                );
                s += &format!(
                    "    {var}_view.connect_row_expanded(|_, _, path| println!(\"{{}} Expand: {{}}\", {:?}, path.indices()[0]));\n",
                    c.name
                );
                s += &format!(
                    "    {var}_view.connect_row_collapsed(|_, _, path| println!(\"{{}} Collapse: {{}}\", {:?}, path.indices()[0]));\n",
                    c.name
                );
            }
            s += &format!(
                "    let {var} = ScrolledWindow::new();\n    {var}.set_child(Some(&{var}_view));\n"
            );
        }
        DrawingArea => {
            let (r, g, b) = crate::form::parse_hex_color(&c.bg)
                .map(|(r, g, b)| (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0))
                .unwrap_or((0.18, 0.18, 0.18));
            s += &format!("    let {var} = DrawingArea::new();\n");
            s += &format!(
                "    {var}.set_draw_func(|_, cr, width, height| {{ cr.set_source_rgb({r:?}, {g:?}, {b:?}); let _ = cr.paint(); cr.set_source_rgb(0.8118, 0.4902, 1.0); cr.set_line_width(2.0); cr.rectangle(1.0, 1.0, width as f64 - 2.0, height as f64 - 2.0); let _ = cr.stroke(); cr.move_to(0.0, 0.0); cr.line_to(width as f64, height as f64); let _ = cr.stroke(); }});\n"
            );
            if connect {
                s += &format!(
                    "    {{ let gesture = GestureClick::new(); gesture.connect_pressed(|_, _, _, _| {handler}()); {var}.add_controller(gesture); }}\n"
                );
            }
        }
        HBox | VBox => {
            let orientation = if c.kind == HBox {
                "Orientation::Horizontal"
            } else {
                "Orientation::Vertical"
            };
            s += &format!(
                "    let {var} = GtkBox::new({orientation}, {});\n",
                c.spacing
            );
        }
        Splitter => {
            let orientation = if c.split_vertical {
                "Orientation::Vertical"
            } else {
                "Orientation::Horizontal"
            };
            let extent = if c.split_vertical { c.h } else { c.w };
            let position = (extent as f64 * c.ratio.clamp(0.05, 0.95)).round() as i32;
            s += &format!("    let {var} = Paned::new({orientation});\n");
            s += &format!("    {var}.set_start_child(Some(&Frame::new(None)));\n");
            s += &format!("    {var}.set_end_child(Some(&Frame::new(None)));\n");
            s += &format!("    {var}.set_position({position});\n");
            if connect {
                s += &format!(
                    "    {var}.connect_position_notify(|paned| {handler}(paned.position() as f64 / {extent}.0));\n"
                );
            }
        }
        Spring => {
            s += &format!(
                "    let {var} = Label::new(None);\n    {var}.set_hexpand(true);\n    {var}.set_vexpand(true);\n"
            );
        }
        ComboBox => {
            s += &format!("    let {var} = ComboBoxText::new_with_entry();\n");
            for item in &c.items {
                s += &format!("    {var}.append_text({item:?});\n");
            }
            s += "    { let store = ListStore::new(&[String::static_type()]);\n";
            for item in &c.items {
                s += &format!("      store.insert_with_values(None, &[(0, &{item:?})]);\n");
            }
            s += &format!(
                "      let completion = EntryCompletion::new(); completion.set_model(Some(&store)); completion.set_text_column(0); if let Some(entry) = {var}.first_child().and_downcast::<Entry>() {{ entry.set_text({text:?}); entry.set_completion(Some(&completion)); }} }}\n"
            );
            if connect {
                s += &format!(
                    "    {var}.connect_changed(|combo| {handler}(combo.active_text().as_deref().unwrap_or(\"\")));\n"
                );
            }
        }
        ValueBox => {
            let decimals = c
                .format
                .split('.')
                .nth(1)
                .map(|tail| {
                    tail.chars()
                        .take_while(|ch| *ch == '0' || *ch == '#')
                        .count()
                })
                .unwrap_or(0);
            s += &format!(
                "    let {var} = SpinButton::with_range({:?}, {:?}, {:?});\n    {var}.set_digits({decimals} as u32);\n    {var}.set_value({:?});\n",
                c.min,
                c.max.max(c.min + 1.0),
                if c.step > 0.0 { c.step } else { 1.0 },
                c.clamped_value()
            );
            if connect {
                s += &format!("    {var}.connect_value_changed(|sp| {handler}(sp.value()));\n");
            }
        }

        FileView => {
            // Authored file items for the folder in
            // `path` (shown in the tooltip/comment; the
            // generated program does not read the disk).
            s += &format!(
                "    // {} FileView: authored items for folder {:?}\n",
                c.name, c.path
            );
            s += &format!("    let {var}_list = ListBox::new();\n");
            for item in &c.items {
                s += &format!("    {var}_list.append(&Label::new(Some({item:?})));\n");
            }
            if let Some(sel) = c.selected_index() {
                if c.selection_mode != SelectionMode::None {
                    s += &format!(
                        "    if let Some(row) = {var}_list.row_at_index({sel}) {{ {var}_list.select_row(Some(&row)); }}\n"
                    );
                }
            }
            if connect && c.selection_mode != SelectionMode::None {
                s += &format!(
                    "    {var}_list.connect_row_selected(|_, row| if let Some(row) = row {{ {handler}(row.index() as usize); }});\n"
                );
            }
            s += &format!(
                "    let {var} = ScrolledWindow::new();\n    {var}.set_child(Some(&{var}_list));\n"
            );
        }
        DirView => {
            // Authored folder items as tree roots under
            // the `path` header; same TreeView shape as
            // TreeView, one string column.
            s += &format!("    let {var}_store = TreeStore::new(&[String::static_type()]);\n");
            for item in &c.items {
                s += &format!(
                    "    {var}_store.insert_with_values(None, None, &[(0, &{item:?})]);\n"
                );
            }
            s += &format!("    let {var}_view = TreeView::with_model(&{var}_store);\n");
            s += &format!(
                "    {{ let column = TreeViewColumn::new(); column.set_title({:?}); let renderer = CellRendererText::new(); column.pack_start(&renderer, true); column.add_attribute(&renderer, \"text\", 0); {var}_view.append_column(&column); }}\n",
                if c.path.is_empty() { "Folders" } else { &c.path }
            );
            let mode = match c.selection_mode {
                SelectionMode::Single => "gtk4::SelectionMode::Single",
                SelectionMode::Multiple => "gtk4::SelectionMode::Multiple",
                SelectionMode::None => "gtk4::SelectionMode::None",
            };
            s += &format!("    {var}_view.selection().set_mode({mode});\n");
            if let Some(sel) = c.selected_index() {
                if c.selection_mode != SelectionMode::None {
                    s += &format!(
                        "    {var}_view.selection().select_path(&gtk4::TreePath::from_indices(&[{sel}]));\n"
                    );
                }
            }
            if connect && c.selection_mode != SelectionMode::None {
                s += &format!(
                    "    {var}_view.selection().connect_changed(|selection| if let Some((model, iter)) = selection.selected() {{ {handler}(model.path(&iter).indices()[0] as usize); }});\n"
                );
            }
            s += &format!(
                "    let {var} = ScrolledWindow::new();\n    {var}.set_child(Some(&{var}_view));\n"
            );
        }
        FontChooser => {
            s += &format!("    let {var} = FontDialogButton::new(Some(FontDialog::new()));\n");
            let family = if c.font_family.trim().is_empty() {
                "Sans"
            } else {
                c.font_family.trim()
            };
            let size = if c.font_size > 0 { c.font_size } else { 12 };
            let style = match (c.font_bold, c.font_italic) {
                (true, true) => " Bold Italic",
                (true, false) => " Bold",
                (false, true) => " Italic",
                (false, false) => "",
            };
            s += &format!(
                "    {var}.set_font_desc(&gtk4::pango::FontDescription::from_string({:?}));\n",
                format!("{family}{style} {size}")
            );
            if connect {
                s += &format!(
                    "    {var}.connect_font_desc_notify(|b| if let Some(desc) = b.font_desc() {{ {handler}(&desc.to_string()); }});\n"
                );
            }
        }
        ColorChooser => {
            s += &format!("    let {var} = ColorDialogButton::new(Some(ColorDialog::new()));\n");
            if let Some((r, g, b)) = crate::form::parse_hex_color(&c.color) {
                s += &format!(
                    "    {var}.set_rgba(&gtk4::gdk::RGBA::new({:?}, {:?}, {:?}, 1.0));\n",
                    r as f32 / 255.0,
                    g as f32 / 255.0,
                    b as f32 / 255.0
                );
            }
            if connect {
                s += &format!(
                    "    {var}.connect_rgba_notify(|b| {{ let rgba = b.rgba(); {handler}(&format!(\"#{{:02X}}{{:02X}}{{:02X}}\", (rgba.red() * 255.0) as u8, (rgba.green() * 255.0) as u8, (rgba.blue() * 255.0) as u8)); }});\n"
                );
            }
        }
        Expander => {
            // Collapsible captioned container; nested
            // children flatten onto the form surface in
            // Stage 1 (warned), so the body is a label.
            s += &format!("    let {var} = Expander::new(Some({text:?}));\n");
            s += &format!("    {var}.set_expanded({});\n", c.checked);
            s += &format!(
                "    {var}.set_child(Some(&Label::new(Some({:?}))));\n",
                format!("{} (children keep absolute positions)", c.name)
            );
            if connect {
                s += &format!(
                    "    {var}.connect_expanded_notify(|e| {handler}(e.is_expanded()));\n"
                );
            }
        }
        IconView => {
            s += &format!("    let {var}_store = ListStore::new(&[String::static_type()]);\n");
            for item in &c.items {
                s += &format!("    {var}_store.insert_with_values(None, &[(0, &{item:?})]);\n");
            }
            s += &format!("    let {var} = IconView::with_model(&{var}_store);\n");
            s += &format!("    {var}.set_text_column(0);\n");
            let mode = match c.selection_mode {
                SelectionMode::Single => "gtk4::SelectionMode::Single",
                SelectionMode::Multiple => "gtk4::SelectionMode::Multiple",
                SelectionMode::None => "gtk4::SelectionMode::None",
            };
            s += &format!("    {var}.set_selection_mode({mode});\n");
            if let Some(sel) = c.selected_index() {
                if c.selection_mode != SelectionMode::None {
                    s += &format!(
                        "    {var}.select_path(&gtk4::TreePath::from_indices(&[{sel}]));\n"
                    );
                }
            }
            if connect && c.selection_mode != SelectionMode::None {
                s += &format!(
                    "    {var}.connect_selection_changed(|view| if let Some(path) = view.selected_items().first() {{ {handler}(path.indices()[0] as usize); }});\n"
                );
            }
        }
        URLLabel => {
            s += &format!(
                "    let {var} = LinkButton::with_label({:?}, Some({text:?}));\n",
                c.url
            );
            if connect {
                s += &format!("    {var}.connect_clicked(|_| {handler}());\n");
            }
        }
        LCDLabel => {
            s += &format!(
                "    let {var} = Label::new(Some({text:?}));\n    {var}.add_css_class(\"monospace\");\n    {var}.set_xalign(0.5);\n"
            );
            if connect {
                s += &format!(
                    "    {{ let gesture = GestureClick::new(); gesture.connect_pressed(|_, _, _, _| {handler}()); {var}.add_controller(gesture); }}\n"
                );
            }
        }
        ButtonBox => {
            s += &format!(
                "    let {var} = GtkBox::new(Orientation::Horizontal, {});\n",
                if c.spacing > 0 { c.spacing } else { 6 }
            );
            for (i, item) in c.items.iter().enumerate() {
                let btn = format!("{var}_item_{i}");
                s += &format!("    let {btn} = Button::with_label({item:?});\n");
                if connect {
                    s += &format!("    {btn}.connect_clicked(|_| {handler}({i}));\n");
                }
                s += &format!("    {var}.append(&{btn});\n");
            }
        }
        MenuButton => {
            // Real gtk4::MenuButton: label + arrow, items
            // as Buttons in a Popover; picking one fires
            // the handler with its 0-based index and closes
            // the popover (COSMIC/Qt handler shape).
            s += &format!("    let {var} = MenuButton::new();\n");
            s += &format!("    {var}.set_label(Some({text:?}));\n");
            s += &format!("    {var}.set_always_show_arrow(true);\n");
            s += &format!("    let {var}_menu = GtkBox::new(Orientation::Vertical, 2);\n");
            s += &format!("    let {var}_popover = Popover::new();\n");
            for (i, item) in c.items.iter().enumerate() {
                let btn = format!("{var}_item_{i}");
                s += &format!("    let {btn} = Button::with_label({item:?});\n");
                if connect {
                    s += &format!(
                        "    {{ let popover = {var}_popover.clone(); {btn}.connect_clicked(move |_| {{ {handler}({i}); popover.popdown(); }}); }}\n"
                    );
                }
                s += &format!("    {var}_menu.append(&{btn});\n");
            }
            if c.items.is_empty() {
                s += &format!("    {var}_menu.append(&Label::new(Some(\"(no menu items)\")));\n");
            }
            s += &format!("    {var}_popover.set_child(Some(&{var}_menu));\n");
            s += &format!("    {var}.set_popover(Some(&{var}_popover));\n");
        }
        MaskBox => {
            // Entry validated against the authored mask:
            // typing that breaks the mask reverts to the
            // last valid text and never reaches the handler
            // (COSMIC mask_prefix_ok semantics). The guard
            // stops the revert's own `changed` recursing.
            s += &format!("    let {var} = Entry::new();\n");
            s += &format!("    {var}.set_text({text:?});\n");
            s += &format!(
                "    {var}.set_placeholder_text(Some({:?}));\n",
                mask_skeleton(&c.mask)
            );
            if connect {
                s += &format!(
                    "    {{ let last = std::rc::Rc::new(std::cell::RefCell::new({text:?}.to_string())); let guard = std::rc::Rc::new(std::cell::Cell::new(false)); {var}.connect_changed(move |e| {{ if guard.get() {{ return; }} let value = e.text().to_string(); if mask_prefix_ok({:?}, &value) {{ if *last.borrow() != value {{ *last.borrow_mut() = value.clone(); {handler}(&value); }} }} else {{ guard.set(true); e.set_text(&last.borrow()); guard.set(false); }} }}); }}\n",
                    c.mask
                );
            }
        }
        TimeBox => {
            // HH:MM Entry plus \u{2212}/+ steppers stepping
            // 15 minutes, wrapping at midnight (COSMIC
            // step_time semantics); typing fires the
            // handler as typed. The guard keeps a stepper's
            // set_text from double-firing via `changed`.
            if parse_time(text).is_none() {
                s += &format!(
                    "    // NOTE: {} authored time {:?} is not HH:MM \u{2014} steppers reset to 12:00.\n",
                    c.name, text
                );
            }
            s += &format!("    let {var}_entry = Entry::new();\n");
            s += &format!("    {var}_entry.set_text({text:?});\n");
            s += &format!("    {var}_entry.set_placeholder_text(Some(\"HH:MM\"));\n");
            s += &format!("    {var}_entry.set_hexpand(true);\n");
            if connect {
                s += &format!(
                    "    let {var}_guard = std::rc::Rc::new(std::cell::Cell::new(false));\n"
                );
                s += &format!(
                    "    {{ let guard = {var}_guard.clone(); {var}_entry.connect_changed(move |e| if !guard.get() {{ {handler}(e.text().as_str()); }}); }}\n"
                );
            }
            for (suffix, label, minutes) in [("minus", "\u{2212}", -15), ("plus", "+", 15)] {
                let btn = format!("{var}_{suffix}");
                s += &format!("    let {btn} = Button::with_label({label:?});\n");
                if connect {
                    s += &format!(
                        "    {{ let entry = {var}_entry.clone(); let guard = {var}_guard.clone(); {btn}.connect_clicked(move |_| {{ let next = step_time(entry.text().as_str(), {minutes}); guard.set(true); entry.set_text(&next); guard.set(false); {handler}(&next); }}); }}\n"
                    );
                }
            }
            s += &format!("    let {var} = GtkBox::new(Orientation::Horizontal, 4);\n");
            s += &format!("    {var}.append(&{var}_entry);\n");
            s += &format!("    {var}.append(&{var}_minus);\n");
            s += &format!("    {var}.append(&{var}_plus);\n");
        }
        FileChooser => {
            // Button + chosen-path label (COSMIC shape);
            // pressing opens the real gtk4::FileDialog
            // async (open_future on the glib main loop).
            // Picking updates the label and fires Change
            // with the path; cancelling leaves both alone
            // and never calls the handler; other errors
            // print, never silent. Filter globs ride a
            // FileFilter, same filter_globs as COSMIC.
            let label = if c.path.is_empty() {
                "(no file chosen)".to_string()
            } else {
                c.path.clone()
            };
            let title = if text.trim().is_empty() {
                "Choose file".to_string()
            } else {
                text.clone()
            };
            s += &format!("    let {var}_button = Button::with_label({text:?});\n");
            s += &format!("    let {var}_path = Label::new(Some({label:?}));\n");
            s += &format!("    {var}_path.set_xalign(0.0);\n");
            if connect {
                let globs = filter_globs(&c.filter);
                let filter_setup = if globs.is_empty() {
                    String::new()
                } else {
                    let patterns = globs
                        .iter()
                        .map(|glob| format!("filter.add_pattern({glob:?}); "))
                        .collect::<String>();
                    format!(
                        "let filter = FileFilter::new(); filter.set_name(Some(\"Files\")); {patterns}let filters = gtk4::gio::ListStore::new::<FileFilter>(); filters.append(&filter); dialog.set_filters(Some(&filters)); "
                    )
                };
                s += &format!(
                    "    {{ let path_label = {var}_path.clone(); {var}_button.connect_clicked(move |button| {{ let dialog = FileDialog::builder().title({title:?}).modal(true).build(); {filter_setup}let parent = button.root().and_downcast::<gtk4::Window>(); let path_label = path_label.clone(); gtk4::glib::spawn_future_local(async move {{ match dialog.open_future(parent.as_ref()).await {{ Ok(file) => match file.path() {{ Some(path) => {{ let chosen = path.to_string_lossy().into_owned(); path_label.set_text(&chosen); {handler}(&chosen); }} None => eprintln!(\"{}: {{}} is not a local file\", file.uri()), }}, Err(why) if why.matches(gtk4::DialogError::Dismissed) => {{}}, Err(why) => eprintln!(\"{}: file dialog failed: {{why}}\"), }} }}); }}); }}\n",
                    c.name, c.name
                );
            }
            s += &format!("    let {var} = GtkBox::new(Orientation::Horizontal, 6);\n");
            s += &format!("    {var}.append(&{var}_button);\n");
            s += &format!("    {var}.append(&{var}_path);\n");
        }
        WebView => {
            // Real embedded page (webkit6::WebView, the
            // WebKitGTK 6 binding paired with gtk4 0.9) —
            // GTK is the one toolkit with a live WebView;
            // COSMIC keeps the Pluto embed seam, Qt/tok-ui
            // placeholder-warn. Handlers connect before
            // load_uri so the Finished event cannot race
            // past them; Load receives the final URI (after
            // redirects), load failures print and still
            // show WebKit's error page (return false).
            // No designer chrome: the generated widget is
            // the page alone, no address bar / seam panel.
            s += &format!("    let {var} = webkit6::WebView::new();\n");
            if connect {
                s += &format!(
                    "    {var}.connect_load_changed(|view, event| if event == webkit6::LoadEvent::Finished {{ {handler}(view.uri().as_deref().unwrap_or(\"\")); }});\n"
                );
                s += &format!(
                    "    {var}.connect_load_failed(|_, _, uri, error| {{ eprintln!(\"{}: failed to load {{uri}}: {{error}}\"); false }});\n",
                    c.name
                );
            }
            if c.url.trim().is_empty() {
                s += &format!(
                    "    // NOTE: {} has no URL set \u{2014} the WebView starts blank.\n",
                    c.name
                );
            } else {
                s += &format!("    {var}.load_uri({:?});\n", c.url.trim());
            }
        }
    }
    s
}

// ----------------------------------------------------------------- Qt

fn qml_string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

/// JS statements computing `externalOk` for a trimmed
/// `value`, mirroring `helpers::external_url_ok` (the one
/// external-open rule) in generated QML. Shared by the Qt
/// WebView `go()` and the Qt URLLabel link handler so the
/// two Qt seams cannot drift apart again: the URLLabel
/// used to open any link unguarded and fire its handler
/// first, and the WebView regex missed DEL/C1 controls
/// (`\u007f`–`\u009f`) that the Rust rule refuses via
/// `char::is_control` (JS `\s` does not cover U+0085
/// either, so the explicit range is load-bearing).
const QML_EXTERNAL_URL_CHECK_JS: &str = r#"var lower = value.toLowerCase(); var rest = lower.indexOf("https://") === 0 ? value.substring(8) : lower.indexOf("http://") === 0 ? value.substring(7) : ""; var authority = rest.split(/[/?#]/)[0].split("@").pop(); var host = authority; var port = ""; if (authority.charAt(0) === "[") { var close = authority.indexOf("]"); host = close < 0 ? "" : authority.substring(0, close + 1); port = close < 0 ? "x" : authority.substring(close + 1); if (port !== "") { port = port.charAt(0) === ":" ? port.substring(1) : "x"; } } else { var colon = authority.indexOf(":"); if (colon >= 0) { host = authority.substring(0, colon); port = authority.substring(colon + 1); } } var portBad = port !== "" && !(/^[0-9]+$/.test(port) && parseInt(port, 10) <= 65535); var externalOk = !(rest === "" || host === "" || host === "[]" || portBad || /[\s\\\u0000-\u001f\u007f-\u009f]/.test(value));"#;

fn camel_ident(name: &str) -> String {
    let snake = snake_ident(name);
    let mut out = String::new();
    let mut upper = false;
    for ch in snake.chars() {
        if ch == '_' {
            upper = true;
        } else if upper {
            out.extend(ch.to_uppercase());
            upper = false;
        } else {
            out.push(ch);
        }
    }
    if out.is_empty() {
        "control".to_string()
    } else {
        out
    }
}

/// Qt Quick window (`qml/main.qml` shape for the cxx-qt
/// template): ApplicationWindow, controls at designed
/// positions, handler functions as QML JS functions the
/// signals call. Rust-side handlers would need a cxx-qt
/// QObject bridge — Stage 2; the JS stubs are the honest
/// Stage 1 home, named like the Rust stubs.
pub fn form_to_qml(form: &Form) -> GeneratedToolkitForm {
    let warnings = generation_warnings(form, Toolkit::Qt);
    let handlers = handler_names(form);
    let mut functions = String::new();
    for (control, handler) in visible_controls(form).iter().zip(&handlers) {
        let params = match control.kind {
            ControlKind::TextBox
            | ControlKind::SearchBox
            | ControlKind::TextArea
            | ControlKind::PasswordBox
            | ControlKind::ColorButton
            | ControlKind::ComboBox
            | ControlKind::MaskBox
            | ControlKind::TimeBox
            | ControlKind::DateBox
            | ControlKind::FileChooser
            | ControlKind::WebView
            | ControlKind::FontChooser
            | ControlKind::ColorChooser => "value",
            ControlKind::CheckBox | ControlKind::Toggler | ControlKind::Expander => "checked",
            ControlKind::Slider
            | ControlKind::SpinBox
            | ControlKind::ValueBox
            | ControlKind::Splitter => "value",
            ControlKind::Dropdown
            | ControlKind::RadioGroup
            | ControlKind::ListBox
            | ControlKind::Tabs
            | ControlKind::MenuButton
            | ControlKind::Toolbar
            | ControlKind::GridView
            | ControlKind::TreeView
            | ControlKind::ListView
            | ControlKind::FileView
            | ControlKind::DirView
            | ControlKind::IconView
            | ControlKind::ButtonBox => "selected",
            _ => "",
        };
        functions.push_str(&format!(
            "    function {handler}({params}) {{ console.log({}); }}\n",
            qml_string(&format!(
                "{} {}",
                control.name,
                crate::codegen::default_event_name(control.kind)
            ))
        ));
    }
    let mut body = String::new();
    let mut used = HashSet::new();
    for (control, handler) in visible_controls(form).iter().zip(&handlers) {
        let id = unique(camel_ident(&control.name), &mut used);
        body.push_str(&qml_widget(form, control, &id, handler));
    }
    let code = format!(
        "// {marker} {form_name} for Qt 6 (QML) — do not edit; the designer regenerates it.\n{warnings}\
         import QtQuick\nimport QtQuick.Controls\nimport QtQuick.Layouts\nimport QtQuick.Dialogs\n\n\
         ApplicationWindow {{\n    width: {w}\n    height: {h}\n    visible: true\n    title: {title}\n\n{functions}\n{body}}}\n",
        marker = GENERATED_PROGRAM_MARKER,
        form_name = form.name,
        warnings = warning_comments(&warnings, "//"),
        w = form.width,
        h = form.height,
        title = qml_string(form_title(form)),
    );
    GeneratedToolkitForm { code, warnings }
}

fn qml_widget(form: &Form, c: &Control, id: &str, handler: &str) -> String {
    use ControlKind::*;
    let geo = format!(
        "x: {}; y: {}; width: {}; height: {}; enabled: {}; ",
        c.x, c.y, c.w, c.h, c.enabled
    );
    let text = qml_string(&c.text);
    let line = match c.kind {
        Button => format!("Button {{ id: {id}; {geo}text: {text}; onClicked: {handler}() }}"),
        Label | StatusBar => format!("Label {{ id: {id}; {geo}text: {text} }}"),
        TextBox => format!(
            "TextField {{ id: {id}; {geo}text: {text}; onTextChanged: {handler}(text) }}"
        ),
        SearchBox => format!(
            "TextField {{ id: {id}; {geo}placeholderText: {}; onTextChanged: {handler}(text) }}",
            qml_string(if c.text.is_empty() { "Search" } else { &c.text })
        ),
        PasswordBox => format!(
            "TextField {{ id: {id}; {geo}echoMode: TextInput.Password; placeholderText: {}; onTextChanged: {handler}(text) }}",
            qml_string(if c.placeholder.is_empty() { "Password" } else { &c.placeholder })
        ),
        TextArea => format!(
            "TextArea {{ id: {id}; {geo}text: {text}; onTextChanged: {handler}(text) }}"
        ),
        CheckBox => format!(
            "CheckBox {{ id: {id}; {geo}text: {text}; checked: {}; onToggled: {handler}(checked) }}",
            c.checked
        ),
        Toggler => format!(
            "Switch {{ id: {id}; {geo}text: {text}; checked: {}; onToggled: {handler}(checked) }}",
            c.checked
        ),
        Slider => format!(
            "Slider {{ id: {id}; {geo}from: {:?}; to: {:?}; value: {:?}; onValueChanged: {handler}(value) }}",
            c.min,
            c.max.max(c.min + 1.0),
            c.clamped_value()
        ),
        SpinBox => format!(
            "SpinBox {{ id: {id}; {geo}from: {}; to: {}; value: {}; onValueChanged: {handler}(value) }}",
            c.min as i32,
            c.max.max(c.min + 1.0) as i32,
            c.clamped_value() as i32
        ),
        ProgressBar => {
            let fraction = if c.max > c.min {
                ((c.clamped_value() - c.min) / (c.max - c.min)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            format!("ProgressBar {{ id: {id}; {geo}value: {fraction:?} }}")
        }
        Spinner => format!("BusyIndicator {{ id: {id}; {geo}running: true }}"),
        Image => format!(
            "Image {{ id: {id}; {geo}source: {}; fillMode: Image.PreserveAspectFit }}",
            qml_string(&c.path)
        ),
        Divider => format!("Rectangle {{ id: {id}; {geo}color: \"#808080\" }}"),
        Panel => format!("Pane {{ id: {id}; {geo}}}"),
        Frame => format!("Frame {{ id: {id}; {geo}Label {{ text: {text} }} }}"),
        ScrollArea => format!(
            "ScrollView {{ id: {id}; {geo}TextArea {{ text: {text}; readOnly: true }} }}"
        ),
        Tabs => {
            let tabs: Vec<String> = c
                .items
                .iter()
                .map(|i| format!("TabButton {{ text: {} }}", qml_string(i)))
                .collect();
            format!(
                "TabBar {{ id: {id}; {geo}currentIndex: {}; onCurrentIndexChanged: {handler}(currentIndex); {} }}",
                c.selected_index().unwrap_or(0),
                tabs.join("; ")
            )
        }
        Dropdown => {
            let items: Vec<String> = c.items.iter().map(|i| qml_string(i)).collect();
            format!(
                "ComboBox {{ id: {id}; {geo}model: [{}]; currentIndex: {}; onActivated: {handler}(index) }}",
                items.join(", "),
                c.selected_index().unwrap_or(0)
            )
        }
        ListBox => {
            let items: Vec<String> = c.items.iter().map(|i| qml_string(i)).collect();
            format!(
                "ListView {{ id: {id}; {geo}model: [{}]; delegate: ItemDelegate {{ text: modelData; width: {id}.width; onClicked: {handler}(index) }} }}",
                items.join(", ")
            )
        }
        RadioGroup => {
            let radios: Vec<String> = c
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    format!(
                        "RadioButton {{ text: {}; checked: {}; onToggled: if (checked) {handler}({i}) }}",
                        qml_string(item),
                        c.selected_index() == Some(i)
                    )
                })
                .collect();
            format!("Column {{ id: {id}; {geo}{} }}", radios.join("; "))
        }
        ColorButton => format!(
            "Button {{ id: {id}; {geo}text: {text}; onClicked: {id}Dialog.open(); ColorDialog {{ id: {id}Dialog; onAccepted: {handler}(selectedColor.toString()) }} }}"
        ),
        FileChooser => format!(
            "Button {{ id: {id}; {geo}text: {text}; onClicked: {id}Dialog.open(); FileDialog {{ id: {id}Dialog; onAccepted: {handler}(selectedFile.toString()) }} }}"
        ),
        MenuButton => {
            let items: Vec<String> = c
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    format!(
                        "MenuItem {{ text: {}; onTriggered: {handler}({i}) }}",
                        qml_string(item)
                    )
                })
                .collect();
            format!(
                "Button {{ id: {id}; {geo}text: {text}; onClicked: {id}Menu.open(); Menu {{ id: {id}Menu; {} }} }}",
                items.join("; ")
            )
        }
        Toolbar => {
            let buttons: Vec<String> = c
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    format!("Button {{ text: {}; onClicked: {handler}({i}) }}", qml_string(item))
                })
                .collect();
            format!("Row {{ id: {id}; {geo}{} }}", buttons.join("; "))
        }
        Timer => format!(
            "// Timer `{}`: designer Enabled = initial running state; {id}.start() / {id}.stop() at runtime.\n    Timer {{ id: {id}; interval: {}; running: {}; repeat: true; onTriggered: {handler}() }}",
            c.name,
            c.effective_interval_ms(),
            c.enabled
        ),
        GridView => {
            // Real Qt TableView over a TableModel: one
            // TableModelColumn per designed column.
            let columns = (0..c.columns.len().max(1))
                .map(|col| format!("TableModelColumn {{ display: \"c{col}\" }}"))
                .collect::<Vec<_>>()
                .join("; ");
            let rows = c
                .rows
                .iter()
                .map(|row| {
                    let cells = (0..c.columns.len().max(1))
                        .map(|col| {
                            format!(
                                "c{col}: {}",
                                qml_string(row.get(col).map(String::as_str).unwrap_or(""))
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{{ {cells} }}")
                })
                .collect::<Vec<_>>()
                .join(", ");
            let header = if c.show_header {
                let titles = c
                    .columns
                    .iter()
                    .map(|t| qml_string(t))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "header: Row {{ Repeater {{ model: [{titles}]; Label {{ text: modelData; width: {id}.width / {}; font.bold: true }} }} }}; ",
                    c.columns.len().max(1)
                )
            } else {
                String::new()
            };
            let select = if c.enabled && c.selection_mode != SelectionMode::None {
                format!(
                    "selectionModel: ItemSelectionModel {{ model: {id}.model; onSelectionChanged: {handler}(currentIndex.row) }}; "
                )
            } else {
                String::new()
            };
            format!(
                "TableView {{ id: {id}; {geo}clip: true; {header}{select}model: TableModel {{ {columns}; rows: [{rows}] }}; delegate: Label {{ text: display; padding: 6 }} }}"
            )
        }
        ListView => {
            let rows = c
                .rows
                .iter()
                .map(|row| {
                    let cells = (0..c.columns.len().max(1))
                        .map(|col| qml_string(row.get(col).map(String::as_str).unwrap_or("")))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("[{cells}]")
                })
                .collect::<Vec<_>>()
                .join(", ");
            let header = if c.show_header {
                let titles = c
                    .columns
                    .iter()
                    .map(|t| qml_string(t))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "header: Row {{ Repeater {{ model: [{titles}]; Label {{ text: modelData; width: {id}.width / {}; font.bold: true }} }} }}; ",
                    c.columns.len().max(1)
                )
            } else {
                String::new()
            };
            let click = if c.enabled && c.selection_mode != SelectionMode::None {
                format!("onClicked: {{ {id}.currentIndex = index; {handler}(index) }}")
            } else {
                String::new()
            };
            format!(
                "ListView {{ id: {id}; {geo}clip: true; currentIndex: {}; {header}model: [{rows}]; delegate: ItemDelegate {{ id: {id}Delegate; required property var modelData; required property int index; width: {id}.width; highlighted: {id}.currentIndex === index; contentItem: Row {{ Repeater {{ model: {id}Delegate.modelData; Label {{ text: modelData; width: {id}.width / {} }} }} }}; {click} }} }}",
                c.selected_index().map(|i| i as i32).unwrap_or(-1),
                c.columns.len().max(1)
            )
        }
        TreeView => {
            // Flattened tree model with JS expand/
            // collapse: each entry knows depth, parent
            // chain visibility via `open` flags; the
            // delegate hides rows under a closed parent
            // by recomputing on toggle.
            let entries = flatten_tree_nodes(&c.nodes)
                .iter()
                .map(|row| {
                    format!(
                        "{{ label: {}, depth: {}, hasChildren: {}, open: {} }}",
                        qml_string(&row.label),
                        row.depth,
                        row.has_children,
                        row.expanded
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let click = if c.enabled && c.selection_mode != SelectionMode::None {
                format!("onClicked: {{ {id}.currentIndex = index; {handler}(index) }}")
            } else {
                String::new()
            };
            format!(
                "ListView {{ id: {id}; {geo}clip: true; currentIndex: {}; property var nodes: [{entries}]; model: nodes; delegate: ItemDelegate {{ required property var modelData; required property int index; width: {id}.width; highlighted: {id}.currentIndex === index; text: \"    \".repeat(modelData.depth) + (modelData.hasChildren ? (modelData.open ? \"▾ \" : \"▸ \") : \"  \") + modelData.label; {click}; onDoubleClicked: if (modelData.hasChildren) {{ var next = {id}.nodes.slice(); next[index] = {{ label: modelData.label, depth: modelData.depth, hasChildren: modelData.hasChildren, open: !modelData.open }}; {id}.nodes = next; console.log({} + (modelData.open ? \" Collapse: \" : \" Expand: \") + index) }} }} }}",
                c.selected_index().map(|i| i as i32).unwrap_or(-1),
                qml_string(&c.name)
            )
        }
        DrawingArea => format!(
            "Canvas {{ id: {id}; {geo}onPaint: {{ var ctx = getContext(\"2d\"); ctx.fillStyle = {}; ctx.fillRect(0, 0, width, height); ctx.strokeStyle = \"#CF7DFF\"; ctx.lineWidth = 2; ctx.strokeRect(1, 1, width - 2, height - 2); ctx.beginPath(); ctx.moveTo(0, 0); ctx.lineTo(width, height); ctx.stroke(); ctx.fillStyle = \"#FFFFFF\"; ctx.fillText({}, 8, 16); }} MouseArea {{ anchors.fill: parent; onClicked: {handler}() }} }}",
            qml_string(&c.bg),
            qml_string(&c.name)
        ),
        HBox => format!(
            "RowLayout {{ id: {id}; {geo}spacing: {} }}",
            c.spacing
        ),
        VBox => format!(
            "ColumnLayout {{ id: {id}; {geo}spacing: {} }}",
            c.spacing
        ),
        Splitter => {
            let orientation = if c.split_vertical {
                "Qt.Vertical"
            } else {
                "Qt.Horizontal"
            };
            let extent = if c.split_vertical { c.h } else { c.w } as f64;
            let first = (extent * c.ratio.clamp(0.05, 0.95)).round();
            let size_prop = if c.split_vertical {
                "SplitView.preferredHeight"
            } else {
                "SplitView.preferredWidth"
            };
            format!(
                "SplitView {{ id: {id}; {geo}orientation: {orientation}; onResizingChanged: if (!resizing) {handler}({id}First.{size_prop} / {extent}); Pane {{ id: {id}First; {size_prop}: {first} }} Pane {{ }} }}"
            )
        }
        Spring => format!(
            "Item {{ id: {id}; {geo}Layout.fillWidth: true; Layout.fillHeight: true }}"
        ),
        ComboBox => {
            let items: Vec<String> = c.items.iter().map(|i| qml_string(i)).collect();
            format!(
                "ComboBox {{ id: {id}; {geo}editable: true; model: [{}]; currentIndex: {}; editText: {text}; onEditTextChanged: {handler}(editText); onActivated: {handler}(currentText) }}",
                items.join(", "),
                c.selected_index().map(|i| i as i32).unwrap_or(-1)
            )
        }
        ValueBox => {
            let decimals = c
                .format
                .split('.')
                .nth(1)
                .map(|tail| tail.chars().take_while(|ch| *ch == '0' || *ch == '#').count())
                .unwrap_or(0);
            let factor = 10f64.powi(decimals as i32);
            format!(
                "SpinBox {{ id: {id}; {geo}from: {}; to: {}; value: {}; stepSize: {}; editable: true; textFromValue: function(value) {{ return (value / {factor}).toLocaleString(Qt.locale(), 'f', {decimals}) }}; valueFromText: function(text) {{ return Math.round(Number.fromLocaleString(Qt.locale(), text) * {factor}) }}; onValueChanged: {handler}(value / {factor}) }}",
                (c.min * factor).round() as i64,
                (c.max.max(c.min + 1.0) * factor).round() as i64,
                (c.clamped_value() * factor).round() as i64,
                ((if c.step > 0.0 { c.step } else { 1.0 }) * factor).round().max(1.0) as i64
            )
        }
        MaskBox => {
            // Gambas mask -> Qt inputMask: # digit, A letter,
            // * any; Qt needs ;_ placeholder char suffix.
            let qt_mask: String = c
                .mask
                .chars()
                .map(|m| match m {
                    '#' => '9',
                    'A' => 'A',
                    '*' => 'X',
                    literal => literal,
                })
                .collect();
            format!(
                "TextField {{ id: {id}; {geo}text: {text}; inputMask: {}; placeholderText: {}; onTextChanged: {handler}(text) }}",
                qml_string(&format!("{qt_mask};_")),
                qml_string(&mask_skeleton(&c.mask))
            )
        }
        TimeBox => format!(
            "TextField {{ id: {id}; {geo}text: {text}; inputMask: \"99:99;_\"; placeholderText: \"HH:MM\"; onTextChanged: {handler}(text) }}"
        ),

        FileView | DirView => {
            // Authored items for the folder in `path`
            // (header); the generated QML does not read
            // the disk. DirView rows carry a folder mark.
            let items: Vec<String> = c.items.iter().map(|i| qml_string(i)).collect();
            let click = if c.enabled && c.selection_mode != SelectionMode::None {
                format!("onClicked: {{ {id}.currentIndex = index; {handler}(index) }}")
            } else {
                String::new()
            };
            let prefix = if c.kind == DirView { "\"▸ \" + " } else { "" };
            format!(
                "ListView {{ id: {id}; {geo}clip: true; currentIndex: {}; header: Component {{ Label {{ text: {}; font.bold: true }} }}; model: [{}]; delegate: ItemDelegate {{ required property var modelData; required property int index; text: {prefix}modelData; width: {id}.width; highlighted: {id}.currentIndex === index; {click} }} }}",
                c.selected_index().map(|i| i as i32).unwrap_or(-1),
                qml_string(if c.path.is_empty() { "Files" } else { &c.path }),
                items.join(", ")
            )
        }
        FontChooser => {
            let family = if c.font_family.trim().is_empty() {
                "Sans"
            } else {
                c.font_family.trim()
            };
            let size = if c.font_size > 0 { c.font_size } else { 12 };
            let label = if c.text.is_empty() {
                format!("{family} {size}")
            } else {
                c.text.clone()
            };
            format!(
                "Button {{ id: {id}; {geo}text: {}; onClicked: {id}Dialog.open(); FontDialog {{ id: {id}Dialog; selectedFont: Qt.font({{ family: {}, pointSize: {size}, bold: {}, italic: {} }}); onAccepted: {handler}(selectedFont.family + \" \" + selectedFont.pointSize) }} }}",
                qml_string(&label),
                qml_string(family),
                c.font_bold,
                c.font_italic
            )
        }
        ColorChooser => {
            let initial = if crate::form::parse_hex_color(&c.color).is_some() {
                c.color.as_str()
            } else {
                "#3E88FF"
            };
            format!(
                "Button {{ id: {id}; {geo}text: {text}; onClicked: {id}Dialog.open(); ColorDialog {{ id: {id}Dialog; selectedColor: {}; onAccepted: {handler}(selectedColor.toString()) }} }}",
                qml_string(initial)
            )
        }
        Expander => {
            // Frame + toggle collapsible; nested children
            // flatten onto the form surface in Stage 1
            // (warned), so the body is a label.
            let arrow = if c.checked { "▾ " } else { "▸ " };
            format!(
                "Frame {{ id: {id}; {geo}Column {{ anchors.fill: parent; spacing: 4; Button {{ id: {id}Toggle; text: {}; onClicked: {{ {id}Body.visible = !{id}Body.visible; {id}Toggle.text = ({id}Body.visible ? \"▾ \" : \"▸ \") + {}; {handler}({id}Body.visible) }} }} Pane {{ id: {id}Body; visible: {}; Label {{ text: {} }} }} }} }}",
                qml_string(&format!("{arrow}{}", c.text)),
                qml_string(&c.text),
                c.checked,
                qml_string(&format!("{} (children keep absolute positions)", c.name))
            )
        }
        IconView => {
            let items: Vec<String> = c.items.iter().map(|i| qml_string(i)).collect();
            let click = if c.enabled && c.selection_mode != SelectionMode::None {
                format!("onClicked: {{ {id}.currentIndex = index; {handler}(index) }}")
            } else {
                String::new()
            };
            format!(
                "GridView {{ id: {id}; {geo}clip: true; cellWidth: 84; cellHeight: 72; currentIndex: {}; model: [{}]; delegate: ItemDelegate {{ required property var modelData; required property int index; width: 84; height: 72; highlighted: {id}.currentIndex === index; text: \"▦\\n\" + modelData; {click} }} }}",
                c.selected_index().map(|i| i as i32).unwrap_or(-1),
                items.join(", ")
            )
        }
        URLLabel => {
            let escape = |t: &str| {
                t.replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
                    .replace('"', "&quot;")
            };
            let link = format!(
                "<a href=\"{}\">{}</a>",
                escape(&c.url),
                escape(if c.text.is_empty() { &c.url } else { &c.text })
            );
            // Same external-open rule as every other seam
            // (helpers::external_url_ok, mirrored in JS):
            // only http(s) with a host opens, refused out
            // loud, and Click fires only when the open
            // actually succeeded — never for a refused or
            // failed link. (This arm used to open any
            // authored href unguarded, handler first.)
            format!(
                "Label {{ id: {id}; {geo}text: {}; textFormat: Text.RichText; onLinkActivated: function(link) {{ var value = link.trim(); {check} if (!externalOk) {{ console.log(\"not opening \" + value + \": only http(s) URLs with a host open externally\"); return; }} if (Qt.openUrlExternally(value)) {{ {handler}(); }} else {{ console.log(\"could not open \" + value + \" in the system browser\"); }} }} }}",
                qml_string(&link),
                check = QML_EXTERNAL_URL_CHECK_JS
            )
        }
        LCDLabel => {
            // Monospace readout unless the designer set a
            // font (the uniform Font extra then owns it —
            // a second font.family would duplicate).
            let mono = if form.effective_font(c).is_default() {
                "font.family: \"monospace\"; font.pointSize: 20; "
            } else {
                ""
            };
            format!(
                "Label {{ id: {id}; {geo}text: {text}; {mono}horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter; MouseArea {{ anchors.fill: parent; onClicked: {handler}() }} }}"
            )
        }
        ButtonBox => {
            let buttons: Vec<String> = c
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    format!(
                        "Button {{ text: {}; DialogButtonBox.buttonRole: DialogButtonBox.ActionRole; onClicked: {handler}({i}) }}",
                        qml_string(item)
                    )
                })
                .collect();
            format!(
                "DialogButtonBox {{ id: {id}; {geo}alignment: Qt.AlignRight; {} }}",
                buttons.join("; ")
            )
        }
        WebView => {
            // External-open seam, mirroring the COSMIC
            // Pluto embed seam: QtWebEngine is not in the
            // KDE template (and cxx-qt-lib exposes no
            // QtWebEngine::initialize), so no page renders
            // inside the window — address field + Go opens
            // http(s) URLs in the system browser and fires
            // Load with the entered URL only when the open
            // succeeds; anything else (non-http(s), no
            // host, whitespace/backslashes — the shared
            // helpers::external_url_ok rule, mirrored in
            // JS) is refused out loud, never opened. Still a
            // placeholder: mapping stays None (Qt 49/50)
            // and generation warns. Disabled shows the
            // authored URL with no Go/Enter wiring.
            let go = if c.enabled {
                format!("onClicked: {id}.go(); ")
            } else {
                String::new()
            };
            let accept = if c.enabled {
                format!("onAccepted: {id}.go(); ")
            } else {
                String::new()
            };
            format!(
                "Frame {{ id: {id}; {geo}function go() {{ var value = {id}Address.text.trim(); {check} if (!externalOk) {{ console.log(\"not opening \" + value + \": only http(s) URLs with a host open externally\"); return; }} if (Qt.openUrlExternally(value)) {{ {handler}(value); }} else {{ console.log(\"could not open \" + value + \" in the system browser\"); }} }} Column {{ anchors.fill: parent; spacing: 6; Row {{ width: parent.width; spacing: 6; TextField {{ id: {id}Address; width: parent.width - 76; text: {}; placeholderText: \"https://\\u2026\"; {accept}}} Button {{ text: \"Go\"; width: 70; {go}}} }} Label {{ width: parent.width; wrapMode: Text.Wrap; text: \"WebView \\u2014 no embedded page in Qt Stage 1 (QtWebEngine is not in the KDE template). Go opens the URL in your system browser and fires the Load handler.\" }} }} }}",
                qml_string(c.url.trim()),
                check = QML_EXTERNAL_URL_CHECK_JS
            )
        }
        DateBox => {
            // Qt Quick Controls has no calendar widget, so
            // compose one from the template imports alone
            // (Button + Popup + Grid/Repeater): authored
            // YYYY-MM-DD opens selected on its month, blank
            // or invalid opens on today, picking a day
            // updates the button and fires Change with the
            // ISO date — COSMIC/GTK semantics, no new import
            // and no designer chrome in the generated QML.
            let authored = parse_iso_date(&c.text);
            let (selected, view_year, view_month) = match authored {
                Some((year, month, _)) => (
                    qml_string(c.text.trim()),
                    year.to_string(),
                    (month - 1).to_string(),
                ),
                None => (
                    qml_string(""),
                    "new Date().getFullYear()".to_string(),
                    "new Date().getMonth()".to_string(),
                ),
            };
            let label = if c.text.trim().is_empty() {
                "Pick date \u{25be}".to_string()
            } else {
                c.text.trim().to_string()
            };
            let note = if authored.is_none() && !c.text.trim().is_empty() {
                format!(
                    "// NOTE: authored date {:?} is not YYYY-MM-DD — calendar opens on today.\n    ",
                    c.text.trim()
                )
            } else {
                String::new()
            };
            // Disabled: button shows the date, popup never
            // opens and the handler is not wired.
            let open = if c.enabled {
                format!("onClicked: {id}Popup.open(); ")
            } else {
                String::new()
            };
            let pick = if c.enabled {
                format!("{handler}(value); ")
            } else {
                String::new()
            };
            format!(
                "{note}Button {{ id: {id}; {geo}text: {}; {open}Popup {{ id: {id}Popup; modal: true; focus: true; width: 308; height: 352; x: 0; y: parent.height; property string selected: {selected}; property int viewYear: {view_year}; property int viewMonth: {view_month}; function pad(n) {{ return (n < 10 ? \"0\" : \"\") + n; }} function iso(y, m, d) {{ return y + \"-\" + pad(m + 1) + \"-\" + pad(d); }} function daysInMonth(y, m) {{ return new Date(y, m + 1, 0).getDate(); }} function firstWeekday(y, m) {{ return new Date(y, m, 1).getDay(); }} function shift(delta) {{ var d = new Date(viewYear, viewMonth + delta, 1); viewYear = d.getFullYear(); viewMonth = d.getMonth(); }} Column {{ anchors.fill: parent; spacing: 6; Row {{ width: parent.width; Button {{ text: \"<\"; width: 44; onClicked: {id}Popup.shift(-1) }} Label {{ width: parent.width - 88; horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter; height: parent.height; text: Qt.formatDate(new Date({id}Popup.viewYear, {id}Popup.viewMonth, 1), \"MMMM yyyy\") }} Button {{ text: \">\"; width: 44; onClicked: {id}Popup.shift(1) }} }} Grid {{ columns: 7; spacing: 2; Repeater {{ model: [\"Su\", \"Mo\", \"Tu\", \"We\", \"Th\", \"Fr\", \"Sa\"]; Label {{ required property var modelData; width: 40; horizontalAlignment: Text.AlignHCenter; text: modelData }} }} }} Grid {{ columns: 7; spacing: 2; Repeater {{ model: 42; delegate: Button {{ required property int index; property int day: index - {id}Popup.firstWeekday({id}Popup.viewYear, {id}Popup.viewMonth) + 1; property bool inMonth: day >= 1 && day <= {id}Popup.daysInMonth({id}Popup.viewYear, {id}Popup.viewMonth); width: 40; height: 34; opacity: inMonth ? 1 : 0; enabled: inMonth; text: inMonth ? day : \"\"; highlighted: inMonth && {id}Popup.selected === {id}Popup.iso({id}Popup.viewYear, {id}Popup.viewMonth, day); onClicked: {{ var value = {id}Popup.iso({id}Popup.viewYear, {id}Popup.viewMonth, day); {id}Popup.selected = value; {id}.text = value; {id}Popup.close(); {pick}}} }} }} }} }} }} }}",
                qml_string(&label)
            )
        }
    };
    // Gambas uniform properties inside the element:
    // ToolTip (attached property), Font, Tag (a real
    // QML property), Shortcut (Button only, real QML
    // Shortcut element). Border/Arrangement are warned
    // in generation_warnings, not faked here.
    let mut extra = String::new();
    if c.kind != ControlKind::Timer {
        if !c.tooltip.trim().is_empty() {
            extra.push_str(&format!(
                "ToolTip.text: {}; ToolTip.visible: hovered; ",
                qml_string(&c.tooltip)
            ));
        }
        let font = form.effective_font(c);
        if !font.is_default() && qml_font_applies(c.kind) {
            if !font.family.trim().is_empty() {
                extra.push_str(&format!(
                    "font.family: {}; ",
                    qml_string(font.family.trim())
                ));
            }
            if font.size > 0 {
                extra.push_str(&format!("font.pointSize: {}; ", font.size));
            }
            if font.bold {
                extra.push_str("font.bold: true; ");
            }
            if font.italic {
                extra.push_str("font.italic: true; ");
            }
        }
        if !c.tag.is_empty() {
            extra.push_str(&format!("property string tag: {}; ", qml_string(&c.tag)));
        }
        if c.kind == ControlKind::Button {
            if let Some(shortcut) = c.parsed_shortcut() {
                extra.push_str(&format!(
                    "Shortcut {{ sequence: {}; onActivated: {handler}() }} ",
                    qml_string(&shortcut.format())
                ));
            }
        }
    }
    let line = if extra.is_empty() {
        line
    } else if let Some(stripped) = line.strip_suffix('}') {
        format!("{stripped}{extra}}}")
    } else {
        line
    };
    format!("    {line}\n")
}

// ------------------------------------------------------------- tok-ui

/// Escape text for a `.tui` string: the compiler accepts
/// only `\n \t \" \\` escapes (tok-ui SPEC / read_string),
/// and its bitmap font is ASCII — anything else becomes
/// `?` (the caller warns; never a compile error we caused).
fn tui_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_ascii_graphic() || c == ' ' => out.push(c),
            _ => out.push('?'),
        }
    }
    out.push('"');
    out
}

fn tui_text_is_clean(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_ascii_graphic() || matches!(c, ' ' | '\n' | '\t'))
}

/// tok-ui component id for a control: the snake name the
/// handler file binds with `ui.on(id, "click", ...)`.
pub fn tok_ui_control_id(control: &Control) -> String {
    snake_ident(&control.name)
}

fn tui_percent(c: &Control) -> i64 {
    if c.max > c.min {
        (((c.clamped_value() - c.min) / (c.max - c.min)) * 100.0)
            .round()
            .clamp(0.0, 100.0) as i64
    } else {
        0
    }
}

/// One `.tui` node (possibly multi-line) for a control.
/// Unsupported kinds become a visible named placeholder
/// label — never dropped (same honesty rule as GTK/Qt).
fn tui_node(c: &Control, indent: &str) -> String {
    use ControlKind::*;
    let id = tok_ui_control_id(c);
    let text = tui_string(&c.text);
    let w = c.w.max(1);
    let h = c.h.max(1);
    match c.kind {
        Button => format!("{indent}button {text} id={id} w={w}"),
        Label => format!("{indent}label {text} id={id}"),
        StatusBar => format!("{indent}dock {{\n{indent}  label {text} id={id} dim\n{indent}}}"),
        TextBox => format!(
            "{indent}input {} id={id} w={w}",
            tui_string(if c.placeholder.is_empty() {
                &c.text
            } else {
                &c.placeholder
            })
        ),
        SearchBox => format!(
            "{indent}input {} id={id} w={w}",
            tui_string(if c.placeholder.is_empty() {
                "Search"
            } else {
                &c.placeholder
            })
        ),
        CheckBox | Toggler => format!(
            "{indent}toggle {text} id={id}{}",
            if c.checked { " on" } else { "" }
        ),
        Slider => format!("{indent}slider {} id={id} w={w}", tui_percent(c)),
        ProgressBar => format!("{indent}progress {} id={id} w={w}", tui_percent(c)),
        Spinner => format!("{indent}spinner id={id}"),
        Image => {
            if c.path.is_empty() {
                format!("{indent}image {text} id={id} w={w} h={h}")
            } else {
                format!(
                    "{indent}image {text} src={} id={id} w={w} h={h} fit=contain",
                    tui_string(&c.path)
                )
            }
        }
        Divider => format!("{indent}divider id={id}"),
        Panel => {
            format!("{indent}panel id={id} w={w} h={h} {{\n{indent}  label {text} dim\n{indent}}}")
        }
        Frame => {
            format!("{indent}card id={id} w={w} h={h} {{\n{indent}  label {text} bold\n{indent}}}")
        }
        ScrollArea => {
            format!("{indent}scroll id={id} w={w} h={h} {{\n{indent}  label {text}\n{indent}}}")
        }
        Tabs => {
            let mut s = format!("{indent}tabs id={id} w={w} {{\n");
            for (i, item) in c.items.iter().enumerate() {
                s.push_str(&format!(
                    "{indent}  tab {}{}\n",
                    tui_string(item),
                    if c.selected_index() == Some(i) {
                        " sel"
                    } else {
                        ""
                    }
                ));
            }
            if let Some(sel) = c.selected_index() {
                if let Some(page) = c.page_texts.get(sel) {
                    if !page.is_empty() {
                        s.push_str(&format!("{indent}  label {}\n", tui_string(page)));
                    }
                }
            }
            s.push_str(&format!("{indent}}}"));
            s
        }
        ListBox | RadioGroup => {
            let mut s = format!("{indent}list id={id} w={w} h={h} {{\n");
            for (i, item) in c.items.iter().enumerate() {
                s.push_str(&format!(
                    "{indent}  item {}{}\n",
                    tui_string(item),
                    if c.selected_index() == Some(i) {
                        " sel"
                    } else {
                        ""
                    }
                ));
            }
            s.push_str(&format!("{indent}}}"));
            s
        }
        MenuButton => {
            let mut s = format!("{indent}menu id={id} w={w} {{\n");
            if !c.text.is_empty() {
                s.push_str(&format!("{indent}  item {} bold\n", text));
            }
            for item in &c.items {
                s.push_str(&format!("{indent}  item {}\n", tui_string(item)));
            }
            s.push_str(&format!("{indent}}}"));
            s
        }
        Toolbar => {
            let mut s = format!("{indent}row id={id} gap=2 {{\n");
            for item in &c.items {
                s.push_str(&format!("{indent}  button {}\n", tui_string(item)));
            }
            s.push_str(&format!("{indent}}}"));
            s
        }
        GridView | ListView => {
            let cols = c.columns.len().max(1);
            let mut s = format!("{indent}grid id={id} cols={cols} gap=2 w={w} h={h} {{\n");
            if c.show_header {
                for col in &c.columns {
                    s.push_str(&format!("{indent}  label {} bold\n", tui_string(col)));
                }
            }
            for row in &c.rows {
                for col in 0..cols {
                    s.push_str(&format!(
                        "{indent}  label {}\n",
                        tui_string(row.get(col).map(String::as_str).unwrap_or(""))
                    ));
                }
            }
            s.push_str(&format!("{indent}}}"));
            s
        }
        TreeView => {
            let mut s = format!("{indent}list id={id} w={w} h={h} {{\n");
            for row in crate::form::visible_tree_rows(&c.nodes) {
                let label = format!(
                    "{}{}{}",
                    "  ".repeat(row.depth),
                    if row.has_children {
                        if row.expanded {
                            "v "
                        } else {
                            "> "
                        }
                    } else {
                        ""
                    },
                    row.label
                );
                s.push_str(&format!("{indent}  item {}\n", tui_string(&label)));
            }
            s.push_str(&format!("{indent}}}"));
            s
        }
        Timer => format!(
            "{indent}// {} Timer: setInterval in the handler file ({} ms), no visual node",
            c.name,
            c.effective_interval_ms()
        ),
        HBox => format!(
            "{indent}row id={id} gap={} w={w} h={h} {{\n{indent}  label {text} dim\n{indent}}}",
            c.spacing
        ),
        VBox => format!(
            "{indent}col id={id} gap={} w={w} h={h} {{\n{indent}  label {text} dim\n{indent}}}",
            c.spacing
        ),
        Spring => format!("{indent}spacer id={id}"),
        ComboBox => {
            let mut s = format!(
                "{indent}col id={id} gap=1 {{\n{indent}  input {} id={id}Input w={w}\n{indent}  list w={w} {{\n",
                tui_string(&c.text)
            );
            for (i, item) in c.items.iter().enumerate() {
                s.push_str(&format!(
                    "{indent}    item {}{}\n",
                    tui_string(item),
                    if c.selected_index() == Some(i) {
                        " sel"
                    } else {
                        ""
                    }
                ));
            }
            s.push_str(&format!("{indent}  }}\n{indent}}}"));
            s
        }
        ValueBox => format!(
            "{indent}input {} id={id} w={w}",
            tui_string(&format_value(c.clamped_value(), &c.format))
        ),
        TimeBox => format!("{indent}input {} id={id} w={w}", tui_string(&c.text)),

        FileView | DirView => {
            let mut s = format!("{indent}col id={id} gap=1 {{\n");
            s.push_str(&format!(
                "{indent}  label {} dim\n",
                tui_string(if c.path.is_empty() { "." } else { &c.path })
            ));
            s.push_str(&format!("{indent}  list w={w} h={h} {{\n"));
            for (i, item) in c.items.iter().enumerate() {
                let label = if c.kind == DirView {
                    format!("  > {item}")
                } else {
                    item.clone()
                };
                s.push_str(&format!(
                    "{indent}    item {}{}\n",
                    tui_string(&label),
                    if c.selected_index() == Some(i) {
                        " sel"
                    } else {
                        ""
                    }
                ));
            }
            s.push_str(&format!("{indent}  }}\n{indent}}}"));
            s
        }
        Expander => {
            // Card + toggle; nested children flatten in
            // flow layout (warned), body label says so.
            let mut s = format!("{indent}card id={id} w={w} h={h} {{\n");
            s.push_str(&format!(
                "{indent}  toggle {text} id={id}Toggle{}\n",
                if c.checked { " on" } else { "" }
            ));
            if c.checked {
                s.push_str(&format!(
                    "{indent}  label {} dim\n",
                    tui_string(&format!("{} (expanded)", c.name))
                ));
            }
            s.push_str(&format!("{indent}}}"));
            s
        }
        IconView => {
            let cols = c.items.len().clamp(1, 4);
            let mut s = format!("{indent}grid id={id} cols={cols} gap=2 w={w} h={h} {{\n");
            for (i, item) in c.items.iter().enumerate() {
                s.push_str(&format!(
                    "{indent}  button {} icon=folder{}\n",
                    tui_string(item),
                    if c.selected_index() == Some(i) {
                        ""
                    } else {
                        " ghost"
                    }
                ));
            }
            s.push_str(&format!("{indent}}}"));
            s
        }
        URLLabel => format!(
            "{indent}label {} id={id}",
            tui_string(&format!(
                "{} <{}>",
                if c.text.is_empty() { &c.url } else { &c.text },
                c.url
            ))
        ),
        LCDLabel => format!("{indent}label {text} id={id} bold"),
        ButtonBox => {
            let mut s = format!("{indent}row id={id} gap=2 {{\n");
            for (i, item) in c.items.iter().enumerate() {
                s.push_str(&format!(
                    "{indent}  button {} id={id}{i}\n",
                    tui_string(item)
                ));
            }
            s.push_str(&format!("{indent}}}"));
            s
        }
        TextArea | PasswordBox | SpinBox | Dropdown | DateBox | ColorButton | FileChooser
        | DrawingArea | Splitter | MaskBox | WebView | FontChooser | ColorChooser => {
            format!(
                "{indent}label {} id={id} dim",
                tui_string(&format!(
                    "[{}: {} not supported in tok-ui yet]",
                    c.name,
                    c.kind.label()
                ))
            )
        }
    }
}

/// tok-ui component source (`fmain.tui` shape) for a form:
/// `window "Title" { col { rows... } }` in real `.tui`
/// syntax (tok-ui SPEC.md). Flow layout: visible controls
/// group into rows by designed y (overlap = same row),
/// left-to-right by x; Timer is handler-file only.
pub fn form_to_tui(form: &Form) -> GeneratedToolkitForm {
    let mut warnings = generation_warnings(form, Toolkit::TokUi);
    for c in visible_controls(form) {
        if !tui_text_is_clean(&c.text) || c.items.iter().any(|i| !tui_text_is_clean(i)) {
            warnings.push(format!(
                "{} text has characters outside tok-ui's ASCII bitmap font — generated as '?' in the .tui.",
                c.name
            ));
        }
    }
    let mut controls: Vec<&Control> = visible_controls(form)
        .into_iter()
        .filter(|c| c.kind != ControlKind::Timer)
        .collect();
    controls.sort_by_key(|c| (c.y, c.x));
    // Group into rows: a control joins the current row
    // while its top is above the row band's bottom.
    let mut rows: Vec<Vec<&Control>> = Vec::new();
    let mut band_bottom = i32::MIN;
    for c in controls {
        if rows.is_empty() || c.y >= band_bottom {
            rows.push(vec![c]);
            band_bottom = c.y + c.h as i32;
        } else {
            band_bottom = band_bottom.max(c.y + c.h as i32);
            rows.last_mut().expect("row exists").push(c);
        }
    }
    let mut body = String::new();
    for row in &rows {
        let mut row = row.clone();
        row.sort_by_key(|c| c.x);
        if row.len() == 1 {
            body.push_str(&tui_node(row[0], "    "));
            body.push('\n');
        } else {
            body.push_str("    row gap=2 {\n");
            for c in row {
                body.push_str(&tui_node(c, "      "));
                body.push('\n');
            }
            body.push_str("    }\n");
        }
    }
    for c in visible_controls(form)
        .into_iter()
        .filter(|c| c.kind == ControlKind::Timer)
    {
        body.push_str(&tui_node(c, "    "));
        body.push('\n');
    }
    if body.is_empty() {
        body.push_str("    label \"(empty form)\" dim\n");
    }
    let code = format!(
        "// {marker} {form_name} for tok-ui — do not edit; the designer regenerates it.\n\
         // Compile: tokui fmain.tui --html fmain.html --ppm fmain.ppm\n{warnings}\
         window {title} {{\n  col gap=3 pad=4 grow=1 {{\n{body}  }}\n}}\n",
        marker = GENERATED_PROGRAM_MARKER,
        form_name = form.name,
        warnings = warning_comments(&warnings, "//"),
        title = tui_string(form_title(form)),
    );
    GeneratedToolkitForm { code, warnings }
}

/// tok-js handler file (`fmain.js` shape): user-owned, like
/// `src/main.rs` for COSMIC. Button/MenuButton clicks bind
/// through the runtime prelude's real `ui.on(id, "click",
/// fn)`; Timer through `setInterval`; other events have no
/// per-control runtime binding yet and say so in comments
/// (the stub is still the handler home). Generate writes
/// this only when absent; Run inserts missing stubs.
pub fn form_to_tok_ui_js(form: &Form) -> GeneratedToolkitForm {
    let warnings = generation_warnings(form, Toolkit::TokUi);
    let handlers = handler_names(form);
    let mut body = String::new();
    for (control, handler) in visible_controls(form).iter().zip(&handlers) {
        body.push_str(&tok_ui_js_stub(control, handler));
        body.push('\n');
    }
    let code = format!(
        "// {form_name} handlers (tok-js) — yours to edit; RustyIDE inserts\n\
         // missing stubs on Run and never overwrites this file.\n\
         // Runtime API (tok-ui/runtime/prelude.js): ui.on(id, \"click\", fn),\n\
         // ui.onInput(fn), ui.onKey(fn), ui.setText(id, text), ui.update(),\n\
         // services.call(method, params) for the rust-services hardware layer.\n\n{body}",
        form_name = form.name,
    );
    GeneratedToolkitForm { code, warnings }
}

/// One handler stub + its runtime wiring (or the honest
/// comment for events the runtime cannot bind per-control).
pub fn tok_ui_js_stub(control: &Control, handler: &str) -> String {
    let id = tok_ui_control_id(control);
    let event = crate::codegen::default_event_name(control.kind);
    // Stub parameter mirrors the Rust/QML handler
    // signature for the default event (Select selected,
    // Change/Load value, Toggle checked, ButtonBox
    // Click index as selected).
    let params = match control.kind {
        ControlKind::TextBox
        | ControlKind::SearchBox
        | ControlKind::TextArea
        | ControlKind::PasswordBox
        | ControlKind::ColorButton
        | ControlKind::ComboBox
        | ControlKind::MaskBox
        | ControlKind::TimeBox
        | ControlKind::FileChooser
        | ControlKind::DateBox
        | ControlKind::WebView
        | ControlKind::FontChooser
        | ControlKind::ColorChooser => "value",
        ControlKind::CheckBox | ControlKind::Toggler | ControlKind::Expander => "checked",
        ControlKind::Slider
        | ControlKind::SpinBox
        | ControlKind::ValueBox
        | ControlKind::Splitter => "value",
        ControlKind::Dropdown
        | ControlKind::RadioGroup
        | ControlKind::ListBox
        | ControlKind::Tabs
        | ControlKind::MenuButton
        | ControlKind::Toolbar
        | ControlKind::GridView
        | ControlKind::TreeView
        | ControlKind::ListView
        | ControlKind::FileView
        | ControlKind::DirView
        | ControlKind::IconView
        | ControlKind::ButtonBox => "selected",
        _ => "",
    };
    let wiring = match control.kind {
        ControlKind::Button
        | ControlKind::MenuButton
        | ControlKind::URLLabel
        | ControlKind::LCDLabel => {
            format!("ui.on(\"{id}\", \"click\", {handler});\n")
        }
        ControlKind::ButtonBox => control
            .items
            .iter()
            .enumerate()
            .map(|(i, _)| {
                format!("ui.on(\"{id}{i}\", \"click\", function() {{ {handler}({i}); }});\n")
            })
            .collect(),
        ControlKind::Timer => {
            let start = if control.enabled {
                format!("{id}_start();\n")
            } else {
                format!(
                    "// NOTE: Timer `{}` is disabled in the designer — starts stopped; call {id}_start() to run it.\n",
                    control.name
                )
            };
            format!(
                "var {id}Interval = null;\n\
                 function {id}_start() {{ if ({id}Interval === null) {{ {id}Interval = setInterval({handler}, {}); }} }}\n\
                 function {id}_stop() {{ if ({id}Interval !== null) {{ clearInterval({id}Interval); {id}Interval = null; }} }}\n\
                 function {id}_running() {{ return {id}Interval !== null; }}\n{start}",
                control.effective_interval_ms()
            )
        }
        _ => format!(
            "// NOTE: tok-ui runtime binds click per id (ui.on) and input/key\n\
             // globally (ui.onInput/ui.onKey) — {} {event} has no per-control\n\
             // binding yet; call {handler}() from a click/input handler.\n",
            control.name
        ),
    };
    format!(
        "// {} {event}\nfunction {handler}({params}) {{\n  console.log({});\n}}\n{wiring}",
        control.name,
        qml_string(&format!("{} {event}", control.name)),
    )
}

/// Handler stubs from `form` missing in the existing
/// handler file text (Run inserts these, append-only).
pub fn tok_ui_js_missing_stubs(form: &Form, existing: &str) -> String {
    let handlers = handler_names(form);
    let mut out = String::new();
    for (control, handler) in visible_controls(form).iter().zip(&handlers) {
        if !existing.contains(&format!("function {handler}(")) {
            out.push_str(&tok_ui_js_stub(control, handler));
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::ControlKind;

    fn rich_form() -> Form {
        let mut form = Form::new("FMain", 640, 480);
        form.title = "Rich".to_string();
        for (i, kind) in ControlKind::ALL.iter().enumerate() {
            let control =
                form.add_control(*kind, 10 + (i as i32 % 4) * 150, 10 + (i as i32 / 4) * 60);
            let id = control.id.clone();
            if let Some(c) = form.control_mut(&id) {
                c.name = format!("{}{}", kind.label(), i);
            }
        }
        form
    }

    #[test]
    fn mapping_table_covers_every_kind_per_toolkit() {
        for kind in ControlKind::ALL {
            assert!(control_mapping(kind, Toolkit::Cosmic).is_some(), "{kind:?}");
        }
        let gtk_unsupported: Vec<_> = ControlKind::ALL
            .iter()
            .filter(|k| control_mapping(**k, Toolkit::Gtk).is_none())
            .collect();
        assert_eq!(gtk_unsupported.len(), 0, "GTK maps all 50");
        let qt_unsupported: Vec<_> = ControlKind::ALL
            .iter()
            .filter(|k| control_mapping(**k, Toolkit::Qt).is_none())
            .collect();
        assert_eq!(qt_unsupported.len(), 1, "Qt Stage 1 gap: WebView only");
        // tok-ui honest count: 37/50 (13 kinds have no
        // primitive yet — see unsupported_reason).
        assert_eq!(Toolkit::TokUi.supported_kinds().len(), 37);
        assert_eq!(
            control_mapping(ControlKind::Button, Toolkit::TokUi),
            Some("button")
        );
        assert!(control_mapping(ControlKind::PasswordBox, Toolkit::TokUi).is_none());
        assert_eq!(Toolkit::TokUi.badge_label(), "TOK-UI");
        assert_eq!(
            Toolkit::from_project_kind(ProjectKind::TokUi),
            Toolkit::TokUi
        );
        assert_eq!(Toolkit::TokUi.project_kind(), ProjectKind::TokUi);
        assert_eq!(
            control_mapping(ControlKind::Button, Toolkit::Gtk),
            Some("gtk4::Button")
        );
        assert_eq!(
            control_mapping(ControlKind::Button, Toolkit::Qt),
            Some("Button")
        );
    }

    #[test]
    fn gtk_program_parses_and_wires_handlers() {
        let form = rich_form();
        let generated = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&generated.code).expect("GTK program parses as Rust");
        assert!(generated.code.contains(GENERATED_PROGRAM_MARKER));
        assert!(generated.code.contains("fn main() -> gtk4::glib::ExitCode"));
        assert!(generated.code.contains("Button::with_label"));
        assert!(generated.code.contains("connect_clicked"));
        assert!(
            generated.code.contains("fn button0_click()"),
            "{}",
            generated.code
        );
        // All 50 kinds map on GTK now: no placeholder,
        // no warning, WebView is the real webkit6 widget.
        assert!(!generated.code.contains("not supported in GTK"));
        assert!(generated.warnings.is_empty(), "{:?}", generated.warnings);
        assert!(generated.code.contains("webkit6::WebView::new()"));
    }

    #[test]
    fn gtk_ui_module_calls_crate_handlers() {
        let form = rich_form();
        let generated = form_to_gtk_ui_module(&form);
        syn::parse_str::<syn::File>(&generated.code).expect("GTK UI module parses");
        assert!(generated
            .code
            .contains("pub fn run() -> gtk4::glib::ExitCode"));
        assert!(generated.code.contains("crate::button0_click()"));
        assert!(!generated.code.contains("fn button0_click()"));
    }

    #[test]
    fn gtk_menu_mask_time_boxes_generate_real_widgets() {
        // GTK 48/50: MenuButton/MaskBox/TimeBox are real
        // widgets now, not placeholders (2026-12-27).
        for kind in [
            ControlKind::MenuButton,
            ControlKind::MaskBox,
            ControlKind::TimeBox,
        ] {
            assert!(Toolkit::Gtk.supports(kind), "{kind:?}");
            assert!(Toolkit::Gtk.unsupported_reason(kind).is_none());
        }
        let mut form = Form::new("FMain", 640, 480);
        let menu = form.add_control(ControlKind::MenuButton, 10, 10);
        let menu_id = menu.id.clone();
        if let Some(c) = form.control_mut(&menu_id) {
            c.name = "FileMenu".into();
            c.text = "File".into();
            c.items = vec!["Open".into(), "Save".into()];
        }
        let mask = form.add_control(ControlKind::MaskBox, 10, 60);
        let mask_id = mask.id.clone();
        if let Some(c) = form.control_mut(&mask_id) {
            c.name = "CodeBox".into();
            c.mask = "##-AA".into();
            c.text = "12-AB".into();
        }
        let time = form.add_control(ControlKind::TimeBox, 10, 110);
        let time_id = time.id.clone();
        if let Some(c) = form.control_mut(&time_id) {
            c.name = "StartTime".into();
            c.text = "23:45".into();
        }
        let generated = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&generated.code).expect("GTK program parses");
        assert!(generated.warnings.is_empty(), "{:?}", generated.warnings);
        for needle in [
            "MenuButton::new()",
            "set_label(Some(\"File\"))",
            "set_popover(Some(&file_menu_popover))",
            "file_menu_click(1); popover.popdown()",
            "fn file_menu_click(selected: usize)",
            "fn mask_prefix_ok(mask: &str, value: &str) -> bool",
            "mask_prefix_ok(\"##-AA\", &value)",
            "set_placeholder_text(Some(\"__-__\"))",
            "code_box_change(&value)",
            "fn step_time(text: &str, minutes: i32) -> String",
            "step_time(entry.text().as_str(), -15)",
            "step_time(entry.text().as_str(), 15)",
            "start_time_change(&next)",
            "set_placeholder_text(Some(\"HH:MM\"))",
        ] {
            assert!(
                generated.code.contains(needle),
                "missing {needle}:\n{}",
                generated.code
            );
        }
        assert_eq!(generated.code.matches("fn mask_prefix_ok").count(), 1);
        assert_eq!(generated.code.matches("fn step_time").count(), 1);
        assert!(!generated.code.contains("not supported in GTK"));
        // UI module: same widgets, crate:: handlers.
        let module = form_to_gtk_ui_module(&form);
        syn::parse_str::<syn::File>(&module.code).expect("GTK UI module parses");
        assert!(
            module.code.contains("crate::file_menu_click(0)"),
            "{}",
            module.code
        );
        assert!(module.code.contains("crate::code_box_change(&value)"));
        // Invalid authored time: honest NOTE, still generates.
        if let Some(c) = form.control_mut(&time_id) {
            c.text = "tea time".into();
        }
        let generated = form_to_gtk_program(&form);
        assert!(
            generated
                .code
                .contains("authored time \"tea time\" is not HH:MM"),
            "{}",
            generated.code
        );
        // Disabled boxes: insensitive, no dead helpers.
        for id in [&menu_id, &mask_id, &time_id] {
            form.control_mut(id).unwrap().enabled = false;
        }
        let generated = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&generated.code).expect("disabled GTK parses");
        assert!(
            !generated.code.contains("fn mask_prefix_ok"),
            "{}",
            generated.code
        );
        assert!(
            !generated.code.contains("fn step_time"),
            "{}",
            generated.code
        );
        assert!(generated.code.contains("set_sensitive(false)"));
    }

    #[test]
    fn gtk_file_chooser_generates_real_dialog() {
        // FileChooser is a real async gtk4::FileDialog
        // now, not a placeholder (2026-12-29).
        assert!(Toolkit::Gtk.supports(ControlKind::FileChooser));
        assert!(Toolkit::Gtk
            .unsupported_reason(ControlKind::FileChooser)
            .is_none());
        let mut form = Form::new("FMain", 640, 480);
        let chooser = form.add_control(ControlKind::FileChooser, 10, 10);
        let chooser_id = chooser.id.clone();
        if let Some(c) = form.control_mut(&chooser_id) {
            c.name = "OpenFile".into();
            c.text = "Open\u{2026}".into();
            c.filter = "*.png, jpg".into();
        }
        let generated = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&generated.code).expect("GTK program parses");
        assert!(generated.warnings.is_empty(), "{:?}", generated.warnings);
        for needle in [
            "use gtk4::gio::prelude::*;",
            "let open_file_button = Button::with_label(\"Open\u{2026}\");",
            "let open_file_path = Label::new(Some(\"(no file chosen)\"));",
            "FileDialog::builder().title(\"Open\u{2026}\").modal(true).build()",
            "filter.add_pattern(\"*.png\");",
            "filter.add_pattern(\"*.jpg\");",
            "dialog.set_filters(Some(&filters));",
            "gtk4::glib::spawn_future_local(async move",
            "dialog.open_future(parent.as_ref()).await",
            "path_label.set_text(&chosen); open_file_change(&chosen);",
            "why.matches(gtk4::DialogError::Dismissed)",
            "fn open_file_change(value: &str)",
        ] {
            assert!(
                generated.code.contains(needle),
                "missing {needle}:\n{}",
                generated.code
            );
        }
        assert!(!generated.code.contains("not supported in GTK"));
        // UI module: same dialog, crate:: handler.
        let module = form_to_gtk_ui_module(&form);
        syn::parse_str::<syn::File>(&module.code).expect("GTK UI module parses");
        assert!(
            module.code.contains("crate::open_file_change(&chosen)"),
            "{}",
            module.code
        );
        // No filter authored: no filter setup emitted.
        form.control_mut(&chooser_id).unwrap().filter.clear();
        let generated = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&generated.code).expect("GTK no-filter parses");
        assert!(
            !generated.code.contains("set_filters"),
            "{}",
            generated.code
        );
        // Disabled: button + label, insensitive, no dialog
        // closure and no dead gio import.
        form.control_mut(&chooser_id).unwrap().enabled = false;
        let generated = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&generated.code).expect("disabled GTK parses");
        assert!(
            !generated.code.contains("open_future"),
            "{}",
            generated.code
        );
        assert!(
            !generated.code.contains("use gtk4::gio::prelude::*;"),
            "{}",
            generated.code
        );
        assert!(generated.code.contains("set_sensitive(false)"));
    }

    #[test]
    fn qml_window_maps_controls_and_warns() {
        let form = rich_form();
        let generated = form_to_qml(&form);
        assert!(generated.code.contains(GENERATED_PROGRAM_MARKER));
        assert!(generated.code.contains("ApplicationWindow"));
        assert!(generated.code.contains("title: \"Rich\""));
        assert!(generated.code.contains("function button0_click()"));
        assert!(generated.code.contains("onClicked: button0_click()"));
        assert!(generated.code.contains("ComboBox"));
        assert!(generated.code.contains("no embedded page in Qt Stage 1"));
        // Only WebView warns now (DateBox is a composed
        // Popup calendar since 2026-12-29).
        assert_eq!(generated.warnings.len(), 1, "{:?}", generated.warnings);
        // Balanced braces: cheap QML syntax sanity in sandbox.
        assert_eq!(
            generated.code.matches('{').count(),
            generated.code.matches('}').count(),
            "{}",
            generated.code
        );
    }

    #[test]
    fn qt_webview_generates_external_open_seam() {
        // Qt stays 49/50: WebView is not a live page
        // (QtWebEngine not in the KDE template), but the
        // placeholder is now the COSMIC seam shape —
        // address + Go opens http(s) externally and fires
        // Load — instead of a dead label.
        assert!(!Toolkit::Qt.supports(ControlKind::WebView));
        assert!(Toolkit::Qt
            .unsupported_reason(ControlKind::WebView)
            .unwrap()
            .contains("external-open seam"));
        let mut form = Form::new("FMain", 640, 480);
        let web = form.add_control(ControlKind::WebView, 10, 10);
        let web_id = web.id.clone();
        if let Some(c) = form.control_mut(&web_id) {
            c.name = "Browser".into();
            c.url = " https://example.com/start ".into();
        }
        let qml = form_to_qml(&form);
        assert_eq!(qml.warnings.len(), 1, "{:?}", qml.warnings);
        assert!(qml.warnings[0].contains("visible placeholder"));
        for needle in [
            "function browser_load(value)",
            "Frame { id: browser;",
            "TextField { id: browserAddress;",
            "text: \"https://example.com/start\"",
            "onAccepted: browser.go();",
            "Button { text: \"Go\"; width: 70; onClicked: browser.go(); }",
            // Load fires only when the external open
            // succeeds; scheme match is case-insensitive
            // and a host is required (shared seam rule).
            "if (Qt.openUrlExternally(value)) { browser_load(value); }",
            "value.toLowerCase()",
            "host === \"\"",
            // Bad ports refuse too (helpers mirror).
            "parseInt(port, 10) <= 65535",
            // DEL/C1 controls refuse too (JS \s misses
            // U+0085; the explicit range covers it).
            r"\u007f-\u009f",
            "only http(s) URLs with a host open externally",
            "no embedded page in Qt Stage 1",
        ] {
            assert!(qml.code.contains(needle), "missing {needle}:\n{}", qml.code);
        }
        // No new import: template imports alone, so a
        // WebView form still loads without QtWebEngine.
        assert!(!qml.code.contains("import QtWebEngine"), "{}", qml.code);
        assert_eq!(
            qml.code.matches('{').count(),
            qml.code.matches('}').count(),
            "QML braces balanced:\n{}",
            qml.code
        );
        // Disabled: URL shown, no Go/Enter wiring, handler
        // stub still generated but unreachable.
        form.control_mut(&web_id).unwrap().enabled = false;
        let qml = form_to_qml(&form);
        assert!(qml.code.contains("enabled: false"), "{}", qml.code);
        assert!(!qml.code.contains("browser.go()"), "{}", qml.code);
        assert!(
            qml.code.contains("text: \"https://example.com/start\""),
            "{}",
            qml.code
        );
        // Blank URL: address starts empty with the https
        // placeholder; Go refuses non-http(s) out loud.
        let c = form.control_mut(&web_id).unwrap();
        c.enabled = true;
        c.url.clear();
        let qml = form_to_qml(&form);
        assert!(qml.code.contains("text: \"\""), "{}", qml.code);
        assert!(qml.code.contains("placeholderText:"), "{}", qml.code);
    }

    #[test]
    fn qt_urllabel_opens_only_through_the_shared_seam_rule() {
        // The Qt URLLabel used to open any authored href
        // unguarded and fire Click first. It now runs the
        // same JS check as the WebView go() (one shared
        // snippet, QML_EXTERNAL_URL_CHECK_JS) and fires
        // Click only when the open succeeded.
        let mut form = Form::new("FMain", 640, 480);
        let link = form.add_control(ControlKind::URLLabel, 10, 10);
        let link_id = link.id.clone();
        if let Some(c) = form.control_mut(&link_id) {
            c.name = "Docs".into();
            c.text = "Docs".into();
            c.url = "https://example.com/docs".into();
        }
        let qml = form_to_qml(&form);
        for needle in [
            "onLinkActivated: function(link) { var value = link.trim();",
            "var externalOk = !(",
            r"\u007f-\u009f",
            "if (!externalOk) { console.log(\"not opening \"",
            "if (Qt.openUrlExternally(value)) { docs_click(); }",
            "only http(s) URLs with a host open externally",
        ] {
            assert!(qml.code.contains(needle), "missing {needle}:\n{}", qml.code);
        }
        // The old unguarded shape is gone.
        assert!(
            !qml.code
                .contains("docs_click(); Qt.openUrlExternally(link)"),
            "{}",
            qml.code
        );
        assert_eq!(
            qml.code.matches('{').count(),
            qml.code.matches('}').count(),
            "QML braces balanced:\n{}",
            qml.code
        );
    }

    #[test]
    fn warnings_cover_nesting_and_menus() {
        let mut form = Form::new("FMain", 640, 480);
        let panel = form.add_control(ControlKind::Panel, 0, 0);
        let panel_id = panel.id.clone();
        let button = form.add_control(ControlKind::Button, 10, 10);
        let button_id = button.id.clone();
        form.control_mut(&button_id).unwrap().parent = Some(panel_id);
        form.menus.push(crate::form::FormMenu::new("File"));
        let warnings = generation_warnings(&form, Toolkit::Gtk);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].contains("flattens nesting"));
        assert!(warnings[1].contains("menus"));
    }

    #[test]
    fn toolkit_from_project_kind() {
        assert_eq!(Toolkit::from_project_kind(ProjectKind::Kde), Toolkit::Qt);
        assert_eq!(Toolkit::from_project_kind(ProjectKind::Gnome), Toolkit::Gtk);
        assert_eq!(
            Toolkit::from_project_kind(ProjectKind::Graphical),
            Toolkit::Cosmic
        );
    }

    #[test]
    fn gap_controls_gtk_and_qml() {
        // Mapping counts honest: GTK 50/50, Qt 49/50.
        let gtk_mapped = ControlKind::ALL
            .iter()
            .filter(|k| control_mapping(**k, Toolkit::Gtk).is_some())
            .count();
        let qt_mapped = ControlKind::ALL
            .iter()
            .filter(|k| control_mapping(**k, Toolkit::Qt).is_some())
            .count();
        assert_eq!((gtk_mapped, qt_mapped), (50, 49));
        let mut form = Form::new("FMain", 900, 600);
        for kind in [
            ControlKind::GridView,
            ControlKind::TreeView,
            ControlKind::ListView,
        ] {
            form.add_control(kind, 10, 10);
        }
        let gtk = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&gtk.code).expect("GTK parses");
        for needle in [
            "ListStore::new",
            "TreeStore::new",
            "TreeView::with_model",
            "TreeViewColumn::new",
            "set_headers_visible(true)",
            "connect_row_expanded",
            "fn grid_view1_select(selected: usize)",
        ] {
            assert!(gtk.code.contains(needle), "missing {needle}:\n{}", gtk.code);
        }
        assert!(gtk.warnings.is_empty(), "{:?}", gtk.warnings);
        let qml = form_to_qml(&form);
        for needle in [
            "TableView",
            "TableModel",
            "TableModelColumn",
            "ListView (tree delegate)",
            "onDoubleClicked",
            "function tree_view1_select(selected)",
        ] {
            if needle.starts_with("ListView (") {
                continue; // mapping label, not QML text
            }
            assert!(qml.code.contains(needle), "missing {needle}:\n{}", qml.code);
        }
        assert_eq!(
            qml.code.matches('{').count(),
            qml.code.matches('}').count(),
            "{}",
            qml.code
        );
        assert!(qml.warnings.is_empty(), "{:?}", qml.warnings);
        // SelectionMode::None warns on both toolkits.
        form.controls[0].selection_mode = SelectionMode::None;
        assert!(form_to_gtk_program(&form)
            .warnings
            .iter()
            .any(|w| w.contains("SelectionMode is None")));
        assert!(form_to_qml(&form)
            .warnings
            .iter()
            .any(|w| w.contains("SelectionMode is None")));
    }

    #[test]
    fn gambas_properties_gtk_and_qml() {
        let mut form = Form::new("FMain", 640, 480);
        let id = form.add_control(ControlKind::Button, 10, 10).id.clone();
        {
            let c = form.control_mut(&id).unwrap();
            c.tooltip = "Save it".into();
            c.tag = "row-7".into();
            c.border = BorderStyle::Raised;
            c.shortcut = "Ctrl+S".into();
            c.font_family = "DejaVu Sans".into();
            c.font_size = 14;
            c.font_bold = true;
        }
        let gtk = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&gtk.code).expect("GTK parses");
        assert!(
            gtk.code.contains("set_tooltip_text(Some(\"Save it\"))"),
            "{}",
            gtk.code
        );
        assert!(gtk.code.contains("CONTROL_TAGS"), "{}", gtk.code);
        assert!(gtk.code.contains("row-7"), "{}", gtk.code);
        assert!(gtk.code.contains("font-family"), "{}", gtk.code);
        assert!(gtk.code.contains("border: 2px outset"), "{}", gtk.code);
        // GTK wires the Button Shortcut window-wide now
        // (COSMIC/Qt parity) — no not-wired warning.
        assert!(
            !gtk.warnings.iter().any(|w| w.contains("Shortcut")),
            "{:?}",
            gtk.warnings
        );
        assert!(
            gtk.code.contains("gtk4::EventControllerKey::new()"),
            "{}",
            gtk.code
        );
        assert!(
            gtk.code.contains("CONTROL_MASK") && gtk.code.contains("eq_ignore_ascii_case(&'S')"),
            "{}",
            gtk.code
        );
        let qml = form_to_qml(&form);
        assert!(
            qml.code.contains("ToolTip.text: \"Save it\""),
            "{}",
            qml.code
        );
        assert!(
            qml.code.contains("property string tag: \"row-7\""),
            "{}",
            qml.code
        );
        assert!(
            qml.code.contains("font.family: \"DejaVu Sans\""),
            "{}",
            qml.code
        );
        assert!(qml.code.contains("font.pointSize: 14"), "{}", qml.code);
        assert!(qml.code.contains("font.bold: true"), "{}", qml.code);
        assert!(
            qml.code.contains("Shortcut { sequence: \"Ctrl+S\""),
            "{}",
            qml.code
        );
        assert!(
            qml.warnings.iter().any(|w| w.contains("Border")),
            "{:?}",
            qml.warnings
        );
    }

    #[test]
    fn gtk_button_shortcuts_wire_first_claim_only() {
        // COSMIC/Qt parity: GTK fires a Button's Shortcut
        // window-wide. Claim order matches
        // property_warnings: menu first, then enabled
        // Buttons in form order; duplicates, disabled and
        // hidden buttons never wire.
        let mut form = Form::new("FMain", 640, 480);
        let mut menu = crate::form::FormMenu::new("File");
        let mut open = crate::form::MenuItem::new("Open");
        open.shortcut = "Ctrl+O".into();
        menu.items.push(open);
        form.menus.push(menu);
        let add = |form: &mut Form, shortcut: &str, enabled: bool, visible: bool| {
            let id = form.add_control(ControlKind::Button, 10, 10).id.clone();
            let c = form.control_mut(&id).unwrap();
            c.shortcut = shortcut.into();
            c.enabled = enabled;
            c.visible = visible;
        };
        add(&mut form, "Ctrl+S", true, true); // Button1: wires
        add(&mut form, "ctrl+s", true, true); // duplicate: silent
        add(&mut form, "Ctrl+O", true, true); // menu claimed it
        add(&mut form, "Alt+F4", false, true); // disabled
        add(&mut form, "F5", true, false); // hidden: claims, no wire
        add(&mut form, "F5", true, true); // duplicate of hidden
        add(&mut form, "Shift+Enter", true, true); // named key wires
        let gtk = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&gtk.code).expect("GTK parses");
        assert_eq!(
            gtk.code.matches("EventControllerKey::new()").count(),
            1,
            "{}",
            gtk.code
        );
        assert!(gtk.code.contains("button1_click(); return"), "{}", gtk.code);
        assert!(
            gtk.code.contains("gtk4::gdk::Key::Return")
                && gtk.code.contains("gtk4::gdk::Key::KP_Enter")
                && gtk.code.contains("SHIFT_MASK"),
            "{}",
            gtk.code
        );
        for absent in [
            "button2_click(); return",
            "button3_click(); return",
            "button4_click(); return",
            "button5_click(); return",
            "button6_click(); return",
            "Key::F4",
            "Key::F5",
        ] {
            assert!(!gtk.code.contains(absent), "{absent} in {}", gtk.code);
        }
        // Exact-modifier compare, lock state masked out.
        assert!(gtk.code.contains("let mods = state & ("), "{}", gtk.code);
        // UI module calls the crate-root handler.
        let module = form_to_gtk_ui_module(&form);
        syn::parse_str::<syn::File>(&module.code).expect("GTK module parses");
        assert!(
            module.code.contains("crate::button1_click(); return"),
            "{}",
            module.code
        );
        // No shortcut anywhere: no controller emitted.
        let plain = form_to_gtk_program(&Form::new("FMain", 640, 480));
        assert!(!plain.code.contains("EventControllerKey"), "{}", plain.code);
    }

    #[test]
    fn toolkit_filtered_toolbox_counts_and_toggle() {
        // 2026-12-16: GTK project shows just GTK
        // tools. Counts from the mapping table.
        assert_eq!(Toolkit::Gtk.badge_label(), "GTK");
        assert_eq!(Toolkit::Qt.badge_label(), "Qt");
        assert_eq!(Toolkit::Cosmic.badge_label(), "COSMIC");
        assert_eq!(Toolkit::Gtk.supported_kinds().len(), 50);
        assert_eq!(Toolkit::Qt.supported_kinds().len(), 49);
        assert_eq!(Toolkit::Cosmic.supported_kinds().len(), 50);
        assert_eq!(Toolkit::TokUi.supported_kinds().len(), 37);
        // tok-ui common panel: 10 of 12 (TextArea and
        // Dropdown have no primitive yet, so they hide).
        assert_eq!(Toolkit::TokUi.common_kinds().len(), 10);
        for toolkit in [Toolkit::Gtk, Toolkit::Qt, Toolkit::Cosmic, Toolkit::TokUi] {
            assert_eq!(
                toolkit.common_kinds().len(),
                if toolkit == Toolkit::TokUi { 10 } else { 12 },
                "{toolkit:?}"
            );
            let groups = all_tools_for_toolkit(toolkit, "", false);
            let rows: Vec<_> = groups.iter().flat_map(|(_, r)| r).collect();
            assert_eq!(rows.len(), toolkit.supported_kinds().len());
            assert!(rows.iter().all(|r| r.supported));
        }
        // Unsupported hidden by default, revealed greyed
        // (supported=false) with a reason by the toggle.
        // GTK maps all 50 since WebView landed on webkit6
        // (2026-12-29): FileChooser and WebView both show
        // as real, supported tools.
        let gtk = all_tools_for_toolkit(Toolkit::Gtk, "filechooser", false);
        assert_eq!(gtk[0].1[0].kind, ControlKind::FileChooser);
        assert!(gtk[0].1[0].supported);
        let gtk = all_tools_for_toolkit(Toolkit::Gtk, "webview", false);
        let row = gtk[0].1[0];
        assert_eq!(row.kind, ControlKind::WebView);
        assert!(row.supported);
        assert!(Toolkit::Gtk
            .unsupported_reason(ControlKind::WebView)
            .is_none());
        // Search within the filtered set.
        let qt = all_tools_for_toolkit(Toolkit::Qt, "calendar", false);
        assert_eq!(qt[0].1[0].kind, ControlKind::DateBox);
        assert!(qt[0].1[0].supported, "DateBox shows on Qt: {qt:?}");
        let qt = all_tools_for_toolkit(Toolkit::Qt, "button", false);
        assert!(qt.iter().flat_map(|(_, r)| r).all(|r| r.supported));
        assert!(qt
            .iter()
            .flat_map(|(_, r)| r)
            .any(|r| r.kind == ControlKind::Button));
    }

    #[test]
    fn form_unsupported_controls_warn_not_removed() {
        let mut form = Form::new("FMain", 640, 480);
        form.add_control(ControlKind::WebView, 0, 0);
        form.add_control(ControlKind::Button, 0, 60);
        // GTK maps WebView (webkit6) now: no warning.
        assert!(form_unsupported_warnings(&form, Toolkit::Gtk).is_empty());
        let warnings = form_unsupported_warnings(&form, Toolkit::Qt);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("WebView"), "{warnings:?}");
        assert!(warnings[0].contains("stays on the form"), "{warnings:?}");
        assert_eq!(form.controls.len(), 2, "nothing removed");
        assert!(form_unsupported_warnings(&form, Toolkit::Cosmic).is_empty());
        assert_eq!(form_unsupported_warnings(&form, Toolkit::Qt).len(), 1);
    }

    #[test]
    fn tui_component_maps_controls_and_warns() {
        let mut form = Form::new("FMain", 640, 480);
        form.title = "Hello tok-ui".to_string();
        let b = form.add_control(ControlKind::Button, 10, 10);
        let bid = b.id.clone();
        if let Some(c) = form.control_mut(&bid) {
            c.name = "Button1".to_string();
            c.text = "Hello".to_string();
            c.tooltip = "Say hi".to_string();
        }
        let t = form.add_control(ControlKind::TextBox, 200, 10);
        let tid = t.id.clone();
        if let Some(c) = form.control_mut(&tid) {
            c.name = "NameBox".to_string();
            c.placeholder = "Your name".to_string();
        }
        form.add_control(ControlKind::PasswordBox, 10, 80);
        form.add_control(ControlKind::Timer, 10, 140);
        let generated = form_to_tui(&form);
        assert!(
            generated.code.contains(GENERATED_PROGRAM_MARKER),
            "{}",
            generated.code
        );
        assert!(
            generated.code.contains("window \"Hello tok-ui\""),
            "{}",
            generated.code
        );
        // Same-y controls share a flow row.
        assert!(generated.code.contains("row gap=2"), "{}", generated.code);
        assert!(
            generated.code.contains("button \"Hello\" id=button1"),
            "{}",
            generated.code
        );
        assert!(
            generated.code.contains("input \"Your name\" id=name_box"),
            "{}",
            generated.code
        );
        assert!(
            generated.code.contains("not supported in tok-ui yet"),
            "placeholder visible: {}",
            generated.code
        );
        assert!(
            generated.code.contains("setInterval in the handler file"),
            "{}",
            generated.code
        );
        assert!(
            generated
                .warnings
                .iter()
                .any(|w| w.contains("ToolTip is not generated")),
            "{:?}",
            generated.warnings
        );
        assert!(
            generated.warnings.iter().any(|w| w.contains("flow layout")),
            "{:?}",
            generated.warnings
        );
        // Brace balance (the .tui grammar's block shape).
        assert_eq!(
            generated.code.matches('{').count(),
            generated.code.matches('}').count(),
            "{}",
            generated.code
        );
    }

    #[test]
    fn tok_ui_js_handlers_bind_click_and_timer() {
        let mut form = Form::new("FMain", 640, 480);
        let b = form.add_control(ControlKind::Button, 10, 10);
        let bid = b.id.clone();
        if let Some(c) = form.control_mut(&bid) {
            c.name = "Button1".to_string();
        }
        form.add_control(ControlKind::Timer, 10, 80);
        form.add_control(ControlKind::Slider, 10, 140);
        let js = form_to_tok_ui_js(&form);
        assert!(js.code.contains("function button1_click()"), "{}", js.code);
        assert!(
            js.code
                .contains("ui.on(\"button1\", \"click\", button1_click)"),
            "{}",
            js.code
        );
        assert!(js.code.contains("setInterval("), "{}", js.code);
        assert!(
            js.code.contains("no per-control"),
            "slider honest note: {}",
            js.code
        );
        // Missing-stub insertion is append-only.
        let missing = tok_ui_js_missing_stubs(&form, &js.code);
        assert!(missing.is_empty(), "{missing}");
        let missing = tok_ui_js_missing_stubs(&form, "// empty\n");
        assert!(missing.contains("function button1_click()"), "{missing}");
    }

    #[test]
    fn timer_enabled_is_initial_state_and_start_stop_exist() {
        let mut form = Form::new("FMain", 640, 480);
        let on = form.add_control(ControlKind::Timer, 10, 10).id.clone();
        form.control_mut(&on).unwrap().interval_ms = 250;
        let off = form.add_control(ControlKind::Timer, 10, 60).id.clone();
        {
            let c = form.control_mut(&off).unwrap();
            c.enabled = false;
            // Hidden chip must not stop a Timer generating.
            c.visible = false;
        }
        let gtk = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&gtk.code).expect("GTK parses");
        assert!(gtk.code.contains("pub fn timer1_start()"), "{}", gtk.code);
        assert!(gtk.code.contains("pub fn timer2_stop()"), "{}", gtk.code);
        assert!(gtk.code.contains("timer1_start();"), "{}", gtk.code);
        assert!(
            gtk.code.contains("Timer `Timer2` is disabled"),
            "{}",
            gtk.code
        );
        let qml = form_to_qml(&form);
        assert!(qml.code.contains("running: true"), "{}", qml.code);
        assert!(qml.code.contains("running: false"), "{}", qml.code);
        assert!(qml.code.contains("interval: 250"), "{}", qml.code);
        let js = form_to_tok_ui_js(&form);
        assert!(js.code.contains("function timer1_start()"), "{}", js.code);
        assert!(js.code.contains("function timer2_stop()"), "{}", js.code);
        assert!(js.code.contains("timer1_start();"), "{}", js.code);
        assert!(
            js.code.contains("Timer `Timer2` is disabled"),
            "{}",
            js.code
        );
        assert!(!js.code.contains("timer2_start();"), "{}", js.code);
    }

    #[test]
    fn font_chooser_bold_italic_reach_gtk_and_qt() {
        let mut form = Form::new("FMain", 640, 480);
        let id = form
            .add_control(ControlKind::FontChooser, 10, 10)
            .id
            .clone();
        let c = form.control_mut(&id).unwrap();
        c.font_family = "DejaVu Sans".into();
        c.font_size = 14;
        c.font_bold = true;
        c.font_italic = true;
        let gtk = form_to_gtk_program(&form);
        assert!(
            gtk.code.contains("\"DejaVu Sans Bold Italic 14\""),
            "{}",
            gtk.code
        );
        let qml = form_to_qml(&form);
        assert!(
            qml.code.contains("bold: true, italic: true"),
            "{}",
            qml.code
        );
    }

    #[test]
    fn gap_batch2_toolkit_codegen_and_counts() {
        assert_eq!(Toolkit::Cosmic.supported_kinds().len(), 50);
        assert_eq!(Toolkit::Gtk.supported_kinds().len(), 50);
        assert_eq!(Toolkit::Qt.supported_kinds().len(), 49);
        assert_eq!(Toolkit::TokUi.supported_kinds().len(), 37);
        let mut form = Form::new("FMain", 1000, 700);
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
            form.add_control(kind, 10, 10);
        }
        let gtk = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&gtk.code).expect("GTK parses");
        for needle in [
            "DrawingArea::new",
            "set_draw_func",
            "Paned::new",
            "ComboBoxText::new_with_entry",
            "EntryCompletion::new",
            "set_digits(2 as u32)",
            // MaskBox/TimeBox real GTK widgets since
            // 2026-12-27 (were Stage 1 placeholders).
            "fn mask_prefix_ok",
            "fn step_time",
        ] {
            assert!(gtk.code.contains(needle), "GTK missing {needle}");
        }
        assert!(gtk.warnings.is_empty(), "{:?}", gtk.warnings);
        let qml = form_to_qml(&form);
        for needle in [
            "Canvas {",
            "RowLayout",
            "ColumnLayout",
            "SplitView",
            "editable: true",
            "inputMask:",
            "99:99;_",
        ] {
            assert!(
                qml.code.contains(needle),
                "QML missing {needle}:\n{}",
                qml.code
            );
        }
        assert_eq!(
            qml.code.matches('{').count(),
            qml.code.matches('}').count(),
            "QML braces balanced"
        );
        assert!(qml.warnings.is_empty(), "{:?}", qml.warnings);
        let tui = form_to_tui(&form);
        for needle in [
            "row id=",
            "col id=",
            "spacer",
            "not supported in tok-ui yet",
        ] {
            assert!(
                tui.code.contains(needle),
                "tui missing {needle}:\n{}",
                tui.code
            );
        }
        // DrawingArea/Splitter/MaskBox placeholders warned.
        assert_eq!(
            tui.warnings
                .iter()
                .filter(|w| w.contains("no tok-ui mapping") || w.contains("placeholder"))
                .count(),
            3,
            "{:?}",
            tui.warnings
        );
    }
    #[test]
    fn qt_datebox_generates_composed_calendar_and_gtk_opens_authored() {
        // Qt 48/50 -> 49/50 (2026-12-29): DateBox is a
        // Button + Popup calendar composed from the template
        // imports; only WebView (QtWebEngine) remains.
        // GTK DateBox also opens on the authored date now
        // (it silently opened on today before).
        assert!(Toolkit::Qt.supports(ControlKind::DateBox));
        assert!(Toolkit::Qt
            .unsupported_reason(ControlKind::DateBox)
            .is_none());
        let mut form = Form::new("FMain", 640, 480);
        let date = form.add_control(ControlKind::DateBox, 10, 10);
        let date_id = date.id.clone();
        if let Some(c) = form.control_mut(&date_id) {
            c.name = "StartDate".into();
            c.text = "2024-02-29".into();
        }
        let qml = form_to_qml(&form);
        assert!(qml.warnings.is_empty(), "{:?}", qml.warnings);
        for needle in [
            "function start_date_change(value)",
            "text: \"2024-02-29\"",
            "onClicked: startDatePopup.open()",
            "property string selected: \"2024-02-29\"",
            "property int viewYear: 2024",
            "property int viewMonth: 1",
            "function daysInMonth(y, m) { return new Date(y, m + 1, 0).getDate(); }",
            "startDatePopup.shift(-1)",
            "startDatePopup.shift(1)",
            "model: 42",
            "start_date_change(value);",
        ] {
            assert!(qml.code.contains(needle), "missing {needle}:\n{}", qml.code);
        }
        assert!(!qml.code.contains("not supported in Qt"));
        assert!(!qml.code.contains("QtWebEngine"));
        assert_eq!(
            qml.code.matches('{').count(),
            qml.code.matches('}').count(),
            "QML braces balanced:\n{}",
            qml.code
        );
        // GTK: authored leap day selected before the
        // day-selected handler connects (no startup Change).
        let gtk = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&gtk.code).expect("GTK DateBox parses");
        assert!(gtk.warnings.is_empty(), "{:?}", gtk.warnings);
        let select_at = gtk
            .code
            .find("DateTime::from_local(2024, 2, 29, 0, 0, 0.0)")
            .unwrap();
        let connect_at = gtk.code.find("connect_day_selected").unwrap();
        assert!(select_at < connect_at, "{}", gtk.code);
        assert!(gtk.code.contains("start_date.select_day(&date)"));
        let module = form_to_gtk_ui_module(&form);
        syn::parse_str::<syn::File>(&module.code).expect("GTK DateBox module parses");
        assert!(module.code.contains("crate::start_date_change("));
        // Blank: Qt opens on today, button invites a pick;
        // GTK emits no select_day and no NOTE.
        form.control_mut(&date_id).unwrap().text.clear();
        let qml = form_to_qml(&form);
        assert!(qml
            .code
            .contains("property int viewYear: new Date().getFullYear()"));
        assert!(qml.code.contains("Pick date"));
        let gtk = form_to_gtk_program(&form);
        assert!(!gtk.code.contains("select_day"), "{}", gtk.code);
        assert!(!gtk.code.contains("authored date"), "{}", gtk.code);
        // Invalid authored date: honest NOTE both sides,
        // calendar opens on today, still generates.
        form.control_mut(&date_id).unwrap().text = "2026-02-29".into();
        let qml = form_to_qml(&form);
        assert!(
            qml.code
                .contains("authored date \"2026-02-29\" is not YYYY-MM-DD"),
            "{}",
            qml.code
        );
        let gtk = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&gtk.code).expect("GTK invalid date parses");
        assert!(
            gtk.code
                .contains("authored date \"2026-02-29\" is not YYYY-MM-DD"),
            "{}",
            gtk.code
        );
        assert!(!gtk.code.contains("select_day"), "{}", gtk.code);
        // Disabled Qt: date shows, popup never opens,
        // handler not wired.
        form.control_mut(&date_id).unwrap().text = "2026-12-15".into();
        form.control_mut(&date_id).unwrap().enabled = false;
        let qml = form_to_qml(&form);
        assert!(qml.code.contains("enabled: false"), "{}", qml.code);
        assert!(!qml.code.contains("startDatePopup.open()"), "{}", qml.code);
        assert!(
            !qml.code.contains("start_date_change(value);"),
            "{}",
            qml.code
        );
    }

    #[test]
    fn gtk_webview_generates_real_webkit_page() {
        // GTK 50/50: WebView is a live webkit6 page
        // (2026-12-29), the last GTK placeholder gone.
        let mut form = Form::new("FMain", 800, 600);
        let web = form.add_control(ControlKind::WebView, 10, 10);
        let web_id = web.id.clone();
        if let Some(c) = form.control_mut(&web_id) {
            c.name = "Browser".into();
            c.url = " https://example.com/docs ".into();
        }
        assert!(form_needs_webkit6(&form));
        let generated = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&generated.code).expect("GTK program parses");
        assert!(generated.warnings.is_empty(), "{:?}", generated.warnings);
        for needle in [
            "use webkit6::prelude::*;",
            "libwebkitgtk-6.0-dev",
            "let browser = webkit6::WebView::new();",
            "browser.connect_load_changed(|view, event| if event == webkit6::LoadEvent::Finished { browser_load(view.uri().as_deref().unwrap_or(\"\")); });",
            "browser.connect_load_failed(",
            "Browser: failed to load {uri}: {error}",
            "browser.load_uri(\"https://example.com/docs\");",
            "fn browser_load(value: &str)",
        ] {
            assert!(
                generated.code.contains(needle),
                "missing {needle}:\n{}",
                generated.code
            );
        }
        // Handlers connect before load_uri (no missed
        // Finished), and no designer chrome leaks into
        // the generated program: no seam/address-bar/
        // placeholder paint, just the page widget.
        let connect_at = generated.code.find("connect_load_changed").unwrap();
        let load_at = generated.code.find("load_uri").unwrap();
        assert!(connect_at < load_at, "{}", generated.code);
        for chrome in ["Pluto embed seam", "not supported in GTK", "◎", "Address"] {
            assert!(!generated.code.contains(chrome), "chrome leak {chrome}");
        }
        // UI module: same page, crate:: handler.
        let module = form_to_gtk_ui_module(&form);
        syn::parse_str::<syn::File>(&module.code).expect("GTK UI module parses");
        assert!(module.code.contains("crate::browser_load(view.uri()"));
        // Blank URL: honest NOTE, no load_uri, still real.
        form.control_mut(&web_id).unwrap().url = String::new();
        let generated = form_to_gtk_program(&form);
        assert!(generated.code.contains("has no URL set"));
        assert!(!generated.code.contains(".load_uri("));
        // Disabled: page still loads, handler not wired.
        form.control_mut(&web_id).unwrap().url = "https://example.com".into();
        form.control_mut(&web_id).unwrap().enabled = false;
        let generated = form_to_gtk_program(&form);
        assert!(generated.code.contains("load_uri(\"https://example.com\")"));
        assert!(!generated.code.contains("connect_load_changed"));
        assert!(generated.code.contains("set_sensitive(false)"));
        // Hidden WebView: generates nothing, needs no dep.
        form.control_mut(&web_id).unwrap().visible = false;
        assert!(!form_needs_webkit6(&form));
        let generated = form_to_gtk_program(&form);
        assert!(!generated.code.contains("webkit6"), "{}", generated.code);
        // WebView-free form: no webkit import at all, so
        // the GNOME template needs no WebKitGTK libraries.
        let plain = Form::new("FMain", 640, 480);
        assert!(!form_to_gtk_program(&plain).code.contains("webkit6"));
    }

    #[test]
    fn gap_batch3_toolkit_codegen_and_counts() {
        // Honest counts: COSMIC 50/50 (WebView = Pluto
        // embed seam placeholder), GTK 50/50 (WebView =
        // real webkit6 page, FileChooser async dialog),
        // Qt 49/50 (no QtWebEngine
        // import), tok-ui 37/50 (no WebView/Font/Color).
        assert_eq!(Toolkit::Cosmic.supported_kinds().len(), 50);
        assert_eq!(Toolkit::Gtk.supported_kinds().len(), 50);
        assert_eq!(Toolkit::Qt.supported_kinds().len(), 49);
        assert_eq!(Toolkit::TokUi.supported_kinds().len(), 37);
        for toolkit in [Toolkit::Qt, Toolkit::TokUi] {
            assert!(!toolkit.supports(ControlKind::WebView), "{toolkit:?}");
            assert!(
                toolkit
                    .unsupported_reason(ControlKind::WebView)
                    .unwrap()
                    .contains("placeholder"),
                "{toolkit:?}"
            );
        }
        assert!(Toolkit::Cosmic.supports(ControlKind::WebView));
        assert!(Toolkit::Gtk.supports(ControlKind::WebView));
        assert!(Toolkit::Gtk
            .unsupported_reason(ControlKind::WebView)
            .is_none());
        assert_eq!(
            control_mapping(ControlKind::WebView, Toolkit::Gtk),
            Some("webkit6::WebView")
        );
        assert!(Toolkit::Qt
            .unsupported_reason(ControlKind::WebView)
            .unwrap()
            .contains("QtWebEngine"));
        for kind in [ControlKind::FontChooser, ControlKind::ColorChooser] {
            assert!(!Toolkit::TokUi.supports(kind), "{kind:?}");
            assert!(Toolkit::Gtk.supports(kind) && Toolkit::Qt.supports(kind));
        }

        let mut form = Form::new("FMain", 1200, 800);
        for (i, kind) in [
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
        ]
        .into_iter()
        .enumerate()
        {
            form.add_control(kind, 10, 10 + i as i32 * 70);
        }

        // COSMIC: seam warning, not an unsupported warning.
        let cosmic_warnings = generation_warnings(&form, Toolkit::Cosmic);
        assert!(
            cosmic_warnings
                .iter()
                .any(|w| w.contains("Pluto embed seam placeholder")),
            "{cosmic_warnings:?}"
        );
        assert!(
            !cosmic_warnings.iter().any(|w| w.contains("no COSMIC")),
            "{cosmic_warnings:?}"
        );

        let gtk = form_to_gtk_program(&form);
        syn::parse_str::<syn::File>(&gtk.code).expect("GTK parses");
        for needle in [
            "ListBox::new",
            "connect_row_selected",
            "TreeStore::new",
            "FontDialogButton::new",
            "connect_font_desc_notify",
            "ColorDialogButton::new",
            "Expander::new",
            "connect_expanded_notify",
            "IconView::with_model",
            "connect_selection_changed",
            "LinkButton::with_label",
            "add_css_class(\"monospace\")",
            "use webkit6::prelude::*;",
            "webkit6::WebView::new()",
            "load_uri(\"https://example.com\")",
            "connect_load_changed",
            "web_view1_load(view.uri().as_deref().unwrap_or(\"\"))",
            "fn file_view1_select(selected: usize)",
            "fn font_chooser1_change(value: &str)",
            "fn expander1_toggle(checked: bool)",
            "fn button_box1_click(selected: usize)",
            "fn web_view1_load(value: &str)",
        ] {
            assert!(
                gtk.code.contains(needle),
                "GTK missing {needle}:\n{}",
                gtk.code
            );
        }
        assert!(gtk.warnings.is_empty(), "{:?}", gtk.warnings);
        assert!(!gtk.code.contains("not supported in GTK"));

        let qml = form_to_qml(&form);
        for needle in [
            "ListView {",
            "FontDialog {",
            "ColorDialog {",
            "Frame {",
            "GridView {",
            "textFormat: Text.RichText",
            "onLinkActivated",
            "DialogButtonBox {",
            "no embedded page in Qt Stage 1",
            "function file_view1_select(selected)",
            "function font_chooser1_change(value)",
            "function expander1_toggle(checked)",
            "function button_box1_click(selected)",
            "function web_view1_load(value)",
        ] {
            assert!(
                qml.code.contains(needle),
                "QML missing {needle}:\n{}",
                qml.code
            );
        }
        assert_eq!(
            qml.code.matches('{').count(),
            qml.code.matches('}').count(),
            "QML braces balanced:\n{}",
            qml.code
        );

        let tui = form_to_tui(&form);
        for needle in [
            "list w=",
            "item \"  > Documents\"",
            "card id=expander1",
            "toggle \"Details\"",
            "grid id=icon_view1",
            "icon=folder",
            "label \"Visit website <https://example.com>\"",
            "label \"12:00:00\" id=l_c_d_label1 bold",
            "row id=button_box1",
            "button \"OK\" id=button_box10",
            "not supported in tok-ui yet",
        ] {
            assert!(
                tui.code.contains(needle),
                "tui missing {needle}:\n{}",
                tui.code
            );
        }
        assert_eq!(
            tui.code.matches('{').count(),
            tui.code.matches('}').count(),
            "tui braces balanced:\n{}",
            tui.code
        );
        // WebView/FontChooser/ColorChooser placeholders.
        assert_eq!(
            tui.warnings
                .iter()
                .filter(|w| w.contains("no tok-ui mapping") || w.contains("placeholder"))
                .count(),
            3,
            "{:?}",
            tui.warnings
        );
        let js = form_to_tok_ui_js(&form);
        for needle in [
            "function file_view1_select(selected)",
            "function expander1_toggle(checked)",
            "function button_box1_click(selected)",
            "ui.on(\"button_box10\", \"click\"",
            "ui.on(\"u_r_l_label1\", \"click\", u_r_l_label1_click)",
        ] {
            assert!(
                js.code.contains(needle),
                "js missing {needle}:\n{}",
                js.code
            );
        }
    }
}
