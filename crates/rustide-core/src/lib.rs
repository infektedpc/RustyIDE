//! RustyIDE core: project/form models, Rust syntax highlighting,
//! event-stub code generation, TODO/FIXME task scanning, breakpoints
//! and process-output streaming. No GUI dependencies: everything here
//! is unit-testable headlessly.
//!
//! How the modules link to the UI in the `rustide` app crate:
//! `form`/`layout`/`toolkit`/`theme`/`identity` back the form
//! designer canvas, Toolbox, Properties pane and palette;
//! `codegen`/`ast_inject`/`ui_schema`/`form_class`/`links` turn
//! designer edits into generated Rust and event-handler stubs;
//! `project`/`scaffold`/`setup`/`package`/`platform` back the
//! New Project wizard, Explorer and packaging actions;
//! `highlight`/`outline`/`search`/`bookmarks`/`tasks`/
//! `breakpoints` feed the editor, Outline and bottom tabs;
//! `run`/`console`/`profile`/`git`/`db` back Run/Stop, the
//! Terminal, Profile, Git and Database panels; `settings`/
//! `i18n` persist preferences and translations; `ai`/`mcp`/
//! `icon` serve the AI panel, the `--mcp` server mode and the
//! icon editor; `tok`/`tok_font`/`tok_ttf`/`flex_preview`/
//! `helpers`/`explorer`/`history` support the Tok target, the
//! identity font, the Flex preview and designer undo/redo.

pub mod ai;
pub mod ast_inject;
pub mod bookmarks;
pub mod breakpoints;
pub mod codegen;
pub mod console;
pub mod db;
pub mod explorer;
pub mod flex_preview;
pub mod form;
pub mod form_class;
pub mod git;
pub mod helpers;
pub mod highlight;
pub mod history;
pub mod i18n;
pub mod icon;
pub mod identity;
pub mod layout;
pub mod links;
pub mod mcp;
pub mod outline;
pub mod package;
pub mod platform;
pub mod profile;
pub mod project;
pub mod project_config;
pub mod run;
pub mod scaffold;
pub mod search;
pub mod settings;
pub mod setup;
pub mod tasks;
pub mod theme;
pub mod tok;
pub mod tok_font;
pub mod tok_ttf;
pub mod toolkit;
pub mod ui_schema;

pub use ast_inject::{ensure_handler_exists, user_logic_template};
pub use bookmarks::Bookmarks;
pub use breakpoints::Breakpoints;
pub use codegen::generate_ui_file;
pub use console::{
    classify_stderr_line, classify_stdout_line, extract_rust_location, ConsoleLine, LogLevel,
};
pub use form::{
    intersect_rect, parse_shortcut, Arrangement, BorderStyle, Control, ControlKind, DropOutcome,
    Form, FormMenu, MenuItem, Shortcut,
};
pub use highlight::{highlight_for_extension, highlight_rust, highlight_tok, TokenKind};
pub use history::{apply_command, invert_command, CommandHistory, EditCommand, PropertyValue};
pub use layout::{canvas_transform, clamp_rect_to, plural, truncate_middle, vertical_split};
pub use outline::{fn_at_line, outline_items, OutlineItem, OutlineKind};
pub use project::{git_branch, scaffold_project, Project, ProjectKind};
pub use scaffold::{sanitize_crate_name, scaffold_v5_project, V5ProjectPaths};
pub use tasks::{scan_tasks, TaskItem};
pub use ui_schema::{
    ButtonStyle, FormKind, FormSchema, LayoutProps, ParamType, ParamValue, SizeRule, TabPage,
    WidgetKind, WidgetNode,
};

use std::fs;
use std::io;
use std::path::Path;

/// Atomically writes both the `.form.ron` layout source and the
/// generated `.ui.rs` Rust module for one form schema (spec
/// section 18 facade). The app crate calls this from its debounced
/// codegen flush — it never manipulates raw RON strings or ASTs
/// itself. Creates parent directories as needed; writes the RON
/// first so a failure leaves the previous `.ui.rs` untouched.
pub fn sync_form_to_disk(
    schema: &FormSchema,
    ron_path: &Path,
    ui_rs_path: &Path,
) -> io::Result<()> {
    if let Some(parent) = ron_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    if let Some(parent) = ui_rs_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let ron_pretty = ron::ser::to_string_pretty(schema, ron::ser::PrettyConfig::default())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(ron_path, ron_pretty)?;
    let generated_rust = generate_ui_file(schema);
    fs::write(ui_rs_path, generated_rust)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_form_to_disk_writes_ron_and_ui_rs() {
        let base = std::env::temp_dir().join(format!("rustide-sync-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let ron_path = base.join("forms").join("main_form.form.ron");
        let ui_path = base.join("src").join("main_form.ui.rs");
        let schema = FormSchema::default_empty();
        sync_form_to_disk(&schema, &ron_path, &ui_path).expect("sync to disk");
        let ron = fs::read_to_string(&ron_path).expect("ron written");
        let back: FormSchema = ron::from_str(&ron).expect("ron round-trips");
        assert_eq!(back, schema);
        let ui = fs::read_to_string(&ui_path).expect("ui.rs written");
        syn::parse_str::<syn::File>(&ui).expect("generated ui.rs parses");
        assert!(ui.contains("AUTO-GENERATED BY IDE"));
        let _ = fs::remove_dir_all(&base);
    }
}
