//! Package builder (backlog round 4): turn the open project
//! into a distributable `.deb`, the way Gambas's package
//! builder turns a Gambas project into an installable package.
//!
//! The app crate runs `cargo build --release` through the
//! existing runner (streamed to the Terminal, never blocking
//! the UI) and only calls [`assemble_deb`] when that build
//! exits green — a failed build never packages a stale binary.
//! Everything here is the packaging half: metadata from the
//! project's `Cargo.toml`, the `DEBIAN/control` and `.desktop`
//! files, staging the tree, and building the archive.
//!
//! Archive choice: `dpkg-deb --build --root-owner-group` when
//! `dpkg-deb` is installed (it validates the tree — permissions,
//! control fields — and compresses). When it is missing, the
//! `.deb` is constructed directly: a `.deb` is an `ar` archive
//! holding `debian-binary`, `control.tar` and `data.tar`, and
//! dpkg accepts uncompressed tar members, so a small ustar
//! writer is all the fallback needs. No new dependencies
//! either way, and the fallback output is verified against
//! `dpkg-deb --info` in the tests. AppImage / Flatpak /
//! rustpack are not this round.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::git::find_git;

/// Maintainer used when git config has no identity. Clearly a
/// placeholder, never a hardcoded person's name: set
/// `git config user.name` / `user.email` and the package uses
/// that instead.
pub const DEFAULT_MAINTAINER: &str = "Unknown Maintainer <unknown@localhost>";

/// Package metadata read from a project's `Cargo.toml`.
/// `version` / `description` are `None` when the manifest does
/// not carry them as plain strings (missing, or inherited via
/// `version.workspace = true` — [`plan_package`] then looks in
/// the parent workspace manifest).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageMetadata {
    pub name: String,
    pub version: Option<String>,
    pub description: Option<String>,
    /// Binary file name: the first `[[bin]] name` when the
    /// manifest declares one, else the package name.
    pub binary_name: String,
}

/// Everything needed to assemble one `.deb`, resolved and
/// validated up front so the assembly step cannot half-fail on
/// metadata. The release binary itself is checked in
/// [`assemble_deb`], after the build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackagePlan {
    pub project_dir: PathBuf,
    pub metadata: PackageMetadata,
    /// Debian package name (lowercase, `-` separators).
    pub package_name: String,
    /// Debian version string.
    pub version: String,
    /// Resolved description (never empty).
    pub description: String,
    /// True when `description` is the plain generated line
    /// because `Cargo.toml` had none — the UI says so.
    pub description_generated: bool,
    /// Debian architecture (`amd64`, `arm64`, …).
    pub arch: String,
    pub maintainer: String,
    /// True when `maintainer` came from git config.
    pub maintainer_from_git: bool,
    /// `<project>/target/release/<binary_name>`.
    pub binary_path: PathBuf,
    /// `<project>/dist/<package>_<version>_<arch>.deb`.
    pub output_path: PathBuf,
    /// Project icon asset, when one exists. `None` means the
    /// `.desktop` file omits `Icon=` — no placeholder is faked.
    pub icon: Option<PathBuf>,
}

/// A finished package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageOutput {
    pub path: PathBuf,
    pub size_bytes: u64,
    /// True when `dpkg-deb` built it; false for the hand-rolled
    /// ar/ustar fallback.
    pub used_dpkg_deb: bool,
    pub description_generated: bool,
    pub icon_included: bool,
    pub maintainer: String,
    pub maintainer_from_git: bool,
}

/// Why packaging did not happen. The UI turns each variant
/// into one plain console line; nothing here is a crash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageError {
    /// No `Cargo.toml` in the project folder.
    NotAProject(PathBuf),
    /// `Cargo.toml` exists but the metadata cannot package
    /// (no name, no version anywhere, unusable name).
    Metadata(String),
    /// The release binary is not there — the build failed, was
    /// stopped, or never ran. Refusing beats packaging stale.
    BinaryMissing(PathBuf),
    /// Something ran and failed; carries the plain reason.
    Failed(String),
}

impl fmt::Display for PackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PackageError::NotAProject(dir) => write!(
                f,
                "{} has no Cargo.toml — not a Rust project, nothing to package.",
                dir.display()
            ),
            PackageError::Metadata(msg) => write!(f, "Cannot package: {msg}"),
            PackageError::BinaryMissing(path) => write!(
                f,
                "Release binary {} not found — the release build must succeed first; \
                 not packaging a stale binary.",
                path.display()
            ),
            PackageError::Failed(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for PackageError {}

// --- Cargo.toml metadata (hand parser, no toml dependency;
// --- same shape as dap.rs's binary_name_from_cargo_toml) ---

/// One `key = "value"` string from a manifest section, or
/// `None` when the key is absent or not a plain string
/// (`version.workspace = true`, `version = { workspace = true }`).
fn section_string(text: &str, section: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_section = line == section;
            continue;
        }
        if !in_section {
            continue;
        }
        let Some(rest) = line.strip_prefix(key) else {
            continue;
        };
        let rest = rest.trim_start();
        // The key must end here: `name` must not match
        // `name.workspace` or `namesake`.
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        return parse_toml_string(rest.trim());
    }
    None
}

/// Parse a TOML basic (`"…"`, with the common escapes) or
/// literal (`'…'`) string at the start of `rest`. Anything
/// else (table, bool, array) is `None`.
fn parse_toml_string(rest: &str) -> Option<String> {
    if let Some(inner) = rest.strip_prefix('\'') {
        let end = inner.find('\'')?;
        let value = &inner[..end];
        return (!value.is_empty()).then(|| value.to_string());
    }
    let inner = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Read package metadata from `Cargo.toml` text. The name is
/// required; version/description may be `None` (missing or
/// workspace-inherited — resolved by [`plan_package`]).
pub fn parse_cargo_metadata(text: &str) -> Result<PackageMetadata, PackageError> {
    let name = section_string(text, "[package]", "name")
        .ok_or_else(|| PackageError::Metadata("Cargo.toml has no [package] name.".to_string()))?;
    let binary_name = section_string(text, "[[bin]]", "name").unwrap_or_else(|| name.clone());
    Ok(PackageMetadata {
        name,
        version: section_string(text, "[package]", "version"),
        description: section_string(text, "[package]", "description"),
        binary_name,
    })
}

/// `version` / `description` from a workspace root manifest's
/// `[workspace.package]` table (for `version.workspace = true`).
fn workspace_package_values(text: &str) -> (Option<String>, Option<String>) {
    (
        section_string(text, "[workspace.package]", "version"),
        section_string(text, "[workspace.package]", "description"),
    )
}

// --- Debian naming ---

/// Cargo package name -> Debian package name: lowercase,
/// `[a-z0-9+.-]`, starting with a letter or digit. `_` and
/// anything else becomes `-`; runs of `-` collapse. May return
/// an empty/short string for an unusable name — the caller
/// refuses those.
pub fn deb_package_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        let ch = ch.to_ascii_lowercase();
        if ch.is_ascii_alphanumeric() || ch == '+' || ch == '.' {
            out.push(ch);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    // Must start with a letter or digit.
    out.trim_start_matches(|c: char| !c.is_ascii_alphanumeric())
        .to_string()
}

/// Cargo version -> Debian version: a leading `v` is dropped,
/// characters Debian forbids become `.`, and the result starts
/// with a digit (Debian requires it).
pub fn deb_version(version: &str) -> String {
    let version = version.trim();
    let version = match version.strip_prefix('v') {
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit()) => rest,
        _ => version,
    };
    let mut out: String = version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-' | '~' | ':') {
                c
            } else {
                '.'
            }
        })
        .collect();
    if !out.starts_with(|c: char| c.is_ascii_digit()) {
        out = format!("0.{out}");
    }
    out
}

/// Rust target arch -> Debian architecture name.
pub fn debian_arch(rust_arch: &str) -> String {
    match rust_arch {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "arm" => "armhf",
        "i686" | "i586" => "i386",
        other => other,
    }
    .to_string()
}

/// This machine's Debian architecture.
pub fn host_arch() -> String {
    debian_arch(std::env::consts::ARCH)
}

/// `<project>/dist/<package>_<version>_<arch>.deb`.
pub fn output_path(project_dir: &Path, package_name: &str, version: &str, arch: &str) -> PathBuf {
    project_dir
        .join("dist")
        .join(format!("{package_name}_{version}_{arch}.deb"))
}

/// Human size for the console: `812 B`, `46.2 KB`, `12.4 MB`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

// --- Maintainer ---

/// `Name <email>` from git identity parts, or the clearly
/// editable default when either part is missing.
pub fn maintainer_from(name: Option<&str>, email: Option<&str>) -> String {
    match (name, email) {
        (Some(name), Some(email)) if !name.trim().is_empty() && !email.trim().is_empty() => {
            format!("{} <{}>", name.trim(), email.trim())
        }
        _ => DEFAULT_MAINTAINER.to_string(),
    }
}

/// Maintainer for a package built from `project_dir`: the
/// user's git identity when git is installed and configured,
/// else [`DEFAULT_MAINTAINER`]. Returns `(maintainer,
/// from_git)`. Never hardcodes a person's name.
pub fn git_maintainer(project_dir: &Path) -> (String, bool) {
    let Some(git) = find_git() else {
        return (DEFAULT_MAINTAINER.to_string(), false);
    };
    let config = |key: &str| -> Option<String> {
        let out = Command::new(&git)
            .arg("-C")
            .arg(project_dir)
            .args(["config", key])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (!value.is_empty()).then_some(value)
    };
    let maintainer = maintainer_from(
        config("user.name").as_deref(),
        config("user.email").as_deref(),
    );
    let from_git = maintainer != DEFAULT_MAINTAINER;
    (maintainer, from_git)
}

// --- Generated files ---

/// `DEBIAN/control` content. `description` becomes the short
/// description (first line) plus the full text as the long
/// description when it has more to say.
pub fn control_file(
    package_name: &str,
    version: &str,
    arch: &str,
    maintainer: &str,
    description: &str,
    installed_size_kib: u64,
) -> String {
    let description = description.trim();
    let short = description.lines().next().unwrap_or(package_name).trim();
    let short = if short.is_empty() {
        package_name
    } else {
        short
    };
    let mut out = format!(
        "Package: {package_name}\n\
         Version: {version}\n\
         Section: utils\n\
         Priority: optional\n\
         Architecture: {arch}\n\
         Maintainer: {maintainer}\n\
         Installed-Size: {}\n\
         Description: {short}\n",
        installed_size_kib.max(1)
    );
    // Long description: every line indented by one space,
    // blank lines as " ." (Debian control format).
    let rest: Vec<&str> = description.lines().skip(1).collect();
    if rest.iter().any(|l| !l.trim().is_empty()) {
        for line in rest {
            if line.trim().is_empty() {
                out.push_str(" .\n");
            } else {
                out.push_str(&format!(" {}\n", line.trim()));
            }
        }
    }
    out
}

/// `usr/share/applications/<package>.desktop` content.
/// `icon_name` is `Some` only when the project really has an
/// icon asset; otherwise the `Icon=` line is omitted rather
/// than pointing at a placeholder that does not exist.
pub fn desktop_file(
    display_name: &str,
    description: &str,
    binary_name: &str,
    icon_name: Option<&str>,
) -> String {
    let comment = description.lines().next().unwrap_or("").trim();
    let mut out = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={display_name}\n"
    );
    if !comment.is_empty() {
        out.push_str(&format!("Comment={comment}\n"));
    }
    out.push_str(&format!(
        "Exec=/usr/bin/{binary_name}\n\
         Terminal=false\n\
         Categories=Utility;\n"
    ));
    if let Some(icon) = icon_name {
        out.push_str(&format!("Icon={icon}\n"));
    }
    out
}

/// A project icon asset, if one exists in the usual spots.
/// PNG or SVG only — those are what the hicolor theme dirs
/// below can hold honestly.
pub fn find_icon(project_dir: &Path, package_name: &str, binary_name: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for stem in [package_name, binary_name, "icon"] {
        for ext in ["png", "svg"] {
            candidates.push(project_dir.join(format!("{stem}.{ext}")));
            candidates.push(project_dir.join("assets").join(format!("{stem}.{ext}")));
            candidates.push(
                project_dir
                    .join("assets")
                    .join("icons")
                    .join(format!("{stem}.{ext}")),
            );
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Where an icon installs inside the package, and the `Icon=`
/// name that points at it: PNG -> hicolor 256x256, SVG ->
/// hicolor scalable.
fn icon_install_path(package_name: &str, icon: &Path) -> (String, String) {
    let is_svg = icon
        .extension()
        .map(|e| e.eq_ignore_ascii_case("svg"))
        .unwrap_or(false);
    if is_svg {
        (
            format!("usr/share/icons/hicolor/scalable/apps/{package_name}.svg"),
            package_name.to_string(),
        )
    } else {
        (
            format!("usr/share/icons/hicolor/256x256/apps/{package_name}.png"),
            package_name.to_string(),
        )
    }
}

// --- Plan + assemble ---

/// Resolve and validate everything packaging needs from the
/// project on disk. Does not check the release binary — that
/// is [`assemble_deb`]'s job, after the build.
pub fn plan_package(
    project_dir: &Path,
    maintainer: &str,
    maintainer_from_git: bool,
) -> Result<PackagePlan, PackageError> {
    let manifest = project_dir.join("Cargo.toml");
    let text = fs::read_to_string(&manifest)
        .map_err(|_| PackageError::NotAProject(project_dir.to_path_buf()))?;
    let mut metadata = parse_cargo_metadata(&text)?;
    // Workspace-inherited version/description: look one level
    // up for a [workspace.package] table.
    if metadata.version.is_none() || metadata.description.is_none() {
        if let Some(parent) = project_dir.parent() {
            if let Ok(parent_text) = fs::read_to_string(parent.join("Cargo.toml")) {
                let (version, description) = workspace_package_values(&parent_text);
                if metadata.version.is_none() {
                    metadata.version = version;
                }
                if metadata.description.is_none() {
                    metadata.description = description;
                }
            }
        }
    }
    let version = metadata.version.clone().ok_or_else(|| {
        PackageError::Metadata(
            "Cargo.toml has no [package] version (and no workspace version to inherit)."
                .to_string(),
        )
    })?;
    let package_name = deb_package_name(&metadata.name);
    if package_name.len() < 2 {
        return Err(PackageError::Metadata(format!(
            "package name {:?} does not make a usable Debian package name.",
            metadata.name
        )));
    }
    let (description, description_generated) = match &metadata.description {
        Some(d) if !d.trim().is_empty() => (d.trim().to_string(), false),
        // Plain generated line, said out loud in the UI — no
        // invented marketing copy.
        _ => (format!("{} application", metadata.name), true),
    };
    let version = deb_version(&version);
    let arch = host_arch();
    let binary_path = project_dir
        .join("target")
        .join("release")
        .join(&metadata.binary_name);
    let icon = find_icon(project_dir, &package_name, &metadata.binary_name);
    Ok(PackagePlan {
        output_path: output_path(project_dir, &package_name, &version, &arch),
        project_dir: project_dir.to_path_buf(),
        metadata,
        package_name,
        version,
        description,
        description_generated,
        arch,
        maintainer: maintainer.to_string(),
        maintainer_from_git,
        binary_path,
        icon,
    })
}

/// Find `dpkg-deb` on this machine, if it is installed.
pub fn find_dpkg_deb() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    dirs.push(PathBuf::from("/usr/bin"));
    dirs.push(PathBuf::from("/usr/local/bin"));
    dirs.iter()
        .map(|d| d.join("dpkg-deb"))
        .find(|p| p.is_file())
}

/// One file (or directory) inside the package tree.
struct PackageEntry {
    /// Path inside the package, no leading `./`.
    path: String,
    mode: u32,
    /// File bytes; `None` for a directory.
    bytes: Option<Vec<u8>>,
}

/// The full package tree for `plan`, reading the binary (and
/// icon) from disk. Refuses when the release binary is
/// missing — that is the build-failed / stale-binary guard.
fn package_entries(plan: &PackagePlan) -> Result<Vec<PackageEntry>, PackageError> {
    let binary = fs::read(&plan.binary_path)
        .map_err(|_| PackageError::BinaryMissing(plan.binary_path.clone()))?;
    let mut entries = vec![PackageEntry {
        path: format!("usr/bin/{}", plan.metadata.binary_name),
        mode: 0o755,
        bytes: Some(binary),
    }];
    let icon_name = match &plan.icon {
        Some(icon) => {
            let (install_path, icon_name) = icon_install_path(&plan.package_name, icon);
            let bytes = fs::read(icon).map_err(|e| {
                PackageError::Failed(format!("Cannot read icon {}: {e}", icon.display()))
            })?;
            entries.push(PackageEntry {
                path: install_path,
                mode: 0o644,
                bytes: Some(bytes),
            });
            Some(icon_name)
        }
        None => None,
    };
    entries.push(PackageEntry {
        path: format!("usr/share/applications/{}.desktop", plan.package_name),
        mode: 0o644,
        bytes: Some(
            desktop_file(
                &plan.metadata.name,
                &plan.description,
                &plan.metadata.binary_name,
                icon_name.as_deref(),
            )
            .into_bytes(),
        ),
    });
    Ok(entries)
}

fn installed_size_kib(entries: &[PackageEntry]) -> u64 {
    let bytes: u64 = entries
        .iter()
        .filter_map(|e| e.bytes.as_ref().map(|b| b.len() as u64))
        .sum();
    (bytes / 1024).max(1)
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), PackageError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(|e| {
        PackageError::Failed(format!("Cannot set permissions on {}: {e}", path.display()))
    })
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<(), PackageError> {
    Ok(())
}

/// Create `dir` and every parent, forcing 0755 on the parts
/// under `base`. dpkg-deb rejects a control directory with
/// group/other-writable or overly tight permissions (the
/// sandbox umask produces 0770), so modes are set explicitly
/// instead of trusting the umask.
fn create_dir_755(base: &Path, dir: &Path) -> Result<(), PackageError> {
    fs::create_dir_all(dir)
        .map_err(|e| PackageError::Failed(format!("Cannot create {}: {e}", dir.display())))?;
    let mut current = dir.to_path_buf();
    loop {
        set_mode(&current, 0o755)?;
        if current == base {
            break;
        }
        match current.parent() {
            Some(parent) if parent.starts_with(base) || parent == base => {
                current = parent.to_path_buf();
            }
            _ => break,
        }
    }
    Ok(())
}

/// Build the `.deb` for `plan`. With `dpkg_deb: Some(path)`
/// the tree is staged under `dist/` and built by dpkg-deb
/// (which validates it); with `None` the ar/ustar archive is
/// written directly. Either way the output lands at
/// `plan.output_path` and the staging tree is removed.
pub fn assemble_deb(
    plan: &PackagePlan,
    dpkg_deb: Option<&Path>,
) -> Result<PackageOutput, PackageError> {
    let entries = package_entries(plan)?;
    let control = control_file(
        &plan.package_name,
        &plan.version,
        &plan.arch,
        &plan.maintainer,
        &plan.description,
        installed_size_kib(&entries),
    );
    let dist = plan
        .output_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| plan.project_dir.join("dist"));
    fs::create_dir_all(&dist)
        .map_err(|e| PackageError::Failed(format!("Cannot create {}: {e}", dist.display())))?;

    let used_dpkg_deb = match dpkg_deb {
        Some(dpkg_deb) => {
            build_with_dpkg_deb(plan, &entries, &control, &dist, dpkg_deb)?;
            true
        }
        None => {
            let archive = deb_archive(&entries, &control)?;
            fs::write(&plan.output_path, archive).map_err(|e| {
                PackageError::Failed(format!("Cannot write {}: {e}", plan.output_path.display()))
            })?;
            false
        }
    };
    let size_bytes = fs::metadata(&plan.output_path)
        .map(|m| m.len())
        .unwrap_or(0);
    Ok(PackageOutput {
        path: plan.output_path.clone(),
        size_bytes,
        used_dpkg_deb,
        description_generated: plan.description_generated,
        icon_included: plan.icon.is_some(),
        maintainer: plan.maintainer.clone(),
        maintainer_from_git: plan.maintainer_from_git,
    })
}

fn build_with_dpkg_deb(
    plan: &PackagePlan,
    entries: &[PackageEntry],
    control: &str,
    dist: &Path,
    dpkg_deb: &Path,
) -> Result<(), PackageError> {
    let stage = dist.join(format!(".rustide-deb-stage-{}", plan.package_name));
    let _ = fs::remove_dir_all(&stage);
    let result = (|| -> Result<(), PackageError> {
        create_dir_755(&stage, &stage.join("DEBIAN"))?;
        let control_path = stage.join("DEBIAN").join("control");
        fs::write(&control_path, control).map_err(|e| {
            PackageError::Failed(format!("Cannot write {}: {e}", control_path.display()))
        })?;
        set_mode(&control_path, 0o644)?;
        for entry in entries {
            let dest = stage.join(&entry.path);
            if let Some(parent) = dest.parent() {
                create_dir_755(&stage, parent)?;
            }
            let bytes = entry.bytes.as_deref().unwrap_or_default();
            fs::write(&dest, bytes).map_err(|e| {
                PackageError::Failed(format!("Cannot write {}: {e}", dest.display()))
            })?;
            set_mode(&dest, entry.mode)?;
        }
        let output = Command::new(dpkg_deb)
            .args(["--build", "--root-owner-group"])
            .arg(&stage)
            .arg(&plan.output_path)
            .output()
            .map_err(|e| PackageError::Failed(format!("Cannot run dpkg-deb: {e}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(PackageError::Failed(format!("dpkg-deb failed: {stderr}")));
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&stage);
    result
}

// --- Hand-rolled .deb (ar + ustar), the dpkg-deb-missing path ---

/// A complete `.deb`: ar archive of `debian-binary` ("2.0"),
/// `control.tar` and `data.tar` (uncompressed ustar, which
/// dpkg accepts). Timestamps are zero so the same tree
/// packages to the same bytes.
fn deb_archive(entries: &[PackageEntry], control: &str) -> Result<Vec<u8>, PackageError> {
    let control_tar = tar_archive(&[
        TarEntry::dir("./"),
        TarEntry::file("./control", 0o644, control.as_bytes()),
    ])?;
    // Data tar: every parent directory, then the files, in
    // sorted order like dpkg-deb emits.
    let mut dirs: Vec<String> = vec!["./".to_string()];
    for entry in entries {
        let mut parts: Vec<&str> = entry.path.split('/').collect();
        parts.pop();
        let mut dir = String::from("./");
        for part in parts {
            dir.push_str(part);
            dir.push('/');
            if !dirs.contains(&dir) {
                dirs.push(dir.clone());
            }
        }
    }
    dirs.sort();
    let mut data_entries: Vec<TarEntry<'_>> = dirs.iter().map(|d| TarEntry::dir(d)).collect();
    let mut files: Vec<&PackageEntry> = entries.iter().collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    for entry in files {
        data_entries.push(TarEntry::file(
            &format!("./{}", entry.path),
            entry.mode,
            entry.bytes.as_deref().unwrap_or_default(),
        ));
    }
    let data_tar = tar_archive(&data_entries)?;
    Ok(ar_archive(&[
        ("debian-binary", b"2.0\n".as_slice()),
        ("control.tar", control_tar.as_slice()),
        ("data.tar", data_tar.as_slice()),
    ]))
}

struct TarEntry<'a> {
    name: String,
    mode: u32,
    bytes: &'a [u8],
    is_dir: bool,
}

impl<'a> TarEntry<'a> {
    fn dir(name: &str) -> Self {
        Self {
            name: name.to_string(),
            mode: 0o755,
            bytes: &[],
            is_dir: true,
        }
    }

    fn file(name: &str, mode: u32, bytes: &'a [u8]) -> Self {
        Self {
            name: name.to_string(),
            mode,
            bytes,
            is_dir: false,
        }
    }
}

/// Write one ustar field: octal, zero-padded, NUL/space ended.
fn tar_octal(header: &mut [u8], offset: usize, len: usize, value: u64) {
    let text = format!("{:0width$o}", value, width = len - 1);
    header[offset..offset + len - 1].copy_from_slice(&text.as_bytes()[..len - 1]);
    header[offset + len - 1] = 0;
}

fn tar_archive(entries: &[TarEntry<'_>]) -> Result<Vec<u8>, PackageError> {
    let mut out = Vec::new();
    for entry in entries {
        let mut header = [0u8; 512];
        // Name, split into prefix/name when over 100 bytes.
        let (prefix, name) = if entry.name.len() <= 100 {
            ("", entry.name.as_str())
        } else {
            let split = entry.name.rfind('/').ok_or_else(|| {
                PackageError::Failed(format!("path too long for tar: {}", entry.name))
            })?;
            let (prefix, rest) = entry.name.split_at(split);
            if prefix.len() > 155 || rest.len() - 1 > 100 {
                return Err(PackageError::Failed(format!(
                    "path too long for tar: {}",
                    entry.name
                )));
            }
            (prefix, &rest[1..])
        };
        header[..name.len()].copy_from_slice(name.as_bytes());
        tar_octal(&mut header, 100, 8, entry.mode as u64);
        tar_octal(&mut header, 108, 8, 0); // uid
        tar_octal(&mut header, 116, 8, 0); // gid
        tar_octal(&mut header, 124, 12, entry.bytes.len() as u64);
        tar_octal(&mut header, 136, 12, 0); // mtime
        header[156] = if entry.is_dir { b'5' } else { b'0' };
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        header[265..269].copy_from_slice(b"root");
        header[297..301].copy_from_slice(b"root");
        tar_octal(&mut header, 329, 8, 0); // devmajor
        tar_octal(&mut header, 337, 8, 0); // devminor
        if !prefix.is_empty() {
            header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
        }
        // Checksum: sum of the header with the checksum field
        // itself counted as spaces.
        header[148..156].copy_from_slice(b"        ");
        let sum: u32 = header.iter().map(|b| *b as u32).sum();
        let text = format!("{sum:06o}\0 ");
        header[148..156].copy_from_slice(text.as_bytes());
        out.extend_from_slice(&header);
        out.extend_from_slice(entry.bytes);
        let pad = (512 - entry.bytes.len() % 512) % 512;
        out.resize(out.len() + pad, 0);
    }
    // End of archive: two zero blocks.
    out.resize(out.len() + 1024, 0);
    Ok(out)
}

/// An `ar` archive: global magic plus one 60-byte header per
/// member (name with trailing `/`, as dpkg writes them).
fn ar_archive(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = b"!<arch>\n".to_vec();
    for (name, bytes) in members {
        let header = format!(
            "{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
            format!("{name}/"),
            0,        // mtime
            0,        // uid
            0,        // gid
            "100644", // mode, octal
            bytes.len()
        );
        debug_assert_eq!(header.len(), 60);
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(bytes);
        if bytes.len() % 2 == 1 {
            out.push(b'\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustide-pkg-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_project(dir: &Path, manifest: &str) {
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("Cargo.toml"), manifest).unwrap();
        fs::write(dir.join("src").join("main.rs"), "fn main() {}\n").unwrap();
    }

    #[test]
    fn metadata_parses_name_version_description() {
        let meta = parse_cargo_metadata(
            "[package]\nname = \"hello-world\"\nversion = \"0.2.1\"\ndescription = \"Says hello\"\nedition = \"2021\"\n\n[dependencies]\nname = \"not-the-package\"\n",
        )
        .unwrap();
        assert_eq!(meta.name, "hello-world");
        assert_eq!(meta.version.as_deref(), Some("0.2.1"));
        assert_eq!(meta.description.as_deref(), Some("Says hello"));
        assert_eq!(meta.binary_name, "hello-world");
    }

    #[test]
    fn metadata_bin_name_overrides_and_missing_fields_are_none() {
        let meta = parse_cargo_metadata(
            "[package]\nname = 'my-app'\nversion.workspace = true\n\n[[bin]]\nname = \"myapp\"\npath = \"src/main.rs\"\n",
        )
        .unwrap();
        assert_eq!(meta.name, "my-app");
        assert_eq!(meta.version, None);
        assert_eq!(meta.description, None);
        assert_eq!(meta.binary_name, "myapp");
        // No [package] name at all is a plain refusal.
        assert!(parse_cargo_metadata("[workspace]\n").is_err());
    }

    #[test]
    fn deb_naming_rules() {
        assert_eq!(deb_package_name("Hello_World"), "hello-world");
        assert_eq!(deb_package_name("my--app"), "my-app");
        assert_eq!(deb_package_name("-x"), "x");
        assert_eq!(deb_version("v1.2.3"), "1.2.3");
        assert_eq!(deb_version("0.1.0"), "0.1.0");
        assert_eq!(deb_version("1.0.0-beta.1"), "1.0.0-beta.1");
        assert_eq!(debian_arch("x86_64"), "amd64");
        assert_eq!(debian_arch("aarch64"), "arm64");
        assert_eq!(debian_arch("riscv64"), "riscv64");
        assert_eq!(
            output_path(Path::new("/proj"), "hello-world", "0.2.1", "amd64"),
            PathBuf::from("/proj/dist/hello-world_0.2.1_amd64.deb")
        );
        assert_eq!(human_size(812), "812 B");
        assert_eq!(human_size(12_400_000), "11.8 MB");
    }

    #[test]
    fn control_and_desktop_files() {
        let control = control_file(
            "hello-world",
            "0.2.1",
            "amd64",
            "Joel <joel@example.com>",
            "Says hello\n\nLonger text here.",
            42,
        );
        assert!(control.contains("Package: hello-world\n"));
        assert!(control.contains("Version: 0.2.1\n"));
        assert!(control.contains("Architecture: amd64\n"));
        assert!(control.contains("Maintainer: Joel <joel@example.com>\n"));
        assert!(control.contains("Installed-Size: 42\n"));
        assert!(control.contains("Description: Says hello\n .\n Longer text here.\n"));

        let desktop = desktop_file("hello-world", "Says hello", "hello-world", None);
        assert!(desktop.contains("Name=hello-world\n"));
        assert!(desktop.contains("Exec=/usr/bin/hello-world\n"));
        assert!(!desktop.contains("Icon="));
        let desktop = desktop_file(
            "hello-world",
            "Says hello",
            "hello-world",
            Some("hello-world"),
        );
        assert!(desktop.contains("Icon=hello-world\n"));
    }

    #[test]
    fn maintainer_falls_back_to_editable_default() {
        assert_eq!(
            maintainer_from(Some("Joel"), Some("joel@example.com")),
            "Joel <joel@example.com>"
        );
        assert_eq!(maintainer_from(Some("Joel"), None), DEFAULT_MAINTAINER);
        assert_eq!(maintainer_from(None, None), DEFAULT_MAINTAINER);
    }

    #[test]
    fn plan_refuses_non_project_and_missing_version() {
        let base = temp_dir("refuse");
        assert!(matches!(
            plan_package(&base, DEFAULT_MAINTAINER, false),
            Err(PackageError::NotAProject(_))
        ));
        write_project(&base, "[package]\nname = \"no-version\"\n");
        assert!(matches!(
            plan_package(&base, DEFAULT_MAINTAINER, false),
            Err(PackageError::Metadata(_))
        ));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn plan_resolves_workspace_version_and_generated_description() {
        let base = temp_dir("workspace");
        fs::write(
            base.join("Cargo.toml"),
            "[workspace]\nmembers = [\"app\"]\n\n[workspace.package]\nversion = \"3.4.5\"\n",
        )
        .unwrap();
        let app = base.join("app");
        write_project(
            &app,
            "[package]\nname = \"ws-app\"\nversion.workspace = true\n",
        );
        let plan = plan_package(&app, DEFAULT_MAINTAINER, false).unwrap();
        assert_eq!(plan.version, "3.4.5");
        assert_eq!(plan.package_name, "ws-app");
        assert!(plan.description_generated);
        assert_eq!(plan.description, "ws-app application");
        assert_eq!(
            plan.binary_path,
            app.join("target").join("release").join("ws-app")
        );
        assert!(plan
            .output_path
            .ends_with(format!("dist/ws-app_3.4.5_{}.deb", plan.arch)));
        assert!(plan.icon.is_none());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn assemble_refuses_missing_binary() {
        // The build-failed / stale-binary guard: no release
        // binary, no package, plain refusal.
        let base = temp_dir("nobin");
        write_project(
            &base,
            "[package]\nname = \"no-bin\"\nversion = \"0.1.0\"\ndescription = \"x\"\n",
        );
        let plan = plan_package(&base, DEFAULT_MAINTAINER, false).unwrap();
        assert!(matches!(
            assemble_deb(&plan, None),
            Err(PackageError::BinaryMissing(_))
        ));
        assert!(!plan.output_path.exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn assemble_fallback_archive_is_a_real_deb() {
        let base = temp_dir("fallback");
        write_project(
            &base,
            "[package]\nname = \"fake-app\"\nversion = \"0.3.0\"\ndescription = \"Fake but packaged\"\n",
        );
        let release = base.join("target").join("release");
        fs::create_dir_all(&release).unwrap();
        fs::write(release.join("fake-app"), b"#!/bin/sh\necho fake\n").unwrap();
        // A real icon asset is picked up and installed.
        fs::create_dir_all(base.join("assets")).unwrap();
        fs::write(base.join("assets").join("icon.png"), b"\x89PNG fake").unwrap();

        let plan = plan_package(&base, "Tester <t@example.com>", false).unwrap();
        assert!(plan.icon.is_some());
        // dpkg-deb deliberately withheld: the hand-rolled
        // ar/ustar path must still produce a valid .deb.
        let output = assemble_deb(&plan, None).unwrap();
        assert!(!output.used_dpkg_deb);
        assert!(output.icon_included);
        assert!(output.size_bytes > 0);
        let bytes = fs::read(&output.path).unwrap();
        assert!(bytes.starts_with(b"!<arch>\n"));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("debian-binary/"));
        assert!(text.contains("control.tar/"));
        assert!(text.contains("data.tar/"));
        assert!(text.contains("Package: fake-app"));
        assert!(text.contains("./usr/bin/fake-app"));
        assert!(text.contains("./usr/share/applications/fake-app.desktop"));
        assert!(text.contains("./usr/share/icons/hicolor/256x256/apps/fake-app.png"));
        assert!(text.contains("Icon=fake-app"));
        // When dpkg-deb exists, it must accept the fallback
        // archive and read the right metadata back.
        if let Some(dpkg_deb) = find_dpkg_deb() {
            let info = Command::new(&dpkg_deb)
                .arg("--info")
                .arg(&output.path)
                .output()
                .unwrap();
            assert!(
                info.status.success(),
                "dpkg-deb --info rejected fallback: {}",
                String::from_utf8_lossy(&info.stderr)
            );
            let info = String::from_utf8_lossy(&info.stdout);
            assert!(info.contains("Package: fake-app"), "{info}");
            assert!(info.contains("Version: 0.3.0"), "{info}");
            let contents = Command::new(&dpkg_deb)
                .arg("--contents")
                .arg(&output.path)
                .output()
                .unwrap();
            assert!(contents.status.success());
            let contents = String::from_utf8_lossy(&contents.stdout);
            assert!(contents.contains("./usr/bin/fake-app"), "{contents}");
            assert!(contents.contains("-rwxr-xr-x"), "{contents}");
        }
        let _ = fs::remove_dir_all(&base);
    }

    /// Live end-to-end: release-build a throwaway cargo
    /// project and package it with the real dpkg-deb.
    /// Ignored by default (it runs cargo); run explicitly:
    /// `cargo test -p rustide-core live_package_round_trip -- --ignored`
    #[test]
    #[ignore]
    fn live_package_round_trip() {
        let base = temp_dir("live");
        write_project(
            &base,
            "[package]\nname = \"live-probe\"\nversion = \"1.2.3\"\ndescription = \"Live packaging probe\"\nedition = \"2021\"\n",
        );
        fs::write(
            base.join("src").join("main.rs"),
            "fn main() { println!(\"live-probe\"); }\n",
        )
        .unwrap();
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
        let build = Command::new(&cargo)
            .args(["build", "--release", "--offline"])
            .current_dir(&base)
            .env("CARGO_TERM_COLOR", "never")
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "release build failed: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let (maintainer, from_git) = git_maintainer(&base);
        let plan = plan_package(&base, &maintainer, from_git).unwrap();
        let dpkg_deb = find_dpkg_deb();
        let output = assemble_deb(&plan, dpkg_deb.as_deref()).unwrap();
        assert!(output.path.exists());
        assert!(output.size_bytes > 0);
        assert_eq!(output.used_dpkg_deb, dpkg_deb.is_some());
        assert!(!output.description_generated);
        assert!(!output.icon_included);
        if let Some(dpkg_deb) = &dpkg_deb {
            let info = Command::new(dpkg_deb)
                .arg("--info")
                .arg(&output.path)
                .output()
                .unwrap();
            assert!(info.status.success());
            let info = String::from_utf8_lossy(&info.stdout);
            assert!(info.contains("Package: live-probe"), "{info}");
            assert!(info.contains("Version: 1.2.3"), "{info}");
            assert!(info.contains("Description: Live packaging probe"), "{info}");
            let contents = Command::new(dpkg_deb)
                .arg("--contents")
                .arg(&output.path)
                .output()
                .unwrap();
            assert!(contents.status.success());
            let contents = String::from_utf8_lossy(&contents.stdout);
            assert!(contents.contains("./usr/bin/live-probe"), "{contents}");
            assert!(
                contents.contains("./usr/share/applications/live-probe.desktop"),
                "{contents}"
            );
        }
        // Staging tree is cleaned up either way.
        assert!(!base
            .join("dist")
            .join(".rustide-deb-stage-live-probe")
            .exists());
        let _ = fs::remove_dir_all(&base);
    }
}
