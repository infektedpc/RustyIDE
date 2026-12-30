# Changelog

Version numbers bump by stage (semver): minor for a milestone
shape/feature set, patch for fixes.

## Unreleased

- **Qt WebView seam panel** (2026-12-29): Qt mapping
  stays an honest 49/50 — WebView is still not a live
  page (QtWebEngine is not in the KDE template and
  cxx-qt-lib exposes no `QtWebEngine::initialize`), but
  the placeholder is no longer a dead label: Generate
  emits the COSMIC seam shape in QML from the template
  imports alone (address field + Go/Enter opens http(s)
  URLs in the system browser via `Qt.openUrlExternally`
  and fires Load with the entered URL; non-http(s) is
  refused out loud; disabled shows the authored URL
  unwired). Generation still warns; no QtWebEngine
  import, so WebView forms load without it. Generated
  QML compile/run proof still owed on Joel's box.

- **Qt DateBox + GTK authored date** (2026-12-29): Qt
  mapping 48/50 → 49/50 — DateBox is a Button + Popup
  calendar composed from the KDE template imports alone
  (month grid, prev/next, authored `YYYY-MM-DD` opens
  selected on its month, blank/invalid opens on today
  with a NOTE for invalid, picking fires Change with the
  ISO date, disabled shows the date and never opens).
  Only WebView (QtWebEngine) remains a Qt placeholder.
  GTK DateBox now also opens on the authored date
  (`select_day` before the handler connects, so no
  startup Change) instead of silently opening on today.
  Generated-code compile proof still owed on a box with
  system Qt 6 / GTK 4 dev libraries.

- **GTK WebView** (2026-12-29): GTK mapping 49/50 →
  50/50 — WebView is a live `webkit6::WebView` page
  (webkit6 0.4, paired with the template's gtk4 0.9):
  authored URL loads at startup, Load handler receives
  the final URI on `LoadEvent::Finished` (handlers
  connect before `load_uri`), load failures print and
  show WebKit's error page, blank URL starts blank with
  a NOTE, disabled loads inert with no handler wired.
  No designer chrome in generated code — page alone, no
  seam/address bar. The GNOME template stays
  webkit-free: Run/Generate add `webkit6 = "0.4"` to
  Cargo.toml (logged) only when the form carries a
  visible WebView, so WebView-free projects need no
  `libwebkitgtk-6.0-dev`. COSMIC keeps the Pluto embed
  seam; Qt/tok-ui still placeholder-warn. Generated-code
  compile proof still owed on a box with system
  GTK 4 + WebKitGTK 6 dev libraries.

- **GTK FileChooser** (2026-12-29): GTK mapping 48/50 →
  49/50 — FileChooser is a real Button + chosen-path label
  opening the async `gtk4::FileDialog`
  (`open_future` on the glib main loop, modal, parented to
  the form window); picking updates the label and fires
  Change with the path, cancelling (`DialogError::Dismissed`)
  leaves both alone and never calls the handler, other
  errors print. Authored filter globs ride a `FileFilter`
  (same `filter_globs` as COSMIC). Only WebView (webkit6,
  not in the GNOME template deps) remains a GTK placeholder.
  Generated-code compile proof still owed on a box with
  system GTK 4 dev libraries.

- **GTK MenuButton/MaskBox/TimeBox** (2026-12-27): GTK
  mapping 45/50 → 48/50 — MenuButton is a real
  `gtk4::MenuButton` + Popover of item Buttons (handler
  gets the 0-based index, popover closes on pick),
  MaskBox a mask-validated Entry (typing that breaks the
  mask reverts, never reaches the handler), TimeBox an
  HH:MM Entry with −/+ 15-minute steppers wrapping at
  midnight — COSMIC semantics on GTK. Only FileChooser
  (async FileDialog) and WebView (webkit6) remain GTK
  placeholders. Timer Properties hint corrected: runtime
  start/stop exists (2026-12-26), hint said it did not.

- **Icon-only toolbox + wireframe** (Joel, 2026-12-23): integrated
  Gambas-style icon-only toolbox in the widened 380px right pane
  (category headers, icon grid, single-line tooltip/status names
  the tool with no wrap/resize on hover, search+chips); canvas
  wireframe overlay outlining every visible control/container,
  containers double-framed, selected dashed with resize handles;
  each kind mocks itself recognisably even when empty.
- **Designer drag fix** (2026-12-24): visual drag-and-drop had
  never fired in the real UI; the drag mouse_area now lives inside
  the toolbox button, so dragging an icon onto the canvas drops
  at the cursor and releasing on the toolbox click-arms.
- **Font properties reach generated COSMIC code** (2026-12-26):
  TextBox/SearchBox/PasswordBox/MaskBox/TimeBox/DateBox/ComboBox
  entries emit `.size().font()`, CheckBox/Toggler emit
  `.text_size().font()` (family/size/bold/italic, form-font
  inheritance included) instead of a designer-only NOTE; kinds
  with no libcosmic font hook (Dropdown, SpinBox, menus…) still
  NOTE honestly. The Properties hint now reads the same
  `codegen::font_emits` list instead of a drifted copy.
- **Timer runtime start/stop** (2026-12-26): designer Enabled is
  the initial running state on every toolkit, no longer the
  whole story — generated COSMIC/GTK programs expose
  `timer1_start()` / `timer1_stop()` / `timer1_running()`
  handlers can call, Qt uses the QML Timer's native
  `start()`/`stop()`, tok-js gets `timer1_start/stop/running`
  over `setInterval`/`clearInterval`. A hidden (Visible off)
  Timer now also generates on GTK/Qt/tok-ui, matching COSMIC.
- **README/HELP drift** (2026-12-26): two-window/designer-window/
  All Tools wording reconciled to the one-window
  Toolbox|Properties|Links shape; Online Help is built (menu
  opens the wiki) — only the wiki's first page is still owed,
  via the GitHub web UI from `docs/HELP.md`.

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
