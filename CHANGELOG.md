# Changelog

Version numbers bump by stage (semver): minor for a milestone
shape/feature set, patch for fixes.

## Unreleased

- **Qt URLLabel external-open guard** (2027-01-01):
  the generated Qt URLLabel opened any authored href
  unguarded and fired Click before opening; it now runs
  the same shared rule as the Qt WebView `go()` — one
  JS snippet (`QML_EXTERNAL_URL_CHECK_JS` in
  toolkit.rs) now feeds both Qt seams so they cannot
  drift, Click fires only when
  `Qt.openUrlExternally` returns true, and refusals
  log out loud. The shared regex also gained the
  DEL/C1 range (`\u007f`–`\u009f`) the Rust rule
  already refused via `char::is_control` (JS `\s`
  misses U+0085). Core 393 → 394 (+1 test, 12 ignored
  unchanged), fmt/clippy clean on rustide-core.
  Generated QML compile/run proof still owed on
  the test machine. Known remaining gap, next round: the
  generated GTK URLLabel is a raw `LinkButton`, which
  opens any URI with Click unconditional.
- **External-open port validation** (2026-12-31):
  continuation of the seam hardening — a present port
  must now be a number in 0..=65535 in all three
  mirrors (`helpers::external_url_ok`/`url_problem`,
  generated COSMIC `open_url`, generated Qt QML
  `go()`), so `https://example.com:abc` and `:99999`
  are refused out loud instead of spawning an opener
  the browser then rejects; the designer warning names
  the port, not the host. Empty port (`example.com:`)
  stays allowed (valid URL syntax); junk after an
  `[IPv6]` bracket refuses too. Assertions added
  inside existing tests, count unchanged. Generated
  Qt/COSMIC compile proof still owed on the test machine.
- **GTK Button Shortcut wired** (2026-12-30): the last
  warned-not-wired GTK property now fires — Generate emits
  one window-wide `EventControllerKey` dispatching each
  enabled Button's Shortcut to its Click handler (COSMIC/Qt
  parity), modifiers matched exactly with caps/num-lock
  state masked out, single characters case-insensitive,
  named keys via gdk keysym constants (Enter also accepts
  KP_Enter). Claim order mirrors `property_warnings`:
  enabled menu items first, then Buttons in form order —
  duplicates, disabled, and hidden buttons never wire, and
  the not-wired warning is gone. No shortcut on the form,
  no controller emitted. Generated-code compile proof still
  owed on a box with system GTK 4 dev libraries.
- **External-open seam hardening** (2026-12-30): one
  shared rule (`helpers::external_url_ok`) now governs
  every WebView/URLLabel external open — designer
  property warnings, generated COSMIC `open_url`, and
  generated Qt QML `go()` (self-contained mirrors).
  Scheme match is case-insensitive (`HTTPS://` opens),
  a real host is required (`https://` alone is
  refused), and whitespace/control characters or
  backslashes anywhere refuse the URL out loud.
  Load/Click handlers fire only when the opener
  actually spawned / `Qt.openUrlExternally` returned
  true, never for a refused URL. Qt stays 49/50, GTK
  50/50; on-box Qt/COSMIC compile proof still owed on the test machine.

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
  QML compile/run proof still owed on the test machine.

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

- **Icon-only toolbox + wireframe** (2026-12-23): integrated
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

- **One window, Gambas shape** : typed tabs across the top —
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
