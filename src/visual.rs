//! The visualiser: the album's cover moving to the music. Every style draws into whatever
//! rectangle it is given, so the tiny window shows the same things as the big one.

use super::*;
use std::f32::consts::{PI, TAU};

pub const STYLES: [&str; 8] = ["Record", "Skyline", "Ripples", "Tiles", "Tunnel", "Wave", "Lights", "Stars"];

const BANDS: usize = 48;
const WAVE: usize = 256;

pub struct Vis {
    /// loudness of each band from the bass up, 0 to 1, rising fast and falling slowly
    bands: [f32; BANDS],
    /// the highest each band was, sinking after a moment
    peaks: [f32; BANDS],
    hold: [f32; BANDS],
    wave: Vec<f32>,
    /// the loudest band lately, so quiet songs move too
    top: f32,
    bass: f32,
    slow_bass: f32,
    /// jumps to 1 on a beat and dies away
    beat: f32,
    /// goes on with time, faster when the music is loud
    turn: f32,
    /// the bass as it was over the last moments, newest first
    past: std::collections::VecDeque<f32>,
    past_t: f32,
    stars: Vec<Star>,
    seed: u32,
}

struct Star {
    dir: f32,
    dist: f32,
    speed: f32,
    size: f32,
    hue: f32,
}

impl Default for Vis {
    fn default() -> Self {
        Self {
            bands: [0.0; BANDS],
            peaks: [0.0; BANDS],
            hold: [0.0; BANDS],
            wave: vec![0.0; WAVE],
            top: 0.5,
            bass: 0.0,
            slow_bass: 0.0,
            beat: 0.0,
            turn: 0.0,
            past: std::iter::repeat_n(0.0, 64).collect(),
            past_t: 0.0,
            stars: vec![],
            seed: 0x9E37_79B9,
        }
    }
}

/// The picture the styles play with.
#[derive(Clone, Copy)]
pub struct Art {
    pub tex: TextureId,
    /// colour for an album without a cover (the texture is plain white then)
    pub solid: Option<Color32>,
    /// the cover blurred to a few colours
    pub soft: Option<TextureId>,
    /// rounding when the backdrop is drawn
    pub radius: f32,
}

fn band_freq(i: f32) -> f32 {
    40.0 * (14_000.0f32 / 40.0).powf(i / BANDS as f32)
}

/// Loudness of each band (0 to 1, before evening out) in the newest samples.
fn levels(samples: &[f32], rate: f32) -> [f32; BANDS] {
    let power = |n: usize| -> Vec<f32> {
        let mut re: Vec<f32> = samples[samples.len() - n..].iter().enumerate().map(|(i, x)| x * (0.5 - 0.5 * (TAU * i as f32 / n as f32).cos())).collect();
        let mut im = vec![0.0; n];
        spectrum::fft(&mut re, &mut im);
        (0..n / 2).map(|k| (re[k] * re[k] + im[k] * im[k]) / (n as f32 / 4.0).powi(2)).collect()
    };
    // the bass needs a long look to be told apart, the rest a short one to stay on time
    let (long, short) = (power(4096), power(1024));
    std::array::from_fn(|i| {
        let (lo, hi) = (band_freq(i as f32), band_freq(i as f32 + 1.0));
        let (p, n) = if hi < 700.0 { (&long, 4096.0) } else { (&short, 1024.0) };
        let hz = rate / n;
        let (a, b) = ((lo / hz).ceil() as usize, (hi / hz) as usize);
        if b + 2 >= p.len() {
            return 0.0;
        }
        let loud = if b >= a {
            p[a..=b].iter().cloned().fold(0.0, f32::max)
        } else {
            // a band thinner than the steps looked at: between the two around it
            let x = (lo * hi).sqrt() / hz;
            let i = x as usize;
            p[i] + (p[i + 1] - p[i]) * x.fract()
        };
        // music gets quieter towards the treble: lift it so the whole row moves
        let db = 10.0 * (loud + 1e-12).log10() + 2.5 * (lo / 1000.0).log2();
        ((db + 66.0) / 60.0).clamp(0.0, 1.2)
    })
}

impl Vis {
    fn rand(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Takes in what is playing. True while there is still something moving.
    pub fn update(&mut self, shared: &eq::EqShared, playing: bool, dt: f32) -> bool {
        let mut now = [0.0; BANDS];
        if playing {
            let (samples, rate) = shared.read_tap();
            now = levels(&samples, rate);
            // the wave starts where it crosses zero going up, so it stands still
            let tail = &samples[samples.len() - 2048..];
            let from = (0..900).find(|&i| tail[i] <= 0.0 && tail[i + 1] > 0.0).unwrap_or(0);
            for (i, w) in self.wave.iter_mut().enumerate() {
                let x = tail[from + i * 4];
                *w += (x - *w) * 0.7;
            }
        } else {
            self.wave.iter_mut().for_each(|w| *w *= (-dt * 8.0).exp());
        }
        self.step(now, playing, dt);
        playing || self.bands.iter().any(|b| *b > 0.01) || self.beat > 0.01
    }

    fn step(&mut self, mut now: [f32; BANDS], playing: bool, dt: f32) {
        let most = now.iter().cloned().fold(0.0, f32::max);
        self.top += (most - self.top) * if most > self.top { 0.4 } else { (dt * 0.35).min(1.0) };
        // never blow silence up into noise
        let gain = 0.95 / self.top.max(0.35);
        now.iter_mut().for_each(|v| *v = (*v * gain).clamp(0.0, 1.0).powf(1.35));
        let (up, down) = (1.0 - (-dt * 38.0).exp(), 1.0 - (-dt * 8.0).exp());
        for i in 0..BANDS {
            let b = &mut self.bands[i];
            *b += (now[i] - *b) * if now[i] > *b { up } else { down };
            if *b >= self.peaks[i] {
                (self.peaks[i], self.hold[i]) = (*b, 0.35);
            } else {
                self.hold[i] -= dt;
                if self.hold[i] < 0.0 {
                    self.peaks[i] = (self.peaks[i] - dt * 0.7).max(*b);
                }
            }
        }
        let bass = now[..9].iter().sum::<f32>() / 9.0;
        self.beat *= (-dt * 5.5).exp();
        if bass > self.slow_bass * 1.25 + 0.05 && bass > self.bass {
            self.beat = self.beat.max(((bass - self.slow_bass) * 2.6).min(1.0));
        }
        self.bass += (bass - self.bass) * (1.0 - (-dt * 22.0).exp());
        self.slow_bass += (bass - self.slow_bass) * (1.0 - (-dt * 1.6).exp());
        let loud = self.bands.iter().sum::<f32>() / BANDS as f32;
        if playing {
            self.turn += dt * (0.25 + loud * 1.4);
        }
        self.past_t += dt;
        while self.past_t > 1.0 / 60.0 {
            self.past_t -= 1.0 / 60.0;
            self.past.pop_back();
            self.past.push_front(self.bass);
        }
        // stars: a steady few, and a burst on every beat
        for s in &mut self.stars {
            s.dist += dt * s.speed * (0.25 + s.dist) * (0.6 + 2.4 * loud + self.beat);
        }
        self.stars.retain(|s| s.dist < 1.6);
        if playing && self.stars.len() < 220 {
            let n = (dt * 60.0 * (0.4 + loud * 1.6 + self.beat * 2.5) + self.rand()) as usize;
            for _ in 0..n.min(12) {
                let s = Star { dir: self.rand() * TAU, dist: 0.12 + self.rand() * 0.12, speed: 0.5 + self.rand(), size: 0.5 + self.rand(), hue: self.rand() };
                self.stars.push(s);
            }
        }
    }

    /// A band's loudness for a place `t` (0 to 1) along a row, between two bands blended.
    fn at(&self, t: f32) -> f32 {
        let x = t.clamp(0.0, 1.0) * (BANDS - 1) as f32;
        let i = x as usize;
        self.bands[i] + (self.bands[(i + 1).min(BANDS - 1)] - self.bands[i]) * x.fract()
    }

    /// The bass `t` (0 now, 1 about a second) ago.
    fn ago(&self, t: f32) -> f32 {
        let x = t.clamp(0.0, 1.0) * (self.past.len() - 2) as f32;
        let i = x as usize;
        self.past[i] + (self.past[i + 1] - self.past[i]) * x.fract()
    }

    pub fn paint(&self, p: &egui::Painter, r: Rect, style: u8, art: Art) {
        let p = &p.with_clip_rect(p.clip_rect().intersect(r));
        match style {
            0 => self.record(p, r, art),
            1 => self.skyline(p, r, art),
            2 => self.ripples(p, r, art),
            3 => self.tiles(p, r, art),
            4 => self.tunnel(p, r, art),
            5 => self.wave(p, r, art),
            6 => self.lights(p, r, art),
            _ => self.starfield(p, r, art),
        }
    }

    /// The colours of the cover, dark, breathing with the bass.
    fn backdrop(&self, p: &egui::Painter, r: Rect, art: Art, light: f32) {
        if theme::aero() {
            theme::sky(p, r);
            p.rect_filled(r, art.radius, Color32::from_rgba_unmultiplied(4, 30, 70, 90));
            return;
        }
        p.rect_filled(r, art.radius, theme::bg());
        let v = ((70.0 + 55.0 * self.bass + 40.0 * self.beat) * light) as u8;
        match art.soft {
            Some(t) => {
                p.add(egui::epaint::RectShape::filled(r, art.radius, Color32::from_gray(v)).with_texture(t, uv(0.0)));
            }
            None => {
                p.rect_filled(r, art.radius, art.solid.unwrap_or(accent()).gamma_multiply(v as f32 / 255.0));
            }
        }
    }

    /// The cover on a turning record, the music standing round its edge.
    fn record(&self, p: &egui::Painter, r: Rect, art: Art) {
        self.backdrop(p, r, art, 1.0);
        let c = r.center();
        let side = r.width().min(r.height());
        let rad = side * (0.262 + 0.018 * self.beat);
        let col = accent_bright();
        // a glow behind it, then the bars: bass at the top, mirrored left and right
        for k in 0..4 {
            p.circle_filled(c, rad * (1.12 + 0.13 * k as f32) + side * 0.05 * self.bass, col.gamma_multiply(0.07 + 0.05 * self.beat));
        }
        const N: usize = 72;
        let w = (TAU * rad * 1.1 / N as f32 * 0.55).max(1.5);
        for i in 0..N {
            let t = i as f32 / N as f32;
            let m = 1.0 - (2.0 * t - 1.0).abs();
            let v = self.at(m * 0.92);
            let a = t * TAU - PI / 2.0;
            let d = vec2(a.cos(), a.sin());
            let from = c + d * rad * 1.09;
            let to = from + d * (side * 0.008 + side * 0.15 * v);
            p.line_segment([from, to], Stroke::new(w, shelf::mix(col, Color32::WHITE, v * 0.45)));
        }
        p.circle_filled(c, rad * 1.045, Color32::from_rgb(12, 12, 14));
        for k in 0..3 {
            p.circle_stroke(c, rad * (1.012 + 0.011 * k as f32), Stroke::new(1.0, Color32::from_white_alpha(18)));
        }
        disc(p, c, rad, self.turn * 0.9, art, Color32::WHITE);
        p.circle_filled(c, rad * 0.12, Color32::from_black_alpha(150));
        p.circle_filled(c, rad * 0.045, Color32::from_gray(225));
    }

    /// The cover seen through the bars of the music.
    fn skyline(&self, p: &egui::Painter, r: Rect, art: Art) {
        let a = fill_uv(r);
        let tone = |v: u8| art.solid.map_or(Color32::from_gray(v), |s| s.gamma_multiply(v as f32 / 255.0));
        p.rect_filled(r, art.radius, Color32::BLACK);
        p.add(egui::epaint::RectShape::filled(r, art.radius, tone((46.0 + 26.0 * self.beat) as u8)).with_texture(art.tex, a));
        let n = ((r.width() / 9.0) as usize).clamp(16, BANDS);
        let (gap, w) = (r.width() * 0.004 + 1.0, r.width() / n as f32);
        for i in 0..n {
            let t = i as f32 / (n - 1) as f32;
            let v = self.at(t);
            let h = r.height() * (0.03 + 0.87 * v);
            let b = Rect::from_min_max(pos2(r.left() + i as f32 * w + gap / 2.0, r.bottom() - h), pos2(r.left() + (i + 1) as f32 * w - gap / 2.0, r.bottom()));
            let part = Rect::from_min_max(
                pos2(egui::lerp(a.left()..=a.right(), (b.left() - r.left()) / r.width()), egui::lerp(a.top()..=a.bottom(), (b.top() - r.top()) / r.height())),
                pos2(egui::lerp(a.left()..=a.right(), (b.right() - r.left()) / r.width()), a.bottom()),
            );
            p.add(egui::epaint::RectShape::filled(b, 0.0, tone(255)).with_texture(art.tex, part));
            let y = r.bottom() - r.height() * (0.03 + 0.87 * self.peaks[(t * (BANDS - 1) as f32) as usize]) - 5.0;
            p.rect_filled(Rect::from_min_size(pos2(b.left(), y), vec2(b.width(), 2.0)), 0.0, accent_bright());
        }
    }

    /// The cover as water, every beat a drop in its middle.
    fn ripples(&self, p: &egui::Painter, r: Rect, art: Art) {
        p.rect_filled(r, art.radius, Color32::BLACK);
        const N: usize = 34;
        let a = fill_uv(r.expand(0.0));
        let mut m = egui::Mesh::with_texture(art.tex);
        let base = art.solid.unwrap_or(Color32::WHITE);
        let aspect = vec2(r.width(), r.height()) / r.width().max(r.height());
        for y in 0..=N {
            for x in 0..=N {
                let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
                let d = vec2(u - 0.5, v - 0.5) * 2.0 * aspect;
                let dist = d.length();
                // the bass of a moment ago has got this far out by now
                let h = self.ago(dist * 0.55) - self.ago(dist * 0.55 + 0.06);
                let push = if dist > 0.001 { d / dist * h * 0.10 * (1.0 - 0.35 * dist) * (dist * 4.0).min(1.0) } else { Vec2::ZERO };
                let q = vec2(u, v) - push;
                let light = 0.74 + 0.10 * self.beat + h * 1.5;
                let c = Color32::from_rgb((base.r() as f32 * light).clamp(0.0, 255.0) as u8, (base.g() as f32 * light).clamp(0.0, 255.0) as u8, (base.b() as f32 * light).clamp(0.0, 255.0) as u8);
                let tuv = pos2(egui::lerp(a.left()..=a.right(), q.x.clamp(0.0, 1.0)), egui::lerp(a.top()..=a.bottom(), q.y.clamp(0.0, 1.0)));
                m.vertices.push(egui::epaint::Vertex { pos: pos2(r.left() + r.width() * u, r.top() + r.height() * v), uv: tuv, color: c });
                if x > 0 && y > 0 {
                    let i = (y * (N + 1) + x) as u32;
                    let up = i - (N as u32 + 1);
                    m.indices.extend_from_slice(&[up - 1, up, i, up - 1, i, i - 1]);
                }
            }
        }
        p.add(Shape::mesh(m));
        // a thin line of light rides the newest wave out
        for k in 1..=3 {
            let t = k as f32 / 4.0;
            let h = (self.ago(t * 0.55) - self.ago(t * 0.55 + 0.08)).max(0.0);
            p.circle_stroke(r.center(), t * r.width().max(r.height()) * 0.5, Stroke::new(2.0, Color32::from_white_alpha((h * 190.0).min(120.0) as u8)));
        }
    }

    /// The cover cut into squares, each jumping to its own part of the sound.
    fn tiles(&self, p: &egui::Painter, r: Rect, art: Art) {
        self.backdrop(p, r, art, 0.5);
        const N: usize = 8;
        let side = r.width().min(r.height()) * 0.86;
        let area = Rect::from_center_size(r.center(), Vec2::splat(side));
        let cell = side / N as f32;
        let tone = art.solid.unwrap_or(Color32::WHITE);
        for y in 0..N {
            for x in 0..N {
                // bass in the middle, treble at the corners
                let d = vec2(x as f32 - 3.5, y as f32 - 3.5);
                let v = self.at((d.length() / 5.0).powf(1.1) * 0.95);
                let c = area.min + vec2((x as f32 + 0.5) * cell, (y as f32 + 0.5) * cell) + d * cell * 0.10 * (self.beat + v * 0.4);
                let s = cell * (0.56 + 0.44 * v);
                let q = Rect::from_center_size(c, Vec2::splat(s));
                let (u0, v0, k) = (0.02 + 0.96 * x as f32 / N as f32, 0.02 + 0.96 * y as f32 / N as f32, 0.96 / N as f32);
                let light = 0.42 + 0.58 * v;
                p.add(egui::epaint::RectShape::filled(q, s * 0.12, tone.gamma_multiply(light).to_opaque()).with_texture(art.tex, Rect::from_min_size(pos2(u0, v0), Vec2::splat(k))));
            }
        }
    }

    /// Falling through cover after cover.
    fn tunnel(&self, p: &egui::Painter, r: Rect, art: Art) {
        p.rect_filled(r, art.radius, Color32::BLACK);
        const N: usize = 9;
        let big = r.width().max(r.height()) * 1.25;
        let shift = (self.turn * 0.55).fract();
        let tone = art.solid.unwrap_or(Color32::WHITE);
        // from the nearest to the farthest, each on top of the one round it
        for i in (0..N).rev() {
            // 0 at the far end, 1 as it passes the eye
            let t = (i as f32 + shift) / N as f32;
            let s = big * (0.05 + 0.95 * t * t) * (1.0 + 0.10 * self.ago((1.0 - t) * 0.6));
            let a = (1.0 - t) * 0.9 + (self.turn * 0.35).sin() * 0.25;
            let light = (0.22 + 0.78 * t) * (0.62 + 0.38 * self.ago((1.0 - t) * 0.5)) * if t > 0.9 { (1.0 - t) * 10.0 } else { 1.0 };
            let fade = if t > 0.9 { (1.0 - t) * 10.0 } else { 1.0 };
            quad(p, r.center(), s, a, art.tex, tone.gamma_multiply(light.max(0.05)).to_opaque().gamma_multiply(fade));
        }
    }

    /// The sound itself as a line of light in front of the cover.
    fn wave(&self, p: &egui::Painter, r: Rect, art: Art) {
        self.backdrop(p, r, art, 0.9);
        let side = r.width().min(r.height());
        let s = side * (0.50 + 0.02 * self.beat);
        let c = Rect::from_center_size(r.center(), Vec2::splat(s));
        p.add(egui::epaint::RectShape::filled(c.expand(side * 0.02), side * 0.04, Color32::from_black_alpha(130)).with_blur_width(side * 0.06));
        p.add(egui::epaint::RectShape::filled(c, side * 0.03, art.solid.unwrap_or(Color32::from_gray(205))).with_texture(art.tex, uv(0.012)));
        let loud = self.wave.iter().fold(0.05f32, |m, x| m.max(x.abs()));
        let k = r.height() * 0.30 / loud.max(0.12);
        let n = WAVE - 1;
        let line = |lift: f32, flip: f32| -> Vec<Pos2> {
            self.wave
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    let t = i as f32 / n as f32;
                    // tied down at both ends
                    let hold = (t * PI).sin().powf(0.7);
                    pos2(r.left() + r.width() * t, r.center().y + lift - flip * x * k * hold)
                })
                .collect()
        };
        let col = accent_bright();
        let fat = (side * 0.012).max(1.6);
        // a glow of thin copies: one wide see-through line would show its joints
        for k in 1..=5 {
            for s in [-1.0, 1.0] {
                p.add(Shape::line(line(s * fat * 0.9 * k as f32, 1.0), Stroke::new(fat, col.gamma_multiply(0.34 / k as f32))));
            }
        }
        p.add(Shape::line(line(0.0, -0.45), Stroke::new(fat * 0.6, Color32::from_white_alpha(70))));
        p.add(Shape::line(line(0.0, 1.0), Stroke::new(fat, shelf::mix(col, Color32::WHITE, 0.55))));
    }

    /// The lamps of an old hi-fi, over the cover.
    fn lights(&self, p: &egui::Painter, r: Rect, art: Art) {
        p.rect_filled(r, art.radius, Color32::BLACK);
        let tone = |v: u8| art.solid.map_or(Color32::from_gray(v), |s| s.gamma_multiply(v as f32 / 255.0));
        p.add(egui::epaint::RectShape::filled(r, art.radius, tone(58)).with_texture(art.tex, fill_uv(r)));
        let cols = ((r.width() / 15.0) as usize).clamp(10, 28);
        let m = r.width() * 0.05;
        let w = (r.width() - 2.0 * m) / cols as f32;
        let rows = (((r.height() - 2.0 * m) / (w * 0.52).max(6.0)) as usize).clamp(8, 32);
        let h = (r.height() - 2.0 * m) / rows as f32;
        for x in 0..cols {
            let t = x as f32 / (cols - 1) as f32;
            let on = (self.at(t) * rows as f32).round() as usize;
            let peak = (self.peaks[(t * (BANDS - 1) as f32) as usize] * rows as f32).round() as usize;
            for y in 0..rows {
                let f = y as f32 / rows as f32;
                let lamp = if f > 0.82 { Color32::from_rgb(255, 74, 66) } else if f > 0.62 { Color32::from_rgb(255, 200, 60) } else { Color32::from_rgb(76, 226, 122) };
                let b = Rect::from_min_size(pos2(r.left() + m + x as f32 * w, r.bottom() - m - (y + 1) as f32 * h), vec2(w, h)).shrink2(vec2(w * 0.10, h * 0.16));
                let c = if y < on || (y + 1 == peak && peak > 0) { lamp } else { lamp.gamma_multiply(0.10) };
                p.rect_filled(b, 1.5, c);
            }
        }
    }

    /// The cover flying through space, sparks streaming past on every beat.
    fn starfield(&self, p: &egui::Painter, r: Rect, art: Art) {
        self.backdrop(p, r, art, 0.55);
        let c = r.center();
        let far = r.size().length() / 2.0;
        let side = r.width().min(r.height());
        let col = accent_bright();
        for s in &self.stars {
            let d = vec2(s.dir.cos(), s.dir.sin());
            let at = c + d * s.dist * far;
            let size = side * 0.0055 * s.size * (0.5 + 1.6 * s.dist);
            let a = (s.dist * 3.0).min(1.0);
            let shade = shelf::mix(col, Color32::WHITE, s.hue).gamma_multiply(a);
            if theme::aero() {
                theme::bubble(p, at, size * 3.2, a);
            } else {
                let tail = d * size * (3.0 + 9.0 * self.beat);
                p.line_segment([at - tail, at], Stroke::new(size, shade.gamma_multiply(0.45)));
                p.circle_filled(at, size, shade);
            }
        }
        let s = side * (0.40 + 0.05 * self.beat + 0.03 * self.bass);
        let tilt = (self.turn * 0.8).sin() * 0.06;
        for k in 0..3 {
            quad(p, c, s * (1.06 + 0.05 * k as f32), tilt, art.tex, col.gamma_multiply(0.10 + 0.14 * self.beat));
        }
        quad(p, c, s, tilt, art.tex, art.solid.unwrap_or(Color32::WHITE));
    }
}

/// All of a cover but `cut` of its edges.
fn uv(cut: f32) -> Rect {
    Rect::from_min_max(pos2(cut, cut), pos2(1.0 - cut, 1.0 - cut))
}

/// The part of a square cover that fills `r` without stretching, clear of its rounded corners.
fn fill_uv(r: Rect) -> Rect {
    let k = vec2(r.width(), r.height()) / r.width().max(r.height()).max(1.0);
    Rect::from_center_size(pos2(0.5, 0.5), k * 0.965)
}

/// A square turned by `a` with a picture on it.
fn quad(p: &egui::Painter, c: Pos2, side: f32, a: f32, tex: TextureId, col: Color32) {
    let (s, k) = a.sin_cos();
    let h = side / 2.0;
    let mut m = egui::Mesh::with_texture(tex);
    for (x, y) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        m.vertices.push(egui::epaint::Vertex { pos: c + vec2(x * k - y * s, x * s + y * k) * h, uv: pos2(0.5 + x * 0.495, 0.5 + y * 0.495), color: col });
    }
    m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    p.add(Shape::mesh(m));
}

/// The middle of a cover cut out round and turned by `a`.
pub fn disc(p: &egui::Painter, c: Pos2, r: f32, a: f32, art: Art, col: Color32) {
    const N: u32 = 72;
    let col = art.solid.unwrap_or(col);
    let mut m = egui::Mesh::with_texture(art.tex);
    m.vertices.push(egui::epaint::Vertex { pos: c, uv: pos2(0.5, 0.5), color: col });
    for i in 0..N {
        let t = i as f32 / N as f32 * TAU;
        m.vertices.push(egui::epaint::Vertex { pos: c + vec2((t + a).cos(), (t + a).sin()) * r, uv: pos2(0.5 + t.cos() * 0.485, 0.5 + t.sin() * 0.485), color: col });
        m.indices.extend_from_slice(&[0, i + 1, (i + 1) % N + 1]);
    }
    p.add(Shape::mesh(m));
}

impl App {
    /// Something can be heard: a song or the radio.
    pub(super) fn sounding(&self) -> bool {
        self.audio.radio_on() || (self.audio.has_track() && !self.audio.is_paused())
    }

    /// The album whose cover the visualiser uses: the playing one, or the one in front.
    pub(super) fn vis_album(&self) -> Option<usize> {
        let key = self.queue.get(self.qi).filter(|_| self.audio.has_track()).map(album_key);
        key.and_then(|k| self.albums.iter().position(|a| a.key == k)).or_else(|| self.view.get(self.cf_target).copied())
    }

    fn vis_art(&mut self, ctx: &egui::Context, radius: f32) -> Art {
        if self.cfg.radio.on {
            let (tex, soft) = self.station_art(ctx);
            return Art { tex, solid: None, soft: Some(soft), radius };
        }
        let Some(ai) = self.vis_album() else {
            return Art { tex: self.white.id(), solid: Some(accent()), soft: None, radius };
        };
        self.want_cover(ai);
        let (tex, solid) = self.cover_of(ai);
        Art { tex, solid, soft: self.ambient.get(&self.albums[ai].key).map(|t| t.id()), radius }
    }

    pub(super) fn vis_step(&mut self, by: i32) {
        self.cfg.vis_style = (self.cfg.vis_style as i32 + by).rem_euclid(STYLES.len() as i32) as u8;
        self.vis_named = None;
    }

    /// Draws the visualiser over `r` and keeps it moving.
    pub(super) fn vis_paint(&mut self, ui: &Ui, ctx: &egui::Context, r: Rect, radius: f32) {
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        let playing = self.sounding();
        if self.vis.update(&self.audio.eq, playing, dt) {
            // about sixty pictures a second, also on faster screens
            ctx.request_repaint_after(Duration::from_millis(15));
        }
        let art = self.vis_art(ctx, radius);
        self.vis.paint(ui.painter(), r, self.cfg.vis_style, art);
        // the style's name for a moment after changing it
        let now = ctx.input(|i| i.time);
        let since = now - *self.vis_named.get_or_insert(now);
        let a = ((2.2 - since) / 0.6).clamp(0.0, 1.0) as f32;
        if a > 0.0 {
            let name = STYLES[self.cfg.vis_style as usize % STYLES.len()];
            let p = ui.painter();
            let g = p.layout_no_wrap(name.into(), theme::font(14.0), Color32::WHITE.gamma_multiply(a));
            let b = Rect::from_center_size(pos2(r.center().x, r.top() + 26.0), g.size() + vec2(24.0, 10.0));
            p.rect_filled(b, b.height() / 2.0, Color32::from_black_alpha((165.0 * a) as u8));
            p.galley(b.center() - g.size() / 2.0, g, Color32::WHITE);
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }

    /// The visualiser where the covers are otherwise. The wheel, a click on an edge or the arrow
    /// keys go to another style; a double click fills the whole window.
    pub(super) fn vis_view(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let (r, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        self.vis_paint(ui, ctx, r, 14.0);
        ui.painter().rect_stroke(r, if theme::pixel() { 0.0 } else { 14.0 }, theme::edge(), egui::StrokeKind::Inside);
        if resp.hovered() {
            self.vis_wheel(ctx);
            let pos = resp.hover_pos().unwrap_or(r.center());
            for (dir, x) in [(-1.0f32, r.left() + 20.0), (1.0, r.right() - 20.0)] {
                let near = (pos.x - x).abs() < 34.0;
                let c = pos2(x, r.center().y);
                ui.painter().circle_filled(c, 14.0, Color32::from_black_alpha(if near { 170 } else { 90 }));
                chevron(ui.painter(), c + vec2(dir * 3.0, 0.0), dir, 5.0, 2.0, Color32::from_white_alpha(if near { 255 } else { 150 }));
                if near {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
        }
        if resp.double_clicked() {
            self.set_vis_full(ctx, true);
        } else if resp.clicked() {
            let x = resp.interact_pointer_pos().map_or(r.center().x, |p| p.x);
            if x < r.left() + 54.0 {
                self.vis_step(-1);
            } else if x > r.right() - 54.0 {
                self.vis_step(1);
            }
        }
        self.vis_menu(&resp, ctx);
    }

    pub(super) fn vis_wheel(&mut self, ctx: &egui::Context) {
        let d = ctx.input(|i| i.smooth_scroll_delta);
        self.scroll_acc += d.y + d.x;
        if self.scroll_acc.abs() >= 40.0 {
            self.vis_step(if self.scroll_acc < 0.0 { 1 } else { -1 });
            self.scroll_acc = 0.0;
        }
    }

    /// Fills the screen with the visualiser, or goes back to the window.
    pub(super) fn set_vis_full(&mut self, ctx: &egui::Context, on: bool) {
        self.vis_full = on;
        self.vis_named = None;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }

    fn vis_menu(&mut self, resp: &Response, ctx: &egui::Context) {
        resp.context_menu(|ui| {
            for (i, s) in STYLES.iter().enumerate() {
                if ui.selectable_label(self.cfg.vis_style == i as u8, *s).clicked() {
                    self.cfg.vis_style = i as u8;
                    self.vis_named = None;
                    ui.close();
                }
            }
            ui.separator();
            if ui.button(if self.vis_full { "Leave full screen" } else { "Full screen (F11)" }).clicked() {
                self.set_vis_full(ctx, !self.vis_full);
                ui.close();
            }
            if ui.button("Back to the covers").clicked() {
                self.cfg.vis = false;
                if self.vis_full {
                    self.set_vis_full(ctx, false);
                }
                ui.close();
            }
        });
    }

    /// The visualiser over the whole screen: a click plays or pauses, double click, Esc or F11 leaves.
    pub(super) fn vis_full_view(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let r = ui.max_rect();
        let resp = ui.allocate_rect(r, Sense::click());
        self.vis_paint(ui, ctx, r, 0.0);
        self.vis_wheel(ctx);
        let now = ctx.input(|i| i.time);
        if ctx.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_down()) {
            self.vis_moved = now;
        }
        let a = ((2.5 - (now - self.vis_moved)) / 0.5).clamp(0.0, 1.0) as f32;
        if a <= 0.0 {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        } else {
            let (title, sub) = self.now_text();
            let p = ui.painter();
            let y = r.bottom() - 58.0;
            theme::grad(p, Rect::from_min_max(pos2(r.left(), y - 50.0), r.max), Color32::TRANSPARENT, Color32::from_black_alpha((190.0 * a) as u8));
            elided(p, pos2(r.left() + 28.0, y), &title, theme::ts(22.0), Color32::WHITE.gamma_multiply(a), r.width() * 0.6);
            elided(p, pos2(r.left() + 28.0, y + 26.0), &sub, theme::ts(15.0), Color32::from_gray(210).gamma_multiply(a), r.width() * 0.6);
            p.text(pos2(r.right() - 28.0, y + 26.0), Align2::RIGHT_CENTER, "Wheel: another style     Esc: back", theme::font(13.0), Color32::from_gray(190).gamma_multiply(a));
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        if resp.double_clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.set_vis_full(ctx, false);
        } else if resp.clicked() {
            self.vis_moved = now;
        }
        self.vis_menu(&resp, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, amp: f32) -> Arc<eq::EqShared> {
        let s = eq::EqShared::new();
        for i in 0..eq::TAP_LEN {
            s.push_tap(amp * (TAU * hz * i as f32 / 44100.0).sin());
        }
        s
    }

    #[test]
    fn a_tone_moves_its_own_bar() {
        for hz in [60.0f32, 440.0, 3000.0] {
            let s = tone(hz, 0.4);
            let mut v = Vis::default();
            for _ in 0..60 {
                assert!(v.update(&s, true, 1.0 / 60.0));
            }
            let top = (0..BANDS).max_by(|a, b| v.bands[*a].total_cmp(&v.bands[*b])).unwrap();
            let (lo, hi) = (band_freq(top as f32 - 1.0), band_freq(top as f32 + 2.0));
            assert!((lo..hi).contains(&hz), "{hz} Hz showed up at {lo}..{hi}");
            assert!(v.bands[top] > 0.6);
        }
    }

    #[test]
    fn silence_comes_to_rest() {
        let mut v = Vis::default();
        let s = tone(80.0, 0.5);
        for _ in 0..30 {
            v.update(&s, true, 1.0 / 60.0);
        }
        let mut n = 0;
        while v.update(&s, false, 1.0 / 60.0) {
            n += 1;
            assert!(n < 300, "still moving");
        }
        // and quiet noise isn't blown up into a show
        let mut q = Vis::default();
        let hush = tone(500.0, 0.0002);
        for _ in 0..600 {
            q.update(&hush, true, 1.0 / 60.0);
        }
        assert!(q.bands.iter().all(|b| *b < 0.35));
    }
}
