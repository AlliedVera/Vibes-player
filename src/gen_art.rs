//! Case art made up on the spot from an album's details, for albums with no scanned back or
//! spine: a few plain print styles to pick from. Because Vibes lays out the song list itself,
//! it knows where every title is, so the songs can be clicked without reading the picture.

use super::*;

/// Back styles; 0 is the plain song list.
pub const BACKS: [&str; 4] = ["None", "Dark", "Paper", "Cover"];
/// Spine styles; 0 is the plain coloured spine.
pub const SPINES: [&str; 4] = ["None", "Black", "Paper", "Bands"];

const PAPER: Color32 = Color32::from_rgb(236, 232, 222);
const INK: Color32 = Color32::from_rgb(34, 32, 30);

/// What a generated back prints.
pub struct BackInfo {
    pub name: String,
    pub artist: String,
    pub year: u32,
    /// number, title, seconds, and the tempo and key once they are known
    pub songs: Vec<(u32, String, f32, Option<(String, String)>)>,
    pub tint: Color32,
    pub cover: TextureId,
    /// for the made-up barcode
    pub seed: u64,
}

fn shade(c: Color32, k: f32) -> Color32 {
    let f = |v: u8| (v as f32 * k).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// A brighter, readable version of the album colour for lines and numbers on dark print.
fn bright(tint: Color32) -> Color32 {
    let h = egui::ecolor::HsvaGamma::from(tint);
    egui::ecolor::HsvaGamma { h: h.h, s: h.s.min(0.6), v: 0.85, a: 1.0 }.into()
}

pub fn dark_paper(tint: Color32) -> Color32 {
    let h = egui::ecolor::HsvaGamma::from(tint);
    egui::ecolor::HsvaGamma { h: h.h, s: (h.s * 0.7).min(0.55), v: 0.2, a: 1.0 }.into()
}

/// How the back's paper is filled, before anything is printed on it: a colour, or the cover
/// picture under a dark wash.
pub enum BackGround {
    Fill(Color32),
    Cover(TextureId, Color32),
}

pub fn back_ground(style: u8, info_tint: Color32, cover: TextureId) -> BackGround {
    match style {
        2 => BackGround::Fill(PAPER),
        3 => BackGround::Cover(cover, Color32::from_gray(62)),
        _ => BackGround::Fill(dark_paper(info_tint)),
    }
}

/// Paints the paper of a back flat into `r` (for previews; the open case paints its own face).
pub fn paint_back_ground(p: &egui::Painter, r: Rect, style: u8, tint: Color32, cover: TextureId) {
    match back_ground(style, tint, cover) {
        BackGround::Fill(c) => {
            p.rect_filled(r, 2.0, c);
        }
        BackGround::Cover(t, c) => {
            p.image(t, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), c);
        }
    }
}

/// Prints a back in `r`: the title, the songs and the small print. Returns where each song is,
/// by its place in the album, so the caller can make them clickable. `room` is kept free at the
/// bottom for the buttons of the open case.
pub fn paint_back(p: &egui::Painter, r: Rect, style: u8, info: &BackInfo, fade: f32, room: f32) -> Vec<Rect> {
    let s = r.height() / 500.0; // sizes below are for a back 500 px tall
    let a = |c: Color32| c.gamma_multiply(fade);
    let light = style == 2;
    let (fg, dim, accent) = if light { (INK, Color32::from_gray(95), shade(info.tint, 0.75)) } else { (Color32::from_gray(238), Color32::from_gray(175), bright(info.tint)) };
    let m = 34.0 * s;
    let mut y = r.top() + 30.0 * s;

    // the heading
    if light {
        // a band of the album's colour across the top, the title printed on it
        let band = Rect::from_min_size(r.min, vec2(r.width(), 96.0 * s));
        p.rect_filled(band, 0.0, a(info.tint));
        let on = shelf::text_on(info.tint);
        elided(p, pos2(r.left() + m, band.top() + 40.0 * s), &info.name, 27.0 * s, a(on), r.width() - 2.0 * m - 90.0 * s);
        elided(p, pos2(r.left() + m, band.top() + 72.0 * s), &info.artist, 16.0 * s, a(on.gamma_multiply(0.8)), r.width() - 2.0 * m - 90.0 * s);
        y = band.bottom() + 22.0 * s;
    } else {
        let centred = style == 3;
        let w = r.width() - 2.0 * m - if centred { 0.0 } else { 90.0 * s };
        if centred {
            for (t, size, c, dy) in [(&info.name, 28.0, fg, 0.0), (&info.artist, 16.0, accent, 34.0 * s)] {
                let mut job = egui::text::LayoutJob::simple_singleline(t.clone(), FontId::proportional(size * s), a(c));
                job.wrap = egui::text::TextWrapping::truncate_at_width(w.max(10.0));
                let g = p.layout_job(job);
                p.galley(pos2(r.center().x - g.size().x / 2.0, y + dy), g, a(c));
            }
            y += 66.0 * s;
        } else {
            elided(p, pos2(r.left() + m, y + 14.0 * s), &info.name, 27.0 * s, a(fg), w);
            elided(p, pos2(r.left() + m, y + 46.0 * s), &info.artist, 16.0 * s, a(accent), w);
            y += 64.0 * s;
            p.line_segment([pos2(r.left() + m, y), pos2(r.right() - m, y)], Stroke::new(1.5 * s, a(accent)));
            y += 16.0 * s;
        }
    }
    if style != 3 {
        barcode(p, Rect::from_min_size(pos2(r.right() - m - 72.0 * s, r.top() + 22.0 * s), vec2(72.0 * s, 40.0 * s)), info.seed, fade);
    }

    debug_assert!((y - (r.top() + list_top(style) * s)).abs() < 0.5);

    // the songs
    let cells = song_cells(r, style, info.songs.len(), room);
    let rows = info.songs.len().div_ceil(if info.songs.len() > 14 { 2 } else { 1 }).max(1);
    let mut size = cells.first().map_or(12.0, |c| (c.height() * 0.6).min(16.0 * s).max(3.0));
    // narrow columns are printed a little smaller when tempo and key have to fit in too
    let col_w = cells.first().map_or(0.0, |c| c.width());
    let wide = col_w > size * 22.0;
    if !wide && info.songs.iter().any(|s| s.3.is_some()) {
        size = size.min((col_w / 20.0).max(size * 0.75));
    }
    let key_w = widest(p, FontId::proportional(size * 0.85), info.songs.iter().filter_map(|s| Some(s.3.as_ref()?.1.clone())));
    for (i, ((num, title, secs, found), cell)) in info.songs.iter().zip(cells.iter().copied()).enumerate() {
        let row = i % rows;
        let x = cell.left();
        let cy = cell.center().y;
        let nw = size * 1.6;
        p.text(pos2(x + nw, cy), Align2::RIGHT_CENTER, num.to_string(), FontId::proportional(size * 0.9), a(accent));
        let tr = p.text(pos2(cell.right(), cy), Align2::RIGHT_CENTER, fmt_time(*secs), FontId::proportional(size * 0.9), a(dim));
        let tx = x + nw + size * 0.7;
        let mut end = tr.left();
        // tempo and key in columns of their own, unless that leaves the title no room
        if let Some((bpm, key)) = found.as_ref().filter(|_| col_w > size * 16.0) {
            let key_x = cell.right() - size * 3.4;
            let bpm_x = key_x - size * 2.3;
            let left = bpm_x - size * if wide { 3.6 } else { 1.7 };
            let bpm = if wide { format!("{bpm} BPM") } else { bpm.clone() };
            p.text(pos2(key_x - key_w, cy), Align2::LEFT_CENTER, key, FontId::proportional(size * 0.85), a(accent));
            p.text(pos2(bpm_x, cy), Align2::RIGHT_CENTER, bpm, FontId::proportional(size * 0.85), a(dim));
            end = left;
        }
        elided(p, pos2(tx, cy), title, size, a(fg), end - size - tx);
        if light && row + 1 < rows {
            p.line_segment([pos2(tx, cell.bottom()), pos2(cell.right(), cell.bottom())], Stroke::new(0.6, a(Color32::from_black_alpha(28))));
        }
    }

    // the small print, under the songs and clear of the buttons
    let mut fine = info.artist.clone();
    if info.year > 0 {
        fine = format!("© {}  {}", info.year, fine);
    }
    let size = (9.5 * s).max(5.0);
    let mut job = egui::text::LayoutJob::simple_singleline(fine, FontId::proportional(size), a(dim.gamma_multiply(0.85)));
    job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() * 0.5).max(10.0));
    let g = p.layout_job(job);
    let right = list_sides(r, style).1;
    p.galley(pos2(right - g.size().x, r.bottom() - room.max(14.0 * s) - FINE * s + (FINE * s - g.size().y) / 2.0), g, Color32::WHITE);
    cells
}

/// Height of the small print line on a back 500 px tall.
const FINE: f32 = 20.0;

fn list_sides(r: Rect, style: u8) -> (f32, f32) {
    let m = 34.0 * r.height() / 500.0;
    if style == 3 { (r.left() + r.width() * 0.16, r.right() - r.width() * 0.16) } else { (r.left() + m, r.right() - m) }
}

/// Where the song list starts on a back 500 px tall, below the heading.
fn list_top(style: u8) -> f32 {
    match style {
        2 => 118.0,
        3 => 96.0,
        _ => 110.0,
    }
}

/// Where each of `n` songs is printed on a back at `r`: in two columns when there are many,
/// above `room` kept free at the bottom.
pub fn song_cells(r: Rect, style: u8, n: usize, room: f32) -> Vec<Rect> {
    let s = r.height() / 500.0;
    let y = r.top() + list_top(style) * s;
    let bottom = r.bottom() - room.max(14.0 * s) - FINE * s;
    let cols = if n > 14 { 2 } else { 1 };
    let rows = n.div_ceil(cols).max(1);
    let row_h = ((bottom - y) / rows as f32).min(30.0 * s).max(1.0);
    let gap = 24.0 * s;
    let (left, right) = list_sides(r, style);
    let col_w = (right - left - gap * (cols - 1) as f32) / cols as f32;
    (0..n).map(|i| Rect::from_min_size(pos2(left + (i / rows) as f32 * (col_w + gap), y + (i % rows) as f32 * row_h), vec2(col_w, row_h))).collect()
}

/// The same number for an album every time, for its barcode.
pub fn seed(key: &str) -> u64 {
    key.bytes().fold(1469598103934665603u64, |h, b| (h ^ b as u64).wrapping_mul(1099511628211))
}

/// A made-up barcode on a white label, the same for an album every time.
fn barcode(p: &egui::Painter, r: Rect, seed: u64, fade: f32) {
    p.rect_filled(r, 2.0, Color32::from_gray(245).gamma_multiply(fade));
    let bars = r.shrink2(vec2(r.width() * 0.08, r.height() * 0.14));
    let bars = Rect::from_min_max(bars.min, pos2(bars.right(), bars.bottom() - r.height() * 0.18));
    let mut h = seed | 1;
    let mut x = bars.left();
    let unit = bars.width() / 95.0;
    while x < bars.right() - unit {
        h ^= h << 13;
        h ^= h >> 7;
        h ^= h << 17;
        let w = unit * (1 + (h & 3)) as f32;
        if h & 4 != 0 {
            p.rect_filled(Rect::from_min_max(pos2(x, bars.top()), pos2((x + w).min(bars.right()), bars.bottom())), 0.0, Color32::from_gray(20).gamma_multiply(fade));
        }
        x += w;
    }
    let digits: String = (0..12).map(|i| char::from(b'0' + ((seed >> (i * 5)) % 10) as u8)).collect();
    p.text(pos2(r.center().x, r.bottom() - r.height() * 0.13), Align2::CENTER_CENTER, digits, FontId::monospace(r.height() * 0.15), Color32::from_gray(30).gamma_multiply(fade));
}

/// A generated spine: its paper, bands of colour across it (from its top, 0, to its bottom,
/// 1), its ink, and the stretch the text is printed in.
pub struct SpineLook {
    pub paper: Color32,
    pub bands: Vec<(f32, f32, Color32)>,
    pub ink: Color32,
    pub text: (f32, f32),
}

pub fn spine_look(style: u8, tint: Color32) -> Option<SpineLook> {
    Some(match style {
        1 => SpineLook { paper: Color32::from_rgb(16, 16, 18), bands: vec![(0.0, 0.13, tint)], ink: Color32::from_gray(232), text: (0.16, 0.97) },
        2 => SpineLook { paper: PAPER, bands: vec![(0.0, 0.035, tint), (0.965, 1.0, tint)], ink: INK, text: (0.06, 0.94) },
        3 => SpineLook { paper: shade(tint, 0.5), bands: vec![(0.0, 0.07, tint), (0.84, 0.88, tint), (0.9, 1.0, tint)], ink: Color32::from_gray(240), text: (0.09, 0.82) },
        _ => return None,
    })
}

/// Paints a generated spine into a flat band: standing (its top at the top), or lying on its
/// side (its top to the left).
pub fn paint_spine(p: &egui::Painter, band: Rect, flat: bool, look: &SpineLook, label: &str, light: f32) {
    p.rect_filled(band, 1.5, shade(look.paper, light));
    let span = |v0: f32, v1: f32| {
        if flat {
            Rect::from_x_y_ranges(band.left() + v0 * band.width()..=band.left() + v1 * band.width(), band.y_range())
        } else {
            Rect::from_x_y_ranges(band.x_range(), band.top() + v0 * band.height()..=band.top() + v1 * band.height())
        }
    };
    for &(v0, v1, c) in &look.bands {
        p.rect_filled(span(v0, v1), 0.0, shade(c, light));
    }
    let t = span(look.text.0, look.text.1);
    let ink = shade(look.ink, light.max(0.9));
    if flat {
        let size = (band.height() * 0.66).clamp(6.0, (band.height() * 0.4).max(12.0));
        elided(p, pos2(t.left() + 3.0, t.center().y), label, size, ink, t.width() - 6.0);
    } else {
        let size = (band.width() * 0.5).clamp(6.0, (band.width() * 0.38).max(11.5));
        shelf::spine_text(p, t.center(), label, size, ink, t.height() - 6.0);
    }
}
