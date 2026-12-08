//! Breakpoints: file + line pairs the user sets in the code editor.
//! Serialised into the project as `rustide-breakpoints.json` (v1
//! keeps them in a sidecar file, not inside source).

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// One breakpoint: a file (as stored, usually relative to the project)
/// and a 1-based line.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Breakpoint {
    pub file: String,
    pub line: usize,
}

/// The project's breakpoint set.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Breakpoints {
    #[serde(default)]
    pub items: BTreeSet<Breakpoint>,
}

impl Breakpoints {
    pub fn new() -> Self {
        Self::default()
    }

    /// Toggle: add when absent, remove when present. Returns true when
    /// the breakpoint is now set.
    pub fn toggle(&mut self, file: &str, line: usize) -> bool {
        let bp = Breakpoint {
            file: file.to_string(),
            line,
        };
        if self.items.remove(&bp) {
            false
        } else {
            self.items.insert(bp);
            true
        }
    }

    pub fn add(&mut self, file: &str, line: usize) -> bool {
        self.items.insert(Breakpoint {
            file: file.to_string(),
            line,
        })
    }

    pub fn remove(&mut self, file: &str, line: usize) -> bool {
        self.items.remove(&Breakpoint {
            file: file.to_string(),
            line,
        })
    }

    pub fn has(&self, file: &str, line: usize) -> bool {
        self.items.contains(&Breakpoint {
            file: file.to_string(),
            line,
        })
    }

    pub fn for_file(&self, file: &str) -> Vec<usize> {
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

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// Sidecar path inside the project dir.
    pub fn sidecar_path(project_dir: &Path) -> PathBuf {
        project_dir.join("rustide-breakpoints.json")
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
            .map_err(|e| format!("cannot serialise breakpoints: {e}"))?;
        std::fs::write(&path, json).map_err(|e| format!("cannot write {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_adds_then_removes() {
        let mut bps = Breakpoints::new();
        assert!(bps.toggle("src/main.rs", 10));
        assert!(bps.has("src/main.rs", 10));
        assert!(!bps.toggle("src/main.rs", 10));
        assert!(!bps.has("src/main.rs", 10));
    }

    #[test]
    fn add_is_idempotent() {
        let mut bps = Breakpoints::new();
        assert!(bps.add("src/main.rs", 5));
        assert!(!bps.add("src/main.rs", 5));
        assert_eq!(bps.len(), 1);
    }

    #[test]
    fn remove_missing_is_false() {
        let mut bps = Breakpoints::new();
        assert!(!bps.remove("src/main.rs", 99));
    }

    #[test]
    fn for_file_filters() {
        let mut bps = Breakpoints::new();
        bps.add("src/main.rs", 3);
        bps.add("src/main.rs", 1);
        bps.add("src/lib.rs", 2);
        assert_eq!(bps.for_file("src/main.rs"), vec![1, 3]);
        assert_eq!(bps.for_file("src/lib.rs"), vec![2]);
    }

    #[test]
    fn json_round_trip() {
        let mut bps = Breakpoints::new();
        bps.add("src/main.rs", 7);
        let json = bps.to_json().unwrap();
        let back = Breakpoints::from_json(&json).unwrap();
        assert_eq!(back.len(), 1);
        assert!(back.has("src/main.rs", 7));
    }

    #[test]
    fn load_missing_is_empty() {
        let dir = std::env::temp_dir().join("rustide-bp-missing");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        assert!(Breakpoints::load(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_and_load_sidecar() {
        let dir = std::env::temp_dir().join(format!("rustide-bp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let mut bps = Breakpoints::new();
        bps.add("src/main.rs", 12);
        bps.save(&dir).unwrap();
        let loaded = Breakpoints::load(&dir);
        assert!(loaded.has("src/main.rs", 12));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
