//! Cross-platform stage 1 (Erin, 2026-12-17: keep
//! trucking): the OS-specific seams in one place —
//! opening URLs, home/config directories, executable
//! suffix — so Linux, macOS and Windows each get their
//! native convention instead of Linux assumptions
//! scattered through the app. Pure where possible;
//! `*_for(os)` variants are unit-tested for all three
//! OSes on any host. See `docs/PLATFORM.md` for the
//! audit, blockers and the CI proof route.

use std::path::PathBuf;

/// The three desktop OSes RustyIDE targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    MacOs,
    Windows,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(target_os = "windows") {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Os::Linux => "Linux",
            Os::MacOs => "macOS",
            Os::Windows => "Windows",
        }
    }
}

/// Command that opens a URL in the system browser:
/// `xdg-open` (Linux), `open` (macOS),
/// `cmd /C start "" <url>` (Windows — the empty title
/// argument keeps a quoted URL from becoming the title).
pub fn open_url_command_for(os: Os, url: &str) -> (String, Vec<String>) {
    match os {
        Os::Linux => ("xdg-open".to_string(), vec![url.to_string()]),
        Os::MacOs => ("open".to_string(), vec![url.to_string()]),
        Os::Windows => (
            "cmd".to_string(),
            vec![
                "/C".to_string(),
                "start".to_string(),
                String::new(),
                url.to_string(),
            ],
        ),
    }
}

pub fn open_url_command(url: &str) -> (String, Vec<String>) {
    open_url_command_for(Os::current(), url)
}

/// Spawn the browser opener; the caller logs success or
/// the failure visibly (never a silent nothing).
pub fn open_url(url: &str) -> Result<(), String> {
    let (program, args) = open_url_command(url);
    std::process::Command::new(&program)
        .args(&args)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not run {program} ({e}); open this URL yourself: {url}"))
}

/// Home directory: `$HOME` on Unix, `%USERPROFILE%` on
/// Windows (falling back to the other when only one is
/// set, e.g. Git-Bash on Windows).
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
        .map(PathBuf::from)
}

/// Per-user config directory for an app, native layout:
/// Linux `$XDG_CONFIG_HOME` or `~/.config`, macOS
/// `~/Library/Application Support`, Windows `%APPDATA%`.
/// `env` is injected for tests: (key) -> value.
pub fn config_dir_for(os: Os, app: &str, env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    match os {
        Os::Linux => {
            if let Some(xdg) = env("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
                return Some(PathBuf::from(xdg).join(app));
            }
            env("HOME")
                .filter(|v| !v.is_empty())
                .map(|home| PathBuf::from(home).join(".config").join(app))
        }
        Os::MacOs => env("HOME").filter(|v| !v.is_empty()).map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join(app)
        }),
        Os::Windows => env("APPDATA")
            .filter(|v| !v.is_empty())
            .map(|appdata| PathBuf::from(appdata).join(app))
            .or_else(|| {
                env("USERPROFILE").filter(|v| !v.is_empty()).map(|home| {
                    PathBuf::from(home)
                        .join("AppData")
                        .join("Roaming")
                        .join(app)
                })
            }),
    }
}

pub fn config_dir(app: &str) -> Option<PathBuf> {
    config_dir_for(Os::current(), app, &|key| std::env::var(key).ok())
}

/// Executable file name for a binary stem: `rustide` on
/// Unix, `rustide.exe` on Windows.
pub fn exe_name_for(os: Os, stem: &str) -> String {
    match os {
        Os::Windows => format!("{stem}.exe"),
        _ => stem.to_string(),
    }
}

pub fn exe_name(stem: &str) -> String {
    exe_name_for(Os::current(), stem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_url_command_per_os() {
        assert_eq!(
            open_url_command_for(Os::Linux, "https://x.dev"),
            ("xdg-open".into(), vec!["https://x.dev".into()])
        );
        assert_eq!(
            open_url_command_for(Os::MacOs, "https://x.dev"),
            ("open".into(), vec!["https://x.dev".into()])
        );
        assert_eq!(
            open_url_command_for(Os::Windows, "https://x.dev"),
            (
                "cmd".into(),
                vec![
                    "/C".into(),
                    "start".into(),
                    String::new(),
                    "https://x.dev".into()
                ]
            )
        );
    }

    #[test]
    fn config_dir_per_os() {
        let env = |key: &str| match key {
            "HOME" => Some("/home/erin".to_string()),
            "APPDATA" => Some("C:\\Users\\erin\\AppData\\Roaming".to_string()),
            _ => None,
        };
        assert_eq!(
            config_dir_for(Os::Linux, "rustide", &env),
            Some(PathBuf::from("/home/erin/.config/rustide"))
        );
        let xdg = |key: &str| match key {
            "XDG_CONFIG_HOME" => Some("/home/erin/.cfg".to_string()),
            "HOME" => Some("/home/erin".to_string()),
            _ => None,
        };
        assert_eq!(
            config_dir_for(Os::Linux, "rustide", &xdg),
            Some(PathBuf::from("/home/erin/.cfg/rustide"))
        );
        assert_eq!(
            config_dir_for(Os::MacOs, "rustide", &env),
            Some(PathBuf::from(
                "/home/erin/Library/Application Support/rustide"
            ))
        );
        assert_eq!(
            config_dir_for(Os::Windows, "rustide", &env),
            Some(PathBuf::from("C:\\Users\\erin\\AppData\\Roaming").join("rustide"))
        );
        assert_eq!(config_dir_for(Os::Linux, "rustide", &|_| None), None);
    }

    #[test]
    fn exe_name_per_os() {
        assert_eq!(exe_name_for(Os::Linux, "rustide"), "rustide");
        assert_eq!(exe_name_for(Os::MacOs, "rustide"), "rustide");
        assert_eq!(exe_name_for(Os::Windows, "rustide"), "rustide.exe");
    }
}
