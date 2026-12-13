//! Command-pattern undo/redo stack (`history.rs`, spec section 9).
//!
//! Every visual mutation is a reversible delta [`EditCommand`], not a
//! clone of the whole [`FormSchema`]. [`CommandHistory`] owns the undo
//! and redo stacks; every execute / undo / redo updates the in-memory
//! schema and (in the app crate) arms the debounced codegen flush.
//!
//! Two deliberate deviations from the spec sketch, both documented:
//! * `push_and_apply` does **not** push a command that applied to
//!   nothing (unknown widget id / unknown parent). The sketch pushes
//!   unconditionally; a no-op entry in the undo stack would make one
//!   Ctrl+Z do visibly nothing, which reads as a broken undo.
//! * The merge rule is exactly the sketch's: consecutive
//!   `UpdateProperty` edits on the same widget *and* the same
//!   property variant collapse into one entry (typing a label costs
//!   one undo step, not one per keystroke).

use crate::ui_schema::{ButtonStyle, SizeRule, WidgetKind, WidgetNode};

/// One reversible edit to a [`WidgetNode`] tree.
#[derive(Debug, Clone)]
pub enum EditCommand {
    InsertWidget {
        parent_id: String,
        index: usize,
        node: WidgetNode,
    },
    DeleteWidget {
        parent_id: String,
        index: usize,
        removed_node: WidgetNode,
    },
    MoveWidget {
        old_parent_id: String,
        old_index: usize,
        new_parent_id: String,
        new_index: usize,
        widget_id: String,
    },
    UpdateProperty {
        widget_id: String,
        old_value: PropertyValue,
        new_value: PropertyValue,
    },
}

/// One settable property of a widget (spec section 9).
#[derive(Debug, Clone, PartialEq)]
pub enum PropertyValue {
    Id(String),
    Label(String),
    Placeholder(String),
    Spacing(u16),
    Padding(u16),
    Width(SizeRule),
    Height(SizeRule),
    ButtonStyle(ButtonStyle),
    OnPressEvent(Option<String>),
    /// TextInput `on_input` binding (Milestone 4: double-click a
    /// TextInput assigns its `…Changed` variant the same way a
    /// Button gets `…Pressed`).
    OnInputEvent(Option<String>),
    /// Toggler `on_toggle` binding (Milestone 4: `…Toggled`).
    OnToggleEvent(Option<String>),
    /// Item list (dropdown / radio / list options; tab page
    /// titles — page bodies are preserved positionally).
    Items(Vec<String>),
    /// Numeric initial value (progress percent / spin-box /
    /// slider value).
    Number(f64),
    /// Selection binding (dropdown / radio / list / tabs
    /// `on_select`, payload `usize`).
    OnSelectEvent(Option<String>),
    /// Numeric-change binding (slider / spin-box `on_change`).
    OnChangeEvent(Option<String>),
}

/// Find a node mutably anywhere in the tree (self included).
fn find_mut<'a>(node: &'a mut WidgetNode, id: &str) -> Option<&'a mut WidgetNode> {
    if node.id == id {
        return Some(node);
    }
    match node.kind.children_mut() {
        Some(children) => children.iter_mut().find_map(|c| find_mut(c, id)),
        None => None,
    }
}

/// Find a container node mutably (the node itself if it is a
/// Column/Row, else any Column/Row below it). The root is a valid
/// parent, so callers pass `&mut schema.root`.
fn find_parent_mut<'a>(node: &'a mut WidgetNode, parent_id: &str) -> Option<&'a mut WidgetNode> {
    if node.id == parent_id {
        return if node.kind.is_container() {
            Some(node)
        } else {
            None
        };
    }
    match node.kind.children_mut() {
        Some(children) => children
            .iter_mut()
            .find_map(|c| find_parent_mut(c, parent_id)),
        None => None,
    }
}

/// Read the node's current value for the property variant named by
/// `template` (its payload is ignored). `None` when the node has no
/// such property — e.g. `Label` on a TextInput, `Spacing` on a Button.
pub fn read_property(node: &WidgetNode, template: &PropertyValue) -> Option<PropertyValue> {
    match template {
        PropertyValue::Id(_) => Some(PropertyValue::Id(node.id.clone())),
        PropertyValue::Label(_) => match &node.kind {
            WidgetKind::Button { label, .. }
            | WidgetKind::Toggler { label, .. }
            | WidgetKind::CheckBox { label, .. }
            | WidgetKind::SpinBox { label, .. } => Some(PropertyValue::Label(label.clone())),
            WidgetKind::Text { content, .. } => Some(PropertyValue::Label(content.clone())),
            WidgetKind::Frame { title, .. } => Some(PropertyValue::Label(title.clone())),
            _ => None,
        },
        PropertyValue::Placeholder(_) => match &node.kind {
            WidgetKind::TextInput { placeholder, .. }
            | WidgetKind::SearchInput { placeholder, .. } => {
                Some(PropertyValue::Placeholder(placeholder.clone()))
            }
            _ => None,
        },
        PropertyValue::Spacing(_) => match &node.kind {
            WidgetKind::Column { spacing, .. }
            | WidgetKind::Row { spacing, .. }
            | WidgetKind::ScrollArea { spacing, .. }
            | WidgetKind::Frame { spacing, .. } => Some(PropertyValue::Spacing(*spacing)),
            _ => None,
        },
        PropertyValue::Padding(_) => Some(PropertyValue::Padding(node.layout.padding)),
        PropertyValue::Width(_) => Some(PropertyValue::Width(node.layout.width.clone())),
        PropertyValue::Height(_) => Some(PropertyValue::Height(node.layout.height.clone())),
        PropertyValue::ButtonStyle(_) => match &node.kind {
            WidgetKind::Button { style, .. } => Some(PropertyValue::ButtonStyle(*style)),
            _ => None,
        },
        PropertyValue::OnPressEvent(_) => match &node.kind {
            WidgetKind::Button { on_press, .. } => {
                Some(PropertyValue::OnPressEvent(on_press.clone()))
            }
            _ => None,
        },
        PropertyValue::OnInputEvent(_) => match &node.kind {
            WidgetKind::TextInput { on_input, .. } | WidgetKind::SearchInput { on_input, .. } => {
                Some(PropertyValue::OnInputEvent(on_input.clone()))
            }
            _ => None,
        },
        PropertyValue::OnToggleEvent(_) => match &node.kind {
            WidgetKind::Toggler { on_toggle, .. } | WidgetKind::CheckBox { on_toggle, .. } => {
                Some(PropertyValue::OnToggleEvent(on_toggle.clone()))
            }
            _ => None,
        },
        PropertyValue::Items(_) => match &node.kind {
            WidgetKind::Dropdown { items, .. }
            | WidgetKind::RadioGroup { items, .. }
            | WidgetKind::ListBox { items, .. } => Some(PropertyValue::Items(items.clone())),
            WidgetKind::Tabs { pages, .. } => Some(PropertyValue::Items(
                pages.iter().map(|p| p.title.clone()).collect(),
            )),
            _ => None,
        },
        PropertyValue::Number(_) => match &node.kind {
            WidgetKind::ProgressBar { value } => Some(PropertyValue::Number(f64::from(*value))),
            WidgetKind::SpinBox { value, .. } => Some(PropertyValue::Number(*value)),
            WidgetKind::Slider { value, .. } => Some(PropertyValue::Number(f64::from(*value))),
            _ => None,
        },
        PropertyValue::OnSelectEvent(_) => match &node.kind {
            WidgetKind::Dropdown { on_select, .. }
            | WidgetKind::RadioGroup { on_select, .. }
            | WidgetKind::ListBox { on_select, .. }
            | WidgetKind::Tabs { on_select, .. } => {
                Some(PropertyValue::OnSelectEvent(on_select.clone()))
            }
            _ => None,
        },
        PropertyValue::OnChangeEvent(_) => match &node.kind {
            WidgetKind::Slider { on_change, .. } | WidgetKind::SpinBox { on_change, .. } => {
                Some(PropertyValue::OnChangeEvent(on_change.clone()))
            }
            _ => None,
        },
    }
}

/// Apply one property value to a node. Returns false when the node
/// has no such property (same rule as [`read_property`]).
pub fn apply_property(node: &mut WidgetNode, value: &PropertyValue) -> bool {
    match value {
        PropertyValue::Id(id) => {
            node.id = id.clone();
            true
        }
        PropertyValue::Label(label) => match &mut node.kind {
            WidgetKind::Button { label: l, .. }
            | WidgetKind::Toggler { label: l, .. }
            | WidgetKind::CheckBox { label: l, .. }
            | WidgetKind::SpinBox { label: l, .. } => {
                *l = label.clone();
                true
            }
            WidgetKind::Text { content, .. } => {
                *content = label.clone();
                true
            }
            WidgetKind::Frame { title, .. } => {
                *title = label.clone();
                true
            }
            _ => false,
        },
        PropertyValue::Placeholder(placeholder) => match &mut node.kind {
            WidgetKind::TextInput { placeholder: p, .. }
            | WidgetKind::SearchInput { placeholder: p, .. } => {
                *p = placeholder.clone();
                true
            }
            _ => false,
        },
        PropertyValue::Spacing(spacing) => match &mut node.kind {
            WidgetKind::Column { spacing: s, .. }
            | WidgetKind::Row { spacing: s, .. }
            | WidgetKind::ScrollArea { spacing: s, .. }
            | WidgetKind::Frame { spacing: s, .. } => {
                *s = *spacing;
                true
            }
            _ => false,
        },
        PropertyValue::Padding(padding) => {
            node.layout.padding = *padding;
            true
        }
        PropertyValue::Width(width) => {
            node.layout.width = width.clone();
            true
        }
        PropertyValue::Height(height) => {
            node.layout.height = height.clone();
            true
        }
        PropertyValue::ButtonStyle(style) => match &mut node.kind {
            WidgetKind::Button { style: s, .. } => {
                *s = *style;
                true
            }
            _ => false,
        },
        PropertyValue::OnPressEvent(event) => match &mut node.kind {
            WidgetKind::Button { on_press, .. } => {
                *on_press = event.clone();
                true
            }
            _ => false,
        },
        PropertyValue::OnInputEvent(event) => match &mut node.kind {
            WidgetKind::TextInput { on_input, .. } | WidgetKind::SearchInput { on_input, .. } => {
                *on_input = event.clone();
                true
            }
            _ => false,
        },
        PropertyValue::OnToggleEvent(event) => match &mut node.kind {
            WidgetKind::Toggler { on_toggle, .. } | WidgetKind::CheckBox { on_toggle, .. } => {
                *on_toggle = event.clone();
                true
            }
            _ => false,
        },
        PropertyValue::Items(items) => match &mut node.kind {
            WidgetKind::Dropdown { items: i, .. }
            | WidgetKind::RadioGroup { items: i, .. }
            | WidgetKind::ListBox { items: i, .. } => {
                *i = items.clone();
                true
            }
            WidgetKind::Tabs { pages, .. } => {
                // Titles are replaced; bodies are preserved
                // positionally, new pages get an empty body.
                let old: Vec<String> = pages.iter().map(|p| p.text.clone()).collect();
                *pages = items
                    .iter()
                    .enumerate()
                    .map(|(n, title)| crate::ui_schema::TabPage {
                        title: title.clone(),
                        text: old.get(n).cloned().unwrap_or_default(),
                    })
                    .collect();
                true
            }
            _ => false,
        },
        PropertyValue::Number(value) => match &mut node.kind {
            WidgetKind::ProgressBar { value: v } => {
                *v = *value as f32;
                true
            }
            WidgetKind::SpinBox { value: v, .. } => {
                *v = *value;
                true
            }
            WidgetKind::Slider { value: v, .. } => {
                *v = *value as f32;
                true
            }
            _ => false,
        },
        PropertyValue::OnSelectEvent(event) => match &mut node.kind {
            WidgetKind::Dropdown { on_select, .. }
            | WidgetKind::RadioGroup { on_select, .. }
            | WidgetKind::ListBox { on_select, .. }
            | WidgetKind::Tabs { on_select, .. } => {
                *on_select = event.clone();
                true
            }
            _ => false,
        },
        PropertyValue::OnChangeEvent(event) => match &mut node.kind {
            WidgetKind::Slider { on_change, .. } | WidgetKind::SpinBox { on_change, .. } => {
                *on_change = event.clone();
                true
            }
            _ => false,
        },
    }
}

/// Apply one command to the tree. Returns false when the command
/// could not be applied (unknown widget / parent id, index out of
/// range) — in that case the tree is unchanged.
pub fn apply_command(root: &mut WidgetNode, cmd: &EditCommand) -> bool {
    match cmd {
        EditCommand::InsertWidget {
            parent_id,
            index,
            node,
        } => match find_parent_mut(root, parent_id) {
            Some(parent) => match parent.kind.children_mut() {
                Some(children) => {
                    let at = (*index).min(children.len());
                    children.insert(at, node.clone());
                    true
                }
                None => false,
            },
            None => false,
        },
        EditCommand::DeleteWidget {
            parent_id,
            index,
            removed_node,
        } => match find_parent_mut(root, parent_id) {
            Some(parent) => match parent.kind.children_mut() {
                Some(children)
                    if *index < children.len() && children[*index].id == removed_node.id =>
                {
                    children.remove(*index);
                    true
                }
                _ => false,
            },
            None => false,
        },
        EditCommand::MoveWidget {
            old_parent_id,
            new_parent_id,
            new_index,
            widget_id,
            ..
        } => {
            // Remove by id from the old parent first (indices shift
            // when old and new parent are the same, so index-based
            // removal would be wrong there).
            let taken = match find_parent_mut(root, old_parent_id) {
                Some(parent) => match parent.kind.children_mut() {
                    Some(children) => children
                        .iter()
                        .position(|c| &c.id == widget_id)
                        .map(|pos| children.remove(pos)),
                    None => None,
                },
                None => None,
            };
            let Some(node) = taken else {
                return false;
            };
            match find_parent_mut(root, new_parent_id) {
                Some(parent) => match parent.kind.children_mut() {
                    Some(children) => {
                        let at = (*new_index).min(children.len());
                        children.insert(at, node);
                        true
                    }
                    None => false,
                },
                None => false,
            }
        }
        EditCommand::UpdateProperty {
            widget_id,
            old_value,
            new_value,
        } => {
            // Id renames move the node: after `btn` -> `btn_ok`,
            // the node no longer answers to `widget_id` (`"btn"`),
            // so undoing the rename must look it up by the id the
            // rename set — which is `old_value` of the inverse
            // command. (Forward commands find it by `widget_id`
            // first, so this fallback only fires for renames.)
            let node = match find_mut(root, widget_id) {
                Some(node) => Some(node),
                None => match old_value {
                    PropertyValue::Id(previous_id) => find_mut(root, previous_id),
                    _ => None,
                },
            };
            match node {
                Some(node) => apply_property(node, new_value),
                None => false,
            }
        }
    }
}

/// Invert a command: the command that undoes it. Pure and
/// infallible — every command stores both its before and after
/// state, so Insert <-> Delete, Move swaps old/new, UpdateProperty
/// swaps old/new.
pub fn invert_command(cmd: &EditCommand) -> EditCommand {
    match cmd {
        EditCommand::InsertWidget {
            parent_id,
            index,
            node,
        } => EditCommand::DeleteWidget {
            parent_id: parent_id.clone(),
            index: *index,
            removed_node: node.clone(),
        },
        EditCommand::DeleteWidget {
            parent_id,
            index,
            removed_node,
        } => EditCommand::InsertWidget {
            parent_id: parent_id.clone(),
            index: *index,
            node: removed_node.clone(),
        },
        EditCommand::MoveWidget {
            old_parent_id,
            old_index,
            new_parent_id,
            new_index,
            widget_id,
        } => EditCommand::MoveWidget {
            old_parent_id: new_parent_id.clone(),
            old_index: *new_index,
            new_parent_id: old_parent_id.clone(),
            new_index: *old_index,
            widget_id: widget_id.clone(),
        },
        EditCommand::UpdateProperty {
            widget_id,
            old_value,
            new_value,
        } => EditCommand::UpdateProperty {
            widget_id: widget_id.clone(),
            old_value: new_value.clone(),
            new_value: old_value.clone(),
        },
    }
}

/// The undo/redo stacks for one form tree.
#[derive(Debug, Default)]
pub struct CommandHistory {
    undo_stack: Vec<EditCommand>,
    redo_stack: Vec<EditCommand>,
}

impl CommandHistory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Number of undoable entries (tests / toolbar state).
    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    /// Apply `cmd` to `root` and record it, clearing the redo
    /// stack. Consecutive `UpdateProperty` edits on the same widget
    /// and the same property variant merge into the last entry, so
    /// typing a label is one undo step. A command that applies to
    /// nothing is dropped, not recorded (see module docs).
    pub fn push_and_apply(&mut self, root: &mut WidgetNode, cmd: EditCommand) {
        if !apply_command(root, &cmd) {
            return;
        }
        self.redo_stack.clear();

        if let (
            Some(EditCommand::UpdateProperty {
                widget_id: prev_id,
                new_value: prev_new,
                ..
            }),
            EditCommand::UpdateProperty {
                widget_id: curr_id,
                new_value: curr_new,
                ..
            },
        ) = (self.undo_stack.last_mut(), &cmd)
        {
            if prev_id == curr_id
                && std::mem::discriminant(prev_new) == std::mem::discriminant(curr_new)
            {
                *prev_new = curr_new.clone();
                return;
            }
        }

        self.undo_stack.push(cmd);
    }

    /// Undo the last command. Returns false when there is nothing
    /// to undo.
    pub fn undo(&mut self, root: &mut WidgetNode) -> bool {
        if let Some(cmd) = self.undo_stack.pop() {
            let inverse = invert_command(&cmd);
            // The inverse of a recorded (successfully applied)
            // command always applies; ignore the bool.
            let _ = apply_command(root, &inverse);
            self.redo_stack.push(cmd);
            true
        } else {
            false
        }
    }

    /// Redo the last undone command. Returns false when there is
    /// nothing to redo.
    pub fn redo(&mut self, root: &mut WidgetNode) -> bool {
        if let Some(cmd) = self.redo_stack.pop() {
            let _ = apply_command(root, &cmd);
            self.undo_stack.push(cmd);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_schema::{FormSchema, LayoutProps};

    fn button(id: &str, label: &str) -> WidgetNode {
        WidgetNode {
            id: id.to_string(),
            kind: WidgetKind::Button {
                label: label.to_string(),
                style: ButtonStyle::Standard,
                on_press: None,
            },
            layout: LayoutProps {
                width: SizeRule::Shrink,
                height: SizeRule::Shrink,
                padding: 0,
            },
        }
    }

    fn input(id: &str) -> WidgetNode {
        WidgetNode {
            id: id.to_string(),
            kind: WidgetKind::TextInput {
                placeholder: "Type…".to_string(),
                state_field: format!("{id}_value"),
                on_input: None,
            },
            layout: LayoutProps {
                width: SizeRule::Fill,
                height: SizeRule::Shrink,
                padding: 0,
            },
        }
    }

    fn col(id: &str, children: Vec<WidgetNode>) -> WidgetNode {
        WidgetNode {
            id: id.to_string(),
            kind: WidgetKind::Column {
                spacing: 12,
                children,
            },
            layout: LayoutProps {
                width: SizeRule::Fill,
                height: SizeRule::Fill,
                padding: 16,
            },
        }
    }

    fn label_of(root: &WidgetNode, id: &str) -> String {
        match &root.find(id).unwrap().kind {
            WidgetKind::Button { label, .. } => label.clone(),
            _ => panic!("not a button"),
        }
    }

    fn set_label(history: &mut CommandHistory, root: &mut WidgetNode, id: &str, new: &str) {
        let old =
            read_property(root.find(id).unwrap(), &PropertyValue::Label(String::new())).unwrap();
        history.push_and_apply(
            root,
            EditCommand::UpdateProperty {
                widget_id: id.to_string(),
                old_value: old,
                new_value: PropertyValue::Label(new.to_string()),
            },
        );
    }

    #[test]
    fn typing_a_label_merges_into_one_undo_step() {
        let mut history = CommandHistory::new();
        let mut root = col("root_column", vec![button("btn", "H")]);
        set_label(&mut history, &mut root, "btn", "He");
        set_label(&mut history, &mut root, "btn", "Hel");
        set_label(&mut history, &mut root, "btn", "Hell");
        assert_eq!(label_of(&root, "btn"), "Hell");
        assert_eq!(history.undo_len(), 1, "typing must merge");
        assert!(history.undo(&mut root));
        assert_eq!(label_of(&root, "btn"), "H", "one undo restores original");
        assert!(history.redo(&mut root));
        assert_eq!(label_of(&root, "btn"), "Hell");
    }

    #[test]
    fn different_properties_do_not_merge() {
        let mut history = CommandHistory::new();
        let mut root = col("root_column", vec![button("btn", "OK")]);
        set_label(&mut history, &mut root, "btn", "Go");
        let old_pad = read_property(root.find("btn").unwrap(), &PropertyValue::Padding(0)).unwrap();
        history.push_and_apply(
            &mut root,
            EditCommand::UpdateProperty {
                widget_id: "btn".to_string(),
                old_value: old_pad,
                new_value: PropertyValue::Padding(8),
            },
        );
        assert_eq!(history.undo_len(), 2);
        assert!(history.undo(&mut root));
        assert_eq!(root.find("btn").unwrap().layout.padding, 0);
        assert!(history.undo(&mut root));
        assert_eq!(label_of(&root, "btn"), "OK");
    }

    #[test]
    fn different_widgets_do_not_merge() {
        let mut history = CommandHistory::new();
        let mut root = col("root_column", vec![button("a", "A"), button("b", "B")]);
        set_label(&mut history, &mut root, "a", "A2");
        set_label(&mut history, &mut root, "b", "B2");
        assert_eq!(history.undo_len(), 2);
    }

    #[test]
    fn insert_undo_redo_round_trip() {
        let mut history = CommandHistory::new();
        let mut root = col("root_column", vec![]);
        history.push_and_apply(
            &mut root,
            EditCommand::InsertWidget {
                parent_id: "root_column".to_string(),
                index: 0,
                node: button("btn", "OK"),
            },
        );
        assert_eq!(root.count_nodes(), 2);
        assert!(history.undo(&mut root));
        assert_eq!(root.count_nodes(), 1);
        assert!(history.redo(&mut root));
        assert_eq!(root.count_nodes(), 2);
        assert_eq!(label_of(&root, "btn"), "OK");
    }

    #[test]
    fn delete_undo_restores_the_node() {
        let mut history = CommandHistory::new();
        let mut root = col("root_column", vec![button("btn", "OK"), input("inp")]);
        let removed = root.find("btn").unwrap().clone();
        history.push_and_apply(
            &mut root,
            EditCommand::DeleteWidget {
                parent_id: "root_column".to_string(),
                index: 0,
                removed_node: removed,
            },
        );
        assert!(root.find("btn").is_none());
        assert!(history.undo(&mut root));
        assert_eq!(label_of(&root, "btn"), "OK");
        assert_eq!(root.collect_ids(), vec!["root_column", "btn", "inp"]);
        assert!(history.redo(&mut root));
        assert!(root.find("btn").is_none());
    }

    #[test]
    fn move_within_and_across_parents_undoes() {
        let mut history = CommandHistory::new();
        let mut root = col(
            "root_column",
            vec![
                col("row_a", vec![button("a1", "A1"), button("a2", "A2")]),
                col("row_b", vec![button("b1", "B1")]),
            ],
        );
        // a2 before a1 inside row_a.
        history.push_and_apply(
            &mut root,
            EditCommand::MoveWidget {
                old_parent_id: "row_a".to_string(),
                old_index: 1,
                new_parent_id: "row_a".to_string(),
                new_index: 0,
                widget_id: "a2".to_string(),
            },
        );
        assert_eq!(
            root.find("row_a").unwrap().collect_ids(),
            vec!["row_a", "a2", "a1"]
        );
        // a2 across into row_b at index 0.
        history.push_and_apply(
            &mut root,
            EditCommand::MoveWidget {
                old_parent_id: "row_a".to_string(),
                old_index: 0,
                new_parent_id: "row_b".to_string(),
                new_index: 0,
                widget_id: "a2".to_string(),
            },
        );
        assert_eq!(
            root.find("row_b").unwrap().collect_ids(),
            vec!["row_b", "a2", "b1"]
        );
        assert!(history.undo(&mut root));
        assert_eq!(
            root.find("row_a").unwrap().collect_ids(),
            vec!["row_a", "a2", "a1"]
        );
        assert!(history.undo(&mut root));
        assert_eq!(
            root.find("row_a").unwrap().collect_ids(),
            vec!["row_a", "a1", "a2"]
        );
    }

    #[test]
    fn rename_id_undoes_and_redoes() {
        let mut history = CommandHistory::new();
        let mut root = col("root_column", vec![button("btn", "OK")]);
        history.push_and_apply(
            &mut root,
            EditCommand::UpdateProperty {
                widget_id: "btn".to_string(),
                old_value: PropertyValue::Id("btn".to_string()),
                new_value: PropertyValue::Id("btn_ok".to_string()),
            },
        );
        assert!(root.find("btn_ok").is_some());
        assert!(root.find("btn").is_none());
        assert!(history.undo(&mut root));
        assert!(root.find("btn").is_some());
    }

    #[test]
    fn property_variants_apply_and_read_back() {
        let mut history = CommandHistory::new();
        let mut root = col("root_column", vec![button("btn", "OK")]);
        // Spacing on the root column.
        let old = read_property(&root, &PropertyValue::Spacing(0)).unwrap();
        history.push_and_apply(
            &mut root,
            EditCommand::UpdateProperty {
                widget_id: "root_column".to_string(),
                old_value: old,
                new_value: PropertyValue::Spacing(4),
            },
        );
        assert!(matches!(&root.kind, WidgetKind::Column { spacing: 4, .. }));
        // Button style + on_press.
        let old_style = read_property(
            root.find("btn").unwrap(),
            &PropertyValue::ButtonStyle(ButtonStyle::Standard),
        )
        .unwrap();
        history.push_and_apply(
            &mut root,
            EditCommand::UpdateProperty {
                widget_id: "btn".to_string(),
                old_value: old_style,
                new_value: PropertyValue::ButtonStyle(ButtonStyle::Suggested),
            },
        );
        history.push_and_apply(
            &mut root,
            EditCommand::UpdateProperty {
                widget_id: "btn".to_string(),
                old_value: PropertyValue::OnPressEvent(None),
                new_value: PropertyValue::OnPressEvent(Some("BtnPressed".to_string())),
            },
        );
        assert!(matches!(
            &root.find("btn").unwrap().kind,
            WidgetKind::Button {
                style: ButtonStyle::Suggested,
                on_press: Some(_),
                ..
            }
        ));
        // Width / height on the button.
        history.push_and_apply(
            &mut root,
            EditCommand::UpdateProperty {
                widget_id: "btn".to_string(),
                old_value: PropertyValue::Width(SizeRule::Shrink),
                new_value: PropertyValue::Width(SizeRule::Fill),
            },
        );
        assert_eq!(root.find("btn").unwrap().layout.width, SizeRule::Fill);
        // Label on a TextInput is not a property: read returns None.
        let mut root2 = col("root_column", vec![input("inp")]);
        assert!(read_property(
            root2.find("inp").unwrap(),
            &PropertyValue::Label(String::new())
        )
        .is_none());
        assert!(!apply_property(
            root2.find_mut("inp").unwrap(),
            &PropertyValue::Label("x".to_string())
        ));
        // Placeholder on the input works.
        assert!(read_property(
            root2.find("inp").unwrap(),
            &PropertyValue::Placeholder(String::new())
        )
        .is_some());
    }

    #[test]
    fn new_command_clears_redo_and_empty_undo_is_a_noop() {
        let mut history = CommandHistory::new();
        let mut root = col("root_column", vec![button("btn", "OK")]);
        assert!(!history.can_undo());
        assert!(!history.undo(&mut root));
        assert!(!history.redo(&mut root));
        set_label(&mut history, &mut root, "btn", "Go");
        assert!(history.undo(&mut root));
        assert!(history.can_redo());
        set_label(&mut history, &mut root, "btn", "New");
        assert!(!history.can_redo(), "new edit clears redo");
        assert_eq!(label_of(&root, "btn"), "New");
    }

    #[test]
    fn command_on_unknown_widget_is_dropped_not_recorded() {
        let mut history = CommandHistory::new();
        let mut root = col("root_column", vec![]);
        history.push_and_apply(
            &mut root,
            EditCommand::UpdateProperty {
                widget_id: "ghost".to_string(),
                old_value: PropertyValue::Label("a".to_string()),
                new_value: PropertyValue::Label("b".to_string()),
            },
        );
        assert_eq!(history.undo_len(), 0);
        assert!(!history.can_undo());
    }

    #[test]
    fn input_and_toggle_event_bindings_apply_and_undo() {
        // Milestone 4: double-clicking a TextInput / Toggler
        // assigns its event variant through the same history as
        // a Button's on_press.
        let mut history = CommandHistory::new();
        let mut root = col("root_column", vec![input("inp")]);
        let old = read_property(
            root.find("inp").unwrap(),
            &PropertyValue::OnInputEvent(None),
        )
        .unwrap();
        history.push_and_apply(
            &mut root,
            EditCommand::UpdateProperty {
                widget_id: "inp".to_string(),
                old_value: old,
                new_value: PropertyValue::OnInputEvent(Some("InpChanged".to_string())),
            },
        );
        assert!(matches!(
            &root.find("inp").unwrap().kind,
            WidgetKind::TextInput {
                on_input: Some(_),
                ..
            }
        ));
        assert!(history.undo(&mut root));
        assert!(matches!(
            &root.find("inp").unwrap().kind,
            WidgetKind::TextInput { on_input: None, .. }
        ));
        // OnInputEvent on a Button is not a property: no-op.
        let mut root2 = col("root_column", vec![button("btn", "OK")]);
        assert!(read_property(
            root2.find("btn").unwrap(),
            &PropertyValue::OnInputEvent(None)
        )
        .is_none());
        assert!(!apply_property(
            root2.find_mut("btn").unwrap(),
            &PropertyValue::OnToggleEvent(Some("X".to_string()))
        ));
    }

    #[test]
    fn invert_command_is_its_own_inverse_shape() {
        // Insert <-> Delete, Move swaps, UpdateProperty swaps.
        let insert = EditCommand::InsertWidget {
            parent_id: "p".to_string(),
            index: 2,
            node: button("b", "B"),
        };
        assert!(matches!(
            invert_command(&insert),
            EditCommand::DeleteWidget { index: 2, .. }
        ));
        let mv = EditCommand::MoveWidget {
            old_parent_id: "a".to_string(),
            old_index: 1,
            new_parent_id: "b".to_string(),
            new_index: 3,
            widget_id: "w".to_string(),
        };
        assert!(matches!(
            invert_command(&mv),
            EditCommand::MoveWidget {
                old_parent_id,
                old_index: 3,
                new_parent_id,
                new_index: 1,
                ..
            } if old_parent_id == "b" && new_parent_id == "a"
        ));
        // Full round-trip through a schema, via FormSchema root.
        let mut schema = FormSchema::default_empty();
        let mut history = CommandHistory::new();
        history.push_and_apply(
            &mut schema.root,
            EditCommand::InsertWidget {
                parent_id: "root_column".to_string(),
                index: 0,
                node: button("btn", "OK"),
            },
        );
        assert!(history.undo(&mut schema.root));
        assert!(schema.find_node("btn").is_none());
    }

    #[test]
    fn new_kind_properties_round_trip_through_history() {
        let mut node = WidgetNode {
            id: "dd".to_string(),
            kind: WidgetKind::Dropdown {
                items: vec!["One".into()],
                state_field: "dd".into(),
                selected: Some(0),
                on_select: None,
            },
            layout: crate::ui_schema::LayoutProps {
                width: SizeRule::Fill,
                height: SizeRule::Shrink,
                padding: 0,
            },
        };
        assert_eq!(
            read_property(&node, &PropertyValue::Items(vec![])),
            Some(PropertyValue::Items(vec!["One".to_string()]))
        );
        assert!(apply_property(
            &mut node,
            &PropertyValue::Items(vec!["A".into(), "B".into()])
        ));
        assert!(apply_property(
            &mut node,
            &PropertyValue::OnSelectEvent(Some("DdSelected".into()))
        ));
        assert_eq!(
            read_property(&node, &PropertyValue::OnSelectEvent(None)),
            Some(PropertyValue::OnSelectEvent(Some("DdSelected".into())))
        );
        // Tabs: replacing titles preserves page bodies.
        let mut tabs = WidgetNode {
            id: "tabs".to_string(),
            kind: WidgetKind::Tabs {
                pages: vec![crate::ui_schema::TabPage {
                    title: "Old".into(),
                    text: "Body".into(),
                }],
                state_field: "tab".into(),
                selected: Some(0),
                on_select: None,
            },
            layout: crate::ui_schema::LayoutProps {
                width: SizeRule::Fill,
                height: SizeRule::Shrink,
                padding: 0,
            },
        };
        assert!(apply_property(
            &mut tabs,
            &PropertyValue::Items(vec!["New".into(), "Extra".into()])
        ));
        let WidgetKind::Tabs { pages, .. } = &tabs.kind else {
            panic!("tabs kind changed")
        };
        assert_eq!(pages[0].title, "New");
        assert_eq!(pages[0].text, "Body");
        assert_eq!(pages[1].text, "");
    }
}
