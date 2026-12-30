# RustyIDE Help

Version 0.2.0 — see `CHANGELOG.md` in the repository.

RustyIDE is a Gambas-style visual Rust IDE, written in Rust with libcosmic
(Wayland + X11, forced client-side decorations). Forms are `.form.json`
files, code is real Rust, and Run builds and launches the project.

This is the full help. It is the source for the online wiki page
(<https://github.com/infektedpc/RustyIDE/wiki>); the IDE's offline
**Help** reader deliberately carries only the key points, and
**Help → Online Help** opens the wiki in your browser.

## Getting started

- RustyIDE is **one window** (Erin, 2026-12-17, Gambas shape):
  Explorer narrow left, typed tabs across the top — `FMain.form`
  designer pane (toolbox + canvas + Properties), `FMain.class`
  code pane full width (toolbox/Properties hidden). The **Designer**
  button / Design rail / **View → Open Designer** opens the .form tab.
- **File → New Project…** opens the Gambas-style project wizard:
  Graphical (COSMIC, default), KDE (Qt 6), GNOME (GTK 4), Tok
  (tok-ui), Command-line, Database, or Library, with location,
  license, README, git and toolchain steps. KDE/GNOME are designer
  projects too: the same form generates QML (KDE, `qml/main.qml`) or
  GTK code (GNOME, generated UI module), with visible warnings for
  Stage 1 gaps. They need their system dev libraries installed to
  compile. A Tok project has no Cargo: `tokui.toml` marker, the form
  generates a tok-ui component (`fmain.tui`) with tok-js handlers in
  `fmain.js` (`ui.on(id, "click", fn)`, `setInterval` for Timer),
  plus `main.tok`. Generate/Run regenerates `fmain.tui`, inserts
  missing handler stubs, and compiles with the `tokui` compiler to
  `fmain.html` + `fmain.ppm` preview (the interactive runtime host
  needs rust-services). Open `.tok` files build/run with `tokc`
  (Build/Run buttons); compiler errors land in Problems. Tools are
  found via `$TOKC`/`$TOKUI`, PATH, or sibling `tok-lang`/`tok-ui`
  checkouts — a missing tool logs exactly where it looked.
- **File → Open Folder…** opens an existing project. The Explorer shows
  the whole project as a recursive tree (`src/` and `forms/` start
  expanded; hidden files and `target/` are not shown) with a text
  filter, New file/folder, and rename/delete in place.
- Click a `.rs` file to edit it; click `FMain.form` in Explorer Forms to design it, `FMain.class` for handlers. The Outline under the Explorer
  lists the open file's structs and functions — click one to jump there.
- **File → Project Properties…** sets the startup form, run arguments,
  environment variables and working directory used by Run.

## The designer

- Tabs across the top: .form/.class/Flex/files, **+** after the last
  tab creates a form+class pair or a code file. Content-sized.
- **Toolbox** (right pane tab, Gambas-style): category section
  headers over an **icon-only** grid in the widened right pane — no
  text labels; hover an icon and the single-line tooltip + status
  line name it (no wrapping or resizing on hover). Search box and category
  chips filter live (Basic / Input / Choice / Containers / Menus &
  bars / Data & views / Non-visual). Drag an icon onto the canvas and release to drop it there, or
  click an icon then click the canvas to place it (double-click
  inserts at the form centre, Esc disarms). Drag placed controls
  on the canvas to move them. No separate All Tools window.
- **Toolkit is automatic** (Gambas-style): the badge in the designer
  title bar shows the project GUI toolkit — a GTK project's form is a
  GTK form and its Toolbox shows just GTK tools (all 50;
  WebView is a live webkit6 page),
  Qt shows 49 (WebView unmapped; DateBox is a composed Popup calendar), COSMIC all 50, TOK-UI 37
  (TextArea, Dropdown, PasswordBox, SpinBox, DateBox, ColorButton,
  FileChooser, DrawingArea, Splitter, MaskBox, WebView, FontChooser
  and ColorChooser have no tok-ui
  primitive yet).
  tok-ui is flow layout, so generated rows group controls by
  designed y and exact canvas positions are approximated — the
  Generate warnings say so. **Show unsupported** in the Toolbox
  reveals the rest greyed with the reason, not placeable. A control
  already on the form that the toolkit cannot map warns in Properties
  and stays put. Switch toolkit in Project Properties > GUI toolkit —
  the Toolbox refilters immediately (Cargo.toml dependencies are not
  rewritten; the log says so).
- **Gambas look**: designer controls paint classic native-style
  in the Pluto palette — raised buttons, sunken entries, caption
  frames, native check/radio glyphs, compound mini-buttons
  (Dropdown/DateBox/FileChooser…), stock picture glyph, dashed
  non-visual Timer icon, disabled controls greyed. Designer-only;
  generated code is unchanged.
- **Wireframe canvas**: over a dotted grid (visible through
  container fills), every control and container carries a
  visible wireframe outline (containers double-framed; name
  chip bottom-left, skipped on short face-labelled controls
  unless selected; the selected control gets a dashed frame
  plus resize handles), so empty controls never vanish into
  the form. Each kind mocks itself recognisably even when
  empty: raised gloss/shadow buttons, sunken entries with a
  caret/placeholder, checkbox tick, combo arrow cell, slider
  ticks, segmented progress, mock tab heads, skeleton rows
  for empty lists/grids/trees, wireframe-X image box.
  Designer-only chrome; generated code is unchanged.
- **Canvas** (centre): drag to move, drag handles to resize (snap to
  grid and to other controls, with alignment guides), Ctrl-click for
  multi-select, arrow keys nudge, Delete/Duplicate/Copy/Cut/Paste/Lock
  and Z-order (Front/Forward/Backward/Back) in the square menu-style
  rows centred under the canvas, plus Grid snap, Undo/Redo and
  zoom −/Fit/+ in the status row. Zoom with the buttons or
  Ctrl+mouse-wheel; rulers track the zoom.
- **Double-click a control** to open its event handler: the code file
  opens and the handler stub is inserted if missing, cursor on the stub.
- **Properties** (right): with a control selected, edit Name, Text,
  geometry, colours (with swatches and a picker), font, ToolTip, Tag,
  Border (None/Plain/Sunken/Raised), Shortcut (a Button's Click, e.g.
  Ctrl+S), container Arrangement (Horizontal/Vertical + Spacing/Padding,
  children reflow), visibility,
  enabled state and control-specific values. With nothing selected it
  edits the form itself (title, size, background, font). Changed-from-
  default labels are bold. The panel also lists the form's events and
  control hierarchy, and the menu editor for form menus. Font
  family/size/bold/italic emit in generated code (entries and
  CheckBox/Toggler included; a few kinds with no font hook say so
  in Properties and in a generated NOTE). A Timer's Enabled is its
  initial running state — handlers call `timer1_start()` /
  `timer1_stop()` / `timer1_running()` in generated COSMIC/GTK/
  tok-js code (Qt: the QML Timer's `start()`/`stop()`).
- **Generate program → src/bin** writes a standalone program for the
  form. Run (below) regenerates what it needs automatically.
- Containers (Panel/Frame/Tabs/HBox/VBox/Splitter/Expander) really contain:
  drop a control onto one to embed it; drag it out to un-embed.
  HBox/VBox flow children in a row/column (Spacing/Padding, Spring
  absorbs leftover space); Splitter has two panes (drop side picks
  the pane, Ratio + Vertical split in Properties).
- **Drawing & layout** (toolbox): DrawingArea (paint surface, Bg
  colour, Draw event on click), HBox, VBox, Splitter, Spring.
- **Web & files** (toolbox): WebView (URL property;
  Pluto embed seam on COSMIC — address bar + Load handler, warned in
  generated code until Pluto's web view embeds; GTK generates a
  live webkit6 page — Load receives the final URL, Run/Generate
  add the webkit6 dependency, build needs libwebkitgtk-6.0-dev;
  Qt generates an external-open seam panel — address + Go opens the
  system browser and fires Load, warned, QtWebEngine not in the KDE
  template; tok-ui placeholder-warns), FileView/DirView (folder path + authored items),
  IconView (icon grid), FontChooser, ColorChooser, Expander
  (collapsible container, Expanded toggle), URLLabel (caption + URL),
  LCDLabel (seven-segment readout), ButtonBox (dialog buttons,
  first is default).
- **Editable inputs**: ComboBox (type freely or pick a completion
  item), ValueBox (formatted number, Format like `#,##0.00`),
  MaskBox (Mask like `###-##-####`; # digit, A letter, * any),
  TimeBox (HH:MM text, steppers in the generated program).
- **Data & views** (toolbox): GridView (columns + rows, cell
  selection), TreeView (nested nodes, expand/collapse) and ListView
  (multi-column, row selection). Properties edits Columns
  (`Name | Value`), Rows (`Alpha | 1; Beta | 2`) or Nodes
  (`Documents; -Report.txt`, one `-` per depth), plus Show header
  and Selection mode (Single/Multiple/None). Select fires on
  selection, re-clicking the selected row/cell fires Activate,
  TreeView also Expand/Collapse.

## Code editor

- Code tabs sit in a strip across the top of the coding window
  (content-sized pills, blue outline on the selected tab, Firefox-style
  ‹ › overflow arrows + edge fade when they no longer fit, **+** after
  the last tab for a new file, breadcrumb small at the strip's end).
- Line numbers live inside the coding window: a breakpoint line number
  is red, a bookmark is purple + ⚑.
- **Code menu**: Go to Definition (F12 in code), Hover, Rename…,
  Format, Toggle Bookmark (Ctrl+F2), Toggle Breakpoint (F9). These are
  rust-analyzer backed — diagnostics and completions are live when
  rust-analyzer is connected (status bar shows it; Problems tab lists
  diagnostics, click a row to jump).
- Autocomplete appears under the editor on `.` / `::`; Enter or click
  accepts. Find/Replace is Ctrl+F / Ctrl+H; project-wide Search and
  Bookmarks live in the bottom panel tabs.
- Save is Ctrl+S. Tasks (TODO/FIXME/NOTE) are rescanned on save and
  listed in the Tasks tab.

## Run, Build, Debug, Package

- **▶ Run** (header, or F5) is a single Run/Stop toggle: while
  anything runs it reads **■ Stop** in red; click or F5 stops it. There
  is no separate Stop button anywhere.
- The Run rule, logged in the Terminal before the exact cargo command:
  no form open → `cargo run`; a form open in a Graphical project → the
  form's generated UI module is regenerated, missing handler stubs are
  added to `src/main.rs`, then `cargo run` opens the window; a form
  open in any other project → `src/bin/<form>.rs` is regenerated and
  run with `cargo run --bin <form>`. A hand-written file at a generated
  path is run as-is, never overwritten.
- **Build** runs `cargo check`-style building with output in the
  Terminal. **Debug** builds then runs the binary under gdb: set
  breakpoints first (F9), then F5 continue, F10 step over, F11 step
  into, Shift+F11 step out; watches live in the Debug tab.
- **Package** builds a release binary and assembles a `.deb`.
- The bottom panel tabs are Terminal | Tasks | Breakpoints | Problems |
  Debug | Profile | Translations | Search | Bookmarks, with readable
  counts; the status bar shows branch, change/diagnostic counts,
  rust-analyzer state, Ln/Col, Spaces, UTF-8 and language.

## Flex designer

- The **Flex** tab in the designer pane edits tree-schema forms
  (`.form.ron` in `forms/`). If the project has none yet, a labelled
  sample login is shown — it is not saved to the project until you
  choose "Save sample as project form".
- **Design** mode: click a node to select it, edit it in the Flex
  Properties inspector; edits go through undo history and save to the
  `.form.ron`.
- **Preview** mode: live widgets at Mobile 390×844, Tablet 768×1024,
  Desktop 1280×800 or Fluid sizes. Preview state is ephemeral and
  never saved; button handlers are reported, not run. Reset preview
  clears the state.

## Git panel

- The Source Control rail icon opens the Git manager: branch, staged /
  changed / untracked files with diffs, stage/unstage, commit, and
  history. `.gitignore` is honoured; untracked folders collapse to one
  row; un-ignored `target/` build output is summarised on one visible
  line (`target/ — N build output files hidden`) and is never staged
  by Stage-all.

## Where files live

- Forms: `forms/<Name>.form.json` (flat designer) and
  `forms/<Name>.form.ron` (Flex). Generated UI: `src/<form>_ui.rs` in
  Graphical projects, `src/bin/<form>.rs` otherwise. Your handlers
  live in `src/main.rs` and are never overwritten.
- Breakpoints: `rustide-breakpoints.json` in the project. Bookmarks:
  `rustide-bookmarks.json`.
- Settings: `~/.config/rustide/settings.ron` (theme — Pluto Dark,
  Pluto Light, Pluto Purple, High Contrast Dark — font (Tok Mono everywhere by default, or System; `rustide --export-font` writes an installable TokMono.ttf), editor font size,
  tab width, panel visibility, AI provider, MCP servers).

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| Ctrl+N / Ctrl+O | New Project / Open Folder |
| Ctrl+S / Ctrl+Shift+S | Save / Save As |
| Ctrl+Q | Quit |
| Ctrl+Z / Ctrl+Shift+Z | Undo / Redo (editor or designer, by window) |
| Ctrl+X / C / V / A | Cut / Copy / Paste / Select All |
| Ctrl+F / Ctrl+H | Find / Find and Replace |
| Ctrl+Shift+F | Search in Project |
| F5 | Run / Stop (continue while debugging) |
| F9 | Toggle breakpoint |
| F12 | Go to Definition (code) / form ↔ code switch (designer) |
| Ctrl+F2 / F2 | Toggle bookmark / Next bookmark |
| F10 / F11 / Shift+F11 | Step over / into / out (debugging) |
| F4 / F6 | Properties / Toolbox panel (designer) |
| Ctrl+ + / − / 0 | Editor zoom in / out / reset |
| Arrow keys | Nudge selected control(s) (designer) |
| Ctrl+A / Esc | Select all controls / clear selection (designer) |
| Delete | Delete selected control(s) (designer) |

## FAQ / troubleshooting

- **The designer disappeared.** It is its own window; closing it never
  quits the IDE. Click **Designer** in the header (or View → Open
  Designer) to relaunch/raise it.
- **Run opened a window instead of my program** (or vice versa). That
  is the Run rule above: it depends on whether a form is open and the
  project type. The Terminal logs which rule fired and the exact
  command before running.
- **No completions / diagnostics.** Check the status bar: rust-analyzer
  must be connected. It needs to be installed and the project must be a
  Cargo project it can load.
- **Git panel shows thousands of files.** It should not: `target/` is
  summarised on one line. Adding `target/` to `.gitignore` silences it
  entirely.
- **KDE/GNOME project will not compile.** Those templates need Qt 6 /
  GTK 4 development libraries (and CMake for KDE) installed on the
  system; the generated README lists the packages.
- **Flex shows a sample login.** The project has no `.form.ron` yet.
  Save the sample as a project form, or add one under `forms/`.

## About

RustyIDE — a Gambas-style visual Rust IDE.
Credits: Joel, Erin, Hello nurse, and Dr Useful (Joel's Muse).
Licence: GPL-3.0-or-later (as declared in `Cargo.toml`; see `LICENSE`).
