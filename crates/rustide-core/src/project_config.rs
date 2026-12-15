//! Project properties (Tier 2 Stage 7, item 17): the run
//! configuration Gambas keeps in Project Properties —
//! command-line arguments, environment variables, working
//! directory and the startup form — persisted per project in
//! `rustide-project.ron` at the project root, next to
//! `Cargo.toml`, where the Explorer shows it and the user can
//! read or hand-edit it.
//!
//! Every field carries a serde default, so a config file
//! written by an older/newer RustyIDE (or a project with no
//! file at all) loads with the missing fields at their
//! defaults. A malformed file is an error, never silently
//! replaced: the dialog shows it and Run refuses with the
//! reason until it is fixed or saved over explicitly.
//!
//! Run wiring (app crate, `run_project`): the config is
//! re-read on every Run, so hand edits apply. Arguments are
//! appended after `--` (`cargo run -- <args>`), environment
//! variables are set on the cargo process (the program
//! inherits them), the working directory is the spawn
//! directory (cargo runs the program there; `--manifest-path`
//! is added when it is not the project root so cargo still
//! finds the project), and the startup form — when set — is
//! the form Run regenerates and launches, whether or not it
//! is the form open in the designer. Build / Debug / Package
//! do not use this config; it is Run-only, and the dialog
//! says so.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::explorer;

/// The config file's name at the project root.
pub const PROJECT_CONFIG_FILE: &str = "rustide-project.ron";

/// One environment variable row.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvVar {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
}

/// The persisted project properties.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectConfig {
    /// Program arguments, one entry per argument (the dialog
    /// edits them as one shell-quoted line; see
    /// [`parse_run_args`] / [`format_run_args`]).
    #[serde(default)]
    pub run_args: Vec<String>,
    /// Environment variables for the run.
    #[serde(default)]
    pub env: Vec<EnvVar>,
    /// Working directory: empty = project root, relative =
    /// inside the project, absolute = as given.
    #[serde(default)]
    pub working_dir: String,
    /// Startup form as a project-relative path
    /// (`forms/FMain.form.json`); `None` = the form open in
    /// the designer, or the project's main binary when no
    /// form is open (the pre-Stage-7 Run rule).
    #[serde(default)]
    pub startup_form: Option<String>,
}

impl ProjectConfig {
    /// True when nothing is configured — Run behaves exactly
    /// as it did before project properties existed.
    pub fn is_default(&self) -> bool {
        *self == ProjectConfig::default()
    }
}

/// Where a project's config lives.
pub fn config_path(project_root: &Path) -> PathBuf {
    project_root.join(PROJECT_CONFIG_FILE)
}

/// Load a project's config. No file = the default config
/// (old projects load unchanged). A malformed file is an
/// error naming the file — never a silent default, or Run
/// would launch with different arguments than the user set.
pub fn load_project_config(project_root: &Path) -> Result<ProjectConfig, String> {
    let path = config_path(project_root);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ProjectConfig::default());
        }
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    ron::from_str(&text).map_err(|e| {
        format!(
            "{} is not valid project properties ({e}) — fix it, or open Project Properties and Save to replace it.",
            path.display()
        )
    })
}

/// Write a project's config (pretty RON, human-readable).
pub fn save_project_config(project_root: &Path, config: &ProjectConfig) -> Result<(), String> {
    let path = config_path(project_root);
    let text = ron::ser::to_string_pretty(config, ron::ser::PrettyConfig::default())
        .map_err(|e| format!("Cannot serialise project properties: {e}"))?;
    fs::write(&path, format!("{text}\n"))
        .map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

/// Split the dialog's one-line arguments field shell-style:
/// whitespace separates, `'single'` and `"double"` quotes
/// group, `\` escapes the next character (outside single
/// quotes). An unterminated quote is an error, not a guess.
pub fn parse_run_args(input: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut chars = input.chars().peekable();
    let mut in_arg = false;
    while let Some(ch) = chars.next() {
        match ch {
            c if c.is_whitespace() => {
                if in_arg {
                    args.push(std::mem::take(&mut current));
                    in_arg = false;
                }
            }
            '\'' => {
                in_arg = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => current.push(c),
                        None => {
                            return Err(
                                "Run arguments: unterminated ' quote — close it or remove it."
                                    .to_string(),
                            );
                        }
                    }
                }
            }
            '"' => {
                in_arg = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c) => current.push(c),
                            None => {
                                return Err(
                                    "Run arguments: unterminated \" quote — close it or remove it."
                                        .to_string(),
                                );
                            }
                        },
                        Some(c) => current.push(c),
                        None => {
                            return Err(
                                "Run arguments: unterminated \" quote — close it or remove it."
                                    .to_string(),
                            );
                        }
                    }
                }
            }
            '\\' => {
                in_arg = true;
                match chars.next() {
                    Some(c) => current.push(c),
                    None => current.push('\\'),
                }
            }
            c => {
                in_arg = true;
                current.push(c);
            }
        }
    }
    if in_arg {
        args.push(current);
    }
    Ok(args)
}

/// Render stored arguments back to the dialog's one line,
/// quoting any argument that needs it so a save/load round
/// trip preserves it exactly.
pub fn format_run_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.is_empty() {
                "\"\"".to_string()
            } else if arg
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '\'' | '"' | '\\'))
            {
                let escaped = arg.replace('\\', "\\\\").replace('"', "\\\"");
                format!("\"{escaped}\"")
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Validate one environment variable name: the portable
/// shape shells and `Command::env` agree on.
pub fn validate_env_key(key: &str) -> Result<String, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Environment variable name is empty.".to_string());
    }
    let mut chars = key.chars();
    let first = chars.next().unwrap_or('_');
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err(format!(
            "Environment variable {key:?} must start with a letter or '_'."
        ));
    }
    if !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!(
            "Environment variable {key:?} may only contain letters, digits and '_'."
        ));
    }
    Ok(key.to_string())
}

/// A config with everything resolved and checked, ready for
/// Run to spawn with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRunConfig {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Absolute (or project-rooted) working directory.
    pub working_dir: PathBuf,
    /// Absolute path of the startup form, when set.
    pub startup_form: Option<PathBuf>,
}

/// Validate + resolve `config` against the project on disk:
/// env keys well-formed and unique, working directory
/// exists, startup form exists and is a `.form.json` inside
/// the project. Every failure names the offending value —
/// the dialog shows it and Run logs it; nothing is dropped
/// silently.
pub fn resolve_run_config(
    project_root: &Path,
    config: &ProjectConfig,
) -> Result<ResolvedRunConfig, String> {
    let mut env: Vec<(String, String)> = Vec::new();
    for var in &config.env {
        if var.key.trim().is_empty() && var.value.is_empty() {
            continue; // a blank dialog row, not a variable
        }
        let key = validate_env_key(&var.key)?;
        if env.iter().any(|(k, _)| *k == key) {
            return Err(format!(
                "Environment variable {key} is set twice — keep one row per variable."
            ));
        }
        env.push((key, var.value.clone()));
    }

    let working_dir = {
        let raw = config.working_dir.trim();
        if raw.is_empty() {
            project_root.to_path_buf()
        } else {
            let path = Path::new(raw);
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                project_root.join(path)
            }
        }
    };
    if !working_dir.is_dir() {
        return Err(format!(
            "Working directory {} does not exist — fix it in Project Properties.",
            working_dir.display()
        ));
    }

    let startup_form = match &config.startup_form {
        None => None,
        Some(rel) => {
            let rel = rel.trim();
            if rel.is_empty() {
                None
            } else {
                if !rel.ends_with(".form.json") {
                    return Err(format!(
                        "Startup form {rel:?} is not a .form.json file — pick one in Project Properties."
                    ));
                }
                let path = explorer::validate_within_root(project_root, &project_root.join(rel))
                    .map_err(|e| format!("Startup form: {e}"))?;
                if !path.is_file() {
                    return Err(format!(
                        "Startup form {} does not exist — pick another in Project Properties, or clear it.",
                        path.display()
                    ));
                }
                Some(path)
            }
        }
    };

    Ok(ResolvedRunConfig {
        args: config.run_args.clone(),
        env,
        working_dir,
        startup_form,
    })
}

/// One form the startup-form selector can offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectForm {
    /// Form name from the file name (`FMain`).
    pub name: String,
    /// Project-relative path (`forms/FMain.form.json`) —
    /// what the config stores.
    pub relative_path: String,
    pub path: PathBuf,
}

/// Every `.form.json` in the project (the Explorer scan, so
/// hidden/`target` are excluded the same way), sorted by
/// relative path.
pub fn list_project_forms(project_root: &Path) -> Vec<ProjectForm> {
    let mut files = Vec::new();
    for node in explorer::scan_tree(project_root) {
        node.collect_files(&mut files);
    }
    let mut forms: Vec<ProjectForm> = files
        .into_iter()
        .filter(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().ends_with(".form.json"))
                .unwrap_or(false)
        })
        .filter_map(|path| {
            let relative_path = path
                .strip_prefix(project_root)
                .ok()?
                .to_string_lossy()
                .into_owned();
            let name = path
                .file_name()
                .map(|n| {
                    n.to_string_lossy()
                        .trim_end_matches(".form.json")
                        .to_string()
                })
                .unwrap_or_default();
            Some(ProjectForm {
                name,
                relative_path,
                path,
            })
        })
        .collect();
    forms.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    forms
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rustide-projconfig-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_file_is_default_and_round_trip_persists() {
        let root = temp_dir("roundtrip");
        // Old project, no config file: defaults, no error.
        assert_eq!(
            load_project_config(&root).unwrap(),
            ProjectConfig::default()
        );
        let config = ProjectConfig {
            run_args: vec!["--verbose".into(), "two words".into()],
            env: vec![EnvVar {
                key: "APP_MODE".into(),
                value: "dev".into(),
            }],
            working_dir: "data".into(),
            startup_form: Some("forms/FMain.form.json".into()),
        };
        save_project_config(&root, &config).unwrap();
        assert!(config_path(&root).exists());
        assert_eq!(load_project_config(&root).unwrap(), config);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn partial_and_malformed_files() {
        let root = temp_dir("partial");
        // A file with only some fields (older/newer version):
        // the rest take serde defaults.
        fs::write(
            config_path(&root),
            "(run_args: [\"--fast\"], startup_form: Some(\"forms/FMain.form.json\"))\n",
        )
        .unwrap();
        let config = load_project_config(&root).unwrap();
        assert_eq!(config.run_args, ["--fast"]);
        assert!(config.env.is_empty());
        assert_eq!(config.working_dir, "");
        // Malformed: an error naming the file, never a
        // silent default.
        fs::write(config_path(&root), "this is not ron (\n").unwrap();
        let err = load_project_config(&root).unwrap_err();
        assert!(err.contains(PROJECT_CONFIG_FILE), "{err}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn run_args_parse_and_format_round_trip() {
        assert_eq!(parse_run_args("").unwrap(), Vec::<String>::new());
        assert_eq!(
            parse_run_args("  --flag  value ").unwrap(),
            ["--flag", "value"]
        );
        assert_eq!(
            parse_run_args("--name \"two words\" 'single quoted' a\\ b \"\"").unwrap(),
            ["--name", "two words", "single quoted", "a b", ""]
        );
        assert!(parse_run_args("\"unterminated").is_err());
        assert!(parse_run_args("'unterminated").is_err());
        for args in [
            vec!["--verbose".to_string()],
            vec![
                "two words".to_string(),
                "quo\"te".to_string(),
                "".to_string(),
            ],
            vec!["back\\slash".to_string()],
        ] {
            let line = format_run_args(&args);
            assert_eq!(parse_run_args(&line).unwrap(), args, "line: {line}");
        }
    }

    #[test]
    fn resolve_validates_env_working_dir_and_startup() {
        let root = temp_dir("resolve");
        fs::create_dir_all(root.join("forms")).unwrap();
        fs::create_dir_all(root.join("data")).unwrap();
        fs::write(root.join("forms/FMain.form.json"), "{}\n").unwrap();

        let config = ProjectConfig {
            run_args: vec!["--x".into()],
            env: vec![
                EnvVar {
                    key: "APP_MODE".into(),
                    value: "dev".into(),
                },
                EnvVar::default(), // blank row ignored
            ],
            working_dir: "data".into(),
            startup_form: Some("forms/FMain.form.json".into()),
        };
        let resolved = resolve_run_config(&root, &config).unwrap();
        assert_eq!(resolved.args, ["--x"]);
        assert_eq!(resolved.env, [("APP_MODE".to_string(), "dev".to_string())]);
        assert_eq!(resolved.working_dir, root.join("data"));
        assert_eq!(
            resolved.startup_form,
            Some(root.join("forms/FMain.form.json"))
        );

        // Defaults resolve to the project root, no startup.
        let resolved = resolve_run_config(&root, &ProjectConfig::default()).unwrap();
        assert_eq!(resolved.working_dir, root);
        assert_eq!(resolved.startup_form, None);

        let bad = |config: ProjectConfig| resolve_run_config(&root, &config).unwrap_err();
        assert!(bad(ProjectConfig {
            env: vec![EnvVar {
                key: "1BAD".into(),
                value: "x".into()
            }],
            ..Default::default()
        })
        .contains("1BAD"));
        assert!(bad(ProjectConfig {
            env: vec![
                EnvVar {
                    key: "A".into(),
                    value: "1".into()
                },
                EnvVar {
                    key: "A".into(),
                    value: "2".into()
                },
            ],
            ..Default::default()
        })
        .contains("twice"));
        assert!(bad(ProjectConfig {
            working_dir: "nope".into(),
            ..Default::default()
        })
        .contains("does not exist"));
        assert!(bad(ProjectConfig {
            startup_form: Some("forms/Gone.form.json".into()),
            ..Default::default()
        })
        .contains("does not exist"));
        assert!(bad(ProjectConfig {
            startup_form: Some("../outside.form.json".into()),
            ..Default::default()
        })
        .contains("outside"));
        assert!(bad(ProjectConfig {
            startup_form: Some("src/main.rs".into()),
            ..Default::default()
        })
        .contains(".form.json"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn list_project_forms_scans_like_the_explorer() {
        let root = temp_dir("forms");
        fs::create_dir_all(root.join("forms")).unwrap();
        fs::create_dir_all(root.join("target")).unwrap();
        fs::write(root.join("forms/FMain.form.json"), "{}\n").unwrap();
        fs::write(root.join("forms/Window1.form.json"), "{}\n").unwrap();
        fs::write(root.join("Dialog1.form.json"), "{}\n").unwrap();
        fs::write(root.join("target/Junk.form.json"), "{}\n").unwrap();
        fs::write(root.join("forms/notes.txt"), "x").unwrap();
        let forms = list_project_forms(&root);
        assert_eq!(
            forms
                .iter()
                .map(|f| f.relative_path.as_str())
                .collect::<Vec<_>>(),
            [
                "Dialog1.form.json",
                "forms/FMain.form.json",
                "forms/Window1.form.json"
            ]
        );
        assert_eq!(forms[1].name, "FMain");
        let _ = fs::remove_dir_all(&root);
    }
}
