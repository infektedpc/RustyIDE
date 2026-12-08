//! RustyIDE core: project/form models, Rust syntax highlighting,
//! event-stub code generation, TODO/FIXME task scanning, breakpoints
//! and process-output streaming. No GUI dependencies: everything here
//! is unit-testable headlessly.

pub mod breakpoints;
pub mod codegen;
pub mod form;
pub mod highlight;
pub mod layout;
pub mod project;
pub mod run;
pub mod tasks;
pub mod ui_schema;

pub use breakpoints::Breakpoints;
pub use codegen::generate_ui_file;
pub use form::{Control, ControlKind, Form};
pub use highlight::{highlight_rust, TokenKind};
pub use layout::{canvas_transform, clamp_rect_to, plural, truncate_middle, vertical_split};
pub use project::{scaffold_project, Project, ProjectKind};
pub use tasks::{scan_tasks, TaskItem};
pub use ui_schema::{
    ButtonStyle, FormKind, FormSchema, LayoutProps, ParamType, ParamValue, SizeRule, WidgetKind,
    WidgetNode,
};
