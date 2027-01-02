//! Flex Stage A: live-preview state + viewport presets +
//! `.form.ron` discovery/loading (2026-12-14 design,
//! reality-checked against the real [`crate::ui_schema`] types).
//!
//! The preview interpreter in the app crate renders the design
//! tree as real libcosmic widgets whose callbacks write into a
//! [`PreviewState`] — ephemeral, keyed by node id, seeded from
//! the schema's authored defaults. Preview interactions never
//! mutate the [`FormSchema`], never enter undo history, and are
//! never written to the form file; leaving preview mode (or
//! resetting) throws the state away and the design is exactly
//! as it was. Everything here is pure and headless-testable.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ui_schema::{FormSchema, WidgetKind, WidgetNode};

/// One live interaction in preview mode. The app crate's
/// interpreter emits these from real widget callbacks; applying
/// one touches only [`PreviewState`].
#[derive(Debug, Clone, PartialEq)]
pub enum PreviewEvent {
    /// A Button was pressed. `handler` is the authored
    /// `on_press` variant name, if any — reported, never run:
    /// preview has no compiled user code behind it.
    Pressed {
        id: String,
        handler: Option<String>,
    },
    BoolChanged {
        id: String,
        value: bool,
    },
    TextChanged {
        id: String,
        value: String,
    },
    FloatChanged {
        id: String,
        value: f64,
    },
    Selected {
        id: String,
        index: usize,
    },
}

/// Ephemeral live state for one preview session, keyed by node
/// id (ids are unique in a form tree — they map to generated
/// fields/variants). Seeded from authored defaults by
/// [`PreviewState::from_schema`]; a node with no entry falls
/// back to its authored default at render time, so a state
/// seeded before an inspector edit still renders sanely.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PreviewState {
    pub bools: HashMap<String, bool>,
    pub strings: HashMap<String, String>,
    pub floats: HashMap<String, f64>,
    pub selected: HashMap<String, Option<usize>>,
    /// Button press counts by node id, so a press has a visible
    /// result even though no handler runs.
    pub presses: HashMap<String, u32>,
    /// Human-readable last interaction, shown in the preview
    /// header/inspector ("Preview: btn_sign_in pressed ×2 —
    /// handler LoginClicked not run (preview only)").
    pub last_action: Option<String>,
}

impl PreviewState {
    /// Seed from the schema's authored defaults: CheckBox
    /// `checked`, Slider/SpinBox `value`, Dropdown/RadioGroup/
    /// ListBox/Tabs `selected`; Toggler starts off and
    /// TextInput/SearchInput start empty (the schema carries
    /// no authored initial value for those).
    pub fn from_schema(schema: &FormSchema) -> Self {
        let mut state = Self::default();
        state.seed_node(&schema.root);
        state
    }

    fn seed_node(&mut self, node: &WidgetNode) {
        match &node.kind {
            WidgetKind::CheckBox { checked, .. } => {
                self.bools.insert(node.id.clone(), *checked);
            }
            WidgetKind::Toggler { .. } => {
                self.bools.insert(node.id.clone(), false);
            }
            WidgetKind::TextInput { .. } | WidgetKind::SearchInput { .. } => {
                self.strings.insert(node.id.clone(), String::new());
            }
            WidgetKind::Slider { value, .. } => {
                self.floats.insert(node.id.clone(), *value as f64);
            }
            WidgetKind::SpinBox { value, .. } => {
                self.floats.insert(node.id.clone(), *value);
            }
            WidgetKind::Dropdown { selected, .. }
            | WidgetKind::RadioGroup { selected, .. }
            | WidgetKind::ListBox { selected, .. }
            | WidgetKind::Tabs { selected, .. } => {
                self.selected.insert(node.id.clone(), *selected);
            }
            _ => {}
        }
        if let Some(children) = node.kind.children() {
            for child in children {
                self.seed_node(child);
            }
        }
    }

    /// Apply one interaction. Returns the human-readable
    /// summary (also stored as `last_action`). Never touches
    /// the schema — there is no schema parameter to touch.
    pub fn apply(&mut self, event: PreviewEvent) -> String {
        let summary = match event {
            PreviewEvent::Pressed { id, handler } => {
                let count = self.presses.entry(id.clone()).or_insert(0);
                *count += 1;
                match handler {
                    Some(name) => format!(
                        "Preview: {id} pressed ×{count} — handler {name} not run (preview only)"
                    ),
                    None => {
                        format!("Preview: {id} pressed ×{count} — no handler bound")
                    }
                }
            }
            PreviewEvent::BoolChanged { id, value } => {
                self.bools.insert(id.clone(), value);
                format!("Preview: {id} = {}", if value { "on" } else { "off" })
            }
            PreviewEvent::TextChanged { id, value } => {
                let shown = value.clone();
                self.strings.insert(id.clone(), value);
                format!("Preview: {id} = \"{shown}\"")
            }
            PreviewEvent::FloatChanged { id, value } => {
                self.floats.insert(id.clone(), value);
                format!("Preview: {id} = {value}")
            }
            PreviewEvent::Selected { id, index } => {
                self.selected.insert(id.clone(), Some(index));
                format!("Preview: {id} selected #{index}")
            }
        };
        self.last_action = Some(summary.clone());
        summary
    }

    pub fn bool_or(&self, id: &str, authored: bool) -> bool {
        self.bools.get(id).copied().unwrap_or(authored)
    }

    pub fn text_or_empty(&self, id: &str) -> String {
        self.strings.get(id).cloned().unwrap_or_default()
    }

    pub fn float_or(&self, id: &str, authored: f64) -> f64 {
        self.floats.get(id).copied().unwrap_or(authored)
    }

    pub fn selected_or(&self, id: &str, authored: Option<usize>) -> Option<usize> {
        self.selected.get(id).copied().unwrap_or(authored)
    }
}

/// Preview viewport size presets (the reference paste, verbatim
/// sizes). `Fluid` fills the designer pane; the fixed presets
/// render the form at exactly that size, centred in the pane
/// and scrollable when the pane is smaller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportPreset {
    Mobile,
    Tablet,
    Desktop,
    Fluid,
}

impl ViewportPreset {
    pub fn all() -> [Self; 4] {
        [Self::Mobile, Self::Tablet, Self::Desktop, Self::Fluid]
    }

    /// Fixed frame size in px; `None` for Fluid (fill pane).
    pub fn size(self) -> Option<(f32, f32)> {
        match self {
            Self::Mobile => Some((390.0, 844.0)),
            Self::Tablet => Some((768.0, 1024.0)),
            Self::Desktop => Some((1280.0, 800.0)),
            Self::Fluid => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Mobile => "Mobile 390×844",
            Self::Tablet => "Tablet 768×1024",
            Self::Desktop => "Desktop 1280×800",
            Self::Fluid => "Fluid",
        }
    }
}

/// Every `*.form.ron` in a project's `forms/` directory,
/// sorted by file name so the picker order is stable.
/// Missing/unreadable directory = no forms (the caller shows
/// the labelled sample), never an error worth blocking on.
pub fn list_form_ron_files(forms_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(forms_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().ends_with(".form.ron"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    files
}

/// The form to open first: `main_form.form.ron` when present
/// (the scaffold's name), else the first in sorted order.
pub fn preferred_form_ron(files: &[PathBuf]) -> Option<PathBuf> {
    files
        .iter()
        .find(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy() == "main_form.form.ron")
                .unwrap_or(false)
        })
        .cloned()
        .or_else(|| files.first().cloned())
}

/// Parse one `.form.ron` file's text. Error is a readable
/// string for the console/status — a broken form file must
/// say why, not silently fall back to the sample.
pub fn parse_form_schema(ron_text: &str) -> Result<FormSchema, String> {
    ron::from_str(ron_text).map_err(|e| format!("not a valid .form.ron: {e}"))
}

/// Read + parse a `.form.ron` from disk.
pub fn load_form_schema(path: &Path) -> Result<FormSchema, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    parse_form_schema(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Picker label for a form file: `main_form.form.ron` ->
/// `main_form`.
pub fn form_ron_stem(path: &Path) -> String {
    path.file_name()
        .map(|n| {
            n.to_string_lossy()
                .trim_end_matches(".form.ron")
                .to_string()
        })
        .unwrap_or_else(|| "form".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_schema::{ButtonStyle, LayoutProps, SizeRule, TabPage};

    fn leaf(id: &str, kind: WidgetKind) -> WidgetNode {
        WidgetNode {
            id: id.to_string(),
            kind,
            layout: LayoutProps {
                width: SizeRule::Fill,
                height: SizeRule::Shrink,
                padding: 0,
            },
        }
    }

    fn rich_schema() -> FormSchema {
        FormSchema {
            struct_name: "Rich".into(),
            message_enum_name: "RichMessage".into(),
            kind: Default::default(),
            title: "Rich".into(),
            root: WidgetNode {
                id: "root_column".into(),
                kind: WidgetKind::Column {
                    spacing: 8,
                    children: vec![
                        leaf(
                            "agree",
                            WidgetKind::CheckBox {
                                label: "Agree".into(),
                                state_field: "agree".into(),
                                checked: true,
                                on_toggle: None,
                            },
                        ),
                        leaf(
                            "wifi",
                            WidgetKind::Toggler {
                                label: "Wi-Fi".into(),
                                state_field: "wifi".into(),
                                on_toggle: None,
                            },
                        ),
                        leaf(
                            "name",
                            WidgetKind::TextInput {
                                placeholder: "Name".into(),
                                state_field: "name".into(),
                                on_input: None,
                            },
                        ),
                        leaf(
                            "volume",
                            WidgetKind::Slider {
                                min: 0.0,
                                max: 100.0,
                                state_field: "volume".into(),
                                value: 40.0,
                                on_change: None,
                            },
                        ),
                        leaf(
                            "frame",
                            WidgetKind::Frame {
                                title: "Group".into(),
                                spacing: 4,
                                children: vec![leaf(
                                    "count",
                                    WidgetKind::SpinBox {
                                        label: "Count".into(),
                                        state_field: "count".into(),
                                        value: 3.0,
                                        min: 0.0,
                                        max: 10.0,
                                        step: 1.0,
                                        on_change: None,
                                    },
                                )],
                            },
                        ),
                        leaf(
                            "choice",
                            WidgetKind::Dropdown {
                                items: vec!["One".into(), "Two".into()],
                                state_field: "choice".into(),
                                selected: Some(1),
                                on_select: None,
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
                            "btn_ok",
                            WidgetKind::Button {
                                label: "OK".into(),
                                style: ButtonStyle::Suggested,
                                on_press: Some("OkClicked".into()),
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
        }
    }

    #[test]
    fn preview_state_seeds_from_authored_defaults() {
        let state = PreviewState::from_schema(&rich_schema());
        assert!(state.bool_or("agree", false));
        assert!(!state.bool_or("wifi", true));
        assert_eq!(state.text_or_empty("name"), "");
        assert_eq!(state.float_or("volume", 0.0), 40.0);
        // Nested inside Frame: seeding walks containers.
        assert_eq!(state.float_or("count", 0.0), 3.0);
        assert_eq!(state.selected_or("choice", None), Some(1));
        assert_eq!(state.selected_or("tabs", None), Some(0));
        // Unknown id falls back to the authored default.
        assert!(state.bool_or("nope", true));
        assert_eq!(state.float_or("nope", 7.0), 7.0);
        assert_eq!(state.selected_or("nope", Some(2)), Some(2));
    }

    #[test]
    fn preview_events_apply_without_touching_the_schema() {
        let schema = rich_schema();
        let before = schema.clone();
        let mut state = PreviewState::from_schema(&schema);
        state.apply(PreviewEvent::BoolChanged {
            id: "agree".into(),
            value: false,
        });
        state.apply(PreviewEvent::TextChanged {
            id: "name".into(),
            value: "Blair".into(),
        });
        state.apply(PreviewEvent::FloatChanged {
            id: "volume".into(),
            value: 75.0,
        });
        state.apply(PreviewEvent::Selected {
            id: "choice".into(),
            index: 0,
        });
        let summary = state.apply(PreviewEvent::Pressed {
            id: "btn_ok".into(),
            handler: Some("OkClicked".into()),
        });
        assert!(!state.bool_or("agree", true));
        assert_eq!(state.text_or_empty("name"), "Blair");
        assert_eq!(state.float_or("volume", 0.0), 75.0);
        assert_eq!(state.selected_or("choice", None), Some(0));
        assert!(summary.contains("pressed ×1"), "{summary}");
        assert!(summary.contains("not run"), "{summary}");
        assert_eq!(state.last_action.as_deref(), Some(summary.as_str()));
        // The design is byte-for-byte the design.
        assert_eq!(schema, before);
        // Reseeding (leaving + re-entering preview) restores
        // authored defaults — ephemeral means ephemeral.
        let fresh = PreviewState::from_schema(&schema);
        assert!(fresh.bool_or("agree", false));
        assert_eq!(fresh.text_or_empty("name"), "");
        assert!(fresh.presses.is_empty());
    }

    #[test]
    fn viewport_presets_match_the_spec_sizes() {
        assert_eq!(ViewportPreset::Mobile.size(), Some((390.0, 844.0)));
        assert_eq!(ViewportPreset::Tablet.size(), Some((768.0, 1024.0)));
        assert_eq!(ViewportPreset::Desktop.size(), Some((1280.0, 800.0)));
        assert_eq!(ViewportPreset::Fluid.size(), None);
        assert_eq!(ViewportPreset::all().len(), 4);
        for preset in ViewportPreset::all() {
            assert!(!preset.label().is_empty());
        }
    }

    #[test]
    fn form_ron_discovery_load_and_stem() {
        let dir = std::env::temp_dir().join(format!("rustide-flex-stage-a-{}", std::process::id()));
        let forms = dir.join("forms");
        std::fs::create_dir_all(&forms).unwrap();
        let schema = rich_schema();
        let ron = ron::ser::to_string_pretty(&schema, ron::ser::PrettyConfig::default()).unwrap();
        std::fs::write(forms.join("settings.form.ron"), &ron).unwrap();
        std::fs::write(forms.join("main_form.form.ron"), &ron).unwrap();
        std::fs::write(forms.join("notes.txt"), "not a form").unwrap();
        std::fs::write(forms.join("flat.form.json"), "{}").unwrap();

        let files = list_form_ron_files(&forms);
        assert_eq!(files.len(), 2, "{files:?}");
        assert_eq!(
            preferred_form_ron(&files),
            Some(forms.join("main_form.form.ron"))
        );
        assert_eq!(
            form_ron_stem(&forms.join("main_form.form.ron")),
            "main_form"
        );
        let loaded = load_form_schema(&forms.join("main_form.form.ron")).unwrap();
        assert_eq!(loaded, schema);

        // Missing dir = no forms, not an error.
        assert!(list_form_ron_files(&dir.join("nope")).is_empty());
        assert_eq!(preferred_form_ron(&[]), None);

        // Broken RON says why.
        let err = parse_form_schema("(struct_name: 42)").unwrap_err();
        assert!(err.contains("not a valid .form.ron"), "{err}");
        let err = load_form_schema(&forms.join("gone.form.ron")).unwrap_err();
        assert!(err.contains("could not read"), "{err}");

        std::fs::remove_dir_all(&dir).ok();
    }
}
