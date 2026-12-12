//! Git panel backend (backlog round 3): status, stage, unstage
//! and commit for the open project.
//!
//! Backend choice: shell out to the user's `git` binary. It
//! always matches the git the user has (config, hooks, signing,
//! credential helpers), it is installed on any dev box, and it
//! adds no dependencies — `git2` would pull libgit2 C deps into
//! a workspace that builds clean today, and `gix` is a large
//! dependency for four operations. The cost is needing `git`
//! installed; when it is missing the panel says how to install
//! it and the IDE keeps working (same graceful shape as
//! rust-analyzer and gdb).
//!
//! Status comes from `git status --porcelain=v1 -z
//! --untracked-files=all`: the `-z` form is NUL-separated with
//! no path quoting, so paths with spaces or non-ASCII survive
//! intact, and a rename/copy carries its original path as the
//! following NUL field. Every operation first resolves the
//! repository root (`rev-parse --show-toplevel`) and runs
//! there, so a project opened in a subdirectory of a repo
//! still gets root-relative paths that resolve back to real
//! files. Nothing here blocks on the network: status, stage,
//! unstage and commit are all local. Push/pull are not in this
//! round.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::project::git_branch;

/// One changed path from `git status --porcelain=v1`: the
/// two-letter XY code split into its index (staged) and
/// worktree (unstaged) halves, plus the original path for a
/// rename/copy. `path` is relative to the repository root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitEntry {
    pub path: String,
    pub orig_path: Option<String>,
    /// X: index vs HEAD (`' '` = no staged change, `'?'` =
    /// untracked, otherwise M/A/D/R/C/U…).
    pub index: char,
    /// Y: worktree vs index (`' '` = no unstaged change).
    pub worktree: char,
}

impl GitEntry {
    pub fn is_untracked(&self) -> bool {
        self.index == '?' && self.worktree == '?'
    }

    /// Has a staged change (shown in the Staged list). An entry
    /// can be staged and unstaged at once (`MM`): it then
    /// appears in both lists, like VS Code.
    pub fn is_staged(&self) -> bool {
        !self.is_untracked() && self.index != ' ' && self.index != '?'
    }

    pub fn is_unstaged(&self) -> bool {
        !self.is_untracked() && self.worktree != ' '
    }

    /// Paths an unstage must name: a staged rename only fully
    /// unstages when both the new and the original path are
    /// restored.
    pub fn unstage_paths(&self) -> Vec<String> {
        let mut paths = vec![self.path.clone()];
        if let Some(orig) = &self.orig_path {
            paths.push(orig.clone());
        }
        paths
    }
}

/// A snapshot of one repository: its root, the checked-out
/// branch (from `.git/HEAD`, via [`git_branch`]), and every
/// changed path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatus {
    pub root: PathBuf,
    pub branch: Option<String>,
    pub entries: Vec<GitEntry>,
}

impl GitStatus {
    pub fn staged(&self) -> Vec<&GitEntry> {
        self.entries.iter().filter(|e| e.is_staged()).collect()
    }

    pub fn unstaged(&self) -> Vec<&GitEntry> {
        self.entries.iter().filter(|e| e.is_unstaged()).collect()
    }

    pub fn untracked(&self) -> Vec<&GitEntry> {
        self.entries.iter().filter(|e| e.is_untracked()).collect()
    }

    pub fn is_clean(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Why a git operation did not happen. The panel turns each
/// variant into one plain line; nothing here is a crash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// No `git` binary on this machine.
    GitMissing,
    /// The project folder is not inside a git work tree.
    NotARepo,
    /// git ran and failed; carries its stderr (trimmed).
    Failed(String),
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitError::GitMissing => {
                write!(
                    f,
                    "git not found — install it (e.g. `sudo apt install git`)."
                )
            }
            GitError::NotARepo => write!(f, "Not a git repository."),
            GitError::Failed(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for GitError {}

/// Find `git` among `dirs` (the testable half of [`find_git`],
/// same pattern as `find_gdb_in_dirs` in the app crate).
pub fn find_git_in_dirs<'a>(dirs: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    for dir in dirs {
        let candidate = dir.join("git");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Find `git` on this machine, if it is installed.
pub fn find_git() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    dirs.push(PathBuf::from("/usr/bin"));
    dirs.push(PathBuf::from("/usr/local/bin"));
    find_git_in_dirs(dirs.iter().map(|p| p.as_path()))
}

/// Parse `git status --porcelain=v1 -z` output. Each record is
/// `XY <path>\0`; a rename/copy (`R`/`C` in either column) is
/// followed by a bare `<orig-path>\0` record. Malformed or
/// truncated records are skipped, never a panic — a status the
/// panel cannot read fully is still better than no panel.
pub fn parse_porcelain_z(bytes: &[u8]) -> Vec<GitEntry> {
    let mut entries = Vec::new();
    let mut fields = bytes.split(|b| *b == 0).peekable();
    while let Some(field) = fields.next() {
        if field.len() < 4 {
            // Empty tail after the final NUL, or a truncated
            // record: nothing usable here.
            continue;
        }
        let index = field[0] as char;
        let worktree = field[1] as char;
        if field[2] != b' ' {
            continue;
        }
        let path = String::from_utf8_lossy(&field[3..]).into_owned();
        let orig_path = if index == 'R' || index == 'C' || worktree == 'R' || worktree == 'C' {
            fields
                .next()
                .filter(|f| !f.is_empty())
                .map(|f| String::from_utf8_lossy(f).into_owned())
        } else {
            None
        };
        entries.push(GitEntry {
            path,
            orig_path,
            index,
            worktree,
        });
    }
    entries
}

// --- Command construction (pure, unit-tested) ---

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

/// `git -C <root> status --porcelain=v1 -z --untracked-files=all`
/// (the `-C <root>` prefix is added by [`run_git`]).
/// `--untracked-files=all` lists files inside untracked
/// directories individually, so each one can be staged alone.
pub fn status_args() -> Vec<String> {
    args(&["status", "--porcelain=v1", "-z", "--untracked-files=all"])
}

pub fn stage_args(paths: &[String]) -> Vec<String> {
    let mut out = args(&["add", "--"]);
    out.extend(paths.iter().cloned());
    out
}

pub fn stage_all_args() -> Vec<String> {
    args(&["add", "-A"])
}

pub fn unstage_args(paths: &[String]) -> Vec<String> {
    let mut out = args(&["restore", "--staged", "--"]);
    out.extend(paths.iter().cloned());
    out
}

/// Unstage before the first commit: `restore --staged` cannot
/// resolve HEAD there (verified live, exit 128), so the
/// fallback drops the paths from the index instead, keeping
/// the worktree files.
pub fn unstage_fallback_args(paths: &[String]) -> Vec<String> {
    let mut out = args(&["rm", "-r", "--cached", "-q", "--ignore-unmatch", "--"]);
    out.extend(paths.iter().cloned());
    out
}

pub fn unstage_all_args() -> Vec<String> {
    args(&["restore", "--staged", "--", "."])
}

pub fn unstage_all_fallback_args() -> Vec<String> {
    args(&["rm", "-r", "--cached", "-q", "--ignore-unmatch", "--", "."])
}

pub fn commit_args(message: &str) -> Vec<String> {
    args(&["commit", "-m", message])
}

/// The panel's commit rules, checked before git is ever run:
/// Commit stages nothing implicitly, so an empty index or an
/// empty message is a plain refusal, not a surprise.
pub fn validate_commit(staged_count: usize, message: &str) -> Result<(), String> {
    if staged_count == 0 {
        return Err("Nothing staged — stage a file first, then commit.".to_string());
    }
    if message.trim().is_empty() {
        return Err("Write a commit message first.".to_string());
    }
    Ok(())
}

// --- Running git ---

/// Run `git -C <dir> <args...>`, capturing stdout. A missing
/// binary is [`GitError::GitMissing`]; a non-zero exit is
/// [`GitError::Failed`] with git's own stderr, so the panel
/// shows the real reason (a failing hook, a missing identity…)
/// instead of inventing one.
fn run_git(git: &Path, dir: &Path, args: &[String]) -> Result<Vec<u8>, GitError> {
    let output = Command::new(git)
        .arg("-C")
        .arg(dir)
        .args(args)
        // Never let git block on a terminal prompt: every
        // operation here is local, and a prompt would hang the
        // worker thread with nothing on screen.
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                GitError::GitMissing
            } else {
                GitError::Failed(format!("cannot run git: {e}"))
            }
        })?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let msg = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("git exited with {}", output.status)
        };
        Err(GitError::Failed(msg))
    }
}

/// The repository root containing `dir`, or
/// [`GitError::NotARepo`] when `dir` is not inside a work tree
/// (including a bare repository, which has no work tree to
/// stage from).
pub fn repo_root(git: &Path, dir: &Path) -> Result<PathBuf, GitError> {
    match run_git(git, dir, &args(&["rev-parse", "--show-toplevel"])) {
        Ok(out) => {
            let root = String::from_utf8_lossy(&out).trim().to_string();
            if root.is_empty() {
                Err(GitError::NotARepo)
            } else {
                Ok(PathBuf::from(root))
            }
        }
        Err(GitError::Failed(msg))
            if msg.contains("not a git repository")
                || msg.contains("must be run in a work tree") =>
        {
            Err(GitError::NotARepo)
        }
        Err(e) => Err(e),
    }
}

/// Full status snapshot for the project at `dir`.
pub fn status(git: &Path, dir: &Path) -> Result<GitStatus, GitError> {
    let root = repo_root(git, dir)?;
    let out = run_git(git, &root, &status_args())?;
    Ok(GitStatus {
        branch: git_branch(&root),
        entries: parse_porcelain_z(&out),
        root,
    })
}

pub fn stage(git: &Path, dir: &Path, paths: &[String]) -> Result<(), GitError> {
    let root = repo_root(git, dir)?;
    run_git(git, &root, &stage_args(paths))?;
    Ok(())
}

pub fn stage_all(git: &Path, dir: &Path) -> Result<(), GitError> {
    let root = repo_root(git, dir)?;
    run_git(git, &root, &stage_all_args())?;
    Ok(())
}

pub fn unstage(git: &Path, dir: &Path, paths: &[String]) -> Result<(), GitError> {
    let root = repo_root(git, dir)?;
    match run_git(git, &root, &unstage_args(paths)) {
        Ok(_) => Ok(()),
        // Before the first commit there is no HEAD to restore
        // from; dropping the paths from the index is the same
        // user-visible result. If the fallback also fails, the
        // original error is the honest one to show.
        Err(original) => match run_git(git, &root, &unstage_fallback_args(paths)) {
            Ok(_) => Ok(()),
            Err(_) => Err(original),
        },
    }
}

pub fn unstage_all(git: &Path, dir: &Path) -> Result<(), GitError> {
    let root = repo_root(git, dir)?;
    match run_git(git, &root, &unstage_all_args()) {
        Ok(_) => Ok(()),
        Err(original) => match run_git(git, &root, &unstage_all_fallback_args()) {
            Ok(_) => Ok(()),
            Err(_) => Err(original),
        },
    }
}

/// Commit what is staged, with `message`. Returns git's own
/// summary line (e.g. `[main abc1234] message`) for the
/// console. Callers check [`validate_commit`] first; git still
/// refuses an empty index itself, and that refusal surfaces
/// verbatim.
pub fn commit(git: &Path, dir: &Path, message: &str) -> Result<String, GitError> {
    let root = repo_root(git, dir)?;
    let out = run_git(git, &root, &commit_args(message.trim()))?;
    let summary = String::from_utf8_lossy(&out)
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn entry(path: &str, index: char, worktree: char) -> GitEntry {
        GitEntry {
            path: path.to_string(),
            orig_path: None,
            index,
            worktree,
        }
    }

    #[test]
    fn parse_porcelain_z_shapes() {
        // Staged modify, unstaged modify, both, staged add,
        // unstaged delete, untracked — one of each shape.
        let raw = b"M  src/staged.rs\0 M src/unstaged.rs\0MM src/both.rs\0A  new.rs\0 D gone.rs\0?? loose.txt\0";
        let entries = parse_porcelain_z(raw);
        assert_eq!(entries.len(), 6);
        assert_eq!(entries[0], entry("src/staged.rs", 'M', ' '));
        assert!(entries[0].is_staged() && !entries[0].is_unstaged());
        assert_eq!(entries[1], entry("src/unstaged.rs", ' ', 'M'));
        assert!(!entries[1].is_staged() && entries[1].is_unstaged());
        // MM is in both lists.
        assert!(entries[2].is_staged() && entries[2].is_unstaged());
        assert!(entries[3].is_staged());
        assert!(entries[4].is_unstaged());
        assert!(entries[5].is_untracked());
        assert!(!entries[5].is_staged() && !entries[5].is_unstaged());
    }

    #[test]
    fn parse_porcelain_z_rename_and_spaces() {
        // -z rename: new path in the record, original path as
        // the next NUL field. Paths with spaces need no quoting.
        let raw = b"R  new name.rs\0old name.rs\0?? dir/some file.txt\0";
        let entries = parse_porcelain_z(raw);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path, "new name.rs");
        assert_eq!(entries[0].orig_path.as_deref(), Some("old name.rs"));
        assert_eq!(
            entries[0].unstage_paths(),
            vec!["new name.rs".to_string(), "old name.rs".to_string()]
        );
        assert_eq!(entries[1].path, "dir/some file.txt");
    }

    #[test]
    fn parse_porcelain_z_empty_and_truncated() {
        assert!(parse_porcelain_z(b"").is_empty());
        assert!(parse_porcelain_z(b"\0").is_empty());
        // Truncated / malformed records are skipped, not fatal.
        assert!(parse_porcelain_z(b"M\0").is_empty());
        assert!(parse_porcelain_z(b"MMx\0").is_empty());
        let entries = parse_porcelain_z(b"junk\0 M ok.rs\0");
        assert_eq!(entries, vec![entry("ok.rs", ' ', 'M')]);
    }

    #[test]
    fn status_lists_partition_entries() {
        let status = GitStatus {
            root: PathBuf::from("/repo"),
            branch: Some("main".to_string()),
            entries: vec![
                entry("a.rs", 'M', 'M'),
                entry("b.rs", 'A', ' '),
                entry("c.rs", ' ', 'D'),
                entry("d.txt", '?', '?'),
            ],
        };
        let paths = |list: Vec<&GitEntry>| list.iter().map(|e| e.path.clone()).collect::<Vec<_>>();
        assert_eq!(paths(status.staged()), vec!["a.rs", "b.rs"]);
        assert_eq!(paths(status.unstaged()), vec!["a.rs", "c.rs"]);
        assert_eq!(paths(status.untracked()), vec!["d.txt"]);
        assert!(!status.is_clean());
    }

    #[test]
    fn command_construction() {
        assert_eq!(
            status_args(),
            vec!["status", "--porcelain=v1", "-z", "--untracked-files=all"]
        );
        let paths = vec!["src/main.rs".to_string(), "a b.txt".to_string()];
        assert_eq!(
            stage_args(&paths),
            vec!["add", "--", "src/main.rs", "a b.txt"]
        );
        assert_eq!(stage_all_args(), vec!["add", "-A"]);
        assert_eq!(
            unstage_args(&paths),
            vec!["restore", "--staged", "--", "src/main.rs", "a b.txt"]
        );
        assert_eq!(
            unstage_fallback_args(&paths),
            vec![
                "rm",
                "-r",
                "--cached",
                "-q",
                "--ignore-unmatch",
                "--",
                "src/main.rs",
                "a b.txt"
            ]
        );
        assert_eq!(unstage_all_args(), vec!["restore", "--staged", "--", "."]);
        assert_eq!(
            commit_args("fix the thing"),
            vec!["commit", "-m", "fix the thing"]
        );
        // A path that looks like a flag stays a path: `--`
        // always separates options from paths.
        assert_eq!(
            stage_args(&["--force".to_string()]),
            vec!["add", "--", "--force"]
        );
    }

    #[test]
    fn validate_commit_rules() {
        assert!(validate_commit(0, "msg").is_err());
        assert!(validate_commit(2, "").is_err());
        assert!(validate_commit(2, "   ").is_err());
        assert!(validate_commit(1, "msg").is_ok());
    }

    #[test]
    fn find_git_searches_dirs() {
        let dir = std::env::temp_dir().join(format!("rustide-git-find-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(find_git_in_dirs([dir.as_path()].into_iter()), None);
        fs::write(dir.join("git"), "#!/bin/sh\n").unwrap();
        assert_eq!(
            find_git_in_dirs([dir.as_path()].into_iter()),
            Some(dir.join("git"))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_git_binary_is_git_missing() {
        let dir = std::env::temp_dir();
        let err = status(Path::new("/nonexistent/rustide-git"), &dir).unwrap_err();
        assert_eq!(err, GitError::GitMissing);
    }

    #[test]
    fn not_a_repo_detection() {
        let Some(git) = find_git() else {
            return; // No git here: nothing to prove.
        };
        let dir = std::env::temp_dir().join(format!("rustide-git-norepo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(status(&git, &dir).unwrap_err(), GitError::NotARepo);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Live round trip against real git in a throwaway repo:
    /// init, untracked, stage, unstage (before the first
    /// commit — the `restore --staged` fallback), stage again,
    /// commit, clean; then modify, stage, commit from a
    /// subdirectory. Ignored by default like the live-gdb test;
    /// run with
    /// `cargo test -p rustide-core live_git_round_trip -- --ignored`.
    #[test]
    #[ignore]
    fn live_git_round_trip() {
        let Some(git) = find_git() else {
            return;
        };
        let base = std::env::temp_dir().join(format!("rustide-git-live-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        run_git(&git, &base, &args(&["init", "-q"])).unwrap();
        run_git(
            &git,
            &base,
            &args(&["config", "user.email", "t@example.com"]),
        )
        .unwrap();
        run_git(
            &git,
            &base,
            &args(&["config", "user.name", "RustyIDE Test"]),
        )
        .unwrap();

        fs::write(base.join("src/main.rs"), "fn main() {}\n").unwrap();
        let st = status(&git, &base).unwrap();
        assert_eq!(st.untracked().len(), 1);
        assert_eq!(st.untracked()[0].path, "src/main.rs");
        assert!(st.branch.is_some());

        stage(&git, &base, &["src/main.rs".to_string()]).unwrap();
        let st = status(&git, &base).unwrap();
        assert_eq!(st.staged().len(), 1);

        // Unstage before the first commit (fallback path).
        unstage(&git, &base, &["src/main.rs".to_string()]).unwrap();
        let st = status(&git, &base).unwrap();
        assert_eq!(st.untracked().len(), 1);
        assert!(st.staged().is_empty());

        stage_all(&git, &base).unwrap();
        let summary = commit(&git, &base, "initial commit").unwrap();
        assert!(summary.contains("initial commit"), "summary: {summary}");
        assert!(status(&git, &base).unwrap().is_clean());

        // Modify + a new file, driven from a subdirectory: paths
        // stay root-relative and ops land at the root.
        fs::write(
            base.join("src/main.rs"),
            "fn main() { println!(\"hi\"); }\n",
        )
        .unwrap();
        fs::write(base.join("README.md"), "# hi\n").unwrap();
        let sub = base.join("src");
        let st = status(&git, &sub).unwrap();
        assert_eq!(st.root, base.canonicalize().unwrap_or(base.clone()));
        assert_eq!(st.unstaged().len(), 1);
        assert_eq!(st.untracked().len(), 1);
        stage_all(&git, &sub).unwrap();
        unstage_all(&git, &sub).unwrap();
        assert_eq!(status(&git, &base).unwrap().staged().len(), 0);
        stage_all(&git, &base).unwrap();
        commit(&git, &base, "second commit").unwrap();
        assert!(status(&git, &base).unwrap().is_clean());

        let _ = fs::remove_dir_all(&base);
    }
}
