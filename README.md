# RustyIDE

A Gambas-style **visual Rust IDE**, written in Rust with [libcosmic](https://github.com/pop-os/libcosmic) (Wayland + X11, forced client-side decorations). **Version 0.2.0** (see `CHANGELOG.md`). One window (Erin, 2026-12-17, Gambas shape): Explorer narrow left, typed tabs across the top — `FMain.form` designer pane (canvas centre, right pane only with Toolbox|Properties|Links tabs — integrated Gambas-style icon-only toolbox in the widened 380px right pane (Joel, 2026-12-23): category headers, icon grid, single-line tooltip/status names the tool with no wrap/resize on hover, search+chips), `FMain.class` code pane full width with the right pane hidden; handlers live in `src/f_main.rs` (old projects: `src/main.rs` presents as .class). Tabs content-sized, Firefox overflow, blue outline selected.

Gambas is a visual BASIC IDE: a project browser, a form designer with a
toolbox and properties panel, a code editor, and a bottom panel with console,
tasks and breakpoints. RustyIDE copies that shape, adapted to Rust: forms are
`.form.json` files, code is real Rust, and Run builds and launches the
project — with a form open, its window (see the Run rule below).


**Help menu (Joel, 2026-12-15):** Help is the last top menu —
**Help** opens the offline key-points reader (searchable, key points
only), **Online Help** opens the full help wiki in the browser
(<https://github.com/infektedpc/RustyIDE/wiki>; page content source:
`docs/HELP.md` — the wiki's first page must be created once via the
GitHub web UI), **About RustyIDE** shows version, year, licence
(GPL-3.0-or-later, as declared in `Cargo.toml`; see `LICENSE`) and credits (Joel, Erin, Hello nurse, Dr Useful).

## What Gambas maps to what

| Gambas IDE | RustyIDE |
|---|---|
| Menu + toolbar | Header bar (interface mockup): RustyIDE + File/Edit/Code/View/Help dropdown menus left (native libcosmic menu widget, shortcut labels shown); no code tabs in the title bar (Erin, 2026-12-15 — they sit in a strip across the top of the coding window, below); Build, Debug, Package, Designer, and one Run/Stop toggle right (▶ Run accent, green on hover; while anything runs it reads ■ Stop in red — click or F5 stops it; no separate Stop button anywhere) |
| Project Browser (Sources/Data tree) | Left panel: the whole project as a recursive tree (nested folders expand/collapse with indent; `src/`/`forms/` start expanded; hidden files and `target/` are not shown) with a text filter, New file/folder, rename and delete in place — click a `.rs` file to edit it, a `.form.json` (▦) click a `.form.json` (▦) to design it (opens/raises its `FMain.form` designer tab in the one window); Outline below lists the open file's structs/fns — click one to jump the cursor there. Project Properties (Explorer header / File menu) sets the startup form, run arguments, environment variables and working directory for Run |
| Form designer + Toolbox | **Designer** (one window, Erin 2026-12-17 Gambas shape — the 2026-12-15 separate designer window and All Tools window are gone): the `FMain.form` typed tab shows the dotted-grid canvas in the centre and the right pane only, with Toolbox|Properties|Links tabs; the integrated toolbox is icon-only in the widened 380px right pane (Joel, 2026-12-23) — all 50 controls grouped Basic / Input / Choice / Containers / Menus & bars / Data & views / Non-visual under category headers, icon grid, search+chips filtering live, single-line tooltip/status names the tool with no wrap/resize on hover; picking a tool arms placement (click canvas to place, drag for rect, click toolbox again to release); canvas controls are Gambas-look (raised buttons, sunken entries, caption frames, compound mini-buttons, native check/radio glyphs, dashed non-visual Timer icon, Pluto palette, designer-only paint) plus a wireframe overlay (Joel, 2026-12-23): every visible control/container outlined over the dotted grid (name chip bottom-left, skipped on short face-labelled controls unless selected so it never covers the face), containers double-framed, selected dashed with resize handles; each kind mocks itself recognisably even when empty (Joel, 2026-12-23: "buttons should look like buttons") — raised gloss/shadow button faces, sunken entries with caret/placeholder, stroke checkbox tick, combo arrow cell, slider ticks+grip thumb, segmented progress track, mock tab heads, skeleton rows for empty lists/grids/trees, wireframe-X image placeholder, Properties/Links are the other right-pane tabs; Flex tab shows the v5 tree-schema preview with its own inspector |
| Properties panel (changed = bold) | Designer pane, right pane Properties tab: Name, Text/Label/Placeholder/Title/Content, Items / page titles + page texts (`|` separated), Value/Min/Max/Step, Selected index, Checked, Image path, X, Y, W, H, Bg colour, Visible, Enabled — only the fields the selected control actually has — edits apply live; properties that differ from a fresh control's default are shown **bold** |
| Double-click a control → its event | Double-click a control on the canvas → opens the code file and inserts the handler stub if missing, cursor on the stub |
| Code editor + syntax highlighting | Main window: code tab strip across the top of the coding window (pill tabs, `rs main.rs` ext chip, dirty dot, selected tab blue `#3E88FF` outline, content-sized, Firefox-style ‹ › overflow arrows + edge fade, no scrollbar, `+` after the last tab for a New Rust/text file; breadcrumb `src › main.rs › fn main` small at the strip's end), multiline editor (libcosmic `TextEditor`) with a line-number gutter inside the coding window (one shared border/background, subtle divider, no circles column — breakpoint line number red, bookmark purple + ⚑, cursor-centred), line count + cursor line shown, Save writes the file, tasks rescanned on save; autocomplete panel under the editor (`.` / `::` trigger, Enter/click accepts); Find/Replace bar (Ctrl+F/Ctrl+H), project Search + Bookmarks bottom tabs, rust-analyzer definition (F12 in code) / hover / rename / format — see Tier 2 Stage 8 below |
| Tasks (TODO/FIXME) | Bottom Tasks tab: TODO / FIXME / NOTE from the open file, with file + line |
| Console | Bottom Terminal tab: `cargo check` / `cargo run` output streamed live, monospace |
| Breakpoints | Bottom Breakpoints tab: list + Jump + Remove (stored in `rustide-breakpoints.json` in the project); F9 / "Breakpoint (F9)" button toggles at the cursor line (line number turns red); Debug tab runs the binary under gdb with step/continue/watches |
| Problems | Bottom Problems tab: rust-analyzer diagnostics, click a row to jump to it; counts also in the status bar |
| New Project dialog | Gambas-style "Select a project" modal overlay (libcosmic `Application::dialog`, never in-flow): name field at top (focused, validated inline — Create stays disabled until the name is a valid project name and the target folder is free), 2-column grid of project-type cards in Pluto colours (accent-highlighted selection, double-click a card to create, arrow keys move selection, Escape cancels) — Command-line application, Database application (graphical + SQLite: form, `src/db.rs` rusqlite starter, `.db` file opens in the Database manager), Graphical application (COSMIC, default; HelloWorld form FMain + Button "Hello", GUI `src/main.rs` whose handlers you own, generated `src/f_main_ui.rs`, pinned libcosmic with Wayland + X11 and forced client-side decorations, plain `cargo run` opens the form window), KDE application (Qt 6 via cxx-qt + QML; designer form generates `qml/main.qml`; needs Qt 6 dev libraries + CMake), GNOME application (GTK 4 via gtk4-rs, HeaderBar client-side decorations; designer form generates the GTK UI module; needs system GTK 4 dev libraries), Library — location row, Create / Cancel bottom-right; "Options…" keeps the project-space (git/README/license), toolchain-detection and summary steps. GTK/Qt Stage 1 (2026-12-15): KDE/GNOME are designer projects — same form generates QML/GTK code with a control mapping table and visible warnings for Stage 1 gaps (Qt WebView only — DateBox is a composed Button+Popup calendar, container nesting flattened, form menus not generated; GTK maps all 50 — WebView is a live webkit6 page, Run/Generate add the webkit6 dependency only when a form carries one); compile proof needs system Qt/GTK libraries. Tok/tok-ui target (2026-12-16): Tok application (tok-ui) wizard card — no Cargo, `tokui.toml` + form generating `fmain.tui` (37/50 kinds map to tok-ui primitives, placeholders + warnings for the rest, flow-layout rows by designed y) with tok-js handlers in `fmain.js`, `main.tok` built/run via tokc, Run compiles the component with tokui to HTML+PPM preview, tokc/tokui errors in Problems, `.tok` syntax highlighting in core |
| Run with F5 | Header Run / F5 launches the project on a background thread, streaming stdout/stderr; Stop kills it. The rule, logged in the Terminal before the exact cargo command: no form open → `cargo run` (the main binary); a form open in a Graphical project → the form's generated UI module is regenerated from the current design, missing handler stubs are added to `src/main.rs`, then `cargo run` opens the window; a form open in any other project → `src/bin/<form>.rs` is regenerated and run with `cargo run --bin <form>`, the project's own `main.rs` untouched. A hand-written file at a generated path is run as-is, never overwritten. The libcosmic dependency is added to `Cargo.toml` (and logged) only when a form program needs it and it is absent |
| Status bar | Branch (from `.git/HEAD`), error/warning counts, rust-analyzer status, Ln/Col, UTF-8, language — dark bar, live bits in Pluto blue `#3E88FF` |

## Resize fix (2026-12-08, v1.1)

Joel maximised then un-maximised on Plasma/Wayland and the layout fell apart (screenshot `yikes-a59bff5f.png`): the New Project dialog showed as a big empty rectangle, the form canvas squeezed to ~165px with overlapping controls, and a Button-sized blue bar painted over the console. Root causes, all in `crates/rustide/src/app.rs` unless noted:

1. **Dialog in-flow** (`view()`, was ~line 1134): the New Project card was the first child of the main column, full-width, stealing ~250px; the middle row (Fill) + bottom panel (hard Fixed 210px) then exceeded the window height and iced overlapped them. Fix: the dialog is now `Application::dialog()` — a real libcosmic modal popover, centred, max 520px wide, taking no layout space. Create/Cancel close it as before.
2. **Unclipped canvas** (`draw()`): iced's Canvas does not clip geometry to its bounds, and `Form::add_control` (`crates/rustide-core/src/form.rs`) only clamped a control's top-left corner, so a wide control clicked near the form edge stuck out past the form and painted over neighbouring panels. Fix: placement now clamps the *whole* control inside the form, and `draw()` intersects every control rect with the form rect before painting (pure function `rustide_core::layout::clamp_rect_to`, unit-tested).
3. **Fixed panels**: left 230px / right 260px / bottom 210px were hard `Fixed` sizes. Fix: middle row and bottom panel split the height 3:1 by `FillPortion`, side panels split the width 23:51:26 capped at 230/260px, all three panels scroll when short. Layout math lives in `crates/rustide-core/src/layout.rs` and is unit-tested at 1024x700, 800x600, 400x300 and 200x150.
4. **Text overflow at small scales**: caption text had a 9px minimum size, so at scale ~0.26 it spilled out of its rect onto the neighbours. Fix: text is drawn only when it fits the scaled rect (estimated width check); the name tag only appears at scale ≥ 0.5.

## GUI polish (2026-12-08, v1.1, same round)

Libcosmic-native only, no new deps, same palette, 8px gaps everywhere:

- Centre tab row stays on one line: long editor paths are truncated in the middle (`rustide_core::layout::truncate_middle`, e.g. `/home/infektedpc/…/src/main.rs`) instead of wrapping onto two lines.
- Form canvas draws the form as a real window: drop shadow, accent title-bar strip with the form name, subtle border. Sliders are a dark track with a thumb (not a solid blue bar); Panels are visibly lighter than the form; hidden controls (`Visible` off) no longer paint at all.
- Toolbox items are real standard buttons, not bare blue links; the one being placed says "✓ placing". "Delete selected", "Layout sketch → console" and "Add breakpoint at cursor line" are real buttons too. The code editor has 8px inner padding so text is not jammed against its border.
- Properties: all inputs are the same (Fill) width; "Form FMain — 1 controls" is now "Form FMain — 1 control".
- Console stays monospace; bottom tabs and the right panel cannot overlap it at any width (proportion layout above). Every visible control is still wired — see the audit below; the polish adds no decorative controls.

## Layout: one window, typed tabs, right pane only (2026-12-17)

RustyIDE opens as **one window** (Erin, 2026-12-17, Gambas
shape; supersedes the 2026-12-15 two-window layout below in
earlier rounds' notes). Explorer narrow left, typed tabs
across the top: `FMain.form` is the designer pane (canvas
centre, right pane only with Toolbox|Properties|Links tabs),
`FMain.class` is the code pane full width with the right pane
hidden. The Designer header button, the Design rail icon, or
View > Open Designer opens/raises the `.form` tab — no
separate designer or All Tools window. Picking a form in the
Explorer/Git panel also opens/raises its tab. Whole-centre panels (Git / Database / Icon / AI) cover
the main window's code pane; collapsing the panel from the
rail returns the code pane. Tabs everywhere — code tab
strip, designer title-bar form tabs, bottom-panel tabs —
are only as wide as their text + icon (+ close × where
present) and never stretch to fill their bar; leftover bar
space stays empty and `+` sits immediately after the last
tab. Bottom tabs keep readable counts and scroll sideways
when narrow instead of squeezing.

- Main window: title bar with RustyIDE + File/Edit/Code/View/Help menus left,
  Build / Debug / Package / Designer / one Run/Stop toggle right
  (no code tabs in the title bar — Erin, 2026-12-15). Below:
  icon rail (Files / Source Control / Database / Icon / AI /
  Design / Run, Settings gear pinned at the bottom — bundled SVG
  icons, Pluto's pattern, not system-theme lookups), Explorer tree
  grouped by directory with the Outline below (rail buttons swap
  the centre for the Git manager / DB manager / icon editor / AI
  panel), code tab strip across the top of the coding window
  (pill tabs + `+`, breadcrumb small at its end), editor, bottom
  panel Terminal |
  Tasks | Breakpoints | Problems | Debug | Profile | Translations |
  Search | Bookmarks, status bar (branch + change count,
  diagnostics, rust-analyzer, Ln/Col, Spaces: N, UTF-8, language).
- Designer pane (`FMain.form` tab): dotted-grid canvas centre,
  right pane only (380px) with Toolbox|Properties|Links tabs —
  icon-only toolbox (category headers, icon grid, search+chips,
  single-line tooltip/status), Properties, and Links (control ->
  event -> handler -> touched controls, ⚠ unlinked, click creates
  stub). No left toolbox, no separate window.
- Pluto Dark by default, Erin's palette exactly: `#2E2E2E` dark
  grey background/surfaces/canvas, `#434343` hover (and the
  selected pill tab's raised fill), `#FFFFFF` text, `#3E88FF`
  accent, `#A1C0EB` secondary, `#CF7DFF` highlight purple,
  `#232323` status bar with blue live bits (not a solid blue
  bar). No Ubuntu purple/orange. The header/window chrome is a
  real libcosmic custom theme built from the palette — Pluto
  Dark included, not libcosmic stock dark — so buttons and menus
  hover `#434343` too. Settings offers Pluto Light (dark text on
  light, Pluto-blue accent), Pluto Purple (Pluto Dark surfaces,
  purple accent) and High Contrast Dark; themes apply live
  across the window and persist.

Not built (mockup shows them, the IDE does not fake them): Run/Help
dropdown menus (Build/Debug/Package/Designer/Run are header buttons;
File/Edit/Code/View/Help menus are real); minimap (the
pinned text editor exposes no minimap); icon-rail Search / Extensions
buttons (no search or extensions yet); an Output tab (no separate output
channel — Terminal is the output). Keyboard shortcuts are
routed by focus: designer keys only fire while the designer
pane is focused; F5/F10/F11 stay global.

**Designer Tier 1 essentials (2026-12-13, Gambas parity):**
arrow keys nudge 1 unit (Shift = 20-unit grid step), Ctrl+arrows
resize, Ctrl+A select all (nudge/delete/duplicate/copy/cut act on
the set; Properties edits the primary), Esc deselects/cancels
placement, Ctrl+D duplicate, Ctrl+C/X/V copy/cut/paste (internal
clipboard, +16 offset, fresh unique names, handler stubs not
copied), PageUp/PageDown z-order forward/backward and
Ctrl+PageUp/PageDown front/back, Ctrl+L lock (locked controls
cannot move/resize/delete, padlock shown), undo covers place,
delete and Properties edits (typing coalesced into one entry),
alignment guides + snap-to-other-controls while dragging/resizing
(grid snap first, guide within 6 units wins), form properties
(W/H/title/bg) when nothing is selected, Fg field + colour
swatches for Bg/Fg/form bg, Events list in Properties (per-kind
events, checkmark when the handler exists, click inserts/jumps to
the stub; non-default events are stub-only until codegen wires
them), hierarchy/control list in z-order (click selects hidden or
overlapped controls), Ctrl+S saves from the designer, F4 toggles
Properties, F6 toggles Toolbox, F12 switches form/code.

**Designer Tier 2 multi-select (2026-12-15):** Ctrl-click adds/
removes a control from the selection (primary = last added,
highlight border; Ctrl-click empty space is a logged no-op);
dragging empty canvas lassos every visible control the band
intersects (Ctrl-drag adds to the set, Esc cancels, plain click
still deselects); dragging any member moves the whole set
(locked members stay, the set clamps rigidly inside the form,
grid/guide snap acts on the grabbed member); resize handles sit
on the set's bounding box and scale members proportionally;
Properties shows Align (left/centre/right/top/middle/bottom),
Distribute (horizontal/vertical, 3+), and Same size as primary
(width/height/both) buttons while 2+ are selected — locked
controls are skipped and the Terminal log says so. Keys:
Ctrl+Alt+L/C/R/T/M/B align, Ctrl+Alt+H/V distribute,
Ctrl+Alt+W/E/S same width/height/both (designer-focused only).
Every operation is one undo entry.

**Designer Tier 2 menu editor (2026-12-15):** the Menus section
at the end of the Properties scroll (below Controls; no panel
moved) edits the form's menu bar — add/remove/rename menus and
items, ↑/↓ reorder, separator toggle, Enabled/Checkable/Checked,
one level of submenu (+ Sub), and a shortcut per item
(`Ctrl+O`, `Ctrl+Shift+S`, `F5`). Menus save in the `.form.json`
(`menus`, serde-default so old forms load), preview as a titles
row under the canvas title strip, and generate a real native
libcosmic menu bar in the program's header: items dispatch
`Message` variants to `menu_<menu>_<item>_click` handlers
(checkable items receive the tick state), shortcuts show as
menu labels and fire via a keyboard subscription (ignored key
events only, so typing in a text field never triggers one).
+ handler inserts/jumps to the stub in `src/main.rs` (✓ when it
exists, like Events); Run inserts any missing. Empty labels,
duplicate/invalid shortcuts and dead shortcuts (disabled,
separator, submenu parent) show as ⚠ warnings in the section —
never silent. Typing coalesces into one undo entry; every
discrete op is one entry.

**Designer Tier 2 real flat containers (2026-12-15):** Panel,
Frame and Tabs really hold controls now (`parent` + `tab_page`
in the `.form.json`, serde-default so old forms load;
coordinates stay absolute form coordinates, parent-relative
offsets are computed for clipping and codegen). Placing a
control onto a container embeds it; dragging a control onto a
container embeds on release, dragging it out un-embeds — the
canvas highlights the drop target and labels the outcome at
the cursor while dragging, and a cycle (container into its own
child) or a locked container refuses with the reason in the
Terminal. The Properties Parent section embeds/un-embeds
without dragging and picks the tab page for a Tabs child
(children show only on their page; hierarchy clicks reveal the
page). Children move with their parent (locked subtrees stay),
are clipped to the container on canvas and in hit-testing
(innermost wins), nest indented in the hierarchy list, and
delete/duplicate/copy/paste as a subtree (deleting a container
deletes its children, one undo). Group drag/align/nudge act on
selection roots so a selected child follows its selected
parent instead of moving twice; resizing a container leaves
unselected children in place, clipped. Generated code nests
children inside the container widget at relative offsets (Tabs
children conditional on the selected page; a hidden container
omits its subtree). ScrollArea is not a parent — its content
is authored text — but it can be a child. No new keys.
**Explorer depth + Project Properties (Tier 2 Stage 7,
2026-12-15):** the Explorer (same column, same place) shows the
whole project recursively — nested directories with
expand/collapse and indent, forms marked ▦, code files by
extension as before; hidden entries and any `target/` build
folder are excluded (a note under the tree says so), symlinked
folders are leaves, never followed. The header gains New file /
New folder / Refresh / Project… and a filter box (matches name
or path, parents shown, × or Esc clears). Each row's … opens an
in-place action strip (New file / New folder / Rename /
Delete); names are edited inline (Enter commits, Esc cancels)
and validated in core — single component, inside the project,
no hidden/`target` names, collisions refused naming the
existing path, all reasons shown in the Explorer, never silent.
A new `Name.form.json` is created as a real empty form and
opened in the designer; renaming a form updates its internal
name, open tabs, breakpoints and the startup-form reference;
deleting asks first in a dialog naming the full path and is
permanent (no trash step — the dialog says so), and is refused
while an open dirty file is inside. The tree rescans after
every IDE file operation and when the Explorer is brought
forward. **Project Properties** (Explorer Project… / File >
Project Properties…) is an overlay dialog like Settings:
startup form selector (every `.form.json` in the project, or
(none) = open form / main binary), run arguments (shell-quoted
one line), environment variable key=value rows, and working
directory — saved to `rustide-project.ron` in the project root
(serde-default fields, old projects load; a malformed file is
shown and Run refuses rather than guessing). Run re-reads it
every time: the startup form is regenerated and launched
whether or not it is open (its UI module when `src/main.rs`
declares it, else the generated `src/bin/<form>.rs`), arguments
go after `--`, environment variables are set for the program
(keys logged, values never), and cargo spawns in the working
directory (`--manifest-path` added when it is not the project
root). Build/Debug/Package do not use these settings; the
dialog says so.

**Code editor depth (Tier 2 Stage 8, final, 2026-12-15):**
the Find bar (Ctrl+F) gains a Replace row (Ctrl+H focuses
it): literal-text replacement (no regex/`$1`), Replace one /
Replace All with the count shown in the bar, Case and
whole-Word toggles, Replace All as one undo entry. A
Project… button / Ctrl+Shift+F opens the bottom panel's new
**Search** tab (appended after the existing seven tabs,
whose order is unchanged): plain-text search across the
project's text files — hidden files and `target/` excluded
like the Explorer, symlinked folders never followed,
binary/oversize (>1 MiB) files skipped and counted, hits
capped and truncation reported — as `file:line:col` preview
rows that open the file at the line. Replace-in-project is
two-step: preview counts, an explicit Confirm, then files
are rewritten on disk — except unsaved open files, which
are skipped untouched and named (save, then search again);
results are from disk and the tab says when unsaved files
may differ. **rust-analyzer navigation:** F12 in the code
pane is go-to-definition (F12 in the designer still
switches form→code; code→designer stays on the Designer
button/rail), Hover (button / Ctrl+Alt+H / Edit menu) shows
the hover text in a panel under the editor, Rename Symbol
(Ctrl+Alt+R) opens a dialog and applies the workspace edit
across files — preflighted all-or-nothing, open buffers
edited in place and left unsaved (named in the result),
closed files written, edits outside the project or file
create/rename/delete operations refused with the reason —
and Format Document (Shift+Alt+F) formats via
rust-analyzer, falling back to `rustfmt` on stdin when the
server is unavailable or errors; either way one undo entry.
Every one of these shows a visible reason when
rust-analyzer is missing/starting/failed (including a
rustup shim without the component, probed with
`--version`), the file is not Rust, or the server finds
nothing — never a silent nothing; unanswered requests
expire visibly after 20 s. **Bookmarks:** Ctrl+F2 toggles
at the cursor line, F2/Shift+F2 step through them
(wrapping), the bottom **Bookmarks** tab lists them
(click jumps, Remove deletes), stored per project in
`rustide-bookmarks.json` with the line's text so a bookmark
follows its line when the file shifts (and says so when
its line is gone — stale). **Breakpoints:** F9 toggles at
the cursor line. A narrow **gutter** strip sits inside the coding
window at its left edge — one shared editor
border/background, subtle divider, line numbers only,
no circles column and no separate gutter box (Erin,
2026-12-15): breakpoint line number red, bookmark line
number purple with ⚑, cursor line in Pluto blue, click a
number to jump — showing a window of lines
centred on the cursor, because the pinned TextEditor
exposes no line numbers or scroll offset to align with;
it follows the cursor rather than pretending pixel
alignment. Breakpoint changes during a debug session
apply at the next Debug launch (the log says so);
conditional breakpoints are Tier 3 (the DAP model carries
lines only today).

**Tier 2 summary (2026-12-15, Gambas parity, layout
locked throughout):** Stage 1 multi-select completion
(Ctrl-click, lasso, group drag/resize, align/distribute/
same-size); Stage 2 menu editor (form menus, native menu
bar + shortcuts in generated programs); Stage 3 real flat
containers (Panel/Frame/Tabs parenting, embed/un-embed,
clipping, nested codegen); Stage 4 property editors
(colour picker, font editor, items rows, Image Browse,
grouped Properties); Stage 5 toolbox batch 1 (TextArea,
Timer, DateBox, ColorButton, FileChooser, MenuButton,
Toolbar, StatusBar, PasswordBox); Stage 6 canvas
zoom/pan/rulers, drag-rect creation, toolbox double-click
insert, tab-order editor, control context menu; Stage 7
Explorer depth (recursive tree, filter, file operations)
+ Project Properties (startup form, run args/env/working
directory); Stage 8 code editor (replace, project
search/replace, rust-analyzer definition/hover/rename/
format, bookmarks, F9 breakpoints). Flex Stage A
(2026-12-15, as Erin queued it after Tier 2): the Flex tab
loads real project `forms/*.form.ron` files (sample login
only when none exists, labelled as sample, savable into the
project), and a Design/Preview toggle swaps the
click-to-select tree for a live interpreter — real widgets
with ephemeral state keyed by node id (toggles, sliders,
inputs, dropdowns, radios, lists, tabs all work; button
presses are reported, handlers not run; preview never
mutates or saves the design) at Mobile 390×844 / Tablet
768×1024 / Desktop 1280×800 / Fluid viewport presets.
Custom widgets render as named placeholders. FlexRow
(Stage B) and SubForms + codegen (Stage C) follow.

File tabs keep unsaved text when switching (undo history does not survive a
switch — `EditorContent` is not cloneable).

## Menus, wizard, Find, Run/Stop (2026-12-13, menu round)

- **File**: New Project… (wizard), Import Project…, Open Folder…,
  Save, Save As…, Project Properties…, Quit RustyIDE. **Edit**: Undo, Redo, Cut, Copy,
  Paste, Select All, Find…, Find and Replace…, Search in Project…,
  Next Bookmark (F2). **Code** (Erin, 2026-12-15 — these used to be
  buttons on the editor status row): Go to Definition (F12), Hover,
  Rename…, Format, Toggle Bookmark (Ctrl+F2), Toggle Breakpoint (F9)
  — all with working
  shortcuts (Ctrl+N/O/S/Shift+S/Q, Ctrl+Z/Shift+Z, Ctrl+X/C/V/A/F,
  Ctrl+H, Ctrl+Shift+F). **View**: Explorer /
  Source Control / Database / Icon Editor / AI Assistant panels,
  Open Designer (open/raise the `.form` tab), Designer Toolbox,
  Designer Properties, Grid Snap, Terminal (bottom panel), Status Bar, Outline,
  Breadcrumbs, Theme submenu, Zoom In/Out/Reset, Toggle Maximize.
  View toggles write the same Settings fields the Settings dialog
  edits — one source of truth, persisted the same way.
- **New Project wizard** (4 steps, Back/Next/Cancel, progress shown):
  1) type (Graphical/Console/Library) + name + location; 2) project
  space — what gets created, git init toggle, README toggle, license
  (None/MIT/Apache-2.0, written to `LICENSE` + Cargo.toml); 3)
  toolchain — actually runs `rustc/cargo/rust-analyzer/gdb --version`
  and `rustup toolchain list`, shows found/missing with install hints,
  and can pin a channel into `rust-toolchain.toml`; 4) summary +
  optional first `cargo check` after Create. Cancel creates nothing.
- **Import Project**: folder picker (portal + path fallback), detects
  Cargo project kind (Graphical if forms present, Library, Console),
  refuses non-Cargo folders plainly, shows toolchain detection, and
  only adds what is ticked (forms/ dir, git init) before opening.
- **Find bar** (Ctrl+F): query, n of m, previous/next (Enter/
  Shift+Enter), Case + whole-Word toggles, Replace row (Ctrl+H),
  Project… opens the Search tab, Esc closes. The pinned editor
  has no match-highlight API, so the current match is selected.
  (Tier 2 Stage 8; see the editor-depth section above.)
- **Editor undo/redo**: snapshot history (the pinned editor has
  none), typing coalesces, cleared on file switch. AI Apply and
  completion accept are undoable too.
- **Run/Stop**: one button. Idle: ▶ Run (accent, green on hover).
  Running/debugging/profiling: ■ Stop (red); click or F5 stops the
  running thing (paused debug session: F5 continues, clicking Stop
  still stops). Green/red are theme palette roles in all four
  themes, contrast-checked.

## How to run (Joel's box)

Wayland or X11 (winit picks from the session; client-side decorations are forced on both, so the header/title-bar tabs render identically). From this workspace:

```sh
cargo run -p rustide
```

On first run it opens the HelloWorld demo project (`examples/hello-world/`),
so the IDE is never an empty grey window. If the demo folder is missing it is
scaffolded automatically. The demo is a real GUI app: Run (F5) inside the IDE
opens its FMain window (Button "Hello" prints `Hello!` to the Terminal), and
plain `cargo run` inside `examples/hello-world/` does the same.

## Controls audit (v1)

Every visible button is wired — there are no decorative controls:

- Header: File menu (New Project wizard, Import Project, Open Folder,
  Save, Save As, Quit RustyIDE with unsaved-changes guard), Edit menu
  (Undo/Redo/Cut/Copy/Paste/Select All/Find — editor context, honest
  disabled states; Paste stays enabled because the clipboard cannot be
  peeked synchronously, an empty paste says so in the Terminal), View
  menu (panel/window toggles with checkmarks, in sync with Settings;
  zoom in/out/reset; theme quick-switch; Toggle Maximize — the pinned
  toolkit has no fullscreen API), Build (`cargo check`), Designer, and
  the one Run/Stop toggle (F5 same; green hover as Run, red as Stop;
  Stop also ends a debug or profile session). New/Open/Save header
  buttons retired into the File menu so the header stays uncrowded.
- Project Browser: every file button opens that file; the Open path field
  opens a project folder by path.
- Designer (`.form` tab, right-pane Toolbox): Toolbox buttons arm placement (the armed one says "✓ placing"); Delete selected removes the
  selected control; "Generate program → src/bin" writes a complete,
  compilable libcosmic program for the form to `src/bin/<form>.rs` in the
  open project (controls at their designed absolute positions, state,
  messages and `button1_click`-style handlers wired; by hand it runs with
  `cargo run --bin <form>`, and Run (F5) with the form open regenerates
  and launches it — or, in a Graphical project, regenerates the UI module
  behind `src/main.rs` instead). It refuses to overwrite a file RustyIDE
  did not generate, and adds the pinned libcosmic dependency to
  `Cargo.toml` (logged) when the project lacks one. Hidden controls (Visible off) do not paint on the canvas
  and are omitted from the generated program — except the non-visual Timer,
  which still generates and ticks. Designer Font family/size/bold/italic
  (control, else form font) emit in generated COSMIC code for text,
  entries (`.size().font()`) and CheckBox/Toggler (`.text_size().font()`);
  kinds with no libcosmic font hook (Dropdown, SpinBox, menus) carry an
  honest NOTE in the generated source. Timer Enabled is the initial
  running state: generated programs expose `timer1_start()` /
  `timer1_stop()` / `timer1_running()` for handlers (Qt: QML Timer
  `start()`/`stop()`; tok-js: same-named functions over
  `setInterval`/`clearInterval`).
- Code tab: Code > Toggle Breakpoint (F9) / F9 toggles a breakpoint
  at the cursor line; Breakpoints tab Remove buttons remove them.
  Code > Go to Definition/Hover/Rename…/Format/Toggle Bookmark do
  what they say, with the result or refusal shown under the editor.
  The editor status row is status only ("15 lines · cursor line 1 ·
  saved").
- Bottom: Console / Tasks / Breakpoints / Diagnostics tabs switch panels;
  Clear console clears the console; "Errors only" hides plain
  stdout/system lines and shows only stderr/panic rows. Console rows
  with a parsed file:line:col (panics, `cargo -->` diagnostics) get a
  jump button that opens that file at that line in the Code tab. A
  panic in Run output auto-switches the bottom panel to Console.
- Flex canvas (v5): double-click a Button / TextInput / Toggler to
  auto-assign its event binding (e.g. `BtnSignInPressed`), inject the
  handler arm into the project's user logic file, and jump the code
  editor to the new arm's `todo!()`. Run flushes pending form changes
  and saves the editor first; Stop kills the whole cargo process
  group (`killpg`), not just the cargo child.
- Diagnostics tab (v5 M4): rust-analyzer diagnostics, each with an
  Open button that jumps to the file:line. When rust-analyzer is not
  installed the tab says so and the IDE works without it.
- Debugger (backlog round 2): Debug in the header builds the project
  and runs the binary under gdb (`gdb --interpreter=dap`, DAP client
  in `crates/rustide/src/dap.rs`). Breakpoints set before launch stop
  execution; the Debug tab shows the call stack and the top frame's
  locals, with Continue (F5), Step Over (F10), Step Into (F11),
  Step Out (Shift+F11), Pause, Stop. Needs `gdb` installed
  (`sudo apt install gdb`); without it the IDE says so and keeps
  working. No conditional/data breakpoints, no disassembly, no
  remote debugging.
- Git manager (backlog round 3, made fully featured to Joel's approved
  mockup; presentation rebuilt to the mockup 2026-12-13): the Source
  Control rail button swaps the code window's centre for a dedicated
  Git view — action bar right (Clone / Fetch / Pull ↓n / Push ↑n
  primary / Sync), repo strip (name, remote slug, branch pill,
  ahead/behind pills), 308px lists left (commit-box card with Commit /
  Commit & Push / Amend, STAGED / CHANGES / UNTRACKED sections with
  status chips and +/− stats), centre underline tabs (Diff / History /
  Branches & Tags / Remotes / Clone, Unified|Split segmented), mono
  diff with line-number gutters, sign column and tinted rows, Git
  Output under the centre, 292px BRANCHES / HISTORY / STASHES /
  REMOTES & SYNC right. Clicking a changed
  file shows its diff (Unified or Split; additions Pluto blue, removals
  highlight purple) with stage/unstage/discard per file and per hunk
  (`git apply --cached` / `--reverse` on a rebuilt one-hunk patch),
  blame and file history under the diff; clicking a commit shows its
  diff. Branches: checkout (remote branches create tracking branches),
  create, delete / force-delete behind a confirm banner; tags are
  read-only. Stashes: push (incl. untracked) / pop / apply / drop
  (confirm). Remotes: add / remove. Clone: URL + destination (derived
  from the URL when empty), shallow and submodule options, progress
  streamed to the Git Output panel underneath, cloned project opens on
  success; a non-empty destination is refused plainly. Pull is
  fast-forward only (`--ff-only`) — a diverged branch or conflict
  surfaces git's own error and the conflict list, never a forced merge.
  Backend shells out to the user's `git` (core `git.rs`) on a worker
  thread; every command and its output lands in Git Output.
  `GIT_TERMINAL_PROMPT=0` always: RustyIDE never prompts for or stores
  credentials — a private repo needs the user's credential helper or
  SSH key, and an auth failure says exactly that. Commit still stages
  nothing implicitly. History is a decorated list, not a drawn graph.
  Untracked status uses `--untracked-files=normal`, so `.gitignore`
  is honoured and a wholly untracked directory collapses to one
  `dir/` row; un-ignored `target/` build output is summarised as
  one visible `target/ — N build output files hidden` line (never
  stageable, excluded from Stage-all), and untracked rows cap at
  200 with a visible "+N more" summary.
- Package builder (backlog round 4): Package in the header runs
  `cargo build --release` streamed to the Terminal, then assembles a
  `.deb` on a worker thread — a failed build never packages a stale
  binary. Name/version/description come from the project's
  `Cargo.toml` (workspace-inherited values resolved from the parent
  manifest; a missing description gets a plain generated line and
  the console says so). The package holds the binary in `usr/bin/`,
  a `.desktop` file in `usr/share/applications/` (with `Icon=` only
  when the project really has an icon asset), and lands at
  `dist/<package>_<version>_<arch>.deb`; the console shows the exact
  path, size, and the `sudo dpkg -i` line. Built with
  `dpkg-deb --build --root-owner-group` when installed, else the
  `.deb` (ar + ustar) is written directly. Maintainer comes from
  git config, else a clearly editable placeholder. No
  AppImage/Flatpak/rustpack, no signing, no dependency detection.
- Profiler (backlog round 5): the Profile tab's "Build & profile"
  builds release with debug info (cargo profile env vars — your
  `Cargo.toml` is never edited), then runs the binary under gdb,
  interrupting it many times a second and recording every thread's
  stack (core `profile.rs`, gdb MI). Hot spots rank by self time
  with a Pluto-blue bar, self/total percentages, and file:line
  from the debug info — click a row to jump there. Program output
  streams to the Terminal; Stop kills the program and shows the
  samples so far (that is how a long-running app gets profiled).
  gdb, not `perf`: gdb is already the debugger's dependency, while
  perf needs its package plus a relaxed `perf_event_paranoid`.
  Percentages are sampling estimates; the program's stdin is not
  forwarded. No flamegraph yet.
- Translation manager (backlog round 7): the Translations tab collects
  every form text (`forms/*.form.json` control texts, `*.form.ron`
  titles/labels/placeholders) plus Rust literals marked `tr!("…")` /
  `t!("…")` in `src/` — unmarked literals are never collected, so the
  table is not flooded with format strings and paths. One editable
  column per language (Add language with a code like `es`, `pt-BR`);
  untranslated cells are marked with a Pluto-purple ●. Rescan merges:
  existing translations are preserved (including unsaved edits),
  vanished strings stay as obsolete rows at the bottom, new strings
  arrive untranslated. Save writes one human-editable file,
  `i18n/translations.ron` (all languages; a malformed file is
  reported and never overwritten). "Generate i18n module" saves, then
  writes `src/i18n.rs` (marker-guarded): embedded table,
  `i18n::set_language("es")`, `tr!("Hello")` / `i18n::tr("Hello")`
  with source-text fallback (regional codes fall back to the primary
  language). Std-only in the user's project. Generated flat-form
  programs do not use translations for control texts yet.
- DB manager (backlog round 8): the Database rail button swaps the
  code window's centre for a SQLite manager (rusqlite with the
  bundled SQLite C library — no system `sqlite3` install needed;
  core `db.rs`). Open an existing `.db` / `.sqlite` / `.sqlite3`
  file (path entry, xdg-portal Browse, recent-this-session and
  in-this-project lists) or Create a new one; a failed open keeps
  the previously open database. Schema browser left (tables with
  row counts, views, indexes; columns with type / PK / NOT NULL /
  GENERATED / DEFAULT under the selected object), row grid centre
  paged at 50 with an honest "showing X–Y of Z rows" line, NULLs
  in Pluto purple, BLOBs as `<blob N bytes>` placeholders (never
  raw bytes, not editable). Click a row into the edit strip:
  Save row / Insert as new row / New row (clear) / Delete row
  (confirm banner); every field has an explicit NULL toggle so
  empty text and NULL stay distinct; values convert by column
  affinity and a non-convertible value is refused plainly.
  Generated columns are shown, never written. Views and indexes
  are read-only; WITHOUT ROWID tables edit by primary key.
  New table form (name + columns with cycled types TEXT /
  INTEGER / REAL / NUMERIC / BLOB / BOOLEAN / DATE, PK / NOT NULL)
  and Drop behind a confirm naming the object and its row count.
  SQL box underneath: one statement at a time (multiple
  statements refused plainly, never silently first-only),
  results capped at 500 rows and labelled, writes report rows
  affected + last insert id, errors are SQLite's own message, a
  runaway query is interrupted after ~5 s. Opening a database
  does not modify it (read probe only; a read-only file opens
  read-only and says so); locked and not-a-database files refuse
  plainly. SQLite only — no PostgreSQL/MySQL server connections.
- Icon editor (backlog round 9): the image rail button swaps the
  code window's centre for a pixel icon editor (core `icon.rs`).
  Tools left (pencil, eraser, fill, line, rectangle, ellipse,
  eyedropper; filled-shape toggle), Pluto palette swatches + custom
  `#RRGGBB` entry, master size 16/32/48/64/128/256, zoom with a
  pixel grid, snapshot undo/redo, Clear. Canvas centre with a
  transparency checkerboard; shape drags preview and commit on
  release. Right: live previews at every standard size, Open
  (path entry, xdg-portal Browse, or the project icon the package
  builder would install), Save PNG, and "Export set → assets/"
  writing `assets/icon.png` (256 — exactly where the package
  builder's `find_icon` looks, so Package installs it into
  `hicolor/256x256/apps/`) plus `assets/icons/icon-{16,32,48,64,
  128,256}.png`. PNG only — SVG editing is not built, and the
  view says so. AI generation (Joel asked "can we hook it to an
  ai"): a prompt box + Generate wired to an OpenAI-compatible
  images endpoint (`POST {base_url}/images/generations`) with
  Joel's own API key; base URL, model and key are configurable in
  Settings (gear button) and stored in the IDE settings file
  (`~/.config/rustide/settings.ron`, chmod 0600, never in the
  project, key shown masked only). A local image model cannot run
  on the Haswell box, so generation is API-only and the view says
  so; with no key the Generate area names what is missing and the
  button is disabled — never a fake button. The request runs on a
  worker thread; the generated image lands on the canvas at the
  master size (undoable), provider errors surface the provider's
  own message. Request construction and response parsing are
  unit-tested against canned responses; a live generation needs
  Joel's key and is unproven until he runs it.

- AI coding assistant + MCP both ways (Joel: "add in a hook to ai to
  help with coding", "make it compatable with the way these ai's hook
  in with the connectors stuff", "both"): the sparkles rail button
  swaps the centre for the AI panel (core `ai.rs` + `mcp.rs`).
  Chat over an OpenAI-compatible chat completions endpoint with the
  same provider/key as icon generation (chat base URL + chat model
  configurable in Settings, gear button; same settings file, key
  masked, never in the project; no key = plain setup message and
  disabled buttons). Whole-response, not streaming — a "Thinking…"
  indicator shows meanwhile. Context is explicit: Open file /
  Selection / Diagnostics toggles with a "Will send: …" preview
  line naming exactly what is attached (same helper builds the
  preview and the request). Explain selection, Fix diagnostics and
  Generate code actions; fix/generate replies become a proposed
  edit shown as a diff (Git manager colours) with Apply / Reject —
  Apply writes through the editor (undoable, unsaved until Save)
  and refuses if the file changed since the proposal; code blocks
  in replies get an explicit Insert-at-cursor button. Nothing is
  ever applied silently.
  MCP client (connectors in): add MCP servers (name + command +
  args, the standard connector shape) in Settings, Connect in the
  panel starts
  the server over stdio, its `tools/list` tools are offered to the
  model, and every tool call shows in the transcript with server,
  tool, arguments and result (max 8 tool rounds per message). A
  server that fails to start or dies mid-call is reported plainly
  and chat continues without it.
  MCP server (connectors out): `rustide --mcp [project]` serves the
  project to an outside AI over stdio JSON-RPC, no GUI needed.
  Tools: `list_files`, `read_file`, `write_file`, `edit_file`,
  `search` (jailed to the project root — absolute paths, `..` and
  symlink escapes refused), `diagnostics` (`cargo check`
  JSON), `build`, `run_tests` (fixed cargo commands). There is
  deliberately no shell tool. Read-only vs write is stated in
  every tool description and `annotations.readOnlyHint`. Hook an
  MCP client in with e.g.:
  ```json
  {
    "mcpServers": {
      "rustide": {
        "command": "rustide",
        "args": ["--mcp", "/path/to/project"]
      }
    }
  }
  ```
  Live chat against a real provider is unproven until Joel runs it
  with his key (request/response/tool loop are unit-tested against
  canned data and a fake MCP server); the MCP server and client
  are proven live against the built binary (ignored tests below).

- Settings (gear button at the bottom of the icon rail, modal dialog):
  Appearance (theme — Pluto Dark default / Pluto Light / Pluto Purple /
  High Contrast Dark, applied live across both windows via a real
  libcosmic custom theme plus palette roles for app-painted surfaces:
  designer canvas + dotted grid, flex selection/guides, Git/AI diff
  colours, DB NULL/BLOB, status bars, icon checkerboard; editor font
  size 10–24 pt for the code editor, SQL editor and Terminal rows;
  tab width 2/4/8 — Tab inserts spaces to the next tab stop, Shift+Tab
  unindents, status bar reports Spaces: N; existing literal tabs keep
  the pinned editor's built-in rendering width, which it does not
  expose; word-wrap toggle), Editor/UI toggles (status bars, bottom
  panel, Explorer Outline, breadcrumbs, designer grid snap to the 20-unit dotted grid, off by default so the
  free drag stays free), and AI (provider base URL, image model, chat
  base URL, chat model, masked/secure API key, MCP server add/remove —
  moved here from the icon editor and AI panel, which now point at
  Settings; the panel keeps Connect/Disconnect + tool display).
  Everything persists in `~/.config/rustide/settings.ron` (chmod 0600):
  appearance/editor/UI changes save at once, a typed replacement key
  applies on Save/Close,
  a malformed file needs a second informed Save and is never silently
  overwritten, old settings files load with new fields defaulted.
  DB-manager recents persist in settings too (they were session-only).
  Authored form-control colours, icon pixels and swatches are user
  data and are not themed.

- Designer toolbox (2026-12-12, Joel: "i want all of those"): thirteen
  new controls — Dropdown, Toggler, RadioGroup (one control with an
  item list, both designers agree), ProgressBar, Spinner, Image,
  Divider, SearchBox, SpinBox, ListBox, Tabs, ScrollArea, Frame —
  grouped under category headers with a glyph each. Every one is
  real end to end: placeable/draggable/selectable/deletable on the
  absolute canvas with a faithful theme-palette preview, Properties
  fields (changed-from-default bold), saved in `.form.json` (old
  files load with defaults), generated into the flat-form program as
  working libcosmic code with state + Message + handler
  (`dropdown1_change(selected: usize)`, `toggler1_toggle(checked:
  bool)`, `spin_box1_change(value: f64)`, …; double-click stubs use
  the same signatures), present in the flex RON schema + flex
  preview + inspector + `generate_ui_file`, and their texts/items/
  page bodies are picked up by translation extraction. Honest
  floors: Panel/Frame/Tabs are real containers since Tier 2
  Stage 3 (see above); a flat ScrollArea scrolls its text
  content and cannot hold controls (it can be embedded as a
  child); a child sticking out of its container's left/top
  edge is clamped to the edge in generated code with a NOTE
  comment (iced padding cannot be negative) while the designer
  clips it exactly; the canvas
  Image preview is a labelled placeholder naming the path (the
  generated program and flex preview show the real image, and a
  missing file shows "Image missing: …" instead of crashing);
  flex Dropdown/RadioGroup/Slider/SpinBox with no event bound yet
  generate a labelled "unbound — double-click to bind" placeholder
  because libcosmic requires their callbacks. The ignored
  live-compile test now generates a flat program containing EVERY
  toolbox control plus a flex form with every new kind (bound, plus
  one unbound) and `cargo check`s both against pinned libcosmic.

## What is NOT built yet

- **Online help wiki page** — the Help > Online Help menu item
  is built and opens the GitHub wiki in the browser, but the
  wiki's first page must be created once via the GitHub web UI
  (page content source: `docs/HELP.md`); until then the link
  lands on GitHub's create-wiki prompt.
  (Autocomplete, debugger stepping, the Git manager, the package
  builder, the profiler, the layout-sketch fix, the translation
  manager, the DB manager and the icon editor from this list are
  built — see the controls audit.)

## Verification

```sh
scripts/run-gate.sh   # cargo test + clippy + fmt --check
```

Gate: `cargo test --workspace` (560 tests: 385 in rustide-core + 175 in rustide,
plus 14 ignored live tests — run them explicitly with
`cargo test -p rustide --bin rustide live_gdb_breakpoint_round_trip -- --ignored`,
`cargo test -p rustide-core live_git_round_trip -- --ignored`,
`cargo test -p rustide-core live_git_manager_round_trip -- --ignored` (bare
remote + clone/commit/push/pull/branch/stash/per-hunk stage),
`cargo test -p rustide-core live_package_round_trip -- --ignored`,
`cargo test -p rustide-core live_profile_round_trip -- --ignored`, and
`cargo test -p rustide-core live_generated_program_compiles -- --ignored`,
`cargo test -p rustide-core live_graphical_scaffold_and_example_check -- --ignored`
(a fresh Graphical scaffold and a copy of `examples/hello-world` both
`cargo check` as GUI programs),
`cargo test -p rustide-core live_i18n_module_compiles_and_translates -- --ignored`,
`cargo test -p rustide-core live_db_manager_round_trip -- --ignored`,
`cargo test -p rustide-core live_icon_export_found_by_package_builder -- --ignored`,
and `cargo test -p rustide-core live_mcp -- --ignored` (build `rustide`
first: spawns the binary in `--mcp` server mode and drives it with real
JSON-RPC, and connects the MCP client to it as an external process)
— the generated-program one `cargo check`s a generated flat-form program
and a generated v5 `.ui.rs` against the pinned libcosmic in a throwaway
project under `target/`; the i18n one compiles and runs a generated
`src/i18n.rs` and checks the translated output),
`cargo clippy --workspace --all-targets`, `cargo fmt --check`,
`cargo check --workspace`, and a debug build of the `rustide` binary.

## v4 — resize garble, round 2 (2026-12-08)

After maximise → un-maximise the designer still garbled: a `#2E2E2E`
form rect painted over the Console and the bottom panel's scrollbar
sat mid-window. Root causes, verified against the vendored iced
layout code:

- The middle row was `FillPortion(23/51/26)` + `max_width` caps.
  A portion child is laid out with min == max == its share, a
  capped container does not hand freed space back, and content
  whose intrinsic width exceeds its share can make a node wider
  than its share — so the row overflowed the window. Fixed sides
  (left 230, right 260) + centre `Fill` now: `middle_row_widths`
  always sums to the row width (tests at 800/1024/1920).
- The bottom panel's root column had no width (`Column` defaults
  to Shrink), so it sized to its longest console line (~750px)
  instead of the window. It is now `width(Length::Fill)`.
- The canvas painted form geometry with no clip (iced's Canvas
  does not clip to its bounds), so a form rect computed from
  stale/intermediate bounds — 776×582, aspect exactly 640:480 —
  painted over the Console. `draw()` now clips shadow, form
  background, title bar, border and controls to the canvas bounds
  via `clip_rect_to_bounds` (layout.rs).
- Right panel: Properties fields are now label-above-input
  (`prop_field`), the long hint line is two short lines, the
  panel is fixed 260px with a Fill-width vertical-only
  scrollable, and a `widget::divider::horizontal::default()` rule
  separates Toolbox from Properties.
- Header: "RustyIDE" appears exactly once, on the left. Actions split
  start/end (`header_start_items` / `header_end_items`, unit-tested)
  so centre file tabs keep their width at ~1024px; at most four tabs
  render around the active one with a "+N ›" overflow button
  (`visible_tab_window`, unit-tested).
- Drag/select/place math is untouched (v3, Joel confirmed
  "the mouse is perfect").

## On-box checks still owed (GUI cannot run in the sandbox — no Wayland compositor)

- Launch `cargo run -p rustide` on Plasma/Wayland and confirm the window
  opens with the HelloWorld demo project.
- Click a toolbox Button, click the canvas — the button appears; drag it —
  it moves; change Text in Properties — the canvas updates live.
- **Toolbox check (2026-12-12):** place each of the thirteen new controls
  (Dropdown, Toggler, RadioGroup, ProgressBar, Spinner, Image, Divider,
  SearchBox, SpinBox, ListBox, Tabs, ScrollArea, Frame), edit their
  Properties (items, value/range, selected, checked, image path), drag
  and delete them, double-click for the handler stub, then Generate
  program and run it — every control behaves; flex tab equivalents too.
- Double-click the Button — the Code tab opens with `button1_click()` stub.
- F5 — the demo's FMain window opens (Button "Hello"); clicking it prints
  "Hello!" in the Terminal; Stop works. Move the button in the designer,
  F5 again — the window shows the new position, handler edits intact.
- New Project dialog creates a Graphical project that opens with FMain.
- Open Folder portal picker opens a project.
- **Resize check (v4 fix):** maximise, then un-maximise to ~1024x700 — the form's blue title bar and dot grid stop at the canvas column (never over Properties or the bottom rows), no panel is clipped, the Console spans the full window width with its scrollbar at the right edge, nothing overlaps; then maximise again, same. At ~800x600 the same must hold.
- **Header check:** "RustyIDE" once, File/Edit/Code/View/Help left, no code tabs in the title bar, Build/Debug/Package/Designer/▶ Run right; code pill tabs in the strip across the top of the coding window, readable at ~1024px; open 7+ files and check ‹ › overflow arrows + edge fade, no scrollbar; `+` after the last code tab offers New Rust file / New text file.
- **One-window designer check (2026-12-17/23):** launches as one window; `FMain.form` tab = canvas centre + right pane only (Toolbox|Properties|Links, icon-only toolbox in 380px, category headers, search+chips, tooltip/status single line no wrap/resize on hover), `FMain.class` tab = code full width, right pane hidden; Designer button / Design rail icon / View > Open Designer opens/raises the `.form` tab (no separate designer/All Tools window). Drag a toolbox icon onto the canvas — drops at cursor; release on the toolbox — click-arms. Git/Database/Icon/AI panels cover the code pane and collapsing them returns it.
- **Palette check (2026-12-13):** flat `#2E2E2E` everywhere including header chrome, `#434343` on hover (tabs, `+` menus, header/toolbox buttons) and on the selected pill tab, white text, `#3E88FF` accent, `#A1C0EB` secondary, `#CF7DFF` highlight; no Ubuntu purple/orange.
- **Right-panel check:** Toolbox|Properties|Links are tabs in the one right pane (380px in the designer); Properties inputs shrink with the panel, no input is clipped at the right edge.
- **Polish check (v1.1):** open Design and Code tabs at 1024x700 and maximised — the tab row stays on one line (path truncated with …), Toolbox items look like buttons, "Form FMain — 1 control" reads right, editor text is not jammed against its border.
- **Control resize check (2026-12-13):** place a Button — eight white
  handles appear on selection; drag each corner/edge — it resizes live,
  Properties X/Y/W/H track, cursor changes direction over handles;
  with Grid snap on (status-bar toggle) the moving edge lands on the
  20-unit grid, off it resizes freely; Ctrl+Z undoes the whole resize
  in one step, Ctrl+Y redoes; in the designer pane; Save, reopen —
  size persists.
- **Tier 1 designer check (2026-12-13):** place two controls;
  arrows nudge 1, Shift+arrows 20, Ctrl+arrows resize; Ctrl+A
  selects both (borders on both), Esc clears; Ctrl+D duplicates
  offset with a fresh name; Ctrl+C/V pastes, Ctrl+X cuts;
  PageUp/PageDown + Ctrl+PageUp/PageDown change overlap order;
  Ctrl+L locks (padlock shows, drag/resize/Delete/nudge blocked),
  Ctrl+L again unlocks; delete then Ctrl+Z restores; type in a
  Properties field then one Ctrl+Z undoes the typing run; drag a
  control near another's edge/centre — guide line shows and it
  snaps (grid snap on and off); resize an edge toward another
  control — snaps with guide; Esc, then edit form Title/W/H/Bg in
  Properties (canvas title strip + background follow, controls
  stay inside a shrunk form); Bg/Fg swatches + hex fields work;
  Events list shows checkmarks for existing handlers and inserts
  missing stubs; hierarchy list selects a hidden/overlapped
  control; Ctrl+S saves while designer focused; F4/F6 hide/show
  Properties/Toolbox; F12 flips designer/code. In the designer pane.
- **Tier 2 multi-select check (2026-12-15):** place three
  controls; Ctrl-click two (borders on both, primary highlight),
  Ctrl-click one again (drops out); Ctrl-click empty space
  (selection unchanged, Terminal says so); drag a rubber band
  around two controls (accent band, both select on release),
  Ctrl-drag a band around the third (adds), Esc mid-band
  (selection unchanged); plain click empty deselects; drag any
  member (whole set moves, one Ctrl+Z undoes); lock one member,
  group-drag (locked stays) and align (locked skipped, log
  says so); drag a bounding-box corner handle (set scales);
  Properties Align/Distribute/Same-size buttons and
  Ctrl+Alt+L/H/W keys; place-mode click, double-click handler
  jump, and single resize still behave. In the designer pane.
- **Tier 2 menu-editor check (2026-12-15):** in Properties →
  Menus (scroll to the bottom), + Add menu, rename it File,
  + Item in File, rename Open…, shortcut Ctrl+O; add a
  separator and a Quit item (Ctrl+Q); canvas title strip gains
  a File row. Set a second item's shortcut to ctrl+o — a ⚠
  duplicate warning appears. Click + handler on Open… (stub
  `menu_file_open_click` lands in src/main.rs, row flips to
  ✓ handler). Save (Ctrl+S), Run (F5): the generated window's
  header shows File; Open…/separator/Quit render, Ctrl+O fires
  the handler (Terminal/println), clicking Quit fires too.
  Add a View menu with a checkable Word Wrap — tick flips in
  the menu and the handler prints the state. ↑/↓ reorder,
  ✕ remove, Ctrl+Z undoes each step. In the designer pane.
- **Tier 2 containers check (2026-12-15):** place a Panel,
  place a Button inside it (Terminal: embedded in Panel1);
  drag the Panel (Button follows, one Ctrl+Z undoes both);
  drag the Button out onto empty form (drop label says
  un-embed, release un-embeds); drag it back onto the Panel
  (accent highlight + embed label); place a Frame inside the
  Panel, select the Panel, Properties → Parent → "Embed in
  Frame1 — own child, cannot" (refusal logged, nothing moves);
  shrink the Panel so the Button sticks out (Button clipped at
  the Panel edge, clipped part not clickable); hierarchy list
  shows Button indented under Panel, click selects it; place
  Tabs, put a Label on page 1 and a CheckBox via Parent + page
  2, switch pages in Properties Selected index (children swap);
  duplicate the Panel (children copied), delete the Panel
  (children go too, one Ctrl+Z restores); Run — generated
  window shows children inside their containers. In the designer pane.
- **Drag check (v3 fix):** drag a control across the form — it must stay under the cursor with no jump on the first move. (Was: `CursorMoved` carried window-absolute coordinates into the canvas-relative mapping, so a drag jumped by bounds.x/scale right and bounds.y/scale down.) Click-to-place a control — it must land where clicked.

## Layout

```
Cargo.toml                  workspace
crates/rustide-core/        no GUI deps: forms, projects, highlighting,
                            codegen, tasks, breakpoints, process runner
crates/rustide/             libcosmic app binary
examples/hello-world/       demo project (scaffolded on first run if absent)
scripts/run-gate.sh         test + clippy + fmt gate
```

Colours: Erin's Pluto palette exactly — dark grey background `#2E2E2E`,
hover `#434343`, white text `#FFFFFF`, accent `#3E88FF`, secondary
`#A1C0EB`, highlight purple `#CF7DFF`. No Ubuntu purple/orange.
