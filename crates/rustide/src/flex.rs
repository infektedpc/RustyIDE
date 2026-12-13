//! v5 Milestone 2: the flex-tree canvas (spec sections 7 and 9).
//!
//! The v4 absolute X/Y Canvas designer in `app.rs` is untouched —
//! this is a *separate* mode. Here a [`FormSchema`] tree is rendered
//! as real libcosmic widgets, each wrapped in a [`DesignNode`]
//! decorator that lets iced do the flex layout natively while the
//! IDE intercepts clicks for selection and draws selection / drop
//! outlines on top.
//!
//! Two deliberate deviations from the spec sketch (section 7), both
//! forced by the pinned libcosmic rev (`ecc5fe4`, vendored iced):
//! * The sketch's `Widget::on_event` does not exist in this iced —
//!   the event hook is `Widget::update` (no return value; publish
//!   via `Shell::publish` + `Shell::capture_event`). The decorator
//!   therefore intercepts the click *before* forwarding the event
//!   to the inner widget, so an inner button can never fire while
//!   being selected.
//! * The sketch builds `renderer::Quad` without the `snap` field —
//!   this iced's `Quad` has one, so it is set explicitly (`false`).
//! * `widget::column::with_children` in the sketch (and in M1's
//!   codegen emission) is not a path this libcosmic exposes — the
//!   working form is the `widget::column(children)` /
//!   `widget::row(children)` builder functions already used in
//!   `app.rs`. The preview renderer uses those.
//! * `widget::Space::new()` takes no arguments in this iced —
//!   size comes from `.width()` / `.height()`.
//!
//! No drag-and-drop, toolbox placement, or LSP sync here —
//! drag-and-drop is a later milestone, LSP sync is Milestone 4.
//! Undo/redo + debounced codegen (Milestone 3) live in the app
//! crate (`app.rs`): inspector edits go through `CommandHistory`
//! and flush to disk 150 ms after the last edit.
//!
//! GIMP-style direction (Joel, 2026-12-09): RustyIDE will come
//! apart into floating, dockable windows — toolbox, designer,
//! code view, project tree each in its own window. That shell is
//! a LATER milestone, not this one. What this file does for it:
//! the Flex canvas ([`flex_design_view`]) and the Flex inspector
//! ([`flex_inspector_view`]) are standalone free functions that
//! take all their state as explicit parameters, not `App`
//! methods reaching into the single-window layout — so the
//! panel-shell milestone can host them in their own windows
//! (same mechanism as spec section 16 multi-window) without
//! untangling them first. `app.rs` only wires them in: it builds
//! the mode toggle, holds the state, and wraps the inspector in
//! its 260px panel container.

use std::collections::HashMap;

use cosmic::iced::advanced::layout::{self, Layout};
use cosmic::iced::advanced::renderer::{self, Renderer as _};
use cosmic::iced::advanced::widget::{self as iced_widget, Tree};
use cosmic::iced::advanced::{Clipboard, Shell};
use cosmic::iced::{mouse, Border, Color, Event, Length, Rectangle, Shadow, Size};
use cosmic::widget;
use cosmic::{Element, Renderer, Theme};

use rustide_core::form::{format_items, format_number};
use rustide_core::layout::plural;
use rustide_core::theme::ThemePalette;
use rustide_core::ui_schema::{
    ButtonStyle, FormSchema, LayoutProps, ParamValue, SizeRule, WidgetKind, WidgetNode,
};

use crate::app::Message;

/// Which sample schema the Flex canvas renders (Milestone 2 has no
/// `.form.ron` loading yet — that comes with the history/scaffold
/// work in Milestone 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlexSchemaChoice {
    Empty,
    LoginDemo,
}

/// Minimum size of an empty Column/Row in the preview, so it is
/// visible and clickable and has somewhere to drop a first child
/// into (spec section 7).
pub const EMPTY_CONTAINER_MIN_PX: f32 = 48.0;

/// Which edge of a node a dragged widget would drop onto
/// (spec section 7). M2 never sets a drop indicator (no
/// drag-and-drop yet — Milestone 3 constructs these variants),
/// so the unused variants are allowed until then.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropSide {
    Top,
    Bottom,
    Left,
    Right,
    /// Hovering over an empty Column/Row: insert at index 0.
    Inside,
}

/// A decorator widget wrapping one real `cosmic::Element` in the
/// preview tree. iced computes the flex layout natively; this
/// wrapper intercepts pointer events, draws selection boxes, and
/// (Milestone 3+) will draw drop insertion slots from the real
/// computed `layout.bounds()`.
///
/// Modelled on iced's own `MouseArea` wrapper in the vendored
/// iced source (`widget/src/mouse_area.rs`): `children()` /
/// `diff()` hand the inner widget its own `Tree`, and `size()` /
/// `layout()` / `operate()` / `draw()` delegate to it.
pub struct DesignNode<'a, Message> {
    pub id: String,
    pub is_selected: bool,
    pub is_container: bool,
    pub drop_indicator: Option<DropSide>,
    pub content: Element<'a, Message>,
    pub on_select: Box<dyn Fn(String) -> Message + 'a>,
    /// Active theme palette: selection / container guide /
    /// drop indicator follow the Settings theme.
    pub palette: ThemePalette,
}

/// `#RRGGBB` + alpha -> iced colour (palette roles are hex
/// strings in rustide-core so contrast is testable there).
fn palette_color(hex: &str, alpha: f32) -> Color {
    let hex = hex.trim_start_matches('#');
    let part = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("ff"), 16).unwrap_or(255);
    Color::from_rgba8(part(0), part(2), part(4), alpha.clamp(0.0, 1.0))
}

impl<'a, Message> DesignNode<'a, Message> {
    pub fn new(
        id: String,
        is_selected: bool,
        is_container: bool,
        content: Element<'a, Message>,
        on_select: Box<dyn Fn(String) -> Message + 'a>,
        palette: ThemePalette,
    ) -> Self {
        Self {
            id,
            is_selected,
            is_container,
            drop_indicator: None,
            content,
            on_select,
            palette,
        }
    }
}

impl<'a, Message> iced_widget::Widget<Message, Theme, Renderer> for DesignNode<'a, Message>
where
    Message: Clone + 'static,
{
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn iced_widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // Intercept first: a left press on this node selects it
        // and captures the event, so the inner widget never fires
        // — a button is selected, not pressed; a text input is
        // selected, not focused.
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
            if cursor.is_over(layout.bounds()) {
                shell.publish((self.on_select)(self.id.clone()));
                shell.capture_event();
                return;
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        // 1. The actual libcosmic widget first.
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );

        let bounds = layout.bounds();

        // 2. Subtle guide outline for containers, so empty
        // Columns/Rows are visible.
        if self.is_container {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border {
                        color: palette_color(
                            self.palette.container_guide,
                            self.palette.container_guide_alpha,
                        ),
                        width: 1.0,
                        radius: 2.0.into(),
                    },
                    shadow: Shadow::default(),
                    snap: false,
                },
                Color::TRANSPARENT,
            );
        }

        // 3. Active selection highlight: accent border + faint fill.
        if self.is_selected {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border {
                        color: palette_color(self.palette.selection, 1.0),
                        width: 2.0,
                        radius: 2.0.into(),
                    },
                    shadow: Shadow::default(),
                    snap: false,
                },
                palette_color(self.palette.selection, 0.06),
            );
        }

        // 4. Drop insertion bar during drag-and-drop.
        if let Some(side) = self.drop_indicator {
            draw_drop_bar(renderer, bounds, side, self.palette);
        }
    }
}

/// Bright 3px indicator line along the active edge (spec section 7).
/// `Inside` fills the whole bounds at 15% alpha instead of a line.
pub fn draw_drop_bar<Renderer: renderer::Renderer>(
    renderer: &mut Renderer,
    bounds: Rectangle,
    side: DropSide,
    palette: ThemePalette,
) {
    let indicator = palette_color(palette.drop_indicator, 1.0);
    let thickness = 3.0;
    let bar_bounds = match side {
        DropSide::Top => Rectangle {
            x: bounds.x,
            y: bounds.y - 1.5,
            width: bounds.width,
            height: thickness,
        },
        DropSide::Bottom => Rectangle {
            x: bounds.x,
            y: bounds.y + bounds.height - 1.5,
            width: bounds.width,
            height: thickness,
        },
        DropSide::Left => Rectangle {
            x: bounds.x - 1.5,
            y: bounds.y,
            width: thickness,
            height: bounds.height,
        },
        DropSide::Right => Rectangle {
            x: bounds.x + bounds.width - 1.5,
            y: bounds.y,
            width: thickness,
            height: bounds.height,
        },
        DropSide::Inside => bounds,
    };
    let fill = if side == DropSide::Inside {
        palette_color(palette.drop_indicator, 0.15)
    } else {
        indicator
    };
    renderer.fill_quad(
        renderer::Quad {
            bounds: bar_bounds,
            border: Border::default(),
            shadow: Shadow::default(),
            snap: false,
        },
        fill,
    );
}

// ---------------------------------------------------------------------
// Preview renderer: FormSchema -> real cosmic widgets in DesignNodes.
// ---------------------------------------------------------------------

/// Mirror of `codegen::emit_length`, for live widgets instead of
/// token streams. Pure, so it is unit-testable headlessly.
pub fn size_rule_to_length(rule: &SizeRule) -> Length {
    match rule {
        SizeRule::Shrink => Length::Shrink,
        SizeRule::Fill => Length::Fill,
        SizeRule::FillPortion(p) => Length::FillPortion(*p),
        SizeRule::Fixed(px) => Length::Fixed(*px),
    }
}

/// Short kind badge for the inspector (`[Col]`, `[Btn]` …),
/// same labels as the outline spec (section 13).
pub fn kind_label(kind: &WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Column { .. } => "[Col]",
        WidgetKind::Row { .. } => "[Row]",
        WidgetKind::Text { .. } => "[Txt]",
        WidgetKind::Button { .. } => "[Btn]",
        WidgetKind::TextInput { .. } => "[Inp]",
        WidgetKind::Toggler { .. } => "[Tog]",
        WidgetKind::CheckBox { .. } => "[Chk]",
        WidgetKind::Slider { .. } => "[Sld]",
        WidgetKind::Dropdown { .. } => "[Drp]",
        WidgetKind::RadioGroup { .. } => "[Rad]",
        WidgetKind::ProgressBar { .. } => "[Prg]",
        WidgetKind::Spinner => "[Spn]",
        WidgetKind::Image { .. } => "[Img]",
        WidgetKind::Divider => "[Div]",
        WidgetKind::SearchInput { .. } => "[Srch]",
        WidgetKind::SpinBox { .. } => "[Spin]",
        WidgetKind::ListBox { .. } => "[List]",
        WidgetKind::Tabs { .. } => "[Tabs]",
        WidgetKind::ScrollArea { .. } => "[Scr]",
        WidgetKind::Frame { .. } => "[Frm]",
        WidgetKind::Custom { .. } => "[Custom]",
    }
}

fn is_container(kind: &WidgetKind) -> bool {
    kind.is_container()
}

/// Recursively convert one schema node into a real cosmic widget
/// wrapped in a [`DesignNode`]. Stateful widgets render from the
/// dummy preview maps (`text_values` for TextInput state fields,
/// `toggle_values` for Toggler state fields) so they look realistic
/// without compiled user code; unmapped fields render empty/off.
/// Inner buttons have no `on_press` and inner inputs no `on_input`
/// — the `DesignNode` captures clicks before they can fire, which
/// is the whole point of the decorator.
pub fn render_flex_node<'a>(
    node: &'a WidgetNode,
    selected_id: Option<&'a str>,
    text_values: &'a HashMap<String, String>,
    toggle_values: &'a HashMap<String, bool>,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let width = size_rule_to_length(&node.layout.width);
    let height = size_rule_to_length(&node.layout.height);
    let pad = node.layout.padding;

    let inner: Element<'a, Message> =
        match &node.kind {
            WidgetKind::Column { spacing, children } => {
                let mut kids: Vec<Element<'a, Message>> = children
                    .iter()
                    .map(|c| render_flex_node(c, selected_id, text_values, toggle_values, palette))
                    .collect();
                if kids.is_empty() {
                    // Minimum preview size so an empty container is
                    // visible and clickable (spec section 7).
                    kids.push(
                        widget::Space::new()
                            .width(Length::Fixed(EMPTY_CONTAINER_MIN_PX))
                            .height(Length::Fixed(EMPTY_CONTAINER_MIN_PX))
                            .into(),
                    );
                }
                widget::column(kids)
                    .spacing(*spacing)
                    .padding(pad)
                    .width(width)
                    .height(height)
                    .into()
            }
            WidgetKind::Row { spacing, children } => {
                let mut kids: Vec<Element<'a, Message>> = children
                    .iter()
                    .map(|c| render_flex_node(c, selected_id, text_values, toggle_values, palette))
                    .collect();
                if kids.is_empty() {
                    kids.push(
                        widget::Space::new()
                            .width(Length::Fixed(EMPTY_CONTAINER_MIN_PX))
                            .height(Length::Fixed(EMPTY_CONTAINER_MIN_PX))
                            .into(),
                    );
                }
                widget::row(kids)
                    .spacing(*spacing)
                    .padding(pad)
                    .width(width)
                    .height(height)
                    .into()
            }
            WidgetKind::Text { content, size } => {
                let text = widget::text(content.as_str()).width(width).height(height);
                match size {
                    Some(n) => text.size(*n).into(),
                    None => text.into(),
                }
            }
            WidgetKind::Button {
                label,
                style,
                on_press: _,
            } => {
                let btn = match style {
                    ButtonStyle::Suggested => widget::button::suggested(label.as_str()),
                    ButtonStyle::Destructive => widget::button::destructive(label.as_str()),
                    ButtonStyle::Text => widget::button::text(label.as_str()),
                    ButtonStyle::Standard => widget::button::standard(label.as_str()),
                };
                btn.width(width).into()
            }
            WidgetKind::TextInput {
                placeholder,
                state_field,
                on_input: _,
            } => {
                // Pass the owned String, not a borrow of it: the
                // local `value` would not live long enough, but as a
                // `Cow::Owned` inside the widget it is fine.
                let value = text_values.get(state_field).cloned().unwrap_or_default();
                widget::text_input(placeholder.as_str(), value)
                    .width(width)
                    .into()
            }
            WidgetKind::Toggler {
                label,
                state_field,
                on_toggle: _,
            } => {
                let checked = toggle_values.get(state_field).copied().unwrap_or(false);
                widget::toggler(checked)
                    .label(label.clone())
                    .width(width)
                    .into()
            }
            WidgetKind::ScrollArea { spacing, children } => {
                let mut kids: Vec<Element<'a, Message>> = children
                    .iter()
                    .map(|c| render_flex_node(c, selected_id, text_values, toggle_values, palette))
                    .collect();
                if kids.is_empty() {
                    kids.push(
                        widget::Space::new()
                            .width(Length::Fixed(EMPTY_CONTAINER_MIN_PX))
                            .height(Length::Fixed(EMPTY_CONTAINER_MIN_PX))
                            .into(),
                    );
                }
                widget::scrollable(
                    widget::column(kids)
                        .spacing(*spacing)
                        .padding(pad)
                        .width(Length::Fill),
                )
                .width(width)
                .height(height)
                .into()
            }
            WidgetKind::Frame {
                title,
                spacing,
                children,
            } => {
                let mut kids: Vec<Element<'a, Message>> = vec![
                    widget::text(title.as_str()).into(),
                    widget::divider::horizontal::default().into(),
                ];
                kids.extend(children.iter().map(|c| {
                    render_flex_node(c, selected_id, text_values, toggle_values, palette)
                }));
                if children.is_empty() {
                    kids.push(
                        widget::Space::new()
                            .width(Length::Fixed(EMPTY_CONTAINER_MIN_PX))
                            .height(Length::Fixed(EMPTY_CONTAINER_MIN_PX))
                            .into(),
                    );
                }
                widget::container(widget::column(kids).spacing(*spacing).width(Length::Fill))
                    .padding(pad)
                    .width(width)
                    .height(height)
                    .into()
            }
            WidgetKind::CheckBox { label, checked, .. } => widget::checkbox(*checked)
                .label(label.as_str())
                .width(width)
                .into(),
            WidgetKind::Slider {
                min, max, value, ..
            } => {
                // Required callback: a dummy that selects this node.
                // The DesignNode captures the press first, so the
                // slider never actually moves in the preview.
                let id = node.id.clone();
                let (lo, hi) = if max > min {
                    (*min, *max)
                } else {
                    (*min, *min + 1.0)
                };
                widget::slider(lo..=hi, *value, move |_| Message::FlexSelect(id.clone()))
                    .width(width)
                    .into()
            }
            WidgetKind::Dropdown {
                items, selected, ..
            } => {
                let id = node.id.clone();
                widget::dropdown(items.clone(), *selected, move |_| {
                    Message::FlexSelect(id.clone())
                })
                .into()
            }
            WidgetKind::RadioGroup {
                items, selected, ..
            } => {
                let id = node.id.clone();
                let radios: Vec<Element<'a, Message>> = items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        let id = id.clone();
                        widget::radio(widget::text(item.as_str()), i, *selected, move |_| {
                            Message::FlexSelect(id.clone())
                        })
                        .into()
                    })
                    .collect();
                widget::column(radios).spacing(4).width(width).into()
            }
            WidgetKind::ProgressBar { value } => {
                widget::determinate_linear((*value / 100.0).clamp(0.0, 1.0))
                    .width(width)
                    .into()
            }
            WidgetKind::Spinner => widget::indeterminate_circular().into(),
            WidgetKind::Image { path } => {
                if !path.is_empty() && std::path::Path::new(path).exists() {
                    widget::image(path.clone())
                        .width(width)
                        .height(height)
                        .into()
                } else {
                    let label = if path.is_empty() {
                        "Image (no file chosen)".to_string()
                    } else {
                        format!("Image missing: {path}")
                    };
                    widget::container(widget::text(label))
                        .padding(pad)
                        .width(width)
                        .height(height)
                        .into()
                }
            }
            WidgetKind::Divider => widget::divider::horizontal::default().width(width).into(),
            WidgetKind::SearchInput {
                placeholder,
                state_field,
                on_input: _,
            } => {
                let value = text_values.get(state_field).cloned().unwrap_or_default();
                widget::search_input(placeholder.as_str(), value)
                    .width(width)
                    .into()
            }
            WidgetKind::SpinBox {
                label,
                value,
                min,
                max,
                step,
                ..
            } => {
                let id = node.id.clone();
                let (lo, hi) = if max > min {
                    (*min, *max)
                } else {
                    (*min, *min + 1.0)
                };
                let step = if *step > 0.0 { *step } else { 1.0 };
                widget::spin_button(
                    format!("{label}: {}", format_number(*value)),
                    *value,
                    step,
                    lo,
                    hi,
                    move |_| Message::FlexSelect(id.clone()),
                )
                .into()
            }
            WidgetKind::ListBox {
                items, selected, ..
            } => {
                let rows: Vec<Element<'a, Message>> = items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        if *selected == Some(i) {
                            widget::button::standard(item.as_str())
                        } else {
                            widget::button::text(item.as_str())
                        }
                        .width(Length::Fill)
                        .into()
                    })
                    .collect();
                widget::scrollable(widget::column(rows).spacing(2).width(Length::Fill))
                    .width(width)
                    .height(height)
                    .into()
            }
            WidgetKind::Tabs {
                pages, selected, ..
            } => {
                let strip: Vec<Element<'a, Message>> = pages
                    .iter()
                    .enumerate()
                    .map(|(i, page)| {
                        if *selected == Some(i) {
                            widget::button::standard(page.title.as_str())
                        } else {
                            widget::button::text(page.title.as_str())
                        }
                        .into()
                    })
                    .collect();
                let body = selected
                    .and_then(|i| pages.get(i))
                    .map(|page| page.text.as_str())
                    .unwrap_or("");
                widget::column(vec![
                    widget::row(strip).spacing(4).into(),
                    widget::container(widget::text(body))
                        .padding(8)
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .into(),
                ])
                .spacing(4)
                .width(width)
                .height(height)
                .into()
            }
            WidgetKind::Custom {
                module_path,
                constructor_fn,
                args,
            } => {
                // Proxy placeholder: the real component lives in the
                // user's crate, not in the IDE binary (spec section 14).
                let mut summary = format!("[Custom] {module_path}::{constructor_fn}");
                if !args.is_empty() {
                    let parts: Vec<String> = args
                        .iter()
                        .map(|(k, v)| {
                            let v_str = match v {
                                ParamValue::String(s) => format!("\"{s}\""),
                                ParamValue::Bool(b) => b.to_string(),
                                ParamValue::U16(n) => n.to_string(),
                                ParamValue::F32(f) => f.to_string(),
                            };
                            format!("{k}: {v_str}")
                        })
                        .collect();
                    summary.push_str(&format!(" ({})", parts.join(", ")));
                }
                widget::container(widget::text(summary))
                    .padding(pad)
                    .width(width)
                    .height(height)
                    .into()
            }
        };

    Element::new(DesignNode::new(
        node.id.clone(),
        selected_id == Some(node.id.as_str()),
        is_container(&node.kind),
        inner,
        Box::new(Message::FlexSelect),
        palette,
    ))
}

/// The demo login schema from the M1 codegen tests (spec section 5):
/// username TextInput + Sign In Button in a root Column. Offered in
/// Flex mode next to the empty default schema so the flex canvas
/// has something real to show without a `.form.ron` file on disk.
pub fn login_demo_schema() -> FormSchema {
    FormSchema {
        struct_name: "LoginForm".to_string(),
        message_enum_name: "LoginFormMessage".to_string(),
        kind: rustide_core::ui_schema::FormKind::MainWindow,
        title: "Login".to_string(),
        root: WidgetNode {
            id: "root_column".to_string(),
            kind: WidgetKind::Column {
                spacing: 12,
                children: vec![
                    WidgetNode {
                        id: "username_input".to_string(),
                        kind: WidgetKind::TextInput {
                            placeholder: "Username".to_string(),
                            state_field: "username".to_string(),
                            on_input: Some("UsernameChanged".to_string()),
                        },
                        layout: LayoutProps {
                            width: SizeRule::Fill,
                            height: SizeRule::Shrink,
                            padding: 0,
                        },
                    },
                    WidgetNode {
                        id: "btn_sign_in".to_string(),
                        kind: WidgetKind::Button {
                            label: "Sign In".to_string(),
                            style: ButtonStyle::Suggested,
                            on_press: Some("LoginClicked".to_string()),
                        },
                        layout: LayoutProps {
                            width: SizeRule::Shrink,
                            height: SizeRule::Shrink,
                            padding: 0,
                        },
                    },
                ],
            },
            layout: LayoutProps {
                width: SizeRule::Fill,
                height: SizeRule::Shrink,
                padding: 16,
            },
        },
    }
}

// ---------------------------------------------------------------------
// Standalone views (GIMP-style panel-shell ready — see module docs).
// ---------------------------------------------------------------------

/// The Flex canvas view, as a standalone free function: it takes
/// everything it renders as explicit parameters, so the later
/// panel-shell milestone can host it in its own floating window.
/// The schema picker + preview live here; the Absolute/Flex switch
/// is the designer window's tab row (the shell in `app.rs`), not a
/// mode row passed in. No drag-and-drop or toolbox placement —
/// those are later milestones. Undo/redo + debounced codegen
/// (Milestone 3) are wired by the shell in `app.rs`, not here.
pub fn flex_design_view<'a>(
    schema_choice: FlexSchemaChoice,
    schema: &'a FormSchema,
    selected_id: Option<&'a str>,
    text_values: &'a HashMap<String, String>,
    toggle_values: &'a HashMap<String, bool>,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let schema_row = widget::row(vec![
        widget::text("Form:").into(),
        widget::button::standard(if schema_choice == FlexSchemaChoice::Empty {
            "Empty ✓"
        } else {
            "Empty"
        })
        .on_press(Message::FlexSchemaSelected(FlexSchemaChoice::Empty))
        .into(),
        widget::button::standard(if schema_choice == FlexSchemaChoice::LoginDemo {
            "Login demo ✓"
        } else {
            "Login demo"
        })
        .on_press(Message::FlexSchemaSelected(FlexSchemaChoice::LoginDemo))
        .into(),
        widget::text(format!(
            "{} — {}",
            schema.struct_name,
            plural(schema.root.count_nodes(), "node", "nodes")
        ))
        .into(),
    ])
    .spacing(8);
    let preview = render_flex_node(
        &schema.root,
        selected_id,
        text_values,
        toggle_values,
        palette,
    );
    widget::column(vec![
        schema_row.into(),
        widget::container(
            widget::scrollable(preview)
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
    ])
    .spacing(8)
    .height(Length::Fill)
    .into()
}

/// The Flex inspector view, as a standalone free function (same
/// GIMP-style note as [`flex_design_view`]): it takes the schema
/// and the selected id and returns the scrollable panel content.
/// The shell (`app.rs`) decides the panel width. Shows the
/// selected node's id / kind / size (read-only) plus
/// live-editable Label/Title/Placeholder, Items / page titles,
/// numeric Value, and Padding (any node).
/// Edits apply immediately to the in-memory `FormSchema`.
pub fn flex_inspector_view<'a>(
    schema: &'a FormSchema,
    selected_id: Option<&'a str>,
) -> Element<'a, Message> {
    let mut items: Vec<Element<'a, Message>> =
        vec![widget::text::heading("Flex Properties").into()];
    match selected_id.and_then(|id| schema.find_node(id)) {
        Some(node) => {
            items.push(widget::text(format!("{} · {}", kind_label(&node.kind), node.id)).into());
            items.push(
                widget::text(format!(
                    "Size: {} x {}",
                    size_rule_label(&node.layout.width),
                    size_rule_label(&node.layout.height)
                ))
                .into(),
            );
            match &node.kind {
                WidgetKind::Button { label, .. }
                | WidgetKind::Toggler { label, .. }
                | WidgetKind::CheckBox { label, .. }
                | WidgetKind::SpinBox { label, .. } => {
                    items.push(flex_prop_field(
                        "Label",
                        "Sign In",
                        label.clone(),
                        Message::FlexLabelChanged,
                    ));
                }
                WidgetKind::Text { content, .. } => {
                    items.push(flex_prop_field(
                        "Text",
                        "Hello",
                        content.clone(),
                        Message::FlexLabelChanged,
                    ));
                }
                WidgetKind::Frame { title, .. } => {
                    items.push(flex_prop_field(
                        "Title",
                        "Group",
                        title.clone(),
                        Message::FlexLabelChanged,
                    ));
                }
                WidgetKind::TextInput { placeholder, .. }
                | WidgetKind::SearchInput { placeholder, .. } => {
                    items.push(flex_prop_field(
                        "Placeholder",
                        "Search",
                        placeholder.clone(),
                        Message::FlexPlaceholderChanged,
                    ));
                }
                _ => {}
            }
            match &node.kind {
                WidgetKind::Dropdown { items: list, .. }
                | WidgetKind::RadioGroup { items: list, .. }
                | WidgetKind::ListBox { items: list, .. } => {
                    items.push(flex_prop_field(
                        "Items (| separated)",
                        "One | Two | Three",
                        format_items(list),
                        Message::FlexItemsChanged,
                    ));
                }
                WidgetKind::Tabs { pages, .. } => {
                    let titles: Vec<String> = pages.iter().map(|page| page.title.clone()).collect();
                    items.push(flex_prop_field(
                        "Page titles (| separated)",
                        "First | Second",
                        format_items(&titles),
                        Message::FlexItemsChanged,
                    ));
                }
                _ => {}
            }
            match &node.kind {
                WidgetKind::ProgressBar { value } => {
                    items.push(flex_prop_field(
                        "Value %",
                        "50",
                        format_number(*value as f64),
                        Message::FlexNumberChanged,
                    ));
                }
                WidgetKind::SpinBox { value, .. } => {
                    items.push(flex_prop_field(
                        "Value",
                        "0",
                        format_number(*value),
                        Message::FlexNumberChanged,
                    ));
                }
                WidgetKind::Slider { value, .. } => {
                    items.push(flex_prop_field(
                        "Value",
                        "0",
                        format_number(*value as f64),
                        Message::FlexNumberChanged,
                    ));
                }
                _ => {}
            }
            items.push(flex_prop_field(
                "Padding",
                "16",
                node.layout.padding.to_string(),
                Message::FlexPaddingChanged,
            ));
            items.push(widget::text("Edits go through undo history").into());
            items.push(widget::text("(Ctrl+Z / Ctrl+Y, Undo/Redo buttons)").into());
            items.push(widget::text("and save ~150 ms after you stop.").into());
        }
        None => {
            items.push(widget::text("No widget selected — click one on the flex canvas.").into());
        }
    }
    widget::scrollable(
        widget::column(items)
            .spacing(8)
            .padding(8)
            .width(Length::Fill),
    )
    .height(Length::Fill)
    .width(Length::Fill)
    .into()
}

/// One inspector field: label above a full-width input (the same
/// label-above rule as the v4 `prop_field`, so a narrow panel
/// never clips). Plain labels here — the bold-changed styling
/// lives on the `App` side in v4.
fn flex_prop_field<'a>(
    label: &'a str,
    placeholder: &'a str,
    value: String,
    on_input: fn(String) -> Message,
) -> Element<'a, Message> {
    widget::column(vec![
        widget::text(label).into(),
        widget::text_input(placeholder, value)
            .on_input(on_input)
            .width(Length::Fill)
            .into(),
    ])
    .spacing(2)
    .into()
}

/// Human-readable size for the inspector's read-only display,
/// e.g. `Fill x Shrink` or `Fixed(120) x FillPortion(2)`.
pub fn size_rule_label(rule: &SizeRule) -> String {
    match rule {
        SizeRule::Shrink => "Shrink".to_string(),
        SizeRule::Fill => "Fill".to_string(),
        SizeRule::FillPortion(p) => format!("FillPortion({p})"),
        SizeRule::Fixed(px) => format!("Fixed({px})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_schema() -> FormSchema {
        login_demo_schema()
    }

    #[test]
    fn size_rule_mapping_matches_codegen() {
        assert_eq!(size_rule_to_length(&SizeRule::Shrink), Length::Shrink);
        assert_eq!(size_rule_to_length(&SizeRule::Fill), Length::Fill);
        assert_eq!(
            size_rule_to_length(&SizeRule::FillPortion(2)),
            Length::FillPortion(2)
        );
        assert_eq!(
            size_rule_to_length(&SizeRule::Fixed(120.0)),
            Length::Fixed(120.0)
        );
    }

    #[test]
    fn login_demo_schema_shape() {
        let schema = sample_schema();
        assert_eq!(schema.root.count_nodes(), 3);
        assert_eq!(
            schema.root.collect_ids(),
            vec!["root_column", "username_input", "btn_sign_in"]
        );
        assert!(schema.find_node("btn_sign_in").is_some());
        assert!(schema.find_node("username_input").is_some());
    }

    #[test]
    fn render_builds_elements_headlessly() {
        // Constructing the widget tree needs no compositor; this
        // proves the mapping runs end-to-end (it cannot prove the
        // pixels — see the on-box checks in the M2 report).
        let schema = sample_schema();
        let text_values = HashMap::new();
        let toggle_values = HashMap::new();
        let _el = render_flex_node(
            &schema.root,
            Some("btn_sign_in"),
            &text_values,
            &toggle_values,
            rustide_core::theme::ThemeId::PlutoDark.palette(),
        );
        let empty = FormSchema::default_empty();
        let _el2 = render_flex_node(
            &empty.root,
            None,
            &text_values,
            &toggle_values,
            rustide_core::theme::ThemeId::PlutoLight.palette(),
        );
    }

    #[test]
    fn kind_labels_cover_every_variant() {
        let schema = sample_schema();
        assert_eq!(kind_label(&schema.root.kind), "[Col]");
        assert_eq!(
            kind_label(&schema.find_node("btn_sign_in").unwrap().kind),
            "[Btn]"
        );
        assert_eq!(
            kind_label(&schema.find_node("username_input").unwrap().kind),
            "[Inp]"
        );
    }

    #[test]
    fn render_new_kinds_headlessly() {
        // Every toolbox-expansion kind constructs a preview
        // element without a compositor (pixels stay Joel's
        // on-box verdict).
        use rustide_core::ui_schema::TabPage;
        let leaf = |id: &str, kind: WidgetKind| WidgetNode {
            id: id.to_string(),
            kind,
            layout: LayoutProps {
                width: SizeRule::Fill,
                height: SizeRule::Shrink,
                padding: 0,
            },
        };
        let kinds = vec![
            WidgetKind::CheckBox {
                label: "Agree".into(),
                state_field: "agree".into(),
                checked: true,
                on_toggle: None,
            },
            WidgetKind::Slider {
                min: 0.0,
                max: 100.0,
                state_field: "v".into(),
                value: 40.0,
                on_change: None,
            },
            WidgetKind::Dropdown {
                items: vec!["One".into()],
                state_field: "d".into(),
                selected: Some(0),
                on_select: None,
            },
            WidgetKind::RadioGroup {
                items: vec!["One".into()],
                state_field: "r".into(),
                selected: None,
                on_select: None,
            },
            WidgetKind::ProgressBar { value: 65.0 },
            WidgetKind::Spinner,
            WidgetKind::Image {
                path: String::new(),
            },
            WidgetKind::Divider,
            WidgetKind::SearchInput {
                placeholder: "Find".into(),
                state_field: "q".into(),
                on_input: None,
            },
            WidgetKind::SpinBox {
                label: "Count".into(),
                state_field: "n".into(),
                value: 3.0,
                min: 0.0,
                max: 10.0,
                step: 1.0,
                on_change: None,
            },
            WidgetKind::ListBox {
                items: vec!["a.rs".into()],
                state_field: "l".into(),
                selected: Some(0),
                on_select: None,
            },
            WidgetKind::Tabs {
                pages: vec![TabPage {
                    title: "First".into(),
                    text: "Body".into(),
                }],
                state_field: "t".into(),
                selected: Some(0),
                on_select: None,
            },
            WidgetKind::ScrollArea {
                spacing: 4,
                children: vec![],
            },
            WidgetKind::Frame {
                title: "Group".into(),
                spacing: 4,
                children: vec![],
            },
        ];
        let text_values = HashMap::new();
        let toggle_values = HashMap::new();
        for (i, kind) in kinds.into_iter().enumerate() {
            assert!(!kind_label(&kind).is_empty());
            let node = leaf(&format!("n{i}"), kind);
            let _el = render_flex_node(
                &node,
                None,
                &text_values,
                &toggle_values,
                rustide_core::theme::ThemeId::PlutoDark.palette(),
            );
        }
    }

    #[test]
    fn size_rule_labels_read_sanely() {
        assert_eq!(size_rule_label(&SizeRule::Fill), "Fill");
        assert_eq!(size_rule_label(&SizeRule::FillPortion(2)), "FillPortion(2)");
        assert_eq!(size_rule_label(&SizeRule::Fixed(32.0)), "Fixed(32)");
    }
}
