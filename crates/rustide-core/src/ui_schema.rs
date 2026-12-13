//! v5 tree form schema (`ui_schema.rs`, spec section 4).
//!
//! The visual form is a serializable widget *tree* (Row / Column
//! containers with nested children), not the flat absolute-position
//! control list in [`crate::form`]. A `.form.ron` file is the source of
//! truth; [`crate::codegen::generate_ui_file`] turns it into a
//! `*.ui.rs` module. The old flat `.form.json` model is untouched and
//! keeps working alongside this one.
//!
//! The schema captures three things at once: widget hierarchy, state
//! fields (for stateful widgets like inputs or togglers), and message
//! variants (for events like button clicks).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A whole form: the generated struct / message enum names, how the
/// form is presented (spec section 16), and the widget tree root.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormSchema {
    /// e.g. `"MainForm"`.
    pub struct_name: String,
    /// e.g. `"MainFormMessage"`.
    pub message_enum_name: String,
    /// How the form compiles: main window, secondary window, modal.
    /// Defaults to [`FormKind::MainWindow`] when absent from the RON,
    /// so schemas written before this field existed still load.
    #[serde(default)]
    pub kind: FormKind,
    /// Window / dialog title. Defaults to empty when absent.
    #[serde(default)]
    pub title: String,
    pub root: WidgetNode,
}

impl FormSchema {
    /// An empty form: a root Column (`"root_column"`, spacing 12,
    /// Fill/Fill, padding 16) with no children, so the canvas has a
    /// drop target on first open (spec sections 11 and 18).
    pub fn default_empty() -> Self {
        Self {
            struct_name: "MainForm".to_string(),
            message_enum_name: "MainFormMessage".to_string(),
            kind: FormKind::MainWindow,
            title: String::new(),
            root: WidgetNode {
                id: "root_column".to_string(),
                kind: WidgetKind::Column {
                    spacing: 12,
                    children: Vec::new(),
                },
                layout: LayoutProps {
                    width: SizeRule::Fill,
                    height: SizeRule::Fill,
                    padding: 16,
                },
            },
        }
    }
}

impl FormSchema {
    /// Find a node anywhere in the tree by id (used by the Flex
    /// inspector in the app crate; spec section 18 notes this API
    /// was assumed but not defined — here it is).
    pub fn find_node(&self, id: &str) -> Option<&WidgetNode> {
        self.root.find(id)
    }

    /// Mutable version of [`Self::find_node`] (history edits).
    pub fn find_node_mut(&mut self, id: &str) -> Option<&mut WidgetNode> {
        self.root.find_mut(id)
    }
}

impl WidgetNode {
    /// Find a node in this subtree by id (self included).
    pub fn find(&self, id: &str) -> Option<&WidgetNode> {
        if self.id == id {
            return Some(self);
        }
        match self.kind.children() {
            Some(children) => children.iter().find_map(|c| c.find(id)),
            None => None,
        }
    }

    /// Mutable version of [`Self::find`].
    pub fn find_mut(&mut self, id: &str) -> Option<&mut WidgetNode> {
        if self.id == id {
            return Some(self);
        }
        match self.kind.children_mut() {
            Some(children) => children.iter_mut().find_map(|c| c.find_mut(id)),
            None => None,
        }
    }

    /// Number of nodes in this subtree, self included.
    pub fn count_nodes(&self) -> usize {
        match self.kind.children() {
            Some(children) => 1 + children.iter().map(WidgetNode::count_nodes).sum::<usize>(),
            None => 1,
        }
    }

    /// All node ids in this subtree, depth-first, self first.
    pub fn collect_ids(&self) -> Vec<String> {
        let mut ids = vec![self.id.clone()];
        if let Some(children) = self.kind.children() {
            for child in children {
                ids.extend(child.collect_ids());
            }
        }
        ids
    }
}

impl Default for FormSchema {
    fn default() -> Self {
        Self::default_empty()
    }
}

/// How a form is presented (spec section 16).
///
/// Note: `Eq` cannot be derived here — `SecondaryWindow` carries
/// `f32` dimensions, and `f32` has no `Eq` impl (the spec's sketch
/// derives `Eq`; that does not compile).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum FormKind {
    #[default]
    MainWindow,
    SecondaryWindow {
        width: f32,
        height: f32,
        resizable: bool,
    },
    ModalDialog,
}

/// One node of the widget tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetNode {
    /// Unique identifier, e.g. `"btn_submit"`. Maps to generated
    /// struct fields / message variants, so it must be a valid Rust
    /// identifier (validation lives in a later milestone).
    pub id: String,
    pub kind: WidgetKind,
    pub layout: LayoutProps,
}

/// Size / padding shared by every widget.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutProps {
    pub width: SizeRule,
    pub height: SizeRule,
    pub padding: u16,
}

/// Mirrors `cosmic::iced::Length`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SizeRule {
    Shrink,
    Fill,
    FillPortion(u16),
    Fixed(f32),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum WidgetKind {
    Column {
        spacing: u16,
        children: Vec<WidgetNode>,
    },
    Row {
        spacing: u16,
        children: Vec<WidgetNode>,
    },
    Text {
        content: String,
        size: Option<u16>,
    },
    Button {
        label: String,
        style: ButtonStyle,
        /// Optional Message variant name, e.g. `Some("SubmitClicked")`.
        on_press: Option<String>,
    },
    TextInput {
        placeholder: String,
        /// Generates a `String` field on the form struct,
        /// e.g. `"username_value"`.
        state_field: String,
        /// Optional Message variant name, e.g. `Some("UsernameChanged")`.
        on_input: Option<String>,
    },
    Toggler {
        label: String,
        /// Generates a `bool` field on the form struct.
        state_field: String,
        on_toggle: Option<String>,
    },
    CheckBox {
        label: String,
        /// Generates a `bool` field on the form struct.
        state_field: String,
        #[serde(default)]
        checked: bool,
        on_toggle: Option<String>,
    },
    Slider {
        #[serde(default)]
        min: f32,
        #[serde(default = "default_slider_max")]
        max: f32,
        /// Generates an `f32` field on the form struct.
        state_field: String,
        #[serde(default)]
        value: f32,
        on_change: Option<String>,
    },
    /// Dropdown/combo: `items` + selected index state.
    Dropdown {
        items: Vec<String>,
        /// Generates an `Option<usize>` field.
        state_field: String,
        #[serde(default)]
        selected: Option<usize>,
        on_select: Option<String>,
    },
    /// A radio group as ONE node with options (the flat
    /// designer models it the same way, so the two designers
    /// agree): generated as a column of real radio buttons
    /// sharing the selected-index state.
    RadioGroup {
        items: Vec<String>,
        state_field: String,
        #[serde(default)]
        selected: Option<usize>,
        on_select: Option<String>,
    },
    /// Determinate progress, `value` as a percent 0..=100
    /// (same units as the flat designer's ProgressBar).
    ProgressBar {
        #[serde(default = "default_progress_value")]
        value: f32,
    },
    /// Indeterminate circular spinner (libcosmic
    /// `indeterminate_circular`).
    Spinner,
    /// Picture from a file path. Generated code checks the
    /// file exists and shows a placeholder text when it does
    /// not — a missing image never crashes the program.
    Image {
        path: String,
    },
    Divider,
    SearchInput {
        placeholder: String,
        state_field: String,
        on_input: Option<String>,
    },
    SpinBox {
        label: String,
        /// Generates an `f64` field on the form struct.
        state_field: String,
        #[serde(default)]
        value: f64,
        #[serde(default)]
        min: f64,
        #[serde(default = "default_spin_max")]
        max: f64,
        #[serde(default = "default_spin_step")]
        step: f64,
        on_change: Option<String>,
    },
    /// Selectable list: generated as a scrollable column of
    /// buttons, the selected row highlighted.
    ListBox {
        items: Vec<String>,
        state_field: String,
        #[serde(default)]
        selected: Option<usize>,
        on_select: Option<String>,
    },
    /// Tab pages (title + body text). Generated as a row of
    /// tab buttons switching the page body below — nested
    /// controls inside a page are not modelled this round
    /// (stated plainly, same floor as the flat designer).
    Tabs {
        pages: Vec<TabPage>,
        state_field: String,
        #[serde(default)]
        selected: Option<usize>,
        on_select: Option<String>,
    },
    /// Scrollable container around a child column.
    ScrollArea {
        spacing: u16,
        children: Vec<WidgetNode>,
    },
    /// Titled group box around a child column.
    Frame {
        title: String,
        spacing: u16,
        children: Vec<WidgetNode>,
    },
    /// A user-defined component discovered by the `syn` scanner
    /// (spec section 14). The canvas renders a proxy placeholder;
    /// codegen emits the real `module_path::constructor_fn(...)` call.
    Custom {
        module_path: String,
        constructor_fn: String,
        args: BTreeMap<String, ParamValue>,
    },
}

fn default_slider_max() -> f32 {
    100.0
}

fn default_progress_value() -> f32 {
    50.0
}

fn default_spin_max() -> f64 {
    100.0
}

fn default_spin_step() -> f64 {
    1.0
}

/// One tab page: a title on the tab strip, body text below it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabPage {
    pub title: String,
    pub text: String,
}

impl WidgetKind {
    /// Child nodes for container kinds (Column / Row /
    /// ScrollArea / Frame); `None` for leaf kinds. The one
    /// place that knows which kinds nest, so tree walks
    /// (find / count / history / i18n) cannot drift apart.
    pub fn children(&self) -> Option<&[WidgetNode]> {
        match self {
            WidgetKind::Column { children, .. }
            | WidgetKind::Row { children, .. }
            | WidgetKind::ScrollArea { children, .. }
            | WidgetKind::Frame { children, .. } => Some(children),
            _ => None,
        }
    }

    pub fn children_mut(&mut self) -> Option<&mut Vec<WidgetNode>> {
        match self {
            WidgetKind::Column { children, .. }
            | WidgetKind::Row { children, .. }
            | WidgetKind::ScrollArea { children, .. }
            | WidgetKind::Frame { children, .. } => Some(children),
            _ => None,
        }
    }

    pub fn is_container(&self) -> bool {
        self.children().is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ButtonStyle {
    Standard,
    Suggested,
    Destructive,
    Text,
}

/// A parameter type a custom widget accepts (spec section 14).
/// `Unsupported` (closures, complex structs) means the component is
/// skipped by the scanner — it can never be configured in the IDE.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParamType {
    String,
    Bool,
    U16,
    F32,
    Unsupported,
}

/// A configured argument value for a [`WidgetKind::Custom`] node.
/// `BTreeMap` ordering (sorted by key) keeps generated argument
/// order deterministic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ParamValue {
    String(String),
    Bool(bool),
    U16(u16),
    F32(f32),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(id: &str, label: &str) -> WidgetNode {
        WidgetNode {
            id: id.to_string(),
            kind: WidgetKind::Button {
                label: label.to_string(),
                style: ButtonStyle::Standard,
                on_press: Some(format!("{id}_pressed")),
            },
            layout: LayoutProps {
                width: SizeRule::Shrink,
                height: SizeRule::Shrink,
                padding: 0,
            },
        }
    }

    fn nested_schema() -> FormSchema {
        FormSchema {
            struct_name: "Nested".to_string(),
            message_enum_name: "NestedMessage".to_string(),
            kind: FormKind::SecondaryWindow {
                width: 400.0,
                height: 300.0,
                resizable: true,
            },
            title: "Nested".to_string(),
            root: WidgetNode {
                id: "root_column".to_string(),
                kind: WidgetKind::Column {
                    spacing: 12,
                    children: vec![WidgetNode {
                        id: "row1".to_string(),
                        kind: WidgetKind::Row {
                            spacing: 8,
                            children: vec![button("btn_ok", "OK")],
                        },
                        layout: LayoutProps {
                            width: SizeRule::Fill,
                            height: SizeRule::Shrink,
                            padding: 0,
                        },
                    }],
                },
                layout: LayoutProps {
                    width: SizeRule::Fill,
                    height: SizeRule::Fill,
                    padding: 16,
                },
            },
        }
    }

    #[test]
    fn ron_round_trip_nested_schema() {
        let schema = nested_schema();
        let ron = ron::ser::to_string_pretty(&schema, ron::ser::PrettyConfig::default())
            .expect("serialize schema to RON");
        let back: FormSchema = ron::from_str(&ron).expect("deserialize schema from RON");
        assert_eq!(back, schema);
    }

    #[test]
    fn ron_without_kind_and_title_still_loads() {
        // Schemas written before FormKind/title existed must load.
        let ron = r#"(
            struct_name: "Old",
            message_enum_name: "OldMessage",
            root: (
                id: "root_column",
                kind: Column(spacing: 12, children: []),
                layout: (width: Fill, height: Fill, padding: 16),
            ),
        )"#;
        let schema: FormSchema = ron::from_str(ron).expect("old RON loads");
        assert_eq!(schema.kind, FormKind::MainWindow);
        assert_eq!(schema.title, "");
        assert_eq!(schema.struct_name, "Old");
    }

    #[test]
    fn default_empty_is_a_root_column() {
        let schema = FormSchema::default_empty();
        assert_eq!(schema.kind, FormKind::MainWindow);
        assert_eq!(schema.root.id, "root_column");
        assert!(matches!(
            schema.root.kind,
            WidgetKind::Column {
                spacing: 12,
                children: ref c
            } if c.is_empty()
        ));
        assert_eq!(schema.root.layout.padding, 16);
        assert_eq!(schema.root.layout.width, SizeRule::Fill);
        assert_eq!(schema.root.layout.height, SizeRule::Fill);
    }

    #[test]
    fn find_node_and_count_nodes_walk_the_tree() {
        let schema = nested_schema();
        // root_column > row1 > btn_ok: 3 nodes.
        assert_eq!(schema.root.count_nodes(), 3);
        assert_eq!(
            schema.root.collect_ids(),
            vec!["root_column", "row1", "btn_ok"]
        );
        assert_eq!(schema.find_node("btn_ok").unwrap().id, "btn_ok");
        assert_eq!(schema.find_node("row1").unwrap().id, "row1");
        assert_eq!(schema.find_node("root_column").unwrap().id, "root_column");
        assert!(schema.find_node("nope").is_none());
        assert!(schema.root.find("btn_ok").is_some());
    }

    #[test]
    fn new_kinds_ron_round_trip_and_tree_walk() {
        let leaf = |id: &str, kind: WidgetKind| WidgetNode {
            id: id.to_string(),
            kind,
            layout: LayoutProps {
                width: SizeRule::Fill,
                height: SizeRule::Shrink,
                padding: 0,
            },
        };
        let schema = FormSchema {
            struct_name: "AllKinds".to_string(),
            message_enum_name: "AllKindsMessage".to_string(),
            kind: FormKind::MainWindow,
            title: "All".to_string(),
            root: WidgetNode {
                id: "root_column".to_string(),
                kind: WidgetKind::Column {
                    spacing: 8,
                    children: vec![
                        leaf(
                            "dd",
                            WidgetKind::Dropdown {
                                items: vec!["One".into(), "Two".into()],
                                state_field: "dd".into(),
                                selected: Some(1),
                                on_select: Some("DdSelected".into()),
                            },
                        ),
                        leaf(
                            "frame",
                            WidgetKind::Frame {
                                title: "Group".into(),
                                spacing: 4,
                                children: vec![leaf(
                                    "spin",
                                    WidgetKind::SpinBox {
                                        label: "Count".into(),
                                        state_field: "count".into(),
                                        value: 3.0,
                                        min: 0.0,
                                        max: 10.0,
                                        step: 1.0,
                                        on_change: Some("CountChanged".into()),
                                    },
                                )],
                            },
                        ),
                        leaf(
                            "tabs",
                            WidgetKind::Tabs {
                                pages: vec![TabPage {
                                    title: "First".into(),
                                    text: "Body".into(),
                                }],
                                state_field: "tab".into(),
                                selected: Some(0),
                                on_select: None,
                            },
                        ),
                        leaf(
                            "scroll",
                            WidgetKind::ScrollArea {
                                spacing: 4,
                                children: vec![leaf(
                                    "prog",
                                    WidgetKind::ProgressBar { value: 25.0 },
                                )],
                            },
                        ),
                    ],
                },
                layout: LayoutProps {
                    width: SizeRule::Fill,
                    height: SizeRule::Fill,
                    padding: 16,
                },
            },
        };
        let ron = ron::ser::to_string_pretty(&schema, ron::ser::PrettyConfig::default()).unwrap();
        let back: FormSchema = ron::from_str(&ron).unwrap();
        assert_eq!(back, schema);
        // Tree walks descend into Frame / ScrollArea children.
        assert!(schema.find_node("spin").is_some());
        assert!(schema.find_node("prog").is_some());
        assert_eq!(schema.root.count_nodes(), 7);
    }
}
