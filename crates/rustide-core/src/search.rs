//! Find/replace + project-wide search (Tier 2 Stage 8,
//! item 18). Pure logic, headless and unit-tested; the app
//! crate only renders the Find bar / Search tab and forwards
//! clicks.
//!
//! Project search walks the same tree the Explorer shows:
//! hidden entries (`.git/`, dotfiles) and any `target/`
//! directory are excluded ([`crate::explorer::is_excluded_name`]),
//! symlinked directories are never followed. Guards so a huge
//! or binary tree cannot stall or flood the UI: files over
//! [`SEARCH_MAX_FILE_BYTES`] are skipped, files with a NUL byte
//! near the start or invalid UTF-8 are treated as binary and
//! skipped, and the hit list is capped at
//! [`SEARCH_MAX_HITS`] with the truncation reported, never
//! silent. Skipped files are counted in the report so the UI
//! can say exactly what was not searched.
//!
//! Replace-in-project is deliberately two-step in the UI
//! (preview counts, then an explicit confirm) and the apply
//! here re-reads every file, re-checks the guards, and reports
//! the actual per-file replacement count — a file that changed
//! since the preview simply yields its new count, and a file
//! the caller marks dirty (unsaved editor buffer) is skipped
//! and reported, never overwritten from disk underneath the
//! buffer.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::explorer::is_excluded_name;
use crate::setup::{find_matches_opts, FindMatch};

/// Largest file project search reads (1 MiB). Bigger files are
/// counted as skipped, not searched.
pub const SEARCH_MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Most hits one project search returns; `truncated` in the
/// report says when the cap cut the list.
pub const SEARCH_MAX_HITS: usize = 1000;
/// Most files one project search opens.
pub const SEARCH_MAX_FILES: usize = 5000;
/// Deepest directory level the search descends into (root = 0),
/// matching the Explorer tree cap.
pub const SEARCH_MAX_DEPTH: usize = 16;

/// Replace the single match `m` in `text` with `replacement`.
/// `m` is a [`FindMatch`] (0-based line/column in chars) from
/// [`find_matches_opts`] on this same text. Returns `None`
/// when the match no longer fits the text (stale match), so a
/// caller can say so instead of corrupting the buffer.
pub fn replace_one(text: &str, m: FindMatch, replacement: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    // Char index of the match start: walk lines/columns.
    let mut line = 0usize;
    let mut column = 0usize;
    let mut start = None;
    for (i, &c) in chars.iter().enumerate() {
        if line == m.line && column == m.column {
            start = Some(i);
            break;
        }
        if c == '\n' {
            line += 1;
            column = 0;
        } else {
            column += 1;
        }
    }
    let start = start?;
    let end = start + m.len_chars;
    if end > chars.len() {
        return None;
    }
    let mut out: String = chars[..start].iter().collect();
    out.push_str(replacement);
    out.extend(&chars[end..]);
    Some(out)
}

/// Replace every match of `query` in `text`. Returns the new
/// text and how many replacements were made (0 = text
/// unchanged). The replacement is literal — no `$1` group
/// expansion; the Find bar is a plain-text search, stated in
/// the UI.
pub fn replace_all(
    text: &str,
    query: &str,
    replacement: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> (String, usize) {
    let matches = find_matches_opts(text, query, case_sensitive, whole_word);
    if matches.is_empty() {
        return (text.to_string(), 0);
    }
    // Splice from the last match backwards so earlier match
    // positions stay valid while the text changes length.
    let mut out = text.to_string();
    for m in matches.iter().rev() {
        if let Some(next) = replace_one(&out, *m, replacement) {
            out = next;
        }
    }
    (out, matches.len())
}

/// One project-search hit: file (absolute), 1-based line and
/// char column, and the trimmed line preview (truncated for
/// display, the full line stays in the file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub preview: String,
}

/// What one project search found and what it skipped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchReport {
    pub hits: Vec<SearchHit>,
    /// Files actually read and searched.
    pub files_searched: usize,
    /// Files skipped by the size/binary guards.
    pub files_skipped: usize,
    /// The hit or file cap cut the search short.
    pub truncated: bool,
}

impl SearchReport {
    /// Hits grouped per file, in hit order: (path, count).
    /// The replace preview shows exactly this.
    pub fn per_file_counts(&self) -> Vec<(PathBuf, usize)> {
        let mut out: Vec<(PathBuf, usize)> = Vec::new();
        for hit in &self.hits {
            match out.iter_mut().find(|(p, _)| *p == hit.path) {
                Some((_, n)) => *n += 1,
                None => out.push((hit.path.clone(), 1)),
            }
        }
        out
    }
}

/// Is this byte slice binary-looking? A NUL in the first
/// 8 KiB is the classic test (git uses the same idea).
fn looks_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8192).any(|&b| b == 0)
}

/// Read one candidate file for searching. `None` = skipped by
/// a guard (too big, binary, not UTF-8, unreadable).
fn read_searchable(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > SEARCH_MAX_FILE_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if looks_binary(&bytes) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Search every text file under `root` for `query` (plain
/// text, same matcher as the Find bar). Empty query searches
/// nothing and reports zeroes.
pub fn search_project(
    root: &Path,
    query: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> SearchReport {
    let mut report = SearchReport::default();
    if query.is_empty() {
        return report;
    }
    fn walk(
        dir: &Path,
        depth: usize,
        query: &str,
        case_sensitive: bool,
        whole_word: bool,
        report: &mut SearchReport,
    ) {
        if depth > SEARCH_MAX_DEPTH || report.truncated {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.path());
        for entry in entries {
            if report.truncated {
                return;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                // Symlinked dirs report is_dir via metadata in
                // some paths; file_type() does not follow the
                // link, so a symlink is neither dir nor file
                // here and is skipped entirely — never followed,
                // exactly like the Explorer.
                if !is_excluded_name(&name, true) {
                    walk(&path, depth + 1, query, case_sensitive, whole_word, report);
                }
            } else if file_type.is_file() {
                if is_excluded_name(&name, false) {
                    continue;
                }
                if report.files_searched + report.files_skipped >= SEARCH_MAX_FILES {
                    report.truncated = true;
                    return;
                }
                let Some(text) = read_searchable(&path) else {
                    report.files_skipped += 1;
                    continue;
                };
                report.files_searched += 1;
                let lines: Vec<&str> = text.lines().collect();
                for m in find_matches_opts(&text, query, case_sensitive, whole_word) {
                    if report.hits.len() >= SEARCH_MAX_HITS {
                        report.truncated = true;
                        return;
                    }
                    let preview = lines
                        .get(m.line)
                        .map(|l| {
                            let trimmed = l.trim();
                            if trimmed.chars().count() > 160 {
                                let cut: String = trimmed.chars().take(160).collect();
                                format!("{cut}…")
                            } else {
                                trimmed.to_string()
                            }
                        })
                        .unwrap_or_default();
                    report.hits.push(SearchHit {
                        path: path.clone(),
                        line: m.line + 1,
                        column: m.column + 1,
                        preview,
                    });
                }
            }
        }
    }
    walk(root, 0, query, case_sensitive, whole_word, &mut report);
    report
}

/// What replace-in-project did to one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplaceOutcome {
    /// Replacements written to disk.
    Replaced(usize),
    /// Caller marked the file dirty (unsaved buffer): left
    /// untouched so the buffer is never clobbered.
    SkippedDirty,
    /// A guard refused it on re-read (grew/binary/vanished),
    /// or the write failed; the reason is shown to the user.
    Failed(String),
}

/// Apply a confirmed replace-in-project: for each distinct
/// file in `report`, re-read it, replace, and write it back.
/// Files in `dirty` (absolute paths with unsaved editor
/// buffers) are skipped and reported. Returns one outcome per
/// file, in preview order. Files whose matches vanished since
/// the preview report `Replaced(0)` and are not rewritten.
pub fn apply_project_replace(
    report: &SearchReport,
    query: &str,
    replacement: &str,
    case_sensitive: bool,
    whole_word: bool,
    dirty: &HashSet<PathBuf>,
) -> Vec<(PathBuf, ReplaceOutcome)> {
    let mut out = Vec::new();
    for (path, _preview_count) in report.per_file_counts() {
        if dirty.contains(&path) {
            out.push((path, ReplaceOutcome::SkippedDirty));
            continue;
        }
        let Some(text) = read_searchable(&path) else {
            out.push((
                path,
                ReplaceOutcome::Failed(
                    "no longer a readable text file under the size cap".to_string(),
                ),
            ));
            continue;
        };
        let (new_text, count) = replace_all(&text, query, replacement, case_sensitive, whole_word);
        if count == 0 {
            out.push((path, ReplaceOutcome::Replaced(0)));
            continue;
        }
        match fs::write(&path, new_text) {
            Ok(()) => out.push((path, ReplaceOutcome::Replaced(count))),
            Err(e) => out.push((path, ReplaceOutcome::Failed(e.to_string()))),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustide-search-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn replace_one_and_all() {
        let text = "fn main() { main(); }\n";
        let matches = find_matches_opts(text, "main", true, true);
        assert_eq!(matches.len(), 2);
        let one = replace_one(text, matches[0], "start").unwrap();
        assert_eq!(one, "fn start() { main(); }\n");
        let (all, n) = replace_all(text, "main", "start", true, true);
        assert_eq!(n, 2);
        assert_eq!(all, "fn start() { start(); }\n");
        // No match: unchanged, count 0. Empty replacement deletes.
        assert_eq!(replace_all(text, "zzz", "x", true, false), (text.into(), 0));
        assert_eq!(replace_all("a main b", "main", "", true, true).0, "a  b");
        // Case-insensitive + whole word together.
        let (out, n) = replace_all("Main domain MAIN", "main", "x", false, true);
        assert_eq!((out.as_str(), n), ("x domain x", 2));
        // Stale match past the end refuses instead of panicking.
        assert!(replace_one(
            "short",
            FindMatch {
                line: 9,
                column: 0,
                len_chars: 2
            },
            "x"
        )
        .is_none());
    }

    #[test]
    fn search_project_respects_exclusions_and_guards() {
        let root = temp_dir("walk");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("target/debug")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join("src/main.rs"), "fn main() { needle(); }\n").unwrap();
        fs::write(root.join("src/lib.rs"), "// needle\n// needle again\n").unwrap();
        fs::write(root.join("target/debug/gen.rs"), "needle\n").unwrap();
        fs::write(root.join(".git/config"), "needle\n").unwrap();
        fs::write(root.join(".hidden"), "needle\n").unwrap();
        fs::write(root.join("bin.dat"), b"nee\0dle needle").unwrap();
        fs::write(root.join("notes.txt"), "no match here\n").unwrap();

        let report = search_project(&root, "needle", true, false);
        assert_eq!(report.hits.len(), 3, "{report:?}");
        assert_eq!(report.files_searched, 3, "main.rs, lib.rs, notes.txt");
        assert_eq!(report.files_skipped, 1, "the binary file");
        assert!(!report.truncated);
        assert_eq!(report.hits[0].line, 1);
        assert_eq!(report.hits[0].preview, "// needle");
        assert!(report.hits[2].preview.contains("needle()"));
        assert_eq!(
            report.per_file_counts(),
            vec![(root.join("src/lib.rs"), 2), (root.join("src/main.rs"), 1),]
        );
        // Empty query: nothing searched, nothing claimed.
        assert_eq!(
            search_project(&root, "", true, false),
            SearchReport::default()
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_project_replace_skips_dirty_and_reports_counts() {
        let root = temp_dir("replace");
        fs::create_dir_all(root.join("src")).unwrap();
        let a = root.join("src/a.rs");
        let b = root.join("src/b.rs");
        fs::write(&a, "needle needle\n").unwrap();
        fs::write(&b, "needle\n").unwrap();
        let report = search_project(&root, "needle", true, false);
        assert_eq!(report.hits.len(), 3);

        let dirty: HashSet<PathBuf> = [b.clone()].into_iter().collect();
        let outcomes = apply_project_replace(&report, "needle", "pin", true, false, &dirty);
        assert_eq!(
            outcomes,
            vec![
                (a.clone(), ReplaceOutcome::Replaced(2)),
                (b.clone(), ReplaceOutcome::SkippedDirty),
            ]
        );
        assert_eq!(fs::read_to_string(&a).unwrap(), "pin pin\n");
        assert_eq!(
            fs::read_to_string(&b).unwrap(),
            "needle\n",
            "dirty file untouched"
        );
        let _ = fs::remove_dir_all(&root);
    }
}
