//! RustyIDE main window: a Gambas-style visual Rust IDE, in the
//! two-window layout of Joel's interface mockup (2026-12-10).
//!
//! * main window (code) — header bar with RustyIDE + menu buttons
//!   and file tabs, left icon rail, Explorer tree + Outline,
//!   centre code editor with breadcrumbs, bottom
//!   Terminal | Tasks | Breakpoints | Problems | Debug panel,
//!   status bar (branch, diagnostics, rust-analyzer, Ln/Col)
//! * designer window — its own window (libcosmic multi-window):
//!   form tabs in the title row, Toolbox left, canvas centre
//!   (absolute Canvas or flex tree preview), Properties right,
//!   designer status bar. Closing it never quits the IDE.
//!
//! The GUI cannot run in the sandbox (no Wayland compositor); it is
//! verified by build / test / clippy / fmt plus the headless core
//! tests. Every visible control is wired to a real action (see the
//! audit in README.md); nothing is a decorative button.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cosmic::app::{ApplicationExt, Core, Task};
use cosmic::iced::widget::canvas::{self, Fill, Frame, Geometry, Path, Program, Stroke, Text};
use cosmic::iced::{
    alignment, event, keyboard, mouse, window, Color, Length, Point, Rectangle, Size,
};
use cosmic::widget::text_editor::{
    Action as EditorAction, Content as EditorContent, Edit as EditorEdit, Motion as EditorMotion,
};
use cosmic::widget::{self, Id as WidgetId};
use cosmic::{Application, Element};

use rustide_core::breakpoints::Breakpoints;
use rustide_core::codegen;
use rustide_core::console::{classify_stderr_line, classify_stdout_line, ConsoleLine, LogLevel};
use rustide_core::db::{
    self, Database, DbValue, GridPage, NewColumn, ObjectKind, QueryOutcome, TableInfo,
};
use rustide_core::form::{Control, ControlKind, Form};
use rustide_core::git::{
    self, BlameLine, Branch, CommitInfo, DiffFile, DiffLineKind, GitError, GitSnapshot, GitStatus,
    Remote, StashEntry,
};
use rustide_core::history::{read_property, CommandHistory, EditCommand, PropertyValue};
use rustide_core::i18n::{self, Catalog};
use rustide_core::layout::{
    canvas_to_form, canvas_transform, clamp_rect_to, clip_rect_to_bounds, control_rect, form_rect,
    plural, truncate_middle, window_to_form, SIDE_LEFT_WIDTH, SIDE_RIGHT_WIDTH,
};
use rustide_core::outline::{fn_at_line, outline_items, OutlineItem};
use rustide_core::package::{self, PackageOutput};
use rustide_core::profile::{
    self, ProfileEvent, ProfileReport, DEFAULT_SAMPLE_INTERVAL, PROFILE_BUILD_ENV,
};
use rustide_core::project::{git_branch, scaffold_project, Project, ProjectKind};
use rustide_core::run::{OutputLine, Running};
use rustide_core::sync_form_to_disk;
use rustide_core::ui_schema::{FormSchema, WidgetKind};
use rustide_core::{ensure_handler_exists, scan_tasks, user_logic_template, TaskItem};

use crate::dap::{
    binary_name_from_cargo_toml, breakpoints_by_file, debug_binary_path, find_gdb, scopes_params,
    stack_trace_params, terminate_params, thread_params, threads_params, variables_params,
    DapEvent, DapFrame, DapScope, DapStatus, DapVariable, DAP_ID_BASE,
};
use crate::flex::{flex_design_view, flex_inspector_view, login_demo_schema, FlexSchemaChoice};
use crate::lsp::{CompletionItem, LspDiagnostic, LspEvent, LspStatus};

// Joel's Pluto palette, used for the form canvas and accents.
const BASE_GREY: &str = "#2E2E2E";
const ACCENT_BLUE: &str = "#3E88FF";
const GLOW_TRAIL: &str = "#A1C0EB";
const HIGHLIGHT_PURPLE: &str = "#CF7DFF";

const CONSOLE_SCROLL_ID: &str = "console-scroll";
/// Widget id of the code editor, so the completion panel can
/// refocus it after a mouse click accepts an item.
const CODE_EDITOR_ID: &str = "code-editor";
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
/// Status-bar background: a shade darker than the #2E2E2E base so
/// the bar reads as a bar, white text, blue live bits.
const STATUS_BAR_BG: &str = "#232323";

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

/// Which designer the designer window shows. `Form(i)` is the
/// i-th opened `.form.json` (v4 absolute canvas); `Flex` is the
/// v5 tree-schema preview. The designer window's tab row switches
/// this. The old Design/Code centre tabs are gone: the main
/// window is always the code window now (UI restyle round).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesignerActive {
    Form(usize),
    Flex,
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
    Commit(String),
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
            GitOp::Commit(_) => "git commit".into(),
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
/// `recents` is session-only (the IDE has no user-level
/// settings store yet) and is labelled as such in the view.
struct DbManagerState {
    db: Option<Database>,
    path_input: String,
    recents: Vec<PathBuf>,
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
            recents: Vec::new(),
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

#[derive(Debug, Clone)]
pub enum Message {
    Poll,
    IcedEvent(window::Id, Box<cosmic::iced::Event>),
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
    // Designer window (UI restyle round): the designer lives in
    // its own window (libcosmic multi-window). Closing it never
    // quits the IDE — only the main window's close does that.
    ToggleDesignerWindow,
    DesignerWindowOpened(window::Id),
    DesignerWindowClosed(window::Id),
    DesignerTabSelected(DesignerActive),
    /// Create a new empty form (Designer window "+" tab).
    DesignerNewForm,
    // File tabs in the main window's header bar.
    FileTabSelected(PathBuf),
    /// Create a new empty `.rs` file (header "+" tab).
    NewFileTab,
    /// Icon rail: show the Explorer (or collapse it when it is
    /// already the visible panel).
    RailFiles,
    /// Icon rail: show the Git panel (or collapse it when it is
    /// already visible). Opening it refreshes git status.
    RailGit,
    /// Icon rail: show the DB manager (or collapse it when it
    /// is already visible).
    RailDatabase,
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
    CanvasDragTo(f32, f32),
    CanvasDragEnd,
    CanvasDoubleClick(String),
    DeleteSelected,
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
    // Flex canvas (v5 Milestone 2): click-to-select and live
    // inspector edits on the in-memory FormSchema. Milestone 3
    // routes those edits through CommandHistory and debounced
    // disk sync (FlexUndo / FlexRedo / the 150 ms flush).
    FlexSchemaSelected(FlexSchemaChoice),
    FlexSelect(String),
    FlexLabelChanged(String),
    FlexPaddingChanged(String),
    FlexUndo,
    FlexRedo,
    // Code editor.
    EditorAction(EditorAction),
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
                        Fill::from(Color::from_rgba(1.0, 1.0, 1.0, 0.10)),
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
    // Designer window (UI restyle round): the designer lives in
    // its own window (libcosmic multi-window, see
    // `view_window`). `designer_form_tabs` are the `.form.json`
    // files opened in it, in tab order; `designer_active`
    // picks the visible one. Closing the window clears
    // `designer_window` only — the IDE keeps running.
    designer_window: Option<window::Id>,
    designer_form_tabs: Vec<PathBuf>,
    designer_active: DesignerActive,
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
    toolbox_pending: Option<ControlKind>,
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
                self.db_mgr.recents.retain(|p| p != &path);
                self.db_mgr.recents.insert(0, path.clone());
                self.db_mgr.recents.truncate(8);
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
            let committed = matches!(op, GitOp::Commit(_));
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
                    GitOp::Commit(message) => summary = Some(git::commit(&git_bin, &dir, message)?),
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
    /// Settings for the designer window: a real server-decorated
    /// window (the main window is the client-decorated one), big
    /// enough for toolbox + canvas + properties. Crucially,
    /// `exit_on_close_request` is false: closing the designer
    /// must never quit the IDE (the main window keeps the
    /// default, which exits on close).
    fn designer_window_settings() -> window::Settings {
        window::Settings {
            size: Size::new(1100.0, 750.0),
            min_size: Some(Size::new(640.0, 400.0)),
            exit_on_close_request: false,
            ..Default::default()
        }
    }

    /// Open the designer window if it is closed; return the task
    /// that reports back when it opens (none when it is already
    /// open — the Designer button then focuses it instead).
    fn ensure_designer_window(&mut self) -> Task<Message> {
        if self.designer_window.is_some() {
            return Task::none();
        }
        let (id, spawn) = window::open(Self::designer_window_settings());
        self.designer_window = Some(id);
        spawn.map(|id| cosmic::Action::App(Message::DesignerWindowOpened(id)))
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

    /// Create a new empty form (Designer window "+" tab): the
    /// next free `Form<N>.form.json` in the project's `forms/`
    /// dir (or the project root), written to disk right away so
    /// it shows in the Explorer, then opened in the designer.
    /// The "+" is an explicit create action, so writing the
    /// empty file immediately is the action — not a surprise.
    fn create_new_form(&mut self) {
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
        let mut n = 2;
        let (name, path) = loop {
            let name = format!("Form{n}");
            let path = dir.join(format!("{name}.form.json"));
            // The file is written to disk immediately on create,
            // so existence is the dedup: a second "+" takes the
            // next free name.
            if !path.exists() {
                break (name, path);
            }
            n += 1;
        };
        let form = Form::new(name.clone(), 640, 480);
        match form.to_json() {
            Ok(json) => match fs::write(&path, json) {
                Ok(()) => {
                    self.tree = project.tree_files();
                    self.load_form(&path);
                    let _ = self.ensure_designer_window();
                    self.log(format!("Created form {}", path.display()));
                }
                Err(e) => self.log(format!("Cannot create form {}: {e}", path.display())),
            },
            Err(e) => self.log(format!("Cannot serialise new form: {e}")),
        }
    }

    /// Create a new empty `.rs` file (header "+" tab): the next
    /// free `untitled<N>.rs` in `src/` (or the project root).
    /// The file is NOT written to disk yet — the tab holds an
    /// empty in-memory buffer, dirty, and Save writes it. The
    /// Explorer gains it on save (see `save_code`).
    fn create_new_file(&mut self) {
        let Some(project) = self.project.clone() else {
            self.log("Open a project first, then create a file.");
            return;
        };
        let dir = {
            let src = project.path.join("src");
            if src.is_dir() {
                src
            } else {
                project.path.clone()
            }
        };
        let mut n = 0;
        let path = loop {
            let name = if n == 0 {
                "untitled.rs".to_string()
            } else {
                format!("untitled{n}.rs")
            };
            let candidate = dir.join(&name);
            if !candidate.exists() && !self.open_files.contains(&candidate) {
                break candidate;
            }
            n += 1;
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
        // watched-files helper cannot didOpen it.)
        if self.lsp_outbound.is_some() {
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
        // A new project starts with no tabs: the first form and
        // code file loaded below open the first ones.
        self.open_files.clear();
        self.file_texts.clear();
        self.designer_form_tabs.clear();
        self.designer_active = DesignerActive::Flex;
        self.outline.clear();
        self.outline_dirty = false;
        self.explorer_collapsed = false;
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
                    self.selected_control = None;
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
        let Some(form) = &self.form else {
            self.log("No form open — nothing to generate.");
            return;
        };
        let Some(project) = &self.project else {
            self.log("No project open — open a project first, the program is written into it.");
            return;
        };
        let file_name = codegen::form_program_file_name(form);
        let bin_stem = file_name.trim_end_matches(".rs").to_string();
        let path = project.path.join("src").join("bin").join(&file_name);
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
        let code = codegen::form_to_rust_code(form);
        let write = path
            .parent()
            .map(std::fs::create_dir_all)
            .unwrap_or(Ok(()))
            .and_then(|()| std::fs::write(&path, code));
        match write {
            Ok(()) => self.log(format!(
                "Generated program: {} — run it with `cargo run --bin {bin_stem}`.",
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
            designer_window: None,
            designer_form_tabs: Vec::new(),
            designer_active: DesignerActive::Flex,
            open_files: Vec::new(),
            file_texts: HashMap::new(),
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
            toolbox_pending: None,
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
            dap_stop_deadline: None,
            running: None,
            run_rx: None,
            run_label: String::new(),
            show_new_dialog: false,
            np_name: String::new(),
            np_kind: ProjectKind::Graphical,
            np_location: String::new(),
            open_path: String::new(),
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
        // The designer opens in its own window at startup, like
        // the mockup's two windows side by side (and like
        // rv64-emu-gui's display window): `window::open` returns
        // the id right away, the task reports back when the
        // window actually opens, and the title is set then (see
        // `DesignerWindowOpened`). Closing it never quits the
        // IDE — see `DesignerWindowClosed`.
        let (designer_id, spawn_designer) = window::open(Self::designer_window_settings());
        app.designer_window = Some(designer_id);
        (
            app,
            Task::batch(vec![
                cosmic::command::set_theme(cosmic::Theme::dark()),
                lsp_task,
                spawn_designer.map(|id| cosmic::Action::App(Message::DesignerWindowOpened(id))),
            ]),
        )
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::batch(vec![
            cosmic::iced::time::every(Duration::from_millis(100)).map(|_| Message::Poll),
            // Key events carry the window they came from
            // (`listen_with`): designer shortcuts (Delete,
            // Ctrl+Z/Y) only fire in the designer window, so
            // typing in the main window can never delete a
            // control or undo a form edit by accident. Only
            // Ignored events are delivered (like `listen()`):
            // keys a widget already handled — typing in the
            // editor, its own Ctrl+Z — must not also reach the
            // shortcuts below.
            event::listen_with(|event, status, id| match status {
                event::Status::Ignored => Some(Message::IcedEvent(id, Box::new(event))),
                event::Status::Captured => None,
            }),
            // Window close events: only the designer window's
            // close matters here (it clears `designer_window` so
            // the Designer button can reopen it); the main
            // window's close exits the app by default.
            window::close_events().map(Message::DesignerWindowClosed),
        ])
    }

    fn header_start(&self) -> Vec<Element<'_, Self::Message>> {
        // Single "RustyIDE" + the whole menubar on the left, in
        // this order: RustyIDE, New Project, Open Folder, Save,
        // Build, Run (F5), Debug, Package, Stop, Designer.
        // libcosmic lays the start region out after reserving
        // the end region's window controls, with what is left
        // of the width — the row is wider since Package joined
        // (backlog round 4), so below ~900px it can crowd the
        // file tabs / window controls, and header_start has no
        // shrink/scroll to offer there (on-box check owed).
        // Run is the suggested (accent) button, like the
        // mockup's prominent Run button.
        let mut items: Vec<Element<'_, Self::Message>> =
            vec![widget::text::heading("RustyIDE").into()];
        for (label, message, suggested) in
            Self::header_menu_items(self.running.is_some() || self.dap_status.is_active())
        {
            let button = if suggested {
                widget::button::suggested(label)
            } else {
                widget::button::text(label)
            };
            items.push(button.on_press(message).into());
        }
        items
    }

    fn header_end(&self) -> Vec<Element<'_, Self::Message>> {
        // Empty on purpose: the menubar lives in header_start().
        // libcosmic still appends the window minimise / maximise /
        // close controls at the far right.
        Vec::new()
    }

    /// File tabs in the title bar (UI restyle round, mockup):
    /// every file open in the editor, the active one marked, plus
    /// "+" for a new file. The tabs live in the header centre so
    /// the main window's title bar reads like the mockup's — the
    /// file name, not a tab row eating editor space. With very
    /// many files open the centre can crowd the window controls
    /// (same caveat as header_start); the Explorer always lists
    /// every file, so no file is ever reachable only through a tab.
    fn header_center(&self) -> Vec<Element<'_, Self::Message>> {
        let mut items: Vec<Element<'_, Self::Message>> = Vec::new();
        for path in &self.open_files {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let path = path.clone();
            let active = Some(&path) == self.editor_path.as_ref();
            let button = if active {
                widget::button::standard(name)
            } else {
                widget::button::text(name)
            };
            items.push(button.on_press(Message::FileTabSelected(path)).into());
        }
        items.push(
            widget::button::text("+")
                .on_press(Message::NewFileTab)
                .into(),
        );
        items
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
                    match key {
                        // F5: Continue when paused at a
                        // breakpoint, plain Run otherwise. While
                        // the debuggee runs, F5 does nothing —
                        // it is already running; Pause (or a
                        // breakpoint) stops it.
                        keyboard::Key::Named(keyboard::key::Named::F5) => {
                            if matches!(self.dap_status, DapStatus::Paused { .. }) {
                                self.dap_continue();
                            } else if !self.dap_status.is_active() {
                                self.spawn_cargo(&["run"], "cargo run");
                            }
                        }
                        // Step Over (F10) / Step Into (F11) /
                        // Step Out (Shift+F11) — only while
                        // paused at a breakpoint.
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
                        // Delete a form control — designer
                        // window only (the form is not visible
                        // in the main window, and the Delete key
                        // there belongs to the editor).
                        keyboard::Key::Named(keyboard::key::Named::Delete)
                            if Some(id) == self.designer_window =>
                        {
                            if let Some(id) = self.selected_control.take() {
                                if let Some(form) = &mut self.form {
                                    form.remove_control(&id);
                                    self.form_dirty = true;
                                    self.log(format!("Deleted control {id}."));
                                }
                            }
                        }
                        // Autocomplete: Escape closes the
                        // completion panel (the editor itself
                        // turns Escape into Unfocus, which emits
                        // no editor action, so this is the only
                        // place it can be caught).
                        keyboard::Key::Named(keyboard::key::Named::Escape)
                            if self.completion_open =>
                        {
                            self.completion_dismiss();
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
                                && Some(id) == self.designer_window
                                && self.designer_active == DesignerActive::Flex =>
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
                // A save changes the worktree: keep the Git
                // panel's lists honest when it is visible.
                if self.sidebar == Sidebar::Git {
                    self.git_refresh();
                }
                Task::none()
            }
            Message::Build => {
                self.spawn_cargo(&["check"], "cargo check");
                Task::none()
            }
            Message::Run => {
                if self.dap_status.is_active() {
                    self.log(
                        "Already debugging — Continue (F5) resumes the debuggee; \
                         Stop ends the session.",
                    );
                } else {
                    self.spawn_cargo(&["run"], "cargo run");
                }
                Task::none()
            }
            Message::Stop => {
                // Stop ends a plain run, a debug session, and a
                // profile session. `stop_run` no longer logs
                // "Nothing is running" itself, so Stop decides
                // what to say.
                let was_debugging = self.dap_status.is_active();
                self.dap_stop();
                // Profiling: set the worker's kill switch. The
                // program is killed and the samples collected so
                // far still come back as the report — that is
                // how a long-running app gets profiled.
                let was_profiling = self.profile_running;
                if let Some(stop) = &self.profile_stop {
                    stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    self.log("Stopping the profile — the program will be killed and the hot spots so far shown.");
                }
                if !self.stop_run() && !was_debugging && !was_profiling {
                    if self.package_busy {
                        // The assembly worker is short and has
                        // no kill switch; say so instead of
                        // pretending Stop did something.
                        self.log("Packaging is assembling the .deb — it will finish on its own.");
                    } else {
                        self.log("Nothing is running.");
                    }
                }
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
                    // A form belongs to the designer window: load
                    // it there and open that window if it is
                    // closed — the code window never gives up
                    // space to the form.
                    self.load_form(&path);
                    self.ensure_designer_window()
                } else {
                    self.load_code_file(&path);
                    Task::none()
                }
            }
            Message::BottomTabSelected(tab) => {
                self.bottom_tab = tab;
                Task::none()
            }
            Message::ToggleDesignerWindow => match self.designer_window {
                // Already open: raise it. Closed only from the
                // window's own close control — see
                // `DesignerWindowClosed`.
                Some(id) => window::gain_focus(id),
                None => self.ensure_designer_window(),
            },
            Message::DesignerWindowOpened(id) => {
                self.designer_window = Some(id);
                self.set_window_title("RustyIDE — Designer".to_string(), id)
            }
            Message::DesignerWindowClosed(id) => {
                // The user closed the designer window from the WM
                // (or it closed another way): forget it so the
                // Designer button opens a fresh window. A close
                // for any other window is ignored. The IDE keeps
                // running — closing the designer never quits.
                if self.designer_window == Some(id) {
                    self.designer_window = None;
                    self.log(
                        "Designer window closed — the IDE keeps running; Designer reopens it.",
                    );
                }
                Task::none()
            }
            Message::DesignerTabSelected(active) => {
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
            Message::DesignerNewForm => {
                self.create_new_form();
                Task::none()
            }
            Message::FileTabSelected(path) => {
                self.load_code_file(&path);
                Task::none()
            }
            Message::NewFileTab => {
                self.create_new_file();
                Task::none()
            }
            Message::RailFiles => {
                if self.sidebar == Sidebar::Explorer && !self.explorer_collapsed {
                    self.explorer_collapsed = true;
                } else {
                    self.sidebar = Sidebar::Explorer;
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
                let staged = self
                    .git_status
                    .as_ref()
                    .map(|s| s.staged().len())
                    .unwrap_or(0);
                match git::validate_commit(staged, &self.git_message) {
                    Ok(()) => {
                        self.git_notice = None;
                        let message = self.git_message.trim().to_string();
                        self.git_spawn(GitOp::Commit(message));
                    }
                    Err(why) => {
                        // Plain refusal in the panel; git is
                        // never run and nothing is staged
                        // implicitly.
                        self.git_notice = Some(why);
                    }
                }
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
                    self.load_form(&full);
                    self.ensure_designer_window()
                } else {
                    self.load_code_file(&full);
                    // Back to the code: the editor is the point
                    // of opening the file.
                    self.sidebar = Sidebar::Explorer;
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
            Message::GenerateFormProgram => {
                self.generate_form_program();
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
                            self.editor.perform(action);
                            self.editor_dirty = true;
                            self.outline_dirty = true;
                            self.completion_refilter();
                            return Task::none();
                        }
                        EditorAction::Edit(EditorEdit::Backspace)
                        | EditorAction::Edit(EditorEdit::Delete) => {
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
                self.editor.perform(action);
                self.editor_dirty = true;
                self.outline_dirty = true;
                if trigger_char {
                    self.completion_maybe_trigger();
                }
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
        // Main window = code window (UI restyle round). The
        // designer lives in its own window (`view_window`); the
        // Design/Code centre tabs are gone. The New Project
        // dialog lives in `Application::dialog()` as a modal
        // overlay — never in-flow here.
        let mut row_items: Vec<Element<'_, Message>> = Vec::new();

        // --- Icon rail: Files / Source Control / Design / Run,
        // real buttons only. Search and extensions are not
        // built yet, so the rail shows no dead icons for them;
        // source control exists now (backlog round 3) because
        // the Git panel behind it is real. Icons are bundled
        // SVGs (Pluto's pattern), not system-theme lookups.
        let rail = widget::column(vec![
            widget::button::icon(Self::rail_icon("folder"))
                .on_press(Message::RailFiles)
                .into(),
            widget::button::icon(Self::rail_icon("git"))
                .on_press(Message::RailGit)
                .into(),
            widget::button::icon(Self::rail_icon("database"))
                .on_press(Message::RailDatabase)
                .into(),
            widget::button::icon(Self::rail_icon("design"))
                .on_press(Message::ToggleDesignerWindow)
                .into(),
            widget::button::icon(Self::rail_icon("run"))
                .on_press(Message::Run)
                .into(),
        ])
        .spacing(8)
        .padding(8);
        row_items.push(
            widget::container(rail)
                .width(Length::Fixed(ICON_RAIL_WIDTH))
                .height(Length::Fill)
                .into(),
        );

        // Git manager active: it takes the whole centre area
        // (lists / diff / right column / Git Output) — the
        // mockup is one wide window, and the diff needs the
        // room. Files on the rail brings the editor back.
        if self.sidebar == Sidebar::Git && !self.explorer_collapsed {
            row_items.push(self.git_manager_view());
            let middle = widget::row(row_items).spacing(8).height(Length::Fill);
            return widget::column(vec![middle.into(), self.status_bar_view()])
                .spacing(8)
                .padding(8)
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }

        // DB manager active: same whole-centre treatment as
        // the Git manager — the row grid needs the width.
        if self.sidebar == Sidebar::Database && !self.explorer_collapsed {
            row_items.push(self.db_manager_view());
            let middle = widget::row(row_items).spacing(8).height(Length::Fill);
            return widget::column(vec![middle.into(), self.status_bar_view()])
                .spacing(8)
                .padding(8)
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }

        // --- Left: Explorer tree + Outline (collapsible).
        if !self.explorer_collapsed {
            row_items.push(self.explorer_view());
        }

        // --- Centre: breadcrumbs + code editor.
        let centre = widget::column(vec![self.breadcrumbs_view(), self.code_view()])
            .spacing(8)
            .padding(8)
            .width(Length::Fill)
            .height(Length::Fill);
        row_items.push(centre.into());

        // Middle row and bottom panel split the height 3:1 by
        // portion, so a short window shrinks the bottom panel
        // instead of the middle row overlapping it. Fixed sides
        // + Fill centre: the parts always sum to the row width,
        // so the row can never overflow the window after
        // maximise -> un-maximise (v4 rule, kept).
        let middle = widget::row(row_items)
            .spacing(8)
            .height(Length::FillPortion(3));

        // --- Bottom: Terminal | Tasks | Breakpoints | Problems | Debug ---
        let bottom = self.bottom_view();

        widget::column(vec![middle.into(), bottom, self.status_bar_view()])
            .spacing(8)
            .padding(8)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Content for non-main windows (multi-window): the designer
    /// window. The main window's view is `view()` (via the
    /// `view_main` template); this is only called for other ids.
    /// The designer view paints its own background — the template
    /// does not apply here, so without the container the window
    /// would render transparent (same trap as rv64-emu-gui's
    /// display window).
    fn view_window(&self, id: window::Id) -> Element<'_, Self::Message> {
        if Some(id) != self.designer_window {
            return widget::text("Unknown window").into();
        }
        self.designer_view()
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
            "git" => include_bytes!("../assets/icons/git-branch.svg"),
            "database" => include_bytes!("../assets/icons/database.svg"),
            _ => include_bytes!("../assets/icons/folder.svg"),
        };
        widget::icon::from_svg_bytes(bytes).symbolic(true)
    }

    /// Explorer column (UI restyle round): the project name,
    /// files grouped by directory (Cargo.toml + top-level files
    /// under the project name, then `src/`, `forms/`), the
    /// active file marked, the Open-path fallback row, and the
    /// Outline of the open file below. Fixed 230px, scrolling.
    fn explorer_view(&self) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = vec![widget::text::heading(
            self.project
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "No project".to_string()),
        )
        .into()];
        if self.project.is_none() {
            items.push(widget::text("Open a folder or create a project.").into());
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
                items.push(widget::text(dir).into());
            }
            for path in files {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let active = Some(path) == self.editor_path.as_ref()
                    || Some(path) == self.form_path.as_ref();
                let path = (*path).clone();
                let button = if active {
                    widget::button::standard(name)
                } else {
                    widget::button::text(name)
                };
                items.push(
                    button
                        .on_press(Message::TreeFileClicked(path))
                        .width(Length::Fill)
                        .into(),
                );
            }
        }
        // Outline of the open file (core `outline_items`):
        // click a row to jump the editor cursor to that line.
        // Only shown when the file parses; a file that does not
        // parse yet (mid-typing) gets one honest line, not a
        // stale list.
        items.push(widget::text::heading("Outline").into());
        if self.outline.is_empty() {
            let is_rs = self
                .editor_path
                .as_ref()
                .is_some_and(|p| p.extension().is_some_and(|e| e == "rs"));
            if is_rs && !self.editor.text().is_empty() {
                items.push(widget::text("(no outline — file does not parse yet)").into());
            }
        } else {
            for item in &self.outline {
                let line = item.line;
                items.push(
                    widget::button::text(format!("{} {}", item.kind.label(), item.name))
                        .on_press(Message::OutlineItemClicked(line))
                        .width(Length::Fill)
                        .into(),
                );
            }
        }
        items.push(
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
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(4)
                    .padding(8)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(SIDE_LEFT_WIDTH))
        .height(Length::Fill)
        .into()
    }

    /// One Git manager file row: status letter + label (click
    /// shows the diff in the centre), open-in-editor, discard
    /// (unstaged/untracked only, confirm banner), and the
    /// stage/unstage button.
    fn git_row(
        &self,
        letter: char,
        label: &str,
        path: &str,
        staged: bool,
        action_label: &str,
        action: Message,
    ) -> Element<'_, Message> {
        let selected = self.git_mgr.selected.as_ref() == Some(&(path.to_string(), staged));
        let text = format!("{letter}  {}", truncate_middle(label, 26));
        let open = if selected {
            widget::button::standard(text)
        } else {
            widget::button::text(text)
        }
        .on_press(Message::GitShowDiff(path.to_string(), staged))
        .width(Length::Fill);
        let mut row_items: Vec<Element<'_, Message>> = vec![open.into()];
        row_items.push(
            widget::button::text("Open")
                .on_press(Message::GitOpenFile(path.to_string()))
                .into(),
        );
        if !staged {
            let untracked = letter == '?';
            row_items.push(
                widget::button::text("Discard")
                    .on_press_maybe(
                        (!self.git_busy)
                            .then_some(Message::GitDiscardFile(path.to_string(), untracked)),
                    )
                    .into(),
            );
        }
        row_items.push(
            widget::button::text(action_label.to_string())
                .on_press_maybe((!self.git_busy).then_some(action))
                .into(),
        );
        widget::row(row_items).spacing(4).into()
    }

    /// Left column of the Git manager: repo strip, commit box,
    /// staged / changes / untracked lists (round-3 panel,
    /// extended). Fixed 300px, scrolling.
    fn git_panel_view(&self) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = vec![widget::row(vec![
            widget::text::heading("Source Control").into(),
            widget::text("").width(Length::Fill).into(),
            widget::button::text("Refresh")
                .on_press_maybe((!self.git_busy).then_some(Message::GitRefresh))
                .into(),
        ])
        .spacing(4)
        .into()];

        if self.project.is_none() {
            items.push(
                widget::text("Open a project first — or clone one from the Clone tab.").into(),
            );
        } else if let Some(status) = &self.git_status {
            if let Some(branch) = &status.branch {
                let mut strip = format!("⎇ {branch}");
                if status.ahead > 0 {
                    strip.push_str(&format!(" ↑{}", status.ahead));
                }
                if status.behind > 0 {
                    strip.push_str(&format!(" ↓{}", status.behind));
                }
                if let Some(up) = &status.upstream {
                    strip.push_str(&format!(" vs {up}"));
                }
                items.push(
                    widget::text(strip)
                        .class(cosmic::theme::Text::Color(hex_color(ACCENT_BLUE)))
                        .into(),
                );
            }
            let conflicts = status.conflicts();
            if !conflicts.is_empty() {
                items.push(
                    widget::text(format!(
                        "⚠ {} conflict{}: {}",
                        conflicts.len(),
                        if conflicts.len() == 1 { "" } else { "s" },
                        conflicts
                            .iter()
                            .map(|e| e.path.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))
                    .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
                    .into(),
                );
            }
            if self.git_busy {
                items.push(widget::text("Working…").into());
            }
            if let Some(error) = &self.git_error {
                items.push(widget::text(error.clone()).into());
            }
            items.push(
                widget::text_input("Commit message", self.git_message.as_str())
                    .on_input(Message::GitCommitMessageChanged)
                    .on_submit(|_| Message::GitCommit)
                    .width(Length::Fill)
                    .into(),
            );
            items.push(
                widget::button::suggested("Commit")
                    .on_press_maybe((!self.git_busy).then_some(Message::GitCommit))
                    .width(Length::Fill)
                    .into(),
            );
            if let Some(notice) = &self.git_notice {
                items.push(
                    widget::text(notice.clone())
                        .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
                        .into(),
                );
            }

            let staged = status.staged();
            let unstaged = status.unstaged();
            let untracked = status.untracked();
            if status.is_clean() {
                items.push(widget::text("No changes — working tree clean.").into());
            }
            if !staged.is_empty() {
                items.push(
                    widget::row(vec![
                        widget::text::heading(format!("Staged Changes ({})", staged.len())).into(),
                        widget::text("").width(Length::Fill).into(),
                        widget::button::text("Unstage all")
                            .on_press_maybe((!self.git_busy).then_some(Message::GitUnstageAll))
                            .into(),
                    ])
                    .spacing(4)
                    .into(),
                );
                for entry in staged {
                    let label = match &entry.orig_path {
                        Some(orig) => format!("{} <- {}", entry.path, orig),
                        None => entry.path.clone(),
                    };
                    items.push(self.git_row(
                        entry.index,
                        &label,
                        &entry.path,
                        true,
                        "−",
                        Message::GitUnstage(entry.path.clone()),
                    ));
                }
            }
            if !unstaged.is_empty() || !untracked.is_empty() {
                items.push(
                    widget::row(vec![
                        widget::text::heading(format!(
                            "Changes ({})",
                            unstaged.len() + untracked.len()
                        ))
                        .into(),
                        widget::text("").width(Length::Fill).into(),
                        widget::button::text("Stage all")
                            .on_press_maybe((!self.git_busy).then_some(Message::GitStageAll))
                            .into(),
                    ])
                    .spacing(4)
                    .into(),
                );
                for entry in unstaged {
                    items.push(self.git_row(
                        entry.worktree,
                        &entry.path,
                        &entry.path,
                        false,
                        "+",
                        Message::GitStage(entry.path.clone()),
                    ));
                }
                for entry in untracked {
                    items.push(self.git_row(
                        '?',
                        &entry.path,
                        &entry.path,
                        false,
                        "+",
                        Message::GitStage(entry.path.clone()),
                    ));
                }
            }
        } else if let Some(error) = &self.git_error {
            items.push(widget::text(error.clone()).into());
        } else {
            items.push(widget::text("Reading git status…").into());
        }

        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(4)
                    .padding(8)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(300.0))
        .height(Length::Fill)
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

        // Recents (session-only, labelled) + databases found in
        // the open project.
        let mut quick: Vec<Element<'_, Message>> = Vec::new();
        if !mgr.recents.is_empty() {
            quick.push(widget::text("Recent (this session):").into());
            for path in &mgr.recents {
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
                .filter(|p| !mgr.recents.contains(p))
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
                    .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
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
                        .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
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
                                .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
                                .width(Length::FillPortion(1))
                                .into(),
                            DbValue::Blob(_) => widget::text(value.display())
                                .class(cosmic::theme::Text::Color(hex_color(GLOW_TRAIL)))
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
                                    .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
                                    .width(Length::FillPortion(1))
                                    .into(),
                                DbValue::Blob(_) => widget::text(value.display())
                                    .class(cosmic::theme::Text::Color(hex_color(GLOW_TRAIL)))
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

    fn git_manager_view(&self) -> Element<'_, Message> {
        let (ahead, behind) = self
            .git_status
            .as_ref()
            .map(|s| (s.ahead, s.behind))
            .unwrap_or((0, 0));
        let busy = self.git_busy;
        let has_project = self.project.is_some();
        let action = |label: String, msg: Message, enabled: bool| -> Element<'_, Message> {
            widget::button::text(label)
                .on_press_maybe((enabled && !busy).then_some(msg))
                .into()
        };
        let mut top: Vec<Element<'_, Message>> = vec![
            action("Clone".into(), Message::GitTabSelected(GitTab::Clone), true),
            action("Fetch".into(), Message::GitFetch, has_project),
            action(
                if behind > 0 {
                    format!("Pull ↓{behind}")
                } else {
                    "Pull".into()
                },
                Message::GitPull,
                has_project,
            ),
            action(
                if ahead > 0 {
                    format!("Push ↑{ahead}")
                } else {
                    "Push".into()
                },
                Message::GitPush,
                has_project,
            ),
            action("Sync".into(), Message::GitSync, has_project),
            widget::text("").width(Length::Fill).into(),
        ];
        for (label, tab) in [
            ("Changes", GitTab::Changes),
            ("History", GitTab::History),
            ("Branches & Tags", GitTab::Branches),
            ("Remotes", GitTab::Remotes),
            ("Clone", GitTab::Clone),
        ] {
            let button = if self.git_mgr.tab() == tab {
                widget::button::standard(label)
            } else {
                widget::button::text(label)
            };
            top.push(button.on_press(Message::GitTabSelected(tab)).into());
        }
        let mut items: Vec<Element<'_, Message>> = vec![widget::row(top).spacing(4).into()];
        // Repo strip.
        if let Some(status) = &self.git_status {
            let mut strip = match &status.branch {
                Some(b) => format!("⎇ {b}"),
                None => "detached HEAD".to_string(),
            };
            if ahead > 0 {
                strip.push_str(&format!(" ↑{ahead}"));
            }
            if behind > 0 {
                strip.push_str(&format!(" ↓{behind}"));
            }
            if let Some(up) = &status.upstream {
                strip.push_str(&format!(" vs {up}"));
            } else {
                strip.push_str(" (no upstream)");
            }
            let conflicts = status.conflicts().len();
            if conflicts > 0 {
                strip.push_str(&format!("  ⚠ {conflicts} conflict(s)"));
            }
            items.push(
                widget::text(strip)
                    .class(cosmic::theme::Text::Color(hex_color(ACCENT_BLUE)))
                    .into(),
            );
        } else if let Some(error) = &self.git_error {
            items.push(
                widget::text(error.clone())
                    .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
                    .into(),
            );
        }
        // Confirm banner for destructive actions.
        if let Some(confirm) = &self.git_mgr.confirm {
            items.push(
                widget::row(vec![
                    widget::text(confirm.prompt())
                        .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
                        .width(Length::Fill)
                        .into(),
                    widget::button::suggested("Yes, do it")
                        .on_press(Message::GitConfirmYes)
                        .into(),
                    widget::button::text("Cancel")
                        .on_press(Message::GitConfirmNo)
                        .into(),
                ])
                .spacing(6)
                .into(),
            );
        }
        let body: Element<'_, Message> = match self.git_mgr.tab() {
            GitTab::Changes => widget::row(vec![
                self.git_panel_view(),
                self.git_diff_view(),
                self.git_right_view(),
            ])
            .spacing(8)
            .height(Length::Fill)
            .into(),
            GitTab::History => widget::row(vec![self.git_history_view(), self.git_diff_view()])
                .spacing(8)
                .height(Length::Fill)
                .into(),
            GitTab::Branches => self.git_branches_view(),
            GitTab::Remotes => self.git_remotes_view(),
            GitTab::Clone => self.git_clone_view(),
        };
        items.push(
            widget::container(body)
                .height(Length::Fill)
                .width(Length::Fill)
                .into(),
        );
        items.push(self.git_output_view());
        widget::column(items)
            .spacing(6)
            .padding(8)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Git Output: the transcript of real git commands and
    /// their output (streamed for clone/fetch/pull/push).
    fn git_output_view(&self) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = vec![widget::text::heading("Git Output").into()];
        if self.git_mgr.output.is_empty() {
            items.push(widget::text("Git commands and their output appear here.").into());
        } else {
            for line in self.git_mgr.output.iter().rev().take(60).rev() {
                let colour = if line.starts_with("$ ") {
                    hex_color(GLOW_TRAIL)
                } else {
                    Color::WHITE
                };
                items.push(
                    widget::text(line.clone())
                        .class(cosmic::theme::Text::Color(colour))
                        .into(),
                );
            }
        }
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(2)
                    .padding(8)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .height(Length::Fixed(130.0))
        .width(Length::Fill)
        .into()
    }

    /// Diff centre: Unified/Split toggle, per-file sections,
    /// per-hunk stage/unstage/discard, blame + file history
    /// for the selected file. Additions in Pluto blue,
    /// removals in highlight purple, context white, hunk
    /// headers glow trail.
    fn git_diff_view(&self) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        let title = if self.git_mgr.diff_title.is_empty() {
            "Diff — click a changed file or a commit".to_string()
        } else {
            format!("Diff — {}", self.git_mgr.diff_title)
        };
        let mut head: Vec<Element<'_, Message>> =
            vec![widget::text::heading(truncate_middle(&title, 56))
                .width(Length::Fill)
                .into()];
        for (label, mode) in [
            ("Unified", GitDiffMode::Unified),
            ("Split", GitDiffMode::Split),
        ] {
            let button = if self.git_mgr.diff_mode() == mode {
                widget::button::standard(label)
            } else {
                widget::button::text(label)
            };
            head.push(button.on_press(Message::GitDiffModeSelected(mode)).into());
        }
        if let Some((path, _)) = &self.git_mgr.selected {
            head.push(
                widget::button::text("Blame")
                    .on_press_maybe((!self.git_busy).then_some(Message::GitBlame(path.clone())))
                    .into(),
            );
            head.push(
                widget::button::text("File history")
                    .on_press_maybe(
                        (!self.git_busy).then_some(Message::GitFileHistory(path.clone())),
                    )
                    .into(),
            );
        }
        items.push(widget::row(head).spacing(4).into());

        if self.git_mgr.diff_files.is_empty() {
            items.push(widget::text(
                "No diff to show — the file matches the index/HEAD, or nothing is selected yet.",
            )
            .into());
        }
        let selected_staged = self.git_mgr.selected.as_ref().map(|(_, s)| *s);
        for (fi, file) in self.git_mgr.diff_files.iter().enumerate() {
            items.push(
                widget::text(format!(
                    "{}  (+{} −{})",
                    file.display_path(),
                    file.additions(),
                    file.deletions()
                ))
                .class(cosmic::theme::Text::Color(hex_color(ACCENT_BLUE)))
                .into(),
            );
            if file.binary {
                items.push(widget::text("Binary file — no text diff.").into());
                continue;
            }
            for (hi, hunk) in file.hunks.iter().enumerate() {
                let mut hunk_head: Vec<Element<'_, Message>> =
                    vec![widget::text(hunk.header.clone())
                        .class(cosmic::theme::Text::Color(hex_color(GLOW_TRAIL)))
                        .width(Length::Fill)
                        .into()];
                // Per-hunk actions only for a working-tree file
                // diff (not a commit diff, not untracked).
                if let Some(staged) = selected_staged {
                    if !self.git_mgr.selected_untracked {
                        if staged {
                            hunk_head.push(
                                widget::button::text("Unstage hunk")
                                    .on_press_maybe(
                                        (!self.git_busy).then_some(Message::GitUnstageHunk(fi, hi)),
                                    )
                                    .into(),
                            );
                        } else {
                            hunk_head.push(
                                widget::button::text("Stage hunk")
                                    .on_press_maybe(
                                        (!self.git_busy).then_some(Message::GitStageHunk(fi, hi)),
                                    )
                                    .into(),
                            );
                            hunk_head.push(
                                widget::button::text("Discard hunk")
                                    .on_press_maybe(
                                        (!self.git_busy).then_some(Message::GitDiscardHunk(fi, hi)),
                                    )
                                    .into(),
                            );
                        }
                    }
                }
                items.push(widget::row(hunk_head).spacing(4).into());
                match self.git_mgr.diff_mode() {
                    GitDiffMode::Unified => {
                        for line in &hunk.lines {
                            let colour = match line.kind {
                                DiffLineKind::Add => hex_color(ACCENT_BLUE),
                                DiffLineKind::Remove => hex_color(HIGHLIGHT_PURPLE),
                                DiffLineKind::Meta => hex_color(GLOW_TRAIL),
                                DiffLineKind::Context => Color::WHITE,
                            };
                            items.push(
                                widget::text(line.text.clone())
                                    .class(cosmic::theme::Text::Color(colour))
                                    .into(),
                            );
                        }
                    }
                    GitDiffMode::Split => {
                        for (old, new) in git::split_hunk_rows(hunk) {
                            items.push(
                                widget::row(vec![
                                    widget::text(old.unwrap_or_default())
                                        .class(cosmic::theme::Text::Color(hex_color(
                                            HIGHLIGHT_PURPLE,
                                        )))
                                        .width(Length::FillPortion(1))
                                        .into(),
                                    widget::text(new.unwrap_or_default())
                                        .class(cosmic::theme::Text::Color(hex_color(ACCENT_BLUE)))
                                        .width(Length::FillPortion(1))
                                        .into(),
                                ])
                                .spacing(8)
                                .into(),
                            );
                        }
                    }
                }
            }
        }
        // Blame / file history for the selected file, under
        // the diff.
        if let Some(path) = &self.git_mgr.blame_path {
            items.push(widget::text::heading(format!("Blame — {path}")).into());
            for line in self.git_mgr.blame.iter().take(200) {
                items.push(
                    widget::text(format!(
                        "{} {} {:>4} {}",
                        line.hash,
                        truncate_middle(&line.author, 16),
                        line.line_no,
                        line.text
                    ))
                    .into(),
                );
            }
        }
        if let Some(path) = &self.git_mgr.file_history_path {
            items.push(widget::text::heading(format!("History — {path}")).into());
            for commit in &self.git_mgr.file_history {
                items.push(self.git_commit_row(commit));
            }
        }
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(2)
                    .padding(8)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn git_commit_row(&self, commit: &CommitInfo) -> Element<'_, Message> {
        let mut label = format!(
            "{} {} — {} ({})",
            commit.short, commit.subject, commit.author, commit.date
        );
        if !commit.decorations.is_empty() {
            label.push_str(&format!("  [{}]", commit.decorations));
        }
        widget::button::text(truncate_middle(&label, 72))
            .on_press(Message::GitShowCommit(
                commit.hash.clone(),
                format!("{} {}", commit.short, commit.subject),
            ))
            .width(Length::Fill)
            .into()
    }

    /// Right column of the Changes tab: branches, recent
    /// history, stashes, remotes (compact; full views are
    /// their own tabs).
    fn git_right_view(&self) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = vec![widget::text::heading("Branches").into()];
        if self.git_mgr.branches.is_empty() {
            items.push(widget::text("No branches yet.").into());
        }
        for branch in self.git_mgr.branches.iter().filter(|b| !b.remote) {
            items.push(self.git_branch_row(branch));
        }
        for branch in self.git_mgr.branches.iter().filter(|b| b.remote).take(8) {
            items.push(self.git_branch_row(branch));
        }
        items.push(widget::text::heading("History").into());
        if self.git_mgr.log.is_empty() {
            items.push(widget::text("No commits yet.").into());
        }
        for commit in self.git_mgr.log.iter().take(8) {
            items.push(self.git_commit_row(commit));
        }
        items.push(widget::text::heading("Stashes").into());
        items.push(
            widget::row(vec![
                widget::text_input("Stash message", self.git_mgr.stash_message.as_str())
                    .on_input(Message::GitStashMessageChanged)
                    .width(Length::Fill)
                    .into(),
                widget::button::text("Stash")
                    .on_press_maybe((!self.git_busy).then_some(Message::GitStashPush))
                    .into(),
            ])
            .spacing(4)
            .into(),
        );
        if self.git_mgr.stashes.is_empty() {
            items.push(widget::text("No stashes.").into());
        }
        for stash in &self.git_mgr.stashes {
            items.push(self.git_stash_row(stash));
        }
        items.push(widget::text::heading("Remotes").into());
        if self.git_mgr.remotes.is_empty() {
            items.push(widget::text("No remotes — add one in the Remotes tab.").into());
        }
        for remote in &self.git_mgr.remotes {
            items.push(widget::text(format!("{} — {}", remote.name, remote.fetch_url)).into());
        }
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(4)
                    .padding(8)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(300.0))
        .height(Length::Fill)
        .into()
    }

    fn git_branch_row(&self, branch: &Branch) -> Element<'_, Message> {
        let marker = if branch.current { "● " } else { "  " };
        let mut label = format!("{marker}{}", branch.name);
        if let Some(up) = &branch.upstream {
            label.push_str(&format!(" → {up}"));
        }
        let mut row_items: Vec<Element<'_, Message>> =
            vec![widget::button::text(truncate_middle(&label, 34))
                .on_press_maybe(
                    (!self.git_busy && !branch.current)
                        .then_some(Message::GitCheckout(branch.name.clone())),
                )
                .width(Length::Fill)
                .into()];
        if !branch.remote && !branch.current {
            row_items.push(
                widget::button::text("Delete")
                    .on_press_maybe(
                        (!self.git_busy)
                            .then_some(Message::GitDeleteBranch(branch.name.clone(), false)),
                    )
                    .into(),
            );
            row_items.push(
                widget::button::text("Force")
                    .on_press_maybe(
                        (!self.git_busy)
                            .then_some(Message::GitDeleteBranch(branch.name.clone(), true)),
                    )
                    .into(),
            );
        }
        widget::row(row_items).spacing(4).into()
    }

    fn git_stash_row(&self, stash: &StashEntry) -> Element<'_, Message> {
        widget::row(vec![
            widget::text(truncate_middle(
                &format!("stash@{{{}}} {}", stash.index, stash.message),
                30,
            ))
            .width(Length::Fill)
            .into(),
            widget::button::text("Pop")
                .on_press_maybe((!self.git_busy).then_some(Message::GitStashPop(stash.index)))
                .into(),
            widget::button::text("Apply")
                .on_press_maybe((!self.git_busy).then_some(Message::GitStashApply(stash.index)))
                .into(),
            widget::button::text("Drop")
                .on_press_maybe((!self.git_busy).then_some(Message::GitStashDrop(stash.index)))
                .into(),
        ])
        .spacing(4)
        .into()
    }

    /// History tab: the full log list (decorations included);
    /// clicking a commit shows its diff in the centre. A clean
    /// list, not a drawn graph — the floor from the brief.
    fn git_history_view(&self) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = vec![widget::text::heading("History").into()];
        if self.git_mgr.log.is_empty() {
            items.push(widget::text("No commits yet.").into());
        }
        for commit in &self.git_mgr.log {
            items.push(self.git_commit_row(commit));
        }
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(4)
                    .padding(8)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fixed(420.0))
        .height(Length::Fill)
        .into()
    }

    /// Branches & Tags tab: create, checkout, delete (confirm
    /// banner; force is its own explicit button), tags listed
    /// read-only this round.
    fn git_branches_view(&self) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = vec![
            widget::text::heading("Branches").into(),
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
            .spacing(4)
            .into(),
        ];
        if let Some(notice) = &self.git_notice {
            items.push(
                widget::text(notice.clone())
                    .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
                    .into(),
            );
        }
        items.push(widget::text::heading("Local").into());
        for branch in self.git_mgr.branches.iter().filter(|b| !b.remote) {
            items.push(self.git_branch_row(branch));
        }
        items.push(widget::text::heading("Remote").into());
        for branch in self.git_mgr.branches.iter().filter(|b| b.remote) {
            items.push(self.git_branch_row(branch));
        }
        items.push(widget::text::heading("Tags (read-only)").into());
        if self.git_mgr.tags.is_empty() {
            items.push(widget::text("No tags.").into());
        }
        for tag in &self.git_mgr.tags {
            items.push(widget::text(tag.clone()).into());
        }
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(4)
                    .padding(8)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    /// Remotes tab: list with fetch/push URLs, add, remove.
    fn git_remotes_view(&self) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = vec![
            widget::text::heading("Remotes").into(),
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
            .spacing(4)
            .into(),
        ];
        if let Some(notice) = &self.git_notice {
            items.push(
                widget::text(notice.clone())
                    .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
                    .into(),
            );
        }
        if self.git_mgr.remotes.is_empty() {
            items.push(widget::text("No remotes configured.").into());
        }
        for remote in &self.git_mgr.remotes {
            items.push(
                widget::row(vec![
                    widget::text(format!(
                        "{} — fetch {} · push {}",
                        remote.name, remote.fetch_url, remote.push_url
                    ))
                    .width(Length::Fill)
                    .into(),
                    widget::button::text("Remove")
                        .on_press_maybe(
                            (!self.git_busy)
                                .then_some(Message::GitRemoteRemove(remote.name.clone())),
                        )
                        .into(),
                ])
                .spacing(4)
                .into(),
            );
        }
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(4)
                    .padding(8)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    /// Clone tab: URL, destination, shallow/submodules, real
    /// `git clone` streamed to Git Output; on success the
    /// cloned project opens. Works with no project open.
    fn git_clone_view(&self) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = vec![
            widget::text::heading("Clone a repository").into(),
            widget::text("Repository URL").into(),
            widget::text_input(
                "https://github.com/you/project.git",
                self.git_mgr.clone_url.as_str(),
            )
            .on_input(Message::GitCloneUrlChanged)
            .width(Length::Fill)
            .into(),
            widget::text("Destination folder (empty = derive from the URL)").into(),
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
            .into(),
            widget::button::suggested(if self.git_busy {
                "Cloning…"
            } else {
                "Clone"
            })
            .on_press_maybe((!self.git_busy).then_some(Message::GitCloneStart))
            .into(),
            widget::text(
                "Progress streams to Git Output below. RustyIDE never prompts for or stores credentials — a private repo needs your git credential helper or SSH key already configured; without one, git's own error is shown.",
            )
            .into(),
        ];
        if let Some(notice) = &self.git_notice {
            items.push(
                widget::text(notice.clone())
                    .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
                    .into(),
            );
        }
        widget::container(
            widget::scrollable(
                widget::column(items)
                    .spacing(6)
                    .padding(8)
                    .width(Length::Fill),
            )
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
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
        widget::text(truncate_middle(&label, 72)).into()
    }

    /// Status bar (UI restyle round, mockup): branch, error /
    /// warning counts from rust-analyzer diagnostics,
    /// rust-analyzer status, cursor Ln/Col, UTF-8, language.
    /// Dark bar (#232323, a shade under the #2E2E2E base) with
    /// the live bits in Pluto blue — not a solid blue bar. A
    /// missing value is simply absent: no branch without a
    /// `.git`, no counts without diagnostics.
    fn status_bar_view(&self) -> Element<'_, Message> {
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
                    widget::text(label)
                        .class(cosmic::theme::Text::Color(hex_color(ACCENT_BLUE)))
                        .into(),
                );
            }
        }
        left.push(
            widget::text(format!("⊘ {errors}  ⚠ {warnings}",))
                .class(cosmic::theme::Text::Color(if errors > 0 {
                    hex_color(ACCENT_BLUE)
                } else {
                    Color::WHITE
                }))
                .into(),
        );
        let (lsp_label, lsp_live) = match &self.lsp_status {
            LspStatus::NotStarted => ("rust-analyzer —", false),
            LspStatus::Starting => ("rust-analyzer …", false),
            LspStatus::Running => ("rust-analyzer ✓", true),
            LspStatus::NotFound => ("rust-analyzer not found", false),
            LspStatus::Failed(_) => ("rust-analyzer failed", false),
        };
        left.push(
            widget::text(lsp_label)
                .class(cosmic::theme::Text::Color(if lsp_live {
                    hex_color(ACCENT_BLUE)
                } else {
                    Color::WHITE
                }))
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
        let mut row_items = left;
        row_items.push(widget::text("").width(Length::Fill).into());
        row_items.push(
            widget::text(format!("Ln {}, Col {}", cursor.line + 1, cursor.column + 1)).into(),
        );
        row_items.push(widget::text("UTF-8").into());
        row_items.push(widget::text(lang).into());
        widget::container(widget::row(row_items).spacing(16))
            .padding(6)
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(status_bar_style))
            .into()
    }

    /// The v4 absolute canvas, as the designer window shows it
    /// for a form tab: the Canvas plus its Delete / Generate-program
    /// buttons and the "Placing …" hint. The Absolute/Flex switch
    /// is the designer window's tab row now, not a mode row here
    /// (UI restyle round); the Flex canvas is `flex_design_view`
    /// in flex.rs, hosted by `designer_view` directly.
    fn design_view(&self) -> Element<'_, Message> {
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
        let mut items: Vec<Element<'_, Message>> = vec![canvas];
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
                    widget::button::standard("Generate program → src/bin")
                        .on_press(Message::GenerateFormProgram)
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

    /// The designer window (UI restyle round, mockup): form tabs
    /// in the title row, Toolbox left, canvas centre, Properties
    /// right, designer status bar. The tab row is the mode
    /// switch: one tab per opened `.form.json` (absolute canvas),
    /// a Flex tab (tree-schema preview), "+" for a new form, and
    /// Undo/Redo on the right while in Flex mode. Fixed sides +
    /// Fill centre, same v4 rule as the main window, so
    /// maximise -> un-maximise cannot overlap the panels.
    fn designer_view(&self) -> Element<'_, Message> {
        let mut tabs: Vec<Element<'_, Message>> = Vec::new();
        for (i, path) in self.designer_form_tabs.iter().enumerate() {
            let label = form_tab_label(path);
            let active = self.designer_active == DesignerActive::Form(i);
            let button = if active {
                widget::button::standard(label)
            } else {
                widget::button::text(label)
            };
            tabs.push(
                button
                    .on_press(Message::DesignerTabSelected(DesignerActive::Form(i)))
                    .into(),
            );
        }
        let flex_active = self.designer_active == DesignerActive::Flex;
        let flex_button = if flex_active {
            widget::button::standard("Flex")
        } else {
            widget::button::text("Flex")
        };
        tabs.push(
            flex_button
                .on_press(Message::DesignerTabSelected(DesignerActive::Flex))
                .into(),
        );
        tabs.push(
            widget::button::text("+")
                .on_press(Message::DesignerNewForm)
                .into(),
        );
        // Flex undo/redo (Milestone 3): disabled when the history
        // has nothing to undo/redo, via on_press_maybe — never a
        // button that looks real but does nothing.
        if flex_active {
            tabs.push(
                widget::button::standard("Undo")
                    .on_press_maybe(if self.flex_history.can_undo() {
                        Some(Message::FlexUndo)
                    } else {
                        None
                    })
                    .into(),
            );
            tabs.push(
                widget::button::standard("Redo")
                    .on_press_maybe(if self.flex_history.can_redo() {
                        Some(Message::FlexRedo)
                    } else {
                        None
                    })
                    .into(),
            );
        }
        let tab_row = widget::row(tabs).spacing(8);

        // Body: [toolbox | canvas | properties] in absolute mode,
        // [schema picker | flex canvas | flex inspector] in Flex.
        let (left, centre, right): (
            Element<'_, Message>,
            Element<'_, Message>,
            Element<'_, Message>,
        ) = if flex_active {
            (
                self.flex_left_view(),
                flex_design_view(
                    self.flex_schema_choice,
                    &self.flex_schema,
                    self.flex_selected.as_deref(),
                    &self.flex_text_values,
                    &self.flex_toggle_values,
                ),
                widget::container(flex_inspector_view(
                    &self.flex_schema,
                    self.flex_selected.as_deref(),
                ))
                .width(Length::Fixed(SIDE_RIGHT_WIDTH))
                .height(Length::Fill)
                .into(),
            )
        } else {
            (
                self.toolbox_view(),
                self.design_view(),
                self.properties_view(),
            )
        };
        let body = widget::row(vec![left, centre, right])
            .spacing(8)
            .height(Length::Fill);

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
        let status = widget::row(vec![
            widget::text(count_label).into(),
            widget::text(sync_label)
                .class(cosmic::theme::Text::Color(
                    if self.flex_codegen_dirty || self.form_dirty {
                        hex_color(ACCENT_BLUE)
                    } else {
                        Color::WHITE
                    },
                ))
                .width(Length::Fill)
                .into(),
        ])
        .spacing(16);

        // The designer window bypasses libcosmic's main-window
        // template (`view_main`), which is what paints the main
        // window's dark background — without this container the
        // window renders transparent and the desktop shows
        // through (same trap as rv64-emu-gui's display window).
        widget::container(
            widget::column(vec![tab_row.into(), body.into(), status.into()])
                .spacing(8)
                .padding(8)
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
    fn flex_left_view(&self) -> Element<'_, Message> {
        let items: Vec<Element<'_, Message>> = vec![
            widget::text::heading("Form").into(),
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
        .width(Length::Fixed(SIDE_LEFT_WIDTH))
        .height(Length::Fill)
        .into()
    }

    /// Toolbox column for the designer window (UI restyle round):
    /// the left panel in the mockup. Real buttons, not bare
    /// links: the one being placed is marked selected (accent
    /// state). Absolute mode only — the flex canvas has no
    /// placement, so it gets the schema picker instead.
    fn toolbox_view(&self) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = vec![widget::text::heading("Toolbox").into()];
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
        .width(Length::Fixed(SIDE_LEFT_WIDTH))
        .height(Length::Fill)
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
        let mut column_items: Vec<Element<'_, Message>> =
            vec![widget::TextEditor::new(&self.editor)
                .id(WidgetId::new(CODE_EDITOR_ID))
                .on_action(Message::EditorAction)
                .font(cosmic::iced::Font::MONOSPACE)
                .padding(8)
                .height(Length::Fill)
                .into()];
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

    /// Menu buttons in the header bar, in order, as (label,
    /// message, suggested). Pure function of whether a process is
    /// running, so the order is unit-testable without an `App`
    /// instance. The "RustyIDE" heading is NOT in this list — it
    /// is the first element of `header_start()` — so the header
    /// shows RustyIDE exactly once. `suggested` marks the Run
    /// button: the mockup's prominent Run button, in the theme
    /// accent.
    fn header_menu_items(running: bool) -> [(&'static str, Message, bool); 9] {
        [
            ("New Project", Message::NewProjectDialog, false),
            ("Open Folder", Message::OpenFolderDialog, false),
            ("Save", Message::Save, false),
            ("Build", Message::Build, false),
            (
                if running { "Running…" } else { "Run (F5)" },
                Message::Run,
                true,
            ),
            ("Debug", Message::Debug, false),
            ("Package", Message::Package, false),
            ("Stop", Message::Stop, false),
            ("Designer", Message::ToggleDesignerWindow, false),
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

    /// Properties column for the designer window (UI restyle
    /// round): the right panel in the mockup. The v4 Toolbox used
    /// to share this panel above the divider; it is the left
    /// panel now (`toolbox_view`), so the divider is gone — the
    /// panel edge is the separation. Absolute mode only; the
    /// flex inspector (`flex_inspector_view`) is hosted directly
    /// by `designer_view`.
    fn properties_view(&self) -> Element<'_, Message> {
        let mut items: Vec<Element<'_, Message>> = vec![widget::text::heading("Properties").into()];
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
            widget::button::text("Terminal")
                .on_press(Message::BottomTabSelected(BottomTab::Console))
                .into(),
            widget::button::text(format!("Tasks ({})", self.tasks.len()))
                .on_press(Message::BottomTabSelected(BottomTab::Tasks))
                .into(),
            widget::button::text(format!("Breakpoints ({})", self.breakpoints.len()))
                .on_press(Message::BottomTabSelected(BottomTab::Breakpoints))
                .into(),
            widget::button::text(format!("Problems ({})", self.lsp_diagnostics.len()))
                .on_press(Message::BottomTabSelected(BottomTab::Diagnostics))
                .into(),
            widget::button::text(if matches!(self.dap_status, DapStatus::Paused { .. }) {
                "Debug — paused"
            } else {
                "Debug"
            })
            .on_press(Message::BottomTabSelected(BottomTab::Debug))
            .into(),
            widget::button::text(if self.profile_running {
                "Profile — sampling…"
            } else {
                "Profile"
            })
            .on_press(Message::BottomTabSelected(BottomTab::Profile))
            .into(),
            widget::button::text(format!(
                "Translations ({})",
                self.i18n_catalog.current_entries().count()
            ))
            .on_press(Message::BottomTabSelected(BottomTab::Translations))
            .into(),
            widget::button::text("Clear terminal")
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
                        widget::button::text("Stop")
                            .on_press_maybe(active.then_some(Message::Stop))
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
                        widget::button::text("Stop & show results")
                            .on_press_maybe(self.profile_running.then_some(Message::Stop))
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
                                    .class(cosmic::theme::Container::custom(profile_bar_style))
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
                                .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
                                .into(),
                        );
                    }
                    if let Some(notice) = &self.i18n_notice {
                        items.push(widget::text(notice.clone()).into());
                    }
                    if self.i18n_dirty {
                        items.push(
                            widget::text("Unsaved changes — Save translations to keep them.")
                                .class(cosmic::theme::Text::Color(hex_color(HIGHLIGHT_PURPLE)))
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
                                            HIGHLIGHT_PURPLE,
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
        widget::column(vec![tabs.into(), content])
            .spacing(8)
            .padding(8)
            .width(Length::Fill)
            .height(Length::FillPortion(1))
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

/// Status-bar style: a shade darker than the #2E2E2E base so the
/// bar reads as a bar, in both light and dark themes (the app
/// forces the dark theme, but the style does not depend on it).
fn status_bar_style(_theme: &cosmic::theme::Theme) -> cosmic::iced::widget::container::Style {
    cosmic::iced::widget::container::Style {
        background: Some(cosmic::iced::Background::Color(hex_color(STATUS_BAR_BG))),
        ..Default::default()
    }
}

/// Profile hot-spot bar: Pluto accent blue (#3E88FF), width
/// scaled by the row's self-time percentage (backlog round 5).
fn profile_bar_style(_theme: &cosmic::theme::Theme) -> cosmic::iced::widget::container::Style {
    cosmic::iced::widget::container::Style {
        background: Some(cosmic::iced::Background::Color(hex_color(ACCENT_BLUE))),
        ..Default::default()
    }
}

/// Background style for the designer window: the same theme window
/// background the main window gets from libcosmic's template
/// (`view_main` paints `theme.cosmic().background(...).base`), so
/// the designer window matches the IDE in both light and dark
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
    fn header_shows_rustyide_exactly_once_on_the_left() {
        // The centre title must be empty (libcosmic renders no
        // centre element at all then), and the menu must not
        // contain the name either — the single "RustyIDE" is the
        // heading in header_start().
        assert!(App::HEADER_TITLE.is_empty());
        let labels: Vec<&str> = App::header_menu_items(false)
            .iter()
            .map(|(label, _, _)| *label)
            .collect();
        assert_eq!(
            labels,
            [
                "New Project",
                "Open Folder",
                "Save",
                "Build",
                "Run (F5)",
                "Debug",
                "Package",
                "Stop",
                "Designer"
            ]
        );
        assert!(!labels.contains(&"RustyIDE"));
        let mut all = vec!["RustyIDE"];
        all.extend(labels);
        assert_eq!(all.iter().filter(|label| **label == "RustyIDE").count(), 1);
        // While running, only the Run label changes; the order and
        // the messages do not. Run is the suggested (accent)
        // button; the rest are plain.
        let running = App::header_menu_items(true);
        assert_eq!(running[4].0, "Running…");
        assert!(matches!(running[4].1, Message::Run));
        assert!(running[4].2);
        assert!(matches!(running[0].1, Message::NewProjectDialog));
        assert!(matches!(running[5].1, Message::Debug));
        assert!(matches!(running[6].1, Message::Package));
        assert!(matches!(running[7].1, Message::Stop));
        assert!(matches!(running[8].1, Message::ToggleDesignerWindow));
        assert!(!running[8].2);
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
            designer_window: None,
            designer_form_tabs: Vec::new(),
            designer_active: DesignerActive::Flex,
            open_files: Vec::new(),
            file_texts: HashMap::new(),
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
            toolbox_pending: None,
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
            dap_stop_deadline: None,
            running: None,
            run_rx: None,
            run_label: String::new(),
            show_new_dialog: false,
            np_name: String::new(),
            np_kind: ProjectKind::Graphical,
            np_location: String::new(),
            open_path: String::new(),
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
        // A close for another window is ignored.
        let _ = app.update(Message::DesignerWindowClosed(window::Id::unique()));
        assert_eq!(app.designer_window, Some(id));
        let _ = app.update(Message::DesignerWindowClosed(id));
        assert_eq!(app.designer_window, None);
    }

    #[test]
    fn ensure_designer_window_opens_once() {
        let mut app = test_app();
        assert_eq!(app.designer_window, None);
        let _ = app.ensure_designer_window();
        assert!(app.designer_window.is_some());
        let id = app.designer_window;
        let _ = app.ensure_designer_window();
        assert_eq!(app.designer_window, id);
    }

    #[test]
    fn designer_new_form_creates_file_and_tab() {
        let dir = std::env::temp_dir().join(format!("rustide-test-newform-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("forms")).unwrap();
        let mut app = test_app();
        app.project = Some(Project::new("demo", ProjectKind::Graphical, dir.clone()));
        let _ = app.update(Message::DesignerNewForm);
        let created = dir.join("forms").join("Form2.form.json");
        assert!(created.exists());
        assert_eq!(app.designer_form_tabs, vec![created.clone()]);
        assert_eq!(app.designer_active, DesignerActive::Form(0));
        assert_eq!(app.form_path.as_ref(), Some(&created));
        // A second "+" takes the next free name.
        let _ = app.update(Message::DesignerNewForm);
        assert_eq!(app.designer_form_tabs.len(), 2);
        assert_eq!(
            app.designer_form_tabs[1],
            dir.join("forms").join("Form3.form.json")
        );
        let _ = std::fs::remove_dir_all(&dir);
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
        let _ = app.update(Message::Stop);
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
        assert_eq!(app.db_mgr.recents, vec![path.clone()]);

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
}
