# RustyIDE

A Gambas-style **visual Rust IDE**, written in Rust with [libcosmic](https://github.com/pop-os/libcosmic) (Wayland only). v1.

Gambas is a visual BASIC IDE: a project browser, a form designer with a
toolbox and properties panel, a code editor, and a bottom panel with console,
tasks and breakpoints. RustyIDE copies that shape, adapted to Rust: forms are
`.form.json` files, code is real Rust, and Run means `cargo run`.

## What Gambas maps to what

| Gambas IDE | RustyIDE v1 |
|---|---|
| Menu + toolbar | Header bar: New Project, Open Folder, Save, Build, Run (F5), Stop |
| Project Browser (Sources/Data tree) | Left panel: real files of the open project (`Cargo.toml`, `src/`, `forms/`, `README.md`) — click a `.rs` file to edit it, a `.form.json` to design it |
| Form designer + Toolbox | Centre Design tab: dark canvas (`#2E2E2E`), controls drawn as coloured widgets; Toolbox on the right (Button, Label, TextBox, CheckBox, Slider, Panel) — click a toolbox item, then click the canvas to place it; drag a control to move it; Delete key / button removes it |
| Properties panel (changed = bold) | Right panel: Name, Text, X, Y, W, H, Bg colour, Visible, Enabled — edits apply live; properties that differ from a fresh control's default are shown **bold** |
| Double-click a control → its event | Double-click a control on the canvas → switches to the Code tab and inserts `fn button1_click()` into `src/main.rs` if missing, cursor on the stub |
| Code editor + syntax highlighting | Centre Code tab: multiline editor (libcosmic `TextEditor`), line count + cursor line shown, Save writes the file, tasks rescanned on save |
| Tasks (TODO/FIXME) | Bottom Tasks tab: TODO / FIXME / NOTE from the open file, with file + line |
| Console | Bottom Console tab: `cargo check` / `cargo run` output streamed live, monospace |
| Breakpoints | Bottom Breakpoints tab: list + "Add breakpoint at cursor line" + Remove (stored in `rustide-breakpoints.json` in the project) |
| New Project dialog | In-app dialog: Graphical Application / Console Application / Library, name + location; creates a real Cargo project, Graphical ones get a HelloWorld form (FMain + Button "Hello") — as a **modal overlay** (libcosmic `Application::dialog`), never in-flow, so opening it cannot squeeze or overlap the IDE underneath |
| Run with F5 | Header Run / F5 runs `cargo run` in the project dir on a background thread, streaming stdout/stderr; Stop kills it |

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
- Design tab: Toolbox buttons arm placement (the armed one says "✓ placing"); Delete selected removes the
  selected control; "Layout sketch → console" prints a libcosmic layout
  sketch of the form into the console. Hidden controls (Visible off) do not paint on the canvas.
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

## What is NOT built yet

- **Debugger stepping** — breakpoints are listed and saved only; no
  step/continue/watches yet (that needs a real debug adapter).
- **Profiler, package builder, translation, DB manager, icon editor,
  Git panel, online help** — Gambas has all of these; RustyIDE v1 does not.
- **Autocomplete engine** — the rust-analyzer LSP client exists (v5 M4:
  `crates/rustide/src/lsp.rs`, diagnostics live in the Diagnostics tab,
  `didChange`/`didChangeWatchedFiles` after `.ui.rs` regeneration), but
  the completion trigger on `.` / `::` is not wired yet, and the code
  editor has no completion list.
- **Layout sketch is a sketch** — `form_to_rust_code` generates commented
  libcosmic widget lines for the form; it is not a complete program and
  the output says so.

## Verification

```sh
scripts/run-gate.sh   # cargo test + clippy + fmt --check
```

Gate: `cargo test --workspace` (148 tests: 124 in rustide-core + 24 in rustide),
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
