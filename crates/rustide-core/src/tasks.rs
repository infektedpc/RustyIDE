//! Task scanner: finds `TODO`, `FIXME` and `NOTE` comments in Rust
//! source, with file + line, like the Gambas IDE's Tasks panel.

/// One task found in a source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskItem {
    /// TODO / FIXME / NOTE.
    pub kind: String,
    /// The text after the marker.
    pub text: String,
    pub line: usize,
    /// 1-based column of the marker.
    pub column: usize,
}

const MARKERS: &[&str] = &["TODO", "FIXME", "NOTE"];

/// Scan one source string; `file` is only used by callers for display.
pub fn scan_tasks(src: &str) -> Vec<TaskItem> {
    let mut tasks = Vec::new();
    for (idx, line) in src.lines().enumerate() {
        for marker in MARKERS {
            if let Some(pos) = find_marker(line, marker) {
                let rest = line[pos + marker.len()..].trim_start_matches([':', ' ', '\t']);
                tasks.push(TaskItem {
                    kind: marker.to_string(),
                    text: rest.to_string(),
                    line: idx + 1,
                    column: pos + 1,
                });
                break; // one task per line
            }
        }
    }
    tasks
}

/// A marker counts when it appears at the start of a word boundary
/// (start of line, after whitespace, or after `//`).
fn find_marker(line: &str, marker: &str) -> Option<usize> {
    let mut search_from = 0;
    while let Some(pos) = line[search_from..].find(marker) {
        let abs = search_from + pos;
        let before_ok = abs == 0 || {
            let b = line.as_bytes()[abs - 1];
            b.is_ascii_whitespace() || b == b'/' || b == b'(' || b == b'"'
        };
        let after_ok = {
            let end = abs + marker.len();
            end >= line.len() || {
                let b = line.as_bytes()[end];
                b == b':' || b.is_ascii_whitespace()
            }
        };
        if before_ok && after_ok {
            return Some(abs);
        }
        search_from = abs + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_todo_fixme_note() {
        let src = "// TODO: wire this up\nfn f() {}\n// FIXME: off by one\n// NOTE: keep\n";
        let tasks = scan_tasks(src);
        assert_eq!(tasks.len(), 3);
        assert_eq!(tasks[0].kind, "TODO");
        assert_eq!(tasks[0].text, "wire this up");
        assert_eq!(tasks[0].line, 1);
        assert_eq!(tasks[1].kind, "FIXME");
        assert_eq!(tasks[1].line, 3);
        assert_eq!(tasks[2].kind, "NOTE");
        assert_eq!(tasks[2].line, 4);
    }

    #[test]
    fn no_marker_no_task() {
        assert!(scan_tasks("fn main() {}\n").is_empty());
    }

    #[test]
    fn todo_inside_identifier_ignored() {
        // `TODOne` is not a marker; `myTODO` is not a word boundary.
        let src = "let myTODO = 1;\nlet x = TODOne;\n";
        assert!(scan_tasks(src).is_empty());
    }

    #[test]
    fn marker_without_colon() {
        let tasks = scan_tasks("// TODO fix this later\n");
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].text, "fix this later");
    }

    #[test]
    fn one_task_per_line() {
        let tasks = scan_tasks("// TODO one FIXME two\n");
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].kind, "TODO");
    }

    #[test]
    fn column_is_one_based() {
        let tasks = scan_tasks("    // TODO: x\n");
        assert_eq!(tasks[0].column, 8);
    }
}
