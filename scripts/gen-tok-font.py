#!/usr/bin/env python3
"""Tok Mono font source + generator (Erin, 2026-12-16).

Tok Mono is the identity monospace for Tok / tok-ui /
RustyIDE: designed to stay readable in photos of a screen
(the way Erin actually shares Joel's box) and at small
sizes. Every glyph is stroke data on a 10x20 cell
(advance 10, baseline y=15, cap top y=4, x-height top
y=7.5, descender y=19; y grows downward). This script is
the single source: it emits the Rust bitmap module, the
SVG specimen, and the HTML specimen preview.

Regenerate:  python3 scripts/gen-tok-font.py
Design rules: docs/TOK-FONT.md
"""
import json
import math
import os

ROOT = os.path.join(os.path.dirname(__file__), "..")


def arc(cx, cy, rx, ry, a0, a1, n=14):
    """Ellipse arc points; angles in degrees, 0 = right,
    growing clockwise (y down)."""
    return [
        (cx + rx * math.cos(math.radians(a0 + (a1 - a0) * i / n)),
         cy + ry * math.sin(math.radians(a0 + (a1 - a0) * i / n)))
        for i in range(n + 1)
    ]


def ell(cx, cy, rx, ry):
    return arc(cx, cy, rx, ry, 0, 360, 20)


# Glyph strokes: char -> list of polylines [(x, y), ...].
# Confusables are deliberately unlike each other:
# 0 dotted+narrow vs O wide; 1 flag+base vs l hook vs
# I bars vs | broken pipe; r open shoulder (rn != m).
G = {}
G[' '] = []
G['!'] = [[(5, 4), (5, 11.5)], [(5, 14.0), (5, 15.6)]]
G['"'] = [[(3.6, 4), (3, 7)], [(6.8, 4), (6.2, 7)]]
G['#'] = [[(4, 4), (3.4, 15)], [(6.8, 4), (6.2, 15)],
          [(1.8, 8.2), (8.6, 7.4)], [(1.8, 11.8), (8.6, 11)]]
G['$'] = [[(8, 6), (6.5, 4), (3.5, 4), (2, 6), (2.5, 8.5), (5, 9.5),
           (7.5, 10.5), (8, 13), (6.5, 15), (3, 15), (1.8, 13)],
          [(5, 2.8), (5, 16.2)]]
G['%'] = [ell(3.4, 6.4, 1.7, 2.2), [(8.6, 4), (1.6, 15)],
          ell(6.6, 12.8, 1.7, 2.2)]
G['&'] = [[(8.4, 14.6), (4.2, 8.6), (3, 6), (4.6, 4), (6.8, 5.4),
           (6.4, 8), (3, 11.4), (2.8, 14), (5, 15), (7, 13.4),
           (8.6, 15)]]
G["'"] = [[(5.6, 4), (4.6, 7)]]
G['('] = [[(7, 3.5), (4.6, 5.6), (3.4, 9.5), (4.6, 13.4), (7, 16)]]
G[')'] = [[(3, 3.5), (5.4, 5.6), (6.6, 9.5), (5.4, 13.4), (3, 16)]]
G['*'] = [[(5, 5.4), (5, 13.6)], [(2.2, 7.2), (7.8, 11.8)],
          [(7.8, 7.2), (2.2, 11.8)]]
G['+'] = [[(5, 6), (5, 13)], [(2, 9.5), (8, 9.5)]]
G[','] = [[(5.6, 13.4), (4.4, 16.6)]]
G['-'] = [[(2.4, 9.5), (7.6, 9.5)]]
G['.'] = [[(5, 14.0), (5, 15.6)]]
G['/'] = [[(2, 16), (8, 3.5)]]
G['0'] = [ell(5, 9.5, 2.7, 5.5), [(5, 8.9), (5, 10.1)]]  # dotted zero
G['1'] = [[(2.8, 6.8), (5.4, 4), (5.4, 15)], [(2.4, 15), (8.2, 15)]]
G['2'] = [[(2.4, 6.6), (3.8, 4.2), (6.8, 4), (8.2, 6.4), (7.4, 9),
           (2.4, 15), (8.6, 15)]]
G['3'] = [[(2.4, 5.6), (4.8, 4), (7.4, 5.4), (6.2, 8.8), (3.8, 9.4)],
          [(6.2, 9.4), (8.2, 11.4), (7, 14.6), (4, 15), (2.2, 13.4)]]
G['4'] = [[(6.6, 15), (6.6, 4), (2, 11.4), (9, 11.4)]]
G['5'] = [[(8.2, 4), (3, 4), (3, 8.8), (6.4, 8.4), (8.2, 11),
           (7, 14.6), (4, 15), (2.2, 13.2)]]
G['6'] = [[(7.8, 5.6), (5, 4.2), (2.8, 7.4), (2.4, 11)],
          ell(5, 12, 2.7, 3.1)]
G['7'] = [[(2, 4), (8.6, 4), (4.2, 15)], [(3.4, 9.4), (6.6, 9.4)]]
G['8'] = [ell(5, 6.8, 2.4, 2.9), ell(5, 12.2, 2.8, 3)]
G['9'] = [ell(5, 7.4, 2.7, 3.2),
          [(7.6, 8), (7.4, 12), (5.4, 14.8), (2.6, 15.2)]]
G[':'] = [[(5, 6.6), (5, 8.0)], [(5, 13.4), (5, 14.8)]]
G[';'] = [[(5, 6.6), (5, 8.0)], [(5.6, 13.2), (4.4, 16.4)]]
G['<'] = [[(8, 5), (2.6, 9.5), (8, 14)]]
G['='] = [[(2, 7.8), (8, 7.8)], [(2, 11.2), (8, 11.2)]]
G['>'] = [[(2, 5), (7.4, 9.5), (2, 14)]]
G['?'] = [[(2.6, 6.6), (4, 4.2), (6.8, 4), (8.2, 6.4), (5, 9.6),
           (5, 11.4)], [(5, 14.0), (5, 15.6)]]
G['@'] = [arc(5, 9.5, 3.7, 5.6, -40, 320, 22),
          ell(4.8, 10, 1.9, 2.9), [(6.7, 7.2), (6.7, 13.4),
                                     (8, 14.4)]]
G['A'] = [[(1.6, 15), (5, 4), (8.4, 15)], [(3.1, 11), (6.9, 11)]]
G['B'] = [[(2.2, 4), (2.2, 15)],
          [(2.2, 4), (5.8, 4), (7.4, 5.6), (7.4, 8), (5.8, 9.4),
           (2.2, 9.4)],
          [(5.8, 9.4), (7.9, 11), (7.9, 13.4), (5.8, 15), (2.2, 15)]]
G['C'] = [arc(5.2, 9.5, 3.3, 5.5, -52, -308, 20)]
G['D'] = [[(2.2, 4), (2.2, 15)],
          [(2.2, 4), (5.4, 4), (8, 7), (8, 12), (5.4, 15), (2.2, 15)]]
G['E'] = [[(8, 4), (2.4, 4), (2.4, 15), (8.2, 15)],
          [(2.4, 9.5), (7, 9.5)]]
G['F'] = [[(8, 4), (2.4, 4), (2.4, 15)], [(2.4, 9.5), (6.8, 9.5)]]
G['G'] = [arc(5.2, 9.5, 3.3, 5.5, -52, -308, 20),
          [(5.2, 11), (8.4, 11), (8.4, 14)]]
G['H'] = [[(2.2, 4), (2.2, 15)], [(7.8, 4), (7.8, 15)],
          [(2.2, 9.5), (7.8, 9.5)]]
G['I'] = [[(2.6, 4), (7.4, 4)], [(5, 4), (5, 15)],
          [(2.6, 15), (7.4, 15)]]
G['J'] = [[(5.2, 4), (8.4, 4)], [(7.6, 4), (7.6, 12.6),
                                  (5.8, 15), (3.4, 15), (2, 13.2)]]
G['K'] = [[(2.4, 4), (2.4, 15)], [(8.2, 4), (2.8, 10)],
          [(4.4, 8.6), (8.4, 15)]]
G['L'] = [[(2.4, 4), (2.4, 15), (8.2, 15)]]
G['M'] = [[(1.6, 15), (1.6, 4), (5, 10.4), (8.4, 4), (8.4, 15)]]
G['N'] = [[(2, 15), (2, 4), (8, 15), (8, 4)]]
G['O'] = [ell(5, 9.5, 3.4, 5.5)]
G['P'] = [[(2.2, 15), (2.2, 4)],
          [(2.2, 4), (6, 4), (7.8, 6), (7.8, 8.4), (6, 10),
           (2.2, 10)]]
G['Q'] = [ell(5, 9.5, 3.4, 5.5), [(6.4, 12.8), (9, 16.6)]]
G['R'] = [[(2.2, 15), (2.2, 4)],
          [(2.2, 4), (6, 4), (7.8, 6), (7.8, 8.4), (6, 10),
           (2.2, 10)],
          [(5.4, 10), (8.4, 15)]]
G['S'] = [[(8, 6), (6.4, 4), (3.6, 4), (2.2, 6.2), (2.8, 8.6),
           (5.2, 9.6), (7.4, 10.6), (7.9, 13), (6.4, 15),
           (3.2, 15), (1.9, 13)]]
G['T'] = [[(1.8, 4), (8.2, 4)], [(5, 4), (5, 15)]]
G['U'] = [[(2.2, 4), (2.2, 12)] + arc(5, 12, 2.8, 3, 180, 0, 10)
          + [(7.8, 4)]]
G['V'] = [[(1.6, 4), (5, 15), (8.4, 4)]]
G['W'] = [[(1, 4), (2.9, 15), (5, 7.4), (7.1, 15), (9, 4)]]
G['X'] = [[(2, 4), (8, 15)], [(8, 4), (2, 15)]]
G['Y'] = [[(1.8, 4), (5, 9.4), (8.2, 4)], [(5, 9.4), (5, 15)]]
G['Z'] = [[(2, 4), (8.2, 4), (2, 15), (8.2, 15)]]
G['['] = [[(7, 3.5), (3.6, 3.5), (3.6, 16), (7, 16)]]
G['\\'] = [[(2, 3.5), (8, 16)]]
G[']'] = [[(3, 3.5), (6.4, 3.5), (6.4, 16), (3, 16)]]
G['^'] = [[(2, 8.4), (5, 4.6), (8, 8.4)]]
G['_'] = [[(1.8, 16.6), (8.2, 16.6)]]
G['`'] = [[(4.4, 4), (5.4, 7)]]
G['a'] = [ell(4.7, 11.2, 2.7, 3.8), [(7.4, 7.5), (7.4, 15)],
          [(7.4, 13.6), (8.6, 15)]]
G['b'] = [[(2.6, 4), (2.6, 15)], ell(5.3, 11.2, 2.7, 3.8)]
G['c'] = [arc(5.2, 11.2, 2.9, 3.8, -48, -312, 18)]
G['d'] = [ell(4.7, 11.2, 2.7, 3.8), [(7.4, 4), (7.4, 15)]]
G['e'] = [[(2.4, 11), (7.8, 11)],
          [(7.8, 11), (7.2, 8.6), (5, 7.5), (3, 8.6), (2.4, 11.4),
           (3.2, 13.8), (5.4, 15), (7.8, 14)]]
G['f'] = [[(7.2, 4.8), (5.2, 4), (3.9, 5.6), (3.9, 15)],
          [(2, 9), (6.2, 9)]]
G['g'] = [ell(4.7, 11, 2.7, 3.6),
          [(7.4, 7.5), (7.4, 16.6), (5.4, 18.8), (2.8, 18.2),
           (2.2, 16.6)]]
G['h'] = [[(2.6, 4), (2.6, 15)],
          [(2.6, 10.4), (4, 7.6), (6.4, 7.6), (7.6, 9.6),
           (7.6, 15)]]
G['i'] = [[(5, 4.4), (5, 5.8)], [(3.8, 8.8), (5, 7.5), (5, 15)],
          [(5, 15), (6.6, 15)]]
G['j'] = [[(6.2, 4.4), (6.2, 5.8)],
          [(6.2, 7.5), (6.2, 16.4), (4.4, 18.8), (2.2, 17.8)]]
G['k'] = [[(2.6, 4), (2.6, 15)], [(7.6, 7.5), (3, 12)],
          [(4.6, 10.4), (8, 15)]]
G['l'] = [[(3.2, 5.6), (4.6, 4), (4.6, 14.2), (5.6, 15),
           (7, 15)]]
G['m'] = [[(1.8, 7.5), (1.8, 15)],
          [(1.8, 10.2), (3.2, 7.6), (4.9, 8.4), (4.9, 15)],
          [(4.9, 10.2), (6.4, 7.6), (8.2, 8.4), (8.2, 15)]]
G['n'] = [[(2.4, 7.5), (2.4, 15)],
          [(2.4, 10.2), (4.2, 7.6), (6.6, 7.6), (7.8, 9.6),
           (7.8, 15)]]
G['o'] = [ell(5, 11.2, 2.9, 3.8)]
G['p'] = [[(2.6, 7.5), (2.6, 19)], ell(5.3, 11.2, 2.7, 3.8)]
G['q'] = [ell(4.7, 11.2, 2.7, 3.8),
          [(7.4, 7.5), (7.4, 18.6), (8.8, 17.6)]]
G['r'] = [[(2.6, 7.5), (2.6, 15)],
          [(2.6, 10.2), (4.2, 7.6), (6.8, 7.6), (7.8, 9.2)]]
G['s'] = [[(7.6, 9.2), (6, 7.6), (3.8, 7.6), (2.6, 9.4),
           (3.2, 11), (5.4, 11.8), (7.2, 12.6), (7.4, 14),
           (5.8, 15), (3.4, 15), (2.4, 13.8)]]
G['t'] = [[(5, 5), (5, 14), (6, 15), (7.4, 15)],
          [(2.6, 9), (7.6, 9)]]
G['u'] = [[(2.4, 7.5), (2.4, 12.8)] + arc(5, 12.8, 2.6, 2.2, 180, 0, 8)
          + [(7.6, 7.5)], [(7.6, 12.8), (7.6, 15)]]
G['v'] = [[(2, 7.5), (5, 15), (8, 7.5)]]
G['w'] = [[(1.4, 7.5), (3.1, 15), (5, 9.4), (6.9, 15), (8.6, 7.5)]]
G['x'] = [[(2.4, 7.5), (7.6, 15)], [(7.6, 7.5), (2.4, 15)]]
G['y'] = [[(2, 7.5), (5, 12.2), (8, 7.5)],
          [(5, 12.2), (4, 17), (2.4, 19)]]
G['z'] = [[(2.4, 7.5), (7.8, 7.5), (2.4, 15), (7.8, 15)]]
G['{'] = [[(7.2, 3.5), (4.8, 4.4), (4.8, 8), (2.8, 9.8),
           (4.8, 11.6), (4.8, 15.2), (7.2, 16)]]
G['|'] = [[(5, 3.5), (5, 8.4)], [(5, 11.2), (5, 16)]]  # broken pipe
G['}'] = [[(2.8, 3.5), (5.2, 4.4), (5.2, 8), (7.2, 9.8),
           (5.2, 11.6), (5.2, 15.2), (2.8, 16)]]
G['~'] = [[(1.6, 10.8), (3.6, 8.6), (6.2, 11.2), (8.4, 9)]]

CHARS = [chr(c) for c in range(32, 127)]
assert sorted(G) == CHARS, [c for c in CHARS if c not in G]


def rust_char(c):
    return {'\\': "'\\\\'", "'": "'\\''"}.get(c, f"'{c}'")


def emit_rust():
    lines = [
        "//! Tok Mono: the identity monospace for Tok /",
        "//! tok-ui / RustyIDE (Erin, 2026-12-16: a font",
        "//! easier to read, designed for photos of a",
        "//! screen and small sizes). Stroke data on a",
        "//! 10x20 cell; coordinates are half-units",
        "//! (divide by 2), y grows downward, baseline",
        "//! y=15, cap top y=4, x-height top y=7.5.",
        "//! Generated by scripts/gen-tok-font.py from",
        "//! the stroke source in that script; design",
        "//! rules in docs/TOK-FONT.md, specimen in",
        "//! docs/assets/tok-mono.svg. Not a TTF yet:",
        "//! rasterize() is the usable form today.",
        "",
        "/// Font family name (identity doc, badge sample).",
        'pub const TOK_FONT_NAME: &str = "Tok Mono";',
        "/// Advance width in cell units: every glyph,",
        "/// space included, advances exactly this.",
        "pub const TOK_FONT_ADVANCE: u8 = 10;",
        "/// Cell height in units (ascender to descender).",
        "pub const TOK_FONT_HEIGHT: u8 = 20;",
        "/// Baseline y in cell units.",
        "pub const TOK_FONT_BASELINE: u8 = 15;",
        "/// Stroke width in cell units.",
        "pub const TOK_FONT_STROKE: f32 = 1.6;",
        "",
        "/// One glyph: ASCII char + stroke polylines,",
        "/// points in half-units (x2 cell coordinates).",
        "#[derive(Debug, Clone, Copy)]",
        "pub struct TokGlyph {",
        "    pub ch: char,",
        "    pub strokes: &'static [&'static [(u8, u8)]],",
        "}",
        "",
        "/// All 95 printable ASCII glyphs, space to `~`.",
        "pub static TOK_FONT_GLYPHS: &[TokGlyph] = &[",
    ]
    for c in CHARS:
        strokes = []
        for poly in G[c]:
            pts = ", ".join(
                f"({round(x * 2)}, {round(y * 2)})" for x, y in poly)
            strokes.append(f"&[{pts}]")
        body = ", ".join(strokes)
        lines.append(
            f"    TokGlyph {{ ch: {rust_char(c)}, "
            f"strokes: &[{body}] }},")
    lines += [
        "];",
        "",
        "/// Look up a glyph; None outside printable ASCII.",
        "pub fn tok_glyph(ch: char) -> Option<&'static TokGlyph> {",
        "    TOK_FONT_GLYPHS.iter().find(|g| g.ch == ch)",
        "}",
        "",
        "fn seg_dist(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {",
        "    let (dx, dy) = (b.0 - a.0, b.1 - a.1);",
        "    let len2 = dx * dx + dy * dy;",
        "    let t = if len2 == 0.0 {",
        "        0.0",
        "    } else {",
        "        ((px - a.0) * dx + (py - a.1) * dy) / len2",
        "    }",
        "    .clamp(0.0, 1.0);",
        "    let (qx, qy) = (a.0 + t * dx, a.1 + t * dy);",
        "    ((px - qx) * (px - qx) + (py - qy) * (py - qy)).sqrt()",
        "}",
        "",
        "/// Rasterize one glyph to a 10x20 bitmap: 20 rows,",
        "/// bit 9 is the leftmost pixel. A pixel is ink when",
        "/// its centre is within half the stroke width of a",
        "/// stroke. Space rasterizes blank (but distinct:",
        "/// it is the only blank).",
        "pub fn tok_rasterize(ch: char) -> Option<[u16; 20]> {",
        "    let glyph = tok_glyph(ch)?;",
        "    let half = TOK_FONT_STROKE / 2.0;",
        "    let mut rows = [0u16; 20];",
        "    for (y, row) in rows.iter_mut().enumerate() {",
        "        for x in 0..10usize {",
        "            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);",
        "            let ink = glyph.strokes.iter().any(|poly| {",
        "                poly.windows(2).any(|w| {",
        "                    let a = (w[0].0 as f32 / 2.0, w[0].1 as f32 / 2.0);",
        "                    let b = (w[1].0 as f32 / 2.0, w[1].1 as f32 / 2.0);",
        "                    seg_dist(px, py, a, b) <= half",
        "                })",
        "            });",
        "            if ink {",
        "                *row |= 1 << (9 - x);",
        "            }",
        "        }",
        "    }",
        "    Some(rows)",
        "}",
        "",
        "#[cfg(test)]",
        "mod tests {",
        "    use super::*;",
        "",
        "    #[test]",
        "    fn coverage_is_printable_ascii() {",
        "        assert_eq!(TOK_FONT_GLYPHS.len(), 95);",
        "        for code in 32u8..=126 {",
        "            let ch = code as char;",
        "            assert!(tok_glyph(ch).is_some(), \"missing {ch:?}\");",
        "            let rows = tok_rasterize(ch).unwrap();",
        "            let ink: u32 = rows.iter().map(|r| r.count_ones()).sum();",
        "            if ch == ' ' {",
        "                assert_eq!(ink, 0, \"space must be blank\");",
        "            } else {",
        "                assert!(ink >= 6, \"{ch:?} too faint: {ink}px\");",
        "            }",
        "        }",
        "        assert!(tok_glyph('\\n').is_none());",
        "        assert!(tok_glyph('é').is_none());",
        "    }",
        "",
        "    #[test]",
        "    fn every_glyph_raster_is_distinct() {",
        "        // No two printable chars may look identical at",
        "        // 10x20: that is the whole point of the font.",
        "        let rasters: Vec<(char, [u16; 20])> = (32u8..=126)",
        "            .map(|c| (c as char, tok_rasterize(c as char).unwrap()))",
        "            .collect();",
        "        for (i, (a, ra)) in rasters.iter().enumerate() {",
        "            for (b, rb) in &rasters[i + 1..] {",
        "                assert_ne!(ra, rb, \"{a:?} and {b:?} rasterize alike\");",
        "            }",
        "        }",
        "    }",
        "",
        "    #[test]",
        "    fn confusables_are_unlike() {",
        "        let pairs = [",
        "            ('0', 'O'), ('0', 'o'), ('O', 'o'), ('1', 'l'),",
        "            ('1', 'I'), ('l', 'I'), ('1', '|'), ('l', '|'),",
        "            ('S', '5'), ('s', '5'), ('Z', '2'), ('z', '2'),",
        "            ('B', '8'), ('g', 'q'), ('g', '9'), ('q', '9'),",
        "            ('u', 'v'), ('c', 'o'), ('e', 'a'),",
        "            ('-', '_'), ('-', '='), ('.', ','), (':', ';'),",
        "            ('(', '['), ('[', '{'), ('<', '('), ('/', '\\\\'),",
        "            ('\\'', '`'), ('!', 'i'), ('t', 'f'), ('h', 'n'),",
        "        ];",
        "        for (a, b) in pairs {",
        "            assert_ne!(",
        "                tok_rasterize(a),",
        "                tok_rasterize(b),",
        "                \"{a} vs {b}\"",
        "            );",
        "        }",
        "        // Dotted zero: centre pixel inked; O centre empty.",
        "        let zero = tok_rasterize('0').unwrap();",
        "        let oh = tok_rasterize('O').unwrap();",
        "        assert_ne!(zero[9] & (1 << 5), 0, \"0 needs its dot\");",
        "        assert_eq!(oh[9] & (1 << 5), 0, \"O centre stays empty\");",
        "        // Broken pipe: gap at mid-height; l is continuous.",
        "        let pipe = tok_rasterize('|').unwrap();",
        "        assert_eq!(pipe[9], 0, \"pipe must break at the middle\");",
        "        assert_ne!(tok_rasterize('l').unwrap()[9], 0);",
        "        // rn (two advances) can never collapse into m:",
        "        // r's shoulder is open, m has three stems.",
        "        let r = tok_rasterize('r').unwrap();",
        "        let m = tok_rasterize('m').unwrap();",
        "        assert_ne!(r, m);",
        "        let stems = |rows: &[u16; 20]| {",
        "            (0..10).filter(|x| rows[13] & (1 << (9 - x)) != 0).count()",
        "        };",
        "        assert!(stems(&m) > stems(&r), \"m has more stems than r\");",
        "    }",
        "",
        "    #[test]",
        "    fn monospace_metrics() {",
        "        assert_eq!(TOK_FONT_ADVANCE, 10);",
        "        assert_eq!(TOK_FONT_HEIGHT, 20);",
        "        assert_eq!(TOK_FONT_NAME, \"Tok Mono\");",
        "        // Ink stays inside the cell for every glyph.",
        "        for g in TOK_FONT_GLYPHS {",
        "            for poly in g.strokes {",
        "                for (x, y) in *poly {",
        "                    assert!(*x <= 20 && *y <= 40, \"{} escapes cell\", g.ch);",
        "                }",
        "            }",
        "        }",
        "    }",
        "}",
        "",
    ]
    path = os.path.join(ROOT, "crates/rustide-core/src/tok_font.rs")
    with open(path, "w") as f:
        f.write("\n".join(lines))
    return path


def svg_path(poly, scale=1.0, ox=0.0, oy=0.0):
    pts = [f"{ox + x * scale:.1f},{oy + y * scale:.1f}" for x, y in poly]
    return "M" + " L".join(pts)


def emit_svg():
    cols, cell_w, cell_h, scale = 10, 64, 96, 3.6
    rows = math.ceil(len(CHARS) / cols)
    w, h = cols * cell_w + 32, rows * cell_h + 110
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" '
        f'height="{h}" viewBox="0 0 {w} {h}">',
        f'<rect width="{w}" height="{h}" fill="#161616"/>',
        '<text x="16" y="34" font-family="monospace" font-size="22" '
        'fill="#FFFFFF"><tspan fill="#B44DFF">●</tspan> Tok Mono'
        '</text>',
        '<text x="16" y="56" font-family="monospace" font-size="12" '
        'fill="#A1C0EB">identity monospace · 10x20 cell · dotted 0 · '
        '1/l/I/| unlike · rn != m · ASCII 32-126</text>',
    ]
    for i, c in enumerate(CHARS):
        cx = 16 + (i % cols) * cell_w
        cy = 74 + (i // cols) * cell_h
        out.append(
            f'<rect x="{cx}" y="{cy}" width="{cell_w - 6}" '
            f'height="{cell_h - 8}" rx="8" fill="#2E2E2E" '
            f'stroke="#5A5A5A"/>')
        for poly in G[c]:
            out.append(
                f'<path d="{svg_path(poly, scale, cx + 11, cy + 6)}" '
                f'fill="none" stroke="#FFFFFF" '
                f'stroke-width="{1.6 * scale:.1f}" '
                f'stroke-linecap="round" stroke-linejoin="round"/>')
        label = "space" if c == ' ' else c
        label = label.replace('&', '&amp;').replace('<', '&lt;')
        out.append(
            f'<text x="{cx + 8}" y="{cy + cell_h - 14}" '
            f'font-family="monospace" font-size="11" '
            f'fill="#CF7DFF">{label} {ord(c)}</text>')
    out.append('</svg>')
    path = os.path.join(ROOT, "docs/assets/tok-mono.svg")
    with open(path, "w") as f:
        f.write("\n".join(out) + "\n")
    return path


def emit_html():
    data = json.dumps({c: G[c] for c in CHARS})
    html = """<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Tok Mono — specimen</title>
<style>
:root{--deep:#161616;--surface:#2E2E2E;--raised:#434343;--text:#fff;
--muted:#BEBEBE;--outline:#5A5A5A;--purple:#CF7DFF;--blue:#A1C0EB;
--hover-p:#B44DFF;--hover-b:#3E88FF}
*{box-sizing:border-box}body{margin:0;background:var(--deep);
color:var(--text);font-family:ui-monospace,Menlo,monospace}
main{max-width:980px;margin:0 auto;padding:24px 16px 48px}
h1{font-size:34px;margin:8px 0 4px}.dot{color:var(--hover-p)}
.sub{color:var(--blue);margin:0 0 20px}
section{background:var(--surface);border:1px solid var(--outline);
border-radius:8px;padding:16px;margin:16px 0}
h2{color:var(--purple);font-size:16px;margin:0 0 12px}
.light{--deep:#fff;--surface:#F4F6F8;--raised:#E4E7EC;--text:#2B2B2B;
--muted:#5A5A5A;--outline:#B9C0CA;--purple:#9B4DCA;--blue:#2F6FD0;
background:var(--deep);color:var(--text);border-radius:8px;
padding:16px;margin:16px 0}
.light section{background:var(--surface)}
.row{display:flex;flex-wrap:wrap;gap:18px;align-items:flex-end}
.cap{color:var(--muted);font-size:12px;margin-top:4px}
input{width:100%;background:var(--deep);color:var(--text);
border:1px solid var(--outline);border-radius:8px;padding:10px;
font:inherit}
input:focus{outline:2px solid var(--hover-b)}
button{background:transparent;color:var(--text);
border:1px solid var(--outline);border-radius:8px;
padding:8px 14px;font:inherit;cursor:pointer}
button.active{border-color:var(--purple);color:var(--purple)}
button:hover{background:var(--hover-p);color:#161616;
border-color:var(--hover-p)}
.grid{display:grid;grid-template-columns:repeat(auto-fill,52px);gap:6px}
.cell{border:1px solid var(--outline);border-radius:8px;
padding:4px;text-align:center}
.cell .cap{font-size:10px}
svg{display:block}
</style></head><body><main>
<h1><span class="dot">●</span> Tok Mono</h1>
<p class="sub">identity monospace for Tok · tok-ui · RustyIDE —
readable in a photo of a screen, honest at small sizes.
10×20 cell, dotted 0, 1/l/I/| all unlike, rn ≠ m.</p>

<section><h2>Confusables</h2><div class="row" id="conf"></div>
<p class="cap">0/O/o · 1/l/I/| · rn/m · S/5 · Z/2 · B/8 · g/q/9 ·
{}[]()&lt;&gt; · =+-*/%!&amp;|?:;.,</p></section>

<section><h2>Code</h2><div id="code"></div></section>

<section><h2>Sizes</h2><div id="sizes"></div></section>

<section><h2>Try it</h2>
<input id="try" value="fn main() { print(0O1lI| rn m) }" aria-label="Preview text">
<div id="tryout" style="margin-top:14px"></div>
<p class="cap">State colours: <button>non-active</button>
<button class="active">active / selected</button>
<button>hover me</button></p></section>

<section><h2>Charset — ASCII 32–126</h2>
<div class="grid" id="grid"></div></section>

<div class="light"><h2 style="color:var(--purple)">Light mode</h2>
<section><h2>Confusables</h2><div class="row" id="confL"></div></section>
<section><h2>Code</h2><div id="codeL"></div></section></div>

<p class="cap">Stroke source: scripts/gen-tok-font.py ·
Rust bitmaps: crates/rustide-core/src/tok_font.rs ·
rules: docs/TOK-FONT.md · not a TTF yet.</p>
</main>
<script>
const G = __DATA__;
function textSVG(s, scale, color){
  const w = Math.max(1, s.length) * 10 * scale, h = 20 * scale;
  let paths = "";
  [...s].forEach((ch, i) => {
    (G[ch] || []).forEach(poly => {
      const pts = poly.map(p =>
        (i * 10 + p[0]) * scale + "," + p[1] * scale).join(" ");
      paths += '<polyline points="' + pts + '" fill="none" stroke="'
        + color + '" stroke-width="' + 1.6 * scale
        + '" stroke-linecap="round" stroke-linejoin="round"/>';
    });
  });
  return '<svg width="' + w + '" height="' + h + '" viewBox="0 0 '
    + w + ' ' + h + '" role="img" aria-label="' + s + '">'
    + paths + "</svg>";
}
function lines(el, arr, scale, color){
  el.innerHTML = arr.map(s => textSVG(s, scale, color)).join("");
}
const conf = ["0 O o", "1 l I |", "rn m", "S 5 s", "Z 2 z",
  "B 8 g q 9", "{}[]()<>", "=+-*/%", "!&|?:;.,"];
document.getElementById("conf").innerHTML = conf.map(s =>
  "<div>" + textSVG(s, 3.2, "#FFFFFF")
  + '<div class="cap">' + s + "</div></div>").join("");
document.getElementById("confL").innerHTML = conf.map(s =>
  "<div>" + textSVG(s, 3.2, "#2B2B2B")
  + '<div class="cap">' + s + "</div></div>").join("");
const code = ["fn hello(name: str) -> i64 {",
  "  if name == \\"0O1lI\\" { return 42; }",
  "  let rn = m + 1_000 % 7;  // rn != m",
  "  print(\\"● tok-ui\\", rn); }"];
lines(document.getElementById("code"), code, 1.7, "#FFFFFF");
lines(document.getElementById("codeL"), code, 1.7, "#2B2B2B");
document.getElementById("sizes").innerHTML =
  [0.6, 0.8, 1.2, 2, 3.4].map(sc =>
    "<div>" + textSVG("Tok Mono 0O1lI rn/m", sc, "#CF7DFF")
    + '<div class="cap">' + Math.round(20 * sc) + "px cell</div></div>"
  ).join("");
const grid = document.getElementById("grid");
grid.innerHTML = Object.keys(G).map(c =>
  '<div class="cell">' + textSVG(c, 2.2, "#FFFFFF")
  + '<div class="cap">' + (c === " " ? "space" : c) + " "
  + c.charCodeAt(0) + "</div></div>").join("");
const tryIn = document.getElementById("try");
const tryOut = document.getElementById("tryout");
function drawTry(){ tryOut.innerHTML =
  textSVG(tryIn.value || " ", 2.4, "#FFFFFF"); }
tryIn.addEventListener("input", drawTry); drawTry();
</script></body></html>
"""
    html = html.replace("__DATA__", data)
    out_dir = os.path.expanduser("~/workspace/your_files/tok-font")
    os.makedirs(out_dir, exist_ok=True)
    path = os.path.join(out_dir, "tok-font.html")
    with open(path, "w") as f:
        f.write(html)
    return path


if __name__ == "__main__":
    for emit in (emit_rust, emit_svg, emit_html):
        print("wrote", emit())
