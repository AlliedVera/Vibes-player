//! The plastic of a jewel case, worked out pixel by pixel once and laid over the case's faces:
//! the rounded corners, the ribbed hinge with its pins, the thick clear edges of the lid that
//! catch the light, the rails along its top and bottom, the tabs that hold the booklet, and the
//! soft reflections across it. Drawn in millimetres at the real sizes, so it sits where the
//! booklet and tray card are drawn.

use super::*;
use std::f32::consts::PI;

/// Pixels per millimetre.
const K: f32 = 7.0;
/// Jewel case front: 142 x 125 mm; the hinge strip is the first 14.9 mm.
const W: f32 = 142.0;
const H: f32 = 125.0;
const HINGE: f32 = 14.9;
/// The booklet under the lid, as `FRONT_ART` has it.
const BOOK: (f32, f32, f32, f32) = (18.0, 138.0, 2.5, 122.5);
const DEPTH_MM: f32 = 10.4;

#[derive(Clone, Copy)]
pub struct Skin {
    /// the case under the booklet: dark tray seen through the lid, the black ribbed hinge
    pub front: TextureId,
    /// over the booklet: edges, rails, tabs and reflections
    pub glass: TextureId,
    pub back: TextureId,
    pub back_glass: TextureId,
    pub spine_glass: TextureId,
    /// a soft upright band of light, moved across the lid as the case turns
    pub streak: TextureId,
}

#[derive(Clone)]
struct Held(Vec<TextureHandle>);

pub fn skin(ctx: &egui::Context) -> Skin {
    let id = egui::Id::new("vibes_jewel_case_skin");
    let held = match ctx.data(|d| d.get_temp::<Held>(id)) {
        Some(h) => h,
        None => {
            let h = Held(make(ctx));
            ctx.data_mut(|d| d.insert_temp(id, h.clone()));
            h
        }
    };
    let t = |i: usize| held.0[i].id();
    Skin { front: t(0), glass: t(1), back: t(2), back_glass: t(3), spine_glass: t(4), streak: t(5) }
}

/// A picture being made: colour (not premultiplied) and coverage for each pixel.
struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    fn new(w_mm: f32, h_mm: f32) -> Self {
        let (w, h) = ((w_mm * K).round() as usize, (h_mm * K).round() as usize);
        Canvas { w, h, px: vec![[0.0; 4]; w * h] }
    }
    /// Paint each pixel with what `f` says is there, at its centre in millimetres: a colour and
    /// how much of it, laid over what is there already.
    fn paint(&mut self, f: impl Fn(f32, f32) -> Option<([f32; 3], f32)>) {
        for y in 0..self.h {
            for x in 0..self.w {
                let (mx, my) = ((x as f32 + 0.5) / K, (y as f32 + 0.5) / K);
                if let Some((c, a)) = f(mx, my) {
                    let a = a.clamp(0.0, 1.0);
                    if a <= 0.0 {
                        continue;
                    }
                    let d = &mut self.px[y * self.w + x];
                    let out = a + d[3] * (1.0 - a);
                    for i in 0..3 {
                        d[i] = if out > 0.0 { (c[i] * a + d[i] * d[3] * (1.0 - a)) / out } else { 0.0 };
                    }
                    d[3] = out;
                }
            }
        }
    }
    /// Keep only what is inside the rounded outline.
    fn round_off(&mut self, w_mm: f32, h_mm: f32, r: f32) {
        for y in 0..self.h {
            for x in 0..self.w {
                let (mx, my) = ((x as f32 + 0.5) / K, (y as f32 + 0.5) / K);
                let cover = (0.5 - rounded_sd(mx, my, w_mm, h_mm, r) * K).clamp(0.0, 1.0);
                self.px[y * self.w + x][3] *= cover;
            }
        }
    }
    fn upload(&self, ctx: &egui::Context, name: &str) -> TextureHandle {
        let mut rgba = Vec::with_capacity(self.w * self.h * 4);
        for p in &self.px {
            for c in &p[..3] {
                rgba.push((c.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
            rgba.push((p[3].clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([self.w, self.h], &rgba);
        ctx.load_texture(name, img, TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)))
    }
}

/// Signed distance to the edge of a `w` x `h` rounded rectangle at the origin: negative inside.
fn rounded_sd(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (qx, qy) = ((x - w / 2.0).abs() - (w / 2.0 - r), (y - h / 2.0).abs() - (h / 2.0 - r));
    let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    out + qx.max(qy).min(0.0) - r
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A soft peak at `at`, `w` wide.
fn bump(x: f32, at: f32, w: f32) -> f32 {
    (-((x - at) / w).powi(2)).exp()
}

const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
const BLACK: [f32; 3] = [0.0, 0.0, 0.0];

/// The light a thick clear edge throws back, `t` mm in from it: a bright rim, a dark band where
/// the light bends away, then a faint glow.
fn rim(t: f32) -> ([f32; 3], f32) {
    let bright = 0.55 * bump(t, 0.06, 0.12);
    let dark = 0.28 * bump(t, 0.5, 0.22);
    let glow = 0.07 * (1.0 - smooth(0.6, 1.6, t));
    if dark > bright + glow { (BLACK, dark) } else { (WHITE, bright + glow) }
}

/// Faint hairline scratches, always the same ones.
fn scratches(w: f32, h: f32, n: usize, seed: u32) -> Vec<(f32, f32, f32, f32, f32)> {
    let mut s = seed;
    let mut rnd = || {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        (s >> 8) as f32 / (1u32 << 24) as f32
    };
    (0..n)
        .map(|_| {
            let (x, y) = (rnd() * w, rnd() * h);
            let a = rnd() * PI;
            let len = 4.0 + rnd() * 18.0;
            (x, y, a.cos(), a.sin(), len)
        })
        .collect()
}

fn scratch_at(list: &[(f32, f32, f32, f32, f32)], x: f32, y: f32) -> f32 {
    let mut a: f32 = 0.0;
    for &(sx, sy, dx, dy, len) in list {
        let (px, py) = (x - sx, y - sy);
        let along = px * dx + py * dy;
        if along.abs() > len / 2.0 {
            continue;
        }
        let across = (px * dy - py * dx).abs();
        a = a.max(0.05 * (1.0 - across / 0.06).max(0.0) * (1.0 - (along / (len / 2.0)).abs()));
    }
    a
}

fn make(ctx: &egui::Context) -> Vec<TextureHandle> {
    let mut out = vec![];
    let (b0, b1, b2, b3) = BOOK;

    // ---- the front, under the booklet
    let mut c = Canvas::new(W, H);
    c.paint(|x, y| {
        if x < HINGE {
            // black tray behind the hinge, with the ribs moulded into the clear lid over it
            let mut g = 0.045;
            let ribs = smooth(5.0, 7.0, y) * (1.0 - smooth(H - 7.0, H - 5.0, y)) * smooth(1.8, 2.4, x) * (1.0 - smooth(12.6, 13.2, x));
            let s = ((x - 2.0) / 1.55).fract();
            g += ribs * (0.17 * bump(s, 0.22, 0.12) - 0.03 * bump(s, 0.62, 0.15));
            // the lid's pins, top and bottom, in clear plastic
            let pin = (1.0 - smooth(4.2, 4.8, y)).max(smooth(H - 4.8, H - 4.2, y)) * (1.0 - smooth(9.0, 9.6, x));
            g = g * (1.0 - pin) + pin * (0.17 + 0.12 * bump(x, 4.5, 2.0));
            Some(([g, g, g * 1.06], 1.0))
        } else {
            // the dark tray seen through the clear lid, round the booklet
            let g = 0.07 + 0.02 * (1.0 - y / H);
            Some(([g, g * 1.01, g * 1.08], 1.0))
        }
    });
    c.round_off(W, H, 1.1);
    out.push(c.upload(ctx, "jewel_front"));

    // ---- over the booklet
    let marks = scratches(W, H, 14, 7);
    let mut c = Canvas::new(W, H);
    c.paint(|x, y| {
        let inside = -rounded_sd(x, y, W, H, 1.1);
        let mut light: f32 = 0.0;
        let mut shade: f32 = 0.0;
        // the thick outer edge of the case
        let (col, a) = rim(inside);
        if col == WHITE { light += a } else { shade += a }
        if x > HINGE {
            // the lid's rails along its top and bottom, and the lip on its open side
            let rail = 2.7;
            let near = y.min(H - y);
            light += 0.035 * (1.0 - smooth(rail - 0.1, rail + 0.1, near));
            light += 0.24 * bump(near, rail, 0.07);
            shade += 0.16 * bump(near, rail + 0.25, 0.12);
            let lip = W - x;
            light += 0.18 * bump(lip, 2.4, 0.08);
            shade += 0.1 * bump(lip, 2.7, 0.12);
            // the booklet's edge in the shadow of the lid
            let out_x = (b0 - x).max(x - b1);
            let out_y = (b2 - y).max(y - b3);
            let out = out_x.max(out_y);
            if out > 0.0 {
                shade += 0.32 * (1.0 - smooth(0.0, 0.6, out));
            }
            // the two tabs that hold the booklet in
            for (t0, t1) in [(12.5, 24.0), (101.0, 112.5)] {
                let sd = rounded_sd(x - 137.4, y - t0, 3.6, t1 - t0, 0.8);
                if sd < 0.0 {
                    light += 0.08 + 0.3 * bump(-sd, 0.08, 0.1);
                }
            }
        }
        // where the lid folds round the hinge
        light += 0.32 * bump(x, HINGE, 0.09);
        shade += 0.35 * bump(x, HINGE + 0.35, 0.14);
        // broad soft reflections across the whole front, brighter toward the top
        let d = x + 0.55 * y;
        light += 0.075 * bump(d, 62.0, 20.0) + 0.05 * bump(d, 112.0, 3.5);
        light += 0.05 * (1.0 - smooth(0.0, 45.0, y));
        light += scratch_at(&marks, x, y);
        if shade > light {
            Some((BLACK, shade - light * 0.5))
        } else {
            Some((WHITE, light - shade * 0.5))
        }
    });
    c.round_off(W, H, 1.1);
    out.push(c.upload(ctx, "jewel_glass"));

    // ---- the back: the tray, its clear floor over the tray card
    let mut c = Canvas::new(W, H);
    c.paint(|_, y| {
        let g = 0.06 + 0.015 * (1.0 - y / H);
        Some(([g, g, g * 1.06], 1.0))
    });
    c.round_off(W, H, 1.1);
    out.push(c.upload(ctx, "jewel_back"));

    let marks = scratches(W, H, 10, 31);
    let mut c = Canvas::new(W, H);
    c.paint(|x, y| {
        let inside = -rounded_sd(x, y, W, H, 1.1);
        let (col, a) = rim(inside);
        let (mut light, mut shade) = if col == WHITE { (a, 0.0) } else { (0.0, a) };
        // the tray's side walls, where the card bends round to its spines
        for wall in [2.0, W - 2.0] {
            light += 0.22 * bump(x, wall, 0.1);
            shade += 0.2 * bump(x, wall + if wall < W / 2.0 { 0.35 } else { -0.35 }, 0.15);
        }
        let d = W - x + 0.5 * y;
        light += 0.06 * bump(d, 70.0, 22.0) + 0.04 * (1.0 - smooth(0.0, 40.0, y));
        light += scratch_at(&marks, x, y);
        if shade > light { Some((BLACK, shade - light * 0.5)) } else { Some((WHITE, light - shade * 0.5)) }
    });
    c.round_off(W, H, 1.1);
    out.push(c.upload(ctx, "jewel_back_glass"));

    // ---- the hinge side: across it from the back (0) to the front
    let mut c = Canvas::new(DEPTH_MM, H);
    c.paint(|x, y| {
        let u = x / DEPTH_MM;
        let mut light = 0.0;
        let mut shade = 0.0;
        // the pins the lid turns on, rounded clear plastic at each end
        let pin = (1.0 - smooth(3.6, 4.2, y)).max(smooth(H - 4.2, H - 3.6, y));
        light += pin * (0.14 + 0.25 * bump(u, 0.55, 0.18));
        // the lid's edge where it wraps round, a long shine, darker toward both sides
        light += 0.3 * bump(u, 0.38, 0.02) + 0.07 * bump(u, 0.72, 0.14);
        shade += 0.3 * bump(u, 0.0, 0.08) + 0.25 * bump(u, 1.0, 0.08);
        light += 0.05 * (1.0 - smooth(0.0, 30.0, y));
        if shade > light { Some((BLACK, shade - light * 0.5)) } else { Some((WHITE, light - shade * 0.5)) }
    });
    c.round_off(DEPTH_MM, H, 0.9);
    out.push(c.upload(ctx, "jewel_spine_glass"));

    // ---- a soft upright band of light
    let mut c = Canvas::new(20.0, 4.0);
    c.paint(|x, _| Some((WHITE, 0.09 * bump(x, 10.0, 3.0) + 0.05 * bump(x, 15.5, 0.5))));
    out.push(c.upload(ctx, "jewel_streak"));
    out
}
