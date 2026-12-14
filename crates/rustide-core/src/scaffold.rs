//! New Project scaffolding for v5 tree-schema projects
//! (`scaffold.rs`, spec sections 10 and 11).
//!
//! A v5 project is a real Cargo project whose form source of truth
//! is `forms/main_form.form.ron`; `src/main_form.ui.rs` is generated
//! from it (via [`crate::codegen::generate_ui_file`]) at scaffold
//! time, before any rust-analyzer involvement, and `src/main_form.rs`
//! is the user-owned logic file the IDE only ever touches by AST
//! injection (Milestone 4).
//!
//! This is separate from the v1–v4 [`crate::project::scaffold_project`]
//! (flat `.form.json` HelloWorld projects), which is untouched.
//! The v5 crate name is `snake_case` (spec section 11); the v4 one
//! uses hyphens. The libcosmic features here are the spec template's
//! (`winit`/`tokio`/`wgpu`/`wayland`/`x11`/`dbus-config`) for
//! GENERATED projects only — RustyIDE's own `Cargo.toml` stays
//! Wayland-only.

use std::fs;
use std::path::{Path, PathBuf};

use crate::codegen::generate_ui_file;
use crate::ui_schema::FormSchema;

/// Paths of a scaffolded v5 project.
#[derive(Debug, Clone)]
pub struct V5ProjectPaths {
    pub project_dir: PathBuf,
    pub cargo_toml: PathBuf,
    pub config_toml: PathBuf,
    pub ron_path: PathBuf,
    pub ui_rs_path: PathBuf,
    pub main_rs: PathBuf,
    pub main_form_rs: PathBuf,
}

/// Rust keywords (strict + reserved) — a crate name may not be one.
/// `self`/`Self`/`super`/`crate` are included: they are keywords
/// even though a crate named `self` would be nonsense anyway.
const RUST_KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for",
    "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
    "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where",
    "while", "async", "await", "dyn", "abstract", "become", "box", "do", "final", "macro",
    "override", "priv", "typeof", "unsized", "virtual", "yield", "try", "gen",
];

/// Is `name` a Rust keyword (strict + reserved)? Shared with
/// the flat-form wizard's name validation in `project.rs`.
pub fn is_rust_keyword(name: &str) -> bool {
    RUST_KEYWORDS.contains(&name)
}

/// Sanitize a user-supplied project name into a valid `snake_case`
/// crate name: lowercase, spaces/hyphens/underscores become `_`
/// (runs collapse to one), everything else must be ASCII
/// alphanumeric. Rejects empty names, names starting with a digit,
/// and Rust keywords.
pub fn sanitize_crate_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("project name must not be empty".to_string());
    }
    let mut out = String::new();
    let mut last_was_sep = true; // trims leading separators, collapses runs
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_was_sep = false;
        } else if ch == ' ' || ch == '-' || ch == '_' {
            if !last_was_sep {
                out.push('_');
                last_was_sep = true;
            }
        } else {
            return Err(format!("invalid character {ch:?} in project name"));
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        return Err("project name must contain a letter or digit".to_string());
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return Err("crate name must not start with a digit".to_string());
    }
    if RUST_KEYWORDS.contains(&out.as_str()) {
        return Err(format!("{out:?} is a Rust keyword"));
    }
    Ok(out)
}

/// `Cargo.toml` content for a new v5 project (spec section 11
/// template, with the crate name substituted).
pub fn cargo_toml_content(crate_name: &str) -> String {
    format!(
        "[package]\nname = \"{crate_name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
         [dependencies]\ntokio = {{ version = \"1\", features = [\"rt-multi-thread\", \"macros\", \"sync\", \"time\"] }}\n\n\
         [dependencies.libcosmic]\ngit = \"https://github.com/pop-os/libcosmic.git\"\ndefault-features = false\nfeatures = [\n    \"winit\",\n    \"tokio\",\n    \"wgpu\",\n    \"wayland\",\n    \"x11\",\n    \"dbus-config\",\n]\n"
    )
}

/// `.cargo/config.toml`: fast-linker config, commented out
/// (disabled) — the user opts in by uncommenting once mold or lld
/// is installed (spec section 10: "optional", "not on by default").
pub fn cargo_config_content() -> String {
    "# Optional fast linker config for rapid iteration (RustyIDE v5).\n\
     # Uncomment the lines below if mold or lld is installed on this machine.\n\
     # [target.x86_64-unknown-linux-gnu]\n\
     # rustflags = [\"-C\", \"link-arg=-fuse-ld=mold\"]\n"
        .to_string()
}

/// `src/main.rs` for a new v5 project (spec section 11): boots
/// `cosmic::app::run` and delegates to `MainFormController`.
pub fn main_rs_content(crate_name: &str) -> String {
    format!(
        "//! {crate_name} — graphical application created by RustyIDE.\n\
         //!\n\
         //! Form MainForm is defined in `forms/main_form.form.ron`.\n\
         //! Double-click a control in the designer to add its event handler.\n\n\
         mod main_form;\n\
         #[path = \"main_form.ui.rs\"]\n\
         mod main_form_ui;\n\n\
         use cosmic::app::{{Core, Settings, Task}};\n\
         use cosmic::{{executor, Application, Element}};\n\
         use main_form::MainFormController;\n\
         use main_form_ui::MainFormMessage;\n\n\
         pub fn main() -> cosmic::iced::Result {{\n\
         \x20   let settings = Settings::default().size(cosmic::iced::Size::new(800.0, 600.0));\n\
         \x20   cosmic::app::run::<AppModel>(settings, ())\n\
         }}\n\n\
         pub struct AppModel {{\n\
         \x20   core: Core,\n\
         \x20   main_form: MainFormController,\n\
         }}\n\n\
         #[derive(Debug, Clone)]\n\
         pub enum AppMessage {{\n\
         \x20   MainForm(MainFormMessage),\n\
         }}\n\n\
         impl Application for AppModel {{\n\
         \x20   type Executor = executor::Default;\n\
         \x20   type Flags = ();\n\
         \x20   type Message = AppMessage;\n\n\
         \x20   const APP_ID: &'static str = \"com.example.{crate_name}\";\n\n\
         \x20   fn core(&self) -> &Core {{\n\
         \x20       &self.core\n\
         \x20   }}\n\n\
         \x20   fn core_mut(&mut self) -> &mut Core {{\n\
         \x20       &mut self.core\n\
         \x20   }}\n\n\
         \x20   fn init(core: Core, _flags: Self::Flags) -> (Self, Task<Self::Message>) {{\n\
         \x20       let app = Self {{\n\
         \x20           core,\n\
         \x20           main_form: MainFormController::default(),\n\
         \x20       }};\n\
         \x20       (app, Task::none())\n\
         \x20   }}\n\n\
         \x20   fn view(&self) -> Element<'_, Self::Message> {{\n\
         \x20       self.main_form.view().map(AppMessage::MainForm)\n\
         \x20   }}\n\n\
         \x20   fn update(&mut self, message: Self::Message) -> Task<Self::Message> {{\n\
         \x20       match message {{\n\
         \x20           AppMessage::MainForm(msg) => self.main_form.update(msg).map(AppMessage::MainForm),\n\
         \x20       }}\n\
         \x20   }}\n\
         }}\n"
    )
}

/// `src/main_form.rs` for a new v5 project (spec section 11): the
/// user-owned logic file. The AST injector (Milestone 4) targets
/// the `match message` block inside `update`. Delegates to
/// [`crate::ast_inject::user_logic_template`] so the template has
/// a single source of truth.
pub fn main_form_rs_content() -> String {
    crate::ast_inject::user_logic_template("MainForm", "MainFormMessage")
}

/// `PascalCase` struct name -> `snake_case` file stem
/// (`"LoginForm"` -> `"login_form"`). Shared with the AST
/// injector, which derives the logic module name
/// (`<stem>_ui`) from the struct name.
pub fn snake_stem(name: &str) -> String {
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

/// Scaffold a v5 project at `location/<crate_name>` (spec sections
/// 10 and 11): validates the name, writes the template tree, and
/// generates `src/main_form.ui.rs` from the seeded empty schema
/// immediately — before any rust-analyzer involvement. Errors
/// instead of overwriting a non-empty directory.
pub fn scaffold_v5_project(name: &str, location: &Path) -> Result<V5ProjectPaths, String> {
    let crate_name = sanitize_crate_name(name)?;
    let dir = location.join(&crate_name);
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
    let write = |path: &Path, contents: &str| -> Result<(), String> {
        fs::write(path, contents).map_err(|e| format!("cannot write {}: {e}", path.display()))
    };
    fs::create_dir_all(dir.join("src")).map_err(|e| format!("cannot create src/: {e}"))?;
    fs::create_dir_all(dir.join("forms")).map_err(|e| format!("cannot create forms/: {e}"))?;
    fs::create_dir_all(dir.join(".cargo")).map_err(|e| format!("cannot create .cargo/: {e}"))?;

    let schema = FormSchema::default_empty();
    let ron = ron::ser::to_string_pretty(&schema, ron::ser::PrettyConfig::default())
        .map_err(|e| format!("cannot serialise form schema: {e}"))?;

    let paths = V5ProjectPaths {
        cargo_toml: dir.join("Cargo.toml"),
        config_toml: dir.join(".cargo").join("config.toml"),
        ron_path: dir.join("forms").join("main_form.form.ron"),
        ui_rs_path: dir.join("src").join("main_form.ui.rs"),
        main_rs: dir.join("src").join("main.rs"),
        main_form_rs: dir.join("src").join("main_form.rs"),
        project_dir: dir,
    };
    write(&paths.cargo_toml, &cargo_toml_content(&crate_name))?;
    write(&paths.config_toml, &cargo_config_content())?;
    write(&paths.ron_path, &ron)?;
    write(&paths.ui_rs_path, &generate_ui_file(&schema))?;
    write(&paths.main_rs, &main_rs_content(&crate_name))?;
    write(&paths.main_form_rs, &main_form_rs_content())?;
    write(
        &paths.project_dir.join("README.md"),
        &format!("# {name}\n\nCreated by RustyIDE (v5 visual designer).\n"),
    )?;
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustide-v5-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sanitize_crate_name_cases() {
        assert_eq!(sanitize_crate_name("My Cool App").unwrap(), "my_cool_app");
        assert_eq!(sanitize_crate_name("hello-world").unwrap(), "hello_world");
        assert_eq!(sanitize_crate_name("HelloWorld").unwrap(), "helloworld");
        assert_eq!(sanitize_crate_name("  spaced  out ").unwrap(), "spaced_out");
        assert_eq!(sanitize_crate_name("a__b--c  d").unwrap(), "a_b_c_d");
        assert_eq!(sanitize_crate_name("app2").unwrap(), "app2");
        assert!(sanitize_crate_name("").is_err());
        assert!(sanitize_crate_name("   ").is_err());
        assert!(sanitize_crate_name("fn").is_err(), "keyword rejected");
        assert!(sanitize_crate_name("match").is_err(), "keyword rejected");
        assert!(sanitize_crate_name("type").is_err(), "keyword rejected");
        assert!(sanitize_crate_name("crate").is_err(), "keyword rejected");
        assert!(
            sanitize_crate_name("123abc").is_err(),
            "leading digit rejected"
        );
        assert!(sanitize_crate_name("my.app").is_err(), "dot rejected");
        assert!(
            sanitize_crate_name("!!!").is_err(),
            "no alphanumerics rejected"
        );
    }

    #[test]
    fn scaffold_v5_writes_the_whole_tree() {
        let base = temp_dir("scaffold");
        let paths = scaffold_v5_project("My Cool App", &base).unwrap();
        assert_eq!(paths.project_dir.file_name().unwrap(), "my_cool_app");
        for p in [
            &paths.cargo_toml,
            &paths.config_toml,
            &paths.ron_path,
            &paths.ui_rs_path,
            &paths.main_rs,
            &paths.main_form_rs,
        ] {
            assert!(p.exists(), "missing {}", p.display());
        }
        let cargo = fs::read_to_string(&paths.cargo_toml).unwrap();
        assert!(cargo.contains("name = \"my_cool_app\""));
        assert!(cargo.contains("edition = \"2024\""));
        assert!(cargo.contains("https://github.com/pop-os/libcosmic.git"));
        for feature in ["winit", "tokio", "wgpu", "wayland", "x11", "dbus-config"] {
            assert!(
                cargo.contains(&format!("\"{feature}\"")),
                "{feature} missing"
            );
        }
        // Fast-linker config is present but disabled (comments only).
        let config = fs::read_to_string(&paths.config_toml).unwrap();
        assert!(
            !config
                .lines()
                .any(|l| !l.trim_start().starts_with('#') && l.contains("rustflags")),
            "linker must stay disabled:\n{config}"
        );
        assert!(config.contains("mold"));
        // The seeded RON round-trips to the default empty schema.
        let ron = fs::read_to_string(&paths.ron_path).unwrap();
        let schema: FormSchema = ron::from_str(&ron).expect("seeded RON parses");
        assert_eq!(schema, FormSchema::default_empty());
        // The generated .ui.rs parses, and the logic files parse too.
        let ui = fs::read_to_string(&paths.ui_rs_path).unwrap();
        syn::parse_str::<syn::File>(&ui).expect("generated ui.rs parses");
        assert!(ui.contains("pub struct MainForm"));
        for p in [&paths.main_rs, &paths.main_form_rs] {
            let src = fs::read_to_string(p).unwrap();
            syn::parse_str::<syn::File>(&src).expect("scaffolded rs parses");
        }
        let main = fs::read_to_string(&paths.main_rs).unwrap();
        assert!(
            main.contains("com.example.my_cool_app"),
            "APP_ID uses crate name"
        );
        assert!(main.contains("MainFormController"));
        let logic = fs::read_to_string(&paths.main_form_rs).unwrap();
        assert!(logic.contains("IDE-INJECTED HANDLERS APPEAR HERE"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn scaffold_v5_refuses_bad_names_and_non_empty_dirs() {
        let base = temp_dir("refusals");
        assert!(scaffold_v5_project("fn", &base).is_err());
        assert!(scaffold_v5_project("", &base).is_err());
        let dir = base.join("taken");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("x.txt"), "x").unwrap();
        assert!(scaffold_v5_project("Taken", &base).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn cargo_toml_template_shape() {
        let toml = cargo_toml_content("demo_app");
        assert!(toml.contains("[dependencies.libcosmic]"));
        assert!(toml.contains("default-features = false"));
    }
}
