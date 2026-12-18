# Changelog

Version numbers bump by stage (semver): minor for a milestone
shape/feature set, patch for fixes.

## 0.2.0 — 2026-12-17

- **One window, Gambas shape** (Erin): typed tabs across the top —
  `FMain.form` designer pane (canvas centre; right pane only,
  Toolbox|Properties|Links tabs — Links derives control -> event -> handler -> touched controls from the form + .class scan (⚠ unlinked, click creates stub); integrated toolbox with categories,
  search, two-across grid, tooltips), `FMain.class`
  code pane full width with the right pane hidden. Corner
  radius ~4px everywhere (no pill/capsule look). No separate
  designer or All Tools windows. Explorer paired `.form`/`.class`
  entries; handlers per form in `src/f_main.rs`; double-click a
  control jumps to its handler.
- **Window state remembered**: opens maximized first time,
  then remembers position + size; closed maximized reopens
  maximized (position best-effort on Wayland).
- **50 designer controls** (Gambas gap batches): Grid/Tree/ListView,
  DrawingArea, HBox/VBox/Splitter/Spring, editable ComboBox,
  Value/Mask/TimeBox, WebView (Pluto seam), File/DirView,
  Font/ColorChooser, Expander, IconView, URL/LCDLabel, ButtonBox —
  Gambas-look raised/sunken rendering in the Pluto palette.
- **Toolkit targets**: COSMIC 50/50, Qt 48/50, GTK 45/50,
  ● tok-ui 37/50 mapped; toolbox filtered to the project's toolkit
  (Show unsupported greyed with reasons). Tok application wizard
  card, `.tui` codegen, `main.tok` via tokc.
- **Tok Mono everywhere**: own identity font (95 glyphs, dotted 0,
  1/l/I/| unlike, rn != m), installable TTF generated in pure Rust
  (`--export-font`), whole UI/editor/terminal/designer, Settings
  Tok Mono/System picker. ● tok-ui visual identity: greyed outline
  non-active, softer blue/purple active, vibrant hover.
- Property additions (ToolTip/Tag/Border/Shortcut/Arrangement),
  Help menu + offline key-points reader + About, Code menu,
  content-sized tabs with Firefox overflow and blue outline.

## 0.1.0 — baseline

- Gambas-style visual Rust IDE on libcosmic: form designer
  (Toolbox/canvas/Properties), code editor with rust-analyzer,
  Run/Build/Debug/Package, project wizard (COSMIC/KDE/GNOME),
  Git/DB/icon/translation panels, Flex preview, Tier 1+2 designer
  essentials (multi-select, containers, menu editor, zoom/rulers).
