//! Project model: a RustyIDE project is a real Cargo project on disk
//! with an extra `forms/` directory holding `.form.json` files.

use std::fs;
use std::path::{Path, PathBuf};

use crate::codegen;
use crate::form::Form;

/// What kind of project the New Project dialog can create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectKind {
    Graphical,
    Console,
    Library,
}

impl ProjectKind {
    pub fn label(self) -> &'static str {
        match self {
            ProjectKind::Graphical => "Graphical Application",
            ProjectKind::Console => "Console Application",
            ProjectKind::Library => "Library",
        }
    }

    pub fn all() -> [ProjectKind; 3] {
        [
            ProjectKind::Graphical,
            ProjectKind::Console,
            ProjectKind::Library,
        ]
    }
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
pub const LIBCOSMIC_DEPENDENCY: &str = "libcosmic = { git = \"https://github.com/pop-os/libcosmic\", rev = \"ecc5fe4164e1c9024b932382d24ea41f24147e75\", default-features = false, features = [\"wgpu\", \"tokio\", \"wayland\", \"xdg-portal\", \"multi-window\"] }";

/// Cargo.toml content for a new project. Graphical projects get
/// the libcosmic dependency their generated UI module needs, so
/// plain `cargo run` opens the form window.
pub fn cargo_toml_content(name: &str, kind: ProjectKind) -> String {
    let package_name = crate_name(name);
    match kind {
        ProjectKind::Graphical => format!(
            "[package]\nname = \"{package_name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n{LIBCOSMIC_DEPENDENCY}\n"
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
    }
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
    if name.is_empty() {
        return Err("project name must not be empty".to_string());
    }
    let dir = location.join(crate_name(name));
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
    if kind == ProjectKind::Graphical {
        fs::create_dir_all(dir.join("forms")).map_err(|e| format!("cannot create forms/: {e}"))?;
        let form = hello_world_form();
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
        fs::write(
            dir.join("README.md"),
            format!("# {name}\n\nCreated by RustyIDE.\n"),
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
        assert_eq!(ProjectKind::Console.label(), "Console Application");
        assert_eq!(ProjectKind::Library.label(), "Library");
        assert_eq!(ProjectKind::all().len(), 3);
    }
}
