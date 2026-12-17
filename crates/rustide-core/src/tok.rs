//! Tok / tok-ui tool discovery and diagnostics (Erin,
//! 2026-12-16: bolt Tok + tok-ui into RustyIDE).
//!
//! The IDE does not bundle the Tok compiler or the tok-ui
//! compiler; it finds them, in order: `$TOKUI` / `$TOKC`
//! override, `PATH`, then the sibling checkouts the Tok
//! family lives in (`../tok-ui/tokui`, `../tok-lang/tokc.py`
//! relative to the project, and `~/workspace/...`). When
//! nothing is found the caller logs exactly where it looked
//! — never a silent no-op Run.

use std::path::{Path, PathBuf};

/// A found tool: program plus fixed prefix args (tokc.py
/// runs through python3; a native `tokc`/`tokui` binary
/// needs none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokTool {
    pub program: String,
    pub prefix_args: Vec<String>,
    /// Where it was found, for the Terminal log.
    pub found_at: String,
}

impl TokTool {
    pub fn display_command(&self, args: &[String]) -> String {
        let mut parts = vec![self.program.clone()];
        parts.extend(self.prefix_args.iter().cloned());
        parts.extend(args.iter().cloned());
        parts.join(" ")
    }
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn on_path(name: &str, path_var: &str) -> Option<PathBuf> {
    path_var
        .split(':')
        .filter(|dir| !dir.is_empty())
        .map(|dir| Path::new(dir).join(name))
        .find(|candidate| is_executable(candidate))
}

fn home_workspace() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join("workspace"))
}

/// Candidate locations checked for `tokui`, in order, for
/// the not-found log line.
pub fn tokui_search_description(project_path: &Path) -> String {
    format!(
        "$TOKUI, tokui on PATH, {}, {}",
        project_path
            .parent()
            .map(|p| p.join("tok-ui/tokui").display().to_string())
            .unwrap_or_else(|| "../tok-ui/tokui".to_string()),
        home_workspace()
            .map(|p| p.join("tok-ui/tokui").display().to_string())
            .unwrap_or_else(|| "~/workspace/tok-ui/tokui".to_string())
    )
}

pub fn find_tokui(project_path: &Path) -> Option<TokTool> {
    if let Ok(override_path) = std::env::var("TOKUI") {
        if !override_path.is_empty() {
            return Some(TokTool {
                program: override_path.clone(),
                prefix_args: Vec::new(),
                found_at: format!("$TOKUI ({override_path})"),
            });
        }
    }
    let path_var = std::env::var("PATH").unwrap_or_default();
    if let Some(found) = on_path("tokui", &path_var) {
        return Some(TokTool {
            program: found.display().to_string(),
            prefix_args: Vec::new(),
            found_at: format!("PATH ({})", found.display()),
        });
    }
    let mut candidates = Vec::new();
    if let Some(parent) = project_path.parent() {
        candidates.push(parent.join("tok-ui").join("tokui"));
    }
    if let Some(ws) = home_workspace() {
        candidates.push(ws.join("tok-ui").join("tokui"));
    }
    candidates
        .into_iter()
        .find(|c| is_executable(c))
        .map(|found| TokTool {
            program: found.display().to_string(),
            prefix_args: Vec::new(),
            found_at: found.display().to_string(),
        })
}

pub fn tokc_search_description(project_path: &Path) -> String {
    format!(
        "$TOKC, tokc on PATH, {}, {}",
        project_path
            .parent()
            .map(|p| p.join("tok-lang/tokc.py").display().to_string())
            .unwrap_or_else(|| "../tok-lang/tokc.py".to_string()),
        home_workspace()
            .map(|p| p.join("tok-lang/tokc.py").display().to_string())
            .unwrap_or_else(|| "~/workspace/tok-lang/tokc.py".to_string())
    )
}

pub fn find_tokc(project_path: &Path) -> Option<TokTool> {
    if let Ok(override_path) = std::env::var("TOKC") {
        if !override_path.is_empty() {
            return Some(TokTool {
                program: override_path.clone(),
                prefix_args: Vec::new(),
                found_at: format!("$TOKC ({override_path})"),
            });
        }
    }
    let path_var = std::env::var("PATH").unwrap_or_default();
    if let Some(found) = on_path("tokc", &path_var) {
        return Some(TokTool {
            program: found.display().to_string(),
            prefix_args: Vec::new(),
            found_at: format!("PATH ({})", found.display()),
        });
    }
    let mut candidates = Vec::new();
    if let Some(parent) = project_path.parent() {
        candidates.push(parent.join("tok-lang").join("tokc.py"));
    }
    if let Some(ws) = home_workspace() {
        candidates.push(ws.join("tok-lang").join("tokc.py"));
    }
    candidates
        .into_iter()
        .find(|c| c.is_file())
        .map(|found| TokTool {
            program: "python3".to_string(),
            prefix_args: vec![found.display().to_string()],
            found_at: found.display().to_string(),
        })
}

/// One parsed Tok/tok-ui compiler diagnostic, for the
/// Problems tab. Both compilers print the same shape:
/// `tokc: FILE: line N: MESSAGE` / `tokui: FILE: line N:
/// MESSAGE` (verified against tokc.py and tok-ui SPEC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokDiagnostic {
    pub file: PathBuf,
    pub line: usize,
    pub message: String,
}

pub fn parse_tok_diagnostic(line: &str) -> Option<TokDiagnostic> {
    let rest = line
        .strip_prefix("tokc: ")
        .or_else(|| line.strip_prefix("tokui: "))?;
    let (file, rest) = rest.split_once(": line ")?;
    let (line_no, message) = rest.split_once(": ")?;
    Some(TokDiagnostic {
        file: PathBuf::from(file.trim()),
        line: line_no.trim().parse().ok()?,
        message: message.trim().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tokc_and_tokui_diagnostics() {
        let d =
            parse_tok_diagnostic("tokc: /tmp/bad.tok: line 1: unknown variable undefined").unwrap();
        assert_eq!(d.file, PathBuf::from("/tmp/bad.tok"));
        assert_eq!(d.line, 1);
        assert_eq!(d.message, "unknown variable undefined");
        let d = parse_tok_diagnostic("tokui: fmain.tui: line 7: unknown primitive wibble").unwrap();
        assert_eq!(d.line, 7);
        assert!(parse_tok_diagnostic("cargo run finished").is_none());
        assert!(parse_tok_diagnostic("tokc: unknown option --help").is_none());
    }

    #[test]
    fn finds_sibling_tokui_and_tokc() {
        let base = std::env::temp_dir().join(format!("rustide-tok-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let project = base.join("myapp");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(base.join("tok-ui")).unwrap();
        std::fs::create_dir_all(base.join("tok-lang")).unwrap();
        let tokui = base.join("tok-ui").join("tokui");
        std::fs::write(&tokui, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tokui, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(base.join("tok-lang").join("tokc.py"), "# tokc\n").unwrap();
        // Env overrides would win; clear them for the test
        // process only if unset in the real environment.
        if std::env::var_os("TOKUI").is_none() {
            let found = find_tokui(&project).expect("sibling tokui");
            assert_eq!(found.program, tokui.display().to_string());
        }
        if std::env::var_os("TOKC").is_none() {
            let found = find_tokc(&project).expect("sibling tokc.py");
            assert_eq!(found.program, "python3");
            assert!(found.prefix_args[0].ends_with("tok-lang/tokc.py"));
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
