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
//! --untracked-files=normal`: the `-z` form is NUL-separated with
//! no path quoting, so paths with spaces or non-ASCII survive
//! intact, and a rename/copy carries its original path as the
//! following NUL field. `normal` (not `all`) lets git collapse
//! a wholly untracked directory to one `dir/` entry and keeps
//! `.gitignore` honoured; untracked `target/` build output that
//! no `.gitignore` covers is then partitioned into a visible
//! summary ([`HiddenUntracked`]) instead of flooding the panel
//! with thousands of build files. Every operation first resolves the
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

/// Why an untracked path is summarised instead of listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HiddenReason {
    /// Cargo build output under a `target/` directory.
    BuildOutput,
    /// Git's own internals under `.git/` (git normally never
    /// reports these; filtered defensively).
    GitInternal,
}

impl HiddenReason {
    pub fn label(&self) -> &'static str {
        match self {
            HiddenReason::BuildOutput => "build output",
            HiddenReason::GitInternal => "git internals",
        }
    }
}

/// One summarised group of untracked noise: every untracked
/// file under `path` (a `target/` or `.git/` prefix), shown as
/// a single visible line with its file count — never silently
/// dropped, and never offered for staging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenUntracked {
    /// Directory prefix with trailing slash, e.g. `target/`
    /// or `crates/x/target/`.
    pub path: String,
    /// Files under the prefix; `None` when the count could
    /// not be read (or exceeded the counting cap).
    pub count: Option<usize>,
    pub reason: HiddenReason,
}

impl HiddenUntracked {
    /// The panel's one-line summary, e.g.
    /// `target/ — 4688 build files hidden (add target/ to .gitignore)`.
    pub fn summary(&self) -> String {
        let count = match self.count {
            Some(n) => format!("{n} {} files hidden", self.reason.label()),
            None => format!("{} hidden", self.reason.label()),
        };
        match self.reason {
            HiddenReason::BuildOutput => {
                format!("{} — {count} (add {} to .gitignore)", self.path, self.path)
            }
            HiddenReason::GitInternal => format!("{} — {count}", self.path),
        }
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
    /// Summarised untracked noise (`target/`, `.git/`), shown
    /// as visible summary lines, excluded from `entries` and
    /// from change counts.
    pub hidden_untracked: Vec<HiddenUntracked>,
    /// Upstream of the current branch (`origin/main`), if set.
    pub upstream: Option<String>,
    /// Commits ahead of / behind the upstream (0 without one).
    pub ahead: usize,
    pub behind: usize,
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

/// The noise prefix of an untracked path, if it lives under a
/// `target/` or `.git/` directory at any depth: `target/`,
/// `target/debug/app`, `crates/x/target/` and
/// `crates/x/target/debug/app` all map to their `…/target/`
/// prefix. A *file* merely named `target` or `.git` (a
/// worktree pointer) is not noise.
pub fn noise_prefix(path: &str) -> Option<(String, HiddenReason)> {
    let is_dir = path.ends_with('/');
    let components: Vec<&str> = path.split('/').filter(|c| !c.is_empty()).collect();
    for (i, component) in components.iter().enumerate() {
        let reason = match *component {
            "target" => HiddenReason::BuildOutput,
            ".git" => HiddenReason::GitInternal,
            _ => continue,
        };
        // Noise only when the component is a directory: more
        // path follows it, or the path itself is that directory.
        if i + 1 < components.len() || is_dir {
            return Some((format!("{}/", components[..=i].join("/")), reason));
        }
        return None;
    }
    None
}

/// Split parsed entries into the listable ones and summarised
/// untracked noise. Only *untracked* noise is hidden: a staged
/// or tracked `target/` file stays visible like any change.
/// Group counts are exact for individually listed files; a
/// collapsed `target/` directory entry leaves the count
/// `None` for [`status`] to fill by counting on disk.
pub fn partition_untracked_noise(entries: Vec<GitEntry>) -> (Vec<GitEntry>, Vec<HiddenUntracked>) {
    let mut kept = Vec::new();
    let mut hidden: Vec<HiddenUntracked> = Vec::new();
    for entry in entries {
        let noise = entry
            .is_untracked()
            .then(|| noise_prefix(&entry.path))
            .flatten();
        match noise {
            Some((prefix, reason)) => {
                let collapsed_dir = entry.path == prefix;
                match hidden.iter_mut().find(|h| h.path == prefix) {
                    Some(group) => {
                        group.count = match (group.count, collapsed_dir) {
                            (Some(n), false) => Some(n + 1),
                            _ => None,
                        };
                    }
                    None => hidden.push(HiddenUntracked {
                        path: prefix,
                        count: (!collapsed_dir).then_some(1),
                        reason,
                    }),
                }
            }
            None => kept.push(entry),
        }
    }
    (kept, hidden)
}

/// Most untracked rows the panel renders; the rest become one
/// visible "+N more" summary line instead of thousands of rows.
pub const UNTRACKED_DISPLAY_CAP: usize = 200;

/// The untracked rows to render plus how many are summarised
/// away (0 when everything fits).
pub fn untracked_display<'a, 'b>(untracked: &'b [&'a GitEntry]) -> (&'b [&'a GitEntry], usize) {
    if untracked.len() > UNTRACKED_DISPLAY_CAP {
        (
            &untracked[..UNTRACKED_DISPLAY_CAP],
            untracked.len() - UNTRACKED_DISPLAY_CAP,
        )
    } else {
        (untracked, 0)
    }
}

/// Count files under `dir` (symlinks counted, never followed),
/// giving up past `cap` files (`None`) so a huge build tree
/// cannot stall a status refresh.
pub fn count_files_capped(dir: &Path, cap: usize) -> Option<usize> {
    let mut count = 0usize;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in std::fs::read_dir(&current).ok()? {
            let entry = entry.ok()?;
            let kind = entry.file_type().ok()?;
            if kind.is_dir() {
                stack.push(entry.path());
            } else {
                count += 1;
                if count > cap {
                    return None;
                }
            }
        }
    }
    Some(count)
}

// --- Command construction (pure, unit-tested) ---

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

/// `git -C <root> status --porcelain=v1 -z
/// --untracked-files=normal` (the `-C <root>` prefix is added
/// by [`run_git`]). `normal` collapses a wholly untracked
/// directory to one `dir/` entry (staging it stages its
/// contents) and honours `.gitignore`; `all` flooded the
/// panel with every file under an un-ignored `target/`.
pub fn status_args() -> Vec<String> {
    args(&["status", "--porcelain=v1", "-z", "--untracked-files=normal"])
}

pub fn stage_args(paths: &[String]) -> Vec<String> {
    let mut out = args(&["add", "--"]);
    out.extend(paths.iter().cloned());
    out
}

/// Stage everything except build output: hidden `target/`
/// noise must not ride along with Stage-all just because the
/// repo has no `.gitignore` covering it. The glob exclude
/// covers nested `crates/x/target/` too (verified live).
pub fn stage_all_args() -> Vec<String> {
    args(&[
        "add",
        "-A",
        "--",
        ".",
        ":(exclude)target",
        ":(exclude,glob)**/target/**",
    ])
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

/// Amend the last commit (mockup commit box checkbox). An
/// empty message keeps the existing one (`--no-edit`).
pub fn commit_amend_args(message: &str) -> Vec<String> {
    if message.trim().is_empty() {
        args(&["commit", "--amend", "--no-edit"])
    } else {
        args(&["commit", "--amend", "-m", message.trim()])
    }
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

/// Amend validation: amending with nothing staged and no new
/// message would be a no-op git refuses; say so plainly.
/// A message alone (reword) or staged changes alone
/// (--no-edit) are both real amends.
pub fn validate_amend(staged_count: usize, message: &str) -> Result<(), String> {
    if staged_count == 0 && message.trim().is_empty() {
        return Err("Nothing to amend — stage a change or write a new message first.".to_string());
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
    let upstream = upstream_of(git, &root);
    let (ahead, behind) = if upstream.is_some() {
        run_git(git, &root, &ahead_behind_args())
            .ok()
            .and_then(|o| parse_ahead_behind(&String::from_utf8_lossy(&o)))
            .unwrap_or((0, 0))
    } else {
        (0, 0)
    };
    let (entries, mut hidden_untracked) = partition_untracked_noise(parse_porcelain_z(&out));
    // Collapsed noise directories carry no count from git;
    // count their files on disk (capped) for the summary line.
    for group in &mut hidden_untracked {
        if group.count.is_none() {
            group.count = count_files_capped(&root.join(&group.path), 100_000);
        }
    }
    Ok(GitStatus {
        branch: git_branch(&root),
        entries,
        hidden_untracked,
        upstream,
        ahead,
        behind,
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

/// Amend the last commit; returns git's summary line.
pub fn commit_amend(git: &Path, dir: &Path, message: &str) -> Result<String, GitError> {
    let root = repo_root(git, dir)?;
    let out = run_git(git, &root, &commit_amend_args(message))?;
    let summary = String::from_utf8_lossy(&out)
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    Ok(summary)
}

// --- Git manager (full-featured round): diff, sync, clone,
// branches, history, stashes, remotes, blame ---
//
// Everything below keeps the same backend choice: shell out to
// the user's git, `GIT_TERMINAL_PROMPT=0` always, so a network
// operation that would need credentials fails plainly with
// git's own error instead of hanging the IDE on a prompt that
// can never be answered. The IDE never stores credentials;
// credential helpers / SSH agents the user already configured
// keep working because it is their git that runs.

impl GitEntry {
    /// Merge-conflicted path (`U` in either column, or the
    /// both-added / both-deleted shapes). Conflicts must be
    /// visible in the manager, never hidden in a list.
    pub fn is_conflicted(&self) -> bool {
        self.index == 'U'
            || self.worktree == 'U'
            || (self.index == 'A' && self.worktree == 'A')
            || (self.index == 'D' && self.worktree == 'D')
    }
}

impl GitStatus {
    pub fn conflicts(&self) -> Vec<&GitEntry> {
        self.entries.iter().filter(|e| e.is_conflicted()).collect()
    }
}

/// One line inside a diff hunk. `text` is the raw line
/// including its leading `+`/`-`/space, so a hunk patch can be
/// rebuilt byte-for-byte for `git apply`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Context,
    Add,
    Remove,
    /// `\ No newline at end of file` and friends.
    Meta,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub text: String,
}

impl DiffLine {
    /// The line without its diff prefix, for display.
    pub fn content(&self) -> &str {
        match self.kind {
            DiffLineKind::Meta => &self.text,
            _ => self.text.get(1..).unwrap_or(""),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHunk {
    /// The `@@ -a,b +c,d @@ …` header line, verbatim.
    pub header: String,
    pub old_start: usize,
    pub old_lines: usize,
    pub new_start: usize,
    pub new_lines: usize,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffFile {
    pub old_path: String,
    pub new_path: String,
    /// Everything from `diff --git …` up to (not including)
    /// the first hunk: index/mode/rename/---/+++ lines. Kept
    /// verbatim so a single-hunk patch can be rebuilt.
    pub header_lines: Vec<String>,
    pub hunks: Vec<DiffHunk>,
    pub binary: bool,
}

impl DiffFile {
    pub fn display_path(&self) -> &str {
        if self.new_path != "/dev/null" {
            &self.new_path
        } else {
            &self.old_path
        }
    }
    pub fn additions(&self) -> usize {
        self.hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind == DiffLineKind::Add)
            .count()
    }
    pub fn deletions(&self) -> usize {
        self.hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind == DiffLineKind::Remove)
            .count()
    }
}

fn parse_hunk_header(line: &str) -> Option<(usize, usize, usize, usize)> {
    // @@ -old_start,old_lines +new_start,new_lines @@
    let mut parts = line.split_whitespace();
    if parts.next()? != "@@" {
        return None;
    }
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let parse = |s: &str| -> Option<(usize, usize)> {
        match s.split_once(',') {
            Some((a, b)) => Some((a.parse().ok()?, b.parse().ok()?)),
            None => Some((s.parse().ok()?, 1)),
        }
    };
    let (os, ol) = parse(old)?;
    let (ns, nl) = parse(new)?;
    Some((os, ol, ns, nl))
}

/// Parse unified diff output (`git diff`, `git show`) into
/// per-file hunks. Renames, binary files, mode changes and
/// `\ No newline` markers are all carried; anything
/// unrecognised before the first `diff --git` (a commit
/// message header from `git show`, say) is ignored.
pub fn parse_unified_diff(text: &str) -> Vec<DiffFile> {
    let mut files: Vec<DiffFile> = Vec::new();
    let mut current: Option<DiffFile> = None;
    let mut hunk: Option<DiffHunk> = None;
    let finish_hunk = |current: &mut Option<DiffFile>, hunk: &mut Option<DiffHunk>| {
        if let (Some(f), Some(h)) = (current.as_mut(), hunk.take()) {
            f.hunks.push(h);
        }
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            finish_hunk(&mut current, &mut hunk);
            if let Some(f) = current.take() {
                files.push(f);
            }
            // `a/<old> b/<new>` — paths may contain spaces, so
            // split on the last " b/" and strip the a/ prefix;
            // the ---/+++ lines below refine both paths anyway.
            let (old, new) = match rest.rsplit_once(" b/") {
                Some((o, n)) => (o.strip_prefix("a/").unwrap_or(o).to_string(), n.to_string()),
                None => (rest.to_string(), rest.to_string()),
            };
            current = Some(DiffFile {
                old_path: old,
                new_path: new,
                header_lines: vec![line.to_string()],
                hunks: Vec::new(),
                binary: false,
            });
            continue;
        }
        let Some(file) = current.as_mut() else {
            continue;
        };
        if line.starts_with("@@ ") || line == "@@" {
            finish_hunk(&mut current, &mut hunk);
            let (os, ol, ns, nl) = parse_hunk_header(line).unwrap_or((0, 0, 0, 0));
            hunk = Some(DiffHunk {
                header: line.to_string(),
                old_start: os,
                old_lines: ol,
                new_start: ns,
                new_lines: nl,
                lines: Vec::new(),
            });
            continue;
        }
        if let Some(h) = hunk.as_mut() {
            let kind = if line.starts_with('+') {
                DiffLineKind::Add
            } else if line.starts_with('-') {
                DiffLineKind::Remove
            } else if line.starts_with('\\') {
                DiffLineKind::Meta
            } else {
                DiffLineKind::Context
            };
            // A completely empty line inside a hunk is a
            // context line whose single space git trimmed in
            // some outputs; normalise it back.
            let text = if line.is_empty() {
                " ".to_string()
            } else {
                line.to_string()
            };
            h.lines.push(DiffLine { kind, text });
            continue;
        }
        // Header region of the file diff.
        if let Some(p) = line.strip_prefix("--- ") {
            file.old_path = p.strip_prefix("a/").unwrap_or(p).to_string();
        } else if let Some(p) = line.strip_prefix("+++ ") {
            file.new_path = p.strip_prefix("b/").unwrap_or(p).to_string();
        } else if let Some(p) = line.strip_prefix("rename from ") {
            file.old_path = p.to_string();
        } else if let Some(p) = line.strip_prefix("rename to ") {
            file.new_path = p.to_string();
        }
        if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
            file.binary = true;
        }
        file.header_lines.push(line.to_string());
    }
    finish_hunk(&mut current, &mut hunk);
    if let Some(f) = current.take() {
        files.push(f);
    }
    files
}

/// Rebuild a one-hunk patch `git apply` accepts: the file
/// header verbatim, then just this hunk. Used for per-hunk
/// stage (`--cached`), unstage (`--cached --reverse`) and
/// discard (`--reverse`).
pub fn build_hunk_patch(file: &DiffFile, hunk: &DiffHunk) -> String {
    let mut out = String::new();
    for line in &file.header_lines {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(&hunk.header);
    out.push('\n');
    for line in &hunk.lines {
        out.push_str(&line.text);
        out.push('\n');
    }
    out
}

/// Pair a hunk's lines into Split-view rows: (old, new).
/// Consecutive removals pair with the additions that follow
/// them; context sits on both sides.
pub fn split_hunk_rows(hunk: &DiffHunk) -> Vec<(Option<String>, Option<String>)> {
    let mut rows = Vec::new();
    let mut removes: Vec<String> = Vec::new();
    let mut adds: Vec<String> = Vec::new();
    let flush = |rows: &mut Vec<(Option<String>, Option<String>)>,
                 removes: &mut Vec<String>,
                 adds: &mut Vec<String>| {
        let n = removes.len().max(adds.len());
        for i in 0..n {
            rows.push((removes.get(i).cloned(), adds.get(i).cloned()));
        }
        removes.clear();
        adds.clear();
    };
    for line in &hunk.lines {
        match line.kind {
            DiffLineKind::Remove => removes.push(line.content().to_string()),
            DiffLineKind::Add => adds.push(line.content().to_string()),
            DiffLineKind::Context => {
                flush(&mut rows, &mut removes, &mut adds);
                rows.push((
                    Some(line.content().to_string()),
                    Some(line.content().to_string()),
                ));
            }
            DiffLineKind::Meta => {
                flush(&mut rows, &mut removes, &mut adds);
                rows.push((Some(line.text.clone()), None));
            }
        }
    }
    flush(&mut rows, &mut removes, &mut adds);
    rows
}

/// One Split-view row with real line numbers (mockup diff
/// gutters): (old line no, old text, new line no, new text).
/// Pairing matches [`split_hunk_rows`]; numbers come from the
/// hunk header starts, so they are the file's real numbers,
/// never restarted per file.
pub type SplitRow = (Option<usize>, Option<String>, Option<usize>, Option<String>);

pub fn split_hunk_numbered_rows(hunk: &DiffHunk) -> Vec<SplitRow> {
    let mut rows: Vec<SplitRow> = Vec::new();
    let mut removes: Vec<(usize, String)> = Vec::new();
    let mut adds: Vec<(usize, String)> = Vec::new();
    let mut old_no = hunk.old_start;
    let mut new_no = hunk.new_start;
    fn flush(
        rows: &mut Vec<SplitRow>,
        removes: &mut Vec<(usize, String)>,
        adds: &mut Vec<(usize, String)>,
    ) {
        let n = removes.len().max(adds.len());
        for i in 0..n {
            let (on, ot) = match removes.get(i) {
                Some((no, t)) => (Some(*no), Some(t.clone())),
                None => (None, None),
            };
            let (nn, nt) = match adds.get(i) {
                Some((no, t)) => (Some(*no), Some(t.clone())),
                None => (None, None),
            };
            rows.push((on, ot, nn, nt));
        }
        removes.clear();
        adds.clear();
    }
    for line in &hunk.lines {
        match line.kind {
            DiffLineKind::Remove => {
                removes.push((old_no, line.content().to_string()));
                old_no += 1;
            }
            DiffLineKind::Add => {
                adds.push((new_no, line.content().to_string()));
                new_no += 1;
            }
            DiffLineKind::Context => {
                flush(&mut rows, &mut removes, &mut adds);
                rows.push((
                    Some(old_no),
                    Some(line.content().to_string()),
                    Some(new_no),
                    Some(line.content().to_string()),
                ));
                old_no += 1;
                new_no += 1;
            }
            DiffLineKind::Meta => {
                flush(&mut rows, &mut removes, &mut adds);
                rows.push((None, Some(line.text.clone()), None, None));
            }
        }
    }
    flush(&mut rows, &mut removes, &mut adds);
    rows
}

/// Unified-view line numbers for one hunk: (old, new) per
/// line, `None` on the side the line does not exist.
pub fn unified_line_numbers(hunk: &DiffHunk) -> Vec<(Option<usize>, Option<usize>)> {
    let mut old_no = hunk.old_start;
    let mut new_no = hunk.new_start;
    hunk.lines
        .iter()
        .map(|line| match line.kind {
            DiffLineKind::Remove => {
                let n = old_no;
                old_no += 1;
                (Some(n), None)
            }
            DiffLineKind::Add => {
                let n = new_no;
                new_no += 1;
                (None, Some(n))
            }
            DiffLineKind::Context => {
                let pair = (Some(old_no), Some(new_no));
                old_no += 1;
                new_no += 1;
                pair
            }
            DiffLineKind::Meta => (None, None),
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub current: bool,
    pub remote: bool,
    pub upstream: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInfo {
    pub hash: String,
    pub short: String,
    pub subject: String,
    pub author: String,
    pub date: String,
    /// Decorations without parentheses, e.g.
    /// `HEAD -> main, origin/main, tag: v1`.
    pub decorations: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashEntry {
    pub index: usize,
    pub message: String,
    pub date: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub fetch_url: String,
    pub push_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameLine {
    pub hash: String,
    pub author: String,
    pub line_no: usize,
    pub text: String,
}

/// Everything the Git manager shows, refreshed together after
/// every operation so no column can go stale against another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitSnapshot {
    pub status: GitStatus,
    pub branches: Vec<Branch>,
    pub tags: Vec<String>,
    pub log: Vec<CommitInfo>,
    pub stashes: Vec<StashEntry>,
    pub remotes: Vec<Remote>,
    /// Per-file +/− counts for the mockup file rows
    /// (`git diff --numstat`, staged and unstaged), plus
    /// untracked line counts. Binary files carry `None`.
    pub staged_stats: Vec<FileStat>,
    pub unstaged_stats: Vec<FileStat>,
    pub untracked_stats: Vec<FileStat>,
    /// `git config user.name`, for the commit box author
    /// line; `None` when unset (the line then omits it).
    pub author: Option<String>,
}

/// One file's diffstat. `None` counts = binary (git prints
/// `-` in numstat), shown as no stats rather than fake zeros.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStat {
    pub path: String,
    pub additions: Option<usize>,
    pub deletions: Option<usize>,
}

pub fn numstat_args(staged: bool) -> Vec<String> {
    let mut out = args(&["diff", "--numstat"]);
    if staged {
        out.push("--cached".to_string());
    }
    out
}

/// Parse `git diff --numstat` output: `add<TAB>del<TAB>path`
/// per line, `-` for binary. Rename rows print
/// `old => new` (or the brace form); the new path wins.
pub fn parse_numstat(text: &str) -> Vec<FileStat> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(add), Some(del), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let parse = |v: &str| v.parse::<usize>().ok();
        // Rename forms: `old => new` and `dir/{old => new}/f`.
        let path = match path.split_once(" => ") {
            Some((old, new)) => {
                let prefix = old.rsplit_once('{').map(|(p, _)| p).unwrap_or("");
                let (new, suffix) = match new.split_once('}') {
                    Some((n, rest)) => (n, rest),
                    None => (new, ""),
                };
                format!("{prefix}{new}{suffix}")
            }
            None => path.to_string(),
        };
        out.push(FileStat {
            path,
            additions: parse(add),
            deletions: parse(del),
        });
    }
    out
}

/// Display slug for a remote URL, as the mockup repo strip
/// shows it: `github.com/infektedpc/rustide` from either the
/// SSH or HTTPS form, `.git` stripped. Anything unrecognised
/// comes back trimmed but otherwise verbatim — never invented.
pub fn remote_slug(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    if let Some(rest) = url.strip_prefix("git@") {
        return rest.replacen(':', "/", 1);
    }
    for scheme in ["https://", "http://", "ssh://git@", "git://"] {
        if let Some(rest) = url.strip_prefix(scheme) {
            return rest.to_string();
        }
    }
    url.to_string()
}

// --- Command construction (pure, unit-tested) ---

pub fn diff_args(path: &str, staged: bool) -> Vec<String> {
    let mut out = args(&["diff", "--no-color"]);
    if staged {
        out.push("--cached".to_string());
    }
    out.push("--".to_string());
    out.push(path.to_string());
    out
}

pub fn show_args(hash: &str) -> Vec<String> {
    args(&["show", "--no-color", "--format=%H%n%an%n%ad%n%s%n", hash])
}

pub fn discard_args(path: &str) -> Vec<String> {
    args(&["restore", "--", path])
}

pub fn fetch_args() -> Vec<String> {
    args(&["fetch", "--all", "--prune"])
}

pub fn pull_args() -> Vec<String> {
    args(&["pull", "--ff-only"])
}

pub fn push_args() -> Vec<String> {
    args(&["push"])
}

pub fn upstream_args() -> Vec<String> {
    args(&[
        "rev-parse",
        "--abbrev-ref",
        "--symbolic-full-name",
        "@{upstream}",
    ])
}

pub fn ahead_behind_args() -> Vec<String> {
    args(&["rev-list", "--left-right", "--count", "HEAD...@{upstream}"])
}

pub fn clone_args(url: &str, dest: &Path, shallow: bool, submodules: bool) -> Vec<String> {
    let mut out = args(&["clone", "--progress"]);
    if shallow {
        out.push("--depth".to_string());
        out.push("1".to_string());
    }
    if submodules {
        out.push("--recurse-submodules".to_string());
    }
    out.push("--".to_string());
    out.push(url.to_string());
    out.push(dest.display().to_string());
    out
}

pub fn branches_args() -> Vec<String> {
    args(&[
        "branch",
        "-a",
        "--format=%(HEAD)%09%(refname:short)%09%(refname)%09%(upstream:short)",
    ])
}

pub fn checkout_args(name: &str) -> Vec<String> {
    args(&["checkout", name])
}

pub fn create_branch_args(name: &str) -> Vec<String> {
    args(&["checkout", "-b", name])
}

pub fn delete_branch_args(name: &str, force: bool) -> Vec<String> {
    args(&["branch", if force { "-D" } else { "-d" }, name])
}

pub fn tags_args() -> Vec<String> {
    args(&["tag", "--list", "--sort=-v:refname"])
}

pub fn log_args(limit: usize, path: Option<&str>) -> Vec<String> {
    let mut out = vec![
        "log".to_string(),
        format!("-n{limit}"),
        "--date=short".to_string(),
        "--decorate=short".to_string(),
        "--pretty=format:%H%x1f%h%x1f%s%x1f%an%x1f%ad%x1f%D%x1e".to_string(),
    ];
    if let Some(p) = path {
        out.push("--".to_string());
        out.push(p.to_string());
    }
    out
}

pub fn stash_list_args() -> Vec<String> {
    args(&["stash", "list", "--format=%gd%x1f%gs%x1f%ci"])
}

pub fn stash_push_args(message: &str) -> Vec<String> {
    let mut out = args(&["stash", "push", "--include-untracked"]);
    if !message.trim().is_empty() {
        out.push("-m".to_string());
        out.push(message.trim().to_string());
    }
    out
}

pub fn stash_pop_args(index: usize) -> Vec<String> {
    args(&["stash", "pop", &format!("stash@{{{index}}}")])
}

pub fn stash_apply_args(index: usize) -> Vec<String> {
    args(&["stash", "apply", &format!("stash@{{{index}}}")])
}

pub fn stash_drop_args(index: usize) -> Vec<String> {
    args(&["stash", "drop", &format!("stash@{{{index}}}")])
}

pub fn remotes_args() -> Vec<String> {
    args(&["remote", "-v"])
}

pub fn remote_add_args(name: &str, url: &str) -> Vec<String> {
    args(&["remote", "add", name, url])
}

pub fn remote_remove_args(name: &str) -> Vec<String> {
    args(&["remote", "remove", name])
}

pub fn blame_args(path: &str) -> Vec<String> {
    args(&["blame", "--line-porcelain", "--", path])
}

pub fn apply_patch_args(cached: bool, reverse: bool) -> Vec<String> {
    let mut out = args(&["apply"]);
    if cached {
        out.push("--cached".to_string());
    }
    if reverse {
        out.push("--reverse".to_string());
    }
    out.push("-".to_string());
    out
}

// --- Validation (plain refusals before git ever runs) ---

pub fn validate_clone(url: &str, dest: &Path) -> Result<(), String> {
    if url.trim().is_empty() {
        return Err("Enter a repository URL to clone.".to_string());
    }
    if dest.as_os_str().is_empty() {
        return Err("Choose a destination folder for the clone.".to_string());
    }
    if dest.exists() {
        let non_empty = std::fs::read_dir(dest)
            .map(|mut d| d.next().is_some())
            .unwrap_or(true);
        if non_empty {
            return Err(format!(
                "Destination {} already exists and is not empty — pick another folder.",
                dest.display()
            ));
        }
    }
    Ok(())
}

pub fn validate_branch_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Enter a branch name.".to_string());
    }
    if name.starts_with('-')
        || name.contains("..")
        || name.contains(char::is_whitespace)
        || name.ends_with('/')
        || name.ends_with(".lock")
    {
        return Err(format!("\"{name}\" is not a valid branch name."));
    }
    Ok(())
}

pub fn validate_remote(name: &str, url: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.contains(char::is_whitespace) {
        return Err("Enter a remote name (no spaces).".to_string());
    }
    if url.trim().is_empty() {
        return Err("Enter the remote URL.".to_string());
    }
    Ok(())
}

// --- Parsers (pure, unit-tested) ---

/// `rev-list --left-right --count HEAD...@{upstream}` prints
/// `<ahead>\t<behind>`.
pub fn parse_ahead_behind(text: &str) -> Option<(usize, usize)> {
    let mut parts = text.split_whitespace();
    let ahead: usize = parts.next()?.parse().ok()?;
    let behind: usize = parts.next()?.parse().ok()?;
    Some((ahead, behind))
}

pub fn parse_branches(text: &str) -> Vec<Branch> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut f = line.split('\t');
        let head = f.next().unwrap_or("");
        let Some(name) = f.next().filter(|s| !s.is_empty()) else {
            continue;
        };
        let refname = f.next().unwrap_or("");
        let upstream = f.next().filter(|s| !s.is_empty()).map(|s| s.to_string());
        // `origin/HEAD` is a symbolic pointer, not a branch to
        // check out; listing it would invite a detached HEAD.
        if name.ends_with("/HEAD") {
            continue;
        }
        out.push(Branch {
            name: name.to_string(),
            current: head.trim() == "*",
            remote: refname.starts_with("refs/remotes/"),
            upstream,
        });
    }
    out
}

pub fn parse_tags(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

pub fn parse_log(text: &str) -> Vec<CommitInfo> {
    let mut out = Vec::new();
    for record in text.split('\u{1e}') {
        let record = record.trim_matches(|c| c == '\n' || c == '\r');
        if record.is_empty() {
            continue;
        }
        let f: Vec<&str> = record.split('\u{1f}').collect();
        if f.len() < 5 {
            continue;
        }
        out.push(CommitInfo {
            hash: f[0].to_string(),
            short: f[1].to_string(),
            subject: f[2].to_string(),
            author: f[3].to_string(),
            date: f[4].to_string(),
            decorations: f.get(5).copied().unwrap_or("").to_string(),
        });
    }
    out
}

pub fn parse_stashes(text: &str) -> Vec<StashEntry> {
    let mut out = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\u{1f}').collect();
        if f.len() < 2 {
            continue;
        }
        // %gd is `stash@{N}`.
        let index = f[0]
            .strip_prefix("stash@{")
            .and_then(|s| s.strip_suffix('}'))
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(out.len());
        out.push(StashEntry {
            index,
            message: f[1].to_string(),
            date: f.get(2).copied().unwrap_or("").to_string(),
        });
    }
    out
}

pub fn parse_remotes(text: &str) -> Vec<Remote> {
    let mut out: Vec<Remote> = Vec::new();
    for line in text.lines() {
        // `name\turl (fetch)` / `name\turl (push)`
        let Some((name, rest)) = line.split_once('\t') else {
            continue;
        };
        let (url, kind) = match rest.rsplit_once(" (") {
            Some((u, k)) => (u, k.trim_end_matches(')')),
            None => (rest, "fetch"),
        };
        let entry = match out.iter_mut().find(|r| r.name == name) {
            Some(e) => e,
            None => {
                out.push(Remote {
                    name: name.to_string(),
                    fetch_url: String::new(),
                    push_url: String::new(),
                });
                out.last_mut().unwrap()
            }
        };
        if kind == "push" {
            entry.push_url = url.to_string();
        } else {
            entry.fetch_url = url.to_string();
        }
    }
    for r in &mut out {
        if r.push_url.is_empty() {
            r.push_url = r.fetch_url.clone();
        }
        if r.fetch_url.is_empty() {
            r.fetch_url = r.push_url.clone();
        }
    }
    out
}

pub fn parse_blame(text: &str) -> Vec<BlameLine> {
    let mut out = Vec::new();
    let mut hash = String::new();
    let mut author = String::new();
    let mut line_no = 0usize;
    for line in text.lines() {
        if let Some(content) = line.strip_prefix('\t') {
            out.push(BlameLine {
                hash: hash.chars().take(8).collect(),
                author: author.clone(),
                line_no,
                text: content.to_string(),
            });
        } else if let Some(a) = line.strip_prefix("author ") {
            author = a.to_string();
        } else {
            // Header: `<hash> <orig> <final> [<count>]`
            let mut parts = line.split_whitespace();
            if let (Some(h), Some(_), Some(fin)) = (parts.next(), parts.next(), parts.next()) {
                if h.len() >= 7 && h.chars().all(|c| c.is_ascii_hexdigit()) {
                    hash = h.to_string();
                    line_no = fin.parse().unwrap_or(0);
                }
            }
        }
    }
    out
}

// --- Running git (manager operations) ---

/// Run git capturing stdout+stderr together as text. Network
/// operations report progress on stderr; the Git Output panel
/// wants both, in git's own words, on success and failure.
fn run_git_text(git: &Path, dir: &Path, args: &[String]) -> Result<String, GitError> {
    let output = Command::new(git)
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                GitError::GitMissing
            } else {
                GitError::Failed(format!("cannot run git: {e}"))
            }
        })?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !stderr.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&stderr);
    }
    let text = text.trim_end().to_string();
    if output.status.success() {
        Ok(text)
    } else if text.is_empty() {
        Err(GitError::Failed(format!(
            "git exited with {}",
            output.status
        )))
    } else {
        Err(GitError::Failed(text))
    }
}

/// Run git streaming each output line to `on_line` as it
/// arrives (clone/fetch/pull/push progress), returning the
/// combined output. Still `GIT_TERMINAL_PROMPT=0`: a credential
/// prompt becomes git's plain error, never a hang.
pub fn stream_git(
    git: &Path,
    dir: &Path,
    args: &[String],
    on_line: &mut dyn FnMut(String),
) -> Result<String, GitError> {
    use std::io::{BufRead, BufReader, Read};
    let mut child = Command::new(git)
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                GitError::GitMissing
            } else {
                GitError::Failed(format!("cannot run git: {e}"))
            }
        })?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let mut readers = Vec::new();
    for pipe in [
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            // git progress uses \r updates; split on both so
            // progress lines reach the panel as they happen.
            let mut reader = BufReader::new(pipe);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        for part in String::from_utf8_lossy(&buf).split('\r') {
                            let part = part.trim_end_matches('\n');
                            if !part.is_empty() {
                                let _ = tx.send(part.to_string());
                            }
                        }
                    }
                }
            }
        }));
    }
    drop(tx);
    let mut combined = String::new();
    for line in rx {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(&line);
        on_line(line);
    }
    for r in readers {
        let _ = r.join();
    }
    let status = child
        .wait()
        .map_err(|e| GitError::Failed(format!("cannot wait for git: {e}")))?;
    if status.success() {
        Ok(combined)
    } else if combined.is_empty() {
        Err(GitError::Failed(format!("git exited with {status}")))
    } else {
        Err(GitError::Failed(combined))
    }
}

fn run_at_root(git: &Path, dir: &Path, args: &[String]) -> Result<String, GitError> {
    let root = repo_root(git, dir)?;
    run_git_text(git, &root, args)
}

pub fn diff_text(git: &Path, dir: &Path, path: &str, staged: bool) -> Result<String, GitError> {
    let root = repo_root(git, dir)?;
    if !staged {
        // `git diff` shows nothing for an untracked file; diff
        // it against /dev/null instead (exit 1 means "differs",
        // which is the expected success here).
        let st = status(git, &root)?;
        if path.ends_with('/') && st.untracked().iter().any(|e| e.path == path) {
            // A collapsed untracked directory has no file
            // diff; empty here, the panel explains why.
            return Ok(String::new());
        }
        if st.untracked().iter().any(|e| e.path == path) {
            let out = run_git(
                git,
                &root,
                &args(&["diff", "--no-color", "--no-index", "--", "/dev/null", path]),
            );
            return match out {
                Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
                Err(GitError::Failed(msg)) if msg.contains("diff --git") => Ok(msg),
                Err(e) => Err(e),
            };
        }
    }
    run_git_text(git, &root, &diff_args(path, staged))
}

pub fn commit_diff_text(git: &Path, dir: &Path, hash: &str) -> Result<String, GitError> {
    run_at_root(git, dir, &show_args(hash))
}

pub fn discard_file(
    git: &Path,
    dir: &Path,
    path: &str,
    untracked: bool,
) -> Result<String, GitError> {
    let root = repo_root(git, dir)?;
    if untracked {
        // Discarding an untracked file deletes it. The UI
        // confirms first; here we only ever remove a file,
        // never a directory tree.
        let full = root.join(path);
        if full.is_dir() {
            return Err(GitError::Failed(format!(
                "{path} is a directory — delete it from the Explorer instead."
            )));
        }
        std::fs::remove_file(&full)
            .map_err(|e| GitError::Failed(format!("cannot delete {path}: {e}")))?;
        Ok(format!("Deleted untracked {path}"))
    } else {
        run_git_text(git, &root, &discard_args(path))
    }
}

/// Apply a patch from stdin: per-hunk stage (`cached`),
/// unstage (`cached`+`reverse`) or discard (`reverse`).
pub fn apply_patch(
    git: &Path,
    dir: &Path,
    patch: &str,
    cached: bool,
    reverse: bool,
) -> Result<String, GitError> {
    use std::io::Write;
    let root = repo_root(git, dir)?;
    let mut child = Command::new(git)
        .arg("-C")
        .arg(&root)
        .args(apply_patch_args(cached, reverse))
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                GitError::GitMissing
            } else {
                GitError::Failed(format!("cannot run git: {e}"))
            }
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(patch.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|e| GitError::Failed(format!("cannot run git: {e}")))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        let msg = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(GitError::Failed(if msg.is_empty() {
            format!("git apply exited with {}", output.status)
        } else {
            msg
        }))
    }
}

pub fn fetch(git: &Path, dir: &Path, on_line: &mut dyn FnMut(String)) -> Result<String, GitError> {
    let root = repo_root(git, dir)?;
    stream_git(git, &root, &fetch_args(), on_line)
}

pub fn pull(git: &Path, dir: &Path, on_line: &mut dyn FnMut(String)) -> Result<String, GitError> {
    let root = repo_root(git, dir)?;
    // Plain refusal without an upstream, rather than git's
    // longer explanation — but only when we can tell.
    if upstream_of(git, &root).is_none() {
        return Err(GitError::Failed(
            "No upstream branch set — nothing to pull from. Push once with an upstream, or set one with `git branch --set-upstream-to`.".to_string(),
        ));
    }
    stream_git(git, &root, &pull_args(), on_line)
}

pub fn push(git: &Path, dir: &Path, on_line: &mut dyn FnMut(String)) -> Result<String, GitError> {
    let root = repo_root(git, dir)?;
    if remotes(git, &root).map(|r| r.is_empty()).unwrap_or(false) {
        return Err(GitError::Failed(
            "No remote configured — add one in the Remotes tab first.".to_string(),
        ));
    }
    stream_git(git, &root, &push_args(), on_line)
}

/// Sync = pull (fast-forward only) then push. A pull conflict
/// stops the sync and surfaces verbatim; nothing is forced.
pub fn sync(git: &Path, dir: &Path, on_line: &mut dyn FnMut(String)) -> Result<String, GitError> {
    let pulled = pull(git, dir, on_line)?;
    let pushed = push(git, dir, on_line)?;
    Ok([pulled, pushed]
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n"))
}

pub fn clone_repo(
    git: &Path,
    url: &str,
    dest: &Path,
    shallow: bool,
    submodules: bool,
    on_line: &mut dyn FnMut(String),
) -> Result<String, GitError> {
    validate_clone(url, dest).map_err(GitError::Failed)?;
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&parent)
        .map_err(|e| GitError::Failed(format!("cannot create {}: {e}", parent.display())))?;
    let abs_dest = if dest.is_absolute() {
        dest.to_path_buf()
    } else {
        parent.join(dest.file_name().unwrap_or(dest.as_os_str()))
    };
    stream_git(
        git,
        &parent,
        &clone_args(url.trim(), &abs_dest, shallow, submodules),
        on_line,
    )
}

pub fn branches(git: &Path, dir: &Path) -> Result<Vec<Branch>, GitError> {
    Ok(parse_branches(&run_at_root(git, dir, &branches_args())?))
}

pub fn checkout(git: &Path, dir: &Path, name: &str) -> Result<String, GitError> {
    run_at_root(git, dir, &checkout_args(name))
}

pub fn create_branch(git: &Path, dir: &Path, name: &str) -> Result<String, GitError> {
    validate_branch_name(name).map_err(GitError::Failed)?;
    run_at_root(git, dir, &create_branch_args(name.trim()))
}

pub fn delete_branch(git: &Path, dir: &Path, name: &str, force: bool) -> Result<String, GitError> {
    run_at_root(git, dir, &delete_branch_args(name, force))
}

pub fn tags(git: &Path, dir: &Path) -> Result<Vec<String>, GitError> {
    Ok(parse_tags(&run_at_root(git, dir, &tags_args())?))
}

pub fn log(
    git: &Path,
    dir: &Path,
    limit: usize,
    path: Option<&str>,
) -> Result<Vec<CommitInfo>, GitError> {
    Ok(parse_log(&run_at_root(git, dir, &log_args(limit, path))?))
}

pub fn stashes(git: &Path, dir: &Path) -> Result<Vec<StashEntry>, GitError> {
    Ok(parse_stashes(&run_at_root(git, dir, &stash_list_args())?))
}

pub fn stash_push(git: &Path, dir: &Path, message: &str) -> Result<String, GitError> {
    run_at_root(git, dir, &stash_push_args(message))
}

pub fn stash_pop(git: &Path, dir: &Path, index: usize) -> Result<String, GitError> {
    run_at_root(git, dir, &stash_pop_args(index))
}

pub fn stash_apply(git: &Path, dir: &Path, index: usize) -> Result<String, GitError> {
    run_at_root(git, dir, &stash_apply_args(index))
}

pub fn stash_drop(git: &Path, dir: &Path, index: usize) -> Result<String, GitError> {
    run_at_root(git, dir, &stash_drop_args(index))
}

pub fn remotes(git: &Path, dir: &Path) -> Result<Vec<Remote>, GitError> {
    Ok(parse_remotes(&run_at_root(git, dir, &remotes_args())?))
}

pub fn remote_add(git: &Path, dir: &Path, name: &str, url: &str) -> Result<String, GitError> {
    validate_remote(name, url).map_err(GitError::Failed)?;
    run_at_root(git, dir, &remote_add_args(name.trim(), url.trim()))
}

pub fn remote_remove(git: &Path, dir: &Path, name: &str) -> Result<String, GitError> {
    run_at_root(git, dir, &remote_remove_args(name))
}

pub fn blame(git: &Path, dir: &Path, path: &str) -> Result<Vec<BlameLine>, GitError> {
    Ok(parse_blame(&run_at_root(git, dir, &blame_args(path))?))
}

/// The current branch's upstream (`origin/main`), if one is set.
pub fn upstream_of(git: &Path, dir: &Path) -> Option<String> {
    let out = run_git(git, dir, &upstream_args()).ok()?;
    let name = String::from_utf8_lossy(&out).trim().to_string();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// Full manager snapshot. Status is required; the rest are
/// best-effort (an empty repo has no log, a fresh clone may
/// have no stashes — those are empty lists, not errors).
pub fn snapshot(git: &Path, dir: &Path) -> Result<GitSnapshot, GitError> {
    let status = status(git, dir)?;
    let root = status.root.clone();
    let numstat = |staged: bool| {
        run_git(git, &root, &numstat_args(staged))
            .map(|out| parse_numstat(&String::from_utf8_lossy(&out)))
            .unwrap_or_default()
    };
    // Untracked stats: line count of the file itself (the
    // mockup shows +48 on a new notes file). Capped read;
    // binary (NUL byte) or unreadable files get no stats.
    let untracked_stats = status
        .untracked()
        .iter()
        // Collapsed untracked directories have no single-file
        // line count; reading one would just fail anyway.
        .filter(|entry| !entry.path.ends_with('/'))
        .map(|entry| {
            let additions = std::fs::read(root.join(&entry.path))
                .ok()
                .and_then(|bytes| {
                    if bytes.len() > 1_000_000 || bytes.contains(&0) {
                        None
                    } else {
                        Some(
                            bytes.iter().filter(|b| **b == b'\n').count()
                                + usize::from(!bytes.is_empty() && !bytes.ends_with(b"\n")),
                        )
                    }
                });
            FileStat {
                path: entry.path.clone(),
                additions,
                deletions: additions.map(|_| 0),
            }
        })
        .collect();
    let author = run_git(git, &root, &args(&["config", "user.name"]))
        .ok()
        .map(|out| String::from_utf8_lossy(&out).trim().to_string())
        .filter(|name| !name.is_empty());
    Ok(GitSnapshot {
        branches: branches(git, &root).unwrap_or_default(),
        tags: tags(git, &root).unwrap_or_default(),
        log: log(git, &root, 50, None).unwrap_or_default(),
        stashes: stashes(git, &root).unwrap_or_default(),
        remotes: remotes(git, &root).unwrap_or_default(),
        staged_stats: numstat(true),
        unstaged_stats: numstat(false),
        untracked_stats,
        author,
        status,
    })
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
            upstream: None,
            ahead: 0,
            behind: 0,
            entries: vec![
                entry("a.rs", 'M', 'M'),
                entry("b.rs", 'A', ' '),
                entry("c.rs", ' ', 'D'),
                entry("d.txt", '?', '?'),
            ],
            hidden_untracked: Vec::new(),
        };
        let paths = |list: Vec<&GitEntry>| list.iter().map(|e| e.path.clone()).collect::<Vec<_>>();
        assert_eq!(paths(status.staged()), vec!["a.rs", "b.rs"]);
        assert_eq!(paths(status.unstaged()), vec!["a.rs", "c.rs"]);
        assert_eq!(paths(status.untracked()), vec!["d.txt"]);
        assert!(!status.is_clean());
    }

    #[test]
    fn noise_prefix_shapes() {
        assert_eq!(
            noise_prefix("target/"),
            Some(("target/".into(), HiddenReason::BuildOutput))
        );
        assert_eq!(
            noise_prefix("target/debug/app"),
            Some(("target/".into(), HiddenReason::BuildOutput))
        );
        assert_eq!(
            noise_prefix("crates/x/target/debug/app"),
            Some(("crates/x/target/".into(), HiddenReason::BuildOutput))
        );
        assert_eq!(
            noise_prefix(".git/config"),
            Some((".git/".into(), HiddenReason::GitInternal))
        );
        // Files merely named target/.git, and lookalikes, stay.
        assert_eq!(noise_prefix("target"), None);
        assert_eq!(noise_prefix(".git"), None);
        assert_eq!(noise_prefix("src/target.rs"), None);
        assert_eq!(noise_prefix("targets/app"), None);
        assert_eq!(noise_prefix("newdir/file.txt"), None);
    }

    #[test]
    fn partition_hides_only_untracked_noise() {
        let entries = vec![
            entry("target/", '?', '?'),
            entry("crates/x/target/debug/a", '?', '?'),
            entry("crates/x/target/debug/b", '?', '?'),
            entry("src/new.rs", '?', '?'),
            entry("newdir/", '?', '?'),
            // Staged/tracked target files stay visible.
            entry("target/kept.txt", 'A', ' '),
            entry("src/main.rs", ' ', 'M'),
        ];
        let (kept, hidden) = partition_untracked_noise(entries);
        let kept_paths: Vec<&str> = kept.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(
            kept_paths,
            vec!["src/new.rs", "newdir/", "target/kept.txt", "src/main.rs"]
        );
        assert_eq!(hidden.len(), 2);
        // Collapsed directory: count filled later from disk.
        assert_eq!(hidden[0].path, "target/");
        assert_eq!(hidden[0].count, None);
        // Individually listed files: exact count.
        assert_eq!(hidden[1].path, "crates/x/target/");
        assert_eq!(hidden[1].count, Some(2));
        assert_eq!(
            hidden[1].summary(),
            "crates/x/target/ — 2 build output files hidden (add crates/x/target/ to .gitignore)"
        );
    }

    #[test]
    fn untracked_display_caps_with_summary_count() {
        let entries: Vec<GitEntry> = (0..UNTRACKED_DISPLAY_CAP + 5)
            .map(|i| entry(&format!("f{i}.txt"), '?', '?'))
            .collect();
        let refs: Vec<&GitEntry> = entries.iter().collect();
        let (visible, summarised) = untracked_display(&refs);
        assert_eq!(visible.len(), UNTRACKED_DISPLAY_CAP);
        assert_eq!(summarised, 5);
        let (visible, summarised) = untracked_display(&refs[..3]);
        assert_eq!(visible.len(), 3);
        assert_eq!(summarised, 0);
    }

    #[test]
    fn count_files_capped_counts_and_caps() {
        let dir =
            std::env::temp_dir().join(format!("rustide-test-gitcount-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("debug/deps")).unwrap();
        fs::write(dir.join("debug/app"), "x").unwrap();
        fs::write(dir.join("debug/deps/lib.rlib"), "x").unwrap();
        fs::write(dir.join(".rustc_info.json"), "x").unwrap();
        assert_eq!(count_files_capped(&dir, 100), Some(3));
        assert_eq!(count_files_capped(&dir, 2), None);
        assert_eq!(count_files_capped(&dir.join("missing"), 100), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn command_construction() {
        assert_eq!(
            status_args(),
            vec!["status", "--porcelain=v1", "-z", "--untracked-files=normal"]
        );
        let paths = vec!["src/main.rs".to_string(), "a b.txt".to_string()];
        assert_eq!(
            stage_args(&paths),
            vec!["add", "--", "src/main.rs", "a b.txt"]
        );
        assert_eq!(
            stage_all_args(),
            vec![
                "add",
                "-A",
                "--",
                ".",
                ":(exclude)target",
                ":(exclude,glob)**/target/**"
            ]
        );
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
    fn amend_args_and_validation() {
        assert_eq!(
            commit_amend_args(""),
            vec!["commit", "--amend", "--no-edit"]
        );
        assert_eq!(
            commit_amend_args(" new subject "),
            vec!["commit", "--amend", "-m", "new subject"]
        );
        assert!(validate_amend(0, "").is_err());
        assert!(validate_amend(0, "reword").is_ok());
        assert!(validate_amend(2, "").is_ok());
    }

    #[test]
    fn numstat_parsing_binary_and_rename() {
        let stats = parse_numstat(
            "36\t8\tsrc/app.rs\n-\t-\tassets/icon.png\n2\t1\tsrc/{old.rs => new.rs}\n",
        );
        assert_eq!(stats.len(), 3);
        assert_eq!(stats[0].additions, Some(36));
        assert_eq!(stats[0].deletions, Some(8));
        assert_eq!(stats[1].additions, None);
        assert_eq!(stats[2].path, "src/new.rs");
        assert_eq!(numstat_args(true), vec!["diff", "--numstat", "--cached"]);
        assert_eq!(numstat_args(false), vec!["diff", "--numstat"]);
    }

    #[test]
    fn remote_slug_forms() {
        assert_eq!(
            remote_slug("git@github.com:infektedpc/RustyIDE.git"),
            "github.com/infektedpc/RustyIDE"
        );
        assert_eq!(
            remote_slug("https://github.com/infektedpc/rustide.git"),
            "github.com/infektedpc/rustide"
        );
        assert_eq!(remote_slug("/home/user/repo"), "/home/user/repo");
    }

    #[test]
    fn diff_line_numbers_are_real() {
        let raw = "diff --git a/src/app.rs b/src/app.rs\n--- a/src/app.rs\n+++ b/src/app.rs\n@@ -412,3 +412,4 @@ fn git_panel()\n context\n-old\n+new one\n+new two\n tail\n";
        let files = parse_unified_diff(raw);
        let hunk = &files[0].hunks[0];
        assert_eq!(
            unified_line_numbers(hunk),
            vec![
                (Some(412), Some(412)),
                (Some(413), None),
                (None, Some(413)),
                (None, Some(414)),
                (Some(414), Some(415)),
            ]
        );
        let rows = split_hunk_numbered_rows(hunk);
        assert_eq!(rows[1].0, Some(413));
        assert_eq!(rows[1].2, Some(413));
        assert_eq!(rows[2].0, None);
        assert_eq!(rows[2].2, Some(414));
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
        // --untracked-files=normal collapses the wholly
        // untracked src/ directory to one entry.
        assert_eq!(st.untracked().len(), 1);
        assert_eq!(st.untracked()[0].path, "src/");
        assert!(st.branch.is_some());

        stage(&git, &base, &["src/".to_string()]).unwrap();
        let st = status(&git, &base).unwrap();
        assert_eq!(st.staged().len(), 1);

        // Unstage before the first commit (fallback path).
        unstage(&git, &base, &["src/main.rs".to_string()]).unwrap();
        let st = status(&git, &base).unwrap();
        assert_eq!(st.untracked().len(), 1);
        assert_eq!(st.untracked()[0].path, "src/");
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

        // Build noise without a .gitignore: target/ collapses
        // into one hidden summary with an on-disk count, real
        // untracked files stay listed, Stage-all skips target/.
        fs::create_dir_all(base.join("target/debug/deps")).unwrap();
        fs::write(base.join("target/debug/app"), "x").unwrap();
        fs::write(base.join("target/debug/deps/lib.rlib"), "x").unwrap();
        fs::write(base.join("target/.rustc_info.json"), "x").unwrap();
        fs::write(base.join("loose.txt"), "hi\n").unwrap();
        let st = status(&git, &base).unwrap();
        assert_eq!(st.untracked().len(), 1);
        assert_eq!(st.untracked()[0].path, "loose.txt");
        assert_eq!(st.hidden_untracked.len(), 1);
        assert_eq!(st.hidden_untracked[0].path, "target/");
        assert_eq!(st.hidden_untracked[0].count, Some(3));
        stage_all(&git, &base).unwrap();
        let st = status(&git, &base).unwrap();
        assert_eq!(st.staged().len(), 1);
        assert_eq!(st.staged()[0].path, "loose.txt");
        assert_eq!(st.hidden_untracked.len(), 1);
        // With a .gitignore, git itself excludes target/: no
        // summary line needed at all.
        fs::write(base.join(".gitignore"), "target/\n").unwrap();
        let st = status(&git, &base).unwrap();
        assert!(st.hidden_untracked.is_empty());
        assert_eq!(st.untracked().len(), 1);
        assert_eq!(st.untracked()[0].path, ".gitignore");

        let _ = fs::remove_dir_all(&base);
    }

    // --- Git manager round ---

    #[test]
    fn parse_diff_hunks_rename_binary_no_newline() {
        let text = "\
diff --git a/src/main.rs b/src/main.rs
index 111..222 100644
--- a/src/main.rs
+++ b/src/main.rs
@@ -1,3 +1,3 @@ fn main
 fn main() {
-    old();
+    new();
 }
\\ No newline at end of file
diff --git a/old name.txt b/new name.txt
similarity index 90%
rename from old name.txt
rename to new name.txt
--- a/old name.txt
+++ b/new name.txt
@@ -1 +1 @@
-a
+b
diff --git a/logo.png b/logo.png
index 333..444 100644
Binary files a/logo.png and b/logo.png differ
";
        let files = parse_unified_diff(text);
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].display_path(), "src/main.rs");
        assert_eq!(files[0].additions(), 1);
        assert_eq!(files[0].deletions(), 1);
        let hunk = &files[0].hunks[0];
        assert_eq!(
            (
                hunk.old_start,
                hunk.old_lines,
                hunk.new_start,
                hunk.new_lines
            ),
            (1, 3, 1, 3)
        );
        assert_eq!(hunk.lines.last().unwrap().kind, DiffLineKind::Meta);
        assert_eq!(files[1].old_path, "old name.txt");
        assert_eq!(files[1].new_path, "new name.txt");
        assert!(files[2].binary);
        assert!(files[2].hunks.is_empty());
        // One-hunk patch rebuild keeps header + hunk verbatim.
        let patch = build_hunk_patch(&files[0], hunk);
        assert!(patch.starts_with("diff --git a/src/main.rs"));
        assert!(patch.contains("@@ -1,3 +1,3 @@"));
        assert!(patch.contains("-    old();"));
        assert!(patch.ends_with("\\ No newline at end of file\n"));
        // Split rows pair the removal with the addition.
        let rows = split_hunk_rows(hunk);
        assert!(rows.contains(&(
            Some("    old();".to_string()),
            Some("    new();".to_string())
        )));
        assert!(parse_unified_diff("").is_empty());
        assert!(parse_unified_diff("commit abc\n\n    message\n").is_empty());
    }

    #[test]
    fn manager_parsers() {
        assert_eq!(parse_ahead_behind("3\t2\n"), Some((3, 2)));
        assert_eq!(parse_ahead_behind(""), None);
        let branches = parse_branches(
            "*\tmain\trefs/heads/main\torigin/main\n \tfeature\trefs/heads/feature\t\n \torigin/main\trefs/remotes/origin/main\t\n \torigin/HEAD\trefs/remotes/origin/HEAD\t\n",
        );
        assert_eq!(branches.len(), 3);
        assert!(branches[0].current && !branches[0].remote);
        assert_eq!(branches[0].upstream.as_deref(), Some("origin/main"));
        assert!(branches[2].remote);
        assert_eq!(parse_tags("v2\nv1\n\n"), vec!["v2", "v1"]);
        let log = parse_log(
            "abc123full\u{1f}abc123\u{1f}fix it\u{1f}Alex\u{1f}2026-12-12\u{1f}HEAD -> main, origin/main\u{1e}\ndef456full\u{1f}def456\u{1f}older\u{1f}Blair\u{1f}2026-12-11\u{1f}\u{1e}",
        );
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].subject, "fix it");
        assert_eq!(log[0].decorations, "HEAD -> main, origin/main");
        let stashes = parse_stashes("stash@{0}\u{1f}On main: wip\u{1f}2026-12-12 10:00:00 -0700\nstash@{1}\u{1f}On main: older\u{1f}2026-12-11 09:00:00 -0700\n");
        assert_eq!(stashes.len(), 2);
        assert_eq!(stashes[1].index, 1);
        let remotes = parse_remotes(
            "origin\thttps://example.com/r.git (fetch)\norigin\thttps://example.com/r.git (push)\nupstream\tgit@example.com:r.git (fetch)\n",
        );
        assert_eq!(remotes.len(), 2);
        assert_eq!(remotes[0].push_url, "https://example.com/r.git");
        assert_eq!(remotes[1].push_url, "git@example.com:r.git");
        let blame = parse_blame(
            "abc1234567890abc1234567890abc1234567890a 1 1 1\nauthor Alex\nauthor-time 1\nfilename src/main.rs\n\tfn main() {}\n",
        );
        assert_eq!(blame.len(), 1);
        assert_eq!(blame[0].author, "Alex");
        assert_eq!(blame[0].text, "fn main() {}");
        assert_eq!(blame[0].line_no, 1);
    }

    #[test]
    fn manager_command_construction_and_validation() {
        assert_eq!(
            diff_args("a b.rs", false),
            vec!["diff", "--no-color", "--", "a b.rs"]
        );
        assert_eq!(
            diff_args("a.rs", true),
            vec!["diff", "--no-color", "--cached", "--", "a.rs"]
        );
        assert_eq!(fetch_args(), vec!["fetch", "--all", "--prune"]);
        assert_eq!(pull_args(), vec!["pull", "--ff-only"]);
        assert_eq!(push_args(), vec!["push"]);
        assert_eq!(
            clone_args("https://example.com/r.git", Path::new("/tmp/r"), true, true),
            vec![
                "clone",
                "--progress",
                "--depth",
                "1",
                "--recurse-submodules",
                "--",
                "https://example.com/r.git",
                "/tmp/r"
            ]
        );
        assert_eq!(delete_branch_args("x", false), vec!["branch", "-d", "x"]);
        assert_eq!(delete_branch_args("x", true), vec!["branch", "-D", "x"]);
        assert_eq!(stash_pop_args(2), vec!["stash", "pop", "stash@{2}"]);
        assert_eq!(
            apply_patch_args(true, true),
            vec!["apply", "--cached", "--reverse", "-"]
        );
        assert!(validate_clone("", Path::new("/tmp/x")).is_err());
        assert!(validate_clone("url", Path::new("")).is_err());
        assert!(validate_branch_name("feature/x").is_ok());
        assert!(validate_branch_name("-bad").is_err());
        assert!(validate_branch_name("a..b").is_err());
        assert!(validate_branch_name("has space").is_err());
        assert!(validate_remote("origin", "url").is_ok());
        assert!(validate_remote("bad name", "url").is_err());
        assert!(validate_remote("origin", "").is_err());
        // Conflict shapes.
        assert!(entry("a", 'U', 'U').is_conflicted());
        assert!(entry("a", 'A', 'A').is_conflicted());
        assert!(!entry("a", 'M', 'M').is_conflicted());
    }

    /// Live manager round trip: bare remote + clone, commit,
    /// push, second clone commits + pushes, first pulls,
    /// ahead/behind, branch create/checkout/delete, stash
    /// push/pop, diff + per-hunk stage, blame, remotes.
    /// Ignored by default; run with
    /// `cargo test -p rustide-core live_git_manager -- --ignored`.
    #[test]
    #[ignore]
    fn live_git_manager_round_trip() {
        let Some(git) = find_git() else {
            return;
        };
        // /tmp is a 512 MB tmpfs: probe under workspace target/.
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/git-manager-live")
            .join(format!("{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let bare = base.join("remote.git");
        let seed = base.join("seed");
        run_git(
            &git,
            &base,
            &args(&["init", "-q", "-b", "main", "--bare", bare.to_str().unwrap()]),
        )
        .unwrap();
        fs::create_dir_all(seed.join("src")).unwrap();
        run_git(&git, &seed, &args(&["init", "-q", "-b", "main"])).unwrap();
        for (k, v) in [
            ("user.email", "t@example.com"),
            ("user.name", "RustyIDE Test"),
        ] {
            run_git(&git, &seed, &args(&["config", k, v])).unwrap();
        }
        fs::write(
            seed.join("src/main.rs"),
            (0..20)
                .map(|i| format!("fn f{i}() {{}}\n"))
                .collect::<String>(),
        )
        .unwrap();
        stage_all(&git, &seed).unwrap();
        commit(&git, &seed, "initial").unwrap();
        run_git(
            &git,
            &seed,
            &args(&["remote", "add", "origin", bare.to_str().unwrap()]),
        )
        .unwrap();
        run_git(&git, &seed, &args(&["push", "-q", "-u", "origin", "main"])).unwrap();

        // Clone from the bare repo (streamed progress lines).
        let work = base.join("work");
        let mut lines = Vec::new();
        clone_repo(
            &git,
            bare.to_str().unwrap(),
            &work,
            false,
            false,
            &mut |l| lines.push(l),
        )
        .unwrap();
        assert!(work.join("src/main.rs").exists());
        for (k, v) in [
            ("user.email", "t@example.com"),
            ("user.name", "RustyIDE Test"),
        ] {
            run_git(&git, &work, &args(&["config", k, v])).unwrap();
        }
        let snap = snapshot(&git, &work).unwrap();
        assert_eq!(snap.status.branch.as_deref(), Some("main"));
        assert_eq!(snap.status.upstream.as_deref(), Some("origin/main"));
        assert_eq!((snap.status.ahead, snap.status.behind), (0, 0));
        assert_eq!(snap.remotes.len(), 1);
        assert_eq!(snap.log.len(), 1);
        assert!(snap.branches.iter().any(|b| b.current && b.name == "main"));
        assert!(snap.branches.iter().any(|b| b.remote));

        // Commit + push from work; ahead count before push.
        fs::write(work.join("README.md"), "# hi\n").unwrap();
        stage_all(&git, &work).unwrap();
        commit(&git, &work, "add readme").unwrap();
        let st = status(&git, &work).unwrap();
        assert_eq!((st.ahead, st.behind), (1, 0));
        let mut out_lines = Vec::new();
        push(&git, &work, &mut |l| out_lines.push(l)).unwrap();
        assert_eq!(status(&git, &work).unwrap().ahead, 0);

        // Seed commits + pushes; work fetches (behind 1), pulls.
        // Seed first pulls the readme commit work pushed.
        run_git(&git, &seed, &args(&["pull", "-q", "--ff-only"])).unwrap();
        fs::write(seed.join("NOTES.md"), "notes\n").unwrap();
        stage_all(&git, &seed).unwrap();
        commit(&git, &seed, "notes").unwrap();
        run_git(&git, &seed, &args(&["push", "-q"])).unwrap();
        fetch(&git, &work, &mut |_| {}).unwrap();
        assert_eq!(status(&git, &work).unwrap().behind, 1);
        pull(&git, &work, &mut |_| {}).unwrap();
        assert!(work.join("NOTES.md").exists());
        assert_eq!(status(&git, &work).unwrap().behind, 0);

        // Branches: create (checks out), back, delete.
        create_branch(&git, &work, "feature/x").unwrap();
        assert_eq!(
            status(&git, &work).unwrap().branch.as_deref(),
            Some("feature/x")
        );
        checkout(&git, &work, "main").unwrap();
        delete_branch(&git, &work, "feature/x", false).unwrap();
        assert!(!branches(&git, &work)
            .unwrap()
            .iter()
            .any(|b| b.name == "feature/x"));

        // Diff + per-hunk stage: two far-apart edits, stage one.
        let mut text = fs::read_to_string(work.join("src/main.rs")).unwrap();
        text = text.replace("fn f0() {}", "fn f0() { println!(\"a\"); }");
        text = text.replace("fn f19() {}", "fn f19() { println!(\"h\"); }");
        fs::write(work.join("src/main.rs"), &text).unwrap();
        let raw = diff_text(&git, &work, "src/main.rs", false).unwrap();
        let files = parse_unified_diff(&raw);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].hunks.len(), 2, "diff was:\n{raw}");
        let patch = build_hunk_patch(&files[0], &files[0].hunks[0]);
        apply_patch(&git, &work, &patch, true, false).unwrap();
        let staged_raw = diff_text(&git, &work, "src/main.rs", true).unwrap();
        assert!(staged_raw.contains("println!(\"a\")"));
        assert!(!staged_raw.contains("println!(\"h\")"));
        // Unstage the hunk again, then discard the file.
        let staged_files = parse_unified_diff(&staged_raw);
        let unpatch = build_hunk_patch(&staged_files[0], &staged_files[0].hunks[0]);
        apply_patch(&git, &work, &unpatch, true, true).unwrap();
        assert!(diff_text(&git, &work, "src/main.rs", true)
            .unwrap()
            .is_empty());
        discard_file(&git, &work, "src/main.rs", false).unwrap();
        assert!(status(&git, &work).unwrap().is_clean());

        // Stash push/pop with an untracked file.
        fs::write(work.join("scratch.txt"), "scratch\n").unwrap();
        stash_push(&git, &work, "wip scratch").unwrap();
        assert!(!work.join("scratch.txt").exists());
        let list = stashes(&git, &work).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].message.contains("wip scratch"));
        stash_pop(&git, &work, 0).unwrap();
        assert!(work.join("scratch.txt").exists());
        discard_file(&git, &work, "scratch.txt", true).unwrap();
        assert!(!work.join("scratch.txt").exists());

        // Blame + file history + remotes add/remove + tags.
        let blame_lines = blame(&git, &work, "src/main.rs").unwrap();
        assert_eq!(blame_lines.len(), 20);
        assert_eq!(blame_lines[0].author, "RustyIDE Test");
        let history = log(&git, &work, 10, Some("src/main.rs")).unwrap();
        assert_eq!(history.len(), 1);
        let shown = commit_diff_text(&git, &work, &history[0].hash).unwrap();
        assert!(shown.contains("fn f0() {}"));
        remote_add(&git, &work, "backup", bare.to_str().unwrap()).unwrap();
        assert_eq!(remotes(&git, &work).unwrap().len(), 2);
        remote_remove(&git, &work, "backup").unwrap();
        assert_eq!(remotes(&git, &work).unwrap().len(), 1);
        run_git(&git, &work, &args(&["tag", "v1.0"])).unwrap();
        assert_eq!(tags(&git, &work).unwrap(), vec!["v1.0"]);

        // Clone refusal: non-empty destination.
        let err = clone_repo(
            &git,
            bare.to_str().unwrap(),
            &work,
            false,
            false,
            &mut |_| {},
        )
        .unwrap_err();
        assert!(err.to_string().contains("not empty"), "err: {err}");

        let _ = fs::remove_dir_all(&base);
    }
}
