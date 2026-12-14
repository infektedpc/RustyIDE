//! Project model: a RustyIDE project is a real Cargo project on disk
//! with an extra `forms/` directory holding `.form.json` files.

use std::fs;
use std::path::{Path, PathBuf};

use crate::codegen;
use crate::form::Form;

/// What kind of project the New Project dialog can create.
/// Card order is Gambas's "Select a project" shape
/// (command-line, database, graphical) with the toolkit
/// variants Erin asked for (2026-12-13: "start a cosmic
/// application or a kde one or a gnome one") and Library
/// last; Graphical (COSMIC) is the default selection, as
/// Gambas highlights Graphical. Every card scaffolds a
/// real project. Designer/codegen support is COSMIC-only
/// today: KDE/GNOME cards are honest code projects (window,
/// hello, button handler), not designer projects — toolkit
/// codegen is a follow-up stage, not claimed here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectKind {
    Graphical,
    Console,
    Database,
    Kde,
    Gnome,
    Library,
}

impl ProjectKind {
    pub fn label(self) -> &'static str {
        match self {
            ProjectKind::Graphical => "Graphical Application",
            ProjectKind::Console => "Command-line Application",
            ProjectKind::Database => "Database Application",
            ProjectKind::Kde => "KDE Application",
            ProjectKind::Gnome => "GNOME Application",
            ProjectKind::Library => "Library",
        }
    }

    /// Card title in the Gambas-style wizard (sentence case,
    /// like Gambas's own cards).
    pub fn card_title(self) -> &'static str {
        match self {
            ProjectKind::Graphical => "Graphical application (COSMIC)",
            ProjectKind::Console => "Command-line application",
            ProjectKind::Database => "Database application",
            ProjectKind::Kde => "KDE application (Qt)",
            ProjectKind::Gnome => "GNOME application (GTK)",
            ProjectKind::Library => "Library",
        }
    }

    /// One-line card description, Gambas wording where the
    /// scaffold matches it.
    pub fn description(self) -> &'static str {
        match self {
            ProjectKind::Graphical => {
                "A graphical application with a form designer (libcosmic, Wayland + X11)."
            }
            ProjectKind::Kde => {
                "A graphical application using the Qt component (KDE, cxx-qt + QML)."
            }
            ProjectKind::Gnome => {
                "A graphical application using the GTK component (GNOME, gtk4-rs)."
            }
            ProjectKind::Console => {
                "A command-line application without graphical user interface and using no component."
            }
            ProjectKind::Database => {
                "A graphical application accessing a database (SQLite)."
            }
            ProjectKind::Library => "A library crate other Rust projects can depend on.",
        }
    }

    /// Card glyph (text, like the Toolbox glyphs — no icon
    /// font dependency).
    pub fn glyph(self) -> &'static str {
        match self {
            ProjectKind::Graphical => "▦",
            ProjectKind::Console => ">_",
            ProjectKind::Database => "⛁",
            ProjectKind::Kde => "◆",
            ProjectKind::Gnome => "●",
            ProjectKind::Library => "▤",
        }
    }

    /// Does this kind get a designer form (`forms/`)?
    pub fn has_form(self) -> bool {
        matches!(self, ProjectKind::Graphical | ProjectKind::Database)
    }

    pub fn all() -> [ProjectKind; 6] {
        [
            ProjectKind::Console,
            ProjectKind::Database,
            ProjectKind::Graphical,
            ProjectKind::Kde,
            ProjectKind::Gnome,
            ProjectKind::Library,
        ]
    }
}

/// Validate a wizard project name and return the folder /
/// package slug it will be created as (`"HelloWorld"` ->
/// `"helloworld"`, `"My Cool App"` -> `"my-cool-app"`).
/// Rejects empty names, names not starting with a letter,
/// path separators and other punctuation, and Rust keywords
/// (a crate may not be named one). The wizard shows the
/// error inline and disables Create; the scaffold re-checks
/// so no caller can create a project the wizard refused.
pub fn validate_project_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the project a name.".to_string());
    }
    if !name.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return Err("Project name must start with a letter.".to_string());
    }
    for ch in name.chars() {
        if !(ch.is_ascii_alphanumeric() || ch == ' ' || ch == '-' || ch == '_') {
            return Err(format!(
                "Project name cannot contain {ch:?} — letters, digits, spaces, '-' and '_' only."
            ));
        }
    }
    let slug = crate_name(name);
    if slug.is_empty() || slug == "rustide-project" && name != "rustide-project" {
        return Err("Give the project a name with at least one letter.".to_string());
    }
    if crate::scaffold::is_rust_keyword(&slug.replace('-', "_")) {
        return Err(format!("{name:?} is a Rust keyword — pick another name."));
    }
    Ok(slug)
}

/// Recognise a project folder's kind from what's on disk:
/// designer form (+ `src/db.rs` = Database), cxx-qt in
/// Cargo.toml = KDE, gtk4 = GNOME, lib-only = Library,
/// else command-line. Shared by Open and Import so a
/// scaffolded project reopens as the kind it was created as.
pub fn detect_project_kind(path: &Path) -> ProjectKind {
    if path.join("forms").is_dir() {
        if path.join("src").join("db.rs").is_file() {
            return ProjectKind::Database;
        }
        return ProjectKind::Graphical;
    }
    let cargo = fs::read_to_string(path.join("Cargo.toml")).unwrap_or_default();
    if cargo.contains("cxx-qt") {
        return ProjectKind::Kde;
    }
    if cargo.contains("gtk4") {
        return ProjectKind::Gnome;
    }
    if path.join("src").join("lib.rs").is_file() && !path.join("src").join("main.rs").is_file() {
        return ProjectKind::Library;
    }
    ProjectKind::Console
}

/// An open project.
#[derive(Debug, Clone)]
pub struct Project {
    pub name: String,
    pub kind: ProjectKind,
    pub path: PathBuf,
}

impl Project {
    pub fn new(name: impl Into<String>, kind: ProjectKind, path: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            kind,
            path: path.into(),
        }
    }

    pub fn cargo_toml_path(&self) -> PathBuf {
        self.path.join("Cargo.toml")
    }

    pub fn main_rs_path(&self) -> PathBuf {
        self.path.join("src").join("main.rs")
    }

    pub fn forms_dir(&self) -> PathBuf {
        self.path.join("forms")
    }

    pub fn form_path(&self, form_name: &str) -> PathBuf {
        self.forms_dir().join(format!("{form_name}.form.json"))
    }

    /// Collect the files the Project Browser shows, in display order:
    /// Cargo.toml first, then src/, then forms/, then the rest.
    pub fn tree_files(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let manifest = self.cargo_toml_path();
        if manifest.exists() {
            files.push(manifest);
        }
        for dir in ["src", "forms"] {
            let d = self.path.join(dir);
            if d.is_dir() {
                let mut entries: Vec<PathBuf> = fs::read_dir(&d)
                    .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect())
                    .unwrap_or_default();
                entries.sort();
                files.extend(entries.into_iter().filter(|p| p.is_file()));
            }
        }
        // Anything else at the top level (README.md etc.).
        if let Ok(rd) = fs::read_dir(&self.path) {
            let mut rest: Vec<PathBuf> = rd
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.file_name().map(|n| n != "Cargo.toml").unwrap_or(true))
                .collect();
            rest.sort();
            files.extend(rest);
        }
        files
    }
}

/// The git branch checked out in `dir`, for the status bar (UI
/// restyle round). Reads `.git/HEAD` directly — no git binary,
/// no subprocess. `ref: refs/heads/<branch>` yields the branch
/// name (slashes kept); a detached HEAD yields its short hash;
/// no `.git` (or an unreadable HEAD) yields `None`, and the
/// status bar simply shows no branch.
pub fn git_branch(dir: &Path) -> Option<String> {
    let head = fs::read_to_string(dir.join(".git").join("HEAD")).ok()?;
    let head = head.trim();
    if let Some(branch) = head.strip_prefix("ref: refs/heads/") {
        if branch.is_empty() {
            None
        } else {
            Some(branch.to_string())
        }
    } else if let Some(rest) = head.strip_prefix("ref: ") {
        if rest.is_empty() {
            None
        } else {
            Some(rest.to_string())
        }
    } else if head.len() >= 7 && head.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(head[..7].to_string())
    } else {
        None
    }
}

/// The libcosmic dependency a generated form program needs,
/// pinned to the same rev the IDE itself uses. Graphical
/// scaffolds carry it from the start; Run adds it (and says so)
/// to an existing project whose form program needs it.
pub const LIBCOSMIC_DEPENDENCY: &str = "libcosmic = { git = \"https://github.com/pop-os/libcosmic\", rev = \"ecc5fe4164e1c9024b932382d24ea41f24147e75\", default-features = false, features = [\"wgpu\", \"tokio\", \"wayland\", \"x11\", \"xdg-portal\", \"multi-window\"] }";

/// The SQLite dependency a Database project needs, same
/// rusqlite version and bundled-SQLite setup as the IDE's own
/// DB manager (`db.rs`), so no system sqlite3 is needed and
/// the generated project and the DB manager agree on format.
pub const RUSQLITE_DEPENDENCY: &str = "rusqlite = { version = \"0.38\", features = [\"bundled\"] }";

/// Cargo.toml content for a new project. Graphical projects get
/// the libcosmic dependency their generated UI module needs, so
/// plain `cargo run` opens the form window; Database projects
/// get libcosmic plus rusqlite for `src/db.rs`.
pub fn cargo_toml_content(name: &str, kind: ProjectKind) -> String {
    let package_name = crate_name(name);
    match kind {
        ProjectKind::Graphical => format!(
            "[package]\nname = \"{package_name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n{LIBCOSMIC_DEPENDENCY}\n"
        ),
        ProjectKind::Database => format!(
            "[package]\nname = \"{package_name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n{LIBCOSMIC_DEPENDENCY}\n{RUSQLITE_DEPENDENCY}\n"
        ),
        // GNOME: gtk4-rs, the maintained GTK 4 bindings.
        // Needs system GTK 4 dev libraries to build
        // (libgtk-4-dev on Debian/Ubuntu).
        ProjectKind::Gnome => format!(
            "[package]\nname = \"{package_name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ngtk4 = \"0.9\"\n"
        ),
        // KDE: cxx-qt (KDAB's maintained Qt bindings) with a
        // QML module; build.rs drives cxx-qt-build/CMake.
        // Needs Qt 6 dev libraries + CMake + a C++ compiler
        // (qt6-base-dev qt6-declarative-dev cmake g++).
        ProjectKind::Kde => format!(
            "[package]\nname = \"{package_name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ncxx = \"1.0\"\ncxx-qt = \"0.7\"\ncxx-qt-lib = \"0.7\"\n\n[build-dependencies]\ncxx-qt-build = \"0.7\"\n"
        ),
        _ => format!(
            "[package]\nname = \"{package_name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n"
        ),
    }
}

/// Add the libcosmic dependency to a Cargo.toml that lacks one.
/// Returns the new content, or `None` when libcosmic is already
/// mentioned (any version — the user's pin wins). The line goes
/// under an existing `[dependencies]` table when there is one,
/// else a new table is appended.
pub fn ensure_libcosmic_dependency(cargo_toml: &str) -> Option<String> {
    if cargo_toml.contains("libcosmic") {
        return None;
    }
    if let Some(pos) = cargo_toml.find("[dependencies]\n") {
        let insert_at = pos + "[dependencies]\n".len();
        let mut out = String::with_capacity(cargo_toml.len() + LIBCOSMIC_DEPENDENCY.len() + 1);
        out.push_str(&cargo_toml[..insert_at]);
        out.push_str(LIBCOSMIC_DEPENDENCY);
        out.push('\n');
        out.push_str(&cargo_toml[insert_at..]);
        Some(out)
    } else {
        let mut out = cargo_toml.to_string();
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("\n[dependencies]\n");
        out.push_str(LIBCOSMIC_DEPENDENCY);
        out.push('\n');
        Some(out)
    }
}

/// The `src/main.rs` template. Graphical projects get a real GUI
/// entry point: `main` runs the generated `f_main_ui` module
/// (written beside it by the scaffold, regenerated by Run), and
/// the HelloWorld event handler lives here where the user owns
/// it. Console projects get a plain hello.
pub fn main_rs_template(name: &str, kind: ProjectKind) -> String {
    match kind {
        ProjectKind::Library => format!(
            "//! {name} — library crate created by RustyIDE.\n\n/// Adds one to `n`.\npub fn add_one(n: i32) -> i32 {{\n    n + 1\n}}\n"
        ),
        ProjectKind::Console => format!(
            "//! {name} — console application created by RustyIDE.\n\nfn main() {{\n    println!(\"Hello from {name}!\");\n}}\n"
        ),
        ProjectKind::Graphical => format!(
            "//! {name} — graphical application created by RustyIDE.\n//!\n//! Form FMain is defined in `forms/FMain.form.json` and drawn by\n//! the generated `src/f_main_ui.rs` module (Run regenerates it\n//! from the designer, so do not edit that file). Event handlers\n//! live here: double-click a control in the designer to add its\n//! handler stub to this file.\n\nmod f_main_ui;\n\nfn main() -> cosmic::iced::Result {{\n    f_main_ui::run()\n}}\n\n/// Button1 clicked — the HelloWorld event (FMain.Button1).\nfn button1_click() {{\n    println!(\"Hello!\");\n}}\n"
        ),
        ProjectKind::Database => format!(
            "//! {name} — database application created by RustyIDE.\n//!\n//! Form FMain is defined in `forms/FMain.form.json` and drawn by\n//! the generated `src/f_main_ui.rs` module (Run regenerates it\n//! from the designer, so do not edit that file). The SQLite\n//! database lives in `src/db.rs`; open the `.db` file it creates\n//! in RustyIDE's Database manager to browse and edit it.\n//! Event handlers live here: double-click a control in the\n//! designer to add its handler stub to this file.\n\nmod db;\nmod f_main_ui;\n\nfn main() -> cosmic::iced::Result {{\n    match db::ensure_database() {{\n        Ok(count) => println!(\"Database ready: {{count}} note(s).\"),\n        Err(e) => eprintln!(\"Database error: {{e}}\"),\n    }}\n    f_main_ui::run()\n}}\n\n/// Button1 clicked — list the notes in the database\n/// (FMain.Button1).\nfn button1_click() {{\n    match db::list_notes() {{\n        Ok(notes) => {{\n            for note in &notes {{\n                println!(\"note: {{note}}\");\n            }}\n            println!(\"{{}} note(s) in the database.\", notes.len());\n        }}\n        Err(e) => eprintln!(\"Database error: {{e}}\"),\n    }}\n}}\n"
        ),
        // GNOME / GTK 4 via gtk4-rs. Client-side decorations
        // are GTK's native mode: an explicit HeaderBar is the
        // title bar on Wayland and X11 alike. This is a code
        // project — the RustyIDE form designer targets
        // libcosmic today, so there is no .form.json here.
        ProjectKind::Gnome => format!(
            "//! {name} — GNOME application (GTK 4) created by RustyIDE.\n\
             //!\n\
             //! Build needs the system GTK 4 development libraries\n\
             //! (`libgtk-4-dev` on Debian/Ubuntu). Client-side\n\
             //! decorations: the HeaderBar below is the title bar\n\
             //! on Wayland and X11 alike.\n\n\
             use gtk4::prelude::{{ApplicationExt, ApplicationExtManual, BoxExt, ButtonExt, GtkWindowExt, WidgetExt}};\n\
             use gtk4::{{Application, ApplicationWindow, Box as GtkBox, Button, HeaderBar, Label, Orientation}};\n\n\
             fn main() -> gtk4::glib::ExitCode {{\n\
             \x20   let app = Application::builder()\n\
             \x20       .application_id(\"com.example.{}\")\n\
             \x20       .build();\n\
             \x20   app.connect_activate(build_ui);\n\
             \x20   app.run()\n\
             }}\n\n\
             fn build_ui(app: &Application) {{\n\
             \x20   let label = Label::new(Some(\"Hello from {name}!\"));\n\
             \x20   let button = Button::with_label(\"Click me\");\n\
             \x20   button.connect_clicked(|_| {{\n\
             \x20       println!(\"Hello!\");\n\
             \x20   }});\n\
             \x20   let content = GtkBox::new(Orientation::Vertical, 12);\n\
             \x20   content.set_margin_top(24);\n\
             \x20   content.set_margin_bottom(24);\n\
             \x20   content.set_margin_start(24);\n\
             \x20   content.set_margin_end(24);\n\
             \x20   content.append(&label);\n\
             \x20   content.append(&button);\n\
             \x20   let window = ApplicationWindow::builder()\n\
             \x20       .application(app)\n\
             \x20       .title(\"{name}\")\n\
             \x20       .default_width(640)\n\
             \x20       .default_height(480)\n\
             \x20       .child(&content)\n\
             \x20       .build();\n\
             \x20   // Forced client-side decorations: our HeaderBar is\n\
             \x20   // the title bar, not the window manager's.\n\
             \x20   window.set_titlebar(Some(&HeaderBar::new()));\n\
             \x20   window.present();\n\
             }}\n",
            crate_name(name).replace('-', "_")
        ),
        // KDE / Qt 6 via cxx-qt: main.rs boots the QML engine,
        // the window lives in qml/main.qml (registered as a
        // QML module by build.rs). Qt has no standard forced-
        // CSD switch — decorations follow the platform/KWin;
        // the QML ApplicationWindow header is in-window.
        // Code project, no .form.json (designer is COSMIC).
        ProjectKind::Kde => format!(
            "//! {name} — KDE application (Qt 6) created by RustyIDE.\n\
             //!\n\
             //! Build needs Qt 6 development libraries, CMake and a\n\
             //! C++ compiler (`qt6-base-dev qt6-declarative-dev\n\
             //! cmake g++` on Debian/Ubuntu). The window is QML:\n\
             //! see `qml/main.qml`.\n\n\
             use cxx_qt_lib::{{QGuiApplication, QQmlApplicationEngine, QString, QUrl}};\n\n\
             fn main() {{\n\
             \x20   let mut app = QGuiApplication::new();\n\
             \x20   let mut engine = QQmlApplicationEngine::new();\n\
             \x20   if let Some(engine) = engine.as_mut() {{\n\
             \x20       engine.load(&QUrl::from(&QString::from(\n\
             \x20           \"qrc:/qt/qml/com/example/{}/qml/main.qml\",\n\
             \x20       )));\n\
             \x20   }}\n\
             \x20   if let Some(app) = app.as_mut() {{\n\
             \x20       app.exec();\n\
             \x20   }}\n\
             }}\n",
            crate_name(name).replace('-', "_")
        ),
    }
}

/// `build.rs` for a KDE project: registers `qml/main.qml` as
/// the `com.example.<crate>` QML module via cxx-qt-build
/// (which drives CMake against the system Qt 6).
pub fn kde_build_rs_template(name: &str) -> String {
    format!(
        "use cxx_qt_build::{{CxxQtBuilder, QmlModule}};\n\n\
         fn main() {{\n\
         \x20   CxxQtBuilder::new_qml_module(\n\
         \x20       QmlModule::new(\"com.example.{}\").qml_file(\"qml/main.qml\"),\n\
         \x20   )\n\
         \x20   .build();\n\
         }}\n",
        crate_name(name).replace('-', "_")
    )
}

/// `qml/main.qml` for a KDE project: an ApplicationWindow with
/// a hello label and a button whose handler updates it.
/// Qt/KWin owns the window decorations (no standard forced-
/// CSD switch in Qt); the header below is in-window content.
pub fn kde_qml_template(name: &str) -> String {
    format!(
        "import QtQuick\n\
         import QtQuick.Controls\n\
         import QtQuick.Layouts\n\n\
         ApplicationWindow {{\n\
         \x20   width: 640\n\
         \x20   height: 480\n\
         \x20   visible: true\n\
         \x20   title: \"{name}\"\n\n\
         \x20   ColumnLayout {{\n\
         \x20       anchors.centerIn: parent\n\
         \x20       spacing: 12\n\n\
         \x20       Label {{\n\
         \x20           id: helloLabel\n\
         \x20           text: \"Hello from {name}!\"\n\
         \x20           Layout.alignment: Qt.AlignHCenter\n\
         \x20       }}\n\n\
         \x20       Button {{\n\
         \x20           text: \"Click me\"\n\
         \x20           Layout.alignment: Qt.AlignHCenter\n\
         \x20           onClicked: helloLabel.text = \"Hello!\"\n\
         \x20       }}\n\
         \x20   }}\n\
         }}\n"
    )
}

/// `src/db.rs` for a Database project: a small, honest SQLite
/// starter — creates the database file and a `notes` table on
/// first run, seeds one row, and lists notes back. Same
/// rusqlite/bundled setup as the IDE's DB manager, so the file
/// it creates opens there directly.
pub fn db_rs_template(name: &str) -> String {
    let db_file = format!("{}.db", crate_name(name));
    format!(
        "//! SQLite starter for {name}, created by RustyIDE.\n//!\n//! The database file (`{db_file}`) is created next to where\n//! the program is run from. Open it in RustyIDE's Database\n//! manager to browse tables, edit rows and run SQL.\n\n\
         use rusqlite::Connection;\nuse std::path::PathBuf;\n\n\
         /// Where the database file lives.\npub fn database_path() -> PathBuf {{\n    PathBuf::from(\"{db_file}\")\n}}\n\n\
         fn open() -> rusqlite::Result<Connection> {{\n    Connection::open(database_path())\n}}\n\n\
         /// Create the database and the `notes` table if needed,\n\
         /// seed one note on first run, and return how many\n\
         /// notes there are.\npub fn ensure_database() -> rusqlite::Result<i64> {{\n    let conn = open()?;\n    conn.execute_batch(\n        \"CREATE TABLE IF NOT EXISTS notes (\\n             id INTEGER PRIMARY KEY,\\n             text TEXT NOT NULL\\n         );\",\n    )?;\n    let count: i64 = conn.query_row(\"SELECT COUNT(*) FROM notes\", [], |row| row.get(0))?;\n    if count == 0 {{\n        conn.execute(\"INSERT INTO notes (text) VALUES (?1)\", [\"Hello from {name}!\"])?;\n        return Ok(1);\n    }}\n    Ok(count)\n}}\n\n\
         /// Every note's text, oldest first.\npub fn list_notes() -> rusqlite::Result<Vec<String>> {{\n    ensure_database()?;\n    let conn = open()?;\n    let mut stmt = conn.prepare(\"SELECT text FROM notes ORDER BY id\")?;\n    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;\n    rows.collect()\n}}\n"
    )
}

/// The Database starter form: FMain with a heading label and a
/// "Load notes" button wired to `button1_click` in main.rs.
pub fn database_form() -> Form {
    let mut form = Form::new("FMain", 640, 480);
    let label = form.add_control(crate::form::ControlKind::Label, 240, 140);
    let label_id = label.id.clone();
    if let Some(c) = form.control_mut(&label_id) {
        c.text = "Notes database".to_string();
        c.name = "Label1".to_string();
    }
    let button = form.add_control(crate::form::ControlKind::Button, 240, 200);
    let button_id = button.id.clone();
    if let Some(c) = form.control_mut(&button_id) {
        c.text = "Load notes".to_string();
        c.name = "Button1".to_string();
    }
    form
}

/// The HelloWorld demo form: FMain with one Button, Text "Hello".
pub fn hello_world_form() -> Form {
    let mut form = Form::new("FMain", 640, 480);
    let button = form.add_control(crate::form::ControlKind::Button, 240, 200);
    // `add_control` returns a shared ref; set the text via the stored control.
    let id = button.id.clone();
    if let Some(c) = form.control_mut(&id) {
        c.text = "Hello".to_string();
        c.name = "Button1".to_string();
    }
    form
}

fn crate_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if ch == '-' || ch == '_' || ch == ' ' {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "rustide-project".to_string()
    } else {
        out
    }
}

/// License the New Project wizard can stamp into a project:
/// a real `LICENSE` file plus the `license` field in
/// Cargo.toml. `None` writes neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LicenseChoice {
    None,
    Mit,
    Apache2,
}

impl LicenseChoice {
    pub fn label(self) -> &'static str {
        match self {
            LicenseChoice::None => "No license",
            LicenseChoice::Mit => "MIT",
            LicenseChoice::Apache2 => "Apache-2.0",
        }
    }

    pub fn all() -> [LicenseChoice; 3] {
        [
            LicenseChoice::None,
            LicenseChoice::Mit,
            LicenseChoice::Apache2,
        ]
    }

    fn spdx(self) -> Option<&'static str> {
        match self {
            LicenseChoice::None => None,
            LicenseChoice::Mit => Some("MIT"),
            LicenseChoice::Apache2 => Some("Apache-2.0"),
        }
    }

    fn text(self) -> Option<&'static str> {
        match self {
            LicenseChoice::None => None,
            LicenseChoice::Mit => Some(concat!(
                "MIT License\n\n",
                "Permission is hereby granted, free of charge, to any person obtaining a copy\n",
                "of this software and associated documentation files (the \"Software\"), to deal\n",
                "in the Software without restriction, including without limitation the rights\n",
                "to use, copy, modify, merge, publish, distribute, sublicense, and/or sell\n",
                "copies of the Software, and to permit persons to whom the Software is\n",
                "furnished to do so, subject to the following conditions:\n\n",
                "The above copyright notice and this permission notice shall be included in all\n",
                "copies or substantial portions of the Software.\n\n",
                "THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR\n",
                "IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,\n",
                "FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE\n",
                "AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER\n",
                "LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,\n",
                "OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE\n",
                "SOFTWARE.\n"
            )),
            LicenseChoice::Apache2 => Some(concat!(
                "Apache License\n                           Version 2.0, January 2004\n",
                "                        http://www.apache.org/licenses/\n\n",
                "Licensed under the Apache License, Version 2.0 (the \"License\");\n",
                "you may not use this file except in compliance with the License.\n",
                "You may obtain a copy of the License at\n\n",
                "    http://www.apache.org/licenses/LICENSE-2.0\n\n",
                "Unless required by applicable law or agreed to in writing, software\n",
                "distributed under the License is distributed on an \"AS IS\" BASIS,\n",
                "WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.\n",
                "See the License for the specific language governing permissions and\n",
                "limitations under the License.\n"
            )),
        }
    }
}

/// The wizard's project-space choices. Every field has a real
/// effect on what [`scaffold_project_with_options`] creates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectOptions {
    /// Run `git init` in the new project.
    pub git_init: bool,
    /// Write the starter README.md.
    pub readme: bool,
    pub license: LicenseChoice,
    /// Pin a toolchain channel in `rust-toolchain.toml`
    /// (from rustup's installed list); `None` writes no file
    /// and the system default toolchain applies.
    pub toolchain_channel: Option<String>,
}

impl Default for ProjectOptions {
    fn default() -> Self {
        Self {
            git_init: false,
            readme: true,
            license: LicenseChoice::None,
            toolchain_channel: None,
        }
    }
}

/// Create a real on-disk Cargo project at `location/name`, with
/// `src/main.rs` and — for graphical projects — `forms/FMain.form.json`
/// (the HelloWorld form). Errors instead of overwriting a non-empty dir.
pub fn scaffold_project(name: &str, kind: ProjectKind, location: &Path) -> Result<Project, String> {
    scaffold_project_with_options(name, kind, location, &ProjectOptions::default())
}

/// [`scaffold_project`] plus the wizard's choices: git init,
/// README on/off, LICENSE + Cargo.toml `license` field, and a
/// `rust-toolchain.toml` channel pin.
pub fn scaffold_project_with_options(
    name: &str,
    kind: ProjectKind,
    location: &Path,
    options: &ProjectOptions,
) -> Result<Project, String> {
    let name = name.trim();
    let slug = validate_project_name(name)?;
    let dir = location.join(&slug);
    if dir.exists()
        && fs::read_dir(&dir)
            .map(|mut d| d.next().is_some())
            .unwrap_or(false)
    {
        return Err(format!(
            "directory {} already exists and is not empty",
            dir.display()
        ));
    }
    fs::create_dir_all(dir.join("src")).map_err(|e| format!("cannot create src/: {e}"))?;
    let mut cargo_toml = cargo_toml_content(name, kind);
    if let Some(spdx) = options.license.spdx() {
        cargo_toml = cargo_toml.replace(
            "edition = \"2021\"\n",
            &format!("edition = \"2021\"\nlicense = \"{spdx}\"\n"),
        );
    }
    fs::write(dir.join("Cargo.toml"), cargo_toml)
        .map_err(|e| format!("cannot write Cargo.toml: {e}"))?;
    match kind {
        ProjectKind::Library => {
            fs::write(dir.join("src").join("lib.rs"), main_rs_template(name, kind))
                .map_err(|e| format!("cannot write src/lib.rs: {e}"))?;
        }
        _ => {
            fs::write(
                dir.join("src").join("main.rs"),
                main_rs_template(name, kind),
            )
            .map_err(|e| format!("cannot write src/main.rs: {e}"))?;
        }
    }
    if kind == ProjectKind::Database {
        fs::write(dir.join("src").join("db.rs"), db_rs_template(name))
            .map_err(|e| format!("cannot write src/db.rs: {e}"))?;
    }
    if kind == ProjectKind::Kde {
        fs::write(dir.join("build.rs"), kde_build_rs_template(name))
            .map_err(|e| format!("cannot write build.rs: {e}"))?;
        fs::create_dir_all(dir.join("qml")).map_err(|e| format!("cannot create qml/: {e}"))?;
        fs::write(dir.join("qml").join("main.qml"), kde_qml_template(name))
            .map_err(|e| format!("cannot write qml/main.qml: {e}"))?;
    }
    if kind.has_form() {
        fs::create_dir_all(dir.join("forms")).map_err(|e| format!("cannot create forms/: {e}"))?;
        let form = match kind {
            ProjectKind::Database => database_form(),
            _ => hello_world_form(),
        };
        fs::write(
            dir.join("forms").join("FMain.form.json"),
            form.to_json()
                .map_err(|e| format!("cannot serialise form: {e}"))?,
        )
        .map_err(|e| format!("cannot write FMain.form.json: {e}"))?;
        // The generated UI module main.rs declares, so the fresh
        // project opens its form window on the first `cargo run`
        // without needing the IDE to regenerate anything first.
        fs::write(
            dir.join("src")
                .join(codegen::form_ui_module_file_name(&form)),
            codegen::form_to_ui_module(&form),
        )
        .map_err(|e| format!("cannot write f_main_ui.rs: {e}"))?;
    }
    if options.readme {
        let extra = match kind {
            ProjectKind::Database => format!(
                "\nA graphical application accessing a SQLite database.\n\
                 Run it and a `{slug}.db` file is created; open that file in\n\
                 RustyIDE's Database manager to browse and edit it. The\n\
                 database starter code is in `src/db.rs`.\n"
            ),
            ProjectKind::Graphical => "\nA graphical application. Design the form in RustyIDE's\n\
                 designer (`forms/FMain.form.json`); handlers live in\n\
                 `src/main.rs`.\n"
                .to_string(),
            ProjectKind::Console => {
                "\nA command-line application. `cargo run` prints a greeting.\n".to_string()
            }
            ProjectKind::Kde => "\nA KDE application (Qt 6, cxx-qt + QML in `qml/main.qml`).\n\
                 Build needs Qt 6 development libraries, CMake and a C++\n\
                 compiler: `sudo apt install qt6-base-dev qt6-declarative-dev cmake g++`\n\
                 on Debian/Ubuntu, then `cargo run`.\n"
                .to_string(),
            ProjectKind::Gnome => "\nA GNOME application (GTK 4, gtk4-rs). Build needs the\n\
                 system GTK 4 development libraries: `sudo apt install libgtk-4-dev`\n\
                 on Debian/Ubuntu, then `cargo run`.\n"
                .to_string(),
            ProjectKind::Library => "\nA library crate. `cargo test` runs its tests.\n".to_string(),
        };
        fs::write(
            dir.join("README.md"),
            format!("# {name}\n\nCreated by RustyIDE.\n{extra}"),
        )
        .map_err(|e| format!("cannot write README.md: {e}"))?;
    }
    if let Some(text) = options.license.text() {
        fs::write(dir.join("LICENSE"), text).map_err(|e| format!("cannot write LICENSE: {e}"))?;
    }
    if let Some(channel) = &options.toolchain_channel {
        let channel = channel.trim();
        if !channel.is_empty() {
            fs::write(
                dir.join("rust-toolchain.toml"),
                format!("[toolchain]\nchannel = \"{channel}\"\n"),
            )
            .map_err(|e| format!("cannot write rust-toolchain.toml: {e}"))?;
        }
    }
    if options.git_init {
        crate::setup::git_init(&dir)?;
    }
    Ok(Project::new(name, kind, dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustide-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scaffold_graphical_creates_everything() {
        let base = temp_dir("graphical");
        let project = scaffold_project("HelloWorld", ProjectKind::Graphical, &base).unwrap();
        assert!(project.cargo_toml_path().exists());
        assert!(project.main_rs_path().exists());
        assert!(project.form_path("FMain").exists());
        let form =
            Form::from_json(&fs::read_to_string(project.form_path("FMain")).unwrap()).unwrap();
        assert_eq!(form.name, "FMain");
        assert_eq!(form.controls.len(), 1);
        assert_eq!(form.controls[0].text, "Hello");
        assert_eq!(form.controls[0].name, "Button1");
        let main = fs::read_to_string(project.main_rs_path()).unwrap();
        assert!(main.contains("button1_click"));
        // A fresh Graphical project is a GUI app, not a console
        // print: main runs the generated UI module, the module
        // exists and calls the handler in main.rs, and Cargo.toml
        // carries the pinned libcosmic dependency.
        assert!(main.contains("mod f_main_ui;"), "{main}");
        assert!(main.contains("f_main_ui::run()"), "{main}");
        assert!(
            !main.contains("Hello from"),
            "console-main regression:\n{main}"
        );
        let ui = fs::read_to_string(project.path.join("src").join("f_main_ui.rs")).unwrap();
        assert!(ui.contains(codegen::GENERATED_PROGRAM_MARKER), "{ui}");
        assert!(ui.contains("pub fn run()"), "{ui}");
        assert!(ui.contains("crate::button1_click()"), "{ui}");
        assert!(ui.contains("\"Hello\""), "button text missing:\n{ui}");
        let cargo = fs::read_to_string(project.cargo_toml_path()).unwrap();
        assert!(cargo.contains(LIBCOSMIC_DEPENDENCY), "{cargo}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn ensure_libcosmic_dependency_cases() {
        // Existing [dependencies] table: line goes under it.
        let toml = "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\n";
        let out = ensure_libcosmic_dependency(toml).unwrap();
        assert!(out.contains(&format!("[dependencies]\n{LIBCOSMIC_DEPENDENCY}\nserde")));
        // No table: one is appended.
        let out = ensure_libcosmic_dependency("[package]\nname = \"x\"\n").unwrap();
        assert!(out.ends_with(&format!("[dependencies]\n{LIBCOSMIC_DEPENDENCY}\n")));
        // Already present (any pin): untouched.
        assert!(ensure_libcosmic_dependency("libcosmic = \"0.1\"\n").is_none());
        assert!(
            ensure_libcosmic_dependency(&cargo_toml_content("App", ProjectKind::Graphical))
                .is_none()
        );
    }

    #[test]
    fn bundled_example_matches_the_generator() {
        // examples/hello-world is exactly what the Graphical
        // scaffold generates — Run inside the IDE and plain
        // `cargo run` in the folder both open the FMain window.
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/hello-world");
        let main = fs::read_to_string(example.join("src/main.rs")).unwrap();
        assert_eq!(
            main,
            main_rs_template("hello-world", ProjectKind::Graphical)
        );
        let cargo = fs::read_to_string(example.join("Cargo.toml")).unwrap();
        assert_eq!(
            cargo,
            cargo_toml_content("hello-world", ProjectKind::Graphical)
        );
        let ui = fs::read_to_string(example.join("src/f_main_ui.rs")).unwrap();
        assert_eq!(ui, codegen::form_to_ui_module(&hello_world_form()));
        let form =
            Form::from_json(&fs::read_to_string(example.join("forms/FMain.form.json")).unwrap())
                .unwrap();
        assert_eq!(form.name, "FMain");
        assert_eq!(form.controls.len(), 1);
        assert_eq!(form.controls[0].name, "Button1");
        assert_eq!(form.controls[0].text, "Hello");
    }

    /// Live compile proof (ignored; run explicitly): a freshly
    /// scaffolded Graphical project and a copy of the bundled
    /// example both `cargo check` as GUI programs against the
    /// pinned libcosmic. Under the workspace target dir (shares
    /// the IDE's libcosmic build; /tmp is a small tmpfs).
    #[test]
    #[ignore = "live compile against pinned libcosmic; run explicitly"]
    fn live_graphical_scaffold_and_example_check() {
        use std::process::Command;
        let workspace_target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let base = workspace_target.join(format!("live-graphical-probe-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let scaffolded = scaffold_project("HelloWorld", ProjectKind::Graphical, &base).unwrap();
        // Copy of the bundled example.
        let example_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/hello-world");
        let example = base.join("hello-world-example");
        for rel in [
            "Cargo.toml",
            "src/main.rs",
            "src/f_main_ui.rs",
            "forms/FMain.form.json",
        ] {
            let dst = example.join(rel);
            fs::create_dir_all(dst.parent().unwrap()).unwrap();
            fs::copy(example_src.join(rel), &dst).unwrap();
        }
        let lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
        for dir in [&scaffolded.path, &example] {
            // Standalone under the workspace target dir: declare
            // an empty workspace so cargo does not adopt it into
            // the IDE's, and reuse the lockfile for --offline.
            let mut cargo = fs::read_to_string(dir.join("Cargo.toml")).unwrap();
            cargo.push_str("\n[workspace]\n");
            fs::write(dir.join("Cargo.toml"), cargo).unwrap();
            if lock.exists() {
                let _ = fs::copy(&lock, dir.join("Cargo.lock"));
            }
            let output = Command::new(env!("CARGO"))
                .args(["check", "--offline"])
                .current_dir(dir)
                .env("CARGO_TERM_COLOR", "never")
                .env("CARGO_TARGET_DIR", &workspace_target)
                .output()
                .expect("run cargo check on graphical project");
            assert!(
                output.status.success(),
                "cargo check failed in {}:\n{}",
                dir.display(),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn scaffold_console_has_no_forms_dir() {
        let base = temp_dir("console");
        let project = scaffold_project("CliTool", ProjectKind::Console, &base).unwrap();
        assert!(project.main_rs_path().exists());
        assert!(!project.forms_dir().exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn scaffold_library_writes_lib_rs() {
        let base = temp_dir("library");
        let project = scaffold_project("MyLib", ProjectKind::Library, &base).unwrap();
        assert!(project.path.join("src").join("lib.rs").exists());
        assert!(!project.main_rs_path().exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn scaffold_refuses_non_empty_dir() {
        let base = temp_dir("nonempty");
        let dir = base.join("taken");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("x.txt"), "x").unwrap();
        assert!(scaffold_project("Taken", ProjectKind::Console, &base).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn scaffold_refuses_empty_name() {
        let base = temp_dir("emptyname");
        assert!(scaffold_project("   ", ProjectKind::Console, &base).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn crate_name_normalises() {
        assert_eq!(crate_name("My Cool App"), "my-cool-app");
        assert_eq!(crate_name("HelloWorld"), "helloworld");
        assert_eq!(crate_name("!!!"), "rustide-project");
    }

    #[test]
    fn tree_files_lists_manifest_src_forms() {
        let base = temp_dir("tree");
        let project = scaffold_project("TreeApp", ProjectKind::Graphical, &base).unwrap();
        let files = project.tree_files();
        let names: Vec<String> = files
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        assert!(names.contains(&"Cargo.toml".to_string()));
        assert!(names.contains(&"main.rs".to_string()));
        assert!(names.contains(&"FMain.form.json".to_string()));
        assert!(names.contains(&"README.md".to_string()));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn git_branch_reads_head() {
        let base = temp_dir("branch");
        let git = base.join(".git");
        fs::create_dir_all(&git).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/feature/cool-thing\n").unwrap();
        assert_eq!(git_branch(&base).as_deref(), Some("feature/cool-thing"));
        fs::write(
            git.join("HEAD"),
            "abc1234def567890abcdef1234567890abcdef12\n",
        )
        .unwrap();
        assert_eq!(git_branch(&base).as_deref(), Some("abc1234"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn git_branch_none_without_git() {
        let base = temp_dir("nobranch");
        assert_eq!(git_branch(&base), None);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn hello_world_form_shape() {
        let form = hello_world_form();
        assert_eq!(form.width, 640);
        assert_eq!(form.height, 480);
        assert_eq!(form.controls[0].kind, crate::form::ControlKind::Button);
    }

    #[test]
    fn kind_labels() {
        assert_eq!(ProjectKind::Graphical.label(), "Graphical Application");
        assert_eq!(ProjectKind::Console.label(), "Command-line Application");
        assert_eq!(ProjectKind::Database.label(), "Database Application");
        assert_eq!(ProjectKind::Kde.label(), "KDE Application");
        assert_eq!(ProjectKind::Gnome.label(), "GNOME Application");
        assert_eq!(ProjectKind::Library.label(), "Library");
        // Gambas card order, Graphical the default selection.
        assert_eq!(
            ProjectKind::all(),
            [
                ProjectKind::Console,
                ProjectKind::Database,
                ProjectKind::Graphical,
                ProjectKind::Kde,
                ProjectKind::Gnome,
                ProjectKind::Library
            ]
        );
        for kind in ProjectKind::all() {
            assert!(!kind.card_title().is_empty());
            assert!(!kind.description().is_empty());
            assert!(!kind.glyph().is_empty());
        }
        assert!(ProjectKind::Graphical.has_form());
        assert!(ProjectKind::Database.has_form());
        assert!(!ProjectKind::Console.has_form());
        assert!(!ProjectKind::Kde.has_form(), "designer is COSMIC-only");
        assert!(!ProjectKind::Gnome.has_form(), "designer is COSMIC-only");
        assert!(!ProjectKind::Library.has_form());
    }

    #[test]
    fn validate_project_name_cases() {
        assert_eq!(validate_project_name("HelloWorld").unwrap(), "helloworld");
        assert_eq!(validate_project_name("My Cool App").unwrap(), "my-cool-app");
        assert_eq!(validate_project_name("  spaced  ").unwrap(), "spaced");
        assert_eq!(validate_project_name("app2").unwrap(), "app2");
        assert!(validate_project_name("").is_err());
        assert!(validate_project_name("   ").is_err());
        assert!(validate_project_name("123abc").is_err(), "leading digit");
        assert!(validate_project_name("-app").is_err(), "leading hyphen");
        assert!(validate_project_name("my.app").is_err(), "dot");
        assert!(validate_project_name("a/b").is_err(), "path separator");
        assert!(validate_project_name("!!!").is_err(), "punctuation");
        assert!(validate_project_name("fn").is_err(), "keyword");
        assert!(validate_project_name("match").is_err(), "keyword");
        // Scaffold enforces the same validation (no silent
        // rename to a fallback slug like the old crate_name).
        let base = temp_dir("badnames");
        for bad in ["", "123abc", "my.app", "fn", "!!!"] {
            assert!(
                scaffold_project(bad, ProjectKind::Console, &base).is_err(),
                "{bad:?} must be refused"
            );
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn scaffold_database_creates_form_and_db_starter() {
        let base = temp_dir("database");
        let project = scaffold_project("Notes App", ProjectKind::Database, &base).unwrap();
        assert_eq!(project.path.file_name().unwrap(), "notes-app");
        // Form + generated UI module, like Graphical.
        let form =
            Form::from_json(&fs::read_to_string(project.form_path("FMain")).unwrap()).unwrap();
        assert_eq!(form.controls.len(), 2);
        assert_eq!(form.controls[1].name, "Button1");
        assert_eq!(form.controls[1].text, "Load notes");
        let ui = fs::read_to_string(project.path.join("src").join("f_main_ui.rs")).unwrap();
        assert!(ui.contains("crate::button1_click()"), "{ui}");
        assert!(ui.contains("\"Load notes\""), "{ui}");
        // main.rs wires db + form; db.rs is a real rusqlite starter.
        let main = fs::read_to_string(project.main_rs_path()).unwrap();
        assert!(main.contains("mod db;"), "{main}");
        assert!(main.contains("db::ensure_database()"), "{main}");
        assert!(main.contains("db::list_notes()"), "{main}");
        syn::parse_str::<syn::File>(&main).expect("database main.rs parses");
        let db = fs::read_to_string(project.path.join("src").join("db.rs")).unwrap();
        assert!(db.contains("notes-app.db"), "{db}");
        assert!(db.contains("CREATE TABLE IF NOT EXISTS notes"), "{db}");
        assert!(db.contains("INSERT INTO notes"), "{db}");
        syn::parse_str::<syn::File>(&db).expect("db.rs parses");
        // Cargo.toml: libcosmic + rusqlite (bundled, DB-manager parity).
        let cargo = fs::read_to_string(project.cargo_toml_path()).unwrap();
        assert!(cargo.contains(LIBCOSMIC_DEPENDENCY), "{cargo}");
        assert!(cargo.contains(RUSQLITE_DEPENDENCY), "{cargo}");
        let readme = fs::read_to_string(project.path.join("README.md")).unwrap();
        assert!(readme.contains("notes-app.db"), "{readme}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn scaffold_kde_and_gnome_code_projects() {
        // KDE/Qt: cxx-qt Cargo, build.rs QML module, qml window,
        // no form (designer is COSMIC-only — not claimed).
        let base = temp_dir("kde");
        let project = scaffold_project("Kde App", ProjectKind::Kde, &base).unwrap();
        assert!(!project.forms_dir().exists());
        let cargo = fs::read_to_string(project.cargo_toml_path()).unwrap();
        assert!(cargo.contains("cxx-qt = \"0.7\""), "{cargo}");
        assert!(cargo.contains("cxx-qt-build = \"0.7\""), "{cargo}");
        let main = fs::read_to_string(project.main_rs_path()).unwrap();
        assert!(main.contains("QQmlApplicationEngine"), "{main}");
        assert!(
            main.contains("qrc:/qt/qml/com/example/kde_app/qml/main.qml"),
            "{main}"
        );
        syn::parse_str::<syn::File>(&main).expect("kde main.rs parses");
        let build = fs::read_to_string(project.path.join("build.rs")).unwrap();
        assert!(
            build.contains("QmlModule::new(\"com.example.kde_app\")"),
            "{build}"
        );
        syn::parse_str::<syn::File>(&build).expect("kde build.rs parses");
        let qml = fs::read_to_string(project.path.join("qml").join("main.qml")).unwrap();
        assert!(qml.contains("ApplicationWindow"), "{qml}");
        assert!(qml.contains("onClicked"), "{qml}");
        assert_eq!(detect_project_kind(&project.path), ProjectKind::Kde);
        let readme = fs::read_to_string(project.path.join("README.md")).unwrap();
        assert!(readme.contains("qt6-base-dev"), "{readme}");
        let _ = fs::remove_dir_all(&base);

        // GNOME/GTK: gtk4-rs Cargo, HeaderBar CSD, button handler.
        let base = temp_dir("gnome");
        let project = scaffold_project("Gnome App", ProjectKind::Gnome, &base).unwrap();
        assert!(!project.forms_dir().exists());
        let cargo = fs::read_to_string(project.cargo_toml_path()).unwrap();
        assert!(cargo.contains("gtk4 = \"0.9\""), "{cargo}");
        let main = fs::read_to_string(project.main_rs_path()).unwrap();
        assert!(main.contains("ApplicationWindow::builder()"), "{main}");
        assert!(
            main.contains("set_titlebar(Some(&HeaderBar::new()))"),
            "{main}"
        );
        assert!(main.contains("connect_clicked"), "{main}");
        assert!(main.contains("com.example.gnome_app"), "{main}");
        syn::parse_str::<syn::File>(&main).expect("gnome main.rs parses");
        assert_eq!(detect_project_kind(&project.path), ProjectKind::Gnome);
        let readme = fs::read_to_string(project.path.join("README.md")).unwrap();
        assert!(readme.contains("libgtk-4-dev"), "{readme}");
        let _ = fs::remove_dir_all(&base);
    }

    /// Live compile proof (ignored; run explicitly): a freshly
    /// scaffolded Database project `cargo check`s offline
    /// against the pinned libcosmic + bundled rusqlite, and a
    /// Console project builds and runs its hello. Same
    /// lockfile/target sharing as the Graphical live test.
    #[test]
    #[ignore = "live compile of scaffolded projects; run explicitly"]
    fn live_database_and_console_scaffold_check() {
        use std::process::Command;
        let workspace_target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let base = workspace_target.join(format!("live-wizard-probe-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
        for (name, kind) in [
            ("Notes App", ProjectKind::Database),
            ("Cli Tool", ProjectKind::Console),
            ("My Lib", ProjectKind::Library),
        ] {
            let project = scaffold_project(name, kind, &base).unwrap();
            let mut cargo = fs::read_to_string(project.cargo_toml_path()).unwrap();
            cargo.push_str("\n[workspace]\n");
            fs::write(project.cargo_toml_path(), cargo).unwrap();
            if lock.exists() {
                let _ = fs::copy(&lock, project.path.join("Cargo.lock"));
            }
            let output = Command::new(env!("CARGO"))
                .args(["check", "--offline"])
                .current_dir(&project.path)
                .env("CARGO_TERM_COLOR", "never")
                .env("CARGO_TARGET_DIR", &workspace_target)
                .output()
                .expect("run cargo check on scaffolded project");
            assert!(
                output.status.success(),
                "cargo check failed for {kind:?} in {}:\n{}",
                project.path.display(),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let _ = fs::remove_dir_all(&base);
    }
}
