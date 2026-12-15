//! Explorer tree + file operations (Tier 2 Stage 7, item 17).
//!
//! The Explorer used to show a flat, grouped list of the files
//! in `src/`, `forms/` and the project root (`Project::
//! tree_files`). It now shows the whole project as a recursive
//! tree — nested directories, expand/collapse, indent — and
//! can create / rename / delete files and folders in place.
//! All of that logic lives here, headless and unit-tested; the
//! app crate only renders rows and forwards clicks.
//!
//! What the tree excludes, deliberately (documented in the
//! Explorer header tooltip text and the README):
//! * hidden entries (name starts with `.`) — that covers
//!   `.git/` and editor droppings; the Git panel is the home
//!   for version-control state, not the file tree;
//! * any directory named `target` (Cargo build output, at any
//!   depth — workspace members have their own);
//! * symlinked directories are shown as leaf rows and never
//!   followed, so a link cycle cannot hang the scan.
//!
//! The scan is also bounded (depth + node caps below) so a
//! huge tree cannot stall the UI; hitting a cap truncates the
//! listing rather than erroring, and the caps are far above
//! any hand-written project.
//!
//! File operations validate before touching disk: names are
//! a single path component, the target must stay inside the
//! project root, excluded names (hidden / `target`) are
//! refused with the reason — creating one would make it
//! vanish from the tree, a silent nothing — and collisions
//! are refused naming the existing path. Delete is permanent
//! (there is no trash helper in the workspace); the app asks
//! for an explicit confirmation naming the full path first.

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Deepest directory level the scan descends into (root = 0).
pub const TREE_MAX_DEPTH: usize = 16;
/// Most nodes one scan returns, across the whole tree.
pub const TREE_MAX_NODES: usize = 10_000;

/// One node of the Explorer tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeNode {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    /// Children for directories (empty for files, symlinked
    /// dirs, and dirs past the scan caps).
    pub children: Vec<TreeNode>,
}

impl TreeNode {
    /// A designer form file (`*.form.json`) — the Explorer
    /// marks these distinctly and a click opens the designer,
    /// exactly as the flat list did.
    pub fn is_form(&self) -> bool {
        !self.is_dir && self.name.ends_with(".form.json")
    }

    /// Every file path in this subtree, depth-first.
    pub fn collect_files(&self, out: &mut Vec<PathBuf>) {
        if self.is_dir {
            for child in &self.children {
                child.collect_files(out);
            }
        } else {
            out.push(self.path.clone());
        }
    }
}

/// Is this entry name excluded from the tree? Hidden names
/// and `target` directories (see module docs). `is_dir`
/// matters only for `target`: a *file* called `target` is a
/// normal file and stays visible.
pub fn is_excluded_name(name: &str, is_dir: bool) -> bool {
    name.starts_with('.') || (is_dir && name == "target")
}

/// Scan `root` into the Explorer tree. Ordering is stable and
/// familiar: directories first (`src/` then `forms/` before
/// other directories at the root, alphabetical elsewhere),
/// then files (`Cargo.toml` first at the root, alphabetical
/// elsewhere, case-insensitive with a case-sensitive
/// tiebreak). Unreadable directories yield empty children,
/// never an error — the tree is a view, not a gate.
pub fn scan_tree(root: &Path) -> Vec<TreeNode> {
    let mut budget = TREE_MAX_NODES;
    scan_dir(root, 0, true, &mut budget)
}

fn scan_dir(dir: &Path, depth: usize, is_root: bool, budget: &mut usize) -> Vec<TreeNode> {
    let mut dirs: Vec<TreeNode> = Vec::new();
    let mut files: Vec<TreeNode> = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        if *budget == 0 {
            break;
        }
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        // `symlink_metadata` first: a symlinked directory is a
        // leaf (never followed), a real directory recurses.
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let is_real_dir = meta.is_dir();
        if is_excluded_name(&name, is_real_dir) {
            continue;
        }
        *budget -= 1;
        if is_real_dir {
            let children = if depth < TREE_MAX_DEPTH {
                scan_dir(&path, depth + 1, false, budget)
            } else {
                Vec::new()
            };
            dirs.push(TreeNode {
                path,
                name,
                is_dir: true,
                children,
            });
        } else {
            files.push(TreeNode {
                path,
                name,
                is_dir: false,
                children: Vec::new(),
            });
        }
    }
    let name_key = |n: &TreeNode| (n.name.to_lowercase(), n.name.clone());
    dirs.sort_by(|a, b| {
        let rank = |n: &TreeNode| {
            if is_root {
                match n.name.as_str() {
                    "src" => 0,
                    "forms" => 1,
                    _ => 2,
                }
            } else {
                0
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| name_key(a).cmp(&name_key(b)))
    });
    files.sort_by(|a, b| {
        let rank = |n: &TreeNode| {
            if is_root && n.name == "Cargo.toml" {
                0
            } else {
                1
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| name_key(a).cmp(&name_key(b)))
    });
    dirs.extend(files);
    dirs
}

/// One rendered Explorer row: a node plus the depth/expansion
/// facts the view needs. Produced by [`flatten_visible`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatRow {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub is_form: bool,
    /// Directory is showing its children (expanded by the
    /// user, or auto-expanded by an active filter).
    pub expanded: bool,
    pub has_children: bool,
}

/// Flatten the tree to the rows the Explorer renders.
///
/// Without a filter: root rows always, children only under
/// directories in `expanded`. With a filter (case-insensitive
/// substring of the name or the `/`-joined relative path):
/// a row shows when it matches or has a matching descendant
/// (parents are shown, auto-expanded), and a matching
/// directory shows its whole subtree. Expansion state is
/// ignored while filtering and restored when it clears.
pub fn flatten_visible(
    nodes: &[TreeNode],
    expanded: &HashSet<PathBuf>,
    filter: &str,
) -> Vec<FlatRow> {
    let filter = filter.trim().to_lowercase();
    let mut rows = Vec::new();
    for node in nodes {
        flatten_node(node, 0, "", expanded, &filter, false, &mut rows);
    }
    rows
}

fn node_matches(node: &TreeNode, rel: &str, filter: &str) -> bool {
    node.name.to_lowercase().contains(filter) || rel.to_lowercase().contains(filter)
}

fn subtree_matches(node: &TreeNode, rel: &str, filter: &str) -> bool {
    if node_matches(node, rel, filter) {
        return true;
    }
    node.children.iter().any(|child| {
        let child_rel = format!("{rel}/{}", child.name);
        subtree_matches(child, &child_rel, filter)
    })
}

fn flatten_node(
    node: &TreeNode,
    depth: usize,
    parent_rel: &str,
    expanded: &HashSet<PathBuf>,
    filter: &str,
    ancestor_matched: bool,
    rows: &mut Vec<FlatRow>,
) {
    let rel = if parent_rel.is_empty() {
        node.name.clone()
    } else {
        format!("{parent_rel}/{}", node.name)
    };
    let filtering = !filter.is_empty();
    let self_matches = filtering && node_matches(node, &rel, filter);
    if filtering && !ancestor_matched && !subtree_matches(node, &rel, filter) {
        return;
    }
    let show_children = node.is_dir
        && !node.children.is_empty()
        && if filtering {
            // Auto-expand along matching branches; a matched
            // directory (or one under a match) shows all.
            true
        } else {
            expanded.contains(&node.path)
        };
    rows.push(FlatRow {
        path: node.path.clone(),
        name: node.name.clone(),
        depth,
        is_dir: node.is_dir,
        is_form: node.is_form(),
        expanded: show_children,
        has_children: node.is_dir && !node.children.is_empty(),
    });
    if show_children {
        for child in &node.children {
            flatten_node(
                child,
                depth + 1,
                &rel,
                expanded,
                filter,
                ancestor_matched || self_matches,
                rows,
            );
        }
    }
}

/// Validate a single file/folder name typed in the Explorer.
/// Returns the trimmed name. Rejects anything that is not
/// exactly one path component, hidden names and `target`
/// (they would be excluded from the tree — creating one
/// would look like a silent nothing), and control
/// characters. `is_dir` selects the folder wording.
pub fn validate_entry_name(name: &str, is_dir: bool) -> Result<String, String> {
    let kind = if is_dir { "folder" } else { "file" };
    let name = name.trim();
    if name.is_empty() {
        return Err(format!("Give the {kind} a name."));
    }
    if name == "." || name == ".." {
        return Err(format!("{name:?} is not a {kind} name."));
    }
    if name.contains('/') || name.contains('\\') {
        return Err(format!(
            "{kind} name cannot contain a path separator — create it inside its folder instead."
        ));
    }
    if name.chars().any(|c| c.is_control()) {
        return Err(format!("{kind} name cannot contain control characters."));
    }
    if name.starts_with('.') {
        return Err(
            "Hidden names (starting with '.') are not shown in the Explorer — pick a visible name."
                .to_string(),
        );
    }
    if is_dir && name == "target" {
        return Err(
            "A folder named 'target' is Cargo build output and is hidden in the Explorer — pick another name."
                .to_string(),
        );
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err(format!("{kind} name cannot end with a space or a dot."));
    }
    Ok(name.to_string())
}

/// Lexically normalise `path` (resolving `.` / `..` without
/// touching the filesystem, so it works for paths that do
/// not exist yet) and require it to lie strictly inside
/// `root`. Returns the normalised absolute-or-rooted path.
/// This is the no-escaping-the-project check every Explorer
/// operation runs before touching disk.
pub fn validate_within_root(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let root_norm = normalise(root);
    let path_norm = normalise(path);
    if path_norm == root_norm {
        return Err("That is the project folder itself — it cannot be renamed or deleted from the Explorer.".to_string());
    }
    if !path_norm.starts_with(&root_norm) {
        return Err(format!(
            "{} is outside the project folder {} — Explorer operations stay inside the project.",
            path.display(),
            root.display()
        ));
    }
    // No component inside the project may be excluded: an
    // operation must never reach into `.git/` or `target/`
    // even if a stale path points there.
    let rel = path_norm.strip_prefix(&root_norm).unwrap_or(&path_norm);
    for component in rel.components() {
        if let Component::Normal(part) = component {
            let part = part.to_string_lossy();
            if part.starts_with('.') {
                return Err(format!(
                    "{} is inside a hidden folder — Explorer operations do not touch hidden files.",
                    path.display()
                ));
            }
            if part == "target" {
                return Err(format!(
                    "{} is inside a target/ build folder — Explorer operations do not touch build output.",
                    path.display()
                ));
            }
        }
    }
    Ok(path_norm)
}

fn normalise(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                // Pop a normal component; keep leading `..`
                // on relative paths so escapes stay visible
                // to the starts_with check.
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !out.has_root() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The parent directory a New file/folder lands in: the
/// selected directory itself, a selected file's parent, or
/// the project root when nothing (usable) is selected.
pub fn new_entry_parent(root: &Path, selected: Option<&Path>, selected_is_dir: bool) -> PathBuf {
    match selected {
        Some(path) if selected_is_dir => path.to_path_buf(),
        Some(path) => path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| root.to_path_buf()),
        None => root.to_path_buf(),
    }
}

/// Create an empty file `name` inside `parent` (which must be
/// the root or inside it). Refuses collisions — an existing
/// path is never truncated.
pub fn create_file(root: &Path, parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = validate_entry_name(name, false)?;
    let parent = validate_parent(root, parent)?;
    let path = parent.join(&name);
    validate_within_root(root, &path)?;
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(_) => Ok(path),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(format!(
            "{} already exists — pick another name.",
            path.display()
        )),
        Err(e) => Err(format!("Cannot create {}: {e}", path.display())),
    }
}

/// Create a folder `name` inside `parent`. Refuses
/// collisions, including an existing file of that name.
pub fn create_dir(root: &Path, parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = validate_entry_name(name, true)?;
    let parent = validate_parent(root, parent)?;
    let path = parent.join(&name);
    validate_within_root(root, &path)?;
    if path.exists() {
        return Err(format!(
            "{} already exists — pick another name.",
            path.display()
        ));
    }
    fs::create_dir(&path)
        .map(|()| path.clone())
        .map_err(|e| format!("Cannot create folder {}: {e}", path.display()))
}

fn validate_parent(root: &Path, parent: &Path) -> Result<PathBuf, String> {
    if normalise(parent) == normalise(root) {
        return Ok(root.to_path_buf());
    }
    let parent = validate_within_root(root, parent)?;
    if !parent.is_dir() {
        return Err(format!("{} is not a folder.", parent.display()));
    }
    Ok(parent)
}

/// Rename `path` (file or folder inside the project) to
/// `new_name` in the same parent. Returns the new path.
/// Refuses collisions and no-op renames with the reason.
pub fn rename_entry(root: &Path, path: &Path, new_name: &str) -> Result<PathBuf, String> {
    let path = validate_within_root(root, path)?;
    let is_dir = path.is_dir();
    let new_name = validate_entry_name(new_name, is_dir)?;
    let old_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if new_name == old_name {
        return Err(format!("{old_name} already has that name."));
    }
    let parent = path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| root.to_path_buf());
    let new_path = parent.join(&new_name);
    validate_within_root(root, &new_path)?;
    if new_path.exists() {
        return Err(format!(
            "{} already exists — pick another name.",
            new_path.display()
        ));
    }
    fs::rename(&path, &new_path)
        .map(|()| new_path.clone())
        .map_err(|e| format!("Cannot rename {}: {e}", path.display()))
}

/// Permanently delete `path` (file, or folder with all its
/// contents). There is no trash helper in the workspace, so
/// this is the real delete — the app confirms first, naming
/// the full path, and refuses open dirty files before that.
pub fn delete_entry(root: &Path, path: &Path) -> Result<(), String> {
    let path = validate_within_root(root, path)?;
    let meta = fs::symlink_metadata(&path)
        .map_err(|e| format!("Cannot delete {}: {e}", path.display()))?;
    let result = if meta.is_dir() {
        fs::remove_dir_all(&path)
    } else {
        fs::remove_file(&path)
    };
    result.map_err(|e| format!("Cannot delete {}: {e}", path.display()))
}

/// If `path` is `old` or inside `old`, the same path under
/// `new` — how open tabs / form paths / breakpoints follow a
/// rename. `None` when the rename does not affect `path`.
pub fn remap_path(path: &Path, old: &Path, new: &Path) -> Option<PathBuf> {
    path.strip_prefix(old).ok().map(|rest| new.join(rest))
}

/// Is `path` equal to or inside `ancestor`?
pub fn path_within(path: &Path, ancestor: &Path) -> bool {
    path == ancestor || path.starts_with(ancestor)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rustide-explorer-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names(nodes: &[TreeNode]) -> Vec<&str> {
        nodes.iter().map(|n| n.name.as_str()).collect()
    }

    #[test]
    fn scan_tree_nested_order_and_exclusions() {
        let root = temp_dir("scan");
        fs::create_dir_all(root.join("src/nested/deep")).unwrap();
        fs::create_dir_all(root.join("forms")).unwrap();
        fs::create_dir_all(root.join("assets/icons")).unwrap();
        fs::create_dir_all(root.join("target/debug")).unwrap();
        fs::create_dir_all(root.join(".git/objects")).unwrap();
        fs::create_dir_all(root.join("src/target")).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\n").unwrap();
        fs::write(root.join("README.md"), "# x\n").unwrap();
        fs::write(root.join(".hidden"), "x").unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(root.join("src/nested/deep/mod.rs"), "\n").unwrap();
        fs::write(root.join("src/target/junk.rs"), "\n").unwrap();
        fs::write(root.join("forms/FMain.form.json"), "{}\n").unwrap();
        fs::write(root.join("assets/icons/app.png"), "png").unwrap();
        fs::write(root.join("target/debug/app"), "bin").unwrap();

        let tree = scan_tree(&root);
        // Dirs first (src, forms, then alphabetical), then
        // files with Cargo.toml first. No target/, no .git/,
        // no hidden file.
        assert_eq!(
            names(&tree),
            ["src", "forms", "assets", "Cargo.toml", "README.md"]
        );
        let src = &tree[0];
        assert_eq!(names(&src.children), ["nested", "main.rs"]);
        let deep = &src.children[0].children[0];
        assert_eq!(deep.name, "deep");
        assert_eq!(names(&deep.children), ["mod.rs"]);
        assert!(tree[1].children[0].is_form());
        assert!(!tree[3].is_form());
        let mut files = Vec::new();
        for node in &tree {
            node.collect_files(&mut files);
        }
        assert_eq!(files.len(), 6);
        assert!(files
            .iter()
            .all(|p| !p.to_string_lossy().contains("target")));
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn scan_tree_never_follows_symlinked_dirs() {
        let root = temp_dir("symlink");
        fs::create_dir_all(root.join("real")).unwrap();
        fs::write(root.join("real/a.rs"), "\n").unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        // A cycle back to the root must not hang the scan.
        std::os::unix::fs::symlink(&root, root.join("real/up")).unwrap();
        let tree = scan_tree(&root);
        let link = tree.iter().find(|n| n.name == "link").unwrap();
        assert!(!link.is_dir, "symlinked dir is a leaf row");
        assert!(link.children.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn flatten_expand_collapse_and_filter() {
        let root = temp_dir("flatten");
        fs::create_dir_all(root.join("src/nested")).unwrap();
        fs::create_dir_all(root.join("forms")).unwrap();
        fs::write(root.join("src/main.rs"), "\n").unwrap();
        fs::write(root.join("src/nested/util.rs"), "\n").unwrap();
        fs::write(root.join("forms/FMain.form.json"), "{}\n").unwrap();
        fs::write(root.join("Cargo.toml"), "\n").unwrap();
        let tree = scan_tree(&root);

        // Collapsed: root rows only.
        let rows = flatten_visible(&tree, &HashSet::new(), "");
        assert_eq!(
            rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["src", "forms", "Cargo.toml"]
        );
        assert!(rows[0].has_children && !rows[0].expanded);

        // Expanded src only: nested shows, its child does not.
        let mut expanded = HashSet::new();
        expanded.insert(root.join("src"));
        let rows = flatten_visible(&tree, &expanded, "");
        assert_eq!(
            rows.iter()
                .map(|r| (r.name.as_str(), r.depth))
                .collect::<Vec<_>>(),
            [
                ("src", 0),
                ("nested", 1),
                ("main.rs", 1),
                ("forms", 0),
                ("Cargo.toml", 0)
            ]
        );

        // Filter matches a deep file: parents shown,
        // auto-expanded, unrelated branches hidden.
        let rows = flatten_visible(&tree, &HashSet::new(), "UTIL");
        assert_eq!(
            rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["src", "nested", "util.rs"]
        );
        assert!(rows[0].expanded && rows[1].expanded);

        // Filter matches a directory: whole subtree shows.
        let rows = flatten_visible(&tree, &HashSet::new(), "forms");
        assert_eq!(
            rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["forms", "FMain.form.json"]
        );
        assert!(rows[1].is_form);

        // Filter matches by relative path.
        let rows = flatten_visible(&tree, &HashSet::new(), "nested/util");
        assert_eq!(
            rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["src", "nested", "util.rs"]
        );

        // No match: no rows (the view shows its empty line).
        assert!(flatten_visible(&tree, &expanded, "zzz").is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn validate_entry_name_cases() {
        assert_eq!(
            validate_entry_name(" notes.rs ", false).unwrap(),
            "notes.rs"
        );
        assert_eq!(validate_entry_name("my folder", true).unwrap(), "my folder");
        assert_eq!(validate_entry_name("target", false).unwrap(), "target");
        for bad in [
            "",
            "  ",
            ".",
            "..",
            "a/b",
            "a\\b",
            ".hidden",
            "name.",
            "na\u{7}me",
        ] {
            assert!(validate_entry_name(bad, false).is_err(), "{bad:?} file");
            assert!(validate_entry_name(bad, true).is_err(), "{bad:?} folder");
        }
        assert!(validate_entry_name("target", true).is_err());
    }

    #[test]
    fn validate_within_root_refuses_escapes_and_excluded() {
        let root = Path::new("/proj/app");
        assert_eq!(
            validate_within_root(root, Path::new("/proj/app/src/main.rs")).unwrap(),
            Path::new("/proj/app/src/main.rs")
        );
        assert_eq!(
            validate_within_root(root, Path::new("/proj/app/src/../Cargo.toml")).unwrap(),
            Path::new("/proj/app/Cargo.toml")
        );
        for bad in [
            "/proj/app",
            "/proj",
            "/proj/app/../secret.txt",
            "/etc/passwd",
            "/proj/app/.git/config",
            "/proj/app/target/debug/app",
            "/proj/application/evil.rs",
        ] {
            assert!(
                validate_within_root(root, Path::new(bad)).is_err(),
                "{bad} must be refused"
            );
        }
    }

    #[test]
    fn create_rename_delete_round_trip_and_collisions() {
        let root = temp_dir("ops");
        fs::create_dir_all(root.join("src")).unwrap();
        let file = create_file(&root, &root.join("src"), "notes.rs").unwrap();
        assert!(file.exists());
        // Collision never truncates.
        fs::write(&file, "keep me").unwrap();
        assert!(create_file(&root, &root.join("src"), "notes.rs").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "keep me");
        let dir = create_dir(&root, &root, "assets").unwrap();
        assert!(dir.is_dir());
        assert!(create_dir(&root, &root, "assets").is_err());
        assert!(create_file(&root, &root, "assets").is_err());
        // Outside / excluded parents refused.
        assert!(create_file(&root, Path::new("/tmp"), "x.rs").is_err());
        assert!(create_dir(&root, &root, "target").is_err());
        assert!(create_file(&root, &root, "../escape.rs").is_err());

        let renamed = rename_entry(&root, &file, "renamed.rs").unwrap();
        assert_eq!(renamed, root.join("src/renamed.rs"));
        assert_eq!(fs::read_to_string(&renamed).unwrap(), "keep me");
        assert!(
            rename_entry(&root, &renamed, "renamed.rs").is_err(),
            "no-op"
        );
        let other = create_file(&root, &root.join("src"), "other.rs").unwrap();
        assert!(
            rename_entry(&root, &other, "renamed.rs").is_err(),
            "collision"
        );
        assert!(
            rename_entry(&root, &root, "newroot").is_err(),
            "root itself"
        );

        delete_entry(&root, &renamed).unwrap();
        assert!(!renamed.exists());
        // Folder delete removes contents.
        fs::write(dir.join("inner.txt"), "x").unwrap();
        delete_entry(&root, &dir).unwrap();
        assert!(!dir.exists());
        assert!(delete_entry(&root, &root).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn remap_and_parent_helpers() {
        let old = Path::new("/p/src");
        let new = Path::new("/p/code");
        assert_eq!(
            remap_path(Path::new("/p/src/a/b.rs"), old, new),
            Some(PathBuf::from("/p/code/a/b.rs"))
        );
        assert_eq!(remap_path(old, old, new), Some(new.to_path_buf()));
        assert_eq!(
            remap_path(Path::new("/p/forms/F.form.json"), old, new),
            None
        );
        assert!(path_within(Path::new("/p/src/a.rs"), old));
        assert!(!path_within(Path::new("/p/srcx/a.rs"), old));

        let root = Path::new("/p");
        assert_eq!(new_entry_parent(root, None, false), root);
        assert_eq!(
            new_entry_parent(root, Some(Path::new("/p/src")), true),
            Path::new("/p/src")
        );
        assert_eq!(
            new_entry_parent(root, Some(Path::new("/p/src/main.rs")), false),
            Path::new("/p/src")
        );
    }
}
