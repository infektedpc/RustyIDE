//! Structured console lines (spec section 12).
//!
//! The bottom console used to be one flat `String`. Milestone 4
//! stores every line with a level and an optional parsed source
//! location (`path/to/file.rs:line:col`), so panic and compiler
//! diagnostic lines can be rendered as clickable rows that jump
//! to the file in the code editor, and the console can filter to
//! errors/panics only.
//!
//! Parsing follows the spec sketch exactly: a line is a panic when
//! it starts with `thread '` and contains `panicked at `, and a
//! location is a whitespace token shaped `*.rs:LINE:COL` (trailing
//! `:` ignored). Cargo diagnostics (`--> src/main.rs:18:5`) and
//! panics (`thread 'main' panicked at src/main.rs:24:13:`) both
//! match that shape.

use std::path::PathBuf;

/// Severity of one console line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    /// Normal program output (stdout).
    Stdout,
    /// Compiler / runtime output that is not a panic (stderr).
    Stderr,
    /// A `thread '…' panicked at …` line.
    Panic,
    /// The IDE's own log lines (`$ cargo run …`, `— finished —`).
    System,
}

/// One line of console output, with its level and an optional
/// source location parsed out of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleLine {
    pub text: String,
    pub level: LogLevel,
    /// `(file, line, column)` — line and column are 1-based, as
    /// printed by rustc / the panic runtime.
    pub location: Option<(PathBuf, usize, usize)>,
}

impl ConsoleLine {
    /// A plain line of the given level, with no location.
    pub fn new(text: impl Into<String>, level: LogLevel) -> Self {
        Self {
            text: text.into(),
            level,
            location: None,
        }
    }

    /// An IDE log line (`LogLevel::System`).
    pub fn system(text: impl Into<String>) -> Self {
        Self::new(text, LogLevel::System)
    }
}

/// Extract a `src/….rs:LINE:COL` location from a line, if any
/// whitespace token has that shape. Only the first match is
/// returned; a token must have exactly three `:`-separated parts
/// and end in `.rs` before the numbers.
pub fn extract_rust_location(line: &str) -> Option<(PathBuf, usize, usize)> {
    for token in line.split_whitespace() {
        let clean = token.trim_end_matches(':');
        let parts: Vec<&str> = clean.split(':').collect();
        if parts.len() == 3 && parts[0].ends_with(".rs") {
            if let (Ok(line_num), Ok(col_num)) =
                (parts[1].parse::<usize>(), parts[2].parse::<usize>())
            {
                return Some((PathBuf::from(parts[0]), line_num, col_num));
            }
        }
    }
    None
}

/// Classify one stderr line: panic detection + location parsing
/// (spec section 12).
pub fn classify_stderr_line(line: &str) -> ConsoleLine {
    let trimmed = line.trim();
    let is_panic = trimmed.starts_with("thread '") && trimmed.contains("panicked at ");
    ConsoleLine {
        text: line.to_string(),
        level: if is_panic {
            LogLevel::Panic
        } else {
            LogLevel::Stderr
        },
        location: extract_rust_location(trimmed),
    }
}

/// Classify one stdout line: plain program output. (A panic line
/// on stdout is still just stdout — the panic runtime writes to
/// stderr — but the location is parsed anyway so a pasted
/// diagnostic on stdout stays clickable.)
pub fn classify_stdout_line(line: &str) -> ConsoleLine {
    ConsoleLine {
        text: line.to_string(),
        level: LogLevel::Stdout,
        location: extract_rust_location(line.trim()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panic_line_is_panic_with_location() {
        let line = classify_stderr_line(
            "thread 'main' panicked at src/main_form.rs:24:13:\nexplicit panic",
        );
        assert_eq!(line.level, LogLevel::Panic);
        assert_eq!(
            line.location,
            Some((PathBuf::from("src/main_form.rs"), 24, 13))
        );
    }

    #[test]
    fn cargo_diagnostic_arrow_has_location() {
        let line = classify_stderr_line("  --> src/main_form.rs:18:5");
        assert_eq!(line.level, LogLevel::Stderr);
        assert_eq!(
            line.location,
            Some((PathBuf::from("src/main_form.rs"), 18, 5))
        );
    }

    #[test]
    fn plain_stderr_has_no_location() {
        let line = classify_stderr_line("   Compiling my_app v0.1.0");
        assert_eq!(line.level, LogLevel::Stderr);
        assert_eq!(line.location, None);
    }

    #[test]
    fn location_extraction_ignores_non_rs_tokens() {
        // `note:` lines and bare paths without numbers are not
        // locations; a token with the wrong arity is not one either.
        assert_eq!(
            extract_rust_location("note: run with `RUST_BACKTRACE=1`"),
            None
        );
        assert_eq!(extract_rust_location("src/main.rs"), None);
        assert_eq!(extract_rust_location("src/main.rs:12"), None);
        assert_eq!(extract_rust_location("src/main.rs:12:3:4"), None);
        assert_eq!(
            extract_rust_location("error: src/lib.rs:3:9"),
            Some((PathBuf::from("src/lib.rs"), 3, 9))
        );
        // Trailing colon (panic format) is stripped.
        assert_eq!(
            extract_rust_location("panicked at src/a.rs:1:2:"),
            Some((PathBuf::from("src/a.rs"), 1, 2))
        );
    }

    #[test]
    fn stdout_lines_are_stdout() {
        let line = classify_stdout_line("hello from the app");
        assert_eq!(line.level, LogLevel::Stdout);
        assert_eq!(line.location, None);
    }
}
