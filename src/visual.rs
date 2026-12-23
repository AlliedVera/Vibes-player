//! The visualiser: the album's cover moving to the music. Every style draws into whatever
//! rectangle it is given, so the tiny window shows the same things as the big one.

use super::*;
use std::f32::consts::{PI, TAU};

pub const STYLES: [&str; 14] =
    ["Record", "Skyline", "Ripples", "Tiles", "Tunnel", "Wave", "Lights", "Stars", "Gallery", "Cube", "Kaleidoscope", "Ridges", "Shatter", "Slices"];

/// The one with covers from all over the library.
const GALLERY: u8 = 8;

/// How often the style can change by itself (`Config::vis_auto`), with the seconds between.
pub const EVERY: [(&str, f32); 5] = [("Off", 0.0), ("Every 15 seconds", 15.0), ("Every 30 seconds", 30.0), ("Every minute", 60.0), ("With every song", 0.0)];
const BY_SONG: u8 = 4;

const BANDS: usize = 48;
const WAVE: usize = 256;
/// ridges on screen, and the seconds between two of them
const ROWS: usize = 22;
const ROW_EVERY: f32 = 0.085;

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
    /// the beat with its jump rounded off, for things that fly apart
    burst: f32,
    /// the bands over the last few seconds, newest first, and how far the next row is
    rows: std::collections::VecDeque<[f32; BANDS]>,
    row_t: f32,
    /// the style on screen, the one it takes over from, and how far that has got
    shown: Option<u8>,
    old: u8,
    fade: f32,
    /// how long this style has been on, what was playing, and the styles still to come round
    since: f32,
    song: String,
    bag: Vec<u8>,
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
            seed: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos() | 1),
            burst: 0.0,
            rows: std::iter::repeat_n([0.0; BANDS], ROWS + 1).collect(),
            row_t: 0.0,
            shown: None,
            old: 0,
            fade: 1.0,
            since: 0.0,
            song: String::new(),
            bag: vec![],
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
        self.burst += (self.beat - self.burst) * (1.0 - (-dt * if self.beat > self.burst { 26.0 } else { 7.0 }).exp());
        self.row_t += dt / ROW_EVERY;
        while self.row_t >= 1.0 {
            self.row_t -= 1.0;
            self.rows.pop_back();
            self.rows.push_front(self.bands);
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

    /// The style to change to by itself, once it is time: on a beat if one comes soon.
    fn next(&mut self, auto: u8, song: &str, playing: bool, now: u8, dt: f32) -> Option<u8> {
        let new_song = self.song != song;
        if new_song {
            self.song = song.to_string();
        }
        if auto == 0 || !playing {
            return None;
        }
        self.since += dt;
        let due = if auto == BY_SONG {
            // not for the first one: that is what was picked
            new_song && self.since > 2.0
        } else {
            let wait = EVERY[auto as usize % EVERY.len()].1;
            self.since >= wait && (self.beat > 0.5 || self.since >= wait + 2.5)
        };
        if !due {
            return None;
        }
        self.since = 0.0;
        // every style comes round once before any comes again
        if self.bag.is_empty() {
            self.bag = (0..STYLES.len() as u8).collect();
            for i in (1..self.bag.len()).rev() {
                let j = (self.rand() * (i + 1) as f32) as usize;
                self.bag.swap(i, j);
            }
        }
        self.bag.retain(|s| *s != now);
        self.bag.pop()
    }

    /// Draws the style, over the last one while it takes over from it.
    fn paint_on(&mut self, p: &egui::Painter, r: Rect, style: u8, art: Art, covers: &[(TextureId, Option<Color32>)], dt: f32) {
        match self.shown {
            Some(s) if s != style => (self.old, self.shown, self.fade, self.since) = (s, Some(style), 0.0, 0.0),
            None => self.shown = Some(style),
            _ => self.fade = (self.fade + dt / 0.7).min(1.0),
        }
        if self.fade < 1.0 {
            self.paint(p, r, self.old, art, covers);
        }
        let mut p = p.clone();
        p.multiply_opacity(self.fade * self.fade * (3.0 - 2.0 * self.fade));
        self.paint(&p, r, style, art, covers);
    }

    pub fn paint(&self, p: &egui::Painter, r: Rect, style: u8, art: Art, covers: &[(TextureId, Option<Color32>)]) {
        let p = &p.with_clip_rect(p.clip_rect().intersect(r));
        match style {
            0 => self.record(p, r, art),
            1 => self.skyline(p, r, art),
            2 => self.ripples(p, r, art),
            3 => self.tiles(p, r, art),
            4 => self.tunnel(p, r, art),
            5 => self.wave(p, r, art),
            6 => self.lights(p, r, art),
            7 => self.starfield(p, r, art),
            GALLERY => self.gallery(p, r, art, covers),
            9 => self.cube(p, r, art),
            10 => self.kaleidoscope(p, r, art),
            11 => self.ridges(p, r, art),
            12 => self.shatter(p, r, art),
            _ => self.slices(p, r, art),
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
                    let hold = (t * PI).sin().max(0.0).powf(0.7);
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

    /// Rows of covers from the library drifting past, each lit by its own part of the sound, with
    /// the one that is playing in front.
    fn gallery(&self, p: &egui::Painter, r: Rect, art: Art, covers: &[(TextureId, Option<Color32>)]) {
        p.rect_filled(r, art.radius, Color32::BLACK);
        let one = [(art.tex, art.solid)];
        let covers = if covers.is_empty() { &one[..] } else { covers };
        let side = r.width().min(r.height());
        let cell = (side * 0.30).max(r.width() / 12.0);
        let tilt = -0.14f32;
        let (sin, cos) = tilt.sin_cos();
        let n_rows = ((r.height() * cos + r.width() * sin.abs()) / cell / 2.0).ceil() as i32;
        let half = ((r.width() * cos + r.height() * sin.abs()) / cell / 2.0).ceil() as i32 + 1;
        for y in -n_rows..=n_rows {
            let way = if y.rem_euclid(2) == 0 { 1.0 } else { -1.0 };
            let along = way * self.turn * 0.32 + y as f32 * 0.37;
            let first = along.floor() as i32;
            for x in -half..=half {
                // a cover keeps its number while it drifts across
                let k = x - first;
                let at = vec2(x as f32 + along - first as f32, y as f32) * cell;
                let c = r.center() + vec2(at.x * cos - at.y * sin, at.x * sin + at.y * cos);
                let pick = (k * 5 + y * 7).rem_euclid(covers.len() as i32) as usize;
                let (tex, solid) = covers[pick];
                let v = self.at(((k * 13 + y * 29).rem_euclid(BANDS as i32)) as f32 / BANDS as f32 * 0.9);
                let light = 0.20 + 0.62 * v + 0.10 * self.beat;
                let col = solid.unwrap_or(Color32::WHITE).gamma_multiply(light.min(1.0)).to_opaque();
                quad(p, c, cell * (0.86 + 0.12 * v), tilt, tex, col);
            }
        }
        let s = side * (0.42 + 0.035 * self.beat + 0.02 * self.bass);
        let m = Rect::from_center_size(r.center(), Vec2::splat(s));
        p.add(egui::epaint::RectShape::filled(m.expand(side * 0.03), side * 0.05, Color32::from_black_alpha(190)).with_blur_width(side * 0.09));
        for k in 1..=3 {
            quad(p, r.center(), s * (1.0 + 0.035 * k as f32), 0.0, art.tex, accent_bright().gamma_multiply(0.10 + 0.22 * self.beat));
        }
        quad(p, r.center(), s, 0.0, art.tex, art.solid.unwrap_or(Color32::WHITE));
    }

    /// The cover on every side of a turning block, over a ring of light.
    fn cube(&self, p: &egui::Painter, r: Rect, art: Art) {
        self.backdrop(p, r, art, 0.75);
        let side = r.width().min(r.height());
        let c = r.center() - vec2(0.0, side * 0.03);
        let col = accent_bright();
        // the ring lies flat under it, the bass at the front
        let ring = r.center() + vec2(0.0, side * 0.27);
        const N: usize = 56;
        for i in 0..N {
            let a = i as f32 / N as f32 * TAU;
            let v = self.at((a.sin() * -0.5 + 0.5) * 0.9);
            let foot = ring + vec2(a.cos() * side * 0.43, a.sin() * side * 0.125);
            let near = 0.55 + 0.45 * a.sin();
            p.line_segment([foot, foot - vec2(0.0, side * (0.006 + 0.13 * v))], Stroke::new((side * 0.009 * (0.6 + 0.6 * near)).max(1.2), shelf::mix(col, Color32::WHITE, v * 0.4).gamma_multiply(0.35 + 0.65 * near)));
        }
        let (ay, ax) = (self.turn * 0.8, 0.42 + (self.turn * 0.37).sin() * 0.22);
        let size = side * (0.215 + 0.022 * self.burst + 0.012 * self.bass);
        let (sy, cy) = ay.sin_cos();
        let (sx, cx) = ax.sin_cos();
        let turned = |v: [f32; 3]| -> [f32; 3] {
            let (x, z) = (v[0] * cy + v[2] * sy, v[2] * cy - v[0] * sy);
            [x, v[1] * cx - z * sx, v[1] * sx + z * cx]
        };
        // the eye is four half-sides away
        const EYE: f32 = 4.6;
        let place = |v: [f32; 3]| {
            let [x, y, z] = turned(v);
            c + vec2(x, y) * size * EYE / (EYE - z)
        };
        // each side: where its middle is, and the ways across and down it
        const SIDES: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
            ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
            ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ];
        let tone = art.solid.unwrap_or(Color32::WHITE);
        for (mid, across, down) in SIDES {
            let n = turned(mid);
            // facing away, seen from where the eye is
            if n[2] * EYE <= 1.0 {
                continue;
            }
            let light = (0.36 + 0.60 * n[2].max(0.0) - 0.16 * n[1] + 0.12 * self.beat).clamp(0.0, 1.0);
            grid(p, 8, art.tex, uv(0.018), tone.gamma_multiply(light).to_opaque(), |u, v| {
                let (a, b) = (u * 2.0 - 1.0, v * 2.0 - 1.0);
                place(std::array::from_fn(|i| mid[i] + across[i] * a + down[i] * b))
            });
        }
    }

    /// A piece of the cover between mirrors.
    fn kaleidoscope(&self, p: &egui::Painter, r: Rect, art: Art) {
        // shows where the cover's rounded corners meet
        self.backdrop(p, r, art, 1.5);
        const WEDGES: usize = 12;
        const RINGS: usize = 24;
        const STEPS: usize = 5;
        let far = r.size().length() / 2.0;
        let t = self.turn;
        // the piece wanders over the cover and turns
        let from = vec2(0.5 + 0.30 * (t * 0.31).cos(), 0.5 + 0.30 * (t * 0.43).sin());
        let tone = art.solid.unwrap_or(Color32::WHITE);
        let slice = TAU / WEDGES as f32;
        let mut m = egui::Mesh::with_texture(art.tex);
        for w in 0..WEDGES {
            let base = m.vertices.len() as u32;
            for k in 0..=RINGS {
                let d = k as f32 / RINGS as f32;
                // rings of light run outwards with the bass, and it breathes
                let glow = self.ago(d * 0.5);
                // past the cover's edge it goes on mirrored
                let reach = 1.35 * d * (1.0 - 0.14 * glow);
                for s in 0..=STEPS {
                    let f = s as f32 / STEPS as f32;
                    let a = (w as f32 + f) * slice + t * 0.12;
                    let mirrored = if w % 2 == 0 { f } else { 1.0 - f };
                    let ta = mirrored * slice + t * 0.21;
                    let light = (0.50 + 0.40 * glow + 0.30 * self.at(d * 0.8) + 0.12 * self.beat) * (1.0 - 0.35 * d);
                    m.vertices.push(egui::epaint::Vertex {
                        pos: r.center() + vec2(a.cos(), a.sin()) * d * far * 1.02,
                        uv: (from + vec2(ta.cos(), ta.sin()) * reach).to_pos2(),
                        color: bright(tone, light),
                    });
                    if k > 0 && s > 0 {
                        let i = base + (k * (STEPS + 1) + s) as u32;
                        let up = i - (STEPS as u32 + 1);
                        m.indices.extend_from_slice(&[up - 1, up, i, up - 1, i, i - 1]);
                    }
                }
            }
        }
        p.add(Shape::mesh(m));
    }

    /// The last seconds of the music as a range of hills, the cover printed over them.
    fn ridges(&self, p: &egui::Painter, r: Rect, art: Art) {
        self.backdrop(p, r, art, 0.35);
        const N: usize = 64;
        let col = accent_bright();
        let tone = art.solid.unwrap_or(Color32::WHITE);
        let (top, bottom) = (r.top() + r.height() * 0.30, r.bottom() + r.height() * 0.02);
        // from the farthest to the nearest, which hides what is behind it
        for k in (0..ROWS).rev() {
            let t = 1.0 - ((k as f32 + self.row_t) / ROWS as f32).min(1.0);
            let y = egui::lerp(top..=bottom, t * t * 0.55 + t * 0.45);
            let wide = r.width() * (0.56 + 0.50 * t);
            let tall = r.height() * (0.10 + 0.20 * t);
            let row = &self.rows[k];
            // rises out of the one before it, so nothing jumps at the front
            let rise = if k == 0 { self.row_t } else { 1.0 };
            let seen = (t * 5.0).min(1.0);
            let mut m = egui::Mesh::with_texture(art.tex);
            let mut line = Vec::with_capacity(N + 1);
            for i in 0..=N {
                let f = i as f32 / N as f32;
                // the bass in the middle, the treble at both ends
                let x = (2.0 * f - 1.0).abs() * (BANDS - 1) as f32 * 0.92;
                let b = x as usize;
                let v = row[b] + (row[(b + 1).min(BANDS - 1)] - row[b]) * x.fract();
                let h = v * tall * rise * (f * PI).sin().max(0.0).powf(0.55);
                let at = pos2(r.center().x + (f - 0.5) * wide, y - h);
                line.push(at);
                let light = (0.10 + 0.62 * t) * (0.55 + 0.45 * v);
                let shade = bright(tone, light).gamma_multiply(seen);
                let v0 = 0.04 + 0.86 * t;
                let i = m.vertices.len() as u32;
                m.vertices.push(egui::epaint::Vertex { pos: at, uv: pos2(0.03 + 0.94 * f, (v0 - 0.10 * v).max(0.02)), color: shade });
                m.vertices.push(egui::epaint::Vertex { pos: pos2(at.x, y + r.height() * 0.10), uv: pos2(0.03 + 0.94 * f, (v0 + 0.06).min(0.98)), color: bright(tone, light * 0.35).gamma_multiply(seen) });
                if i > 0 {
                    m.indices.extend_from_slice(&[i - 2, i - 1, i, i - 1, i + 1, i]);
                }
            }
            p.add(Shape::mesh(m));
            p.add(Shape::line(line, Stroke::new((r.height() * 0.004 * (0.4 + t)).max(1.0), shelf::mix(col, Color32::WHITE, 0.25 * t).gamma_multiply(seen * (0.25 + 0.75 * t)))));
        }
    }

    /// The cover breaking into splinters on every beat and coming together again.
    fn shatter(&self, p: &egui::Painter, r: Rect, art: Art) {
        self.backdrop(p, r, art, 0.6);
        const N: usize = 7;
        let side = r.width().min(r.height()) * 0.60;
        let mid = N as f32 / 2.0;
        // corners of the splinters, moved off their grid the same way every time
        let noise = |x: usize, y: usize, k: u32| {
            let h = (x as u32).wrapping_mul(374_761_393).wrapping_add((y as u32).wrapping_mul(668_265_263)).wrapping_add(k.wrapping_mul(2_147_483_647));
            let h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
            ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0 * 2.0 - 1.0
        };
        let corner = |x: usize, y: usize| {
            let inside = |v: usize| if v == 0 || v == N { 0.0 } else { 0.34 };
            vec2(x as f32 + noise(x, y, 1) * inside(x), y as f32 + noise(x, y, 2) * inside(y))
        };
        let tone = art.solid.unwrap_or(Color32::WHITE);
        let mut m = egui::Mesh::with_texture(art.tex);
        for y in 0..N {
            for x in 0..N {
                let q = [corner(x, y), corner(x + 1, y), corner(x + 1, y + 1), corner(x, y + 1)];
                for (half, tri) in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]].into_iter().enumerate() {
                    let c = (tri[0] + tri[1] + tri[2]) / 3.0;
                    let k = 3 + half as u32 * 4;
                    let out = c - Vec2::splat(mid);
                    let v = self.at((out.length() / mid * 0.6).min(1.0));
                    let far = self.burst * (0.55 + 0.45 * noise(x, y, k)) + v * 0.10;
                    let fly = (out / mid * 1.5 + vec2(noise(x, y, k + 1), noise(x, y, k + 2)) * 0.9) * far;
                    let (s, co) = (noise(x, y, k + 3) * far * 1.5).sin_cos();
                    let light = 0.62 + 0.30 * v + 0.35 * far * noise(x, y, k).abs();
                    let i = m.vertices.len() as u32;
                    for q in tri {
                        let d = (q - c) * (1.0 - 0.12 * far);
                        let at = c + fly + vec2(d.x * co - d.y * s, d.x * s + d.y * co) - Vec2::splat(mid);
                        m.vertices.push(egui::epaint::Vertex { pos: r.center() + at * side / N as f32, uv: pos2(0.02 + 0.96 * q.x / N as f32, 0.02 + 0.96 * q.y / N as f32), color: bright(tone, light) });
                    }
                    m.indices.extend_from_slice(&[i, i + 1, i + 2]);
                }
            }
        }
        p.add(Shape::mesh(m));
    }

    /// The cover in strips pulled sideways by the sound, its colours coming apart.
    fn slices(&self, p: &egui::Painter, r: Rect, art: Art) {
        self.backdrop(p, r, art, 0.45);
        const N: usize = 34;
        let side = r.width().min(r.height()) * 0.74;
        let c = Rect::from_center_size(r.center(), Vec2::splat(side));
        let tone = art.solid.unwrap_or(Color32::WHITE);
        // light adds up: the three tints together are the cover again where they meet
        let add = |c: [f32; 3], k: f32| {
            let f = |v: u8, w: f32| (v as f32 * w * k).min(255.0) as u8;
            Color32::from_rgba_premultiplied(f(tone.r(), c[0]), f(tone.g(), c[1]), f(tone.b(), c[2]), 0)
        };
        p.rect_filled(c, 0.0, Color32::from_black_alpha(150));
        let h = side / N as f32;
        for (tint, way) in [([1.0, 0.0, 0.0], 1.0f32), ([0.0, 1.0, 0.0], 0.0), ([0.0, 0.0, 1.0], -1.0)] {
            let mut m = egui::Mesh::with_texture(art.tex);
            for i in 0..N {
                let t = i as f32 / N as f32;
                let v = self.at(1.0 - t);
                let pull = (self.turn * 2.6 + i as f32 * 1.9).sin() * v * v * 0.17;
                let apart = way * (0.004 + 0.022 * self.burst + 0.03 * v * v);
                let row = Rect::from_min_size(pos2(c.left() + (pull + apart) * side, c.top() + i as f32 * h), vec2(side, h * 0.93));
                m.add_rect_with_uv(row, Rect::from_min_max(pos2(0.02, 0.02 + 0.96 * t), pos2(0.98, 0.02 + 0.96 * (t + 0.93 / N as f32))), add(tint, 0.72 + 0.40 * v));
            }
            p.add(Shape::mesh(m));
        }
    }
}

/// A colour with its light multiplied by `k`, still solid.
fn bright(c: Color32, k: f32) -> Color32 {
    let f = |v: u8| (v as f32 * k).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// A picture over a patch that `at` places on screen (across and down, 0 to 1), in `n` by `n`
/// pieces so perspective stays close to right.
fn grid(p: &egui::Painter, n: usize, tex: TextureId, uv: Rect, col: Color32, at: impl Fn(f32, f32) -> Pos2) {
    let mut m = egui::Mesh::with_texture(tex);
    for y in 0..=n {
        for x in 0..=n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            m.vertices.push(egui::epaint::Vertex { pos: at(u, v), uv: uv.lerp_inside(vec2(u, v)), color: col });
            if x > 0 && y > 0 {
                let i = (y * (n + 1) + x) as u32;
                let up = i - (n as u32 + 1);
                m.indices.extend_from_slice(&[up - 1, up, i, up - 1, i, i - 1]);
            }
        }
    }
    p.add(Shape::mesh(m));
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

    /// Covers from all over the library, the same ones for as long as it doesn't change.
    fn vis_covers(&mut self) -> Vec<(TextureId, Option<Color32>)> {
        const MOST: usize = 24;
        let n = self.view.len();
        let pick: Vec<usize> = (0..n.min(MOST)).map(|i| self.view[i * n / n.min(MOST)]).collect();
        for &ai in &pick {
            self.want_cover(ai);
        }
        pick.into_iter().map(|ai| self.cover_of(ai)).collect()
    }

    /// Draws the visualiser over `r` and keeps it moving.
    pub(super) fn vis_paint(&mut self, ui: &Ui, ctx: &egui::Context, r: Rect, radius: f32) {
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        let playing = self.sounding();
        if self.vis.update(&self.audio.eq, playing, dt) {
            // about sixty pictures a second, also on faster screens
            ctx.request_repaint_after(Duration::from_millis(15));
        }
        self.cfg.vis_style %= STYLES.len() as u8;
        let song = if self.cfg.radio.on { self.now_text().1 } else { self.queue.get(self.qi).map(|t| t.path.to_string_lossy().into_owned()).unwrap_or_default() };
        if let Some(s) = self.vis.next(self.cfg.vis_auto, &song, playing, self.cfg.vis_style, dt) {
            self.cfg.vis_style = s;
            // no name over the picture when nobody asked for it
            self.vis_named.get_or_insert(-10.0);
        }
        let art = self.vis_art(ctx, radius);
        let style = self.cfg.vis_style;
        let covers = if style == GALLERY || (self.vis.old == GALLERY && self.vis.fade < 1.0) { self.vis_covers() } else { vec![] };
        self.vis.paint_on(ui.painter(), r, style, art, &covers, dt);
        if self.vis.fade < 1.0 {
            ctx.request_repaint();
        }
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
        // some styles go right into the corners
        let square = theme::pixel() || matches!(self.cfg.vis_style, 2 | 4 | GALLERY | 10);
        ui.painter().rect_stroke(r, if square { 0.0 } else { 14.0 }, theme::edge(), egui::StrokeKind::Inside);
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
        self.vis_gear(ui, r, resp.contains_pointer());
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

    /// The button in the top right corner with the visualiser's options, there while the pointer is.
    fn vis_gear(&mut self, ui: &mut Ui, r: Rect, near: bool) {
        let b = Rect::from_min_size(pos2(r.right() - 42.0, r.top() + 8.0), vec2(34.0, 28.0));
        let id = ui.id().with("vis_gear_open");
        let was = ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
        if !near && !was {
            return;
        }
        let ctx = ui.ctx().clone();
        let g = icon_button_at(ui, b, Icon::Gear, None, "vis_gear").on_hover_text("Style, and changing it by itself");
        let open = egui::Popup::menu(&g).show(|ui| self.vis_options(ui, &ctx)).is_some();
        ui.data_mut(|d| d.insert_temp(id, open));
    }

    /// The styles, and whether they change by themselves.
    pub(super) fn vis_styles(&mut self, ui: &mut Ui) {
        let room = ui.ctx().content_rect().height() - 40.0;
        egui::ScrollArea::vertical().max_height(room.max(80.0)).show(ui, |ui| {
            ui.menu_button("Auto", |ui| {
                for (i, (name, _)) in EVERY.iter().enumerate() {
                    if ui.selectable_label(self.cfg.vis_auto == i as u8, *name).clicked() {
                        self.cfg.vis_auto = i as u8;
                        self.vis.since = 0.0;
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text("Change to another style by itself");
            ui.separator();
            egui::Grid::new("vis_styles").num_columns(2).spacing([6.0, 2.0]).show(ui, |ui| {
                for (i, s) in STYLES.iter().enumerate() {
                    if ui.selectable_label(self.cfg.vis_style == i as u8, *s).clicked() {
                        self.cfg.vis_style = i as u8;
                        // someone who picks one wants to see it
                        self.cfg.vis_auto = 0;
                        self.vis_named = None;
                        ui.close();
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        });
    }

    fn vis_menu(&mut self, resp: &Response, ctx: &egui::Context) {
        resp.context_menu(|ui| self.vis_options(ui, ctx));
    }

    fn vis_options(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.vis_styles(ui);
        ui.separator();
        if ui.button(if self.vis_full { "Leave full screen".to_string() } else { format!("Full screen ({FULL_KEY})") }).clicked() {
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
        self.vis_gear(ui, r.shrink(12.0), a > 0.0);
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
    fn auto_goes_round_all_the_styles() {
        let mut v = Vis::default();
        let (mut now, mut seen) = (3u8, vec![]);
        for _ in 0..(18 * 40 * STYLES.len()) {
            if let Some(s) = v.next(1, "a", true, now, 1.0 / 40.0) {
                assert_ne!(s, now);
                now = s;
                seen.push(s);
            }
        }
        let first: std::collections::HashSet<u8> = seen.iter().take(STYLES.len() - 1).copied().collect();
        assert_eq!(first.len(), STYLES.len() - 1, "{seen:?}");
        // off, or paused: it stays
        assert!((0..4000).all(|_| v.next(0, "a", true, 1, 0.1).is_none() && v.next(1, "a", false, 1, 0.1).is_none()));
        // with every song: only when it changes
        let mut v = Vis::default();
        assert!((0..100).all(|_| v.next(BY_SONG, "a", true, 1, 0.1).is_none()));
        assert!(v.next(BY_SONG, "b", true, 1, 0.1).is_some());
        assert!(v.next(BY_SONG, "b", true, 1, 0.1).is_none());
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
