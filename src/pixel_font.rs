//! The 8-bit theme's letters: a small pixel alphabet, five rows high and capitals only, like the
//! ones in old games. It is drawn here as rows of # and . and made into a TrueType font in memory,
//! so no font file is needed. Letters it doesn't have come from the ordinary font.

/// Font units per pixel; seven pixels make the font's size.
const PX: i32 = 100;
pub const EM_PIXELS: f32 = 7.0;
const ASCENT: i32 = 6 * PX;
const DESCENT: i32 = -2 * PX;

/// Each character's rows from the top of the capitals down; rows after the fifth hang below the line.
const GLYPHS: &[(&str, &str)] = &[
    ("A", ".##./#..#/####/#..#/#..#"),
    ("B", "###./#..#/###./#..#/###."),
    ("C", ".###/#.../#.../#.../.###"),
    ("D", "###./#..#/#..#/#..#/###."),
    ("E", "###/#../##./#../###"),
    ("F", "###/#../##./#../#.."),
    ("G", ".###/#.../#.##/#..#/.###"),
    ("H", "#..#/#..#/####/#..#/#..#"),
    ("I", "#/#/#/#/#"),
    ("J", "..#/..#/..#/#.#/.#."),
    ("K", "#..#/#.#./##../#.#./#..#"),
    ("L", "#../#../#../#../###"),
    ("M", "#...#/##.##/#.#.#/#...#/#...#"),
    ("N", "#..#/##.#/#.##/#..#/#..#"),
    ("O", ".##./#..#/#..#/#..#/.##."),
    ("P", "###./#..#/###./#.../#..."),
    ("Q", ".##./#..#/#..#/#.#./.#.#"),
    ("R", "###./#..#/###./#.#./#..#"),
    ("S", ".###/#.../.##./...#/###."),
    ("T", "###/.#./.#./.#./.#."),
    ("U", "#..#/#..#/#..#/#..#/.##."),
    ("V", "#.#/#.#/#.#/#.#/.#."),
    ("W", "#...#/#...#/#.#.#/##.##/#...#"),
    ("X", "#.#/#.#/.#./#.#/#.#"),
    ("Y", "#.#/#.#/.#./.#./.#."),
    ("Z", "###/..#/.#./#../###"),
    ("0", "###/#.#/#.#/#.#/###"),
    ("1", ".#./##./.#./.#./###"),
    ("2", "###/..#/###/#../###"),
    ("3", "###/..#/.##/..#/###"),
    ("4", "#.#/#.#/###/..#/..#"),
    ("5", "###/#../###/..#/###"),
    ("6", "###/#../###/#.#/###"),
    ("7", "###/..#/..#/.#./.#."),
    ("8", "###/#.#/###/#.#/###"),
    ("9", "###/#.#/###/..#/###"),
    (" ", "../../../../.."),
    ("\u{a0}", "../../../../.."),
    ("!", "#/#/#/./#"),
    ("\"", "#.#/#.#/.../.../..."),
    ("#", ".#.#./#####/.#.#./#####/.#.#."),
    ("$", ".##/##./.#./.##/##."),
    ("%", "#.#/..#/.#./#../#.#"),
    ("&", ".#../#.#./.#../#.#./.#.#"),
    ("'\u{2019}\u{2018}`\u{b4}", "#/#/././."),
    ("(", ".#/#./#./#./.#"),
    (")", "#./.#/.#/.#/#."),
    ("*", "#.#/.#./#.#/.../..."),
    ("+", ".../.#./###/.#./..."),
    (",", "../../../.#/.#/#."),
    ("-\u{2010}\u{2011}", ".../.../###/.../..."),
    ("\u{2013}\u{2014}", "..../..../####/..../...."),
    (".", "././././#"),
    ("/", "..#/..#/.#./#../#.."),
    (":", "./#/./#/."),
    (";", "../.#/../.#/#."),
    ("<\u{2039}", "..#/.#./#../.#./..#"),
    (">\u{203a}", "#../.#./..#/.#./#.."),
    ("=", ".../###/.../###/..."),
    ("?", "###/..#/.##/.../.#."),
    ("@", ".###./#.#.#/#.###/#..../.###."),
    ("[", "##/#./#./#./##"),
    ("]", "##/.#/.#/.#/##"),
    ("\\", "#../#../.#./..#/..#"),
    ("^", ".#./#.#/.../.../..."),
    ("_", ".../.../.../.../###"),
    ("{", ".##/.#./#../.#./.##"),
    ("}", "##./.#./..#/.#./##."),
    ("|", "#/#/#/#/#"),
    ("~", "..../.#.#/#.#./..../...."),
    ("\u{b7}\u{2022}", "././#/./."),
    ("\u{2026}", "...../...../...../...../#.#.#"),
    ("\u{b0}", "###/#.#/###/.../..."),
    ("\u{d7}", ".../#.#/.#./#.#/..."),
    ("\u{201c}\u{201d}", "#.#/#.#/.../.../..."),
    ("\u{ab}", "...../.#.#./#.#../.#.#./....."),
    ("\u{bb}", "...../.#.#./..#.#/.#.#./....."),
    ("\u{bf}", ".#./.../##./#../###"),
    ("\u{a1}", "#/./#/#/#"),
    ("\u{a3}", ".##/#../##./#../###"),
    ("\u{20ac}", ".###/##../#.../##../.###"),
    ("\u{c6}\u{e6}", ".####/#.#../####./#.#../#.###"),
    ("\u{152}\u{153}", ".####/#.#../#.##./#.#../.####"),
    ("\u{d8}\u{f8}", ".####/#..##/#.#.#/##..#/####."),
    ("\u{df}", ".##./#..#/#.#./#..#/#.#."),
    ("\u{d0}\u{f0}\u{110}\u{111}", ".###./.#..#/##..#/.#..#/.###."),
    ("\u{141}\u{142}", ".#../.#../##../.#../.###"),
    ("\u{2190}", ".#.../#####/.#.../...../....."),
    ("\u{2192}", "...#./#####/...#./...../....."),
    ("\u{2605}", "..#../#####/.###./.#.#./#...#"),
    ("\u{266a}", ".##/.#./.#./##./##."),
];

/// Accented letters: the letters, the plain letter each stands on, and the mark. A mark's rows sit
/// right above the letter, or below it when it starts with "_".
const MARKED: &[(&str, &str, &str)] = &[
    // macron
    ("\u{100}\u{112}\u{12a}\u{14c}\u{16a}", "AEIOU", "###/..."),
    // caron
    ("\u{10c}\u{10e}\u{11a}\u{147}\u{158}\u{160}\u{164}\u{17d}", "CDENRSTZ", "#.#/.#."),
    // cedilla, comma and ogonek below
    ("\u{c7}\u{122}\u{136}\u{13b}\u{145}\u{156}\u{15e}\u{162}\u{218}\u{21a}\u{104}\u{118}\u{12e}\u{172}", "CGKLNRSTSTAEIU", "_.#"),
    // acute
    ("\u{c1}\u{c9}\u{cd}\u{d3}\u{da}\u{dd}\u{106}\u{143}\u{15a}\u{179}", "AEIOUYCNSZ", ".#/#."),
    // grave
    ("\u{c0}\u{c8}\u{cc}\u{d2}\u{d9}", "AEIOU", "#./.#"),
    // circumflex
    ("\u{c2}\u{ca}\u{ce}\u{d4}\u{db}", "AEIOU", ".#./#.#"),
    // diaeresis and double acute
    ("\u{c4}\u{cb}\u{cf}\u{d6}\u{dc}\u{178}\u{150}\u{170}", "AEIOUYOU", "#.#/..."),
    // tilde and breve
    ("\u{c3}\u{d1}\u{d5}\u{102}\u{11e}", "ANOAG", ".##/##."),
    // ring and dot
    ("\u{c5}\u{16e}\u{116}\u{17b}\u{130}", "AUEZI", ".#./..."),
];

struct Glyph {
    advance: i32,
    /// filled stretches: x0, y0, x1, y1 in font units
    rects: Vec<[i32; 4]>,
}

/// Rows of # and . as filled stretches; `top` is the height of the first row's upper edge.
fn stretches(rows: &str, top: i32, dx: i32) -> (Vec<[i32; 4]>, i32) {
    let (mut out, mut wide) = (vec![], 0);
    for (r, row) in rows.split('/').enumerate() {
        let b = row.as_bytes();
        wide = wide.max(b.len() as i32);
        let y = (top - r as i32) * PX;
        let mut x = 0;
        while x < b.len() {
            if b[x] == b'#' {
                let start = x;
                while x < b.len() && b[x] == b'#' {
                    x += 1;
                }
                out.push([(start as i32 + dx) * PX, y - PX, (x as i32 + dx) * PX, y]);
            } else {
                x += 1;
            }
        }
    }
    (out, wide)
}

fn build() -> (Vec<Glyph>, Vec<(u32, u16)>) {
    // glyph 0 stands for a character the font doesn't have
    let mut glyphs = vec![Glyph { advance: 4 * PX, rects: vec![[0, 0, 3 * PX, 5 * PX]] }];
    let mut map: Vec<(u32, u16)> = vec![];
    let small = |c: char| c.to_lowercase().next().filter(|l| *l != c && c.to_lowercase().count() == 1);
    for (chars, rows) in GLYPHS {
        let (rects, wide) = stretches(rows, 5, 0);
        let id = glyphs.len() as u16;
        glyphs.push(Glyph { advance: (wide + 1) * PX, rects });
        for c in chars.chars() {
            map.push((c as u32, id));
            if let Some(l) = small(c).filter(|_| c.is_alphabetic()) {
                map.push((l as u32, id));
            }
        }
    }
    for (chars, bases, mark) in MARKED {
        for (c, base) in chars.chars().zip(bases.chars()) {
            let Some((_, rows)) = GLYPHS.iter().find(|(cs, _)| cs.contains(base)) else { continue };
            let (mut rects, wide) = stretches(rows, 5, 0);
            let (below, rows) = match mark.strip_prefix('_') {
                Some(m) => (true, m),
                None => (false, *mark),
            };
            let mw = rows.split('/').map(str::len).max().unwrap_or(0) as i32;
            let (mut m, _) = stretches(rows, if below { -1 } else { 7 }, (wide - mw).div_euclid(2).max(0));
            rects.append(&mut m);
            let id = glyphs.len() as u16;
            glyphs.push(Glyph { advance: (wide.max(mw) + 1) * PX, rects });
            map.push((c as u32, id));
            if let Some(l) = small(c) {
                map.push((l as u32, id));
            }
        }
    }
    map.sort_unstable();
    map.dedup_by_key(|m| m.0);
    (glyphs, map)
}

/// The font as a TrueType file.
pub fn ttf() -> Vec<u8> {
    let (glyphs, map) = build();
    let i16s = |out: &mut Vec<u8>, v: &[i32]| v.iter().for_each(|x| out.extend_from_slice(&(*x as i16).to_be_bytes()));
    let u16s = |out: &mut Vec<u8>, v: &[usize]| v.iter().for_each(|x| out.extend_from_slice(&(*x as u16).to_be_bytes()));

    // the outlines: one four-cornered shape per stretch
    let (mut glyf, mut loca, mut hmtx) = (vec![], vec![], vec![]);
    let (mut max_contours, mut max_advance) = (0, 0);
    let mut bounds = [0i32; 4];
    for g in &glyphs {
        loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        let x0 = g.rects.iter().map(|r| r[0]).min().unwrap_or(0);
        i16s(&mut hmtx, &[g.advance, x0]);
        max_advance = max_advance.max(g.advance);
        if g.rects.is_empty() {
            continue;
        }
        let b = g.rects.iter().fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |b, r| [b[0].min(r[0]), b[1].min(r[1]), b[2].max(r[2]), b[3].max(r[3])]);
        bounds = [bounds[0].min(b[0]), bounds[1].min(b[1]), bounds[2].max(b[2]), bounds[3].max(b[3])];
        max_contours = max_contours.max(g.rects.len());
        i16s(&mut glyf, &[g.rects.len() as i32, b[0], b[1], b[2], b[3]]);
        u16s(&mut glyf, &(1..=g.rects.len()).map(|n| n * 4 - 1).collect::<Vec<_>>());
        u16s(&mut glyf, &[0]); // no instructions
        glyf.extend(std::iter::repeat_n(1u8, g.rects.len() * 4)); // every point is a corner
        let pts: Vec<(i32, i32)> = g.rects.iter().flat_map(|r| [(r[0], r[1]), (r[0], r[3]), (r[2], r[3]), (r[2], r[1])]).collect();
        let mut last = 0;
        i16s(&mut glyf, &pts.iter().map(|p| p.0 - std::mem::replace(&mut last, p.0)).collect::<Vec<_>>());
        last = 0;
        i16s(&mut glyf, &pts.iter().map(|p| p.1 - std::mem::replace(&mut last, p.1)).collect::<Vec<_>>());
        while glyf.len() % 4 != 0 {
            glyf.push(0);
        }
    }
    loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());

    let mut head = vec![];
    head.extend_from_slice(&[0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0x5F, 0x0F, 0x3C, 0xF5]);
    u16s(&mut head, &[0, (EM_PIXELS as usize) * PX as usize]);
    head.extend_from_slice(&[0; 16]); // made and changed: not said
    i16s(&mut head, &bounds);
    i16s(&mut head, &[0, 7, 2, 1, 0]); // long offsets in loca

    let mut hhea = vec![0, 1, 0, 0];
    i16s(&mut hhea, &[ASCENT, DESCENT, 0, max_advance, 0, 0, bounds[2], 1, 0, 0, 0, 0, 0, 0, 0]);
    u16s(&mut hhea, &[glyphs.len()]);

    let mut maxp = vec![0, 1, 0, 0];
    u16s(&mut maxp, &[glyphs.len(), max_contours * 4, max_contours, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]);

    // which character is which glyph (format 12: one group each)
    let mut cmap = vec![];
    u16s(&mut cmap, &[0, 1, 3, 10]);
    cmap.extend_from_slice(&12u32.to_be_bytes());
    u16s(&mut cmap, &[12, 0]);
    for v in [16 + 12 * map.len() as u32, 0, map.len() as u32] {
        cmap.extend_from_slice(&v.to_be_bytes());
    }
    for (c, g) in &map {
        for v in [*c, *c, *g as u32] {
            cmap.extend_from_slice(&v.to_be_bytes());
        }
    }

    let tables: [(&[u8; 4], Vec<u8>); 7] = [(b"cmap", cmap), (b"glyf", glyf), (b"head", head), (b"hhea", hhea), (b"hmtx", hmtx), (b"loca", loca), (b"maxp", maxp)];
    let sum = |d: &[u8]| {
        d.chunks(4).fold(0u32, |a, c| {
            let mut w = [0u8; 4];
            w[..c.len()].copy_from_slice(c);
            a.wrapping_add(u32::from_be_bytes(w))
        })
    };
    let mut out = vec![0, 1, 0, 0];
    u16s(&mut out, &[tables.len(), 64, 2, tables.len() * 16 - 64]);
    let mut at = 12 + 16 * tables.len();
    for (tag, d) in &tables {
        out.extend_from_slice(*tag);
        for v in [sum(d), at as u32, d.len() as u32] {
            out.extend_from_slice(&v.to_be_bytes());
        }
        at += d.len().div_ceil(4) * 4;
    }
    for (_, d) in &tables {
        out.extend_from_slice(d);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_is_whole() {
        for (c, rows) in GLYPHS {
            let w: Vec<usize> = rows.split('/').map(str::len).collect();
            assert!((5..=6).contains(&w.len()), "{c}: {} rows", w.len());
            assert!(w.iter().all(|x| *x == w[0]), "{c}: rows of different width");
        }
        let (glyphs, map) = build();
        assert!(map.iter().all(|(_, g)| (*g as usize) < glyphs.len()));
        for c in "AZaz09 .,-āčēģīķļņšūžÄöüéñ".chars() {
            assert!(map.iter().any(|m| m.0 == c as u32), "no {c}");
        }
    }

    #[test]
    fn egui_takes_the_font() {
        use eframe::egui;
        let ctx = egui::Context::default();
        let mut f = egui::FontDefinitions::default();
        f.font_data.insert("pixel".into(), egui::FontData::from_owned(ttf()).into());
        f.families.insert(egui::FontFamily::Proportional, vec!["pixel".into()]);
        ctx.set_fonts(f);
        let mut wide = 0.0;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            wide = ui.painter().layout_no_wrap("AAAA".into(), egui::FontId::proportional(14.0), egui::Color32::WHITE).size().x;
        });
        // nothing draws here, so the font's texture is never uploaded
        out.textures_delta.clear();
        // four letters, each four pixels and a gap, two points a pixel
        assert!((38.0..=41.0).contains(&wide), "{wide}");
    }
}
