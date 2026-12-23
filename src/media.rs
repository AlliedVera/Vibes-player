//! CDs, cassettes and records side by side. Each album has a format, with the real sizes of its
//! case or sleeve, and the disc, tape or record inside it: drawn from the album's details when
//! there is no picture of it.

use super::*;
use std::f32::consts::{PI, TAU};

pub const CD: u8 = 0;
pub const TAPE: u8 = 1;
pub const VINYL: u8 = 2;
pub const FORMATS: [&str; 3] = ["CD", "Cassette", "Vinyl"];

/// Outside of the case or sleeve in mm, standing and facing you: width, height, thickness.
/// A jewel case is 142 x 125 x 10.4, a cassette case 70 x 109 x 17 (its J-card is portrait),
/// a record sleeve 315 x 315 and a few mm thick, more when it folds open for two records.
pub fn dims(fmt: u8, records: usize) -> (f32, f32, f32) {
    match fmt {
        TAPE => (70.0, 109.0, 17.0),
        VINYL => (315.0, 315.0, if records > 1 { 7.0 } else { 4.0 }),
        _ => (142.0, 125.0, 10.4),
    }
}

/// Height in mm of the case, for sizing it next to a CD (125 mm).
pub fn height_mm(fmt: u8) -> f32 {
    dims(fmt, 1).1
}

/// What is printed on a disc, tape or record.
pub struct MediaInfo {
    pub name: String,
    pub artist: String,
    pub tint: Color32,
    /// "CD 2", "Side B" and so on; empty for a single CD
    pub tag: String,
    pub pic: Option<TextureId>,
    /// how played it is, 0 new to 1 worn out (stats::wear_of)
    pub wear: f32,
    /// where its scratches fall, the same every time for this side
    pub seed: u64,
}

/// Numbers from 0 to 1 that are the same for the same seed.
struct Dice(u64);

impl Dice {
    fn new(seed: u64) -> Self {
        Dice(seed | 1)
    }
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

/// A point `d` out from `c` at angle `a`, turned with the disc by `rot`.
fn polar(c: Pos2, d: f32, a: f32, rot: f32) -> Pos2 {
    c + vec2((a + rot).cos(), (a + rot).sin()) * d
}

/// Fine straight scratches between radii `r0` and `r1`, as from being handled: more and brighter
/// the more worn it is.
fn scratches(p: &egui::Painter, c: Pos2, r0: f32, r1: f32, wear: f32, seed: u64, rot: f32, col: (u8, u8, u8), most: f32) {
    let mut d = Dice::new(seed);
    let n = (wear * most) as usize;
    for _ in 0..n {
        let (a, dist) = (d.range(0.0, TAU), d.range(r0, r1));
        let len = r1 * d.range(0.03, 0.22) * (0.5 + wear);
        let dir = d.range(0.0, TAU);
        let mid = polar(c, dist, a, rot);
        let half = vec2((dir + rot).cos(), (dir + rot).sin()) * len * 0.5;
        let alpha = (d.range(25.0, 80.0) * (0.4 + wear)).min(140.0) as u8;
        p.line_segment([mid - half, mid + half], Stroke::new(d.range(0.5, 1.1), Color32::from_rgba_unmultiplied(col.0, col.1, col.2, alpha)));
    }
}

/// Scuffs that run round with the grooves or tracks, from being played and slid in and out.
fn round_scuffs(p: &egui::Painter, c: Pos2, r0: f32, r1: f32, wear: f32, seed: u64, rot: f32, alpha: f32, most: f32) {
    let mut d = Dice::new(seed ^ 0x9e37_79b9);
    let n = (wear * most) as usize;
    for _ in 0..n {
        let rr = d.range(r0, r1);
        let a0 = d.range(0.0, TAU) + rot;
        let span = d.range(0.2, 1.4);
        let steps = (span * 12.0) as usize + 2;
        let pts: Vec<Pos2> = (0..=steps).map(|i| c + vec2((a0 + span * i as f32 / steps as f32).cos(), (a0 + span * i as f32 / steps as f32).sin()) * rr).collect();
        let al = (d.range(0.4, 1.0) * alpha * (0.3 + wear)) as u8;
        p.add(Shape::line(pts, Stroke::new(d.range(0.5, 1.0), Color32::from_white_alpha(al))));
    }
}

fn shade(c: Color32, k: f32) -> Color32 {
    let f = |v: u8| (v as f32 * k).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

/// Text centred on `c + off`, all turned by `rot` about `c`, as print on a spinning disc.
fn turned_text(p: &egui::Painter, c: Pos2, off: Vec2, rot: f32, text: &str, size: f32, col: Color32, max_w: f32) {
    if size < 3.0 || text.is_empty() {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(8.0));
    let g = p.layout_job(job);
    let (s, co) = rot.sin_cos();
    let turn = |v: Vec2| vec2(v.x * co - v.y * s, v.x * s + v.y * co);
    let mid = c + turn(off);
    let pos = mid - turn(g.size() / 2.0);
    p.add(egui::epaint::TextShape::new(pos, g, col).with_angle(rot));
}

/// A round picture: `tex` mapped onto the circle at `c`, turned by `rot`.
fn round_picture(p: &egui::Painter, c: Pos2, r: f32, tex: TextureId, rot: f32, col: Color32) {
    const N: usize = 64;
    let mut mesh = egui::Mesh::with_texture(tex);
    mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: pos2(0.5, 0.5), color: col });
    for i in 0..=N {
        let a = i as f32 / N as f32 * TAU;
        let (s, co) = a.sin_cos();
        let (us, uc) = (a - rot).sin_cos();
        mesh.vertices.push(egui::epaint::Vertex { pos: c + vec2(co, s) * r, uv: pos2(0.5 + uc * 0.5, 0.5 + us * 0.5), color: col });
        if i > 0 {
            mesh.indices.extend_from_slice(&[0, i as u32, i as u32 + 1]);
        }
    }
    p.add(Shape::mesh(mesh));
}

/// A ring between two radii, from angle `a0` to `a1`.
fn ring(p: &egui::Painter, c: Pos2, r0: f32, r1: f32, a0: f32, a1: f32, col: Color32) {
    let n = (((a1 - a0).abs() / TAU) * 64.0).ceil().max(2.0) as usize;
    let mut mesh = egui::Mesh::default();
    for i in 0..=n {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        let d = vec2(a.cos(), a.sin());
        mesh.colored_vertex(c + d * r0, col);
        mesh.colored_vertex(c + d * r1, col);
        if i > 0 {
            let k = (i * 2) as u32;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    p.add(Shape::mesh(mesh));
}

/// A wedge of light round angle `a`, `w` either side of it, fading out to its edges.
fn soft_ring(p: &egui::Painter, c: Pos2, r0: f32, r1: f32, a: f32, w: f32, alpha: f32) {
    const STEPS: usize = 6;
    for i in 1..=STEPS {
        let k = i as f32 / STEPS as f32;
        ring(p, c, r0, r1, a - w * k, a + w * k, Color32::from_white_alpha((alpha / STEPS as f32).round().max(1.0) as u8));
    }
}

/// A compact disc seen from its printed side, turned by `rot`.
pub fn paint_disc(p: &egui::Painter, c: Pos2, r: f32, info: &MediaInfo, rot: f32, light: f32) {
    let l = |c: Color32| shade(c, light);
    p.circle_filled(c + vec2(0.0, r * 0.03), r * 1.01, Color32::from_black_alpha(90));
    // the silver showing round the edge and through the clear middle
    p.circle_filled(c, r, l(Color32::from_rgb(196, 199, 206)));
    for (a0, a1, col) in [(-0.9, -0.35, Color32::from_rgba_unmultiplied(150, 220, 255, 60)), (2.2, 2.8, Color32::from_rgba_unmultiplied(255, 170, 230, 55))] {
        ring(p, c, r * 0.37, r * 0.99, a0, a1, col);
    }
    // the print
    match info.pic {
        Some(t) => round_picture(p, c, r * 0.975, t, rot, l(Color32::WHITE)),
        None => {
            p.circle_filled(c, r * 0.965, l(info.tint));
            let on = shelf::text_on(info.tint);
            // a few thin rings, as printed discs often have
            p.circle_stroke(c, r * 0.9, Stroke::new((r * 0.012).max(0.6), l(on.gamma_multiply(0.25))));
            turned_text(p, c, vec2(0.0, -r * 0.62), rot, &info.name, (r * 0.13).min(28.0), l(on), r * 1.2);
            turned_text(p, c, vec2(0.0, r * 0.56), rot, &info.artist, (r * 0.085).min(18.0), l(on.gamma_multiply(0.8)), r * 1.1);
            if !info.tag.is_empty() {
                turned_text(p, c, vec2(r * 0.66, 0.0), rot, &info.tag, (r * 0.08).min(16.0), l(on), r * 0.3);
            }
        }
    }
    // the gloss on the print: light that stays put as the disc turns
    soft_ring(p, c, r * 0.38, r * 0.97, -2.2, 0.55, 18.0);
    soft_ring(p, c, r * 0.38, r * 0.97, 0.94, 0.4, 11.0);
    // the mirror band inside the print, then the clear hub with its stacking ring and the hole
    p.circle_filled(c, r * 0.36, l(Color32::from_rgb(178, 182, 190)));
    ring(p, c, r * 0.3, r * 0.36, -2.4, -0.9, Color32::from_rgba_unmultiplied(150, 220, 255, 50));
    ring(p, c, r * 0.3, r * 0.36, 0.7, 2.2, Color32::from_rgba_unmultiplied(255, 200, 150, 40));
    p.circle_filled(c, r * 0.3, l(Color32::from_rgb(214, 218, 224)));
    p.circle_stroke(c, r * 0.3, Stroke::new((r * 0.006).max(0.6), Color32::from_black_alpha(50)));
    p.circle_stroke(c, r * 0.23, Stroke::new((r * 0.018).max(1.0), Color32::from_white_alpha(90)));
    p.circle_stroke(c, r * 0.21, Stroke::new((r * 0.006).max(0.6), Color32::from_black_alpha(45)));
    p.circle_filled(c, r * 0.075, Color32::from_rgb(24, 24, 28));
    p.circle_stroke(c, r * 0.075, Stroke::new(1.0, Color32::from_white_alpha(60)));
    // the rim: a bright edge with a dark line just inside it
    p.circle_stroke(c, r * 0.985, Stroke::new((r * 0.01).max(0.7), Color32::from_black_alpha(40)));
    p.circle_stroke(c, r, Stroke::new(1.2, Color32::from_white_alpha(110)));
    // the print takes little wear; the scratches are on the other side
    if info.wear > 0.25 {
        scratches(p, c, r * 0.4, r * 0.95, info.wear - 0.25, info.seed ^ 77, rot, (255, 255, 255), 14.0);
    }
}

/// A compact disc's other side, the one that is read: silver with a rainbow sheen, and the
/// scratches and smudges of being played a lot.
pub fn paint_disc_under(p: &egui::Painter, c: Pos2, r: f32, info: &MediaInfo, rot: f32) {
    p.circle_filled(c + vec2(0.0, r * 0.03), r * 1.01, Color32::from_black_alpha(90));
    p.circle_filled(c, r, Color32::from_rgb(200, 203, 210));
    // where the music is: a slightly darker mirror, with colours in it as the light catches it
    p.circle_filled(c, r * 0.97, Color32::from_rgb(170, 174, 186));
    for (a, col) in [(-0.6, (120, 200, 255)), (0.3, (200, 140, 255)), (2.3, (255, 210, 120)), (3.1, (120, 255, 190)), (4.2, (255, 140, 190))] {
        for k in 1..=5 {
            let w = 0.12 * k as f32;
            ring(p, c, r * 0.36, r * 0.96, a - w, a + w, Color32::from_rgba_unmultiplied(col.0, col.1, col.2, 9));
        }
    }
    soft_ring(p, c, r * 0.36, r * 0.96, -2.2, 0.5, 40.0);
    soft_ring(p, c, r * 0.36, r * 0.96, 0.94, 0.35, 26.0);
    // the edge of the music, where the last song ends
    p.circle_stroke(c, r * 0.36 + (r * 0.6) * 0.92, Stroke::new(0.8, Color32::from_black_alpha(25)));
    // smudges, then scratches; the more it was played the more of them
    let mut d = Dice::new(info.seed ^ 0x51);
    for _ in 0..(info.wear * 9.0) as usize {
        let at = polar(c, d.range(r * 0.45, r * 0.9), d.range(0.0, TAU), rot);
        p.circle_filled(at, r * d.range(0.06, 0.14), Color32::from_white_alpha((6.0 + 10.0 * info.wear) as u8));
    }
    scratches(p, c, r * 0.38, r * 0.96, info.wear, info.seed, rot, (255, 255, 255), 90.0);
    scratches(p, c, r * 0.38, r * 0.96, info.wear, info.seed ^ 0xabc, rot, (40, 40, 50), 30.0);
    round_scuffs(p, c, r * 0.4, r * 0.95, (info.wear - 0.4).max(0.0), info.seed, rot, 70.0, 18.0);
    // the clear hub, as on the other side
    p.circle_filled(c, r * 0.36, Color32::from_rgb(186, 190, 198));
    p.circle_filled(c, r * 0.3, Color32::from_rgb(214, 218, 224));
    p.circle_stroke(c, r * 0.3, Stroke::new((r * 0.006).max(0.6), Color32::from_black_alpha(50)));
    p.circle_stroke(c, r * 0.23, Stroke::new((r * 0.018).max(1.0), Color32::from_white_alpha(90)));
    p.circle_filled(c, r * 0.075, Color32::from_rgb(24, 24, 28));
    p.circle_stroke(c, r * 0.075, Stroke::new(1.0, Color32::from_white_alpha(60)));
    p.circle_stroke(c, r, Stroke::new(1.2, Color32::from_white_alpha(110)));
}

/// A record: black grooves, gaps between the songs (`ends`, as shares of the side), and the
/// label in the middle.
pub fn paint_record(p: &egui::Painter, c: Pos2, r: f32, info: &MediaInfo, ends: &[f32], rot: f32, light: f32) {
    let l = |c: Color32| shade(c, light);
    p.circle_filled(c + vec2(0.0, r * 0.03), r * 1.01, Color32::from_black_alpha(110));
    p.circle_filled(c, r, l(Color32::from_rgb(17, 17, 19)));
    // grooves, with a smooth band between songs; the needle starts at the edge
    let (outer, inner) = (r * 0.97, r * 0.36);
    let mut g = inner;
    let mut k = 0;
    while g < outer {
        let a = if k % 3 == 0 { 16 } else { 9 };
        p.circle_stroke(c, g, Stroke::new(0.7, Color32::from_white_alpha(a)));
        g += (r * 0.012).max(1.6);
        k += 1;
    }
    for e in ends {
        let at = outer - (outer - inner) * e.clamp(0.0, 1.0);
        p.circle_stroke(c, at, Stroke::new((r * 0.008).max(1.0), Color32::from_white_alpha(34)));
    }
    // the light across it stays put as it turns: a soft wide glow with a sharper sheen in it
    for a in [-0.75f32, -0.75 + PI] {
        soft_ring(p, c, inner, outer, a, 0.45, 13.0);
    }
    // the smooth lip at the edge and the run-out round the label
    p.circle_stroke(c, r * 0.985, Stroke::new((r * 0.025).max(1.0), Color32::from_rgb(28, 28, 31)));
    p.circle_stroke(c, r, Stroke::new(1.0, Color32::from_white_alpha(40)));
    // played a lot: scuffs round the grooves, scratches across them and dust in them
    if info.wear > 0.0 {
        round_scuffs(p, c, inner, outer, info.wear, info.seed, rot, 60.0, 45.0);
        scratches(p, c, inner, outer, info.wear, info.seed, rot, (230, 230, 235), 16.0);
        let mut d = Dice::new(info.seed ^ 0xd057);
        for _ in 0..(info.wear * 70.0) as usize {
            let at = polar(c, d.range(inner, outer), d.range(0.0, TAU), rot);
            p.circle_filled(at, d.range(0.5, 1.2), Color32::from_white_alpha(d.range(30.0, 90.0) as u8));
        }
    }
    p.circle_filled(c, inner, l(Color32::from_rgb(22, 22, 25)));
    p.circle_stroke(c, inner * 0.97, Stroke::new(0.7, Color32::from_white_alpha(22)));
    let lr = r * 0.33;
    match info.pic {
        Some(t) => round_picture(p, c, lr, t, rot, l(Color32::WHITE)),
        None => {
            p.circle_filled(c, lr, l(info.tint));
            let on = shelf::text_on(info.tint);
            turned_text(p, c, vec2(0.0, -lr * 0.55), rot, &info.name, (lr * 0.17).min(22.0), l(on), lr * 1.5);
            turned_text(p, c, vec2(0.0, -lr * 0.3), rot, &info.artist, (lr * 0.12).min(16.0), l(on.gamma_multiply(0.85)), lr * 1.4);
            turned_text(p, c, vec2(0.0, lr * 0.5), rot, &info.tag, (lr * 0.15).min(20.0), l(on), lr * 1.2);
        }
    }
    // the label is paper: a faint shadow at its edge
    p.circle_stroke(c, lr, Stroke::new((r * 0.006).max(0.7), Color32::from_black_alpha(70)));
    // spindle marks: the label rubbed round the hole by a hand finding the spindle
    let mut d = Dice::new(info.seed ^ 0x5b1d);
    for _ in 0..(info.wear * 14.0) as usize {
        let a0 = d.range(0.0, TAU) + rot;
        let rr = (r * 0.022).max(2.0) + d.range(1.0, lr * 0.25);
        let span = d.range(0.3, 1.2);
        let pts: Vec<Pos2> = (0..=8).map(|i| c + vec2((a0 + span * i as f32 / 8.0).cos(), (a0 + span * i as f32 / 8.0).sin()) * rr).collect();
        p.add(Shape::line(pts, Stroke::new(d.range(0.6, 1.2), Color32::from_black_alpha(d.range(40.0, 110.0) as u8))));
    }
    p.circle_filled(c, (r * 0.022).max(2.0), Color32::from_rgb(210, 210, 214));
    p.circle_stroke(c, (r * 0.022).max(2.0), Stroke::new(0.7, Color32::from_black_alpha(90)));
}

/// Cassette proportions: 100 x 63 mm.
pub const TAPE_ASPECT: f32 = 100.0 / 63.0;

/// A cassette lying flat, side `tag` up. `wind` is how much tape is on the left reel (0..1)
/// and `rot` turns the hubs.
pub fn paint_tape(p: &egui::Painter, r: Rect, info: &MediaInfo, wind: f32, rot: f32, light: f32) {
    let l = |c: Color32| shade(c, light);
    let (w, h) = (r.width(), r.height());
    if w < 4.0 {
        return;
    }
    let at = |u: f32, v: f32| pos2(r.left() + u * w, r.top() + v * h);
    p.rect_filled(r.translate(vec2(0.0, h * 0.03)), h * 0.05, Color32::from_black_alpha(100));
    p.rect_filled(r, h * 0.05, l(Color32::from_rgb(38, 38, 43)));
    // moulded plastic: lighter where the light falls on the top, a raised rim round the edge
    vgrad(p, r.shrink(h * 0.02), Color32::from_white_alpha((16.0 * light) as u8), Color32::TRANSPARENT);
    p.rect_stroke(r.shrink(h * 0.025), h * 0.035, Stroke::new(1.0, Color32::from_black_alpha(70)), egui::StrokeKind::Inside);
    // the guide at the bottom where the heads go in, the tape running across behind its openings
    let bottom = vec![at(0.17, 0.79), at(0.83, 0.79), at(0.88, 1.0), at(0.12, 1.0)];
    p.add(Shape::convex_polygon(bottom, l(Color32::from_rgb(50, 50, 56)), Stroke::NONE));
    p.line_segment([at(0.2, 0.795), at(0.8, 0.795)], Stroke::new(1.0, Color32::from_white_alpha(30)));
    for u in [0.27, 0.4, 0.5, 0.6, 0.73] {
        let hole = Rect::from_center_size(at(u, 0.92), vec2(w * 0.035, h * 0.07));
        p.rect_filled(hole, 1.5, l(Color32::from_rgb(20, 20, 22)));
        // the tape itself, seen through the opening
        p.rect_filled(Rect::from_min_max(pos2(hole.left(), hole.top() + hole.height() * 0.15), pos2(hole.right(), hole.top() + hole.height() * 0.35)), 0.0, l(Color32::from_rgb(86, 58, 38)));
    }
    for (u, v) in [(0.035, 0.06), (0.965, 0.06), (0.035, 0.94), (0.965, 0.94), (0.5, 0.86)] {
        p.circle_filled(at(u, v), h * 0.022, l(Color32::from_rgb(70, 70, 76)));
        p.circle_filled(at(u, v), h * 0.009, l(Color32::from_rgb(24, 24, 26)));
    }
    // the label
    let label = Rect::from_min_max(at(0.065, 0.06), at(0.935, 0.74));
    match info.pic {
        Some(t) => {
            p.image(t, label, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), l(Color32::WHITE));
        }
        None => {
            p.rect_filled(label, h * 0.02, l(Color32::from_rgb(236, 232, 222)));
            let band = Rect::from_min_max(label.min, pos2(label.right(), label.top() + label.height() * 0.3));
            p.rect_filled(band, h * 0.02, l(info.tint));
            let on = shelf::text_on(info.tint);
            let side = info.tag.chars().last().map(String::from).unwrap_or_default();
            p.text(pos2(band.left() + h * 0.07, band.center().y), Align2::LEFT_CENTER, &side, FontId::proportional(band.height() * 0.8), l(on));
            elided(p, pos2(band.left() + h * 0.2, band.center().y), &info.name, (band.height() * 0.42).max(4.0), l(on), band.width() - h * 0.26);
            elided(p, pos2(label.left() + h * 0.07, label.bottom() - label.height() * 0.1), &info.artist, (label.height() * 0.11).max(4.0), l(Color32::from_rgb(40, 38, 36)), label.width() * 0.45);
            // ruled lines for writing on
            for v in [0.4, 0.47] {
                let y = label.top() + label.height() * v;
                p.line_segment([pos2(label.left() + h * 0.05, y), pos2(label.left() + label.width() * 0.22, y)], Stroke::new(0.6, l(Color32::from_gray(170))));
                p.line_segment([pos2(label.right() - label.width() * 0.22, y), pos2(label.right() - h * 0.05, y)], Stroke::new(0.6, l(Color32::from_gray(170))));
            }
        }
    }
    if info.wear > 0.0 {
        label_wear(p, label, info.wear, info.seed, h);
    }
    // the window, the tape wound on its two hubs
    let win = Rect::from_min_max(at(0.28, 0.36), at(0.72, 0.6));
    p.rect_filled(win, h * 0.04, l(Color32::from_rgb(28, 26, 26)));
    let (lc, rc) = (at(0.37, 0.48), at(0.63, 0.48));
    let hub = h * 0.075;
    let full = w * 0.13;
    // the wound tape shows only through the window
    let wp = p.with_clip_rect(win.intersect(p.clip_rect()));
    for (c, k) in [(lc, wind), (rc, 1.0 - wind)] {
        let tr = hub + (full - hub) * k.clamp(0.0, 1.0);
        wp.circle_filled(c, tr, l(Color32::from_rgb(64, 44, 32)));
        wp.circle_stroke(c, tr, Stroke::new(0.6, Color32::from_black_alpha(80)));
    }
    p.rect_stroke(win, h * 0.04, Stroke::new(1.0, l(Color32::from_gray(90))), egui::StrokeKind::Inside);
    for c in [lc, rc] {
        p.circle_filled(c, hub, l(Color32::from_rgb(232, 232, 236)));
        p.circle_filled(c, hub * 0.62, l(Color32::from_rgb(40, 40, 44)));
        for i in 0..6 {
            let a = rot + i as f32 * TAU / 6.0;
            let d = vec2(a.cos(), a.sin());
            p.line_segment([c + d * hub * 0.3, c + d * hub * 0.62], Stroke::new((hub * 0.16).max(1.0), l(Color32::from_rgb(232, 232, 236))));
        }
    }
    // glare on the window's plastic
    let g = |u: f32, v: f32| pos2(win.left() + u * win.width(), win.top() + v * win.height());
    let glare = vec![g(0.08, 0.0), g(0.3, 0.0), g(0.16, 1.0), g(-0.06, 1.0)];
    wp.add(Shape::convex_polygon(glare, Color32::from_white_alpha(14), Stroke::NONE));
    // the label is stuck on: a thin shadow under its lower edge
    p.line_segment([pos2(label.left() + 2.0, label.bottom() + 0.5), pos2(label.right() - 2.0, label.bottom() + 0.5)], Stroke::new(1.0, Color32::from_black_alpha(90)));
    p.rect_stroke(r, h * 0.05, Stroke::new(1.0, Color32::from_white_alpha(40)), egui::StrokeKind::Inside);
    p.line_segment([at(0.05, 0.004), at(0.95, 0.004)], Stroke::new(1.0, Color32::from_white_alpha((60.0 * light) as u8)));
}

/// A cassette's label after a lot of handling: yellowed and faded, smudged, scuffed, and peeling
/// at a corner once it is well worn.
fn label_wear(p: &egui::Painter, label: Rect, wear: f32, seed: u64, h: f32) {
    let mut d = Dice::new(seed ^ 0x7a9e);
    // the paper yellows and the print fades
    p.rect_filled(label, h * 0.02, Color32::from_rgba_unmultiplied(150, 110, 40, (wear * 55.0) as u8));
    p.rect_filled(label, h * 0.02, Color32::from_white_alpha((wear * 22.0) as u8));
    let at = |u: f32, v: f32| pos2(label.left() + u * label.width(), label.top() + v * label.height());
    // thumb smudges, mostly near the edges where it is held
    let lp = p.with_clip_rect(label.intersect(p.clip_rect()));
    for _ in 0..(wear * 7.0) as usize {
        let u = if d.next() < 0.5 { d.range(0.0, 0.2) } else { d.range(0.8, 1.0) };
        let c = at(u, d.range(0.1, 0.9));
        for k in 0..3 {
            lp.circle_filled(c, label.height() * (0.06 + 0.03 * k as f32), Color32::from_rgba_unmultiplied(60, 50, 40, (5.0 + 9.0 * wear) as u8));
        }
    }
    // scuffs
    for _ in 0..(wear * 22.0) as usize {
        let a = at(d.next(), d.next());
        let len = label.width() * d.range(0.03, 0.15);
        let ang = d.range(-0.5, 0.5);
        let b = a + vec2(ang.cos(), ang.sin()) * len;
        let col = if d.next() < 0.5 { Color32::from_white_alpha((70.0 * wear) as u8) } else { Color32::from_black_alpha((50.0 * wear) as u8) };
        lp.line_segment([a, b], Stroke::new(d.range(0.5, 1.0), col));
    }
    // a corner coming away, curled up, showing the plastic under it
    if wear > 0.35 {
        let k = ((wear - 0.35) / 0.65).clamp(0.0, 1.0);
        let s = label.height() * (0.08 + 0.14 * k);
        let corner = (d.next() * 4.0) as usize;
        let (cx, cy, sx, sy) = match corner {
            0 => (label.left(), label.top(), 1.0, 1.0),
            1 => (label.right(), label.top(), -1.0, 1.0),
            2 => (label.right(), label.bottom(), -1.0, -1.0),
            _ => (label.left(), label.bottom(), 1.0, -1.0),
        };
        let o = pos2(cx, cy);
        let (ex, ey) = (o + vec2(sx * s, 0.0), o + vec2(0.0, sy * s));
        p.add(Shape::convex_polygon(vec![o, ex, ey], Color32::from_rgb(38, 38, 43), Stroke::NONE));
        // the curled-back flap, its paper back showing
        let tip = o + vec2(sx * s * 0.75, sy * s * 0.75);
        p.add(Shape::convex_polygon(vec![ex, tip, ey], Color32::from_rgb(214, 206, 188), Stroke::new(0.6, Color32::from_black_alpha(60))));
    }
}

/// Top to bottom from one colour to another over a rect.
pub(crate) fn vgrad(p: &egui::Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(r.left_top(), top);
    mesh.colored_vertex(r.right_top(), top);
    mesh.colored_vertex(r.right_bottom(), bottom);
    mesh.colored_vertex(r.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
}

/// Paint with `draw`, then move every point of what it painted through `f`. This is how a
/// tape turns as it comes out of its case, and how a tape or record is squashed as it is
/// turned over: the picture, the text and all, rather than drawing it smaller.
pub fn bent(p: &egui::Painter, f: impl Fn(Pos2) -> Pos2, draw: impl FnOnce(&egui::Painter)) {
    use egui::layers::ShapeIdx;
    let ctx = p.ctx().clone();
    let layer = p.layer_id();
    let start = ctx.graphics_mut(|g| g.entry(layer).next_idx());
    draw(p);
    let end = ctx.graphics_mut(|g| g.entry(layer).next_idx());
    if end.0 <= start.0 {
        return;
    }
    let ppp = ctx.pixels_per_point();
    let options = ctx.tessellation_options(|o| *o);
    let font = ctx.fonts(|f| f.font_image_resolution());
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        let mut tess = egui::epaint::Tessellator::new(ppp, options, font, vec![]);
        for i in start.0..end.0 {
            list.mutate_shape(ShapeIdx(i), |cs| {
                let shape = std::mem::replace(&mut cs.shape, Shape::Noop);
                let mut mesh = egui::Mesh::default();
                tess.set_clip_rect(Rect::EVERYTHING);
                tess.tessellate_shape(shape, &mut mesh);
                for v in &mut mesh.vertices {
                    v.pos = f(v.pos);
                }
                cs.shape = Shape::mesh(mesh);
            });
        }
    });
}

/// Turned by `angle` about `c` and squashed to `sx` across, `sy` down, as seen in its own frame.
pub fn turn_squash(c: Pos2, to: Pos2, angle: f32, sx: f32, sy: f32) -> impl Fn(Pos2) -> Pos2 {
    let (s, co) = angle.sin_cos();
    move |q: Pos2| {
        let d = q - c;
        let (x, y) = (d.x * sx, d.y * sy);
        to + vec2(x * co - y * s, x * s + y * co)
    }
}

/// Something squashed sideways as it turns over: how wide it looks, and whether its second
/// side is up.
pub fn turned(angle: f32) -> (f32, bool) {
    let c = angle.cos();
    (c.abs().max(0.02), c < 0.0)
}

/// A disc, tape or record of an album, and the songs on each of its sides (as places in the
/// album's song list). A CD has one side.
pub struct Item {
    pub sides: Vec<Vec<usize>>,
}

/// Cuts `songs` into `parts` runs of about the same length, keeping songs whole.
fn split_even(songs: &[usize], secs: &dyn Fn(usize) -> f32, parts: usize) -> Vec<Vec<usize>> {
    let total: f32 = songs.iter().map(|&n| secs(n)).sum();
    let mut out: Vec<Vec<usize>> = vec![vec![]];
    let mut acc = 0.0;
    for (i, &n) in songs.iter().enumerate() {
        let left = songs.len() - i;
        let open = parts - out.len();
        // move on to the next part once this one has its share, or when every song left is needed
        if !out.last().unwrap().is_empty() && out.len() < parts && (acc >= total * out.len() as f32 / parts as f32 - secs(n) * 0.5 || left <= open) {
            out.push(vec![]);
        }
        out.last_mut().unwrap().push(n);
        acc += secs(n);
    }
    out
}

/// "Side C" for the second side of the second record.
pub fn side_name(fmt: u8, item: usize, side: usize) -> String {
    match fmt {
        TAPE => format!("Side {}", if side == 0 { 'A' } else { 'B' }),
        VINYL => format!("Side {}", char::from(b'A' + ((item * 2 + side) % 26) as u8)),
        _ => String::new(),
    }
}

impl App {
    pub(super) fn fmt_of(&self, ai: usize) -> u8 {
        self.cfg.case_format.get(&self.albums[ai].key).copied().unwrap_or_else(|| self.guessed_format(ai))
    }

    /// What an album is on until it is told otherwise: CDs came out at the end of 1982, so an album
    /// from before then was a record.
    pub(super) fn guessed_format(&self, ai: usize) -> u8 {
        let a = &self.albums[ai];
        match a.tracks.iter().map(|&t| self.tracks[t].year).find(|&y| y > 0) {
            Some(y) if y < 1983 => VINYL,
            _ => CD,
        }
    }

    pub(super) fn set_format(&mut self, ai: usize, fmt: u8) {
        let key = self.albums[ai].key.clone();
        if fmt == self.guessed_format(ai) {
            self.cfg.case_format.remove(&key);
        } else {
            self.cfg.case_format.insert(key, fmt);
        }
        if let Some(o) = self.lib.open.as_mut().filter(|o| o.ai == ai) {
            o.media_goal = false;
            o.media = 0.0;
        }
        // its place on the shelves changes with its format
        self.lib.sorted_as.0 = u8::MAX;
    }

    /// How many records a vinyl album comes on.
    pub(super) fn records_of(&self, ai: usize) -> usize {
        if self.fmt_of(ai) == VINYL { self.media_items(ai).len() } else { 1 }
    }

    /// The album's discs, tapes or records. Discs come from the songs' disc numbers; a record
    /// album without them gets as many records as it needs at about 22 minutes a side.
    pub(super) fn media_items(&self, ai: usize) -> Vec<Item> {
        let a = &self.albums[ai];
        let fmt = self.fmt_of(ai);
        let secs = |n: usize| self.tracks[a.tracks[n]].secs.max(1) as f32;
        let mut discs: Vec<Vec<usize>> = vec![];
        let mut last = None;
        for (n, &ti) in a.tracks.iter().enumerate() {
            let d = self.tracks[ti].disc;
            if last != Some(d) {
                discs.push(vec![]);
                last = Some(d);
            }
            discs.last_mut().unwrap().push(n);
        }
        if discs.is_empty() {
            discs.push(vec![]);
        }
        if fmt == VINYL && discs.len() == 1 {
            let total: f32 = discs[0].iter().map(|&n| secs(n)).sum();
            let records = ((total / (44.0 * 60.0)).ceil() as usize).clamp(1, 4).min(discs[0].len().div_ceil(2).max(1));
            if records > 1 {
                discs = split_even(&discs[0], &secs, records);
            }
        }
        discs
            .into_iter()
            .map(|d| Item {
                sides: match fmt {
                    CD => vec![d],
                    // a tape or record always has two sides, even with nothing on the second
                    _ if d.len() < 2 => vec![d, vec![]],
                    _ => split_even(&d, &secs, 2),
                },
            })
            .collect()
    }

    /// What is printed on one of an album's discs, tapes or records.
    pub(super) fn media_info(&mut self, ctx: &egui::Context, ai: usize, item: usize, side: usize, count: usize) -> MediaInfo {
        let fmt = self.fmt_of(ai);
        let a = &self.albums[ai];
        let tag = match fmt {
            CD if count > 1 => format!("CD {}", item + 1),
            CD => String::new(),
            _ => side_name(fmt, item, side),
        };
        let (name, artist) = (a.name.clone(), a.artist.clone());
        // worn by the plays of the songs on this disc, or this side of a tape or record
        let items = self.media_items(ai);
        let songs = items.get(item).and_then(|it| it.sides.get(side)).cloned().unwrap_or_default();
        let wear = stats::wear_of(self.plays_on(ai, &songs));
        let seed = gen_art::seed(&a.key) ^ ((item as u64 + 1) * 0x9e37_79b9_7f4a_7c15) ^ ((side as u64 + 1) * 0x2545_f491);
        MediaInfo { name, artist, tint: self.album_tint(ai), tag, pic: self.case_art(ctx, ai, crate::case_art::ART_MEDIA), wear, seed }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_share_the_time_and_keep_songs_whole() {
        let secs = [300.0, 240.0, 200.0, 260.0, 310.0, 180.0, 220.0, 290.0];
        let songs: Vec<usize> = (0..secs.len()).collect();
        let f = |n: usize| secs[n];
        let sides = split_even(&songs, &f, 2);
        assert_eq!(sides.len(), 2);
        assert_eq!(sides.concat(), songs);
        let len = |s: &Vec<usize>| s.iter().map(|&n| secs[n]).sum::<f32>();
        assert!((len(&sides[0]) - len(&sides[1])).abs() <= 310.0);
        // more parts than songs: every song still somewhere, no part empty
        let few = split_even(&[0, 1], &f, 4);
        assert!(few.iter().all(|p| !p.is_empty()) && few.concat() == vec![0, 1]);
        assert_eq!(side_name(VINYL, 1, 1), "Side D");
    }
}