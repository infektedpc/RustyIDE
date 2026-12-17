//! Tok Mono as an installable TrueType font,
//! generated from the stroke source in
//! [`crate::tok_font`] — no binary asset in the
//! repo (snapshot pushes don't carry binaries
//! well), the TTF is built from data at runtime /
//! export time. Erin, 2026-12-16: "We should use
//! our font everywhere."
//!
//! Outline construction: every stroke segment
//! becomes a quad strip of stroke width, every
//! stroke point an octagon disc (round caps and
//! joins). All contours share one orientation, so
//! TrueType's non-zero winding fills the union.
//! Units: 1000 upm, advance 500 (the 10-unit cell
//! at 50 units per cell unit), baseline y=0,
//! cap height 550, ascender 750, descender -250.
//! Coverage: printable ASCII 32-126 plus the
//! identity glyphs `●` (U+25CF) and `✓`
//! (U+2713) the UI itself uses.

use crate::tok_font::TOK_FONT_GLYPHS;

/// Extra identity glyphs beyond ASCII, in glyph
/// order after the 95 ASCII glyphs.
pub const TOK_TTF_EXTRA: [char; 2] = ['\u{25CF}', '\u{2713}'];

const UPM: i16 = 1000;
const ADVANCE: u16 = 500;
const HALF_STROKE: f32 = 40.0; // 1.6 cell units / 2 * 50

type Pt = (i16, i16);

fn cell_to_font(x_half: u8, y_half: u8) -> (f32, f32) {
    // Half-units: x 0..20 across the cell, y 0..40
    // down, baseline at y_half=30.
    (x_half as f32 * 25.0, (30.0 - y_half as f32) * 25.0)
}

fn orient(mut contour: Vec<Pt>) -> Vec<Pt> {
    let area: i32 = contour
        .windows(2)
        .map(|w| w[0].0 as i32 * w[1].1 as i32 - w[1].0 as i32 * w[0].1 as i32)
        .sum::<i32>()
        + (contour[contour.len() - 1].0 as i32 * contour[0].1 as i32
            - contour[0].0 as i32 * contour[contour.len() - 1].1 as i32);
    if area < 0 {
        contour.reverse();
    }
    contour
}

fn disc(cx: f32, cy: f32, r: f32) -> Vec<Pt> {
    (0..8)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 8.0;
            (
                (cx + r * a.cos()).round() as i16,
                (cy + r * a.sin()).round() as i16,
            )
        })
        .collect()
}

fn stroke_contours(strokes: &[&[(u8, u8)]]) -> Vec<Vec<Pt>> {
    let mut contours = Vec::new();
    for poly in strokes {
        for &(x, y) in *poly {
            let (cx, cy) = cell_to_font(x, y);
            contours.push(orient(disc(cx, cy, HALF_STROKE)));
        }
        for w in poly.windows(2) {
            let a = cell_to_font(w[0].0, w[0].1);
            let b = cell_to_font(w[1].0, w[1].1);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = (dx * dx + dy * dy).sqrt();
            if len == 0.0 {
                continue;
            }
            let (nx, ny) = (-dy / len * HALF_STROKE, dx / len * HALF_STROKE);
            contours.push(orient(vec![
                ((a.0 + nx).round() as i16, (a.1 + ny).round() as i16),
                ((b.0 + nx).round() as i16, (b.1 + ny).round() as i16),
                ((b.0 - nx).round() as i16, (b.1 - ny).round() as i16),
                ((a.0 - nx).round() as i16, (a.1 - ny).round() as i16),
            ]));
        }
    }
    contours
}

fn glyph_contours(index: usize) -> Vec<Vec<Pt>> {
    if index == 0 {
        // .notdef: hollow box (inner contour wound
        // opposite so it cuts a hole).
        let outer = orient(vec![(60, -60), (440, -60), (440, 620), (60, 620)]);
        let mut inner = orient(vec![(140, 20), (360, 20), (360, 540), (140, 540)]);
        inner.reverse();
        return vec![outer, inner];
    }
    if index <= TOK_FONT_GLYPHS.len() {
        return stroke_contours(TOK_FONT_GLYPHS[index - 1].strokes);
    }
    match TOK_TTF_EXTRA[index - 1 - TOK_FONT_GLYPHS.len()] {
        '\u{25CF}' => vec![orient(disc(250.0, 250.0, 190.0))],
        // check mark as a stroke in cell coords
        _ => stroke_contours(&[&[(3, 21), (8, 27), (17, 12)]]),
    }
}

fn num_glyphs() -> usize {
    1 + TOK_FONT_GLYPHS.len() + TOK_TTF_EXTRA.len()
}

fn be16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_be_bytes());
}
fn bei16(v: &mut Vec<u8>, x: i16) {
    v.extend_from_slice(&x.to_be_bytes());
}
fn be32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_be_bytes());
}

fn checksum(data: &[u8]) -> u32 {
    let mut sum: u32 = 0;
    let (chunks, rem) = data.as_chunks::<4>();
    for c in chunks {
        sum = sum.wrapping_add(u32::from_be_bytes(*c));
    }
    if !rem.is_empty() {
        let mut last = [0u8; 4];
        last[..rem.len()].copy_from_slice(rem);
        sum = sum.wrapping_add(u32::from_be_bytes(last));
    }
    sum
}

type GlyfLoca = (Vec<u8>, Vec<u8>, (i16, i16, i16, i16), u16, u16);

fn glyf_and_loca() -> GlyfLoca {
    let mut glyf = Vec::new();
    let mut loca = Vec::new();
    let (mut gx_min, mut gy_min, mut gx_max, mut gy_max) = (i16::MAX, i16::MAX, i16::MIN, i16::MIN);
    let mut max_points = 0u16;
    let mut max_contours = 0u16;
    for index in 0..num_glyphs() {
        loca.extend_from_slice(&((glyf.len() / 2) as u16).to_be_bytes());
        let contours = glyph_contours(index);
        if contours.is_empty() {
            continue; // space: zero-length glyph
        }
        max_contours = max_contours.max(contours.len() as u16);
        let points: usize = contours.iter().map(|c| c.len()).sum();
        max_points = max_points.max(points as u16);
        let (mut x_min, mut y_min, mut x_max, mut y_max) = (i16::MAX, i16::MAX, i16::MIN, i16::MIN);
        for c in &contours {
            for &(x, y) in c {
                x_min = x_min.min(x);
                y_min = y_min.min(y);
                x_max = x_max.max(x);
                y_max = y_max.max(y);
            }
        }
        gx_min = gx_min.min(x_min);
        gy_min = gy_min.min(y_min);
        gx_max = gx_max.max(x_max);
        gy_max = gy_max.max(y_max);
        bei16(&mut glyf, contours.len() as i16);
        bei16(&mut glyf, x_min);
        bei16(&mut glyf, y_min);
        bei16(&mut glyf, x_max);
        bei16(&mut glyf, y_max);
        let mut end = 0usize;
        for c in &contours {
            end += c.len();
            be16(&mut glyf, (end - 1) as u16);
        }
        be16(&mut glyf, 0); // instruction length
                            // on-curve flags, i16 deltas follow
        glyf.extend(std::iter::repeat_n(0x01, points));
        let (mut px, mut py) = (0i16, 0i16);
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for c in &contours {
            for &(x, y) in c {
                bei16(&mut xs, x - px);
                bei16(&mut ys, y - py);
                px = x;
                py = y;
            }
        }
        glyf.extend_from_slice(&xs);
        glyf.extend_from_slice(&ys);
        if glyf.len() % 2 == 1 {
            glyf.push(0);
        }
    }
    loca.extend_from_slice(&((glyf.len() / 2) as u16).to_be_bytes());
    (
        glyf,
        loca,
        (gx_min, gy_min, gx_max, gy_max),
        max_points,
        max_contours,
    )
}

fn cmap() -> Vec<u8> {
    // Format 4: ASCII run + two singletons + sentinel.
    let segments: [(u16, u16, i16); 4] = [
        (0x20, 0x7E, 1 - 0x20),
        (0x25CF, 0x25CF, (1 + 95) as i16 - 0x25CFu16 as i16),
        (0x2713, 0x2713, (2 + 95) as i16 - 0x2713u16 as i16),
        (0xFFFF, 0xFFFF, 1),
    ];
    let seg = segments.len() as u16;
    let mut sub = Vec::new();
    be16(&mut sub, 4);
    be16(&mut sub, 16 + 8 * seg);
    be16(&mut sub, 0);
    be16(&mut sub, seg * 2);
    be16(&mut sub, 8); // searchRange (2*2^2)
    be16(&mut sub, 2); // entrySelector
    be16(&mut sub, seg * 2 - 8); // rangeShift
    for &(_, end, _) in &segments {
        be16(&mut sub, end);
    }
    be16(&mut sub, 0); // reservedPad
    for &(start, _, _) in &segments {
        be16(&mut sub, start);
    }
    for &(_, _, delta) in &segments {
        bei16(&mut sub, delta);
    }
    for _ in &segments {
        be16(&mut sub, 0); // idRangeOffsets
    }
    let mut table = Vec::new();
    be16(&mut table, 0);
    be16(&mut table, 1);
    be16(&mut table, 3);
    be16(&mut table, 1);
    be32(&mut table, 12);
    table.extend_from_slice(&sub);
    table
}

fn name_table() -> Vec<u8> {
    let records: [(u16, &str); 7] = [
        (1, "Tok Mono"),
        (2, "Regular"),
        (3, "Tok Mono Regular 1.000"),
        (4, "Tok Mono Regular"),
        (6, "TokMono-Regular"),
        (16, "Tok Mono"),
        (17, "Regular"),
    ];
    let mut storage = Vec::new();
    let mut entries = Vec::new();
    for (id, text) in records {
        let offset = storage.len() as u16;
        for unit in text.encode_utf16() {
            storage.extend_from_slice(&unit.to_be_bytes());
        }
        entries.push((3u16, 1u16, 0x0409u16, id, (text.len() * 2) as u16, offset));
        let offset = storage.len() as u16;
        storage.extend_from_slice(text.as_bytes());
        entries.push((1u16, 0u16, 0u16, id, text.len() as u16, offset));
    }
    let mut table = Vec::new();
    be16(&mut table, 0);
    be16(&mut table, entries.len() as u16);
    be16(&mut table, 6 + 12 * entries.len() as u16);
    for (platform, encoding, language, id, len, offset) in entries {
        be16(&mut table, platform);
        be16(&mut table, encoding);
        be16(&mut table, language);
        be16(&mut table, id);
        be16(&mut table, len);
        be16(&mut table, offset);
    }
    table.extend_from_slice(&storage);
    table
}

fn os2() -> Vec<u8> {
    let mut t = vec![0u8; 96];
    let mut put16 = |at: usize, v: u16| t[at..at + 2].copy_from_slice(&v.to_be_bytes());
    macro_rules! puti16 {
        ($at:expr, $v:expr) => {
            put16($at, ($v as i16) as u16)
        };
    }
    put16(0, 4); // version
    puti16!(2, ADVANCE as i16); // xAvgCharWidth
    put16(4, 400); // usWeightClass
    put16(6, 5); // usWidthClass
    put16(62, 0x0040); // fsSelection: REGULAR
    put16(64, 0x20); // usFirstCharIndex
    put16(66, 0x2713); // usLastCharIndex
    puti16!(68, 750); // sTypoAscender
    puti16!(70, -250); // sTypoDescender
    puti16!(72, 0); // sTypoLineGap
    put16(74, 750); // usWinAscent
    put16(76, 250); // usWinDescent
    put16(80, 0x0001); // ulCodePageRange1 low: Latin 1
    puti16!(86, 375); // sxHeight
    puti16!(88, 550); // sCapHeight
    put16(90, 0x20); // usDefaultChar
    put16(92, 0x20); // usBreakChar
    t[58..62].copy_from_slice(b"TOK "); // achVendID
    t[32] = 2; // panose bFamilyType: Latin Text
    t[35] = 9; // panose bProportion: Monospaced
    t
}

/// Build the complete Tok Mono TTF from the stroke
/// source. Deterministic; safe to call at startup.
pub fn tok_mono_ttf() -> Vec<u8> {
    let glyphs = num_glyphs() as u16;
    let (glyf, loca, bbox, max_points, max_contours) = glyf_and_loca();

    let mut head = vec![0u8; 54];
    head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[4..8].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
    // created/modified: seconds since 1904-01-01 for
    // 2026-12-16, fixed so generation is deterministic.
    head[20..28].copy_from_slice(&3_880_000_000u64.to_be_bytes());
    head[28..36].copy_from_slice(&3_880_000_000u64.to_be_bytes());
    head[18..20].copy_from_slice(&UPM.to_be_bytes());
    head[36..38].copy_from_slice(&bbox.0.to_be_bytes());
    head[38..40].copy_from_slice(&bbox.1.to_be_bytes());
    head[40..42].copy_from_slice(&bbox.2.to_be_bytes());
    head[42..44].copy_from_slice(&bbox.3.to_be_bytes());
    head[44..46].copy_from_slice(&0u16.to_be_bytes()); // macStyle
    head[46..48].copy_from_slice(&8u16.to_be_bytes()); // lowestRecPPEM
    head[48..50].copy_from_slice(&2i16.to_be_bytes()); // fontDirectionHint
                                                       // indexToLocFormat 0 (short), glyphDataFormat 0: already zero.

    let mut hhea = vec![0u8; 36];
    hhea[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&750i16.to_be_bytes());
    hhea[6..8].copy_from_slice(&(-250i16).to_be_bytes());
    hhea[10..12].copy_from_slice(&ADVANCE.to_be_bytes());
    hhea[34..36].copy_from_slice(&glyphs.to_be_bytes());

    let mut hmtx = Vec::new();
    for _ in 0..glyphs {
        be16(&mut hmtx, ADVANCE);
        bei16(&mut hmtx, 0);
    }

    let mut maxp = vec![0u8; 32];
    maxp[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    maxp[4..6].copy_from_slice(&glyphs.to_be_bytes());
    maxp[6..8].copy_from_slice(&max_points.to_be_bytes());
    maxp[8..10].copy_from_slice(&max_contours.to_be_bytes());
    maxp[14..16].copy_from_slice(&2u16.to_be_bytes()); // maxZones

    let mut post = vec![0u8; 32];
    post[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
    post[12..16].copy_from_slice(&1u32.to_be_bytes()); // isFixedPitch

    let tables: [(&[u8; 4], Vec<u8>); 9] = [
        (b"OS/2", os2()),
        (b"cmap", cmap()),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
        (b"name", name_table()),
    ];
    // post appended separately to keep the array tidy above.
    let mut tables: Vec<(&[u8; 4], Vec<u8>)> = tables.into_iter().collect();
    tables.push((b"post", post));
    tables.sort_by(|a, b| a.0.cmp(b.0));

    let n = tables.len() as u16;
    let pow2 = 15 - n.leading_zeros() as u16;
    let mut font = Vec::new();
    be32(&mut font, 0x0001_0000);
    be16(&mut font, n);
    be16(&mut font, 16 << pow2);
    be16(&mut font, pow2);
    be16(&mut font, n * 16 - (16 << pow2));
    let directory_at = font.len();
    font.resize(font.len() + 16 * tables.len(), 0);
    let mut head_offset = 0usize;
    for (i, (tag, data)) in tables.iter().enumerate() {
        while font.len() % 4 != 0 {
            font.push(0);
        }
        let offset = font.len();
        if *tag == b"head" {
            head_offset = offset;
        }
        let at = directory_at + 16 * i;
        font[at..at + 4].copy_from_slice(*tag);
        font[at + 4..at + 8].copy_from_slice(&checksum(data).to_be_bytes());
        font[at + 8..at + 12].copy_from_slice(&(offset as u32).to_be_bytes());
        font[at + 12..at + 16].copy_from_slice(&(data.len() as u32).to_be_bytes());
        font.extend_from_slice(data);
    }
    let adjustment = 0xB1B0_AFBAu32.wrapping_sub(checksum(&font));
    font[head_offset + 8..head_offset + 12].copy_from_slice(&adjustment.to_be_bytes());
    font
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> &'a [u8] {
        let n = u16::from_be_bytes([font[4], font[5]]) as usize;
        for i in 0..n {
            let at = 12 + 16 * i;
            if &font[at..at + 4] == tag {
                let offset = u32::from_be_bytes(font[at + 8..at + 12].try_into().unwrap()) as usize;
                let len = u32::from_be_bytes(font[at + 12..at + 16].try_into().unwrap()) as usize;
                return &font[offset..offset + len];
            }
        }
        panic!("missing table {:?}", std::str::from_utf8(tag));
    }

    #[test]
    fn ttf_structure_and_coverage() {
        let font = tok_mono_ttf();
        assert_eq!(&font[0..4], &0x0001_0000u32.to_be_bytes());
        // Whole-font checksum magic.
        assert_eq!(checksum(&font), 0xB1B0_AFBA);
        let maxp = table(&font, b"maxp");
        assert_eq!(u16::from_be_bytes([maxp[4], maxp[5]]) as usize, 1 + 95 + 2);
        let head = table(&font, b"head");
        assert_eq!(i16::from_be_bytes([head[18], head[19]]), 1000);
        // cmap format 4 maps ASCII + identity glyphs.
        let cmap = table(&font, b"cmap");
        assert_eq!(u16::from_be_bytes([cmap[12], cmap[13]]), 4);
        // name table carries the family name.
        let name = table(&font, b"name");
        let utf16: Vec<u8> = "Tok Mono"
            .encode_utf16()
            .flat_map(|u| u.to_be_bytes())
            .collect();
        assert!(name.windows(utf16.len()).any(|w| w == utf16));
        // Deterministic.
        assert_eq!(font, tok_mono_ttf());
        // Every non-space glyph has outline bytes.
        let loca = table(&font, b"loca");
        let offset = |i: usize| u16::from_be_bytes([loca[2 * i], loca[2 * i + 1]]) as usize * 2;
        for code in 32u8..=126 {
            let glyph = 1 + (code - 32) as usize;
            if code == b' ' {
                assert_eq!(offset(glyph), offset(glyph + 1));
            } else {
                assert!(offset(glyph + 1) > offset(glyph), "{code} empty");
            }
        }
    }
}
