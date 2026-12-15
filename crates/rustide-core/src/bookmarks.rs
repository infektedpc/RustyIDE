//! Bookmarks: file + line markers the user drops in the code
//! editor (Tier 2 Stage 8, item 18). Serialised into the
//! project as `rustide-bookmarks.json`, the same sidecar
//! pattern as breakpoints (`rustide-breakpoints.json`).
//!
//! Each bookmark also remembers the trimmed text of its line
//! (`preview`, serde-default so a hand-written or older file
//! without it still loads). That is the stale-line handling:
//! when the file has been edited since the bookmark was set,
//! [`Bookmarks::relocate`] finds the nearest line whose
//! trimmed text still matches the preview and the jump lands
//! there (the stored line is updated, so it self-heals); when
//! no line matches any more the bookmark is *stale* — the jump
//! still goes to the stored line (clamped to the file) and
//! the caller says so, never a silent nothing.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// One bookmark: a file (usually relative to the project), a
/// 1-based line, and the trimmed line text when it was set.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Bookmark {
    pub file: String,
    pub line: usize,
    #[serde(default)]
    pub preview: String,
}

/// The project's bookmark set.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Bookmarks {
    #[serde(default)]
    pub items: BTreeSet<Bookmark>,
}

/// Where a bookmark lands in the file's current text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relocated {
    /// The preview text is on the stored line (or there is no
    /// preview to check): jump to `line` (1-based).
    Exact(usize),
    /// The preview text moved: jump to its new 1-based line.
    Moved(usize),
    /// The preview text is gone: jump to the stored line
    /// clamped into the file, and tell the user it is stale.
    Stale(usize),
}

impl Relocated {
    pub fn line(self) -> usize {
        match self {
            Relocated::Exact(l) | Relocated::Moved(l) | Relocated::Stale(l) => l,
        }
    }
}

impl Bookmarks {
    pub fn new() -> Self {
        Self::default()
    }

    /// Toggle: add when absent, remove when present (matched
    /// by file + line; the preview is refreshed on add).
    /// Returns true when the bookmark is now set.
    pub fn toggle(&mut self, file: &str, line: usize, preview: &str) -> bool {
        if self.remove(file, line) {
            false
        } else {
            self.items.insert(Bookmark {
                file: file.to_string(),
                line,
                preview: preview.trim().chars().take(120).collect(),
            });
            true
        }
    }

    pub fn remove(&mut self, file: &str, line: usize) -> bool {
        let before = self.items.len();
        self.items.retain(|b| !(b.file == file && b.line == line));
        self.items.len() != before
    }

    pub fn has(&self, file: &str, line: usize) -> bool {
        self.items.iter().any(|b| b.file == file && b.line == line)
    }

    /// Sorted bookmark lines for one file (gutter markers).
    pub fn lines_for_file(&self, file: &str) -> Vec<usize> {
        self.items
            .iter()
            .filter(|b| b.file == file)
            .map(|b| b.line)
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// The next bookmark after (`file`, `line`) in sorted
    /// order, wrapping to the first. `None` when empty. The
    /// current position itself is skipped, so F2 always moves.
    pub fn next(&self, file: &str, line: usize) -> Option<Bookmark> {
        self.items
            .iter()
            .find(|b| (b.file.as_str(), b.line) > (file, line))
            .or_else(|| self.items.iter().next())
            .cloned()
    }

    /// The previous bookmark before (`file`, `line`), wrapping
    /// to the last. `None` when empty.
    pub fn previous(&self, file: &str, line: usize) -> Option<Bookmark> {
        self.items
            .iter()
            .rev()
            .find(|b| (b.file.as_str(), b.line) < (file, line))
            .or_else(|| self.items.iter().next_back())
            .cloned()
    }

    /// Resolve `bookmark` against its file's current `text`
    /// (see module docs). Pure; the caller updates the stored
    /// line on [`Relocated::Moved`] so the set self-heals.
    pub fn relocate(bookmark: &Bookmark, text: &str) -> Relocated {
        let lines: Vec<&str> = text.lines().collect();
        let last = lines.len().max(1);
        let stored = bookmark.line.clamp(1, last);
        if bookmark.preview.is_empty() {
            return Relocated::Exact(stored);
        }
        let matches = |idx: usize| lines.get(idx).is_some_and(|l| l.trim() == bookmark.preview);
        if matches(stored - 1) && bookmark.line <= last {
            return Relocated::Exact(bookmark.line);
        }
        // Nearest line with the same trimmed text (ties go to
        // the earlier line, deterministically).
        let mut best: Option<(usize, usize)> = None; // (distance, line)
        for (idx, l) in lines.iter().enumerate() {
            if l.trim() == bookmark.preview {
                let line = idx + 1;
                let dist = line.abs_diff(bookmark.line);
                if best.is_none_or(|(d, _)| dist < d) {
                    best = Some((dist, line));
                }
            }
        }
        match best {
            Some((_, line)) => Relocated::Moved(line),
            None => Relocated::Stale(stored),
        }
    }

    /// Move a stored bookmark to a new line (self-heal after
    /// [`Relocated::Moved`]), keeping its preview.
    pub fn move_to(&mut self, file: &str, old_line: usize, new_line: usize) {
        if old_line == new_line {
            return;
        }
        if let Some(b) = self
            .items
            .iter()
            .find(|b| b.file == file && b.line == old_line)
            .cloned()
        {
            self.remove(file, old_line);
            self.items.insert(Bookmark {
                line: new_line,
                ..b
            });
        }
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// Sidecar path inside the project dir.
    pub fn sidecar_path(project_dir: &Path) -> PathBuf {
        project_dir.join("rustide-bookmarks.json")
    }

    pub fn load(project_dir: &Path) -> Self {
        let path = Self::sidecar_path(project_dir);
        match std::fs::read_to_string(&path) {
            Ok(json) => Self::from_json(&json).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, project_dir: &Path) -> Result<(), String> {
        let path = Self::sidecar_path(project_dir);
        let json = self
            .to_json()
            .map_err(|e| format!("cannot serialise bookmarks: {e}"))?;
        std::fs::write(&path, json).map_err(|e| format!("cannot write {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_next_previous_wrap() {
        let mut marks = Bookmarks::new();
        assert!(marks.toggle("src/main.rs", 10, "  fn main() {"));
        assert!(marks.toggle("src/lib.rs", 3, "pub fn x() {}"));
        assert!(marks.has("src/main.rs", 10));
        assert_eq!(marks.lines_for_file("src/main.rs"), vec![10]);
        // Sorted by file then line: lib.rs:3, main.rs:10.
        assert_eq!(marks.next("src/lib.rs", 3).unwrap().line, 10);
        assert_eq!(
            marks.next("src/main.rs", 10).unwrap().file,
            "src/lib.rs",
            "wraps"
        );
        assert_eq!(marks.previous("src/lib.rs", 3).unwrap().line, 10);
        assert_eq!(marks.previous("src/main.rs", 10).unwrap().line, 3);
        // Toggle off.
        assert!(!marks.toggle("src/main.rs", 10, "fn main() {"));
        assert!(!marks.has("src/main.rs", 10));
        assert_eq!(marks.len(), 1);
        assert!(Bookmarks::new().next("a.rs", 1).is_none());
    }

    #[test]
    fn relocate_exact_moved_stale() {
        let mark = Bookmark {
            file: "src/main.rs".into(),
            line: 2,
            preview: "let x = 1;".into(),
        };
        assert_eq!(
            Bookmarks::relocate(&mark, "fn a() {\n    let x = 1;\n}\n"),
            Relocated::Exact(2)
        );
        // Two lines inserted above: the preview moved to line 4.
        assert_eq!(
            Bookmarks::relocate(&mark, "// a\n// b\nfn a() {\n    let x = 1;\n}\n"),
            Relocated::Moved(4)
        );
        // Preview gone entirely: stale, stored line clamped.
        assert_eq!(
            Bookmarks::relocate(&mark, "fn a() {}\n"),
            Relocated::Stale(1)
        );
        // No preview (older file): stored line trusted.
        let bare = Bookmark {
            preview: String::new(),
            ..mark.clone()
        };
        assert_eq!(Bookmarks::relocate(&bare, "a\nb\nc\n"), Relocated::Exact(2));
    }

    #[test]
    fn json_round_trip_and_serde_default_preview() {
        let mut marks = Bookmarks::new();
        marks.toggle("src/main.rs", 7, "fn main() {");
        let back = Bookmarks::from_json(&marks.to_json().unwrap()).unwrap();
        assert!(back.has("src/main.rs", 7));
        // A file without the preview field still loads.
        let old = r#"{"items":[{"file":"src/main.rs","line":7}]}"#;
        let back = Bookmarks::from_json(old).unwrap();
        assert!(back.has("src/main.rs", 7));
        assert_eq!(back.items.iter().next().unwrap().preview, "");
        // Empty object loads empty (serde-default items).
        assert!(Bookmarks::from_json("{}").unwrap().is_empty());
    }

    #[test]
    fn save_and_load_sidecar() {
        let dir = std::env::temp_dir().join(format!("rustide-bookmarks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(Bookmarks::load(&dir).is_empty());
        let mut marks = Bookmarks::new();
        marks.toggle("src/main.rs", 12, "fn main() {");
        marks.save(&dir).unwrap();
        assert!(Bookmarks::load(&dir).has("src/main.rs", 12));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
