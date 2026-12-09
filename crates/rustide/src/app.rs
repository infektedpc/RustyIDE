//! RustyIDE main window: a Gambas-style visual Rust IDE.
//!
//! Layout (copied from the Gambas IDE, adapted to Rust):
//! * header bar — New Project, Open Folder, Save, Build, Run (F5), Stop
//! * left — Project Browser (real files of the open project)
//! * centre — Design | Code tabs
//! * right — Toolbox + Properties for the selected control
//! * bottom — Console | Tasks | Breakpoints | Diagnostics
//!
//! The GUI cannot run in the sandbox (no Wayland compositor); it is
//! verified by build / test / clippy / fmt plus the headless core
//! tests. Every visible control is wired to a real action (see the
//! audit in README.md); nothing is a decorative button.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use cosmic::app::{Core, Task};
use cosmic::iced::widget::canvas::{self, Fill, Frame, Geometry, Path, Program, Stroke, Text};
use cosmic::iced::{alignment, event, keyboard, mouse, Color, Length, Point, Rectangle, Size};
use cosmic::widget::text_editor::{Action as EditorAction, Content as EditorContent};
use cosmic::widget::{self, Id as WidgetId};
use cosmic::{Application, Element};

use rustide_core::breakpoints::Breakpoints;
use rustide_core::codegen;
use rustide_core::console::{classify_stderr_line, classify_stdout_line, ConsoleLine, LogLevel};
use rustide_core::form::{Control, ControlKind, Form};
use rustide_core::history::{read_property, CommandHistory, EditCommand, PropertyValue};
use rustide_core::layout::{
    canvas_to_form, canvas_transform, clamp_rect_to, clip_rect_to_bounds, control_rect, form_rect,
    plural, truncate_middle, window_to_form, SIDE_LEFT_WIDTH, SIDE_RIGHT_WIDTH,
};
use rustide_core::project::{scaffold_project, Project, ProjectKind};
use rustide_core::run::{OutputLine, Running};
use rustide_core::sync_form_to_disk;
use rustide_core::ui_schema::{FormSchema, WidgetKind};
use rustide_core::{ensure_handler_exists, scan_tasks, user_logic_template, TaskItem};

use crate::flex::{
    flex_design_view, flex_inspector_view, login_demo_schema, FlexMode, FlexSchemaChoice,
};
use crate::lsp::{LspDiagnostic, LspEvent, LspStatus};

// Joel's Pluto palette, used for the form canvas and accents.
const BASE_GREY: &str = "#2E2E2E";
const ACCENT_BLUE: &str = "#3E88FF";
const GLOW_TRAIL: &str = "#A1C0EB";
const HIGHLIGHT_PURPLE: &str = "#CF7DFF";

const CONSOLE_SCROLL_ID: &str = "console-scroll";
/// Keep only the tail of the console (structured lines) so the
/// bottom panel stays cheap. Panic/diagnostic rows keep their
/// parsed file:line:col so they stay clickable.
const CONSOLE_CAP_LINES: usize = 500;
/// Cap on rust-analyzer diagnostics shown in the Diagnostics tab.
const LSP_DIAGNOSTICS_CAP: usize = 200;

/// `PascalCase` struct name -> `snake_case` file stem
/// (`"LoginForm"` -> `"login_form"`, `"MainForm"` ->
/// `"main_form"`). Used for the flex form's on-disk file names.
fn struct_to_snake(name: &str) -> String {
    let mut out = String::new();
    for (i, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Widget id (`"btn_sign_in"`, `"username_input"`) -> the
/// `PascalCase` event-variant stem used when a double-click
/// auto-assigns an event binding (`"BtnSignInPressed"`,
/// `"UsernameInputChanged"`). Splits on `_`/`-`, capitalises
/// each segment.
fn pascal_case(id: &str) -> String {
    let mut out = String::new();
    for part in id.split(['_', '-']) {
        if part.is_empty() {
            continue;
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

/// Parse `#RRGGBB` (or `#RGB`) into an iced colour; falls back to white.
fn hex_color(hex: &str) -> Color {
    let hex = hex.trim_start_matches('#');
    let (r, g, b) = if hex.len() == 6 {
        (
            u8::from_str_radix(&hex[0..2], 16).unwrap_or(255),
            u8::from_str_radix(&hex[2..4], 16).unwrap_or(255),
            u8::from_str_radix(&hex[4..6], 16).unwrap_or(255),
        )
    } else if hex.len() == 3 {
        let d = |c: char| u8::from_str_radix(&format!("{c}{c}"), 16).unwrap_or(255);
        let mut it = hex.chars();
        (
            d(it.next().unwrap()),
            d(it.next().unwrap()),
            d(it.next().unwrap()),
        )
    } else {
        (255, 255, 255)
    };
    Color::from_rgb8(r, g, b)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CentreTab {
    Design,
    Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Console,
    Tasks,
    Breakpoints,
    /// rust-analyzer diagnostics (Milestone 4). Empty + a
    /// "not found" note when rust-analyzer is not installed.
    Diagnostics,
}

#[derive(Debug, Clone)]
pub enum Message {
    Poll,
    IcedEvent(Box<cosmic::iced::Event>),
    // Header bar.
    NewProjectDialog,
    NewProjectCancel,
    NewProjectNameChanged(String),
    NewProjectKindSelected(ProjectKind),
    NewProjectLocationChanged(String),
    NewProjectCreate,
    OpenFolderDialog,
    OpenFolderPicked(Option<String>),
    OpenFolderFailed(String),
    OpenPathChanged(String),
    OpenPathSubmit,
    Save,
    Build,
    Run,
    Stop,
    // Project browser / tabs.
    TreeFileClicked(PathBuf),
    CentreTabSelected(CentreTab),
    BottomTabSelected(BottomTab),
    // Designer.
    ToolboxSelected(ControlKind),
    CanvasPlace(ControlKind, f32, f32),
    CanvasSelect(Option<String>),
    CanvasDragTo(f32, f32),
    CanvasDragEnd,
    CanvasDoubleClick(String),
    DeleteSelected,
    /// Print the form's libcosmic layout sketch into the console.
    LayoutSketch,
    // Properties.
    PropNameChanged(String),
    PropTextChanged(String),
    PropXChanged(String),
    PropYChanged(String),
    PropWChanged(String),
    PropHChanged(String),
    PropBgChanged(String),
    PropVisibleToggled(bool),
    PropEnabledToggled(bool),
    // Flex canvas (v5 Milestone 2): click-to-select and live
    // inspector edits on the in-memory FormSchema. Milestone 3
    // routes those edits through CommandHistory and debounced
    // disk sync (FlexUndo / FlexRedo / the 150 ms flush).
    FlexModeSelected(FlexMode),
    FlexSchemaSelected(FlexSchemaChoice),
    FlexSelect(String),
    FlexLabelChanged(String),
    FlexPaddingChanged(String),
    FlexUndo,
    FlexRedo,
    // Code editor.
    EditorAction(EditorAction),
    AddBreakpoint,
    RemoveBreakpoint(usize),
    ClearConsole,
    /// Show only Stdout-excluded (error/panic) lines in the console.
    ConsoleErrorsOnlyToggled(bool),
    /// Jump to a file:line:col from a clickable console or
    /// diagnostics row (Milestone 4). Line/col are 1-based.
    JumpToLocation {
        file: PathBuf,
        line: usize,
        col: usize,
    },
    /// The rust-analyzer client connected; carries the files it
    /// didOpen at startup (Milestone 4).
    LspStarted(Vec<PathBuf>),
    /// The rust-analyzer client failed to start (Milestone 4).
    LspFailed(String),
}

// ---------------------------------------------------------------------
// Form canvas: an iced Canvas program that draws the form and its
// controls, and turns clicks/drags into messages.
// ---------------------------------------------------------------------

/// Snapshot of the form the canvas draws (cloned each view()).
#[derive(Clone)]
struct FormCanvasData {
    form: Form,
    selected: Option<String>,
    pending: Option<ControlKind>,
}

/// Drag state held by the canvas program.
#[derive(Default)]
struct CanvasState {
    drag: Option<DragInfo>,
    last_click: Option<(Instant, f32, f32)>,
}

struct DragInfo {
    grab_dx: f32,
    grab_dy: f32,
}

impl FormCanvasData {
    /// Scale + offset mapping form coordinates into canvas bounds
    /// (fit the whole form, centred). Delegates to
    /// `rustide_core::layout::canvas_transform` so the numbers are
    /// unit-tested headlessly.
    fn transform_struct(&self, bounds: Rectangle) -> rustide_core::layout::CanvasTransform {
        canvas_transform(
            self.form.width as f32,
            self.form.height as f32,
            bounds.width,
            bounds.height,
        )
    }

    /// Canvas-RELATIVE point -> form coordinates. `p` must be in
    /// canvas space (what `Cursor::position_in(bounds)` returns).
    /// Never pass a window-absolute point here — see
    /// [`Self::to_form_from_window`].
    fn to_form(&self, bounds: Rectangle, p: Point) -> (f32, f32) {
        canvas_to_form(self.transform_struct(bounds), p.x, p.y)
    }

    /// Window-ABSOLUTE point -> form coordinates. `p` is what
    /// `mouse::Event::CursorMoved { position }` carries (winit
    /// `PointerMoved`, origin = window top-left). v3 bug: this
    /// used to call `to_form` directly, which never subtracts
    /// `bounds.x / bounds.y`, so a drag jumped by
    /// `bounds.x / scale` right and `bounds.y / scale` down on
    /// the first move.
    fn to_form_from_window(&self, bounds: Rectangle, p: Point) -> (f32, f32) {
        window_to_form(bounds.x, bounds.y, self.transform_struct(bounds), p.x, p.y)
    }

    /// Topmost control under a form-space point, if any.
    fn hit_test(&self, fx: f32, fy: f32) -> Option<&Control> {
        self.form.controls.iter().rev().find(|c| {
            fx >= c.x as f32
                && fx < c.x as f32 + c.w as f32
                && fy >= c.y as f32
                && fy < c.y as f32 + c.h as f32
        })
    }
}

impl Program<Message, cosmic::Theme, cosmic::Renderer> for FormCanvasData {
    type State = CanvasState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let canvas::Event::Mouse(mouse_event) = event else {
            return None;
        };
        match mouse_event {
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let pos = cursor.position_in(bounds)?;
                let (fx, fy) = self.to_form(bounds, pos);
                // Double-click: same spot within 400 ms.
                let double = state.last_click.is_some_and(|(t, lx, ly)| {
                    t.elapsed() < Duration::from_millis(400)
                        && (lx - fx).abs() < 6.0
                        && (ly - fy).abs() < 6.0
                });
                state.last_click = Some((Instant::now(), fx, fy));
                if let Some(kind) = self.pending {
                    // Toolbox placement: click places the control.
                    return Some(canvas::Action::publish(Message::CanvasPlace(kind, fx, fy)));
                }
                if double {
                    if let Some(c) = self.hit_test(fx, fy) {
                        let id = c.id.clone();
                        return Some(canvas::Action::publish(Message::CanvasDoubleClick(id)));
                    }
                    return None;
                }
                match self.hit_test(fx, fy) {
                    Some(c) => {
                        state.drag = Some(DragInfo {
                            grab_dx: fx - c.x as f32,
                            grab_dy: fy - c.y as f32,
                        });
                        Some(canvas::Action::publish(Message::CanvasSelect(Some(
                            c.id.clone(),
                        ))))
                    }
                    None => Some(canvas::Action::publish(Message::CanvasSelect(None))),
                }
            }
            mouse::Event::CursorMoved { position } => {
                let Some(drag) = &state.drag else {
                    return None;
                };
                if position.x < bounds.x
                    || position.y < bounds.y
                    || position.x > bounds.x + bounds.width
                    || position.y > bounds.y + bounds.height
                {
                    return None;
                }
                // `position` is WINDOW-ABSOLUTE (winit PointerMoved),
                // not canvas-relative: subtract the bounds origin
                // first via to_form_from_window. Feeding it straight
                // to to_form() was the v3 drag bug — the control
                // jumped by bounds.x/scale right and bounds.y/scale
                // down on the first move.
                let (fx, fy) = self.to_form_from_window(bounds, *position);
                Some(canvas::Action::publish(Message::CanvasDragTo(
                    fx - drag.grab_dx,
                    fy - drag.grab_dy,
                )))
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) => {
                if state.drag.take().is_some() {
                    Some(canvas::Action::publish(Message::CanvasDragEnd))
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &cosmic::Renderer,
        _theme: &cosmic::Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry<cosmic::Renderer>> {
        let mut frame = Frame::new(renderer, bounds.size());
        let t = canvas_transform(
            self.form.width as f32,
            self.form.height as f32,
            bounds.width,
            bounds.height,
        );
        if t.scale <= 0.0 {
            return vec![frame.into_geometry()];
        }
        // Clip EVERYTHING to the canvas bounds (0, 0, bw, bh).
        // iced's Canvas does not clip geometry to its bounds, so a
        // form rect computed from stale or intermediate bounds —
        // e.g. the 776x582 form rect left over from a maximise ->
        // un-maximise resize, which painted #2E2E2E over the
        // Console in the 2026-12-08 v4 screenshot — would otherwise
        // paint over the Toolbox, Properties and Console. The
        // transform already fits the form inside the bounds, so in
        // the normal case this clip is a no-op (see the
        // `form_rect_from_current_bounds_never_needs_clipping`
        // test); it only bites when the bounds are wrong.
        let Some((fx, fy, fw, fh)) = clip_rect_to_bounds(
            form_rect(t, self.form.width as f32, self.form.height as f32),
            bounds.width,
            bounds.height,
        ) else {
            return vec![frame.into_geometry()];
        };
        let scale = t.scale;
        // Drop shadow behind the form, so it reads as a real window.
        // Clipped to the bounds like everything else: the +4 offset
        // must never push it over a neighbouring panel.
        if let Some((sx, sy, sw, sh)) =
            clip_rect_to_bounds((fx + 4.0, fy + 4.0, fw, fh), bounds.width, bounds.height)
        {
            frame.fill(
                &Path::rectangle(Point::new(sx, sy), Size::new(sw, sh)),
                Fill::from(Color::from_rgba(0.0, 0.0, 0.0, 0.35)),
            );
        }
        // Form background: Joel's dark grey base, so white text reads.
        frame.fill(
            &Path::rectangle(Point::new(fx, fy), Size::new(fw, fh)),
            Fill::from(hex_color(BASE_GREY)),
        );
        // Title bar strip with the form name (drawn first, so a
        // control placed at the top of the form still paints over it).
        if scale >= 0.4 {
            let bar_h = (22.0 * scale).max(10.0);
            frame.fill(
                &Path::rectangle(Point::new(fx, fy), Size::new(fw, bar_h)),
                Fill::from(hex_color(ACCENT_BLUE)),
            );
            frame.fill_text(Text {
                content: self.form.name.clone(),
                position: Point::new(fx + 8.0 * scale, fy + bar_h / 2.0),
                color: Color::WHITE,
                size: (12.0 * scale).max(7.0).into(),
                align_x: alignment::Horizontal::Left.into(),
                align_y: alignment::Vertical::Center,
                ..Default::default()
            });
        }
        // Form border.
        frame.stroke(
            &Path::rectangle(Point::new(fx, fy), Size::new(fw, fh)),
            Stroke::default()
                .with_color(hex_color(GLOW_TRAIL))
                .with_width(1.0),
        );
        for c in &self.form.controls {
            // Hidden controls do not paint at all (the Visible
            // property toggle used to have no visible effect).
            if !c.visible {
                continue;
            }
            // Clip every control to the form rect. iced's Canvas
            // does not clip geometry to its bounds, so a control
            // that sticks out of the form (e.g. from a hand-edited
            // .form.json) used to paint over the neighbouring
            // panels as a giant bar — the 2026-12-08 resize bug.
            let Some((x, y, w, h)) = clamp_rect_to(
                control_rect(t, c.x as f32, c.y as f32, c.w as f32, c.h as f32),
                (fx, fy, fw, fh),
            ) else {
                continue;
            };
            let rect = Path::rectangle(Point::new(x, y), Size::new(w, h));
            match c.kind {
                // A slider is a dark track with a thumb, not a solid
                // bar of colour: a solid #A1C0EB rect is what read
                // as a "giant blue rectangle" in the bug screenshot.
                ControlKind::Slider => {
                    frame.fill(&rect, Fill::from(hex_color("#4A4A4A")));
                    let thumb_w = (14.0 * scale).max(6.0).min(w);
                    let thumb = Path::rectangle(
                        Point::new(x + (w - thumb_w) / 2.0, y),
                        Size::new(thumb_w, h),
                    );
                    frame.fill(&thumb, Fill::from(hex_color(&c.bg)));
                }
                // A panel's default bg is the same #2E2E2E as the
                // form, so it was invisible; lighten it so the
                // container reads as a container.
                ControlKind::Panel => {
                    let fill: &str = if c.bg == BASE_GREY { "#3A3A3A" } else { &c.bg };
                    frame.fill(&rect, Fill::from(hex_color(fill)));
                }
                _ => {
                    frame.fill(&rect, Fill::from(hex_color(&c.bg)));
                }
            }
            let border = if Some(&c.id) == self.selected.as_ref() {
                Stroke::default()
                    .with_color(hex_color(ACCENT_BLUE))
                    .with_width(2.5)
            } else {
                Stroke::default()
                    .with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.35))
                    .with_width(1.0)
            };
            frame.stroke(&rect, border);
            // Caption text, centred — but only when it actually fits
            // in the scaled rect. The old code clamped the size to a
            // 9px minimum, so at a small canvas scale the text
            // overflowed its rect and overlapped the neighbours.
            // At a tiny scale the rect alone carries the control;
            // the text comes back as the canvas grows.
            if !c.text.is_empty() && h >= 12.0 {
                let size = (14.0 * scale).clamp(7.0, 14.0);
                let est_w = c.text.chars().count() as f32 * size * 0.55;
                if est_w <= w * 0.9 {
                    frame.fill_text(Text {
                        content: c.text.clone(),
                        position: Point::new(x + w / 2.0, y + h / 2.0),
                        color: hex_color(&c.fg),
                        size: size.into(),
                        align_x: alignment::Horizontal::Center.into(),
                        align_y: alignment::Vertical::Center,
                        ..Default::default()
                    });
                }
            }
            // Small name tag under the control, so the canvas is
            // readable even for empty-text controls — only at a
            // scale where it fits inside the rect.
            if scale >= 0.5 && h >= 16.0 {
                frame.fill_text(Text {
                    content: c.name.clone(),
                    position: Point::new(x + 2.0, y + h - 4.0),
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.55),
                    size: (9.0 * scale).max(7.0).into(),
                    align_x: alignment::Horizontal::Left.into(),
                    align_y: alignment::Vertical::Bottom,
                    ..Default::default()
                });
            }
        }
        if self.form.controls.is_empty() {
            frame.fill_text(Text {
                content: "Empty form — pick a control in the Toolbox, then click here to place it."
                    .to_string(),
                position: Point::new(bounds.width / 2.0, bounds.height / 2.0),
                color: hex_color(HIGHLIGHT_PURPLE),
                size: 14.0.into(),
                align_x: alignment::Horizontal::Center.into(),
                align_y: alignment::Vertical::Center,
                ..Default::default()
            });
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        mouse::Interaction::Crosshair
    }
}

pub struct App {
    core: Core,
    project: Option<Project>,
    tree: Vec<PathBuf>,
    centre_tab: CentreTab,
    bottom_tab: BottomTab,
    // Form designer (v4 absolute canvas).
    form: Option<Form>,
    form_path: Option<PathBuf>,
    form_dirty: bool,
    selected_control: Option<String>,
    toolbox_pending: Option<ControlKind>,
    // Flex-tree designer (v5 Milestone 2). Separate state from
    // the v4 form above: switching modes never loses either side.
    flex_mode: FlexMode,
    flex_schema: FormSchema,
    flex_schema_choice: FlexSchemaChoice,
    flex_selected: Option<String>,
    flex_text_values: HashMap<String, String>,
    flex_toggle_values: HashMap<String, bool>,
    // Flex undo/redo + debounced codegen (v5 Milestone 3).
    // History is for the flex FormSchema only — the v4 absolute
    // form model has no history and is untouched.
    flex_history: CommandHistory,
    flex_codegen_dirty: bool,
    flex_codegen_due: Option<Instant>,
    /// Last flex-canvas click (time + widget id) for the
    /// double-click detector (Milestone 4): the spec says
    /// timestamp check in state, not an iced double-click API.
    flex_last_click: Option<(Instant, String)>,
    // Code editor.
    editor: EditorContent,
    editor_path: Option<PathBuf>,
    editor_dirty: bool,
    // Bottom panels.
    /// Structured console lines (Milestone 4): stdout, stderr,
    /// panics and system messages, with parsed file:line:col
    /// locations on panic/diagnostic rows so they are clickable.
    /// Replaces the old single `String` console.
    console_lines: Vec<ConsoleLine>,
    /// Console filter: hide plain Stdout/System lines, show only
    /// Stderr/Panic rows (Milestone 4).
    console_errors_only: bool,
    tasks: Vec<(String, TaskItem)>,
    breakpoints: Breakpoints,
    /// rust-analyzer diagnostics (Milestone 4), newest last.
    lsp_diagnostics: Vec<LspDiagnostic>,
    /// rust-analyzer client state (Milestone 4). `lsp_events`
    /// is the std channel the background reader task sends
    /// `LspEvent`s on; `lsp_outbound` is the tokio channel the
    /// IDE sends JSON-RPC notifications through.
    lsp_status: LspStatus,
    lsp_outbound: Option<tokio::sync::mpsc::Sender<String>>,
    lsp_events: Option<Receiver<LspEvent>>,
    /// Files the LSP client has didOpen'd (so later didChange
    /// calls are valid), and the doc version counter for them.
    lsp_opened: HashSet<PathBuf>,
    lsp_doc_version: i32,
    // Running process (cargo run / cargo check).
    running: Option<Running>,
    run_rx: Option<Receiver<OutputLine>>,
    run_label: String,
    // New Project dialog.
    show_new_dialog: bool,
    np_name: String,
    np_kind: ProjectKind,
    np_location: String,
    // Open Folder fallback path field.
    open_path: String,
    note: String,
}

use std::fs;

use cosmic::iced::font;
use cosmic::iced::Subscription;

impl App {
    /// Append a system line to the console (Milestone 4: the
    /// console is structured [`ConsoleLine`]s now, not one big
    /// string; multi-line input is split into one line each).
    fn log(&mut self, line: impl Into<String>) {
        for part in line.into().split('\n') {
            if part.is_empty() {
                continue;
            }
            self.console_lines.push(ConsoleLine::system(part));
        }
        self.cap_console();
    }

    /// Keep only the tail of the console so the bottom panel
    /// stays cheap.
    fn cap_console(&mut self) {
        if self.console_lines.len() > CONSOLE_CAP_LINES {
            let cut = self.console_lines.len() - CONSOLE_CAP_LINES;
            self.console_lines.drain(..cut);
        }
    }

    // --- Flex undo/redo + debounced codegen (v5 Milestone 3) ---

    /// Where the active flex form syncs to disk: the open
    /// project's `forms/<snake>.form.ron` + `src/<snake>.ui.rs`,
    /// where `<snake>` is the schema's struct name in snake_case
    /// (`LoginForm` -> `login_form`). None when no project is
    /// open — flex edits then stay in memory only.
    fn flex_sync_paths(&self) -> Option<(PathBuf, PathBuf)> {
        let project = self.project.as_ref()?;
        let stem = struct_to_snake(&self.flex_schema.struct_name);
        Some((
            project.forms_dir().join(format!("{stem}.form.ron")),
            project.path.join("src").join(format!("{stem}.ui.rs")),
        ))
    }

    /// Mark the flex schema dirty and (re)arm the 150 ms
    /// debounced flush (spec section 9). The canvas re-renders
    /// immediately — disk is only written when the timer fires.
    fn flex_mark_dirty(&mut self) {
        self.flex_codegen_dirty = true;
        self.flex_codegen_due = Some(Instant::now() + Duration::from_millis(150));
    }

    /// Write the pending flex form to disk, if any. Called from
    /// the Poll tick when the debounce timer has fired, and
    /// before switching flex schemas (so edits are not lost).
    /// A failed or project-less flush logs to the console and
    /// clears the dirty flag either way — the in-memory schema
    /// is the source of truth, the disk copy is a sync target.
    fn flex_flush_codegen(&mut self) {
        if !self.flex_codegen_dirty {
            self.flex_codegen_due = None;
            return;
        }
        self.flex_codegen_dirty = false;
        self.flex_codegen_due = None;
        match self.flex_sync_paths() {
            Some((ron_path, ui_path)) => {
                match sync_form_to_disk(&self.flex_schema, &ron_path, &ui_path) {
                    Ok(()) => {
                        self.log(format!(
                            "Flex saved: {} + {}",
                            ron_path.display(),
                            ui_path.display()
                        ));
                        // Tell rust-analyzer the generated file
                        // changed (Milestone 4) so autocomplete
                        // sees new Message variants / ui fields.
                        self.lsp_notify_watched(&[ron_path, ui_path]);
                    }
                    Err(e) => self.log(format!("Flex save failed: {e}")),
                }
            }
            None => self.log("Flex: no project open — edits kept in memory only."),
        }
    }

    /// Apply one inspector edit to the flex schema through
    /// [`CommandHistory`] (so it is undoable and merges with
    /// consecutive edits on the same property), then arm the
    /// debounced flush. No-op when nothing is selected or the
    /// node has no such property.
    fn flex_edit_property(&mut self, id: &str, new_value: PropertyValue) {
        let Some(node) = self.flex_schema.find_node(id) else {
            return;
        };
        let Some(old_value) = read_property(node, &new_value) else {
            return;
        };
        self.flex_history.push_and_apply(
            &mut self.flex_schema.root,
            EditCommand::UpdateProperty {
                widget_id: id.to_string(),
                old_value,
                new_value,
            },
        );
        self.flex_mark_dirty();
    }

    // --- Milestone 4: double-click -> handler injection ---

    /// Double-click a widget in the Flex canvas: make sure the
    /// widget has an event binding in the FormSchema (auto-assign
    /// one, e.g. `BtnSignInPressed`, when it has none — undoable,
    /// through the same history as inspector edits), flush the
    /// generated `.ui.rs` immediately, inject the handler arm
    /// into the open project's user logic file, and jump the
    /// code editor to the new arm's `todo!()` line.
    ///
    /// Only Button / TextInput / Toggler have events; other
    /// widgets get a console note and nothing else. When no
    /// project is open there is no user logic file to write, so
    /// the binding is still set in the in-memory schema and the
    /// console says so — nothing destructive happens.
    fn flex_double_click(&mut self, id: &str) {
        let Some(node) = self.flex_schema.find_node(id).cloned() else {
            return;
        };
        let (variant, has_payload, prop_value) = match &node.kind {
            WidgetKind::Button { on_press, .. } => {
                let v = on_press
                    .clone()
                    .unwrap_or_else(|| format!("{}Pressed", pascal_case(id)));
                (v.clone(), false, PropertyValue::OnPressEvent(Some(v)))
            }
            WidgetKind::TextInput { on_input, .. } => {
                let v = on_input
                    .clone()
                    .unwrap_or_else(|| format!("{}Changed", pascal_case(id)));
                (v.clone(), true, PropertyValue::OnInputEvent(Some(v)))
            }
            WidgetKind::Toggler { on_toggle, .. } => {
                let v = on_toggle
                    .clone()
                    .unwrap_or_else(|| format!("{}Toggled", pascal_case(id)));
                (v.clone(), true, PropertyValue::OnToggleEvent(Some(v)))
            }
            _ => {
                self.log(format!(
                    "{id} has no event — double-click works on Button, TextInput and Toggler."
                ));
                return;
            }
        };
        // Ensure the binding exists in the schema (undoable).
        self.flex_edit_property(id, prop_value);
        // Flush the .ui.rs now so the generated file is current
        // before the handler is injected.
        self.flex_mark_dirty();
        self.flex_flush_codegen();

        // User logic file: src/<snake>.rs under the open project.
        let Some(project) = self.project.clone() else {
            self.log(
                "Double-click: no project open — the event binding is set in the flex form; \
                 open a project to write its handler.",
            );
            return;
        };
        let stem = struct_to_snake(&self.flex_schema.struct_name);
        let logic_path = project.path.join("src").join(format!("{stem}.rs"));
        let source = match fs::read_to_string(&logic_path) {
            Ok(s) => s,
            Err(_) => {
                // No user logic file yet: scaffold one from the
                // template (same shape as `scaffold.rs` emits).
                let template = user_logic_template(
                    &self.flex_schema.struct_name,
                    &self.flex_schema.message_enum_name,
                );
                match fs::write(&logic_path, &template) {
                    Ok(()) => {
                        self.log(format!("Created {}", logic_path.display()));
                        template
                    }
                    Err(e) => {
                        self.log(format!("Cannot create {}: {e}", logic_path.display()));
                        return;
                    }
                }
            }
        };
        match ensure_handler_exists(
            &source,
            &self.flex_schema.message_enum_name,
            &variant,
            has_payload,
        ) {
            Ok((new_source, target_line)) => {
                if new_source != source {
                    if let Err(e) = fs::write(&logic_path, &new_source) {
                        self.log(format!("Cannot write {}: {e}", logic_path.display()));
                        return;
                    }
                    self.log(format!(
                        "Added handler {variant} to {}",
                        logic_path.display()
                    ));
                }
                self.load_code_file(&logic_path);
                // Cursor on the injected arm's todo!() line
                // (0-based target_line from the injector).
                self.editor.move_to(cosmic::widget::text_editor::Cursor {
                    position: cosmic::widget::text_editor::Position {
                        line: target_line,
                        column: 0,
                    },
                    selection: None,
                });
                self.centre_tab = CentreTab::Code;
                // The logic file changed on disk: open it for the
                // LSP client if it was not already, then tell it
                // the contents changed.
                self.lsp_notify_watched(std::slice::from_ref(&logic_path));
                self.lsp_notify_did_change(&logic_path);
            }
            Err(e) => self.log(format!("Could not inject handler {variant}: {e}")),
        }
    }

    // --- Milestone 4: rust-analyzer LSP client wiring ---

    /// Start the rust-analyzer client for the open project, if
    /// it has not been started yet. Returns the task that drives
    /// the async spawn — the caller must return it from
    /// `update()`. Degrades gracefully when rust-analyzer is
    /// not installed: one console line, status `NotFound`, and
    /// the IDE keeps working.
    fn lsp_start(&mut self) -> Task<Message> {
        if !matches!(self.lsp_status, LspStatus::NotStarted) {
            return Task::none();
        }
        let Some(project) = self.project.clone() else {
            return Task::none();
        };
        if crate::lsp::find_rust_analyzer().is_none() {
            self.lsp_status = LspStatus::NotFound;
            self.log(
                "rust-analyzer not found — install it (e.g. `rustup component add rust-analyzer`) \
                 for autocomplete and diagnostics. The IDE works without it.",
            );
            return Task::none();
        }
        self.lsp_status = LspStatus::Starting;
        let (out_tx, out_rx) = tokio::sync::mpsc::channel::<String>(64);
        let (ev_tx, ev_rx) = std::sync::mpsc::channel::<LspEvent>();
        self.lsp_events = Some(ev_rx);
        self.lsp_outbound = Some(out_tx.clone());
        let root = project.path.clone();
        cosmic::task::future(async move {
            match crate::lsp::start_lsp(root, ev_tx, out_tx, out_rx).await {
                Ok(opened) => Message::LspStarted(opened),
                Err(e) => Message::LspFailed(e),
            }
        })
    }

    /// Send one JSON-RPC body to rust-analyzer, if the client
    /// runs. Best effort: a full channel drops the message.
    fn lsp_send(&self, body: String) {
        if let Some(tx) = &self.lsp_outbound {
            let _ = tx.try_send(body);
        }
    }

    /// Notify rust-analyzer that `paths` changed on disk
    /// (`workspace/didChangeWatchedFiles`). Rust files the client
    /// has not opened yet are didOpen'd first, so a later
    /// didChange for them is valid.
    fn lsp_notify_watched(&mut self, paths: &[PathBuf]) {
        if self.lsp_outbound.is_none() {
            return;
        }
        self.lsp_send(crate::lsp::notification_json(
            "workspace/didChangeWatchedFiles",
            crate::lsp::did_change_watched_files_params(paths),
        ));
        for path in paths {
            if path.extension().is_some_and(|e| e == "rs") && !self.lsp_opened.contains(path) {
                if let Ok(text) = fs::read_to_string(path) {
                    self.lsp_send(crate::lsp::notification_json(
                        "textDocument/didOpen",
                        crate::lsp::did_open_params(&crate::lsp::file_uri(path), &text),
                    ));
                    self.lsp_opened.insert(path.clone());
                }
            }
        }
    }

    /// Notify rust-analyzer that a file the client opened has new
    /// contents (`textDocument/didChange`, full-document sync).
    /// No-op when the client is not running or the file was
    /// never opened.
    fn lsp_notify_did_change(&mut self, path: &std::path::Path) {
        if self.lsp_outbound.is_none() || !self.lsp_opened.contains(path) {
            return;
        }
        let Ok(text) = fs::read_to_string(path) else {
            return;
        };
        self.lsp_doc_version += 1;
        let version = self.lsp_doc_version;
        self.lsp_send(crate::lsp::notification_json(
            "textDocument/didChange",
            crate::lsp::did_change_params(&crate::lsp::file_uri(path), version, &text),
        ));
    }

    /// Drain LSP events (diagnostics, child exit) from the
    /// background reader task. Called on the Poll tick, like
    /// `drain_run` — the channel borrow ends before logging.
    fn drain_lsp_events(&mut self) {
        let mut events: Vec<LspEvent> = Vec::new();
        if let Some(rx) = &self.lsp_events {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                LspEvent::Diagnostic(d) => {
                    self.lsp_diagnostics.push(d);
                    if self.lsp_diagnostics.len() > LSP_DIAGNOSTICS_CAP {
                        let cut = self.lsp_diagnostics.len() - LSP_DIAGNOSTICS_CAP;
                        self.lsp_diagnostics.drain(..cut);
                    }
                }
                LspEvent::Exited(code) => {
                    self.lsp_status = LspStatus::Failed(format!(
                        "rust-analyzer exited (code {})",
                        code.map(|c| c.to_string())
                            .unwrap_or_else(|| "signal".to_string())
                    ));
                    self.log("rust-analyzer exited — diagnostics are no longer updated.");
                }
            }
        }
    }

    /// Open a project directory: rebuild the tree, load breakpoints,
    /// open the first form (if any) and src/main.rs (if any), and
    /// start the rust-analyzer client for it (Milestone 4).
    /// Returns the task driving the async LSP spawn — callers
    /// must return it from `update()`.
    fn open_project(&mut self, path: PathBuf) -> Task<Message> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "project".to_string());
        let kind = if path.join("forms").is_dir() {
            ProjectKind::Graphical
        } else if path.join("src").join("lib.rs").exists() {
            ProjectKind::Library
        } else {
            ProjectKind::Console
        };
        let project = Project::new(name, kind, path.clone());
        self.tree = project.tree_files();
        self.breakpoints = Breakpoints::load(&path);
        self.project = Some(project);
        self.form = None;
        self.form_path = None;
        self.form_dirty = false;
        self.selected_control = None;
        // Open the first form, if any.
        let form_file = self
            .tree
            .iter()
            .find(|p| p.extension().map(|e| e == "json").unwrap_or(false))
            .cloned();
        if let Some(f) = form_file {
            self.load_form(&f);
        }
        // Open src/main.rs (or lib.rs) in the code editor.
        let code = [
            path.join("src").join("main.rs"),
            path.join("src").join("lib.rs"),
        ]
        .into_iter()
        .find(|p| p.exists());
        if let Some(c) = code {
            self.load_code_file(&c);
        } else {
            self.editor = EditorContent::new();
            self.editor_path = None;
        }
        self.rescan_tasks();
        self.log(format!("Opened project {}", path.display()));
        self.note = format!("Project: {}", path.display());
        // (Re)start the rust-analyzer client for this project
        // (Milestone 4). The previous client, if any, shuts down
        // on its own: replacing `lsp_outbound` drops the old
        // sender, the writer task exits, stdin closes, and the
        // old child exits on EOF. Clear per-project LSP state so
        // the new client's LspStarted message rebuilds it.
        self.lsp_status = LspStatus::NotStarted;
        self.lsp_diagnostics.clear();
        self.lsp_opened.clear();
        self.lsp_doc_version = 0;
        self.lsp_start()
    }

    fn load_form(&mut self, path: &PathBuf) {
        match fs::read_to_string(path) {
            Ok(json) => match Form::from_json(&json) {
                Ok(form) => {
                    self.form = Some(form);
                    self.form_path = Some(path.clone());
                    self.form_dirty = false;
                    self.selected_control = None;
                    self.centre_tab = CentreTab::Design;
                    self.log(format!("Opened form {}", path.display()));
                }
                Err(e) => self.log(format!("Cannot parse form {}: {e}", path.display())),
            },
            Err(e) => self.log(format!("Cannot read form {}: {e}", path.display())),
        }
    }

    fn load_code_file(&mut self, path: &PathBuf) {
        match fs::read_to_string(path) {
            Ok(text) => {
                self.editor = EditorContent::with_text(&text);
                self.editor_path = Some(path.clone());
                self.editor_dirty = false;
                self.centre_tab = CentreTab::Code;
                self.rescan_tasks();
                self.log(format!("Opened {}", path.display()));
            }
            Err(e) => self.log(format!("Cannot read {}: {e}", path.display())),
        }
    }

    fn rescan_tasks(&mut self) {
        self.tasks.clear();
        if let Some(path) = &self.editor_path {
            let file = self
                .relative_display(path)
                .unwrap_or_else(|| path.display().to_string());
            for task in scan_tasks(&self.editor.text()) {
                self.tasks.push((file.clone(), task));
            }
        }
    }

    fn relative_display(&self, path: &std::path::Path) -> Option<String> {
        let project = self.project.as_ref()?;
        path.strip_prefix(&project.path)
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
    }

    fn save_form(&mut self) {
        if let (Some(form), Some(path)) = (&self.form, &self.form_path) {
            match form.to_json() {
                Ok(json) => match fs::write(path, json) {
                    Ok(()) => {
                        self.form_dirty = false;
                        self.log(format!("Saved form {}", path.display()));
                    }
                    Err(e) => self.log(format!("Cannot save form: {e}")),
                },
                Err(e) => self.log(format!("Cannot serialise form: {e}")),
            }
        }
    }

    fn save_code(&mut self) {
        let Some(path) = self.editor_path.clone() else {
            return;
        };
        match fs::write(&path, self.editor.text()) {
            Ok(()) => {
                self.editor_dirty = false;
                self.rescan_tasks();
                self.log(format!("Saved {}", path.display()));
            }
            Err(e) => self.log(format!("Cannot save {}: {e}", path.display())),
        }
    }

    /// Spawn `cargo <args...>` in the project dir, streaming output
    /// into the console. Flushes pending flex form changes and
    /// saves the editor first, so Run builds the code on screen,
    /// and runs cargo with `RUST_BACKTRACE=1` /
    /// `CARGO_TERM_COLOR=never` (Milestone 4, spec section 12).
    /// Returns false when there is nothing to run.
    fn spawn_cargo(&mut self, args: &[&str], label: &str) -> bool {
        let Some(project_path) = self.project.as_ref().map(|p| p.path.clone()) else {
            self.log("No project open — create or open a project first.");
            return false;
        };
        if self.running.is_some() {
            self.log("A process is already running — Stop it first.");
            return false;
        }
        // Flush the flex form (debounced .form.ron / .ui.rs) and
        // save the editor so cargo builds what is on screen.
        self.flex_flush_codegen();
        if self.editor_dirty {
            self.save_code();
        }
        self.log(format!(
            "$ cargo {}  (in {})",
            args.join(" "),
            project_path.display()
        ));
        match Running::spawn_env(
            "cargo",
            args,
            &project_path,
            &[("RUST_BACKTRACE", "1"), ("CARGO_TERM_COLOR", "never")],
        ) {
            Ok((running, rx)) => {
                self.running = Some(running);
                self.run_rx = Some(rx);
                self.run_label = label.to_string();
                true
            }
            Err(e) => {
                self.log(format!("Cannot run cargo: {e}"));
                false
            }
        }
    }

    fn drain_run(&mut self) -> bool {
        // Drain first (borrow ends), then log: logging mutably
        // borrows self, which the channel borrow would block.
        let mut lines: Vec<OutputLine> = Vec::new();
        if let Some(rx) = &self.run_rx {
            while let Ok(line) = rx.try_recv() {
                lines.push(line);
            }
        }
        let mut console_grew = false;
        let mut finished = false;
        let mut saw_panic = false;
        let run_label = self.run_label.clone();
        for line in lines {
            match line {
                // Milestone 4: classify each line so panics and
                // diagnostics keep their file:line:col location
                // (clickable rows) and a panic auto-expands the
                // console.
                OutputLine::Stdout(l) => {
                    self.console_lines.push(classify_stdout_line(&l));
                    console_grew = true;
                }
                OutputLine::Stderr(l) => {
                    let parsed = classify_stderr_line(&l);
                    if parsed.level == LogLevel::Panic {
                        saw_panic = true;
                    }
                    self.console_lines.push(parsed);
                    console_grew = true;
                }
                OutputLine::Exited(code) => {
                    self.console_lines.push(ConsoleLine::system(format!(
                        "— {run_label} finished (exit {}) —",
                        code.map(|c| c.to_string())
                            .unwrap_or_else(|| "signal".to_string())
                    )));
                    console_grew = true;
                    finished = true;
                }
            }
        }
        self.cap_console();
        if saw_panic {
            // A panic in the run output: show the console tab so
            // the user sees the clickable panic row at once.
            self.bottom_tab = BottomTab::Console;
        }
        if finished {
            self.running = None;
            self.run_rx = None;
        }
        console_grew
    }

    fn stop_run(&mut self) {
        if let Some(mut running) = self.running.take() {
            running.kill();
            self.run_rx = None;
            self.log("— stopped —");
        } else {
            self.log("Nothing is running.");
        }
    }

    /// Double-click a control: switch to the Code tab and insert its
    /// event stub into src/main.rs if it is missing, cursor on the stub.
    fn open_event_stub(&mut self, control_id: &str) {
        let Some(form) = &self.form else { return };
        let Some(control) = form.control(control_id).cloned() else {
            return;
        };
        let Some(project) = &self.project else { return };
        let main_path = project.main_rs_path();
        if self.editor_path.as_deref() != Some(main_path.as_path()) {
            if main_path.exists() {
                self.load_code_file(&main_path);
            } else {
                self.log("No src/main.rs to put the event stub in.");
                return;
            }
        }
        let stub = codegen::event_stub(&control);
        let fn_name = codegen::stub_fn_name(&control);
        let (text, inserted) =
            codegen::insert_stub_if_missing(&self.editor.text(), &stub, &fn_name);
        if inserted {
            self.editor = EditorContent::with_text(&text);
            self.editor_dirty = true;
            self.log(format!("Added event stub {fn_name}() to src/main.rs"));
        }
        // Move the cursor to the stub.
        if let Some(line) = text
            .lines()
            .position(|l| l.contains(&format!("fn {fn_name}(")))
        {
            self.editor.move_to(cosmic::widget::text_editor::Cursor {
                position: cosmic::widget::text_editor::Position { line, column: 0 },
                selection: None,
            });
        }
        self.centre_tab = CentreTab::Code;
    }

    fn selected_control_mut(&mut self) -> Option<&mut Control> {
        let id = self.selected_control.clone()?;
        self.form.as_mut()?.control_mut(&id)
    }

    fn selected_control(&self) -> Option<&Control> {
        let id = self.selected_control.as_ref()?;
        self.form.as_ref()?.control(id)
    }

    /// Bold when the property differs from a fresh control's default.
    fn bold_if(&self, changed: bool) -> cosmic::iced::Font {
        cosmic::iced::Font {
            weight: if changed {
                font::Weight::Bold
            } else {
                font::Weight::Normal
            },
            ..Default::default()
        }
    }
}

impl Application for App {
    type Executor = cosmic::executor::Default;
    type Flags = ();
    type Message = Message;

    const APP_ID: &'static str = "org.rustide.RustIde";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(mut core: Core, _flags: Self::Flags) -> (Self, Task<Self::Message>) {
        core.window.show_headerbar = true;
        // Centre title: empty on purpose. libcosmic renders no
        // centre element at all when the title is empty
        // (header_bar.rs: centre is None unless the centre region
        // or the title is non-empty), so the header shows
        // "RustyIDE" exactly once — the heading in header_start().
        core.window.header_title = Self::HEADER_TITLE.to_string();
        let mut app = Self {
            core,
            project: None,
            tree: Vec::new(),
            centre_tab: CentreTab::Design,
            bottom_tab: BottomTab::Console,
            form: None,
            form_path: None,
            form_dirty: false,
            selected_control: None,
            toolbox_pending: None,
            flex_mode: FlexMode::Absolute,
            flex_schema: FormSchema::default_empty(),
            flex_schema_choice: FlexSchemaChoice::Empty,
            flex_selected: Some("root_column".to_string()),
            flex_text_values: HashMap::new(),
            flex_toggle_values: HashMap::new(),
            flex_history: CommandHistory::new(),
            flex_codegen_dirty: false,
            flex_codegen_due: None,
            flex_last_click: None,
            editor: EditorContent::new(),
            editor_path: None,
            editor_dirty: false,
            console_lines: Vec::new(),
            console_errors_only: false,
            tasks: Vec::new(),
            breakpoints: Breakpoints::new(),
            lsp_diagnostics: Vec::new(),
            lsp_status: LspStatus::NotStarted,
            lsp_outbound: None,
            lsp_events: None,
            lsp_opened: HashSet::new(),
            lsp_doc_version: 0,
            running: None,
            run_rx: None,
            run_label: String::new(),
            show_new_dialog: false,
            np_name: String::new(),
            np_kind: ProjectKind::Graphical,
            np_location: String::new(),
            open_path: String::new(),
            note: "Welcome to RustyIDE — a Gambas-style visual Rust IDE.".to_string(),
        };
        // Startup demo: never an empty grey window. Scaffold the
        // HelloWorld example under the workspace examples dir on
        // first run, then open it.
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        let demo_dir = PathBuf::from(&home)
            .join("workspace")
            .join("rustide")
            .join("examples")
            .join("hello-world");
        if !demo_dir.join("Cargo.toml").exists() {
            match scaffold_project(
                "hello-world",
                ProjectKind::Graphical,
                demo_dir.parent().unwrap(),
            ) {
                Ok(_) => app.log("Created demo project examples/hello-world."),
                Err(e) => app.log(format!("Demo project could not be created: {e}")),
            }
        }
        let lsp_task = if demo_dir.join("Cargo.toml").exists() {
            app.open_project(demo_dir)
        } else {
            app.log("No project open. Use New Project or Open Folder.");
            Task::none()
        };
        (
            app,
            Task::batch(vec![
                cosmic::command::set_theme(cosmic::Theme::dark()),
                lsp_task,
            ]),
        )
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::batch(vec![
            cosmic::iced::time::every(Duration::from_millis(100)).map(|_| Message::Poll),
            event::listen().map(|e| Message::IcedEvent(Box::new(e))),
        ])
    }

    fn header_start(&self) -> Vec<Element<'_, Self::Message>> {
        // Single "RustyIDE" + the whole menubar on the left, in
        // this order: RustyIDE, New Project, Open Folder, Save,
        // Build, Run (F5), Stop. libcosmic lays the start region
        // out after reserving the end region's window controls, with
        // what is left of the width — at ~800px the row is ~490px
        // wide against ~690px available, so it fits; below ~620px
        // it would crowd the window controls, and header_start has
        // no shrink/scroll to offer there.
        let mut items: Vec<Element<'_, Self::Message>> =
            vec![widget::text::heading("RustyIDE").into()];
        for (label, message) in Self::header_menu_items(self.running.is_some()) {
            items.push(widget::button::text(label).on_press(message).into());
        }
        items
    }

    fn header_end(&self) -> Vec<Element<'_, Self::Message>> {
        // Empty on purpose: the menubar lives in header_start().
        // libcosmic still appends the window minimise / maximise /
        // close controls at the far right.
        Vec::new()
    }

    /// New Project dialog, as a real modal overlay centred over the
    /// window (libcosmic `Application::dialog`, rendered as a modal
    /// popover by the app shell). It used to be an in-flow card at
    /// the top of `view()`: it stole ~250px of vertical space, its
    /// full-width container showed as a big empty rectangle, and the
    /// middle row + fixed bottom panel then overlapped after
    /// maximise -> un-maximise (2026-12-08). As an overlay it takes
    /// no space out of the layout at all, and closing it returns
    /// the IDE to its full layout at the current window size.
    fn dialog(&self) -> Option<Element<'_, Self::Message>> {
        if !self.show_new_dialog {
            return None;
        }
        let kind_row: Element<'_, Message> = widget::row(
            ProjectKind::all()
                .iter()
                .map(|k| {
                    widget::button::standard(k.label())
                        .on_press(Message::NewProjectKindSelected(*k))
                        .into()
                })
                .collect::<Vec<Element<'_, Message>>>(),
        )
        .spacing(8)
        .into();
        let name_row: Element<'_, Message> = widget::row(vec![
            widget::text("Name:").into(),
            widget::text_input("hello-world", self.np_name.as_str())
                .on_input(Message::NewProjectNameChanged)
                .width(Length::Fill)
                .into(),
        ])
        .spacing(8)
        .into();
        let location_row: Element<'_, Message> = widget::row(vec![
            widget::text("Location:").into(),
            widget::text_input("~/workspace/rustide/examples", self.np_location.as_str())
                .on_input(Message::NewProjectLocationChanged)
                .width(Length::Fill)
                .into(),
        ])
        .spacing(8)
        .into();
        Some(
            widget::dialog::dialog()
                .title("New Project")
                .control(widget::text(format!("Template: {}", self.np_kind.label())))
                .control(kind_row)
                .control(name_row)
                .control(location_row)
                .primary_action(
                    widget::button::standard("Create").on_press(Message::NewProjectCreate),
                )
                .secondary_action(
                    widget::button::text("Cancel").on_press(Message::NewProjectCancel),
                )
                .max_width(520.0)
                .into(),
        )
    }

    fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
        match message {
            Message::Poll => {
                // Debounced flex codegen: write the form to disk
                // once the user has been quiet for 150 ms.
                if self
                    .flex_codegen_due
                    .is_some_and(|due| due <= Instant::now())
                {
                    self.flex_flush_codegen();
                }
                // Drain rust-analyzer diagnostics / exit events
                // (Milestone 4).
                self.drain_lsp_events();
                if self.drain_run() {
                    return cosmic::iced::widget::scrollable::snap_to(
                        WidgetId::new(CONSOLE_SCROLL_ID),
                        cosmic::iced::widget::scrollable::RelativeOffset::END.into(),
                    );
                }
                Task::none()
            }
            Message::IcedEvent(ev) => {
                if let cosmic::iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    modifiers,
                    ..
                }) = *ev
                {
                    match key {
                        keyboard::Key::Named(keyboard::key::Named::F5) => {
                            self.spawn_cargo(&["run"], "cargo run");
                        }
                        keyboard::Key::Named(keyboard::key::Named::Delete)
                            if self.centre_tab == CentreTab::Design =>
                        {
                            if let Some(id) = self.selected_control.take() {
                                if let Some(form) = &mut self.form {
                                    form.remove_control(&id);
                                    self.form_dirty = true;
                                    self.log(format!("Deleted control {id}."));
                                }
                            }
                        }
                        // Flex undo/redo (Milestone 3). Known limit:
                        // this listener sees the keystroke even when
                        // a text input has focus — the full
                        // focus-aware routing (spec section 15,
                        // `listen_with` + event status) is a later
                        // milestone. The Undo/Redo buttons are the
                        // safe path while typing in the inspector.
                        keyboard::Key::Character(c)
                            if modifiers.command()
                                && self.centre_tab == CentreTab::Design
                                && self.flex_mode == FlexMode::Flex =>
                        {
                            let changed = if c.as_str() == "z" && !modifiers.shift() {
                                self.flex_history.undo(&mut self.flex_schema.root)
                            } else if c.as_str() == "z" || c.as_str() == "y" {
                                self.flex_history.redo(&mut self.flex_schema.root)
                            } else {
                                false
                            };
                            if changed {
                                self.flex_mark_dirty();
                            }
                        }
                        _ => {}
                    }
                }
                Task::none()
            }
            Message::NewProjectDialog => {
                self.show_new_dialog = true;
                if self.np_location.is_empty() {
                    if let Some(p) = &self.project {
                        if let Some(parent) = p.path.parent() {
                            self.np_location = parent.to_string_lossy().into_owned();
                        }
                    }
                }
                Task::none()
            }
            Message::NewProjectCancel => {
                self.show_new_dialog = false;
                Task::none()
            }
            Message::NewProjectNameChanged(v) => {
                self.np_name = v;
                Task::none()
            }
            Message::NewProjectKindSelected(kind) => {
                self.np_kind = kind;
                Task::none()
            }
            Message::NewProjectLocationChanged(v) => {
                self.np_location = v;
                Task::none()
            }
            Message::NewProjectCreate => {
                let location = if self.np_location.trim().is_empty() {
                    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
                    PathBuf::from(home)
                        .join("workspace")
                        .join("rustide")
                        .join("examples")
                } else {
                    PathBuf::from(self.np_location.trim())
                };
                match scaffold_project(&self.np_name, self.np_kind, &location) {
                    Ok(project) => {
                        let path = project.path.clone();
                        self.show_new_dialog = false;
                        self.np_name.clear();
                        self.open_project(path)
                    }
                    Err(e) => {
                        self.log(format!("Cannot create project: {e}"));
                        Task::none()
                    }
                }
            }
            Message::OpenFolderDialog => cosmic::task::future(async move {
                use cosmic::dialog::file_chooser;
                let dialog = file_chooser::open::Dialog::new().title("Open project folder");
                match dialog.open_folder().await {
                    Ok(response) => match response.url().to_file_path() {
                        Ok(path) => {
                            Message::OpenFolderPicked(Some(path.to_string_lossy().into_owned()))
                        }
                        Err(()) => Message::OpenFolderFailed(format!(
                            "{} is not a local folder",
                            response.url()
                        )),
                    },
                    Err(file_chooser::Error::Cancelled) => Message::OpenFolderPicked(None),
                    Err(why) => Message::OpenFolderFailed(format!("{why}")),
                }
            }),
            Message::OpenFolderPicked(picked) => {
                if let Some(path) = picked {
                    self.open_project(PathBuf::from(path))
                } else {
                    Task::none()
                }
            }
            Message::OpenFolderFailed(why) => {
                self.log(format!(
                    "Open Folder failed: {why} — type a path below instead."
                ));
                Task::none()
            }
            Message::OpenPathChanged(v) => {
                self.open_path = v;
                Task::none()
            }
            Message::OpenPathSubmit => {
                let path = PathBuf::from(self.open_path.trim());
                if path.join("Cargo.toml").exists() {
                    self.open_project(path)
                } else {
                    self.log(format!(
                        "{} has no Cargo.toml — not a Rust project.",
                        path.display()
                    ));
                    Task::none()
                }
            }
            Message::Save => {
                self.save_form();
                self.save_code();
                if !self.form_dirty && !self.editor_dirty {
                    self.log("Saved.");
                }
                Task::none()
            }
            Message::Build => {
                self.spawn_cargo(&["check"], "cargo check");
                Task::none()
            }
            Message::Run => {
                self.spawn_cargo(&["run"], "cargo run");
                Task::none()
            }
            Message::Stop => {
                self.stop_run();
                Task::none()
            }
            Message::TreeFileClicked(path) => {
                let is_form = path.extension().map(|e| e == "json").unwrap_or(false)
                    && path
                        .file_name()
                        .map(|n| n.to_string_lossy().ends_with(".form.json"))
                        .unwrap_or(false);
                if is_form {
                    self.load_form(&path);
                } else {
                    self.load_code_file(&path);
                }
                Task::none()
            }
            Message::CentreTabSelected(tab) => {
                self.centre_tab = tab;
                Task::none()
            }
            Message::BottomTabSelected(tab) => {
                self.bottom_tab = tab;
                Task::none()
            }
            Message::ToolboxSelected(kind) => {
                self.toolbox_pending = Some(kind);
                self.log(format!(
                    "Placing {} — click the form canvas to place it.",
                    kind.label()
                ));
                Task::none()
            }
            Message::CanvasPlace(kind, fx, fy) => {
                if let Some(form) = &mut self.form {
                    let control = form.add_control(kind, fx as i32, fy as i32);
                    let id = control.id.clone();
                    let name = control.name.clone();
                    self.selected_control = Some(id);
                    self.form_dirty = true;
                    self.toolbox_pending = None;
                    self.log(format!("Placed {name} ({}) on the form.", kind.label()));
                } else {
                    self.log("No form open — open a .form.json from the Project Browser first.");
                }
                Task::none()
            }
            Message::CanvasSelect(id) => {
                self.selected_control = id;
                Task::none()
            }
            Message::CanvasDragTo(fx, fy) => {
                if let Some(id) = self.selected_control.clone() {
                    if let Some(form) = &mut self.form {
                        form.move_control(&id, fx as i32, fy as i32);
                    }
                }
                Task::none()
            }
            Message::CanvasDragEnd => {
                self.form_dirty = true;
                Task::none()
            }
            Message::CanvasDoubleClick(id) => {
                self.open_event_stub(&id);
                Task::none()
            }
            Message::LayoutSketch => {
                if let Some(form) = &self.form {
                    self.log(codegen::form_to_rust_code(form));
                    self.bottom_tab = BottomTab::Console;
                } else {
                    self.log("No form open — nothing to sketch.");
                }
                Task::none()
            }
            Message::DeleteSelected => {
                if let Some(id) = self.selected_control.take() {
                    if let Some(form) = &mut self.form {
                        form.remove_control(&id);
                        self.form_dirty = true;
                        self.log(format!("Deleted control {id}."));
                    }
                }
                Task::none()
            }
            Message::FlexModeSelected(mode) => {
                self.flex_mode = mode;
                Task::none()
            }
            Message::FlexSchemaSelected(choice) => {
                // Flush any pending edits for the outgoing schema
                // first, then switch: the history belongs to one
                // tree, so it resets with the schema.
                self.flex_flush_codegen();
                self.flex_history = CommandHistory::new();
                self.flex_schema_choice = choice;
                self.flex_schema = match choice {
                    FlexSchemaChoice::Empty => FormSchema::default_empty(),
                    FlexSchemaChoice::LoginDemo => login_demo_schema(),
                };
                self.flex_selected = Some("root_column".to_string());
                Task::none()
            }
            Message::FlexSelect(id) => {
                // Double-click detection (Milestone 4, spec section
                // 8): the spec says timestamp check in state —
                // there is no iced double-click API to guess at.
                // Same widget clicked again within 400 ms is a
                // double-click: inject its event handler and jump
                // to the code editor. A single click just selects.
                let now = Instant::now();
                let double = self.flex_last_click.as_ref().is_some_and(|(t, last_id)| {
                    *last_id == id && t.elapsed() < Duration::from_millis(400)
                });
                self.flex_selected = Some(id.clone());
                if double {
                    self.flex_last_click = None;
                    self.flex_double_click(&id);
                } else {
                    self.flex_last_click = Some((now, id));
                }
                Task::none()
            }
            Message::FlexLabelChanged(v) => {
                if let Some(id) = self.flex_selected.clone() {
                    self.flex_edit_property(&id, PropertyValue::Label(v));
                }
                Task::none()
            }
            Message::FlexPaddingChanged(v) => {
                if let Ok(padding) = v.trim().parse::<u16>() {
                    if let Some(id) = self.flex_selected.clone() {
                        self.flex_edit_property(&id, PropertyValue::Padding(padding));
                    }
                }
                Task::none()
            }
            Message::FlexUndo => {
                if self.flex_history.undo(&mut self.flex_schema.root) {
                    self.flex_mark_dirty();
                }
                Task::none()
            }
            Message::FlexRedo => {
                if self.flex_history.redo(&mut self.flex_schema.root) {
                    self.flex_mark_dirty();
                }
                Task::none()
            }
            Message::PropNameChanged(v) => {
                if let Some(id) = self.selected_control.clone() {
                    if let Some(form) = &mut self.form {
                        match form.rename_control(&id, &v) {
                            Ok(()) => self.form_dirty = true,
                            Err(e) => self.log(format!("Rename failed: {e}")),
                        }
                    }
                }
                Task::none()
            }
            Message::PropTextChanged(v) => {
                if let Some(c) = self.selected_control_mut() {
                    c.text = v;
                    self.form_dirty = true;
                }
                Task::none()
            }
            Message::PropXChanged(v) => {
                if let Ok(x) = v.trim().parse::<i32>() {
                    if let Some(c) = self.selected_control_mut() {
                        c.x = x;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropYChanged(v) => {
                if let Ok(y) = v.trim().parse::<i32>() {
                    if let Some(c) = self.selected_control_mut() {
                        c.y = y;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropWChanged(v) => {
                if let Ok(w) = v.trim().parse::<u32>() {
                    if let Some(c) = self.selected_control_mut() {
                        c.w = w.max(1);
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropHChanged(v) => {
                if let Ok(h) = v.trim().parse::<u32>() {
                    if let Some(c) = self.selected_control_mut() {
                        c.h = h.max(1);
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropBgChanged(v) => {
                let v = v.trim().to_string();
                if v.len() == 7
                    && v.starts_with('#')
                    && v[1..].chars().all(|c| c.is_ascii_hexdigit())
                {
                    if let Some(c) = self.selected_control_mut() {
                        c.bg = v;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropVisibleToggled(v) => {
                if let Some(c) = self.selected_control_mut() {
                    c.visible = v;
                    self.form_dirty = true;
                }
                Task::none()
            }
            Message::PropEnabledToggled(v) => {
                if let Some(c) = self.selected_control_mut() {
                    c.enabled = v;
                    self.form_dirty = true;
                }
                Task::none()
            }
            Message::EditorAction(action) => {
                self.editor.perform(action);
                self.editor_dirty = true;
                Task::none()
            }
            Message::AddBreakpoint => {
                if let Some(path) = &self.editor_path {
                    let file = self
                        .relative_display(path)
                        .unwrap_or_else(|| path.display().to_string());
                    let line = self.editor.cursor().position.line + 1;
                    let now_set = self.breakpoints.toggle(&file, line);
                    if let Some(project) = &self.project {
                        let _ = self.breakpoints.save(&project.path);
                    }
                    self.log(format!(
                        "Breakpoint {} at {file}:{line}",
                        if now_set { "set" } else { "removed" }
                    ));
                } else {
                    self.log("Open a code file first, then add a breakpoint at the cursor line.");
                }
                Task::none()
            }
            Message::RemoveBreakpoint(idx) => {
                let items: Vec<_> = self.breakpoints.items.iter().cloned().collect();
                if let Some(bp) = items.get(idx) {
                    self.breakpoints.remove(&bp.file, bp.line);
                    if let Some(project) = &self.project {
                        let _ = self.breakpoints.save(&project.path);
                    }
                    self.log(format!("Removed breakpoint {}:{}", bp.file, bp.line));
                }
                Task::none()
            }
            Message::ClearConsole => {
                self.console_lines.clear();
                Task::none()
            }
            Message::ConsoleErrorsOnlyToggled(v) => {
                self.console_errors_only = v;
                Task::none()
            }
            Message::JumpToLocation { file, line, col } => {
                // Relative locations (rustc prints them relative
                // to the project root) resolve against the open
                // project; absolute paths are used as-is.
                let path = if file.is_absolute() {
                    file
                } else {
                    match &self.project {
                        Some(p) => p.path.join(&file),
                        None => file,
                    }
                };
                if !path.exists() {
                    self.log(format!("Cannot jump: {} does not exist", path.display()));
                } else {
                    self.load_code_file(&path);
                    // load_code_file switches to the Code tab;
                    // move the cursor onto the location (the
                    // stored line/col are 1-based, the editor
                    // cursor is 0-based).
                    self.editor.move_to(cosmic::widget::text_editor::Cursor {
                        position: cosmic::widget::text_editor::Position {
                            line: line.saturating_sub(1),
                            column: col.saturating_sub(1),
                        },
                        selection: None,
                    });
                }
                Task::none()
            }
            Message::LspStarted(opened) => {
                self.lsp_status = LspStatus::Running;
                self.lsp_opened.extend(opened);
                self.log("rust-analyzer connected — diagnostics and completions live.");
                Task::none()
            }
            Message::LspFailed(e) => {
                self.lsp_status = LspStatus::Failed(e.clone());
                self.log(format!("rust-analyzer failed to start: {e}"));
                Task::none()
            }
        }
    }

    fn view(&self) -> Element<'_, Self::Message> {
        // The New Project dialog lives in Application::dialog() as a
        // modal overlay — never in-flow here (see dialog() above).
        let mut main_column: Vec<Element<'_, Message>> = Vec::new();

        // --- Left: Project Browser ---
        let mut tree_items: Vec<Element<'_, Message>> = vec![widget::text::heading(
            self.project
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "No project".to_string()),
        )
        .into()];
        if self.project.is_none() {
            tree_items.push(widget::text("Open a folder or create a project.").into());
        }
        for path in &self.tree {
            let label = self
                .relative_display(path)
                .unwrap_or_else(|| path.display().to_string());
            let path = path.clone();
            tree_items.push(
                widget::button::text(label)
                    .on_press(Message::TreeFileClicked(path))
                    .width(Length::Fill)
                    .into(),
            );
        }
        tree_items.push(
            widget::row(vec![
                widget::text_input("/path/to/project", self.open_path.as_str())
                    .on_input(Message::OpenPathChanged)
                    .on_submit(|_| Message::OpenPathSubmit)
                    .width(Length::Fill)
                    .into(),
                widget::button::text("Open")
                    .on_press(Message::OpenPathSubmit)
                    .into(),
            ])
            .spacing(6)
            .into(),
        );
        // Left panel: fixed 230px, scrolling vertically when
        // short. Fixed sides + Fill centre (see
        // `middle_row_widths`): the three parts always sum to the
        // row width, so the row can never overflow the window after
        // maximise -> un-maximise.
        let left = widget::container(
            widget::scrollable(
                widget::column(tree_items)
                    .spacing(4)
                    .padding(8)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(SIDE_LEFT_WIDTH))
        .height(Length::Fill);

        // --- Centre: Design | Code tabs ---
        let centre = match self.centre_tab {
            CentreTab::Design => self.design_view(),
            CentreTab::Code => self.code_view(),
        };
        let tab_row = widget::row(vec![
            widget::button::text("Design")
                .on_press(Message::CentreTabSelected(CentreTab::Design))
                .into(),
            widget::button::text("Code")
                .on_press(Message::CentreTabSelected(CentreTab::Code))
                .into(),
            widget::text(if self.centre_tab == CentreTab::Design {
                self.form
                    .as_ref()
                    .map(|f| format!("Form {} ({}x{})", f.name, f.width, f.height))
                    .unwrap_or_else(|| "No form open".to_string())
            } else {
                // A long editor path used to wrap the tab row onto
                // two lines (see normal.png): truncate it in the
                // middle so the row stays on one line.
                self.editor_path
                    .as_ref()
                    .map(|p| truncate_middle(&p.display().to_string(), 48))
                    .unwrap_or_else(|| "No file open".to_string())
            })
            .into(),
            widget::text(if self.form_dirty || self.editor_dirty {
                "● unsaved changes"
            } else {
                ""
            })
            .into(),
        ])
        .spacing(8);
        let centre_col = widget::column(vec![tab_row.into(), centre])
            .spacing(8)
            .padding(8)
            .width(Length::Fill)
            .height(Length::Fill);

        // --- Right: Toolbox + Properties ---
        let right = self.right_view();

        // Middle row and bottom panel split the height 3:1 by
        // portion, so a short window shrinks the bottom panel
        // instead of the middle row overlapping it.
        let middle = widget::row(vec![left.into(), centre_col.into(), right])
            .spacing(8)
            .height(Length::FillPortion(3));

        // --- Bottom: Console | Tasks | Breakpoints ---
        let bottom = self.bottom_view();

        main_column.push(middle.into());
        main_column.push(bottom);
        main_column.push(widget::text(self.note.clone()).into());

        widget::column(main_column)
            .spacing(8)
            .padding(8)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

impl App {
    fn design_view(&self) -> Element<'_, Message> {
        // Designer mode toggle: v4 absolute Canvas vs v5 flex
        // tree preview. The active mode is marked with ✓, the
        // same pattern as the Toolbox "✓ placing" marker.
        let mut mode_items: Vec<Element<'_, Message>> = vec![
            widget::button::standard(if self.flex_mode == FlexMode::Absolute {
                "Absolute ✓"
            } else {
                "Absolute"
            })
            .on_press(Message::FlexModeSelected(FlexMode::Absolute))
            .into(),
            widget::button::standard(if self.flex_mode == FlexMode::Flex {
                "Flex ✓"
            } else {
                "Flex"
            })
            .on_press(Message::FlexModeSelected(FlexMode::Flex))
            .into(),
            widget::text(if self.flex_mode == FlexMode::Flex {
                "Flex preview — real libcosmic widgets from the .form.ron tree schema (v5 M2)"
            } else {
                "Absolute canvas — X/Y controls (v4)"
            })
            .into(),
        ];
        if self.flex_mode == FlexMode::Flex {
            // Flex undo/redo (Milestone 3): disabled when the
            // history has nothing to undo/redo, via on_press_maybe
            // — never a button that looks real but does nothing.
            mode_items.push(
                widget::button::standard("Undo")
                    .on_press_maybe(if self.flex_history.can_undo() {
                        Some(Message::FlexUndo)
                    } else {
                        None
                    })
                    .into(),
            );
            mode_items.push(
                widget::button::standard("Redo")
                    .on_press_maybe(if self.flex_history.can_redo() {
                        Some(Message::FlexRedo)
                    } else {
                        None
                    })
                    .into(),
            );
        }
        let mode_row = widget::row(mode_items).spacing(8);
        if self.flex_mode == FlexMode::Flex {
            // The Flex canvas is a standalone view in flex.rs
            // (GIMP-style panel-shell ready): App only passes it
            // the state it renders.
            return flex_design_view(
                mode_row.into(),
                self.flex_schema_choice,
                &self.flex_schema,
                self.flex_selected.as_deref(),
                &self.flex_text_values,
                &self.flex_toggle_values,
            );
        }
        let canvas: Element<'_, Message> = match &self.form {
            Some(form) => widget::Canvas::new(FormCanvasData {
                form: form.clone(),
                selected: self.selected_control.clone(),
                pending: self.toolbox_pending,
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
            None => widget::text("No form open — open a .form.json from the Project Browser, or create a Graphical project.").into(),
        };
        let mut items: Vec<Element<'_, Message>> = vec![mode_row.into(), canvas];
        if self.form.is_some() {
            // Buttons on one row, the "Placing …" hint on its own
            // line below: the hint used to sit in the same row and
            // could push the row wider than the centre column after
            // a resize, overlapping the right panel.
            items.push(
                widget::row(vec![
                    widget::button::standard("Delete selected")
                        .on_press(Message::DeleteSelected)
                        .into(),
                    widget::button::standard("Layout sketch → console")
                        .on_press(Message::LayoutSketch)
                        .into(),
                ])
                .spacing(8)
                .into(),
            );
            if let Some(kind) = self.toolbox_pending {
                items.push(
                    widget::text(format!("Placing {} — click the canvas.", kind.label())).into(),
                );
            }
        }
        widget::column(items).spacing(8).height(Length::Fill).into()
    }

    fn code_view(&self) -> Element<'_, Message> {
        let cursor_line = self.editor.cursor().position.line + 1;
        let status = format!(
            "{} lines · cursor line {} · {}",
            self.editor.line_count(),
            cursor_line,
            if self.editor_dirty {
                "modified"
            } else {
                "saved"
            }
        );
        widget::column(vec![
            widget::TextEditor::new(&self.editor)
                .on_action(Message::EditorAction)
                .font(cosmic::iced::Font::MONOSPACE)
                .padding(8)
                .height(Length::Fill)
                .into(),
            widget::row(vec![
                widget::text(status).into(),
                widget::button::standard("Add breakpoint at cursor line")
                    .on_press(Message::AddBreakpoint)
                    .into(),
            ])
            .spacing(8)
            .into(),
        ])
        .spacing(8)
        .height(Length::Fill)
        .into()
    }

    /// The header bar's centre title. Empty on purpose: the single
    /// "RustyIDE" lives in `header_start()`. (2026-12-08: the
    /// header used to show RustyIDE twice — this title in the
    /// centre and the heading on the left.)
    const HEADER_TITLE: &str = "";

    /// Menu buttons in the header bar, in order, as (label,
    /// message). Pure function of whether a process is running, so
    /// the order is unit-testable without an `App` instance. The
    /// "RustyIDE" heading is NOT in this list — it is the first
    /// element of `header_start()` — so the header shows RustyIDE
    /// exactly once.
    fn header_menu_items(running: bool) -> [(&'static str, Message); 6] {
        [
            ("New Project", Message::NewProjectDialog),
            ("Open Folder", Message::OpenFolderDialog),
            ("Save", Message::Save),
            ("Build", Message::Build),
            (if running { "Running…" } else { "Run (F5)" }, Message::Run),
            ("Stop", Message::Stop),
        ]
    }

    /// One Properties field: label above a full-width input.
    /// Label-above (not label-beside) so a narrow panel never
    /// forces the row wider than the panel: the input always gets
    /// exactly the panel width, and the label can never push it
    /// sideways. Changed-from-default labels render bold.
    fn prop_field<'a>(
        &'a self,
        label: &'a str,
        changed: bool,
        placeholder: &'a str,
        value: String,
        on_input: fn(String) -> Message,
    ) -> Element<'a, Message> {
        widget::column(vec![
            widget::text(label).font(self.bold_if(changed)).into(),
            widget::text_input(placeholder, value)
                .on_input(on_input)
                .width(Length::Fill)
                .into(),
        ])
        .spacing(2)
        .into()
    }

    fn right_view(&self) -> Element<'_, Message> {
        // Flex mode has its own inspector (v5 Milestone 2): the v4
        // Toolbox arms absolute-canvas placement, which does not
        // apply to the tree preview, so it is not shown here.
        // The inspector is a standalone view in flex.rs
        // (GIMP-style panel-shell ready): App only passes it the
        // schema + selection and wraps it in the 260px panel.
        if self.centre_tab == CentreTab::Design && self.flex_mode == FlexMode::Flex {
            return widget::container(flex_inspector_view(
                &self.flex_schema,
                self.flex_selected.as_deref(),
            ))
            .width(Length::Fixed(SIDE_RIGHT_WIDTH))
            .height(Length::Fill)
            .into();
        }
        let mut items: Vec<Element<'_, Message>> = vec![widget::text::heading("Toolbox").into()];
        // Toolbox items are real buttons, not bare blue links: the
        // one being placed is marked selected (accent state).
        for kind in [
            ControlKind::Button,
            ControlKind::Label,
            ControlKind::TextBox,
            ControlKind::CheckBox,
            ControlKind::Slider,
            ControlKind::Panel,
        ] {
            let label = if self.toolbox_pending == Some(kind) {
                format!("{} ✓ placing", kind.label())
            } else {
                kind.label().to_string()
            };
            items.push(
                widget::button::standard(label)
                    .on_press(Message::ToolboxSelected(kind))
                    .width(Length::Fill)
                    .into(),
            );
        }
        // Visual separation between the two sections: a real
        // divider rule, not just spacing — Toolbox and Properties
        // used to read as one continuous list.
        items.push(widget::divider::horizontal::default().into());
        items.push(widget::text::heading("Properties").into());
        match self.selected_control() {
            Some(control) => {
                let defaults = Control::new("default", control.kind, "x", 0, 0);
                let changed_text = control.text != defaults.text;
                let changed_bg = control.bg != defaults.bg;
                let changed_size = control.w != defaults.w || control.h != defaults.h;
                let c = control.clone();
                items.push(self.prop_field(
                    "Name",
                    true,
                    "Button1",
                    c.name.clone(),
                    Message::PropNameChanged,
                ));
                items.push(self.prop_field(
                    "Text",
                    changed_text,
                    "",
                    c.text.clone(),
                    Message::PropTextChanged,
                ));
                for (label, value, msg) in [
                    (
                        "X",
                        c.x.to_string(),
                        Message::PropXChanged as fn(String) -> Message,
                    ),
                    (
                        "Y",
                        c.y.to_string(),
                        Message::PropYChanged as fn(String) -> Message,
                    ),
                    (
                        "W",
                        c.w.to_string(),
                        Message::PropWChanged as fn(String) -> Message,
                    ),
                    (
                        "H",
                        c.h.to_string(),
                        Message::PropHChanged as fn(String) -> Message,
                    ),
                ] {
                    let changed = match label {
                        "X" | "Y" => false, // position is always user-set
                        _ => changed_size,
                    };
                    items.push(self.prop_field(label, changed, "0", value, msg));
                }
                items.push(self.prop_field(
                    "Bg #",
                    changed_bg,
                    "#3E88FF",
                    c.bg.clone(),
                    Message::PropBgChanged,
                ));
                items.push(
                    widget::row(vec![
                        widget::text("Visible").into(),
                        widget::checkbox(c.visible)
                            .on_toggle(Message::PropVisibleToggled)
                            .into(),
                        widget::text("Enabled").into(),
                        widget::checkbox(c.enabled)
                            .on_toggle(Message::PropEnabledToggled)
                            .into(),
                    ])
                    .spacing(6)
                    .into(),
                );
                // Two short lines, not one long line: the old
                // single line ("Label · Label1 · double-click …")
                // was ~600px of unwrapped text in a 260px panel,
                // so its tail was cut off.
                items.push(widget::text(format!("{} · {}", c.kind.label(), c.id)).into());
                items.push(widget::text("Double-click a control").into());
                items.push(widget::text("to add its event stub.").into());
            }
            None => {
                items.push(widget::text("No control selected — click one on the canvas.").into());
                if let Some(form) = &self.form {
                    items.push(
                        widget::text(format!(
                            "Form {} — {}",
                            form.name,
                            plural(form.controls.len(), "control", "controls")
                        ))
                        .into(),
                    );
                }
            }
        }
        // Right panel: fixed 260px (see `middle_row_widths`),
        // scrolling vertically only. The scrollable and its column
        // are Fill width so every field is exactly panel width —
        // nothing in here can force the panel wider than 260px.
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(8)
                    .padding(8)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(SIDE_RIGHT_WIDTH))
        .height(Length::Fill)
        .into()
    }

    fn bottom_view(&self) -> Element<'_, Message> {
        let tabs = widget::row(vec![
            widget::button::text("Console")
                .on_press(Message::BottomTabSelected(BottomTab::Console))
                .into(),
            widget::button::text(format!("Tasks ({})", self.tasks.len()))
                .on_press(Message::BottomTabSelected(BottomTab::Tasks))
                .into(),
            widget::button::text(format!("Breakpoints ({})", self.breakpoints.len()))
                .on_press(Message::BottomTabSelected(BottomTab::Breakpoints))
                .into(),
            widget::button::text(format!("Diagnostics ({})", self.lsp_diagnostics.len()))
                .on_press(Message::BottomTabSelected(BottomTab::Diagnostics))
                .into(),
            widget::button::text("Clear console")
                .on_press(Message::ClearConsole)
                .into(),
            // Milestone 4: console filter — show only stderr /
            // panic rows, hide plain stdout/system chatter.
            widget::button::text(if self.console_errors_only {
                "Errors only ✓"
            } else {
                "Errors only"
            })
            .on_press(Message::ConsoleErrorsOnlyToggled(!self.console_errors_only))
            .into(),
        ])
        .spacing(8);
        let content: Element<'_, Message> = match self.bottom_tab {
            BottomTab::Console => {
                // Milestone 4: structured lines. Rows with a
                // parsed file:line:col get a jump button that
                // opens that file at that line in the Code tab.
                let visible: Vec<&ConsoleLine> = if self.console_errors_only {
                    self.console_lines
                        .iter()
                        .filter(|l| matches!(l.level, LogLevel::Stderr | LogLevel::Panic))
                        .collect()
                } else {
                    self.console_lines.iter().collect()
                };
                if visible.is_empty() {
                    widget::text("(console output from Build / Run appears here)").into()
                } else {
                    let mut items: Vec<Element<'_, Message>> = Vec::new();
                    for line in visible {
                        let row: Element<'_, Message> = match &line.location {
                            Some((file, l, c)) => {
                                let (file, l, c) = (file.clone(), *l, *c);
                                widget::row(vec![
                                    widget::text(line.text.clone())
                                        .font(cosmic::iced::Font::MONOSPACE)
                                        .width(Length::Fill)
                                        .into(),
                                    widget::button::text(format!("{}:{}:{}", file.display(), l, c))
                                        .on_press(Message::JumpToLocation {
                                            file: file.clone(),
                                            line: l,
                                            col: c,
                                        })
                                        .into(),
                                ])
                                .spacing(8)
                                .into()
                            }
                            None => widget::text(line.text.clone())
                                .font(cosmic::iced::Font::MONOSPACE)
                                .width(Length::Fill)
                                .into(),
                        };
                        items.push(row);
                    }
                    widget::scrollable(widget::column(items).spacing(2))
                        .id(WidgetId::new(CONSOLE_SCROLL_ID))
                        .height(Length::Fill)
                        .width(Length::Fill)
                        .into()
                }
            }
            BottomTab::Tasks => {
                if self.tasks.is_empty() {
                    widget::text("No TODO / FIXME / NOTE comments in the open file.").into()
                } else {
                    let mut items: Vec<Element<'_, Message>> = Vec::new();
                    for (file, task) in &self.tasks {
                        items.push(
                            widget::text(format!(
                                "{}:{} [{}] {}",
                                file, task.line, task.kind, task.text
                            ))
                            .into(),
                        );
                    }
                    widget::scrollable(widget::column(items).spacing(2))
                        .height(Length::Fill)
                        .width(Length::Fill)
                        .into()
                }
            }
            BottomTab::Breakpoints => {
                let mut items: Vec<Element<'_, Message>> = vec![widget::text(
                    "Breakpoints are listed here (v1: list only — stepping is not built yet).",
                )
                .into()];
                let sorted: Vec<_> = self.breakpoints.items.iter().cloned().collect();
                for (idx, bp) in sorted.iter().enumerate() {
                    items.push(
                        widget::row(vec![
                            widget::text(format!("{}:{}", bp.file, bp.line)).into(),
                            widget::button::text("Remove")
                                .on_press(Message::RemoveBreakpoint(idx))
                                .into(),
                        ])
                        .spacing(8)
                        .into(),
                    );
                }
                if sorted.is_empty() {
                    items.push(
                        widget::text(
                            "No breakpoints — use “Add breakpoint at cursor line” in the Code tab.",
                        )
                        .into(),
                    );
                }
                widget::scrollable(widget::column(items).spacing(4))
                    .height(Length::Fill)
                    .width(Length::Fill)
                    .into()
            }
            BottomTab::Diagnostics => {
                // Milestone 4: rust-analyzer publishDiagnostics.
                // Each row jumps to its file:line:col in the
                // Code tab. When rust-analyzer is not installed
                // the status line says so instead of showing an
                // empty list with no explanation.
                let status = match &self.lsp_status {
                    LspStatus::NotStarted => {
                        "rust-analyzer: not started (open a project first)."
                    }
                    LspStatus::Starting => "rust-analyzer: starting…",
                    LspStatus::Running => "rust-analyzer: connected.",
                    LspStatus::NotFound => {
                        "rust-analyzer: not found — install it (e.g. `rustup component add rust-analyzer`) for autocomplete and diagnostics."
                    }
                    LspStatus::Failed(_) => {
                        "rust-analyzer: failed to start — see the console."
                    }
                };
                let mut items: Vec<Element<'_, Message>> = vec![widget::text(status).into()];
                if self.lsp_diagnostics.is_empty() {
                    if matches!(self.lsp_status, LspStatus::Running) {
                        items.push(
                            widget::text("No diagnostics — the open files are clean.").into(),
                        );
                    }
                } else {
                    for diag in &self.lsp_diagnostics {
                        let severity = match diag.severity {
                            1 => "error",
                            2 => "warning",
                            3 => "info",
                            _ => "hint",
                        };
                        let (file, line, col) = (diag.file.clone(), diag.line, diag.col);
                        items.push(
                            widget::row(vec![
                                widget::text(format!(
                                    "{}:{}:{} [{}] {}",
                                    file.display(),
                                    line,
                                    col,
                                    severity,
                                    diag.message
                                ))
                                .width(Length::Fill)
                                .into(),
                                widget::button::text("Open")
                                    .on_press(Message::JumpToLocation {
                                        file: file.clone(),
                                        line,
                                        col,
                                    })
                                    .into(),
                            ])
                            .spacing(8)
                            .into(),
                        );
                    }
                }
                widget::scrollable(widget::column(items).spacing(4))
                    .height(Length::Fill)
                    .width(Length::Fill)
                    .into()
            }
        };
        // Bottom panel: a 1/4 share of the main column's height
        // (middle row takes 3/4), never a hard fixed height that
        // forces overlap when the window gets short — and FULL
        // width. The root column used to have no width, and
        // `Column` defaults to Shrink: it sized to its longest
        // console line (~750px) instead of the window, so its
        // scrollbar sat mid-window after maximise -> un-maximise
        // (2026-12-08 v4 screenshot).
        widget::column(vec![tabs.into(), content])
            .spacing(8)
            .padding(8)
            .width(Length::Fill)
            .height(Length::FillPortion(1))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustide_core::form::ControlKind;

    #[test]
    fn struct_to_snake_for_flex_file_names() {
        assert_eq!(struct_to_snake("MainForm"), "main_form");
        assert_eq!(struct_to_snake("LoginForm"), "login_form");
        assert_eq!(struct_to_snake("SettingsDialog"), "settings_dialog");
        assert_eq!(struct_to_snake("A"), "a");
    }

    #[test]
    fn pascal_case_for_auto_assigned_event_variants() {
        assert_eq!(pascal_case("btn_sign_in"), "BtnSignIn");
        assert_eq!(pascal_case("username_input"), "UsernameInput");
        assert_eq!(pascal_case("remember-me"), "RememberMe");
        assert_eq!(pascal_case("btn"), "Btn");
        assert_eq!(pascal_case(""), "");
        assert_eq!(pascal_case("_leading"), "Leading");
    }

    #[test]
    fn hex_color_parses_palette() {
        let c = hex_color("#3E88FF");
        assert_eq!(
            (c.r, c.g, c.b),
            (0x3E as f32 / 255.0, 0x88 as f32 / 255.0, 1.0)
        );
        let grey = hex_color("#2E2E2E");
        assert!((grey.r - 0x2E as f32 / 255.0).abs() < 0.001);
        // Bad input falls back to white, never panics.
        let bad = hex_color("not-a-colour");
        assert_eq!((bad.r, bad.g, bad.b), (1.0, 1.0, 1.0));
    }

    #[test]
    fn header_shows_rustyide_exactly_once_on_the_left() {
        // The centre title must be empty (libcosmic renders no
        // centre element at all then), and the menu must not
        // contain the name either — the single "RustyIDE" is the
        // heading in header_start().
        assert!(App::HEADER_TITLE.is_empty());
        let labels: Vec<&str> = App::header_menu_items(false)
            .iter()
            .map(|(label, _)| *label)
            .collect();
        assert_eq!(
            labels,
            [
                "New Project",
                "Open Folder",
                "Save",
                "Build",
                "Run (F5)",
                "Stop"
            ]
        );
        assert!(!labels.contains(&"RustyIDE"));
        let mut all = vec!["RustyIDE"];
        all.extend(labels);
        assert_eq!(all.iter().filter(|label| **label == "RustyIDE").count(), 1);
        // While running, only the Run label changes; the order and
        // the messages do not.
        let running = App::header_menu_items(true);
        assert_eq!(running[4].0, "Running…");
        assert!(matches!(running[4].1, Message::Run));
        assert!(matches!(running[0].1, Message::NewProjectDialog));
        assert!(matches!(running[5].1, Message::Stop));
    }

    fn sample_form() -> Form {
        let mut form = Form::new("FMain", 640, 480);
        form.add_control(ControlKind::Button, 100, 100);
        form.add_control(ControlKind::Label, 300, 200);
        form
    }

    fn canvas_data() -> FormCanvasData {
        FormCanvasData {
            form: sample_form(),
            selected: None,
            pending: None,
        }
    }

    #[test]
    fn hit_test_finds_topmost_control() {
        let data = canvas_data();
        // Inside Button1 (100..220, 100..136).
        let hit = data.hit_test(150.0, 120.0).unwrap();
        assert_eq!(hit.name, "Button1");
        // Inside Label1 (300..420, 200..224).
        let hit = data.hit_test(350.0, 210.0).unwrap();
        assert_eq!(hit.name, "Label1");
        // Empty space.
        assert!(data.hit_test(10.0, 10.0).is_none());
        assert!(data.hit_test(630.0, 470.0).is_none());
    }

    #[test]
    fn transform_fits_form_in_bounds() {
        let data = canvas_data();
        let bounds = Rectangle::new(Point::new(0.0, 0.0), Size::new(800.0, 600.0));
        let t = data.transform_struct(bounds);
        let (scale, ox, oy) = (t.scale, t.ox, t.oy);
        // 640x480 fits in 800x600 at scale 1.25, centred.
        assert!((scale - 1.25).abs() < 0.001);
        assert!((ox - 0.0).abs() < 0.001);
        assert!((oy - 0.0).abs() < 0.001);
        // Round-trip through to_form.
        let (fx, fy) = data.to_form(bounds, Point::new(100.0, 100.0));
        assert!((fx - 80.0).abs() < 0.01);
        assert!((fy - 80.0).abs() < 0.01);
    }

    #[test]
    fn transform_never_upscales_beyond_1_5() {
        let data = canvas_data();
        let bounds = Rectangle::new(Point::new(0.0, 0.0), Size::new(4000.0, 3000.0));
        let t = data.transform_struct(bounds);
        let scale = t.scale;
        assert!(scale <= 1.5);
    }

    #[test]
    fn transform_stays_inside_at_small_bounds() {
        // Regression for the 2026-12-08 resize bug: after
        // maximise -> un-maximise the form rect must still fit
        // inside the canvas bounds, at every window size.
        let data = canvas_data();
        for (bw, bh) in [
            (1024.0, 700.0),
            (800.0, 600.0),
            (400.0, 300.0),
            (200.0, 150.0),
        ] {
            let bounds = Rectangle::new(Point::new(0.0, 0.0), Size::new(bw, bh));
            let t = data.transform_struct(bounds);
            let (scale, ox, oy) = (t.scale, t.ox, t.oy);
            assert!(scale > 0.0 && scale <= 1.5, "scale at {bw}x{bh}");
            assert!(ox >= 0.0 && oy >= 0.0, "origin at {bw}x{bh}");
            assert!(ox + 640.0 * scale <= bw + 0.01, "right at {bw}x{bh}");
            assert!(oy + 480.0 * scale <= bh + 0.01, "bottom at {bw}x{bh}");
        }
    }

    #[test]
    fn transform_degenerate_bounds_is_zero_not_nan() {
        let data = canvas_data();
        let bounds = Rectangle::new(Point::new(0.0, 0.0), Size::new(0.0, 0.0));
        let t = data.transform_struct(bounds);
        let (scale, ox, oy) = (t.scale, t.ox, t.oy);
        assert_eq!(scale, 0.0);
        assert!(ox.is_finite() && oy.is_finite());
    }

    // --- v3 drag-offset regression (2026-12-08) ---
    //
    // The canvas sits at a non-zero origin in the window
    // (bounds (260, 110), 520x390 — Joel's layout: left panel +
    // padding, header). A press at window (360, 210) and a drag
    // move to window (380, 220) must map to the same form points
    // as the canvas-relative points (100, 100) and (120, 110).
    // The old code fed the window point into to_form(), so the
    // first drag move jumped the control by (320, ~135) form
    // units — bounds/scale — and it then followed at that offset.

    #[test]
    fn drag_move_uses_window_coordinates_not_canvas_coordinates() {
        let data = canvas_data();
        let bounds = Rectangle::new(Point::new(260.0, 110.0), Size::new(520.0, 390.0));
        let via_press = data.to_form(bounds, Point::new(100.0, 100.0));
        let via_drag = data.to_form_from_window(bounds, Point::new(360.0, 210.0));
        assert!((via_press.0 - via_drag.0).abs() < 0.01, "press vs drag x");
        assert!((via_press.1 - via_drag.1).abs() < 0.01, "press vs drag y");
        // And it is NOT the old buggy value (360/0.8125, 210/0.8125).
        assert!((via_drag.0 - 360.0 / 0.8125).abs() > 100.0);
        assert!((via_drag.1 - 210.0 / 0.8125).abs() > 100.0);
    }

    #[test]
    fn drag_has_no_jump_on_the_first_move() {
        let data = canvas_data();
        let bounds = Rectangle::new(Point::new(260.0, 110.0), Size::new(520.0, 390.0));
        // Grab Button1 at form (150, 120): grab offset from its
        // top-left (100, 100) is (50, 20).
        let (fx, fy) = data.to_form_from_window(bounds, Point::new(381.875, 207.5));
        assert!((fx - 150.0).abs() < 0.01 && (fy - 120.0).abs() < 0.01);
        let (grab_dx, grab_dy) = (fx - 100.0, fy - 100.0);
        // First CursorMoved, 16px right / 8px down in window space.
        let (mx, my) = data.to_form_from_window(bounds, Point::new(397.875, 215.5));
        let new_top_left = (mx - grab_dx, my - grab_dy);
        // The control must move by (16, 8)/0.8125 form units, and
        // nothing else — no bounds-origin jump.
        assert!((new_top_left.0 - 100.0 - 16.0 / 0.8125).abs() < 0.01);
        assert!((new_top_left.1 - 100.0 - 8.0 / 0.8125).abs() < 0.01);
    }
}
