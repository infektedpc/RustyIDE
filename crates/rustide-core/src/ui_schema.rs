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
        match &self.kind {
            WidgetKind::Column { children, .. } | WidgetKind::Row { children, .. } => {
                children.iter().find_map(|c| c.find(id))
            }
            _ => None,
        }
    }

    /// Mutable version of [`Self::find`].
    pub fn find_mut(&mut self, id: &str) -> Option<&mut WidgetNode> {
        if self.id == id {
            return Some(self);
        }
        match &mut self.kind {
            WidgetKind::Column { children, .. } | WidgetKind::Row { children, .. } => {
                children.iter_mut().find_map(|c| c.find_mut(id))
            }
            _ => None,
        }
    }

    /// Number of nodes in this subtree, self included.
    pub fn count_nodes(&self) -> usize {
        match &self.kind {
            WidgetKind::Column { children, .. } | WidgetKind::Row { children, .. } => {
                1 + children.iter().map(WidgetNode::count_nodes).sum::<usize>()
            }
            _ => 1,
        }
    }

    /// All node ids in this subtree, depth-first, self first.
    pub fn collect_ids(&self) -> Vec<String> {
        let mut ids = vec![self.id.clone()];
        if let WidgetKind::Column { children, .. } | WidgetKind::Row { children, .. } = &self.kind {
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
    /// A user-defined component discovered by the `syn` scanner
    /// (spec section 14). The canvas renders a proxy placeholder;
    /// codegen emits the real `module_path::constructor_fn(...)` call.
    Custom {
        module_path: String,
        constructor_fn: String,
        args: BTreeMap<String, ParamValue>,
    },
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
}
