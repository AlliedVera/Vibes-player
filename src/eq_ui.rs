//! Equaliser page: a response graph with 12 points that can be dragged in gain and frequency.

use super::*;
use eq::{Curve, BANDS, FREQS, MAX_DB, MAX_FREQ, MIN_FREQ, MIN_RATIO};

const PRESETS: [(&str, [f32; BANDS]); 6] = [
    ("Bass boost", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Treble boost", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
    ("Vocal", [-2.0, -2.0, -1.0, 0.0, 2.0, 3.0, 3.0, 2.0, 1.0, 0.0, -1.0, -2.0]),
    ("Loudness", [5.0, 4.0, 2.0, 0.0, -1.0, -1.0, 0.0, 0.0, 1.0, 3.0, 4.0, 5.0]),
    ("Rock", [4.0, 3.0, 2.0, 0.0, -1.0, -1.0, 1.0, 2.0, 3.0, 3.0, 3.0, 3.0]),
    ("Acoustic", [3.0, 3.0, 2.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 2.0, 1.0, 0.0]),
];

pub struct EqDrag {
    band: usize,
    from: Pos2,
    freq: f32,
    gain: f32,
    /// sideways movement only starts after a small threshold, so up/down drags stay on their frequency
    sideways: bool,
}

fn track_key(t: &Track) -> String {
    t.path.to_string_lossy().to_string()
}

fn freq_text(f: f32) -> String {
    if f >= 1000.0 { format!("{:.1} kHz", f / 1000.0) } else { format!("{f:.0} Hz") }
}

/// Song profile beats album profile beats the default curve.
pub fn profile_for(cfg: &Config, t: &Track) -> (Curve, &'static str) {
    if let Some(c) = cfg.eq2_tracks.get(&track_key(t)) {
        (*c, "song")
    } else if let Some(c) = cfg.eq2_albums.get(&album_key(t)) {
        (*c, "album")
    } else {
        (cfg.eq2_default, "default")
    }
}

/// A radio station's own profile, or the default curve. Stations go by their address, which is the
/// same in the directory and among the ones that come with Vibes.
fn station_profile(cfg: &Config, s: Option<&radio::Station>) -> (Curve, &'static str) {
    match s.and_then(|s| cfg.eq2_stations.get(&s.url)) {
        Some(c) => (*c, "station"),
        None => (cfg.eq2_default, "default"),
    }
}

impl App {
    pub(super) fn apply_eq(&mut self) {
        self.audio.eq.set(&self.eq, self.cfg.eq_on);
    }

    pub(super) fn load_eq_for(&mut self, t: &Track) {
        self.eq = profile_for(&self.cfg, t).0;
        self.eq_drag = None;
        self.radio.eq_for = None;
        self.apply_eq();
    }

    /// The curve saved for a station, when it is tuned in to. Coming back to the same one (after a
    /// pause, say) leaves a curve that is still being worked on alone.
    pub(super) fn load_eq_station(&mut self, s: &radio::Station) {
        if self.radio.eq_for.as_ref().is_some_and(|x| x.url == s.url) {
            return;
        }
        self.eq = station_profile(&self.cfg, Some(s)).0;
        self.eq_drag = None;
        self.radio.eq_for = Some(s.clone());
        self.apply_eq();
    }

    pub(super) fn eq_panel(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let target = self.queue.get(self.qi).filter(|_| self.audio.has_track() && !self.cfg.radio.on).cloned();
        let station = self.radio.eq_for.clone().filter(|_| self.cfg.radio.on);
        let (saved, src) = match &target {
            Some(t) => profile_for(&self.cfg, t),
            None if self.cfg.radio.on => station_profile(&self.cfg, station.as_ref()),
            None => (self.cfg.eq2_default, "default"),
        };
        let before = (self.eq, self.cfg.eq_on);

        // header
        ui.horizontal(|ui| {
            let on = self.cfg.eq_on;
            if glass_button(ui, if on { "On" } else { "Off" }, on).on_hover_text("Turn the equalizer on or off").clicked() {
                self.cfg.eq_on = !on;
            }
            let pre = glass_button(ui, "Presets", false);
            egui::Popup::menu(&pre).show(|ui| {
                for (name, g) in PRESETS {
                    if ui.button(name).clicked() {
                        self.eq = Curve { f: FREQS, g };
                        ui.close();
                    }
                }
            });
            if glass_button(ui, "Flat", false).on_hover_text("Reset every point").clicked() {
                self.eq = Curve::default();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Icon::Close, false, false).on_hover_text("Back to album art (Esc)").clicked() {
                    self.eq_open = false;
                }
            });
        });

        // which profile is in use
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
        let mut right = r.right();
        if self.eq != saved {
            right = ui
                .painter()
                .text(pos2(right - 2.0, r.center().y), Align2::RIGHT_CENTER, "Not saved", theme::font(12.5), accent_bright())
                .left();
        }
        let which = match (&target, src) {
            (None, _) if self.cfg.radio.on => match &station {
                Some(s) if src == "station" => format!("Station profile: {}", s.name),
                Some(s) => format!("Default curve: {}", s.name),
                None => "Radio, default curve".to_string(),
            },
            (None, _) => "Nothing playing, default curve".to_string(),
            (Some(t), "song") => format!("Song profile: {}", t.title),
            (Some(t), "album") => format!("Album profile: {}", t.album),
            (Some(t), _) => format!("Default curve: {}", t.title),
        };
        elided(ui.painter(), pos2(r.left() + 2.0, r.center().y), &which, theme::ts(12.5), dim(), right - r.left() - 12.0);

        let h = (ui.available_height() - 28.0 - ui.spacing().item_spacing.y).max(60.0);
        self.eq_graph(ui, ctx, h);

        // footer
        let has_song = target.as_ref().is_some_and(|t| self.cfg.eq2_tracks.contains_key(&track_key(t)));
        let has_album = target.as_ref().is_some_and(|t| self.cfg.eq2_albums.contains_key(&album_key(t)));
        let has_station = station.as_ref().is_some_and(|s| self.cfg.eq2_stations.contains_key(&s.url));
        let radio = self.cfg.radio.on;
        let mut removed = false;
        ui.horizontal(|ui| {
            if radio {
                ui.add_enabled_ui(station.is_some(), |ui| {
                    let b = glass_button(ui, if theme::pixel() { "Station" } else { "Save for station" }, false);
                    if b.on_hover_text("Use this curve whenever this station is on").on_disabled_hover_text("Tune in to a station first").clicked() {
                        if let Some(s) = &station {
                            self.cfg.eq2_stations.insert(s.url.clone(), self.eq);
                        }
                    }
                });
            } else {
                ui.add_enabled_ui(target.is_some(), |ui| {
                    let hint = "Play a song first";
                    // the pixel letters are wider
                    let (song, album) = if theme::pixel() { ("Song", "Album") } else { ("Save for song", "Save for album") };
                    if glass_button(ui, song, false).on_hover_text("Save the curve for this song").on_disabled_hover_text(hint).clicked() {
                        if let Some(t) = &target {
                            self.cfg.eq2_tracks.insert(track_key(t), self.eq);
                        }
                    }
                    let tip = if has_song { "This song keeps its own profile, which wins over the album's" } else { "Use this curve for every song on the album" };
                    if glass_button(ui, album, false).on_hover_text(tip).on_disabled_hover_text(hint).clicked() {
                        if let Some(t) = &target {
                            self.cfg.eq2_albums.insert(album_key(t), self.eq);
                        }
                    }
                });
            }
            let more = glass_button(ui, "...", false).on_hover_text("More");
            egui::Popup::menu(&more).show(|ui| {
                if ui.button("Save as default for everything").clicked() {
                    self.cfg.eq2_default = self.eq;
                    ui.close();
                }
                if radio {
                    if ui.add_enabled(has_station, egui::Button::new("Remove station profile")).clicked() {
                        if let Some(s) = &station {
                            self.cfg.eq2_stations.remove(&s.url);
                        }
                        removed = true;
                        ui.close();
                    }
                    return;
                }
                if ui.add_enabled(has_song, egui::Button::new("Remove song profile")).clicked() {
                    if let Some(t) = &target {
                        self.cfg.eq2_tracks.remove(&track_key(t));
                    }
                    removed = true;
                    ui.close();
                }
                if ui.add_enabled(has_album, egui::Button::new("Remove album profile")).clicked() {
                    if let Some(t) = &target {
                        self.cfg.eq2_albums.remove(&album_key(t));
                    }
                    removed = true;
                    ui.close();
                }
            });
        });
        if removed {
            self.eq = match &target {
                Some(t) => profile_for(&self.cfg, t).0,
                None => station_profile(&self.cfg, station.as_ref()).0,
            };
        }
        if before != (self.eq, self.cfg.eq_on) {
            self.apply_eq();
        }
        if !self.eq_open || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.eq_open = false;
            self.eq_drag = None;
        }
    }

    fn eq_graph(&mut self, ui: &mut Ui, ctx: &egui::Context, height: f32) {
        const TOP_DB: f32 = MAX_DB + 2.5;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
        let plot = Rect::from_min_max(rect.min + vec2(12.0, 4.0), rect.max - vec2(12.0, 18.0));
        let span = (MAX_FREQ / MIN_FREQ).ln();
        let x_of = |f: f32| plot.left() + (f / MIN_FREQ).ln() / span * plot.width();
        let f_of = |x: f32| MIN_FREQ * ((x - plot.left()) / plot.width() * span).exp();
        let y_of = |g: f32| plot.center().y - g / TOP_DB * plot.height() / 2.0;

        // --- input
        let curve = self.eq;
        let nearest = |p: Pos2| {
            (0..BANDS)
                .map(|i| (i, p.distance(pos2(x_of(curve.f[i]), y_of(curve.g[i])))))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .filter(|(_, d)| *d < 24.0)
                .map(|(i, _)| i)
        };
        let limits = |i: usize| {
            let lo = if i == 0 { MIN_FREQ } else { curve.f[i - 1] * MIN_RATIO };
            let hi = if i + 1 == BANDS { MAX_FREQ } else { curve.f[i + 1] / MIN_RATIO };
            (lo, hi)
        };
        if resp.drag_started() {
            self.eq_drag = ctx.input(|i| i.pointer.press_origin()).and_then(|from| {
                nearest(from).map(|band| EqDrag { band, from, freq: curve.f[band], gain: curve.g[band], sideways: false })
            });
        }
        if !resp.dragged() && !resp.drag_stopped() {
            self.eq_drag = None;
        }
        if let (Some(d), Some(p)) = (self.eq_drag.as_mut(), resp.interact_pointer_pos()) {
            if !d.sideways && (p.x - d.from.x).abs() > 8.0 {
                d.sideways = true;
                d.from.x += 8.0 * (p.x - d.from.x).signum();
            }
            let g = d.gain - (p.y - d.from.y) * 2.0 * TOP_DB / plot.height();
            let g = (g.clamp(-MAX_DB, MAX_DB) * 10.0).round() / 10.0;
            self.eq.g[d.band] = if g.abs() < 0.35 { 0.0 } else { g };
            if d.sideways {
                let (lo, hi) = limits(d.band);
                self.eq.f[d.band] = f_of(x_of(d.freq) + p.x - d.from.x).max(lo).min(hi);
            }
        }
        let hover = resp.hover_pos().and_then(nearest);
        if resp.double_clicked() {
            if let Some(i) = hover {
                let (lo, hi) = limits(i);
                self.eq.g[i] = 0.0;
                self.eq.f[i] = FREQS[i].max(lo).min(hi);
            }
        }
        let active = self.eq_drag.as_ref().map(|d| d.band).or(hover);
        if self.eq_drag.is_some() || hover.is_some() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        // --- grid
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 12.0, Color32::from_black_alpha(70));
        let small = theme::font(11.0);
        for g in [-12.0f32, -6.0, 0.0, 6.0, 12.0] {
            let y = y_of(g);
            let a = if g == 0.0 { 60 } else { 20 };
            p.line_segment([pos2(rect.left() + 1.0, y), pos2(rect.right() - 1.0, y)], Stroke::new(1.0, Color32::from_white_alpha(a)));
            if plot.height() > 90.0 && g != 0.0 {
                p.text(pos2(rect.left() + 4.0, y - 1.0), Align2::LEFT_BOTTOM, format!("{g:+.0}"), small.clone(), Color32::from_white_alpha(90));
            }
        }
        for (f, label) in
            [(50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (5000.0, "5k"), (10000.0, "10k")]
        {
            let x = x_of(f);
            p.line_segment([pos2(x, rect.top() + 1.0), pos2(x, plot.bottom())], Stroke::new(1.0, Color32::from_white_alpha(14)));
            p.text(pos2(x, rect.bottom() - 9.0), Align2::CENTER_CENTER, label, small.clone(), dim());
        }

        // --- the real response of the filters, over what is playing right now
        let on = self.cfg.eq_on;
        let col = if on { accent_bright() } else { Color32::from_gray(130) };
        let d = eq::design(&self.eq, 48000.0);
        let playing = self.sounding();
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        if self.spectrum.update(&self.audio.eq, playing, dt) {
            ctx.request_repaint_after(Duration::from_millis(25));
        }
        // faint = the song as recorded, solid = what is left of it after the equaliser
        let level = |db: f32| plot.bottom() - ((db + 75.0) / 65.0).clamp(0.0, 1.0) * plot.height();
        let mut raw = egui::Mesh::default();
        let mut out = egui::Mesh::default();
        let mut edge = vec![];
        for (k, &db) in self.spectrum.db.iter().enumerate() {
            let f = spectrum::bar_freq(k as f32);
            let gain = if on { d.db_at(f as f64) as f32 } else { 0.0 };
            let x = x_of(f);
            let (y_raw, y_out) = (level(db), level(db + gain));
            edge.push(pos2(x, y_raw));
            for (m, y, a) in [(&mut raw, y_raw, 22), (&mut out, y_out, 62)] {
                let i = m.vertices.len() as u32;
                m.colored_vertex(pos2(x, y), Color32::from_white_alpha(a));
                m.colored_vertex(pos2(x, plot.bottom()), Color32::from_white_alpha(a / 2));
                if k > 0 {
                    m.add_triangle(i - 2, i - 1, i);
                    m.add_triangle(i - 1, i + 1, i);
                }
            }
        }
        p.add(Shape::mesh(raw));
        p.add(Shape::mesh(out));
        p.add(Shape::line(edge, Stroke::new(1.0, Color32::from_white_alpha(70))));
        let n = (plot.width() / 2.0).max(2.0) as usize;
        let y0 = y_of(0.0);
        let mut line = Vec::with_capacity(n + 1);
        let mut fill = egui::Mesh::default();
        for k in 0..=n {
            let x = plot.left() + plot.width() * k as f32 / n as f32;
            let y = y_of(d.db_at(f_of(x) as f64) as f32);
            line.push(pos2(x, y));
            let strength = ((y - y0).abs() / (plot.height() * 0.5)).min(1.0);
            let i = fill.vertices.len() as u32;
            fill.colored_vertex(pos2(x, y), col.gamma_multiply(0.12 + 0.4 * strength));
            fill.colored_vertex(pos2(x, y0), col.gamma_multiply(0.05));
            if k > 0 {
                fill.add_triangle(i - 2, i - 1, i);
                fill.add_triangle(i - 1, i + 1, i);
            }
        }
        let pc = ui.painter_at(Rect::from_min_max(rect.min, pos2(rect.right(), plot.bottom())));
        pc.add(Shape::mesh(fill));
        pc.add(Shape::line(line, Stroke::new(2.0, col)));

        // --- points
        for i in 0..BANDS {
            let c = pos2(x_of(self.eq.f[i]), y_of(self.eq.g[i]));
            let hot = active == Some(i);
            if hot {
                p.circle_filled(c, 11.0, col.gamma_multiply(0.35));
            }
            p.circle_filled(c, if hot { 6.0 } else { 4.5 }, Color32::WHITE);
            p.circle_stroke(c, if hot { 6.0 } else { 4.5 }, Stroke::new(1.5, col));
        }
        if let Some(i) = active {
            let c = pos2(x_of(self.eq.f[i]), y_of(self.eq.g[i]));
            let text = format!("{}  {:+.1} dB", freq_text(self.eq.f[i]), self.eq.g[i]);
            let g = p.layout_no_wrap(text, theme::font(12.5), Color32::WHITE);
            let size = g.size() + vec2(14.0, 6.0);
            let x = (c.x - size.x / 2.0).max(rect.left() + 3.0).min(rect.right() - size.x - 3.0);
            // above the point, or below it when there is no room
            let y = if c.y - 16.0 - size.y > rect.top() { c.y - 16.0 - size.y } else { c.y + 16.0 };
            let b = Rect::from_min_size(pos2(x, y), size);
            p.rect_filled(b, 9.0, theme::dialog());
            p.rect_stroke(b, 9.0, theme::edge(), egui::StrokeKind::Inside);
            p.galley(b.min + vec2(7.0, 3.0), g, Color32::WHITE);
        }
    }
}
