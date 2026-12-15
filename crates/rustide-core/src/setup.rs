//! Project setup support for the New Project wizard and Import
//! Project (menu round, Joel 2026-12-13): real toolchain
//! detection, import inspection, and the editor find matcher.
//! No GUI dependencies; detection runs the actual commands and
//! reports what they actually said — never a guessed version.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::project::{detect_project_kind, ProjectKind};

/// One detected tool: the first line of its `--version` output,
/// or `None` when the command could not be run at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolInfo {
    pub name: &'static str,
    pub version: Option<String>,
    /// What the IDE uses it for / how to install it, shown in
    /// the wizard whether the tool is present or missing.
    pub hint: &'static str,
}

impl ToolInfo {
    pub fn found(&self) -> bool {
        self.version.is_some()
    }

    /// One plain line for the wizard: `rustc — rustc 1.99.1 …`
    /// or `gdb — not found`.
    pub fn summary_line(&self) -> String {
        match &self.version {
            Some(v) => format!("{} — {}", self.name, v),
            None => format!("{} — not found", self.name),
        }
    }
}

/// Everything the wizard's toolchain step shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolchainReport {
    pub rustc: ToolInfo,
    pub cargo: ToolInfo,
    pub rust_analyzer: ToolInfo,
    pub gdb: ToolInfo,
    /// rustup's installed toolchains (`stable-x86_64-…`,
    /// `nightly-…`), empty when rustup is absent. The wizard
    /// offers pinning one of these in `rust-toolchain.toml`.
    pub rustup_toolchains: Vec<String>,
    /// rustup's default toolchain name, when rustup reports one.
    pub rustup_default: Option<String>,
}

impl ToolchainReport {
    /// Channel names worth offering as a `rust-toolchain.toml`
    /// pin: the channel part of each installed toolchain
    /// (`stable`, `nightly`, `1.85.0`, …), deduplicated, in
    /// rustup's order.
    pub fn channels(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for toolchain in &self.rustup_toolchains {
            let channel = toolchain_channel(toolchain);
            if !out.contains(&channel) {
                out.push(channel);
            }
        }
        out
    }
}

/// `stable-x86_64-unknown-linux-gnu` -> `stable`;
/// `nightly-2026-01-01-x86_64-…` -> `nightly-2026-01-01`;
/// a bare `stable` stays `stable`.
pub fn toolchain_channel(toolchain: &str) -> String {
    // A dated nightly keeps its date: channel is everything
    // before the target triple, whose first segment is an arch.
    let archs = ["x86_64", "aarch64", "i686", "arm", "riscv64gc"];
    let parts: Vec<&str> = toolchain.split('-').collect();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 && archs.contains(part) {
            return parts[..i].join("-");
        }
    }
    toolchain.to_string()
}

/// First non-empty line of a `--version` output, trimmed.
pub fn parse_version_line(output: &str) -> Option<String> {
    output
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string)
}

/// Parse `rustup toolchain list` output: one toolchain per
/// line, the default marked with ` (default)` (older rustup)
/// or ` (active, default)`.
pub fn parse_rustup_toolchains(output: &str) -> (Vec<String>, Option<String>) {
    let mut toolchains = Vec::new();
    let mut default = None;
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("no installed") {
            continue;
        }
        let (name, marker) = match line.split_once(" (") {
            Some((name, marker)) => (name.trim(), marker),
            None => (line, ""),
        };
        if name.is_empty() {
            continue;
        }
        if marker.contains("default") {
            default = Some(name.to_string());
        }
        toolchains.push(name.to_string());
    }
    (toolchains, default)
}

fn run_version(program: &str) -> Option<String> {
    let output = Command::new(program).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_version_line(&String::from_utf8_lossy(&output.stdout))
}

/// Detect the installed toolchain by running the real commands.
/// Synchronous and fast (four `--version` runs + one rustup
/// list); the wizard calls it when it opens so the toolchain
/// step is ready, and Import calls it for its report.
pub fn detect_toolchain() -> ToolchainReport {
    let (rustup_toolchains, rustup_default) =
        match Command::new("rustup").args(["toolchain", "list"]).output() {
            Ok(output) if output.status.success() => {
                parse_rustup_toolchains(&String::from_utf8_lossy(&output.stdout))
            }
            _ => (Vec::new(), None),
        };
    ToolchainReport {
        rustc: ToolInfo {
            name: "rustc",
            version: run_version("rustc"),
            hint: "The Rust compiler. Install via https://rustup.rs if missing.",
        },
        cargo: ToolInfo {
            name: "cargo",
            version: run_version("cargo"),
            hint: "Build / Run / Package. Comes with rustup.",
        },
        rust_analyzer: ToolInfo {
            name: "rust-analyzer",
            version: run_version("rust-analyzer"),
            hint: "Autocomplete + diagnostics. `rustup component add rust-analyzer`.",
        },
        gdb: ToolInfo {
            name: "gdb",
            version: run_version("gdb"),
            hint: "Debugger + profiler. `sudo apt install gdb` on Debian/Ubuntu.",
        },
        rustup_toolchains,
        rustup_default,
    }
}

/// What Import Project found in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    pub path: PathBuf,
    pub name: String,
    pub kind: ProjectKind,
    pub has_cargo_toml: bool,
    pub has_forms_dir: bool,
    /// `.form.json` files under `forms/` (empty when none).
    pub form_files: Vec<PathBuf>,
    pub is_git_repo: bool,
    /// `Some(reason)` when the folder cannot be imported at
    /// all; the dialog shows the reason and offers no Import.
    pub refusal: Option<String>,
}

/// Inspect a folder for Import Project. Read-only: nothing in
/// the tree is touched until the user agrees to additions in
/// [`apply_import`].
pub fn inspect_import(path: &Path) -> ImportReport {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project".to_string());
    let mut report = ImportReport {
        path: path.to_path_buf(),
        name,
        kind: ProjectKind::Console,
        has_cargo_toml: path.join("Cargo.toml").is_file(),
        has_forms_dir: path.join("forms").is_dir(),
        form_files: Vec::new(),
        is_git_repo: path.join(".git").exists(),
        refusal: None,
    };
    if !path.is_dir() {
        report.refusal = Some(format!("{} is not a folder.", path.display()));
        return report;
    }
    if report.has_forms_dir {
        if let Ok(entries) = fs::read_dir(path.join("forms")) {
            let mut forms: Vec<PathBuf> = entries
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().ends_with(".form.json"))
                        .unwrap_or(false)
                })
                .collect();
            forms.sort();
            report.form_files = forms;
        }
    }
    report.kind = detect_project_kind(path);
    if !report.has_cargo_toml {
        report.refusal = Some(format!(
            "{} has no Cargo.toml — RustyIDE projects are Cargo projects. \
             Use File > New Project to create one, or pick the folder \
             that contains Cargo.toml.",
            path.display()
        ));
    }
    report
}

/// The additions Import may make, each only with the user's
/// agreement in the import dialog. Nothing else in the tree is
/// modified, ever.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportOptions {
    /// Create an empty `forms/` directory (designer space).
    pub create_forms_dir: bool,
    /// `git init` when the folder is not already a repo.
    pub git_init: bool,
}

/// Apply the agreed import additions. Returns plain log lines
/// describing exactly what was done (or refused).
pub fn apply_import(report: &ImportReport, options: ImportOptions) -> Result<Vec<String>, String> {
    if let Some(reason) = &report.refusal {
        return Err(reason.clone());
    }
    let mut done = Vec::new();
    if options.create_forms_dir && !report.has_forms_dir {
        fs::create_dir_all(report.path.join("forms"))
            .map_err(|e| format!("cannot create forms/: {e}"))?;
        done.push("Created forms/ for designer forms.".to_string());
    }
    if options.git_init && !report.is_git_repo {
        git_init(&report.path)?;
        done.push("Initialised a git repository (git init).".to_string());
    }
    Ok(done)
}

/// Run `git init` in `dir`; plain error when git is missing or
/// refuses. Shared by the wizard and Import.
pub fn git_init(dir: &Path) -> Result<(), String> {
    match Command::new("git").arg("init").current_dir(dir).output() {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => Err(format!(
            "git init failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(e) => Err(format!("cannot run git (is it installed?): {e}")),
    }
}

/// One find match: 0-based line/column (in chars) of the match
/// start, and its length in chars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindMatch {
    pub line: usize,
    pub column: usize,
    pub len_chars: usize,
}

/// All non-overlapping matches of `query` in `text`, in order.
/// Empty query matches nothing. Case-insensitive matching folds
/// ASCII case (source code identifiers are ASCII in practice;
/// non-ASCII compares exactly — stated, not hidden).
pub fn find_matches(text: &str, query: &str, case_sensitive: bool) -> Vec<FindMatch> {
    find_matches_opts(text, query, case_sensitive, false)
}

/// [`find_matches`] with an optional whole-word filter (Tier 2
/// Stage 8): a whole-word match must not be flanked by a word
/// character (alphanumeric or `_`) on either side, so `main`
/// matches `fn main()` but not `domain` or `main_loop`.
pub fn find_matches_opts(
    text: &str,
    query: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> Vec<FindMatch> {
    if query.is_empty() {
        return Vec::new();
    }
    let haystack: Vec<char> = text.chars().collect();
    let needle: Vec<char> = query.chars().collect();
    if needle.len() > haystack.len() {
        return Vec::new();
    }
    let eq = |a: char, b: char| {
        if case_sensitive {
            a == b
        } else {
            a.eq_ignore_ascii_case(&b)
        }
    };
    let mut matches = Vec::new();
    let mut line = 0usize;
    let mut column = 0usize;
    let mut i = 0usize;
    while i < haystack.len() {
        if i + needle.len() <= haystack.len()
            && haystack[i..i + needle.len()]
                .iter()
                .zip(&needle)
                .all(|(a, b)| eq(*a, *b))
            && !needle.contains(&'\n')
            && (!whole_word || {
                let word = |c: char| c.is_alphanumeric() || c == '_';
                let before_ok = i == 0 || !word(haystack[i - 1]);
                let after = i + needle.len();
                let after_ok = after >= haystack.len() || !word(haystack[after]);
                before_ok && after_ok
            })
        {
            matches.push(FindMatch {
                line,
                column,
                len_chars: needle.len(),
            });
            // Skip past the match (non-overlapping), tracking
            // line/column as we go.
            for &c in &haystack[i..i + needle.len()] {
                if c == '\n' {
                    line += 1;
                    column = 0;
                } else {
                    column += 1;
                }
            }
            i += needle.len();
            continue;
        }
        if haystack[i] == '\n' {
            line += 1;
            column = 0;
        } else {
            column += 1;
        }
        i += 1;
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustide-setup-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn version_line_parsing() {
        assert_eq!(
            parse_version_line("rustc 1.99.1 (abc 2026-01-01)\nbinary: rustc\n").as_deref(),
            Some("rustc 1.99.1 (abc 2026-01-01)")
        );
        assert_eq!(
            parse_version_line("\n  cargo 1.99.1  \n").as_deref(),
            Some("cargo 1.99.1")
        );
        assert_eq!(parse_version_line(""), None);
        assert_eq!(parse_version_line("\n\n"), None);
    }

    #[test]
    fn rustup_list_parsing_present_and_default() {
        let (tools, default) = parse_rustup_toolchains(
            "stable-x86_64-unknown-linux-gnu (active, default)\nnightly-x86_64-unknown-linux-gnu\n",
        );
        assert_eq!(
            tools,
            vec![
                "stable-x86_64-unknown-linux-gnu",
                "nightly-x86_64-unknown-linux-gnu"
            ]
        );
        assert_eq!(default.as_deref(), Some("stable-x86_64-unknown-linux-gnu"));
        // Older rustup marker + no default.
        let (tools, default) = parse_rustup_toolchains("1.85.0-x86_64-unknown-linux-gnu\n");
        assert_eq!(tools.len(), 1);
        assert_eq!(default, None);
        // rustup absent/empty output shape.
        let (tools, default) = parse_rustup_toolchains("no installed toolchains\n");
        assert!(tools.is_empty());
        assert_eq!(default, None);
    }

    #[test]
    fn toolchain_channels() {
        assert_eq!(
            toolchain_channel("stable-x86_64-unknown-linux-gnu"),
            "stable"
        );
        assert_eq!(
            toolchain_channel("nightly-2026-01-01-x86_64-unknown-linux-gnu"),
            "nightly-2026-01-01"
        );
        assert_eq!(toolchain_channel("stable"), "stable");
        let report = ToolchainReport {
            rustc: ToolInfo {
                name: "rustc",
                version: None,
                hint: "",
            },
            cargo: ToolInfo {
                name: "cargo",
                version: None,
                hint: "",
            },
            rust_analyzer: ToolInfo {
                name: "rust-analyzer",
                version: None,
                hint: "",
            },
            gdb: ToolInfo {
                name: "gdb",
                version: None,
                hint: "",
            },
            rustup_toolchains: vec![
                "stable-x86_64-unknown-linux-gnu".to_string(),
                "stable-aarch64-unknown-linux-gnu".to_string(),
                "nightly-x86_64-unknown-linux-gnu".to_string(),
            ],
            rustup_default: None,
        };
        assert_eq!(report.channels(), vec!["stable", "nightly"]);
        assert!(!report.rustc.found());
        assert_eq!(report.rustc.summary_line(), "rustc — not found");
    }

    #[test]
    fn import_inspection_kinds_and_refusal() {
        let base = temp_dir("import");
        // Plain folder: refused, no Cargo.toml.
        let plain = inspect_import(&base);
        assert!(!plain.has_cargo_toml);
        assert!(plain.refusal.is_some());
        // Console cargo project.
        fs::write(base.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        fs::create_dir_all(base.join("src")).unwrap();
        fs::write(base.join("src/main.rs"), "fn main() {}\n").unwrap();
        let console = inspect_import(&base);
        assert_eq!(console.kind, ProjectKind::Console);
        assert!(console.refusal.is_none());
        // Library.
        fs::remove_file(base.join("src/main.rs")).unwrap();
        fs::write(base.join("src/lib.rs"), "pub fn x() {}\n").unwrap();
        assert_eq!(inspect_import(&base).kind, ProjectKind::Library);
        // Graphical: forms/ with a form file.
        fs::create_dir_all(base.join("forms")).unwrap();
        fs::write(base.join("forms/FMain.form.json"), "{}").unwrap();
        let graphical = inspect_import(&base);
        assert_eq!(graphical.kind, ProjectKind::Graphical);
        assert_eq!(graphical.form_files.len(), 1);
        // Not a folder at all.
        let missing = inspect_import(&base.join("nope"));
        assert!(missing.refusal.is_some());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn import_apply_only_agreed_additions() {
        let base = temp_dir("import-apply");
        fs::write(base.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        let report = inspect_import(&base);
        // Nothing agreed: nothing created.
        let done = apply_import(
            &report,
            ImportOptions {
                create_forms_dir: false,
                git_init: false,
            },
        )
        .unwrap();
        assert!(done.is_empty());
        assert!(!base.join("forms").exists());
        // forms/ agreed: created, and only that.
        let done = apply_import(
            &report,
            ImportOptions {
                create_forms_dir: true,
                git_init: false,
            },
        )
        .unwrap();
        assert_eq!(done.len(), 1);
        assert!(base.join("forms").is_dir());
        assert!(!base.join(".git").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn find_matches_count_positions_wrap_inputs() {
        let text = "fn main() {\n    let main_value = main();\n}\n";
        let matches = find_matches(text, "main", true);
        assert_eq!(matches.len(), 3);
        assert_eq!(
            matches[0],
            FindMatch {
                line: 0,
                column: 3,
                len_chars: 4
            }
        );
        assert_eq!(matches[1].line, 1);
        assert_eq!(matches[1].column, 8);
        assert_eq!(matches[2].column, 21);
        // Case sensitivity.
        assert_eq!(find_matches("Main main MAIN", "main", true).len(), 1);
        assert_eq!(find_matches("Main main MAIN", "main", false).len(), 3);
        // No match / empty query / overlapping candidates.
        assert!(find_matches(text, "zzz", true).is_empty());
        assert!(find_matches(text, "", true).is_empty());
        assert_eq!(find_matches("aaaa", "aa", true).len(), 2);
    }

    #[test]
    fn find_matches_whole_word() {
        let text = "main domain main_loop (main) MAIN";
        assert_eq!(find_matches_opts(text, "main", true, false).len(), 4);
        let whole = find_matches_opts(text, "main", true, true);
        assert_eq!(whole.len(), 2, "bare main + (main): {whole:?}");
        assert_eq!(whole[0].column, 0);
        assert_eq!(whole[1].column, 23);
        // Case-insensitive whole word also catches MAIN.
        assert_eq!(find_matches_opts(text, "main", false, true).len(), 3);
        // Edges of the buffer count as boundaries.
        assert_eq!(find_matches_opts("main", "main", true, true).len(), 1);
    }
}
