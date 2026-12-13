# RustyIDE

A Gambas-style **visual Rust IDE**, written in Rust with [libcosmic](https://github.com/pop-os/libcosmic) (Wayland only). v1, two-window layout since 2026-12-10 (Joel's interface mockup, Pluto colours).

Gambas is a visual BASIC IDE: a project browser, a form designer with a
toolbox and properties panel, a code editor, and a bottom panel with console,
tasks and breakpoints. RustyIDE copies that shape, adapted to Rust: forms are
`.form.json` files, code is real Rust, and Run means `cargo run`.

## What Gambas maps to what

| Gambas IDE | RustyIDE |
|---|---|
| Menu + toolbar | Header bar: RustyIDE, New Project, Open Folder, Save, Build, Run (F5, accent), Debug, Package, Stop, Designer — plus file tabs in the header centre (`main.rs`, `app.rs`, …) and `+` for a new file |
| Project Browser (Sources/Data tree) | Left panel: real files of the open project, grouped by directory (`Cargo.toml`, `src/`, `forms/`) — click a `.rs` file to edit it, a `.form.json` to design it (opens the designer window); Outline below lists the open file's structs/fns — click one to jump the cursor there |
| Form designer + Toolbox | **Designer window** (its own window, closes without quitting the IDE): form tabs in the title row, Toolbox on the left (Button, Label, TextBox, CheckBox, Slider, Panel), dotted-grid canvas in the centre, Properties on the right; Flex tab shows the v5 tree-schema preview with its own inspector; `+` creates a new form |
| Properties panel (changed = bold) | Designer window, right panel: Name, Text, X, Y, W, H, Bg colour, Visible, Enabled — edits apply live; properties that differ from a fresh control's default are shown **bold** |
| Double-click a control → its event | Double-click a control on the canvas → opens the code file and inserts the handler stub if missing, cursor on the stub |
| Code editor + syntax highlighting | Main window: multiline editor (libcosmic `TextEditor`) with breadcrumbs (`src > main.rs > fn main`), line count + cursor line shown, Save writes the file, tasks rescanned on save; autocomplete panel under the editor (`.` / `::` trigger, Enter/click accepts) |
| Tasks (TODO/FIXME) | Bottom Tasks tab: TODO / FIXME / NOTE from the open file, with file + line |
| Console | Bottom Terminal tab: `cargo check` / `cargo run` output streamed live, monospace |
| Breakpoints | Bottom Breakpoints tab: list + "Add breakpoint at cursor line" + Remove (stored in `rustide-breakpoints.json` in the project); Debug tab runs the binary under gdb with step/continue/watches |
| Problems | Bottom Problems tab: rust-analyzer diagnostics, click a row to jump to it; counts also in the status bar |
| New Project dialog | In-app dialog: Graphical Application / Console Application / Library, name + location; creates a real Cargo project, Graphical ones get a HelloWorld form (FMain + Button "Hello") — as a **modal overlay** (libcosmic `Application::dialog`), never in-flow, so opening it cannot squeeze or overlap the IDE underneath |
| Run with F5 | Header Run / F5 runs `cargo run` in the project dir on a background thread, streaming stdout/stderr; Stop kills it |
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

## Two-window layout (2026-12-10, Joel's interface mockup)

Two windows, one project — code in the main window, the designer in its own
window beside it (libcosmic `multi-window`, same mechanism as
rv64-emu-gui's display window). Each can be moved, resized, or closed on its
own; closing the designer never quits the IDE (its window is opened with
`exit_on_close_request: false`; the main window keeps the default, which
exits on close). The designer opens at startup next to the code window;
the Designer button (header, and the icon rail) raises it again if closed.

- Main window: icon rail (Files / Source Control / Design / Run — bundled
  SVG icons, Pluto's pattern, not system-theme lookups), Explorer tree
  grouped by directory with the Outline below (the Source Control rail
  button swaps the centre for the full Git manager view), breadcrumbs
  above the editor, bottom
  panel Terminal | Tasks | Breakpoints | Problems | Debug, status bar
  (branch + change count, diagnostics, rust-analyzer, Ln/Col).
- Designer window: form tabs in the title row (one per opened `.form.json`,
  Flex tab, `+` for a new form), Toolbox left, dotted-grid canvas centre,
  Properties right, status bar with control count + sync state.
- Pluto colours throughout: `#2E2E2E` base, `#FFFFFF`, `#3E88FF` accent,
  `#A1C0EB` glow trail, `#CF7DFF` highlight. The mockup's orange is blue
  here; the status bar is dark `#232323` with blue live bits, not a solid
  blue bar.

Not built (mockup shows them, the IDE does not fake them): File/Edit/View/
Run/Help dropdown menus (the same actions are header buttons); minimap (the
pinned text editor exposes no minimap); icon-rail Search / Extensions
buttons (no search or extensions yet); an Output tab (no separate output channel — Terminal is the
output); "Spaces: 4" (no indent setting to report). Keyboard shortcuts are
routed per window: Delete and Ctrl+Z/Y only fire in the designer window
(the event listener now carries the window id); F5/F10/F11 stay global.
File tabs keep unsaved text when switching (undo history does not survive a
switch — `EditorContent` is not cloneable).

## How to run (Joel's box)

Wayland only (no X11). From this workspace:

```sh
cargo run -p rustide
```

On first run it opens the HelloWorld demo project (`examples/hello-world/`),
so the IDE is never an empty grey window. If the demo folder is missing it is
scaffolded automatically.

## Controls audit (v1)

Every visible button is wired — there are no decorative controls:

- Header: New Project (modal dialog), Open Folder (xdg-portal folder picker, plus a
  path text field fallback under the tree), Save (saves form + code),
  Build (`cargo check`), Run (`cargo run`, F5), Stop (kills the running
  process; says so in the console when nothing runs).
- Project Browser: every file button opens that file; the Open path field
  opens a project folder by path.
- Designer window: Toolbox buttons arm placement (the armed one says "✓ placing"); Delete selected removes the
  selected control; "Generate program → src/bin" writes a complete,
  compilable libcosmic program for the form to `src/bin/<form>.rs` in the
  open project (controls at their designed absolute positions, state,
  messages and `button1_click`-style handlers wired; run it with
  `cargo run --bin <form>`). It refuses to overwrite a file RustyIDE did
  not generate. Hidden controls (Visible off) do not paint on the canvas
  and are omitted from the generated program.
- Code tab: "Add breakpoint at cursor line" toggles a breakpoint at the
  cursor; Breakpoints tab Remove buttons remove them.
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
  mockup): the Source Control rail button swaps the code window's centre
  for a dedicated Git view — Clone / Fetch / Pull (↓n) / Push (↑n) / Sync
  action bar, repo strip (branch ↑ahead ↓behind vs upstream, conflicts
  flagged), and tabs: Changes (staged / changes / untracked lists +
  commit box left, diff centre, branches / history / stashes / remotes
  right), History, Branches & Tags, Remotes, Clone. Clicking a changed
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

## What is NOT built yet

- **Icon editor, online help** —
  Gambas has both; RustyIDE does not yet.
  (Autocomplete, debugger stepping, the Git manager, the package
  builder, the profiler, the layout-sketch fix, the translation
  manager and the DB manager from this list are built — see the
  controls audit.)

## Verification

```sh
scripts/run-gate.sh   # cargo test + clippy + fmt --check
```

Gate: `cargo test --workspace` (257 tests: 188 in rustide-core + 69 in rustide,
plus 8 ignored live tests — run them explicitly with
`cargo test -p rustide --bin rustide live_gdb_breakpoint_round_trip -- --ignored`,
`cargo test -p rustide-core live_git_round_trip -- --ignored`,
`cargo test -p rustide-core live_git_manager_round_trip -- --ignored` (bare
remote + clone/commit/push/pull/branch/stash/per-hunk stage),
`cargo test -p rustide-core live_package_round_trip -- --ignored`,
`cargo test -p rustide-core live_profile_round_trip -- --ignored`, and
`cargo test -p rustide-core live_generated_program_compiles -- --ignored`,
`cargo test -p rustide-core live_i18n_module_compiles_and_translates -- --ignored`,
and `cargo test -p rustide-core live_db_manager_round_trip -- --ignored`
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
- Header: "RustyIDE" appears exactly once, on the left, with the
  menubar immediately to its right (`header_start`); the centre
  title is empty (libcosmic renders no centre element then).
  `header_menu_items` is unit-tested for order and messages.
- Drag/select/place math is untouched (v3, Joel confirmed
  "the mouse is perfect").

## On-box checks still owed (GUI cannot run in the sandbox — no Wayland compositor)

- Launch `cargo run -p rustide` on Plasma/Wayland and confirm the window
  opens with the HelloWorld demo project.
- Click a toolbox Button, click the canvas — the button appears; drag it —
  it moves; change Text in Properties — the canvas updates live.
- Double-click the Button — the Code tab opens with `button1_click()` stub.
- F5 — the demo prints "Hello from hello-world!" in the Console; Stop works.
- New Project dialog creates a Graphical project that opens with FMain.
- Open Folder portal picker opens a project.
- **Resize check (v4 fix):** maximise, then un-maximise to ~1024x700 — the form's blue title bar stops at the form's right edge, no panel is clipped, the Console spans the full window width with its scrollbar at the right edge, nothing overlaps; then maximise again, same. At ~800x600 the same must hold.
- **Header check (v4):** the header shows "RustyIDE" exactly once, on the left, with New Project / Open Folder / Save / Build / Run (F5) / Stop immediately to its right, and no centre title.
- **Right-panel check (v4):** Toolbox and Properties are visibly two sections with a divider between them; Properties inputs shrink with the panel, no input is clipped at the right edge.
- **Polish check (v1.1):** open Design and Code tabs at 1024x700 and maximised — the tab row stays on one line (path truncated with …), Toolbox items look like buttons, "Form FMain — 1 control" reads right, editor text is not jammed against its border.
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

Colours: Joel's Pluto palette — dark grey base `#2E2E2E`, white `#FFFFFF`,
accent+glow `#3E88FF`, glow trail `#A1C0EB`, highlight purple `#CF7DFF`.
