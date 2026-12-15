//! RustyIDE main window: a Gambas-style visual Rust IDE, in the
//! layout of Joel's interface mockup (2026-12-10), refined by
//! Erin (2026-12-13): one window at launch, designer docked in
//! its own whole pane.
//!
//! * main window — header bar with RustyIDE + menu buttons and
//!   code file tabs, left icon rail, and one whole pane at a
//!   time: either Explorer tree + Outline beside the code
//!   editor with breadcrumbs, or the designer filling the pane
//!   (its own header row: "Designer" + form tabs + "+" +
//!   Undock; Toolbox left, canvas centre, Properties right).
//!   The Designer header button / Design rail icon switches
//!   panes; bottom Terminal | Tasks | Breakpoints | Problems |
//!   Debug panel and status bar stay below either pane.
//! * designer undocked — its own client-decorated window
//!   (libcosmic multi-window): the form tabs + "+" live in
//!   its title bar row itself, same row as the "Designer"
//!   heading and the window controls (Erin, 2026-12-13).
//!   Popping it back in (Designer button / rail / View menu,
//!   the title bar's pop-in button, or its close control)
//!   returns it to its whole pane; closing it never quits
//!   the IDE and never hides it.
//!
//! The GUI cannot run in the sandbox (no Wayland compositor); it is
//! verified by build / test / clippy / fmt plus the headless core
//! tests. Every visible control is wired to a real action (see the
//! audit in README.md); nothing is a decorative button.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cosmic::app::{ApplicationExt, Core, Task};
use cosmic::iced::widget::canvas::{self, Fill, Frame, Geometry, Path, Program, Stroke, Text};
use cosmic::iced::{
    alignment, event, keyboard, mouse, window, Color, Length, Point, Rectangle, Size,
};
use cosmic::widget::text_editor::{
    Action as EditorAction, Binding as EditorBinding, Content as EditorContent, Edit as EditorEdit,
    KeyPress as EditorKeyPress, Motion as EditorMotion,
};
use cosmic::widget::{self, Id as WidgetId};
use cosmic::{Application, Element};

use rustide_core::ai::{self, ChatMessage, ContextPiece, ToolDef, ToolOutcome, TurnEvent};
use rustide_core::breakpoints::Breakpoints;
use rustide_core::codegen;
use rustide_core::console::{classify_stderr_line, classify_stdout_line, ConsoleLine, LogLevel};
use rustide_core::db::{
    self, Database, DbValue, GridPage, NewColumn, ObjectKind, QueryOutcome, TableInfo,
};
use rustide_core::form::{format_items, format_number, parse_items, Control, ControlKind, Form};
use rustide_core::git::{
    self, BlameLine, Branch, CommitInfo, DiffFile, DiffLineKind, FileStat, GitError, GitSnapshot,
    GitStatus, Remote, StashEntry,
};
use rustide_core::history::{read_property, CommandHistory, EditCommand, PropertyValue};
use rustide_core::i18n::{self, Catalog};
use rustide_core::icon::{self, IconImage, Rgba, ICON_SIZES};
use rustide_core::layout::{
    canvas_to_form, canvas_transform, clamp_group_delta, clamp_rect_to, clip_rect_to_bounds,
    control_rect, form_rect, lasso_rect, layout_op_rects, nudge_rect, plural,
    rect_intersects_lasso, resize_by_key, resize_handle_at, resize_rect, scale_rects_to_bbox,
    selection_bbox, snap_move_to_guides, snap_resize_to_guides, snap_value, truncate_middle,
    window_to_form, Guide, LayoutOp, Rect, ResizeHandle, SIDE_LEFT_WIDTH, SIDE_RIGHT_WIDTH,
};
use rustide_core::mcp::{self, McpClient, McpServerConfig, McpTool};
use rustide_core::outline::{fn_at_line, outline_items, OutlineItem};
use rustide_core::package::{self, PackageOutput};
use rustide_core::profile::{
    self, ProfileEvent, ProfileReport, DEFAULT_SAMPLE_INTERVAL, PROFILE_BUILD_ENV,
};
use rustide_core::project::{
    detect_project_kind, ensure_libcosmic_dependency, git_branch, scaffold_project,
    scaffold_project_with_options, validate_project_name, LicenseChoice, Project, ProjectKind,
    ProjectOptions,
};
use rustide_core::run::{plan_run, OutputLine, RunRegeneration, Running};
use rustide_core::settings::{self, Settings};
use rustide_core::setup::{
    apply_import, detect_toolchain, find_matches, inspect_import, ImportOptions, ImportReport,
    ToolchainReport,
};
use rustide_core::sync_form_to_disk;
use rustide_core::theme::{ThemeId, ThemePalette};
use rustide_core::ui_schema::{FormSchema, WidgetKind};
use rustide_core::{ensure_handler_exists, scan_tasks, user_logic_template, TaskItem};

use crate::dap::{
    binary_name_from_cargo_toml, breakpoints_by_file, debug_binary_path, find_gdb, scopes_params,
    stack_trace_params, terminate_params, thread_params, threads_params, variables_params,
    DapEvent, DapFrame, DapScope, DapStatus, DapVariable, DAP_ID_BASE,
};
use crate::flex::{flex_design_view, flex_inspector_view, login_demo_schema, FlexSchemaChoice};
use crate::lsp::{CompletionItem, LspDiagnostic, LspEvent, LspStatus};

// Colours come from the selected theme's palette
// (`rustide_core::theme`): Pluto Dark is Joel's exact palette
// (#2E2E2E canvas, #3E88FF accent, #A1C0EB glow trail,
// #CF7DFF highlight, #232323 status bar) and the current
// look; the other themes redefine every role.

const CONSOLE_SCROLL_ID: &str = "console-scroll";
/// Widget id of the code editor, so the completion panel can
/// refocus it after a mouse click accepts an item.
const CODE_EDITOR_ID: &str = "code-editor";
/// Widget id of the Find bar input, so Ctrl+F can focus it.
const FIND_INPUT_ID: &str = "find-input";
/// Widget id of the New Project name field, so opening the
/// wizard focuses it (Gambas: name first, ready to type).
const NP_NAME_ID: &str = "new-project-name";
/// Keep only the tail of the console (structured lines) so the
/// bottom panel stays cheap. Panic/diagnostic rows keep their
/// parsed file:line:col so they stay clickable.
const CONSOLE_CAP_LINES: usize = 500;
/// Cap on rust-analyzer diagnostics shown in the Problems tab.
const LSP_DIAGNOSTICS_CAP: usize = 200;
/// Width of the left icon rail in the code window (mockup).
const ICON_RAIL_WIDTH: f32 = 48.0;
/// Dotted-grid spacing on the designer canvas, in form units.
const GRID_SPACING: f32 = 20.0;
/// Cap on the outline recompute: a file bigger than this keeps
/// whatever outline was last computed — parsing a megabyte file
/// on every Poll tick would stall typing.
const OUTLINE_MAX_BYTES: usize = 200_000;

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

/// One-line label that never wraps (2026-12-14): tab and
/// status-bar labels such as `Breakpoints (0)` used to wrap
/// the count onto a second line when their row was squeezed,
/// and the fixed-height text button clipped that second line
/// — the count was unreadable. `Wrapping::None` + shrink
/// width keeps the whole label on one line at its natural
/// width; the rows that host these scroll horizontally
/// instead of squeezing (see `bottom_view` /
/// `status_bar_view`), so nothing is clipped either.
fn nowrap_text<'a>(
    label: impl Into<std::borrow::Cow<'a, str>> + 'a,
) -> widget::Text<'a, cosmic::Theme, cosmic::Renderer> {
    widget::text(label)
        .wrapping(cosmic::iced::core::text::Wrapping::None)
        .width(Length::Shrink)
}

/// Thin horizontal scrollbar for the tab / status rows: it
/// only appears when the row actually overflows, floats over
/// the row's bottom edge (no layout space, so placement and
/// height never change), and is slimmer than libcosmic's
/// 8px default so it does not cover the tab underline.
fn thin_h_scrollbar() -> cosmic::iced::widget::scrollable::Direction {
    cosmic::iced::widget::scrollable::Direction::Horizontal(
        cosmic::iced::widget::scrollable::Scrollbar::new()
            .width(4)
            .scroller_width(4),
    )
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

/// `hex_color` with an alpha channel (grid dots, guides).
fn hex_color_alpha(hex: &str, alpha: f32) -> Color {
    Color {
        a: alpha.clamp(0.0, 1.0),
        ..hex_color(hex)
    }
}

// Canvas preview helpers (toolbox expansion): faithful
// per-kind painting for the designer canvas. Colours come
// from the active theme palette; authored bg/fg stay user
// data. Geometry is already clipped to the form rect by the
// caller — helpers never draw outside (x, y, w, h) by design.
/// Small ↑/↓/✕ button for menu-editor rows (Tier 2).
/// Always pressable: at the edge the handler logs why the
/// order did not change instead of a disabled silent grey.
fn menu_small_button(label: &'static str, message: Message) -> Element<'static, Message> {
    widget::button::text(label)
        .padding([2, 6])
        .on_press(message)
        .into()
}

fn canvas_fill_rect(frame: &mut Frame, x: f32, y: f32, w: f32, h: f32, color: Color) {
    if w > 0.0 && h > 0.0 {
        frame.fill(
            &Path::rectangle(Point::new(x, y), Size::new(w, h)),
            Fill::from(color),
        );
    }
}

fn canvas_stroke_rect(frame: &mut Frame, x: f32, y: f32, w: f32, h: f32, color: Color, width: f32) {
    if w > 0.0 && h > 0.0 {
        frame.stroke(
            &Path::rectangle(Point::new(x, y), Size::new(w, h)),
            Stroke::default().with_color(color).with_width(width),
        );
    }
}

fn canvas_line(frame: &mut Frame, x1: f32, y1: f32, x2: f32, y2: f32, color: Color, width: f32) {
    frame.stroke(
        &Path::line(Point::new(x1, y1), Point::new(x2, y2)),
        Stroke::default().with_color(color).with_width(width),
    );
}

#[allow(clippy::too_many_arguments)]
fn canvas_text(
    frame: &mut Frame,
    content: String,
    x: f32,
    y: f32,
    size: f32,
    color: Color,
    align_x: alignment::Horizontal,
) {
    frame.fill_text(Text {
        content,
        position: Point::new(x, y),
        color,
        size: size.into(),
        align_x: align_x.into(),
        align_y: alignment::Vertical::Center,
        ..Default::default()
    });
}

fn palette_srgb(hex: &str) -> cosmic::cosmic_theme::palette::Srgb {
    let c = hex_color(hex);
    cosmic::cosmic_theme::palette::Srgb::new(c.r, c.g, c.b)
}

fn palette_srgba(hex: &str) -> cosmic::cosmic_theme::palette::Srgba {
    let c = hex_color(hex);
    cosmic::cosmic_theme::palette::Srgba::new(c.r, c.g, c.b, 1.0)
}

/// The libcosmic theme for a Settings theme choice. Every
/// theme — Pluto Dark included (Stage 4, Erin 2026-12-13:
/// the header/window chrome must be Pluto too, not libcosmic
/// stock dark) — is a real custom theme built from the
/// palette (background / containers / accent / text tint),
/// so every libcosmic widget in both windows — header,
/// dialogs, editor, buttons — follows the choice.
/// App-painted surfaces use the palette roles directly.
///
/// The builder has no hover slot (it derives hover as a
/// translucent neutral overlay), so the exact palette
/// `hover` colour is written into the built theme's public
/// neutral-button components afterwards: standard, text,
/// icon, list and link buttons hover flat Pluto `#434343`.
/// Coloured components (accent/success/destructive/warning)
/// keep their derived hovers; container components are
/// crate-private in cosmic-theme and keep the derived
/// overlay.
fn cosmic_theme_for(theme: ThemeId) -> cosmic::Theme {
    let palette = theme.palette();
    let mut builder = match theme {
        ThemeId::PlutoLight => cosmic::cosmic_theme::ThemeBuilder::light(),
        ThemeId::HighContrastDark => cosmic::cosmic_theme::ThemeBuilder::dark_high_contrast(),
        _ => cosmic::cosmic_theme::ThemeBuilder::dark(),
    }
    .bg_color(palette_srgba(palette.background))
    .primary_container_bg(palette_srgba(palette.surface))
    .accent(palette_srgb(palette.accent))
    .text_tint(palette_srgb(palette.text))
    .neutral_tint(palette_srgb(palette.muted_text));
    builder.secondary_container_bg = Some(palette_srgba(palette.surface_alt));
    let mut built = builder.build();
    let hover = palette_srgba(palette.hover);
    built.button.hover = hover;
    built.text_button.hover = hover;
    built.icon_button.hover = hover;
    built.list_button.hover = hover;
    built.link_button.hover = hover;
    cosmic::Theme::custom(Arc::new(built))
}

/// Snap a form coordinate to the dotted grid when the
/// Settings grid-snap toggle is on; identity when off (the
/// free drag stays free). Applied after the existing
/// canvas→form conversion — `layout.rs` drag math is
/// untouched. Form-edge clamping in `add_control` /
/// `move_control` still wins at the edges, so a control can
/// sit off-grid only where the form edge forces it.
fn snap_to_grid(value: f32, snap: bool) -> f32 {
    snap_value(value, snap, GRID_SPACING)
}

/// Resize-handle size on the designer canvas, in canvas
/// (screen) pixels — constant at any canvas scale, like the
/// Mockup Maker's 12px handles. The grab tolerance is a
/// little larger than the drawn square.
const HANDLE_PX: f32 = 12.0;
const HANDLE_GRAB_PX: f32 = 9.0;

/// Which designer the designer (docked whole pane or popped
/// window) shows. `Form(i)` is the i-th opened `.form.json`
/// (v4 absolute canvas); `Flex` is the v5 tree-schema preview.
/// The designer header's tab row switches this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesignerActive {
    Form(usize),
    Flex,
}

/// Where the designer lives (Erin, 2026-12-13): docked in its
/// own whole pane in the main window at launch — one window —
/// or undocked into its own separate window. The docked
/// pane's Undock button and View > Designer Window toggle
/// this; the popped window's own close control pops it back
/// into its whole pane, never hides it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesignerPlacement {
    Docked,
    PoppedOut,
}

/// Which whole pane the main window shows while the designer
/// is docked (Erin, 2026-12-13): the code pane (Explorer +
/// editor) or the designer pane filling the content area —
/// never a split squeezed beside the code. While the designer
/// is popped out the main window shows the code pane (or a
/// whole-centre panel) whatever this says; popping back in
/// selects `Designer` again. Launch selects `Designer`, so
/// the designer is visible docked in the one opening window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainPane {
    Code,
    Designer,
}

/// What the designer "+" menu creates (Erin, 2026-12-13):
/// another window form or a dialog form. The form model has
/// no kind field — a dialog is name + smaller size only, no
/// schema change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewFormKind {
    Window,
    Dialog,
}

impl NewFormKind {
    /// File/form name stem: `Window1.form.json`,
    /// `Dialog1.form.json`, numbered per kind from 1.
    fn stem(self) -> &'static str {
        match self {
            NewFormKind::Window => "Window",
            NewFormKind::Dialog => "Dialog",
        }
    }

    /// Canvas size of a fresh form of this kind.
    fn size(self) -> (u32, u32) {
        match self {
            NewFormKind::Window => (640, 480),
            NewFormKind::Dialog => (420, 300),
        }
    }
}

/// What the code-tab "+" menu creates (Erin, 2026-12-13): a
/// Rust file or a plain text file, `untitled.rs` /
/// `untitled.txt`, first unnumbered then 2, 3, …
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewFileKind {
    Rust,
    Text,
}

impl NewFileKind {
    fn extension(self) -> &'static str {
        match self {
            NewFileKind::Rust => "rs",
            NewFileKind::Text => "txt",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Console,
    Tasks,
    Breakpoints,
    /// rust-analyzer diagnostics (Milestone 4). Empty + a
    /// "not found" note when rust-analyzer is not installed.
    Diagnostics,
    /// Debugger (backlog round 2): call stack + watches while
    /// paused at a breakpoint, step controls, session status.
    Debug,
    /// Profiler (backlog round 5): hot spots from sampling the
    /// running program under gdb, ranked by self time.
    Profile,
    /// Translation manager (backlog round 7): source strings
    /// from forms + `tr!`/`t!` literals, one editable column
    /// per language, saved to `i18n/translations.ron`.
    Translations,
}

/// Which panel the code window's left column shows. The icon
/// rail switches it (Files / Source Control); clicking the
/// active panel's rail button collapses the column instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sidebar {
    Explorer,
    /// Git panel (backlog round 3): branch, staged / unstaged /
    /// untracked lists, stage / unstage, commit box.
    Git,
    /// DB manager (backlog round 8): SQLite schema browser,
    /// row grid, SQL box. Like the Git manager it takes the
    /// whole centre — a grid in the 230px sidebar would be
    /// unreadable.
    Database,
    /// Icon editor (backlog round 9): pixel canvas + tools,
    /// export set for the package builder, AI generation with
    /// Joel's own API key. Whole centre, like Git/Database —
    /// the canvas needs the width.
    Icon,
    /// AI coding assistant (Joel: "add in a hook to ai to
    /// help with coding", MCP-compatible both ways): chat
    /// with visible context, proposed-edit diffs, MCP client
    /// connectors. Whole centre, like Git/Database/Icon.
    Ai,
}

/// One git operation for the background worker thread. Every
/// operation ends with a fresh manager snapshot, so no column
/// of the Git manager can go stale against another.
enum GitOp {
    Refresh,
    Stage(Vec<String>),
    Unstage(Vec<String>),
    StageAll,
    UnstageAll,
    Commit {
        message: String,
        amend: bool,
        push: bool,
    },
    Fetch,
    Pull,
    Push,
    Sync,
    Clone {
        url: String,
        dest: PathBuf,
        shallow: bool,
        submodules: bool,
    },
    ShowDiff {
        path: String,
        staged: bool,
    },
    ShowCommit {
        hash: String,
        title: String,
    },
    Checkout(String),
    CreateBranch(String),
    DeleteBranch(String, bool),
    StashPush(String),
    StashPop(usize),
    StashApply(usize),
    StashDrop(usize),
    RemoteAdd(String, String),
    RemoteRemove(String),
    Discard {
        path: String,
        untracked: bool,
    },
    ApplyPatch {
        patch: String,
        cached: bool,
        reverse: bool,
        label: String,
    },
    Blame(String),
    FileHistory(String),
}

impl GitOp {
    /// The command line shown in the Git Output panel, so the
    /// panel reads like a terminal transcript of real commands.
    fn describe(&self) -> String {
        match self {
            GitOp::Refresh => "git status".into(),
            GitOp::Stage(p) => format!("git add -- {}", p.join(" ")),
            GitOp::Unstage(p) => format!("git restore --staged -- {}", p.join(" ")),
            GitOp::StageAll => "git add -A".into(),
            GitOp::UnstageAll => "git restore --staged -- .".into(),
            GitOp::Commit { amend, push, .. } => {
                let mut cmd = if *amend {
                    "git commit --amend".to_string()
                } else {
                    "git commit".to_string()
                };
                if *push {
                    cmd.push_str(" && git push");
                }
                cmd
            }
            GitOp::Fetch => "git fetch --all --prune".into(),
            GitOp::Pull => "git pull --ff-only".into(),
            GitOp::Push => "git push".into(),
            GitOp::Sync => "git pull --ff-only && git push".into(),
            GitOp::Clone { url, dest, .. } => {
                format!("git clone --progress -- {url} {}", dest.display())
            }
            GitOp::ShowDiff { path, staged } => {
                if *staged {
                    format!("git diff --cached -- {path}")
                } else {
                    format!("git diff -- {path}")
                }
            }
            GitOp::ShowCommit { hash, .. } => format!("git show {hash}"),
            GitOp::Checkout(n) => format!("git checkout {n}"),
            GitOp::CreateBranch(n) => format!("git checkout -b {n}"),
            GitOp::DeleteBranch(n, force) => {
                format!("git branch {} {n}", if *force { "-D" } else { "-d" })
            }
            GitOp::StashPush(_) => "git stash push --include-untracked".into(),
            GitOp::StashPop(i) => format!("git stash pop stash@{{{i}}}"),
            GitOp::StashApply(i) => format!("git stash apply stash@{{{i}}}"),
            GitOp::StashDrop(i) => format!("git stash drop stash@{{{i}}}"),
            GitOp::RemoteAdd(n, u) => format!("git remote add {n} {u}"),
            GitOp::RemoteRemove(n) => format!("git remote remove {n}"),
            GitOp::Discard { path, untracked } => {
                if *untracked {
                    format!("delete untracked {path}")
                } else {
                    format!("git restore -- {path}")
                }
            }
            GitOp::ApplyPatch { label, .. } => label.clone(),
            GitOp::Blame(p) => format!("git blame -- {p}"),
            GitOp::FileHistory(p) => format!("git log -- {p}"),
        }
    }
}

/// Fresh manager data from the worker: the whole snapshot,
/// plus whatever the operation specifically fetched.
struct GitData {
    snapshot: GitSnapshot,
    summary: Option<String>,
    diff: Option<(String, Vec<DiffFile>)>,
    blame: Option<(String, Vec<BlameLine>)>,
    file_history: Option<(String, Vec<CommitInfo>)>,
}

/// What the git worker thread sends back.
struct GitOutcome {
    committed: bool,
    cloned: Option<PathBuf>,
    result: Result<GitData, GitError>,
}

/// Streamed output lines (clone/fetch/pull/push progress)
/// arrive as `Output` while the operation runs; `Done` is the
/// final outcome with the fresh snapshot.
enum GitEvent {
    Output(String),
    Done(Box<GitOutcome>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitTab {
    Changes,
    History,
    Branches,
    Remotes,
    Clone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitDiffMode {
    Unified,
    Split,
}

/// A destructive git action waiting for an explicit Yes in
/// the manager's confirm banner.
#[derive(Debug, Clone)]
enum GitConfirm {
    DeleteBranch(String, bool),
    DropStash(usize),
    DiscardFile(String, bool),
    DiscardHunk(usize, usize),
}

impl GitConfirm {
    fn prompt(&self) -> String {
        match self {
            GitConfirm::DeleteBranch(name, force) => {
                if *force {
                    format!("Force-delete branch {name}? Unmerged commits on it will be lost.")
                } else {
                    format!("Delete branch {name}?")
                }
            }
            GitConfirm::DropStash(i) => format!("Drop stash@{{{i}}}? This cannot be undone."),
            GitConfirm::DiscardFile(path, untracked) => {
                if *untracked {
                    format!("Delete untracked file {path}? This cannot be undone.")
                } else {
                    format!("Discard changes to {path}? This cannot be undone.")
                }
            }
            GitConfirm::DiscardHunk(_, _) => {
                "Discard this hunk? This cannot be undone.".to_string()
            }
        }
    }
}

/// Git manager state beyond the round-3 panel fields (which
/// stay where they were): snapshot columns, the diff centre,
/// Git Output transcript, tab/form fields, confirm banner.
#[derive(Default)]
struct GitManagerState {
    tab: Option<GitTab>,
    diff_mode: Option<GitDiffMode>,
    branches: Vec<Branch>,
    tags: Vec<String>,
    log: Vec<CommitInfo>,
    stashes: Vec<StashEntry>,
    remotes: Vec<Remote>,
    output: Vec<String>,
    diff_title: String,
    diff_files: Vec<DiffFile>,
    /// (path, staged) of the file whose diff is in the centre.
    selected: Option<(String, bool)>,
    selected_untracked: bool,
    blame: Vec<BlameLine>,
    blame_path: Option<String>,
    file_history: Vec<CommitInfo>,
    file_history_path: Option<String>,
    clone_url: String,
    clone_dest: String,
    clone_shallow: bool,
    clone_submodules: bool,
    new_branch: String,
    stash_message: String,
    remote_name: String,
    remote_url: String,
    confirm: Option<GitConfirm>,
    /// Mockup resemblance round: per-file +/− stats and the
    /// commit-box author, from the last snapshot.
    staged_stats: Vec<FileStat>,
    unstaged_stats: Vec<FileStat>,
    untracked_stats: Vec<FileStat>,
    author: Option<String>,
    /// Commit-box "Amend last commit" checkbox.
    amend: bool,
}

impl GitManagerState {
    fn tab(&self) -> GitTab {
        self.tab.unwrap_or(GitTab::Changes)
    }
    fn diff_mode(&self) -> GitDiffMode {
        self.diff_mode.unwrap_or(GitDiffMode::Unified)
    }
    fn push_output(&mut self, line: String) {
        self.output.push(line);
        // Keep the tail: the transcript is a console, not an
        // archive.
        if self.output.len() > 500 {
            let excess = self.output.len() - 500;
            self.output.drain(..excess);
        }
    }
}

/// One edit-strip field: the text plus an explicit NULL
/// toggle, so empty-string and NULL stay distinguishable.
#[derive(Debug, Clone, Default)]
struct DbEditField {
    text: String,
    null: bool,
}

/// A destructive DB action waiting for an explicit Yes in the
/// manager's confirm banner (same pattern as the Git manager).
#[derive(Debug, Clone)]
enum DbConfirm {
    DeleteRow,
    DropObject {
        name: String,
        kind: ObjectKind,
        row_count: Option<i64>,
    },
}

impl DbConfirm {
    fn prompt(&self) -> String {
        match self {
            DbConfirm::DeleteRow => "Delete the selected row? This cannot be undone.".to_string(),
            DbConfirm::DropObject {
                name,
                kind,
                row_count,
            } => match row_count {
                Some(n) => format!(
                    "Drop {} {name} with {}? This cannot be undone.",
                    kind.label(),
                    plural(*n as usize, "row", "rows")
                ),
                None => format!("Drop {} {name}? This cannot be undone.", kind.label()),
            },
        }
    }
}

/// DB manager state (backlog round 8). The open `Database`
/// lives here; schema/page snapshots are refreshed after every
/// write so the grid can never show stale rows as current.
/// Recent databases live in `App::settings.db_recents`
/// (persisted in the settings file since the Settings round).
struct DbManagerState {
    db: Option<Database>,
    path_input: String,
    schema: Vec<TableInfo>,
    selected: Option<String>,
    page: Option<GridPage>,
    offset: usize,
    selected_row: Option<usize>,
    edit_fields: Vec<DbEditField>,
    notice: Option<String>,
    error: Option<String>,
    confirm: Option<DbConfirm>,
    sql_editor: EditorContent,
    query_result: Option<QueryOutcome>,
    show_create: bool,
    new_table_name: String,
    new_columns: Vec<NewColumn>,
}

impl Default for DbManagerState {
    fn default() -> Self {
        Self {
            db: None,
            path_input: String::new(),
            schema: Vec::new(),
            selected: None,
            page: None,
            offset: 0,
            selected_row: None,
            edit_fields: Vec::new(),
            notice: None,
            error: None,
            confirm: None,
            sql_editor: EditorContent::new(),
            query_result: None,
            show_create: false,
            new_table_name: String::new(),
            new_columns: vec![NewColumn {
                name: "id".to_string(),
                decl_type: "INTEGER".to_string(),
                primary_key: true,
                not_null: false,
            }],
        }
    }
}

impl DbManagerState {
    fn selected_table(&self) -> Option<&TableInfo> {
        let name = self.selected.as_ref()?;
        self.schema.iter().find(|t| &t.name == name)
    }
}

/// Icon editor tools (backlog round 9). A small honest set —
/// every one mutates the canvas for real; there is no airbrush
/// or layer stack pretending to exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconTool {
    Pencil,
    Eraser,
    Fill,
    Line,
    Rect,
    Ellipse,
    Eyedropper,
}

impl IconTool {
    fn label(self) -> &'static str {
        match self {
            IconTool::Pencil => "Pencil",
            IconTool::Eraser => "Eraser",
            IconTool::Fill => "Fill",
            IconTool::Line => "Line",
            IconTool::Rect => "Rectangle",
            IconTool::Ellipse => "Ellipse",
            IconTool::Eyedropper => "Eyedropper",
        }
    }
}

/// Icon editor state (backlog round 9): the master canvas,
/// tool/colour, snapshot undo/redo (the flex history is
/// command-based on a tree; pixels snapshot simpler and the
/// canvas is at most 256x256 in normal use), open/save paths,
/// the AI prompt, and cached size previews. Provider
/// settings are NOT here: they live in `App::settings`,
/// edited only in the Settings dialog (gear button).
struct IconEditorState {
    image: IconImage,
    tool: IconTool,
    colour: Rgba,
    hex_input: String,
    filled: bool,
    /// Display size of one canvas pixel, in points.
    cell_px: f32,
    undo: Vec<IconImage>,
    redo: Vec<IconImage>,
    /// Last pencil/eraser point of the current stroke, for
    /// line interpolation between mouse samples.
    stroke_last: Option<(i32, i32)>,
    /// Shape drag in progress: (start, current) pixel.
    shape_drag: Option<((i32, i32), (i32, i32))>,
    path_input: String,
    notice: Option<String>,
    error: Option<String>,
    prompt: String,
    generating: bool,
    rx: Option<Receiver<Result<IconImage, String>>>,
    /// Cached previews at the standard sizes, refreshed when
    /// the canvas changes (`previews_dirty`), not per frame.
    previews: Vec<(u32, cosmic::iced::widget::image::Handle)>,
    previews_dirty: bool,
}

impl Default for IconEditorState {
    fn default() -> Self {
        Self {
            image: IconImage::new(128),
            tool: IconTool::Pencil,
            // Pluto accent blue, opaque.
            colour: [0x3E, 0x88, 0xFF, 255],
            hex_input: "#3E88FF".to_string(),
            filled: false,
            cell_px: 4.0,
            undo: Vec::new(),
            redo: Vec::new(),
            stroke_last: None,
            shape_drag: None,
            path_input: String::new(),
            notice: None,
            error: None,
            prompt: String::new(),
            generating: false,
            rx: None,
            previews: Vec::new(),
            previews_dirty: true,
        }
    }
}

impl IconEditorState {
    /// Snapshot the canvas for undo (cap 50), clearing redo.
    /// Called once per stroke/shape/fill/generation, not per
    /// mouse sample.
    fn snapshot(&mut self) {
        self.undo.push(self.image.clone());
        if self.undo.len() > 50 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// The colour the current tool paints with (eraser paints
    /// transparency).
    fn paint_colour(&self) -> Rgba {
        if self.tool == IconTool::Eraser {
            icon::TRANSPARENT
        } else {
            self.colour
        }
    }
}

/// One line in the AI panel transcript. Tool calls are their
/// own entries — every MCP tool the model uses is visible
/// with its arguments and result, never invisible.
#[derive(Debug, Clone)]
enum AiEntry {
    User(String),
    Assistant(String),
    Tool {
        server: String,
        tool: String,
        args_summary: String,
        result: Option<(String, bool)>,
    },
    Error(String),
}

/// Which code action a chat turn is, so the reply's code
/// block becomes a proposed edit (Fix/Generate) or stays
/// plain chat (Send/Explain).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AiActionKind {
    Chat,
    Explain,
    Fix,
    Generate,
}

/// A model-proposed complete-file replacement awaiting
/// Apply/Reject. `old_text` is the editor text at send time;
/// Apply refuses if the file changed since, so a stale
/// proposal can never clobber newer edits.
#[derive(Debug, Clone)]
struct AiProposedEdit {
    path: PathBuf,
    old_text: String,
    new_text: String,
}

/// Events from the AI worker thread (chat turn or MCP
/// connect), drained on the Poll tick like git/package.
enum AiEvent {
    Turn(TurnEvent),
    Done {
        /// Conversation history after the turn (assistant/tool
        /// messages appended by the core loop).
        history: Vec<ChatMessage>,
        text: String,
    },
    Failed(String),
    McpConnected {
        name: String,
        server_name: String,
        tools: Vec<McpTool>,
    },
    McpConnectFailed {
        name: String,
        message: String,
    },
}

/// AI coding assistant state. Provider settings and the MCP
/// server list are NOT here: they live in `App::settings`,
/// edited only in the Settings dialog (gear button), so the
/// key exists in exactly one place. The panel keeps
/// connect/disconnect + tool display. Connected MCP clients
/// live behind a mutex shared with the chat worker thread.
struct AiPanelState {
    input: String,
    entries: Vec<AiEntry>,
    /// Conversation history (user/assistant/tool messages;
    /// system + context are assembled fresh per send).
    history: Vec<ChatMessage>,
    busy: bool,
    rx: Option<Receiver<AiEvent>>,
    /// MCP connect workers report here (separate from the
    /// chat channel so a connect never disturbs a turn).
    mcp_rxs: Vec<Receiver<AiEvent>>,
    /// Context toggles — what will be sent is listed in the
    /// panel before sending, never a surprise.
    include_file: bool,
    include_selection: bool,
    include_diagnostics: bool,
    pending_action: AiActionKind,
    /// Editor snapshot for a Fix/Generate turn in flight.
    pending_target: Option<(PathBuf, String)>,
    proposed: Option<AiProposedEdit>,
    notice: Option<String>,
    error: Option<String>,
    /// Connected servers by configured name: tools discovered
    /// at connect time (the clients themselves are in
    /// `mcp_clients`).
    mcp_connected: HashMap<String, Vec<McpTool>>,
    mcp_connecting: HashSet<String>,
    mcp_clients: Arc<Mutex<HashMap<String, McpClient>>>,
}

impl Default for AiPanelState {
    fn default() -> Self {
        Self {
            input: String::new(),
            entries: Vec::new(),
            history: Vec::new(),
            busy: false,
            rx: None,
            mcp_rxs: Vec::new(),
            include_file: true,
            include_selection: true,
            include_diagnostics: true,
            pending_action: AiActionKind::Chat,
            pending_target: None,
            proposed: None,
            notice: None,
            error: None,
            mcp_connected: HashMap::new(),
            mcp_connecting: HashSet::new(),
            mcp_clients: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

/// One File/Edit/View menu entry's action (menu round). The
/// native libcosmic menu widget (`widget::menu`, present in
/// the pinned rev) needs a `MenuAction` type separate from
/// `Message`; each variant maps to the message that does the
/// work, and the key-bind table below gives the menu its
/// shortcut labels. The shortcuts themselves are handled in
/// the `IcedEvent` arm (and natively by the editor for
/// Ctrl+X/C/V/A when it has focus).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuAction {
    NewProject,
    ImportProject,
    OpenFolder,
    Save,
    SaveAs,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    ViewExplorer,
    ViewGit,
    ViewDatabase,
    ViewIcon,
    ViewAi,
    ViewDesigner,
    ViewToolbox(bool),
    ViewProperties(bool),
    ViewBottomPanel(bool),
    ViewStatusBar(bool),
    ViewOutline(bool),
    ViewBreadcrumbs(bool),
    ViewGridSnap(bool),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Theme(ThemeId),
    ToggleMaximize,
}

impl cosmic::widget::menu::action::MenuAction for MenuAction {
    type Message = Message;

    fn message(&self) -> Message {
        match self {
            MenuAction::NewProject => Message::NewProjectDialog,
            MenuAction::ImportProject => Message::ImportProjectDialog,
            MenuAction::OpenFolder => Message::OpenFolderDialog,
            MenuAction::Save => Message::Save,
            MenuAction::SaveAs => Message::SaveAsDialog,
            MenuAction::Quit => Message::Quit,
            MenuAction::Undo => Message::EditUndo,
            MenuAction::Redo => Message::EditRedo,
            MenuAction::Cut => Message::EditCut,
            MenuAction::Copy => Message::EditCopy,
            MenuAction::Paste => Message::EditPaste,
            MenuAction::SelectAll => Message::EditSelectAll,
            MenuAction::Find => Message::FindOpen,
            MenuAction::ViewExplorer => Message::RailFiles,
            MenuAction::ViewGit => Message::RailGit,
            MenuAction::ViewDatabase => Message::RailDatabase,
            MenuAction::ViewIcon => Message::RailIcon,
            MenuAction::ViewAi => Message::RailAi,
            MenuAction::ViewDesigner => Message::ToggleDesignerWindow,
            MenuAction::ViewToolbox(value) => Message::SettingsShowToolboxToggled(*value),
            MenuAction::ViewProperties(value) => Message::SettingsShowPropertiesToggled(*value),
            MenuAction::ViewBottomPanel(value) => Message::SettingsShowBottomPanelToggled(*value),
            MenuAction::ViewStatusBar(value) => Message::SettingsShowStatusBarToggled(*value),
            MenuAction::ViewOutline(value) => Message::SettingsShowOutlineToggled(*value),
            MenuAction::ViewBreadcrumbs(value) => Message::SettingsShowBreadcrumbsToggled(*value),
            MenuAction::ViewGridSnap(value) => Message::SettingsGridSnapToggled(*value),
            MenuAction::ZoomIn => Message::ViewZoomIn,
            MenuAction::ZoomOut => Message::ViewZoomOut,
            MenuAction::ZoomReset => Message::ViewZoomReset,
            MenuAction::Theme(theme) => Message::SettingsThemeSelected(*theme),
            MenuAction::ToggleMaximize => Message::ViewToggleMaximize,
        }
    }
}

// Toggle menu items carry the *negated current value* in
// their action (built in `menu_bar_view` from live state),
// so View menu and Settings share one source of truth: the
// same `Settings` fields and the same toggle messages.

/// Editor undo snapshot: buffer text + cursor. The pinned
/// text editor has no undo of its own (no Ctrl+Z binding, no
/// history API), so the IDE keeps snapshot stacks — capped,
/// typing coalesced into one step per run.
#[derive(Debug, Clone, PartialEq, Eq)]
struct EditorSnapshot {
    text: String,
    line: usize,
    column: usize,
}

/// Z-order operation for the selected control(s).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZOrder {
    Front,
    Back,
    Forward,
    Backward,
}

#[derive(Debug, Clone)]
pub enum Message {
    Poll,
    IcedEvent(window::Id, Box<cosmic::iced::Event>),
    // Header bar.
    NewProjectDialog,
    NewProjectCancel,
    NewProjectNameChanged(String),
    NewProjectKindSelected(ProjectKind),
    /// Double-click a project-type card: select + create
    /// (Gambas behaviour), guarded by name validation.
    NewProjectKindDoubleClicked(ProjectKind),
    NewProjectLocationChanged(String),
    NewProjectCreate,
    OpenFolderDialog,
    OpenFolderPicked(Option<String>),
    OpenFolderFailed(String),
    OpenPathChanged(String),
    OpenPathSubmit,
    Save,
    // File menu (menu round): Save As, Import Project, Quit
    // with its unsaved-changes guard.
    SaveAsDialog,
    SaveAsPicked(Option<String>),
    SaveAsFailed(String),
    /// Path fallback for Save As / Import when the portal
    /// picker fails or is cancelled into typing (same shape
    /// as Open Folder's path field).
    SaveAsPathChanged(String),
    SaveAsPathSubmit,
    ImportProjectDialog,
    ImportProjectPicked(Option<String>),
    ImportProjectFailed(String),
    ImportPathChanged(String),
    ImportPathSubmit,
    ImportCreateFormsToggled(bool),
    ImportGitInitToggled(bool),
    ImportConfirm,
    ImportCancel,
    Quit,
    QuitSaveAndQuit,
    QuitDiscardAndQuit,
    QuitCancel,
    // New Project wizard steps/options (menu round). The
    // dialog itself is still `NewProjectDialog`; these drive
    // its four steps.
    WizardBack,
    WizardNext,
    WizardGitInitToggled(bool),
    WizardReadmeToggled(bool),
    WizardLicenseSelected(LicenseChoice),
    WizardToolchainSelected(Option<String>),
    WizardFirstCheckToggled(bool),
    // Edit menu + Find bar (menu round).
    EditUndo,
    EditRedo,
    EditCut,
    EditCopy,
    EditPaste,
    EditPasteText(Option<String>),
    EditSelectAll,
    FindOpen,
    FindChanged(String),
    FindNext,
    FindPrevious,
    FindClose,
    FindCaseToggled(bool),
    // View menu (menu round): zoom + maximise; panel toggles
    // reuse the Settings toggle messages.
    ViewZoomIn,
    ViewZoomOut,
    ViewZoomReset,
    ViewToggleMaximize,
    /// Run/Stop single toggle button (Joel): idle -> run,
    /// running/debugging/profiling -> stop. F5 same path.
    RunStopToggle,
    Build,
    /// Build the project, then run the binary under gdb
    /// (backlog round 2). Breakpoints set before launch are
    /// sent to gdb first — gdb runs on launch, so breakpoints
    /// set after launch would be too late.
    Debug,
    /// Continue a paused debuggee (F5 while debugging).
    DebugContinue,
    /// Step over the current line (F10 while debugging).
    DebugStepOver,
    /// Step into the call on the current line (F11).
    DebugStepInto,
    /// Step out of the current function (Shift+F11).
    DebugStepOut,
    /// Pause a running debuggee.
    DebugPause,
    /// Package the project as a `.deb` (backlog round 4):
    /// `cargo build --release` through the runner, then the
    /// package assembly on a worker thread. A failed build
    /// never packages a stale binary.
    Package,
    /// Profile the project (backlog round 5): release build
    /// with debug info (env override, `Cargo.toml` untouched),
    /// then run the binary under gdb, sampling every thread's
    /// stack. Lives in the Profile tab, not the header — the
    /// header's 9 items already crowd the file tabs.
    ProfileStart,
    /// Rescan the project for translatable strings and merge
    /// (backlog round 7): existing translations are preserved,
    /// vanished strings become obsolete rows, new ones arrive
    /// untranslated.
    TranslationsRescan,
    /// One table cell edited: (source string, language, value).
    TranslationChanged(String, String, String),
    TranslationsNewLanguageChanged(String),
    /// Add the language code in the entry box as a new column.
    TranslationsAddLanguage,
    /// Save the table to `i18n/translations.ron`.
    TranslationsSave,
    /// Save, then write the runtime lookup to `src/i18n.rs`
    /// (marker-guarded, like generate-program).
    TranslationsGenerate,
    /// Select a call-stack frame (Debug tab): refetch its
    /// scopes and jump the editor to its location.
    DebugFrameSelected(usize),
    // Project browser / tabs.
    TreeFileClicked(PathBuf),
    BottomTabSelected(BottomTab),
    // Designer placement/pane (Erin, 2026-12-13): docked in
    // its own whole pane at launch, undocked to its own
    // window (libcosmic multi-window) and back in again.
    // `ToggleDesignerPane` is the header Designer button /
    // Design rail icon: docked, it switches the whole pane
    // between designer and code; popped out, it pops back
    // in. `ToggleDesignerWindow` is placement only (the
    // pane's Undock button, the popped title bar's Pop in,
    // View > Designer Window). Closing the popped window
    // pops it back in — never quits the IDE, never hides
    // the designer.
    ToggleDesignerPane,
    ToggleDesignerWindow,
    DesignerWindowOpened(window::Id),
    DesignerWindowClosed(window::Id),
    DesignerTabSelected(DesignerActive),
    /// The designer "+" button: open/close its add menu
    /// (New window form / New dialog form).
    ToggleDesignerAddMenu,
    /// Close the designer add menu without creating anything
    /// (popover outside-click; Escape closes it too).
    CloseDesignerAddMenu,
    /// Create a new empty form of this kind (designer add
    /// menu item); closes the menu.
    DesignerNewForm(NewFormKind),
    /// Popped designer title bar controls (client-decorated
    /// window, Erin 2026-12-13): drag moves the window,
    /// maximise/minimise act on it, close pops the designer
    /// back into the main window — never hides, never quits.
    DesignerWindowDrag,
    DesignerWindowToggleMaximize,
    DesignerWindowMinimize,
    DesignerWindowCloseRequested,
    // File tabs in the main window's header bar.
    FileTabSelected(PathBuf),
    /// Close a code tab (the × on an inactive tab). A clean
    /// tab closes; a dirty tab is selected instead, so its
    /// unsaved text is never lost without a confirm dialog.
    FileTabClosed(PathBuf),
    /// The code-tab "+" button: open/close its add menu
    /// (New Rust file / New text file).
    ToggleFileAddMenu,
    /// Close the code-tab add menu without creating anything
    /// (popover outside-click; Escape closes it too).
    CloseFileAddMenu,
    /// Create a new empty file of this kind (code-tab add
    /// menu item); closes the menu.
    NewFileTab(NewFileKind),
    /// Icon rail: show the Explorer (or collapse it when it is
    /// already the visible panel).
    RailFiles,
    /// Icon rail: show the Git panel (or collapse it when it is
    /// already visible). Opening it refreshes git status.
    RailGit,
    /// Icon rail: show the DB manager (or collapse it when it
    /// is already visible).
    RailDatabase,
    /// Icon rail: show the icon editor (or collapse it when it
    /// is already visible).
    RailIcon,
    /// Icon rail: show the AI coding assistant (or collapse
    /// it when it is already visible).
    RailAi,
    // AI coding assistant (MCP both ways).
    AiInputChanged(String),
    /// Send the input box as a chat message.
    AiSend,
    /// Explain the selection (or the open file).
    AiExplain,
    /// Ask the model to fix the current diagnostics; the
    /// reply's code block becomes a proposed edit.
    AiFix,
    /// Generate code from the input box prompt; proposed edit.
    AiGenerate,
    /// Apply the proposed edit through the editor (undoable).
    AiApplyEdit,
    /// Reject the proposed edit; editor untouched.
    AiRejectEdit,
    /// Insert a code block from an assistant entry at the
    /// editor cursor: (entry index, block index). Explicit
    /// click only, never automatic.
    AiInsertBlock(usize, usize),
    AiIncludeFileToggled(bool),
    AiIncludeSelectionToggled(bool),
    AiIncludeDiagnosticsToggled(bool),
    AiMcpConnect(String),
    AiMcpDisconnect(String),
    // Settings dialog (gear button, bottom of the icon rail).
    // Appearance/editor/UI changes apply live and save at
    // once; AI text fields save on Save / Close (the key
    // entry is separate from the stored key).
    SettingsOpen,
    SettingsClose,
    /// Close the dialog without writing the settings file
    /// (the escape hatch when the file is malformed or
    /// unwritable; changes already applied stay for this
    /// session but are not persisted).
    SettingsCloseWithoutSaving,
    SettingsThemeSelected(ThemeId),
    SettingsFontSizeChanged(u16),
    SettingsTabWidthSelected(u16),
    SettingsWordWrapToggled(bool),
    SettingsShowStatusBarToggled(bool),
    SettingsShowBottomPanelToggled(bool),
    SettingsShowOutlineToggled(bool),
    SettingsShowBreadcrumbsToggled(bool),
    SettingsGridSnapToggled(bool),
    SettingsShowToolboxToggled(bool),
    SettingsShowPropertiesToggled(bool),
    SettingsBaseUrlChanged(String),
    SettingsImageModelChanged(String),
    SettingsChatBaseUrlChanged(String),
    SettingsChatModelChanged(String),
    SettingsKeyChanged(String),
    SettingsKeyVisibility,
    /// Save the AI fields (and everything else) to the
    /// settings file, honouring the malformed-file guard.
    SettingsSave,
    SettingsMcpNameChanged(String),
    SettingsMcpCommandChanged(String),
    SettingsMcpArgsChanged(String),
    /// Add the MCP server in the form to settings (saved).
    SettingsMcpAdd,
    /// Remove a configured MCP server (disconnects first).
    SettingsMcpRemove(String),
    // Icon editor (backlog round 9).
    IconToolSelected(IconTool),
    IconColourSelected(Rgba),
    IconHexChanged(String),
    /// Apply the hex entry as the current colour.
    IconHexApply,
    IconFilledToggled(bool),
    /// Canvas mouse press at pixel (x, y).
    IconCanvasPress(i32, i32),
    /// Canvas mouse drag to pixel (x, y).
    IconCanvasDrag(i32, i32),
    /// Canvas mouse release: commit a shape drag.
    IconCanvasRelease,
    IconUndo,
    IconRedo,
    /// Clear the canvas to transparent (undoable).
    IconClear,
    /// Change the master canvas size (resizes the image).
    IconMasterSize(u32),
    /// Zoom the canvas display (+1 / -1 step).
    IconZoom(i32),
    IconPathChanged(String),
    /// Open the PNG at the path in the entry box.
    IconOpenPath,
    /// Pick a PNG with the xdg-portal chooser.
    IconOpenPicker,
    IconPicked(Option<String>),
    IconPickFailed(String),
    /// Open the icon the package builder would use, if any.
    IconOpenProjectIcon,
    /// Save the canvas as PNG at the entry-box path (or
    /// `assets/icon.png` in the project when empty).
    IconSave,
    /// Write the standard-size set into the project's assets/.
    IconExportSet,
    IconPromptChanged(String),
    /// Generate an icon from the prompt via the configured AI
    /// provider (worker thread; refuses plainly with no key).
    IconGenerate,
    // DB manager (backlog round 8).
    DbPathChanged(String),
    /// Open the database at the path in the entry box.
    DbOpenPath,
    /// Create a new database at the path in the entry box.
    DbCreatePath,
    /// Pick a database file with the xdg-portal chooser.
    DbOpenPicker,
    DbPicked(Option<String>),
    DbPickFailed(String),
    /// Open a recent / in-project database by path.
    DbOpenRecent(PathBuf),
    DbClose,
    DbRefreshSchema,
    DbSelectObject(String),
    DbPrevPage,
    DbNextPage,
    DbSelectRow(usize),
    DbEditFieldChanged(usize, String),
    DbEditNullToggled(usize, bool),
    /// Write the edit strip back to the selected row.
    DbSaveRow,
    /// Insert the edit strip as a new row.
    DbInsertRow,
    /// Clear the edit strip for a fresh row.
    DbNewRow,
    /// Ask to delete the selected row (confirm banner).
    DbDeleteRow,
    DbConfirmYes,
    DbConfirmNo,
    DbSqlAction(EditorAction),
    DbRunSql,
    DbToggleCreateTable,
    DbNewTableNameChanged(String),
    DbNewColumnNameChanged(usize, String),
    /// Cycle a create-form column's type through COLUMN_TYPES.
    DbNewColumnTypeCycle(usize),
    DbNewColumnPkToggled(usize, bool),
    DbNewColumnNotNullToggled(usize, bool),
    DbAddColumn,
    DbRemoveColumn(usize),
    DbCreateTable,
    /// Ask to drop an object (confirm banner names it + count).
    DbDropObject(String),
    /// Re-read git status (Git panel Refresh button).
    GitRefresh,
    /// Stage one path (Git panel "+" on a Changes/Untracked row).
    GitStage(String),
    /// Unstage one entry (Git panel "−" on a Staged row); a
    /// rename unstages both its paths.
    GitUnstage(String),
    /// Stage everything, including untracked and deletions.
    GitStageAll,
    /// Unstage everything.
    GitUnstageAll,
    GitCommitMessageChanged(String),
    /// Commit what is staged with the panel's message. Stages
    /// nothing implicitly.
    GitCommit,
    /// Commit, then push (mockup commit box).
    GitCommitAndPush,
    GitAmendToggled(bool),
    // Git manager (full-featured round).
    GitTabSelected(GitTab),
    GitDiffModeSelected(GitDiffMode),
    /// Show a changed file's diff in the centre (staged flag
    /// picks index vs worktree diff).
    GitShowDiff(String, bool),
    /// Open the file in the editor / designer (the old panel
    /// click behaviour, now its own button).
    GitOpenFile(String),
    GitFetch,
    GitPull,
    GitPush,
    GitSync,
    GitCloneUrlChanged(String),
    GitCloneDestChanged(String),
    GitCloneShallowToggled(bool),
    GitCloneSubmodulesToggled(bool),
    GitCloneStart,
    GitCheckout(String),
    GitNewBranchChanged(String),
    GitCreateBranch,
    /// Ask to delete a branch (confirm banner; force flag).
    GitDeleteBranch(String, bool),
    GitShowCommit(String, String),
    GitStashMessageChanged(String),
    GitStashPush,
    GitStashPop(usize),
    GitStashApply(usize),
    GitStashDrop(usize),
    GitRemoteNameChanged(String),
    GitRemoteUrlChanged(String),
    GitRemoteAdd,
    GitRemoteRemove(String),
    /// Ask to discard a file (confirm banner).
    GitDiscardFile(String, bool),
    GitStageHunk(usize, usize),
    GitUnstageHunk(usize, usize),
    GitDiscardHunk(usize, usize),
    GitBlame(String),
    GitFileHistory(String),
    GitConfirmYes,
    GitConfirmNo,
    /// Jump the editor cursor to an outline row's line.
    OutlineItemClicked(usize),
    // Designer.
    ToolboxSelected(ControlKind),
    CanvasPlace(ControlKind, f32, f32),
    CanvasSelect(Option<String>),
    /// Press on a control: select it and begin a move
    /// gesture (the undo snapshot is taken on first change).
    CanvasDragBegin(String),
    CanvasDragTo(f32, f32),
    /// Press on a selected control's resize handle: begin a
    /// resize gesture from its current rect.
    CanvasResizeBegin(ResizeHandle),
    /// Resize drag delta in form units from the gesture
    /// start (orig-plus-delta, Mockup Maker pattern).
    CanvasResizeTo(f32, f32),
    CanvasDragEnd,
    /// Flat-form undo/redo (snapshot stack; the flex designer
    /// has its own CommandHistory).
    FormUndo,
    FormRedo,
    CanvasDoubleClick(String),
    DeleteSelected,
    // Tier 1 designer essentials (2026-12-13): duplicate /
    // clipboard / z-order / lock, also on Ctrl+D/C/X/V,
    // PageUp/PageDown and Ctrl+L in the designer.
    DuplicateSelected,
    CopySelected,
    CutSelected,
    PasteControls,
    ZOrderSelected(ZOrder),
    ToggleLockSelected,
    // Tier 2 multi-select completion (2026-12-15):
    // Ctrl-click toggle, lasso (rubber-band) selection,
    // align / distribute / make-same-size. Group drag and
    // group resize reuse CanvasDrag*/CanvasResize*.
    /// Ctrl-click a control: add/remove it from the set.
    CanvasToggleSelect(String),
    /// Ctrl-click empty canvas with no drag: selection is
    /// unchanged and the app says so (visible no-op).
    CanvasCtrlEmptyClick,
    /// Lasso released: form-space rect (x, y, w, h) and
    /// whether it adds to the set (Ctrl-drag) or replaces.
    CanvasLassoSelect((f32, f32, f32, f32), bool),
    /// Esc during a lasso: selection unchanged.
    CanvasLassoCancelled,
    /// Align/distribute/same-size from Properties buttons
    /// or Ctrl+Alt+letter in the designer.
    DesignerLayoutOp(LayoutOp),
    /// Generate a complete libcosmic program from the open form
    /// into `src/bin/<form>.rs` in the open project.
    GenerateFormProgram,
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
    /// Toolbox-expansion properties: item list / tab page
    /// bodies (`|` separated), numeric value + range, selected
    /// index, checked state, image path.
    PropItemsChanged(String),
    PropPageTextsChanged(String),
    PropValueChanged(String),
    PropMinChanged(String),
    PropMaxChanged(String),
    PropStepChanged(String),
    PropSelectedChanged(String),
    PropCheckedToggled(bool),
    PropPathChanged(String),
    // Tier 1 stage 3: Fg + colour swatches, form
    // properties (nothing selected), Events list.
    PropFgChanged(String),
    PropSwatchBg(String),
    PropSwatchFg(String),
    FormTitleChanged(String),
    FormWChanged(String),
    FormHChanged(String),
    FormBgChanged(String),
    FormSwatchBg(String),
    PropEventClicked(String),
    // Tier 2 menu editor (2026-12-15): the Menus section
    // at the end of the Properties scroll (below Controls
    // — no panel/window/tab moved). Indices are
    // (menu, item, child); child is `Some` for submenu
    // items. Text edits coalesce into one undo entry like
    // other Properties fields; discrete ops get one each.
    MenuAddMenu,
    MenuRemoveMenu(usize),
    MenuMoveMenu(usize, i32),
    MenuLabelChanged(usize, String),
    MenuAddItem(usize),
    MenuAddSubItem(usize, usize),
    MenuRemoveItem(usize, usize, Option<usize>),
    MenuMoveItem(usize, usize, Option<usize>, i32),
    MenuItemLabelChanged(usize, usize, Option<usize>, String),
    MenuItemShortcutChanged(usize, usize, Option<usize>, String),
    MenuItemSeparatorToggled(usize, usize, Option<usize>),
    MenuItemEnabledToggled(usize, usize, Option<usize>, bool),
    MenuItemCheckableToggled(usize, usize, Option<usize>, bool),
    MenuItemCheckedToggled(usize, usize, Option<usize>, bool),
    /// Click a menu item's handler row: insert/jump to its
    /// stub in src/main.rs, like the Events list.
    MenuItemHandlerClicked(usize, usize, Option<usize>),
    // Flex canvas (v5 Milestone 2): click-to-select and live
    // inspector edits on the in-memory FormSchema. Milestone 3
    // routes those edits through CommandHistory and debounced
    // disk sync (FlexUndo / FlexRedo / the 150 ms flush).
    FlexSchemaSelected(FlexSchemaChoice),
    FlexSelect(String),
    FlexLabelChanged(String),
    FlexPlaceholderChanged(String),
    FlexItemsChanged(String),
    FlexNumberChanged(String),
    FlexPaddingChanged(String),
    FlexUndo,
    FlexRedo,
    // Code editor.
    EditorAction(EditorAction),
    /// Tab in the code editor: accept the completion when
    /// the panel is open, else insert spaces to the next
    /// tab stop (Settings tab width).
    EditorTab,
    /// Shift+Tab: remove up to one tab width of leading
    /// spaces from the cursor line / selected lines.
    EditorUnindent,
    /// Insert the visible completion item at `index` (filtered
    /// list order, see `completion_visible_items`) at the cursor.
    CompletionAccept(usize),
    /// Close the completion list without inserting anything.
    CompletionDismiss,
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
    /// The gdb client connected and launched the debuggee
    /// (backlog round 2).
    DapStarted,
    /// The gdb client failed to start (backlog round 2).
    DapFailed(String),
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
    /// Multi-selection set (Ctrl+A / Ctrl-click / lasso);
    /// borders draw for every member, resize handles on
    /// the bounding box of the visible unlocked members
    /// (Tier 2 group resize; a single selection's box is
    /// the control itself).
    selected_set: Vec<String>,
    /// Active alignment guides while dragging/resizing.
    guides: Vec<Guide>,
    pending: Option<ControlKind>,
    /// Active theme palette: canvas chrome (form bg, grid,
    /// title strip, borders) follows it; authored control
    /// bg/fg colours are user data and stay as authored.
    palette: ThemePalette,
}

/// Drag state held by the canvas program: a move grab, a
/// resize-handle grab (Mockup Maker pattern — the gesture
/// works from the original rect plus the total delta), or
/// a lasso rubber-band. Also the live modifier state:
/// mouse events carry no modifiers in iced, so the canvas
/// tracks them from the keyboard events every widget
/// receives (Ctrl-click / Ctrl-drag lasso depend on it).
#[derive(Default)]
struct CanvasState {
    drag: Option<DragInfo>,
    last_click: Option<(Instant, f32, f32)>,
    modifiers: keyboard::Modifiers,
}

enum DragInfo {
    Move {
        grab_dx: f32,
        grab_dy: f32,
    },
    Resize {
        start_fx: f32,
        start_fy: f32,
    },
    /// Rubber-band from empty canvas, form-space points.
    /// `additive` = Ctrl held at press: release adds the
    /// intersected controls to the set instead of
    /// replacing it. A release within a few units of the
    /// press is a plain click (deselect), or with Ctrl the
    /// visible no-op.
    Lasso {
        start: (f32, f32),
        current: (f32, f32),
        additive: bool,
    },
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

    /// The rect resize handles sit on: the bounding box of
    /// the visible, unlocked selected members (Tier 2
    /// group resize). A single selection's box is the
    /// control itself, exactly as Tier 1; locked/hidden
    /// members neither draw handles nor stretch the box,
    /// and an all-locked set has no handles at all.
    fn selected_rect(&self) -> Option<(i32, i32, u32, u32)> {
        let rects: Vec<(i32, i32, u32, u32)> = self
            .form
            .controls
            .iter()
            .filter(|c| c.visible && !c.locked && self.selected_set.contains(&c.id))
            .map(|c| (c.x, c.y, c.w, c.h))
            .collect();
        selection_bbox(&rects)
    }

    /// Resize handle under a form-space point, if any. The
    /// grab tolerance is a fixed screen-pixel size divided
    /// by the canvas scale, so handles stay grabbable when
    /// the form is scaled down.
    fn handle_at(&self, bounds: Rectangle, fx: f32, fy: f32) -> Option<ResizeHandle> {
        let rect = self.selected_rect()?;
        let scale = self.transform_struct(bounds).scale;
        if scale <= 0.0 {
            return None;
        }
        resize_handle_at(rect, fx, fy, HANDLE_GRAB_PX / scale)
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
        // Modifier tracking + lasso Esc-cancel: mouse events
        // carry no modifiers in iced, so Ctrl-click and
        // Ctrl-drag read the state kept here from keyboard
        // events (the canvas receives them like every
        // widget; tracking them changes nothing for text
        // fields, which handle their own keys first).
        match event {
            canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
                return None;
            }
            canvas::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                state.modifiers = *modifiers;
                if *key == keyboard::Key::Named(keyboard::key::Named::Escape)
                    && matches!(state.drag, Some(DragInfo::Lasso { .. }))
                {
                    state.drag = None;
                    // Captured, so the app-level Esc (deselect)
                    // does not also fire: cancelling the lasso
                    // leaves the selection exactly as it was.
                    return Some(
                        canvas::Action::publish(Message::CanvasLassoCancelled).and_capture(),
                    );
                }
                return None;
            }
            canvas::Event::Keyboard(keyboard::Event::KeyReleased { modifiers, .. }) => {
                state.modifiers = *modifiers;
                return None;
            }
            canvas::Event::Window(window::Event::Unfocused) => {
                // Never carry a stale Ctrl (or a half-finished
                // gesture) across a focus loss.
                state.modifiers = keyboard::Modifiers::empty();
                state.drag = None;
                return None;
            }
            _ => {}
        }
        let canvas::Event::Mouse(mouse_event) = event else {
            return None;
        };
        match mouse_event {
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let pos = cursor.position_in(bounds)?;
                let (fx, fy) = self.to_form(bounds, pos);
                let ctrl = state.modifiers.command();
                // Double-click: same spot within 400 ms. Only
                // plain presses seed it — a Ctrl-click followed
                // by a plain click must not jump to a handler.
                let double = !ctrl
                    && state.last_click.is_some_and(|(t, lx, ly)| {
                        t.elapsed() < Duration::from_millis(400)
                            && (lx - fx).abs() < 6.0
                            && (ly - fy).abs() < 6.0
                    });
                state.last_click = if ctrl {
                    None
                } else {
                    Some((Instant::now(), fx, fy))
                };
                if let Some(kind) = self.pending {
                    // Toolbox placement: click places the control
                    // (Ctrl or not — place mode wins).
                    return Some(canvas::Action::publish(Message::CanvasPlace(kind, fx, fy)));
                }
                if ctrl {
                    // Ctrl-click toggles a control in/out of
                    // the set (never starts a drag, never
                    // grabs a resize handle). Ctrl-press on
                    // empty canvas starts an additive lasso;
                    // releasing without dragging is the
                    // visible no-op.
                    return match self.hit_test(fx, fy) {
                        Some(c) => Some(canvas::Action::publish(Message::CanvasToggleSelect(
                            c.id.clone(),
                        ))),
                        None => {
                            state.drag = Some(DragInfo::Lasso {
                                start: (fx, fy),
                                current: (fx, fy),
                                additive: true,
                            });
                            Some(canvas::Action::request_redraw())
                        }
                    };
                }
                // Resize handles on the selection (single
                // control or group bounding box) win over
                // move/select (and over double-click: a
                // handle grab is a resize, never a handler jump).
                if let Some(handle) = self.handle_at(bounds, fx, fy) {
                    state.drag = Some(DragInfo::Resize {
                        start_fx: fx,
                        start_fy: fy,
                    });
                    return Some(canvas::Action::publish(Message::CanvasResizeBegin(handle)));
                }
                if double {
                    if let Some(c) = self.hit_test(fx, fy) {
                        let id = c.id.clone();
                        return Some(canvas::Action::publish(Message::CanvasDoubleClick(id)));
                    }
                    // Double-click on empty canvas falls
                    // through to the lasso below: a quick
                    // second click still deselects (the old
                    // code swallowed it), a drag still lassos.
                }
                match self.hit_test(fx, fy) {
                    Some(c) => {
                        state.drag = Some(DragInfo::Move {
                            grab_dx: fx - c.x as f32,
                            grab_dy: fy - c.y as f32,
                        });
                        Some(canvas::Action::publish(Message::CanvasDragBegin(
                            c.id.clone(),
                        )))
                    }
                    // Empty canvas: rubber-band lasso. A plain
                    // click (release near the press) still
                    // deselects, on release; dragging selects
                    // every control the band intersects.
                    None => {
                        state.drag = Some(DragInfo::Lasso {
                            start: (fx, fy),
                            current: (fx, fy),
                            additive: false,
                        });
                        Some(canvas::Action::request_redraw())
                    }
                }
            }
            mouse::Event::CursorMoved { position } => {
                let Some(drag) = &mut state.drag else {
                    return None;
                };
                // `position` is WINDOW-ABSOLUTE (winit PointerMoved),
                // not canvas-relative: subtract the bounds origin
                // first via to_form_from_window. Feeding it straight
                // to to_form() was the v3 drag bug — the control
                // jumped by bounds.x/scale right and bounds.y/scale
                // down on the first move.
                let (fx, fy) = self.to_form_from_window(bounds, *position);
                match drag {
                    DragInfo::Move { grab_dx, grab_dy } => {
                        if position.x < bounds.x
                            || position.y < bounds.y
                            || position.x > bounds.x + bounds.width
                            || position.y > bounds.y + bounds.height
                        {
                            return None;
                        }
                        Some(canvas::Action::publish(Message::CanvasDragTo(
                            fx - *grab_dx,
                            fy - *grab_dy,
                        )))
                    }
                    // Resize keeps tracking outside the canvas
                    // bounds so the edge can reach the form
                    // edge; resize_rect clamps to the form.
                    DragInfo::Resize { start_fx, start_fy } => Some(canvas::Action::publish(
                        Message::CanvasResizeTo(fx - *start_fx, fy - *start_fy),
                    )),
                    // Lasso tracks anywhere (the band clips to
                    // the form when drawn/selected); redraw so
                    // the rubber band follows the cursor.
                    DragInfo::Lasso { current, .. } => {
                        *current = (fx, fy);
                        Some(canvas::Action::request_redraw())
                    }
                }
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) => match state.drag.take() {
                Some(DragInfo::Move { .. }) | Some(DragInfo::Resize { .. }) => {
                    Some(canvas::Action::publish(Message::CanvasDragEnd))
                }
                Some(DragInfo::Lasso {
                    start,
                    current,
                    additive,
                }) => {
                    let band = lasso_rect(start, current);
                    if band.2 < 4.0 && band.3 < 4.0 {
                        // A click, not a band.
                        Some(canvas::Action::publish(if additive {
                            Message::CanvasCtrlEmptyClick
                        } else {
                            Message::CanvasSelect(None)
                        }))
                    } else {
                        Some(canvas::Action::publish(Message::CanvasLassoSelect(
                            band, additive,
                        )))
                    }
                }
                None => None,
            },
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Self::State,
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
                Fill::from(Color::from_rgba(0.0, 0.0, 0.0, self.palette.shadow_alpha)),
            );
        }
        // Form background from the theme palette (Pluto Dark:
        // Joel's #2E2E2E base; Pluto Light: near-white with
        // dark grid/name tags, never white-on-off-white).
        frame.fill(
            &Path::rectangle(Point::new(fx, fy), Size::new(fw, fh)),
            Fill::from(hex_color(if self.form.bg.trim().is_empty() {
                self.palette.canvas_background
            } else {
                self.form.bg.as_str()
            })),
        );
        // Dotted grid (UI restyle round): the mockup's designer
        // canvas has a dotted grid. Dots every 20 form units,
        // only at a scale where they read as dots (below that
        // they would merge into noise), drawn inside the form
        // rect by construction — no layout math is touched.
        if scale >= 0.35 {
            let step = GRID_SPACING * scale;
            let mut gy = fy + step;
            while gy < fy + fh {
                let mut gx = fx + step;
                while gx < fx + fw {
                    frame.fill(
                        &Path::circle(Point::new(gx, gy), (1.2 * scale).max(0.8)),
                        Fill::from(hex_color_alpha(
                            self.palette.canvas_grid,
                            self.palette.canvas_grid_alpha,
                        )),
                    );
                    gx += step;
                }
                gy += step;
            }
        }
        // Title bar strip with the form name (drawn first, so a
        // control placed at the top of the form still paints over it).
        if scale >= 0.4 {
            let bar_h = (22.0 * scale).max(10.0);
            frame.fill(
                &Path::rectangle(Point::new(fx, fy), Size::new(fw, bar_h)),
                Fill::from(hex_color(self.palette.canvas_title_background)),
            );
            frame.fill_text(Text {
                content: self.form.display_title().to_string(),
                position: Point::new(fx + 8.0 * scale, fy + bar_h / 2.0),
                color: hex_color(self.palette.canvas_title_text),
                size: (12.0 * scale).max(7.0).into(),
                align_x: alignment::Horizontal::Left.into(),
                align_y: alignment::Vertical::Center,
                ..Default::default()
            });
            // Menu titles row (Tier 2 menu editor): the
            // form's menus preview directly under the title
            // strip, mirroring the generated program's
            // header menu bar. Drawn before controls, like
            // the title strip, so a control placed over it
            // still paints on top; titles that would run
            // past the form edge are clipped by stopping.
            if !self.form.menus.is_empty() {
                let menu_y = fy + bar_h;
                frame.fill(
                    &Path::rectangle(Point::new(fx, menu_y), Size::new(fw, bar_h)),
                    Fill::from(hex_color(self.palette.hover)),
                );
                let text_size = (12.0 * scale).max(7.0);
                let mut mx = fx + 8.0 * scale;
                for menu in &self.form.menus {
                    let label = if menu.label.trim().is_empty() {
                        "(no label)".to_string()
                    } else {
                        menu.label.clone()
                    };
                    let advance = label.chars().count() as f32 * text_size * 0.62 + 18.0 * scale;
                    if mx + advance > fx + fw {
                        break;
                    }
                    frame.fill_text(Text {
                        content: label,
                        position: Point::new(mx, menu_y + bar_h / 2.0),
                        color: hex_color(self.palette.canvas_title_text),
                        size: text_size.into(),
                        align_x: alignment::Horizontal::Left.into(),
                        align_y: alignment::Vertical::Center,
                        ..Default::default()
                    });
                    mx += advance;
                }
            }
        }
        // Form border.
        frame.stroke(
            &Path::rectangle(Point::new(fx, fy), Size::new(fw, fh)),
            Stroke::default()
                .with_color(hex_color(self.palette.canvas_border))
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
            // Faithful per-kind preview (toolbox expansion).
            // Palette roles for chrome, authored bg/fg for the
            // control itself. Kinds that draw their own text
            // suppress the generic centred caption below.
            let fg = hex_color(&c.fg);
            let accent = hex_color(self.palette.accent);
            let muted = hex_color(self.palette.muted_text);
            let track = hex_color(self.palette.canvas_control_track);
            let text_size = (13.0 * scale).clamp(7.0, 14.0);
            let small_size = (11.0 * scale).clamp(6.5, 12.0);
            let show_text = h >= 12.0;
            let panel_fill: &str = if c.bg == "#2E2E2E" {
                self.palette.canvas_panel_default
            } else {
                &c.bg
            };
            match c.kind {
                // A slider is a dark track with a thumb, not a solid
                // bar of colour: a solid #A1C0EB rect is what read
                // as a "giant blue rectangle" in the bug screenshot.
                // Thumb position follows the value in its range.
                ControlKind::Slider => {
                    frame.fill(&rect, Fill::from(track));
                    let thumb_w = (14.0 * scale).max(6.0).min(w);
                    let frac = if c.max > c.min {
                        ((c.clamped_value() - c.min) / (c.max - c.min)) as f32
                    } else {
                        0.0
                    };
                    let thumb = Path::rectangle(
                        Point::new(x + (w - thumb_w) * frac.clamp(0.0, 1.0), y),
                        Size::new(thumb_w, h),
                    );
                    frame.fill(&thumb, Fill::from(hex_color(&c.bg)));
                }
                // Containers whose default bg is the Pluto Dark
                // form colour use the palette panel shade so
                // they stay readable in every theme; a
                // recoloured container keeps its authored bg.
                // Panel/Frame/ScrollArea/Tabs are visual
                // containers in the flat model: controls placed
                // over them paint in canvas order (no nesting),
                // exactly as Panel always behaved.
                ControlKind::Panel => {
                    frame.fill(&rect, Fill::from(hex_color(panel_fill)));
                }
                ControlKind::Frame => {
                    frame.fill(&rect, Fill::from(hex_color(panel_fill)));
                    if show_text && !c.text.is_empty() {
                        canvas_text(
                            &mut frame,
                            c.text.clone(),
                            x + 8.0,
                            y + text_size,
                            text_size,
                            fg,
                            alignment::Horizontal::Left,
                        );
                    }
                    canvas_line(
                        &mut frame,
                        x + 4.0,
                        y + text_size * 2.0,
                        x + w - 4.0,
                        y + text_size * 2.0,
                        muted,
                        1.0,
                    );
                }
                ControlKind::ScrollArea => {
                    frame.fill(&rect, Fill::from(hex_color(panel_fill)));
                    if show_text {
                        for (i, line) in c.text.lines().take(12).enumerate() {
                            let ly = y + text_size + i as f32 * text_size * 1.4;
                            if ly > y + h - 4.0 {
                                break;
                            }
                            canvas_text(
                                &mut frame,
                                line.to_string(),
                                x + 8.0,
                                ly,
                                small_size,
                                fg,
                                alignment::Horizontal::Left,
                            );
                        }
                    }
                    // Scrollbar hint on the right edge.
                    canvas_fill_rect(&mut frame, x + w - 8.0, y + 4.0, 4.0, h - 8.0, track);
                    canvas_fill_rect(
                        &mut frame,
                        x + w - 8.0,
                        y + 4.0,
                        4.0,
                        (h - 8.0) * 0.4,
                        accent,
                    );
                }
                ControlKind::Tabs => {
                    frame.fill(&rect, Fill::from(hex_color(panel_fill)));
                    let strip_h = (26.0 * scale).clamp(14.0, 30.0).min(h);
                    if !c.items.is_empty() {
                        let tab_w = w / c.items.len() as f32;
                        for (i, title) in c.items.iter().enumerate() {
                            let tx = x + i as f32 * tab_w;
                            if c.selected_index() == Some(i) {
                                canvas_fill_rect(&mut frame, tx, y, tab_w, strip_h, accent);
                            }
                            if strip_h >= 12.0 {
                                canvas_text(
                                    &mut frame,
                                    title.clone(),
                                    tx + tab_w / 2.0,
                                    y + strip_h / 2.0,
                                    small_size,
                                    if c.selected_index() == Some(i) {
                                        hex_color(self.palette.on_accent)
                                    } else {
                                        fg
                                    },
                                    alignment::Horizontal::Center,
                                );
                            }
                        }
                    }
                    canvas_line(&mut frame, x, y + strip_h, x + w, y + strip_h, muted, 1.0);
                    if show_text {
                        if let Some(i) = c.selected_index() {
                            if let Some(body) = c.page_texts.get(i) {
                                canvas_text(
                                    &mut frame,
                                    body.clone(),
                                    x + 8.0,
                                    y + strip_h + text_size,
                                    small_size,
                                    fg,
                                    alignment::Horizontal::Left,
                                );
                            }
                        }
                    }
                }
                ControlKind::CheckBox => {
                    frame.fill(&rect, Fill::from(hex_color(&c.bg)));
                    let box_size = (16.0 * scale).clamp(8.0, 20.0).min(h).min(w);
                    let bx = x + 6.0;
                    let by = y + (h - box_size) / 2.0;
                    canvas_stroke_rect(&mut frame, bx, by, box_size, box_size, muted, 1.5);
                    if c.checked {
                        canvas_fill_rect(&mut frame, bx, by, box_size, box_size, accent);
                        canvas_text(
                            &mut frame,
                            "✓".to_string(),
                            bx + box_size / 2.0,
                            by + box_size / 2.0,
                            box_size * 0.8,
                            hex_color(self.palette.on_accent),
                            alignment::Horizontal::Center,
                        );
                    }
                    if show_text && !c.text.is_empty() {
                        canvas_text(
                            &mut frame,
                            c.text.clone(),
                            bx + box_size + 6.0,
                            y + h / 2.0,
                            text_size,
                            fg,
                            alignment::Horizontal::Left,
                        );
                    }
                }
                ControlKind::Dropdown => {
                    frame.fill(&rect, Fill::from(hex_color(&c.bg)));
                    if show_text {
                        let (label, color) = match c.selected_index() {
                            Some(i) => (c.items[i].clone(), fg),
                            None => ("(no selection)".to_string(), muted),
                        };
                        canvas_text(
                            &mut frame,
                            label,
                            x + 8.0,
                            y + h / 2.0,
                            text_size,
                            color,
                            alignment::Horizontal::Left,
                        );
                        canvas_text(
                            &mut frame,
                            "▾".to_string(),
                            x + w - 10.0,
                            y + h / 2.0,
                            text_size,
                            fg,
                            alignment::Horizontal::Center,
                        );
                    }
                }
                ControlKind::Toggler => {
                    frame.fill(&rect, Fill::from(hex_color(&c.bg)));
                    let pill_w = (44.0 * scale).clamp(24.0, 52.0).min(w);
                    let pill_h = (22.0 * scale).clamp(12.0, 26.0).min(h);
                    let px = x + 6.0;
                    let py = y + (h - pill_h) / 2.0;
                    canvas_fill_rect(
                        &mut frame,
                        px,
                        py,
                        pill_w,
                        pill_h,
                        if c.checked { accent } else { track },
                    );
                    let knob_r = pill_h / 2.0 - 2.0;
                    let knob_x = if c.checked {
                        px + pill_w - pill_h / 2.0
                    } else {
                        px + pill_h / 2.0
                    };
                    frame.fill(
                        &Path::circle(Point::new(knob_x, y + h / 2.0), knob_r.max(2.0)),
                        Fill::from(hex_color(self.palette.text)),
                    );
                    if show_text && !c.text.is_empty() {
                        canvas_text(
                            &mut frame,
                            c.text.clone(),
                            px + pill_w + 8.0,
                            y + h / 2.0,
                            text_size,
                            fg,
                            alignment::Horizontal::Left,
                        );
                    }
                }
                ControlKind::RadioGroup => {
                    frame.fill(&rect, Fill::from(hex_color(&c.bg)));
                    if c.items.is_empty() {
                        if show_text {
                            canvas_text(
                                &mut frame,
                                "(no items)".to_string(),
                                x + 8.0,
                                y + h / 2.0,
                                small_size,
                                muted,
                                alignment::Horizontal::Left,
                            );
                        }
                    } else {
                        let row_h = h / c.items.len() as f32;
                        for (i, item) in c.items.iter().enumerate() {
                            let cy = y + row_h * (i as f32 + 0.5);
                            let r = (7.0 * scale).clamp(3.5, 8.0).min(row_h / 2.0 - 1.0);
                            if r > 1.0 {
                                frame.stroke(
                                    &Path::circle(Point::new(x + 14.0, cy), r),
                                    Stroke::default().with_color(muted).with_width(1.5),
                                );
                                if c.selected_index() == Some(i) {
                                    frame.fill(
                                        &Path::circle(Point::new(x + 14.0, cy), r * 0.55),
                                        Fill::from(accent),
                                    );
                                }
                            }
                            if row_h >= 10.0 {
                                canvas_text(
                                    &mut frame,
                                    item.clone(),
                                    x + 28.0,
                                    cy,
                                    small_size,
                                    fg,
                                    alignment::Horizontal::Left,
                                );
                            }
                        }
                    }
                }
                ControlKind::ProgressBar => {
                    frame.fill(&rect, Fill::from(track));
                    let frac = (c.value / 100.0).clamp(0.0, 1.0) as f32;
                    canvas_fill_rect(&mut frame, x, y, w * frac, h, accent);
                    if show_text {
                        canvas_text(
                            &mut frame,
                            format!("{}%", format_number(c.value)),
                            x + w / 2.0,
                            y + h / 2.0,
                            small_size,
                            fg,
                            alignment::Horizontal::Center,
                        );
                    }
                }
                ControlKind::Spinner => {
                    let r = (w.min(h) / 2.0 - 3.0).max(2.0);
                    frame.stroke(
                        &Path::circle(Point::new(x + w / 2.0, y + h / 2.0), r),
                        Stroke::default().with_color(track).with_width(3.0),
                    );
                    frame.fill(
                        &Path::circle(
                            Point::new(x + w / 2.0, y + h / 2.0 - r),
                            (3.5 * scale).clamp(2.0, 5.0),
                        ),
                        Fill::from(accent),
                    );
                }
                ControlKind::Image => {
                    // The canvas cannot decode the file cheaply
                    // per frame, so the preview is an honest
                    // placeholder naming the path (or its
                    // absence); the generated program and the
                    // flex preview show the real image.
                    frame.fill(&rect, Fill::from(hex_color(&c.bg)));
                    canvas_line(&mut frame, x, y, x + w, y + h, muted, 1.0);
                    canvas_line(&mut frame, x + w, y, x, y + h, muted, 1.0);
                    if show_text {
                        let label = if c.path.is_empty() {
                            "Image (no file chosen)".to_string()
                        } else if std::path::Path::new(&c.path).exists() {
                            format!("▣ {}", c.path)
                        } else {
                            format!("Image missing: {}", c.path)
                        };
                        canvas_text(
                            &mut frame,
                            label,
                            x + w / 2.0,
                            y + h / 2.0,
                            small_size,
                            fg,
                            alignment::Horizontal::Center,
                        );
                    }
                }
                ControlKind::Divider => {
                    canvas_line(
                        &mut frame,
                        x + 2.0,
                        y + h / 2.0,
                        x + w - 2.0,
                        y + h / 2.0,
                        muted,
                        2.0,
                    );
                }
                ControlKind::SearchBox => {
                    frame.fill(&rect, Fill::from(hex_color(&c.bg)));
                    if show_text {
                        canvas_text(
                            &mut frame,
                            "⌕".to_string(),
                            x + 12.0,
                            y + h / 2.0,
                            text_size,
                            muted,
                            alignment::Horizontal::Center,
                        );
                        canvas_text(
                            &mut frame,
                            c.text.clone(),
                            x + 24.0,
                            y + h / 2.0,
                            text_size,
                            muted,
                            alignment::Horizontal::Left,
                        );
                    }
                }
                ControlKind::SpinBox => {
                    frame.fill(&rect, Fill::from(hex_color(&c.bg)));
                    if show_text {
                        canvas_text(
                            &mut frame,
                            format!("{}: {}", c.text, format_number(c.clamped_value())),
                            x + 8.0,
                            y + h / 2.0,
                            text_size,
                            fg,
                            alignment::Horizontal::Left,
                        );
                        canvas_text(
                            &mut frame,
                            "↕".to_string(),
                            x + w - 10.0,
                            y + h / 2.0,
                            text_size,
                            fg,
                            alignment::Horizontal::Center,
                        );
                    }
                }
                ControlKind::ListBox => {
                    frame.fill(&rect, Fill::from(hex_color(&c.bg)));
                    if c.items.is_empty() {
                        if show_text {
                            canvas_text(
                                &mut frame,
                                "(no items)".to_string(),
                                x + 8.0,
                                y + h / 2.0,
                                small_size,
                                muted,
                                alignment::Horizontal::Left,
                            );
                        }
                    } else {
                        let row_h = (22.0 * scale).clamp(12.0, 26.0);
                        for (i, item) in c.items.iter().enumerate() {
                            let ry = y + i as f32 * row_h;
                            if ry + row_h > y + h {
                                break;
                            }
                            if c.selected_index() == Some(i) {
                                canvas_fill_rect(&mut frame, x, ry, w, row_h, accent);
                            }
                            canvas_text(
                                &mut frame,
                                item.clone(),
                                x + 8.0,
                                ry + row_h / 2.0,
                                small_size,
                                if c.selected_index() == Some(i) {
                                    hex_color(self.palette.on_accent)
                                } else {
                                    fg
                                },
                                alignment::Horizontal::Left,
                            );
                        }
                    }
                }
                _ => {
                    frame.fill(&rect, Fill::from(hex_color(&c.bg)));
                }
            }
            // Selected members get the selection border; in
            // a multi-selection the PRIMARY (Properties /
            // same-size reference) gets the highlight border
            // so it can be told apart at a glance.
            let border =
                if self.selected_set.len() > 1 && self.selected.as_deref() == Some(c.id.as_str()) {
                    Stroke::default()
                        .with_color(hex_color(self.palette.highlight))
                        .with_width(2.5)
                } else if self.selected_set.contains(&c.id) {
                    Stroke::default()
                        .with_color(hex_color(self.palette.selection))
                        .with_width(2.5)
                } else {
                    Stroke::default()
                        .with_color(hex_color_alpha(
                            self.palette.canvas_control_border,
                            self.palette.canvas_control_border_alpha,
                        ))
                        .with_width(1.0)
                };
            frame.stroke(&rect, border);
            // Generic centred caption only for the kinds that do
            // not draw their own text above — but only when it
            // actually fits in the scaled rect. The old code
            // clamped the size to a 9px minimum, so at a small
            // canvas scale the text overflowed its rect and
            // overlapped the neighbours.
            let draws_own_text = !matches!(
                c.kind,
                ControlKind::Button
                    | ControlKind::Label
                    | ControlKind::TextBox
                    | ControlKind::Panel
            );
            if !draws_own_text && !c.text.is_empty() && h >= 12.0 {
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
                    color: hex_color_alpha(
                        self.palette.canvas_name_tag,
                        self.palette.canvas_name_tag_alpha,
                    ),
                    size: (9.0 * scale).max(7.0).into(),
                    align_x: alignment::Horizontal::Left.into(),
                    align_y: alignment::Vertical::Bottom,
                    ..Default::default()
                });
            }
        }
        // Alignment guides (Tier 1): accent lines across
        // the form at the snapped edge/centre.
        for guide in &self.guides {
            let colour = hex_color(self.palette.highlight);
            if guide.vertical {
                let gx = t.ox + guide.position * scale;
                canvas_line(&mut frame, gx, fy, gx, fy + fh, colour, 1.5);
            } else {
                let gy = t.oy + guide.position * scale;
                canvas_line(&mut frame, fx, gy, fx + fw, gy, colour, 1.5);
            }
        }
        // Lock indicators (Tier 1): padlock at the top-right
        // of every locked visible control.
        for c in &self.form.controls {
            if !c.visible || !c.locked {
                continue;
            }
            if let Some((x, y, w, _h)) = clamp_rect_to(
                control_rect(t, c.x as f32, c.y as f32, c.w as f32, c.h as f32),
                (fx, fy, fw, fh),
            ) {
                canvas_text(
                    &mut frame,
                    "🔒".to_string(),
                    x + w - 10.0,
                    y + 10.0,
                    12.0,
                    hex_color(self.palette.highlight),
                    alignment::Horizontal::Center,
                );
            }
        }
        // Group bounding-box outline (Tier 2): when more
        // than one control is selected, the box the resize
        // handles sit on is outlined in the selection
        // colour so the group-resize target is visible.
        if self.pending.is_none() && self.selected_set.len() > 1 {
            if let Some(rect) = self.selected_rect() {
                if let Some((x, y, w, h)) = clamp_rect_to(
                    control_rect(
                        t,
                        rect.0 as f32,
                        rect.1 as f32,
                        rect.2 as f32,
                        rect.3 as f32,
                    ),
                    (fx, fy, fw, fh),
                ) {
                    canvas_stroke_rect(
                        &mut frame,
                        x,
                        y,
                        w,
                        h,
                        hex_color_alpha(self.palette.selection, 0.7),
                        1.5,
                    );
                }
            }
        }
        // Lasso rubber band (Tier 2): accent border with a
        // translucent accent fill, clipped to the form.
        if let Some(DragInfo::Lasso { start, current, .. }) = &state.drag {
            let band = lasso_rect(*start, *current);
            if let Some((x, y, w, h)) = clamp_rect_to(
                control_rect(t, band.0, band.1, band.2, band.3),
                (fx, fy, fw, fh),
            ) {
                canvas_fill_rect(
                    &mut frame,
                    x,
                    y,
                    w,
                    h,
                    hex_color_alpha(self.palette.accent, 0.18),
                );
                canvas_stroke_rect(&mut frame, x, y, w, h, hex_color(self.palette.accent), 1.5);
            }
        }
        // Resize handles on the selection (Mockup Maker
        // pattern): eight white squares with a
        // selection-colour border, centred on the corners
        // and edge midpoints of the single control or the
        // group bounding box, constant screen size at any
        // canvas scale. Drawn last, over every control;
        // clipped to the canvas bounds like everything else.
        if self.pending.is_none() {
            if let Some(rect) = self.selected_rect() {
                for handle in ResizeHandle::ALL {
                    let (hx, hy) = handle.centre(rect);
                    let cx = t.ox + hx * scale;
                    let cy = t.oy + hy * scale;
                    let half = HANDLE_PX / 2.0;
                    if let Some((x, y, w, h)) = clip_rect_to_bounds(
                        (cx - half, cy - half, HANDLE_PX, HANDLE_PX),
                        bounds.width,
                        bounds.height,
                    ) {
                        let square = Path::rectangle(Point::new(x, y), Size::new(w, h));
                        frame.fill(&square, Fill::from(Color::WHITE));
                        frame.stroke(
                            &square,
                            Stroke::default()
                                .with_color(hex_color(self.palette.selection))
                                .with_width(2.0),
                        );
                    }
                }
            }
        }
        if self.form.controls.is_empty() {
            frame.fill_text(Text {
                content: "Empty form — pick a control in the Toolbox, then click here to place it."
                    .to_string(),
                position: Point::new(bounds.width / 2.0, bounds.height / 2.0),
                color: hex_color(self.palette.highlight),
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
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        // Directional resize cursors over the selected
        // control's handles (libcosmic/iced supports them:
        // ew/ns/nesw/nwse), crosshair elsewhere as before.
        if self.pending.is_none() {
            if let Some(pos) = cursor.position_in(bounds) {
                let (fx, fy) = self.to_form(bounds, pos);
                if let Some(handle) = self.handle_at(bounds, fx, fy) {
                    return match handle {
                        ResizeHandle::E | ResizeHandle::W => {
                            mouse::Interaction::ResizingHorizontally
                        }
                        ResizeHandle::N | ResizeHandle::S => mouse::Interaction::ResizingVertically,
                        ResizeHandle::Ne | ResizeHandle::Sw => {
                            mouse::Interaction::ResizingDiagonallyUp
                        }
                        ResizeHandle::Nw | ResizeHandle::Se => {
                            mouse::Interaction::ResizingDiagonallyDown
                        }
                    };
                }
            }
        }
        mouse::Interaction::Crosshair
    }
}

/// Snapshot of the icon canvas the editor draws (cloned each
/// view(), like `FormCanvasData`). Shape drags preview by
/// applying the shape to the clone at draw time — the real
/// canvas only changes on release, where the undo snapshot is.
#[derive(Clone)]
struct IconCanvasData {
    image: IconImage,
    cell_px: f32,
    tool: IconTool,
    colour: Rgba,
    filled: bool,
    shape_drag: Option<((i32, i32), (i32, i32))>,
    /// Active theme palette for the checkerboard / grid /
    /// border (the pixels themselves are user data).
    palette: ThemePalette,
}

#[derive(Default)]
struct IconCanvasState {
    pressed: bool,
}

impl IconCanvasData {
    fn pixel_at(&self, bounds: Rectangle, pos: Point) -> (i32, i32) {
        (
            ((pos.x - bounds.x) / self.cell_px).floor() as i32,
            ((pos.y - bounds.y) / self.cell_px).floor() as i32,
        )
    }
}

impl Program<Message, cosmic::Theme, cosmic::Renderer> for IconCanvasData {
    type State = IconCanvasState;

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
                state.pressed = true;
                let (x, y) = self.pixel_at(bounds, pos);
                Some(canvas::Action::publish(Message::IconCanvasPress(x, y)))
            }
            mouse::Event::CursorMoved { position } => {
                if !state.pressed {
                    return None;
                }
                // Window-absolute position: pixel_at subtracts
                // the bounds origin (the v3 drag lesson).
                let (x, y) = self.pixel_at(bounds, *position);
                Some(canvas::Action::publish(Message::IconCanvasDrag(x, y)))
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) => {
                if state.pressed {
                    state.pressed = false;
                    Some(canvas::Action::publish(Message::IconCanvasRelease))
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
        let size = self.image.size() as i32;
        let cell = self.cell_px;
        // The image actually painted: with a shape preview
        // applied when a shape drag is in progress.
        let mut shown = self.image.clone();
        if let Some(((x0, y0), (x1, y1))) = self.shape_drag {
            match self.tool {
                IconTool::Line => shown.draw_line(x0, y0, x1, y1, self.colour),
                IconTool::Rect => shown.draw_rect(x0, y0, x1, y1, self.colour, self.filled),
                IconTool::Ellipse => shown.draw_ellipse(x0, y0, x1, y1, self.colour, self.filled),
                _ => {}
            }
        }
        // Transparency checkerboard under everything (theme
        // palette: dark greys in Pluto Dark, white/grey-blue
        // in Pluto Light).
        for y in 0..size {
            for x in 0..size {
                let shade = if (x + y) % 2 == 0 {
                    self.palette.checker_light
                } else {
                    self.palette.checker_dark
                };
                frame.fill(
                    &Path::rectangle(
                        Point::new(x as f32 * cell, y as f32 * cell),
                        Size::new(cell, cell),
                    ),
                    Fill::from(hex_color(shade)),
                );
            }
        }
        // Pixels, run-merged per row so a 256 master does not
        // emit 65k rects.
        for y in 0..size {
            let mut x = 0;
            while x < size {
                let Some(c) = shown.get(x, y) else { break };
                if c[3] == 0 {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < size && shown.get(x, y) == Some(c) {
                    x += 1;
                }
                frame.fill(
                    &Path::rectangle(
                        Point::new(start as f32 * cell, y as f32 * cell),
                        Size::new((x - start) as f32 * cell, cell),
                    ),
                    Fill::from(Color::from_rgba8(c[0], c[1], c[2], c[3] as f32 / 255.0)),
                );
            }
        }
        // Pixel grid when cells are big enough to read.
        if cell >= 6.0 {
            let grid = hex_color_alpha(self.palette.icon_grid, self.palette.icon_grid_alpha);
            for i in 0..=size {
                let p = i as f32 * cell;
                frame.stroke(
                    &Path::line(Point::new(p, 0.0), Point::new(p, size as f32 * cell)),
                    Stroke::default().with_color(grid).with_width(1.0),
                );
                frame.stroke(
                    &Path::line(Point::new(0.0, p), Point::new(size as f32 * cell, p)),
                    Stroke::default().with_color(grid).with_width(1.0),
                );
            }
        }
        // Canvas border.
        frame.stroke(
            &Path::rectangle(
                Point::new(0.0, 0.0),
                Size::new(size as f32 * cell, size as f32 * cell),
            ),
            Stroke::default()
                .with_color(hex_color(self.palette.canvas_border))
                .with_width(1.0),
        );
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

/// What a pending DAP request means, so the reply can be
/// interpreted when it arrives (backlog round 2). The request id
/// is the key in `App::dap_pending`; a reply whose id has no
/// entry is stale (superseded request, or a handshake ack) and
/// is ignored.
#[derive(Debug, Clone)]
enum DapPending {
    /// `stackTrace` reply: the call stack for the stopped thread.
    StackTrace,
    /// `scopes` reply for the selected frame.
    Scopes,
    /// `variables` reply for one scope, by scope name (kept in
    /// `App::dap_watch` in scope order).
    Variables { scope_name: String },
    /// `threads` reply: the debuggee's threads (the first one
    /// becomes the known thread id, so Pause works before the
    /// first breakpoint is hit).
    Threads,
}

pub struct App {
    core: Core,
    project: Option<Project>,
    tree: Vec<PathBuf>,
    bottom_tab: BottomTab,
    // Designer placement/pane (Erin, 2026-12-13): docked in
    // its own whole pane at launch (`DesignerPlacement::
    // Docked` + `MainPane::Designer`, the defaults), or
    // undocked to its own window (`designer_window`, see
    // `view_window`). Closing the popped window docks it
    // back into its whole pane — the IDE keeps running and
    // the designer stays visible. `designer_form_tabs` are
    // the `.form.json` files opened in it, in tab order;
    // `designer_active` picks the visible one.
    // `designer_focused` routes designer keyboard shortcuts
    // while the docked pane is visible (set by designer
    // interactions, cleared by code-tab/editor/Explorer
    // interaction).
    designer_placement: DesignerPlacement,
    main_pane: MainPane,
    designer_window: Option<window::Id>,
    designer_focused: bool,
    designer_form_tabs: Vec<PathBuf>,
    designer_active: DesignerActive,
    /// The designer "+" add menu (New window form / New
    /// dialog form) is open. One bool, whichever host shows
    /// the tab bar (docked pane header / popped title bar).
    designer_add_menu_open: bool,
    /// The code-tab "+" add menu (New Rust file / New text
    /// file) is open, in the main window's title bar.
    file_add_menu_open: bool,
    // Editor file tabs (UI restyle round): every file opened in
    // the code window, in tab order (shown in the header bar).
    // `file_texts` stashes the text + dirty flag of the files
    // that are NOT active (the active file lives in `editor`);
    // switching tabs swaps them. Undo history does not survive
    // a switch — `EditorContent` is not cloneable — only the
    // text does.
    open_files: Vec<PathBuf>,
    file_texts: HashMap<PathBuf, (String, bool)>,
    /// Explorer column collapsed (icon rail only).
    explorer_collapsed: bool,
    /// Which left-column panel is visible (Explorer or Git).
    sidebar: Sidebar,
    // Git panel (backlog round 3). Operations run on a worker
    // thread (`git_rx` drained on the Poll tick, like the
    // runner) so typing never waits on git. `git_status` is
    // the last snapshot; `git_error` is the panel's plain
    // explanation when there is no snapshot (not a repo, git
    // missing, an operation failed); `git_notice` is the
    // commit box's validation / result line.
    git_status: Option<GitStatus>,
    git_error: Option<String>,
    git_notice: Option<String>,
    git_message: String,
    git_busy: bool,
    git_rx: Option<Receiver<GitEvent>>,
    git_mgr: GitManagerState,
    /// Outline of the open file (core `outline_items`), for the
    /// Explorer's Outline panel and the breadcrumbs.
    outline: Vec<OutlineItem>,
    /// Recompute the outline on the next Poll tick (set on
    /// every editor edit; the parse runs at most once per tick
    /// so typing never waits on syn).
    outline_dirty: bool,
    // Form designer (v4 absolute canvas).
    form: Option<Form>,
    form_path: Option<PathBuf>,
    form_dirty: bool,
    selected_control: Option<String>,
    /// Multi-selection set: Ctrl+A, Ctrl-click toggle, or
    /// lasso. `selected_control` stays the primary
    /// (Properties edits it; same-size copies its size).
    /// Plain-clicking one control resets to single-select;
    /// dragging any member moves the set, handles resize
    /// its bounding box (Tier 2).
    selected_controls: Vec<String>,
    /// Internal control clipboard (Ctrl+C/X/V): copies of
    /// controls, pasted with fresh ids/names. Not the
    /// system clipboard — controls are form data, not text.
    control_clipboard: Vec<Control>,
    /// Properties-edit undo coalescing: (field key, when
    /// the undo snapshot was taken). Edits to the same
    /// field within 1.2 s share one undo entry (Mockup
    /// Maker snapshotOnce pattern), not one per keystroke.
    prop_coalesce: Option<(String, Instant)>,
    /// Alignment guides shown during drag/resize (Tier 1).
    designer_guides: Vec<Guide>,
    toolbox_pending: Option<ControlKind>,
    /// Flat-form undo/redo: whole-form snapshots (Mockup
    /// Maker pattern, cap 80), tagged with the form path so
    /// switching forms can never restore another form's
    /// state. One entry per completed move/resize gesture,
    /// pushed on the gesture's first actual change.
    form_undo_stack: Vec<(Option<PathBuf>, Form)>,
    form_redo_stack: Vec<(Option<PathBuf>, Form)>,
    /// Pre-gesture form clone, held from press until the
    /// first change pushes it onto the undo stack (a click
    /// that changes nothing leaves no undo entry).
    gesture_before: Option<Form>,
    /// Resize gesture origin: handle + the selection
    /// bounding-box rect when the handle was grabbed (a
    /// single selection's box is the control itself).
    resize_orig: Option<(ResizeHandle, (i32, i32, u32, u32))>,
    /// Tier 2 group gestures: the grabbed control and the
    /// movable members' rects when the gesture began.
    /// Move/resize apply orig-plus-delta to the whole set
    /// (locked members are absent, so they stay put), which
    /// keeps rounding from accumulating across a drag.
    drag_grabbed: Option<String>,
    drag_orig: Vec<(String, Rect)>,
    resize_members: Vec<(String, Rect)>,
    // Flex-tree designer (v5 Milestone 2). Separate state from
    // the v4 form above: switching modes never loses either side.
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
    /// Autocomplete (backlog round 1): the completion list
    /// shown under the code editor. `completion_items` is the
    /// full server reply for the last trigger; the visible
    /// list is `completion_visible_items()` (filtered by the
    /// partial word the user has typed since). `completion_open`
    /// gates the panel. Request ids live in
    /// [`crate::lsp::COMPLETION_ID_BASE`] space so stale
    /// replies can be ignored by id.
    completion_items: Vec<CompletionItem>,
    completion_selected: usize,
    completion_open: bool,
    completion_next_id: u64,
    completion_pending_id: Option<u64>,
    completion_filter: String,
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
    // Debugger (backlog round 2): gdb DAP client state.
    // `dap_events` is the std channel the background reader task
    // sends `DapEvent`s on; `dap_outbound` is the tokio channel
    // the IDE sends DAP requests through; `dap_shutdown` is the
    // kill switch for the gdb child (gdb does not exit on its
    // own — see dap.rs). `dap_pending` maps the request ids the
    // IDE sent (from [`DAP_ID_BASE`]) to what the reply means,
    // so a late reply to a superseded request is ignored.
    dap_status: DapStatus,
    dap_events: Option<Receiver<DapEvent>>,
    dap_outbound: Option<tokio::sync::mpsc::Sender<String>>,
    dap_shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    dap_next_id: u64,
    dap_pending: HashMap<u64, DapPending>,
    dap_program: Option<PathBuf>,
    dap_thread_id: Option<i64>,
    dap_frames: Vec<DapFrame>,
    dap_selected_frame: usize,
    dap_scopes: Vec<DapScope>,
    /// (scope name, variables) for the selected frame's scopes,
    /// in scope order — the Watches panel.
    dap_watch: Vec<(String, Vec<DapVariable>)>,
    /// Where execution is currently stopped (file, 1-based
    /// line), if anywhere.
    dap_hit: Option<(PathBuf, usize)>,
    /// A `cargo build` was started for a Debug session; when it
    /// finishes, `debug_build_result` holds its exit code and
    /// the Poll tick starts gdb (or reports the build failure).
    debug_build_pending: bool,
    debug_build_result: Option<Option<i32>>,
    // Package builder (backlog round 4): same build-then-act
    // shape as Debug. `package_build_pending` marks the
    // running `cargo build --release`; its exit code lands in
    // `package_build_result` and the Poll tick assembles the
    // .deb on a worker thread (`package_rx` drained on Poll,
    // like git) only when the build is green.
    package_build_pending: bool,
    package_build_result: Option<Option<i32>>,
    package_busy: bool,
    package_rx: Option<Receiver<Result<PackageOutput, String>>>,
    // Profiler (backlog round 5): same build-then-act shape.
    // `profile_build_pending` marks the release+debug-info
    // build; on green the Poll tick starts the sampling worker
    // (`profile_rx` drained on Poll, like git/package).
    // `profile_stop` is the worker's kill switch — Stop sets
    // it, the program is killed, and the samples collected so
    // far still come back as the report. `profile_report` is
    // the last finished profile, kept visible until the next
    // one replaces it; `profile_notice` is the plain status /
    // refusal line shown above it (build failed, gdb missing,
    // no samples, …) so a stale report is never passed off as
    // fresh.
    profile_build_pending: bool,
    profile_build_result: Option<Option<i32>>,
    profile_running: bool,
    profile_rx: Option<Receiver<ProfileEvent>>,
    profile_stop: Option<Arc<AtomicBool>>,
    profile_report: Option<ProfileReport>,
    profile_notice: Option<String>,
    /// Live sample count while sampling (Progress events).
    profile_samples_live: usize,
    // Translation manager (backlog round 7). `i18n_catalog` is
    // the table (loaded from `i18n/translations.ron` on project
    // open, merged with a fresh scan); `i18n_dirty` marks
    // unsaved cell/language edits, which a Rescan preserves;
    // `i18n_error` is the malformed-file refusal — while set,
    // Save/Generate will not overwrite the file.
    i18n_catalog: Catalog,
    i18n_dirty: bool,
    i18n_error: Option<String>,
    i18n_notice: Option<String>,
    i18n_new_language: String,
    // DB manager (backlog round 8): the open SQLite database,
    // schema/grid snapshots, edit strip, SQL box. Independent
    // of the open project (a database file lives where it
    // lives), so it survives project switches.
    db_mgr: DbManagerState,
    /// Icon editor (backlog round 9): pixel canvas, tools,
    /// export set, AI generation. Independent of the open
    /// project (an icon file lives where it lives), so it
    /// survives project switches.
    icon_ed: IconEditorState,
    /// AI coding assistant: chat transcript, context toggles,
    /// proposed edits, MCP client connectors.
    ai_panel: AiPanelState,
    /// IDE settings (Settings round): theme, editor/UI
    /// preferences, AI provider + MCP server list, DB
    /// recents. One struct, one file
    /// (`~/.config/rustide/settings.ron`), edited only in
    /// the Settings dialog (gear button, rail bottom).
    settings: Settings,
    /// Where settings persist. A field (not a constant) so
    /// tests can point it at a temp file and never write
    /// the real config.
    settings_path: PathBuf,
    /// Settings file failed to load (malformed): shown in
    /// the dialog; saving then needs a second, informed
    /// click (the long-standing key rule).
    settings_error: Option<String>,
    settings_overwrite_armed: bool,
    /// Last save result shown inside the dialog.
    settings_notice: Option<String>,
    show_settings_dialog: bool,
    /// New-key entry; empty means "keep the stored key".
    settings_key_input: String,
    settings_key_visible: bool,
    // MCP server add form (Settings dialog).
    settings_mcp_name: String,
    settings_mcp_command: String,
    settings_mcp_args: String,
    /// Stop was requested while debugging: `terminate` was sent
    /// to gdb, and the gdb child is killed when this deadline
    /// passes (or as soon as the `terminated`/`exited` event
    /// arrives).
    dap_stop_deadline: Option<Instant>,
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
    // New Project wizard (menu round): step 0 type/name/
    // location, 1 project space, 2 toolchain, 3 summary.
    wizard_step: usize,
    wizard_options: ProjectOptions,
    wizard_first_check: bool,
    /// Detected when the wizard (or Import) opens; `None`
    /// until then. Real command output, never guessed.
    toolchain_report: Option<ToolchainReport>,
    wizard_error: Option<String>,
    // Import Project (menu round).
    import_report: Option<ImportReport>,
    import_create_forms: bool,
    import_git_init: bool,
    import_path: String,
    import_error: Option<String>,
    // Save As path fallback + Quit guard (menu round).
    save_as_path: String,
    show_save_as_fallback: bool,
    show_quit_dialog: bool,
    // Editor undo/redo snapshot stacks (menu round; the
    // pinned editor has no history of its own). Cleared on
    // file switch — history is per active buffer.
    editor_undo: Vec<EditorSnapshot>,
    editor_redo: Vec<EditorSnapshot>,
    /// Coalescing: true while a run of typed characters /
    /// backspaces is being folded into one undo step.
    editor_edit_run: bool,
    // Find bar (menu round).
    find_open: bool,
    find_query: String,
    find_case_sensitive: bool,
    /// Index of the current match within `find_matches` of
    /// the live buffer; clamped whenever matches recompute.
    find_index: usize,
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

    // --- Translation manager (backlog round 7) ---

    /// Load `i18n/translations.ron` (unless there are unsaved
    /// edits to preserve) and merge a fresh scan of the project:
    /// form texts + `tr!`/`t!` literals. A malformed translation
    /// file sets `i18n_error` and blocks Save/Generate — it is
    /// never silently overwritten.
    fn i18n_rescan(&mut self) {
        let Some(project_path) = self.project.as_ref().map(|p| p.path.clone()) else {
            self.i18n_notice =
                Some("No project open — create or open a project first.".to_string());
            return;
        };
        match i18n::load_catalog(&project_path) {
            Ok(loaded) => {
                self.i18n_error = None;
                if !self.i18n_dirty {
                    self.i18n_catalog = loaded;
                }
            }
            Err(msg) => {
                self.log(format!("Translations: {msg}"));
                self.i18n_error = Some(msg);
            }
        }
        let scan = i18n::scan_project(&project_path);
        self.i18n_catalog.merge_scan(&scan.strings);
        let current = self.i18n_catalog.current_entries().count();
        let obsolete = self.i18n_catalog.obsolete_count();
        let mut notice = format!(
            "{} from forms/ + src/ (tr!/t! literals), {} scanned",
            plural(current, "source string", "source strings"),
            plural(scan.files_scanned, "file", "files"),
        );
        if obsolete > 0 {
            notice.push_str(&format!(", {obsolete} obsolete kept at the bottom"));
        }
        if self.i18n_dirty {
            notice.push_str(" — unsaved edits kept");
        }
        if !scan.warnings.is_empty() {
            notice.push_str(&format!(
                ". {}: {}",
                plural(scan.warnings.len(), "warning", "warnings"),
                scan.warnings.join("; ")
            ));
        }
        self.i18n_notice = Some(notice);
    }

    /// Save the table, refusing plainly with no project or a
    /// malformed file on disk. Returns true when written.
    fn i18n_save(&mut self) -> bool {
        let Some(project_path) = self.project.as_ref().map(|p| p.path.clone()) else {
            self.i18n_notice =
                Some("No project open — create or open a project first.".to_string());
            self.log("Translations: no project open — nothing saved.");
            return false;
        };
        // Re-check the file on disk: if it went malformed since
        // the last scan (hand edit), do not overwrite it.
        if let Err(msg) = i18n::load_catalog(&project_path) {
            self.log(format!("Translations: {msg}"));
            self.i18n_error = Some(msg);
            self.bottom_tab = BottomTab::Translations;
            return false;
        }
        self.i18n_error = None;
        match i18n::save_catalog(&project_path, &self.i18n_catalog) {
            Ok(path) => {
                self.i18n_dirty = false;
                self.log(format!("Translations saved: {}", path.display()));
                self.i18n_notice = Some(format!("Saved {}", path.display()));
                if let Some(project) = &self.project {
                    self.tree = project.tree_files();
                }
                true
            }
            Err(msg) => {
                self.log(format!("Translations: {msg}"));
                self.i18n_notice = Some(msg);
                false
            }
        }
    }

    /// Save, then write `src/i18n.rs` (marker-guarded) and say
    /// how to call it.
    fn i18n_generate(&mut self) {
        let Some(project_path) = self.project.as_ref().map(|p| p.path.clone()) else {
            self.i18n_notice =
                Some("No project open — create or open a project first.".to_string());
            self.log("Translations: no project open — nothing generated.");
            self.bottom_tab = BottomTab::Translations;
            return;
        };
        if !self.i18n_save() {
            self.bottom_tab = BottomTab::Translations;
            return;
        }
        match i18n::write_i18n_module(&project_path, &self.i18n_catalog) {
            Ok(path) => {
                self.log(format!(
                    "Generated {} — add `mod i18n;` to src/main.rs (or src/lib.rs), \
                     call i18n::set_language(\"es\") at startup, and mark strings \
                     with tr!(\"Hello\").",
                    path.display()
                ));
                self.i18n_notice = Some(format!(
                    "Generated {} — add `mod i18n;`, call i18n::set_language(..), \
                     use tr!(\"..\")",
                    path.display()
                ));
                if let Some(project) = &self.project {
                    self.tree = project.tree_files();
                }
            }
            Err(msg) => {
                self.log(format!("Translations: {msg}"));
                self.i18n_notice = Some(msg);
            }
        }
        self.bottom_tab = BottomTab::Translations;
    }

    // --- DB manager (backlog round 8) ---

    /// Open (or create) the database at `path`. A failed open
    /// keeps the previously open database — losing a working
    /// connection to a typo'd path would be hostile.
    fn db_open(&mut self, path: PathBuf, create: bool) {
        let empty_file = std::fs::metadata(&path)
            .map(|m| m.len() == 0)
            .unwrap_or(false);
        let result = if create {
            Database::create_new(&path)
        } else {
            Database::open_existing(&path)
        };
        match result {
            Ok(db) => {
                let read_only = db.read_only();
                self.db_mgr.db = Some(db);
                self.db_mgr.path_input = path.display().to_string();
                // Recents persist in settings now (Settings
                // round — they were session-only before the
                // settings store existed).
                if self.settings.remember_db(path.clone()) {
                    if let Err(msg) = self.save_settings_now() {
                        self.log(format!("Database: recent not saved to settings: {msg}"));
                    }
                }
                self.db_mgr.selected = None;
                self.db_mgr.page = None;
                self.db_mgr.selected_row = None;
                self.db_mgr.query_result = None;
                self.db_mgr.confirm = None;
                self.db_mgr.error = None;
                let mut notice = if create {
                    format!("Created {}", path.display())
                } else {
                    format!("Opened {}", path.display())
                };
                if read_only {
                    notice.push_str(" (read-only file — browsing works, writes will refuse)");
                } else if empty_file && !create {
                    notice.push_str(" (empty file, opened as an empty database)");
                }
                self.db_mgr.notice = Some(notice.clone());
                self.log(format!("Database: {notice}"));
                self.db_refresh_schema();
                // Land on the first table so the grid is never a
                // blank stare when there is something to show.
                if self.db_mgr.selected.is_none() {
                    if let Some(first) = self
                        .db_mgr
                        .schema
                        .iter()
                        .find(|t| t.kind == ObjectKind::Table)
                        .map(|t| t.name.clone())
                    {
                        self.db_select_object(first);
                    }
                }
            }
            Err(msg) => {
                self.db_mgr.error = Some(msg.clone());
                self.log(format!("Database: {msg}"));
            }
        }
    }

    /// Re-read the schema; keep the selection when the object
    /// still exists, reload its page either way.
    fn db_refresh_schema(&mut self) {
        let Some(db) = self.db_mgr.db.as_mut() else {
            self.db_mgr.schema.clear();
            return;
        };
        match db.schema() {
            Ok(schema) => {
                self.db_mgr.schema = schema;
                if let Some(selected) = self.db_mgr.selected.clone() {
                    if self.db_mgr.schema.iter().any(|t| t.name == selected) {
                        self.db_load_page();
                    } else {
                        self.db_mgr.selected = None;
                        self.db_mgr.page = None;
                        self.db_mgr.selected_row = None;
                        self.db_mgr.edit_fields.clear();
                    }
                }
            }
            Err(msg) => {
                self.db_mgr.error = Some(msg.clone());
                self.log(format!("Database: {msg}"));
            }
        }
    }

    fn db_select_object(&mut self, name: String) {
        self.db_mgr.selected = Some(name);
        self.db_mgr.offset = 0;
        self.db_mgr.selected_row = None;
        self.db_mgr.confirm = None;
        self.db_load_page();
        self.db_reset_edit_strip(None);
    }

    /// Load the current page of the selected table/view.
    /// Indexes have no grid: selecting one shows its definition
    /// in the notice line instead.
    fn db_load_page(&mut self) {
        let Some(table) = self.db_mgr.selected_table().cloned() else {
            self.db_mgr.page = None;
            return;
        };
        if table.kind == ObjectKind::Index {
            self.db_mgr.page = None;
            self.db_mgr.notice = Some(match &table.sql {
                Some(sql) => format!(
                    "Index on {}: {sql}",
                    table.index_table.as_deref().unwrap_or("?")
                ),
                None => format!(
                    "Index {} on {} (auto-index, no CREATE statement).",
                    table.name,
                    table.index_table.as_deref().unwrap_or("?")
                ),
            });
            return;
        }
        let offset = self.db_mgr.offset;
        let Some(db) = self.db_mgr.db.as_mut() else {
            return;
        };
        match db.table_page(&table, offset) {
            Ok(page) => {
                self.db_mgr.offset = page.offset;
                if let Some(row) = self.db_mgr.selected_row {
                    if row >= page.rows.len() {
                        self.db_mgr.selected_row = None;
                    }
                }
                self.db_mgr.page = Some(page);
            }
            Err(msg) => {
                self.db_mgr.error = Some(msg.clone());
                self.log(format!("Database: {msg}"));
            }
        }
    }

    /// Fill the edit strip from a grid row, or clear it for a
    /// new row (`None`). BLOB and generated columns get an
    /// empty, non-editable field — the view says why.
    fn db_reset_edit_strip(&mut self, row: Option<usize>) {
        let Some(table) = self.db_mgr.selected_table().cloned() else {
            self.db_mgr.edit_fields.clear();
            return;
        };
        let values: Option<Vec<DbValue>> = row.and_then(|i| {
            self.db_mgr
                .page
                .as_ref()
                .and_then(|p| p.rows.get(i).cloned())
        });
        self.db_mgr.edit_fields = table
            .columns
            .iter()
            .enumerate()
            .map(|(i, _)| match values.as_ref().and_then(|v| v.get(i)) {
                Some(value) => DbEditField {
                    text: value.edit_text().unwrap_or_default(),
                    null: value.is_null(),
                },
                None => DbEditField::default(),
            })
            .collect();
    }

    /// Convert the edit strip to (column, value) pairs for the
    /// writable columns. Parse refusals are plain and name the
    /// column; nothing is written when one fails.
    fn db_strip_values(&self) -> Result<Vec<(String, DbValue)>, String> {
        let table = self
            .db_mgr
            .selected_table()
            .ok_or_else(|| "No table selected.".to_string())?;
        let mut out = Vec::new();
        for (i, column) in table.columns.iter().enumerate() {
            if column.generated || column.affinity() == db::Affinity::Blob {
                continue;
            }
            let field = self.db_mgr.edit_fields.get(i).cloned().unwrap_or_default();
            let value = if field.null {
                DbValue::Null
            } else {
                db::parse_cell_input(&field.text, column)?
            };
            out.push((column.name.clone(), value));
        }
        Ok(out)
    }

    fn db_fail(&mut self, msg: String) {
        self.db_mgr.error = Some(msg.clone());
        self.log(format!("Database: {msg}"));
    }

    fn db_succeed(&mut self, msg: String) {
        self.db_mgr.error = None;
        self.db_mgr.notice = Some(msg.clone());
        self.log(format!("Database: {msg}"));
    }

    // --- Icon editor (backlog round 9) ---

    fn icon_fail(&mut self, msg: String) {
        self.icon_ed.error = Some(msg.clone());
        self.log(format!("Icon editor: {msg}"));
    }

    fn icon_succeed(&mut self, msg: String) {
        self.icon_ed.error = None;
        self.icon_ed.notice = Some(msg.clone());
        self.log(format!("Icon editor: {msg}"));
    }

    /// Canvas press: one undo snapshot per stroke/shape/fill.
    /// The eyedropper only reads, so it snapshots nothing.
    fn icon_press(&mut self, x: i32, y: i32) {
        let ed = &mut self.icon_ed;
        match ed.tool {
            IconTool::Eyedropper => {
                if let Some(c) = ed.image.get(x, y) {
                    if c[3] == 0 {
                        ed.notice =
                            Some("That pixel is transparent — colour unchanged.".to_string());
                    } else {
                        ed.colour = c;
                        ed.hex_input = format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
                        ed.tool = IconTool::Pencil;
                        ed.error = None;
                    }
                }
            }
            IconTool::Pencil | IconTool::Eraser => {
                ed.snapshot();
                let colour = ed.paint_colour();
                ed.image.set(x, y, colour);
                ed.stroke_last = Some((x, y));
                ed.previews_dirty = true;
            }
            IconTool::Fill => {
                ed.snapshot();
                let colour = ed.paint_colour();
                ed.image.flood_fill(x, y, colour);
                ed.previews_dirty = true;
            }
            IconTool::Line | IconTool::Rect | IconTool::Ellipse => {
                ed.shape_drag = Some(((x, y), (x, y)));
            }
        }
    }

    fn icon_drag(&mut self, x: i32, y: i32) {
        let ed = &mut self.icon_ed;
        match ed.tool {
            IconTool::Pencil | IconTool::Eraser => {
                if let Some((lx, ly)) = ed.stroke_last {
                    let colour = ed.paint_colour();
                    ed.image.draw_line(lx, ly, x, y, colour);
                    ed.stroke_last = Some((x, y));
                    ed.previews_dirty = true;
                }
            }
            IconTool::Line | IconTool::Rect | IconTool::Ellipse => {
                if let Some((start, _)) = ed.shape_drag {
                    ed.shape_drag = Some((start, (x, y)));
                }
            }
            IconTool::Fill | IconTool::Eyedropper => {}
        }
    }

    fn icon_release(&mut self) {
        let ed = &mut self.icon_ed;
        ed.stroke_last = None;
        if let Some(((x0, y0), (x1, y1))) = ed.shape_drag.take() {
            ed.snapshot();
            let colour = ed.paint_colour();
            match ed.tool {
                IconTool::Line => ed.image.draw_line(x0, y0, x1, y1, colour),
                IconTool::Rect => ed.image.draw_rect(x0, y0, x1, y1, colour, ed.filled),
                IconTool::Ellipse => ed.image.draw_ellipse(x0, y0, x1, y1, colour, ed.filled),
                _ => {}
            }
            ed.previews_dirty = true;
        }
    }

    /// Open a PNG onto the canvas. A failed open keeps the
    /// current canvas — losing work to a typo'd path would be
    /// hostile.
    fn icon_open(&mut self, path: PathBuf) {
        match IconImage::load_png(&path) {
            Ok(image) => {
                let size = image.size();
                let ed = &mut self.icon_ed;
                ed.image = image;
                ed.undo.clear();
                ed.redo.clear();
                ed.shape_drag = None;
                ed.stroke_last = None;
                ed.path_input = path.display().to_string();
                ed.cell_px = (512.0 / size as f32).clamp(1.0, 32.0);
                ed.previews_dirty = true;
                self.icon_succeed(format!("Opened {} ({size}x{size})", path.display()));
            }
            Err(msg) => self.icon_fail(msg),
        }
    }

    /// Refresh the cached standard-size previews when the
    /// canvas changed. Called from the view's data path via
    /// `icon_previews` — no, views take &self; the Poll tick
    /// calls this instead, so previews lag at most 100 ms.
    fn icon_refresh_previews(&mut self) {
        if !self.icon_ed.previews_dirty {
            return;
        }
        self.icon_ed.previews_dirty = false;
        self.icon_ed.previews = ICON_SIZES
            .iter()
            .map(|&size| {
                let small = self.icon_ed.image.resized(size);
                let mut raw = Vec::with_capacity(small.pixels().len() * 4);
                for p in small.pixels() {
                    raw.extend_from_slice(p);
                }
                (
                    size,
                    cosmic::iced::widget::image::Handle::from_rgba(size, size, raw),
                )
            })
            .collect();
    }

    /// Start AI generation on a worker thread. Refuses plainly
    /// when unconfigured — the Generate area already says what
    /// is missing; this is the same refusal if reached anyway.
    fn icon_generate(&mut self) {
        if self.icon_ed.generating {
            return;
        }
        if let Err(msg) = icon::generation_request(&self.settings, &self.icon_ed.prompt) {
            self.icon_fail(msg);
            return;
        }
        let settings = self.settings.clone();
        let prompt = self.icon_ed.prompt.clone();
        let master = self.icon_ed.image.size();
        let (tx, rx) = std::sync::mpsc::channel::<Result<IconImage, String>>();
        self.icon_ed.rx = Some(rx);
        self.icon_ed.generating = true;
        self.icon_ed.error = None;
        self.icon_ed.notice = Some(format!(
            "Generating with {} ({})… this can take a minute.",
            settings.model.trim(),
            settings.base_url.trim()
        ));
        self.log("Icon editor: AI generation started.");
        std::thread::spawn(move || {
            let _ = tx.send(icon::generate_icon(&settings, &prompt, master));
        });
    }

    /// Drain the AI generation worker (Poll tick).
    fn drain_icon(&mut self) {
        self.icon_refresh_previews();
        let Some(rx) = &self.icon_ed.rx else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(image)) => {
                self.icon_ed.rx = None;
                self.icon_ed.generating = false;
                self.icon_ed.snapshot();
                self.icon_ed.image = image;
                self.icon_ed.previews_dirty = true;
                self.icon_succeed("AI icon generated — touch it up, then Export set.".to_string());
            }
            Ok(Err(msg)) => {
                self.icon_ed.rx = None;
                self.icon_ed.generating = false;
                self.icon_fail(msg);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.icon_ed.rx = None;
                self.icon_ed.generating = false;
                self.icon_fail("AI generation worker stopped unexpectedly.".to_string());
            }
        }
    }

    // --- AI coding assistant (MCP both ways) ---

    /// Context pieces the next message will carry, per the
    /// panel toggles. Single source for the preview line and
    /// the actual send, so what is shown is what is sent.
    fn ai_context_pieces(&self) -> Vec<ContextPiece> {
        let mut pieces = Vec::new();
        if self.ai_panel.include_file {
            if let Some(path) = &self.editor_path {
                let label = format!(
                    "Open file: {}{}",
                    self.relative_display(path)
                        .unwrap_or_else(|| path.display().to_string()),
                    if self.editor_dirty {
                        " (modified, unsaved)"
                    } else {
                        ""
                    }
                );
                let text = self.editor.text();
                let body = if text.chars().count() > 60_000 {
                    let cut: String = text.chars().take(60_000).collect();
                    format!("{cut}\n… [file truncated at 60000 characters for context]")
                } else {
                    text
                };
                pieces.push(ContextPiece { label, body });
            }
        }
        if self.ai_panel.include_selection {
            if let Some(selection) = self.editor.selection() {
                if !selection.trim().is_empty() {
                    let body = if selection.chars().count() > 20_000 {
                        let cut: String = selection.chars().take(20_000).collect();
                        format!("{cut}\n… [selection truncated at 20000 characters]")
                    } else {
                        selection
                    };
                    pieces.push(ContextPiece {
                        label: "Selected code".to_string(),
                        body,
                    });
                }
            }
        }
        if self.ai_panel.include_diagnostics && !self.lsp_diagnostics.is_empty() {
            let lines: Vec<String> = self
                .lsp_diagnostics
                .iter()
                .take(50)
                .map(|d| {
                    let level = match d.severity {
                        1 => "error",
                        2 => "warning",
                        3 => "information",
                        _ => "hint",
                    };
                    format!(
                        "{level}: {}:{}:{}: {}",
                        self.relative_display(&d.file)
                            .unwrap_or_else(|| d.file.display().to_string()),
                        d.line,
                        d.col,
                        d.message
                    )
                })
                .collect();
            pieces.push(ContextPiece {
                label: format!(
                    "Diagnostics ({}{})",
                    self.lsp_diagnostics.len(),
                    if self.lsp_diagnostics.len() > 50 {
                        ", first 50 shown"
                    } else {
                        ""
                    }
                ),
                body: lines.join("\n"),
            });
        }
        pieces
    }

    /// Start one chat turn on a worker thread. Refuses plainly
    /// when unconfigured (the panel already says what is
    /// missing; this is the same refusal if reached anyway).
    /// `display` is what the transcript shows as the user's
    /// message; `user_text` is what the model is asked.
    fn ai_send_turn(&mut self, kind: AiActionKind, display: String, user_text: String) {
        if self.ai_panel.busy {
            return;
        }
        let settings = self.settings.clone();
        if let Some(missing) = settings.chat_missing() {
            self.ai_panel.error = Some(format!(
                "AI coding assistant is not set up: {missing}. Add it in Settings \
                 (the gear button, bottom of the icon rail; stored in {}, never \
                 in the project).",
                self.settings_path.display()
            ));
            return;
        }
        self.ai_panel.error = None;
        self.ai_panel.notice = None;
        self.ai_panel.pending_action = kind;
        self.ai_panel.entries.push(AiEntry::User(display));
        self.ai_panel.history.push(ChatMessage::user(user_text));

        // System + context prefix, assembled fresh per send;
        // history is capped at the last 40 messages so a long
        // session cannot grow the request without bound.
        let mut prefix = vec![ChatMessage::system(ai::SYSTEM_PROMPT)];
        if let Some(context) = ai::context_message(&self.ai_context_pieces()) {
            prefix.push(context);
        }
        let prefix_len = prefix.len();
        let history_tail: Vec<ChatMessage> = self
            .ai_panel
            .history
            .iter()
            .skip(self.ai_panel.history.len().saturating_sub(40))
            .cloned()
            .collect();
        let mut messages = prefix;
        messages.extend(history_tail);

        let tools: Vec<ToolDef> = self
            .ai_panel
            .mcp_connected
            .iter()
            .flat_map(|(name, tools)| ai::tool_defs(name, tools))
            .collect();
        let clients = Arc::clone(&self.ai_panel.mcp_clients);
        let (tx, rx) = std::sync::mpsc::channel::<AiEvent>();
        self.ai_panel.rx = Some(rx);
        self.ai_panel.busy = true;
        std::thread::spawn(move || {
            let tx_events = tx.clone();
            let tx_disconnect = tx.clone();
            let result = ai::run_chat_turn(
                &mut messages,
                &tools,
                &mut |msgs, tool_defs| ai::send_chat(&settings, msgs, tool_defs),
                &mut |def, call| {
                    let arguments: serde_json::Value = match serde_json::from_str(&call.arguments) {
                        Ok(value) => value,
                        Err(e) => {
                            return ToolOutcome {
                                text: format!("error: tool arguments are not valid JSON ({e})"),
                                is_error: true,
                            };
                        }
                    };
                    let mut guard = match clients.lock() {
                        Ok(guard) => guard,
                        Err(_) => {
                            return ToolOutcome {
                                text: "error: MCP client registry is unavailable".to_string(),
                                is_error: true,
                            };
                        }
                    };
                    let Some(client) = guard.get_mut(&def.server) else {
                        return ToolOutcome {
                            text: format!("error: MCP server \"{}\" is not connected", def.server),
                            is_error: true,
                        };
                    };
                    match client.call_tool(&def.tool, arguments) {
                        Ok(result) => ToolOutcome {
                            text: result.text,
                            is_error: result.is_error,
                        },
                        Err(message) => {
                            // Transport failure: the connection
                            // is dead. Drop it and tell the
                            // panel; the model gets the error
                            // as the tool result and chat goes on.
                            guard.remove(&def.server);
                            let _ = tx_disconnect.send(AiEvent::McpConnectFailed {
                                name: def.server.clone(),
                                message: format!("disconnected: {message}"),
                            });
                            ToolOutcome {
                                text: format!("error: {message}"),
                                is_error: true,
                            }
                        }
                    }
                },
                &mut |event| {
                    let _ = tx_events.send(AiEvent::Turn(event));
                },
            );
            let _ = tx.send(match result {
                Ok(text) => AiEvent::Done {
                    history: messages.split_off(prefix_len),
                    text,
                },
                Err(message) => AiEvent::Failed(message),
            });
        });
    }

    /// Drain the AI worker (Poll tick): tool-call entries as
    /// they happen, then the final reply / failure / MCP
    /// connect results.
    fn drain_ai(&mut self) {
        let mut events: Vec<AiEvent> = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = &self.ai_panel.rx {
            loop {
                match rx.try_recv() {
                    Ok(event) => events.push(event),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        // MCP connect results ride their own receivers.
        let mut still_open: Vec<Receiver<AiEvent>> = Vec::new();
        for rx in self.ai_panel.mcp_rxs.drain(..) {
            let mut open = true;
            loop {
                match rx.try_recv() {
                    Ok(event) => events.push(event),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        open = false;
                        break;
                    }
                }
            }
            if open {
                still_open.push(rx);
            }
        }
        self.ai_panel.mcp_rxs = still_open;
        for event in events {
            match event {
                AiEvent::Turn(TurnEvent::ToolStarted {
                    server,
                    tool,
                    args_summary,
                }) => {
                    self.ai_panel.entries.push(AiEntry::Tool {
                        server,
                        tool,
                        args_summary,
                        result: None,
                    });
                }
                AiEvent::Turn(TurnEvent::ToolFinished {
                    server,
                    tool,
                    result_summary,
                    is_error,
                }) => {
                    if let Some(AiEntry::Tool { result, .. }) =
                        self.ai_panel.entries.iter_mut().rev().find(|entry| {
                            matches!(entry, AiEntry::Tool { server: s, tool: t, result: None, .. }
                                if *s == server && *t == tool)
                        })
                    {
                        *result = Some((result_summary, is_error));
                    }
                }
                AiEvent::Done { history, text } => {
                    self.ai_panel.busy = false;
                    self.ai_panel.rx = None;
                    self.ai_panel.history = history;
                    if !text.trim().is_empty() {
                        self.ai_panel.entries.push(AiEntry::Assistant(text.clone()));
                    }
                    let kind = self.ai_panel.pending_action;
                    self.ai_panel.pending_action = AiActionKind::Chat;
                    if matches!(kind, AiActionKind::Fix | AiActionKind::Generate) {
                        match (
                            self.ai_panel.pending_target.take(),
                            ai::proposed_replacement(&text),
                        ) {
                            (Some((path, old_text)), Some(new_text)) => {
                                if new_text == old_text.trim_end_matches('\n')
                                    || new_text == old_text
                                {
                                    self.ai_panel.notice = Some(
                                        "The model proposed no change to the file.".to_string(),
                                    );
                                } else {
                                    self.ai_panel.proposed = Some(AiProposedEdit {
                                        path,
                                        old_text,
                                        new_text,
                                    });
                                    self.ai_panel.notice = Some(
                                        "Proposed edit below — Apply writes it through \
                                         the editor (undoable), Reject discards it."
                                            .to_string(),
                                    );
                                }
                            }
                            (Some(_), None) => {
                                self.ai_panel.error = Some(
                                    "The model returned no code block, so there is \
                                     no proposed edit to apply."
                                        .to_string(),
                                );
                            }
                            (None, _) => {}
                        }
                    } else {
                        self.ai_panel.pending_target = None;
                    }
                }
                AiEvent::Failed(message) => {
                    self.ai_panel.busy = false;
                    self.ai_panel.rx = None;
                    self.ai_panel.pending_action = AiActionKind::Chat;
                    self.ai_panel.pending_target = None;
                    self.ai_panel.entries.push(AiEntry::Error(message));
                }
                AiEvent::McpConnected {
                    name,
                    server_name,
                    tools,
                } => {
                    self.ai_panel.mcp_connecting.remove(&name);
                    let count = tools.len();
                    self.ai_panel.mcp_connected.insert(name.clone(), tools);
                    self.ai_panel.notice = Some(format!(
                        "MCP server \"{name}\" connected ({server_name}, {}). \
                         Its tools are offered to the model; every call shows here.",
                        plural(count, "tool", "tools")
                    ));
                }
                AiEvent::McpConnectFailed { name, message } => {
                    self.ai_panel.mcp_connecting.remove(&name);
                    self.ai_panel.mcp_connected.remove(&name);
                    self.ai_panel.error = Some(format!("MCP server \"{name}\": {message}"));
                }
            }
        }
        if disconnected && self.ai_panel.busy {
            self.ai_panel.busy = false;
            self.ai_panel.rx = None;
            self.ai_panel.pending_action = AiActionKind::Chat;
            self.ai_panel.pending_target = None;
            self.ai_panel.entries.push(AiEntry::Error(
                "AI worker stopped unexpectedly.".to_string(),
            ));
        }
    }

    /// Apply the proposed edit through the editor, so editor
    /// undo covers it. Refuses plainly when the file changed
    /// since the proposal was made.
    fn ai_apply_edit(&mut self) {
        let Some(proposed) = self.ai_panel.proposed.clone() else {
            return;
        };
        if self.editor_path.as_ref() != Some(&proposed.path) {
            self.ai_panel.error = Some(format!(
                "The proposed edit is for {}, which is not the open file — \
                 open it first, then Apply.",
                proposed.path.display()
            ));
            return;
        }
        if self.editor.text() != proposed.old_text {
            self.ai_panel.error = Some(
                "The file changed since this edit was proposed — refusing to \
                 overwrite newer edits. Reject it and ask again."
                    .to_string(),
            );
            return;
        }
        self.editor_push_undo(false);
        self.editor.perform(EditorAction::SelectAll);
        self.editor
            .perform(EditorAction::Edit(EditorEdit::Paste(Arc::new(
                proposed.new_text.clone(),
            ))));
        self.editor_dirty = true;
        self.outline_dirty = true;
        self.ai_panel.proposed = None;
        self.ai_panel.error = None;
        self.show_code_pane();
        self.explorer_collapsed = false;
        self.log(format!(
            "AI proposed edit applied to {} (unsaved — Save writes it).",
            proposed.path.display()
        ));
    }

    /// Insert a code block from an assistant entry at the
    /// editor cursor (explicit click only).
    fn ai_insert_block(&mut self, entry_index: usize, block_index: usize) {
        let block = match self.ai_panel.entries.get(entry_index) {
            Some(AiEntry::Assistant(text)) => {
                ai::extract_code_blocks(text).into_iter().nth(block_index)
            }
            _ => None,
        };
        let Some(block) = block else {
            return;
        };
        if self.editor_path.is_none() {
            self.ai_panel.error =
                Some("Open a code file first — Insert puts the block at its cursor.".to_string());
            return;
        }
        self.editor
            .perform(EditorAction::Edit(EditorEdit::Paste(Arc::new(block))));
        self.editor_dirty = true;
        self.outline_dirty = true;
        self.show_code_pane();
        self.explorer_collapsed = false;
        self.log("AI code block inserted at the cursor (unsaved).");
    }

    // --- Settings (gear dialog) ---

    /// Active theme palette for app-painted surfaces.
    fn palette(&self) -> ThemePalette {
        self.settings.theme.palette()
    }

    /// Write settings to disk, honouring the malformed-file
    /// guard: while `settings_error` is set this refuses, so
    /// no code path silently overwrites a malformed file.
    /// The explicit Save/Close path is the only way past it
    /// (second informed click, `settings_save`).
    fn save_settings_now(&mut self) -> Result<(), String> {
        if self.settings_error.is_some() {
            return Err(
                "the settings file on disk is malformed — open Settings (gear \
                 button) and click Save settings twice to overwrite it"
                    .to_string(),
            );
        }
        settings::save_settings_to(&self.settings_path.clone(), &self.settings)
    }

    /// Persist an immediate change (theme, font size, tab
    /// width, toggles). The change is already applied live;
    /// a malformed/unwritable file is reported in the dialog
    /// and the console, never silently dropped.
    fn persist_settings_change(&mut self) {
        match self.save_settings_now() {
            Ok(()) => {}
            Err(msg) => {
                let note = format!("Applied now, but not saved: {msg}");
                self.settings_notice = Some(note.clone());
                self.log(format!("Settings: {note}"));
            }
        }
    }

    /// Explicit Save (dialog button / Close): applies a
    /// typed replacement key, then writes the file. With a
    /// malformed file on disk the first click only arms the
    /// overwrite and explains; the second informed click
    /// writes. Returns true when written.
    fn settings_save(&mut self) -> bool {
        if self.settings_error.is_some() && !self.settings_overwrite_armed {
            self.settings_overwrite_armed = true;
            self.settings_notice = Some(
                "The settings file on disk is malformed (see above). Click \
                 Save settings again to overwrite it with these values, or \
                 Close without saving to leave it alone."
                    .to_string(),
            );
            return false;
        }
        if !self.settings_key_input.trim().is_empty() {
            self.settings.api_key = self.settings_key_input.trim().to_string();
        }
        let path = self.settings_path.clone();
        match settings::save_settings_to(&path, &self.settings) {
            Ok(()) => {
                self.settings_key_input.clear();
                self.settings_error = None;
                self.settings_overwrite_armed = false;
                self.settings_notice = Some(format!(
                    "Settings saved to {} (key {}).",
                    path.display(),
                    self.settings.masked_key()
                ));
                true
            }
            Err(msg) => {
                self.settings_notice = Some(msg);
                false
            }
        }
    }

    /// Add the MCP server in the Settings form (saved at
    /// once; rolled back when the file cannot be written).
    fn settings_mcp_add(&mut self) {
        let config = McpServerConfig {
            name: self.settings_mcp_name.trim().to_string(),
            command: self.settings_mcp_command.trim().to_string(),
            args: mcp::split_command_args(&self.settings_mcp_args),
        };
        if let Err(msg) = config.validate() {
            self.settings_notice = Some(msg);
            return;
        }
        if self
            .settings
            .mcp_servers
            .iter()
            .any(|s| s.name == config.name)
        {
            self.settings_notice = Some(format!(
                "An MCP server named \"{}\" already exists.",
                config.name
            ));
            return;
        }
        self.settings.mcp_servers.push(config.clone());
        match self.save_settings_now() {
            Ok(()) => {
                self.settings_mcp_name.clear();
                self.settings_mcp_command.clear();
                self.settings_mcp_args.clear();
                self.settings_notice = Some(format!(
                    "MCP server \"{}\" added — Connect it from the AI panel.",
                    config.name
                ));
            }
            Err(msg) => {
                self.settings.mcp_servers.retain(|s| s.name != config.name);
                self.settings_notice = Some(msg);
            }
        }
    }

    /// Remove a configured MCP server from Settings
    /// (disconnects first; rolled back when the file cannot
    /// be written, so the list never lies about disk).
    fn settings_mcp_remove(&mut self, name: &str) {
        self.ai_mcp_disconnect(name);
        let before = self.settings.mcp_servers.clone();
        self.settings.mcp_servers.retain(|s| s.name != name);
        match self.save_settings_now() {
            Ok(()) => {
                self.settings_notice = Some(format!("MCP server \"{name}\" removed."));
            }
            Err(msg) => {
                self.settings.mcp_servers = before;
                self.settings_notice = Some(msg);
            }
        }
    }

    /// Tab in the code editor (Settings tab width): accept
    /// the completion when the panel is open, else insert
    /// spaces up to the next tab stop. With a selection,
    /// indent every touched line by one tab width. This
    /// controls what Tab *inserts*; it cannot change how
    /// pre-existing literal tab characters render — the
    /// pinned editor does not expose cosmic-text's
    /// `set_tab_width` — and it never rewrites existing
    /// indentation.
    fn editor_tab(&mut self) -> Task<Message> {
        if self.completion_open {
            let selected = self.completion_selected;
            return self.completion_accept(selected);
        }
        self.editor_push_undo(false);
        let width = self.settings.tab_width as usize;
        let cursor = self.editor.cursor();
        let text = self.editor.text();
        let lines: Vec<&str> = text.split('\n').collect();
        match cursor.selection {
            Some(anchor) if anchor.line != cursor.position.line => {
                let first = anchor.line.min(cursor.position.line);
                let last = anchor.line.max(cursor.position.line);
                let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
                for line in out.iter_mut().take(last + 1).skip(first) {
                    *line = format!("{}{line}", " ".repeat(width));
                }
                self.replace_editor_text(
                    out.join("\n"),
                    cursor.position.line,
                    cursor.position.column + width,
                );
            }
            _ => {
                let column = cursor.position.column;
                let spaces = width - (column % width);
                self.editor
                    .perform(EditorAction::Edit(EditorEdit::Paste(Arc::new(
                        " ".repeat(spaces),
                    ))));
                self.editor_dirty = true;
                self.outline_dirty = true;
            }
        }
        Task::none()
    }

    /// Shift+Tab: remove up to one tab width of leading
    /// spaces from the cursor line (or every selected line).
    /// A leading literal tab counts as one tab width.
    fn editor_unindent(&mut self) {
        self.editor_push_undo(false);
        let width = self.settings.tab_width as usize;
        let cursor = self.editor.cursor();
        let text = self.editor.text();
        let mut lines: Vec<String> = text.split('\n').map(|l| l.to_string()).collect();
        let (first, last) = match cursor.selection {
            Some(anchor) => (
                anchor.line.min(cursor.position.line),
                anchor.line.max(cursor.position.line),
            ),
            None => (cursor.position.line, cursor.position.line),
        };
        let mut removed_on_cursor_line = 0usize;
        for (i, line) in lines.iter_mut().enumerate().take(last + 1).skip(first) {
            let removed = if line.starts_with('\t') {
                line.remove(0);
                width
            } else {
                let n = line.chars().take_while(|c| *c == ' ').take(width).count();
                line.drain(..n);
                n
            };
            if i == cursor.position.line {
                removed_on_cursor_line = removed;
            }
        }
        let column = cursor
            .position
            .column
            .saturating_sub(removed_on_cursor_line);
        self.replace_editor_text(lines.join("\n"), cursor.position.line, column);
    }

    /// Replace the whole editor buffer (indent/unindent of
    /// selected lines) and put the cursor back. One Paste
    /// edit, so the editor's own undo treats it as one step
    /// as far as the pinned editor allows.
    fn replace_editor_text(&mut self, text: String, line: usize, column: usize) {
        self.editor.perform(EditorAction::SelectAll);
        self.editor
            .perform(EditorAction::Edit(EditorEdit::Paste(Arc::new(text))));
        self.editor.move_to(cosmic::widget::text_editor::Cursor {
            position: cosmic::widget::text_editor::Position { line, column },
            selection: None,
        });
        self.editor_dirty = true;
        self.outline_dirty = true;
    }

    fn ai_mcp_disconnect(&mut self, name: &str) {
        if let Ok(mut guard) = self.ai_panel.mcp_clients.lock() {
            if let Some(mut client) = guard.remove(name) {
                client.shutdown();
            }
        }
        self.ai_panel.mcp_connected.remove(name);
        self.ai_panel.mcp_connecting.remove(name);
    }

    fn ai_mcp_connect(&mut self, name: &str) {
        if self.ai_panel.mcp_connected.contains_key(name)
            || self.ai_panel.mcp_connecting.contains(name)
        {
            return;
        }
        let Some(config) = self
            .settings
            .mcp_servers
            .iter()
            .find(|s| s.name == name)
            .cloned()
        else {
            self.ai_panel.error = Some(format!("No MCP server named \"{name}\" is configured."));
            return;
        };
        self.ai_panel.mcp_connecting.insert(name.to_string());
        self.ai_panel.error = None;
        let clients = Arc::clone(&self.ai_panel.mcp_clients);
        let (tx, rx) = std::sync::mpsc::channel::<AiEvent>();
        self.ai_panel.mcp_rxs.push(rx);
        std::thread::spawn(move || {
            let event = match McpClient::connect(&config) {
                Ok(client) => {
                    let server_name = client.server_name.clone();
                    let tools = client.tools.clone();
                    match clients.lock() {
                        Ok(mut guard) => {
                            guard.insert(config.name.clone(), client);
                            AiEvent::McpConnected {
                                name: config.name.clone(),
                                server_name,
                                tools,
                            }
                        }
                        Err(_) => AiEvent::McpConnectFailed {
                            name: config.name.clone(),
                            message: "client registry unavailable".to_string(),
                        },
                    }
                }
                Err(message) => AiEvent::McpConnectFailed {
                    name: config.name.clone(),
                    message,
                },
            };
            let _ = tx.send(event);
        });
    }

    // --- Git panel (backlog round 3) ---

    /// Run one git operation on a worker thread; the result
    /// (fresh status snapshot, or the error) comes back on
    /// `git_rx` and is drained on the Poll tick, so the editor
    /// never waits on git ("fast loop first"). One operation at
    /// a time: while busy, further requests are ignored (the
    /// panel shows "Working…").
    fn git_spawn(&mut self, op: GitOp) {
        if self.git_busy {
            return;
        }
        let project_path = self.project.as_ref().map(|p| p.path.clone());
        if project_path.is_none() && !matches!(op, GitOp::Clone { .. }) {
            self.git_status = None;
            self.git_error = Some("Open a project first — or clone one.".to_string());
            return;
        }
        self.git_mgr.push_output(format!("$ {}", op.describe()));
        let refresh_diff = self.git_mgr.selected.clone();
        let (tx, rx) = std::sync::mpsc::channel::<GitEvent>();
        self.git_rx = Some(rx);
        self.git_busy = true;
        std::thread::spawn(move || {
            let committed = matches!(op, GitOp::Commit { .. });
            let tx_out = tx.clone();
            let mut on_line = move |line: String| {
                let _ = tx_out.send(GitEvent::Output(line));
            };
            let mut cloned: Option<PathBuf> = None;
            let result = (|| -> Result<GitData, GitError> {
                let Some(git_bin) = git::find_git() else {
                    return Err(GitError::GitMissing);
                };
                let dir = project_path.clone().unwrap_or_default();
                let mut summary: Option<String> = None;
                let mut diff: Option<(String, Vec<DiffFile>)> = None;
                let mut blame: Option<(String, Vec<BlameLine>)> = None;
                let mut file_history: Option<(String, Vec<CommitInfo>)> = None;
                let mut snap_dir = dir.clone();
                match &op {
                    GitOp::Refresh => {}
                    GitOp::Stage(paths) => git::stage(&git_bin, &dir, paths)?,
                    GitOp::Unstage(paths) => git::unstage(&git_bin, &dir, paths)?,
                    GitOp::StageAll => git::stage_all(&git_bin, &dir)?,
                    GitOp::UnstageAll => git::unstage_all(&git_bin, &dir)?,
                    GitOp::Commit {
                        message,
                        amend,
                        push,
                    } => {
                        let mut text = if *amend {
                            git::commit_amend(&git_bin, &dir, message)?
                        } else {
                            git::commit(&git_bin, &dir, message)?
                        };
                        if *push {
                            let pushed = git::push(&git_bin, &dir, &mut on_line)?;
                            text.push('\n');
                            text.push_str(&pushed);
                        }
                        summary = Some(text);
                    }
                    GitOp::Fetch => summary = Some(git::fetch(&git_bin, &dir, &mut on_line)?),
                    GitOp::Pull => summary = Some(git::pull(&git_bin, &dir, &mut on_line)?),
                    GitOp::Push => summary = Some(git::push(&git_bin, &dir, &mut on_line)?),
                    GitOp::Sync => summary = Some(git::sync(&git_bin, &dir, &mut on_line)?),
                    GitOp::Clone {
                        url,
                        dest,
                        shallow,
                        submodules,
                    } => {
                        summary = Some(git::clone_repo(
                            &git_bin,
                            url,
                            dest,
                            *shallow,
                            *submodules,
                            &mut on_line,
                        )?);
                        cloned = Some(dest.clone());
                        snap_dir = dest.clone();
                    }
                    GitOp::ShowDiff { path, staged } => {
                        let raw = git::diff_text(&git_bin, &dir, path, *staged)?;
                        let title = if *staged {
                            format!("{path} (staged)")
                        } else {
                            path.clone()
                        };
                        diff = Some((title, git::parse_unified_diff(&raw)));
                    }
                    GitOp::ShowCommit { hash, title } => {
                        let raw = git::commit_diff_text(&git_bin, &dir, hash)?;
                        diff = Some((title.clone(), git::parse_unified_diff(&raw)));
                    }
                    GitOp::Checkout(name) => summary = Some(git::checkout(&git_bin, &dir, name)?),
                    GitOp::CreateBranch(name) => {
                        summary = Some(git::create_branch(&git_bin, &dir, name)?)
                    }
                    GitOp::DeleteBranch(name, force) => {
                        summary = Some(git::delete_branch(&git_bin, &dir, name, *force)?)
                    }
                    GitOp::StashPush(message) => {
                        summary = Some(git::stash_push(&git_bin, &dir, message)?)
                    }
                    GitOp::StashPop(i) => summary = Some(git::stash_pop(&git_bin, &dir, *i)?),
                    GitOp::StashApply(i) => summary = Some(git::stash_apply(&git_bin, &dir, *i)?),
                    GitOp::StashDrop(i) => summary = Some(git::stash_drop(&git_bin, &dir, *i)?),
                    GitOp::RemoteAdd(name, url) => {
                        summary = Some(git::remote_add(&git_bin, &dir, name, url)?)
                    }
                    GitOp::RemoteRemove(name) => {
                        summary = Some(git::remote_remove(&git_bin, &dir, name)?)
                    }
                    GitOp::Discard { path, untracked } => {
                        summary = Some(git::discard_file(&git_bin, &dir, path, *untracked)?)
                    }
                    GitOp::ApplyPatch {
                        patch,
                        cached,
                        reverse,
                        ..
                    } => {
                        git::apply_patch(&git_bin, &dir, patch, *cached, *reverse)?;
                    }
                    GitOp::Blame(path) => {
                        blame = Some((path.clone(), git::blame(&git_bin, &dir, path)?));
                    }
                    GitOp::FileHistory(path) => {
                        file_history =
                            Some((path.clone(), git::log(&git_bin, &dir, 50, Some(path))?));
                    }
                }
                let snapshot = git::snapshot(&git_bin, &snap_dir)?;
                // Keep the centre diff honest after stage /
                // discard / commit: re-read the selected file's
                // diff against the new state.
                if diff.is_none() {
                    if let Some((path, staged)) = &refresh_diff {
                        if let Ok(raw) = git::diff_text(&git_bin, &snap_dir, path, *staged) {
                            let title = if *staged {
                                format!("{path} (staged)")
                            } else {
                                path.clone()
                            };
                            diff = Some((title, git::parse_unified_diff(&raw)));
                        }
                    }
                }
                Ok(GitData {
                    snapshot,
                    summary,
                    diff,
                    blame,
                    file_history,
                })
            })();
            let _ = tx.send(GitEvent::Done(Box::new(GitOutcome {
                committed,
                cloned,
                result,
            })));
        });
    }

    fn git_refresh(&mut self) {
        self.git_spawn(GitOp::Refresh);
    }

    /// Commit (mockup commit box): validate first — plain
    /// refusal in the panel, git never runs, nothing staged
    /// implicitly. Amend and Commit & Push share the path.
    fn git_commit(&mut self, push: bool) {
        let staged = self
            .git_status
            .as_ref()
            .map(|s| s.staged().len())
            .unwrap_or(0);
        let valid = if self.git_mgr.amend {
            git::validate_amend(staged, &self.git_message)
        } else {
            git::validate_commit(staged, &self.git_message)
        };
        match valid {
            Ok(()) => {
                self.git_notice = None;
                let message = self.git_message.trim().to_string();
                self.git_spawn(GitOp::Commit {
                    message,
                    amend: self.git_mgr.amend,
                    push,
                });
            }
            Err(why) => {
                self.git_notice = Some(why);
            }
        }
    }

    /// The one-hunk patch for the diff centre's file/hunk
    /// indices, or None when the indices are stale.
    fn git_hunk_patch(&self, file_idx: usize, hunk_idx: usize) -> Option<String> {
        let file = self.git_mgr.diff_files.get(file_idx)?;
        let hunk = file.hunks.get(hunk_idx)?;
        Some(git::build_hunk_patch(file, hunk))
    }

    /// Drain the git worker on the Poll tick: streamed output
    /// lines land in the Git Output transcript as they arrive;
    /// the final outcome replaces every manager column at once.
    /// Returns a Task when a clone finished and its project
    /// should open.
    fn drain_git(&mut self) -> Option<Task<Message>> {
        let mut events = Vec::new();
        if let Some(rx) = &self.git_rx {
            while let Ok(event) = rx.try_recv() {
                events.push(event);
            }
        }
        let mut task = None;
        for event in events {
            match event {
                GitEvent::Output(line) => self.git_mgr.push_output(line),
                GitEvent::Done(outcome) => {
                    self.git_busy = false;
                    self.git_rx = None;
                    match outcome.result {
                        Ok(data) => {
                            self.git_status = Some(data.snapshot.status);
                            self.git_mgr.branches = data.snapshot.branches;
                            self.git_mgr.tags = data.snapshot.tags;
                            self.git_mgr.log = data.snapshot.log;
                            self.git_mgr.stashes = data.snapshot.stashes;
                            self.git_mgr.remotes = data.snapshot.remotes;
                            self.git_mgr.staged_stats = data.snapshot.staged_stats;
                            self.git_mgr.unstaged_stats = data.snapshot.unstaged_stats;
                            self.git_mgr.untracked_stats = data.snapshot.untracked_stats;
                            self.git_mgr.author = data.snapshot.author;
                            self.git_error = None;
                            if let Some((title, files)) = data.diff {
                                self.git_mgr.diff_title = title;
                                self.git_mgr.diff_files = files;
                            }
                            if let Some((path, lines)) = data.blame {
                                self.git_mgr.blame_path = Some(path);
                                self.git_mgr.blame = lines;
                            }
                            if let Some((path, commits)) = data.file_history {
                                self.git_mgr.file_history_path = Some(path);
                                self.git_mgr.file_history = commits;
                            }
                            if outcome.committed {
                                self.git_message.clear();
                                self.git_mgr.amend = false;
                                self.git_notice = None;
                            }
                            if let Some(summary) = data.summary {
                                for line in summary.lines() {
                                    if !line.trim().is_empty() {
                                        self.git_mgr.push_output(line.to_string());
                                    }
                                }
                                if outcome.committed {
                                    self.log(format!("Committed: {summary}"));
                                }
                            }
                            if let Some(dest) = outcome.cloned {
                                self.log(format!("Cloned into {}", dest.display()));
                                self.sidebar = Sidebar::Git;
                                self.explorer_collapsed = false;
                                task = Some(self.open_project(dest));
                                self.git_mgr.tab = Some(GitTab::Changes);
                            }
                        }
                        Err(e) => {
                            if matches!(e, GitError::NotARepo | GitError::GitMissing) {
                                self.git_status = None;
                            }
                            let msg = match &e {
                                GitError::NotARepo => {
                                    "Not a git repository — this project folder is not inside a git work tree."
                                        .to_string()
                                }
                                GitError::GitMissing => {
                                    "git not found — install it (e.g. `sudo apt install git`), then Refresh."
                                        .to_string()
                                }
                                GitError::Failed(m) => m.clone(),
                            };
                            for line in msg.lines() {
                                self.git_mgr.push_output(line.to_string());
                            }
                            // Auth failures get the plain reason:
                            // the IDE never prompts for or stores
                            // credentials.
                            if msg.contains("Authentication failed")
                                || msg.contains("Permission denied")
                                || msg.contains("could not read Username")
                                || msg.contains("terminal prompts disabled")
                            {
                                self.git_mgr.push_output(
                                    "Authentication needed: RustyIDE never prompts for or stores credentials (GIT_TERMINAL_PROMPT=0). Configure a credential helper or SSH key for your git, then retry."
                                        .to_string(),
                                );
                            }
                            self.log(format!("Git: {}", msg.lines().next().unwrap_or("")));
                            self.git_error = Some(msg);
                        }
                    }
                }
            }
        }
        task
    }

    // --- Package builder (backlog round 4) ---

    /// Assemble the `.deb` on a worker thread after a green
    /// release build; the result comes back on `package_rx`
    /// and is drained on the Poll tick, so the editor never
    /// waits on dpkg-deb ("fast loop first"). One assembly at
    /// a time.
    fn package_spawn_assembly(&mut self) {
        if self.package_busy {
            return;
        }
        let Some(project_path) = self.project.as_ref().map(|p| p.path.clone()) else {
            self.log("No project open — create or open a project first.");
            return;
        };
        self.bottom_tab = BottomTab::Console;
        self.log("Release build green — assembling the .deb…");
        let (tx, rx) = std::sync::mpsc::channel::<Result<PackageOutput, String>>();
        self.package_rx = Some(rx);
        self.package_busy = true;
        std::thread::spawn(move || {
            let result = (|| -> Result<PackageOutput, String> {
                let (maintainer, from_git) = package::git_maintainer(&project_path);
                let plan = package::plan_package(&project_path, &maintainer, from_git)
                    .map_err(|e| e.to_string())?;
                let dpkg_deb = package::find_dpkg_deb();
                package::assemble_deb(&plan, dpkg_deb.as_deref()).map_err(|e| e.to_string())
            })();
            let _ = tx.send(result);
        });
    }

    /// Drain the package worker's result on the Poll tick:
    /// exact path + size on success, the plain reason on
    /// failure, and the honest notes (generated description,
    /// missing icon, placeholder maintainer, dpkg-deb absent).
    fn drain_package(&mut self) {
        let mut outcomes = Vec::new();
        if let Some(rx) = &self.package_rx {
            while let Ok(outcome) = rx.try_recv() {
                outcomes.push(outcome);
            }
        }
        for outcome in outcomes {
            self.package_busy = false;
            self.package_rx = None;
            match outcome {
                Ok(output) => {
                    self.log(format!(
                        "Packaged: {} ({})",
                        output.path.display(),
                        package::human_size(output.size_bytes)
                    ));
                    self.log(format!(
                        "Install it with: sudo dpkg -i {}",
                        output.path.display()
                    ));
                    if !output.used_dpkg_deb {
                        self.log(
                            "dpkg-deb not found — the .deb was assembled directly \
                             (install dpkg for the validating builder).",
                        );
                    }
                    if output.description_generated {
                        self.log(
                            "No description in Cargo.toml — used a plain generated one; \
                             add description = \"…\" to [package] to change it.",
                        );
                    }
                    if !output.icon_included {
                        self.log(
                            "No icon asset found (icon.png / assets/icon.png / …) — \
                             the .desktop file has no Icon; not faking one.",
                        );
                    }
                    if output.maintainer_from_git {
                        self.log(format!(
                            "Maintainer: {} (from git config)",
                            output.maintainer
                        ));
                    } else {
                        self.log(format!(
                            "Maintainer: {} — set git user.name / user.email to use your own.",
                            output.maintainer
                        ));
                    }
                    // The new dist/ file belongs in the Explorer.
                    if let Some(project) = &self.project {
                        self.tree = project.tree_files();
                    }
                }
                Err(msg) => self.log(format!("Package failed: {msg}")),
            }
        }
    }

    // --- Profiler (backlog round 5) ---

    /// Start sampling after a green profile build: resolve the
    /// release binary (first `[[bin]] name`, else package
    /// name — the package builder's metadata parser) and spawn
    /// the gdb sampling worker. Events come back on
    /// `profile_rx`, drained on the Poll tick.
    fn profile_start_sampling(&mut self) {
        let Some(project) = self.project.clone() else {
            self.log("No project open — create or open a project first.");
            return;
        };
        let Some(gdb) = find_gdb() else {
            // Checked before the build too; this is the belt to
            // that braces (gdb removed mid-build, …).
            self.profile_notice = Some(
                "gdb not found — install it (`sudo apt install gdb` on Debian/Ubuntu) \
                 for profiling. The IDE works without it."
                    .to_string(),
            );
            self.bottom_tab = BottomTab::Profile;
            return;
        };
        let cargo_toml = project.path.join("Cargo.toml");
        let bin_name = fs::read_to_string(&cargo_toml)
            .ok()
            .and_then(|text| package::parse_cargo_metadata(&text).ok())
            .map(|meta| meta.binary_name);
        let Some(bin_name) = bin_name else {
            self.profile_notice = Some(format!(
                "Cannot read [package] name from {} — is this a Rust project?",
                cargo_toml.display()
            ));
            self.bottom_tab = BottomTab::Profile;
            return;
        };
        let program = project.path.join("target").join("release").join(&bin_name);
        if !program.exists() {
            self.profile_notice = Some(format!(
                "No binary at {} — the build produced nothing to profile. \
                 Is this a library crate?",
                program.display()
            ));
            self.bottom_tab = BottomTab::Profile;
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel::<ProfileEvent>();
        let stop = Arc::new(AtomicBool::new(false));
        self.profile_rx = Some(rx);
        self.profile_stop = Some(stop.clone());
        self.profile_running = true;
        self.profile_samples_live = 0;
        self.profile_notice = None;
        self.bottom_tab = BottomTab::Profile;
        self.log(format!(
            "Profiling {} under gdb — sampling every thread's stack. \
             Stop ends the program and shows the hot spots so far.",
            program.display()
        ));
        let cwd = project.path.clone();
        std::thread::spawn(move || {
            profile::run_profile(&gdb, &program, &cwd, DEFAULT_SAMPLE_INTERVAL, stop, tx);
        });
    }

    /// Drain the sampling worker's events on the Poll tick:
    /// program output to the Terminal, progress to the live
    /// count, and the finished report to the Profile tab.
    fn drain_profile(&mut self) {
        let mut events = Vec::new();
        if let Some(rx) = &self.profile_rx {
            while let Ok(event) = rx.try_recv() {
                events.push(event);
            }
        }
        for event in events {
            match event {
                ProfileEvent::Output(line) => {
                    self.console_lines.push(classify_stdout_line(&line));
                    self.cap_console();
                }
                ProfileEvent::Progress { samples } => {
                    self.profile_samples_live = samples;
                }
                ProfileEvent::Finished(result) => {
                    self.profile_running = false;
                    self.profile_rx = None;
                    self.profile_stop = None;
                    self.bottom_tab = BottomTab::Profile;
                    match result {
                        Ok(report) => {
                            if report.total_samples == 0 {
                                self.profile_notice = Some(
                                    "The program exited before any sample could be taken — \
                                     it ran too briefly to profile. Give it more work, \
                                     or profile a longer run."
                                        .to_string(),
                                );
                                self.log("Profile: no samples — the program exited too quickly.");
                            } else if let Some(top) = report.hot_spots.first() {
                                self.log(format!(
                                    "Profile: {} samples, top {} at {:.1}% self. \
                                     See the Profile tab.",
                                    report.total_samples, top.func, top.self_pct
                                ));
                                self.profile_notice = None;
                            }
                            self.profile_report = Some(report);
                        }
                        Err(msg) => {
                            self.log(format!("Profile failed: {msg}"));
                            self.profile_notice = Some(format!("Profile failed: {msg}"));
                        }
                    }
                }
            }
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
    /// Widgets with events: Button, TextInput, SearchInput,
    /// Toggler, CheckBox, Dropdown, RadioGroup, ListBox, Tabs,
    /// Slider, SpinBox. Others get a console note only. When no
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
            WidgetKind::CheckBox { on_toggle, .. } => {
                let v = on_toggle
                    .clone()
                    .unwrap_or_else(|| format!("{}Toggled", pascal_case(id)));
                (v.clone(), true, PropertyValue::OnToggleEvent(Some(v)))
            }
            WidgetKind::SearchInput { on_input, .. } => {
                let v = on_input
                    .clone()
                    .unwrap_or_else(|| format!("{}Changed", pascal_case(id)));
                (v.clone(), true, PropertyValue::OnInputEvent(Some(v)))
            }
            WidgetKind::Dropdown { on_select, .. }
            | WidgetKind::RadioGroup { on_select, .. }
            | WidgetKind::ListBox { on_select, .. }
            | WidgetKind::Tabs { on_select, .. } => {
                let v = on_select
                    .clone()
                    .unwrap_or_else(|| format!("{}Selected", pascal_case(id)));
                (v.clone(), true, PropertyValue::OnSelectEvent(Some(v)))
            }
            WidgetKind::Slider { on_change, .. } | WidgetKind::SpinBox { on_change, .. } => {
                let v = on_change
                    .clone()
                    .unwrap_or_else(|| format!("{}Changed", pascal_case(id)));
                (v.clone(), true, PropertyValue::OnChangeEvent(Some(v)))
            }
            _ => {
                self.log(format!(
                    "{id} has no event — double-click works on Button, TextInput,                      SearchInput, Toggler, CheckBox, Dropdown, RadioGroup, ListBox,                      Tabs, Slider and SpinBox."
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
                self.show_code_pane();
                // Cursor on the injected arm's todo!() line
                // (0-based target_line from the injector).
                self.editor.move_to(cosmic::widget::text_editor::Cursor {
                    position: cosmic::widget::text_editor::Position {
                        line: target_line,
                        column: 0,
                    },
                    selection: None,
                });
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
    /// never opened. Reads the disk copy; use
    /// [`Self::lsp_notify_did_change_text`] for the in-memory
    /// editor buffer (completion requests must complete against
    /// the text on screen, not the last save).
    fn lsp_notify_did_change(&mut self, path: &std::path::Path) {
        if let Ok(text) = fs::read_to_string(path) {
            self.lsp_notify_did_change_text(path, &text);
        }
    }

    /// Same as [`Self::lsp_notify_did_change`], but with
    /// caller-supplied text instead of the disk copy.
    fn lsp_notify_did_change_text(&mut self, path: &std::path::Path, text: &str) {
        if self.lsp_outbound.is_none() || !self.lsp_opened.contains(path) {
            return;
        }
        self.lsp_doc_version += 1;
        let version = self.lsp_doc_version;
        self.lsp_send(crate::lsp::notification_json(
            "textDocument/didChange",
            crate::lsp::did_change_params(&crate::lsp::file_uri(path), version, text),
        ));
    }

    // --- Autocomplete (backlog round 1) ---

    /// Items currently shown in the completion panel: the
    /// server reply filtered by the partial word typed since
    /// the trigger, in server order.
    fn completion_visible_items(&self) -> Vec<&CompletionItem> {
        crate::lsp::filter_completions(&self.completion_items, &self.completion_filter)
    }

    /// Close the completion list without inserting anything.
    /// Also clears the pending request id, so a late reply to
    /// the dismissed request cannot pop the panel back open.
    fn completion_dismiss(&mut self) {
        self.completion_open = false;
        self.completion_items.clear();
        self.completion_selected = 0;
        self.completion_pending_id = None;
        self.completion_filter.clear();
    }

    /// Move the panel selection by `delta` rows, wrapping at
    /// the ends. No-op (dismisses) when the visible list is
    /// empty.
    fn completion_move(&mut self, delta: isize) {
        let len = self.completion_visible_items().len();
        if len == 0 {
            self.completion_dismiss();
            return;
        }
        let cur = self.completion_selected as isize;
        self.completion_selected =
            cur.checked_add(delta).unwrap_or(0).rem_euclid(len as isize) as usize;
    }

    /// After the user typed `.` or `:` in the editor, check
    /// whether the text before the cursor ends with a trigger
    /// (`.` / `::`) and, if so, ask rust-analyzer for
    /// completions. Silent no-op when the LSP client is not
    /// running, no file is open, or the text is not a trigger
    /// — typing must never pop an error.
    fn completion_maybe_trigger(&mut self) {
        if !matches!(self.lsp_status, LspStatus::Running) || self.lsp_outbound.is_none() {
            return;
        }
        let pos = self.editor.cursor().position;
        let (trigger, before) = {
            let Some(line) = self.editor.line(pos.line) else {
                return;
            };
            let col = pos.column.min(line.text.len());
            let before = line.text.get(..col).unwrap_or(&line.text);
            let Some(trigger) = crate::lsp::completion_trigger(before) else {
                return;
            };
            (trigger, before.to_string())
        };
        self.completion_request(trigger, pos.line, &before);
    }

    /// Send one `textDocument/completion` request for the
    /// cursor position at the end of `before` (the current
    /// line's text before the cursor). The in-memory buffer is
    /// synced to the server first (`didChange` with the editor
    /// text), so completions are computed against what is on
    /// screen. The request id is remembered; only the reply
    /// carrying it opens the panel.
    fn completion_request(&mut self, trigger: &str, line: usize, before: &str) {
        let Some(path) = self.editor_path.clone() else {
            return;
        };
        if self.lsp_outbound.is_none() {
            return;
        }
        if !self.lsp_opened.contains(&path) {
            self.lsp_notify_watched(std::slice::from_ref(&path));
        }
        let text = self.editor.text();
        self.lsp_notify_did_change_text(&path, &text);
        let character = crate::lsp::byte_col_to_utf16(before, before.len());
        let id = self.completion_next_id;
        self.completion_next_id += 1;
        self.completion_pending_id = Some(id);
        // The trigger char itself is not part of the word, so
        // the filter starts empty (full list shown).
        self.completion_filter = crate::lsp::partial_word(before).to_string();
        self.lsp_send(crate::lsp::request_json(
            id,
            "textDocument/completion",
            crate::lsp::completion_params(
                &crate::lsp::file_uri(&path),
                line,
                character,
                Some(trigger),
            ),
        ));
    }

    /// The user typed on while the panel is open: re-filter
    /// by the partial word now before the cursor. An empty
    /// visible list closes the panel (nothing left to pick).
    fn completion_refilter(&mut self) {
        let pos = self.editor.cursor().position;
        self.completion_filter = self
            .editor
            .line(pos.line)
            .map(|l| {
                let col = pos.column.min(l.text.len());
                let before = l.text.get(..col).unwrap_or(&l.text);
                crate::lsp::partial_word(before).to_string()
            })
            .unwrap_or_default();
        if self.completion_visible_items().is_empty() {
            self.completion_dismiss();
        } else if self.completion_selected >= self.completion_visible_items().len() {
            self.completion_selected = 0;
        }
    }

    /// Insert the visible completion item at `index` at the
    /// cursor: delete the partial word already typed, paste
    /// the item's text, close the panel. Returns a task that
    /// refocuses the code editor, so typing can continue after
    /// a mouse click on an item (clicking the panel otherwise
    /// moves focus away from the editor).
    fn completion_accept(&mut self, visible_index: usize) -> Task<Message> {
        let Some(item) = self
            .completion_visible_items()
            .get(visible_index)
            .map(|i| (*i).clone())
        else {
            self.completion_dismiss();
            return Task::none();
        };
        self.editor_push_undo(false);
        // Delete the partial word the user already typed, so
        // the inserted text does not duplicate it (`self.ui.us`
        // + accepting `username` must yield `self.ui.username`).
        let pos = self.editor.cursor().position;
        let partial_len = self
            .editor
            .line(pos.line)
            .map(|l| {
                let col = pos.column.min(l.text.len());
                let before = l.text.get(..col).unwrap_or(&l.text);
                crate::lsp::partial_word(before).chars().count()
            })
            .unwrap_or(0);
        for _ in 0..partial_len {
            self.editor
                .perform(EditorAction::Edit(EditorEdit::Backspace));
        }
        self.editor
            .perform(EditorAction::Edit(EditorEdit::Paste(Arc::new(
                item.insert_text,
            ))));
        self.editor_dirty = true;
        self.completion_dismiss();
        cosmic::iced::widget::operation::focus(WidgetId::new(CODE_EDITOR_ID))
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
                LspEvent::Completion { id, items } => {
                    // Only the reply to the currently pending
                    // request opens the panel; a stale reply
                    // (superseded trigger, or a dismissed list)
                    // is ignored.
                    if self.completion_pending_id == Some(id) {
                        self.completion_pending_id = None;
                        if items.is_empty() {
                            self.completion_dismiss();
                        } else {
                            self.completion_items = items;
                            self.completion_selected = 0;
                            self.completion_open = true;
                        }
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

    // --- Debugger (backlog round 2): gdb DAP client wiring ---

    /// Send one DAP request to gdb, if the client runs. Returns
    /// the request id, recorded in `dap_pending` when `pending`
    /// is `Some` so the reply can be interpreted (and a stale
    /// reply ignored). Best effort: a missing client or a full
    /// channel drops the request and returns `None`.
    fn dap_request(
        &mut self,
        command: &str,
        params: serde_json::Value,
        pending: Option<DapPending>,
    ) -> Option<u64> {
        let tx = self.dap_outbound.clone()?;
        let id = self.dap_next_id;
        self.dap_next_id += 1;
        if tx
            .try_send(crate::lsp::request_json(id, command, params))
            .is_err()
        {
            return None;
        }
        if let Some(p) = pending {
            self.dap_pending.insert(id, p);
        }
        Some(id)
    }

    /// Start a debug session for the open project. The binary is
    /// the one `cargo build` just produced (`target/debug/<name>`
    /// from the project's `[package] name`); gdb is found on
    /// PATH. Returns the task driving the async spawn — the
    /// caller must return it from `update()`. Degrades gracefully
    /// when gdb is not installed: one console line saying how to
    /// install it, status `NotFound`, and the IDE keeps working.
    fn dap_start(&mut self) -> Task<Message> {
        if self.dap_status.is_active() {
            return Task::none();
        }
        let Some(project) = self.project.clone() else {
            self.log("No project open — create or open a project first.");
            return Task::none();
        };
        let Some(gdb) = find_gdb() else {
            self.dap_status = DapStatus::NotFound;
            self.log(
                "gdb not found — install it (`sudo apt install gdb` on Debian/Ubuntu) \
                 for debugging. The IDE works without it.",
            );
            return Task::none();
        };
        let cargo_toml = project.path.join("Cargo.toml");
        let bin_name = fs::read_to_string(&cargo_toml)
            .ok()
            .and_then(|text| binary_name_from_cargo_toml(&text));
        let Some(bin_name) = bin_name else {
            self.log(format!(
                "Cannot find [package] name in {} — is this a Rust project?",
                cargo_toml.display()
            ));
            return Task::none();
        };
        let program = debug_binary_path(&project.path, &bin_name);
        if !program.exists() {
            self.log(format!(
                "No binary at {} — the build produced nothing to debug. Is this a library crate?",
                program.display()
            ));
            return Task::none();
        }
        self.dap_status = DapStatus::Starting;
        self.dap_program = Some(program.clone());
        let (out_tx, out_rx) = tokio::sync::mpsc::channel::<String>(64);
        let (ev_tx, ev_rx) = std::sync::mpsc::channel::<DapEvent>();
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        self.dap_events = Some(ev_rx);
        self.dap_outbound = Some(out_tx.clone());
        self.dap_shutdown = Some(shutdown_tx);
        let breakpoints = breakpoints_by_file(&self.breakpoints, &project.path);
        let n_bps: usize = breakpoints.iter().map(|(_, l)| l.len()).sum();
        let cwd = project.path.clone();
        self.log(format!(
            "Debugging {} under gdb ({} breakpoint{}).",
            program.display(),
            n_bps,
            if n_bps == 1 { "" } else { "s" }
        ));
        cosmic::task::future(async move {
            let launch = crate::dap::DapLaunch {
                gdb,
                program,
                cwd,
                breakpoints,
            };
            match crate::dap::start_dap(launch, ev_tx, out_tx, out_rx, shutdown_rx).await {
                Ok(()) => Message::DapStarted,
                Err(e) => Message::DapFailed(e),
            }
        })
    }

    /// Ask gdb to kill the debuggee, then arm the deadline that
    /// kills the gdb child itself. The actual cleanup happens
    /// when the `terminated`/`exited` event arrives (or the
    /// deadline passes) — see [`Self::drain_dap_events`] and the
    /// Poll tick. No-op when no session is live.
    fn dap_stop(&mut self) {
        if !self.dap_status.is_active() {
            return;
        }
        // Best effort: gdb may already be gone.
        let _ = self.dap_request("terminate", terminate_params(), None);
        self.dap_stop_deadline = Some(Instant::now() + Duration::from_millis(500));
        self.log("Stopping the debug session…");
    }

    /// Kill the gdb child now (supervisor shutdown signal) and
    /// drop all debug state. Called when the debuggee
    /// terminated/exited, when the stop deadline passes, and
    /// when a session ends for any other reason. Idempotent: a
    /// missing shutdown sender just clears state.
    fn dap_cleanup(&mut self) {
        if let Some(shutdown) = self.dap_shutdown.take() {
            let _ = shutdown.send(());
        }
        self.dap_outbound = None;
        self.dap_events = None;
        self.dap_pending.clear();
        self.dap_status = DapStatus::NotStarted;
        self.dap_program = None;
        self.dap_thread_id = None;
        self.dap_frames.clear();
        self.dap_selected_frame = 0;
        self.dap_scopes.clear();
        self.dap_watch.clear();
        self.dap_hit = None;
        self.dap_stop_deadline = None;
        self.debug_build_pending = false;
        self.debug_build_result = None;
    }

    /// Clear the stopped-state views (call stack, scopes,
    /// watches, hit location) when execution resumes. The next
    /// `stopped` event refills them.
    fn clear_stop_state(&mut self) {
        self.dap_frames.clear();
        self.dap_selected_frame = 0;
        self.dap_scopes.clear();
        self.dap_watch.clear();
        self.dap_hit = None;
    }

    /// Continue a paused debuggee. No-op unless paused on a
    /// known thread.
    fn dap_continue(&mut self) {
        if !matches!(self.dap_status, DapStatus::Paused { .. }) {
            return;
        }
        let Some(tid) = self.dap_thread_id else {
            return;
        };
        if self
            .dap_request("continue", thread_params(tid), None)
            .is_some()
        {
            self.dap_status = DapStatus::Running;
            self.clear_stop_state();
        }
    }

    /// Step over the current line. No-op unless paused.
    fn dap_step_over(&mut self) {
        if !matches!(self.dap_status, DapStatus::Paused { .. }) {
            return;
        }
        let Some(tid) = self.dap_thread_id else {
            return;
        };
        if self.dap_request("next", thread_params(tid), None).is_some() {
            self.dap_status = DapStatus::Running;
            self.clear_stop_state();
        }
    }

    /// Step into the call on the current line. No-op unless paused.
    fn dap_step_into(&mut self) {
        if !matches!(self.dap_status, DapStatus::Paused { .. }) {
            return;
        }
        let Some(tid) = self.dap_thread_id else {
            return;
        };
        if self
            .dap_request("stepIn", thread_params(tid), None)
            .is_some()
        {
            self.dap_status = DapStatus::Running;
            self.clear_stop_state();
        }
    }

    /// Step out of the current function. No-op unless paused.
    fn dap_step_out(&mut self) {
        if !matches!(self.dap_status, DapStatus::Paused { .. }) {
            return;
        }
        let Some(tid) = self.dap_thread_id else {
            return;
        };
        if self
            .dap_request("stepOut", thread_params(tid), None)
            .is_some()
        {
            self.dap_status = DapStatus::Running;
            self.clear_stop_state();
        }
    }

    /// Pause a running debuggee. No-op unless running on a known
    /// thread (the thread id is learned from the `threads`
    /// request sent when the session starts, so Pause works
    /// before the first breakpoint is hit).
    fn dap_pause(&mut self) {
        if !matches!(self.dap_status, DapStatus::Running) {
            return;
        }
        let Some(tid) = self.dap_thread_id else {
            self.log("Cannot pause — the debuggee's thread is not known yet.");
            return;
        };
        let _ = self.dap_request("pause", thread_params(tid), None);
    }

    /// Jump the code editor to a stopped location (file,
    /// 1-based line). Unlike `JumpToLocation`, the file is only
    /// loaded when it is not already open — reloading would
    /// discard unsaved edits in the file on screen. The cursor
    /// lands on the hit line and the Code tab is shown.
    fn jump_to_hit(&mut self, path: &std::path::Path, line: usize) {
        if self.editor_path.as_deref() != Some(path) {
            if path.exists() {
                self.load_code_file(&path.to_path_buf());
            } else {
                return;
            }
        }
        self.show_code_pane();
        self.editor.move_to(cosmic::widget::text_editor::Cursor {
            position: cosmic::widget::text_editor::Position {
                line: line.saturating_sub(1),
                column: 0,
            },
            selection: None,
        });
    }

    /// Drain gdb events (stops, stack/variable replies, program
    /// output, termination) and act on them.
    fn drain_dap_events(&mut self) {
        let mut events: Vec<DapEvent> = Vec::new();
        if let Some(rx) = &self.dap_events {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                DapEvent::Ack {
                    request_seq,
                    command,
                    success,
                    message,
                } => {
                    // The request is answered either way, so its
                    // pending entry (if any) is done. Handshake
                    // acks have no entry and are ignored unless
                    // failed (e.g. a setBreakpoints that failed
                    // "notStopped").
                    self.dap_pending.remove(&request_seq);
                    if !success {
                        self.log(format!(
                            "Debugger request {command} failed: {}",
                            message.unwrap_or_else(|| "unknown error".to_string())
                        ));
                    }
                }
                DapEvent::Stopped { thread_id, reason } => {
                    self.dap_thread_id = Some(thread_id);
                    self.dap_status = DapStatus::Paused { thread_id };
                    self.log(format!("Stopped ({reason}) — thread {thread_id}."));
                    let _ = self.dap_request(
                        "stackTrace",
                        stack_trace_params(thread_id),
                        Some(DapPending::StackTrace),
                    );
                }
                DapEvent::Continued { thread_id } => {
                    self.dap_thread_id = Some(thread_id);
                    self.dap_status = DapStatus::Running;
                    self.clear_stop_state();
                }
                DapEvent::StackTrace {
                    request_seq,
                    frames,
                } => {
                    if !matches!(
                        self.dap_pending.remove(&request_seq),
                        Some(DapPending::StackTrace)
                    ) {
                        continue;
                    }
                    self.dap_frames = frames;
                    self.dap_selected_frame = 0;
                    if let Some(top) = self.dap_frames.first().cloned() {
                        if let Some(path) = top.source_path.clone() {
                            let line = top.line;
                            self.dap_hit = Some((path.clone(), line));
                            self.jump_to_hit(&path, line);
                        }
                        self.bottom_tab = BottomTab::Debug;
                        // Fetch this frame's scopes.
                        let _ = self.dap_request(
                            "scopes",
                            scopes_params(top.id),
                            Some(DapPending::Scopes),
                        );
                    }
                }
                DapEvent::Scopes {
                    request_seq,
                    scopes,
                } => {
                    if !matches!(
                        self.dap_pending.remove(&request_seq),
                        Some(DapPending::Scopes)
                    ) {
                        continue;
                    }
                    self.dap_scopes = scopes;
                    self.dap_watch.clear();
                    // Fetch variables for every scope except
                    // Registers (90 registers is noise, not
                    // watches).
                    for scope in self.dap_scopes.clone() {
                        if scope.name == "Registers" {
                            continue;
                        }
                        let _ = self.dap_request(
                            "variables",
                            variables_params(scope.variables_reference),
                            Some(DapPending::Variables {
                                scope_name: scope.name.clone(),
                            }),
                        );
                    }
                }
                DapEvent::Variables {
                    request_seq,
                    variables,
                } => {
                    let Some(DapPending::Variables { scope_name }) =
                        self.dap_pending.remove(&request_seq)
                    else {
                        continue;
                    };
                    self.dap_watch.push((scope_name, variables));
                }
                DapEvent::Threads {
                    request_seq,
                    threads,
                } => {
                    if !matches!(
                        self.dap_pending.remove(&request_seq),
                        Some(DapPending::Threads)
                    ) {
                        continue;
                    }
                    if self.dap_thread_id.is_none() {
                        self.dap_thread_id = threads.first().map(|(id, _)| *id);
                    }
                }
                DapEvent::Output { text } => {
                    for part in text.split('\n') {
                        if part.is_empty() {
                            continue;
                        }
                        self.console_lines.push(ConsoleLine::system(part));
                    }
                    self.cap_console();
                }
                DapEvent::Terminated => {
                    self.log("Debuggee terminated.");
                    self.dap_cleanup();
                }
                DapEvent::Exited(code) => {
                    self.log(format!(
                        "Debugger exited (code {}).",
                        code.map(|c| c.to_string())
                            .unwrap_or_else(|| "signal".to_string())
                    ));
                    self.dap_cleanup();
                }
            }
        }
    }

    /// Open a project directory: rebuild the tree, load breakpoints,
    /// open the first form (if any) and src/main.rs (if any), and
    /// start the rust-analyzer client for it (Milestone 4).
    /// Returns the task driving the async LSP spawn — callers
    /// must return it from `update()`.
    /// A whole-centre panel (Git/Database/Icon/AI) is covering
    /// the main pane. Those panels replace the middle row and
    /// bottom panel; the retained `main_pane` returns when the
    /// panel is collapsed from the rail.
    fn whole_centre_active(&self) -> bool {
        self.sidebar != Sidebar::Explorer && !self.explorer_collapsed
    }

    /// The docked designer is the visible whole pane.
    fn designer_pane_visible(&self) -> bool {
        self.designer_placement == DesignerPlacement::Docked
            && self.main_pane == MainPane::Designer
            && !self.whole_centre_active()
    }

    /// The code pane is visible in the main window. While the
    /// designer is popped out the main window is the code
    /// window whatever pane was retained underneath.
    fn code_pane_visible(&self) -> bool {
        !self.whole_centre_active()
            && (self.designer_placement == DesignerPlacement::PoppedOut
                || self.main_pane == MainPane::Code)
    }

    /// Bring the code pane forward (code tab / Explorer code
    /// file / handler jump / Find / AI edit). Placement is
    /// untouched: a popped-out designer stays popped out.
    fn show_code_pane(&mut self) {
        self.main_pane = MainPane::Code;
        self.sidebar = Sidebar::Explorer;
        self.designer_focused = false;
    }

    /// Bring the docked designer whole pane forward (Design
    /// rail / header Designer / Explorer or Git form click).
    /// No-op placement-wise while popped out — callers raise
    /// that window instead.
    fn show_designer_pane(&mut self) {
        if self.designer_placement == DesignerPlacement::Docked {
            self.main_pane = MainPane::Designer;
            self.sidebar = Sidebar::Explorer;
            self.designer_focused = true;
        }
    }

    /// Settings for the designer window: client-decorated
    /// (`decorations: false`, Erin 2026-12-13) so our
    /// `widget::header_bar()` IS its title bar — "Designer" +
    /// form tabs + "+" in the title bar row itself, window
    /// controls appended by the header bar. Big enough for
    /// toolbox + canvas + properties. Crucially,
    /// `exit_on_close_request` is false: closing the designer
    /// must never quit the IDE (the main window keeps the
    /// default, which exits on close); the close control pops
    /// it back into the main window instead.
    fn designer_window_settings() -> window::Settings {
        window::Settings {
            size: Size::new(1100.0, 750.0),
            min_size: Some(Size::new(640.0, 400.0)),
            decorations: false,
            exit_on_close_request: false,
            ..Default::default()
        }
    }

    /// Undock the designer into its own window if it is
    /// docked; return the task that reports back when it
    /// opens. Already popped out: no-op (the id is set once,
    /// here, synchronously — `DesignerWindowOpened` only
    /// confirms it). The main window then shows the code
    /// pane (or whichever whole-centre panel was active);
    /// Explorer state is the user's own, never auto-collapsed
    /// to make room — the docked designer has a whole pane.
    fn ensure_designer_window(&mut self) -> Task<Message> {
        if self.designer_window.is_some() {
            self.designer_placement = DesignerPlacement::PoppedOut;
            return Task::none();
        }
        self.designer_add_menu_open = false;
        let (id, spawn) = window::open(Self::designer_window_settings());
        self.designer_window = Some(id);
        self.designer_placement = DesignerPlacement::PoppedOut;
        self.designer_focused = true;
        spawn.map(|id| cosmic::Action::App(Message::DesignerWindowOpened(id)))
    }

    /// Dock the designer back into its own whole pane:
    /// placement flips immediately and the window id is
    /// cleared, so the `DesignerWindowClosed` that follows a
    /// programmatic `window::close` is a no-op. The designer
    /// pane comes forward (replacing code or a whole-centre
    /// panel) — popping back in never hides it behind
    /// something else. Designer keyboard focus is dropped
    /// until the user clicks into the pane.
    fn dock_designer(&mut self) {
        self.designer_placement = DesignerPlacement::Docked;
        self.main_pane = MainPane::Designer;
        self.sidebar = Sidebar::Explorer;
        self.designer_window = None;
        self.designer_focused = false;
        self.designer_add_menu_open = false;
    }

    /// Recompute the Explorer outline + breadcrumbs from the
    /// editor text (core `outline_items`). Skipped for very large
    /// files, which keep whatever outline was last computed.
    fn recompute_outline(&mut self) {
        let text = self.editor.text();
        if text.len() <= OUTLINE_MAX_BYTES {
            self.outline = outline_items(&text);
        }
    }

    /// (errors, warnings) among the rust-analyzer diagnostics,
    /// for the status bar.
    fn diagnostic_counts(&self) -> (usize, usize) {
        let errors = self
            .lsp_diagnostics
            .iter()
            .filter(|d| d.severity == 1)
            .count();
        let warnings = self
            .lsp_diagnostics
            .iter()
            .filter(|d| d.severity == 2)
            .count();
        (errors, warnings)
    }

    /// Stash the active editor file's text + dirty flag into
    /// `file_texts` before switching tabs (or opening another
    /// file). No-op when no file is active.
    fn stash_editor(&mut self) {
        if let Some(path) = self.editor_path.clone() {
            self.file_texts
                .insert(path, (self.editor.text(), self.editor_dirty));
        }
    }

    /// Create a new empty form (designer "+" add menu): the
    /// next free `Window<N>.form.json` / `Dialog<N>.form.json`
    /// (numbered per kind from 1) in the project's `forms/`
    /// dir (or the project root), written to disk right away
    /// so it shows in the Explorer, then opened in the
    /// designer. The menu pick is an explicit create action,
    /// so writing the empty file immediately is the action —
    /// not a surprise. A dialog differs only in name + size
    /// (420×300 vs 640×480); the form model has no kind.
    fn create_new_form(&mut self, kind: NewFormKind) {
        let Some(project) = self.project.clone() else {
            self.log("Open a project first, then create a form.");
            return;
        };
        let dir = {
            let forms = project.path.join("forms");
            if forms.is_dir() {
                forms
            } else {
                project.path.clone()
            }
        };
        let mut n = 1;
        let (name, path) = loop {
            let name = format!("{}{n}", kind.stem());
            let path = dir.join(format!("{name}.form.json"));
            // The file is written to disk immediately on create,
            // so existence is the dedup: a second "+" takes the
            // next free name.
            if !path.exists() {
                break (name, path);
            }
            n += 1;
        };
        let (width, height) = kind.size();
        let form = Form::new(name.clone(), width, height);
        match form.to_json() {
            Ok(json) => match fs::write(&path, json) {
                Ok(()) => {
                    self.tree = project.tree_files();
                    // Load into the designer wherever it lives
                    // (docked pane or popped window) — creating
                    // a form never changes the placement.
                    self.load_form(&path);
                    self.log(format!("Created form {}", path.display()));
                }
                Err(e) => self.log(format!("Cannot create form {}: {e}", path.display())),
            },
            Err(e) => self.log(format!("Cannot serialise new form: {e}")),
        }
    }

    /// Create a new empty file (code-tab "+" add menu): the
    /// next free `untitled.rs` / `untitled.txt` — first
    /// unnumbered, then `untitled2.…`, `untitled3.…` — Rust
    /// files in `src/` (or the project root), text files in
    /// the project root. The file is NOT written to disk yet
    /// — the tab holds an empty in-memory buffer, dirty, and
    /// Save writes it. The Explorer gains it on save (see
    /// `save_code`).
    fn create_new_file(&mut self, kind: NewFileKind) {
        let Some(project) = self.project.clone() else {
            self.log("Open a project first, then create a file.");
            return;
        };
        let ext = kind.extension();
        let dir = {
            let src = project.path.join("src");
            if kind == NewFileKind::Rust && src.is_dir() {
                src
            } else {
                project.path.clone()
            }
        };
        let mut n = 1;
        let path = loop {
            let name = if n == 1 {
                format!("untitled.{ext}")
            } else {
                format!("untitled{n}.{ext}")
            };
            let candidate = dir.join(&name);
            if !candidate.exists() && !self.open_files.contains(&candidate) {
                break candidate;
            }
            n = if n == 1 { 2 } else { n + 1 };
        };
        self.stash_editor();
        self.editor = EditorContent::new();
        self.editor_path = Some(path.clone());
        self.editor_dirty = true;
        self.outline.clear();
        self.outline_dirty = false;
        if !self.open_files.contains(&path) {
            self.open_files.push(path.clone());
        }
        // Tell rust-analyzer about the new buffer, if it is
        // running, so completions/diagnostics cover it without
        // a restart. (An unsaved file has no disk copy, so the
        // watched-files helper cannot didOpen it.) Rust only:
        // `did_open_params` hardcodes languageId "rust", so a
        // text file must not be announced to rust-analyzer.
        if kind == NewFileKind::Rust && self.lsp_outbound.is_some() {
            self.lsp_send(crate::lsp::notification_json(
                "textDocument/didOpen",
                crate::lsp::did_open_params(&crate::lsp::file_uri(&path), ""),
            ));
            self.lsp_opened.insert(path.clone());
        }
        self.rescan_tasks();
        self.log(format!(
            "New file {} — Save writes it to disk.",
            path.display()
        ));
    }

    /// Close a code tab (the × on an inactive tab). A clean
    /// tab just closes. A dirty tab is NOT closed — it is
    /// selected instead, dirty dot showing, so unsaved text
    /// is never lost and no confirm dialog is needed. Closing
    /// the active tab (only reachable clean, via a future ×
    /// or programmatically) activates the neighbour that
    /// slides into its place, else the previous tab, else no
    /// file.
    fn close_file_tab(&mut self, path: &PathBuf) {
        let Some(idx) = self.open_files.iter().position(|p| p == path) else {
            return;
        };
        let active = self.editor_path.as_ref() == Some(path);
        let dirty = if active {
            self.editor_dirty
        } else {
            self.file_texts.get(path).map(|(_, d)| *d).unwrap_or(false)
        };
        if dirty {
            if !active {
                self.load_code_file(path);
            }
            return;
        }
        self.open_files.remove(idx);
        self.file_texts.remove(path);
        if active {
            // Clear the active slot first, or `load_code_file`
            // would stash the just-closed file back.
            self.editor = EditorContent::new();
            self.editor_path = None;
            self.editor_dirty = false;
            self.outline.clear();
            self.outline_dirty = false;
            let neighbour = self
                .open_files
                .get(idx)
                .or_else(|| self.open_files.last())
                .cloned();
            match neighbour {
                Some(next) => self.load_code_file(&next),
                None => self.rescan_tasks(),
            }
        }
        self.log(format!("Closed {}", path.display()));
    }

    fn open_project(&mut self, path: PathBuf) -> Task<Message> {
        // A debug session belongs to the old project: ask gdb
        // to kill its debuggee now (the `terminated`/`exited`
        // event, or the 500 ms stop deadline, finishes the
        // cleanup). Starting a new session is blocked until
        // that cleanup lands — `dap_status.is_active()` guards
        // `dap_start`.
        self.dap_stop();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "project".to_string());
        let kind = detect_project_kind(&path);
        let project = Project::new(name, kind, path.clone());
        self.tree = project.tree_files();
        self.breakpoints = Breakpoints::load(&path);
        self.project = Some(project);
        // A new project starts with no tabs: the first form and
        // code file loaded below open the first ones.
        self.open_files.clear();
        self.file_texts.clear();
        self.designer_form_tabs.clear();
        self.designer_active = DesignerActive::Flex;
        self.outline.clear();
        self.outline_dirty = false;
        // A new project expands the Explorer in the code pane.
        // No auto-collapse: the docked designer has its own
        // whole pane, so nothing needs squeezing to fit.
        self.explorer_collapsed = false;
        self.form = None;
        self.form_path = None;
        self.form_dirty = false;
        self.clear_selection();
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
        // Git panel state belongs to the old project: drop it
        // and read the new project's status (backlog round 3).
        // Async — the panel fills in when the worker replies.
        self.git_status = None;
        self.git_error = None;
        self.git_notice = None;
        self.git_message.clear();
        self.git_mgr = GitManagerState::default();
        self.git_refresh();
        // Translation table belongs to the old project too:
        // reset, then load i18n/translations.ron + scan/merge
        // (backlog round 7). Synchronous — forms/ + src/ only,
        // target/ never walked.
        self.i18n_catalog = Catalog::default();
        self.i18n_dirty = false;
        self.i18n_error = None;
        self.i18n_notice = None;
        self.i18n_new_language.clear();
        self.i18n_rescan();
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
                    self.clear_selection();
                    // Register the designer tab (once) and show
                    // it: the tab row lists every form opened
                    // this session, in order.
                    if !self.designer_form_tabs.contains(path) {
                        self.designer_form_tabs.push(path.clone());
                    }
                    let idx = self
                        .designer_form_tabs
                        .iter()
                        .position(|p| p == path)
                        .unwrap_or(0);
                    self.designer_active = DesignerActive::Form(idx);
                    self.log(format!("Opened form {}", path.display()));
                }
                Err(e) => self.log(format!("Cannot parse form {}: {e}", path.display())),
            },
            Err(e) => self.log(format!("Cannot read form {}: {e}", path.display())),
        }
    }

    fn load_code_file(&mut self, path: &PathBuf) {
        // Already the active tab: nothing to swap (jump callers
        // move the cursor themselves afterwards).
        if self.editor_path.as_ref() == Some(path) {
            return;
        }
        // Undo history is per active buffer; switching files
        // starts fresh (text + dirty survive via file_texts).
        self.editor_undo.clear();
        self.editor_redo.clear();
        self.editor_edit_run = false;
        // Stash the outgoing file, then restore the incoming
        // one from its stash (text + dirty flag) or from disk.
        self.stash_editor();
        if let Some((text, dirty)) = self.file_texts.remove(path) {
            self.editor = EditorContent::with_text(&text);
            self.editor_path = Some(path.clone());
            self.editor_dirty = dirty;
            self.rescan_tasks();
            self.recompute_outline();
            self.log(format!("Opened {}", path.display()));
            return;
        }
        match fs::read_to_string(path) {
            Ok(text) => {
                self.editor = EditorContent::with_text(&text);
                self.editor_path = Some(path.clone());
                self.editor_dirty = false;
                if !self.open_files.contains(path) {
                    self.open_files.push(path.clone());
                }
                self.rescan_tasks();
                self.recompute_outline();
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
                // A first save of a "+" tab creates the file on
                // disk — rescan the tree so the Explorer gains it.
                if let Some(project) = &self.project {
                    self.tree = project.tree_files();
                }
                self.log(format!("Saved {}", path.display()));
            }
            Err(e) => self.log(format!("Cannot save {}: {e}", path.display())),
        }
    }

    /// Keyboard shortcuts (menu round). Only Ignored events
    /// reach here (subscription filters Captured), so keys a
    /// focused widget handled — editor Ctrl+X/C/V/A, typing —
    /// never double-fire. Menu labels and these bindings are
    /// the same table (`menu_key_binds`).
    fn handle_key(
        &mut self,
        id: window::Id,
        key: keyboard::Key,
        modifiers: keyboard::Modifiers,
    ) -> Task<Message> {
        // Designer shortcuts fire in the popped-out designer
        // window, or while its docked whole pane is visible
        // and a designer interaction focused it (code-tab/
        // editor/Explorer interaction clears that focus; a
        // whole-centre panel covering the pane also blocks).
        let in_designer = Some(id) == self.designer_window
            || (self.designer_pane_visible() && self.designer_focused);
        let dialog_open = self.show_settings_dialog
            || self.show_new_dialog
            || self.show_quit_dialog
            || self.import_report.is_some()
            || self.import_error.is_some()
            || self.show_save_as_fallback;
        match key {
            // Tier 1 designer shortcuts: F4 Properties panel,
            // F6 Toolbox panel (same Settings fields as the
            // View menu), F12 form <-> code switch.
            keyboard::Key::Named(keyboard::key::Named::F4) if in_designer => {
                return self.update(Message::SettingsShowPropertiesToggled(
                    !self.settings.show_properties,
                ));
            }
            keyboard::Key::Named(keyboard::key::Named::F6) if in_designer => {
                return self.update(Message::SettingsShowToolboxToggled(
                    !self.settings.show_toolbox,
                ));
            }
            keyboard::Key::Named(keyboard::key::Named::F12) if !dialog_open => {
                if in_designer || self.designer_pane_visible() {
                    self.show_code_pane();
                } else {
                    return self.update(Message::ToggleDesignerPane);
                }
            }
            // F5 toggles Run/Stop like the button (Joel),
            // except paused at a breakpoint, where F5 is
            // Continue (debugger convention, kept).
            keyboard::Key::Named(keyboard::key::Named::F5) => {
                if matches!(self.dap_status, DapStatus::Paused { .. }) {
                    self.dap_continue();
                } else if self.run_stop_active() {
                    self.stop_everything();
                } else {
                    self.run_project();
                }
            }
            keyboard::Key::Named(keyboard::key::Named::F10)
                if matches!(self.dap_status, DapStatus::Paused { .. }) =>
            {
                self.dap_step_over();
            }
            keyboard::Key::Named(keyboard::key::Named::F11)
                if matches!(self.dap_status, DapStatus::Paused { .. }) =>
            {
                if modifiers.shift() {
                    self.dap_step_out();
                } else {
                    self.dap_step_into();
                }
            }
            keyboard::Key::Named(keyboard::key::Named::Delete) if in_designer => {
                if self.designer_active != DesignerActive::Flex {
                    self.designer_delete_selected();
                }
            }
            // Tier 1: arrow-key nudge (1 unit, Shift = grid
            // step), Ctrl+arrows resize (Gambas bindings).
            // Only Ignored events reach here, so arrows in a
            // focused Properties field still edit text.
            keyboard::Key::Named(
                keyboard::key::Named::ArrowLeft
                | keyboard::key::Named::ArrowRight
                | keyboard::key::Named::ArrowUp
                | keyboard::key::Named::ArrowDown,
            ) if in_designer
                && !dialog_open
                && !self.show_new_dialog
                && self.designer_active != DesignerActive::Flex =>
            {
                let step = if modifiers.shift() {
                    GRID_SPACING as i32
                } else {
                    1
                };
                let (dx, dy) = match key {
                    keyboard::Key::Named(keyboard::key::Named::ArrowLeft) => (-step, 0),
                    keyboard::Key::Named(keyboard::key::Named::ArrowRight) => (step, 0),
                    keyboard::Key::Named(keyboard::key::Named::ArrowUp) => (0, -step),
                    _ => (0, step),
                };
                self.designer_nudge(dx, dy, modifiers.command());
            }
            // Tier 1 z-order: PageUp/PageDown forward/back,
            // Ctrl+PageUp/PageDown front/back.
            keyboard::Key::Named(keyboard::key::Named::PageUp)
                if in_designer && self.designer_active != DesignerActive::Flex =>
            {
                self.designer_z_order(if modifiers.command() {
                    ZOrder::Front
                } else {
                    ZOrder::Forward
                });
            }
            keyboard::Key::Named(keyboard::key::Named::PageDown)
                if in_designer && self.designer_active != DesignerActive::Flex =>
            {
                self.designer_z_order(if modifiers.command() {
                    ZOrder::Back
                } else {
                    ZOrder::Backward
                });
            }
            // New Project wizard: Escape cancels with no side
            // effects; arrow keys move the card selection in
            // the 2-column grid (only Ignored events reach
            // here, so arrows still edit text while the name
            // or location field has focus); Enter creates.
            keyboard::Key::Named(keyboard::key::Named::Escape) if self.show_new_dialog => {
                return self.update(Message::NewProjectCancel);
            }
            keyboard::Key::Named(
                keyboard::key::Named::ArrowLeft
                | keyboard::key::Named::ArrowRight
                | keyboard::key::Named::ArrowUp
                | keyboard::key::Named::ArrowDown,
            ) if self.show_new_dialog && self.wizard_step == 0 => {
                let kinds = ProjectKind::all();
                let idx = kinds.iter().position(|k| *k == self.np_kind).unwrap_or(2);
                let next = match key {
                    keyboard::Key::Named(keyboard::key::Named::ArrowLeft) => idx.saturating_sub(1),
                    keyboard::Key::Named(keyboard::key::Named::ArrowRight) => {
                        (idx + 1).min(kinds.len() - 1)
                    }
                    keyboard::Key::Named(keyboard::key::Named::ArrowUp) => idx.saturating_sub(2),
                    _ => (idx + 2).min(kinds.len() - 1),
                };
                self.np_kind = kinds[next];
            }
            keyboard::Key::Named(keyboard::key::Named::Enter)
                if self.show_new_dialog && self.wizard_step == 0 =>
            {
                return self.update(Message::NewProjectCreate);
            }
            // Escape: an open "+" add menu first (mockup:
            // Escape closes the menu), then completion panel,
            // then Find bar.
            keyboard::Key::Named(keyboard::key::Named::Escape)
                if self.designer_add_menu_open || self.file_add_menu_open =>
            {
                self.designer_add_menu_open = false;
                self.file_add_menu_open = false;
            }
            keyboard::Key::Named(keyboard::key::Named::Escape) if self.completion_open => {
                self.completion_dismiss();
            }
            keyboard::Key::Named(keyboard::key::Named::Escape)
                if self.find_open && !in_designer =>
            {
                return self.update(Message::FindClose);
            }
            // Tier 1: Escape deselects (and cancels a pending
            // toolbox placement) in the designer.
            keyboard::Key::Named(keyboard::key::Named::Escape)
                if in_designer && self.designer_active != DesignerActive::Flex =>
            {
                self.toolbox_pending = None;
                self.clear_selection();
            }
            // Find bar: Enter next, Shift+Enter previous. The
            // find input has no on_submit, so Enter arrives
            // here Ignored; Enter in the editor is Captured
            // there and never reaches this arm.
            keyboard::Key::Named(keyboard::key::Named::Enter)
                if self.find_open && !in_designer && !dialog_open =>
            {
                return self.update(if modifiers.shift() {
                    Message::FindPrevious
                } else {
                    Message::FindNext
                });
            }
            keyboard::Key::Character(c) if modifiers.command() && in_designer => {
                // Ctrl+S saves from the designer too (Tier 1;
                // it was dead while the designer was focused).
                // Alt excluded: Ctrl+Alt+S is same-size below.
                if c.as_str() == "s" && !modifiers.shift() && !modifiers.alt() {
                    return self.update(Message::Save);
                }
                // Tier 2 layout ops: Ctrl+Alt+letter, designer
                // only. Only Ignored events reach here and
                // Ctrl+Alt+letter inserts no text, so editor
                // and Properties fields are never disturbed.
                if modifiers.alt() && !modifiers.shift() {
                    let op = match c.as_str() {
                        "l" => Some(LayoutOp::AlignLeft),
                        "c" => Some(LayoutOp::AlignCentre),
                        "r" => Some(LayoutOp::AlignRight),
                        "t" => Some(LayoutOp::AlignTop),
                        "m" => Some(LayoutOp::AlignMiddle),
                        "b" => Some(LayoutOp::AlignBottom),
                        "h" => Some(LayoutOp::DistributeHorizontal),
                        "v" => Some(LayoutOp::DistributeVertical),
                        "w" => Some(LayoutOp::SameWidth),
                        "e" => Some(LayoutOp::SameHeight),
                        "s" => Some(LayoutOp::SameBoth),
                        _ => None,
                    };
                    if let Some(op) = op {
                        if self.designer_active != DesignerActive::Flex {
                            self.designer_layout_op(op);
                        }
                    }
                    return Task::none();
                }
                // Undo/redo in the designer: flex history on
                // the Flex tab, flat-form snapshots otherwise.
                if self.designer_active != DesignerActive::Flex {
                    match (c.as_str(), modifiers.shift()) {
                        ("z", false) => self.form_undo_redo(true),
                        ("z", true) | ("y", false) => self.form_undo_redo(false),
                        // Tier 1: select-all / duplicate /
                        // clipboard / lock. Only Ignored
                        // events reach here, so Ctrl+A/C/X/V
                        // inside a Properties field still
                        // edit that field's text.
                        ("a", false) => {
                            if let Some(form) = &self.form {
                                self.selected_controls =
                                    form.controls.iter().map(|c| c.id.clone()).collect();
                                self.selected_control = self.selected_controls.last().cloned();
                                self.prop_coalesce = None;
                                self.log(format!(
                                    "Selected all {} controls.",
                                    self.selected_controls.len()
                                ));
                            }
                        }
                        ("d", false) => self.designer_duplicate_selected(),
                        ("c", false) => self.designer_copy_selected(false),
                        ("x", false) => self.designer_copy_selected(true),
                        ("v", false) => self.designer_paste_controls(),
                        ("l", false) => self.designer_toggle_lock(),
                        _ => {}
                    }
                } else if self.designer_active == DesignerActive::Flex {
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
            }
            keyboard::Key::Character(c) if modifiers.command() && !in_designer && !dialog_open => {
                // Main-window menu shortcuts. Ctrl+X/C/V/A
                // usually arrive Captured by the focused
                // editor (native bindings); reaching here
                // means focus was elsewhere, so route them to
                // the same Edit actions as the menu.
                let message = match (c.as_str(), modifiers.shift()) {
                    ("n", false) => Some(Message::NewProjectDialog),
                    ("o", false) => Some(Message::OpenFolderDialog),
                    ("s", false) => Some(Message::Save),
                    ("s", true) => Some(Message::SaveAsDialog),
                    ("q", false) => Some(Message::Quit),
                    ("z", false) => Some(Message::EditUndo),
                    ("z", true) | ("y", false) => Some(Message::EditRedo),
                    ("x", false) => Some(Message::EditCut),
                    ("c", false) => Some(Message::EditCopy),
                    ("v", false) => Some(Message::EditPaste),
                    ("a", false) => Some(Message::EditSelectAll),
                    ("f", false) => Some(Message::FindOpen),
                    ("=", false) | ("+", true) => Some(Message::ViewZoomIn),
                    ("-", false) => Some(Message::ViewZoomOut),
                    ("0", false) => Some(Message::ViewZoomReset),
                    _ => None,
                };
                if let Some(message) = message {
                    // Edit actions need the editor visible and
                    // open, same rule as the menu enablement.
                    let edit_action = matches!(
                        message,
                        Message::EditUndo
                            | Message::EditRedo
                            | Message::EditCut
                            | Message::EditCopy
                            | Message::EditPaste
                            | Message::EditSelectAll
                            | Message::FindOpen
                    );
                    if !edit_action || (self.editor_visible() && self.editor_path.is_some()) {
                        return self.update(message);
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }

    /// Files with unsaved changes (active buffer + stashed
    /// tabs), for the Quit guard.
    fn dirty_files(&self) -> Vec<PathBuf> {
        let mut dirty: Vec<PathBuf> = Vec::new();
        if self.editor_dirty {
            if let Some(path) = &self.editor_path {
                dirty.push(path.clone());
            }
        }
        for (path, (_, is_dirty)) in &self.file_texts {
            if *is_dirty && !dirty.contains(path) {
                dirty.push(path.clone());
            }
        }
        dirty.sort();
        dirty
    }

    fn has_unsaved_changes(&self) -> bool {
        self.form_dirty || !self.dirty_files().is_empty()
    }

    /// Where the wizard creates the project folder.
    fn wizard_location(&self) -> PathBuf {
        if self.np_location.trim().is_empty() {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
            PathBuf::from(home).join("workspace")
        } else {
            PathBuf::from(self.np_location.trim())
        }
    }

    /// Snapshot the editor buffer onto the undo stack before a
    /// mutation. `coalesce` folds a run of typed characters /
    /// backspaces into the step already on the stack.
    fn editor_push_undo(&mut self, coalesce: bool) {
        if coalesce && self.editor_edit_run {
            return;
        }
        self.editor_edit_run = coalesce;
        let cursor = self.editor.cursor();
        self.editor_undo.push(EditorSnapshot {
            text: self.editor.text(),
            line: cursor.position.line,
            column: cursor.position.column,
        });
        if self.editor_undo.len() > 100 {
            self.editor_undo.remove(0);
        }
        self.editor_redo.clear();
    }

    fn editor_restore(&mut self, snapshot: EditorSnapshot) {
        self.editor = EditorContent::with_text(&snapshot.text);
        self.editor.move_to(cosmic::widget::text_editor::Cursor {
            position: cosmic::widget::text_editor::Position {
                line: snapshot.line,
                column: snapshot.column,
            },
            selection: None,
        });
        self.editor_dirty = true;
        self.outline_dirty = true;
        self.editor_edit_run = false;
        self.completion_dismiss();
    }

    fn editor_undo(&mut self) {
        if let Some(snapshot) = self.editor_undo.pop() {
            let cursor = self.editor.cursor();
            self.editor_redo.push(EditorSnapshot {
                text: self.editor.text(),
                line: cursor.position.line,
                column: cursor.position.column,
            });
            self.editor_restore(snapshot);
        }
    }

    fn editor_redo(&mut self) {
        if let Some(snapshot) = self.editor_redo.pop() {
            let cursor = self.editor.cursor();
            self.editor_undo.push(EditorSnapshot {
                text: self.editor.text(),
                line: cursor.position.line,
                column: cursor.position.column,
            });
            self.editor_restore(snapshot);
        }
    }

    /// Current find matches in the live buffer.
    fn current_find_matches(&self) -> Vec<rustide_core::setup::FindMatch> {
        find_matches(
            &self.editor.text(),
            &self.find_query,
            self.find_case_sensitive,
        )
    }

    /// Jump to match `index` (wrapping), selecting it in the
    /// editor so it is visible — the pinned editor exposes no
    /// match-highlight API, so selection is the highlight.
    fn find_jump(&mut self, index: usize) {
        let matches = self.current_find_matches();
        if matches.is_empty() {
            self.find_index = 0;
            return;
        }
        let index = index % matches.len();
        self.find_index = index;
        let m = matches[index];
        self.editor.move_to(cosmic::widget::text_editor::Cursor {
            position: cosmic::widget::text_editor::Position {
                line: m.line,
                column: m.column,
            },
            selection: None,
        });
        for _ in 0..m.len_chars {
            self.editor
                .perform(EditorAction::Select(EditorMotion::Right));
        }
    }

    /// Stop whatever is running: plain cargo process, debug
    /// session, and/or profile sampling. Shared by the
    /// Run/Stop toggle and the legacy Stop message.
    fn stop_everything(&mut self) {
        let was_debugging = self.dap_status.is_active();
        self.dap_stop();
        let was_profiling = self.profile_running;
        if let Some(stop) = &self.profile_stop {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            self.log(
                "Stopping the profile — the program will be killed and the hot spots so far shown.",
            );
        }
        if !self.stop_run() && !was_debugging && !was_profiling {
            if self.package_busy {
                self.log("Packaging is assembling the .deb — it will finish on its own.");
            } else {
                self.log("Nothing is running.");
            }
        }
    }

    /// Save the active editor buffer to `path` (Save As):
    /// writes the file, switches the editor + tab to the new
    /// path, dirty cleared. Refuses plainly with no file open.
    fn save_as_to(&mut self, path: PathBuf) {
        let Some(old_path) = self.editor_path.clone() else {
            self.log("Save As: no file is open in the editor.");
            return;
        };
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(e) = fs::create_dir_all(parent) {
                    self.log(format!("Save As: cannot create {}: {e}", parent.display()));
                    return;
                }
            }
        }
        match fs::write(&path, self.editor.text()) {
            Ok(()) => {
                self.file_texts.remove(&old_path);
                if let Some(slot) = self.open_files.iter_mut().find(|p| **p == old_path) {
                    *slot = path.clone();
                } else if !self.open_files.contains(&path) {
                    self.open_files.push(path.clone());
                }
                self.editor_path = Some(path.clone());
                self.editor_dirty = false;
                self.rescan_tasks();
                if let Some(project) = &self.project {
                    self.tree = project.tree_files();
                }
                self.log(format!("Saved as {}", path.display()));
            }
            Err(e) => self.log(format!("Save As: cannot write {}: {e}", path.display())),
        }
    }

    /// Run (header button / F5). The rule lives in
    /// `rustide_core::run::plan_run` and is logged before the
    /// exact cargo command: no form open runs the main binary; a
    /// graphical project's form regenerates its UI module (and
    /// gains any missing handler stubs in `src/main.rs`) and
    /// runs `cargo run`; a form in any other project regenerates
    /// `src/bin/<form>.rs` and runs that binary, leaving the
    /// project's own `main.rs` untouched. Either form path adds
    /// the libcosmic dependency to Cargo.toml when absent —
    /// logged, never silent.
    fn run_project(&mut self) {
        if self.dap_status.is_active() {
            self.log(
                "Already debugging — Continue (F5) resumes the debuggee; \
                 Stop ends the session.",
            );
            return;
        }
        let Some(project_path) = self.project.as_ref().map(|p| p.path.clone()) else {
            self.log("No project open — create or open a project first.");
            return;
        };
        if self.running.is_some() {
            self.log("A process is already running — Stop it first.");
            return;
        }
        // Build what is on screen: save the form and the editor
        // before regenerating anything from them.
        if self.form_dirty {
            self.save_form();
        }
        if self.editor_dirty {
            self.save_code();
        }
        let plan = plan_run(&project_path, self.form.as_ref());
        self.log(plan.explanation.clone());
        if plan.ensure_libcosmic && !self.ensure_libcosmic_dep(&project_path) {
            return;
        }
        if let (Some(regen), Some(form)) = (plan.regenerate, self.form.clone()) {
            let (path, code) = match regen {
                RunRegeneration::UiModule => (
                    project_path
                        .join("src")
                        .join(codegen::form_ui_module_file_name(&form)),
                    codegen::form_to_ui_module(&form),
                ),
                RunRegeneration::FormBin => (
                    project_path
                        .join("src")
                        .join("bin")
                        .join(codegen::form_program_file_name(&form)),
                    codegen::form_to_rust_code(&form),
                ),
            };
            let write = path
                .parent()
                .map(std::fs::create_dir_all)
                .unwrap_or(Ok(()))
                .and_then(|()| std::fs::write(&path, code));
            match write {
                Ok(()) => self.log(format!("Regenerated {}.", path.display())),
                Err(e) => {
                    self.log(format!(
                        "Could not write {}: {e} — not running.",
                        path.display()
                    ));
                    return;
                }
            }
            if plan.insert_handler_stubs && !self.insert_missing_handler_stubs(&project_path, &form)
            {
                return;
            }
            // A regenerated file may be new to the Explorer tree.
            if let Some(project) = &self.project {
                self.tree = project.tree_files();
            }
        }
        let args: Vec<&str> = plan.args.iter().map(String::as_str).collect();
        self.spawn_cargo(&args, &plan.label);
    }

    /// Add the pinned libcosmic dependency to the project's
    /// Cargo.toml when the generated form code needs it and it
    /// is absent. Logged when added; false (and logged) when
    /// the manifest cannot be read or written.
    fn ensure_libcosmic_dep(&mut self, project_path: &std::path::Path) -> bool {
        let manifest = project_path.join("Cargo.toml");
        let current = match std::fs::read_to_string(&manifest) {
            Ok(c) => c,
            Err(e) => {
                self.log(format!(
                    "Cannot read {}: {e} — not running.",
                    manifest.display()
                ));
                return false;
            }
        };
        match ensure_libcosmic_dependency(&current) {
            None => true,
            Some(updated) => match std::fs::write(&manifest, updated) {
                Ok(()) => {
                    self.log(format!(
                        "Added the libcosmic dependency to {} (the generated form program needs it).",
                        manifest.display()
                    ));
                    true
                }
                Err(e) => {
                    self.log(format!(
                        "Cannot write {}: {e} — not running.",
                        manifest.display()
                    ));
                    false
                }
            },
        }
    }

    /// Insert any handler stubs the regenerated UI module calls
    /// but `src/main.rs` lacks (a control added in the designer
    /// since the last Run). Existing handlers are never touched.
    /// Keeps the editor tab and its stash in sync with the file.
    fn insert_missing_handler_stubs(
        &mut self,
        project_path: &std::path::Path,
        form: &Form,
    ) -> bool {
        let main_path = project_path.join("src").join("main.rs");
        let mut text = match std::fs::read_to_string(&main_path) {
            Ok(t) => t,
            Err(e) => {
                self.log(format!(
                    "Cannot read {}: {e} — not running.",
                    main_path.display()
                ));
                return false;
            }
        };
        let mut changed = false;
        for (fn_name, stub) in codegen::form_handler_stubs(form) {
            let (updated, inserted) = codegen::insert_stub_if_missing(&text, &stub, &fn_name);
            if inserted {
                text = updated;
                changed = true;
                self.log(format!(
                    "Added event stub {fn_name}() to src/main.rs (new control or menu item in the form)."
                ));
            }
        }
        if changed {
            if let Err(e) = std::fs::write(&main_path, &text) {
                self.log(format!(
                    "Cannot write {}: {e} — not running.",
                    main_path.display()
                ));
                return false;
            }
            if self.editor_path.as_ref() == Some(&main_path) {
                self.editor = EditorContent::with_text(&text);
                self.editor_dirty = false;
                self.rescan_tasks();
                self.recompute_outline();
            }
            if self.file_texts.contains_key(&main_path) {
                self.file_texts.insert(main_path, (text, false));
            }
        }
        true
    }

    /// Spawn `cargo <args...>` in the project dir, streaming output
    /// into the console. Flushes pending flex form changes and
    /// saves the editor first, so Run builds the code on screen,
    /// and runs cargo with `RUST_BACKTRACE=1` /
    /// `CARGO_TERM_COLOR=never` (Milestone 4, spec section 12).
    /// Returns false when there is nothing to run.
    fn spawn_cargo(&mut self, args: &[&str], label: &str) -> bool {
        self.spawn_cargo_env(args, label, &[])
    }

    /// [`Self::spawn_cargo`] with extra environment variables
    /// (the profiler's release+debug-info profile override,
    /// backlog round 5 — set via env so the user's
    /// `Cargo.toml` is never edited).
    fn spawn_cargo_env(&mut self, args: &[&str], label: &str, extra_env: &[(&str, &str)]) -> bool {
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
            &[
                &[("RUST_BACKTRACE", "1"), ("CARGO_TERM_COLOR", "never")][..],
                extra_env,
            ]
            .concat(),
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
                    // A `cargo build` started for a Debug session:
                    // hand its exit code to the Poll tick, which
                    // starts gdb when the build is green.
                    if self.debug_build_pending {
                        self.debug_build_pending = false;
                        self.debug_build_result = Some(code);
                    }
                    // Same shape for the package builder's
                    // release build (backlog round 4): the Poll
                    // tick assembles the .deb only on exit 0.
                    if self.package_build_pending {
                        self.package_build_pending = false;
                        self.package_build_result = Some(code);
                    }
                    // Same shape for the profiler's
                    // release+debug-info build (backlog round
                    // 5): the Poll tick starts sampling only on
                    // exit 0, so a failed build never profiles
                    // a stale binary.
                    if self.profile_build_pending {
                        self.profile_build_pending = false;
                        self.profile_build_result = Some(code);
                    }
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

    /// Kill the running cargo process (whole process group).
    /// Returns true when something was running. The "nothing is
    /// running" note is the caller's job — Stop also ends debug
    /// sessions, so it decides what to log.
    fn stop_run(&mut self) -> bool {
        if let Some(mut running) = self.running.take() {
            running.kill();
            self.run_rx = None;
            self.log("— stopped —");
            true
        } else {
            false
        }
    }

    // --- Tier 1 designer essentials (2026-12-13) ---

    /// Single-select: primary + set both become `id`.
    fn set_selection(&mut self, id: Option<String>) {
        self.selected_controls = id.iter().cloned().collect();
        self.selected_control = id;
        self.prop_coalesce = None;
        self.drag_grabbed = None;
        self.drag_orig.clear();
        self.resize_members.clear();
    }

    /// The movable (unlocked, existing) members of the
    /// selection with their rects, plus how many selected
    /// controls are locked and will be skipped. Group
    /// drag/resize and align/distribute/same-size all act
    /// on exactly this set.
    fn movable_selection(&self) -> (Vec<(String, Rect)>, usize) {
        let mut movable = Vec::new();
        let mut locked = 0;
        if let Some(form) = &self.form {
            for id in self.selection_ids() {
                match form.control(&id) {
                    Some(c) if c.locked => locked += 1,
                    Some(c) => movable.push((id, (c.x, c.y, c.w, c.h))),
                    None => {}
                }
            }
        }
        (movable, locked)
    }

    /// Ctrl-click (Tier 2): add a control to the set (it
    /// becomes primary) or remove it (primary falls back
    /// to the last remaining member). Always logged, so
    /// the toggle is visible even in the popped window.
    fn designer_toggle_select(&mut self, id: String) {
        let name = self
            .form
            .as_ref()
            .and_then(|form| form.control(&id))
            .map(|c| c.name.clone())
            .unwrap_or_else(|| id.clone());
        self.prop_coalesce = None;
        self.drag_grabbed = None;
        self.drag_orig.clear();
        self.resize_members.clear();
        if let Some(pos) = self.selected_controls.iter().position(|s| s == &id) {
            self.selected_controls.remove(pos);
            if self.selected_control.as_deref() == Some(id.as_str()) {
                self.selected_control = self.selected_controls.last().cloned();
            }
            self.log(format!(
                "Removed {name} from selection ({} selected).",
                self.selected_controls.len()
            ));
        } else {
            self.selected_controls.push(id.clone());
            self.selected_control = Some(id);
            self.log(format!(
                "Added {name} to selection ({} selected, {name} is primary).",
                self.selected_controls.len()
            ));
        }
    }

    /// Lasso released (Tier 2): select every VISIBLE
    /// control the band intersects (hidden controls are
    /// not lasso-selectable — Ctrl+A or the hierarchy list
    /// reaches those). Additive (Ctrl-drag) unions with
    /// the current set; plain replaces it. Primary is the
    /// last control the band caught (z-order), or
    /// unchanged when an additive band caught nothing.
    fn designer_lasso_select(&mut self, band: (f32, f32, f32, f32), additive: bool) {
        let hits: Vec<String> = match &self.form {
            Some(form) => form
                .controls
                .iter()
                .filter(|c| c.visible && rect_intersects_lasso((c.x, c.y, c.w, c.h), band))
                .map(|c| c.id.clone())
                .collect(),
            None => Vec::new(),
        };
        self.prop_coalesce = None;
        self.drag_grabbed = None;
        self.drag_orig.clear();
        self.resize_members.clear();
        if additive {
            if hits.is_empty() {
                self.log(format!(
                    "Lasso caught nothing — selection unchanged ({} selected).",
                    self.selected_controls.len()
                ));
                return;
            }
            for id in &hits {
                if !self.selected_controls.contains(id) {
                    self.selected_controls.push(id.clone());
                }
            }
            self.selected_control = hits.last().cloned();
            self.log(format!(
                "Lasso added {} {} ({} selected).",
                hits.len(),
                plural(hits.len(), "control", "controls"),
                self.selected_controls.len()
            ));
        } else if hits.is_empty() {
            self.set_selection(None);
            self.log("Lasso caught nothing — selection cleared.");
        } else {
            self.selected_control = hits.last().cloned();
            self.selected_controls = hits;
            self.log(format!(
                "Lasso selected {} {}.",
                self.selected_controls.len(),
                plural(self.selected_controls.len(), "control", "controls")
            ));
        }
    }

    /// Align / distribute / make-same-size (Tier 2), from
    /// the Properties buttons or Ctrl+Alt+letter. Acts on
    /// the unlocked members only; locked members neither
    /// move nor define the reference box, and the log
    /// says when they were skipped. Same-size copies the
    /// PRIMARY's size (even when the primary is locked —
    /// it is the reference, it does not move), falling
    /// back to the first movable member. One undo entry.
    fn designer_layout_op(&mut self, op: LayoutOp) {
        let (movable, locked) = self.movable_selection();
        let locked_note = if locked > 0 {
            format!(
                " {locked} locked {} skipped — unlock to include.",
                if locked == 1 { "control" } else { "controls" }
            )
        } else {
            String::new()
        };
        if movable.len() < 2 {
            self.log(format!(
                "{} needs at least 2 unlocked selected controls ({} movable).{locked_note}",
                op.label(),
                movable.len()
            ));
            return;
        }
        if op.needs_three() && movable.len() < 3 {
            self.log(format!(
                "{} needs at least 3 unlocked selected controls ({} movable).{locked_note}",
                op.label(),
                movable.len()
            ));
            return;
        }
        let Some(before) = self.form.clone() else {
            return;
        };
        let reference = self
            .selected_control()
            .map(|c| (c.w, c.h))
            .unwrap_or((movable[0].1 .2, movable[0].1 .3));
        let rects: Vec<(i32, i32, u32, u32)> = movable.iter().map(|(_, r)| *r).collect();
        let new_rects = layout_op_rects(op, &rects, reference, before.width, before.height);
        if new_rects == rects {
            self.log(format!(
                "{}: selection already there, nothing moved.{locked_note}",
                op.label()
            ));
            return;
        }
        if let Some(form) = &mut self.form {
            for ((id, _), rect) in movable.iter().zip(&new_rects) {
                form.resize_control(id, rect.0, rect.1, rect.2, rect.3);
            }
        }
        self.push_form_undo(before);
        self.log(format!(
            "{}: {} {}.{locked_note}",
            op.label(),
            movable.len(),
            plural(movable.len(), "control", "controls")
        ));
    }

    fn clear_selection(&mut self) {
        self.set_selection(None);
    }

    /// Ids the group operations (nudge/delete/duplicate/
    /// copy/cut) act on: the multi-selection set, falling
    /// back to the primary for older single-select paths.
    fn selection_ids(&self) -> Vec<String> {
        if !self.selected_controls.is_empty() {
            self.selected_controls.clone()
        } else {
            self.selected_control.iter().cloned().collect()
        }
    }

    /// Push a pre-change form snapshot as one undo entry.
    fn push_form_undo(&mut self, before: Form) {
        self.form_undo_stack.push((self.form_path.clone(), before));
        if self.form_undo_stack.len() > 80 {
            self.form_undo_stack.remove(0);
        }
        self.form_redo_stack.clear();
        self.form_dirty = true;
    }

    /// Snapshot before a Properties edit, coalesced: same
    /// field (key includes the control id) edited again
    /// within 1.2 s shares the entry already pushed, so
    /// typing a name is one undo step, not one per key.
    fn prop_edit_begin(&mut self, field: &str) {
        let key = format!(
            "{field}:{}:{}",
            self.form_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            self.selected_control.as_deref().unwrap_or("-")
        );
        self.coalesced_edit_begin(key);
    }

    /// The coalescing snapshot itself, keyed by the caller
    /// (Properties fields include the control id; menu
    /// fields include their menu/item indices).
    fn coalesced_edit_begin(&mut self, key: String) {
        if let Some((last_key, when)) = &self.prop_coalesce {
            if *last_key == key && when.elapsed() < Duration::from_millis(1200) {
                return;
            }
        }
        if let Some(form) = self.form.clone() {
            self.push_form_undo(form);
        }
        self.prop_coalesce = Some((key, Instant::now()));
    }

    /// Snapshot before a discrete edit (toggle, swatch):
    /// always its own undo entry.
    fn discrete_edit_begin(&mut self) {
        self.prop_coalesce = None;
        if let Some(form) = self.form.clone() {
            self.push_form_undo(form);
        }
    }

    /// One discrete menu-editor operation (Tier 2): apply
    /// to the form, one undo entry when it changed
    /// something, and a visible log line either way — a
    /// move at the edge or a refused op says why instead
    /// of doing a silent nothing.
    fn menu_op(
        &mut self,
        op: impl FnOnce(&mut Form) -> bool,
        done: impl Into<String>,
        refused: impl Into<String>,
    ) {
        let Some(before) = self.form.clone() else {
            self.log("No form open — menus live on a form; open one in the designer first.");
            return;
        };
        let changed = self.form.as_mut().map(op).unwrap_or(false);
        if changed {
            self.push_form_undo(before);
            self.prop_coalesce = None;
            self.log(done);
        } else {
            self.log(refused);
        }
    }

    /// Menu label/shortcut typing: coalesced undo, keyed
    /// by field + indices so typing in one row is one
    /// undo step and switching rows starts a new one.
    fn menu_text_edit(
        &mut self,
        field: &str,
        mi: usize,
        ii: usize,
        ci: Option<usize>,
        op: impl FnOnce(&mut Form),
    ) {
        if self.form.is_none() {
            return;
        }
        let key = format!(
            "menu-{field}:{mi}:{ii}:{ci:?}:{}",
            self.form_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        );
        self.coalesced_edit_begin(key);
        if let Some(form) = &mut self.form {
            op(form);
            self.form_dirty = true;
        }
    }

    /// Delete the selection (Delete key / button). Locked
    /// controls survive and stay selected; one undo entry
    /// for the whole delete (the scariest Tier 1 gap).
    fn designer_delete_selected(&mut self) {
        let ids = self.selection_ids();
        let Some(before) = self.form.clone() else {
            return;
        };
        let mut deleted = 0;
        let mut kept_locked: Vec<String> = Vec::new();
        if let Some(form) = &mut self.form {
            for id in &ids {
                match form.control(id) {
                    Some(c) if c.locked => kept_locked.push(id.clone()),
                    Some(_) => {
                        form.remove_control(id);
                        deleted += 1;
                    }
                    None => {}
                }
            }
        }
        if deleted > 0 {
            self.push_form_undo(before);
            self.log(format!(
                "Deleted {} {}.",
                deleted,
                plural(deleted, "control", "controls")
            ));
        }
        if !kept_locked.is_empty() {
            self.log("Locked controls were not deleted — unlock first (Ctrl+L).");
        }
        self.selected_controls = kept_locked;
        self.selected_control = self.selected_controls.first().cloned();
        self.prop_coalesce = None;
    }

    fn designer_duplicate_selected(&mut self) {
        let ids = self.selection_ids();
        let Some(before) = self.form.clone() else {
            return;
        };
        let mut new_ids = Vec::new();
        if let Some(form) = &mut self.form {
            for id in &ids {
                if let Some(new_id) = form.duplicate_control(id) {
                    new_ids.push(new_id);
                }
            }
        }
        if new_ids.is_empty() {
            return;
        }
        self.push_form_undo(before);
        self.selected_control = new_ids.last().cloned();
        self.selected_controls = new_ids;
        self.log("Duplicated selection (offset +16,+16, fresh names; handler stubs not copied).");
    }

    fn designer_copy_selected(&mut self, cut: bool) {
        let ids = self.selection_ids();
        let Some(form) = &self.form else { return };
        let copies: Vec<Control> = ids
            .iter()
            .filter_map(|id| form.control(id).cloned())
            .collect();
        if copies.is_empty() {
            return;
        }
        let n = copies.len();
        self.control_clipboard = copies;
        if cut {
            // Cut = copy + delete, locked controls stay
            // (but are still copied).
            self.designer_delete_selected();
            self.log(format!("Cut {} {}.", n, plural(n, "control", "controls")));
        } else {
            self.log(format!(
                "Copied {} {} — Ctrl+V pastes.",
                n,
                plural(n, "control", "controls")
            ));
        }
    }

    fn designer_paste_controls(&mut self) {
        if self.control_clipboard.is_empty() {
            self.log("Nothing to paste — copy a control first (Ctrl+C).");
            return;
        }
        let Some(before) = self.form.clone() else {
            return;
        };
        let sources = self.control_clipboard.clone();
        let new_ids = match &mut self.form {
            Some(form) => form.paste_controls(&sources),
            None => Vec::new(),
        };
        if new_ids.is_empty() {
            return;
        }
        self.push_form_undo(before);
        self.selected_control = new_ids.last().cloned();
        self.selected_controls = new_ids;
        self.log("Pasted (offset +16,+16, fresh names, unlocked).");
    }

    fn designer_z_order(&mut self, op: ZOrder) {
        // Primary only: z-order of a group is Tier 2
        // multi-select territory; report says so plainly.
        let Some(id) = self.selected_control.clone() else {
            return;
        };
        let Some(before) = self.form.clone() else {
            return;
        };
        let changed = match &mut self.form {
            Some(form) => match op {
                ZOrder::Front => form.bring_to_front(&id),
                ZOrder::Back => form.send_to_back(&id),
                ZOrder::Forward => form.bring_forward(&id),
                ZOrder::Backward => form.send_backward(&id),
            },
            None => false,
        };
        if changed {
            self.push_form_undo(before);
        }
    }

    fn designer_toggle_lock(&mut self) {
        let ids = self.selection_ids();
        let Some(before) = self.form.clone() else {
            return;
        };
        // Lock all if any is unlocked, else unlock all.
        let target = ids
            .iter()
            .any(|id| before.control(id).is_some_and(|c| !c.locked));
        let mut changed = false;
        if let Some(form) = &mut self.form {
            for id in &ids {
                if let Some(c) = form.control_mut(id) {
                    if c.locked != target {
                        c.locked = target;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.push_form_undo(before);
            self.log(if target {
                "Locked selection — move/resize/delete blocked until unlocked."
            } else {
                "Unlocked selection."
            });
        }
    }

    /// Arrow-key nudge / Ctrl+arrow resize for the whole
    /// selection (locked controls skip). Repeated presses
    /// within 1.2 s coalesce into one undo entry.
    fn designer_nudge(&mut self, dx: i32, dy: i32, resize: bool) {
        let ids = self.selection_ids();
        let Some(before) = self.form.clone() else {
            return;
        };
        if let Some(form) = &mut self.form {
            let (fw, fh) = (form.width, form.height);
            for id in &ids {
                let Some(c) = form.control(id) else { continue };
                if c.locked {
                    continue;
                }
                let rect = (c.x, c.y, c.w, c.h);
                if resize {
                    let r = resize_by_key(rect, dx, dy, fw, fh);
                    form.resize_control(id, r.0, r.1, r.2, r.3);
                } else {
                    let (x, y) = nudge_rect(rect, dx, dy, fw, fh);
                    form.move_control(id, x, y);
                }
            }
        }
        if self.form.as_ref() != Some(&before) {
            // Coalesce a run of nudges into one undo entry.
            let key = format!("nudge:{}", ids.join(","));
            let coalesce = self
                .prop_coalesce
                .as_ref()
                .is_some_and(|(k, when)| *k == key && when.elapsed() < Duration::from_millis(1200));
            if coalesce {
                self.form_dirty = true;
            } else {
                self.push_form_undo(before);
            }
            self.prop_coalesce = Some((key, Instant::now()));
        }
    }

    /// Begin a canvas move/resize gesture: hold a pre-gesture
    /// form clone. It becomes the gesture's single undo entry
    /// only if the gesture actually changes the form
    /// (Mockup Maker snapshot-on-first-move pattern).
    fn begin_form_gesture(&mut self) {
        self.gesture_before = self.form.clone();
    }

    /// The gesture changed the form: push its pre-gesture
    /// snapshot as one undo entry (cap 80, redo cleared).
    fn commit_form_gesture_change(&mut self) {
        if let Some(before) = self.gesture_before.take() {
            self.form_undo_stack.push((self.form_path.clone(), before));
            if self.form_undo_stack.len() > 80 {
                self.form_undo_stack.remove(0);
            }
            self.form_redo_stack.clear();
        }
        self.form_dirty = true;
    }

    /// Flat-form undo/redo over whole-form snapshots. Only
    /// entries for the currently open form path apply, so
    /// switching forms can never restore another form.
    fn form_undo_redo(&mut self, undo: bool) {
        let (from, to) = if undo {
            (&mut self.form_undo_stack, &mut self.form_redo_stack)
        } else {
            (&mut self.form_redo_stack, &mut self.form_undo_stack)
        };
        let Some(pos) = from.iter().rposition(|(path, _)| *path == self.form_path) else {
            return;
        };
        let (_, snapshot) = from.remove(pos);
        if let Some(current) = self.form.take() {
            to.push((self.form_path.clone(), current));
        }
        self.form = Some(snapshot);
        // Keep the selection when the controls still exist.
        if let Some(form) = &self.form {
            self.selected_controls
                .retain(|id| form.control(id).is_some());
        } else {
            self.selected_controls.clear();
        }
        if self
            .selected_control
            .as_ref()
            .is_none_or(|id| !self.selected_controls.contains(id))
        {
            self.selected_control = self.selected_controls.last().cloned();
        }
        self.prop_coalesce = None;
        self.gesture_before = None;
        self.resize_orig = None;
        self.drag_grabbed = None;
        self.drag_orig.clear();
        self.resize_members.clear();
        self.form_dirty = true;
    }

    fn can_form_undo(&self) -> bool {
        self.form_undo_stack
            .iter()
            .any(|(path, _)| *path == self.form_path)
    }

    fn can_form_redo(&self) -> bool {
        self.form_redo_stack
            .iter()
            .any(|(path, _)| *path == self.form_path)
    }

    /// Double-click a control: switch to the Code tab and insert its
    /// event stub into src/main.rs if it is missing, cursor on the stub.
    fn open_event_stub(&mut self, control_id: &str) {
        let event = self
            .form
            .as_ref()
            .and_then(|f| f.control(control_id))
            .map(|c| codegen::default_event_name(c.kind).to_string());
        if let Some(event) = event {
            self.open_event_stub_for(control_id, &event);
        }
    }

    /// Events-list click (Tier 1): insert the named
    /// event's handler stub if missing, jump to it.
    fn open_event_stub_for(&mut self, control_id: &str, event: &str) {
        let Some(form) = &self.form else { return };
        let Some(control) = form.control(control_id).cloned() else {
            return;
        };
        let stub = codegen::event_stub_for(&control, event);
        let fn_name = codegen::stub_fn_name_for(&control, event);
        self.open_stub(stub, fn_name);
    }

    /// Menu item handler row (Tier 2): insert/jump to the
    /// item's stub in src/main.rs, with the exact deduped
    /// name generated code calls. Separators and submenu
    /// parents have no handler — say so, never silent.
    fn open_menu_item_stub(&mut self, mi: usize, ii: usize, ci: Option<usize>) {
        let Some(form) = self.form.clone() else {
            self.log("No form open — open a form in the designer first.");
            return;
        };
        let Some(item) = form.menu_item(mi, ii, ci).cloned() else {
            self.log("That menu item is gone.");
            return;
        };
        if item.separator {
            self.log("Separators have no handler — make it an item first.");
            return;
        }
        if item.is_submenu() {
            self.log(format!(
                "'{}' is a submenu — its items carry the handlers.",
                item.label
            ));
            return;
        }
        let Some(fn_name) = codegen::menu_handler_name_for(&form, mi, ii, ci) else {
            self.log("That menu item has no handler to open.");
            return;
        };
        let menu_label = form
            .menus
            .get(mi)
            .map(|menu| menu.label.clone())
            .unwrap_or_default();
        let stub = codegen::menu_item_stub_named(&form.name, &menu_label, &item, &fn_name);
        self.open_stub(stub, fn_name);
    }

    /// Shared stub insertion: open src/main.rs, insert the
    /// stub if missing, jump to it. No project / no
    /// main.rs is a visible log line, not a silent return.
    fn open_stub(&mut self, stub: String, fn_name: String) {
        let Some(project) = &self.project else {
            self.log("No project open — handler stubs live in the project's src/main.rs.");
            return;
        };
        let main_path = project.main_rs_path();
        if self.editor_path.as_deref() != Some(main_path.as_path()) {
            if main_path.exists() {
                self.load_code_file(&main_path);
            } else {
                self.log("No src/main.rs to put the event stub in.");
                return;
            }
        }
        let (text, inserted) =
            codegen::insert_stub_if_missing(&self.editor.text(), &stub, &fn_name);
        if inserted {
            self.editor = EditorContent::with_text(&text);
            self.editor_dirty = true;
            self.log(format!("Added event stub {fn_name}() to src/main.rs"));
        }
        self.show_code_pane();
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
    }

    /// Whether `fn_name` already exists in src/main.rs
    /// (editor buffer when that file is open, else disk),
    /// for the Events list checkmarks.
    fn handler_exists(&self, fn_name: &str) -> bool {
        let needle = format!("fn {fn_name}(");
        if let Some(project) = &self.project {
            let main_path = project.main_rs_path();
            if self.editor_path.as_deref() == Some(main_path.as_path()) {
                return self.editor.text().contains(&needle);
            }
            if let Ok(text) = fs::read_to_string(&main_path) {
                return text.contains(&needle);
            }
        }
        self.editor.text().contains(&needle)
    }

    /// Generate a complete libcosmic program from the open form
    /// into `src/bin/<form>.rs` in the open project (layout-sketch
    /// backlog round: the old button printed a commented sketch to
    /// the console; the output is a real, compilable binary now,
    /// and Cargo picks it up as an extra bin target without
    /// touching the project's own `src/main.rs`). Refuses to
    /// overwrite a file that does not carry the generated marker,
    /// so hand-written code is never clobbered.
    fn generate_form_program(&mut self) {
        let Some(form) = self.form.clone() else {
            self.log("No form open — nothing to generate.");
            return;
        };
        let Some(project_path) = self.project.as_ref().map(|p| p.path.clone()) else {
            self.log("No project open — open a project first, the program is written into it.");
            return;
        };
        let file_name = codegen::form_program_file_name(&form);
        let bin_stem = file_name.trim_end_matches(".rs").to_string();
        let path = project_path.join("src").join("bin").join(&file_name);
        if let Ok(existing) = std::fs::read_to_string(&path) {
            if !existing.contains(codegen::GENERATED_PROGRAM_MARKER) {
                self.log(format!(
                    "{} already exists and was not generated by RustyIDE — not overwriting it.",
                    path.display()
                ));
                self.bottom_tab = BottomTab::Console;
                return;
            }
        }
        if !self.ensure_libcosmic_dep(&project_path) {
            self.bottom_tab = BottomTab::Console;
            return;
        }
        let code = codegen::form_to_rust_code(&form);
        let write = path
            .parent()
            .map(std::fs::create_dir_all)
            .unwrap_or(Ok(()))
            .and_then(|()| std::fs::write(&path, code));
        match write {
            Ok(()) => self.log(format!(
                "Generated program: {} — Run (F5) regenerates and launches the \
                 open form; by hand it is `cargo run --bin {bin_stem}`.",
                path.display()
            )),
            Err(e) => self.log(format!("Could not write {}: {e}", path.display())),
        }
        self.bottom_tab = BottomTab::Console;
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

impl App {
    /// Shortcut table for menu labels. The shortcuts
    /// themselves run in the `IcedEvent` arm (main window)
    /// and natively in the editor (Ctrl+X/C/V/A).
    fn menu_key_binds() -> HashMap<cosmic::widget::menu::key_bind::KeyBind, MenuAction> {
        use cosmic::widget::menu::key_bind::{KeyBind, Modifier};
        let mut binds = HashMap::new();
        let mut bind = |modifiers: Vec<Modifier>, key: &str, action: MenuAction| {
            binds.insert(
                KeyBind {
                    modifiers,
                    key: keyboard::Key::Character(key.into()),
                },
                action,
            );
        };
        bind(vec![Modifier::Ctrl], "n", MenuAction::NewProject);
        bind(vec![Modifier::Ctrl], "o", MenuAction::OpenFolder);
        bind(vec![Modifier::Ctrl], "s", MenuAction::Save);
        bind(
            vec![Modifier::Ctrl, Modifier::Shift],
            "s",
            MenuAction::SaveAs,
        );
        bind(vec![Modifier::Ctrl], "q", MenuAction::Quit);
        bind(vec![Modifier::Ctrl], "z", MenuAction::Undo);
        bind(vec![Modifier::Ctrl, Modifier::Shift], "z", MenuAction::Redo);
        bind(vec![Modifier::Ctrl], "x", MenuAction::Cut);
        bind(vec![Modifier::Ctrl], "c", MenuAction::Copy);
        bind(vec![Modifier::Ctrl], "v", MenuAction::Paste);
        bind(vec![Modifier::Ctrl], "a", MenuAction::SelectAll);
        bind(vec![Modifier::Ctrl], "f", MenuAction::Find);
        bind(vec![Modifier::Ctrl], "=", MenuAction::ZoomIn);
        bind(vec![Modifier::Ctrl], "-", MenuAction::ZoomOut);
        bind(vec![Modifier::Ctrl], "0", MenuAction::ZoomReset);
        binds
    }

    /// Is the code editor the visible pane? Edit-menu
    /// actions act on the editor buffer, so they disable
    /// honestly while the designer whole pane or a
    /// whole-centre panel (Git/DB/Icon/AI) covers it instead
    /// of editing a hidden buffer.
    fn editor_visible(&self) -> bool {
        self.code_pane_visible()
    }

    /// File/Edit/View dropdowns. Every item is real; disabled
    /// items are dimmed by the menu widget (no dead entries),
    /// toggles carry checkmarks from live state, and View
    /// toggles send the same messages as Settings (one source
    /// of truth: `self.settings`).
    fn menu_bar_view(&self) -> Element<'_, Message> {
        use cosmic::widget::menu::{self, ItemHeight, ItemWidth};
        use cosmic::widget::RcElementWrapper;
        let binds = Self::menu_key_binds();
        let entry = |label: &'static str, action: MenuAction, enabled: bool| {
            menu::Item::Entry(menu::Entry::new(label, action).enabled(enabled))
        };
        let check = |label: &'static str, checked: bool, action: MenuAction| {
            menu::Item::CheckBox(label, None, checked, action)
        };

        let has_file = self.editor_path.is_some();
        let can_save = has_file || self.form.is_some();
        let file_items = vec![
            entry("New Project…", MenuAction::NewProject, true),
            entry("Import Project…", MenuAction::ImportProject, true),
            entry("Open Folder…", MenuAction::OpenFolder, true),
            menu::Item::Divider,
            entry("Save", MenuAction::Save, can_save),
            entry("Save As…", MenuAction::SaveAs, has_file),
            menu::Item::Divider,
            entry("Quit RustyIDE", MenuAction::Quit, true),
        ];

        let editor = self.editor_visible() && has_file;
        let has_selection = self
            .editor
            .selection()
            .map(|sel| !sel.is_empty())
            .unwrap_or(false);
        let edit_items = vec![
            entry(
                "Undo",
                MenuAction::Undo,
                editor && !self.editor_undo.is_empty(),
            ),
            entry(
                "Redo",
                MenuAction::Redo,
                editor && !self.editor_redo.is_empty(),
            ),
            menu::Item::Divider,
            entry("Cut", MenuAction::Cut, editor && has_selection),
            entry("Copy", MenuAction::Copy, editor && has_selection),
            // Paste stays enabled with an editor open: the
            // platform clipboard cannot be peeked synchronously
            // to grey it when empty; pasting empty does nothing
            // and says so in the Terminal.
            entry("Paste", MenuAction::Paste, editor),
            entry(
                "Select All",
                MenuAction::SelectAll,
                editor && !self.editor.is_empty(),
            ),
            menu::Item::Divider,
            entry("Find…", MenuAction::Find, editor),
        ];

        let settings = &self.settings;
        let panel = |sidebar: Sidebar| {
            if sidebar == Sidebar::Explorer {
                // Explorer shows only in the code pane (the
                // designer whole pane has no Explorer column).
                self.code_pane_visible() && !self.explorer_collapsed
            } else {
                self.sidebar == sidebar && !self.explorer_collapsed
            }
        };
        let view_items = vec![
            check(
                "Project Explorer",
                panel(Sidebar::Explorer),
                MenuAction::ViewExplorer,
            ),
            check("Source Control", panel(Sidebar::Git), MenuAction::ViewGit),
            check(
                "Database",
                panel(Sidebar::Database),
                MenuAction::ViewDatabase,
            ),
            check("Icon Editor", panel(Sidebar::Icon), MenuAction::ViewIcon),
            check("AI Assistant", panel(Sidebar::Ai), MenuAction::ViewAi),
            menu::Item::Divider,
            check(
                "Designer Window",
                self.designer_placement == DesignerPlacement::PoppedOut,
                MenuAction::ViewDesigner,
            ),
            check(
                "Toolbox",
                settings.show_toolbox,
                MenuAction::ViewToolbox(!settings.show_toolbox),
            ),
            check(
                "Properties",
                settings.show_properties,
                MenuAction::ViewProperties(!settings.show_properties),
            ),
            check(
                "Grid Snap",
                settings.designer_grid_snap,
                MenuAction::ViewGridSnap(!settings.designer_grid_snap),
            ),
            menu::Item::Divider,
            check(
                "Bottom Panel (Terminal)",
                settings.show_bottom_panel,
                MenuAction::ViewBottomPanel(!settings.show_bottom_panel),
            ),
            check(
                "Status Bar",
                settings.show_status_bar,
                MenuAction::ViewStatusBar(!settings.show_status_bar),
            ),
            check(
                "Outline",
                settings.show_outline,
                MenuAction::ViewOutline(!settings.show_outline),
            ),
            check(
                "Breadcrumbs",
                settings.show_breadcrumbs,
                MenuAction::ViewBreadcrumbs(!settings.show_breadcrumbs),
            ),
            menu::Item::Divider,
            entry(
                "Zoom In",
                MenuAction::ZoomIn,
                settings.editor_font_size < settings::EDITOR_FONT_SIZE_MAX,
            ),
            entry(
                "Zoom Out",
                MenuAction::ZoomOut,
                settings.editor_font_size > settings::EDITOR_FONT_SIZE_MIN,
            ),
            entry(
                "Reset Zoom",
                MenuAction::ZoomReset,
                settings.editor_font_size != settings::EDITOR_FONT_SIZE_DEFAULT,
            ),
            menu::Item::Folder(
                "Theme",
                ThemeId::ALL
                    .iter()
                    .map(|theme| {
                        menu::Item::CheckBox(
                            theme.label(),
                            None,
                            settings.theme == *theme,
                            MenuAction::Theme(*theme),
                        )
                    })
                    .collect(),
            ),
            menu::Item::Divider,
            entry("Toggle Maximize", MenuAction::ToggleMaximize, true),
        ];

        let root = |label: &'static str, items: Vec<menu::Item<MenuAction, &'static str>>| {
            menu::Tree::with_children(
                RcElementWrapper::new(Element::from(menu::root(label))),
                menu::items(&binds, items),
            )
        };
        let roots = Self::header_menu_roots();
        menu::bar(vec![
            root(roots[0], file_items),
            root(roots[1], edit_items),
            root(roots[2], view_items),
        ])
        .item_height(ItemHeight::Dynamic(36))
        .item_width(ItemWidth::Uniform(260))
        .spacing(1.0)
        .into()
    }

    /// Is anything running that the Run/Stop toggle stops?
    /// Plain cargo run/check, a debug session, or profiling.
    fn run_stop_active(&self) -> bool {
        self.running.is_some() || self.dap_status.is_active() || self.profile_running
    }

    /// The one Run/Stop toggle button (Joel): idle it reads
    /// "▶ Run" and hovers green; while anything runs the same
    /// button is red and reads "■ Stop". No separate Stop
    /// button exists anywhere in the header, rail, or tabs.
    fn run_stop_button(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let active = self.run_stop_active();
        let (label, fill, on_fill) = if active {
            ("■ Stop", palette.stop_red, palette.on_stop_red)
        } else {
            ("▶ Run", palette.run_green, palette.on_run_green)
        };
        let style = move |background: Option<&'static str>, text: &'static str| {
            cosmic::widget::button::Style {
                background: background.map(|hex| cosmic::iced::Background::Color(hex_color(hex))),
                text_color: Some(hex_color(text)),
                border_radius: 7.0.into(),
                ..Default::default()
            }
        };
        // Idle: accent fill (mockup Run), green on hover/press
        // (Joel). Active: red fill in every state.
        let (idle_bg, idle_text) = (palette.accent, palette.on_accent);
        widget::button::custom(widget::text(label))
            .class(cosmic::theme::Button::Custom {
                active: Box::new(move |_focused, _theme| {
                    if active {
                        style(Some(fill), on_fill)
                    } else {
                        style(Some(idle_bg), idle_text)
                    }
                }),
                hovered: Box::new(move |_focused, _theme| style(Some(fill), on_fill)),
                pressed: Box::new(move |_focused, _theme| style(Some(fill), on_fill)),
                disabled: Box::new(move |_theme| style(Some(idle_bg), idle_text)),
            })
            .padding([6, 12])
            .on_press(Message::RunStopToggle)
            .into()
    }

    fn quit_dialog(&self) -> Element<'_, Message> {
        let dirty = self.dirty_files();
        let mut items: Vec<Element<'_, Message>> =
            vec![
                widget::text("These files have unsaved changes. Save them before quitting?").into(),
            ];
        for path in &dirty {
            items.push(widget::text(format!("• {}", path.display())).into());
        }
        if self.form_dirty {
            items.push(widget::text("• the open form (designer)").into());
        }
        widget::dialog::dialog()
            .title("Quit RustyIDE")
            .control(widget::column(items).spacing(4))
            .primary_action(
                widget::button::suggested("Save and Quit").on_press(Message::QuitSaveAndQuit),
            )
            .secondary_action(
                widget::button::standard("Discard and Quit").on_press(Message::QuitDiscardAndQuit),
            )
            .tertiary_action(widget::button::text("Cancel").on_press(Message::QuitCancel))
            .max_width(520.0)
            .into()
    }

    fn save_as_dialog(&self) -> Element<'_, Message> {
        widget::dialog::dialog()
            .title("Save As")
            .control(widget::text(
                "Type the full path to save the current file as. \
                 The editor switches to the new path.",
            ))
            .control(
                widget::text_input("/path/to/file.rs", self.save_as_path.as_str())
                    .on_input(Message::SaveAsPathChanged)
                    .width(Length::Fill),
            )
            .primary_action(
                widget::button::suggested("Save As").on_press(Message::SaveAsPathSubmit),
            )
            .secondary_action(widget::button::text("Cancel").on_press(Message::SaveAsPicked(None)))
            .max_width(560.0)
            .into()
    }

    /// Inline name/target error for the wizard's first
    /// screen, or `None` when Create may proceed. Empty name
    /// is a hint, not an error, until the user types.
    fn wizard_name_error(&self) -> Option<String> {
        match validate_project_name(&self.np_name) {
            Err(e) => {
                if self.np_name.trim().is_empty() {
                    None
                } else {
                    Some(e)
                }
            }
            Ok(slug) => {
                let dir = self.wizard_location().join(&slug);
                if dir.exists()
                    && std::fs::read_dir(&dir)
                        .map(|mut d| d.next().is_some())
                        .unwrap_or(false)
                {
                    Some(format!(
                        "{} already exists and is not empty.",
                        dir.display()
                    ))
                } else {
                    None
                }
            }
        }
    }

    fn wizard_can_create(&self) -> bool {
        validate_project_name(&self.np_name).is_ok() && self.wizard_name_error().is_none()
    }

    /// One Gambas-style project-type card: glyph + title +
    /// description, accent-highlighted when selected (Pluto
    /// #3E88FF instead of Gambas green), hover #434343.
    /// Click selects; double-click selects and creates.
    fn wizard_card(&self, kind: ProjectKind) -> Element<'_, Message> {
        let palette = self.palette();
        let selected = self.np_kind == kind;
        let style = move |bg: Option<Color>, border: &'static str, width: f32| {
            cosmic::widget::button::Style {
                background: bg.map(cosmic::iced::Background::Color),
                text_color: Some(hex_color(palette.text)),
                border_radius: 8.0.into(),
                border_width: width,
                border_color: hex_color(border),
                ..Default::default()
            }
        };
        let card = widget::button::custom(
            widget::column(vec![
                widget::row(vec![
                    widget::text(kind.glyph())
                        .size(20)
                        .class(cosmic::theme::Text::Color(hex_color(palette.accent_text)))
                        .into(),
                    widget::text(kind.card_title()).size(16).into(),
                ])
                .spacing(10)
                .align_y(cosmic::iced::Alignment::Center)
                .into(),
                widget::text(kind.description())
                    .size(13)
                    .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                    .into(),
            ])
            .spacing(10),
        )
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |focused, _theme| {
                if selected {
                    style(
                        Some(hex_color_alpha(palette.accent, 0.28)),
                        palette.accent,
                        2.0,
                    )
                } else if focused {
                    style(Some(hex_color(palette.background)), palette.accent, 1.0)
                } else {
                    style(Some(hex_color(palette.background)), palette.border, 1.0)
                }
            }),
            hovered: Box::new(move |_focused, _theme| {
                if selected {
                    style(
                        Some(hex_color_alpha(palette.accent, 0.38)),
                        palette.accent,
                        2.0,
                    )
                } else {
                    style(Some(hex_color(palette.hover)), palette.border, 1.0)
                }
            }),
            pressed: Box::new(move |_focused, _theme| {
                style(
                    Some(hex_color_alpha(palette.accent, 0.38)),
                    palette.accent,
                    2.0,
                )
            }),
            disabled: Box::new(move |_theme| {
                style(Some(hex_color(palette.background)), palette.border, 1.0)
            }),
        })
        .padding([14, 16])
        .width(Length::Fill)
        .height(Length::Fixed(118.0))
        .on_press(Message::NewProjectKindSelected(kind));
        cosmic::iced::widget::mouse_area(card)
            .on_double_click(Message::NewProjectKindDoubleClicked(kind))
            .into()
    }

    /// New Project wizard. First screen is Gambas's "Select a
    /// project" (Erin, 2026-12-13, gambaswiki screenshot):
    /// name field at top, 2-column grid of project-type
    /// cards, location row, Create / Cancel bottom-right —
    /// in Pluto colours. Create makes the project straight
    /// away with the current options; "Options…" keeps
    /// Joel's project-space / toolchain / summary steps
    /// (git, README, license, toolchain pin, first check),
    /// every choice still changing what Create writes.
    fn wizard_dialog(&self) -> Element<'_, Message> {
        let step = self.wizard_step.min(3);
        let palette = self.palette();
        let toggle = |label: &str, value: bool, message: fn(bool) -> Message| {
            widget::row(vec![
                widget::checkbox(value).on_toggle(message).into(),
                widget::text(label.to_string()).width(Length::Fill).into(),
            ])
            .spacing(8)
            .into()
        };
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        if step == 0 {
            // Gambas: name first, focused, validated inline.
            items.push(
                widget::text_input("HelloWorld", self.np_name.as_str())
                    .id(WidgetId::new(NP_NAME_ID))
                    .on_input(Message::NewProjectNameChanged)
                    .on_submit(|_| Message::NewProjectCreate)
                    .width(Length::Fill)
                    .into(),
            );
            if let Some(error) = self.wizard_name_error() {
                items.push(
                    widget::text(error)
                        .size(13)
                        .class(cosmic::theme::Text::Color(hex_color(palette.highlight)))
                        .into(),
                );
            } else if self.np_name.trim().is_empty() {
                items.push(
                    widget::text("Give the project a name, pick a type, then Create.")
                        .size(13)
                        .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                        .into(),
                );
            } else if let Ok(slug) = validate_project_name(&self.np_name) {
                items.push(
                    widget::text(format!(
                        "Creates {}",
                        self.wizard_location().join(slug).display()
                    ))
                    .size(13)
                    .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                    .into(),
                );
            }
            // 2-column card grid, Gambas order.
            let kinds = ProjectKind::all();
            for pair in kinds.chunks(2) {
                let mut row: Vec<Element<'_, Message>> =
                    pair.iter().map(|kind| self.wizard_card(*kind)).collect();
                if row.len() == 1 {
                    row.push(widget::text("").width(Length::Fill).into());
                }
                items.push(widget::row(row).spacing(10).into());
            }
            items.push(
                widget::row(vec![
                    widget::text("Create it inside:").into(),
                    widget::text_input("~/workspace", self.np_location.as_str())
                        .on_input(Message::NewProjectLocationChanged)
                        .width(Length::Fill)
                        .into(),
                ])
                .spacing(8)
                .align_y(cosmic::iced::Alignment::Center)
                .into(),
            );
        } else {
            let titles = ["Select a project", "Project space", "Toolchain", "Summary"];
            items.push(widget::text(format!("Step {} of 4 — {}", step + 1, titles[step])).into());
            match step {
                1 => {
                    let space = match self.np_kind {
                        ProjectKind::Graphical => {
                            "Creates: Cargo.toml (pinned libcosmic), src/main.rs \
                             (your handlers), src/f_main_ui.rs (generated form \
                             window), forms/FMain.form.json (Hello button)."
                        }
                        ProjectKind::Database => {
                            "Creates: Cargo.toml (pinned libcosmic + rusqlite), \
                             src/main.rs (your handlers), src/db.rs (SQLite starter), \
                             src/f_main_ui.rs (generated form window), \
                             forms/FMain.form.json (Load notes button)."
                        }
                        ProjectKind::Console => {
                            "Creates: Cargo.toml, src/main.rs (hello). \
                             Add forms later from the designer."
                        }
                        ProjectKind::Kde => {
                            "Creates: Cargo.toml (cxx-qt), build.rs (QML module),                              src/main.rs (Qt engine), qml/main.qml (window + button).                              Code project — the form designer targets COSMIC today.                              Build needs Qt 6 dev libraries + CMake."
                        }
                        ProjectKind::Gnome => {
                            "Creates: Cargo.toml (gtk4-rs), src/main.rs (GTK window,                              HeaderBar client-side decorations, button handler).                              Code project — the form designer targets COSMIC today.                              Build needs system GTK 4 dev libraries."
                        }
                        ProjectKind::Library => {
                            "Creates: Cargo.toml, src/lib.rs with a starter function."
                        }
                    };
                    items.push(widget::text(space).into());
                    items.push(toggle(
                        "Initialise a git repository (git init)",
                        self.wizard_options.git_init,
                        Message::WizardGitInitToggled,
                    ));
                    items.push(toggle(
                        "Starter README.md",
                        self.wizard_options.readme,
                        Message::WizardReadmeToggled,
                    ));
                    items.push(widget::text("License:").into());
                    for license in LicenseChoice::all() {
                        let selected = self.wizard_options.license == license;
                        let label =
                            format!("{} {}", if selected { "✓" } else { " " }, license.label());
                        let button = if selected {
                            widget::button::standard(label)
                        } else {
                            widget::button::text(label)
                        };
                        items.push(
                            button
                                .on_press(Message::WizardLicenseSelected(license))
                                .width(Length::Fill)
                                .into(),
                        );
                    }
                }
                2 => {
                    items.push(
                        widget::text("Detected on this machine (the real commands were run):")
                            .into(),
                    );
                    match &self.toolchain_report {
                        Some(report) => {
                            for tool in [
                                &report.rustc,
                                &report.cargo,
                                &report.rust_analyzer,
                                &report.gdb,
                            ] {
                                items.push(widget::text(tool.summary_line()).into());
                                items.push(widget::text(tool.hint).size(12).into());
                            }
                            if report.channels().is_empty() {
                                items.push(
                                    widget::text(
                                        "rustup toolchains: none reported (rustup not found \
                                         or no toolchains installed) — the project will \
                                         use whatever rustc/cargo are on PATH.",
                                    )
                                    .into(),
                                );
                            } else {
                                items.push(
                                    widget::text(
                                        "Pin a toolchain channel in rust-toolchain.toml \
                                         (imports it into the project space), or use the \
                                         system default:",
                                    )
                                    .into(),
                                );
                                let none_selected = self.wizard_options.toolchain_channel.is_none();
                                items.push(
                                    widget::button::text(format!(
                                        "{} System default{}",
                                        if none_selected { "✓" } else { " " },
                                        report
                                            .rustup_default
                                            .as_ref()
                                            .map(|d| format!(" ({d})"))
                                            .unwrap_or_default()
                                    ))
                                    .on_press(Message::WizardToolchainSelected(None))
                                    .width(Length::Fill)
                                    .into(),
                                );
                                for channel in report.channels() {
                                    let selected = self.wizard_options.toolchain_channel.as_deref()
                                        == Some(channel.as_str());
                                    let button = if selected {
                                        widget::button::standard(format!("✓ {channel}"))
                                    } else {
                                        widget::button::text(format!("  {channel}"))
                                    };
                                    items.push(
                                        button
                                            .on_press(Message::WizardToolchainSelected(Some(
                                                channel,
                                            )))
                                            .width(Length::Fill)
                                            .into(),
                                    );
                                }
                            }
                        }
                        None => {
                            items.push(widget::text("Detecting…").into());
                        }
                    }
                }
                _ => {
                    let slug = validate_project_name(&self.np_name)
                        .unwrap_or_else(|_| self.np_name.trim().to_string());
                    let dir = self.wizard_location().join(slug);
                    items.push(
                        widget::text(format!("Create {} project", self.np_kind.label())).into(),
                    );
                    items.push(widget::text(format!("Folder: {}", dir.display())).into());
                    items.push(
                        widget::text(format!(
                            "Git init: {} · README: {} · License: {}",
                            if self.wizard_options.git_init {
                                "yes"
                            } else {
                                "no"
                            },
                            if self.wizard_options.readme {
                                "yes"
                            } else {
                                "no"
                            },
                            self.wizard_options.license.label()
                        ))
                        .into(),
                    );
                    items.push(
                        widget::text(format!(
                            "Toolchain: {}",
                            self.wizard_options
                                .toolchain_channel
                                .as_deref()
                                .unwrap_or("system default")
                        ))
                        .into(),
                    );
                    items.push(toggle(
                        "Run a first `cargo check` after creating",
                        self.wizard_first_check,
                        Message::WizardFirstCheckToggled,
                    ));
                }
            }
        }
        if let Some(error) = &self.wizard_error {
            items.push(
                widget::text(error.clone())
                    .class(cosmic::theme::Text::Color(hex_color(palette.highlight)))
                    .into(),
            );
        }
        let can_create = self.wizard_can_create();
        let title = if step == 0 {
            "Select a project"
        } else {
            "New Project"
        };
        let mut dialog = widget::dialog::dialog()
            .title(title)
            .control(
                widget::scrollable(widget::column(items).spacing(10))
                    .height(Length::Fixed(if step == 0 { 580.0 } else { 420.0 })),
            )
            .max_width(if step == 0 { 760.0 } else { 560.0 });
        dialog = match step {
            // Gambas bottom-right: Create + Cancel, with
            // Options… keeping the extra wizard steps.
            0 => dialog
                .primary_action(
                    widget::button::suggested("Create")
                        .on_press_maybe(can_create.then_some(Message::NewProjectCreate)),
                )
                .secondary_action(
                    widget::button::standard("Options…")
                        .on_press_maybe(can_create.then_some(Message::WizardNext)),
                ),
            3 => dialog
                .primary_action(
                    widget::button::suggested("Create Project")
                        .on_press_maybe(can_create.then_some(Message::NewProjectCreate)),
                )
                .secondary_action(widget::button::standard("Back").on_press(Message::WizardBack)),
            _ => dialog
                .primary_action(widget::button::suggested("Next").on_press(Message::WizardNext))
                .secondary_action(widget::button::standard("Back").on_press(Message::WizardBack)),
        };
        dialog
            .tertiary_action(widget::button::text("Cancel").on_press(Message::NewProjectCancel))
            .into()
    }

    /// Import Project dialog: what was found, what additions
    /// are on offer (each opt-in), or the plain refusal.
    fn import_dialog(&self) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        if let Some(error) = &self.import_error {
            items.push(widget::text(error.clone()).into());
            items.push(widget::text("Type a folder path to import instead:").into());
            items.push(
                widget::text_input("/path/to/project", self.import_path.as_str())
                    .on_input(Message::ImportPathChanged)
                    .width(Length::Fill)
                    .into(),
            );
            return widget::dialog::dialog()
                .title("Import Project")
                .control(widget::column(items).spacing(8))
                .primary_action(
                    widget::button::suggested("Inspect Folder").on_press(Message::ImportPathSubmit),
                )
                .secondary_action(widget::button::text("Cancel").on_press(Message::ImportCancel))
                .max_width(560.0)
                .into();
        }
        let Some(report) = &self.import_report else {
            return widget::dialog::dialog()
                .title("Import Project")
                .control(widget::text("Nothing to import."))
                .secondary_action(widget::button::text("Cancel").on_press(Message::ImportCancel))
                .into();
        };
        items.push(widget::text(format!("Folder: {}", report.path.display())).into());
        if let Some(refusal) = &report.refusal {
            items.push(widget::text(refusal.clone()).into());
            return widget::dialog::dialog()
                .title("Import Project")
                .control(widget::column(items).spacing(8))
                .secondary_action(widget::button::text("Cancel").on_press(Message::ImportCancel))
                .max_width(560.0)
                .into();
        }
        items.push(
            widget::text(format!(
                "Detected: {} · Cargo.toml: yes · forms/: {} ({} form file{}) · git repo: {}",
                report.kind.label(),
                if report.has_forms_dir { "yes" } else { "no" },
                report.form_files.len(),
                if report.form_files.len() == 1 {
                    ""
                } else {
                    "s"
                },
                if report.is_git_repo { "yes" } else { "no" },
            ))
            .into(),
        );
        if let Some(toolchain) = &self.toolchain_report {
            items.push(
                widget::text(format!(
                    "Toolchain: {} · {}",
                    toolchain.rustc.summary_line(),
                    toolchain.cargo.summary_line()
                ))
                .into(),
            );
        }
        items.push(
            widget::text(
                "Importing opens the folder as a RustyIDE project space. \
             Nothing in the tree changes except the additions you tick:",
            )
            .into(),
        );
        if !report.has_forms_dir {
            items.push(
                widget::row(vec![
                    widget::checkbox(self.import_create_forms)
                        .on_toggle(Message::ImportCreateFormsToggled)
                        .into(),
                    widget::text("Create forms/ for designer forms")
                        .width(Length::Fill)
                        .into(),
                ])
                .spacing(8)
                .into(),
            );
        }
        if !report.is_git_repo {
            items.push(
                widget::row(vec![
                    widget::checkbox(self.import_git_init)
                        .on_toggle(Message::ImportGitInitToggled)
                        .into(),
                    widget::text("Initialise a git repository (git init)")
                        .width(Length::Fill)
                        .into(),
                ])
                .spacing(8)
                .into(),
            );
        }
        widget::dialog::dialog()
            .title("Import Project")
            .control(widget::column(items).spacing(8))
            .primary_action(
                widget::button::suggested("Import and Open").on_press(Message::ImportConfirm),
            )
            .secondary_action(widget::button::text("Cancel").on_press(Message::ImportCancel))
            .max_width(560.0)
            .into()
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
            bottom_tab: BottomTab::Console,
            designer_placement: DesignerPlacement::Docked,
            main_pane: MainPane::Designer,
            designer_window: None,
            designer_focused: false,
            designer_form_tabs: Vec::new(),
            designer_active: DesignerActive::Flex,
            designer_add_menu_open: false,
            file_add_menu_open: false,
            open_files: Vec::new(),
            file_texts: HashMap::new(),
            // Designer whole pane at launch; Explorer state
            // is the user's own (expanded in the code pane).
            explorer_collapsed: false,
            sidebar: Sidebar::Explorer,
            git_status: None,
            git_error: None,
            git_notice: None,
            git_message: String::new(),
            git_busy: false,
            git_rx: None,
            git_mgr: GitManagerState::default(),
            outline: Vec::new(),
            outline_dirty: false,
            form: None,
            form_path: None,
            form_dirty: false,
            selected_control: None,
            selected_controls: Vec::new(),
            control_clipboard: Vec::new(),
            prop_coalesce: None,
            designer_guides: Vec::new(),
            toolbox_pending: None,
            form_undo_stack: Vec::new(),
            form_redo_stack: Vec::new(),
            gesture_before: None,
            resize_orig: None,
            drag_grabbed: None,
            drag_orig: Vec::new(),
            resize_members: Vec::new(),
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
            completion_items: Vec::new(),
            completion_selected: 0,
            completion_open: false,
            completion_next_id: crate::lsp::COMPLETION_ID_BASE,
            completion_pending_id: None,
            completion_filter: String::new(),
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
            dap_status: DapStatus::NotStarted,
            dap_events: None,
            dap_outbound: None,
            dap_shutdown: None,
            dap_next_id: DAP_ID_BASE,
            dap_pending: HashMap::new(),
            dap_program: None,
            dap_thread_id: None,
            dap_frames: Vec::new(),
            dap_selected_frame: 0,
            dap_scopes: Vec::new(),
            dap_watch: Vec::new(),
            dap_hit: None,
            debug_build_pending: false,
            debug_build_result: None,
            package_build_pending: false,
            package_build_result: None,
            package_busy: false,
            package_rx: None,
            profile_build_pending: false,
            profile_build_result: None,
            profile_running: false,
            profile_rx: None,
            profile_stop: None,
            profile_report: None,
            profile_notice: None,
            profile_samples_live: 0,
            i18n_catalog: Catalog::default(),
            i18n_dirty: false,
            i18n_error: None,
            i18n_notice: None,
            i18n_new_language: String::new(),
            db_mgr: DbManagerState::default(),
            icon_ed: IconEditorState::default(),
            ai_panel: AiPanelState::default(),
            settings: Settings::default(),
            settings_path: settings::settings_path(),
            settings_error: None,
            settings_overwrite_armed: false,
            settings_notice: None,
            show_settings_dialog: false,
            settings_key_input: String::new(),
            settings_key_visible: false,
            settings_mcp_name: String::new(),
            settings_mcp_command: String::new(),
            settings_mcp_args: String::new(),
            dap_stop_deadline: None,
            running: None,
            run_rx: None,
            run_label: String::new(),
            show_new_dialog: false,
            np_name: String::new(),
            np_kind: ProjectKind::Graphical,
            np_location: String::new(),
            open_path: String::new(),
            wizard_step: 0,
            wizard_options: ProjectOptions::default(),
            wizard_first_check: true,
            toolchain_report: None,
            wizard_error: None,
            import_report: None,
            import_create_forms: true,
            import_git_init: false,
            import_path: String::new(),
            import_error: None,
            save_as_path: String::new(),
            show_save_as_fallback: false,
            show_quit_dialog: false,
            editor_undo: Vec::new(),
            editor_redo: Vec::new(),
            editor_edit_run: false,
            find_open: false,
            find_query: String::new(),
            find_case_sensitive: false,
            find_index: 0,
        };
        // IDE settings (Settings round; the file and its
        // rules date from the icon round): loaded once. A
        // malformed file is shown in the Settings dialog and
        // is not overwritten without a second, informed Save
        // click; defaults apply in memory meanwhile.
        match settings::load_settings_from(&app.settings_path.clone()) {
            Ok(loaded) => app.settings = loaded,
            Err(msg) => app.settings_error = Some(msg),
        }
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
        // One window at launch (Erin, 2026-12-13): the
        // designer starts docked in its own whole pane,
        // whatever any saved settings say — the old
        // `open_designer_on_startup` field is kept in the
        // settings file for compatibility but ignored. The
        // Designer header button / Design rail icon switches
        // between designer and code panes; the pane's Undock
        // button shows it in its own window.
        let tasks = vec![
            cosmic::command::set_theme(cosmic_theme_for(app.settings.theme)),
            lsp_task,
        ];
        (app, Task::batch(tasks))
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::batch(vec![
            cosmic::iced::time::every(Duration::from_millis(100)).map(|_| Message::Poll),
            // Key events carry the window they came from
            // (`listen_with`): designer shortcuts (Delete,
            // Ctrl+Z/Y) only fire in the popped-out designer
            // window, or in its visible docked whole pane
            // after a designer interaction focused it, so
            // typing in the editor can
            // never delete a control or undo a form edit by
            // accident. Only
            // Ignored events are delivered (like `listen()`):
            // keys a widget already handled — typing in the
            // editor, its own Ctrl+Z — must not also reach the
            // shortcuts below.
            event::listen_with(|event, status, id| match status {
                event::Status::Ignored => Some(Message::IcedEvent(id, Box::new(event))),
                event::Status::Captured => None,
            }),
            // Window close events: only the popped-out
            // designer window's close matters here (it docks
            // the designer back into the main window); the
            // main window's close exits the app by default.
            window::close_events().map(Message::DesignerWindowClosed),
        ])
    }

    fn header_start(&self) -> Vec<Element<'_, Self::Message>> {
        // Interface mockup titlebar (menu round): the mockup's
        // plain File/Edit/View labels are real dropdowns now —
        // native libcosmic menu widget, mockup add-menu card
        // proportions (260px, 36px rows). The old New/Open/
        // Save header buttons are gone: those actions live in
        // File, and three short menu labels take less width
        // than three buttons, so centre tabs keep their room
        // at ~1024px (grey-disc fix preserved). Run/Help from
        // the mockup are not faked — Build/Debug/Package/
        // Designer/Run are real header buttons on the right.
        vec![
            widget::text::heading("RustyIDE").into(),
            self.menu_bar_view(),
        ]
    }

    fn header_end(&self) -> Vec<Element<'_, Self::Message>> {
        // Mockup right side: Build/Debug/Package/Designer,
        // then the single Run/Stop toggle. libcosmic appends
        // window controls after these.
        // Designer is the pane toggle: pressed (standard)
        // while its whole pane is showing or it is popped
        // out, plain text while the code pane shows — same
        // pressed language as the code tabs. Docked, it
        // switches panes; popped out, it pops back in. The
        // pane's own Undock button is what undocks it.
        let designer_showing =
            self.designer_pane_visible() || self.designer_placement == DesignerPlacement::PoppedOut;
        let mut items: Vec<Element<'_, Message>> = Self::header_end_items()
            .into_iter()
            .map(|(label, message)| {
                let button = if label == "Designer" && designer_showing {
                    widget::button::standard(label)
                } else {
                    widget::button::text(label)
                };
                button.padding([6, 10]).on_press(message).into()
            })
            .collect();
        items.push(self.run_stop_button());
        items
    }

    /// File tabs in the main title bar (Erin, 2026-12-13):
    /// the same pill tabs as the designer title bar — ext
    /// chip, name, dirty dot, selected filled with accent
    /// top bar — in the pill container, "+" after the last
    /// tab opening the New Rust file / New text file menu.
    /// Inactive tabs carry a × (the mockup's active tab shows
    /// the dirty dot instead of a ×, so the active tab has
    /// none): × closes a clean tab, and on a dirty tab
    /// selects it instead of losing unsaved text. At most
    /// four tabs render — a window around the active tab —
    /// with a "+N" overflow button inside the pill, before
    /// the "+", that jumps to the next hidden file, so tabs
    /// can never squeeze to a grey disc again. The Explorer
    /// always lists every file too.
    fn header_center(&self) -> Vec<Element<'_, Self::Message>> {
        let palette = self.palette();
        let active_idx = self
            .editor_path
            .as_ref()
            .and_then(|active| self.open_files.iter().position(|p| p == active));
        let (visible, hidden_next) = visible_tab_window(self.open_files.len(), active_idx, 4);
        let mut tabs: Vec<Element<'_, Message>> = Vec::new();
        for &i in &visible {
            let path = &self.open_files[i];
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let active = Some(path) == self.editor_path.as_ref();
            let dirty = if active {
                self.editor_dirty
            } else {
                self.file_texts.get(path).map(|(_, d)| *d).unwrap_or(false)
            };
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut tab_items: Vec<Element<'_, Message>> = Vec::new();
            if !ext.is_empty() {
                tab_items.push(
                    widget::text(ext)
                        .size(11)
                        .class(cosmic::theme::Text::Color(hex_color(palette.accent_text)))
                        .into(),
                );
            }
            tab_items.push(widget::text(truncate_middle(&name, 20)).size(13).into());
            if dirty {
                tab_items.push(
                    widget::text("●")
                        .size(9)
                        .class(cosmic::theme::Text::Color(hex_color(palette.highlight)))
                        .into(),
                );
            }
            let close = if active {
                None
            } else {
                Some(
                    widget::button::custom(
                        widget::text("×")
                            .size(12)
                            .class(cosmic::theme::Text::Color(hex_color(palette.muted_text))),
                    )
                    .class(cosmic::theme::Button::Text)
                    .padding([2, 5])
                    .on_press(Message::FileTabClosed(path.clone()))
                    .into(),
                )
            };
            tabs.push(self.pill_tab(
                tab_items,
                active,
                Message::FileTabSelected(path.clone()),
                close,
            ));
        }
        if let Some(next) = hidden_next {
            let hidden = self.open_files.len() - visible.len();
            tabs.push(
                widget::button::text(format!("+{hidden} ›"))
                    .padding([5, 8])
                    .on_press(Message::FileTabSelected(self.open_files[next].clone()))
                    .into(),
            );
        }
        let add = self.add_menu(
            "file-add-menu",
            self.file_add_menu_open,
            Message::ToggleFileAddMenu,
            Message::CloseFileAddMenu,
            vec![
                (
                    "rs",
                    "New Rust file",
                    Message::NewFileTab(NewFileKind::Rust),
                ),
                (
                    "txt",
                    "New text file",
                    Message::NewFileTab(NewFileKind::Text),
                ),
            ],
        );
        vec![self.pill_tab_bar(tabs, add)]
    }

    /// Modal dialogs, in priority order: Settings, Quit guard,
    /// New Project wizard, Import Project, Save As fallback.
    /// All are libcosmic `Application::dialog` overlays —
    /// never in-flow, so opening one cannot squeeze the IDE
    /// underneath (2026-12-08 lesson).
    fn dialog(&self) -> Option<Element<'_, Self::Message>> {
        if self.show_settings_dialog {
            return Some(self.settings_dialog());
        }
        if self.show_quit_dialog {
            return Some(self.quit_dialog());
        }
        if self.show_new_dialog {
            return Some(self.wizard_dialog());
        }
        if self.import_report.is_some() || self.import_error.is_some() {
            return Some(self.import_dialog());
        }
        if self.show_save_as_fallback {
            return Some(self.save_as_dialog());
        }
        None
    }

    fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
        // Designer keyboard focus while docked: designer
        // interactions (form tabs, Toolbox, canvas, Properties,
        // flex inspector) focus the pane; code-tab, editor and
        // Explorer interaction unfocus it, so Delete / Ctrl+Z
        // can never act on the form while the user is in the
        // code. (Popped out, the window id routes keys instead;
        // the flag is kept in step either way.) Form clicks in
        // the Explorer/Git panel focus the designer — they load
        // a form into it — so `TreeFileClicked`/`GitOpenFile`
        // are classified in their own arms, not here.
        match &message {
            Message::DesignerTabSelected(_)
            | Message::ToggleDesignerAddMenu
            | Message::CloseDesignerAddMenu
            | Message::DesignerNewForm(_)
            | Message::ToolboxSelected(_)
            | Message::CanvasPlace(..)
            | Message::CanvasSelect(_)
            | Message::CanvasDragBegin(_)
            | Message::CanvasDragTo(..)
            | Message::CanvasResizeBegin(_)
            | Message::CanvasResizeTo(..)
            | Message::CanvasDragEnd
            | Message::FormUndo
            | Message::FormRedo
            | Message::CanvasDoubleClick(_)
            | Message::DeleteSelected
            | Message::GenerateFormProgram
            | Message::PropNameChanged(_)
            | Message::PropTextChanged(_)
            | Message::PropXChanged(_)
            | Message::PropYChanged(_)
            | Message::PropWChanged(_)
            | Message::PropHChanged(_)
            | Message::PropBgChanged(_)
            | Message::PropVisibleToggled(_)
            | Message::PropEnabledToggled(_)
            | Message::PropItemsChanged(_)
            | Message::PropPageTextsChanged(_)
            | Message::PropValueChanged(_)
            | Message::PropMinChanged(_)
            | Message::PropMaxChanged(_)
            | Message::PropStepChanged(_)
            | Message::PropSelectedChanged(_)
            | Message::PropCheckedToggled(_)
            | Message::PropPathChanged(_)
            | Message::PropFgChanged(_)
            | Message::PropSwatchBg(_)
            | Message::PropSwatchFg(_)
            | Message::FormTitleChanged(_)
            | Message::FormWChanged(_)
            | Message::FormHChanged(_)
            | Message::FormBgChanged(_)
            | Message::FormSwatchBg(_)
            | Message::PropEventClicked(_)
            | Message::MenuAddMenu
            | Message::MenuRemoveMenu(_)
            | Message::MenuMoveMenu(..)
            | Message::MenuLabelChanged(..)
            | Message::MenuAddItem(_)
            | Message::MenuAddSubItem(..)
            | Message::MenuRemoveItem(..)
            | Message::MenuMoveItem(..)
            | Message::MenuItemLabelChanged(..)
            | Message::MenuItemShortcutChanged(..)
            | Message::MenuItemSeparatorToggled(..)
            | Message::MenuItemEnabledToggled(..)
            | Message::MenuItemCheckableToggled(..)
            | Message::MenuItemCheckedToggled(..)
            | Message::MenuItemHandlerClicked(..)
            | Message::DuplicateSelected
            | Message::CopySelected
            | Message::CutSelected
            | Message::PasteControls
            | Message::ZOrderSelected(_)
            | Message::ToggleLockSelected
            | Message::CanvasToggleSelect(_)
            | Message::CanvasCtrlEmptyClick
            | Message::CanvasLassoSelect(..)
            | Message::CanvasLassoCancelled
            | Message::DesignerLayoutOp(_)
            | Message::FlexSchemaSelected(_)
            | Message::FlexSelect(_)
            | Message::FlexLabelChanged(_)
            | Message::FlexPlaceholderChanged(_)
            | Message::FlexItemsChanged(_)
            | Message::FlexNumberChanged(_)
            | Message::FlexPaddingChanged(_)
            | Message::FlexUndo
            | Message::FlexRedo => self.designer_focused = true,
            Message::FileTabSelected(_)
            | Message::FileTabClosed(_)
            | Message::ToggleFileAddMenu
            | Message::CloseFileAddMenu
            | Message::NewFileTab(_)
            | Message::EditorAction(_)
            | Message::EditorTab
            | Message::EditorUnindent
            | Message::OutlineItemClicked(_)
            | Message::RailFiles
            | Message::RailGit
            | Message::RailDatabase
            | Message::RailIcon
            | Message::RailAi
            | Message::CompletionAccept(_) => self.designer_focused = false,
            _ => {}
        }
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
                // Outline recompute (UI restyle round): the
                // editor set `outline_dirty` on its last edit;
                // the syn parse runs at most once per 100 ms
                // tick, so typing never waits on it.
                if self.outline_dirty {
                    self.outline_dirty = false;
                    self.recompute_outline();
                }
                // Drain rust-analyzer diagnostics / exit events
                // (Milestone 4).
                self.drain_lsp_events();
                // Drain gdb events (backlog round 2): stops,
                // stack/variable replies, termination.
                self.drain_dap_events();
                // Drain the git worker (backlog round 3; a
                // finished clone opens its project).
                let git_task = self.drain_git();
                // Drain the package worker (backlog round 4).
                self.drain_package();
                // Drain the profiler worker (backlog round 5).
                self.drain_profile();
                // Drain the AI icon generation worker (backlog
                // round 9) and refresh size previews.
                self.drain_icon();
                // Drain the AI coding assistant worker + MCP
                // connect results.
                self.drain_ai();
                let grew = self.drain_run();
                // A debug build just finished: start gdb when
                // the build is green, or report the failure.
                if let Some(code) = self.debug_build_result.take() {
                    if code == Some(0) {
                        return self.dap_start();
                    }
                    self.log("Debug build failed — fix the errors above, then Debug again.");
                }
                // A package release build just finished:
                // assemble the .deb when green; on failure say
                // plainly that no stale binary was packaged.
                if let Some(code) = self.package_build_result.take() {
                    if code == Some(0) {
                        self.package_spawn_assembly();
                    } else {
                        self.log(
                            "Release build failed — not packaging a stale binary. \
                             Fix the errors above, then Package again.",
                        );
                    }
                }
                // A profile build just finished: start sampling
                // when green; on failure say plainly that no
                // stale binary was profiled, and mark any older
                // report as exactly that.
                if let Some(code) = self.profile_build_result.take() {
                    if code == Some(0) {
                        self.profile_start_sampling();
                    } else {
                        self.bottom_tab = BottomTab::Profile;
                        self.profile_notice = Some(if self.profile_report.is_some() {
                            "Profile build failed — no new profile taken. \
                             The results below are from the earlier run."
                                .to_string()
                        } else {
                            "Profile build failed — fix the errors in the Terminal, \
                             then profile again."
                                .to_string()
                        });
                        self.log(
                            "Profile build failed — not profiling a stale binary. \
                             Fix the errors above, then profile again.",
                        );
                    }
                }
                // Stop deadline: gdb did not die on `terminate`
                // — kill the gdb child now.
                if self
                    .dap_stop_deadline
                    .is_some_and(|due| due <= Instant::now())
                {
                    self.dap_cleanup();
                }
                if let Some(task) = git_task {
                    return task;
                }
                if grew {
                    return cosmic::iced::widget::scrollable::snap_to(
                        WidgetId::new(CONSOLE_SCROLL_ID),
                        cosmic::iced::widget::scrollable::RelativeOffset::END.into(),
                    );
                }
                Task::none()
            }
            Message::IcedEvent(id, ev) => {
                if let cosmic::iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    modifiers,
                    ..
                }) = *ev
                {
                    return self.handle_key(id, key, modifiers);
                }
                Task::none()
            }
            Message::NewProjectDialog => {
                self.show_new_dialog = true;
                self.wizard_step = 0;
                self.wizard_error = None;
                // Detect the real toolchain now so step 3 is
                // ready (four --version runs + rustup list).
                self.toolchain_report = Some(detect_toolchain());
                if self.np_location.is_empty() {
                    if let Some(p) = &self.project {
                        if let Some(parent) = p.path.parent() {
                            self.np_location = parent.to_string_lossy().into_owned();
                        }
                    }
                }
                cosmic::iced::widget::operation::focus(WidgetId::new(NP_NAME_ID))
            }
            Message::NewProjectCancel => {
                // Cancel creates nothing, at any step.
                self.show_new_dialog = false;
                self.wizard_step = 0;
                self.wizard_error = None;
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
            Message::NewProjectKindDoubleClicked(kind) => {
                self.np_kind = kind;
                if self.wizard_can_create() {
                    return self.update(Message::NewProjectCreate);
                }
                self.wizard_error = Some(
                    self.wizard_name_error()
                        .unwrap_or_else(|| "Give the project a name first.".to_string()),
                );
                Task::none()
            }
            Message::NewProjectLocationChanged(v) => {
                self.np_location = v;
                Task::none()
            }
            Message::NewProjectCreate => {
                if !self.wizard_can_create() {
                    self.wizard_error = Some(
                        self.wizard_name_error()
                            .unwrap_or_else(|| "Give the project a name first.".to_string()),
                    );
                    return Task::none();
                }
                let location = self.wizard_location();
                match scaffold_project_with_options(
                    &self.np_name,
                    self.np_kind,
                    &location,
                    &self.wizard_options.clone(),
                ) {
                    Ok(project) => {
                        let path = project.path.clone();
                        self.show_new_dialog = false;
                        self.wizard_step = 0;
                        self.wizard_error = None;
                        self.np_name.clear();
                        self.log(format!("Created project {}", path.display()));
                        let task = self.open_project(path);
                        if self.wizard_first_check {
                            self.spawn_cargo(&["check"], "cargo check (first build)");
                        }
                        task
                    }
                    Err(e) => {
                        self.wizard_error = Some(format!("Cannot create project: {e}"));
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
                // A save changes the worktree: keep the Git
                // panel's lists honest when it is visible.
                if self.sidebar == Sidebar::Git {
                    self.git_refresh();
                }
                Task::none()
            }
            Message::SaveAsDialog => {
                if self.editor_path.is_none() {
                    self.log("Save As: no file is open in the editor.");
                    return Task::none();
                }
                let file_name = self
                    .editor_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "untitled.rs".to_string());
                cosmic::task::future(async move {
                    use cosmic::dialog::file_chooser;
                    let dialog = file_chooser::save::Dialog::new()
                        .title("Save file as".to_string())
                        .file_name(file_name);
                    match dialog.save_file().await {
                        Ok(response) => match response.url().and_then(|u| u.to_file_path().ok()) {
                            Some(path) => {
                                Message::SaveAsPicked(Some(path.to_string_lossy().into_owned()))
                            }
                            None => Message::SaveAsFailed(
                                "the picker did not return a local path".to_string(),
                            ),
                        },
                        Err(file_chooser::Error::Cancelled) => Message::SaveAsPicked(None),
                        Err(why) => Message::SaveAsFailed(format!("{why}")),
                    }
                })
            }
            Message::SaveAsPicked(picked) => {
                self.show_save_as_fallback = false;
                if let Some(path) = picked {
                    self.save_as_to(PathBuf::from(path));
                }
                Task::none()
            }
            Message::SaveAsFailed(why) => {
                self.log(format!(
                    "Save As picker failed: {why} — type a path instead."
                ));
                self.save_as_path = self
                    .editor_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                self.show_save_as_fallback = true;
                Task::none()
            }
            Message::SaveAsPathChanged(v) => {
                self.save_as_path = v;
                Task::none()
            }
            Message::SaveAsPathSubmit => {
                let path = self.save_as_path.trim().to_string();
                if path.is_empty() {
                    self.log("Save As: type a path first.");
                } else {
                    self.show_save_as_fallback = false;
                    self.save_as_to(PathBuf::from(path));
                }
                Task::none()
            }
            Message::ImportProjectDialog => cosmic::task::future(async move {
                use cosmic::dialog::file_chooser;
                let dialog = file_chooser::open::Dialog::new().title("Import project folder");
                match dialog.open_folder().await {
                    Ok(response) => match response.url().to_file_path() {
                        Ok(path) => {
                            Message::ImportProjectPicked(Some(path.to_string_lossy().into_owned()))
                        }
                        Err(()) => Message::ImportProjectFailed(format!(
                            "{} is not a local folder",
                            response.url()
                        )),
                    },
                    Err(file_chooser::Error::Cancelled) => Message::ImportProjectPicked(None),
                    Err(why) => Message::ImportProjectFailed(format!("{why}")),
                }
            }),
            Message::ImportProjectPicked(picked) => {
                if let Some(path) = picked {
                    self.import_error = None;
                    self.import_report = Some(inspect_import(&PathBuf::from(path)));
                    self.import_create_forms = true;
                    self.import_git_init = false;
                    if self.toolchain_report.is_none() {
                        self.toolchain_report = Some(detect_toolchain());
                    }
                }
                Task::none()
            }
            Message::ImportProjectFailed(why) => {
                self.import_error = Some(format!(
                    "Import picker failed: {why} — type a folder path instead."
                ));
                Task::none()
            }
            Message::ImportPathChanged(v) => {
                self.import_path = v;
                Task::none()
            }
            Message::ImportPathSubmit => {
                let path = self.import_path.trim().to_string();
                if path.is_empty() {
                    self.import_error = Some("Type a folder path first.".to_string());
                } else {
                    self.import_error = None;
                    self.import_report = Some(inspect_import(&PathBuf::from(path)));
                    self.import_create_forms = true;
                    self.import_git_init = false;
                    if self.toolchain_report.is_none() {
                        self.toolchain_report = Some(detect_toolchain());
                    }
                }
                Task::none()
            }
            Message::ImportCreateFormsToggled(v) => {
                self.import_create_forms = v;
                Task::none()
            }
            Message::ImportGitInitToggled(v) => {
                self.import_git_init = v;
                Task::none()
            }
            Message::ImportConfirm => {
                let Some(report) = self.import_report.take() else {
                    return Task::none();
                };
                let options = ImportOptions {
                    create_forms_dir: self.import_create_forms,
                    git_init: self.import_git_init,
                };
                match apply_import(&report, options) {
                    Ok(done) => {
                        for line in done {
                            self.log(line);
                        }
                        self.log(format!("Imported project {}", report.path.display()));
                        self.open_project(report.path)
                    }
                    Err(e) => {
                        self.log(format!("Import failed: {e}"));
                        self.import_report = Some(report);
                        Task::none()
                    }
                }
            }
            Message::ImportCancel => {
                self.import_report = None;
                self.import_error = None;
                Task::none()
            }
            Message::Quit => {
                if self.has_unsaved_changes() {
                    self.show_quit_dialog = true;
                    Task::none()
                } else {
                    cosmic::iced::exit()
                }
            }
            Message::QuitSaveAndQuit => {
                self.show_quit_dialog = false;
                self.save_form();
                // Save every dirty tab, not just the active one.
                let dirty = self.dirty_files();
                for path in dirty {
                    if Some(&path) == self.editor_path.as_ref() {
                        self.save_code();
                    } else if let Some((text, _)) = self.file_texts.get(&path) {
                        match fs::write(&path, text) {
                            Ok(()) => {
                                if let Some(entry) = self.file_texts.get_mut(&path) {
                                    entry.1 = false;
                                }
                                self.log(format!("Saved {}", path.display()));
                            }
                            Err(e) => {
                                self.log(format!("Cannot save {}: {e}", path.display()));
                            }
                        }
                    }
                }
                if self.has_unsaved_changes() {
                    self.log("Some files could not be saved — not quitting.");
                    Task::none()
                } else {
                    cosmic::iced::exit()
                }
            }
            Message::QuitDiscardAndQuit => {
                self.show_quit_dialog = false;
                cosmic::iced::exit()
            }
            Message::QuitCancel => {
                self.show_quit_dialog = false;
                Task::none()
            }
            Message::WizardBack => {
                self.wizard_step = self.wizard_step.saturating_sub(1);
                self.wizard_error = None;
                Task::none()
            }
            Message::WizardNext => {
                if self.wizard_step == 0 && !self.wizard_can_create() {
                    self.wizard_error = Some(
                        self.wizard_name_error()
                            .unwrap_or_else(|| "Give the project a name first.".to_string()),
                    );
                } else {
                    self.wizard_step = (self.wizard_step + 1).min(3);
                    self.wizard_error = None;
                }
                Task::none()
            }
            Message::WizardGitInitToggled(v) => {
                self.wizard_options.git_init = v;
                Task::none()
            }
            Message::WizardReadmeToggled(v) => {
                self.wizard_options.readme = v;
                Task::none()
            }
            Message::WizardLicenseSelected(license) => {
                self.wizard_options.license = license;
                Task::none()
            }
            Message::WizardToolchainSelected(channel) => {
                self.wizard_options.toolchain_channel = channel;
                Task::none()
            }
            Message::WizardFirstCheckToggled(v) => {
                self.wizard_first_check = v;
                Task::none()
            }
            Message::EditUndo => {
                self.editor_undo();
                Task::none()
            }
            Message::EditRedo => {
                self.editor_redo();
                Task::none()
            }
            Message::EditCut => {
                if let Some(selection) = self.editor.selection().filter(|s| !s.is_empty()) {
                    self.editor_push_undo(false);
                    self.editor
                        .perform(EditorAction::Edit(EditorEdit::Backspace));
                    self.editor_dirty = true;
                    self.outline_dirty = true;
                    cosmic::iced::clipboard::write(selection)
                } else {
                    Task::none()
                }
            }
            Message::EditCopy => {
                if let Some(selection) = self.editor.selection().filter(|s| !s.is_empty()) {
                    cosmic::iced::clipboard::write(selection)
                } else {
                    Task::none()
                }
            }
            Message::EditPaste => cosmic::iced::clipboard::read()
                .map(|text| cosmic::Action::App(Message::EditPasteText(text))),
            Message::EditPasteText(text) => {
                match text {
                    Some(text) if !text.is_empty() => {
                        self.editor_push_undo(false);
                        self.editor.perform(EditorAction::Edit(EditorEdit::Paste(
                            std::sync::Arc::new(text),
                        )));
                        self.editor_dirty = true;
                        self.outline_dirty = true;
                    }
                    _ => self.log("Paste: the clipboard is empty."),
                }
                Task::none()
            }
            Message::EditSelectAll => {
                self.editor.perform(EditorAction::SelectAll);
                Task::none()
            }
            Message::FindOpen => {
                // Find lives in the editor: bring the code
                // pane forward.
                self.show_code_pane();
                self.explorer_collapsed = false;
                self.find_open = true;
                if let Some(selection) = self.editor.selection().filter(|s| !s.is_empty()) {
                    if !selection.contains('\n') {
                        self.find_query = selection;
                    }
                }
                let matches = self.current_find_matches();
                self.find_index = 0;
                if !matches.is_empty() {
                    self.find_jump(0);
                }
                cosmic::iced::widget::operation::focus(WidgetId::new(FIND_INPUT_ID))
            }
            Message::FindChanged(v) => {
                self.find_query = v;
                self.find_index = 0;
                if !self.current_find_matches().is_empty() {
                    self.find_jump(0);
                }
                Task::none()
            }
            Message::FindNext => {
                let count = self.current_find_matches().len();
                if count > 0 {
                    self.find_jump((self.find_index + 1) % count);
                }
                Task::none()
            }
            Message::FindPrevious => {
                let count = self.current_find_matches().len();
                if count > 0 {
                    self.find_jump((self.find_index + count - 1) % count);
                }
                Task::none()
            }
            Message::FindClose => {
                self.find_open = false;
                cosmic::iced::widget::operation::focus(WidgetId::new(CODE_EDITOR_ID))
            }
            Message::FindCaseToggled(v) => {
                self.find_case_sensitive = v;
                self.find_index = 0;
                if !self.current_find_matches().is_empty() {
                    self.find_jump(0);
                }
                Task::none()
            }
            Message::ViewZoomIn => {
                let size = (self.settings.editor_font_size + 1).min(settings::EDITOR_FONT_SIZE_MAX);
                self.settings.editor_font_size = size;
                self.persist_settings_change();
                Task::none()
            }
            Message::ViewZoomOut => {
                let size = self
                    .settings
                    .editor_font_size
                    .saturating_sub(1)
                    .max(settings::EDITOR_FONT_SIZE_MIN);
                self.settings.editor_font_size = size;
                self.persist_settings_change();
                Task::none()
            }
            Message::ViewZoomReset => {
                self.settings.editor_font_size = settings::EDITOR_FONT_SIZE_DEFAULT;
                self.persist_settings_change();
                Task::none()
            }
            Message::ViewToggleMaximize => match self.core.main_window_id() {
                Some(id) => cosmic::iced::window::toggle_maximize(id),
                None => Task::none(),
            },
            Message::RunStopToggle => {
                // One button, both functions (Joel): red Stop
                // while anything runs — plain run, debug
                // session, or profiling — green-hover Run idle.
                // Paused at a breakpoint, F5 continues (see the
                // keyboard arm); clicking Stop still stops.
                if self.run_stop_active() {
                    self.stop_everything();
                } else {
                    self.run_project();
                }
                Task::none()
            }
            Message::SettingsShowToolboxToggled(v) => {
                self.settings.show_toolbox = v;
                self.persist_settings_change();
                Task::none()
            }
            Message::SettingsShowPropertiesToggled(v) => {
                self.settings.show_properties = v;
                self.persist_settings_change();
                Task::none()
            }
            Message::Build => {
                self.spawn_cargo(&["check"], "cargo check");
                Task::none()
            }
            Message::Debug => {
                if self.dap_status.is_active() {
                    self.log("Already debugging — Continue (F5) resumes, Stop ends the session.");
                    Task::none()
                } else if self.project.is_none() {
                    self.log("No project open — create or open a project first.");
                    Task::none()
                } else if self.running.is_some() {
                    self.log("A process is already running — Stop it first.");
                    Task::none()
                } else {
                    // Build first; the Poll tick starts gdb when
                    // the build finishes green
                    // (`debug_build_result`).
                    self.debug_build_pending = true;
                    self.debug_build_result = None;
                    if !self.spawn_cargo(&["build"], "cargo build (debug)") {
                        self.debug_build_pending = false;
                    }
                    Task::none()
                }
            }
            Message::Package => {
                if self.dap_status.is_active() {
                    self.log("Already debugging — Stop ends the session, then Package.");
                    Task::none()
                } else if self.project.is_none() {
                    self.log("No project open — create or open a project first.");
                    Task::none()
                } else if self.package_busy {
                    self.log("Packaging is already assembling the .deb — let it finish.");
                    Task::none()
                } else if self.running.is_some() {
                    self.log("A process is already running — Stop it first.");
                    Task::none()
                } else {
                    // Release build first, streamed to the
                    // Terminal like Run; the Poll tick assembles
                    // the .deb only when it exits green
                    // (`package_build_result`), so a failed
                    // build never packages a stale binary.
                    self.bottom_tab = BottomTab::Console;
                    self.package_build_pending = true;
                    self.package_build_result = None;
                    if !self.spawn_cargo(&["build", "--release"], "cargo build (release)") {
                        self.package_build_pending = false;
                    }
                    Task::none()
                }
            }
            Message::ProfileStart => {
                if self.profile_running || self.profile_build_pending {
                    self.log("Already profiling — Stop ends it and shows the hot spots so far.");
                } else if self.dap_status.is_active() {
                    self.log("Already debugging — Stop ends the session, then profile.");
                } else if self.project.is_none() {
                    self.bottom_tab = BottomTab::Profile;
                    self.profile_notice =
                        Some("No project open — create or open a project first.".to_string());
                    self.log("No project open — create or open a project first.");
                } else if self.running.is_some() {
                    self.log("A process is already running — Stop it first.");
                } else if find_gdb().is_none() {
                    // Fail fast, before the build: no point
                    // compiling a binary we cannot sample.
                    self.bottom_tab = BottomTab::Profile;
                    self.profile_notice = Some(
                        "gdb not found — install it (`sudo apt install gdb` on \
                         Debian/Ubuntu) for profiling. The IDE works without it."
                            .to_string(),
                    );
                    self.log(
                        "gdb not found — install it (`sudo apt install gdb` on Debian/Ubuntu) \
                         for profiling. The IDE works without it.",
                    );
                } else {
                    // Release build with debug info first,
                    // streamed to the Terminal like Run; the
                    // Poll tick starts sampling only when it
                    // exits green (`profile_build_result`), so a
                    // failed build never profiles a stale binary.
                    // The debug-info override rides on cargo env
                    // vars — Cargo.toml is never edited.
                    self.bottom_tab = BottomTab::Console;
                    self.profile_notice = None;
                    self.profile_build_pending = true;
                    self.profile_build_result = None;
                    if !self.spawn_cargo_env(
                        &["build", "--release"],
                        "cargo build (release + debug info)",
                        PROFILE_BUILD_ENV,
                    ) {
                        self.profile_build_pending = false;
                    }
                }
                Task::none()
            }
            Message::TranslationsRescan => {
                self.bottom_tab = BottomTab::Translations;
                self.i18n_rescan();
                Task::none()
            }
            Message::TranslationChanged(source, lang, value) => {
                if self.i18n_catalog.set_translation(&source, &lang, &value) {
                    self.i18n_dirty = true;
                }
                Task::none()
            }
            Message::TranslationsNewLanguageChanged(code) => {
                self.i18n_new_language = code;
                Task::none()
            }
            Message::TranslationsAddLanguage => {
                self.bottom_tab = BottomTab::Translations;
                if self.project.is_none() {
                    self.i18n_notice =
                        Some("No project open — create or open a project first.".to_string());
                } else {
                    match self
                        .i18n_catalog
                        .add_language(&self.i18n_new_language.clone())
                    {
                        Ok(code) => {
                            self.i18n_new_language.clear();
                            self.i18n_dirty = true;
                            let missing = self.i18n_catalog.untranslated_count(&code);
                            self.i18n_notice = Some(format!(
                                "Added language {code} — {} to translate. Save to keep it.",
                                plural(missing, "string", "strings")
                            ));
                        }
                        Err(msg) => self.i18n_notice = Some(msg),
                    }
                }
                Task::none()
            }
            Message::TranslationsSave => {
                self.bottom_tab = BottomTab::Translations;
                self.i18n_save();
                Task::none()
            }
            Message::TranslationsGenerate => {
                self.i18n_generate();
                Task::none()
            }
            Message::DebugContinue => {
                self.dap_continue();
                Task::none()
            }
            Message::DebugStepOver => {
                self.dap_step_over();
                Task::none()
            }
            Message::DebugStepInto => {
                self.dap_step_into();
                Task::none()
            }
            Message::DebugStepOut => {
                self.dap_step_out();
                Task::none()
            }
            Message::DebugPause => {
                self.dap_pause();
                Task::none()
            }
            Message::DebugFrameSelected(idx) => {
                if let Some(frame) = self.dap_frames.get(idx).cloned() {
                    self.dap_selected_frame = idx;
                    if let Some(path) = &frame.source_path {
                        self.jump_to_hit(path, frame.line);
                    }
                    let _ = self.dap_request(
                        "scopes",
                        scopes_params(frame.id),
                        Some(DapPending::Scopes),
                    );
                }
                Task::none()
            }
            Message::TreeFileClicked(path) => {
                let is_form = path.extension().map(|e| e == "json").unwrap_or(false)
                    && path
                        .file_name()
                        .map(|n| n.to_string_lossy().ends_with(".form.json"))
                        .unwrap_or(false);
                if is_form {
                    // A form belongs to the designer: load it
                    // wherever the designer lives and leave the
                    // placement alone — an Explorer click never
                    // undocks or docks it. Docked: its whole
                    // pane comes forward. Already popped: raise
                    // that window, main pane untouched.
                    self.load_form(&path);
                    self.show_designer_pane();
                    self.designer_focused = true;
                    match self.designer_window {
                        Some(id) => window::gain_focus(id),
                        None => Task::none(),
                    }
                } else {
                    self.load_code_file(&path);
                    self.show_code_pane();
                    Task::none()
                }
            }
            Message::BottomTabSelected(tab) => {
                self.bottom_tab = tab;
                Task::none()
            }
            Message::ToggleDesignerPane => match self.designer_placement {
                // Header Designer button / Design rail icon.
                // Docked: switch the whole pane — designer
                // showing goes to code, anything else (code
                // pane, whole-centre panel) brings the
                // designer pane forward. Popped out: pop back
                // into its whole pane. Undocking is the
                // pane's own Undock button, never this toggle.
                DesignerPlacement::Docked => {
                    if self.designer_pane_visible() {
                        self.show_code_pane();
                    } else {
                        self.show_designer_pane();
                    }
                    Task::none()
                }
                DesignerPlacement::PoppedOut => {
                    let id = self.designer_window;
                    self.dock_designer();
                    match id {
                        Some(id) => window::close(id),
                        None => Task::none(),
                    }
                }
            },
            Message::ToggleDesignerWindow => match self.designer_placement {
                // Placement toggle (docked pane's Undock
                // button, popped title bar's Pop in, View >
                // Designer Window): docked undocks into its
                // own window, popped pops back into its whole
                // pane. Pop-in flips placement and clears the
                // id immediately (`dock_designer`), so the
                // close event that follows is a no-op.
                DesignerPlacement::Docked => self.ensure_designer_window(),
                DesignerPlacement::PoppedOut => {
                    let id = self.designer_window;
                    self.dock_designer();
                    match id {
                        Some(id) => window::close(id),
                        None => Task::none(),
                    }
                }
            },
            Message::DesignerWindowOpened(id) => {
                // Only confirm the window `ensure_designer_window`
                // opened. A stale open report (popped back in
                // before the window finished opening) must not
                // resurrect the popped state.
                if self.designer_window == Some(id) {
                    self.designer_placement = DesignerPlacement::PoppedOut;
                    self.set_window_title("RustyIDE — Designer".to_string(), id)
                } else {
                    Task::none()
                }
            }
            Message::DesignerWindowClosed(id) => {
                // The user closed the popped designer window
                // from the WM: it pops back into the main
                // window — never hidden, never quits the IDE.
                // A close for any other window (including the
                // already-cleared id after a toggle pop-in) is
                // ignored.
                if self.designer_window == Some(id) {
                    self.dock_designer();
                    self.log("Designer popped back into the main window.");
                }
                Task::none()
            }
            Message::DesignerTabSelected(active) => {
                self.show_designer_pane();
                match active {
                    DesignerActive::Form(i) => {
                        if let Some(path) = self.designer_form_tabs.get(i).cloned() {
                            self.load_form(&path);
                        }
                    }
                    DesignerActive::Flex => {
                        self.designer_active = DesignerActive::Flex;
                    }
                }
                Task::none()
            }
            Message::ToggleDesignerAddMenu => {
                self.designer_add_menu_open = !self.designer_add_menu_open;
                Task::none()
            }
            Message::CloseDesignerAddMenu => {
                self.designer_add_menu_open = false;
                Task::none()
            }
            Message::DesignerNewForm(kind) => {
                self.designer_add_menu_open = false;
                self.create_new_form(kind);
                self.show_designer_pane();
                Task::none()
            }
            // Popped designer title bar (client-decorated):
            // drag / maximise / minimise act on the designer
            // window; close pops it back in. All no-ops when
            // docked, so a stale title-bar message can never
            // pop the designer out or touch the main window.
            Message::DesignerWindowDrag => match self.designer_window {
                Some(id) => window::drag(id),
                None => Task::none(),
            },
            Message::DesignerWindowToggleMaximize => match self.designer_window {
                Some(id) => window::toggle_maximize(id),
                None => Task::none(),
            },
            Message::DesignerWindowMinimize => match self.designer_window {
                Some(id) => window::minimize(id, true),
                None => Task::none(),
            },
            Message::DesignerWindowCloseRequested => {
                // Same semantics as the WM close: dock, never
                // hide, never quit. `dock_designer` clears the
                // id first, so the close event that follows is
                // a no-op.
                match self.designer_window {
                    Some(id) => {
                        self.dock_designer();
                        self.log("Designer popped back into the main window.");
                        window::close(id)
                    }
                    None => Task::none(),
                }
            }
            Message::FileTabSelected(path) => {
                // Code tabs live in the title bar over either
                // pane: picking one brings the code pane
                // forward (placement untouched).
                self.load_code_file(&path);
                self.show_code_pane();
                Task::none()
            }
            Message::FileTabClosed(path) => {
                self.close_file_tab(&path);
                self.show_code_pane();
                Task::none()
            }
            Message::ToggleFileAddMenu => {
                self.file_add_menu_open = !self.file_add_menu_open;
                Task::none()
            }
            Message::CloseFileAddMenu => {
                self.file_add_menu_open = false;
                Task::none()
            }
            Message::NewFileTab(kind) => {
                self.file_add_menu_open = false;
                self.create_new_file(kind);
                self.show_code_pane();
                Task::none()
            }
            Message::RailFiles => {
                // Files = code pane + Explorer. Already there
                // with the Explorer open: collapse the column.
                // From the designer pane / a whole-centre panel
                // / collapsed: bring code + Explorer forward.
                if self.code_pane_visible()
                    && self.sidebar == Sidebar::Explorer
                    && !self.explorer_collapsed
                {
                    self.explorer_collapsed = true;
                } else {
                    self.show_code_pane();
                    self.explorer_collapsed = false;
                }
                Task::none()
            }
            Message::RailGit => {
                if self.sidebar == Sidebar::Git && !self.explorer_collapsed {
                    self.explorer_collapsed = true;
                } else {
                    self.sidebar = Sidebar::Git;
                    self.explorer_collapsed = false;
                    // Opening the panel reads fresh status: the
                    // lists must reflect the worktree as it is
                    // now, not as it was when last looked at.
                    self.git_refresh();
                }
                Task::none()
            }
            Message::RailDatabase => {
                if self.sidebar == Sidebar::Database && !self.explorer_collapsed {
                    self.explorer_collapsed = true;
                } else {
                    self.sidebar = Sidebar::Database;
                    self.explorer_collapsed = false;
                    // Prefill a sensible path in the open project
                    // so Create is one click, not a typing test.
                    if self.db_mgr.path_input.is_empty() {
                        if let Some(project) = &self.project {
                            self.db_mgr.path_input =
                                project.path.join("app.db").display().to_string();
                        }
                    }
                    if self.db_mgr.db.is_some() {
                        self.db_refresh_schema();
                    }
                }
                Task::none()
            }
            Message::RailIcon => {
                if self.sidebar == Sidebar::Icon && !self.explorer_collapsed {
                    self.explorer_collapsed = true;
                } else {
                    self.sidebar = Sidebar::Icon;
                    self.explorer_collapsed = false;
                    // Prefill the save path in the open project
                    // so Save lands where the package builder
                    // looks, without a typing test.
                    if self.icon_ed.path_input.is_empty() {
                        if let Some(project) = &self.project {
                            self.icon_ed.path_input = project
                                .path
                                .join("assets")
                                .join("icon.png")
                                .display()
                                .to_string();
                        }
                    }
                }
                Task::none()
            }
            Message::RailAi => {
                if self.sidebar == Sidebar::Ai && !self.explorer_collapsed {
                    self.explorer_collapsed = true;
                } else {
                    self.sidebar = Sidebar::Ai;
                    self.explorer_collapsed = false;
                }
                Task::none()
            }
            Message::AiInputChanged(v) => {
                self.ai_panel.input = v;
                Task::none()
            }
            Message::AiSend => {
                let text = self.ai_panel.input.trim().to_string();
                if text.is_empty() {
                    self.ai_panel.error = Some("Type a message first.".to_string());
                } else {
                    self.ai_panel.input.clear();
                    self.ai_send_turn(AiActionKind::Chat, text.clone(), text);
                }
                Task::none()
            }
            Message::AiExplain => {
                let has_selection = self
                    .editor
                    .selection()
                    .is_some_and(|s| !s.trim().is_empty());
                if !has_selection && self.editor_path.is_none() {
                    self.ai_panel.error =
                        Some("Open a code file (and select code) first.".to_string());
                } else {
                    // Visible context change: the checkbox
                    // checks itself, the preview line updates.
                    if has_selection {
                        self.ai_panel.include_selection = true;
                    } else {
                        self.ai_panel.include_file = true;
                    }
                    let prompt = ai::explain_request(has_selection);
                    self.ai_send_turn(AiActionKind::Explain, prompt.clone(), prompt);
                }
                Task::none()
            }
            Message::AiFix => {
                if self.editor_path.is_none() {
                    self.ai_panel.error =
                        Some("Open the file with the diagnostics first.".to_string());
                } else if self.lsp_diagnostics.is_empty() {
                    self.ai_panel.error = Some(
                        "No diagnostics to fix — rust-analyzer reports the open \
                         files clean (or is not running; see Problems)."
                            .to_string(),
                    );
                } else {
                    self.ai_panel.include_file = true;
                    self.ai_panel.include_diagnostics = true;
                    self.ai_panel.pending_target = self
                        .editor_path
                        .clone()
                        .map(|path| (path, self.editor.text()));
                    let prompt = ai::fix_request();
                    self.ai_send_turn(
                        AiActionKind::Fix,
                        "Fix the diagnostics in the open file".to_string(),
                        prompt,
                    );
                }
                Task::none()
            }
            Message::AiGenerate => {
                let prompt = self.ai_panel.input.trim().to_string();
                if prompt.is_empty() {
                    self.ai_panel.error =
                        Some("Type what to generate in the message box first.".to_string());
                } else if self.editor_path.is_none() {
                    self.ai_panel.error = Some(
                        "Open the file to generate into first — the proposal is \
                         a diff against it."
                            .to_string(),
                    );
                } else {
                    self.ai_panel.input.clear();
                    self.ai_panel.include_file = true;
                    self.ai_panel.pending_target = self
                        .editor_path
                        .clone()
                        .map(|path| (path, self.editor.text()));
                    self.ai_send_turn(
                        AiActionKind::Generate,
                        format!("Generate: {prompt}"),
                        ai::generate_request(&prompt),
                    );
                }
                Task::none()
            }
            Message::AiApplyEdit => {
                self.ai_apply_edit();
                Task::none()
            }
            Message::AiRejectEdit => {
                self.ai_panel.proposed = None;
                self.ai_panel.notice = Some("Proposed edit rejected — file untouched.".to_string());
                Task::none()
            }
            Message::AiInsertBlock(entry, block) => {
                self.ai_insert_block(entry, block);
                Task::none()
            }
            Message::AiIncludeFileToggled(v) => {
                self.ai_panel.include_file = v;
                Task::none()
            }
            Message::AiIncludeSelectionToggled(v) => {
                self.ai_panel.include_selection = v;
                Task::none()
            }
            Message::AiIncludeDiagnosticsToggled(v) => {
                self.ai_panel.include_diagnostics = v;
                Task::none()
            }
            Message::SettingsOpen => {
                self.show_settings_dialog = true;
                self.show_new_dialog = false;
                Task::none()
            }
            Message::SettingsClose => {
                // Close saves the AI fields (and everything
                // else). A malformed file keeps the dialog
                // open on the first click with the warning
                // showing; the second informed click
                // overwrites and closes.
                if self.settings_save() {
                    self.show_settings_dialog = false;
                }
                Task::none()
            }
            Message::SettingsCloseWithoutSaving => {
                self.show_settings_dialog = false;
                self.settings_overwrite_armed = false;
                Task::none()
            }
            Message::SettingsThemeSelected(theme) => {
                self.settings.theme = theme;
                self.persist_settings_change();
                // Live across both windows: libcosmic theme
                // for every widget, palette roles for the
                // surfaces the app paints itself.
                cosmic::command::set_theme(cosmic_theme_for(theme))
            }
            Message::SettingsFontSizeChanged(size) => {
                self.settings.editor_font_size = size.clamp(
                    settings::EDITOR_FONT_SIZE_MIN,
                    settings::EDITOR_FONT_SIZE_MAX,
                );
                self.persist_settings_change();
                Task::none()
            }
            Message::SettingsTabWidthSelected(width) => {
                self.settings.tab_width = if settings::TAB_WIDTHS.contains(&width) {
                    width
                } else {
                    settings::TAB_WIDTH_DEFAULT
                };
                self.persist_settings_change();
                Task::none()
            }
            Message::SettingsWordWrapToggled(v) => {
                self.settings.editor_word_wrap = v;
                self.persist_settings_change();
                Task::none()
            }
            Message::SettingsShowStatusBarToggled(v) => {
                self.settings.show_status_bar = v;
                self.persist_settings_change();
                Task::none()
            }
            Message::SettingsShowBottomPanelToggled(v) => {
                self.settings.show_bottom_panel = v;
                self.persist_settings_change();
                Task::none()
            }
            Message::SettingsShowOutlineToggled(v) => {
                self.settings.show_outline = v;
                self.persist_settings_change();
                Task::none()
            }
            Message::SettingsShowBreadcrumbsToggled(v) => {
                self.settings.show_breadcrumbs = v;
                self.persist_settings_change();
                Task::none()
            }
            Message::SettingsGridSnapToggled(v) => {
                self.settings.designer_grid_snap = v;
                self.persist_settings_change();
                Task::none()
            }
            Message::SettingsBaseUrlChanged(v) => {
                self.settings.base_url = v;
                Task::none()
            }
            Message::SettingsImageModelChanged(v) => {
                self.settings.model = v;
                Task::none()
            }
            Message::SettingsChatBaseUrlChanged(v) => {
                self.settings.chat_base_url = v;
                Task::none()
            }
            Message::SettingsChatModelChanged(v) => {
                self.settings.chat_model = v;
                Task::none()
            }
            Message::SettingsKeyChanged(v) => {
                self.settings_key_input = v;
                Task::none()
            }
            Message::SettingsKeyVisibility => {
                self.settings_key_visible = !self.settings_key_visible;
                Task::none()
            }
            Message::SettingsSave => {
                self.settings_save();
                Task::none()
            }
            Message::SettingsMcpNameChanged(v) => {
                self.settings_mcp_name = v;
                Task::none()
            }
            Message::SettingsMcpCommandChanged(v) => {
                self.settings_mcp_command = v;
                Task::none()
            }
            Message::SettingsMcpArgsChanged(v) => {
                self.settings_mcp_args = v;
                Task::none()
            }
            Message::SettingsMcpAdd => {
                self.settings_mcp_add();
                Task::none()
            }
            Message::SettingsMcpRemove(name) => {
                self.settings_mcp_remove(&name);
                Task::none()
            }
            Message::AiMcpConnect(name) => {
                self.ai_mcp_connect(&name);
                Task::none()
            }
            Message::AiMcpDisconnect(name) => {
                self.ai_mcp_disconnect(&name);
                self.ai_panel.notice = Some(format!("MCP server \"{name}\" disconnected."));
                Task::none()
            }
            Message::DbPathChanged(v) => {
                self.db_mgr.path_input = v;
                Task::none()
            }
            Message::DbOpenPath => {
                let path = PathBuf::from(self.db_mgr.path_input.trim());
                if path.as_os_str().is_empty() {
                    self.db_fail("Type a database path first, or use Browse.".to_string());
                } else {
                    self.db_open(path, false);
                }
                Task::none()
            }
            Message::DbCreatePath => {
                let path = PathBuf::from(self.db_mgr.path_input.trim());
                if path.as_os_str().is_empty() {
                    self.db_fail("Type a path for the new database first.".to_string());
                } else {
                    self.db_open(path, true);
                }
                Task::none()
            }
            Message::DbOpenPicker => cosmic::task::future(async move {
                use cosmic::dialog::file_chooser;
                let dialog = file_chooser::open::Dialog::new().title("Open SQLite database");
                match dialog.open_file().await {
                    Ok(response) => match response.url().to_file_path() {
                        Ok(path) => Message::DbPicked(Some(path.to_string_lossy().into_owned())),
                        Err(()) => {
                            Message::DbPickFailed(format!("{} is not a local file", response.url()))
                        }
                    },
                    Err(file_chooser::Error::Cancelled) => Message::DbPicked(None),
                    Err(why) => Message::DbPickFailed(format!("{why}")),
                }
            }),
            Message::DbPicked(picked) => {
                if let Some(path) = picked {
                    self.db_open(PathBuf::from(path), false);
                }
                Task::none()
            }
            Message::DbPickFailed(why) => {
                self.db_fail(format!("Browse failed: {why} — type a path instead."));
                Task::none()
            }
            Message::DbOpenRecent(path) => {
                self.db_open(path, false);
                Task::none()
            }
            Message::DbClose => {
                if let Some(db) = self.db_mgr.db.take() {
                    self.log(format!("Database: closed {}", db.path().display()));
                }
                self.db_mgr.schema.clear();
                self.db_mgr.selected = None;
                self.db_mgr.page = None;
                self.db_mgr.selected_row = None;
                self.db_mgr.edit_fields.clear();
                self.db_mgr.query_result = None;
                self.db_mgr.confirm = None;
                self.db_mgr.notice = Some("No database open.".to_string());
                Task::none()
            }
            Message::DbRefreshSchema => {
                self.db_refresh_schema();
                Task::none()
            }
            Message::DbSelectObject(name) => {
                self.db_select_object(name);
                Task::none()
            }
            Message::DbPrevPage => {
                self.db_mgr.offset = self.db_mgr.offset.saturating_sub(db::PAGE_SIZE);
                self.db_mgr.selected_row = None;
                self.db_load_page();
                self.db_reset_edit_strip(None);
                Task::none()
            }
            Message::DbNextPage => {
                self.db_mgr.offset += db::PAGE_SIZE;
                self.db_mgr.selected_row = None;
                self.db_load_page();
                self.db_reset_edit_strip(None);
                Task::none()
            }
            Message::DbSelectRow(row) => {
                self.db_mgr.selected_row = Some(row);
                self.db_reset_edit_strip(Some(row));
                Task::none()
            }
            Message::DbEditFieldChanged(i, v) => {
                if let Some(field) = self.db_mgr.edit_fields.get_mut(i) {
                    field.text = v;
                    // Typing a value means it is not NULL anymore.
                    if !field.text.is_empty() {
                        field.null = false;
                    }
                }
                Task::none()
            }
            Message::DbEditNullToggled(i, null) => {
                if let Some(field) = self.db_mgr.edit_fields.get_mut(i) {
                    field.null = null;
                }
                Task::none()
            }
            Message::DbSaveRow => {
                let (table, rowid, original) = match (
                    self.db_mgr.selected_table().cloned(),
                    self.db_mgr.selected_row,
                    self.db_mgr.page.clone(),
                ) {
                    (Some(t), Some(r), Some(page)) => (
                        t,
                        page.rowids.get(r).copied().flatten(),
                        page.rows.get(r).cloned(),
                    ),
                    _ => {
                        self.db_fail("Select a row first, then Save row.".to_string());
                        return Task::none();
                    }
                };
                let Some(original) = original else {
                    self.db_fail("That row is gone — refresh and try again.".to_string());
                    return Task::none();
                };
                match self.db_strip_values() {
                    Ok(values) => {
                        let result = self
                            .db_mgr
                            .db
                            .as_mut()
                            .map(|db| db.update_row(&table, rowid, &original, &values));
                        match result {
                            Some(Ok(1)) => {
                                self.db_succeed(format!("Row updated in {}.", table.name));
                                let row = self.db_mgr.selected_row;
                                self.db_refresh_schema();
                                self.db_mgr.selected_row = row;
                                self.db_reset_edit_strip(row);
                            }
                            Some(Ok(n)) => {
                                self.db_succeed(format!(
                                    "{n} rows updated in {} — the row identity matched more than one row.",
                                    table.name
                                ));
                                self.db_refresh_schema();
                            }
                            Some(Err(msg)) => self.db_fail(msg),
                            None => self.db_fail("No database open.".to_string()),
                        }
                    }
                    Err(msg) => self.db_fail(msg),
                }
                Task::none()
            }
            Message::DbInsertRow => {
                let Some(table) = self.db_mgr.selected_table().cloned() else {
                    self.db_fail("Select a table first.".to_string());
                    return Task::none();
                };
                match self.db_strip_values() {
                    Ok(values) => {
                        let result = self
                            .db_mgr
                            .db
                            .as_mut()
                            .map(|db| db.insert_row(&table, &values));
                        match result {
                            Some(Ok(id)) => {
                                self.db_succeed(format!(
                                    "Row inserted into {} (id {id}).",
                                    table.name
                                ));
                                // Jump to the last page so the new
                                // row is visible (offset clamps).
                                self.db_mgr.offset = usize::MAX / 2;
                                self.db_mgr.selected_row = None;
                                self.db_refresh_schema();
                                self.db_reset_edit_strip(None);
                            }
                            Some(Err(msg)) => self.db_fail(msg),
                            None => self.db_fail("No database open.".to_string()),
                        }
                    }
                    Err(msg) => self.db_fail(msg),
                }
                Task::none()
            }
            Message::DbNewRow => {
                self.db_mgr.selected_row = None;
                self.db_reset_edit_strip(None);
                Task::none()
            }
            Message::DbDeleteRow => {
                if self.db_mgr.selected_row.is_some() {
                    self.db_mgr.confirm = Some(DbConfirm::DeleteRow);
                } else {
                    self.db_fail("Select a row first, then Delete row.".to_string());
                }
                Task::none()
            }
            Message::DbConfirmNo => {
                self.db_mgr.confirm = None;
                Task::none()
            }
            Message::DbConfirmYes => {
                match self.db_mgr.confirm.take() {
                    Some(DbConfirm::DeleteRow) => {
                        let (table, rowid, original) = match (
                            self.db_mgr.selected_table().cloned(),
                            self.db_mgr.selected_row,
                            self.db_mgr.page.clone(),
                        ) {
                            (Some(t), Some(r), Some(page)) => (
                                t,
                                page.rowids.get(r).copied().flatten(),
                                page.rows.get(r).cloned(),
                            ),
                            _ => {
                                self.db_fail("That row is gone — refresh.".to_string());
                                return Task::none();
                            }
                        };
                        let Some(original) = original else {
                            self.db_fail("That row is gone — refresh.".to_string());
                            return Task::none();
                        };
                        let result = self
                            .db_mgr
                            .db
                            .as_mut()
                            .map(|db| db.delete_row(&table, rowid, &original));
                        match result {
                            Some(Ok(n)) => {
                                self.db_succeed(format!(
                                    "{} deleted from {}.",
                                    plural(n, "row", "rows"),
                                    table.name
                                ));
                                self.db_mgr.selected_row = None;
                                self.db_refresh_schema();
                                self.db_reset_edit_strip(None);
                            }
                            Some(Err(msg)) => self.db_fail(msg),
                            None => self.db_fail("No database open.".to_string()),
                        }
                    }
                    Some(DbConfirm::DropObject { name, kind, .. }) => {
                        let result = self
                            .db_mgr
                            .db
                            .as_mut()
                            .map(|db| db.drop_object(&name, kind));
                        match result {
                            Some(Ok(())) => {
                                self.db_succeed(format!("Dropped {} {name}.", kind.label()));
                                if self.db_mgr.selected.as_deref() == Some(name.as_str()) {
                                    self.db_mgr.selected = None;
                                    self.db_mgr.page = None;
                                    self.db_mgr.selected_row = None;
                                    self.db_mgr.edit_fields.clear();
                                }
                                self.db_refresh_schema();
                            }
                            Some(Err(msg)) => self.db_fail(msg),
                            None => self.db_fail("No database open.".to_string()),
                        }
                    }
                    None => {}
                }
                Task::none()
            }
            Message::DbSqlAction(action) => {
                self.db_mgr.sql_editor.perform(action);
                Task::none()
            }
            Message::DbRunSql => {
                let sql = self.db_mgr.sql_editor.text();
                let result = self.db_mgr.db.as_mut().map(|db| db.run_query(&sql));
                match result {
                    Some(Ok(outcome)) => {
                        let summary = outcome.summary();
                        self.db_mgr.query_result = Some(outcome);
                        self.db_succeed(summary);
                        // DDL/writes may have changed schema and
                        // counts: reload both, keep selection.
                        self.db_refresh_schema();
                    }
                    Some(Err(msg)) => {
                        self.db_mgr.query_result = None;
                        self.db_fail(msg);
                    }
                    None => {
                        self.db_fail("No database open — open or create one first.".to_string())
                    }
                }
                Task::none()
            }
            Message::DbToggleCreateTable => {
                self.db_mgr.show_create = !self.db_mgr.show_create;
                Task::none()
            }
            Message::DbNewTableNameChanged(v) => {
                self.db_mgr.new_table_name = v;
                Task::none()
            }
            Message::DbNewColumnNameChanged(i, v) => {
                if let Some(col) = self.db_mgr.new_columns.get_mut(i) {
                    col.name = v;
                }
                Task::none()
            }
            Message::DbNewColumnTypeCycle(i) => {
                if let Some(col) = self.db_mgr.new_columns.get_mut(i) {
                    let pos = db::COLUMN_TYPES
                        .iter()
                        .position(|t| *t == col.decl_type)
                        .unwrap_or(0);
                    col.decl_type =
                        db::COLUMN_TYPES[(pos + 1) % db::COLUMN_TYPES.len()].to_string();
                }
                Task::none()
            }
            Message::DbNewColumnPkToggled(i, pk) => {
                if let Some(col) = self.db_mgr.new_columns.get_mut(i) {
                    col.primary_key = pk;
                }
                Task::none()
            }
            Message::DbNewColumnNotNullToggled(i, nn) => {
                if let Some(col) = self.db_mgr.new_columns.get_mut(i) {
                    col.not_null = nn;
                }
                Task::none()
            }
            Message::DbAddColumn => {
                self.db_mgr.new_columns.push(NewColumn::default());
                Task::none()
            }
            Message::DbRemoveColumn(i) => {
                if i < self.db_mgr.new_columns.len() && self.db_mgr.new_columns.len() > 1 {
                    self.db_mgr.new_columns.remove(i);
                }
                Task::none()
            }
            Message::DbCreateTable => {
                let name = self.db_mgr.new_table_name.trim().to_string();
                let columns = self.db_mgr.new_columns.clone();
                let result = self
                    .db_mgr
                    .db
                    .as_mut()
                    .map(|db| db.create_table(&name, &columns));
                match result {
                    Some(Ok(())) => {
                        self.db_succeed(format!("Table {name} created."));
                        self.db_mgr.show_create = false;
                        self.db_mgr.new_table_name.clear();
                        self.db_mgr.new_columns = DbManagerState::default().new_columns;
                        self.db_refresh_schema();
                        self.db_select_object(name);
                    }
                    Some(Err(msg)) => self.db_fail(msg),
                    None => {
                        self.db_fail("No database open — open or create one first.".to_string())
                    }
                }
                Task::none()
            }
            Message::DbDropObject(name) => {
                if let Some(obj) = self.db_mgr.schema.iter().find(|t| t.name == name) {
                    self.db_mgr.confirm = Some(DbConfirm::DropObject {
                        name: obj.name.clone(),
                        kind: obj.kind,
                        row_count: obj.row_count,
                    });
                }
                Task::none()
            }
            Message::IconToolSelected(tool) => {
                self.icon_ed.tool = tool;
                self.icon_ed.shape_drag = None;
                Task::none()
            }
            Message::IconColourSelected(colour) => {
                self.icon_ed.colour = colour;
                self.icon_ed.hex_input =
                    format!("#{:02X}{:02X}{:02X}", colour[0], colour[1], colour[2]);
                if self.icon_ed.tool == IconTool::Eraser {
                    self.icon_ed.tool = IconTool::Pencil;
                }
                Task::none()
            }
            Message::IconHexChanged(v) => {
                self.icon_ed.hex_input = v;
                Task::none()
            }
            Message::IconHexApply => {
                let hex = self.icon_ed.hex_input.trim().trim_start_matches('#');
                let parsed = if hex.len() == 6 {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    None
                };
                match parsed {
                    Some(v) => {
                        self.icon_ed.colour = [(v >> 16) as u8, (v >> 8) as u8, v as u8, 255];
                        self.icon_ed.error = None;
                        if self.icon_ed.tool == IconTool::Eraser {
                            self.icon_ed.tool = IconTool::Pencil;
                        }
                    }
                    None => self.icon_fail(format!(
                        "\"{}\" is not a #RRGGBB colour.",
                        self.icon_ed.hex_input.trim()
                    )),
                }
                Task::none()
            }
            Message::IconFilledToggled(filled) => {
                self.icon_ed.filled = filled;
                Task::none()
            }
            Message::IconCanvasPress(x, y) => {
                self.icon_press(x, y);
                Task::none()
            }
            Message::IconCanvasDrag(x, y) => {
                self.icon_drag(x, y);
                Task::none()
            }
            Message::IconCanvasRelease => {
                self.icon_release();
                Task::none()
            }
            Message::IconUndo => {
                if let Some(prev) = self.icon_ed.undo.pop() {
                    let current = std::mem::replace(&mut self.icon_ed.image, prev);
                    self.icon_ed.redo.push(current);
                    self.icon_ed.previews_dirty = true;
                }
                Task::none()
            }
            Message::IconRedo => {
                if let Some(next) = self.icon_ed.redo.pop() {
                    let current = std::mem::replace(&mut self.icon_ed.image, next);
                    self.icon_ed.undo.push(current);
                    self.icon_ed.previews_dirty = true;
                }
                Task::none()
            }
            Message::IconClear => {
                self.icon_ed.snapshot();
                let size = self.icon_ed.image.size();
                self.icon_ed.image = IconImage::new(size);
                self.icon_ed.previews_dirty = true;
                self.icon_ed.notice = Some("Canvas cleared (Undo brings it back).".to_string());
                Task::none()
            }
            Message::IconMasterSize(size) => {
                if size != self.icon_ed.image.size() {
                    self.icon_ed.snapshot();
                    self.icon_ed.image = self.icon_ed.image.resized(size);
                    self.icon_ed.cell_px = (512.0 / size as f32).clamp(1.0, 32.0);
                    self.icon_ed.previews_dirty = true;
                    self.icon_ed.notice = Some(format!("Master size {size}x{size}."));
                }
                Task::none()
            }
            Message::IconZoom(step) => {
                let ed = &mut self.icon_ed;
                ed.cell_px = if step > 0 {
                    (ed.cell_px * 1.5).min(32.0)
                } else {
                    (ed.cell_px / 1.5).max(1.0)
                };
                Task::none()
            }
            Message::IconPathChanged(v) => {
                self.icon_ed.path_input = v;
                Task::none()
            }
            Message::IconOpenPath => {
                let path = PathBuf::from(self.icon_ed.path_input.trim());
                if path.as_os_str().is_empty() {
                    self.icon_fail("Type a PNG path first, or use Browse.".to_string());
                } else {
                    self.icon_open(path);
                }
                Task::none()
            }
            Message::IconOpenPicker => cosmic::task::future(async move {
                use cosmic::dialog::file_chooser;
                let dialog = file_chooser::open::Dialog::new().title("Open PNG icon");
                match dialog.open_file().await {
                    Ok(response) => match response.url().to_file_path() {
                        Ok(path) => Message::IconPicked(Some(path.to_string_lossy().into_owned())),
                        Err(()) => Message::IconPickFailed(format!(
                            "{} is not a local file",
                            response.url()
                        )),
                    },
                    Err(file_chooser::Error::Cancelled) => Message::IconPicked(None),
                    Err(why) => Message::IconPickFailed(format!("{why}")),
                }
            }),
            Message::IconPicked(picked) => {
                if let Some(path) = picked {
                    self.icon_open(PathBuf::from(path));
                }
                Task::none()
            }
            Message::IconPickFailed(why) => {
                self.icon_fail(format!("Browse failed: {why} — type a path instead."));
                Task::none()
            }
            Message::IconOpenProjectIcon => {
                match &self.project {
                    None => self.icon_fail(
                        "No project open — open a project first, or Browse for a PNG.".to_string(),
                    ),
                    Some(project) => {
                        // The same lookup the package builder
                        // uses, so what opens here is what
                        // Package would install.
                        let meta = package::plan_package(&project.path, "", false);
                        let (pkg, bin) = match &meta {
                            Ok(plan) => {
                                (plan.package_name.clone(), plan.metadata.binary_name.clone())
                            }
                            Err(_) => (project.name.clone(), project.name.clone()),
                        };
                        match package::find_icon(&project.path, &pkg, &bin) {
                            Some(path) => self.icon_open(path),
                            None => self.icon_fail(format!(
                                "No icon asset in {} yet — draw one and Export set, \
                                 or Generate one with AI.",
                                project.path.display()
                            )),
                        }
                    }
                }
                Task::none()
            }
            Message::IconSave => {
                let typed = self.icon_ed.path_input.trim().to_string();
                let path = if !typed.is_empty() {
                    PathBuf::from(typed)
                } else if let Some(project) = &self.project {
                    project.path.join("assets").join("icon.png")
                } else {
                    self.icon_fail(
                        "No save path and no project open — type a path first.".to_string(),
                    );
                    return Task::none();
                };
                match self.icon_ed.image.save_png(&path) {
                    Ok(()) => {
                        self.icon_ed.path_input = path.display().to_string();
                        if let Some(project) = &self.project {
                            self.tree = project.tree_files();
                        }
                        self.icon_succeed(format!("Saved {}", path.display()));
                    }
                    Err(msg) => self.icon_fail(msg),
                }
                Task::none()
            }
            Message::IconExportSet => {
                match &self.project {
                    None => self.icon_fail(
                        "No project open — Export set writes into the project's assets/."
                            .to_string(),
                    ),
                    Some(project) => {
                        let project_path = project.path.clone();
                        match icon::export_icon_set(&self.icon_ed.image, &project_path) {
                            Ok(written) => {
                                if let Some(project) = &self.project {
                                    self.tree = project.tree_files();
                                }
                                self.icon_succeed(format!(
                                    "Exported {} files: {} (256, the one Package installs) \
                                     + assets/icons/icon-16/32/48/64/128/256.png",
                                    written.len(),
                                    written[0].display()
                                ));
                            }
                            Err(msg) => self.icon_fail(msg),
                        }
                    }
                }
                Task::none()
            }
            Message::IconPromptChanged(v) => {
                self.icon_ed.prompt = v;
                Task::none()
            }
            Message::IconGenerate => {
                self.icon_generate();
                Task::none()
            }
            Message::GitRefresh => {
                self.git_refresh();
                Task::none()
            }
            Message::GitStage(path) => {
                self.git_spawn(GitOp::Stage(vec![path]));
                Task::none()
            }
            Message::GitUnstage(path) => {
                // A staged rename unstages both its paths.
                let paths = self
                    .git_status
                    .as_ref()
                    .and_then(|s| s.entries.iter().find(|e| e.path == path))
                    .map(|e| e.unstage_paths())
                    .unwrap_or_else(|| vec![path]);
                self.git_spawn(GitOp::Unstage(paths));
                Task::none()
            }
            Message::GitStageAll => {
                self.git_spawn(GitOp::StageAll);
                Task::none()
            }
            Message::GitUnstageAll => {
                self.git_spawn(GitOp::UnstageAll);
                Task::none()
            }
            Message::GitCommitMessageChanged(v) => {
                self.git_message = v;
                Task::none()
            }
            Message::GitCommit => {
                self.git_commit(false);
                Task::none()
            }
            Message::GitCommitAndPush => {
                self.git_commit(true);
                Task::none()
            }
            Message::GitAmendToggled(amend) => {
                self.git_mgr.amend = amend;
                Task::none()
            }
            Message::GitTabSelected(tab) => {
                self.git_mgr.tab = Some(tab);
                Task::none()
            }
            Message::GitDiffModeSelected(mode) => {
                self.git_mgr.diff_mode = Some(mode);
                Task::none()
            }
            Message::GitShowDiff(path, staged) => {
                self.git_mgr.selected_untracked = self
                    .git_status
                    .as_ref()
                    .is_some_and(|s| s.untracked().iter().any(|e| e.path == path));
                self.git_mgr.selected = Some((path.clone(), staged));
                self.git_mgr.diff_title = path.clone();
                self.git_spawn(GitOp::ShowDiff { path, staged });
                Task::none()
            }
            Message::GitOpenFile(path) => {
                let Some(status) = &self.git_status else {
                    return Task::none();
                };
                let full = status.root.join(&path);
                if !full.exists() {
                    self.log(format!("{path} is deleted — nothing to open."));
                    self.git_notice = Some(format!("{path} is deleted — nothing to open."));
                    return Task::none();
                }
                if path.ends_with(".form.json") {
                    // Same as an Explorer form click: load into
                    // the designer, placement untouched. Docked:
                    // its whole pane replaces the Git panel.
                    // Popped: raise that window, Git stays.
                    self.load_form(&full);
                    self.show_designer_pane();
                    self.designer_focused = true;
                    match self.designer_window {
                        Some(id) => window::gain_focus(id),
                        None => Task::none(),
                    }
                } else {
                    self.load_code_file(&full);
                    // Back to the code pane: the editor is the
                    // point of opening the file.
                    self.show_code_pane();
                    self.explorer_collapsed = false;
                    Task::none()
                }
            }
            Message::GitFetch => {
                self.git_spawn(GitOp::Fetch);
                Task::none()
            }
            Message::GitPull => {
                self.git_spawn(GitOp::Pull);
                Task::none()
            }
            Message::GitPush => {
                self.git_spawn(GitOp::Push);
                Task::none()
            }
            Message::GitSync => {
                self.git_spawn(GitOp::Sync);
                Task::none()
            }
            Message::GitCloneUrlChanged(v) => {
                self.git_mgr.clone_url = v;
                Task::none()
            }
            Message::GitCloneDestChanged(v) => {
                self.git_mgr.clone_dest = v;
                Task::none()
            }
            Message::GitCloneShallowToggled(v) => {
                self.git_mgr.clone_shallow = v;
                Task::none()
            }
            Message::GitCloneSubmodulesToggled(v) => {
                self.git_mgr.clone_submodules = v;
                Task::none()
            }
            Message::GitCloneStart => {
                let url = self.git_mgr.clone_url.trim().to_string();
                let dest_text = self.git_mgr.clone_dest.trim().to_string();
                // Empty destination: derive the folder name from
                // the URL, next to the open project (or home).
                let dest = if dest_text.is_empty() {
                    let name = url
                        .trim_end_matches('/')
                        .rsplit(['/', ':'])
                        .next()
                        .unwrap_or("repo")
                        .trim_end_matches(".git")
                        .to_string();
                    let parent = self
                        .project
                        .as_ref()
                        .and_then(|p| p.path.parent().map(|p| p.to_path_buf()))
                        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
                        .unwrap_or_else(|| PathBuf::from("."));
                    parent.join(if name.is_empty() { "repo".into() } else { name })
                } else {
                    PathBuf::from(&dest_text)
                };
                match git::validate_clone(&url, &dest) {
                    Ok(()) => {
                        self.git_notice = None;
                        self.git_spawn(GitOp::Clone {
                            url,
                            dest,
                            shallow: self.git_mgr.clone_shallow,
                            submodules: self.git_mgr.clone_submodules,
                        });
                    }
                    Err(why) => {
                        self.git_notice = Some(why);
                    }
                }
                Task::none()
            }
            Message::GitCheckout(name) => {
                // Remote branch: check out the local name (git
                // creates a tracking branch); local: as-is.
                let local = if let Some((remote, rest)) = name.split_once('/') {
                    if self.git_mgr.remotes.iter().any(|r| r.name == remote) {
                        rest.to_string()
                    } else {
                        name.clone()
                    }
                } else {
                    name.clone()
                };
                self.git_spawn(GitOp::Checkout(local));
                Task::none()
            }
            Message::GitNewBranchChanged(v) => {
                self.git_mgr.new_branch = v;
                Task::none()
            }
            Message::GitCreateBranch => {
                match git::validate_branch_name(&self.git_mgr.new_branch) {
                    Ok(()) => {
                        let name = self.git_mgr.new_branch.trim().to_string();
                        self.git_mgr.new_branch.clear();
                        self.git_notice = None;
                        self.git_spawn(GitOp::CreateBranch(name));
                    }
                    Err(why) => self.git_notice = Some(why),
                }
                Task::none()
            }
            Message::GitDeleteBranch(name, force) => {
                self.git_mgr.confirm = Some(GitConfirm::DeleteBranch(name, force));
                Task::none()
            }
            Message::GitShowCommit(hash, title) => {
                self.git_mgr.selected = None;
                self.git_mgr.diff_title = title.clone();
                self.git_spawn(GitOp::ShowCommit { hash, title });
                Task::none()
            }
            Message::GitStashMessageChanged(v) => {
                self.git_mgr.stash_message = v;
                Task::none()
            }
            Message::GitStashPush => {
                let message = self.git_mgr.stash_message.trim().to_string();
                self.git_mgr.stash_message.clear();
                self.git_spawn(GitOp::StashPush(message));
                Task::none()
            }
            Message::GitStashPop(i) => {
                self.git_spawn(GitOp::StashPop(i));
                Task::none()
            }
            Message::GitStashApply(i) => {
                self.git_spawn(GitOp::StashApply(i));
                Task::none()
            }
            Message::GitStashDrop(i) => {
                self.git_mgr.confirm = Some(GitConfirm::DropStash(i));
                Task::none()
            }
            Message::GitRemoteNameChanged(v) => {
                self.git_mgr.remote_name = v;
                Task::none()
            }
            Message::GitRemoteUrlChanged(v) => {
                self.git_mgr.remote_url = v;
                Task::none()
            }
            Message::GitRemoteAdd => {
                match git::validate_remote(&self.git_mgr.remote_name, &self.git_mgr.remote_url) {
                    Ok(()) => {
                        let name = self.git_mgr.remote_name.trim().to_string();
                        let url = self.git_mgr.remote_url.trim().to_string();
                        self.git_mgr.remote_name.clear();
                        self.git_mgr.remote_url.clear();
                        self.git_notice = None;
                        self.git_spawn(GitOp::RemoteAdd(name, url));
                    }
                    Err(why) => self.git_notice = Some(why),
                }
                Task::none()
            }
            Message::GitRemoteRemove(name) => {
                self.git_spawn(GitOp::RemoteRemove(name));
                Task::none()
            }
            Message::GitDiscardFile(path, untracked) => {
                self.git_mgr.confirm = Some(GitConfirm::DiscardFile(path, untracked));
                Task::none()
            }
            Message::GitStageHunk(fi, hi) => {
                if let Some(patch) = self.git_hunk_patch(fi, hi) {
                    self.git_spawn(GitOp::ApplyPatch {
                        patch,
                        cached: true,
                        reverse: false,
                        label: "git apply --cached (stage hunk)".into(),
                    });
                }
                Task::none()
            }
            Message::GitUnstageHunk(fi, hi) => {
                if let Some(patch) = self.git_hunk_patch(fi, hi) {
                    self.git_spawn(GitOp::ApplyPatch {
                        patch,
                        cached: true,
                        reverse: true,
                        label: "git apply --cached --reverse (unstage hunk)".into(),
                    });
                }
                Task::none()
            }
            Message::GitDiscardHunk(fi, hi) => {
                self.git_mgr.confirm = Some(GitConfirm::DiscardHunk(fi, hi));
                Task::none()
            }
            Message::GitBlame(path) => {
                self.git_spawn(GitOp::Blame(path));
                Task::none()
            }
            Message::GitFileHistory(path) => {
                self.git_spawn(GitOp::FileHistory(path));
                Task::none()
            }
            Message::GitConfirmNo => {
                self.git_mgr.confirm = None;
                Task::none()
            }
            Message::GitConfirmYes => {
                match self.git_mgr.confirm.take() {
                    Some(GitConfirm::DeleteBranch(name, force)) => {
                        self.git_spawn(GitOp::DeleteBranch(name, force));
                    }
                    Some(GitConfirm::DropStash(i)) => {
                        self.git_spawn(GitOp::StashDrop(i));
                    }
                    Some(GitConfirm::DiscardFile(path, untracked)) => {
                        self.git_spawn(GitOp::Discard { path, untracked });
                    }
                    Some(GitConfirm::DiscardHunk(fi, hi)) => {
                        if let Some(patch) = self.git_hunk_patch(fi, hi) {
                            self.git_spawn(GitOp::ApplyPatch {
                                patch,
                                cached: false,
                                reverse: true,
                                label: "git apply --reverse (discard hunk)".into(),
                            });
                        }
                    }
                    None => {}
                }
                Task::none()
            }
            Message::OutlineItemClicked(line) => {
                // Jump the editor cursor to the outline row's
                // line (1-based in the message, 0-based here).
                self.editor.move_to(cosmic::widget::text_editor::Cursor {
                    position: cosmic::widget::text_editor::Position {
                        line: line.saturating_sub(1),
                        column: 0,
                    },
                    selection: None,
                });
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
                // Grid snap (Settings): applied to the
                // form-space point after the existing
                // canvas->form conversion; layout.rs drag
                // math untouched. Edge clamping in
                // add_control still wins at the form edge.
                let snap = self.settings.designer_grid_snap;
                let fx = snap_to_grid(fx, snap);
                let fy = snap_to_grid(fy, snap);
                if let Some(before) = self.form.clone() {
                    let form = self.form.as_mut().unwrap();
                    let control = form.add_control(kind, fx as i32, fy as i32);
                    let id = control.id.clone();
                    let name = control.name.clone();
                    self.set_selection(Some(id));
                    self.push_form_undo(before);
                    self.toolbox_pending = None;
                    self.log(format!("Placed {name} ({}) on the form.", kind.label()));
                } else {
                    self.log("No form open — open a .form.json from the Project Browser first.");
                }
                Task::none()
            }
            Message::CanvasSelect(id) => {
                self.designer_guides.clear();
                self.set_selection(id);
                Task::none()
            }
            Message::CanvasDragBegin(id) => {
                // Grabbing a control outside the multi-
                // selection resets to single-select; grabbing
                // a member keeps the set and drags the whole
                // set (Tier 2 group drag; locked members
                // stay put). The grabbed member becomes
                // primary and is the one grid/guide snap
                // acts on; the rest follow by the same delta.
                if self.selected_controls.contains(&id) {
                    self.selected_control = Some(id.clone());
                } else {
                    self.set_selection(Some(id.clone()));
                }
                let grabbed_locked = self
                    .form
                    .as_ref()
                    .and_then(|form| form.control(&id))
                    .is_some_and(|c| c.locked);
                if grabbed_locked && self.selected_controls.len() > 1 {
                    self.log(
                        "That control is locked, so it cannot start a group drag — grab an unlocked member; locked members stay put.",
                    );
                }
                self.drag_grabbed = Some(id);
                self.drag_orig = self.movable_selection().0;
                self.resize_members.clear();
                self.begin_form_gesture();
                Task::none()
            }
            Message::CanvasDragTo(fx, fy) => {
                // Lazily seed the gesture origins if a drag
                // arrives without a begin (headless tests):
                // the primary is the grabbed control.
                if self.drag_orig.is_empty() {
                    self.drag_grabbed = self.selected_control.clone();
                    self.drag_orig = self.movable_selection().0;
                    if self.gesture_before.is_none() {
                        self.begin_form_gesture();
                    }
                }
                let Some(grabbed) = self.drag_grabbed.clone() else {
                    return Task::none();
                };
                let Some(&(_, grabbed_orig)) = self.drag_orig.iter().find(|(id, _)| id == &grabbed)
                else {
                    // Grabbed control is locked (absent from
                    // the movable set): nothing moves.
                    return Task::none();
                };
                let snap = self.settings.designer_grid_snap;
                let fx = snap_to_grid(fx, snap);
                let fy = snap_to_grid(fy, snap);
                // Alignment guides (Tier 1): grid snap first,
                // then snap the GRABBED control to other
                // controls/form centre within 6 units.
                // Fellow movable members are not snap targets
                // (they move with it); locked members are.
                let (fx, fy) = match &self.form {
                    Some(form) => {
                        let movable_ids: Vec<&str> =
                            self.drag_orig.iter().map(|(id, _)| id.as_str()).collect();
                        let others: Vec<(i32, i32, u32, u32)> = form
                            .controls
                            .iter()
                            .filter(|c| !movable_ids.contains(&c.id.as_str()))
                            .map(|c| (c.x, c.y, c.w, c.h))
                            .collect();
                        let (pos, guides) = snap_move_to_guides(
                            (fx, fy),
                            (grabbed_orig.2, grabbed_orig.3),
                            &others,
                            form.width,
                            form.height,
                            6.0,
                        );
                        self.designer_guides = guides;
                        pos
                    }
                    None => (fx, fy),
                };
                // One delta for the whole set, clamped so
                // the set stops as a rigid body at the form
                // edge; applied to the gesture origins, so
                // dragging back restores exact positions.
                let orig_rects: Vec<(i32, i32, u32, u32)> =
                    self.drag_orig.iter().map(|(_, r)| *r).collect();
                let Some(form) = &self.form else {
                    return Task::none();
                };
                let (dx, dy) = clamp_group_delta(
                    &orig_rects,
                    fx.round() as i32 - grabbed_orig.0,
                    fy.round() as i32 - grabbed_orig.1,
                    form.width,
                    form.height,
                );
                let before: Vec<(String, (i32, i32))> = self
                    .drag_orig
                    .iter()
                    .filter_map(|(id, _)| {
                        self.form
                            .as_ref()
                            .and_then(|form| form.control(id))
                            .map(|c| (id.clone(), (c.x, c.y)))
                    })
                    .collect();
                if let Some(form) = &mut self.form {
                    for (id, rect) in &self.drag_orig {
                        form.move_control(id, rect.0 + dx, rect.1 + dy);
                    }
                }
                let changed = before.iter().any(|(id, pos)| {
                    self.form
                        .as_ref()
                        .and_then(|form| form.control(id))
                        .is_some_and(|c| (c.x, c.y) != *pos)
                });
                if changed {
                    self.commit_form_gesture_change();
                }
                Task::none()
            }
            Message::CanvasResizeBegin(handle) => {
                // Handles sit on the movable members'
                // bounding box (Tier 2 group resize; single
                // selection = the control itself). Locked
                // members are excluded and stay put.
                let (movable, locked) = self.movable_selection();
                if movable.is_empty() {
                    self.resize_orig = None;
                    self.resize_members.clear();
                    if locked > 0 {
                        self.log("Selection is locked — resize blocked until unlocked (Ctrl+L).");
                    }
                    return Task::none();
                }
                let rects: Vec<(i32, i32, u32, u32)> = movable.iter().map(|(_, r)| *r).collect();
                self.resize_orig = selection_bbox(&rects).map(|bbox| (handle, bbox));
                self.resize_members = movable;
                self.drag_grabbed = None;
                self.drag_orig.clear();
                if self.resize_orig.is_some() {
                    self.begin_form_gesture();
                }
                Task::none()
            }
            Message::CanvasResizeTo(dx, dy) => {
                if let Some((handle, orig_bbox)) = self.resize_orig {
                    if self.resize_members.is_empty() {
                        self.resize_members = self.movable_selection().0;
                    }
                    if let Some(form) = &mut self.form {
                        // The bounding box resizes exactly like
                        // a single control did (grid snap on
                        // the moving edge, guide snap after);
                        // members then scale proportionally
                        // from the original box into the new
                        // one. Properties X/Y/W/H read the
                        // primary live, so they track the drag.
                        let rect = resize_rect(
                            orig_bbox,
                            handle,
                            dx,
                            dy,
                            self.settings.designer_grid_snap,
                            GRID_SPACING,
                            form.width,
                            form.height,
                        );
                        let member_ids: Vec<&str> = self
                            .resize_members
                            .iter()
                            .map(|(id, _)| id.as_str())
                            .collect();
                        let others: Vec<(i32, i32, u32, u32)> = form
                            .controls
                            .iter()
                            .filter(|c| !member_ids.contains(&c.id.as_str()))
                            .map(|c| (c.x, c.y, c.w, c.h))
                            .collect();
                        let (rect, guides) = snap_resize_to_guides(
                            rect,
                            handle,
                            &others,
                            form.width,
                            form.height,
                            6.0,
                        );
                        self.designer_guides = guides;
                        let member_rects: Vec<(i32, i32, u32, u32)> =
                            self.resize_members.iter().map(|(_, r)| *r).collect();
                        let scaled = scale_rects_to_bbox(
                            &member_rects,
                            orig_bbox,
                            rect,
                            form.width,
                            form.height,
                        );
                        let before: Vec<(String, (i32, i32, u32, u32))> = self
                            .resize_members
                            .iter()
                            .filter_map(|(id, _)| {
                                form.control(id).map(|c| (id.clone(), (c.x, c.y, c.w, c.h)))
                            })
                            .collect();
                        for ((id, _), rect) in self.resize_members.iter().zip(&scaled) {
                            form.resize_control(id, rect.0, rect.1, rect.2, rect.3);
                        }
                        let changed = before.iter().any(|(id, rect)| {
                            form.control(id)
                                .is_some_and(|c| (c.x, c.y, c.w, c.h) != *rect)
                        });
                        if changed {
                            self.commit_form_gesture_change();
                        }
                    }
                }
                Task::none()
            }
            Message::CanvasDragEnd => {
                self.designer_guides.clear();
                // Release commits the gesture: form_dirty was
                // set on its first change; Save / Run writes
                // the .form.json and regenerates code from it,
                // exactly as after a drag-move. One undo entry
                // per gesture, however many members moved.
                self.gesture_before = None;
                self.resize_orig = None;
                self.drag_grabbed = None;
                self.drag_orig.clear();
                self.resize_members.clear();
                Task::none()
            }
            Message::FormUndo => {
                self.form_undo_redo(true);
                Task::none()
            }
            Message::FormRedo => {
                self.form_undo_redo(false);
                Task::none()
            }
            Message::CanvasDoubleClick(id) => {
                self.open_event_stub(&id);
                Task::none()
            }
            Message::GenerateFormProgram => {
                self.generate_form_program();
                Task::none()
            }
            Message::DeleteSelected => {
                self.designer_delete_selected();
                Task::none()
            }
            Message::DuplicateSelected => {
                self.designer_duplicate_selected();
                Task::none()
            }
            Message::CopySelected => {
                self.designer_copy_selected(false);
                Task::none()
            }
            Message::CutSelected => {
                self.designer_copy_selected(true);
                Task::none()
            }
            Message::PasteControls => {
                self.designer_paste_controls();
                Task::none()
            }
            Message::ZOrderSelected(op) => {
                self.designer_z_order(op);
                Task::none()
            }
            Message::ToggleLockSelected => {
                self.designer_toggle_lock();
                Task::none()
            }
            Message::CanvasToggleSelect(id) => {
                self.designer_guides.clear();
                self.designer_toggle_select(id);
                Task::none()
            }
            Message::CanvasCtrlEmptyClick => {
                self.log(format!(
                    "Ctrl-click on empty space — selection unchanged ({} selected). Ctrl-drag to add by lasso.",
                    self.selected_controls.len()
                ));
                Task::none()
            }
            Message::CanvasLassoSelect(band, additive) => {
                self.designer_guides.clear();
                self.designer_lasso_select(band, additive);
                Task::none()
            }
            Message::CanvasLassoCancelled => {
                self.log(format!(
                    "Lasso cancelled — selection unchanged ({} selected).",
                    self.selected_controls.len()
                ));
                Task::none()
            }
            Message::DesignerLayoutOp(op) => {
                self.designer_layout_op(op);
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
            Message::FlexPlaceholderChanged(v) => {
                if let Some(id) = self.flex_selected.clone() {
                    self.flex_edit_property(&id, PropertyValue::Placeholder(v));
                }
                Task::none()
            }
            Message::FlexItemsChanged(v) => {
                if let Some(id) = self.flex_selected.clone() {
                    self.flex_edit_property(&id, PropertyValue::Items(parse_items(&v)));
                }
                Task::none()
            }
            Message::FlexNumberChanged(v) => {
                if let Ok(value) = v.trim().parse::<f64>() {
                    self.prop_edit_begin("value");
                    if let Some(id) = self.flex_selected.clone() {
                        self.flex_edit_property(&id, PropertyValue::Number(value));
                    }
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
                    // Validate first so a failed rename leaves
                    // no undo entry; coalesced per typing run.
                    let valid = self.form.as_ref().is_some_and(|form| {
                        !v.trim().is_empty()
                            && form.control(&id).is_some_and(|c| c.name != v.trim())
                            && !form
                                .controls
                                .iter()
                                .any(|c| c.id != id && c.name == v.trim())
                    });
                    if valid {
                        self.prop_edit_begin("name");
                        if let Some(form) = &mut self.form {
                            match form.rename_control(&id, &v) {
                                Ok(()) => self.form_dirty = true,
                                Err(e) => self.log(format!("Rename failed: {e}")),
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::PropTextChanged(v) => {
                if self.selected_control.is_some() {
                    self.prop_edit_begin("text");
                }
                if let Some(c) = self.selected_control_mut() {
                    c.text = v;
                    self.form_dirty = true;
                }
                Task::none()
            }
            Message::PropXChanged(v) => {
                // Locked controls cannot move/resize, typed
                // geometry included.
                if self.selected_control().is_some_and(|c| c.locked) {
                    return Task::none();
                }
                if let Ok(x) = v.trim().parse::<i32>() {
                    self.prop_edit_begin("x");
                    if let Some(c) = self.selected_control_mut() {
                        c.x = x;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropYChanged(v) => {
                // Locked controls cannot move/resize, typed
                // geometry included.
                if self.selected_control().is_some_and(|c| c.locked) {
                    return Task::none();
                }
                if let Ok(y) = v.trim().parse::<i32>() {
                    self.prop_edit_begin("y");
                    if let Some(c) = self.selected_control_mut() {
                        c.y = y;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropWChanged(v) => {
                // Locked controls cannot move/resize, typed
                // geometry included.
                if self.selected_control().is_some_and(|c| c.locked) {
                    return Task::none();
                }
                if let Ok(w) = v.trim().parse::<u32>() {
                    self.prop_edit_begin("w");
                    if let Some(c) = self.selected_control_mut() {
                        c.w = w.max(1);
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropHChanged(v) => {
                // Locked controls cannot move/resize, typed
                // geometry included.
                if self.selected_control().is_some_and(|c| c.locked) {
                    return Task::none();
                }
                if let Ok(h) = v.trim().parse::<u32>() {
                    self.prop_edit_begin("h");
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
                    self.prop_edit_begin("bg");
                    if let Some(c) = self.selected_control_mut() {
                        c.bg = v;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropVisibleToggled(v) => {
                if self.selected_control.is_some() {
                    self.discrete_edit_begin();
                }
                if let Some(c) = self.selected_control_mut() {
                    c.visible = v;
                    self.form_dirty = true;
                }
                Task::none()
            }
            Message::PropEnabledToggled(v) => {
                if self.selected_control.is_some() {
                    self.discrete_edit_begin();
                }
                if let Some(c) = self.selected_control_mut() {
                    c.enabled = v;
                    self.form_dirty = true;
                }
                Task::none()
            }
            Message::PropItemsChanged(v) => {
                if self.selected_control.is_some() {
                    self.prop_edit_begin("items");
                }
                if let Some(c) = self.selected_control_mut() {
                    c.items = parse_items(&v);
                    // Keep the selection inside the new list.
                    if c.selected >= c.items.len() as i32 {
                        c.selected = c.items.len() as i32 - 1;
                    }
                    // Tab bodies stay parallel to titles.
                    if c.kind == ControlKind::Tabs {
                        c.page_texts.resize(c.items.len(), String::new());
                    }
                    self.form_dirty = true;
                }
                Task::none()
            }
            Message::PropPageTextsChanged(v) => {
                if self.selected_control.is_some() {
                    self.prop_edit_begin("page_texts");
                }
                if let Some(c) = self.selected_control_mut() {
                    c.page_texts = parse_items(&v);
                    c.page_texts.resize(c.items.len(), String::new());
                    self.form_dirty = true;
                }
                Task::none()
            }
            Message::PropValueChanged(v) => {
                if let Ok(value) = v.trim().parse::<f64>() {
                    if let Some(c) = self.selected_control_mut() {
                        c.value = value;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropMinChanged(v) => {
                if let Ok(min) = v.trim().parse::<f64>() {
                    self.prop_edit_begin("min");
                    if let Some(c) = self.selected_control_mut() {
                        c.min = min;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropMaxChanged(v) => {
                if let Ok(max) = v.trim().parse::<f64>() {
                    self.prop_edit_begin("max");
                    if let Some(c) = self.selected_control_mut() {
                        c.max = max;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropStepChanged(v) => {
                if let Ok(step) = v.trim().parse::<f64>() {
                    self.prop_edit_begin("step");
                    if let Some(c) = self.selected_control_mut() {
                        c.step = step;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropSelectedChanged(v) => {
                if let Ok(selected) = v.trim().parse::<i32>() {
                    self.prop_edit_begin("selected");
                    if let Some(c) = self.selected_control_mut() {
                        // -1 means no selection; anything past the
                        // end clamps to the last item.
                        c.selected = selected.min(c.items.len() as i32 - 1).max(-1);
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropCheckedToggled(v) => {
                if self.selected_control.is_some() {
                    self.discrete_edit_begin();
                }
                if let Some(c) = self.selected_control_mut() {
                    c.checked = v;
                    self.form_dirty = true;
                }
                Task::none()
            }
            Message::PropPathChanged(v) => {
                if self.selected_control.is_some() {
                    self.prop_edit_begin("path");
                }
                if let Some(c) = self.selected_control_mut() {
                    c.path = v.trim().to_string();
                    self.form_dirty = true;
                }
                Task::none()
            }
            Message::PropFgChanged(v) => {
                let v = v.trim().to_string();
                if v.len() == 7
                    && v.starts_with('#')
                    && v[1..].chars().all(|c| c.is_ascii_hexdigit())
                {
                    self.prop_edit_begin("fg");
                    if let Some(c) = self.selected_control_mut() {
                        c.fg = v;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropSwatchBg(hex) => {
                if self.selected_control.is_some() {
                    self.discrete_edit_begin();
                    if let Some(c) = self.selected_control_mut() {
                        c.bg = hex;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropSwatchFg(hex) => {
                if self.selected_control.is_some() {
                    self.discrete_edit_begin();
                    if let Some(c) = self.selected_control_mut() {
                        c.fg = hex;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::FormTitleChanged(v) => {
                if self.form.is_some() {
                    self.prop_edit_begin("form-title");
                    if let Some(form) = &mut self.form {
                        form.title = v;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::FormWChanged(v) => {
                if let Ok(w) = v.trim().parse::<u32>() {
                    self.prop_edit_begin("form-w");
                    if let Some(form) = &mut self.form {
                        form.width = w.clamp(100, 4000);
                        // Keep controls inside a shrunk form.
                        let ids: Vec<String> = form.controls.iter().map(|c| c.id.clone()).collect();
                        for id in ids {
                            if let Some(c) = form.control(&id) {
                                let (x, y) = (c.x, c.y);
                                form.move_control(&id, x, y);
                            }
                        }
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::FormHChanged(v) => {
                if let Ok(h) = v.trim().parse::<u32>() {
                    self.prop_edit_begin("form-h");
                    if let Some(form) = &mut self.form {
                        form.height = h.clamp(100, 4000);
                        let ids: Vec<String> = form.controls.iter().map(|c| c.id.clone()).collect();
                        for id in ids {
                            if let Some(c) = form.control(&id) {
                                let (x, y) = (c.x, c.y);
                                form.move_control(&id, x, y);
                            }
                        }
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::FormBgChanged(v) => {
                let v = v.trim().to_string();
                if v.is_empty()
                    || (v.len() == 7
                        && v.starts_with('#')
                        && v[1..].chars().all(|c| c.is_ascii_hexdigit()))
                {
                    self.prop_edit_begin("form-bg");
                    if let Some(form) = &mut self.form {
                        form.bg = v;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::FormSwatchBg(hex) => {
                if self.form.is_some() {
                    self.discrete_edit_begin();
                    if let Some(form) = &mut self.form {
                        form.bg = hex;
                        self.form_dirty = true;
                    }
                }
                Task::none()
            }
            Message::PropEventClicked(event) => {
                if let Some(id) = self.selected_control.clone() {
                    self.open_event_stub_for(&id, &event);
                }
                Task::none()
            }
            // Menu editor (Tier 2). Every op logs its result
            // or its refusal; validation warnings render in
            // the Menus section itself.
            Message::MenuAddMenu => {
                self.menu_op(
                    |form| {
                        form.add_menu();
                        true
                    },
                    "Added a menu — rename it in the Menus section, then + Item.",
                    "Could not add a menu.",
                );
                Task::none()
            }
            Message::MenuRemoveMenu(mi) => {
                let label = self
                    .form
                    .as_ref()
                    .and_then(|f| f.menus.get(mi))
                    .map(|m| m.label.clone())
                    .unwrap_or_default();
                self.menu_op(
                    |form| form.remove_menu(mi),
                    format!("Removed menu '{label}' (Ctrl+Z brings it back)."),
                    "That menu is already gone.",
                );
                Task::none()
            }
            Message::MenuMoveMenu(mi, delta) => {
                self.menu_op(
                    |form| form.move_menu(mi, delta),
                    "Moved menu.",
                    if delta < 0 {
                        "Already the first menu — order unchanged."
                    } else {
                        "Already the last menu — order unchanged."
                    },
                );
                Task::none()
            }
            Message::MenuLabelChanged(mi, value) => {
                self.menu_text_edit("menu-label", mi, 0, None, |form| {
                    if let Some(menu) = form.menus.get_mut(mi) {
                        menu.label = value;
                    }
                });
                Task::none()
            }
            Message::MenuAddItem(mi) => {
                let label = self
                    .form
                    .as_ref()
                    .and_then(|f| f.menus.get(mi))
                    .map(|m| m.label.clone())
                    .unwrap_or_default();
                self.menu_op(
                    |form| form.add_menu_item(mi).is_some(),
                    format!(
                        "Added an item to '{label}' — rename it, set a shortcut, click + handler."
                    ),
                    "That menu is gone — item not added.",
                );
                Task::none()
            }
            Message::MenuAddSubItem(mi, ii) => {
                let is_separator = self
                    .form
                    .as_ref()
                    .and_then(|f| f.menu_item(mi, ii, None))
                    .map(|item| item.separator)
                    .unwrap_or(false);
                self.menu_op(
                    |form| form.add_submenu_item(mi, ii).is_some(),
                    "Added a submenu item.",
                    if is_separator {
                        "A separator cannot hold submenu items — make it an item first."
                    } else {
                        "That item is gone — submenu item not added."
                    },
                );
                Task::none()
            }
            Message::MenuRemoveItem(mi, ii, ci) => {
                let label = self
                    .form
                    .as_ref()
                    .and_then(|f| f.menu_item(mi, ii, ci))
                    .map(|item| {
                        if item.separator {
                            "separator".to_string()
                        } else {
                            item.label.clone()
                        }
                    })
                    .unwrap_or_default();
                self.menu_op(
                    |form| form.remove_menu_item(mi, ii, ci),
                    format!("Removed menu item '{label}' (Ctrl+Z brings it back)."),
                    "That menu item is already gone.",
                );
                Task::none()
            }
            Message::MenuMoveItem(mi, ii, ci, delta) => {
                self.menu_op(
                    |form| form.move_menu_item(mi, ii, ci, delta),
                    "Moved menu item.",
                    if delta < 0 {
                        "Already first in its menu — order unchanged."
                    } else {
                        "Already last in its menu — order unchanged."
                    },
                );
                Task::none()
            }
            Message::MenuItemLabelChanged(mi, ii, ci, value) => {
                self.menu_text_edit("item-label", mi, ii, ci, |form| {
                    if let Some(item) = form.menu_item_mut(mi, ii, ci) {
                        item.label = value;
                    }
                });
                Task::none()
            }
            Message::MenuItemShortcutChanged(mi, ii, ci, value) => {
                self.menu_text_edit("item-shortcut", mi, ii, ci, |form| {
                    if let Some(item) = form.menu_item_mut(mi, ii, ci) {
                        item.shortcut = value;
                    }
                });
                Task::none()
            }
            Message::MenuItemSeparatorToggled(mi, ii, ci) => {
                let (label, has_children, was_separator) = self
                    .form
                    .as_ref()
                    .and_then(|f| f.menu_item(mi, ii, ci))
                    .map(|item| (item.label.clone(), item.is_submenu(), item.separator))
                    .unwrap_or_default();
                self.menu_op(
                    |form| match form.menu_item_mut(mi, ii, ci) {
                        Some(item) if !item.is_submenu() => {
                            item.separator = !item.separator;
                            true
                        }
                        _ => false,
                    },
                    if was_separator {
                        format!("'{label}' is a menu item again.")
                    } else {
                        format!("'{label}' is now a separator (its label/shortcut are kept).")
                    },
                    if has_children {
                        format!(
                            "'{label}' has submenu items — remove them before making it a separator."
                        )
                    } else {
                        "That menu item is gone.".to_string()
                    },
                );
                Task::none()
            }
            Message::MenuItemEnabledToggled(mi, ii, ci, value) => {
                self.menu_op(
                    |form| match form.menu_item_mut(mi, ii, ci) {
                        Some(item) if item.enabled != value => {
                            item.enabled = value;
                            true
                        }
                        _ => false,
                    },
                    if value {
                        "Menu item enabled."
                    } else {
                        "Menu item disabled — it shows dimmed and its shortcut will not fire."
                    },
                    "Menu item unchanged.",
                );
                Task::none()
            }
            Message::MenuItemCheckableToggled(mi, ii, ci, value) => {
                self.menu_op(
                    |form| match form.menu_item_mut(mi, ii, ci) {
                        Some(item) if item.checkable != value => {
                            item.checkable = value;
                            true
                        }
                        _ => false,
                    },
                    if value {
                        "Menu item is checkable — its handler now receives the tick state."
                    } else {
                        "Menu item is no longer checkable."
                    },
                    "Menu item unchanged.",
                );
                Task::none()
            }
            Message::MenuItemCheckedToggled(mi, ii, ci, value) => {
                self.menu_op(
                    |form| match form.menu_item_mut(mi, ii, ci) {
                        Some(item) if item.checked != value => {
                            item.checked = value;
                            true
                        }
                        _ => false,
                    },
                    if value {
                        "Menu item starts ticked."
                    } else {
                        "Menu item starts unticked."
                    },
                    "Menu item unchanged.",
                );
                Task::none()
            }
            Message::MenuItemHandlerClicked(mi, ii, ci) => {
                self.open_menu_item_stub(mi, ii, ci);
                Task::none()
            }
            Message::EditorAction(action) => {
                // Autocomplete (backlog round 1): while the
                // completion panel is open, Up/Down move the
                // selection, Enter accepts, and further typing
                // re-filters the list — instead of the editor
                // consuming those keys itself. Anything else
                // (click, cursor move, trigger char, ...) closes
                // the panel and the action runs as normal below.
                if self.completion_open {
                    match &action {
                        EditorAction::Move(EditorMotion::Up) => {
                            self.completion_move(-1);
                            return Task::none();
                        }
                        EditorAction::Move(EditorMotion::Down) => {
                            self.completion_move(1);
                            return Task::none();
                        }
                        EditorAction::Edit(EditorEdit::Enter)
                        | EditorAction::Edit(EditorEdit::Indent) => {
                            let selected = self.completion_selected;
                            return self.completion_accept(selected);
                        }
                        EditorAction::Edit(EditorEdit::Insert(c))
                            if c.is_alphanumeric() || *c == '_' =>
                        {
                            self.editor_push_undo(true);
                            self.editor.perform(action);
                            self.editor_dirty = true;
                            self.outline_dirty = true;
                            self.completion_refilter();
                            return Task::none();
                        }
                        EditorAction::Edit(EditorEdit::Backspace)
                        | EditorAction::Edit(EditorEdit::Delete) => {
                            self.editor_push_undo(true);
                            self.editor.perform(action);
                            self.editor_dirty = true;
                            self.outline_dirty = true;
                            self.completion_refilter();
                            return Task::none();
                        }
                        _ => self.completion_dismiss(),
                    }
                }
                // Completion trigger: only a freshly typed `.`
                // or `:` can fire a request — never other keys,
                // so typing prose does not spam the server.
                // (Read before `perform` moves `action`.)
                let trigger_char = matches!(
                    &action,
                    EditorAction::Edit(EditorEdit::Insert(c)) if *c == '.' || *c == ':'
                );
                // Undo snapshot before any edit; typing runs
                // coalesce, cursor moves break the run and do
                // not dirty the buffer.
                if action.is_edit() {
                    let coalesce = matches!(
                        action,
                        EditorAction::Edit(EditorEdit::Insert(_))
                            | EditorAction::Edit(EditorEdit::Backspace)
                            | EditorAction::Edit(EditorEdit::Delete)
                    );
                    self.editor_push_undo(coalesce);
                    self.editor.perform(action);
                    self.editor_dirty = true;
                } else {
                    self.editor_edit_run = false;
                    self.editor.perform(action);
                }
                self.outline_dirty = true;
                if trigger_char {
                    self.completion_maybe_trigger();
                }
                Task::none()
            }
            Message::EditorTab => self.editor_tab(),
            Message::EditorUnindent => {
                self.editor_unindent();
                Task::none()
            }
            Message::CompletionAccept(index) => self.completion_accept(index),
            Message::CompletionDismiss => {
                self.completion_dismiss();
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
                    self.show_code_pane();
                    // Move the cursor onto the location (the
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
            Message::DapStarted => {
                self.dap_status = DapStatus::Running;
                self.log("Debugger attached — the program is running. Breakpoints will stop it.");
                // Learn the thread id up front so Pause works
                // before the first breakpoint is hit.
                let _ = self.dap_request("threads", threads_params(), Some(DapPending::Threads));
                Task::none()
            }
            Message::DapFailed(e) => {
                self.dap_status = DapStatus::Failed(e.clone());
                self.log(format!("Debugger failed to start: {e}"));
                // Drop the channels; a gdb child spawned by the
                // failed start was already killed by start_dap's
                // error path, and dropping the shutdown sender
                // fires the supervisor's kill branch as a
                // backstop.
                self.dap_outbound = None;
                self.dap_events = None;
                self.dap_shutdown = None;
                self.dap_pending.clear();
                Task::none()
            }
        }
    }

    fn view(&self) -> Element<'_, Self::Message> {
        // Main window (Erin, 2026-12-13): one whole pane at a
        // time beside the rail — the designer docked in its
        // own whole pane at launch (like risky's attached
        // Display), or Explorer + code; never a split. The
        // pane's Undock button shows the designer in its own
        // window (`view_window`), and the main window is then
        // the code window. Whole-centre panels
        // (Git/Database/Icon/AI) still take the centre while
        // active, over whichever pane was retained. The New
        // Project dialog lives in `Application::dialog()` as a
        // modal overlay — never in-flow here.
        let mut row_items: Vec<Element<'_, Message>> = Vec::new();

        // --- Icon rail: Files / Source Control / Database /
        // Icon / AI / Design / Run, with the Settings gear
        // pinned at the bottom (VS Code placement, Joel's
        // ask). Real buttons only: search and extensions are
        // not built, so the rail shows no dead icons for
        // them. Icons are bundled SVGs (Pluto's pattern),
        // not system-theme lookups.
        // Rail buttons carry mockup active state (accent tint
        // + left bar) and Source Control carries the change
        // count badge, like both mockups. Search/Extensions
        // from the mockup rail are not built features, so no
        // dead icons for them.
        let palette = self.palette();
        let rail_button = |icon: &str,
                           msg: Message,
                           active: bool,
                           badge: Option<usize>|
         -> Element<'_, Message> {
            let mut items: Vec<Element<'_, Message>> =
                vec![widget::button::icon(Self::rail_icon(icon))
                    .on_press(msg)
                    .into()];
            if let Some(count) = badge.filter(|c| *c > 0) {
                items.push(
                    widget::container(
                        widget::text(count.to_string())
                            .size(10)
                            .class(cosmic::theme::Text::Color(hex_color(palette.on_accent))),
                    )
                    .padding([1, 5])
                    .class(cosmic::theme::Container::custom(move |_theme| {
                        surface_style(palette, palette.accent, 9.0, false)
                    }))
                    .into(),
                );
            }
            widget::container(
                widget::row(items)
                    .spacing(0)
                    .align_y(cosmic::iced::Alignment::Center),
            )
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(move |_theme| {
                if active {
                    tint_style(palette, palette.accent, 0.18, 10.0)
                } else {
                    cosmic::iced::widget::container::Style::default()
                }
            }))
            .into()
        };
        let git_changes = self
            .git_status
            .as_ref()
            .map(|st| st.entries.len())
            .unwrap_or(0);
        let rail = widget::column(vec![
            rail_button(
                "folder",
                Message::RailFiles,
                self.code_pane_visible()
                    && self.sidebar == Sidebar::Explorer
                    && !self.explorer_collapsed,
                None,
            ),
            rail_button(
                "git",
                Message::RailGit,
                self.sidebar == Sidebar::Git && !self.explorer_collapsed,
                Some(git_changes),
            ),
            rail_button(
                "database",
                Message::RailDatabase,
                self.sidebar == Sidebar::Database && !self.explorer_collapsed,
                None,
            ),
            rail_button(
                "icon",
                Message::RailIcon,
                self.sidebar == Sidebar::Icon && !self.explorer_collapsed,
                None,
            ),
            rail_button(
                "ai",
                Message::RailAi,
                self.sidebar == Sidebar::Ai && !self.explorer_collapsed,
                None,
            ),
            // Design rail icon: pane toggle, active while the
            // designer whole pane shows or it is popped out.
            // Docked it switches panes; popped it pops back
            // in. Undocking is the pane header's Undock area.
            rail_button(
                "design",
                Message::ToggleDesignerPane,
                self.designer_pane_visible()
                    || self.designer_placement == DesignerPlacement::PoppedOut,
                None,
            ),
            // Same Run/Stop toggle as the header button: play
            // icon idle, stop icon while anything runs.
            rail_button(
                if self.run_stop_active() {
                    "stop"
                } else {
                    "run"
                },
                Message::RunStopToggle,
                self.run_stop_active(),
                None,
            ),
            widget::Space::new().height(Length::Fill).into(),
            rail_button("settings", Message::SettingsOpen, false, None),
        ])
        .spacing(6)
        .padding([8, 6])
        .height(Length::Fill);
        row_items.push(
            widget::container(rail)
                .width(Length::Fixed(ICON_RAIL_WIDTH))
                .height(Length::Fill)
                .class(cosmic::theme::Container::custom(move |_theme| {
                    surface_style(palette, palette.status_background, 0.0, false)
                }))
                .into(),
        );

        // Git manager active: it takes the whole centre area
        // (lists / diff / right column / Git Output) — the
        // mockup is one wide window, and the diff needs the
        // room. Files on the rail brings the editor back.
        if self.sidebar == Sidebar::Git && !self.explorer_collapsed {
            row_items.push(self.git_manager_view());
            let middle = widget::row(row_items).spacing(0).height(Length::Fill);
            let mut column_items: Vec<Element<'_, Message>> = vec![middle.into()];
            if self.settings.show_status_bar {
                column_items.push(self.status_bar_view());
            }
            return widget::column(column_items)
                .spacing(0)
                .padding(0)
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }

        // DB manager active: same whole-centre treatment as
        // the Git manager — the row grid needs the width.
        if self.sidebar == Sidebar::Database && !self.explorer_collapsed {
            row_items.push(self.db_manager_view());
            let middle = widget::row(row_items).spacing(0).height(Length::Fill);
            let mut column_items: Vec<Element<'_, Message>> = vec![middle.into()];
            if self.settings.show_status_bar {
                column_items.push(self.status_bar_view());
            }
            return widget::column(column_items)
                .spacing(0)
                .padding(0)
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }

        // Icon editor active: same whole-centre treatment —
        // tools / canvas / previews+AI need the width.
        if self.sidebar == Sidebar::Icon && !self.explorer_collapsed {
            row_items.push(self.icon_editor_view());
            let middle = widget::row(row_items).spacing(0).height(Length::Fill);
            let mut column_items: Vec<Element<'_, Message>> = vec![middle.into()];
            if self.settings.show_status_bar {
                column_items.push(self.status_bar_view());
            }
            return widget::column(column_items)
                .spacing(0)
                .padding(0)
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }

        // AI assistant active: same whole-centre treatment —
        // transcript / diff / settings+MCP need the width.
        if self.sidebar == Sidebar::Ai && !self.explorer_collapsed {
            row_items.push(self.ai_panel_view());
            let middle = widget::row(row_items).spacing(0).height(Length::Fill);
            let mut column_items: Vec<Element<'_, Message>> = vec![middle.into()];
            if self.settings.show_status_bar {
                column_items.push(self.status_bar_view());
            }
            return widget::column(column_items)
                .spacing(0)
                .padding(0)
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }

        if self.designer_pane_visible() {
            // --- Designer whole pane: fills the content area
            // beside the rail — no Explorer, no code, no
            // split (Erin, 2026-12-13). Its own header row
            // directly under the main title bar ("Designer" +
            // form tabs + "+" + Undock; code tabs stay alone
            // in the title bar). Toolbox left / canvas centre
            // / Properties right at the popped window's column
            // widths. Bottom panel + status bar stay below.
            row_items.push(
                widget::container(self.designer_view(DesignerPlacement::Docked))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into(),
            );
        } else {
            // --- Code pane: Explorer tree + Outline
            // (collapsible) beside breadcrumbs (Settings
            // toggle) + editor, filling the content area.
            // This is also the main window while the designer
            // is popped out into its own window.
            if !self.explorer_collapsed {
                row_items.push(self.explorer_view());
            }
            let mut centre_items: Vec<Element<'_, Message>> = Vec::new();
            if self.settings.show_breadcrumbs {
                centre_items.push(self.breadcrumbs_view());
            }
            centre_items.push(self.code_view());
            let centre = widget::column(centre_items)
                .spacing(0)
                .padding(0)
                .width(Length::Fill)
                .height(Length::Fill);
            row_items.push(centre.into());
        }

        // Middle row and bottom panel split the height 3:1 by
        // portion, so a short window shrinks the bottom panel
        // instead of the middle row overlapping it. Fixed sides
        // + Fill centre: the parts always sum to the row width,
        // so the row can never overflow the window after
        // maximise -> un-maximise (v4 rule, kept).
        // Bottom panel hidden (Settings): the middle row
        // takes the whole height. Build/Run output still
        // collects in the Terminal — re-enable the panel in
        // Settings (gear) to see it; nothing is discarded.
        let middle = widget::row(row_items)
            .spacing(0)
            .height(if self.settings.show_bottom_panel {
                Length::FillPortion(3)
            } else {
                Length::Fill
            });

        let mut column_items: Vec<Element<'_, Message>> = vec![middle.into()];
        if self.settings.show_bottom_panel {
            column_items.push(self.bottom_view());
        }
        if self.settings.show_status_bar {
            column_items.push(self.status_bar_view());
        }
        widget::column(column_items)
            .spacing(0)
            .padding(0)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Content for non-main windows (multi-window): the popped-out
    /// designer window. The main window's view is `view()` (via the
    /// `view_main` template); this is only called for other ids.
    /// The designer view paints its own background — the template
    /// does not apply here, so without the container the window
    /// would render transparent (same trap as rv64-emu-gui's
    /// display window).
    fn view_window(&self, id: window::Id) -> Element<'_, Self::Message> {
        if Some(id) != self.designer_window {
            return widget::text("Unknown window").into();
        }
        self.designer_view(DesignerPlacement::PoppedOut)
    }
}

impl App {
    /// Bundled SVG icon for the icon rail (same pattern as Pluto:
    /// `include_bytes!` + `from_svg_bytes`, so the icon is
    /// compiled into the binary and renders wherever the IDE runs
    /// — the system icon theme is not installed on every machine,
    /// and a failed lookup silently draws a blank button). SVGs
    /// are text, so they travel through the snapshot push route
    /// as-is (unlike Pluto's binary PNG, which needed `.b64`).
    fn rail_icon(name: &str) -> widget::icon::Handle {
        let bytes: &[u8] = match name {
            "design" => include_bytes!("../assets/icons/layout.svg"),
            "run" => include_bytes!("../assets/icons/play.svg"),
            "stop" => include_bytes!("../assets/icons/stop.svg"),
            "git" => include_bytes!("../assets/icons/git-branch.svg"),
            "database" => include_bytes!("../assets/icons/database.svg"),
            "icon" => include_bytes!("../assets/icons/image.svg"),
            "ai" => include_bytes!("../assets/icons/sparkles.svg"),
            "settings" => include_bytes!("../assets/icons/settings.svg"),
            _ => include_bytes!("../assets/icons/folder.svg"),
        };
        widget::icon::from_svg_bytes(bytes).symbolic(true)
    }

    /// Settings dialog (Settings round): one modal home for
    /// appearance, editor/UI toggles and the AI options that
    /// used to live in the icon editor + AI panel. Opened by
    /// the gear at the bottom of the icon rail. Appearance /
    /// editor / UI changes apply live and save at once; AI
    /// text fields save on Save settings / Close (the key
    /// entry is separate from the stored key, shown masked).
    fn settings_dialog(&self) -> Element<'_, Message> {
        let settings = &self.settings;
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        let toggle_row = |label: &str, value: bool, message: fn(bool) -> Message| {
            widget::row(vec![
                widget::text(label.to_string()).width(Length::Fill).into(),
                widget::toggler(value).on_toggle(message).into(),
            ])
            .spacing(8)
            .into()
        };

        // --- Appearance ---
        items.push(widget::text::heading("Appearance").into());
        for theme in ThemeId::ALL {
            let selected = settings.theme == theme;
            let label = format!(
                "{} {} — {}",
                if selected { "✓" } else { " " },
                theme.label(),
                theme.description()
            );
            let button = if selected {
                widget::button::standard(label)
            } else {
                widget::button::text(label)
            };
            items.push(
                button
                    .on_press(Message::SettingsThemeSelected(theme))
                    .width(Length::Fill)
                    .into(),
            );
        }
        items.push(
            widget::text(format!(
                "Editor font size: {} pt (code editor, SQL editor, Terminal rows)",
                settings.editor_font_size
            ))
            .into(),
        );
        items.push(
            widget::slider(
                settings::EDITOR_FONT_SIZE_MIN..=settings::EDITOR_FONT_SIZE_MAX,
                settings.editor_font_size,
                Message::SettingsFontSizeChanged,
            )
            .width(Length::Fill)
            .into(),
        );
        items.push(widget::text("Tab width (spaces per Tab press)").into());
        let mut tab_row: Vec<Element<'_, Message>> = Vec::new();
        for width in settings::TAB_WIDTHS {
            let selected = settings.tab_width == width;
            let label = if selected {
                format!("✓ {width}")
            } else {
                width.to_string()
            };
            let button = if selected {
                widget::button::standard(label)
            } else {
                widget::button::text(label)
            };
            tab_row.push(
                button
                    .on_press(Message::SettingsTabWidthSelected(width))
                    .into(),
            );
        }
        items.push(widget::row(tab_row).spacing(8).into());
        items.push(
            widget::text(
                "Tab inserts spaces to the next tab stop (Shift+Tab unindents); \
                 the status bar reports it as Spaces: N. Existing literal tab \
                 characters keep the editor's built-in rendering width — the \
                 pinned editor does not expose that setting.",
            )
            .into(),
        );
        items.push(toggle_row(
            "Wrap long editor lines",
            settings.editor_word_wrap,
            Message::SettingsWordWrapToggled,
        ));

        // --- Editor / UI ---
        items.push(widget::divider::horizontal::default().into());
        items.push(widget::text::heading("Editor / UI").into());
        items.push(toggle_row(
            "Status bars (main window + designer)",
            settings.show_status_bar,
            Message::SettingsShowStatusBarToggled,
        ));
        items.push(toggle_row(
            "Bottom panel (Terminal | Tasks | …)",
            settings.show_bottom_panel,
            Message::SettingsShowBottomPanelToggled,
        ));
        items.push(
            widget::text(
                "Hidden, the panel still collects Build/Run output — turn it \
                 back on here to see it; nothing is discarded.",
            )
            .into(),
        );
        items.push(toggle_row(
            "Outline under the Explorer tree",
            settings.show_outline,
            Message::SettingsShowOutlineToggled,
        ));
        items.push(toggle_row(
            "Breadcrumbs above the editor",
            settings.show_breadcrumbs,
            Message::SettingsShowBreadcrumbsToggled,
        ));
        items.push(toggle_row(
            "Designer grid snap (20-unit dotted grid)",
            settings.designer_grid_snap,
            Message::SettingsGridSnapToggled,
        ));
        items.push(toggle_row(
            "Designer Toolbox column",
            settings.show_toolbox,
            Message::SettingsShowToolboxToggled,
        ));
        items.push(toggle_row(
            "Designer Properties column",
            settings.show_properties,
            Message::SettingsShowPropertiesToggled,
        ));

        // --- AI ---
        items.push(widget::divider::horizontal::default().into());
        items.push(widget::text::heading("AI").into());
        items.push(
            widget::text(
                "One home for the AI options: icon generation and the coding \
                 assistant share this provider and key. The key is stored \
                 only in the settings file below, never in a project, and \
                 is only ever shown masked.",
            )
            .into(),
        );
        if let Some(error) = &self.settings_error {
            items.push(
                widget::text(error.clone())
                    .class(cosmic::theme::Text::Color(hex_color(
                        self.palette().highlight,
                    )))
                    .into(),
            );
        }
        items.push(widget::text("Provider base URL").into());
        items.push(
            widget::text_input("https://api.openai.com/v1", settings.base_url.as_str())
                .on_input(Message::SettingsBaseUrlChanged)
                .width(Length::Fill)
                .into(),
        );
        items.push(widget::text("Image model (icon generation)").into());
        items.push(
            widget::text_input("gpt-image-1", settings.model.as_str())
                .on_input(Message::SettingsImageModelChanged)
                .width(Length::Fill)
                .into(),
        );
        items.push(widget::text("Chat base URL (empty = provider URL)").into());
        items.push(
            widget::text_input("https://api.openai.com/v1", settings.chat_base_url.as_str())
                .on_input(Message::SettingsChatBaseUrlChanged)
                .width(Length::Fill)
                .into(),
        );
        items.push(widget::text("Chat model (coding assistant)").into());
        items.push(
            widget::text_input("gpt-4o-mini", settings.chat_model.as_str())
                .on_input(Message::SettingsChatModelChanged)
                .width(Length::Fill)
                .into(),
        );
        items.push(
            widget::text(format!(
                "API key (stored: {}) — type a new one to replace it",
                settings.masked_key()
            ))
            .into(),
        );
        items.push(
            widget::text_input::secure_input(
                "sk-…",
                self.settings_key_input.as_str(),
                Some(Message::SettingsKeyVisibility),
                !self.settings_key_visible,
            )
            .on_input(Message::SettingsKeyChanged)
            .width(Length::Fill)
            .into(),
        );
        items.push(
            widget::button::standard("Save settings")
                .on_press(Message::SettingsSave)
                .width(Length::Fill)
                .into(),
        );

        // MCP server list management (moved from the AI
        // panel; the panel keeps Connect/Disconnect + tools).
        items.push(widget::text::heading("MCP servers (connectors)").into());
        items.push(
            widget::text(
                "Servers the AI panel can connect; their tools are offered \
                 to the model and every call shows in the transcript. \
                 RustyIDE itself is also an MCP server: `rustide --mcp \
                 [project]`.",
            )
            .into(),
        );
        if settings.mcp_servers.is_empty() {
            items.push(widget::text("No MCP servers configured yet.").into());
        }
        for server in &settings.mcp_servers {
            let name = server.name.clone();
            items.push(
                widget::row(vec![
                    widget::text(format!(
                        "{} — {} {}",
                        server.name,
                        server.command,
                        server.args.join(" ")
                    ))
                    .width(Length::Fill)
                    .into(),
                    widget::button::text("Remove")
                        .on_press(Message::SettingsMcpRemove(name))
                        .into(),
                ])
                .spacing(8)
                .into(),
            );
        }
        items.push(widget::text("Add MCP server — name").into());
        items.push(
            widget::text_input("filesystem", self.settings_mcp_name.as_str())
                .on_input(Message::SettingsMcpNameChanged)
                .width(Length::Fill)
                .into(),
        );
        items.push(widget::text("Command").into());
        items.push(
            widget::text_input("npx", self.settings_mcp_command.as_str())
                .on_input(Message::SettingsMcpCommandChanged)
                .width(Length::Fill)
                .into(),
        );
        items.push(widget::text("Arguments").into());
        items.push(
            widget::text_input(
                "-y @modelcontextprotocol/server-filesystem /home/joel",
                self.settings_mcp_args.as_str(),
            )
            .on_input(Message::SettingsMcpArgsChanged)
            .width(Length::Fill)
            .into(),
        );
        items.push(
            widget::button::standard("Add MCP server")
                .on_press(Message::SettingsMcpAdd)
                .width(Length::Fill)
                .into(),
        );

        if let Some(notice) = &self.settings_notice {
            items.push(widget::text(notice.clone()).into());
        }
        items.push(
            widget::text(format!(
                "Settings file: {} — appearance/editor/UI changes save at \
                 once; a typed replacement key applies on Save settings \
                 or Close.",
                self.settings_path.display()
            ))
            .into(),
        );

        widget::dialog::dialog()
            .title("Settings")
            .control(
                widget::scrollable(
                    widget::column(items)
                        .spacing(6)
                        .padding(4)
                        .width(Length::Fill),
                )
                .height(Length::Fixed(560.0))
                .width(Length::Fill),
            )
            .primary_action(widget::button::standard("Close").on_press(Message::SettingsClose))
            .secondary_action(
                widget::button::text("Close without saving")
                    .on_press(Message::SettingsCloseWithoutSaving),
            )
            .max_width(620.0)
            .into()
    }

    /// Explorer column (UI restyle round): the project name,
    /// files grouped by directory (Cargo.toml + top-level files
    /// under the project name, then `src/`, `forms/`), the
    /// active file marked, the Open-path fallback row, and the
    /// Outline of the open file below. Fixed 230px, scrolling.
    fn explorer_view(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let mut items: Vec<Element<'_, Message>> = vec![
            widget::container(self.caps_head("Explorer"))
                .padding([12, 12, 2, 12])
                .width(Length::Fill)
                .into(),
            widget::container(
                widget::text(
                    self.project
                        .as_ref()
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| "No project".to_string()),
                )
                .size(14),
            )
            .padding([0, 12, 8, 12])
            .width(Length::Fill)
            .into(),
        ];
        if self.project.is_none() {
            items.push(
                widget::container(widget::text("Open a folder or create a project."))
                    .padding([0, 12, 8, 12])
                    .into(),
            );
        }
        // Group the flat `tree_files()` list by parent directory,
        // keeping first-seen order (Cargo.toml first, then src/,
        // forms/, then the rest at the top level).
        let mut groups: Vec<(String, Vec<&PathBuf>)> = Vec::new();
        for path in &self.tree {
            let rel = self
                .relative_display(path)
                .unwrap_or_else(|| path.display().to_string());
            let dir = rel
                .rsplit_once('/')
                .map(|(d, _)| d.to_string())
                .unwrap_or_default();
            match groups.iter_mut().find(|(g, _)| *g == dir) {
                Some((_, files)) => files.push(path),
                None => groups.push((dir, vec![path])),
            }
        }
        for (dir, files) in groups {
            if !dir.is_empty() {
                items.push(
                    widget::container(
                        widget::text(format!("▾ {dir}"))
                            .size(13)
                            .class(cosmic::theme::Text::Color(hex_color(palette.muted_text))),
                    )
                    .padding([6, 12, 2, 12])
                    .width(Length::Fill)
                    .into(),
                );
            }
            for path in files {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let active = Some(path) == self.editor_path.as_ref()
                    || Some(path) == self.form_path.as_ref();
                let dirty = if Some(path) == self.editor_path.as_ref() {
                    self.editor_dirty
                } else {
                    self.file_texts.get(path).map(|(_, d)| *d).unwrap_or(false)
                };
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let path = (*path).clone();
                let mut row_items: Vec<Element<'_, Message>> = Vec::new();
                if !ext.is_empty() {
                    row_items.push(
                        widget::text(ext)
                            .size(11)
                            .class(cosmic::theme::Text::Color(hex_color(palette.accent_text)))
                            .into(),
                    );
                }
                row_items.push(widget::text(truncate_middle(&name, 26)).size(13).into());
                if dirty {
                    row_items.push(
                        widget::text("●")
                            .size(9)
                            .class(cosmic::theme::Text::Color(hex_color(palette.highlight)))
                            .into(),
                    );
                }
                items.push(
                    widget::container(
                        widget::button::custom(
                            widget::row(row_items)
                                .spacing(8)
                                .align_y(cosmic::iced::Alignment::Center),
                        )
                        .class(cosmic::theme::Button::Text)
                        .padding([5, 10])
                        .on_press(Message::TreeFileClicked(path))
                        .width(Length::Fill),
                    )
                    .padding([0, 6])
                    .width(Length::Fill)
                    .class(cosmic::theme::Container::custom(move |_theme| {
                        if active {
                            tint_style(palette, palette.accent, 0.16, 8.0)
                        } else {
                            cosmic::iced::widget::container::Style::default()
                        }
                    }))
                    .into(),
                );
            }
        }
        // Outline of the open file (core `outline_items`):
        // click a row to jump the editor cursor to that line.
        // Only shown when the file parses; a file that does not
        // parse yet (mid-typing) gets one honest line, not a
        // stale list.
        if self.settings.show_outline {
            items.push(self.divider());
            items.push(
                widget::container(self.caps_head("Outline"))
                    .padding([10, 12, 4, 12])
                    .width(Length::Fill)
                    .into(),
            );
            if self.outline.is_empty() {
                let is_rs = self
                    .editor_path
                    .as_ref()
                    .is_some_and(|p| p.extension().is_some_and(|e| e == "rs"));
                if is_rs && !self.editor.text().is_empty() {
                    items.push(
                        widget::container(
                            widget::text("(no outline — file does not parse yet)")
                                .size(12)
                                .class(cosmic::theme::Text::Color(hex_color(palette.muted_text))),
                        )
                        .padding([0, 12, 8, 12])
                        .into(),
                    );
                }
            } else {
                for item in &self.outline {
                    let line = item.line;
                    items.push(
                        widget::container(
                            widget::button::text(format!("{} {}", item.kind.label(), item.name))
                                .padding([3, 10])
                                .on_press(Message::OutlineItemClicked(line))
                                .width(Length::Fill),
                        )
                        .padding([0, 6])
                        .width(Length::Fill)
                        .into(),
                    );
                }
            }
        }
        items.push(
            widget::container(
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
                .spacing(6),
            )
            .padding([10, 12])
            .width(Length::Fill)
            .into(),
        );
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(2)
                    .padding([0, 0, 12, 0])
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(SIDE_LEFT_WIDTH))
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.surface, 0.0, false)
        }))
        .into()
    }

    // --- Mockup resemblance helpers (Git Manager + interface
    // mockups, Joel 2026-12-13). The mockups separate regions
    // with panel surfaces, 1px borders, caps section heads,
    // pills/chips and underline tabs; these build those from
    // the active theme palette so every theme follows.

    /// Caps section head, mockup style: 11px, dim. (Letter
    /// spacing is not exposed by pinned libcosmic text.)
    fn caps_head(&self, label: &str) -> Element<'_, Message> {
        widget::text(label.to_uppercase())
            .size(11)
            .class(cosmic::theme::Text::Color(hex_color(
                self.palette().muted_text,
            )))
            .into()
    }

    /// 1px divider in the palette border colour.
    fn divider(&self) -> Element<'_, Message> {
        let palette = self.palette();
        widget::container(widget::Space::new().height(Length::Fixed(1.0)))
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(move |_theme| {
                surface_style(palette, palette.border, 0.0, false)
            }))
            .into()
    }

    /// Rounded pill (branch / ahead / behind / diff chips).
    fn pill(
        &self,
        label: String,
        fg: &'static str,
        bg: &'static str,
        alpha: f32,
    ) -> Element<'_, Message> {
        let palette = self.palette();
        widget::container(
            widget::text(label)
                .size(12)
                .class(cosmic::theme::Text::Color(hex_color(fg))),
        )
        .padding([4, 9])
        .class(cosmic::theme::Container::custom(move |_theme| {
            tint_style(palette, bg, alpha, 20.0)
        }))
        .into()
    }

    /// Underline tab, mockup style: label + 2px accent bar
    /// under the active tab, transparent bar otherwise so the
    /// row height never jumps.
    fn underline_tab(&self, label: String, active: bool, msg: Message) -> Element<'_, Message> {
        let palette = self.palette();
        let bar = widget::container(widget::Space::new().height(Length::Fixed(2.0)))
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(move |_theme| {
                if active {
                    surface_style(palette, palette.accent, 0.0, false)
                } else {
                    cosmic::iced::widget::container::Style::default()
                }
            }));
        // NOT `button::text`: that builder gives the button a
        // fixed height and a wrapping label, so a squeezed
        // row wrapped e.g. `Problems (0)` and clipped the
        // count on line two. Same Text class / colours, but
        // a no-wrap label at natural width, tighter padding
        // ([6, 6] vs the builder's [0, space_s=16]; the 6px
        // vertical keeps the old space_l=32 button height)
        // so seven tabs fit narrower windows before scrolling.
        widget::column(vec![
            widget::button::custom(nowrap_text(label))
                .class(cosmic::theme::Button::Text)
                .padding([6, 6])
                .on_press(msg)
                .into(),
            bar.into(),
        ])
        .spacing(2)
        .into()
    }

    /// Pill tab (Erin, 2026-12-13): the one tab style for
    /// BOTH title bars — designer form tabs and main-window
    /// code tabs, mockup `.dtabs`/`.tabs`. Selected: raised
    /// `hover` fill (#434343 Pluto — the flat #2E2E2E
    /// background/surface/surface_alt would make a
    /// background-filled selected tab invisible inside the
    /// pill container) + a 2px accent bar across the top
    /// (the mockup's inset top shadow; iced has no inset
    /// shadow, so the bar is a strip — same read).
    /// Unselected: transparent, muted text, `hover` fill
    /// and full text colour on hover.
    /// `trailing` is an optional sibling button inside the
    /// pill (the code tab's ×), never nested in the tab
    /// button itself.
    fn pill_tab<'a>(
        &'a self,
        items: Vec<Element<'a, Message>>,
        active: bool,
        msg: Message,
        trailing: Option<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let palette = self.palette();
        let style = move |background: Option<&'static str>, text: &'static str| {
            cosmic::widget::button::Style {
                background: background.map(|hex| cosmic::iced::Background::Color(hex_color(hex))),
                text_color: Some(hex_color(text)),
                border_radius: 6.0.into(),
                ..Default::default()
            }
        };
        let (idle_text, hover_bg) = if active {
            (palette.text, Some(palette.hover))
        } else {
            (palette.muted_text, Some(palette.hover))
        };
        let main = widget::button::custom(
            widget::row(items)
                .spacing(6)
                .align_y(cosmic::iced::Alignment::Center),
        )
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_focused, _theme| style(None, idle_text)),
            hovered: Box::new(move |_focused, _theme| style(hover_bg, palette.text)),
            pressed: Box::new(move |_focused, _theme| style(hover_bg, palette.text)),
            disabled: Box::new(move |_theme| style(None, idle_text)),
        })
        .padding([4, 10])
        .on_press(msg);
        let mut row_items: Vec<Element<'_, Message>> = vec![main.into()];
        if let Some(trailing) = trailing {
            row_items.push(trailing);
        }
        // Accent top bar: accent when selected, transparent
        // otherwise, so the row height never jumps.
        let bar = widget::container(widget::Space::new().height(Length::Fixed(2.0)))
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(move |_theme| {
                cosmic::iced::widget::container::Style {
                    background: if active {
                        Some(cosmic::iced::Background::Color(hex_color(palette.accent)))
                    } else {
                        None
                    },
                    border: cosmic::iced::Border {
                        radius: cosmic::iced::border::Radius {
                            top_left: 6.0,
                            top_right: 6.0,
                            bottom_right: 0.0,
                            bottom_left: 0.0,
                        },
                        ..Default::default()
                    },
                    ..Default::default()
                }
            }));
        widget::container(
            widget::column(vec![
                bar.into(),
                widget::row(row_items)
                    .spacing(0)
                    .align_y(cosmic::iced::Alignment::Center)
                    .into(),
            ])
            .spacing(0),
        )
        .class(cosmic::theme::Container::custom(move |_theme| {
            if active {
                surface_style(palette, palette.hover, 6.0, false)
            } else {
                cosmic::iced::widget::container::Style::default()
            }
        }))
        .into()
    }

    /// The pill container both tab bars sit in (mockup
    /// `.tabs-wrap`/`.dtabs-wrap`): `surface_alt` fill, 1px
    /// border, radius 9, padding 3, tabs then the "+" add
    /// button last — the "+" is always after the last tab.
    fn pill_tab_bar<'a>(
        &'a self,
        mut tabs: Vec<Element<'a, Message>>,
        add: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let palette = self.palette();
        tabs.push(add);
        widget::container(
            widget::row(tabs)
                .spacing(2)
                .align_y(cosmic::iced::Alignment::Center),
        )
        .padding(3)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.surface_alt, 9.0, true)
        }))
        .into()
    }

    /// A "+" add button with its dropdown menu (mockup
    /// `.tab-add` + `.add-menu`), shared by both title bars:
    /// "+" toggles, picking an item runs its message (the
    /// handler closes the menu), outside-click closes via the
    /// popover's `on_close`, Escape closes in `handle_key`.
    /// Menu items are (glyph, label, message).
    fn add_menu(
        &self,
        id: &'static str,
        open: bool,
        toggle: Message,
        close: Message,
        items: Vec<(&'static str, &'static str, Message)>,
    ) -> Element<'_, Message> {
        let palette = self.palette();
        let style = move |background: Option<&'static str>, text: &'static str| {
            cosmic::widget::button::Style {
                background: background.map(|hex| cosmic::iced::Background::Color(hex_color(hex))),
                text_color: Some(hex_color(text)),
                border_radius: 6.0.into(),
                ..Default::default()
            }
        };
        let (idle_bg, idle_text) = if open {
            (Some(palette.hover), palette.accent_text)
        } else {
            (None, palette.muted_text)
        };
        let button = widget::button::custom(widget::text("+").size(16))
            .class(cosmic::theme::Button::Custom {
                active: Box::new(move |_focused, _theme| style(idle_bg, idle_text)),
                hovered: Box::new(move |_focused, _theme| {
                    style(Some(palette.hover), palette.accent_text)
                }),
                pressed: Box::new(move |_focused, _theme| {
                    style(Some(palette.hover), palette.accent_text)
                }),
                disabled: Box::new(move |_theme| style(idle_bg, idle_text)),
            })
            .padding([3, 9])
            .on_press(toggle);
        let mut popover = widget::popover(button)
            .id(WidgetId::new(id))
            .position(widget::popover::Position::Bottom)
            .on_close(close);
        if open {
            let rows: Vec<Element<'_, Message>> = items
                .into_iter()
                .map(|(glyph, label, message)| {
                    widget::button::custom(
                        widget::row(vec![
                            widget::text(glyph)
                                .size(13)
                                .class(cosmic::theme::Text::Color(hex_color(palette.accent_text)))
                                .into(),
                            widget::text(label).size(13).into(),
                        ])
                        .spacing(9)
                        .align_y(cosmic::iced::Alignment::Center),
                    )
                    .class(cosmic::theme::Button::Custom {
                        active: Box::new(move |_focused, _theme| style(None, palette.text)),
                        hovered: Box::new(move |_focused, _theme| {
                            style(Some(palette.hover), palette.text)
                        }),
                        pressed: Box::new(move |_focused, _theme| {
                            style(Some(palette.hover), palette.text)
                        }),
                        disabled: Box::new(move |_theme| style(None, palette.text)),
                    })
                    .padding([8, 10])
                    .width(Length::Fill)
                    .on_press(message)
                    .into()
                })
                .collect();
            popover = popover.popup(
                widget::container(widget::column(rows).spacing(0).width(Length::Fill))
                    .padding(4)
                    .width(Length::Fixed(196.0))
                    .class(cosmic::theme::Container::custom(move |_theme| {
                        surface_style(palette, palette.background, 9.0, true)
                    })),
            );
        }
        popover.into()
    }

    /// Status chip for a Git file row: 18px rounded square,
    /// tinted by status letter, letter centred.
    fn git_chip(&self, letter: char) -> Element<'_, Message> {
        let palette = self.palette();
        let colour = match letter {
            'A' => palette.diff_add,
            'D' => palette.diff_remove,
            'U' | '?' => palette.highlight,
            'R' | 'C' => palette.secondary_text,
            _ => palette.accent_text,
        };
        widget::container(
            widget::text(letter.to_string())
                .size(10)
                .class(cosmic::theme::Text::Color(hex_color(colour))),
        )
        .width(Length::Fixed(18.0))
        .height(Length::Fixed(18.0))
        .align_x(cosmic::iced::alignment::Horizontal::Center)
        .align_y(cosmic::iced::alignment::Vertical::Center)
        .class(cosmic::theme::Container::custom(move |_theme| {
            tint_style(palette, colour, 0.18, 5.0)
        }))
        .into()
    }

    fn git_stat<'a>(stats: &'a [FileStat], path: &str) -> Option<&'a FileStat> {
        stats.iter().find(|s| s.path == path)
    }

    /// One Git manager file row, mockup style: status chip,
    /// filename over dim directory, +/− stats, stage/unstage
    /// icon button. Open/Discard live in the diff head now —
    /// the row stays one line like the mockup.
    fn git_row(
        &self,
        letter: char,
        path: &str,
        staged: bool,
        stat: Option<&FileStat>,
        action_label: &str,
        action: Message,
    ) -> Element<'_, Message> {
        let palette = self.palette();
        let selected = self.git_mgr.selected.as_ref() == Some(&(path.to_string(), staged));
        let (dir, name) = match path.rsplit_once('/') {
            Some((d, n)) => (format!("{d}/"), n.to_string()),
            None => ("root".to_string(), path.to_string()),
        };
        let mut row_items: Vec<Element<'_, Message>> = vec![
            self.git_chip(letter),
            widget::button::custom(widget::column(vec![
                widget::text(truncate_middle(&name, 24)).size(13).into(),
                widget::text(truncate_middle(&dir, 28))
                    .size(11)
                    .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                    .into(),
            ]))
            .class(cosmic::theme::Button::Text)
            .padding([2, 4])
            .on_press(Message::GitShowDiff(path.to_string(), staged))
            .width(Length::Fill)
            .into(),
        ];
        if let Some(stat) = stat {
            if let Some(add) = stat.additions {
                row_items.push(
                    widget::text(format!("+{add}"))
                        .size(11)
                        .class(cosmic::theme::Text::Color(hex_color(palette.diff_add)))
                        .into(),
                );
            }
            if let Some(del) = stat.deletions {
                if del > 0 {
                    row_items.push(
                        widget::text(format!("−{del}"))
                            .size(11)
                            .class(cosmic::theme::Text::Color(hex_color(palette.diff_remove)))
                            .into(),
                    );
                }
            }
        }
        row_items.push(
            widget::button::standard(action_label.to_string())
                .padding([2, 8])
                .on_press_maybe((!self.git_busy).then_some(action))
                .into(),
        );
        widget::container(
            widget::row(row_items)
                .spacing(6)
                .align_y(cosmic::iced::Alignment::Center),
        )
        .padding([4, 6])
        .width(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            if selected {
                tint_style(palette, palette.accent, 0.16, 8.0)
            } else {
                cosmic::iced::widget::container::Style::default()
            }
        }))
        .into()
    }

    /// Mockup section head: divider + caps title with count
    /// + optional Stage/Unstage-all link on the right.
    fn git_section_head(
        &self,
        title: &str,
        count: usize,
        all: Option<(&str, Message)>,
    ) -> Vec<Element<'_, Message>> {
        let mut head: Vec<Element<'_, Message>> = vec![
            self.caps_head(&format!("{title}  {count}")),
            widget::text("").width(Length::Fill).into(),
        ];
        if let Some((label, msg)) = all {
            head.push(
                widget::button::text(label.to_string())
                    .padding([2, 6])
                    .on_press_maybe((!self.git_busy).then_some(msg))
                    .into(),
            );
        }
        vec![
            self.divider(),
            widget::container(widget::row(head).align_y(cosmic::iced::Alignment::Center))
                .padding([8, 12, 4, 12])
                .width(Length::Fill)
                .into(),
        ]
    }

    /// Left column of the Git manager (mockup: 308px panel):
    /// SOURCE CONTROL head, commit-box card, then STAGED /
    /// CHANGES / UNTRACKED sections with caps heads, counts
    /// and Stage/Unstage-all, merge section when conflicted.
    fn git_panel_view(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let mut items: Vec<Element<'_, Message>> = vec![widget::container(
            widget::row(vec![
                self.caps_head("Source Control"),
                widget::text("").width(Length::Fill).into(),
                widget::button::text("Refresh")
                    .padding([2, 6])
                    .on_press_maybe((!self.git_busy).then_some(Message::GitRefresh))
                    .into(),
            ])
            .align_y(cosmic::iced::Alignment::Center),
        )
        .padding([10, 12])
        .width(Length::Fill)
        .into()];

        if self.project.is_none() {
            items.push(
                widget::container(widget::text(
                    "Open a project first — or clone one from the Clone tab.",
                ))
                .padding([0, 12])
                .into(),
            );
        } else if let Some(status) = &self.git_status {
            // Commit box card.
            let staged_count = status.staged().len();
            let mut author_line = format!(
                "{} {} staged",
                staged_count,
                plural(staged_count, "file", "files")
            );
            if let Some(author) = &self.git_mgr.author {
                author_line.push_str(&format!(" · author {author}"));
            }
            let card = widget::container(
                widget::column(vec![
                    widget::text_input(
                        "Message — e.g. Wire Git panel diff view",
                        self.git_message.as_str(),
                    )
                    .on_input(Message::GitCommitMessageChanged)
                    .on_submit(|_| Message::GitCommit)
                    .width(Length::Fill)
                    .into(),
                    widget::row(vec![
                        widget::button::suggested("✓ Commit")
                            .on_press_maybe((!self.git_busy).then_some(Message::GitCommit))
                            .width(Length::FillPortion(1))
                            .into(),
                        widget::button::standard("Commit & Push")
                            .on_press_maybe((!self.git_busy).then_some(Message::GitCommitAndPush))
                            .width(Length::FillPortion(1))
                            .into(),
                    ])
                    .spacing(8)
                    .into(),
                    widget::row(vec![
                        widget::checkbox(self.git_mgr.amend)
                            .on_toggle(Message::GitAmendToggled)
                            .into(),
                        widget::text("Amend last commit").size(13).into(),
                    ])
                    .spacing(6)
                    .align_y(cosmic::iced::Alignment::Center)
                    .into(),
                    widget::text(author_line)
                        .size(12)
                        .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                        .into(),
                ])
                .spacing(8),
            )
            .padding(10)
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(move |_theme| {
                surface_style(palette, palette.background, 11.0, true)
            }));
            items.push(
                widget::container(card)
                    .padding([0, 12, 12, 12])
                    .width(Length::Fill)
                    .into(),
            );
            if self.git_busy {
                items.push(
                    widget::container(widget::text("Working…"))
                        .padding([0, 12, 8, 12])
                        .into(),
                );
            }
            if let Some(notice) = &self.git_notice {
                items.push(
                    widget::container(
                        widget::text(notice.clone())
                            .class(cosmic::theme::Text::Color(hex_color(palette.highlight))),
                    )
                    .padding([0, 12, 8, 12])
                    .into(),
                );
            }
            if let Some(error) = &self.git_error {
                items.push(
                    widget::container(widget::text(error.clone()))
                        .padding([0, 12, 8, 12])
                        .into(),
                );
            }

            let staged = status.staged();
            let unstaged = status.unstaged();
            let untracked = status.untracked();
            let conflicts = status.conflicts();
            if status.is_clean() {
                items.push(
                    widget::container(widget::text("No changes — working tree clean."))
                        .padding([4, 12])
                        .into(),
                );
            }
            if !staged.is_empty() {
                items.extend(self.git_section_head(
                    "Staged Changes",
                    staged.len(),
                    Some(("Unstage all", Message::GitUnstageAll)),
                ));
                for entry in staged {
                    items.push(
                        widget::container(self.git_row(
                            entry.index,
                            &entry.path,
                            true,
                            Self::git_stat(&self.git_mgr.staged_stats, &entry.path),
                            "−",
                            Message::GitUnstage(entry.path.clone()),
                        ))
                        .padding([0, 6])
                        .width(Length::Fill)
                        .into(),
                    );
                }
            }
            if !unstaged.is_empty() {
                items.extend(self.git_section_head(
                    "Changes",
                    unstaged.len(),
                    Some(("Stage all", Message::GitStageAll)),
                ));
                for entry in unstaged {
                    items.push(
                        widget::container(self.git_row(
                            entry.worktree,
                            &entry.path,
                            false,
                            Self::git_stat(&self.git_mgr.unstaged_stats, &entry.path),
                            "+",
                            Message::GitStage(entry.path.clone()),
                        ))
                        .padding([0, 6])
                        .width(Length::Fill)
                        .into(),
                    );
                }
            }
            if !untracked.is_empty() {
                items.extend(self.git_section_head("Untracked", untracked.len(), None));
                for entry in untracked {
                    items.push(
                        widget::container(self.git_row(
                            '?',
                            &entry.path,
                            false,
                            Self::git_stat(&self.git_mgr.untracked_stats, &entry.path),
                            "+",
                            Message::GitStage(entry.path.clone()),
                        ))
                        .padding([0, 6])
                        .width(Length::Fill)
                        .into(),
                    );
                }
            }
            if !conflicts.is_empty() {
                items.extend(self.git_section_head("Merge in Progress", conflicts.len(), None));
                items.push(
                    widget::container(
                        widget::text(format!(
                            "{} {} — resolve, then stage the file. Open shows it in the editor.",
                            conflicts.len(),
                            plural(conflicts.len(), "conflict", "conflicts")
                        ))
                        .size(12)
                        .class(cosmic::theme::Text::Color(hex_color(palette.highlight))),
                    )
                    .padding([2, 12])
                    .into(),
                );
                for entry in conflicts {
                    items.push(
                        widget::container(
                            widget::row(vec![
                                self.git_chip('U'),
                                widget::text(truncate_middle(&entry.path, 30))
                                    .size(13)
                                    .width(Length::Fill)
                                    .into(),
                                widget::button::standard("Open")
                                    .padding([2, 8])
                                    .on_press(Message::GitOpenFile(entry.path.clone()))
                                    .into(),
                            ])
                            .spacing(6)
                            .align_y(cosmic::iced::Alignment::Center),
                        )
                        .padding([4, 12])
                        .width(Length::Fill)
                        .into(),
                    );
                }
            }
        } else if let Some(error) = &self.git_error {
            items.push(
                widget::container(widget::text(error.clone()))
                    .padding([0, 12])
                    .into(),
            );
        } else {
            items.push(
                widget::container(widget::text("Reading git status…"))
                    .padding([0, 12])
                    .into(),
            );
        }

        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(2)
                    .padding([0, 0, 12, 0])
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(308.0))
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.surface, 0.0, false)
        }))
        .into()
    }

    /// The dedicated Git view (full Git manager round, Joel's
    /// approved mockup): action bar + repo strip on top, tab
    /// body in the middle (Changes = lists left, diff centre,
    /// branches/history/stashes/remotes right), Git Output
    /// underneath. It replaces the centre+bottom area of the
    /// code window while the rail's Source Control is active;
    /// Files brings the editor back in one click. The mockup
    /// is one wide window — cramming it into the old 230px
    /// sidebar would have buried the diff.
    /// DB manager (backlog round 8): schema browser left, row
    /// grid + edit strip + SQL box centre. SQLite only; the
    /// grid is paged with an honest "showing X–Y of Z" line,
    /// NULLs are Pluto purple, BLOBs are size placeholders.
    /// Icon editor (backlog round 9): tools + colour left,
    /// pixel canvas centre, previews + open/save/export + AI
    /// generation right. Raster only — SVG editing is not this
    /// round, and the view says so. AI generation is an API
    /// call with Joel's own key (a local image model cannot
    /// run on his Haswell box); with no key the Generate area
    /// says exactly what is missing.
    fn icon_editor_view(&self) -> Element<'_, Message> {
        let ed = &self.icon_ed;
        let size = ed.image.size();

        // --- Left: tools, colour, master size, zoom, undo ---
        let mut left: Vec<Element<'_, Message>> = vec![widget::text::heading("Icon editor").into()];
        for tool in [
            IconTool::Pencil,
            IconTool::Eraser,
            IconTool::Fill,
            IconTool::Line,
            IconTool::Rect,
            IconTool::Ellipse,
            IconTool::Eyedropper,
        ] {
            let label = if ed.tool == tool {
                format!("✓ {}", tool.label())
            } else {
                tool.label().to_string()
            };
            let button = if ed.tool == tool {
                widget::button::standard(label)
            } else {
                widget::button::text(label)
            };
            left.push(
                button
                    .on_press(Message::IconToolSelected(tool))
                    .width(Length::Fill)
                    .into(),
            );
        }
        left.push(
            widget::row(vec![
                widget::text("Filled shapes").into(),
                widget::toggler(ed.filled)
                    .on_toggle(Message::IconFilledToggled)
                    .into(),
            ])
            .spacing(6)
            .into(),
        );
        left.push(widget::text::heading("Colour").into());
        // Pluto palette first, then the basics. The swatch is a
        // coloured ■; the current colour is marked.
        let palette: [(&str, Rgba); 12] = [
            ("Pluto blue", [0x3E, 0x88, 0xFF, 255]),
            ("Glow trail", [0xA1, 0xC0, 0xEB, 255]),
            ("Purple", [0xCF, 0x7D, 0xFF, 255]),
            ("Base grey", [0x2E, 0x2E, 0x2E, 255]),
            ("White", [255, 255, 255, 255]),
            ("Black", [0, 0, 0, 255]),
            ("Red", [255, 59, 48, 255]),
            ("Orange", [255, 149, 0, 255]),
            ("Yellow", [255, 204, 0, 255]),
            ("Green", [52, 199, 89, 255]),
            ("Teal", [0, 199, 190, 255]),
            ("Pink", [255, 45, 85, 255]),
        ];
        for (name, colour) in palette {
            let mark = if ed.colour == colour { "✓ " } else { "" };
            left.push(
                widget::button::text(format!("{mark}■ {name}"))
                    .class(cosmic::theme::Button::Text)
                    .on_press(Message::IconColourSelected(colour))
                    .width(Length::Fill)
                    .into(),
            );
        }
        left.push(
            widget::row(vec![
                widget::text_input("#RRGGBB", ed.hex_input.as_str())
                    .on_input(Message::IconHexChanged)
                    .on_submit(|_| Message::IconHexApply)
                    .width(Length::Fill)
                    .into(),
                widget::button::text("Use")
                    .on_press(Message::IconHexApply)
                    .into(),
            ])
            .spacing(6)
            .into(),
        );
        left.push(widget::text::heading("Master size").into());
        let mut size_row: Vec<Element<'_, Message>> = Vec::new();
        for s in ICON_SIZES {
            let label = if s == size {
                format!("✓{s}")
            } else {
                s.to_string()
            };
            size_row.push(
                widget::button::text(label)
                    .on_press(Message::IconMasterSize(s))
                    .into(),
            );
        }
        left.push(widget::row(size_row).spacing(4).into());
        left.push(
            widget::row(vec![
                widget::button::text("Zoom −")
                    .on_press(Message::IconZoom(-1))
                    .into(),
                widget::button::text("Zoom +")
                    .on_press(Message::IconZoom(1))
                    .into(),
                widget::button::text("Undo")
                    .on_press_maybe((!ed.undo.is_empty()).then_some(Message::IconUndo))
                    .into(),
                widget::button::text("Redo")
                    .on_press_maybe((!ed.redo.is_empty()).then_some(Message::IconRedo))
                    .into(),
            ])
            .spacing(4)
            .into(),
        );
        left.push(
            widget::button::text("Clear canvas")
                .on_press(Message::IconClear)
                .width(Length::Fill)
                .into(),
        );
        left.push(
            widget::text(format!(
                "{size}x{size} master, PNG only — SVG editing is not built."
            ))
            .into(),
        );

        // --- Centre: the canvas ---
        let canvas_px = size as f32 * ed.cell_px;
        let canvas: Element<'_, Message> = widget::Canvas::new(IconCanvasData {
            image: ed.image.clone(),
            cell_px: ed.cell_px,
            tool: ed.tool,
            colour: ed.paint_colour(),
            filled: ed.filled,
            shape_drag: ed.shape_drag,
            palette: self.palette(),
        })
        .width(Length::Fixed(canvas_px))
        .height(Length::Fixed(canvas_px))
        .into();
        let centre = widget::container(widget::scrollable(widget::column(vec![canvas]).padding(8)))
            .width(Length::Fill)
            .height(Length::Fill);

        // --- Right: previews, files, AI ---
        let mut right: Vec<Element<'_, Message>> = vec![widget::text::heading("Previews").into()];
        if ed.previews.is_empty() {
            right.push(widget::text("…").into());
        } else {
            let mut preview_row: Vec<Element<'_, Message>> = Vec::new();
            for (s, handle) in &ed.previews {
                preview_row.push(
                    widget::column(vec![
                        widget::image(handle.clone())
                            .width(Length::Fixed(*s as f32))
                            .height(Length::Fixed(*s as f32))
                            .into(),
                        widget::text(s.to_string()).into(),
                    ])
                    .spacing(2)
                    .into(),
                );
            }
            right.push(widget::row(preview_row).spacing(8).into());
        }
        right.push(widget::text::heading("File").into());
        right.push(
            widget::text_input("/path/to/icon.png", ed.path_input.as_str())
                .on_input(Message::IconPathChanged)
                .width(Length::Fill)
                .into(),
        );
        right.push(
            widget::row(vec![
                widget::button::text("Open")
                    .on_press(Message::IconOpenPath)
                    .into(),
                widget::button::text("Browse…")
                    .on_press(Message::IconOpenPicker)
                    .into(),
                widget::button::text("Project icon")
                    .on_press(Message::IconOpenProjectIcon)
                    .into(),
                widget::button::suggested("Save")
                    .on_press(Message::IconSave)
                    .into(),
            ])
            .spacing(4)
            .into(),
        );
        right.push(
            widget::button::suggested("Export set → assets/")
                .on_press(Message::IconExportSet)
                .width(Length::Fill)
                .into(),
        );
        right.push(
            widget::text(
                "Export writes assets/icon.png (256 — the one Package installs) \
                 plus assets/icons/icon-16/32/48/64/128/256.png.",
            )
            .into(),
        );

        // AI generation: prompt + Generate, then the provider
        // settings. No key = the missing piece named plainly
        // and Generate disabled — never a fake button.
        right.push(widget::text::heading("Generate with AI").into());
        right.push(
            widget::text(
                "Sends the prompt to an image API with your own key — a local \
                 image model cannot run on this machine, so generation needs \
                 the network and an account with the provider.",
            )
            .into(),
        );
        right.push(
            widget::text_input(
                "a blue planet with a heart, flat app icon",
                ed.prompt.as_str(),
            )
            .on_input(Message::IconPromptChanged)
            .on_submit(|_| Message::IconGenerate)
            .width(Length::Fill)
            .into(),
        );
        if ed.generating {
            right.push(widget::text("Generating…").into());
        } else if let Some(missing) = self.settings.missing() {
            right.push(
                widget::text(format!(
                    "Not set up yet: {missing}. Add it in Settings (the gear \
                     button, bottom of the icon rail) — the key is stored in \
                     {} (never in the project).",
                    self.settings_path.display()
                ))
                .class(cosmic::theme::Text::Color(hex_color(
                    self.palette().highlight,
                )))
                .into(),
            );
        }
        right.push(
            widget::button::suggested("Generate icon")
                .on_press_maybe(
                    (!ed.generating && self.settings.is_configured())
                        .then_some(Message::IconGenerate),
                )
                .width(Length::Fill)
                .into(),
        );
        // AI options live in Settings now (gear button) —
        // one home, as Joel asked. This is a pointer, not a
        // second copy of the form.
        right.push(
            widget::button::standard("AI options are in Settings (gear)…")
                .on_press(Message::SettingsOpen)
                .width(Length::Fill)
                .into(),
        );
        if let Some(error) = &ed.error {
            right.push(
                widget::text(error.clone())
                    .class(cosmic::theme::Text::Color(hex_color(
                        self.palette().highlight,
                    )))
                    .into(),
            );
        }
        if let Some(notice) = &ed.notice {
            right.push(widget::text(notice.clone()).into());
        }

        widget::row(vec![
            widget::container(
                widget::scrollable(
                    widget::column(left)
                        .spacing(4)
                        .padding(8)
                        .width(Length::Fill),
                )
                .height(Length::Fill)
                .width(Length::Fill),
            )
            .width(Length::Fixed(SIDE_LEFT_WIDTH))
            .height(Length::Fill)
            .into(),
            centre.into(),
            widget::container(
                widget::scrollable(
                    widget::column(right)
                        .spacing(6)
                        .padding(8)
                        .width(Length::Fill),
                )
                .height(Length::Fill)
                .width(Length::Fill),
            )
            .width(Length::Fixed(320.0))
            .height(Length::Fill)
            .into(),
        ])
        .spacing(8)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    /// AI coding assistant view: transcript, context toggles
    /// and the proposed-edit diff on the left; provider
    /// settings and MCP connectors on the right (fixed
    /// 320px, like the icon editor). Whole-centre rail view.
    fn ai_panel_view(&self) -> Element<'_, Message> {
        let panel = &self.ai_panel;
        let settings = &self.settings;
        let configured = settings.chat_is_configured();
        let can_send = configured && !panel.busy;

        // --- Left: chat ---
        let mut left: Vec<Element<'_, Message>> =
            vec![widget::text::heading("AI coding assistant").into()];
        left.push(
            widget::row(vec![
                widget::checkbox(panel.include_file)
                    .on_toggle(Message::AiIncludeFileToggled)
                    .into(),
                widget::text("Open file").into(),
                widget::checkbox(panel.include_selection)
                    .on_toggle(Message::AiIncludeSelectionToggled)
                    .into(),
                widget::text("Selection").into(),
                widget::checkbox(panel.include_diagnostics)
                    .on_toggle(Message::AiIncludeDiagnosticsToggled)
                    .into(),
                widget::text("Diagnostics").into(),
            ])
            .spacing(6)
            .into(),
        );
        let pieces = self.ai_context_pieces();
        let preview = if pieces.is_empty() {
            "Will send: your message only (no context attached).".to_string()
        } else {
            format!(
                "Will send: {}",
                pieces
                    .iter()
                    .map(|p| format!("{} ({} chars)", p.label, p.body.chars().count()))
                    .collect::<Vec<_>>()
                    .join(" · ")
            )
        };
        left.push(
            widget::text(preview)
                .class(cosmic::theme::Text::Color(hex_color(
                    self.palette().secondary_text,
                )))
                .width(Length::Fill)
                .into(),
        );
        if let Some(missing) = settings.chat_missing() {
            left.push(
                widget::text(format!(
                    "Not set up yet: {missing}. Add it in Settings (the gear \
                     button, bottom of the icon rail) — the key is stored in \
                     {} (never in the project).",
                    self.settings_path.display()
                ))
                .class(cosmic::theme::Text::Color(hex_color(
                    self.palette().highlight,
                )))
                .width(Length::Fill)
                .into(),
            );
        }

        let mut transcript: Vec<Element<'_, Message>> = Vec::new();
        if panel.entries.is_empty() {
            transcript.push(
                widget::text(
                    "Ask about the open file, Explain the selection, Fix the \
                     diagnostics, or Generate code. Proposed edits arrive as a \
                     diff you approve — nothing is applied silently. Connected \
                     MCP servers' tools are offered to the model; every tool \
                     call shows here.",
                )
                .width(Length::Fill)
                .into(),
            );
        }
        for (entry_index, entry) in panel.entries.iter().enumerate() {
            match entry {
                AiEntry::User(text) => {
                    transcript.push(
                        widget::text(format!("You: {text}"))
                            .class(cosmic::theme::Text::Color(hex_color(
                                self.palette().accent_text,
                            )))
                            .width(Length::Fill)
                            .into(),
                    );
                }
                AiEntry::Assistant(text) => {
                    transcript.push(
                        widget::text(format!("AI: {text}"))
                            .width(Length::Fill)
                            .into(),
                    );
                    for (block_index, _block) in ai::extract_code_blocks(text).iter().enumerate() {
                        transcript.push(
                            widget::button::text(format!(
                                "Insert code block {} at cursor",
                                block_index + 1
                            ))
                            .on_press(Message::AiInsertBlock(entry_index, block_index))
                            .into(),
                        );
                    }
                }
                AiEntry::Tool {
                    server,
                    tool,
                    args_summary,
                    result,
                } => {
                    let status = match result {
                        None => "running…".to_string(),
                        Some((summary, is_error)) => {
                            if *is_error {
                                format!("error: {summary}")
                            } else {
                                summary.clone()
                            }
                        }
                    };
                    transcript.push(
                        widget::text(format!("⚙ {server} · {tool}({args_summary}) → {status}"))
                            .class(cosmic::theme::Text::Color(hex_color(
                                self.palette().highlight,
                            )))
                            .width(Length::Fill)
                            .into(),
                    );
                }
                AiEntry::Error(text) => {
                    transcript.push(
                        widget::text(text.clone())
                            .class(cosmic::theme::Text::Color(hex_color(
                                self.palette().highlight,
                            )))
                            .width(Length::Fill)
                            .into(),
                    );
                }
            }
        }
        left.push(
            widget::scrollable(
                widget::column(transcript)
                    .spacing(6)
                    .padding(8)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill)
            .into(),
        );

        // Proposed edit diff (Git manager colours).
        if let Some(proposed) = &panel.proposed {
            let diff = ai::diff_lines(&proposed.old_text, &proposed.new_text);
            let total = diff.len();
            let mut rows: Vec<Element<'_, Message>> = vec![widget::text::heading(format!(
                "Proposed edit — {}",
                self.relative_display(&proposed.path)
                    .unwrap_or_else(|| proposed.path.display().to_string())
            ))
            .into()];
            for line in diff.iter().take(200) {
                let colour = match line.kind {
                    DiffLineKind::Add => hex_color(self.palette().diff_add),
                    DiffLineKind::Remove => hex_color(self.palette().diff_remove),
                    DiffLineKind::Meta => hex_color(self.palette().diff_meta),
                    DiffLineKind::Context => hex_color(self.palette().diff_context),
                };
                rows.push(
                    widget::text(line.text.clone())
                        .class(cosmic::theme::Text::Color(colour))
                        .width(Length::Fill)
                        .into(),
                );
            }
            if total > 200 {
                rows.push(
                    widget::text(format!(
                        "… and {} more diff lines (Apply writes the whole file)",
                        total - 200
                    ))
                    .into(),
                );
            }
            left.push(
                widget::scrollable(
                    widget::column(rows)
                        .spacing(2)
                        .padding(8)
                        .width(Length::Fill),
                )
                .height(Length::Fixed(220.0))
                .width(Length::Fill)
                .into(),
            );
            left.push(
                widget::row(vec![
                    widget::button::suggested("Apply edit")
                        .on_press(Message::AiApplyEdit)
                        .into(),
                    widget::button::text("Reject")
                        .on_press(Message::AiRejectEdit)
                        .into(),
                ])
                .spacing(8)
                .into(),
            );
        }

        if let Some(error) = &panel.error {
            left.push(
                widget::text(error.clone())
                    .class(cosmic::theme::Text::Color(hex_color(
                        self.palette().highlight,
                    )))
                    .width(Length::Fill)
                    .into(),
            );
        }
        if let Some(notice) = &panel.notice {
            left.push(widget::text(notice.clone()).width(Length::Fill).into());
        }
        if panel.busy {
            left.push(widget::text("Thinking… (whole reply, no streaming)").into());
        }
        left.push(
            widget::row(vec![
                widget::text_input("Ask, or describe code to generate…", panel.input.as_str())
                    .on_input(Message::AiInputChanged)
                    .on_submit(|_| Message::AiSend)
                    .width(Length::Fill)
                    .into(),
                widget::button::suggested("Send")
                    .on_press_maybe(can_send.then_some(Message::AiSend))
                    .into(),
            ])
            .spacing(8)
            .into(),
        );
        left.push(
            widget::row(vec![
                widget::button::standard("Explain selection")
                    .on_press_maybe(can_send.then_some(Message::AiExplain))
                    .into(),
                widget::button::standard("Fix diagnostics")
                    .on_press_maybe(can_send.then_some(Message::AiFix))
                    .into(),
                widget::button::standard("Generate code")
                    .on_press_maybe(can_send.then_some(Message::AiGenerate))
                    .into(),
            ])
            .spacing(8)
            .into(),
        );

        // --- Right: MCP connectors (AI options live in
        // Settings — gear button; this is a pointer, not a
        // second copy of the form) ---
        let mut right: Vec<Element<'_, Message>> = vec![widget::text::heading("AI options").into()];
        right.push(
            widget::text(format!(
                "Provider, models, API key and the MCP server list live in \
                 Settings (gear button, bottom of the icon rail). Stored \
                 key: {}.",
                settings.masked_key()
            ))
            .width(Length::Fill)
            .into(),
        );
        right.push(
            widget::button::standard("Open Settings…")
                .on_press(Message::SettingsOpen)
                .width(Length::Fill)
                .into(),
        );

        right.push(widget::divider::horizontal::default().into());
        right.push(widget::text::heading("MCP servers (connectors)").into());
        right.push(
            widget::text(format!(
                "Connect MCP servers and their tools are offered to the model \
                 (max {} tool rounds per message; every call shows in the \
                 transcript). RustyIDE itself is also an MCP server: run \
                 `rustide --mcp [project]` and point an outside AI at it.",
                ai::MAX_TOOL_ROUNDS
            ))
            .width(Length::Fill)
            .into(),
        );
        if settings.mcp_servers.is_empty() {
            right
                .push(widget::text("No MCP servers configured yet — add them in Settings.").into());
        }
        for server in &settings.mcp_servers {
            let connected = panel.mcp_connected.get(&server.name);
            let connecting = panel.mcp_connecting.contains(&server.name);
            let status = if connecting {
                "connecting…".to_string()
            } else if let Some(tools) = connected {
                format!("connected · {}", plural(tools.len(), "tool", "tools"))
            } else {
                "not connected".to_string()
            };
            right.push(
                widget::text(format!("{} — {status}", server.name))
                    .class(cosmic::theme::Text::Color(hex_color(
                        self.palette().accent_text,
                    )))
                    .width(Length::Fill)
                    .into(),
            );
            right.push(
                widget::text(format!("{} {}", server.command, server.args.join(" ")))
                    .width(Length::Fill)
                    .into(),
            );
            if let Some(tools) = connected {
                for tool in tools {
                    right.push(
                        widget::text(format!("  · {}", tool.name))
                            .width(Length::Fill)
                            .into(),
                    );
                }
            }
            let name = server.name.clone();
            let mut buttons: Vec<Element<'_, Message>> = Vec::new();
            if connected.is_some() {
                buttons.push(
                    widget::button::text("Disconnect")
                        .on_press(Message::AiMcpDisconnect(name.clone()))
                        .into(),
                );
            } else {
                buttons.push(
                    widget::button::standard("Connect")
                        .on_press_maybe(
                            (!connecting).then_some(Message::AiMcpConnect(name.clone())),
                        )
                        .into(),
                );
            }
            let _ = name;
            right.push(widget::row(buttons).spacing(6).into());
        }
        widget::row(vec![
            widget::container(
                widget::column(left)
                    .spacing(8)
                    .padding(8)
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
            widget::container(
                widget::scrollable(
                    widget::column(right)
                        .spacing(6)
                        .padding(8)
                        .width(Length::Fill),
                )
                .height(Length::Fill)
                .width(Length::Fill),
            )
            .width(Length::Fixed(320.0))
            .height(Length::Fill)
            .into(),
        ])
        .spacing(8)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn db_manager_view(&self) -> Element<'_, Message> {
        let mgr = &self.db_mgr;
        let has_db = mgr.db.is_some();
        let mut items: Vec<Element<'_, Message>> = Vec::new();

        // Header: path entry + open/create/browse/close.
        items.push(
            widget::row(vec![
                widget::text::heading("Database").into(),
                widget::text_input("/path/to/app.db", mgr.path_input.as_str())
                    .on_input(Message::DbPathChanged)
                    .on_submit(|_| Message::DbOpenPath)
                    .width(Length::Fill)
                    .into(),
                widget::button::suggested("Open")
                    .on_press(Message::DbOpenPath)
                    .into(),
                widget::button::text("Create")
                    .on_press(Message::DbCreatePath)
                    .into(),
                widget::button::text("Browse…")
                    .on_press(Message::DbOpenPicker)
                    .into(),
                widget::button::text("Close")
                    .on_press_maybe(has_db.then_some(Message::DbClose))
                    .into(),
            ])
            .spacing(8)
            .into(),
        );

        // Recents (persisted in settings since the Settings
        // round) + databases found in the open project.
        let mut quick: Vec<Element<'_, Message>> = Vec::new();
        if !self.settings.db_recents.is_empty() {
            quick.push(widget::text("Recent:").into());
            for path in &self.settings.db_recents {
                let label = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                quick.push(
                    widget::button::text(label)
                        .on_press(Message::DbOpenRecent(path.clone()))
                        .into(),
                );
            }
        }
        if let Some(project) = &self.project {
            let found: Vec<PathBuf> = db::find_project_databases(&project.path)
                .into_iter()
                .filter(|p| !self.settings.db_recents.contains(p))
                .collect();
            if !found.is_empty() {
                quick.push(widget::text("In this project:").into());
                for path in found {
                    let label = path
                        .strip_prefix(&project.path)
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|_| path.display().to_string());
                    quick.push(
                        widget::button::text(label)
                            .on_press(Message::DbOpenRecent(path))
                            .into(),
                    );
                }
            }
        }
        if !quick.is_empty() {
            items.push(widget::row(quick).spacing(6).into());
        }

        if let Some(error) = &mgr.error {
            items.push(
                widget::text(error.clone())
                    .class(cosmic::theme::Text::Color(hex_color(
                        self.palette().highlight,
                    )))
                    .into(),
            );
        }
        if let Some(notice) = &mgr.notice {
            items.push(widget::text(notice.clone()).into());
        }
        if let Some(confirm) = &mgr.confirm {
            items.push(
                widget::row(vec![
                    widget::text(confirm.prompt())
                        .class(cosmic::theme::Text::Color(hex_color(
                            self.palette().highlight,
                        )))
                        .width(Length::Fill)
                        .into(),
                    widget::button::suggested("Yes")
                        .on_press(Message::DbConfirmYes)
                        .into(),
                    widget::button::text("No")
                        .on_press(Message::DbConfirmNo)
                        .into(),
                ])
                .spacing(8)
                .into(),
            );
        }

        if !has_db {
            items.push(
                widget::text(
                    "No database open. Open an existing SQLite file (.db / .sqlite / .sqlite3), \
                     or Create a new one at the path above. SQLite only this round — \
                     no server connections. Opening a database does not modify it; \
                     writes happen only when you edit, insert, delete, or run SQL.",
                )
                .into(),
            );
            return widget::column(items)
                .spacing(8)
                .padding(8)
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }

        // Left: schema browser.
        let mut schema_items: Vec<Element<'_, Message>> = vec![
            widget::row(vec![
                widget::text::heading("Schema").width(Length::Fill).into(),
                widget::button::text("Refresh")
                    .on_press(Message::DbRefreshSchema)
                    .into(),
            ])
            .spacing(8)
            .into(),
            widget::button::text(if mgr.show_create {
                "Cancel new table"
            } else {
                "New table…"
            })
            .on_press(Message::DbToggleCreateTable)
            .into(),
        ];
        if mgr.schema.is_empty() {
            schema_items.push(
                widget::text(
                    "Empty database — no tables yet. Create one with New table… or the SQL box.",
                )
                .into(),
            );
        }
        for (kind, heading) in [
            (ObjectKind::Table, "Tables"),
            (ObjectKind::View, "Views"),
            (ObjectKind::Index, "Indexes"),
        ] {
            let objects: Vec<&TableInfo> = mgr.schema.iter().filter(|t| t.kind == kind).collect();
            if objects.is_empty() {
                continue;
            }
            schema_items.push(widget::text::heading(heading).into());
            for obj in objects {
                let count = match obj.row_count {
                    Some(n) => format!(" ({n})"),
                    None if kind == ObjectKind::Index => match &obj.index_table {
                        Some(t) => format!(" on {t}"),
                        None => String::new(),
                    },
                    None => " (?)".to_string(),
                };
                let label = format!("{}{count}", obj.name);
                let button = if mgr.selected.as_deref() == Some(obj.name.as_str()) {
                    widget::button::standard(label)
                } else {
                    widget::button::text(label)
                };
                schema_items.push(
                    button
                        .on_press(Message::DbSelectObject(obj.name.clone()))
                        .width(Length::Fill)
                        .into(),
                );
                if mgr.selected.as_deref() == Some(obj.name.as_str()) {
                    for column in &obj.columns {
                        schema_items.push(
                            widget::text(format!("  {}", column.describe()))
                                .size(12)
                                .font(cosmic::iced::Font::MONOSPACE)
                                .into(),
                        );
                    }
                    schema_items.push(
                        widget::button::text(format!("Drop {}…", kind.label()))
                            .on_press(Message::DbDropObject(obj.name.clone()))
                            .into(),
                    );
                }
            }
        }
        let schema_pane = widget::container(
            widget::scrollable(
                widget::column(schema_items)
                    .spacing(4)
                    .padding(4)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(280.0))
        .height(Length::Fill);

        // Centre: create form, or grid + edit strip + SQL box.
        let centre: Element<'_, Message> = if mgr.show_create {
            self.db_create_table_view()
        } else {
            self.db_grid_view()
        };

        items.push(
            widget::row(vec![schema_pane.into(), centre])
                .spacing(8)
                .height(Length::Fill)
                .into(),
        );

        widget::column(items)
            .spacing(8)
            .padding(8)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Create-table form: name + column rows (name, type cycled
    /// through the fixed list, PK / NOT NULL checkboxes).
    fn db_create_table_view(&self) -> Element<'_, Message> {
        let mgr = &self.db_mgr;
        let mut items: Vec<Element<'_, Message>> = vec![
            widget::text::heading("New table").into(),
            widget::row(vec![
                widget::text("Table name")
                    .width(Length::Fixed(120.0))
                    .into(),
                widget::text_input("people", mgr.new_table_name.as_str())
                    .on_input(Message::DbNewTableNameChanged)
                    .width(Length::Fill)
                    .into(),
            ])
            .spacing(8)
            .into(),
        ];
        for (i, column) in mgr.new_columns.iter().enumerate() {
            items.push(
                widget::row(vec![
                    widget::text_input("column name", column.name.as_str())
                        .on_input(move |v| Message::DbNewColumnNameChanged(i, v))
                        .width(Length::Fill)
                        .into(),
                    widget::button::text(column.decl_type.clone())
                        .on_press(Message::DbNewColumnTypeCycle(i))
                        .width(Length::Fixed(110.0))
                        .into(),
                    widget::checkbox(column.primary_key)
                        .on_toggle(move |v| Message::DbNewColumnPkToggled(i, v))
                        .into(),
                    widget::text("PK").into(),
                    widget::checkbox(column.not_null)
                        .on_toggle(move |v| Message::DbNewColumnNotNullToggled(i, v))
                        .into(),
                    widget::text("NOT NULL").into(),
                    widget::button::text("Remove")
                        .on_press_maybe(
                            (mgr.new_columns.len() > 1).then_some(Message::DbRemoveColumn(i)),
                        )
                        .into(),
                ])
                .spacing(6)
                .into(),
            );
        }
        items.push(
            widget::row(vec![
                widget::button::text("Add column")
                    .on_press(Message::DbAddColumn)
                    .into(),
                widget::button::suggested("Create table")
                    .on_press(Message::DbCreateTable)
                    .into(),
                widget::text(
                    "Type button cycles TEXT / INTEGER / REAL / NUMERIC / BLOB / BOOLEAN / DATE. \
                     Exotic types and constraints go through the SQL box.",
                )
                .into(),
            ])
            .spacing(8)
            .into(),
        );
        widget::scrollable(
            widget::column(items)
                .spacing(6)
                .padding(4)
                .width(Length::Fill),
        )
        .height(Length::Fill)
        .width(Length::Fill)
        .into()
    }

    /// Grid + edit strip + SQL box for the selected object.
    fn db_grid_view(&self) -> Element<'_, Message> {
        let mgr = &self.db_mgr;
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        let table = mgr.selected_table().cloned();

        match (&table, &mgr.page) {
            (Some(table), Some(page)) => {
                items.push(
                    widget::row(vec![
                        widget::text::heading(format!(
                            "{} ({}) — {}",
                            table.name,
                            table.kind.label(),
                            page.showing_line()
                        ))
                        .width(Length::Fill)
                        .into(),
                        widget::button::text("← Prev")
                            .on_press_maybe(page.has_prev().then_some(Message::DbPrevPage))
                            .into(),
                        widget::button::text("Next →")
                            .on_press_maybe(page.has_next().then_some(Message::DbNextPage))
                            .into(),
                    ])
                    .spacing(8)
                    .into(),
                );
                if let Some(note) = &page.note {
                    items.push(widget::text(note.clone()).into());
                }
                // Header row.
                let mut header: Vec<Element<'_, Message>> =
                    vec![widget::text("").width(Length::Fixed(36.0)).into()];
                for column in &table.columns {
                    let label = if column.is_pk() {
                        format!("{} 🔑", column.name)
                    } else {
                        column.name.clone()
                    };
                    header.push(
                        widget::text::heading(label)
                            .width(Length::FillPortion(1))
                            .into(),
                    );
                }
                items.push(widget::row(header).spacing(6).into());
                // Rows. Click the marker to select a row into the
                // edit strip below.
                let mut grid_rows: Vec<Element<'_, Message>> = Vec::new();
                if page.rows.is_empty() {
                    grid_rows.push(
                        widget::text("No rows — insert one with the edit strip below, or via SQL.")
                            .into(),
                    );
                }
                for (i, row) in page.rows.iter().enumerate() {
                    let selected = mgr.selected_row == Some(i);
                    let marker = if selected {
                        widget::button::standard("▸")
                    } else {
                        widget::button::text("·")
                    };
                    let mut cells: Vec<Element<'_, Message>> = vec![marker
                        .on_press(Message::DbSelectRow(i))
                        .width(Length::Fixed(36.0))
                        .into()];
                    for value in row {
                        let cell: Element<'_, Message> = match value {
                            DbValue::Null => widget::text("NULL")
                                .class(cosmic::theme::Text::Color(hex_color(
                                    self.palette().highlight,
                                )))
                                .width(Length::FillPortion(1))
                                .into(),
                            DbValue::Blob(_) => widget::text(value.display())
                                .class(cosmic::theme::Text::Color(hex_color(
                                    self.palette().secondary_text,
                                )))
                                .width(Length::FillPortion(1))
                                .into(),
                            _ => widget::text(value.display())
                                .width(Length::FillPortion(1))
                                .into(),
                        };
                        cells.push(cell);
                    }
                    grid_rows.push(widget::row(cells).spacing(6).into());
                }
                items.push(
                    widget::scrollable(widget::column(grid_rows).spacing(2).width(Length::Fill))
                        .height(Length::FillPortion(2))
                        .width(Length::Fill)
                        .into(),
                );

                // Edit strip.
                if page.editable {
                    let editing = mgr.selected_row.is_some();
                    items.push(
                        widget::text::heading(if editing {
                            "Edit selected row"
                        } else {
                            "New row"
                        })
                        .into(),
                    );
                    let mut strip: Vec<Element<'_, Message>> = Vec::new();
                    for (i, column) in table.columns.iter().enumerate() {
                        let field = mgr.edit_fields.get(i).cloned().unwrap_or_default();
                        let label = format!(
                            "{} {}",
                            column.name,
                            if column.decl_type.is_empty() {
                                ""
                            } else {
                                &column.decl_type
                            }
                        );
                        let input: Element<'_, Message> = if column.generated {
                            widget::text("(generated — computed by SQLite)")
                                .width(Length::Fill)
                                .into()
                        } else if column.affinity() == db::Affinity::Blob {
                            widget::text("(blob — not editable here; use the SQL box)")
                                .width(Length::Fill)
                                .into()
                        } else {
                            widget::text_input(
                                if field.null { "NULL" } else { "" },
                                field.text.clone(),
                            )
                            .on_input(move |v| Message::DbEditFieldChanged(i, v))
                            .width(Length::Fill)
                            .into()
                        };
                        let mut row_items: Vec<Element<'_, Message>> = vec![
                            widget::text(label).width(Length::Fixed(200.0)).into(),
                            input,
                        ];
                        if !column.generated && column.affinity() != db::Affinity::Blob {
                            row_items.push(
                                widget::checkbox(field.null)
                                    .on_toggle(move |v| Message::DbEditNullToggled(i, v))
                                    .into(),
                            );
                            row_items.push(widget::text("NULL").into());
                        }
                        strip.push(widget::row(row_items).spacing(6).into());
                    }
                    items.push(
                        widget::scrollable(widget::column(strip).spacing(4).width(Length::Fill))
                            .height(Length::FillPortion(1))
                            .width(Length::Fill)
                            .into(),
                    );
                    items.push(
                        widget::row(vec![
                            widget::button::suggested("Save row")
                                .on_press_maybe(editing.then_some(Message::DbSaveRow))
                                .into(),
                            widget::button::text("Insert as new row")
                                .on_press(Message::DbInsertRow)
                                .into(),
                            widget::button::text("New row (clear)")
                                .on_press(Message::DbNewRow)
                                .into(),
                            widget::button::text("Delete row…")
                                .on_press_maybe(editing.then_some(Message::DbDeleteRow))
                                .into(),
                            widget::text(
                                "Empty number fields insert NULL (an empty INTEGER PK auto-assigns); \
                                 empty text inserts empty text; the NULL toggle forces NULL. \
                                 Column defaults are not applied — use SQL for DEFAULT.",
                            )
                            .into(),
                        ])
                        .spacing(8)
                        .into(),
                    );
                }
            }
            (Some(table), None) => {
                items.push(
                    widget::text(format!(
                        "{} is an index — it has no rows of its own. Its definition is in the notice above; open its table to see data.",
                        table.name
                    ))
                    .into(),
                );
            }
            _ => {
                items.push(
                    widget::text(
                        "Pick a table on the left, create one with New table…, or run SQL below.",
                    )
                    .into(),
                );
            }
        }

        // SQL box + result.
        items.push(widget::divider::horizontal::default().into());
        items.push(
            widget::row(vec![
                widget::text::heading("SQL").width(Length::Fill).into(),
                widget::button::suggested("Run SQL")
                    .on_press(Message::DbRunSql)
                    .into(),
            ])
            .spacing(8)
            .into(),
        );
        items.push(
            widget::TextEditor::new(&mgr.sql_editor)
                .on_action(Message::DbSqlAction)
                .font(cosmic::iced::Font::MONOSPACE)
                .size(self.settings.editor_font_size)
                .padding(8)
                .height(Length::Fixed(80.0))
                .into(),
        );
        items.push(
            widget::text(
                "One statement at a time. Results are capped and a runaway query is stopped \
                 after a few seconds. Writes report rows affected + last insert id.",
            )
            .size(12)
            .into(),
        );
        if let Some(result) = &mgr.query_result {
            items.push(widget::text(result.summary()).into());
            if let QueryOutcome::Rows {
                columns,
                rows,
                capped,
            } = result
            {
                let mut result_rows: Vec<Element<'_, Message>> = Vec::new();
                let header: Vec<Element<'_, Message>> = columns
                    .iter()
                    .map(|c| {
                        widget::text::heading(c.clone())
                            .width(Length::FillPortion(1))
                            .into()
                    })
                    .collect();
                result_rows.push(widget::row(header).spacing(6).into());
                const RESULT_ROWS_SHOWN: usize = 100;
                for row in rows.iter().take(RESULT_ROWS_SHOWN) {
                    let cells: Vec<Element<'_, Message>> = row
                        .iter()
                        .map(|value| {
                            let cell: Element<'_, Message> = match value {
                                DbValue::Null => widget::text("NULL")
                                    .class(cosmic::theme::Text::Color(hex_color(
                                        self.palette().highlight,
                                    )))
                                    .width(Length::FillPortion(1))
                                    .into(),
                                DbValue::Blob(_) => widget::text(value.display())
                                    .class(cosmic::theme::Text::Color(hex_color(
                                        self.palette().secondary_text,
                                    )))
                                    .width(Length::FillPortion(1))
                                    .into(),
                                _ => widget::text(value.display())
                                    .width(Length::FillPortion(1))
                                    .into(),
                            };
                            cell
                        })
                        .collect();
                    result_rows.push(widget::row(cells).spacing(6).into());
                }
                if rows.len() > RESULT_ROWS_SHOWN {
                    result_rows.push(
                        widget::text(format!(
                            "…and {} more rows in the result{} (the grid shows the first {}).",
                            rows.len() - RESULT_ROWS_SHOWN,
                            if *capped { ", itself capped" } else { "" },
                            RESULT_ROWS_SHOWN
                        ))
                        .into(),
                    );
                }
                items.push(
                    widget::scrollable(widget::column(result_rows).spacing(2).width(Length::Fill))
                        .height(Length::Fixed(180.0))
                        .width(Length::Fill)
                        .into(),
                );
            }
        }

        widget::column(items)
            .spacing(8)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// The dedicated Git view, rebuilt to Joel's approved
    /// mockup (2026-12-13 resemblance round): action bar
    /// (Clone/Fetch/Pull/Push primary/Sync, right-aligned),
    /// repo strip (name, slug, branch pill, ahead/behind
    /// pills), then 308px lists | centre (underline tabs,
    /// diff, Git Output) | 292px branches/history/stashes/
    /// remotes. Other tabs replace the centre column.
    fn git_manager_view(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let (ahead, behind) = self
            .git_status
            .as_ref()
            .map(|s| (s.ahead, s.behind))
            .unwrap_or((0, 0));
        let busy = self.git_busy;
        let has_project = self.project.is_some();
        let repo_name = self
            .project
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Git".to_string());
        // --- Action bar (mockup titlebar right) ---
        let action = |label: String, msg: Message, enabled: bool, primary: bool| {
            let button = if primary {
                widget::button::suggested(label)
            } else {
                widget::button::standard(label)
            };
            button
                .padding([6, 13])
                .on_press_maybe((enabled && !busy).then_some(msg))
                .into()
        };
        let action_bar = widget::container(
            widget::row(vec![
                widget::text(format!("⎇ Git — {repo_name}"))
                    .size(13)
                    .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                    .into(),
                widget::text("").width(Length::Fill).into(),
                action(
                    "⬇ Clone".into(),
                    Message::GitTabSelected(GitTab::Clone),
                    true,
                    false,
                ),
                action("Fetch".into(), Message::GitFetch, has_project, false),
                action(
                    if behind > 0 {
                        format!("Pull ↓{behind}")
                    } else {
                        "Pull".into()
                    },
                    Message::GitPull,
                    has_project,
                    false,
                ),
                action(
                    if ahead > 0 {
                        format!("Push ↑{ahead}")
                    } else {
                        "Push".into()
                    },
                    Message::GitPush,
                    has_project,
                    true,
                ),
                action("⇅ Sync".into(), Message::GitSync, has_project, false),
            ])
            .spacing(8)
            .align_y(cosmic::iced::Alignment::Center),
        )
        .padding([8, 14])
        .width(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.status_background, 0.0, false)
        }));

        let mut items: Vec<Element<'_, Message>> = vec![action_bar.into(), self.divider()];

        // --- Repo strip ---
        if let Some(status) = &self.git_status {
            let slug = self
                .git_mgr
                .remotes
                .iter()
                .find(|r| r.name == "origin")
                .or_else(|| self.git_mgr.remotes.first())
                .map(|r| git::remote_slug(&r.fetch_url));
            let branch_label = match &status.branch {
                Some(b) => format!("⎇ {b} ▾"),
                None => "detached HEAD".to_string(),
            };
            let mut strip: Vec<Element<'_, Message>> =
                vec![widget::text(repo_name.clone()).size(14).into()];
            if let Some(slug) = slug {
                strip.push(
                    widget::text(slug)
                        .size(12)
                        .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                        .into(),
                );
            }
            strip.push(
                widget::button::standard(branch_label)
                    .padding([4, 10])
                    .on_press(Message::GitTabSelected(GitTab::Branches))
                    .into(),
            );
            if ahead > 0 {
                strip.push(self.pill(
                    format!("↑ {ahead} ahead"),
                    palette.accent_text,
                    palette.accent,
                    0.18,
                ));
            }
            if behind > 0 {
                strip.push(self.pill(
                    format!("↓ {behind} behind"),
                    palette.highlight,
                    palette.highlight,
                    0.16,
                ));
            }
            let conflicts = status.conflicts().len();
            if conflicts > 0 {
                strip.push(self.pill(
                    format!("⚠ {conflicts} conflict(s)"),
                    palette.highlight,
                    palette.highlight,
                    0.16,
                ));
            }
            strip.push(widget::text("").width(Length::Fill).into());
            let right = match &status.upstream {
                Some(up) => up.clone(),
                None => "no upstream".to_string(),
            };
            strip.push(
                widget::text(right)
                    .size(12)
                    .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                    .into(),
            );
            items.push(
                widget::container(
                    widget::row(strip)
                        .spacing(10)
                        .align_y(cosmic::iced::Alignment::Center),
                )
                .padding([8, 14])
                .width(Length::Fill)
                .class(cosmic::theme::Container::custom(move |_theme| {
                    surface_style(palette, palette.background, 0.0, false)
                }))
                .into(),
            );
            items.push(self.divider());
        } else if let Some(error) = &self.git_error {
            items.push(
                widget::container(
                    widget::text(error.clone())
                        .class(cosmic::theme::Text::Color(hex_color(palette.highlight))),
                )
                .padding([8, 14])
                .width(Length::Fill)
                .into(),
            );
            items.push(self.divider());
        }

        // Confirm banner for destructive actions (kept;
        // mockup has no modal, native keeps the safeguard).
        if let Some(confirm) = &self.git_mgr.confirm {
            items.push(
                widget::container(
                    widget::row(vec![
                        widget::text(confirm.prompt())
                            .class(cosmic::theme::Text::Color(hex_color(palette.highlight)))
                            .width(Length::Fill)
                            .into(),
                        widget::button::suggested("Yes, do it")
                            .on_press(Message::GitConfirmYes)
                            .into(),
                        widget::button::standard("Cancel")
                            .on_press(Message::GitConfirmNo)
                            .into(),
                    ])
                    .spacing(8)
                    .align_y(cosmic::iced::Alignment::Center),
                )
                .padding([8, 14])
                .width(Length::Fill)
                .class(cosmic::theme::Container::custom(move |_theme| {
                    tint_style(palette, palette.highlight, 0.12, 0.0)
                }))
                .into(),
            );
            items.push(self.divider());
        }

        // --- Centre column: underline tabs + body + output ---
        let tab = self.git_mgr.tab();
        let mut tab_row: Vec<Element<'_, Message>> = Vec::new();
        for (label, t) in [
            ("Diff", GitTab::Changes),
            ("History", GitTab::History),
            ("Branches & Tags", GitTab::Branches),
            ("Remotes", GitTab::Remotes),
            ("Clone", GitTab::Clone),
        ] {
            tab_row.push(self.underline_tab(
                label.to_string(),
                tab == t,
                Message::GitTabSelected(t),
            ));
        }
        tab_row.push(widget::text("").width(Length::Fill).into());
        if matches!(tab, GitTab::Changes | GitTab::History) {
            // Segmented Unified | Split (mockup): active is
            // the solid accent button.
            for (label, mode) in [
                ("Unified", GitDiffMode::Unified),
                ("Split", GitDiffMode::Split),
            ] {
                let button = if self.git_mgr.diff_mode() == mode {
                    widget::button::suggested(label)
                } else {
                    widget::button::standard(label)
                };
                tab_row.push(
                    button
                        .padding([4, 12])
                        .on_press(Message::GitDiffModeSelected(mode))
                        .into(),
                );
            }
        }
        let centre_body: Element<'_, Message> = match tab {
            GitTab::Changes => self.git_diff_view(),
            GitTab::History => widget::row(vec![self.git_history_view(), self.git_diff_view()])
                .spacing(0)
                .height(Length::Fill)
                .into(),
            GitTab::Branches => self.git_branches_view(),
            GitTab::Remotes => self.git_remotes_view(),
            GitTab::Clone => self.git_clone_view(),
        };
        let centre = widget::column(vec![
            widget::container(
                widget::row(tab_row)
                    .spacing(14)
                    .align_y(cosmic::iced::Alignment::Center),
            )
            .padding([8, 12, 0, 12])
            .width(Length::Fill)
            .into(),
            self.divider(),
            widget::container(centre_body)
                .height(Length::Fill)
                .width(Length::Fill)
                .into(),
            self.git_output_view(),
        ])
        .spacing(0)
        .width(Length::Fill)
        .height(Length::Fill);

        let body: Element<'_, Message> = if tab == GitTab::Changes {
            widget::row(vec![
                self.git_panel_view(),
                centre.into(),
                self.git_right_view(),
            ])
            .spacing(0)
            .height(Length::Fill)
            .into()
        } else {
            centre.into()
        };
        items.push(
            widget::container(body)
                .height(Length::Fill)
                .width(Length::Fill)
                .into(),
        );
        widget::column(items)
            .spacing(0)
            .padding(0)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Git Output (mockup: under the centre, underline tab,
    /// mono transcript). Terminal/Problems tabs in the mockup
    /// are dead there; the real ones live in the bottom panel,
    /// so only Git Output is shown here — no dead tabs.
    fn git_output_view(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        if self.git_mgr.output.is_empty() {
            items.push(
                widget::text("Git commands and their output appear here.")
                    .size(12)
                    .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                    .into(),
            );
        } else {
            for line in self.git_mgr.output.iter().rev().take(60).rev() {
                let colour = if line.starts_with("$ ") {
                    palette.text
                } else if line.starts_with("✓") || line.contains("ahead") {
                    palette.diff_add
                } else {
                    palette.muted_text
                };
                items.push(
                    widget::text(line.clone())
                        .font(cosmic::iced::Font::MONOSPACE)
                        .size(12)
                        .class(cosmic::theme::Text::Color(hex_color(colour)))
                        .into(),
                );
            }
        }
        widget::column(vec![
            self.divider(),
            widget::container(self.underline_tab(
                "Git Output".to_string(),
                true,
                Message::GitRefresh,
            ))
            .padding([6, 12, 0, 12])
            .width(Length::Fill)
            .into(),
            widget::container(
                widget::scrollable(
                    widget::column(items)
                        .spacing(2)
                        .padding([6, 14])
                        .width(Length::Fill),
                )
                .height(Length::Fill)
                .width(Length::Fill),
            )
            .height(Length::Fixed(140.0))
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(move |_theme| {
                surface_style(palette, palette.background, 0.0, false)
            }))
            .into(),
        ])
        .spacing(0)
        .width(Length::Fill)
        .into()
    }

    /// Diff centre, mockup style: file head (path, breadcrumb,
    /// status + stats chips, Stage/Discard/Open), mono diff
    /// with old/new line-number gutters, sign column and
    /// tinted add/remove rows, hunk header tinted with
    /// per-hunk actions, foot with Blame / File history.
    /// Additions/removals follow the theme palette (Pluto
    /// blue/purple), not the mockup's green/red tokens.
    fn git_diff_view(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let selected = self.git_mgr.selected.clone();
        // --- Diff head ---
        let (head_title, breadcrumb) = match &selected {
            Some((path, staged)) => {
                let crumbs = path.replace('/', " › ");
                let direction = if self.git_mgr.selected_untracked {
                    "untracked → index"
                } else if *staged {
                    "index → HEAD"
                } else {
                    "working tree → index"
                };
                (path.clone(), format!("{crumbs} · {direction}"))
            }
            None if !self.git_mgr.diff_title.is_empty() => {
                (self.git_mgr.diff_title.clone(), "commit diff".to_string())
            }
            None => (
                "Diff".to_string(),
                "click a changed file or a commit".to_string(),
            ),
        };
        let mut head_row: Vec<Element<'_, Message>> =
            vec![widget::text(truncate_middle(&head_title, 48))
                .size(14)
                .into()];
        if let Some((path, staged)) = &selected {
            let chip_label = if self.git_mgr.selected_untracked {
                "Untracked"
            } else if *staged {
                "Staged"
            } else {
                "Modified"
            };
            head_row.push(self.pill(
                chip_label.to_string(),
                palette.accent_text,
                palette.accent,
                0.14,
            ));
            let stats = if self.git_mgr.selected_untracked {
                &self.git_mgr.untracked_stats
            } else if *staged {
                &self.git_mgr.staged_stats
            } else {
                &self.git_mgr.unstaged_stats
            };
            if let Some(stat) = Self::git_stat(stats, path) {
                let mut label = String::new();
                if let Some(add) = stat.additions {
                    label.push_str(&format!("+{add}"));
                }
                if let Some(del) = stat.deletions {
                    if del > 0 {
                        label.push_str(&format!(" −{del}"));
                    }
                }
                if !label.is_empty() {
                    head_row.push(self.pill(label, palette.text, palette.surface_alt, 1.0));
                }
            }
            head_row.push(widget::text("").width(Length::Fill).into());
            if *staged {
                head_row.push(
                    widget::button::standard("Unstage file")
                        .padding([4, 10])
                        .on_press_maybe(
                            (!self.git_busy).then_some(Message::GitUnstage(path.clone())),
                        )
                        .into(),
                );
            } else {
                head_row.push(
                    widget::button::standard("Stage file")
                        .padding([4, 10])
                        .on_press_maybe((!self.git_busy).then_some(Message::GitStage(path.clone())))
                        .into(),
                );
                head_row.push(
                    widget::button::standard("Discard")
                        .padding([4, 10])
                        .on_press_maybe((!self.git_busy).then_some(Message::GitDiscardFile(
                            path.clone(),
                            self.git_mgr.selected_untracked,
                        )))
                        .into(),
                );
            }
            head_row.push(
                widget::button::standard("Open")
                    .padding([4, 10])
                    .on_press(Message::GitOpenFile(path.clone()))
                    .into(),
            );
        }
        let head = widget::container(
            widget::column(vec![
                widget::row(head_row)
                    .spacing(8)
                    .align_y(cosmic::iced::Alignment::Center)
                    .into(),
                widget::text(breadcrumb)
                    .size(12)
                    .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                    .into(),
            ])
            .spacing(3),
        )
        .padding([10, 14])
        .width(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.surface, 0.0, false)
        }));

        // --- Diff body ---
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        if self.git_mgr.diff_files.is_empty() {
            items.push(
                widget::container(widget::text(
                    "No diff to show — the file matches the index/HEAD, or nothing is selected yet.",
                ))
                .padding(14)
                .into(),
            );
        }
        let selected_staged = selected.as_ref().map(|(_, s)| *s);
        let mono = |text: String, colour: &'static str| {
            widget::text(text)
                .font(cosmic::iced::Font::MONOSPACE)
                .size(12)
                .class(cosmic::theme::Text::Color(hex_color(colour)))
        };
        let gutter = |no: Option<usize>| {
            widget::container(
                widget::text(no.map(|n| n.to_string()).unwrap_or_default())
                    .font(cosmic::iced::Font::MONOSPACE)
                    .size(11)
                    .class(cosmic::theme::Text::Color(hex_color(palette.muted_text))),
            )
            .width(Length::Fixed(42.0))
            .align_x(cosmic::iced::alignment::Horizontal::Right)
            .padding([0, 6, 0, 0])
        };
        for (fi, file) in self.git_mgr.diff_files.iter().enumerate() {
            if self.git_mgr.diff_files.len() > 1 {
                items.push(
                    widget::container(
                        widget::text(format!(
                            "{}  (+{} −{})",
                            file.display_path(),
                            file.additions(),
                            file.deletions()
                        ))
                        .size(13)
                        .class(cosmic::theme::Text::Color(hex_color(palette.accent_text))),
                    )
                    .padding([8, 14, 4, 14])
                    .width(Length::Fill)
                    .class(cosmic::theme::Container::custom(move |_theme| {
                        surface_style(palette, palette.surface, 0.0, false)
                    }))
                    .into(),
                );
            }
            if file.binary {
                items.push(
                    widget::container(widget::text("Binary file — no text diff."))
                        .padding(14)
                        .into(),
                );
                continue;
            }
            for (hi, hunk) in file.hunks.iter().enumerate() {
                let mut hunk_head: Vec<Element<'_, Message>> =
                    vec![mono(format!("… … {}", hunk.header), palette.secondary_text)
                        .width(Length::Fill)
                        .into()];
                if let Some(staged) = selected_staged {
                    if !self.git_mgr.selected_untracked {
                        if staged {
                            hunk_head.push(
                                widget::button::text("Unstage hunk")
                                    .padding([2, 6])
                                    .on_press_maybe(
                                        (!self.git_busy).then_some(Message::GitUnstageHunk(fi, hi)),
                                    )
                                    .into(),
                            );
                        } else {
                            hunk_head.push(
                                widget::button::text("Stage hunk")
                                    .padding([2, 6])
                                    .on_press_maybe(
                                        (!self.git_busy).then_some(Message::GitStageHunk(fi, hi)),
                                    )
                                    .into(),
                            );
                            hunk_head.push(
                                widget::button::text("Discard hunk")
                                    .padding([2, 6])
                                    .on_press_maybe(
                                        (!self.git_busy).then_some(Message::GitDiscardHunk(fi, hi)),
                                    )
                                    .into(),
                            );
                        }
                    }
                }
                items.push(
                    widget::container(
                        widget::row(hunk_head)
                            .spacing(4)
                            .align_y(cosmic::iced::Alignment::Center),
                    )
                    .padding([4, 8])
                    .width(Length::Fill)
                    .class(cosmic::theme::Container::custom(move |_theme| {
                        tint_style(palette, palette.accent, 0.12, 0.0)
                    }))
                    .into(),
                );
                match self.git_mgr.diff_mode() {
                    GitDiffMode::Unified => {
                        let numbers = git::unified_line_numbers(hunk);
                        for (line, (old_no, new_no)) in hunk.lines.iter().zip(numbers) {
                            let (colour, sign, tint) = match line.kind {
                                DiffLineKind::Add => {
                                    (palette.diff_add, "+", Some(palette.diff_add))
                                }
                                DiffLineKind::Remove => {
                                    (palette.diff_remove, "−", Some(palette.diff_remove))
                                }
                                DiffLineKind::Meta => (palette.diff_meta, " ", None),
                                DiffLineKind::Context => (palette.diff_context, " ", None),
                            };
                            let row = widget::row(vec![
                                gutter(old_no).into(),
                                gutter(new_no).into(),
                                widget::container(mono(sign.to_string(), colour))
                                    .width(Length::Fixed(20.0))
                                    .align_x(cosmic::iced::alignment::Horizontal::Center)
                                    .into(),
                                mono(line.content().to_string(), colour)
                                    .width(Length::Fill)
                                    .into(),
                            ])
                            .spacing(0)
                            .align_y(cosmic::iced::Alignment::Center);
                            items.push(
                                widget::container(row)
                                    .padding([1, 0])
                                    .width(Length::Fill)
                                    .class(cosmic::theme::Container::custom(
                                        move |_theme| match tint {
                                            Some(bg) => tint_style(palette, bg, 0.13, 0.0),
                                            None => {
                                                cosmic::iced::widget::container::Style::default()
                                            }
                                        },
                                    ))
                                    .into(),
                            );
                        }
                    }
                    GitDiffMode::Split => {
                        items.push(
                            widget::row(vec![
                                widget::container(self.caps_head("Original — HEAD"))
                                    .width(Length::FillPortion(1))
                                    .padding([6, 12])
                                    .into(),
                                widget::container(self.caps_head("Modified — Working Tree"))
                                    .width(Length::FillPortion(1))
                                    .padding([6, 12])
                                    .into(),
                            ])
                            .spacing(0)
                            .into(),
                        );
                        for (old_no, old, new_no, new) in git::split_hunk_numbered_rows(hunk) {
                            let half =
                                |no: Option<usize>,
                                 text: Option<String>,
                                 colour: &'static str,
                                 tint: Option<&'static str>| {
                                    let row = widget::row(vec![
                                        gutter(no).into(),
                                        mono(text.unwrap_or_default(), colour)
                                            .width(Length::Fill)
                                            .into(),
                                    ])
                                    .spacing(0)
                                    .align_y(cosmic::iced::Alignment::Center);
                                    widget::container(row)
                                        .padding([1, 0])
                                        .width(Length::FillPortion(1))
                                        .class(cosmic::theme::Container::custom(move |_theme| {
                                            match tint {
                                                Some(bg) => tint_style(palette, bg, 0.13, 0.0),
                                                None => {
                                                    cosmic::iced::widget::container::Style::default(
                                                    )
                                                }
                                            }
                                        }))
                                };
                            let old_tint = if old.is_some() && old != new {
                                Some(palette.diff_remove)
                            } else {
                                None
                            };
                            let new_tint = if new.is_some() && old != new {
                                Some(palette.diff_add)
                            } else {
                                None
                            };
                            let old_colour = if old_tint.is_some() {
                                palette.diff_remove
                            } else {
                                palette.diff_context
                            };
                            let new_colour = if new_tint.is_some() {
                                palette.diff_add
                            } else {
                                palette.diff_context
                            };
                            items.push(
                                widget::row(vec![
                                    half(old_no, old, old_colour, old_tint).into(),
                                    half(new_no, new, new_colour, new_tint).into(),
                                ])
                                .spacing(0)
                                .into(),
                            );
                        }
                    }
                }
            }
        }
        // Blame / file history under the diff (kept).
        if let Some(path) = &self.git_mgr.blame_path {
            items.push(
                widget::container(widget::text::heading(format!("Blame — {path}")))
                    .padding([10, 14, 4, 14])
                    .into(),
            );
            for line in self.git_mgr.blame.iter().take(200) {
                items.push(
                    widget::container(mono(
                        format!(
                            "{} {} {:>4} {}",
                            line.hash,
                            truncate_middle(&line.author, 16),
                            line.line_no,
                            line.text
                        ),
                        palette.diff_context,
                    ))
                    .padding([0, 14])
                    .into(),
                );
            }
        }
        if let Some(path) = &self.git_mgr.file_history_path {
            items.push(
                widget::container(widget::text::heading(format!("History — {path}")))
                    .padding([10, 14, 4, 14])
                    .into(),
            );
            for commit in &self.git_mgr.file_history {
                items.push(
                    widget::container(self.git_commit_row(commit))
                        .padding([0, 8])
                        .width(Length::Fill)
                        .into(),
                );
            }
        }

        // --- Diff foot (mockup): Blame / File history + hunk info.
        // Per-hunk stage/discard stay in each hunk header (the
        // mockup foot only ever shows one hunk; with several
        // hunks a foot button would be ambiguous).
        let hunk_total: usize = self.git_mgr.diff_files.iter().map(|f| f.hunks.len()).sum();
        let mut foot: Vec<Element<'_, Message>> = Vec::new();
        if let Some((path, _)) = &selected {
            foot.push(
                widget::button::standard("Blame")
                    .padding([4, 10])
                    .on_press_maybe((!self.git_busy).then_some(Message::GitBlame(path.clone())))
                    .into(),
            );
            foot.push(
                widget::button::standard("File history")
                    .padding([4, 10])
                    .on_press_maybe(
                        (!self.git_busy).then_some(Message::GitFileHistory(path.clone())),
                    )
                    .into(),
            );
        }
        foot.push(widget::text("").width(Length::Fill).into());
        if hunk_total > 0 {
            let first = self
                .git_mgr
                .diff_files
                .first()
                .and_then(|f| f.hunks.first())
                .map(|h| h.header.clone())
                .unwrap_or_default();
            foot.push(
                widget::text(format!(
                    "{} {} · {first}",
                    hunk_total,
                    plural(hunk_total, "hunk", "hunks")
                ))
                .size(12)
                .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                .into(),
            );
        }
        let foot = widget::container(
            widget::row(foot)
                .spacing(8)
                .align_y(cosmic::iced::Alignment::Center),
        )
        .padding([8, 14])
        .width(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.surface, 0.0, false)
        }));

        widget::column(vec![
            head.into(),
            self.divider(),
            widget::container(
                widget::scrollable(
                    widget::column(items)
                        .spacing(0)
                        .padding([0, 0, 12, 0])
                        .width(Length::Fill),
                )
                .height(Length::Fill)
                .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(move |_theme| {
                surface_style(palette, palette.background, 0.0, false)
            }))
            .into(),
            self.divider(),
            foot.into(),
        ])
        .spacing(0)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    /// History row, mockup style: graph dot, subject over
    /// author · date, short hash on the right. Click shows
    /// the commit diff.
    fn git_commit_row(&self, commit: &CommitInfo) -> Element<'_, Message> {
        let palette = self.palette();
        let is_head = commit.decorations.contains("HEAD");
        let dot = widget::container(
            widget::Space::new()
                .width(Length::Fixed(7.0))
                .height(Length::Fixed(7.0)),
        )
        .width(Length::Fixed(11.0))
        .height(Length::Fixed(11.0))
        .align_x(cosmic::iced::alignment::Horizontal::Center)
        .align_y(cosmic::iced::alignment::Vertical::Center)
        .class(cosmic::theme::Container::custom(move |_theme| {
            if is_head {
                surface_style(palette, palette.accent, 6.0, false)
            } else {
                tint_style(palette, palette.highlight, 0.55, 6.0)
            }
        }));
        let mut sub = format!("{} · {}", commit.author, commit.date);
        if !commit.decorations.is_empty() {
            sub.push_str(&format!("  [{}]", commit.decorations));
        }
        widget::button::custom(
            widget::row(vec![
                dot.into(),
                widget::column(vec![
                    widget::text(truncate_middle(&commit.subject, 44))
                        .size(13)
                        .into(),
                    widget::text(truncate_middle(&sub, 48))
                        .size(11)
                        .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                        .into(),
                ])
                .width(Length::Fill)
                .into(),
                widget::text(commit.short.clone())
                    .font(cosmic::iced::Font::MONOSPACE)
                    .size(11)
                    .class(cosmic::theme::Text::Color(hex_color(palette.highlight)))
                    .into(),
            ])
            .spacing(8)
            .align_y(cosmic::iced::Alignment::Center),
        )
        .class(cosmic::theme::Button::Text)
        .padding([5, 8])
        .on_press(Message::GitShowCommit(
            commit.hash.clone(),
            format!("{} {}", commit.short, commit.subject),
        ))
        .width(Length::Fill)
        .into()
    }

    fn git_right_section_head(&self, title: &str, first: bool) -> Vec<Element<'_, Message>> {
        let mut out: Vec<Element<'_, Message>> = Vec::new();
        if !first {
            out.push(self.divider());
        }
        out.push(
            widget::container(self.caps_head(title))
                .padding([12, 12, 6, 12])
                .width(Length::Fill)
                .into(),
        );
        out
    }

    /// Right column of the Diff tab (mockup: 292px panel):
    /// BRANCHES / HISTORY / STASHES / REMOTES & SYNC sections
    /// with caps heads and dividers. Branch delete/force live
    /// in the Branches & Tags tab (mockup right rows are
    /// checkout-only).
    fn git_right_view(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let (ahead, behind) = self
            .git_status
            .as_ref()
            .map(|s| (s.ahead, s.behind))
            .unwrap_or((0, 0));
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        items.extend(self.git_right_section_head("Branches", true));
        if self.git_mgr.branches.is_empty() {
            items.push(
                widget::container(widget::text("No branches yet."))
                    .padding([0, 12, 8, 12])
                    .into(),
            );
        }
        for branch in self.git_mgr.branches.iter().filter(|b| !b.remote) {
            items.push(self.git_branch_row(branch, false));
        }
        for branch in self.git_mgr.branches.iter().filter(|b| b.remote).take(8) {
            items.push(self.git_branch_row(branch, false));
        }
        items.push(
            widget::container(
                widget::button::text("+ New branch")
                    .padding([4, 8])
                    .on_press(Message::GitTabSelected(GitTab::Branches))
                    .width(Length::Fill),
            )
            .padding([2, 6, 10, 6])
            .width(Length::Fill)
            .into(),
        );

        items.extend(self.git_right_section_head("History", false));
        if self.git_mgr.log.is_empty() {
            items.push(
                widget::container(widget::text("No commits yet."))
                    .padding([0, 12, 8, 12])
                    .into(),
            );
        }
        for commit in self.git_mgr.log.iter().take(8) {
            items.push(
                widget::container(self.git_commit_row(commit))
                    .padding([0, 6])
                    .width(Length::Fill)
                    .into(),
            );
        }
        items.push(
            widget::container(
                widget::button::text("View full graph →")
                    .padding([4, 8])
                    .on_press(Message::GitTabSelected(GitTab::History))
                    .width(Length::Fill),
            )
            .padding([2, 6, 10, 6])
            .width(Length::Fill)
            .into(),
        );

        items.extend(self.git_right_section_head("Stashes", false));
        if self.git_mgr.stashes.is_empty() {
            items.push(
                widget::container(widget::text("No stashes."))
                    .padding([0, 12, 8, 12])
                    .into(),
            );
        }
        for stash in &self.git_mgr.stashes {
            items.push(self.git_stash_row(stash));
        }
        items.push(
            widget::container(
                widget::row(vec![
                    widget::text_input("Stash message", self.git_mgr.stash_message.as_str())
                        .on_input(Message::GitStashMessageChanged)
                        .width(Length::Fill)
                        .into(),
                    widget::button::standard("Stash changes…")
                        .padding([4, 10])
                        .on_press_maybe((!self.git_busy).then_some(Message::GitStashPush))
                        .into(),
                ])
                .spacing(6),
            )
            .padding([6, 12, 12, 12])
            .width(Length::Fill)
            .into(),
        );

        items.extend(self.git_right_section_head("Remotes & Sync", false));
        if self.git_mgr.remotes.is_empty() {
            items.push(
                widget::container(widget::text("No remotes — add one in the Remotes tab."))
                    .padding([0, 12, 8, 12])
                    .into(),
            );
        }
        for remote in &self.git_mgr.remotes {
            items.push(
                widget::container(
                    widget::row(vec![
                        widget::container(
                            widget::Space::new()
                                .width(Length::Fixed(7.0))
                                .height(Length::Fixed(7.0)),
                        )
                        .width(Length::Fixed(11.0))
                        .height(Length::Fixed(11.0))
                        .align_x(cosmic::iced::alignment::Horizontal::Center)
                        .align_y(cosmic::iced::alignment::Vertical::Center)
                        .class(cosmic::theme::Container::custom(move |_theme| {
                            surface_style(palette, palette.diff_add, 6.0, false)
                        }))
                        .into(),
                        widget::text(format!(
                            "{} · {}",
                            remote.name,
                            truncate_middle(&git::remote_slug(&remote.fetch_url), 30)
                        ))
                        .size(13)
                        .width(Length::Fill)
                        .into(),
                    ])
                    .spacing(8)
                    .align_y(cosmic::iced::Alignment::Center),
                )
                .padding([4, 12])
                .width(Length::Fill)
                .into(),
            );
        }
        items.push(
            widget::container(
                widget::row(vec![
                    widget::button::standard("Fetch")
                        .padding([4, 10])
                        .on_press_maybe((!self.git_busy).then_some(Message::GitFetch))
                        .width(Length::FillPortion(1))
                        .into(),
                    widget::button::standard(if behind > 0 {
                        format!("Pull ↓{behind}")
                    } else {
                        "Pull".to_string()
                    })
                    .padding([4, 10])
                    .on_press_maybe((!self.git_busy).then_some(Message::GitPull))
                    .width(Length::FillPortion(1))
                    .into(),
                    widget::button::suggested(if ahead > 0 {
                        format!("Push ↑{ahead}")
                    } else {
                        "Push".to_string()
                    })
                    .padding([4, 10])
                    .on_press_maybe((!self.git_busy).then_some(Message::GitPush))
                    .width(Length::FillPortion(1))
                    .into(),
                ])
                .spacing(6),
            )
            .padding([6, 12, 12, 12])
            .width(Length::Fill)
            .into(),
        );

        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(2)
                    .padding([0, 0, 12, 0])
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(292.0))
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.surface, 0.0, false)
        }))
        .into()
    }

    /// Branch row: current dot + name (click = checkout,
    /// remote creates tracking) + dim upstream/local/remote.
    /// `with_delete` adds Delete/Force (Branches tab only).
    fn git_branch_row(&self, branch: &Branch, with_delete: bool) -> Element<'_, Message> {
        let palette = self.palette();
        let current = branch.current;
        let dot = widget::container(
            widget::Space::new()
                .width(Length::Fixed(7.0))
                .height(Length::Fixed(7.0)),
        )
        .width(Length::Fixed(11.0))
        .height(Length::Fixed(11.0))
        .align_x(cosmic::iced::alignment::Horizontal::Center)
        .align_y(cosmic::iced::alignment::Vertical::Center)
        .class(cosmic::theme::Container::custom(move |_theme| {
            if current {
                surface_style(palette, palette.accent, 6.0, false)
            } else {
                cosmic::iced::widget::container::Style::default()
            }
        }));
        let meta = if let Some(up) = &branch.upstream {
            format!("→ {up}")
        } else if branch.remote {
            "remote".to_string()
        } else {
            "local".to_string()
        };
        let mut row_items: Vec<Element<'_, Message>> = vec![
            dot.into(),
            widget::button::text(truncate_middle(&branch.name, 30))
                .padding([4, 4])
                .on_press_maybe(
                    (!self.git_busy && !branch.current)
                        .then_some(Message::GitCheckout(branch.name.clone())),
                )
                .width(Length::Fill)
                .into(),
            widget::text(meta)
                .size(11)
                .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                .into(),
        ];
        if with_delete && !branch.remote && !branch.current {
            row_items.push(
                widget::button::text("Delete")
                    .padding([4, 6])
                    .on_press_maybe(
                        (!self.git_busy)
                            .then_some(Message::GitDeleteBranch(branch.name.clone(), false)),
                    )
                    .into(),
            );
            row_items.push(
                widget::button::text("Force")
                    .padding([4, 6])
                    .on_press_maybe(
                        (!self.git_busy)
                            .then_some(Message::GitDeleteBranch(branch.name.clone(), true)),
                    )
                    .into(),
            );
        }
        widget::container(
            widget::row(row_items)
                .spacing(6)
                .align_y(cosmic::iced::Alignment::Center),
        )
        .padding([2, 12])
        .width(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            if current {
                tint_style(palette, palette.accent, 0.14, 8.0)
            } else {
                cosmic::iced::widget::container::Style::default()
            }
        }))
        .into()
    }

    fn git_stash_row(&self, stash: &StashEntry) -> Element<'_, Message> {
        widget::container(
            widget::row(vec![
                widget::text(truncate_middle(
                    &format!("stash@{{{}}} — {}", stash.index, stash.message),
                    26,
                ))
                .size(13)
                .width(Length::Fill)
                .into(),
                widget::button::text("Pop")
                    .padding([4, 6])
                    .on_press_maybe((!self.git_busy).then_some(Message::GitStashPop(stash.index)))
                    .into(),
                widget::button::text("Apply")
                    .padding([4, 6])
                    .on_press_maybe((!self.git_busy).then_some(Message::GitStashApply(stash.index)))
                    .into(),
                widget::button::text("Drop")
                    .padding([4, 6])
                    .on_press_maybe((!self.git_busy).then_some(Message::GitStashDrop(stash.index)))
                    .into(),
            ])
            .spacing(4)
            .align_y(cosmic::iced::Alignment::Center),
        )
        .padding([2, 12])
        .width(Length::Fill)
        .into()
    }

    /// History tab: full log list; clicking a commit shows
    /// its diff beside it. A clean list with graph dots, not
    /// a drawn graph (mockup dots, native data).
    fn git_history_view(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let mut items: Vec<Element<'_, Message>> =
            vec![widget::container(self.caps_head("History"))
                .padding([12, 12, 6, 12])
                .width(Length::Fill)
                .into()];
        if self.git_mgr.log.is_empty() {
            items.push(
                widget::container(widget::text("No commits yet."))
                    .padding([0, 12, 8, 12])
                    .into(),
            );
        }
        for commit in &self.git_mgr.log {
            items.push(
                widget::container(self.git_commit_row(commit))
                    .padding([0, 6])
                    .width(Length::Fill)
                    .into(),
            );
        }
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(2)
                    .padding([0, 0, 12, 0])
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(380.0))
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.surface, 0.0, false)
        }))
        .into()
    }

    /// Branches & Tags tab: create, checkout, delete (confirm
    /// banner; force is its own explicit button), tags listed
    /// read-only.
    fn git_branches_view(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let mut items: Vec<Element<'_, Message>> = vec![widget::container(
            widget::row(vec![
                widget::text_input("New branch name", self.git_mgr.new_branch.as_str())
                    .on_input(Message::GitNewBranchChanged)
                    .on_submit(|_| Message::GitCreateBranch)
                    .width(Length::Fill)
                    .into(),
                widget::button::suggested("Create & checkout")
                    .on_press_maybe((!self.git_busy).then_some(Message::GitCreateBranch))
                    .into(),
            ])
            .spacing(8),
        )
        .padding([12, 14])
        .width(Length::Fill)
        .into()];
        if let Some(notice) = &self.git_notice {
            items.push(
                widget::container(
                    widget::text(notice.clone())
                        .class(cosmic::theme::Text::Color(hex_color(palette.highlight))),
                )
                .padding([0, 14, 8, 14])
                .into(),
            );
        }
        items.extend(self.git_section_head(
            "Local",
            self.git_mgr.branches.iter().filter(|b| !b.remote).count(),
            None,
        ));
        for branch in self.git_mgr.branches.iter().filter(|b| !b.remote) {
            items.push(self.git_branch_row(branch, true));
        }
        items.extend(self.git_section_head(
            "Remote",
            self.git_mgr.branches.iter().filter(|b| b.remote).count(),
            None,
        ));
        for branch in self.git_mgr.branches.iter().filter(|b| b.remote) {
            items.push(self.git_branch_row(branch, true));
        }
        items.extend(self.git_section_head("Tags (read-only)", self.git_mgr.tags.len(), None));
        if self.git_mgr.tags.is_empty() {
            items.push(
                widget::container(widget::text("No tags."))
                    .padding([0, 12, 8, 12])
                    .into(),
            );
        }
        let mut tag_row: Vec<Element<'_, Message>> = Vec::new();
        for tag in &self.git_mgr.tags {
            tag_row.push(self.pill(tag.clone(), palette.text, palette.surface_alt, 1.0));
        }
        if !tag_row.is_empty() {
            items.push(
                widget::container(widget::row(tag_row).spacing(6))
                    .padding([4, 12, 12, 12])
                    .width(Length::Fill)
                    .into(),
            );
        }
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(2)
                    .padding([0, 0, 12, 0])
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.background, 0.0, false)
        }))
        .into()
    }

    /// Remotes tab: list with fetch/push URLs, add, remove.
    fn git_remotes_view(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let mut items: Vec<Element<'_, Message>> = vec![widget::container(
            widget::row(vec![
                widget::text_input("Name (origin)", self.git_mgr.remote_name.as_str())
                    .on_input(Message::GitRemoteNameChanged)
                    .width(Length::FillPortion(1))
                    .into(),
                widget::text_input("URL", self.git_mgr.remote_url.as_str())
                    .on_input(Message::GitRemoteUrlChanged)
                    .width(Length::FillPortion(2))
                    .into(),
                widget::button::suggested("Add remote")
                    .on_press_maybe((!self.git_busy).then_some(Message::GitRemoteAdd))
                    .into(),
            ])
            .spacing(8),
        )
        .padding([12, 14])
        .width(Length::Fill)
        .into()];
        if let Some(notice) = &self.git_notice {
            items.push(
                widget::container(
                    widget::text(notice.clone())
                        .class(cosmic::theme::Text::Color(hex_color(palette.highlight))),
                )
                .padding([0, 14, 8, 14])
                .into(),
            );
        }
        items.extend(self.git_section_head("Remotes", self.git_mgr.remotes.len(), None));
        if self.git_mgr.remotes.is_empty() {
            items.push(
                widget::container(widget::text("No remotes configured."))
                    .padding([0, 12, 8, 12])
                    .into(),
            );
        }
        for remote in &self.git_mgr.remotes {
            items.push(
                widget::container(
                    widget::row(vec![
                        widget::container(
                            widget::Space::new()
                                .width(Length::Fixed(7.0))
                                .height(Length::Fixed(7.0)),
                        )
                        .width(Length::Fixed(11.0))
                        .height(Length::Fixed(11.0))
                        .align_x(cosmic::iced::alignment::Horizontal::Center)
                        .align_y(cosmic::iced::alignment::Vertical::Center)
                        .class(cosmic::theme::Container::custom(move |_theme| {
                            surface_style(palette, palette.diff_add, 6.0, false)
                        }))
                        .into(),
                        widget::column(vec![
                            widget::text(format!(
                                "{} · {}",
                                remote.name,
                                git::remote_slug(&remote.fetch_url)
                            ))
                            .size(13)
                            .into(),
                            widget::text(format!(
                                "fetch {} · push {}",
                                remote.fetch_url, remote.push_url
                            ))
                            .size(11)
                            .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
                            .into(),
                        ])
                        .width(Length::Fill)
                        .into(),
                        widget::button::standard("Remove")
                            .padding([4, 10])
                            .on_press_maybe(
                                (!self.git_busy)
                                    .then_some(Message::GitRemoteRemove(remote.name.clone())),
                            )
                            .into(),
                    ])
                    .spacing(8)
                    .align_y(cosmic::iced::Alignment::Center),
                )
                .padding([6, 14])
                .width(Length::Fill)
                .into(),
            );
            items.push(self.divider());
        }
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(2)
                    .padding([0, 0, 12, 0])
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.background, 0.0, false)
        }))
        .into()
    }

    /// Clone tab (mockup card): URL, destination,
    /// shallow/submodules, real `git clone` streamed to Git
    /// Output; on success the cloned project opens. Works
    /// with no project open.
    fn git_clone_view(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let mut card_items: Vec<Element<'_, Message>> = vec![
            widget::text::heading("Clone a repository").into(),
            self.caps_head("Repository URL"),
            widget::text_input(
                "https://github.com/you/project.git",
                self.git_mgr.clone_url.as_str(),
            )
            .on_input(Message::GitCloneUrlChanged)
            .width(Length::Fill)
            .into(),
            self.caps_head("Destination folder (empty = derive from the URL)"),
            widget::text_input("/home/you/project", self.git_mgr.clone_dest.as_str())
                .on_input(Message::GitCloneDestChanged)
                .width(Length::Fill)
                .into(),
            widget::row(vec![
                widget::checkbox(self.git_mgr.clone_shallow)
                    .on_toggle(Message::GitCloneShallowToggled)
                    .into(),
                widget::text("Shallow clone (--depth 1)").into(),
                widget::checkbox(self.git_mgr.clone_submodules)
                    .on_toggle(Message::GitCloneSubmodulesToggled)
                    .into(),
                widget::text("Recurse submodules").into(),
            ])
            .spacing(6)
            .align_y(cosmic::iced::Alignment::Center)
            .into(),
            widget::button::suggested(if self.git_busy {
                "Cloning…"
            } else {
                "Clone repository"
            })
            .on_press_maybe((!self.git_busy).then_some(Message::GitCloneStart))
            .into(),
            widget::text(
                "Progress streams to Git Output below. RustyIDE never prompts for or stores credentials — a private repo needs your git credential helper or SSH key already configured; without one, git's own error is shown.",
            )
            .size(12)
            .class(cosmic::theme::Text::Color(hex_color(palette.muted_text)))
            .into(),
        ];
        if let Some(notice) = &self.git_notice {
            card_items.push(
                widget::text(notice.clone())
                    .class(cosmic::theme::Text::Color(hex_color(palette.highlight)))
                    .into(),
            );
        }
        let card = widget::container(widget::column(card_items).spacing(10))
            .padding(16)
            .width(Length::Fixed(640.0))
            .class(cosmic::theme::Container::custom(move |_theme| {
                surface_style(palette, palette.surface, 12.0, true)
            }));
        widget::container(
            widget::scrollable(
                widget::column(vec![card.into()])
                    .spacing(8)
                    .padding(16)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.background, 0.0, false)
        }))
        .into()
    }

    /// Breadcrumbs above the editor (UI restyle round, mockup):
    /// `src > main.rs > fn main`. The path comes from the open
    /// file (project-relative); the function comes from the
    /// outline — the `fn` whose span contains the cursor line.
    /// When the function cannot be derived (file does not parse,
    /// cursor outside any fn), the path alone is shown, honestly.
    fn breadcrumbs_view(&self) -> Element<'_, Message> {
        let mut crumbs: Vec<String> = Vec::new();
        if let Some(path) = &self.editor_path {
            let rel = self
                .relative_display(path)
                .unwrap_or_else(|| path.display().to_string());
            crumbs.extend(rel.split('/').map(|s| s.to_string()));
        }
        let cursor_line = self.editor.cursor().position.line + 1;
        if let Some(f) = fn_at_line(&self.outline, cursor_line) {
            crumbs.push(format!("fn {}", f.name));
        }
        let label = if crumbs.is_empty() {
            "No file open".to_string()
        } else {
            crumbs.join(" › ")
        };
        // A long path used to wrap the old tab row onto two lines
        // (see normal.png): truncate it in the middle so the row
        // stays on one line.
        let palette = self.palette();
        widget::container(
            widget::text(truncate_middle(&label, 72))
                .size(12)
                .class(cosmic::theme::Text::Color(hex_color(palette.muted_text))),
        )
        .padding([8, 14])
        .width(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.background, 0.0, false)
        }))
        .into()
    }

    /// Status bar (UI restyle round, mockup): branch, error /
    /// warning counts from rust-analyzer diagnostics,
    /// rust-analyzer status, cursor Ln/Col, Spaces: N (the
    /// Settings tab width), UTF-8, language. Palette status
    /// colours (Pluto Dark: #232323 bar, live bits in Pluto
    /// blue — not a solid blue bar). A missing value is
    /// simply absent: no branch without a `.git`.
    fn status_bar_view(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let (errors, warnings) = self.diagnostic_counts();
        let mut left: Vec<Element<'_, Message>> = Vec::new();
        if let Some(project) = &self.project {
            if let Some(branch) = git_branch(&project.path) {
                // Branch + change count (backlog round 3): the
                // count comes from the Git panel's last status
                // snapshot, refreshed after every git operation,
                // save (panel visible) and project open.
                let changes = self
                    .git_status
                    .as_ref()
                    .map(|s| s.entries.len())
                    .unwrap_or(0);
                let mut label = format!("⎇ {branch}");
                if changes > 0 {
                    label.push_str(&format!(" ±{changes}"));
                }
                if let Some(st) = &self.git_status {
                    if st.ahead > 0 {
                        label.push_str(&format!(" ↑{}", st.ahead));
                    }
                    if st.behind > 0 {
                        label.push_str(&format!(" ↓{}", st.behind));
                    }
                    let conflicts = st.conflicts().len();
                    if conflicts > 0 {
                        label.push_str(&format!(" ⚠{conflicts}"));
                    }
                }
                left.push(
                    nowrap_text(label)
                        .class(cosmic::theme::Text::Color(hex_color(
                            self.palette().on_accent,
                        )))
                        .into(),
                );
            }
        }
        left.push(
            nowrap_text(format!("⊘ {errors}  ⚠ {warnings}",))
                .class(cosmic::theme::Text::Color(hex_color(
                    self.palette().on_accent,
                )))
                .into(),
        );
        let (lsp_label, _lsp_live) = match &self.lsp_status {
            LspStatus::NotStarted => ("rust-analyzer —", false),
            LspStatus::Starting => ("rust-analyzer …", false),
            LspStatus::Running => ("rust-analyzer ✓", true),
            LspStatus::NotFound => ("rust-analyzer not found", false),
            LspStatus::Failed(_) => ("rust-analyzer failed", false),
        };
        left.push(
            nowrap_text(lsp_label)
                .class(cosmic::theme::Text::Color(hex_color(
                    self.palette().on_accent,
                )))
                .into(),
        );
        let cursor = self.editor.cursor().position;
        let lang = match self
            .editor_path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
        {
            Some("rs") => "Rust".to_string(),
            Some("toml") => "TOML".to_string(),
            Some("json") => "JSON".to_string(),
            Some("md") => "Markdown".to_string(),
            Some("ron") => "RON".to_string(),
            Some(other) => other.to_string(),
            None => "—".to_string(),
        };
        // Same no-wrap / scroll treatment as the bottom tab
        // row (2026-12-14): left group scrolls horizontally
        // in the Fill space, right group (Ln/Col, Spaces,
        // UTF-8, language) stays pinned at the right edge in
        // the same order — placement unchanged, but a narrow
        // window scrolls instead of wrapping/clipping the
        // edge items. Spacing 16 -> 12 so it fits sooner.
        let left_scroll = widget::scrollable(
            widget::row(left)
                .spacing(12)
                .align_y(cosmic::iced::Alignment::Center),
        )
        .direction(thin_h_scrollbar())
        .width(Length::Fill);
        let mut row_items: Vec<Element<'_, Message>> = vec![left_scroll.into()];
        row_items
            .push(nowrap_text(format!("Ln {}, Col {}", cursor.line + 1, cursor.column + 1)).into());
        // Honest now (Settings round): the tab-width setting
        // exists and Tab really inserts this many spaces.
        row_items.push(nowrap_text(format!("Spaces: {}", self.settings.tab_width)).into());
        row_items.push(nowrap_text("UTF-8").into());
        row_items.push(nowrap_text(lang).into());
        widget::container(
            widget::row(row_items)
                .spacing(12)
                .align_y(cosmic::iced::Alignment::Center),
        )
        .padding([6, 8])
        .width(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            status_bar_style(palette)
        }))
        .into()
    }

    /// The v4 absolute canvas, as the designer shows it
    /// for a form tab: the Canvas plus its Delete / Generate-program
    /// buttons and the "Placing …" hint. The Absolute/Flex switch
    /// is the designer header's tab row now, not a mode row here
    /// (UI restyle round); the Flex canvas is `flex_design_view`
    /// in flex.rs, hosted by `designer_view` directly.
    fn design_view(&self) -> Element<'_, Message> {
        let canvas: Element<'_, Message> = match &self.form {
            Some(form) => widget::Canvas::new(FormCanvasData {
                form: form.clone(),
                selected: self.selected_control.clone(),
                selected_set: self.selection_ids(),
                guides: self.designer_guides.clone(),
                pending: self.toolbox_pending,
                palette: self.palette(),
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
            None => widget::text("No form open — open a .form.json from the Project Browser, or create a Graphical project.").into(),
        };
        let mut items: Vec<Element<'_, Message>> = vec![canvas];
        if self.form.is_some() {
            // Buttons on one row, the "Placing …" hint on its own
            // line below: the hint used to sit in the same row and
            // could push the row wider than the centre column after
            // a resize, overlapping the right panel.
            items.push(
                widget::row(vec![
                    widget::button::standard("Delete")
                        .on_press(Message::DeleteSelected)
                        .into(),
                    widget::button::standard("Duplicate")
                        .on_press(Message::DuplicateSelected)
                        .into(),
                    widget::button::standard("Copy")
                        .on_press(Message::CopySelected)
                        .into(),
                    widget::button::standard("Cut")
                        .on_press(Message::CutSelected)
                        .into(),
                    widget::button::standard("Paste")
                        .on_press(Message::PasteControls)
                        .into(),
                    widget::button::standard(
                        if self.selected_control().is_some_and(|c| c.locked) {
                            "Unlock"
                        } else {
                            "Lock"
                        },
                    )
                    .on_press(Message::ToggleLockSelected)
                    .into(),
                    widget::button::standard("Generate program → src/bin")
                        .on_press(Message::GenerateFormProgram)
                        .into(),
                ])
                .spacing(8)
                .into(),
            );
            // Z-order row (Tier 1): PageUp/PageDown and
            // Ctrl+PageUp/PageDown do the same from keys.
            items.push(
                widget::row(vec![
                    widget::text("Z-order:").into(),
                    widget::button::standard("Front")
                        .on_press(Message::ZOrderSelected(ZOrder::Front))
                        .into(),
                    widget::button::standard("Forward")
                        .on_press(Message::ZOrderSelected(ZOrder::Forward))
                        .into(),
                    widget::button::standard("Backward")
                        .on_press(Message::ZOrderSelected(ZOrder::Backward))
                        .into(),
                    widget::button::standard("Back")
                        .on_press(Message::ZOrderSelected(ZOrder::Back))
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

    /// The designer tab bar: one pill tab per opened
    /// `.form.json` (grid glyph + form name, real tabs — never
    /// the mockup's example names), the Flex tab, then "+"
    /// after the last tab opening the New window form / New
    /// dialog form menu. The same pill style as the main
    /// window's code tabs. Clicking a form tab loads that
    /// form (canvas, Properties, count and sync follow).
    fn designer_tab_bar(&self) -> Element<'_, Message> {
        let palette = self.palette();
        let glyph = |palette: ThemePalette| {
            widget::text("▦")
                .size(12)
                .class(cosmic::theme::Text::Color(hex_color(palette.accent_text)))
                .into()
        };
        let mut tabs: Vec<Element<'_, Message>> = Vec::new();
        for (i, path) in self.designer_form_tabs.iter().enumerate() {
            let active = self.designer_active == DesignerActive::Form(i);
            tabs.push(self.pill_tab(
                vec![
                    glyph(palette),
                    widget::text(truncate_middle(&form_tab_label(path), 20))
                        .size(13)
                        .into(),
                ],
                active,
                Message::DesignerTabSelected(DesignerActive::Form(i)),
                None,
            ));
        }
        tabs.push(self.pill_tab(
            vec![glyph(palette), widget::text("Flex").size(13).into()],
            self.designer_active == DesignerActive::Flex,
            Message::DesignerTabSelected(DesignerActive::Flex),
            None,
        ));
        let add = self.add_menu(
            "designer-add-menu",
            self.designer_add_menu_open,
            Message::ToggleDesignerAddMenu,
            Message::CloseDesignerAddMenu,
            vec![
                (
                    "▦",
                    "New window form",
                    Message::DesignerNewForm(NewFormKind::Window),
                ),
                (
                    "▭",
                    "New dialog form",
                    Message::DesignerNewForm(NewFormKind::Dialog),
                ),
            ],
        );
        self.pill_tab_bar(tabs, add)
    }

    /// The one designer header builder, two hosts (Erin,
    /// 2026-12-13). Docked: the whole pane's header row
    /// directly under the main title bar — "Designer" + tab
    /// bar + Undock button (clicking the undock area shows
    /// the designer in its own window), code tabs alone in
    /// the title bar above. Popped out: the window is
    /// client-decorated, so
    /// this `widget::header_bar()` IS the title bar — the
    /// form tabs and "+" sit in the title bar row itself,
    /// same row as the "Designer" heading and the window
    /// controls the header bar appends (minimise / maximise
    /// / close; close pops back in, never hides or quits).
    /// The pop-in button sits at the end, before those
    /// controls. Dragging the row moves the window,
    /// double-click toggles maximise. The WM/taskbar title
    /// stays "RustyIDE — Designer" (`DesignerWindowOpened`).
    fn designer_header(&self, placement: DesignerPlacement) -> Element<'_, Message> {
        match placement {
            DesignerPlacement::Docked => widget::container(
                widget::row(vec![
                    widget::text::heading("Designer").into(),
                    self.designer_tab_bar(),
                    widget::text("").width(Length::Fill).into(),
                    widget::button::standard("Undock")
                        .padding([4, 10])
                        .on_press(Message::ToggleDesignerWindow)
                        .into(),
                ])
                .spacing(14)
                .align_y(cosmic::iced::Alignment::Center),
            )
            .padding([8, 12, 0, 12])
            .width(Length::Fill)
            .into(),
            DesignerPlacement::PoppedOut => widget::header_bar()
                .focused(true)
                .start(widget::text::heading("Designer"))
                .start(self.designer_tab_bar())
                .end(
                    widget::button::standard("Pop in")
                        .padding([4, 10])
                        .on_press(Message::ToggleDesignerWindow),
                )
                .on_close(Message::DesignerWindowCloseRequested)
                .on_drag(Message::DesignerWindowDrag)
                .on_maximize(Message::DesignerWindowToggleMaximize)
                .on_minimize(Message::DesignerWindowMinimize)
                .on_double_click(Message::DesignerWindowToggleMaximize)
                .into(),
        }
    }

    /// The designer itself, docked whole pane or popped
    /// window: header (docked pane row / popped title bar),
    /// Toolbox left, canvas centre, Properties right,
    /// designer status bar. Fixed sides + Fill centre, same
    /// v4 rule as the main window, so maximise ->
    /// un-maximise cannot overlap the panels. Side columns
    /// are the same 230/260 in both hosts — the docked pane
    /// is a whole pane, not a squeezed split.
    fn designer_view(&self, placement: DesignerPlacement) -> Element<'_, Message> {
        let flex_active = self.designer_active == DesignerActive::Flex;
        let (left_width, right_width) = (SIDE_LEFT_WIDTH, SIDE_RIGHT_WIDTH);
        let tab_row = self.designer_header(placement);

        // Body: [toolbox | canvas | properties] in absolute mode,
        // [schema picker | flex canvas | flex inspector] in Flex.
        let (left, centre, right): (
            Element<'_, Message>,
            Element<'_, Message>,
            Element<'_, Message>,
        ) = if flex_active {
            (
                self.flex_left_view(left_width),
                flex_design_view(
                    self.flex_schema_choice,
                    &self.flex_schema,
                    self.flex_selected.as_deref(),
                    &self.flex_text_values,
                    &self.flex_toggle_values,
                    self.palette(),
                ),
                widget::container(flex_inspector_view(
                    &self.flex_schema,
                    self.flex_selected.as_deref(),
                ))
                .width(Length::Fixed(right_width))
                .height(Length::Fill)
                .into(),
            )
        } else {
            (
                self.toolbox_view(left_width),
                self.design_view(),
                self.properties_view(right_width),
            )
        };
        // View menu / Settings panel toggles: Toolbox and
        // Properties columns hide independently; canvas takes
        // the freed width.
        let mut body_items: Vec<Element<'_, Message>> = Vec::new();
        if self.settings.show_toolbox {
            body_items.push(left);
        }
        body_items.push(centre);
        if self.settings.show_properties {
            body_items.push(right);
        }
        let body = widget::row(body_items).spacing(0).height(Length::Fill);

        // Designer status bar: control count + sync state.
        let (count_label, sync_label) = if flex_active {
            let n = self.flex_schema.root.count_nodes();
            let sync = if self.flex_codegen_dirty {
                "Unsaved flex changes".to_string()
            } else if let Some((_, ui)) = self.flex_sync_paths() {
                format!(
                    "Synced with {}",
                    ui.file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default()
                )
            } else {
                "No project open".to_string()
            };
            (format!("{} {}", n, plural(n, "node", "nodes")), sync)
        } else {
            let n = self.form.as_ref().map(|f| f.controls.len()).unwrap_or(0);
            (
                format!("{} {}", n, plural(n, "control", "controls")),
                if self.form_dirty {
                    "● unsaved changes".to_string()
                } else {
                    "Form saved".to_string()
                },
            )
        };
        let palette = self.palette();
        let mut status_items: Vec<Element<'_, Message>> = vec![
            widget::text(count_label).into(),
            // Grid snap toggle where the state already showed
            // (Mockup Maker has it as a toggle button; the
            // same setting the View menu and Settings flip).
            widget::button::standard(if self.settings.designer_grid_snap {
                "Grid snap on"
            } else {
                "Grid snap off"
            })
            .padding([2, 8])
            .on_press(Message::SettingsGridSnapToggled(
                !self.settings.designer_grid_snap,
            ))
            .into(),
        ];
        // Flex undo/redo (Milestone 3) lives in the status
        // bar now (Erin, 2026-12-13) so the "+" stays last in
        // the tab bar. Disabled when the history has nothing
        // to undo/redo, via on_press_maybe — never a button
        // that looks real but does nothing. Ctrl+Z/Y still
        // works when the status bar is hidden in Settings.
        // Undo/redo for whichever designer is showing: flex
        // CommandHistory, or flat-form snapshots (one entry
        // per move/resize gesture).
        let (can_undo, can_redo, undo_msg, redo_msg) = if flex_active {
            (
                self.flex_history.can_undo(),
                self.flex_history.can_redo(),
                Message::FlexUndo,
                Message::FlexRedo,
            )
        } else {
            (
                self.can_form_undo(),
                self.can_form_redo(),
                Message::FormUndo,
                Message::FormRedo,
            )
        };
        status_items.push(
            widget::button::standard("Undo")
                .padding([2, 8])
                .on_press_maybe(can_undo.then_some(undo_msg))
                .into(),
        );
        status_items.push(
            widget::button::standard("Redo")
                .padding([2, 8])
                .on_press_maybe(can_redo.then_some(redo_msg))
                .into(),
        );
        status_items.push(widget::text("").width(Length::Fill).into());
        status_items.push(
            widget::text(sync_label)
                .class(cosmic::theme::Text::Color(
                    if self.flex_codegen_dirty || self.form_dirty {
                        hex_color(self.palette().highlight)
                    } else {
                        hex_color(self.palette().diff_add)
                    },
                ))
                .into(),
        );
        let status = widget::container(
            widget::row(status_items)
                .spacing(16)
                .align_y(cosmic::iced::Alignment::Center),
        )
        .padding(6)
        .width(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            designer_status_bar_style(palette)
        }));

        // The popped designer window bypasses libcosmic's
        // main-window template (`view_main`), which is what
        // paints the main window's dark background — without
        // this container the window renders transparent and
        // the desktop shows through (same trap as
        // rv64-emu-gui's display window). Docked, the same
        // container is the pane's own surface.
        // Docked, a divider separates the pane header from
        // the body. Popped out, the header is the title bar
        // itself — no in-content tab row, divider or second
        // heading under it (Erin, 2026-12-13).
        let mut column_items: Vec<Element<'_, Message>> = vec![tab_row];
        if placement == DesignerPlacement::Docked {
            column_items.push(self.divider());
        }
        column_items.push(body.into());
        if self.settings.show_status_bar {
            column_items.push(status.into());
        }
        widget::container(
            widget::column(column_items)
                .spacing(0)
                .padding(0)
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(designer_background_style))
        .into()
    }

    /// Flex-mode left column (UI restyle round): the schema
    /// picker — Empty / Login demo — plus the node count. The
    /// flex canvas has no toolbox (there is no placement in
    /// tree mode), so the left column holds the controls that
    /// do exist instead of an empty panel.
    fn flex_left_view(&self, width: f32) -> Element<'_, Message> {
        let palette = self.palette();
        let items: Vec<Element<'_, Message>> = vec![
            self.caps_head("Form"),
            widget::button::standard(if self.flex_schema_choice == FlexSchemaChoice::Empty {
                "Empty ✓"
            } else {
                "Empty"
            })
            .on_press(Message::FlexSchemaSelected(FlexSchemaChoice::Empty))
            .width(Length::Fill)
            .into(),
            widget::button::standard(if self.flex_schema_choice == FlexSchemaChoice::LoginDemo {
                "Login demo ✓"
            } else {
                "Login demo"
            })
            .on_press(Message::FlexSchemaSelected(FlexSchemaChoice::LoginDemo))
            .width(Length::Fill)
            .into(),
            widget::text(format!(
                "{} — {}",
                self.flex_schema.struct_name,
                plural(self.flex_schema.root.count_nodes(), "node", "nodes")
            ))
            .into(),
            widget::text(
                "Flex preview — real libcosmic widgets from the .form.ron tree schema (v5 M2)",
            )
            .into(),
        ];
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
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.surface, 0.0, false)
        }))
        .into()
    }

    /// Toolbox column for the designer (UI restyle round):
    /// the left panel in the mockup. Real buttons, not bare
    /// links: the one being placed is marked selected (accent
    /// state). Absolute mode only — the flex canvas has no
    /// placement, so it gets the schema picker instead.
    fn toolbox_view(&self, width: f32) -> Element<'_, Message> {
        let palette = self.palette();
        let mut items: Vec<Element<'_, Message>> =
            vec![widget::container(self.caps_head("Toolbox"))
                .padding([12, 12, 6, 12])
                .width(Length::Fill)
                .into()];
        // Nineteen controls, grouped Gambas-style under category
        // headers (`ControlKind::ALL` is in category order), each
        // with its glyph. The column scrolls, so no search
        // filter is needed at this count.
        let mut last_category = "";
        for kind in ControlKind::ALL {
            if kind.category() != last_category {
                last_category = kind.category();
                items.push(
                    widget::container(self.caps_head(last_category))
                        .padding([10, 12, 4, 12])
                        .width(Length::Fill)
                        .into(),
                );
            }
            let label = if self.toolbox_pending == Some(kind) {
                format!("{} {} ✓ placing", kind.glyph(), kind.label())
            } else {
                format!("{} {}", kind.glyph(), kind.label())
            };
            items.push(
                widget::button::standard(label)
                    .on_press(Message::ToolboxSelected(kind))
                    .width(Length::Fill)
                    .into(),
            );
        }
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(6)
                    .padding([0, 10, 12, 10])
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.surface, 0.0, false)
        }))
        .into()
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
        let mut column_items: Vec<Element<'_, Message>> = Vec::new();
        // Find bar (Edit > Find / Ctrl+F): query, n of m,
        // previous/next, case toggle, close. Matches are
        // selected in the editor (the pinned editor has no
        // match-highlight API — selection is the highlight).
        {
            // The container slot is always present (empty row
            // when closed): inserting the bar above the editor
            // would shift the editor's tree position and leave
            // stateless-state nodes after diff (tree regression
            // test caught exactly that).
            let palette = self.palette();
            let matches = self.current_find_matches();
            let count_label = if self.find_query.is_empty() {
                "Type to search".to_string()
            } else if matches.is_empty() {
                "No matches".to_string()
            } else {
                format!(
                    "{} of {}",
                    self.find_index.min(matches.len() - 1) + 1,
                    matches.len()
                )
            };
            let find_row: Element<'_, Message> = if self.find_open {
                widget::row(vec![
                    widget::text("Find").into(),
                    widget::text_input("Search current file", self.find_query.as_str())
                        .id(WidgetId::new(FIND_INPUT_ID))
                        .on_input(Message::FindChanged)
                        .width(Length::Fixed(240.0))
                        .into(),
                    widget::text(count_label).into(),
                    widget::button::text("↑")
                        .on_press_maybe((!matches.is_empty()).then_some(Message::FindPrevious))
                        .into(),
                    widget::button::text("↓")
                        .on_press_maybe((!matches.is_empty()).then_some(Message::FindNext))
                        .into(),
                    widget::checkbox(self.find_case_sensitive)
                        .on_toggle(Message::FindCaseToggled)
                        .into(),
                    widget::text("Case").into(),
                    widget::button::text("✕")
                        .on_press(Message::FindClose)
                        .into(),
                ])
                .spacing(8)
                .align_y(cosmic::iced::Alignment::Center)
                .into()
            } else {
                widget::row(Vec::<Element<'_, Message>>::new()).into()
            };
            column_items.push(
                widget::container(find_row)
                    .padding(if self.find_open { [6, 8] } else { [0, 0] })
                    .width(Length::Fill)
                    .class(cosmic::theme::Container::custom(move |_theme| {
                        surface_style(palette, palette.surface, 7.0, true)
                    }))
                    .into(),
            );
        }
        column_items.push(
            widget::TextEditor::new(&self.editor)
                .id(WidgetId::new(CODE_EDITOR_ID))
                // Context menu OFF, deliberately: pinned
                // libcosmic's TextEditor wrapper delegates id()
                // to the inner editor, so wrapper and inner tree
                // nodes both carry CODE_EDITOR_ID. The named-state
                // drain (take_all_named) stores both under one
                // name, the inner node is left State::None, and
                // layout panics "Downcast on stateless state" on
                // the second frame (Joel's startup panic,
                // 2026-12-13). With the menu off the wrapper
                // delegates tag/state/children to the inner
                // editor — one node, one id. Trade-off: no
                // right-click menu in the code editor; the SQL
                // editor keeps its menu (it has no id).
                .context_menu(false)
                .on_action(Message::EditorAction)
                .font(cosmic::iced::Font::MONOSPACE)
                .size(self.settings.editor_font_size)
                .wrapping(if self.settings.editor_word_wrap {
                    cosmic::iced::core::text::Wrapping::Word
                } else {
                    cosmic::iced::core::text::Wrapping::None
                })
                // Tab / Shift+Tab (Settings tab width): the
                // pinned editor binds neither by default, so
                // route them to our messages; every other key
                // keeps the editor's default binding.
                .key_binding(|key_press: EditorKeyPress| {
                    let is_tab = matches!(
                        key_press.key,
                        cosmic::iced::keyboard::Key::Named(cosmic::iced::keyboard::key::Named::Tab)
                    );
                    if is_tab && key_press.modifiers.shift() {
                        Some(EditorBinding::Custom(Message::EditorUnindent))
                    } else if is_tab {
                        Some(EditorBinding::Custom(Message::EditorTab))
                    } else {
                        EditorBinding::from_key_press(key_press)
                    }
                })
                .padding(8)
                .height(Length::Fill)
                .into(),
        );
        // Autocomplete panel (backlog round 1): a list under
        // the editor, not a cursor-anchored popup — the pinned
        // text editor exposes no cursor pixel position, so a
        // popup could not be placed under the caret. Up/Down
        // move, Enter inserts, Esc closes, click inserts.
        if self.completion_open {
            let visible = self.completion_visible_items();
            let mut rows: Vec<Element<'_, Message>> = vec![widget::row(vec![
                widget::text(format!(
                    "Autocomplete ({} items) — ↑↓ move · Enter insert · Esc close",
                    visible.len()
                ))
                .width(Length::Fill)
                .into(),
                widget::button::text("✕")
                    .on_press(Message::CompletionDismiss)
                    .into(),
            ])
            .spacing(8)
            .into()];
            for (i, item) in visible.iter().enumerate() {
                let detail = item
                    .detail
                    .as_ref()
                    .map(|d| format!(" — {d}"))
                    .unwrap_or_default();
                let label = format!(
                    "{} [{}] {}{}",
                    if i == self.completion_selected {
                        "▸"
                    } else {
                        " "
                    },
                    crate::lsp::completion_kind_label(item.kind.unwrap_or(0)),
                    item.label,
                    detail
                );
                let button: Element<'_, Message> = if i == self.completion_selected {
                    widget::button::standard(label)
                        .on_press(Message::CompletionAccept(i))
                        .width(Length::Fill)
                        .into()
                } else {
                    widget::button::text(label)
                        .on_press(Message::CompletionAccept(i))
                        .width(Length::Fill)
                        .into()
                };
                rows.push(button);
            }
            column_items.push(
                widget::scrollable(widget::column(rows).spacing(2))
                    .height(Length::Fixed(180.0))
                    .width(Length::Fill)
                    .into(),
            );
        }
        column_items.push(
            widget::row(vec![
                widget::text(status).into(),
                widget::button::standard("Add breakpoint at cursor line")
                    .on_press(Message::AddBreakpoint)
                    .into(),
            ])
            .spacing(8)
            .into(),
        );
        widget::column(column_items)
            .spacing(8)
            .height(Length::Fill)
            .into()
    }

    /// The header bar's centre title. Empty on purpose: the single
    /// "RustyIDE" lives in `header_start()`. (2026-12-08: the
    /// header used to show RustyIDE twice — this title in the
    /// centre and the heading on the left.)
    const HEADER_TITLE: &str = "";

    /// Menu roots in header_start, in mockup order. New/Open/
    /// Save header buttons retired into the File menu.
    fn header_menu_roots() -> [&'static str; 3] {
        ["File", "Edit", "View"]
    }

    /// Header-end buttons before the Run/Stop toggle. There
    /// is deliberately no Stop entry: the toggle button is
    /// the only Run/Stop control (Joel, menu round).
    fn header_end_items() -> [(&'static str, Message); 4] {
        [
            ("Build", Message::Build),
            ("Debug", Message::Debug),
            ("Package", Message::Package),
            ("Designer", Message::ToggleDesignerPane),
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

    /// Colour swatch row (Tier 1): Pluto palette first,
    /// then basics. Clicking sets the colour (hex field
    /// beside it stays for exact values); the current
    /// colour gets a white border.
    fn swatch_row<'a>(
        &'a self,
        label: &'a str,
        current: &str,
        on_pick: fn(String) -> Message,
    ) -> Element<'a, Message> {
        const SWATCHES: [&str; 12] = [
            "#2E2E2E", "#434343", "#FFFFFF", "#000000", "#3E88FF", "#A1C0EB", "#CF7DFF", "#4A4A4A",
            "#E5484D", "#30A46C", "#F5D90A", "#FF8A3D",
        ];
        let mut rows: Vec<Element<'_, Message>> = vec![widget::text(label).into()];
        let mut row: Vec<Element<'_, Message>> = Vec::new();
        for (i, hex) in SWATCHES.iter().enumerate() {
            let hex = *hex;
            if i == 6 {
                rows.push(widget::row(std::mem::take(&mut row)).spacing(3).into());
            }
            let selected = current.eq_ignore_ascii_case(hex);
            row.push(
                widget::button::custom(widget::text(""))
                    .class(cosmic::theme::Button::Custom {
                        active: Box::new(move |_f, _t| cosmic::widget::button::Style {
                            background: Some(cosmic::iced::Background::Color(hex_color(hex))),
                            border_color: hex_color(if selected { "#FFFFFF" } else { "#434343" }),
                            border_width: if selected { 2.0 } else { 1.0 },
                            border_radius: 4.0.into(),
                            ..Default::default()
                        }),
                        hovered: Box::new(move |_f, _t| cosmic::widget::button::Style {
                            background: Some(cosmic::iced::Background::Color(hex_color(hex))),
                            border_color: hex_color("#FFFFFF"),
                            border_width: 2.0,
                            border_radius: 4.0.into(),
                            ..Default::default()
                        }),
                        pressed: Box::new(move |_f, _t| cosmic::widget::button::Style {
                            background: Some(cosmic::iced::Background::Color(hex_color(hex))),
                            border_radius: 4.0.into(),
                            ..Default::default()
                        }),
                        disabled: Box::new(move |_t| cosmic::widget::button::Style {
                            background: Some(cosmic::iced::Background::Color(hex_color(hex))),
                            border_radius: 4.0.into(),
                            ..Default::default()
                        }),
                    })
                    .width(Length::Fixed(18.0))
                    .height(Length::Fixed(18.0))
                    .padding(0)
                    .on_press(on_pick(hex.to_string()))
                    .into(),
            );
        }
        rows.push(widget::row(row).spacing(3).into());
        widget::column(rows).spacing(3).into()
    }

    /// Hierarchy/control list (Tier 1): every control in
    /// z-order (1 = back, last = front), click selects —
    /// including hidden/overlapped controls the canvas
    /// cannot reach. 🔒 locked, ◌ hidden.
    fn hierarchy_items(&self) -> Vec<Element<'_, Message>> {
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        let Some(form) = &self.form else {
            return items;
        };
        items.push(self.caps_head("Controls (z-order)"));
        if form.controls.is_empty() {
            items.push(widget::text("No controls yet — place one from the Toolbox.").into());
            return items;
        }
        let selected = self.selection_ids();
        for (i, c) in form.controls.iter().enumerate() {
            let label = format!(
                "{}. {} · {}{}{}",
                i + 1,
                c.name,
                c.kind.label(),
                if c.locked { " 🔒" } else { "" },
                if c.visible { "" } else { " ◌ hidden" }
            );
            let button: Element<'_, Message> = if selected.contains(&c.id) {
                widget::button::standard(label)
                    .on_press(Message::CanvasSelect(Some(c.id.clone())))
                    .width(Length::Fill)
                    .into()
            } else {
                widget::button::text(label)
                    .on_press(Message::CanvasSelect(Some(c.id.clone())))
                    .width(Length::Fill)
                    .into()
            };
            items.push(button);
        }
        items
    }

    /// Menus section (Tier 2 menu editor, 2026-12-15): the
    /// form's menu bar, edited in place at the end of the
    /// Properties scroll — the least invasive home: no
    /// panel, window, tab or toolbox moved, and it is
    /// reachable whether or not a control is selected.
    /// Every row is live: label/shortcut typing (coalesced
    /// undo), ↑/↓ reorder, ✕ remove, separator/enabled/
    /// checkable toggles, + handler (✓ when the stub
    /// exists in src/main.rs, same check as Events).
    /// Validation warnings render under the section.
    fn menus_section(&self) -> Vec<Element<'_, Message>> {
        let mut items: Vec<Element<'_, Message>> = vec![self.caps_head("Menus")];
        let Some(form) = &self.form else {
            items.push(widget::text("Open a form to edit its menus.").into());
            return items;
        };
        if form.menus.is_empty() {
            items.push(
                widget::text(
                    "No menus yet. Add one — it appears in the generated program's header bar and under the canvas title strip.",
                )
                .into(),
            );
        }
        for (mi, menu) in form.menus.iter().enumerate() {
            items.push(
                widget::row(vec![
                    widget::text_input("Menu label", menu.label.clone())
                        .on_input(move |value| Message::MenuLabelChanged(mi, value))
                        .width(Length::Fill)
                        .into(),
                    menu_small_button("↑", Message::MenuMoveMenu(mi, -1)),
                    menu_small_button("↓", Message::MenuMoveMenu(mi, 1)),
                    menu_small_button("✕", Message::MenuRemoveMenu(mi)),
                ])
                .spacing(4)
                .into(),
            );
            for (ii, item) in menu.items.iter().enumerate() {
                items.extend(self.menu_item_rows(form, mi, ii, None, item));
                for (ci, child) in item.children.iter().enumerate() {
                    items.extend(self.menu_item_rows(form, mi, ii, Some(ci), child));
                }
            }
            items.push(
                widget::button::standard(format!("+ Item in {}", menu.label))
                    .on_press(Message::MenuAddItem(mi))
                    .width(Length::Fill)
                    .into(),
            );
        }
        items.push(
            widget::button::standard("+ Add menu")
                .on_press(Message::MenuAddMenu)
                .width(Length::Fill)
                .into(),
        );
        for warning in form.menu_warnings() {
            items.push(widget::text(format!("⚠ {warning}")).into());
        }
        items.push(
            widget::text(
                "Shortcut like Ctrl+O, Ctrl+Shift+S or F5. + handler adds its fn to src/main.rs; Run adds any missing. Submenus nest one level.",
            )
            .into(),
        );
        items
    }

    /// One menu item's editor rows (indented; submenu
    /// children indent further). Separators and submenu
    /// parents show what applies to them and nothing that
    /// would silently do nothing.
    fn menu_item_rows(
        &self,
        form: &Form,
        mi: usize,
        ii: usize,
        ci: Option<usize>,
        item: &rustide_core::MenuItem,
    ) -> Vec<Element<'_, Message>> {
        let indent = if ci.is_some() { 28 } else { 14 };
        let mut rows: Vec<Element<'_, Message>> = Vec::new();
        let label_cell: Element<'_, Message> = if item.separator {
            widget::text("— separator —").width(Length::Fill).into()
        } else {
            widget::text_input("Item label", item.label.clone())
                .on_input(move |value| Message::MenuItemLabelChanged(mi, ii, ci, value))
                .width(Length::Fill)
                .into()
        };
        rows.push(
            widget::row(vec![
                label_cell,
                menu_small_button("↑", Message::MenuMoveItem(mi, ii, ci, -1)),
                menu_small_button("↓", Message::MenuMoveItem(mi, ii, ci, 1)),
                menu_small_button("✕", Message::MenuRemoveItem(mi, ii, ci)),
            ])
            .spacing(4)
            .into(),
        );
        if item.separator {
            rows.push(
                widget::button::text("Make item")
                    .on_press(Message::MenuItemSeparatorToggled(mi, ii, ci))
                    .into(),
            );
        } else if item.is_submenu() {
            rows.push(
                widget::row(vec![
                    widget::text("Submenu — handlers live on its items.")
                        .width(Length::Fill)
                        .into(),
                    widget::button::text("+ Sub item")
                        .on_press(Message::MenuAddSubItem(mi, ii))
                        .into(),
                ])
                .spacing(4)
                .into(),
            );
        } else {
            let handler_name = codegen::menu_handler_name_for(form, mi, ii, ci);
            let exists = handler_name
                .as_deref()
                .map(|name| self.handler_exists(name))
                .unwrap_or(false);
            let mut row: Vec<Element<'_, Message>> = vec![
                widget::text_input("Ctrl+O", item.shortcut.clone())
                    .on_input(move |value| Message::MenuItemShortcutChanged(mi, ii, ci, value))
                    .width(Length::Fixed(84.0))
                    .into(),
                widget::button::text(if exists { "✓ handler" } else { "+ handler" })
                    .on_press(Message::MenuItemHandlerClicked(mi, ii, ci))
                    .into(),
                widget::button::text("— sep")
                    .on_press(Message::MenuItemSeparatorToggled(mi, ii, ci))
                    .into(),
            ];
            if ci.is_none() {
                row.push(
                    widget::button::text("+ Sub")
                        .on_press(Message::MenuAddSubItem(mi, ii))
                        .into(),
                );
            }
            rows.push(widget::row(row).spacing(4).into());
            let mut toggles: Vec<Element<'_, Message>> = vec![
                widget::checkbox(item.enabled)
                    .on_toggle(move |value| Message::MenuItemEnabledToggled(mi, ii, ci, value))
                    .into(),
                widget::text("Enabled").into(),
                widget::checkbox(item.checkable)
                    .on_toggle(move |value| Message::MenuItemCheckableToggled(mi, ii, ci, value))
                    .into(),
                widget::text("Checkable").into(),
            ];
            if item.checkable {
                toggles.push(
                    widget::checkbox(item.checked)
                        .on_toggle(move |value| Message::MenuItemCheckedToggled(mi, ii, ci, value))
                        .into(),
                );
                toggles.push(widget::text("Checked").into());
            }
            rows.push(widget::row(toggles).spacing(4).into());
        }
        vec![widget::container(widget::column(rows).spacing(4))
            .padding([0, 0, 0, indent])
            .width(Length::Fill)
            .into()]
    }

    /// Properties column for the designer (UI restyle
    /// round): the right panel in the mockup. The v4 Toolbox used
    /// to share this panel above the divider; it is the left
    /// panel now (`toolbox_view`), so the divider is gone — the
    /// panel edge is the separation. Absolute mode only; the
    /// flex inspector (`flex_inspector_view`) is hosted directly
    /// by `designer_view`.
    fn properties_view(&self, width: f32) -> Element<'_, Message> {
        let palette = self.palette();
        let mut items: Vec<Element<'_, Message>> =
            vec![widget::container(self.caps_head("Properties"))
                .padding([12, 12, 6, 12])
                .width(Length::Fill)
                .into()];
        match self.selected_control() {
            Some(control) => {
                if self.selected_controls.len() > 1 {
                    items.push(
                        widget::text(format!(
                            "{} selected — Properties edits the primary ({}, highlight border); drag moves the set, handles resize its box.",
                            self.selected_controls.len(),
                            control.name
                        ))
                        .into(),
                    );
                    // Tier 2 align/distribute/same-size, in
                    // its existing home (Properties, only
                    // while a multi-selection exists — no
                    // panel or window rearrangement). Locked
                    // members are skipped and the log says so.
                    let locked = self.movable_selection().1;
                    let op_button = |label: &'static str, op: LayoutOp| {
                        widget::button::standard(label)
                            .on_press(Message::DesignerLayoutOp(op))
                            .width(Length::Fill)
                            .into()
                    };
                    items.push(self.caps_head("Align selection"));
                    items.push(
                        widget::row(vec![
                            op_button("Left", LayoutOp::AlignLeft),
                            op_button("Centre", LayoutOp::AlignCentre),
                            op_button("Right", LayoutOp::AlignRight),
                        ])
                        .spacing(4)
                        .into(),
                    );
                    items.push(
                        widget::row(vec![
                            op_button("Top", LayoutOp::AlignTop),
                            op_button("Middle", LayoutOp::AlignMiddle),
                            op_button("Bottom", LayoutOp::AlignBottom),
                        ])
                        .spacing(4)
                        .into(),
                    );
                    items.push(self.caps_head("Distribute (3+)"));
                    items.push(
                        widget::row(vec![
                            op_button("Horizontal", LayoutOp::DistributeHorizontal),
                            op_button("Vertical", LayoutOp::DistributeVertical),
                        ])
                        .spacing(4)
                        .into(),
                    );
                    items.push(self.caps_head(&format!("Same size as {}", control.name)));
                    items.push(
                        widget::row(vec![
                            op_button("Width", LayoutOp::SameWidth),
                            op_button("Height", LayoutOp::SameHeight),
                            op_button("Both", LayoutOp::SameBoth),
                        ])
                        .spacing(4)
                        .into(),
                    );
                    if locked > 0 {
                        items.push(
                            widget::text(format!(
                                "{locked} locked {} — align/distribute/same-size skip locked; group drag leaves them put.",
                                if locked == 1 { "control" } else { "controls" }
                            ))
                            .into(),
                        );
                    }
                    items.push(
                        widget::text(
                            "Keys: Ctrl+Alt+L/C/R/T/M/B align, H/V distribute, W/E/S same width/height/both.",
                        )
                        .into(),
                    );
                }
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
                let text_label = match c.kind {
                    ControlKind::SearchBox => "Placeholder",
                    ControlKind::Frame => "Title",
                    ControlKind::ScrollArea => "Content",
                    ControlKind::Button
                    | ControlKind::CheckBox
                    | ControlKind::Toggler
                    | ControlKind::SpinBox => "Label",
                    _ => "Text",
                };
                items.push(self.prop_field(
                    text_label,
                    changed_text,
                    "",
                    c.text.clone(),
                    Message::PropTextChanged,
                ));
                if c.kind.has_items() {
                    items.push(self.prop_field(
                        if c.kind == ControlKind::Tabs {
                            "Page titles (| separated)"
                        } else {
                            "Items (| separated)"
                        },
                        c.items != defaults.items,
                        "One | Two | Three",
                        format_items(&c.items),
                        Message::PropItemsChanged,
                    ));
                }
                if c.kind == ControlKind::Tabs {
                    items.push(self.prop_field(
                        "Page texts (| separated)",
                        c.page_texts != defaults.page_texts,
                        "First page | Second page",
                        format_items(&c.page_texts),
                        Message::PropPageTextsChanged,
                    ));
                }
                if c.kind.has_value() {
                    items.push(self.prop_field(
                        if c.kind == ControlKind::ProgressBar {
                            "Value %"
                        } else {
                            "Value"
                        },
                        c.value != defaults.value,
                        "0",
                        format_number(c.value),
                        Message::PropValueChanged,
                    ));
                    if c.kind != ControlKind::ProgressBar {
                        items.push(self.prop_field(
                            "Min",
                            c.min != defaults.min,
                            "0",
                            format_number(c.min),
                            Message::PropMinChanged,
                        ));
                        items.push(self.prop_field(
                            "Max",
                            c.max != defaults.max,
                            "100",
                            format_number(c.max),
                            Message::PropMaxChanged,
                        ));
                    }
                    if c.kind == ControlKind::SpinBox {
                        items.push(self.prop_field(
                            "Step",
                            c.step != defaults.step,
                            "1",
                            format_number(c.step),
                            Message::PropStepChanged,
                        ));
                    }
                }
                if c.kind.has_selected() {
                    items.push(self.prop_field(
                        "Selected index (-1 = none)",
                        c.selected != defaults.selected,
                        "0",
                        c.selected.to_string(),
                        Message::PropSelectedChanged,
                    ));
                }
                if matches!(c.kind, ControlKind::CheckBox | ControlKind::Toggler) {
                    items.push(
                        widget::row(vec![
                            widget::text("Checked")
                                .font(self.bold_if(c.checked != defaults.checked))
                                .into(),
                            widget::checkbox(c.checked)
                                .on_toggle(Message::PropCheckedToggled)
                                .into(),
                        ])
                        .spacing(6)
                        .into(),
                    );
                }
                if c.kind == ControlKind::Image {
                    items.push(self.prop_field(
                        "Image path",
                        c.path != defaults.path,
                        "assets/icon.png",
                        c.path.clone(),
                        Message::PropPathChanged,
                    ));
                }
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
                items.push(self.swatch_row("Bg swatches", &c.bg, Message::PropSwatchBg));
                items.push(self.prop_field(
                    "Fg #",
                    c.fg != defaults.fg,
                    "#FFFFFF",
                    c.fg.clone(),
                    Message::PropFgChanged,
                ));
                items.push(self.swatch_row("Fg swatches", &c.fg, Message::PropSwatchFg));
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
                        widget::text("Locked 🔒").into(),
                        widget::checkbox(c.locked)
                            .on_toggle(|_| Message::ToggleLockSelected)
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
                // Events list (Tier 1): per-kind events,
                // ✓ when the handler already exists in
                // src/main.rs, click inserts/jumps to stub.
                items.push(self.caps_head("Events"));
                for event in c.kind.events() {
                    let fn_name = codegen::stub_fn_name_for(&c, event);
                    let exists = self.handler_exists(&fn_name);
                    items.push(
                        widget::button::text(format!(
                            "{} {} — {}",
                            if exists { "✓" } else { "+" },
                            event,
                            if exists { "handler" } else { "add handler" }
                        ))
                        .on_press(Message::PropEventClicked(event.to_string()))
                        .width(Length::Fill)
                        .into(),
                    );
                }
                items.push(widget::text("Double-click = default event.").into());
            }
            None => {
                // Form properties (Tier 1): nothing selected
                // edits the form itself — W/H/title/bg were
                // uneditable in the IDE before.
                if let Some(form) = &self.form {
                    let form = form.clone();
                    items.push(self.caps_head("Form"));
                    items.push(
                        widget::text(format!(
                            "{} — {}",
                            form.name,
                            plural(form.controls.len(), "control", "controls")
                        ))
                        .into(),
                    );
                    items.push(self.prop_field(
                        "Title",
                        !form.title.is_empty(),
                        "Window title",
                        form.title.clone(),
                        Message::FormTitleChanged,
                    ));
                    items.push(self.prop_field(
                        "Form W",
                        false,
                        "640",
                        form.width.to_string(),
                        Message::FormWChanged,
                    ));
                    items.push(self.prop_field(
                        "Form H",
                        false,
                        "480",
                        form.height.to_string(),
                        Message::FormHChanged,
                    ));
                    items.push(self.prop_field(
                        "Form Bg # (empty = theme)",
                        !form.bg.is_empty(),
                        "#2E2E2E",
                        form.bg.clone(),
                        Message::FormBgChanged,
                    ));
                    items.push(self.swatch_row(
                        "Form Bg swatches",
                        &form.bg,
                        Message::FormSwatchBg,
                    ));
                    items
                        .push(widget::text("Click a control to edit it; Esc returns here. Ctrl-click adds/removes from the selection; drag empty canvas to lasso (Ctrl-drag adds).").into());
                } else {
                    items.push(
                        widget::text("No control selected — click one on the canvas.").into(),
                    );
                }
            }
        }
        items.extend(self.hierarchy_items());
        items.extend(self.menus_section());
        // Right panel: fixed 260px (see `middle_row_widths`),
        // scrolling vertically only. The scrollable and its column
        // are Fill width so every field is exactly panel width —
        // nothing in here can force the panel wider than 260px.
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(8)
                    .padding([0, 12, 12, 12])
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.surface, 0.0, false)
        }))
        .into()
    }

    fn bottom_view(&self) -> Element<'_, Message> {
        // Underline tabs (interface mockup: Problems/Terminal/
        // Output; native keeps its real tabs, same look).
        let palette = self.palette();
        let tab = |label: String, t: BottomTab| {
            self.underline_tab(label, self.bottom_tab == t, Message::BottomTabSelected(t))
        };
        // Tab row (2026-12-14, placement exactly as Erin
        // affirmed it): the seven tabs keep their order on
        // the left inside a horizontal scroll area that takes
        // the Fill space, Clear terminal / Errors only stay
        // pinned at the right in the same order. Labels never
        // wrap (`underline_tab`), spacing 14 -> 8 and the
        // buttons' padding is tighter, so the counts stay
        // readable at ~880px; narrower than that the tabs
        // scroll (thin scrollbar / Shift+wheel) instead of
        // squeezing, wrapping or clipping.
        let tab_scroll = widget::scrollable(
            widget::row(vec![
                tab("Terminal".to_string(), BottomTab::Console),
                tab(format!("Tasks ({})", self.tasks.len()), BottomTab::Tasks),
                tab(
                    format!("Breakpoints ({})", self.breakpoints.len()),
                    BottomTab::Breakpoints,
                ),
                tab(
                    format!("Problems ({})", self.lsp_diagnostics.len()),
                    BottomTab::Diagnostics,
                ),
                tab(
                    if matches!(self.dap_status, DapStatus::Paused { .. }) {
                        "Debug — paused".to_string()
                    } else {
                        "Debug".to_string()
                    },
                    BottomTab::Debug,
                ),
                tab(
                    if self.profile_running {
                        "Profile — sampling…".to_string()
                    } else {
                        "Profile".to_string()
                    },
                    BottomTab::Profile,
                ),
                tab(
                    format!(
                        "Translations ({})",
                        self.i18n_catalog.current_entries().count()
                    ),
                    BottomTab::Translations,
                ),
            ])
            .spacing(8)
            .align_y(cosmic::iced::Alignment::Center),
        )
        .direction(thin_h_scrollbar())
        .width(Length::Fill);
        let tabs = widget::container(
            widget::row(vec![
                tab_scroll.into(),
                widget::button::custom(nowrap_text("Clear terminal"))
                    .class(cosmic::theme::Button::Text)
                    .padding([6, 6])
                    .on_press(Message::ClearConsole)
                    .into(),
                widget::button::custom(nowrap_text(if self.console_errors_only {
                    "Errors only ✓"
                } else {
                    "Errors only"
                }))
                .class(cosmic::theme::Button::Text)
                .padding([6, 6])
                .on_press(Message::ConsoleErrorsOnlyToggled(!self.console_errors_only))
                .into(),
            ])
            .spacing(8)
            .align_y(cosmic::iced::Alignment::Center),
        )
        .padding([6, 12, 0, 12])
        .width(Length::Fill);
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
                    widget::text("(terminal output from Build / Run appears here)").into()
                } else {
                    let mut items: Vec<Element<'_, Message>> = Vec::new();
                    for line in visible {
                        let row: Element<'_, Message> = match &line.location {
                            Some((file, l, c)) => {
                                let (file, l, c) = (file.clone(), *l, *c);
                                widget::row(vec![
                                    widget::text(line.text.clone())
                                        .font(cosmic::iced::Font::MONOSPACE)
                                        .size(self.settings.editor_font_size)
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
                                .size(self.settings.editor_font_size)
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
                    "Breakpoints — Debug in the header builds and runs under gdb; execution stops here. Click a breakpoint to remove it.",
                )
                .into()];
                let sorted: Vec<_> = self.breakpoints.items.iter().cloned().collect();
                for (idx, bp) in sorted.iter().enumerate() {
                    let (file, line) = (bp.file.clone(), bp.line);
                    items.push(
                        widget::row(vec![
                            widget::button::text(format!("{}:{}", bp.file, bp.line))
                                .on_press(Message::RemoveBreakpoint(idx))
                                .into(),
                            widget::button::text("Jump")
                                .on_press(Message::JumpToLocation {
                                    file: PathBuf::from(file),
                                    line,
                                    col: 1,
                                })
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
            BottomTab::Debug => {
                // Backlog round 2: the debugger — session
                // status, step controls (disabled unless they
                // apply, via `on_press_maybe` — never a button
                // that looks live but does nothing), the call
                // stack, and the watches for the selected frame.
                let status = match &self.dap_status {
                    DapStatus::NotStarted => "Not debugging. Debug (header) builds the project and runs it under gdb; execution stops at your breakpoints.".to_string(),
                    DapStatus::Starting => "Starting gdb…".to_string(),
                    DapStatus::Running => format!(
                        "Running{} — Pause, or wait for a breakpoint.",
                        self.dap_program
                            .as_ref()
                            .map(|p| format!(" {}", p.display()))
                            .unwrap_or_default()
                    ),
                    DapStatus::Paused { thread_id } => match &self.dap_hit {
                        Some((file, line)) => format!(
                            "Paused at {}:{} (thread {thread_id}).",
                            file.display(),
                            line
                        ),
                        None => format!("Paused (thread {thread_id})."),
                    },
                    DapStatus::NotFound => {
                        "gdb not found — install it (`sudo apt install gdb` on Debian/Ubuntu) for debugging.".to_string()
                    }
                    DapStatus::Failed(e) => format!("Debugger failed: {e}"),
                };
                let paused = matches!(self.dap_status, DapStatus::Paused { .. });
                let running = matches!(self.dap_status, DapStatus::Running);
                let active = self.dap_status.is_active();
                let mut items: Vec<Element<'_, Message>> = vec![widget::text(status).into()];
                items.push(
                    widget::row(vec![
                        widget::button::text("Continue (F5)")
                            .on_press_maybe(paused.then_some(Message::DebugContinue))
                            .into(),
                        widget::button::text("Step Over (F10)")
                            .on_press_maybe(paused.then_some(Message::DebugStepOver))
                            .into(),
                        widget::button::text("Step Into (F11)")
                            .on_press_maybe(paused.then_some(Message::DebugStepInto))
                            .into(),
                        widget::button::text("Step Out (Shift+F11)")
                            .on_press_maybe(paused.then_some(Message::DebugStepOut))
                            .into(),
                        widget::button::text("Pause")
                            .on_press_maybe(running.then_some(Message::DebugPause))
                            .into(),
                        // No Stop button here: the header
                        // Run/Stop toggle (red while debugging)
                        // ends the session (Joel, menu round).
                        widget::text(if active {
                            "■ Stop in the header ends the session"
                        } else {
                            ""
                        })
                        .into(),
                    ])
                    .spacing(8)
                    .into(),
                );
                // Call stack: click a frame to select it (its
                // scopes reload) and jump the editor there.
                if !self.dap_frames.is_empty() {
                    items.push(widget::text("Call stack:").into());
                    for (i, frame) in self.dap_frames.iter().enumerate() {
                        let loc = match &frame.source_path {
                            Some(p) => format!("{}:{}", p.display(), frame.line),
                            None => "(no source)".to_string(),
                        };
                        let label = format!(
                            "{} {} — {}",
                            if i == self.dap_selected_frame {
                                "▸"
                            } else {
                                " "
                            },
                            frame.name,
                            loc
                        );
                        let button: Element<'_, Message> = if i == self.dap_selected_frame {
                            widget::button::standard(label)
                                .on_press(Message::DebugFrameSelected(i))
                                .width(Length::Fill)
                                .into()
                        } else {
                            widget::button::text(label)
                                .on_press(Message::DebugFrameSelected(i))
                                .width(Length::Fill)
                                .into()
                        };
                        items.push(button);
                    }
                }
                // Watches: locals of the selected frame, grouped
                // by scope. Nested values show as-is (no
                // expansion this round).
                if !self.dap_watch.is_empty() {
                    items.push(widget::text("Variables:").into());
                    for (scope, vars) in &self.dap_watch {
                        items.push(widget::text(format!("{scope}:")).into());
                        for v in vars {
                            let ty = v
                                .type_name
                                .as_ref()
                                .map(|t| format!(" ({t})"))
                                .unwrap_or_default();
                            items.push(
                                widget::text(format!("  {} = {}{}", v.name, v.value, ty))
                                    .font(cosmic::iced::Font::MONOSPACE)
                                    .into(),
                            );
                        }
                    }
                } else if paused {
                    items.push(widget::text("(no variables in this frame)").into());
                }
                widget::scrollable(widget::column(items).spacing(4))
                    .height(Length::Fill)
                    .width(Length::Fill)
                    .into()
            }
            BottomTab::Profile => {
                // Backlog round 5: the profiler — build release
                // with debug info, run under gdb sampling every
                // thread's stack, rank the hot spots by self
                // time. The button lives here, not in the
                // header (9 items already crowd the file tabs).
                let status = if self.profile_running {
                    format!(
                        "Sampling… {} thread-samples so far. Stop ends the program \
                         and shows the hot spots collected.",
                        self.profile_samples_live
                    )
                } else if self.profile_build_pending {
                    "Building release with debug info… (output in the Terminal)".to_string()
                } else if let Some(notice) = &self.profile_notice {
                    notice.clone()
                } else if self.profile_report.is_some() {
                    "Last profile below — percentages are sampling estimates. \
                     Profile again to replace it."
                        .to_string()
                } else {
                    "Profile builds the project (release + debug info) and runs it \
                     under gdb, sampling every thread's stack many times a second. \
                     The program's stdin is not forwarded; Stop ends it and shows \
                     the hot spots so far."
                        .to_string()
                };
                let can_start = !self.profile_running
                    && !self.profile_build_pending
                    && !self.dap_status.is_active()
                    && self.running.is_none();
                let mut items: Vec<Element<'_, Message>> = vec![widget::text(status).into()];
                items.push(
                    widget::row(vec![
                        widget::button::suggested("Build & profile")
                            .on_press_maybe(can_start.then_some(Message::ProfileStart))
                            .into(),
                        // No separate Stop: the header Run/Stop
                        // toggle (red while profiling) stops and
                        // shows the results (Joel, menu round).
                        widget::text(if self.profile_running {
                            "■ Stop in the header ends it & shows results"
                        } else {
                            ""
                        })
                        .into(),
                    ])
                    .spacing(8)
                    .into(),
                );
                if let Some(report) = &self.profile_report {
                    let ended = if report.stopped_early {
                        "stopped early (program killed)".to_string()
                    } else if let Some(signal) = &report.ended_by_signal {
                        format!("ended by {signal}")
                    } else if let Some(code) = report.exit_code {
                        format!("exit {code}")
                    } else {
                        "finished".to_string()
                    };
                    items.push(
                        widget::text(format!(
                            "{} thread-samples in {} rounds over {:.1}s — {}. \
                             Self = innermost frame, Total = anywhere in the stack. \
                             Click a row to jump to its source.",
                            report.total_samples,
                            report.rounds,
                            report.duration.as_secs_f64(),
                            ended
                        ))
                        .into(),
                    );
                    if let Some(note) = &report.note {
                        items.push(widget::text(note.clone()).into());
                    }
                    if report.hot_spots.is_empty() {
                        items.push(
                            widget::text(
                                "No samples — the program exited before it could be sampled.",
                            )
                            .into(),
                        );
                    }
                    const PROFILE_ROWS_SHOWN: usize = 50;
                    for spot in report.hot_spots.iter().take(PROFILE_ROWS_SHOWN) {
                        // Pluto-blue self-time bar, scaled to the
                        // row's percentage (100% = 160px).
                        let bar_width = (spot.self_pct as f32 * 1.6).clamp(0.0, 160.0);
                        let loc = match (&spot.file, spot.line) {
                            (Some(file), Some(line)) => {
                                format!(" — {}:{}", file.display(), line)
                            }
                            (Some(file), None) => format!(" — {}", file.display()),
                            _ => String::new(),
                        };
                        let label = format!(
                            "{:5.1}% self · {:5.1}% total  {}{}",
                            spot.self_pct, spot.total_pct, spot.func, loc
                        );
                        let row_label: Element<'_, Message> = match (&spot.file, spot.line) {
                            (Some(file), Some(line)) => widget::button::text(label)
                                .on_press(Message::JumpToLocation {
                                    file: file.clone(),
                                    line: line as usize,
                                    col: 1,
                                })
                                .width(Length::Fill)
                                .into(),
                            _ => widget::text(label).width(Length::Fill).into(),
                        };
                        items.push(
                            widget::row(vec![
                                widget::container(widget::text(""))
                                    .width(Length::Fixed(bar_width))
                                    .height(Length::Fixed(10.0))
                                    .class(cosmic::theme::Container::custom({
                                        let palette = self.palette();
                                        move |_theme| profile_bar_style(palette)
                                    }))
                                    .into(),
                                row_label,
                            ])
                            .spacing(8)
                            .into(),
                        );
                    }
                    if report.hot_spots.len() > PROFILE_ROWS_SHOWN {
                        items.push(
                            widget::text(format!(
                                "…and {} more functions below the top {}.",
                                report.hot_spots.len() - PROFILE_ROWS_SHOWN,
                                PROFILE_ROWS_SHOWN
                            ))
                            .into(),
                        );
                    }
                }
                widget::scrollable(widget::column(items).spacing(4))
                    .height(Length::Fill)
                    .width(Length::Fill)
                    .into()
            }
            BottomTab::Translations => {
                // Backlog round 7: the translation table.
                // Source strings come from form texts
                // (forms/*.form.json + *.form.ron) and
                // tr!("…")/t!("…") literals in src/ — unmarked
                // literals are never collected. One editable
                // column per language; untranslated cells are
                // marked in Pluto purple (#CF7DFF); obsolete
                // rows (string vanished) sit at the bottom,
                // kept with their translations.
                let mut items: Vec<Element<'_, Message>> = Vec::new();
                if self.project.is_none() {
                    items.push(
                        widget::text(
                            "No project open — create or open a project first. \
                             Translations live in the project's i18n/translations.ron.",
                        )
                        .into(),
                    );
                } else {
                    if let Some(error) = &self.i18n_error {
                        items.push(
                            widget::text(error.clone())
                                .class(cosmic::theme::Text::Color(hex_color(
                                    self.palette().highlight,
                                )))
                                .into(),
                        );
                    }
                    if let Some(notice) = &self.i18n_notice {
                        items.push(widget::text(notice.clone()).into());
                    }
                    if self.i18n_dirty {
                        items.push(
                            widget::text("Unsaved changes — Save translations to keep them.")
                                .class(cosmic::theme::Text::Color(hex_color(
                                    self.palette().highlight,
                                )))
                                .into(),
                        );
                    }
                    items.push(
                        widget::row(vec![
                            widget::button::text("Rescan")
                                .on_press(Message::TranslationsRescan)
                                .into(),
                            widget::button::suggested("Save translations")
                                .on_press(Message::TranslationsSave)
                                .into(),
                            widget::button::text("Generate i18n module")
                                .on_press(Message::TranslationsGenerate)
                                .into(),
                            widget::text_input("es", self.i18n_new_language.as_str())
                                .on_input(Message::TranslationsNewLanguageChanged)
                                .on_submit(|_| Message::TranslationsAddLanguage)
                                .width(Length::Fixed(90.0))
                                .into(),
                            widget::button::text("Add language")
                                .on_press(Message::TranslationsAddLanguage)
                                .into(),
                        ])
                        .spacing(8)
                        .into(),
                    );
                    let languages = self.i18n_catalog.languages.clone();
                    if self.i18n_catalog.entries.is_empty() {
                        items.push(
                            widget::text(
                                "No translatable strings found. Looked in forms/ \
                                 (*.form.json control texts, *.form.ron titles/labels) \
                                 and src/**/*.rs for tr!(\"…\") / t!(\"…\") literals — \
                                 unmarked string literals are not collected.",
                            )
                            .into(),
                        );
                    } else if languages.is_empty() {
                        items.push(
                            widget::text(
                                "Add a language above (e.g. es, de, pt-BR) to start \
                                 translating. Save keeps the table in \
                                 i18n/translations.ron; Generate writes src/i18n.rs.",
                            )
                            .into(),
                        );
                    } else {
                        let summary: Vec<String> = languages
                            .iter()
                            .map(|lang| {
                                format!(
                                    "{lang}: {} untranslated",
                                    self.i18n_catalog.untranslated_count(lang)
                                )
                            })
                            .collect();
                        items.push(widget::text(summary.join(" · ")).into());
                    }
                    // Header row: Source | one column per language.
                    if !self.i18n_catalog.entries.is_empty() {
                        let mut header: Vec<Element<'_, Message>> =
                            vec![widget::text::heading("Source")
                                .width(Length::FillPortion(2))
                                .into()];
                        for lang in &languages {
                            header.push(
                                widget::text::heading(lang.clone())
                                    .width(Length::FillPortion(2))
                                    .into(),
                            );
                        }
                        items.push(widget::row(header).spacing(8).into());
                    }
                    const TRANSLATION_ROWS_SHOWN: usize = 200;
                    let total_rows = self.i18n_catalog.entries.len();
                    for entry in self
                        .i18n_catalog
                        .entries
                        .iter()
                        .take(TRANSLATION_ROWS_SHOWN)
                    {
                        let mut cells: Vec<Element<'_, Message>> = Vec::new();
                        let source_label = if entry.obsolete {
                            format!("{} (obsolete)", entry.source)
                        } else {
                            entry.source.clone()
                        };
                        let locations = entry.locations.join(", ");
                        cells.push(
                            widget::column(vec![
                                widget::text(source_label).into(),
                                widget::text(locations).size(11).into(),
                            ])
                            .spacing(1)
                            .width(Length::FillPortion(2))
                            .into(),
                        );
                        for lang in &languages {
                            let value = entry.translations.get(lang).cloned().unwrap_or_default();
                            let untranslated = value.trim().is_empty() && !entry.obsolete;
                            let (source, lang_owned) = (entry.source.clone(), lang.clone());
                            let input = widget::text_input(
                                if untranslated { "● untranslated" } else { "" },
                                value,
                            )
                            .on_input(move |v| {
                                Message::TranslationChanged(source.clone(), lang_owned.clone(), v)
                            })
                            .width(Length::Fill);
                            let cell: Element<'_, Message> = if untranslated {
                                widget::row(vec![
                                    widget::text("●")
                                        .class(cosmic::theme::Text::Color(hex_color(
                                            self.palette().diff_remove,
                                        )))
                                        .into(),
                                    input.into(),
                                ])
                                .spacing(4)
                                .width(Length::FillPortion(2))
                                .into()
                            } else {
                                widget::container(input)
                                    .width(Length::FillPortion(2))
                                    .into()
                            };
                            cells.push(cell);
                        }
                        items.push(widget::row(cells).spacing(8).into());
                    }
                    if total_rows > TRANSLATION_ROWS_SHOWN {
                        items.push(
                            widget::text(format!(
                                "…and {} more strings below the first {} \
                                 (all are saved and generated; the table shows the head).",
                                total_rows - TRANSLATION_ROWS_SHOWN,
                                TRANSLATION_ROWS_SHOWN
                            ))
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
        widget::container(
            widget::column(vec![
                self.divider(),
                tabs.into(),
                widget::container(content)
                    .padding([8, 12])
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into(),
            ])
            .spacing(0)
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::FillPortion(1))
        .class(cosmic::theme::Container::custom(move |_theme| {
            surface_style(palette, palette.surface, 0.0, false)
        }))
        .into()
    }
}

/// Tab label for a designer form: the file name without the
/// `.form.json` suffix (`FMain.form.json` -> `FMain`).
/// `file_stem` alone is wrong here — it strips only `.json`,
/// leaving `FMain.form`.
fn form_tab_label(path: &std::path::Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    name.strip_suffix(".form.json")
        .map(|s| s.to_string())
        .unwrap_or(name)
}

/// Status-bar style from the theme palette (Pluto Dark:
/// #232323, a shade under the #2E2E2E base; Pluto Light: a
/// pale blue-grey with dark text).
/// Panel surface from the palette (mockup resemblance
/// round): solid fill, optional 1px palette border, corner
/// radius. Regions in both mockups are separated by these
/// surfaces and lines, not by gaps.
/// Which file tabs render in the header centre: at most
/// `max` tabs in a window around the active one, plus the
/// index the "+N" overflow button jumps to (the first
/// hidden tab after the window, wrapping). Pure, so the
/// narrow-window behaviour is unit-tested — this is the fix
/// for the tab pill squeezing to a grey disc at ~1024px.
fn visible_tab_window(
    total: usize,
    active: Option<usize>,
    max: usize,
) -> (Vec<usize>, Option<usize>) {
    if total <= max {
        return ((0..total).collect(), None);
    }
    let active = active.unwrap_or(0).min(total - 1);
    let start = active.saturating_sub(max / 2).min(total - max);
    let visible: Vec<usize> = (start..start + max).collect();
    let next = if start + max < total { start + max } else { 0 };
    (visible, Some(next))
}

fn surface_style(
    palette: ThemePalette,
    bg: &'static str,
    radius: f32,
    border: bool,
) -> cosmic::iced::widget::container::Style {
    cosmic::iced::widget::container::Style {
        background: Some(cosmic::iced::Background::Color(hex_color(bg))),
        border: cosmic::iced::Border {
            color: hex_color(palette.border),
            width: if border { 1.0 } else { 0.0 },
            radius: radius.into(),
        },
        ..Default::default()
    }
}

/// Tinted surface: a palette colour at low alpha (mockup
/// pills, chips, selected rows, diff add/remove rows).
fn tint_style(
    _palette: ThemePalette,
    bg: &'static str,
    alpha: f32,
    radius: f32,
) -> cosmic::iced::widget::container::Style {
    cosmic::iced::widget::container::Style {
        background: Some(cosmic::iced::Background::Color(hex_color_alpha(bg, alpha))),
        border: cosmic::iced::Border {
            radius: radius.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn status_bar_style(palette: ThemePalette) -> cosmic::iced::widget::container::Style {
    // Interface mockup: solid accent bar (mockup orange ->
    // theme accent), on-accent text.
    cosmic::iced::widget::container::Style {
        background: Some(cosmic::iced::Background::Color(hex_color(palette.accent))),
        text_color: Some(hex_color(palette.on_accent)),
        ..Default::default()
    }
}

/// Designer status bar: dark strip like the mockup designer
/// window, not the accent bar.
fn designer_status_bar_style(palette: ThemePalette) -> cosmic::iced::widget::container::Style {
    cosmic::iced::widget::container::Style {
        background: Some(cosmic::iced::Background::Color(hex_color(
            palette.status_background,
        ))),
        text_color: Some(hex_color(palette.status_text)),
        ..Default::default()
    }
}

/// Profile hot-spot bar: theme accent fill, width scaled by
/// the row's self-time percentage (backlog round 5).
fn profile_bar_style(palette: ThemePalette) -> cosmic::iced::widget::container::Style {
    cosmic::iced::widget::container::Style {
        background: Some(cosmic::iced::Background::Color(hex_color(palette.accent))),
        ..Default::default()
    }
}

/// Background style for the designer: the same theme window
/// background the main window gets from libcosmic's template
/// (`view_main` paints `theme.cosmic().background(...).base`), so
/// the designer matches the IDE in both light and dark
/// themes. Same pattern as rv64-emu-gui's display window.
fn designer_background_style(
    theme: &cosmic::theme::Theme,
) -> cosmic::iced::widget::container::Style {
    cosmic::iced::widget::container::Style {
        background: Some(cosmic::iced::Background::Color(
            theme.cosmic().background(theme.transparent).base.into(),
        )),
        ..Default::default()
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
    fn pluto_dark_cosmic_theme_is_custom_pluto_not_stock() {
        // Stage 4 (Erin, 2026-12-13): Pluto Dark must not be
        // libcosmic's stock dark theme — header/window chrome
        // is Pluto #2E2E2E with #434343 button hover.
        let theme = cosmic_theme_for(ThemeId::PlutoDark);
        assert!(matches!(
            theme.theme_type,
            cosmic::theme::ThemeType::Custom(_)
        ));
        let built = theme.cosmic();
        assert_eq!(built.background(false).base, palette_srgba("#2E2E2E"));
        assert_eq!(built.primary(false).base, palette_srgba("#2E2E2E"));
        assert_eq!(built.secondary(false).base, palette_srgba("#2E2E2E"));
        assert_eq!(built.button.hover, palette_srgba("#434343"));
        assert_eq!(built.text_button.hover, palette_srgba("#434343"));
        assert_eq!(built.icon_button.hover, palette_srgba("#434343"));
        assert_eq!(built.list_button.hover, palette_srgba("#434343"));
        // Every theme is custom and hovers its own palette
        // hover colour.
        for id in ThemeId::ALL {
            let theme = cosmic_theme_for(id);
            assert!(matches!(
                theme.theme_type,
                cosmic::theme::ThemeType::Custom(_)
            ));
            assert_eq!(
                theme.cosmic().button.hover,
                palette_srgba(id.palette().hover),
                "{} hover",
                id.label()
            );
            assert_eq!(
                theme.cosmic().background(false).base,
                palette_srgba(id.palette().background),
                "{} background",
                id.label()
            );
        }
    }

    #[test]
    fn header_shows_rustyide_exactly_once_on_the_left() {
        // Menu round: File/Edit/View dropdowns replace the
        // New/Open/Save buttons; header end is Build/Debug/
        // Package/Designer + the one Run/Stop toggle. No
        // separate Stop control exists in either list, and
        // the centre title stays empty (single "RustyIDE").
        assert!(App::HEADER_TITLE.is_empty());
        assert_eq!(App::header_menu_roots(), ["File", "Edit", "View"]);
        let end: Vec<&str> = App::header_end_items()
            .iter()
            .map(|(label, _)| *label)
            .collect();
        assert_eq!(end, ["Build", "Debug", "Package", "Designer"]);
        assert!(!end.contains(&"Stop") && !end.contains(&"RustyIDE"));
        assert!(matches!(
            App::header_end_items()[3].1,
            Message::ToggleDesignerPane
        ));
    }

    #[test]
    fn header_tabs_overflow_window() {
        // Few tabs: all render, no overflow button.
        assert_eq!(visible_tab_window(3, Some(1), 4), (vec![0, 1, 2], None));
        // Many tabs: window around active, overflow jumps ahead.
        assert_eq!(
            visible_tab_window(9, Some(0), 4),
            (vec![0, 1, 2, 3], Some(4))
        );
        assert_eq!(
            visible_tab_window(9, Some(5), 4),
            (vec![3, 4, 5, 6], Some(7))
        );
        // Active at the end: window clamps, overflow wraps.
        assert_eq!(
            visible_tab_window(9, Some(8), 4),
            (vec![5, 6, 7, 8], Some(0))
        );
        assert_eq!(visible_tab_window(0, None, 4), (vec![], None));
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
            selected_set: Vec::new(),
            guides: Vec::new(),
            pending: None,
            palette: ThemeId::PlutoDark.palette(),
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

    /// A real `App` for headless tests: `Core::default()` is
    /// enough because the tests only drive `update()` state
    /// transitions and pure helpers, never rendering. Mirrors
    /// `init`'s defaults (no project, no LSP/DAP children).
    fn test_app() -> App {
        App {
            core: Core::default(),
            project: None,
            tree: Vec::new(),
            bottom_tab: BottomTab::Console,
            designer_placement: DesignerPlacement::Docked,
            main_pane: MainPane::Designer,
            designer_window: None,
            designer_focused: false,
            designer_form_tabs: Vec::new(),
            designer_active: DesignerActive::Flex,
            designer_add_menu_open: false,
            file_add_menu_open: false,
            open_files: Vec::new(),
            file_texts: HashMap::new(),
            // Designer whole pane at launch; Explorer state
            // is the user's own (expanded in the code pane).
            explorer_collapsed: false,
            sidebar: Sidebar::Explorer,
            git_status: None,
            git_error: None,
            git_notice: None,
            git_message: String::new(),
            git_busy: false,
            git_rx: None,
            git_mgr: GitManagerState::default(),
            outline: Vec::new(),
            outline_dirty: false,
            form: None,
            form_path: None,
            form_dirty: false,
            selected_control: None,
            selected_controls: Vec::new(),
            control_clipboard: Vec::new(),
            prop_coalesce: None,
            designer_guides: Vec::new(),
            toolbox_pending: None,
            form_undo_stack: Vec::new(),
            form_redo_stack: Vec::new(),
            gesture_before: None,
            resize_orig: None,
            drag_grabbed: None,
            drag_orig: Vec::new(),
            resize_members: Vec::new(),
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
            completion_items: Vec::new(),
            completion_selected: 0,
            completion_open: false,
            completion_next_id: crate::lsp::COMPLETION_ID_BASE,
            completion_pending_id: None,
            completion_filter: String::new(),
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
            dap_status: DapStatus::NotStarted,
            dap_events: None,
            dap_outbound: None,
            dap_shutdown: None,
            dap_next_id: DAP_ID_BASE,
            dap_pending: HashMap::new(),
            dap_program: None,
            dap_thread_id: None,
            dap_frames: Vec::new(),
            dap_selected_frame: 0,
            dap_scopes: Vec::new(),
            dap_watch: Vec::new(),
            dap_hit: None,
            debug_build_pending: false,
            debug_build_result: None,
            package_build_pending: false,
            package_build_result: None,
            package_busy: false,
            package_rx: None,
            profile_build_pending: false,
            profile_build_result: None,
            profile_running: false,
            profile_rx: None,
            profile_stop: None,
            profile_report: None,
            profile_notice: None,
            profile_samples_live: 0,
            i18n_catalog: Catalog::default(),
            i18n_dirty: false,
            i18n_error: None,
            i18n_notice: None,
            i18n_new_language: String::new(),
            db_mgr: DbManagerState::default(),
            icon_ed: IconEditorState::default(),
            ai_panel: AiPanelState::default(),
            settings: Settings::default(),
            // Tests never write the real config: unique temp
            // path per test_app() (parallel-safe).
            settings_path: {
                use std::sync::atomic::{AtomicUsize, Ordering};
                static COUNTER: AtomicUsize = AtomicUsize::new(0);
                std::env::temp_dir().join(format!(
                    "rustide-test-settings-{}-{}/settings.ron",
                    std::process::id(),
                    COUNTER.fetch_add(1, Ordering::SeqCst)
                ))
            },
            settings_error: None,
            settings_overwrite_armed: false,
            settings_notice: None,
            show_settings_dialog: false,
            settings_key_input: String::new(),
            settings_key_visible: false,
            settings_mcp_name: String::new(),
            settings_mcp_command: String::new(),
            settings_mcp_args: String::new(),
            dap_stop_deadline: None,
            running: None,
            run_rx: None,
            run_label: String::new(),
            show_new_dialog: false,
            np_name: String::new(),
            np_kind: ProjectKind::Graphical,
            np_location: String::new(),
            open_path: String::new(),
            wizard_step: 0,
            wizard_options: ProjectOptions::default(),
            wizard_first_check: true,
            toolchain_report: None,
            wizard_error: None,
            import_report: None,
            import_create_forms: true,
            import_git_init: false,
            import_path: String::new(),
            import_error: None,
            save_as_path: String::new(),
            show_save_as_fallback: false,
            show_quit_dialog: false,
            editor_undo: Vec::new(),
            editor_redo: Vec::new(),
            editor_edit_run: false,
            find_open: false,
            find_query: String::new(),
            find_case_sensitive: false,
            find_index: 0,
        }
    }

    #[test]
    fn file_tab_switch_preserves_text_and_dirty() {
        let dir = std::env::temp_dir().join(format!("rustide-test-tabs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.rs");
        let b = dir.join("b.rs");
        std::fs::write(&a, "fn a() {}\n").unwrap();
        std::fs::write(&b, "fn b() {}\n").unwrap();
        let mut app = test_app();
        app.load_code_file(&a);
        assert_eq!(app.open_files, vec![a.clone()]);
        // Edit a in memory only: replace the buffer, mark dirty.
        app.editor = EditorContent::with_text("fn a() { 1 }\n");
        app.editor_dirty = true;
        app.load_code_file(&b);
        assert_eq!(app.open_files, vec![a.clone(), b.clone()]);
        // Switching back restores the unsaved text + dirty flag.
        app.load_code_file(&a);
        assert_eq!(app.editor.text(), "fn a() { 1 }\n");
        assert!(app.editor_dirty);
        assert_eq!(app.editor_path.as_ref(), Some(&a));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn designer_window_closed_clears_only_matching_id() {
        let mut app = test_app();
        let id = window::Id::unique();
        app.designer_window = Some(id);
        app.designer_placement = DesignerPlacement::PoppedOut;
        app.explorer_collapsed = false;
        // A close for another window is ignored.
        let _ = app.update(Message::DesignerWindowClosed(window::Id::unique()));
        assert_eq!(app.designer_window, Some(id));
        assert_eq!(app.designer_placement, DesignerPlacement::PoppedOut);
        // WM close on the popped window pops it back in:
        // docked in its whole pane (never hidden), id
        // cleared, Explorer state untouched.
        let _ = app.update(Message::DesignerWindowClosed(id));
        assert_eq!(app.designer_window, None);
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        assert!(app.designer_pane_visible());
        assert!(!app.explorer_collapsed);
    }

    #[test]
    fn ensure_designer_window_opens_once() {
        let mut app = test_app();
        // Docked whole pane at launch; Explorer untouched.
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        assert!(app.designer_pane_visible());
        assert_eq!(app.designer_window, None);
        assert!(!app.explorer_collapsed);
        let _ = app.ensure_designer_window();
        assert!(app.designer_window.is_some());
        assert_eq!(app.designer_placement, DesignerPlacement::PoppedOut);
        // Undocking never touches Explorer state; the main
        // window shows the code pane meanwhile.
        assert!(!app.explorer_collapsed);
        assert!(app.code_pane_visible());
        let id = app.designer_window;
        let _ = app.ensure_designer_window();
        assert_eq!(app.designer_window, id);
    }

    #[test]
    fn designer_toggle_pops_out_and_back_in() {
        let dir =
            std::env::temp_dir().join(format!("rustide-test-placement-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("forms")).unwrap();
        let form_path = dir.join("forms").join("FMain.form.json");
        std::fs::write(&form_path, Form::new("FMain", 640, 480).to_json().unwrap()).unwrap();
        let mut app = test_app();
        // One window at launch: designer docked in its whole
        // pane, no designer window, Explorer untouched.
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        assert!(app.designer_pane_visible());
        assert_eq!(app.designer_window, None);
        assert!(!app.explorer_collapsed);
        // Explorer form click loads the form, placement alone.
        let _ = app.update(Message::TreeFileClicked(form_path.clone()));
        assert_eq!(app.form_path.as_ref(), Some(&form_path));
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        assert!(app.designer_pane_visible());
        assert_eq!(app.designer_window, None);
        // Undock toggle: own window (id set once, Explorer
        // state untouched, code pane in the main window).
        let _ = app.update(Message::ToggleDesignerWindow);
        assert_eq!(app.designer_placement, DesignerPlacement::PoppedOut);
        let id = app.designer_window.expect("popped window id");
        assert!(!app.explorer_collapsed);
        // Explorer form click while popped: same window, no
        // placement change.
        let _ = app.update(Message::TreeFileClicked(form_path.clone()));
        assert_eq!(app.designer_placement, DesignerPlacement::PoppedOut);
        assert_eq!(app.designer_window, Some(id));
        // Toggle: pop back into the whole pane immediately,
        // id cleared, Explorer state still untouched.
        let _ = app.update(Message::ToggleDesignerWindow);
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        assert!(app.designer_pane_visible());
        assert_eq!(app.designer_window, None);
        assert!(!app.explorer_collapsed);
        // The close event for the just-closed window is a
        // no-op, as is an unknown id.
        let _ = app.update(Message::DesignerWindowClosed(id));
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        let _ = app.update(Message::DesignerWindowClosed(window::Id::unique()));
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        assert_eq!(app.designer_window, None);
        // Pop out again, then WM-close: docks, never hides.
        let _ = app.update(Message::ToggleDesignerWindow);
        let id2 = app.designer_window.expect("second popped id");
        assert_ne!(id2, id);
        let _ = app.update(Message::DesignerWindowClosed(id2));
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        assert!(app.designer_pane_visible());
        assert_eq!(app.designer_window, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn designer_docked_gets_its_own_whole_pane() {
        // Erin, 2026-12-13 correction: docked, the designer
        // gets its own WHOLE pane — never squeezed beside the
        // code, no Explorer auto-collapse. The header/rail
        // Designer toggle switches panes; the pane's Undock
        // area (ToggleDesignerWindow) shows it in its own
        // window; popping back in returns the whole pane.
        let dir =
            std::env::temp_dir().join(format!("rustide-test-wholepane-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("forms")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let form_path = dir.join("forms").join("FMain.form.json");
        std::fs::write(&form_path, Form::new("FMain", 640, 480).to_json().unwrap()).unwrap();
        let code_path = dir.join("src").join("main.rs");
        std::fs::write(&code_path, "fn main() {}\n").unwrap();

        let mut app = test_app();
        // Launch: one window, designer whole pane showing,
        // code pane (and its editor) not visible, Explorer
        // state untouched.
        assert!(app.designer_pane_visible());
        assert!(!app.code_pane_visible());
        assert!(!app.editor_visible());
        assert!(!app.explorer_collapsed);
        // Header/rail Designer toggle: designer -> code ->
        // designer, placement docked throughout.
        let _ = app.update(Message::ToggleDesignerPane);
        assert!(app.code_pane_visible());
        assert!(!app.designer_pane_visible());
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        let _ = app.update(Message::ToggleDesignerPane);
        assert!(app.designer_pane_visible());
        // Files rail brings code + Explorer forward; again
        // collapses only the Explorer column. Pane switches
        // never rewrite the user's Explorer state.
        let _ = app.update(Message::RailFiles);
        assert!(app.code_pane_visible());
        assert!(!app.explorer_collapsed);
        let _ = app.update(Message::RailFiles);
        assert!(app.code_pane_visible());
        assert!(app.explorer_collapsed);
        let _ = app.update(Message::ToggleDesignerPane);
        assert!(app.designer_pane_visible());
        assert!(app.explorer_collapsed, "no auto-expand either");
        let _ = app.update(Message::ToggleDesignerPane);
        assert!(app.code_pane_visible());
        assert!(app.explorer_collapsed, "collapsed state retained");
        let _ = app.update(Message::RailFiles);
        assert!(!app.explorer_collapsed);
        // Title-bar code tab and Explorer clicks switch panes.
        let _ = app.update(Message::ToggleDesignerPane);
        assert!(app.designer_pane_visible());
        let _ = app.update(Message::FileTabSelected(code_path.clone()));
        assert!(app.code_pane_visible());
        let _ = app.update(Message::TreeFileClicked(form_path.clone()));
        assert!(app.designer_pane_visible());
        let _ = app.update(Message::TreeFileClicked(code_path.clone()));
        assert!(app.code_pane_visible());
        // Whole-centre panel covers the designer pane;
        // collapsing it returns the retained designer pane,
        // and the Designer toggle also brings it forward
        // straight from the panel.
        let _ = app.update(Message::ToggleDesignerPane);
        assert!(app.designer_pane_visible());
        let _ = app.update(Message::RailGit);
        assert!(app.whole_centre_active());
        assert!(!app.designer_pane_visible());
        assert!(!app.code_pane_visible());
        let _ = app.update(Message::RailGit);
        assert!(app.designer_pane_visible(), "retained pane returns");
        let _ = app.update(Message::RailGit);
        assert!(app.whole_centre_active());
        let _ = app.update(Message::ToggleDesignerPane);
        assert!(app.designer_pane_visible());
        assert!(!app.whole_centre_active());
        // Undock area: own window, code pane in the main
        // window, Explorer state exactly as left (collapsed
        // here, to prove nothing auto-collapses/expands).
        app.explorer_collapsed = true;
        let _ = app.update(Message::ToggleDesignerWindow);
        assert_eq!(app.designer_placement, DesignerPlacement::PoppedOut);
        assert!(app.designer_window.is_some());
        assert!(app.code_pane_visible());
        assert!(app.explorer_collapsed);
        // Header/rail Designer while popped pops back into
        // the whole pane (never hides, never quits).
        let _ = app.update(Message::ToggleDesignerPane);
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        assert!(app.designer_pane_visible());
        assert_eq!(app.designer_window, None);
        assert!(app.explorer_collapsed);
        // Undock again, then WM-close: whole pane returns.
        let _ = app.update(Message::ToggleDesignerWindow);
        let id = app.designer_window.expect("popped id");
        let _ = app.update(Message::DesignerWindowClosed(id));
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        assert!(app.designer_pane_visible());
        assert!(app.explorer_collapsed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn designer_focus_routes_docked_shortcuts() {
        let mut app = test_app();
        app.form = Some(sample_form());
        app.designer_active = DesignerActive::Form(0);
        let button_id = app.form.as_ref().unwrap().controls[0].id.clone();
        app.selected_control = Some(button_id.clone());
        assert!(!app.designer_focused);
        // Docked but unfocused: Delete must not touch the form.
        let _ = app.handle_key(
            window::Id::unique(),
            keyboard::Key::Named(keyboard::key::Named::Delete),
            keyboard::Modifiers::empty(),
        );
        assert_eq!(app.form.as_ref().unwrap().controls.len(), 2);
        // A designer interaction focuses the pane; Delete now
        // deletes the selected control.
        let _ = app.update(Message::CanvasSelect(Some(button_id)));
        assert!(app.designer_focused);
        let _ = app.handle_key(
            window::Id::unique(),
            keyboard::Key::Named(keyboard::key::Named::Delete),
            keyboard::Modifiers::empty(),
        );
        assert_eq!(app.form.as_ref().unwrap().controls.len(), 1);
        // Editor / code-tab / Explorer interaction unfocuses.
        let _ = app.update(Message::DesignerTabSelected(DesignerActive::Flex));
        assert!(app.designer_focused);
        let _ = app.update(Message::EditorAction(EditorAction::Move(
            EditorMotion::Right,
        )));
        assert!(!app.designer_focused);
        let _ = app.update(Message::ToolboxSelected(ControlKind::Label));
        assert!(app.designer_focused);
        let _ = app.update(Message::RailFiles);
        assert!(!app.designer_focused);
    }

    #[test]
    fn designer_new_form_creates_file_and_tab() {
        let dir = std::env::temp_dir().join(format!("rustide-test-newform-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("forms")).unwrap();
        let mut app = test_app();
        app.project = Some(Project::new("demo", ProjectKind::Graphical, dir.clone()));
        // The "+" menu pick creates Window1 (numbered from 1),
        // loaded on the canvas at window size, menu closed.
        app.designer_add_menu_open = true;
        let _ = app.update(Message::DesignerNewForm(NewFormKind::Window));
        assert!(!app.designer_add_menu_open);
        let created = dir.join("forms").join("Window1.form.json");
        assert!(created.exists());
        assert_eq!(app.designer_form_tabs, vec![created.clone()]);
        assert_eq!(app.designer_active, DesignerActive::Form(0));
        assert_eq!(app.form_path.as_ref(), Some(&created));
        let form = app.form.as_ref().expect("new form loaded");
        assert_eq!(form.name, "Window1");
        assert_eq!((form.width, form.height), (640, 480));
        // Creating a form never pops the designer out.
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        assert_eq!(app.designer_window, None);
        // A second window form takes the next free name, and
        // its tab lands after the first (the "+" stays last in
        // the bar by construction — `pill_tab_bar`).
        let _ = app.update(Message::DesignerNewForm(NewFormKind::Window));
        assert_eq!(app.designer_form_tabs.len(), 2);
        assert_eq!(
            app.designer_form_tabs[1],
            dir.join("forms").join("Window2.form.json")
        );
        assert_eq!(app.designer_active, DesignerActive::Form(1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn designer_new_dialog_form_numbered_per_kind() {
        let dir =
            std::env::temp_dir().join(format!("rustide-test-newdialog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("forms")).unwrap();
        let mut app = test_app();
        app.project = Some(Project::new("demo", ProjectKind::Graphical, dir.clone()));
        // Dialog first: Dialog1 at dialog size (name + size
        // only — the form model has no kind field).
        let _ = app.update(Message::DesignerNewForm(NewFormKind::Dialog));
        let dialog = dir.join("forms").join("Dialog1.form.json");
        assert!(dialog.exists());
        let form = app.form.as_ref().expect("dialog form loaded");
        assert_eq!(form.name, "Dialog1");
        assert_eq!((form.width, form.height), (420, 300));
        // Numbering is per kind: the first window form is
        // still Window1, the next dialog is Dialog2.
        let _ = app.update(Message::DesignerNewForm(NewFormKind::Window));
        assert_eq!(
            app.designer_form_tabs[1],
            dir.join("forms").join("Window1.form.json")
        );
        let _ = app.update(Message::DesignerNewForm(NewFormKind::Dialog));
        assert_eq!(
            app.designer_form_tabs[2],
            dir.join("forms").join("Dialog2.form.json")
        );
        assert_eq!(app.designer_active, DesignerActive::Form(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_file_tab_rust_and_text_naming() {
        let dir = std::env::temp_dir().join(format!("rustide-test-newfile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let mut app = test_app();
        app.project = Some(Project::new("demo", ProjectKind::Graphical, dir.clone()));
        // Rust: untitled.rs in src/, dirty, not on disk yet;
        // the menu pick closes the menu.
        app.file_add_menu_open = true;
        let _ = app.update(Message::NewFileTab(NewFileKind::Rust));
        assert!(!app.file_add_menu_open);
        let first = dir.join("src").join("untitled.rs");
        assert_eq!(app.editor_path.as_ref(), Some(&first));
        assert!(app.editor_dirty);
        assert!(!first.exists());
        // Second Rust file: untitled2.rs (never untitled1).
        let _ = app.update(Message::NewFileTab(NewFileKind::Rust));
        assert_eq!(
            app.editor_path.as_ref(),
            Some(&dir.join("src").join("untitled2.rs"))
        );
        // Text: untitled.txt in the project root, then
        // untitled2.txt — numbering is per extension.
        let _ = app.update(Message::NewFileTab(NewFileKind::Text));
        assert_eq!(app.editor_path.as_ref(), Some(&dir.join("untitled.txt")));
        assert!(app.editor_dirty);
        let _ = app.update(Message::NewFileTab(NewFileKind::Text));
        assert_eq!(app.editor_path.as_ref(), Some(&dir.join("untitled2.txt")));
        assert_eq!(app.open_files.len(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_tab_close_clean_and_dirty() {
        let dir =
            std::env::temp_dir().join(format!("rustide-test-closetab-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.rs");
        let b = dir.join("b.rs");
        let c = dir.join("c.rs");
        for path in [&a, &b, &c] {
            std::fs::write(path, "fn x() {}\n").unwrap();
        }
        let mut app = test_app();
        app.load_code_file(&a);
        app.load_code_file(&b);
        app.load_code_file(&c);
        assert_eq!(app.open_files, vec![a.clone(), b.clone(), c.clone()]);
        // × on a clean inactive tab closes it; active stays.
        let _ = app.update(Message::FileTabClosed(b.clone()));
        assert_eq!(app.open_files, vec![a.clone(), c.clone()]);
        assert_eq!(app.editor_path.as_ref(), Some(&c));
        // Make a dirty, then switch away so it stashes dirty.
        app.load_code_file(&a);
        app.editor = EditorContent::with_text("fn a() { 1 }\n");
        app.editor_dirty = true;
        app.load_code_file(&c);
        // × on the dirty inactive tab selects it instead of
        // closing — unsaved text intact, dot showing.
        let _ = app.update(Message::FileTabClosed(a.clone()));
        assert_eq!(app.open_files, vec![a.clone(), c.clone()]);
        assert_eq!(app.editor_path.as_ref(), Some(&a));
        assert!(app.editor_dirty);
        assert_eq!(app.editor.text(), "fn a() { 1 }\n");
        // × on the dirty active tab also keeps it.
        let _ = app.update(Message::FileTabClosed(a.clone()));
        assert_eq!(app.editor_path.as_ref(), Some(&a));
        // Once clean, closing the active tab activates the
        // neighbour that slides into its place.
        app.editor_dirty = false;
        let _ = app.update(Message::FileTabClosed(a.clone()));
        assert_eq!(app.open_files, vec![c.clone()]);
        assert_eq!(app.editor_path.as_ref(), Some(&c));
        // Closing the last tab leaves no file open.
        let _ = app.update(Message::FileTabClosed(c.clone()));
        assert!(app.open_files.is_empty());
        assert_eq!(app.editor_path, None);
        assert!(!app.editor_dirty);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_menus_open_close_and_escape() {
        let mut app = test_app();
        assert!(!app.designer_add_menu_open && !app.file_add_menu_open);
        // "+" toggles each menu; outside-click close messages
        // close without creating anything.
        let _ = app.update(Message::ToggleDesignerAddMenu);
        assert!(app.designer_add_menu_open);
        let _ = app.update(Message::ToggleDesignerAddMenu);
        assert!(!app.designer_add_menu_open);
        let _ = app.update(Message::ToggleFileAddMenu);
        assert!(app.file_add_menu_open);
        let _ = app.update(Message::CloseFileAddMenu);
        assert!(!app.file_add_menu_open);
        let _ = app.update(Message::ToggleDesignerAddMenu);
        let _ = app.update(Message::CloseDesignerAddMenu);
        assert!(!app.designer_add_menu_open);
        // Escape closes whichever menu is open (both, here).
        app.designer_add_menu_open = true;
        app.file_add_menu_open = true;
        let _ = app.handle_key(
            window::Id::unique(),
            keyboard::Key::Named(keyboard::key::Named::Escape),
            keyboard::Modifiers::empty(),
        );
        assert!(!app.designer_add_menu_open && !app.file_add_menu_open);
        // Picking an item closes its menu even when creation
        // cannot proceed (no project open in this app).
        app.designer_add_menu_open = true;
        let _ = app.update(Message::DesignerNewForm(NewFormKind::Window));
        assert!(!app.designer_add_menu_open);
        app.file_add_menu_open = true;
        let _ = app.update(Message::NewFileTab(NewFileKind::Text));
        assert!(!app.file_add_menu_open);
    }

    #[test]
    fn designer_title_bar_close_pops_in_never_out() {
        let mut app = test_app();
        // Docked: title-bar messages are no-ops — a stale one
        // must never pop the designer out.
        for message in [
            Message::DesignerWindowDrag,
            Message::DesignerWindowToggleMaximize,
            Message::DesignerWindowMinimize,
            Message::DesignerWindowCloseRequested,
        ] {
            let _ = app.update(message);
            assert_eq!(app.designer_placement, DesignerPlacement::Docked);
            assert_eq!(app.designer_window, None);
        }
        // Popped: the title bar's close control pops back in
        // (same semantics as the WM close), id cleared.
        let id = window::Id::unique();
        app.designer_window = Some(id);
        app.designer_placement = DesignerPlacement::PoppedOut;
        app.explorer_collapsed = false;
        let _ = app.update(Message::DesignerWindowCloseRequested);
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        assert!(app.designer_pane_visible());
        assert_eq!(app.designer_window, None);
        assert!(!app.explorer_collapsed);
    }

    #[test]
    fn designer_window_is_client_decorated() {
        // The header_bar IS the title bar (tabs in the title
        // row), so no server decorations; closing must never
        // quit the IDE.
        let settings = App::designer_window_settings();
        assert!(!settings.decorations);
        assert!(!settings.exit_on_close_request);
    }

    #[test]
    fn form_tab_label_strips_form_json_suffix() {
        assert_eq!(
            form_tab_label(&PathBuf::from("/x/forms/FMain.form.json")),
            "FMain"
        );
        assert_eq!(
            form_tab_label(&PathBuf::from("/x/other.json")),
            "other.json"
        );
    }

    #[test]
    fn status_bar_counts_errors_and_warnings() {
        let mut app = test_app();
        let diag = |severity: u8| LspDiagnostic {
            file: PathBuf::from("src/main.rs"),
            line: 1,
            col: 1,
            severity,
            message: "x".to_string(),
        };
        app.lsp_diagnostics.push(diag(1));
        app.lsp_diagnostics.push(diag(1));
        app.lsp_diagnostics.push(diag(2));
        app.lsp_diagnostics.push(diag(3));
        assert_eq!(app.diagnostic_counts(), (2, 1));
    }

    #[test]
    fn rail_switches_sidebar_and_collapses() {
        let mut app = test_app();
        assert_eq!(app.sidebar, Sidebar::Explorer);
        // Designer whole pane at launch (Explorer column not
        // showing, but not collapsed either); Files on the
        // rail brings the code pane + Explorer forward.
        assert!(app.designer_pane_visible());
        assert!(!app.explorer_collapsed);
        let _ = app.update(Message::RailFiles);
        assert!(app.code_pane_visible());
        assert!(!app.explorer_collapsed);
        // Source Control opens the Git panel (no project here,
        // so no worker spawns and the panel state stays plain).
        let _ = app.update(Message::RailGit);
        assert_eq!(app.sidebar, Sidebar::Git);
        assert!(!app.explorer_collapsed);
        assert_eq!(
            app.git_error.as_deref(),
            Some("Open a project first — or clone one.")
        );
        // Clicking it again collapses the column.
        let _ = app.update(Message::RailGit);
        assert!(app.explorer_collapsed);
        // Files switches back and expands.
        let _ = app.update(Message::RailFiles);
        assert_eq!(app.sidebar, Sidebar::Explorer);
        assert!(!app.explorer_collapsed);
        // Files again collapses.
        let _ = app.update(Message::RailFiles);
        assert!(app.explorer_collapsed);
    }

    #[test]
    fn icon_editor_stroke_shape_undo_redo() {
        let mut app = test_app();
        let _ = app.update(Message::RailIcon);
        assert_eq!(app.sidebar, Sidebar::Icon);
        // Pencil stroke with drag interpolation.
        let _ = app.update(Message::IconCanvasPress(2, 2));
        let _ = app.update(Message::IconCanvasDrag(6, 2));
        let _ = app.update(Message::IconCanvasRelease);
        assert_eq!(app.icon_ed.image.get(4, 2), Some([0x3E, 0x88, 0xFF, 255]));
        // Shape commits on release, not before.
        let _ = app.update(Message::IconToolSelected(IconTool::Rect));
        let _ = app.update(Message::IconCanvasPress(10, 10));
        let _ = app.update(Message::IconCanvasDrag(14, 14));
        assert_eq!(app.icon_ed.image.get(10, 10), Some(icon::TRANSPARENT));
        let _ = app.update(Message::IconCanvasRelease);
        assert_eq!(app.icon_ed.image.get(10, 10), Some([0x3E, 0x88, 0xFF, 255]));
        assert_eq!(app.icon_ed.image.get(12, 12), Some(icon::TRANSPARENT));
        // Undo removes the rect, keeps the stroke; redo restores.
        let _ = app.update(Message::IconUndo);
        assert_eq!(app.icon_ed.image.get(10, 10), Some(icon::TRANSPARENT));
        assert_eq!(app.icon_ed.image.get(4, 2), Some([0x3E, 0x88, 0xFF, 255]));
        let _ = app.update(Message::IconRedo);
        assert_eq!(app.icon_ed.image.get(10, 10), Some([0x3E, 0x88, 0xFF, 255]));
        // Eyedropper picks the colour and returns to Pencil.
        let _ = app.update(Message::IconToolSelected(IconTool::Eyedropper));
        let _ = app.update(Message::IconCanvasPress(10, 10));
        assert_eq!(app.icon_ed.tool, IconTool::Pencil);
        assert_eq!(app.icon_ed.colour, [0x3E, 0x88, 0xFF, 255]);
    }

    #[test]
    fn icon_generate_without_key_refuses_plainly() {
        let mut app = test_app();
        app.icon_ed.prompt = "a blue planet".to_string();
        assert!(!app.settings.is_configured());
        let _ = app.update(Message::IconGenerate);
        // No worker spawned, refusal names the missing key.
        assert!(!app.icon_ed.generating);
        assert!(app.icon_ed.rx.is_none());
        let error = app.icon_ed.error.clone().unwrap_or_default();
        assert!(error.contains("no API key"), "{error}");
        // Hex entry: valid applies, invalid refuses.
        app.icon_ed.hex_input = "#CF7DFF".to_string();
        let _ = app.update(Message::IconHexApply);
        assert_eq!(app.icon_ed.colour, [0xCF, 0x7D, 0xFF, 255]);
        app.icon_ed.hex_input = "not-a-colour".to_string();
        let _ = app.update(Message::IconHexApply);
        assert!(app.icon_ed.error.is_some());
        assert_eq!(app.icon_ed.colour, [0xCF, 0x7D, 0xFF, 255]);
    }

    #[test]
    fn git_commit_validates_before_running_git() {
        let mut app = test_app();
        app.project = Some(Project::new(
            "demo",
            ProjectKind::Console,
            PathBuf::from("/nonexistent-demo"),
        ));
        // Nothing staged (no snapshot): plain refusal, no worker.
        app.git_message = "a message".to_string();
        let _ = app.update(Message::GitCommit);
        assert!(app
            .git_notice
            .as_deref()
            .unwrap()
            .contains("Nothing staged"));
        assert!(!app.git_busy);
        // Staged but no message: also refused.
        app.git_status = Some(GitStatus {
            root: PathBuf::from("/nonexistent-demo"),
            branch: Some("main".to_string()),
            upstream: None,
            ahead: 0,
            behind: 0,
            entries: vec![rustide_core::git::GitEntry {
                path: "src/main.rs".to_string(),
                orig_path: None,
                index: 'M',
                worktree: ' ',
            }],
        });
        app.git_message = "   ".to_string();
        let _ = app.update(Message::GitCommit);
        assert!(app
            .git_notice
            .as_deref()
            .unwrap()
            .contains("commit message"));
        assert!(!app.git_busy);
    }

    #[test]
    fn git_open_file_opens_and_deleted_is_plain() {
        let dir =
            std::env::temp_dir().join(format!("rustide-test-gitclick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        let mut app = test_app();
        app.project = Some(Project::new("demo", ProjectKind::Console, dir.clone()));
        app.git_status = Some(GitStatus {
            root: dir.clone(),
            branch: Some("main".to_string()),
            upstream: None,
            ahead: 0,
            behind: 0,
            entries: Vec::new(),
        });
        let _ = app.update(Message::GitOpenFile("src/main.rs".to_string()));
        assert_eq!(app.editor_path.as_ref(), Some(&dir.join("src/main.rs")));
        // A deleted path logs plainly and opens nothing.
        let _ = app.update(Message::GitOpenFile("src/gone.rs".to_string()));
        assert_eq!(app.editor_path.as_ref(), Some(&dir.join("src/main.rs")));
        assert!(app
            .console_lines
            .iter()
            .any(|l| l.text.contains("is deleted")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drain_git_applies_outcomes() {
        let mut app = test_app();
        app.git_message = "done".to_string();
        let (tx, rx) = std::sync::mpsc::channel::<GitEvent>();
        app.git_rx = Some(rx);
        app.git_busy = true;
        // Streamed output lands in the Git Output transcript.
        tx.send(GitEvent::Output("remote: counting objects".to_string()))
            .unwrap();
        tx.send(GitEvent::Done(Box::new(GitOutcome {
            committed: true,
            cloned: None,
            result: Ok(GitData {
                snapshot: GitSnapshot {
                    status: GitStatus {
                        root: PathBuf::from("/repo"),
                        branch: Some("main".to_string()),
                        upstream: Some("origin/main".to_string()),
                        ahead: 1,
                        behind: 2,
                        entries: Vec::new(),
                    },
                    branches: Vec::new(),
                    tags: Vec::new(),
                    log: Vec::new(),
                    stashes: Vec::new(),
                    remotes: Vec::new(),
                    staged_stats: Vec::new(),
                    unstaged_stats: Vec::new(),
                    untracked_stats: Vec::new(),
                    author: None,
                },
                summary: Some("[main abc1234] done".to_string()),
                diff: None,
                blame: None,
                file_history: None,
            }),
        })))
        .unwrap();
        let _ = app.drain_git();
        assert!(!app.git_busy);
        assert!(app.git_status.as_ref().unwrap().is_clean());
        assert_eq!(app.git_status.as_ref().unwrap().ahead, 1);
        assert_eq!(app.git_status.as_ref().unwrap().behind, 2);
        assert!(app.git_message.is_empty());
        assert!(app
            .git_mgr
            .output
            .iter()
            .any(|l| l.contains("counting objects")));
        assert!(app
            .console_lines
            .iter()
            .any(|l| l.text.contains("Committed: [main abc1234] done")));
        // Not-a-repo clears the snapshot and explains itself.
        let (tx, rx) = std::sync::mpsc::channel::<GitEvent>();
        app.git_rx = Some(rx);
        app.git_busy = true;
        tx.send(GitEvent::Done(Box::new(GitOutcome {
            committed: false,
            cloned: None,
            result: Err(GitError::NotARepo),
        })))
        .unwrap();
        let _ = app.drain_git();
        assert!(app.git_status.is_none());
        assert!(app
            .git_error
            .as_deref()
            .unwrap()
            .contains("Not a git repository"));
    }

    #[test]
    fn git_manager_tabs_mode_and_confirm_flow() {
        let mut app = test_app();
        assert_eq!(app.git_mgr.tab(), GitTab::Changes);
        let _ = app.update(Message::GitTabSelected(GitTab::Clone));
        assert_eq!(app.git_mgr.tab(), GitTab::Clone);
        let _ = app.update(Message::GitDiffModeSelected(GitDiffMode::Split));
        assert_eq!(app.git_mgr.diff_mode(), GitDiffMode::Split);
        // Destructive actions wait for the confirm banner.
        let _ = app.update(Message::GitDeleteBranch("feature".to_string(), false));
        assert!(matches!(
            app.git_mgr.confirm,
            Some(GitConfirm::DeleteBranch(_, false))
        ));
        assert!(!app.git_busy);
        let _ = app.update(Message::GitConfirmNo);
        assert!(app.git_mgr.confirm.is_none());
        assert!(!app.git_busy);
        // Clone with no URL refuses plainly, git never runs.
        let _ = app.update(Message::GitCloneStart);
        assert!(app.git_notice.as_deref().unwrap().contains("URL"));
        assert!(!app.git_busy);
        // Invalid branch name refuses plainly.
        app.git_mgr.new_branch = "bad name".to_string();
        let _ = app.update(Message::GitCreateBranch);
        assert!(app.git_notice.as_deref().unwrap().contains("branch"));
        assert!(!app.git_busy);
    }

    #[test]
    fn outline_click_moves_cursor() {
        let mut app = test_app();
        app.editor = EditorContent::with_text(
            "struct App {\n    core: Core,\n}\n\nfn main() {\n    println!(\"hi\");\n}\n",
        );
        app.recompute_outline();
        assert_eq!(app.outline.len(), 2);
        let _ = app.update(Message::OutlineItemClicked(5));
        assert_eq!(app.editor.cursor().position.line, 4);
    }

    #[test]
    fn package_without_project_refuses_plainly() {
        let mut app = test_app();
        let _ = app.update(Message::Package);
        assert!(!app.package_build_pending);
        assert!(!app.package_busy);
        assert!(app
            .console_lines
            .iter()
            .any(|l| l.text.contains("No project open")));
    }

    #[test]
    fn package_failed_build_never_packages_stale_binary() {
        let mut app = test_app();
        app.project = Some(Project::new(
            "demo",
            ProjectKind::Console,
            PathBuf::from("/nonexistent-demo"),
        ));
        // The release build exited non-zero: the Poll tick
        // must refuse, not assemble whatever binary is lying
        // around from an earlier build.
        app.package_build_result = Some(Some(101));
        let _ = app.update(Message::Poll);
        assert!(!app.package_busy);
        assert!(app.package_rx.is_none());
        assert!(app
            .console_lines
            .iter()
            .any(|l| l.text.contains("not packaging a stale binary")));
    }

    #[test]
    fn package_drain_logs_path_size_and_honest_notes() {
        let mut app = test_app();
        let (tx, rx) = std::sync::mpsc::channel::<Result<PackageOutput, String>>();
        app.package_rx = Some(rx);
        app.package_busy = true;
        tx.send(Ok(PackageOutput {
            path: PathBuf::from("/proj/dist/demo_0.1.0_amd64.deb"),
            size_bytes: 12_400_000,
            used_dpkg_deb: true,
            description_generated: true,
            icon_included: false,
            maintainer: package::DEFAULT_MAINTAINER.to_string(),
            maintainer_from_git: false,
        }))
        .unwrap();
        app.drain_package();
        assert!(!app.package_busy);
        let console: Vec<&str> = app.console_lines.iter().map(|l| l.text.as_str()).collect();
        assert!(console
            .iter()
            .any(|l| l.contains("Packaged: /proj/dist/demo_0.1.0_amd64.deb (11.8 MB)")));
        assert!(console.iter().any(|l| l.contains("sudo dpkg -i")));
        assert!(console
            .iter()
            .any(|l| l.contains("No description in Cargo.toml")));
        assert!(console.iter().any(|l| l.contains("No icon asset found")));
        assert!(console.iter().any(|l| l.contains("git user.name")));
    }
    fn sample_report() -> ProfileReport {
        ProfileReport {
            hot_spots: vec![rustide_core::profile::HotSpot {
                func: "demo::hot_loop".to_string(),
                self_samples: 90,
                total_samples: 95,
                self_pct: 90.0,
                total_pct: 95.0,
                file: Some(PathBuf::from("/demo/src/main.rs")),
                line: Some(5),
            }],
            total_samples: 100,
            rounds: 100,
            duration: Duration::from_secs(2),
            exit_code: Some(0),
            ended_by_signal: None,
            stopped_early: false,
            note: None,
        }
    }

    #[test]
    fn profile_start_without_project_is_plain_refusal() {
        let mut app = test_app();
        let _ = app.update(Message::ProfileStart);
        assert!(!app.profile_build_pending);
        assert!(!app.profile_running);
        assert_eq!(app.bottom_tab, BottomTab::Profile);
        assert!(app
            .profile_notice
            .as_deref()
            .unwrap()
            .contains("No project open"));
    }

    #[test]
    fn profile_build_failure_never_profiles_stale() {
        let mut app = test_app();
        app.profile_report = Some(sample_report());
        // The profile build exited non-zero: the Poll tick must
        // not start sampling, and the old report is marked as
        // the earlier run's, never passed off as fresh.
        app.profile_build_result = Some(Some(1));
        let _ = app.update(Message::Poll);
        assert!(!app.profile_running);
        assert!(app.profile_rx.is_none());
        assert_eq!(app.bottom_tab, BottomTab::Profile);
        assert!(app
            .profile_notice
            .as_deref()
            .unwrap()
            .contains("earlier run"));
        // The old report itself is kept visible.
        assert_eq!(app.profile_report.as_ref().unwrap().total_samples, 100);
    }

    #[test]
    fn drain_profile_finished_sets_report_and_streams_output() {
        let mut app = test_app();
        let (tx, rx) = std::sync::mpsc::channel::<ProfileEvent>();
        app.profile_rx = Some(rx);
        app.profile_running = true;
        tx.send(ProfileEvent::Output("starting".to_string()))
            .unwrap();
        tx.send(ProfileEvent::Progress { samples: 42 }).unwrap();
        tx.send(ProfileEvent::Finished(Ok(sample_report())))
            .unwrap();
        app.drain_profile();
        assert!(!app.profile_running);
        assert!(app.profile_rx.is_none());
        assert_eq!(app.profile_samples_live, 42);
        assert_eq!(app.bottom_tab, BottomTab::Profile);
        assert_eq!(
            app.profile_report.as_ref().unwrap().hot_spots[0].func,
            "demo::hot_loop"
        );
        assert!(app.console_lines.iter().any(|l| l.text == "starting"));
        assert!(app
            .console_lines
            .iter()
            .any(|l| l.text.contains("top demo::hot_loop at 90.0% self")));
    }

    #[test]
    fn stop_sets_profile_kill_switch() {
        let mut app = test_app();
        let stop = Arc::new(AtomicBool::new(false));
        app.profile_running = true;
        app.profile_stop = Some(stop.clone());
        let _ = app.update(Message::RunStopToggle);
        assert!(stop.load(std::sync::atomic::Ordering::Relaxed));
    }

    // --- Translation manager (backlog round 7) ---

    #[test]
    fn translations_without_project_are_plain_refusals() {
        let mut app = test_app();
        let _ = app.update(Message::TranslationsRescan);
        assert_eq!(app.bottom_tab, BottomTab::Translations);
        assert!(app
            .i18n_notice
            .as_deref()
            .unwrap()
            .contains("No project open"));
        let _ = app.update(Message::TranslationsSave);
        assert!(!app.i18n_dirty);
        let _ = app.update(Message::TranslationsGenerate);
        assert_eq!(app.bottom_tab, BottomTab::Translations);
        app.i18n_new_language = "es".to_string();
        let _ = app.update(Message::TranslationsAddLanguage);
        assert!(app.i18n_catalog.languages.is_empty());
    }

    #[test]
    fn translations_add_language_edit_save_generate() {
        let dir = std::env::temp_dir().join(format!("rustide-test-i18n-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("forms")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let mut form = Form::new("FMain", 640, 480);
        let b = form.add_control(ControlKind::Button, 0, 0).id.clone();
        form.control_mut(&b).unwrap().text = "Hello".to_string();
        std::fs::write(dir.join("forms/FMain.form.json"), form.to_json().unwrap()).unwrap();
        std::fs::write(
            dir.join("src/main.rs"),
            "fn main() { println!(\"{}\", tr!(\"Hello\")); }\n",
        )
        .unwrap();

        let mut app = test_app();
        app.project = Some(Project::new("demo", ProjectKind::Graphical, dir.clone()));
        let _ = app.update(Message::TranslationsRescan);
        assert_eq!(app.i18n_catalog.current_entries().count(), 1);
        assert_eq!(app.i18n_catalog.entries[0].locations.len(), 2);

        app.i18n_new_language = "ES".to_string();
        let _ = app.update(Message::TranslationsAddLanguage);
        assert_eq!(app.i18n_catalog.languages, vec!["es"]);
        assert!(app.i18n_dirty);
        let _ = app.update(Message::TranslationChanged(
            "Hello".to_string(),
            "es".to_string(),
            "Hola".to_string(),
        ));
        assert_eq!(app.i18n_catalog.untranslated_count("es"), 0);

        // Rescan preserves the unsaved edit.
        let _ = app.update(Message::TranslationsRescan);
        assert_eq!(
            app.i18n_catalog.entries[0].translations["es"], "Hola",
            "rescan must not lose unsaved edits"
        );

        let _ = app.update(Message::TranslationsGenerate);
        assert!(!app.i18n_dirty);
        let saved = i18n::load_catalog(&dir).unwrap();
        assert_eq!(saved.entries[0].translations["es"], "Hola");
        let module = std::fs::read_to_string(dir.join("src/i18n.rs")).unwrap();
        assert!(module.contains(i18n::GENERATED_I18N_MARKER));
        assert!(module.contains("(\"es\", \"Hello\") => Some(\"Hola\")"));
        assert!(app
            .console_lines
            .iter()
            .any(|l| l.text.contains("mod i18n;")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn translations_malformed_file_blocks_save() {
        let dir =
            std::env::temp_dir().join(format!("rustide-test-i18n-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("i18n")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("i18n/translations.ron"), "(languages: [").unwrap();
        let mut app = test_app();
        app.project = Some(Project::new("demo", ProjectKind::Graphical, dir.clone()));
        let _ = app.update(Message::TranslationsRescan);
        assert!(app.i18n_error.is_some());
        let _ = app.update(Message::TranslationsSave);
        // The malformed file is untouched.
        assert_eq!(
            std::fs::read_to_string(dir.join("i18n/translations.ron")).unwrap(),
            "(languages: ["
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn db_manager_create_insert_edit_delete_flow() {
        let dir = std::env::temp_dir().join(format!("rustide-test-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = test_app();

        // Rail opens the manager; no database yet, refusals plain.
        let _ = app.update(Message::RailDatabase);
        assert_eq!(app.sidebar, Sidebar::Database);
        let _ = app.update(Message::DbRunSql);
        assert!(app
            .db_mgr
            .error
            .as_deref()
            .unwrap_or("")
            .contains("No database open"));

        // Create a database at the typed path.
        let path = dir.join("app.db");
        app.db_mgr.path_input = path.display().to_string();
        let _ = app.update(Message::DbCreatePath);
        assert!(app.db_mgr.db.is_some(), "error: {:?}", app.db_mgr.error);
        assert_eq!(app.settings.db_recents, vec![path.clone()]);

        // Create a table through the form.
        let _ = app.update(Message::DbToggleCreateTable);
        app.db_mgr.new_table_name = "people".to_string();
        let _ = app.update(Message::DbAddColumn);
        let _ = app.update(Message::DbNewColumnNameChanged(1, "name".to_string()));
        let _ = app.update(Message::DbNewColumnNotNullToggled(1, true));
        let _ = app.update(Message::DbCreateTable);
        assert_eq!(app.db_mgr.selected.as_deref(), Some("people"));
        assert_eq!(app.db_mgr.page.as_ref().unwrap().total, 0);

        // Insert via the edit strip (empty id auto-assigns).
        let _ = app.update(Message::DbEditFieldChanged(1, "Joel".to_string()));
        let _ = app.update(Message::DbInsertRow);
        let page = app.db_mgr.page.as_ref().unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.rows[0][1], DbValue::Text("Joel".to_string()));

        // Select, edit, save.
        let _ = app.update(Message::DbSelectRow(0));
        assert_eq!(app.db_mgr.edit_fields[1].text, "Joel");
        let _ = app.update(Message::DbEditFieldChanged(1, "Joel H".to_string()));
        let _ = app.update(Message::DbSaveRow);
        assert_eq!(
            app.db_mgr.page.as_ref().unwrap().rows[0][1],
            DbValue::Text("Joel H".to_string())
        );

        // Delete needs the confirm banner; No keeps the row.
        let _ = app.update(Message::DbDeleteRow);
        assert!(app.db_mgr.confirm.is_some());
        let _ = app.update(Message::DbConfirmNo);
        assert_eq!(app.db_mgr.page.as_ref().unwrap().total, 1);
        let _ = app.update(Message::DbDeleteRow);
        let _ = app.update(Message::DbConfirmYes);
        assert_eq!(app.db_mgr.page.as_ref().unwrap().total, 0);

        // SQL box: write + read back, error plain.
        app.db_mgr.sql_editor =
            EditorContent::with_text("INSERT INTO people (name) VALUES ('Erin')");
        let _ = app.update(Message::DbRunSql);
        assert!(matches!(
            app.db_mgr.query_result,
            Some(QueryOutcome::Changed {
                rows_affected: 1,
                ..
            })
        ));
        assert_eq!(app.db_mgr.page.as_ref().unwrap().total, 1);
        app.db_mgr.sql_editor = EditorContent::with_text("SELECT name FROM people");
        let _ = app.update(Message::DbRunSql);
        assert!(matches!(
            app.db_mgr.query_result,
            Some(QueryOutcome::Rows { .. })
        ));
        app.db_mgr.sql_editor = EditorContent::with_text("SELECT nope FROM people");
        let _ = app.update(Message::DbRunSql);
        assert!(app.db_mgr.error.as_deref().unwrap_or("").contains("nope"));

        // Drop needs confirm naming the row count; then close.
        let _ = app.update(Message::DbDropObject("people".to_string()));
        let prompt = app.db_mgr.confirm.as_ref().unwrap().prompt();
        assert!(
            prompt.contains("people") && prompt.contains("1 row"),
            "{prompt}"
        );
        let _ = app.update(Message::DbConfirmYes);
        assert!(app.db_mgr.schema.is_empty());
        let _ = app.update(Message::DbClose);
        assert!(app.db_mgr.db.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn db_manager_failed_open_keeps_previous_database() {
        let dir = std::env::temp_dir().join(format!("rustide-test-db-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = test_app();
        app.db_mgr.path_input = dir.join("good.db").display().to_string();
        let _ = app.update(Message::DbCreatePath);
        assert!(app.db_mgr.db.is_some());
        // A not-a-database file refuses and the good one stays open.
        let bad = dir.join("bad.db");
        std::fs::write(&bad, b"not a database").unwrap();
        app.db_mgr.path_input = bad.display().to_string();
        let _ = app.update(Message::DbOpenPath);
        assert!(app.db_mgr.db.is_some(), "previous database kept");
        assert!(app
            .db_mgr
            .error
            .as_deref()
            .unwrap_or("")
            .contains("not a SQLite database"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ai_rail_switches_and_collapses() {
        let mut app = test_app();
        let _ = app.update(Message::RailAi);
        assert_eq!(app.sidebar, Sidebar::Ai);
        assert!(!app.explorer_collapsed);
        // Collapsing the whole-centre panel returns the
        // retained designer whole pane.
        let _ = app.update(Message::RailAi);
        assert!(app.explorer_collapsed);
        assert!(app.designer_pane_visible());
        let _ = app.update(Message::RailFiles);
        assert_eq!(app.sidebar, Sidebar::Explorer);
        assert!(app.code_pane_visible());
    }

    #[test]
    fn ai_send_without_key_refuses_plainly() {
        let mut app = test_app();
        assert!(!app.settings.chat_is_configured());
        app.ai_panel.input = "hello".to_string();
        let _ = app.update(Message::AiSend);
        assert!(!app.ai_panel.busy, "nothing sent without a key");
        assert!(app
            .ai_panel
            .error
            .as_deref()
            .unwrap_or("")
            .contains("no API key"));
        assert!(app.ai_panel.entries.is_empty());
    }

    #[test]
    fn ai_context_pieces_follow_toggles() {
        let mut app = test_app();
        app.editor = EditorContent::with_text("fn main() {}\n");
        app.editor_path = Some(PathBuf::from("/proj/src/main.rs"));
        app.lsp_diagnostics.push(LspDiagnostic {
            file: PathBuf::from("/proj/src/main.rs"),
            line: 1,
            col: 1,
            severity: 1,
            message: "boom".to_string(),
        });
        let labels: Vec<String> = app
            .ai_context_pieces()
            .iter()
            .map(|p| p.label.clone())
            .collect();
        assert_eq!(
            labels.len(),
            2,
            "file + diagnostics, no selection: {labels:?}"
        );
        assert!(labels[0].contains("main.rs"));
        assert!(labels[1].contains("Diagnostics (1)"));
        // Toggles off = pieces gone (what preview shows is
        // what sends — same helper).
        app.ai_panel.include_file = false;
        app.ai_panel.include_diagnostics = false;
        assert!(app.ai_context_pieces().is_empty());
    }

    #[test]
    fn ai_proposed_edit_apply_reject_and_stale_refusal() {
        let mut app = test_app();
        let path = PathBuf::from("/proj/src/main.rs");
        app.editor = EditorContent::with_text("fn main() { old(); }\n");
        app.editor_path = Some(path.clone());
        app.sidebar = Sidebar::Ai;

        // Reject: editor untouched.
        app.ai_panel.proposed = Some(AiProposedEdit {
            path: path.clone(),
            old_text: "fn main() { old(); }\n".to_string(),
            new_text: "fn main() { new(); }".to_string(),
        });
        let _ = app.update(Message::AiRejectEdit);
        assert_eq!(app.editor.text(), "fn main() { old(); }\n");
        assert!(app.ai_panel.proposed.is_none());

        // Stale proposal (file changed since): Apply refuses.
        app.ai_panel.proposed = Some(AiProposedEdit {
            path: path.clone(),
            old_text: "something else entirely".to_string(),
            new_text: "fn main() { new(); }".to_string(),
        });
        let _ = app.update(Message::AiApplyEdit);
        assert_eq!(app.editor.text(), "fn main() { old(); }\n");
        assert!(app.ai_panel.proposed.is_some(), "kept for Reject");
        assert!(app
            .ai_panel
            .error
            .as_deref()
            .unwrap_or("")
            .contains("changed since"));

        // Fresh proposal: Apply goes through the editor.
        app.ai_panel.proposed = Some(AiProposedEdit {
            path: path.clone(),
            old_text: "fn main() { old(); }\n".to_string(),
            new_text: "fn main() { new(); }".to_string(),
        });
        let _ = app.update(Message::AiApplyEdit);
        assert_eq!(app.editor.text(), "fn main() { new(); }");
        assert!(app.editor_dirty, "applied edit is unsaved, like typing");
        assert!(app.ai_panel.proposed.is_none());
        assert_eq!(app.sidebar, Sidebar::Explorer);
    }

    #[test]
    fn ai_insert_block_at_cursor() {
        let mut app = test_app();
        app.editor = EditorContent::with_text("fn main() {}\n");
        app.editor_path = Some(PathBuf::from("/proj/src/main.rs"));
        app.ai_panel.entries.push(AiEntry::Assistant(
            "Try:\n```rust\nfn helper() {}\n```".to_string(),
        ));
        let _ = app.update(Message::AiInsertBlock(0, 0));
        assert!(
            app.editor.text().contains("fn helper() {}"),
            "{}",
            app.editor.text()
        );
        assert!(app.editor_dirty);
    }

    #[test]
    fn ai_mcp_add_validates_and_dedupes() {
        // MCP list management lives in Settings now.
        let mut app = test_app();
        // Empty form refuses plainly.
        let _ = app.update(Message::SettingsMcpAdd);
        assert!(app.settings_notice.is_some());
        assert!(app.settings.mcp_servers.is_empty());
        // Malformed settings file: add is refused, list intact.
        app.settings_error = Some("malformed".to_string());
        app.settings_mcp_name = "files".to_string();
        app.settings_mcp_command = "npx".to_string();
        app.settings_mcp_args = "-y server-filesystem".to_string();
        let _ = app.update(Message::SettingsMcpAdd);
        assert!(app.settings.mcp_servers.is_empty());
        assert!(app.settings_notice.is_some());
        // Valid add persists to the (temp) settings file.
        app.settings_error = None;
        let _ = app.update(Message::SettingsMcpAdd);
        assert_eq!(app.settings.mcp_servers.len(), 1);
        let loaded = settings::load_settings_from(&app.settings_path).unwrap();
        assert_eq!(loaded.mcp_servers.len(), 1);
        // Duplicate name refused; remove works and persists.
        app.settings_mcp_name = "files".to_string();
        app.settings_mcp_command = "npx".to_string();
        let _ = app.update(Message::SettingsMcpAdd);
        assert_eq!(app.settings.mcp_servers.len(), 1);
        let _ = app.update(Message::SettingsMcpRemove("files".to_string()));
        assert!(app.settings.mcp_servers.is_empty());
        let loaded = settings::load_settings_from(&app.settings_path).unwrap();
        assert!(loaded.mcp_servers.is_empty());
    }

    #[test]
    fn settings_dialog_open_close_and_persistence() {
        let mut app = test_app();
        assert!(!app.show_settings_dialog);
        let _ = app.update(Message::SettingsOpen);
        assert!(app.show_settings_dialog);
        // AI fields + key save on Close.
        let _ = app.update(Message::SettingsChatModelChanged("gpt-x".to_string()));
        let _ = app.update(Message::SettingsKeyChanged("sk-test-1234".to_string()));
        let _ = app.update(Message::SettingsClose);
        assert!(!app.show_settings_dialog);
        assert!(app.settings_key_input.is_empty());
        let loaded = settings::load_settings_from(&app.settings_path).unwrap();
        assert_eq!(loaded.chat_model, "gpt-x");
        assert_eq!(loaded.api_key, "sk-test-1234");
        assert!(loaded.chat_is_configured());
        // Close without saving leaves the file alone.
        let _ = app.update(Message::SettingsOpen);
        let _ = app.update(Message::SettingsChatModelChanged("gpt-y".to_string()));
        let _ = app.update(Message::SettingsCloseWithoutSaving);
        assert!(!app.show_settings_dialog);
        let loaded = settings::load_settings_from(&app.settings_path).unwrap();
        assert_eq!(loaded.chat_model, "gpt-x");
    }

    #[test]
    fn settings_malformed_file_needs_second_informed_save() {
        let mut app = test_app();
        std::fs::create_dir_all(app.settings_path.parent().unwrap()).unwrap();
        std::fs::write(&app.settings_path, "(base_url: ").unwrap();
        app.settings_error = Some("malformed".to_string());
        let _ = app.update(Message::SettingsOpen);
        // Theme change applies live but does not overwrite.
        let _ = app.update(Message::SettingsThemeSelected(ThemeId::PlutoLight));
        assert_eq!(app.settings.theme, ThemeId::PlutoLight);
        assert_eq!(
            std::fs::read_to_string(&app.settings_path).unwrap(),
            "(base_url: "
        );
        // First Close only arms + warns, dialog stays open.
        let _ = app.update(Message::SettingsClose);
        assert!(app.show_settings_dialog);
        assert!(app.settings_overwrite_armed);
        assert_eq!(
            std::fs::read_to_string(&app.settings_path).unwrap(),
            "(base_url: "
        );
        // Second informed Close overwrites and closes.
        let _ = app.update(Message::SettingsClose);
        assert!(!app.show_settings_dialog);
        let loaded = settings::load_settings_from(&app.settings_path).unwrap();
        assert_eq!(loaded.theme, ThemeId::PlutoLight);
    }

    #[test]
    fn settings_theme_font_tab_toggles_apply_and_persist() {
        let mut app = test_app();
        let _ = app.update(Message::SettingsThemeSelected(ThemeId::PlutoLight));
        assert_eq!(app.palette().background, "#F4F6F8");
        assert_eq!(app.palette().text, "#17202A");
        let _ = app.update(Message::SettingsFontSizeChanged(18));
        assert_eq!(app.settings.editor_font_size, 18);
        let _ = app.update(Message::SettingsFontSizeChanged(99));
        assert_eq!(
            app.settings.editor_font_size,
            settings::EDITOR_FONT_SIZE_MAX
        );
        let _ = app.update(Message::SettingsTabWidthSelected(2));
        assert_eq!(app.settings.tab_width, 2);
        let _ = app.update(Message::SettingsTabWidthSelected(3));
        assert_eq!(app.settings.tab_width, settings::TAB_WIDTH_DEFAULT);
        for (message, check) in [
            (Message::SettingsWordWrapToggled(false), "wrap"),
            (Message::SettingsShowStatusBarToggled(false), "status"),
            (Message::SettingsShowBottomPanelToggled(false), "bottom"),
            (Message::SettingsShowOutlineToggled(false), "outline"),
            (Message::SettingsShowBreadcrumbsToggled(false), "crumbs"),
            (Message::SettingsGridSnapToggled(true), "snap"),
        ] {
            let _ = app.update(message);
            let _ = check;
        }
        assert!(!app.settings.editor_word_wrap);
        assert!(!app.settings.show_status_bar);
        assert!(!app.settings.show_bottom_panel);
        assert!(!app.settings.show_outline);
        assert!(!app.settings.show_breadcrumbs);
        // Retired startup field: no toggle anywhere, value
        // untouched (designer always starts docked).
        assert!(app.settings.open_designer_on_startup);
        assert!(app.settings.designer_grid_snap);
        let loaded = settings::load_settings_from(&app.settings_path).unwrap();
        assert_eq!(loaded, app.settings);
    }

    #[test]
    fn editor_tab_and_unindent_follow_tab_width() {
        let mut app = test_app();
        app.settings.tab_width = 4;
        app.editor = EditorContent::with_text("fn main() {}\n");
        let _ = app.update(Message::EditorTab);
        assert_eq!(app.editor.text(), "    fn main() {}\n");
        let _ = app.update(Message::EditorUnindent);
        assert_eq!(app.editor.text(), "fn main() {}\n");
        // Mid-line Tab goes to the next tab stop.
        app.editor.move_to(cosmic::widget::text_editor::Cursor {
            position: cosmic::widget::text_editor::Position { line: 0, column: 2 },
            selection: None,
        });
        let _ = app.update(Message::EditorTab);
        assert_eq!(app.editor.text(), "fn   main() {}\n");
        // Tab width 2.
        app.settings.tab_width = 2;
        app.editor = EditorContent::with_text("x\n");
        let _ = app.update(Message::EditorTab);
        assert_eq!(app.editor.text(), "  x\n");
    }

    #[test]
    fn designer_grid_snap_placement_and_drag() {
        assert_eq!(snap_to_grid(23.0, false), 23.0);
        assert_eq!(snap_to_grid(23.0, true), 20.0);
        assert_eq!(snap_to_grid(31.0, true), 40.0);
        let mut app = test_app();
        app.form = Some(Form::new("FMain", 640, 480));
        app.settings.designer_grid_snap = true;
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 23.0, 47.0));
        let form = app.form.as_ref().unwrap();
        assert_eq!((form.controls[0].x, form.controls[0].y), (20, 40));
        let _ = app.update(Message::CanvasDragTo(63.0, 88.0));
        let form = app.form.as_ref().unwrap();
        assert_eq!((form.controls[0].x, form.controls[0].y), (60, 80));
        // Snap off: free placement/drag (the confirmed drag).
        app.settings.designer_grid_snap = false;
        let _ = app.update(Message::CanvasDragTo(63.0, 88.0));
        let form = app.form.as_ref().unwrap();
        assert_eq!((form.controls[0].x, form.controls[0].y), (63, 88));
    }

    #[test]
    fn designer_resize_handles_snap_and_undo_as_one_gesture() {
        let mut app = test_app();
        app.form = Some(Form::new("FMain", 640, 480));
        app.settings.designer_grid_snap = false;
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 100.0, 80.0));
        let placed = app.form.as_ref().unwrap().controls[0].clone();
        assert_eq!((placed.x, placed.y), (100, 80));

        // Free resize from the SE handle: W/H grow, X/Y stay.
        let _ = app.update(Message::CanvasResizeBegin(ResizeHandle::Se));
        let _ = app.update(Message::CanvasResizeTo(30.0, 20.0));
        let _ = app.update(Message::CanvasResizeTo(40.0, 24.0));
        let _ = app.update(Message::CanvasDragEnd);
        let c = &app.form.as_ref().unwrap().controls[0];
        assert_eq!(
            (c.x, c.y, c.w, c.h),
            (100, 80, placed.w + 40, placed.h + 24)
        );
        assert!(app.form_dirty);
        // The whole gesture is ONE undo entry (plus the
        // Tier 1 place entry underneath it).
        assert_eq!(app.form_undo_stack.len(), 2);
        let _ = app.update(Message::FormUndo);
        let c = &app.form.as_ref().unwrap().controls[0];
        assert_eq!((c.x, c.y, c.w, c.h), (100, 80, placed.w, placed.h));
        let _ = app.update(Message::FormRedo);
        let c = &app.form.as_ref().unwrap().controls[0];
        assert_eq!((c.w, c.h), (placed.w + 40, placed.h + 24));

        // Snap on: the moving (right) edge lands on the
        // 20-unit grid; the anchored left edge does not move.
        app.settings.designer_grid_snap = true;
        let _ = app.update(Message::CanvasResizeBegin(ResizeHandle::E));
        let _ = app.update(Message::CanvasResizeTo(13.0, 0.0));
        let _ = app.update(Message::CanvasDragEnd);
        let c = &app.form.as_ref().unwrap().controls[0];
        assert_eq!(c.x, 100);
        assert_eq!((c.x + c.w as i32) % 20, 0, "right edge on grid");

        // NW handle with snap: left/top edges snap, the
        // right/bottom edges stay anchored.
        let before = app.form.as_ref().unwrap().controls[0].clone();
        let _ = app.update(Message::CanvasResizeBegin(ResizeHandle::Nw));
        let _ = app.update(Message::CanvasResizeTo(-33.0, -27.0));
        let _ = app.update(Message::CanvasDragEnd);
        let c = &app.form.as_ref().unwrap().controls[0];
        assert_eq!(c.x % 20, 0, "left edge on grid");
        assert_eq!(c.y % 20, 0, "top edge on grid");
        assert_eq!(c.x + c.w as i32, before.x + before.w as i32);
        assert_eq!(c.y + c.h as i32, before.y + before.h as i32);

        // A handle click with no drag leaves no undo entry.
        let entries = app.form_undo_stack.len();
        let _ = app.update(Message::CanvasResizeBegin(ResizeHandle::Se));
        let _ = app.update(Message::CanvasDragEnd);
        assert_eq!(app.form_undo_stack.len(), entries);
    }

    #[test]
    fn tier1_nudge_select_all_delete_duplicate_paste_lock_undo() {
        let mut app = test_app();
        app.form = Some(Form::new("FMain", 640, 480));
        app.designer_active = DesignerActive::Form(0);
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 100.0, 80.0));
        let _ = app.update(Message::CanvasPlace(ControlKind::Label, 100.0, 140.0));
        assert_eq!(app.form_undo_stack.len(), 2, "place is undoable");
        // Nudge primary (Label) 1 unit, then grid step.
        app.designer_nudge(1, 0, false);
        app.designer_nudge(20, 0, false);
        let form = app.form.as_ref().unwrap();
        assert_eq!(form.controls[1].x, 121);
        assert_eq!(app.form_undo_stack.len(), 3, "nudge run coalesces");
        // Ctrl+arrow resize.
        app.designer_nudge(20, 0, true);
        assert_eq!(app.form.as_ref().unwrap().controls[1].w, 140);
        // Select-all via keyboard path state, delete both,
        // one undo restores both.
        app.selected_controls = app
            .form
            .as_ref()
            .unwrap()
            .controls
            .iter()
            .map(|c| c.id.clone())
            .collect();
        app.selected_control = app.selected_controls.last().cloned();
        let entries = app.form_undo_stack.len();
        app.designer_delete_selected();
        assert!(app.form.as_ref().unwrap().controls.is_empty());
        assert_eq!(app.form_undo_stack.len(), entries + 1);
        let _ = app.update(Message::FormUndo);
        assert_eq!(app.form.as_ref().unwrap().controls.len(), 2);
        // Duplicate + copy/paste with unique names.
        app.set_selection(Some(app.form.as_ref().unwrap().controls[0].id.clone()));
        let _ = app.update(Message::DuplicateSelected);
        assert_eq!(app.form.as_ref().unwrap().controls.len(), 3);
        assert_eq!(app.form.as_ref().unwrap().controls[2].name, "Button2");
        let _ = app.update(Message::CopySelected);
        let _ = app.update(Message::PasteControls);
        assert_eq!(app.form.as_ref().unwrap().controls.len(), 4);
        assert_eq!(app.form.as_ref().unwrap().controls[3].name, "Button3");
        // Lock blocks delete/nudge; unlock restores.
        let _ = app.update(Message::ToggleLockSelected);
        let locked_id = app.selected_control.clone().unwrap();
        app.designer_nudge(10, 0, false);
        let before_x = app.form.as_ref().unwrap().control(&locked_id).unwrap().x;
        app.designer_delete_selected();
        assert!(app.form.as_ref().unwrap().control(&locked_id).is_some());
        assert_eq!(
            app.form.as_ref().unwrap().control(&locked_id).unwrap().x,
            before_x
        );
        // Properties typing coalesces into one undo entry.
        app.set_selection(Some(locked_id));
        let entries = app.form_undo_stack.len();
        let _ = app.update(Message::PropTextChanged("H".into()));
        let _ = app.update(Message::PropTextChanged("He".into()));
        let _ = app.update(Message::PropTextChanged("Hello".into()));
        assert_eq!(app.form_undo_stack.len(), entries + 1);
        let _ = app.update(Message::FormUndo);
        assert_ne!(
            app.selected_control().map(|c| c.text.as_str()),
            Some("Hello")
        );
    }

    #[test]
    fn tier1_drag_snaps_to_other_control_with_guide() {
        let mut app = test_app();
        app.form = Some(Form::new("FMain", 640, 480));
        app.designer_active = DesignerActive::Form(0);
        app.settings.designer_grid_snap = false;
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 100.0, 80.0));
        let _ = app.update(Message::CanvasPlace(ControlKind::Label, 300.0, 80.0));
        // Drag Label left edge to 223: snaps to Button's
        // right edge (220) and shows a vertical guide.
        let _ = app.update(Message::CanvasDragTo(223.0, 84.0));
        let form = app.form.as_ref().unwrap();
        assert_eq!(form.controls[1].x, 220);
        assert!(app
            .designer_guides
            .iter()
            .any(|g| g.vertical && g.position == 220.0));
        let _ = app.update(Message::CanvasDragEnd);
        assert!(app.designer_guides.is_empty());
    }

    #[test]
    fn tier1_form_properties_fg_swatches_and_hierarchy_select() {
        let mut app = test_app();
        app.form = Some(Form::new("FMain", 640, 480));
        app.designer_active = DesignerActive::Form(0);
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 500.0, 400.0));
        // Form properties with nothing selected.
        app.clear_selection();
        let _ = app.update(Message::FormTitleChanged("Hello Window".into()));
        let _ = app.update(Message::FormWChanged("320".into()));
        let _ = app.update(Message::FormSwatchBg("#434343".into()));
        let form = app.form.as_ref().unwrap();
        assert_eq!(form.display_title(), "Hello Window");
        assert_eq!(form.width, 320);
        assert_eq!(form.bg, "#434343");
        // Shrinking the form kept the control inside it.
        assert!(form.controls[0].x + form.controls[0].w as i32 <= 320);
        // Fg field + swatches on the control.
        let id = form.controls[0].id.clone();
        app.set_selection(Some(id.clone()));
        let _ = app.update(Message::PropFgChanged("#CF7DFF".into()));
        let _ = app.update(Message::PropSwatchBg("#3E88FF".into()));
        let c = app.selected_control().unwrap();
        assert_eq!(c.fg, "#CF7DFF");
        assert_eq!(c.bg, "#3E88FF");
        // Hierarchy click selects even a hidden control.
        let _ = app.update(Message::PropVisibleToggled(false));
        app.clear_selection();
        let _ = app.update(Message::CanvasSelect(Some(id.clone())));
        assert_eq!(app.selected_control.as_deref(), Some(id.as_str()));
        // Events list data: Button offers Click first.
        assert_eq!(ControlKind::Button.events()[0], "Click");
        assert!(!app.handler_exists("button1_click"));
    }

    #[test]
    fn tier1_designer_shortcuts_f4_f6_f12_and_ctrl_s() {
        let mut app = test_app();
        app.form = Some(Form::new("FMain", 640, 480));
        app.designer_active = DesignerActive::Form(0);
        app.designer_focused = true;
        let id = window::Id::unique();
        let none = keyboard::Modifiers::empty();
        let _ = app.handle_key(id, keyboard::Key::Named(keyboard::key::Named::F4), none);
        assert!(!app.settings.show_properties);
        let _ = app.handle_key(id, keyboard::Key::Named(keyboard::key::Named::F4), none);
        assert!(app.settings.show_properties);
        let _ = app.handle_key(id, keyboard::Key::Named(keyboard::key::Named::F6), none);
        assert!(!app.settings.show_toolbox);
        // F12 designer -> code -> designer.
        assert!(app.designer_pane_visible());
        let _ = app.handle_key(id, keyboard::Key::Named(keyboard::key::Named::F12), none);
        assert!(!app.designer_pane_visible());
        let _ = app.handle_key(id, keyboard::Key::Named(keyboard::key::Named::F12), none);
        assert!(app.designer_pane_visible());
        // Arrow nudge + Ctrl+A + Esc through the key path.
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 100.0, 80.0));
        app.designer_focused = true;
        let _ = app.handle_key(
            id,
            keyboard::Key::Named(keyboard::key::Named::ArrowRight),
            none,
        );
        assert_eq!(app.form.as_ref().unwrap().controls[0].x, 101);
        let ctrl = keyboard::Modifiers::CTRL;
        let _ = app.handle_key(id, keyboard::Key::Character("a".into()), ctrl);
        assert_eq!(app.selected_controls.len(), 1);
        let _ = app.handle_key(id, keyboard::Key::Named(keyboard::key::Named::Escape), none);
        assert!(app.selected_control.is_none());
    }

    // --- Tier 2 multi-select completion ---

    fn logged(app: &App, needle: &str) -> bool {
        app.console_lines.iter().any(|l| l.text.contains(needle))
    }

    #[test]
    fn tier2_ctrl_click_toggle_and_lasso_select() {
        let mut app = test_app();
        app.form = Some(Form::new("FMain", 640, 480));
        app.designer_active = DesignerActive::Form(0);
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 100.0, 80.0));
        let _ = app.update(Message::CanvasPlace(ControlKind::Label, 300.0, 80.0));
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 100.0, 200.0));
        let ids: Vec<String> = app
            .form
            .as_ref()
            .unwrap()
            .controls
            .iter()
            .map(|c| c.id.clone())
            .collect();
        // Ctrl-click adds (new primary), removes non-primary
        // (primary kept), removes primary (falls back).
        app.set_selection(Some(ids[0].clone()));
        let _ = app.update(Message::CanvasToggleSelect(ids[1].clone()));
        assert_eq!(app.selected_controls, vec![ids[0].clone(), ids[1].clone()]);
        assert_eq!(app.selected_control.as_deref(), Some(ids[1].as_str()));
        let _ = app.update(Message::CanvasToggleSelect(ids[0].clone()));
        assert_eq!(app.selected_controls, vec![ids[1].clone()]);
        assert_eq!(app.selected_control.as_deref(), Some(ids[1].as_str()));
        let _ = app.update(Message::CanvasToggleSelect(ids[1].clone()));
        assert!(app.selected_controls.is_empty());
        assert!(app.selected_control.is_none());
        assert!(logged(&app, "Removed Label1 from selection"));
        // Ctrl-click empty: visible no-op, set unchanged.
        app.set_selection(Some(ids[0].clone()));
        let _ = app.update(Message::CanvasCtrlEmptyClick);
        assert_eq!(app.selected_controls, vec![ids[0].clone()]);
        assert!(logged(&app, "Ctrl-click on empty space"));
        // Lasso intersecting (band clips Button1's corner):
        // replaces the set, primary is the last caught.
        let _ = app.update(Message::CanvasLassoSelect(
            (200.0, 100.0, 60.0, 20.0),
            false,
        ));
        assert_eq!(app.selected_controls, vec![ids[0].clone()]);
        // Additive lasso unions.
        let _ = app.update(Message::CanvasLassoSelect((290.0, 70.0, 150.0, 50.0), true));
        assert_eq!(app.selected_controls, vec![ids[0].clone(), ids[1].clone()]);
        assert_eq!(app.selected_control.as_deref(), Some(ids[1].as_str()));
        // Additive band catching nothing: unchanged + logged.
        let _ = app.update(Message::CanvasLassoSelect((500.0, 400.0, 50.0, 50.0), true));
        assert_eq!(app.selected_controls.len(), 2);
        assert!(logged(&app, "Lasso caught nothing"));
        // Plain band catching nothing clears.
        let _ = app.update(Message::CanvasLassoSelect(
            (500.0, 400.0, 50.0, 50.0),
            false,
        ));
        assert!(app.selected_controls.is_empty());
        // Hidden controls are not lasso-selectable.
        app.set_selection(Some(ids[1].clone()));
        let _ = app.update(Message::PropVisibleToggled(false));
        let _ = app.update(Message::CanvasLassoSelect(
            (290.0, 70.0, 150.0, 50.0),
            false,
        ));
        assert!(app.selected_controls.is_empty(), "hidden Label1 skipped");
    }

    #[test]
    fn tier2_group_drag_moves_set_locked_stays_one_undo() {
        let mut app = test_app();
        app.form = Some(Form::new("FMain", 640, 480));
        app.designer_active = DesignerActive::Form(0);
        app.settings.designer_grid_snap = false;
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 100.0, 80.0));
        let _ = app.update(Message::CanvasPlace(ControlKind::Label, 300.0, 80.0));
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 100.0, 200.0));
        let ids: Vec<String> = app
            .form
            .as_ref()
            .unwrap()
            .controls
            .iter()
            .map(|c| c.id.clone())
            .collect();
        // Lock the third, select all three.
        app.set_selection(Some(ids[2].clone()));
        let _ = app.update(Message::ToggleLockSelected);
        app.selected_controls = ids.clone();
        app.selected_control = Some(ids[0].clone());
        let entries = app.form_undo_stack.len();
        // Drag member 1 by (+40, +40) in two moves: member 2
        // follows by the same delta, locked member 3 stays,
        // the whole gesture is one undo entry.
        let _ = app.update(Message::CanvasDragBegin(ids[0].clone()));
        let _ = app.update(Message::CanvasDragTo(120.0, 100.0));
        let _ = app.update(Message::CanvasDragTo(140.0, 120.0));
        let _ = app.update(Message::CanvasDragEnd);
        let form = app.form.as_ref().unwrap();
        assert_eq!((form.controls[0].x, form.controls[0].y), (140, 120));
        assert_eq!((form.controls[1].x, form.controls[1].y), (340, 120));
        assert_eq!((form.controls[2].x, form.controls[2].y), (100, 200));
        assert_eq!(app.form_undo_stack.len(), entries + 1, "one undo entry");
        let _ = app.update(Message::FormUndo);
        let form = app.form.as_ref().unwrap();
        assert_eq!((form.controls[0].x, form.controls[1].x), (100, 300));
        let _ = app.update(Message::FormRedo);
        // Rigid clamp: dragging far past the corner stops
        // the set at the form edge, relative offsets kept.
        let _ = app.update(Message::CanvasDragBegin(ids[0].clone()));
        let _ = app.update(Message::CanvasDragTo(5000.0, 5000.0));
        let _ = app.update(Message::CanvasDragEnd);
        let form = app.form.as_ref().unwrap();
        assert_eq!(form.controls[1].x + form.controls[1].w as i32, 640);
        assert_eq!(form.controls[0].x, 640 - 120 - 200);
        assert_eq!(form.controls[0].y + form.controls[0].h as i32, 480);
        assert_eq!((form.controls[2].x, form.controls[2].y), (100, 200));
        // Grabbing the locked member cannot start the drag.
        let before: Vec<(i32, i32)> = app
            .form
            .as_ref()
            .unwrap()
            .controls
            .iter()
            .map(|c| (c.x, c.y))
            .collect();
        let _ = app.update(Message::CanvasDragBegin(ids[2].clone()));
        let _ = app.update(Message::CanvasDragTo(300.0, 300.0));
        let _ = app.update(Message::CanvasDragEnd);
        let after: Vec<(i32, i32)> = app
            .form
            .as_ref()
            .unwrap()
            .controls
            .iter()
            .map(|c| (c.x, c.y))
            .collect();
        assert_eq!(before, after);
        assert!(logged(&app, "cannot start a group drag"));
        // Grid snap acts on the grabbed member, delta follows.
        let _ = app.update(Message::FormUndo);
        app.settings.designer_grid_snap = true;
        let _ = app.update(Message::CanvasDragBegin(ids[0].clone()));
        let _ = app.update(Message::CanvasDragTo(173.0, 147.0));
        let _ = app.update(Message::CanvasDragEnd);
        let form = app.form.as_ref().unwrap();
        assert_eq!((form.controls[0].x, form.controls[0].y), (180, 140));
        assert_eq!((form.controls[1].x, form.controls[1].y), (380, 140));
    }

    #[test]
    fn tier2_group_resize_scales_set_locked_excluded_one_undo() {
        let mut app = test_app();
        app.form = Some(Form::new("FMain", 640, 480));
        app.designer_active = DesignerActive::Form(0);
        app.settings.designer_grid_snap = false;
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 100.0, 80.0));
        let _ = app.update(Message::CanvasPlace(ControlKind::Label, 300.0, 200.0));
        let ids: Vec<String> = app
            .form
            .as_ref()
            .unwrap()
            .controls
            .iter()
            .map(|c| c.id.clone())
            .collect();
        app.set_selection(Some(ids[0].clone()));
        let _ = app.update(Message::CanvasToggleSelect(ids[1].clone()));
        let entries = app.form_undo_stack.len();
        // Bbox (100,80,320,144); SE drag (+160,+72) scales
        // both axes by 1.5.
        let _ = app.update(Message::CanvasResizeBegin(ResizeHandle::Se));
        let _ = app.update(Message::CanvasResizeTo(80.0, 36.0));
        let _ = app.update(Message::CanvasResizeTo(160.0, 72.0));
        let _ = app.update(Message::CanvasDragEnd);
        let form = app.form.as_ref().unwrap();
        assert_eq!(
            (
                form.controls[0].x,
                form.controls[0].y,
                form.controls[0].w,
                form.controls[0].h
            ),
            (100, 80, 180, 54)
        );
        assert_eq!(
            (
                form.controls[1].x,
                form.controls[1].y,
                form.controls[1].w,
                form.controls[1].h
            ),
            (400, 260, 180, 36)
        );
        assert_eq!(app.form_undo_stack.len(), entries + 1, "one undo entry");
        let _ = app.update(Message::FormUndo);
        let form = app.form.as_ref().unwrap();
        assert_eq!((form.controls[0].w, form.controls[1].x), (120, 300));
        // Locked member excluded from the box and unscaled.
        app.set_selection(Some(ids[1].clone()));
        let _ = app.update(Message::ToggleLockSelected);
        let _ = app.update(Message::CanvasToggleSelect(ids[0].clone()));
        let _ = app.update(Message::CanvasResizeBegin(ResizeHandle::Se));
        let _ = app.update(Message::CanvasResizeTo(60.0, 0.0));
        let _ = app.update(Message::CanvasDragEnd);
        let form = app.form.as_ref().unwrap();
        assert_eq!(form.controls[0].w, 180);
        assert_eq!(
            (form.controls[1].x, form.controls[1].y, form.controls[1].w),
            (300, 200, 120)
        );
    }

    #[test]
    fn tier2_layout_ops_buttons_keys_and_locked_skip() {
        let mut app = test_app();
        app.form = Some(Form::new("FMain", 640, 480));
        app.designer_active = DesignerActive::Form(0);
        app.designer_focused = true;
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 100.0, 80.0));
        let _ = app.update(Message::CanvasPlace(ControlKind::Label, 300.0, 140.0));
        let _ = app.update(Message::CanvasPlace(ControlKind::Button, 200.0, 260.0));
        // Primary (Button2) becomes the narrow one.
        let _ = app.update(Message::PropWChanged("60".into()));
        let ids: Vec<String> = app
            .form
            .as_ref()
            .unwrap()
            .controls
            .iter()
            .map(|c| c.id.clone())
            .collect();
        app.selected_controls = ids.clone();
        app.selected_control = Some(ids[2].clone());
        // Distribute horizontal: span 100..420, widths
        // 120+120+60, equal 10-unit gaps, outermost fixed
        // (Label stays at 300, Button2 moves to 230).
        let entries = app.form_undo_stack.len();
        let _ = app.update(Message::DesignerLayoutOp(LayoutOp::DistributeHorizontal));
        let form = app.form.as_ref().unwrap();
        assert_eq!(
            (form.controls[0].x, form.controls[1].x, form.controls[2].x),
            (100, 300, 230)
        );
        assert_eq!(app.form_undo_stack.len(), entries + 1);
        // Align left via Ctrl+Alt+L (designer key path).
        let id = window::Id::unique();
        let ctrl_alt = keyboard::Modifiers::CTRL | keyboard::Modifiers::ALT;
        let _ = app.handle_key(id, keyboard::Key::Character("l".into()), ctrl_alt);
        let form = app.form.as_ref().unwrap();
        assert!(form.controls.iter().all(|c| c.x == 100));
        // Repeating it moves nothing and adds no undo entry.
        let entries = app.form_undo_stack.len();
        let _ = app.update(Message::DesignerLayoutOp(LayoutOp::AlignLeft));
        assert_eq!(app.form_undo_stack.len(), entries);
        assert!(logged(&app, "already there"));
        // Same width copies the primary's 60.
        let _ = app.update(Message::DesignerLayoutOp(LayoutOp::SameWidth));
        let form = app.form.as_ref().unwrap();
        assert!(form.controls.iter().all(|c| c.w == 60));
        // Lock the Label; align right skips it and says so.
        app.set_selection(Some(ids[1].clone()));
        let _ = app.update(Message::ToggleLockSelected);
        app.selected_controls = ids.clone();
        app.selected_control = Some(ids[2].clone());
        let _ = app.update(Message::DesignerLayoutOp(LayoutOp::AlignRight));
        let form = app.form.as_ref().unwrap();
        assert_eq!(form.controls[1].x, 100, "locked Label stays");
        assert_eq!((form.controls[0].x, form.controls[2].x), (100, 100));
        // Movable bbox was already right-aligned at x=100..
        // 160, so instead align top via key: movable move,
        // locked stays.
        let _ = app.handle_key(id, keyboard::Key::Character("t".into()), ctrl_alt);
        let form = app.form.as_ref().unwrap();
        assert_eq!((form.controls[0].y, form.controls[2].y), (80, 80));
        assert_eq!(form.controls[1].y, 140, "locked Label stays");
        assert!(logged(&app, "1 locked control skipped"));
        // Distribute with two movable: plain refusal.
        let entries = app.form_undo_stack.len();
        let _ = app.update(Message::DesignerLayoutOp(LayoutOp::DistributeVertical));
        assert_eq!(app.form_undo_stack.len(), entries);
        assert!(logged(&app, "needs at least 3"));
    }

    #[test]
    fn tier2_canvas_ctrl_click_lasso_esc_and_group_handles() {
        use cosmic::iced::core::event::Status;
        let mut data = canvas_data();
        let bounds = Rectangle::new(Point::new(0.0, 0.0), Size::new(640.0, 480.0));
        let mut state = CanvasState::default();
        let press = |data: &FormCanvasData, state: &mut CanvasState, x: f32, y: f32| {
            data.update(
                state,
                &canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                bounds,
                mouse::Cursor::Available(Point::new(x, y)),
            )
            .map(|a| a.into_inner())
        };
        let release = |data: &FormCanvasData, state: &mut CanvasState| {
            data.update(
                state,
                &canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                bounds,
                mouse::Cursor::Available(Point::new(0.0, 0.0)),
            )
            .map(|a| a.into_inner())
        };
        let button_id = data.form.controls[0].id.clone();
        // Ctrl tracked from keyboard events; Ctrl-click on
        // Button1 toggles instead of dragging.
        let _ = data.update(
            &mut state,
            &canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(keyboard::Modifiers::CTRL)),
            bounds,
            mouse::Cursor::Unavailable,
        );
        let (msg, _, _) = press(&data, &mut state, 150.0, 120.0).unwrap();
        assert!(matches!(msg, Some(Message::CanvasToggleSelect(id)) if id == button_id));
        assert!(state.drag.is_none(), "ctrl-click starts no drag");
        // Ctrl-press empty + drag + Esc: cancelled, captured
        // (so app-level Esc deselect cannot also fire).
        let (msg, _, _) = press(&data, &mut state, 10.0, 10.0).unwrap();
        assert!(msg.is_none(), "lasso press only redraws");
        let esc = keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Escape),
            modified_key: keyboard::Key::Named(keyboard::key::Named::Escape),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Escape),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::CTRL,
            text: None,
            repeat: false,
        };
        let (msg, _, status) = data
            .update(
                &mut state,
                &canvas::Event::Keyboard(esc),
                bounds,
                mouse::Cursor::Unavailable,
            )
            .map(|a| a.into_inner())
            .unwrap();
        assert!(matches!(msg, Some(Message::CanvasLassoCancelled)));
        assert_eq!(status, Status::Captured);
        assert!(release(&data, &mut state).is_none());
        // Plain lasso: press empty, drag, release selects.
        let _ = data.update(
            &mut state,
            &canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(
                keyboard::Modifiers::empty(),
            )),
            bounds,
            mouse::Cursor::Unavailable,
        );
        let _ = press(&data, &mut state, 10.0, 10.0);
        let _ = data.update(
            &mut state,
            &canvas::Event::Mouse(mouse::Event::CursorMoved {
                position: Point::new(250.0, 150.0),
            }),
            bounds,
            mouse::Cursor::Available(Point::new(250.0, 150.0)),
        );
        let (msg, _, _) = release(&data, &mut state).unwrap();
        assert!(
            matches!(msg, Some(Message::CanvasLassoSelect(band, false))
                if band == (10.0, 10.0, 240.0, 140.0)),
            "{msg:?}"
        );
        // Plain click on empty still deselects (on release).
        let _ = press(&data, &mut state, 10.0, 10.0);
        let (msg, _, _) = release(&data, &mut state).unwrap();
        assert!(matches!(msg, Some(Message::CanvasSelect(None))));
        // Place mode wins over lasso.
        data.pending = Some(ControlKind::Label);
        let (msg, _, _) = press(&data, &mut state, 10.0, 10.0).unwrap();
        assert!(matches!(
            msg,
            Some(Message::CanvasPlace(ControlKind::Label, _, _))
        ));
        data.pending = None;
        // Group handles: both selected, SE corner of the
        // bounding box (420, 224) starts a resize.
        data.selected = Some(button_id.clone());
        data.selected_set = data.form.controls.iter().map(|c| c.id.clone()).collect();
        let (msg, _, _) = press(&data, &mut state, 420.0, 224.0).unwrap();
        assert!(matches!(
            msg,
            Some(Message::CanvasResizeBegin(ResizeHandle::Se))
        ));
    }

    #[test]
    fn ai_options_live_in_settings_not_panel_or_icon_editor() {
        // Generation + chat read App::settings (the gear
        // dialog's struct); unconfigured refusals point at
        // Settings, and configuring there unblocks both.
        let mut app = test_app();
        app.icon_ed.prompt = "a planet".to_string();
        let _ = app.update(Message::IconGenerate);
        assert!(app
            .icon_ed
            .error
            .as_deref()
            .unwrap_or("")
            .contains("Settings"));
        app.ai_panel.input = "hello".to_string();
        let _ = app.update(Message::AiSend);
        assert!(app
            .ai_panel
            .error
            .as_deref()
            .unwrap_or("")
            .contains("Settings"));
        app.settings.api_key = "sk-test".to_string();
        assert!(app.settings.is_configured());
        assert!(app.settings.chat_is_configured());
    }

    /// Simulate one `UserInterface::build` diff pass the way
    /// iced_winit does it (drain named states, diff, clear),
    /// then walk the tree: a node with a stateful tag but
    /// `State::None` is exactly what panics in layout with
    /// "Downcast on stateless state" (Joel, 2026-12-13).
    fn build_frame(tree: &mut cosmic::iced::core::widget::Tree, mut element: Element<'_, Message>) {
        use cosmic::iced::core::widget::tree::{State, Tag, NAMED};
        NAMED.with(|named| {
            *named.borrow_mut() = tree.take_all_named();
        });
        tree.diff(element.as_widget_mut());
        NAMED.with(|named| named.borrow_mut().clear());
        fn walk(tree: &cosmic::iced::core::widget::Tree, path: &str, bad: &mut Vec<String>) {
            if tree.tag != Tag::stateless() && matches!(tree.state, State::None) {
                bad.push(format!("{path} id={:?}", tree.id));
            }
            for (i, child) in tree.children.iter().enumerate() {
                walk(child, &format!("{path}/{i}"), bad);
            }
        }
        let mut bad = Vec::new();
        walk(tree, "root", &mut bad);
        assert!(bad.is_empty(), "stateless-state nodes after diff: {bad:?}");
    }

    // --- Menu round: File/Edit/View, wizard, Find, Run/Stop ---

    #[test]
    fn menu_actions_map_to_real_messages() {
        use cosmic::widget::menu::action::MenuAction as _;
        assert!(matches!(
            MenuAction::NewProject.message(),
            Message::NewProjectDialog
        ));
        assert!(matches!(
            MenuAction::ImportProject.message(),
            Message::ImportProjectDialog
        ));
        assert!(matches!(
            MenuAction::SaveAs.message(),
            Message::SaveAsDialog
        ));
        assert!(matches!(MenuAction::Quit.message(), Message::Quit));
        assert!(matches!(MenuAction::Find.message(), Message::FindOpen));
        // View toggles carry the negated current value into
        // the same Settings messages the dialog sends.
        assert!(matches!(
            MenuAction::ViewBottomPanel(false).message(),
            Message::SettingsShowBottomPanelToggled(false)
        ));
        assert!(matches!(
            MenuAction::ViewToolbox(true).message(),
            Message::SettingsShowToolboxToggled(true)
        ));
        // Shortcut labels exist for the labelled items.
        let binds = App::menu_key_binds();
        assert!(binds.values().any(|a| *a == MenuAction::Find));
        assert!(binds.values().any(|a| *a == MenuAction::Quit));
        assert!(binds.values().any(|a| *a == MenuAction::SaveAs));
    }

    #[test]
    fn wizard_steps_validation_cancel_and_create() {
        let base = std::env::temp_dir().join(format!("rustide-wizard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let mut app = test_app();
        app.np_location = base.display().to_string();
        app.wizard_first_check = false;
        let _ = app.update(Message::NewProjectDialog);
        assert!(app.show_new_dialog);
        assert_eq!(app.wizard_step, 0);
        assert!(app.toolchain_report.is_some(), "toolchain detected on open");
        // Empty name cannot advance.
        let _ = app.update(Message::WizardNext);
        assert_eq!(app.wizard_step, 0);
        assert!(app.wizard_error.is_some());
        let _ = app.update(Message::NewProjectNameChanged("Wizard App".to_string()));
        let _ = app.update(Message::WizardNext);
        assert_eq!(app.wizard_step, 1);
        let _ = app.update(Message::WizardLicenseSelected(LicenseChoice::Mit));
        let _ = app.update(Message::WizardReadmeToggled(false));
        let _ = app.update(Message::WizardNext);
        assert_eq!(app.wizard_step, 2);
        let _ = app.update(Message::WizardToolchainSelected(Some("stable".to_string())));
        let _ = app.update(Message::WizardNext);
        assert_eq!(app.wizard_step, 3);
        // Back works; cancel creates nothing.
        let _ = app.update(Message::WizardBack);
        assert_eq!(app.wizard_step, 2);
        let _ = app.update(Message::NewProjectCancel);
        assert!(!app.show_new_dialog);
        assert!(!base.join("wizard-app").exists());
        // Reopen and create for real with the chosen options.
        let _ = app.update(Message::NewProjectDialog);
        app.wizard_step = 3;
        let _ = app.update(Message::NewProjectCreate);
        let dir = base.join("wizard-app");
        assert!(dir.join("Cargo.toml").exists());
        assert!(dir.join("forms/FMain.form.json").exists());
        assert!(dir.join("LICENSE").exists(), "MIT license written");
        assert!(!dir.join("README.md").exists(), "README toggled off");
        let toolchain = std::fs::read_to_string(dir.join("rust-toolchain.toml")).unwrap();
        assert!(toolchain.contains("channel = \"stable\""));
        let cargo = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert!(cargo.contains("license = \"MIT\""));
        assert_eq!(app.project.as_ref().map(|p| p.path.clone()), Some(dir));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn wizard_gambas_cards_validation_and_double_click_create() {
        let base =
            std::env::temp_dir().join(format!("rustide-wizard-cards-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let mut app = test_app();
        app.np_location = base.display().to_string();
        app.wizard_first_check = false;
        let _ = app.update(Message::NewProjectDialog);
        // Gambas default: Graphical selected, name empty,
        // Create gated off.
        assert_eq!(app.np_kind, ProjectKind::Graphical);
        assert!(!app.wizard_can_create());
        assert!(app.wizard_name_error().is_none(), "empty name is a hint");
        // Invalid names show inline and block Create/Options.
        let _ = app.update(Message::NewProjectNameChanged("123abc".to_string()));
        assert!(app.wizard_name_error().is_some());
        assert!(!app.wizard_can_create());
        let _ = app.update(Message::NewProjectCreate);
        assert!(app.show_new_dialog, "invalid create stays open");
        assert!(!base.join("123abc").exists());
        let _ = app.update(Message::WizardNext);
        assert_eq!(app.wizard_step, 0, "invalid name cannot advance");
        // Arrow keys move card selection in the 2-column grid:
        // Graphical (idx 2) -> Right KDE, Up Database,
        // Left Command-line, Down Graphical.
        let key = |app: &mut App, named| {
            let _ = app.handle_key(
                window::Id::unique(),
                keyboard::Key::Named(named),
                keyboard::Modifiers::default(),
            );
        };
        key(&mut app, keyboard::key::Named::ArrowRight);
        assert_eq!(app.np_kind, ProjectKind::Kde);
        key(&mut app, keyboard::key::Named::ArrowUp);
        assert_eq!(app.np_kind, ProjectKind::Database);
        key(&mut app, keyboard::key::Named::ArrowLeft);
        assert_eq!(app.np_kind, ProjectKind::Console);
        key(&mut app, keyboard::key::Named::ArrowDown);
        assert_eq!(app.np_kind, ProjectKind::Graphical);
        // Escape cancels with no side effects.
        key(&mut app, keyboard::key::Named::Escape);
        assert!(!app.show_new_dialog);
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
        // Double-click the Database card creates it directly.
        let _ = app.update(Message::NewProjectDialog);
        let _ = app.update(Message::NewProjectNameChanged("Notes App".to_string()));
        assert!(app.wizard_can_create());
        let _ = app.update(Message::NewProjectKindDoubleClicked(ProjectKind::Database));
        let dir = base.join("notes-app");
        assert!(dir.join("src/db.rs").exists());
        assert!(dir.join("forms/FMain.form.json").exists());
        assert!(!app.show_new_dialog);
        assert_eq!(
            app.project.as_ref().map(|p| p.kind),
            Some(ProjectKind::Database),
            "opened project recognised as Database"
        );
        // Existing non-empty target is refused inline.
        let _ = app.update(Message::NewProjectDialog);
        let _ = app.update(Message::NewProjectNameChanged("Notes App".to_string()));
        assert!(app.wizard_name_error().is_some());
        assert!(!app.wizard_can_create());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn import_flow_inspects_then_opens_with_agreed_additions() {
        let base = std::env::temp_dir().join(format!("rustide-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("src")).unwrap();
        std::fs::write(base.join("Cargo.toml"), "[package]\nname = \"imp\"\n").unwrap();
        std::fs::write(base.join("src/main.rs"), "fn main() {}\n").unwrap();
        let mut app = test_app();
        let _ = app.update(Message::ImportProjectPicked(Some(
            base.display().to_string(),
        )));
        let report = app.import_report.clone().expect("report");
        assert_eq!(report.kind, ProjectKind::Console);
        assert!(report.refusal.is_none());
        assert!(
            !base.join("forms").exists(),
            "nothing created before confirm"
        );
        let _ = app.update(Message::ImportConfirm);
        assert!(base.join("forms").is_dir(), "agreed forms/ created");
        assert_eq!(
            app.project.as_ref().map(|p| p.path.clone()),
            Some(base.clone())
        );
        // Plain folder is refused plainly.
        let plain =
            std::env::temp_dir().join(format!("rustide-import-plain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&plain);
        std::fs::create_dir_all(&plain).unwrap();
        let mut app = test_app();
        let _ = app.update(Message::ImportProjectPicked(Some(
            plain.display().to_string(),
        )));
        assert!(app
            .import_report
            .as_ref()
            .and_then(|r| r.refusal.clone())
            .is_some());
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&plain);
    }

    #[test]
    fn save_as_switches_path_and_quit_guard() {
        let base = std::env::temp_dir().join(format!("rustide-saveas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let old = base.join("old.rs");
        std::fs::write(&old, "fn old() {}\n").unwrap();
        let mut app = test_app();
        app.load_code_file(&old);
        app.editor = EditorContent::with_text("fn new() {}\n");
        app.editor_dirty = true;
        // Quit with unsaved changes asks first.
        let _ = app.update(Message::Quit);
        assert!(app.show_quit_dialog);
        let _ = app.update(Message::QuitCancel);
        assert!(!app.show_quit_dialog);
        // Save As writes the new path and switches to it.
        let new = base.join("new.rs");
        app.save_as_to(new.clone());
        assert_eq!(app.editor_path.as_ref(), Some(&new));
        assert!(!app.editor_dirty);
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "fn new() {}\n");
        assert!(app.open_files.contains(&new) && !app.open_files.contains(&old));
        // Dirty again: Save-and-Quit saves (exit task itself
        // is not observable headlessly; state is).
        app.editor = EditorContent::with_text("fn newer() {}\n");
        app.editor_dirty = true;
        let _ = app.update(Message::Quit);
        assert!(app.show_quit_dialog);
        let _ = app.update(Message::QuitSaveAndQuit);
        assert!(!app.show_quit_dialog);
        assert!(!app.has_unsaved_changes());
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "fn newer() {}\n");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn edit_undo_redo_cut_paste_select_all() {
        let mut app = test_app();
        app.editor_path = Some(PathBuf::from("/tmp/edit.rs"));
        app.editor = EditorContent::with_text("hello world\n");
        // Typing coalesces into one undo step.
        for c in ['!', '!'] {
            let _ = app.update(Message::EditorAction(EditorAction::Edit(
                EditorEdit::Insert(c),
            )));
        }
        assert_eq!(app.editor.text(), "!!hello world\n");
        assert_eq!(app.editor_undo.len(), 1);
        let _ = app.update(Message::EditUndo);
        assert_eq!(app.editor.text(), "hello world\n");
        let _ = app.update(Message::EditRedo);
        assert_eq!(app.editor.text(), "!!hello world\n");
        // Select all + cut + undo.
        let _ = app.update(Message::EditSelectAll);
        assert!(app.editor.selection().is_some());
        let _ = app.update(Message::EditCut);
        assert_eq!(app.editor.text(), "");
        let _ = app.update(Message::EditUndo);
        assert_eq!(app.editor.text(), "!!hello world\n");
        // Paste inserts at cursor; empty paste is a plain log.
        let _ = app.update(Message::EditPasteText(Some(">> ".to_string())));
        assert!(app.editor.text().contains(">> "));
        let before = app.editor.text();
        let _ = app.update(Message::EditPasteText(None));
        assert_eq!(app.editor.text(), before);
    }

    #[test]
    fn find_bar_count_next_previous_wrap_and_case() {
        let mut app = test_app();
        app.editor_path = Some(PathBuf::from("/tmp/find.rs"));
        app.editor = EditorContent::with_text("Main main MAIN\nmain again\n");
        let _ = app.update(Message::FindOpen);
        assert!(app.find_open);
        let _ = app.update(Message::FindChanged("main".to_string()));
        // Case-insensitive by default: 4 matches.
        assert_eq!(app.current_find_matches().len(), 4);
        assert_eq!(app.find_index, 0);
        assert_eq!(app.editor.selection().as_deref(), Some("Main"));
        let _ = app.update(Message::FindNext);
        assert_eq!(app.find_index, 1);
        let _ = app.update(Message::FindPrevious);
        assert_eq!(app.find_index, 0);
        // Previous wraps to the last match.
        let _ = app.update(Message::FindPrevious);
        assert_eq!(app.find_index, 3);
        // Case-sensitive narrows to the lowercase ones.
        let _ = app.update(Message::FindCaseToggled(true));
        assert_eq!(app.current_find_matches().len(), 2);
        // No match: index resets, next is a no-op.
        let _ = app.update(Message::FindChanged("zzz".to_string()));
        assert!(app.current_find_matches().is_empty());
        let _ = app.update(Message::FindNext);
        assert_eq!(app.find_index, 0);
        let _ = app.update(Message::FindClose);
        assert!(!app.find_open);
    }

    #[test]
    fn view_toggles_sync_with_settings_and_zoom_clamps() {
        let mut app = test_app();
        assert!(app.settings.show_bottom_panel);
        // View menu sends the Settings message: one truth.
        let _ = app.update(Message::SettingsShowBottomPanelToggled(false));
        assert!(!app.settings.show_bottom_panel);
        let loaded = settings::load_settings_from(&app.settings_path).unwrap();
        assert!(!loaded.show_bottom_panel, "persisted like Settings");
        let _ = app.update(Message::SettingsShowToolboxToggled(false));
        assert!(!app.settings.show_toolbox);
        // Zoom in/out/reset ride the font-size setting.
        let start = app.settings.editor_font_size;
        let _ = app.update(Message::ViewZoomIn);
        assert_eq!(app.settings.editor_font_size, start + 1);
        let _ = app.update(Message::ViewZoomOut);
        assert_eq!(app.settings.editor_font_size, start);
        app.settings.editor_font_size = settings::EDITOR_FONT_SIZE_MAX;
        let _ = app.update(Message::ViewZoomIn);
        assert_eq!(
            app.settings.editor_font_size,
            settings::EDITOR_FONT_SIZE_MAX,
            "clamped at max"
        );
        let _ = app.update(Message::ViewZoomReset);
        assert_eq!(
            app.settings.editor_font_size,
            settings::EDITOR_FONT_SIZE_DEFAULT
        );
    }

    #[test]
    fn run_stop_toggle_state_machine_and_f5() {
        let mut app = test_app();
        // Idle, no project: toggle tries to run, plain refusal,
        // stays idle (button stays Run).
        assert!(!app.run_stop_active());
        let _ = app.update(Message::RunStopToggle);
        assert!(!app.run_stop_active());
        // Profiling: toggle stops it (kill switch set).
        let stop = Arc::new(AtomicBool::new(false));
        app.profile_running = true;
        app.profile_stop = Some(stop.clone());
        assert!(app.run_stop_active(), "button reads Stop");
        let _ = app.update(Message::RunStopToggle);
        assert!(stop.load(std::sync::atomic::Ordering::Relaxed));
        // F5 takes the same path.
        let stop2 = Arc::new(AtomicBool::new(false));
        app.profile_stop = Some(stop2.clone());
        let _ = app.handle_key(
            window::Id::unique(),
            keyboard::Key::Named(keyboard::key::Named::F5),
            keyboard::Modifiers::empty(),
        );
        assert!(stop2.load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn view_frames_never_leave_stateless_state_nodes() {
        // Regression test for Joel's 2026-12-13 startup panic
        // ("Downcast on stateless state" in TextEditor layout):
        // cosmic's TextEditor wrapper duplicated CODE_EDITOR_ID
        // onto wrapper + inner nodes. Also covers the sibling
        // swaps: bottom-tab switches (named console scrollable
        // vs unnamed tab scrollables), whole-centre sidebar
        // switches, Settings toggles, and designer frames.
        let mut app = test_app();
        app.console_lines.push(ConsoleLine {
            text: "hello".to_string(),
            level: LogLevel::Stdout,
            location: None,
        });
        let mut tree = cosmic::iced::core::widget::Tree::empty();
        // Startup: identical frames (the panic was frame 2).
        build_frame(&mut tree, app.view());
        build_frame(&mut tree, app.view());
        // Bottom tabs: Terminal (named scrollable) <-> others.
        for tab in [
            BottomTab::Tasks,
            BottomTab::Breakpoints,
            BottomTab::Diagnostics,
            BottomTab::Debug,
            BottomTab::Profile,
            BottomTab::Translations,
            BottomTab::Console,
            BottomTab::Tasks,
            BottomTab::Console,
        ] {
            app.bottom_tab = tab;
            build_frame(&mut tree, app.view());
            build_frame(&mut tree, app.view());
        }
        // Whole-centre sidebar switches and back.
        for sidebar in [
            Sidebar::Git,
            Sidebar::Database,
            Sidebar::Icon,
            Sidebar::Ai,
            Sidebar::Explorer,
            Sidebar::Database,
            Sidebar::Explorer,
        ] {
            app.sidebar = sidebar;
            build_frame(&mut tree, app.view());
            build_frame(&mut tree, app.view());
        }
        // Settings toggles changing the view shape.
        app.settings.show_status_bar = false;
        build_frame(&mut tree, app.view());
        app.settings.show_bottom_panel = false;
        build_frame(&mut tree, app.view());
        app.settings.show_breadcrumbs = false;
        build_frame(&mut tree, app.view());
        app.settings.show_status_bar = true;
        app.settings.show_bottom_panel = true;
        app.settings.show_breadcrumbs = true;
        build_frame(&mut tree, app.view());
        build_frame(&mut tree, app.view());
        // Git manager states (mockup resemblance round):
        // every tab, both diff modes, populated lists/diff,
        // confirm banner on/off — the rebuilt view must not
        // leave stateless nodes on any swap.
        app.sidebar = Sidebar::Git;
        app.git_status = Some(GitStatus {
            root: PathBuf::from("/tmp/repo"),
            branch: Some("main".to_string()),
            entries: vec![
                git::GitEntry {
                    path: "src/app.rs".to_string(),
                    orig_path: None,
                    index: 'M',
                    worktree: ' ',
                },
                git::GitEntry {
                    path: "notes.md".to_string(),
                    orig_path: None,
                    index: '?',
                    worktree: '?',
                },
            ],
            upstream: Some("origin/main".to_string()),
            ahead: 3,
            behind: 2,
        });
        app.git_mgr.diff_files = git::parse_unified_diff(
            "diff --git a/src/app.rs b/src/app.rs\n--- a/src/app.rs\n+++ b/src/app.rs\n@@ -1,2 +1,2 @@\n-old\n+new\n ctx\n",
        );
        app.git_mgr.selected = Some(("src/app.rs".to_string(), true));
        app.git_mgr.output = vec!["$ git status".to_string()];
        for tab in [
            GitTab::Changes,
            GitTab::History,
            GitTab::Branches,
            GitTab::Remotes,
            GitTab::Clone,
            GitTab::Changes,
        ] {
            app.git_mgr.tab = Some(tab);
            build_frame(&mut tree, app.view());
            build_frame(&mut tree, app.view());
        }
        app.git_mgr.diff_mode = Some(GitDiffMode::Split);
        build_frame(&mut tree, app.view());
        app.git_mgr.diff_mode = Some(GitDiffMode::Unified);
        app.git_mgr.confirm = Some(GitConfirm::DiscardFile("src/app.rs".to_string(), false));
        build_frame(&mut tree, app.view());
        app.git_mgr.confirm = None;
        build_frame(&mut tree, app.view());
        // Header regions (interface mockup round): start /
        // centre tabs / end, with many open files (overflow).
        app.sidebar = Sidebar::Explorer;
        for i in 0..7 {
            app.open_files
                .push(PathBuf::from(format!("/tmp/repo/src/file{i}.rs")));
        }
        app.editor_path = Some(PathBuf::from("/tmp/repo/src/file5.rs"));
        let mut header_tree = cosmic::iced::core::widget::Tree::empty();
        for _ in 0..2 {
            let mut parts = app.header_start();
            parts.extend(app.header_center());
            parts.extend(app.header_end());
            build_frame(&mut header_tree, widget::row(parts).into());
        }
        app.editor_path = Some(PathBuf::from("/tmp/repo/src/file0.rs"));
        let mut parts = app.header_start();
        parts.extend(app.header_center());
        parts.extend(app.header_end());
        build_frame(&mut header_tree, widget::row(parts).into());
        // Code-tab pill bar with the "+" add menu open, then
        // closed again (popover popup appears/disappears).
        app.file_add_menu_open = true;
        for _ in 0..2 {
            let mut parts = app.header_start();
            parts.extend(app.header_center());
            parts.extend(app.header_end());
            build_frame(&mut header_tree, widget::row(parts).into());
        }
        app.file_add_menu_open = false;
        let mut parts = app.header_start();
        parts.extend(app.header_center());
        parts.extend(app.header_end());
        build_frame(&mut header_tree, widget::row(parts).into());
        // Designer frames (own cache in the real app): both
        // placements on one tree, alternating — docked whole
        // pane header with Undock button, popped title bar
        // (header_bar) with the pill tabs + pop-in and no
        // divider; same side columns in both. Flex mode first
        // (Undo/Redo in the status bar), then form tabs
        // (Toolbox/Properties), then the "+" add menu open in
        // both hosts.
        let mut designer_tree = cosmic::iced::core::widget::Tree::empty();
        for placement in [
            DesignerPlacement::Docked,
            DesignerPlacement::PoppedOut,
            DesignerPlacement::Docked,
            DesignerPlacement::PoppedOut,
        ] {
            build_frame(&mut designer_tree, app.designer_view(placement));
            build_frame(&mut designer_tree, app.designer_view(placement));
        }
        app.form = Some(sample_form());
        app.designer_form_tabs = vec![
            PathBuf::from("/tmp/repo/forms/FMain.form.json"),
            PathBuf::from("/tmp/repo/forms/Window1.form.json"),
            PathBuf::from("/tmp/repo/forms/Dialog1.form.json"),
        ];
        app.designer_active = DesignerActive::Form(0);
        for placement in [
            DesignerPlacement::Docked,
            DesignerPlacement::PoppedOut,
            DesignerPlacement::Docked,
        ] {
            build_frame(&mut designer_tree, app.designer_view(placement));
            build_frame(&mut designer_tree, app.designer_view(placement));
        }
        // Designer "+" add menu open in both hosts, then
        // closed (popover popup appears/disappears).
        app.designer_add_menu_open = true;
        for placement in [
            DesignerPlacement::Docked,
            DesignerPlacement::PoppedOut,
            DesignerPlacement::Docked,
            DesignerPlacement::PoppedOut,
        ] {
            build_frame(&mut designer_tree, app.designer_view(placement));
            build_frame(&mut designer_tree, app.designer_view(placement));
        }
        app.designer_add_menu_open = false;
        build_frame(
            &mut designer_tree,
            app.designer_view(DesignerPlacement::PoppedOut),
        );
        build_frame(
            &mut designer_tree,
            app.designer_view(DesignerPlacement::Docked),
        );
        // Main-window frames alternating panes/placements on
        // one tree (Erin, 2026-12-13): designer whole pane
        // <-> code pane <-> undocked window, the editor
        // (named id) must survive every swap.
        app.sidebar = Sidebar::Explorer;
        app.designer_placement = DesignerPlacement::Docked;
        app.main_pane = MainPane::Designer;
        app.designer_window = None;
        app.explorer_collapsed = false;
        build_frame(&mut tree, app.view());
        build_frame(&mut tree, app.view());
        // Pane toggle to code and back to the designer pane.
        let _ = app.update(Message::ToggleDesignerPane);
        assert!(app.code_pane_visible());
        build_frame(&mut tree, app.view());
        build_frame(&mut tree, app.view());
        let _ = app.update(Message::ToggleDesignerPane);
        assert!(app.designer_pane_visible());
        build_frame(&mut tree, app.view());
        build_frame(&mut tree, app.view());
        // Undock via the placement toggle.
        let _ = app.update(Message::ToggleDesignerWindow);
        assert_eq!(app.designer_placement, DesignerPlacement::PoppedOut);
        build_frame(&mut tree, app.view());
        build_frame(&mut tree, app.view());
        // Pop back in via the toggle: whole pane returns.
        let _ = app.update(Message::ToggleDesignerWindow);
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        assert!(app.designer_pane_visible());
        build_frame(&mut tree, app.view());
        build_frame(&mut tree, app.view());
        // Undock again, then WM-close pops back in.
        let _ = app.update(Message::ToggleDesignerWindow);
        build_frame(&mut tree, app.view());
        let popped_id = app.designer_window.expect("popped id");
        let _ = app.update(Message::DesignerWindowClosed(popped_id));
        assert_eq!(app.designer_placement, DesignerPlacement::Docked);
        build_frame(&mut tree, app.view());
        build_frame(&mut tree, app.view());
        // Find bar frames (menu round): open with a query,
        // then closed again — editor tree must stay sound.
        app.sidebar = Sidebar::Explorer;
        app.editor_path = Some(PathBuf::from("/tmp/repo/src/file0.rs"));
        app.editor = EditorContent::with_text("fn main() { main(); }\n");
        app.find_open = true;
        app.find_query = "main".to_string();
        build_frame(&mut tree, app.view());
        build_frame(&mut tree, app.view());
        app.find_open = false;
        build_frame(&mut tree, app.view());
        // Dialog frames (Settings, wizard steps, quit guard,
        // import, save-as fallback).
        let mut dialog_tree = cosmic::iced::core::widget::Tree::empty();
        app.show_settings_dialog = true;
        build_frame(&mut dialog_tree, app.dialog().unwrap());
        build_frame(&mut dialog_tree, app.dialog().unwrap());
        app.show_settings_dialog = false;
        app.show_new_dialog = true;
        app.toolchain_report = Some(detect_toolchain());
        for step in 0..4 {
            app.wizard_step = step;
            build_frame(&mut dialog_tree, app.dialog().unwrap());
            build_frame(&mut dialog_tree, app.dialog().unwrap());
        }
        app.show_new_dialog = false;
        app.editor_dirty = true;
        app.show_quit_dialog = true;
        build_frame(&mut dialog_tree, app.dialog().unwrap());
        build_frame(&mut dialog_tree, app.dialog().unwrap());
        app.show_quit_dialog = false;
        app.import_report = Some(inspect_import(&PathBuf::from("/tmp")));
        build_frame(&mut dialog_tree, app.dialog().unwrap());
        build_frame(&mut dialog_tree, app.dialog().unwrap());
        app.import_report = None;
        app.show_save_as_fallback = true;
        build_frame(&mut dialog_tree, app.dialog().unwrap());
        build_frame(&mut dialog_tree, app.dialog().unwrap());
    }

    #[test]
    fn tier2_menu_editor_ops_undo_and_visible_refusals() {
        let mut app = test_app();
        app.form = Some(Form::new("FMain", 640, 480));
        app.designer_active = DesignerActive::Form(0);
        // Add menu + item, rename both, set shortcut:
        // typing coalesces (label edits share one entry).
        let _ = app.update(Message::MenuAddMenu);
        let _ = app.update(Message::MenuLabelChanged(0, "F".into()));
        let _ = app.update(Message::MenuLabelChanged(0, "File".into()));
        let _ = app.update(Message::MenuAddItem(0));
        let _ = app.update(Message::MenuItemLabelChanged(0, 0, None, "Open…".into()));
        let _ = app.update(Message::MenuItemShortcutChanged(
            0,
            0,
            None,
            "Ctrl+O".into(),
        ));
        let form = app.form.as_ref().unwrap();
        assert_eq!(form.menus[0].label, "File");
        assert_eq!(form.menus[0].items[0].shortcut, "Ctrl+O");
        assert!(
            form.menu_warnings().is_empty(),
            "{:?}",
            form.menu_warnings()
        );
        // Undo entries: add-menu, label typing (coalesced),
        // add-item, item-label, shortcut = 5.
        assert_eq!(app.form_undo_stack.len(), 5);
        // Separator + submenu + checkable toggles.
        let _ = app.update(Message::MenuAddItem(0));
        let _ = app.update(Message::MenuItemSeparatorToggled(0, 1, None));
        assert!(app.form.as_ref().unwrap().menus[0].items[1].separator);
        // Separator refuses submenu children, visibly.
        let _ = app.update(Message::MenuAddSubItem(0, 1));
        assert!(logged(&app, "separator cannot hold"));
        let _ = app.update(Message::MenuAddSubItem(0, 0));
        assert!(app.form.as_ref().unwrap().menus[0].items[0].is_submenu());
        // Submenu parent refuses separator conversion.
        let _ = app.update(Message::MenuItemSeparatorToggled(0, 0, None));
        assert!(logged(&app, "remove them before making it a separator"));
        // Handler click on a submenu parent explains itself;
        // on a real item with no project, also visible.
        let _ = app.update(Message::MenuItemHandlerClicked(0, 0, None));
        assert!(logged(&app, "is a submenu"));
        let _ = app.update(Message::MenuItemHandlerClicked(0, 0, Some(0)));
        assert!(logged(&app, "No project open"));
        // Move at the edge: refused with a reason, no undo.
        let entries = app.form_undo_stack.len();
        let _ = app.update(Message::MenuMoveItem(0, 0, None, -1));
        assert!(logged(&app, "Already first"));
        assert_eq!(app.form_undo_stack.len(), entries);
        // Reorder + remove + undo restores.
        let _ = app.update(Message::MenuMoveItem(0, 1, None, -1));
        assert!(app.form.as_ref().unwrap().menus[0].items[0].separator);
        let _ = app.update(Message::MenuRemoveMenu(0));
        assert!(app.form.as_ref().unwrap().menus.is_empty());
        let _ = app.update(Message::FormUndo);
        assert_eq!(app.form.as_ref().unwrap().menus.len(), 1);
        // Duplicate shortcut surfaces as a warning.
        let _ = app.update(Message::MenuAddMenu);
        let _ = app.update(Message::MenuAddItem(1));
        let _ = app.update(Message::MenuItemShortcutChanged(
            1,
            0,
            None,
            "ctrl+o".into(),
        ));
        // (Open… is a submenu parent now, so its shortcut is
        // dead and warned instead of claiming Ctrl+O.)
        let warnings = app.form.as_ref().unwrap().menu_warnings();
        assert!(
            warnings.iter().any(|w| w.contains("submenu")),
            "{warnings:?}"
        );
        // The Menus section builds in Properties (stateful
        // inputs/checkboxes must diff cleanly twice).
        let mut tree = cosmic::iced::core::widget::Tree::empty();
        build_frame(&mut tree, app.properties_view(260.0));
        build_frame(&mut tree, app.properties_view(260.0));
        build_frame(&mut tree, app.designer_view(DesignerPlacement::Docked));
        build_frame(&mut tree, app.designer_view(DesignerPlacement::Docked));
    }
}
