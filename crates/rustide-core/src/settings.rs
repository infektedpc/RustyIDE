//! IDE settings (Settings round): one user-level file,
//! `~/.config/rustide/settings.ron`, holding appearance
//! (theme, editor font size, tab width, UI toggles), the AI
//! provider options (base URLs, models, API key, MCP server
//! list) and the DB manager's recent databases.
//!
//! The file started life in the icon-editor round holding
//! only the AI fields (edited inside the icon editor and the
//! AI panel). It now has one home — the Settings dialog
//! behind the gear button — and every field added since
//! carries a serde default, so a settings file from before
//! this round loads unchanged with the new fields at their
//! defaults (unit-tested below).
//!
//! The file holds an API key, so it is chmod 0600 on Unix,
//! lives outside any project (a key can never be committed
//! by accident), and the key is only ever shown masked. A
//! malformed file is an error, never silently overwritten:
//! the app requires a second, informed Save click first.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::theme::ThemeId;

/// Editor font size bounds (points) and default. 14 is
/// libcosmic's default text size, so the default setting
/// looks exactly like the editor always has.
pub const EDITOR_FONT_SIZE_MIN: u16 = 10;
pub const EDITOR_FONT_SIZE_MAX: u16 = 24;
pub const EDITOR_FONT_SIZE_DEFAULT: u16 = 14;

/// Tab widths Settings offers (spaces). Anything else in a
/// hand-edited file normalises to 4.
pub const TAB_WIDTHS: [u16; 3] = [2, 4, 8];
pub const TAB_WIDTH_DEFAULT: u16 = 4;

/// How many recent databases are remembered.
pub const DB_RECENTS_CAP: usize = 8;

fn default_true() -> bool {
    true
}

fn default_chat_model() -> String {
    "gpt-4o-mini".to_string()
}

fn default_editor_font_size() -> u16 {
    EDITOR_FONT_SIZE_DEFAULT
}

/// Which font the whole IDE renders in (Erin,
/// 2026-12-16: "We should use our font
/// everywhere"). Tok Mono is the default; System
/// restores the libcosmic theme fonts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FontChoice {
    #[default]
    TokMono,
    System,
}

impl FontChoice {
    pub const ALL: [FontChoice; 2] = [FontChoice::TokMono, FontChoice::System];
    pub fn label(self) -> &'static str {
        match self {
            FontChoice::TokMono => "Tok Mono (ours, everywhere)",
            FontChoice::System => "System (libcosmic theme fonts)",
        }
    }
}

fn default_tab_width() -> u16 {
    TAB_WIDTH_DEFAULT
}

/// Main-window state remembered between opens (Erin,
/// 2026-12-17): open maximized the first time, then
/// remember position + size; closed maximized reopens
/// maximized. Position is best-effort — Wayland
/// compositors do not let clients place windows, so
/// x/y restore is honoured on X11 and ignored where the
/// compositor decides placement.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct WindowState {
    /// Start maximized (default true: first open).
    #[serde(default = "default_true")]
    pub maximized: bool,
    /// Last un-maximized position (logical px), if known.
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    /// Last un-maximized size (logical px), if known.
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            maximized: true,
            x: None,
            y: None,
            width: None,
            height: None,
        }
    }
}

impl WindowState {
    /// Clamp hand-edited sizes into a sane range.
    pub fn normalize(&mut self) {
        if let Some(w) = self.width {
            self.width = Some(w.clamp(640, 7680));
        }
        if let Some(h) = self.height {
            self.height = Some(h.clamp(400, 4320));
        }
    }
}

/// All IDE settings, serialised as the root of
/// `settings.ron`. Field order matters for old files only in
/// that the original AI fields keep their names; new fields
/// all carry serde defaults.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Settings {
    // --- AI provider (icon-editor round; names unchanged) ---
    /// Image-generation provider base URL (OpenAI-compatible).
    pub base_url: String,
    /// Image model name.
    pub model: String,
    /// API key shared by image generation and chat.
    pub api_key: String,
    /// Chat endpoint base URL; empty = reuse `base_url`.
    #[serde(default)]
    pub chat_base_url: String,
    /// Chat model name (separate from the image `model`).
    #[serde(default = "default_chat_model")]
    pub chat_model: String,
    /// MCP servers the AI panel may connect (name + command
    /// + args, the standard connector shape).
    #[serde(default)]
    pub mcp_servers: Vec<crate::mcp::McpServerConfig>,

    // --- Appearance / editor (Settings round) ---
    /// Colour theme for both windows.
    #[serde(default)]
    pub theme: ThemeId,
    /// Code-editor font size in points (also the SQL editor
    /// and the Terminal rows). Clamped on load.
    #[serde(default = "default_editor_font_size")]
    pub editor_font_size: u16,
    /// Font for the whole UI + editor + terminal +
    /// designer canvas. Default Tok Mono.
    #[serde(default)]
    pub font_choice: FontChoice,
    /// Spaces per Tab press in the code editor; reported as
    /// "Spaces: N" in the status bar. One of [`TAB_WIDTHS`].
    #[serde(default = "default_tab_width")]
    pub tab_width: u16,
    /// Wrap long editor lines (libcosmic's default is wrap,
    /// so the default here is on — the current look).
    #[serde(default = "default_true")]
    pub editor_word_wrap: bool,

    // --- UI cleanup toggles (Settings round) ---
    /// Status bars (main window + designer window).
    #[serde(default = "default_true")]
    pub show_status_bar: bool,
    /// Bottom panel (Terminal | Tasks | …) in the code window.
    #[serde(default = "default_true")]
    pub show_bottom_panel: bool,
    /// Outline section under the Explorer tree.
    #[serde(default = "default_true")]
    pub show_outline: bool,
    /// Breadcrumb line above the code editor.
    #[serde(default = "default_true")]
    pub show_breadcrumbs: bool,
    /// Retired (Erin, 2026-12-15): the designer always
    /// launches in its own separate window — two windows at
    /// launch, no dock/redock — whatever this says. Kept in
    /// the struct so existing
    /// settings files still load and round-trip unchanged;
    /// nothing reads it.
    #[serde(default = "default_true")]
    pub open_designer_on_startup: bool,
    /// Snap designer placement/dragging to the 20-unit
    /// dotted grid. Off by default — the free drag Joel
    /// confirmed perfect stays the default.
    #[serde(default)]
    pub designer_grid_snap: bool,
    /// Designer window Toolbox column (View menu round).
    #[serde(default = "default_true")]
    pub show_toolbox: bool,
    /// Designer window Properties / flex-inspector column.
    #[serde(default = "default_true")]
    pub show_properties: bool,

    /// Main-window position/size/maximized (Erin,
    /// 2026-12-17). Default: maximized first open.
    #[serde(default)]
    pub window: WindowState,

    // --- DB manager ---
    /// Recently opened databases, newest first. These were
    /// session-only before there was a settings store.
    #[serde(default)]
    pub db_recents: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_url: "https://api.openai.com/v1".to_string(),
            model: "gpt-image-1".to_string(),
            api_key: String::new(),
            chat_base_url: String::new(),
            chat_model: default_chat_model(),
            mcp_servers: Vec::new(),
            theme: ThemeId::default(),
            editor_font_size: EDITOR_FONT_SIZE_DEFAULT,
            font_choice: FontChoice::TokMono,
            tab_width: TAB_WIDTH_DEFAULT,
            editor_word_wrap: true,
            show_status_bar: true,
            show_bottom_panel: true,
            show_outline: true,
            show_breadcrumbs: true,
            open_designer_on_startup: true,
            designer_grid_snap: false,
            show_toolbox: true,
            show_properties: true,
            window: WindowState::default(),
            db_recents: Vec::new(),
        }
    }
}

impl Settings {
    /// Bring hand-edited values back into range: font size
    /// clamped, tab width snapped to an offered value,
    /// recents deduped (newest first) and capped. Called on
    /// load so the rest of the IDE can trust the values.
    pub fn normalize(&mut self) {
        self.editor_font_size = self
            .editor_font_size
            .clamp(EDITOR_FONT_SIZE_MIN, EDITOR_FONT_SIZE_MAX);
        if !TAB_WIDTHS.contains(&self.tab_width) {
            self.tab_width = TAB_WIDTH_DEFAULT;
        }
        let mut seen: Vec<PathBuf> = Vec::new();
        self.db_recents.retain(|path| {
            if seen.contains(path) {
                false
            } else {
                seen.push(path.clone());
                true
            }
        });
        self.db_recents.truncate(DB_RECENTS_CAP);
        self.window.normalize();
    }

    /// Remember a database as most-recent (deduped, capped).
    /// Returns true when the list actually changed.
    pub fn remember_db(&mut self, path: PathBuf) -> bool {
        let before = self.db_recents.clone();
        self.db_recents.retain(|p| p != &path);
        self.db_recents.insert(0, path);
        self.db_recents.truncate(DB_RECENTS_CAP);
        self.db_recents != before
    }

    /// Image generation is possible only with a key (and
    /// somewhere to send it). The UI shows the missing piece
    /// plainly instead of a button that pretends.
    pub fn is_configured(&self) -> bool {
        !self.api_key.trim().is_empty()
            && !self.base_url.trim().is_empty()
            && !self.model.trim().is_empty()
    }

    /// What is missing for image generation, in words, or
    /// `None` when configured.
    pub fn missing(&self) -> Option<&'static str> {
        if self.api_key.trim().is_empty() {
            Some("no API key")
        } else if self.base_url.trim().is_empty() {
            Some("no provider base URL")
        } else if self.model.trim().is_empty() {
            Some("no model name")
        } else {
            None
        }
    }

    /// What is missing for chat, in words, or `None` when
    /// configured. Same key as image generation; the chat
    /// base URL falls back to the image one.
    pub fn chat_missing(&self) -> Option<&'static str> {
        if self.api_key.trim().is_empty() {
            Some("no API key")
        } else if self.chat_base_url_resolved().trim().is_empty() {
            Some("no provider base URL")
        } else if self.chat_model.trim().is_empty() {
            Some("no chat model name")
        } else {
            None
        }
    }

    pub fn chat_is_configured(&self) -> bool {
        self.chat_missing().is_none()
    }

    /// The base URL chat requests go to: `chat_base_url` when
    /// set, else the shared provider `base_url`.
    pub fn chat_base_url_resolved(&self) -> &str {
        if self.chat_base_url.trim().is_empty() {
            &self.base_url
        } else {
            &self.chat_base_url
        }
    }

    /// The key as the UI may show it: first 3 + last 2 chars,
    /// never the whole thing.
    pub fn masked_key(&self) -> String {
        let key = self.api_key.trim();
        if key.is_empty() {
            return "(not set)".to_string();
        }
        let chars: Vec<char> = key.chars().collect();
        if chars.len() <= 8 {
            return "••••••••".to_string();
        }
        format!(
            "{}…{}",
            chars[..3].iter().collect::<String>(),
            chars[chars.len() - 2..].iter().collect::<String>()
        )
    }
}

/// The IDE settings file: `$XDG_CONFIG_HOME/rustide/settings.ron`,
/// else `~/.config/rustide/settings.ron`. User-level, never in
/// a project.
pub fn settings_path() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("rustide").join("settings.ron");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".config")
        .join("rustide")
        .join("settings.ron")
}

/// Load settings from `path`. A missing file is the defaults.
/// A malformed file is an error, never silently replaced —
/// and the file is left byte-identical. Loaded values are
/// normalised (font size clamped, tab width snapped,
/// recents deduped/capped).
pub fn load_settings_from(path: &Path) -> Result<Settings, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    let mut settings: Settings = ron::from_str(&text).map_err(|e| {
        format!(
            "{} is not valid settings ({e}) — fix or delete it; it will not be overwritten",
            path.display()
        )
    })?;
    settings.normalize();
    Ok(settings)
}

/// Save settings to `path`, creating parent directories. On
/// Unix the file is chmod 0600: it holds an API key.
pub fn save_settings_to(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
    }
    let text = ron::ser::to_string_pretty(settings, ron::ser::PrettyConfig::default())
        .map_err(|e| format!("cannot serialise settings: {e}"))?;
    fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_settings_path(tag: &str) -> PathBuf {
        let base =
            std::env::temp_dir().join(format!("rustide-settings-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        base.join("rustide").join("settings.ron")
    }

    #[test]
    fn settings_round_trip_masking_and_malformed() {
        let path = temp_settings_path("round-trip");
        // Missing file = defaults, no key.
        let loaded = load_settings_from(&path).unwrap();
        assert_eq!(loaded, Settings::default());
        assert_eq!(loaded.masked_key(), "(not set)");

        let settings = Settings {
            base_url: "https://example.test/v1".to_string(),
            model: "img-model".to_string(),
            api_key: "sk-testsecret90".to_string(),
            theme: ThemeId::PlutoLight,
            editor_font_size: 18,
            tab_width: 2,
            editor_word_wrap: false,
            show_status_bar: false,
            show_bottom_panel: false,
            show_outline: false,
            show_breadcrumbs: false,
            open_designer_on_startup: false,
            designer_grid_snap: true,
            db_recents: vec![PathBuf::from("/tmp/a.db"), PathBuf::from("/tmp/b.db")],
            ..Settings::default()
        };
        save_settings_to(&path, &settings).unwrap();
        assert_eq!(load_settings_from(&path).unwrap(), settings);
        // Masked, never whole.
        assert_eq!(settings.masked_key(), "sk-…90");
        assert!(!settings.masked_key().contains("secret"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "settings file holds a key");
        }
        // Malformed file: error, and the file is left alone.
        fs::write(&path, "this is not ron (").unwrap();
        assert!(load_settings_from(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "this is not ron (");
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn window_state_defaults_maximized_and_round_trips() {
        // First open: maximized, no remembered geometry.
        let default = Settings::default();
        assert!(default.window.maximized);
        assert_eq!(default.window.x, None);
        assert_eq!(default.window.width, None);
        // Remembered un-maximized geometry round-trips.
        let path = temp_settings_path("window-state");
        let settings = Settings {
            window: WindowState {
                maximized: false,
                x: Some(120),
                y: Some(80),
                width: Some(1440),
                height: Some(900),
            },
            ..Settings::default()
        };
        save_settings_to(&path, &settings).unwrap();
        assert_eq!(load_settings_from(&path).unwrap(), settings);
        // Closed maximized reopens maximized.
        let settings = Settings {
            window: WindowState {
                maximized: true,
                ..settings.window
            },
            ..Settings::default()
        };
        save_settings_to(&path, &settings).unwrap();
        let loaded = load_settings_from(&path).unwrap();
        assert!(loaded.window.maximized);
        assert_eq!(loaded.window.width, Some(1440));
        // Hand-edited absurd sizes clamp on load.
        let mut absurd = WindowState {
            width: Some(10),
            height: Some(99999),
            ..WindowState::default()
        };
        absurd.normalize();
        assert_eq!(absurd.width, Some(640));
        assert_eq!(absurd.height, Some(4320));
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn old_settings_file_loads_with_new_fields_defaulted() {
        // Exactly what the icon-editor round wrote: AI fields
        // only, no appearance/editor/UI fields at all.
        let path = temp_settings_path("old-file");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "(\n    base_url: \"https://example.test/v1\",\n    model: \"img-model\",\n    \
             api_key: \"sk-oldkey1234\",\n    chat_base_url: \"\",\n    \
             chat_model: \"chat-model\",\n    mcp_servers: [],\n)\n",
        )
        .unwrap();
        let loaded = load_settings_from(&path).unwrap();
        assert_eq!(loaded.base_url, "https://example.test/v1");
        assert_eq!(loaded.api_key, "sk-oldkey1234");
        assert_eq!(loaded.chat_model, "chat-model");
        // New fields at their defaults: current look, current
        // behaviour.
        assert_eq!(loaded.theme, ThemeId::PlutoDark);
        assert_eq!(loaded.editor_font_size, EDITOR_FONT_SIZE_DEFAULT);
        assert_eq!(loaded.font_choice, FontChoice::TokMono);
        assert_eq!(loaded.tab_width, TAB_WIDTH_DEFAULT);
        assert!(loaded.editor_word_wrap);
        assert!(loaded.show_status_bar);
        assert!(loaded.show_bottom_panel);
        assert!(loaded.show_outline);
        assert!(loaded.show_breadcrumbs);
        // Retired field: still defaults/loads for RON
        // compatibility, but nothing reads it — the designer
        // always starts docked (one window at launch).
        assert!(loaded.open_designer_on_startup);
        assert!(!loaded.designer_grid_snap);
        assert!(loaded.db_recents.is_empty());

        // Even older: before chat/MCP fields existed.
        fs::write(
            &path,
            "(base_url: \"https://example.test/v1\", model: \"m\", api_key: \"k\")",
        )
        .unwrap();
        let loaded = load_settings_from(&path).unwrap();
        assert_eq!(loaded.chat_model, "gpt-4o-mini");
        assert!(loaded.mcp_servers.is_empty());
        assert_eq!(loaded.theme, ThemeId::PlutoDark);
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn normalize_clamps_font_snaps_tab_and_caps_recents() {
        let mut settings = Settings {
            editor_font_size: 99,
            tab_width: 3,
            db_recents: (0..12)
                .map(|i| PathBuf::from(format!("/tmp/db{i}.db")))
                .collect(),
            ..Settings::default()
        };
        settings.db_recents.push(PathBuf::from("/tmp/db0.db"));
        settings.normalize();
        assert_eq!(settings.editor_font_size, EDITOR_FONT_SIZE_MAX);
        assert_eq!(settings.tab_width, TAB_WIDTH_DEFAULT);
        assert_eq!(settings.db_recents.len(), DB_RECENTS_CAP);
        assert_eq!(
            settings
                .db_recents
                .iter()
                .filter(|p| p.as_path() == std::path::Path::new("/tmp/db0.db"))
                .count(),
            1
        );

        settings.editor_font_size = 2;
        settings.normalize();
        assert_eq!(settings.editor_font_size, EDITOR_FONT_SIZE_MIN);
    }

    #[test]
    fn remember_db_dedupes_caps_and_reports_change() {
        let mut settings = Settings::default();
        assert!(settings.remember_db(PathBuf::from("/tmp/a.db")));
        assert!(settings.remember_db(PathBuf::from("/tmp/b.db")));
        // Already most-recent: no change.
        assert!(!settings.remember_db(PathBuf::from("/tmp/b.db")));
        // Re-opening an older one moves it to the front.
        assert!(settings.remember_db(PathBuf::from("/tmp/a.db")));
        assert_eq!(
            settings.db_recents,
            vec![PathBuf::from("/tmp/a.db"), PathBuf::from("/tmp/b.db")]
        );
        for i in 0..20 {
            settings.remember_db(PathBuf::from(format!("/tmp/x{i}.db")));
        }
        assert_eq!(settings.db_recents.len(), DB_RECENTS_CAP);
        assert_eq!(settings.db_recents[0], PathBuf::from("/tmp/x19.db"));
    }
}
