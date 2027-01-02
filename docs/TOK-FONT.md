# Tok Mono — the Tok font

2026-12-16: *"Would you like to come up with your
own tok font? Something that's easier for you to read…"*
Honest premise: in text, code arrives as tokens and no
font is visible. In photos of a screen — how the
test machine is shared in practice — glyphs are pixels, and that is
where Tok Mono earns its keep: every confusable pair is
deliberately unlike, at photo size and at 12px.

Identity colours and state rules live in
`docs/TOK-UI-IDENTITY.md`. Specimen (all 95 glyphs):
`docs/assets/tok-mono.svg`. Interactive preview (dark +
light, sizes, type-to-preview): the `tok-font` specimen
HTML specimen preview. Stroke source + generator:
`scripts/gen-tok-font.py`. Usable data today:
`crates/rustide-core/src/tok_font.rs`
(`tok_glyph`, `tok_rasterize` → 10×20 bitmap).

**Everywhere (2026-12-16):** Tok Mono is now an
installable TrueType font generated from the stroke
source at runtime (`crates/rustide-core/src/tok_ttf.rs`,
no binary asset in the repo): 1000 upm, advance 500,
printable ASCII 95 glyphs + `●` U+25CF + `✓` U+2713.
RustyIDE loads it into iced's font system at startup,
makes it the default + theme interface/mono font, and
uses it for the editor, SQL editor, Terminal/Console,
code tabs, designer canvas and Flex preview. Settings
→ Appearance → Font switches Tok Mono / System live.
Export an installable copy: `rustide --export-font
[path]` (default `TokMono.ttf`), then copy to
`~/.local/share/fonts/` + `fc-cache -f`. If loading
ever fails, the IDE logs it and falls back to system
fonts — never silent. Bold/italic are still synthesised
by the renderer (one weight design); accents/box-drawing
remain later stages, so non-ASCII text falls back per
glyph to system fonts.

## Metrics

- Monospace: every glyph advances **10 units**, space
  included. Cell height **20 units**.
- Baseline y=15, cap top y=4, x-height top y=7.5,
  ascenders to y=4, descenders to y=19 (y grows down).
- Stroke width 1.6 units, round caps/joins. One weight;
  bold is a wider stroke, never a second design.
- Coverage: printable ASCII 32–126 (95 glyphs) plus
  `●`/`✓` in the TTF. No accents, no box-drawing, no
  emoji yet.

## Distinctness rules (the point of the font)

| Pair | How they differ |
|---|---|
| `0` / `O` / `o` | zero is narrow with a centre dot; O is wide and empty; o is x-height |
| `1` / `l` / `I` / `\|` | 1 has flag + base bar; l has a top flag and bottom hook, no base; I has top+bottom bars; pipe is broken at mid-height |
| `rn` / `m` | r's shoulder is open and never reaches the baseline; m has three stems |
| `S` / `5`, `Z` / `2` | letters curve/angular at cap height; digits sit on the baseline with flat tops (5) or a curved shoulder (2); 7 carries a crossbar |
| `B` / `8`, `g` / `q` / `9` | B has a straight stem; g descends with a hook, q descends straight with a right tick, 9 stays on the baseline |
| `{}[]()<>` | curly has a middle point, square has corners, round is a smooth arc, angle is a sharp chevron |
| `= + - * / % ! & \| ? : ; . ,` | each operator has its own silhouette and height: `-` mid, `_` below baseline, `=` double, `.` dot, `,` tailed dot, `:`/`;` stacked |
| `'` / `` ` `` | mirrored ticks |
| `a` / `o` / `d` | a is single-storey with a right stem and tail; d's stem rises to ascender height |
| `u` / `v`, `c` / `o`, `e` / `a` | u has a right tail stem, v is a point; c is open; e has a crossbar |

These are not aspirations: `tok_font.rs` tests assert
every one of the 95 glyphs rasterizes to a **distinct**
10×20 bitmap, the zero's dot, the pipe's break, and
m's extra stem. A redesign that merges a pair fails
the gate.

## Design rules

- Readable first, character second: if a flourish makes
  a pair closer, the flourish goes.
- Generous x-height and open apertures (`c`, `e`, `s`)
  so counters survive photo blur and downscaling.
- Ink stays inside the cell; nothing touches the
  advance edge, so columns never visually merge.
- Purple is tok-ui, blue is chrome (identity doc):
  specimen text is neutral, accents softer purple,
  hover vibrant. The font itself is colourless.
- Name: **Tok Mono** in prose; `tok-mono` for files.

## Limits, stated plainly

- **Not a TTF/OTF yet.** Today it is stroke data plus a
  tested bitmap rasterizer — enough for tok-ui's own
  rasterizer, the designer canvas, and specimens, not
  enough to install as a system/editor font.
- Path to TTF: expand strokes to outlines (fontTools /
  a small Rust outline builder over the same polylines),
  set advance 1000 upm from the 10-unit cell, add
  `cmap`/`hmtx`/`name`, then hint or rely on the
  rasterizer at small sizes. The stroke source stays
  the single source of truth either way.
- One weight, ASCII only. Bold/italic and Latin-1 are
  later stages, in that order.

## Regenerate

```sh
python3 scripts/gen-tok-font.py
```

Emits the Rust module, the SVG specimen, and the HTML
preview from the one stroke source. Edit glyphs only
in the generator.
