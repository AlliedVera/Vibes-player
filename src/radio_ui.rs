//! The radio in the player: a set with a lit dial that is turned by dragging, scrolling or its
//! knob. "All stations" has everything the directory found side by side; "My FM" only the saved
//! stations, each at its own frequency.

use super::*;
use radio::{FM_HIGH, FM_LOW, Finder, RadioCfg, Radio, Station, Status};

pub struct RadioUi {
    radio: Option<Radio>,
    finder: Finder,
    stations: Vec<Station>,
    /// the list on screen came from the internet this time round
    fresh: bool,
    text: String,
    asked: (String, String, String),
    typed_at: f64,
    /// where the "all stations" dial is, counted in stations
    pos: f32,
    /// where the dial is gliding to
    goal: Option<f32>,
    speed: f32,
    dragging: bool,
    moved_at: f64,
    /// the set is switched on
    pub power: bool,
    /// the station being listened to
    tuned: Option<Station>,
    /// the station whose equaliser curve is in use
    pub eq_for: Option<Station>,
    art: Option<StationArt>,
    art_rx: Option<Receiver<(String, Option<egui::ColorImage>)>>,
    scroll: f32,
    /// the list should bring the tuned station into view
    reveal: bool,
}

struct StationArt {
    id: String,
    theme: u8,
    tex: TextureHandle,
    soft: TextureHandle,
    tint: Color32,
}

impl Default for RadioUi {
    fn default() -> Self {
        Self {
            radio: None,
            finder: Finder::default(),
            stations: vec![],
            fresh: false,
            text: String::new(),
            asked: Default::default(),
            typed_at: 0.0,
            pos: 0.0,
            goal: None,
            speed: 0.0,
            dragging: false,
            moved_at: -10.0,
            power: false,
            tuned: None,
            eq_for: None,
            art: None,
            art_rx: None,
            scroll: 0.0,
            reveal: true,
        }
    }
}

/// The colours of the set in each look.
struct Set {
    body: [Color32; 2],
    trim: Color32,
    glass: [Color32; 2],
    ink: Color32,
    needle: Color32,
}

fn set_colors(power: bool) -> Set {
    let c = Color32::from_rgb;
    let dark = |x: Color32| if power { x } else { shelf::mix(x, Color32::BLACK, 0.42) };
    let mut s = match theme::id() {
        theme::MIDNIGHT => Set { body: [c(30, 30, 33), c(17, 17, 19)], trim: Color32::from_white_alpha(26), glass: [c(9, 9, 10), c(9, 9, 10)], ink: c(208, 208, 214), needle: accent_bright() },
        theme::PIXEL => Set { body: [c(66, 58, 124), c(66, 58, 124)], trim: c(196, 198, 232), glass: [c(155, 188, 15), c(155, 188, 15)], ink: c(15, 56, 15), needle: c(214, 40, 70) },
        theme::AERO => Set { body: [c(82, 172, 232), c(16, 84, 156)], trim: Color32::from_white_alpha(150), glass: [c(240, 250, 255), c(176, 220, 244)], ink: c(10, 54, 100), needle: c(236, 84, 30) },
        _ => Set { body: [c(118, 80, 51), c(66, 43, 27)], trim: Color32::from_rgba_unmultiplied(255, 226, 180, 60), glass: [c(255, 222, 156), c(236, 168, 88)], ink: c(66, 34, 14), needle: c(206, 38, 30) },
    };
    s.glass = s.glass.map(dark);
    s
}

fn stations_file() -> Option<PathBuf> {
    data::data_dir().map(|d| d.join("stations.json"))
}

impl App {
    /// The dial's place: a station's number, or megahertz on My FM.
    fn dial(&self) -> f32 {
        if self.cfg.radio.fm { self.cfg.radio.at } else { self.radio.pos }
    }

    fn set_dial(&mut self, v: f32) {
        if self.cfg.radio.fm {
            self.cfg.radio.at = v.clamp(FM_LOW, FM_HIGH);
        } else {
            self.radio.pos = v.clamp(0.0, self.radio.stations.len().saturating_sub(1) as f32);
        }
    }

    /// Places on the dial that hold a station, in order.
    fn dial_stops(&self) -> Vec<f32> {
        if self.cfg.radio.fm { self.cfg.radio.favs.iter().map(|f| f.freq).collect() } else { (0..self.radio.stations.len()).map(|i| i as f32).collect() }
    }

    /// The station nearest the needle, and how far off it is (1: no longer heard at all).
    fn under_needle(&self) -> Option<(Station, f32)> {
        let r = &self.cfg.radio;
        if r.fm {
            let i = r.at_freq(r.at, 100.0)?;
            Some((r.favs[i].station.clone(), (r.favs[i].freq - r.at).abs() / 0.25))
        } else {
            let i = self.radio.pos.round() as usize;
            Some((self.radio.stations.get(i)?.clone(), (self.radio.pos - i as f32).abs() / 0.35))
        }
    }

    /// The station shown: the one listened to, or where the dial is.
    pub(super) fn shown_station(&self) -> Option<Station> {
        let on = self.under_needle().filter(|(_, off)| *off < 1.0).map(|(s, _)| s);
        on.or_else(|| self.radio.tuned.clone().filter(|_| !self.radio.dragging))
    }

    pub(super) fn radio_status(&self) -> Status {
        self.radio.radio.as_ref().filter(|_| self.radio.power).map_or(Status::Off, |r| r.status())
    }

    /// First and second line for what is playing: the song, or the station and what it plays.
    pub(super) fn now_text(&self) -> (String, String) {
        if self.cfg.radio.on {
            let Some(s) = self.shown_station() else { return ("Radio".into(), String::new()) };
            let line = match self.radio_status() {
                Status::Off => "Off".into(),
                Status::Connecting => "Tuning in...".into(),
                Status::Buffering => "Buffering...".into(),
                Status::Failed(e) => e,
                Status::Playing => {
                    let t = self.radio.radio.as_ref().map(|r| r.title()).unwrap_or_default();
                    if t.is_empty() { s.about() } else { t }
                }
            };
            return (s.name, line);
        }
        match self.queue.get(self.qi).filter(|_| self.audio.has_track()) {
            Some(t) => (t.title.clone(), t.artist.clone()),
            None => match self.view.get(self.cf_target) {
                Some(&ai) => (self.albums[ai].name.clone(), self.albums[ai].artist.clone()),
                None => (String::new(), String::new()),
            },
        }
    }

    // ---- switching -------------------------------------------------------

    /// Changes the player between the albums and the radio.
    pub(super) fn set_radio(&mut self, ctx: &egui::Context, on: bool) {
        if self.cfg.radio.on == on {
            return;
        }
        self.cfg.radio.on = on;
        self.show_settings = false;
        self.scroll_acc = 0.0;
        if on {
            self.audio.set_paused(true);
            self.cfg.vis = false;
            self.eq = self.cfg.eq2_default;
            self.apply_eq();
            self.radio.eq_for = None;
            self.radio_ready(ctx);
            // like switching on a real one: it plays where it was left
            if self.cfg.radio.last.is_some() {
                self.radio_power(ctx, true);
            }
        } else {
            self.radio_power(ctx, false);
            if let Some(t) = self.queue.get(self.qi).filter(|_| self.audio.has_track()).cloned() {
                self.load_eq_for(&t);
            } else {
                self.radio.eq_for = None;
                self.eq = self.cfg.eq2_default;
                self.apply_eq();
            }
        }
    }

    /// Off without a word, for when a song starts.
    pub(super) fn radio_leave(&mut self) {
        self.cfg.radio.on = false;
        self.radio.power = false;
        self.radio.tuned = None;
        if let Some(r) = &self.radio.radio {
            r.close();
        }
        self.audio.stop_radio();
    }

    pub(super) fn radio_power(&mut self, ctx: &egui::Context, on: bool) {
        self.radio.power = on;
        if on {
            let r = self.radio.radio.get_or_insert_with(|| Radio::new(ctx));
            if !self.audio.radio_on() {
                if let Err(e) = self.audio.play_radio(r.sound()) {
                    self.status = e;
                    self.radio.power = false;
                    return;
                }
            }
            self.radio.tuned = None; // tuned again by the next tick
            self.radio.moved_at = -10.0;
        } else {
            self.radio.tuned = None;
            if let Some(r) = &self.radio.radio {
                r.close();
            }
            self.audio.stop_radio();
        }
        ctx.request_repaint();
    }

    pub(super) fn radio_toggle(&mut self, ctx: &egui::Context) {
        let failed = matches!(self.radio_status(), Status::Failed(_));
        self.radio_power(ctx, !self.radio.power || failed);
    }

    /// The next station up or down the dial.
    pub(super) fn radio_step(&mut self, ctx: &egui::Context, by: i32) {
        let stops = self.dial_stops();
        let at = self.radio.goal.unwrap_or(self.dial());
        let i = if by > 0 { stops.iter().position(|s| *s > at + 0.02) } else { stops.iter().rposition(|s| *s < at - 0.02) };
        // round the end of the band to its other side
        let i = i.or(if stops.len() > 1 { Some(if by > 0 { 0 } else { stops.len() - 1 }) } else { None });
        if let Some(i) = i {
            self.radio_go(ctx, stops[i]);
        }
    }

    /// Glides the dial to a place and tunes in there.
    fn radio_go(&mut self, ctx: &egui::Context, to: f32) {
        self.radio.goal = Some(to);
        self.radio.speed = 0.0;
        self.radio.reveal = true;
        self.radio.moved_at = ctx.input(|i| i.time);
        if !self.radio.power {
            self.radio_power(ctx, true);
        }
        ctx.request_repaint();
    }

    pub(super) fn toggle_fav(&mut self, s: &Station) {
        let r = &mut self.cfg.radio;
        match r.fav(&s.id) {
            Some(i) => {
                r.favs.remove(i);
            }
            None => {
                let f = r.add(s);
                if r.favs.len() == 1 {
                    r.at = f;
                }
            }
        }
    }

    /// Between every station and My FM, staying on the same station when it is on both.
    fn set_band(&mut self, fm: bool) {
        if self.cfg.radio.fm == fm {
            return;
        }
        let now = self.shown_station();
        self.cfg.radio.fm = fm;
        self.radio.goal = None;
        self.radio.speed = 0.0;
        self.radio.reveal = true;
        self.radio.moved_at = -10.0;
        self.radio_find(now.as_ref());
        if fm {
            // onto the nearest saved station when that one isn't saved
            let r = &mut self.cfg.radio;
            if let Some(i) = r.at_freq(r.at, 100.0) {
                r.at = r.favs[i].freq;
            }
        }
    }

    /// Puts the dial on this station, if it is on this band. The all-stations dial makes room for it.
    fn radio_find(&mut self, s: Option<&Station>) {
        let Some(s) = s else { return };
        if self.cfg.radio.fm {
            if let Some(i) = self.cfg.radio.fav(&s.id) {
                self.cfg.radio.at = self.cfg.radio.favs[i].freq;
            }
        } else {
            let i = self.radio.stations.iter().position(|x| x.id == s.id || x.url == s.url).unwrap_or_else(|| {
                self.radio.stations.insert(0, s.clone());
                0
            });
            self.radio.pos = i as f32;
        }
    }

    /// The first look at the radio: the stations from last time at once, today's as they come.
    fn radio_ready(&mut self, ctx: &egui::Context) {
        if self.radio.stations.is_empty() {
            self.radio.stations = stations_file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).filter(|v: &Vec<Station>| !v.is_empty()).unwrap_or_else(radio::built_in);
            theme::learn_writing(ctx, self.radio.stations.iter().chain(self.cfg.radio.favs.iter().map(|f| &f.station)).map(|s| s.name.as_str()));
            let last = self.cfg.radio.last.clone();
            self.radio_find(last.as_ref());
        }
        if self.radio.eq_for.is_none() {
            if let Some(s) = self.cfg.radio.last.clone() {
                self.load_eq_station(&s);
            }
        }
        if !self.radio.fresh && !self.radio.finder.busy() && self.radio.finder.error.is_empty() {
            self.radio_ask(ctx);
        }
    }

    fn radio_ask(&mut self, ctx: &egui::Context) {
        let r = &mut self.radio;
        r.asked = (r.text.trim().to_string(), self.cfg.radio.country.clone(), self.cfg.radio.genre.clone());
        r.finder.ask(ctx, &r.asked.0, &r.asked.1, &r.asked.2);
    }

    // ---- every frame -----------------------------------------------------

    pub(super) fn radio_tick(&mut self, ctx: &egui::Context) {
        if !self.cfg.radio.on {
            return;
        }
        self.radio_ready(ctx);
        let now = ctx.input(|i| i.time);
        // a search a moment after typing stops
        let want = (self.radio.text.trim().to_string(), self.cfg.radio.country.clone(), self.cfg.radio.genre.clone());
        if want != self.radio.asked {
            let wait = 0.6 - (now - self.radio.typed_at);
            if wait <= 0.0 {
                self.radio_ask(ctx);
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(wait));
            }
        }
        if let Some(mut found) = self.radio.finder.poll() {
            self.radio.fresh = true;
            let plain = self.radio.asked == Default::default();
            if plain {
                for s in radio::built_in() {
                    if !found.iter().any(|f| f.url == s.url || f.name.eq_ignore_ascii_case(&s.name)) {
                        found.push(s);
                    }
                }
                if let (Some(f), Ok(b)) = (stations_file(), serde_json::to_vec(&found)) {
                    std::thread::spawn(move || {
                        let _ = f.parent().map(std::fs::create_dir_all);
                        let _ = data::write_safely(&f, &b);
                    });
                }
            }
            let keep = self.radio.tuned.clone().or_else(|| self.cfg.radio.last.clone().filter(|_| plain));
            if !found.is_empty() {
                theme::learn_writing(ctx, found.iter().map(|s| s.name.as_str()));
                self.radio.stations = found;
                self.radio.goal = None;
                self.radio.pos = 0.0;
                if !self.cfg.radio.fm {
                    self.radio_find(keep.as_ref());
                }
                self.radio.reveal = true;
            }
        }
        // minimised, nothing is drawn and egui's clock stands still: no gliding or waiting then
        let hidden = ctx.input(|i| i.viewport().minimized == Some(true));
        // the dial glides to where it was sent, or runs out after a flick and settles on a station
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        if !self.radio.dragging {
            if let Some(g) = self.radio.goal {
                let d = g - self.dial();
                if d.abs() < 0.004 || hidden {
                    self.set_dial(g);
                    self.radio.goal = None;
                } else {
                    self.set_dial(self.dial() + d * (1.0 - (-dt * 13.0).exp()));
                }
                ctx.request_repaint();
            } else if self.radio.speed != 0.0 {
                self.set_dial(self.dial() + self.radio.speed * dt);
                self.radio.speed *= (-dt * 4.0).exp();
                self.radio.moved_at = now;
                let slow = if self.cfg.radio.fm { 0.8 } else { 1.2 };
                if self.radio.speed.abs() < slow {
                    self.radio.speed = 0.0;
                    let at = self.dial();
                    self.radio.goal = self.dial_stops().into_iter().min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()));
                }
                ctx.request_repaint();
            }
        }
        if !self.radio.power {
            return;
        }
        let near = self.under_needle();
        let off = near.as_ref().map_or(1.0, |n| n.1);
        // away from the station it was on: gone
        if let Some(t) = &self.radio.tuned {
            if off >= 1.0 || near.as_ref().is_some_and(|(s, _)| s.id != t.id) {
                self.radio.tuned = None;
                if let Some(r) = &self.radio.radio {
                    r.close();
                }
            }
        }
        // resting on a station: tune in, once the dial has been still for a moment
        let still = !self.radio.dragging && self.radio.goal.is_none() && self.radio.speed == 0.0;
        if let Some((s, _)) = near.filter(|(_, o)| still && *o < 0.5 && self.radio.tuned.is_none()) {
            let wait = if hidden { 0.0 } else { 0.35 - (now - self.radio.moved_at) };
            if wait <= 0.0 {
                if let Some(r) = &self.radio.radio {
                    r.tune(&s);
                }
                self.load_eq_station(&s);
                self.cfg.radio.last = Some(s.clone());
                self.radio.tuned = Some(s);
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(wait));
            }
        }
        let hiss = match (self.cfg.radio.hiss, self.radio_status()) {
            (false, _) | (_, Status::Failed(_)) => 0.0,
            (_, Status::Playing) => 0.10 * off.min(1.0).powi(2),
            // turning, or waiting for a station that has just been found
            _ if self.radio.tuned.is_none() && !still => 0.10,
            _ if self.radio.tuned.is_none() => 0.05,
            _ => 0.025,
        };
        if let Some(r) = &self.radio.radio {
            r.set_hiss(hiss);
        }
    }

    // ---- pictures ----------------------------------------------------------

    /// The shown station's picture and its colours blurred: its own icon if it has a good one,
    /// otherwise rings of radio waves in a colour of its own.
    pub(super) fn station_art(&mut self, ctx: &egui::Context) -> (TextureId, TextureId) {
        let s = self.shown_station().unwrap_or_default();
        if let Some((id, Some(img))) = self.radio.art_rx.as_ref().and_then(|r| r.try_recv().ok()) {
            if id == s.id {
                self.radio.art = Some(StationArt::new(ctx, id, img));
            }
        }
        if self.radio.art.as_ref().is_none_or(|a| a.id != s.id || a.theme != theme::id()) {
            self.radio.art = Some(StationArt::new(ctx, s.id.clone(), wave_picture(&s.id)));
            self.radio.art_rx = None;
            if !s.icon.is_empty() && self.radio.tuned.as_ref().is_some_and(|t| t.id == s.id) {
                self.radio.fetch_icon(ctx, &s);
            }
        } else if self.radio.art_rx.is_none() && !s.icon.is_empty() && self.radio.tuned.as_ref().is_some_and(|t| t.id == s.id) {
            self.radio.fetch_icon(ctx, &s);
        }
        let a = self.radio.art.as_ref().unwrap();
        (a.tex.id(), a.soft.id())
    }

    pub(super) fn station_tint(&mut self, ctx: &egui::Context) -> Color32 {
        self.station_art(ctx);
        self.radio.art.as_ref().map_or(ACCENT, |a| a.tint)
    }

    // ---- the set -----------------------------------------------------------

    /// The whole radio, filling the player where the covers are otherwise.
    pub(super) fn radio_view(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let (r, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let k = set_colors(self.radio.power);
        let p = ui.painter().clone();
        let square = theme::pixel();
        let rad = if square { 0.0 } else { 18.0 };
        // cabinet
        if !square {
            p.add(egui::epaint::RectShape::filled(r.translate(vec2(0.0, 4.0)), rad, Color32::from_black_alpha(120)).with_blur_width(14.0));
        }
        cabinet(&p, r, rad, &k);

        let inner = r.shrink(14.0);
        let show_h = 66.0f32.min(inner.height() * 0.42);
        let ctl_h = if inner.height() > 250.0 { 84.0 } else if inner.height() > 196.0 { 58.0 } else { 32.0 };
        let dial_h = (inner.height() - show_h - ctl_h - 20.0).clamp(30.0, 120.0);
        let spare = inner.height() - show_h - ctl_h - dial_h - 20.0;

        // the plate with the station's name
        let plate = Rect::from_min_size(inner.min, vec2(inner.width(), show_h));
        self.radio_plate(ui, ctx, plate, &k);

        let glass = Rect::from_min_size(pos2(inner.left(), plate.bottom() + 10.0), vec2(inner.width(), dial_h));
        self.radio_dial(ui, ctx, glass, &k);

        // whatever is left over is the loudspeaker
        if spare > 26.0 {
            grille(&p, Rect::from_min_size(pos2(inner.left(), glass.bottom() + 10.0), vec2(inner.width(), spare - 4.0)), self.vis_loud());
        }

        let ctl = Rect::from_min_max(pos2(inner.left(), inner.bottom() - ctl_h), inner.max);
        self.radio_controls(ui, ctx, ctl, &k);
    }

    /// A rough loudness for the lamps and the loudspeaker, from the visualiser's ears.
    fn vis_loud(&self) -> f32 {
        if self.radio_status() == Status::Playing { 1.0 } else { 0.0 }
    }

    fn radio_plate(&mut self, ui: &mut Ui, ctx: &egui::Context, r: Rect, _k: &Set) {
        let p = ui.painter().clone();
        let rad = if theme::pixel() { 0.0 } else { 10.0 };
        p.rect_filled(r, rad, Color32::from_black_alpha(if theme::aero() { 70 } else { 120 }));
        p.rect_stroke(r, rad, Stroke::new(1.0, Color32::from_white_alpha(26)), egui::StrokeKind::Inside);
        let pad = 6.0;
        let side = r.height() - 2.0 * pad;
        let pic = Rect::from_min_size(r.min + Vec2::splat(pad), Vec2::splat(side));
        let (tex, _) = self.station_art(ctx);
        p.add(egui::epaint::RectShape::filled(pic, 7.0, Color32::WHITE).with_texture(tex, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));

        let shown = self.shown_station();
        let star_r = Rect::from_center_size(pos2(r.right() - 24.0, r.center().y), vec2(34.0, 30.0));
        let x = pic.right() + 10.0;
        let w = star_r.left() - x - 6.0;
        let (name, line) = match &shown {
            Some(_) => self.now_text(),
            None if self.cfg.radio.fm && self.cfg.radio.favs.is_empty() => ("No saved stations yet".into(), "Star one under All stations".into()),
            None => ("- - -".into(), "Between stations".into()),
        };
        let bad = matches!(self.radio_status(), Status::Failed(_));
        let rows = if r.height() > 58.0 { 3 } else { 2 };
        let y = |i: usize| r.center().y + (i as f32 - (rows as f32 - 1.0) / 2.0) * 18.0;
        elided(&p, pos2(x, y(0)), &name, theme::ts(15.0), Color32::WHITE, w);
        elided(&p, pos2(x, y(1)), &line, theme::ts(13.0), if bad { Color32::from_rgb(255, 170, 150) } else if theme::aero() { Color32::from_rgb(255, 240, 190) } else { accent_bright() }, w);
        if rows == 3 {
            let last = match (&shown, self.cfg.radio.fm) {
                (Some(s), true) => self.cfg.radio.fav(&s.id).map(|i| format!("{:.1} MHz  ·  {}", self.cfg.radio.favs[i].freq, s.about())).unwrap_or_default(),
                (Some(s), false) => s.about(),
                _ if self.cfg.radio.fm => format!("{:.1} MHz", self.cfg.radio.at),
                _ => String::new(),
            };
            // not twice when the station doesn't say what it plays
            if last != line {
                elided(&p, pos2(x, y(2)), &last, theme::ts(12.0), Color32::from_white_alpha(150), w);
            }
        }
        if let Some(s) = shown {
            let saved = self.cfg.radio.fav(&s.id).is_some();
            let tip = if saved { "Take it off My FM (F)" } else { "Save it to My FM (F)" };
            if icon_button_at(ui, star_r, Icon::Star(saved), None, "r_star").on_hover_text(tip).clicked() {
                self.toggle_fav(&s);
            }
        }
    }

    /// The lit scale with the needle in the middle. It moves past the needle as it is dragged.
    fn radio_dial(&mut self, ui: &mut Ui, ctx: &egui::Context, r: Rect, k: &Set) {
        let resp = ui.interact(r, ui.id().with("radio_dial"), Sense::click_and_drag());
        let per = self.dial_scale(r.width());
        self.dial_input(ctx, &resp, per);
        if resp.hovered() || resp.dragged() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            // a click on a station further along the scale goes there
            if let Some(pp) = resp.interact_pointer_pos() {
                let at = self.dial() + (pp.x - r.center().x) / per;
                let near = self.dial_stops().into_iter().min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()));
                if let Some(n) = near {
                    self.radio_go(ctx, n);
                }
            }
        }
        self.paint_dial(ui.painter(), r, k);
    }

    /// Points on screen for one step of the dial (a station, or a megahertz).
    fn dial_scale(&self, w: f32) -> f32 {
        if self.cfg.radio.fm { (w / 5.0).clamp(46.0, 110.0) } else { (w / 2.6).clamp(70.0, 150.0) }
    }

    fn dial_input(&mut self, ctx: &egui::Context, resp: &Response, per: f32) {
        let now = ctx.input(|i| i.time);
        if resp.dragged() {
            let d = -resp.drag_delta().x / per;
            self.turned(ctx, d);
            let dt = ctx.input(|i| i.stable_dt).max(1e-3);
            self.radio.speed += (d / dt - self.radio.speed) * 0.35;
        }
        if resp.drag_stopped() {
            self.radio.dragging = false;
            // held still before letting go: no flick
            let v = ctx.input(|i| i.pointer.velocity().x);
            if v.abs() < 30.0 {
                self.radio.speed = 0.0;
            }
            // settling onto the nearest station is done by the tick, from any speed but none
            let top = if self.cfg.radio.fm { 40.0 } else { 60.0 };
            self.radio.speed = if self.radio.speed == 0.0 { 1e-3 } else { self.radio.speed.clamp(-top, top) };
            self.radio.moved_at = now;
        }
        if resp.hovered() {
            self.radio_wheel(ctx);
        }
    }

    /// The dial was moved by hand.
    fn turned(&mut self, ctx: &egui::Context, by: f32) {
        self.radio.dragging = true;
        self.radio.goal = None;
        self.radio.moved_at = ctx.input(|i| i.time);
        self.set_dial(self.dial() + by);
        if !self.radio.power {
            self.radio_power(ctx, true);
        }
        ctx.request_repaint();
    }

    /// One notch of the wheel, one station.
    pub(super) fn radio_wheel(&mut self, ctx: &egui::Context) {
        let d = ctx.input(|i| i.smooth_scroll_delta);
        self.radio.scroll += d.x + d.y;
        while self.radio.scroll.abs() >= 40.0 {
            let up = self.radio.scroll < 0.0;
            self.radio.scroll += if up { 40.0 } else { -40.0 };
            self.radio_step(ctx, if up { 1 } else { -1 });
        }
    }

    fn paint_dial(&self, p: &egui::Painter, r: Rect, k: &Set) {
        let square = theme::pixel();
        let rad = if square { 0.0 } else { 8.0 };
        p.rect_filled(r.expand(3.0), rad + 3.0, Color32::from_black_alpha(150));
        p.rect_filled(r, rad, k.glass[1]);
        let q = p.with_clip_rect(p.clip_rect().intersect(r.shrink(1.0)));
        if !square {
            theme::grad(&q, r.shrink2(vec2(rad * 0.5, 1.0)), k.glass[0], k.glass[1]);
        }
        let per = self.dial_scale(r.width());
        let (at, mid) = (self.dial(), r.center().x);
        let x_of = |v: f32| mid + (v - at) * per;
        let half = r.width() / 2.0 / per + 1.0;
        let tall = r.height() > 54.0;
        // the needle stays put, the scale moves; the names are printed over it so they can be read
        q.rect_filled(Rect::from_center_size(pos2(mid + 2.0, r.center().y + 1.0), vec2(2.0, r.height())), 0.0, Color32::from_black_alpha(60));
        q.rect_filled(Rect::from_center_size(pos2(mid, r.center().y), vec2(2.0, r.height())), 0.0, k.needle);
        // numbers and names above a line of marks
        let base = r.bottom() - if tall { 12.0 } else { 7.0 };
        q.line_segment([pos2(r.left(), base), pos2(r.right(), base)], Stroke::new(1.0, k.ink.gamma_multiply(0.7)));
        let mark = |x: f32, h: f32, a: f32, w: f32| {
            q.line_segment([pos2(x.round(), base), pos2(x.round(), base - h)], Stroke::new(w, k.ink.gamma_multiply(a)));
        };
        if self.cfg.radio.fm {
            let (lo, hi) = (((at - half) * 10.0) as i32, ((at + half) * 10.0) as i32);
            for t in lo.max((FM_LOW * 10.0) as i32)..=hi.min((FM_HIGH * 10.0) as i32) {
                let x = x_of(t as f32 / 10.0);
                match t % 10 {
                    0 => {
                        mark(x, 14.0, 0.95, 2.0);
                        q.text(pos2(x, base - 16.0), Align2::CENTER_BOTTOM, (t / 10).to_string(), theme::font(14.0), k.ink);
                    }
                    5 => mark(x, 10.0, 0.7, 1.0),
                    _ => mark(x, 5.0, 0.45, 1.0),
                }
            }
            for f in self.cfg.radio.favs.iter().filter(|f| (f.freq - at).abs() < half) {
                let x = x_of(f.freq);
                let c = pos2(x, if tall { base } else { r.top() + 9.0 });
                q.circle_filled(c, 4.0, k.needle);
                if tall {
                    // as much of the name as there is room for before the next one
                    let next = self.cfg.radio.favs.iter().map(|g| (g.freq - f.freq).abs()).filter(|d| *d > 0.01).fold(9.0, f32::min);
                    name_over(&q, pos2(x, r.top() + if r.height() > 76.0 { 18.0 } else { 9.0 }), &f.station.name, k.ink, (next * per - 8.0).clamp(24.0, 150.0));
                }
            }
        } else {
            let n = self.radio.stations.len() as i32;
            for i in ((at - half).floor() as i32).max(0)..=((at + half).ceil() as i32).min(n - 1) {
                let x = x_of(i as f32);
                mark(x, 13.0, 0.95, 2.0);
                for s in 1..10 {
                    if i < n - 1 {
                        mark(x + per * s as f32 / 10.0, if s == 5 { 9.0 } else { 5.0 }, 0.45, 1.0);
                    }
                }
                let st = &self.radio.stations[i as usize];
                let y = if tall { r.top() + (base - 13.0 - r.top()) * if r.height() > 76.0 { 0.36 } else { 0.5 } } else { r.top() + 11.0 };
                name_over(&q, pos2(x, y), &st.name, k.ink, per - 10.0);
                if r.height() > 76.0 {
                    let tag = st.tags.split(',').next().unwrap_or("").trim();
                    let g = short(&q, tag, 11.5, k.ink.gamma_multiply(0.7), per - 14.0);
                    q.galley(pos2(x - g.size().x / 2.0, y + 9.0), g, k.ink);
                }
                if self.cfg.radio.fav(&st.id).is_some() {
                    q.circle_filled(pos2(x, r.top() + 5.0), 2.5, k.needle);
                }
            }
        }
        // darker towards the ends, as on a drum turning away
        if !square {
            for (a, b, l) in [(r.left(), r.left() + r.width() * 0.16, true), (r.right() - r.width() * 0.16, r.right(), false)] {
                let mut m = egui::Mesh::default();
                let (ca, cb) = if l { (Color32::from_black_alpha(110), Color32::TRANSPARENT) } else { (Color32::TRANSPARENT, Color32::from_black_alpha(110)) };
                for (x, y, c) in [(a, r.top(), ca), (b, r.top(), cb), (b, r.bottom(), cb), (a, r.bottom(), ca)] {
                    m.colored_vertex(pos2(x, y), c);
                }
                m.add_triangle(0, 1, 2);
                m.add_triangle(0, 2, 3);
                q.add(Shape::mesh(m));
            }
        }
        if !square {
            theme::shine(p, Rect::from_min_max(r.min, pos2(r.right(), r.top() + r.height() * 0.5)), 8.0, if theme::aero() { 0.8 } else { 0.28 });
        }
        p.rect_stroke(r, rad, Stroke::new(1.0, Color32::from_black_alpha(140)), egui::StrokeKind::Outside);
    }

    /// Under the dial: which band, the lamps, and the big knob.
    fn radio_controls(&mut self, ui: &mut Ui, ctx: &egui::Context, r: Rect, k: &Set) {
        let knob_r = r.height() / 2.0;
        let knob = knob_r > 24.0;
        let left = Rect::from_min_max(r.min, pos2(r.right() - if knob { r.height() + 12.0 } else { 0.0 }, r.bottom()));
        let mut c = ui.new_child(egui::UiBuilder::new().id_salt("radio_band").max_rect(Rect::from_center_size(left.center(), vec2(left.width(), 30.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let fm = self.cfg.radio.fm;
        if glass_button(&mut c, "All stations", !fm).on_hover_text("Every station found").clicked() {
            self.set_band(false);
        }
        if glass_button(&mut c, "My FM", fm).on_hover_text("Only the stations you saved, each on its own frequency").clicked() {
            self.set_band(true);
        }
        // lamps: how well it comes in
        let on = match self.radio_status() {
            Status::Playing => 5,
            Status::Buffering => 3,
            Status::Connecting => 1 + (ctx.input(|i| i.time) * 4.0) as usize % 3,
            _ => 0,
        };
        if on > 0 && on < 5 {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        let room = c.available_width();
        if room > 60.0 {
            let o = pos2(c.cursor().left() + 14.0, left.center().y);
            for i in 0..5 {
                let h = 5.0 + 3.0 * i as f32;
                let b = Rect::from_min_max(pos2(o.x + i as f32 * 8.0, o.y + 8.0 - h), pos2(o.x + i as f32 * 8.0 + 5.0, o.y + 8.0));
                c.painter().rect_filled(b, 1.0, if i < on { Color32::from_rgb(124, 236, 140) } else { Color32::from_black_alpha(110) });
            }
        }
        if knob {
            self.radio_knob(ui, ctx, pos2(r.right() - knob_r, r.center().y), knob_r - 2.0, k);
        }
    }

    /// The tuning knob: turned round its middle with the mouse, or with the wheel.
    fn radio_knob(&mut self, ui: &mut Ui, ctx: &egui::Context, c: Pos2, r: f32, k: &Set) {
        // so much of the dial goes by in one turn
        let per_turn = if self.cfg.radio.fm { 4.0 } else { 8.0 };
        let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(r * 2.0)), ui.id().with("radio_knob"), Sense::drag()).on_hover_text("Turn it to tune");
        if resp.hovered() || resp.dragged() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.dragged() {
            let (now, was) = (ctx.input(|i| i.pointer.interact_pos().unwrap_or(c)), resp.drag_delta());
            let (a, b) = ((now - was - c), (now - c));
            if a.length() > 3.0 && b.length() > 3.0 {
                let mut d = b.angle() - a.angle();
                if d > std::f32::consts::PI {
                    d -= std::f32::consts::TAU;
                } else if d < -std::f32::consts::PI {
                    d += std::f32::consts::TAU;
                }
                self.turned(ctx, d / std::f32::consts::TAU * per_turn);
            }
        }
        if resp.drag_stopped() {
            self.radio.dragging = false;
            self.radio.speed = 1e-3;
            self.radio.moved_at = ctx.input(|i| i.time);
        }
        if resp.hovered() {
            self.radio_wheel(ctx);
        }
        let p = ui.painter();
        let a = self.dial() / per_turn * std::f32::consts::TAU;
        let (rim, face, lit) = match theme::id() {
            theme::PIXEL => (Color32::from_rgb(20, 18, 40), Color32::from_rgb(196, 198, 232), Color32::from_rgb(228, 59, 104)),
            theme::AERO => (Color32::from_rgb(210, 232, 246), Color32::from_rgb(40, 132, 206), Color32::WHITE),
            theme::MIDNIGHT => (Color32::from_rgb(52, 52, 56), Color32::from_rgb(28, 28, 31), accent_bright()),
            _ => (Color32::from_rgb(34, 24, 17), Color32::from_rgb(214, 190, 150), Color32::from_rgb(70, 40, 20)),
        };
        if !theme::pixel() {
            p.add(egui::epaint::RectShape::filled(Rect::from_center_size(c + vec2(0.0, 4.0), Vec2::splat(r * 2.0)), r, Color32::from_black_alpha(130)).with_blur_width(8.0));
        }
        p.circle_filled(c, r, rim);
        // the grip round its edge turns with it
        for i in 0..28 {
            let t = a + i as f32 / 28.0 * std::f32::consts::TAU;
            let d = vec2(t.cos(), t.sin());
            p.line_segment([c + d * r * 0.86, c + d * r * 0.97], Stroke::new(1.0, Color32::from_white_alpha(40)));
        }
        p.circle_filled(c, r * 0.8, face);
        if !theme::pixel() {
            // brushed metal: light on two opposite sides, wherever the knob is turned
            for (s, col) in [(0.0f32, Color32::from_white_alpha(46)), (90.0, Color32::from_black_alpha(26))] {
                for side in [0.0, 180.0] {
                    let mut m = egui::Mesh::default();
                    let mid = s + side - 60.0;
                    let at = |d: f32| c + vec2(d.to_radians().cos(), d.to_radians().sin()) * r * 0.79;
                    m.colored_vertex(c, col);
                    m.colored_vertex(at(mid - 28.0), Color32::TRANSPARENT);
                    m.colored_vertex(at(mid), col);
                    m.colored_vertex(at(mid + 28.0), Color32::TRANSPARENT);
                    m.add_triangle(0, 1, 2);
                    m.add_triangle(0, 2, 3);
                    p.add(Shape::mesh(m));
                }
            }
        }
        if theme::aero() {
            theme::shine(p, Rect::from_center_size(c, Vec2::splat(r * 1.56)), r * 0.78, 0.9);
        }
        p.circle_filled(c + vec2(a.cos(), a.sin()) * r * 0.58, (r * 0.09).max(2.0), lit);
        p.circle_stroke(c, r, Stroke::new(1.0, k.trim));
    }

    /// The radio in the tiny window: the station's picture, with its name and the song under it.
    /// `words` fades those out for the buttons, which bring their own.
    pub(super) fn radio_face(&mut self, ui: &mut Ui, ctx: &egui::Context, r: Rect, corner: f32, words: f32) {
        let p = ui.painter().clone();
        let (tex, _) = self.station_art(ctx);
        let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        p.add(egui::epaint::RectShape::filled(r, corner, Color32::WHITE).with_texture(tex, all));
        if words <= 0.0 {
            return;
        }
        let (name, line) = self.now_text();
        let ink = |c: Color32| c.gamma_multiply(words);
        let m = r.width() * 0.055 + 4.0;
        let band = Rect::from_min_max(pos2(r.left(), r.bottom() - 74.0), r.max);
        let round = if theme::pixel() { 0.0 } else { corner };
        // the shade ends above the rounded corners, which a plain rounded strip fills
        theme::grad(&p, Rect::from_min_max(band.min, pos2(r.right(), r.bottom() - round)), Color32::TRANSPARENT, Color32::from_black_alpha((190.0 * words) as u8));
        let foot = egui::epaint::CornerRadiusF32 { nw: 0.0, ne: 0.0, sw: round, se: round };
        p.rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - round), r.max), egui::CornerRadius::from(foot), Color32::from_black_alpha((190.0 * words) as u8));
        elided(&p, pos2(r.left() + m, r.bottom() - m - 24.0), &name, theme::ts(15.0), ink(Color32::WHITE), r.width() - 2.0 * m);
        elided(&p, pos2(r.left() + m, r.bottom() - m - 5.0), &line, theme::ts(12.5), ink(Color32::from_gray(215)), r.width() - 2.0 * m);
    }

    /// Under the title in the player: whether it is on air, then its buttons and the volume.
    pub(super) fn radio_line(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let status = self.radio_status();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
        let p = ui.painter();
        let (text, col) = match &status {
            Status::Playing => ("ON AIR", Color32::from_rgb(255, 84, 74)),
            Status::Off => ("OFF", dim()),
            Status::Failed(_) => ("NO SIGNAL", Color32::from_rgb(255, 170, 90)),
            _ => ("TUNING", Color32::from_rgb(255, 200, 90)),
        };
        let blink = if status == Status::Playing { 0.65 + 0.35 * (ctx.input(|i| i.time) * 2.2).sin() as f32 } else { 1.0 };
        p.circle_filled(pos2(r.left() + 5.0, r.center().y), 4.0, col.gamma_multiply(blink));
        let end = p.text(pos2(r.left() + 15.0, r.center().y), Align2::LEFT_CENTER, text, theme::font(12.0), col).right();
        if let Some(s) = self.shown_station() {
            let g = short(p, &s.about(), 12.0, dim(), r.right() - end - 14.0);
            p.galley(pos2(r.right() - g.size().x, r.center().y - g.size().y / 2.0), g, dim());
        }
        ui.horizontal(|ui| {
            let s = self.shown_station();
            let saved = s.as_ref().is_some_and(|s| self.cfg.radio.fav(&s.id).is_some());
            if icon_button(ui, Icon::Star(saved), false, false).on_hover_text(if saved { "Take it off My FM (F)" } else { "Save it to My FM (F)" }).clicked() {
                if let Some(s) = s {
                    self.toggle_fav(&s);
                }
            }
            if glass_button(ui, "EQ", self.eq_open).on_hover_text("Equalizer").clicked() {
                self.eq_open = !self.eq_open;
                self.show_settings = false;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let w = ui.available_width().min(190.0);
                if let Some(v) = volume_bar(ui, self.audio.volume, w) {
                    self.user_volume(v);
                }
            });
        });
    }

    // ---- lists ---------------------------------------------------------------

    /// The box for finding stations, in place of the one for songs.
    pub(super) fn radio_search(&mut self, ui: &mut Ui, width: f32) {
        let ctx = ui.ctx().clone();
        let id = egui::Id::new("radio_search");
        let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
        let focused = ctx.memory(|m| m.has_focus(id));
        let t = ctx.animate_bool_with_time(id.with("glow"), focused, 0.14);
        theme::well(ui.painter(), rect, 14.0, t);
        search::looking_glass(ui.painter(), pos2(rect.left() + 14.0, rect.center().y - 1.0), Color32::from_gray(180));
        let has = !self.radio.text.is_empty();
        let field = Rect::from_min_max(pos2(rect.left() + 25.0, rect.top() + 4.0), pos2(rect.right() - if has { 24.0 } else { 8.0 }, rect.bottom() - 4.0));
        let resp = ui.new_child(egui::UiBuilder::new().max_rect(field)).add(
            egui::TextEdit::singleline(&mut self.radio.text).id(id).hint_text(if width > 130.0 { "Find a station" } else { "Find" }).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).align(egui::Align2::LEFT_CENTER).desired_width(field.width()),
        );
        if resp.changed() {
            self.radio.typed_at = ctx.input(|i| i.time);
            self.set_band(false);
        }
        if resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
            self.radio.typed_at = 0.0;
        }
        if has && search::clear_cross(ui, pos2(rect.right() - 14.0, rect.center().y), id.with("clear")) {
            self.radio.text.clear();
            self.radio.typed_at = 0.0;
        }
    }

    pub(super) fn station_list(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let fm = self.cfg.radio.fm;
        if !fm {
            self.station_filters(ui);
        }
        let tuned = self.shown_station().map(|s| s.id);
        let reveal = std::mem::take(&mut self.radio.reveal);
        let (mut go, mut star, mut freq): (Option<f32>, Option<Station>, Option<(usize, f32)>) = (None, None, None);
        let list: Vec<(f32, Station)> = if fm {
            self.cfg.radio.favs.iter().map(|f| (f.freq, f.station.clone())).collect()
        } else {
            self.radio.stations.iter().enumerate().map(|(i, s)| (i as f32, s.clone())).collect()
        };
        if list.is_empty() {
            ui.add_space(8.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("No saved stations yet. Press the star next to a station's name to put it on a frequency of its own.").color(dim())));
            return;
        }
        let row_h = 24.0;
        let gap = ui.spacing().item_spacing.y;
        let mut area = egui::ScrollArea::vertical().id_salt(("stations", fm)).auto_shrink([false, false]);
        if reveal {
            if let Some(i) = list.iter().position(|(_, s)| Some(&s.id) == tuned.as_ref()) {
                area = area.vertical_scroll_offset(((i as f32 - 2.0) * (row_h + gap)).max(0.0));
            }
        }
        area.show_rows(ui, row_h, list.len(), |ui, rows| {
            for i in rows {
                let (at, s) = &list[i];
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                let now = Some(&s.id) == tuned.as_ref();
                if resp.hovered() || now {
                    ui.painter().rect_filled(r, 8.0, Color32::from_white_alpha(if resp.hovered() { 24 } else { 12 }));
                }
                let col = if now { accent_bright() } else { Color32::from_gray(220) };
                let mut x = r.left() + 8.0;
                if fm {
                    // the frequency is a button: it opens the choice of another
                    let fr = Rect::from_min_size(pos2(x - 4.0, r.top() + 1.0), vec2(52.0, row_h - 2.0));
                    let fresp = ui.interact(fr, ui.id().with(("freq", &s.id)), Sense::click()).on_hover_text("Move it to another frequency");
                    if fresp.hovered() {
                        ui.painter().rect_filled(fr, 6.0, Color32::from_white_alpha(30));
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    ui.painter().text(fr.center(), Align2::CENTER_CENTER, format!("{at:.1}"), theme::font(13.0), if now { col } else { dim() });
                    egui::Popup::menu(&fresp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                        ui.set_min_width(210.0);
                        ui.label(egui::RichText::new(format!("{} at {at:.1} MHz", s.name)).strong());
                        let mut v = *at;
                        ui.horizontal(|ui| {
                            if glass_button(ui, "-", false).clicked() {
                                v -= 0.1;
                            }
                            ui.spacing_mut().slider_width = 130.0;
                            ui.add(egui::Slider::new(&mut v, FM_LOW + 0.2..=FM_HIGH - 0.2).show_value(false));
                            if glass_button(ui, "+", false).clicked() {
                                v += 0.1;
                            }
                        });
                        if (v - at).abs() > 0.04 {
                            freq = Some((i, v));
                        }
                    });
                    x = fr.right() + 8.0;
                }
                let saved = fm || self.cfg.radio.fav(&s.id).is_some();
                let sr = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(24.0, row_h));
                let sresp = ui.interact(sr, ui.id().with(("star", &s.id)), Sense::click());
                if saved || resp.hovered() || sresp.hovered() {
                    paint_star(ui.painter(), sr.center(), 7.0, saved, if saved { accent_bright() } else { Color32::from_gray(190) });
                }
                if sresp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if sresp.on_hover_text(if saved { "Take it off My FM" } else { "Save it to My FM" }).clicked() {
                    star = Some(s.clone());
                }
                let mut right = sr.left() - 6.0;
                let about = s.about();
                if r.width() > 300.0 && !about.is_empty() {
                    let g = short(ui.painter(), &about, 12.0, dim(), r.width() * 0.42);
                    right -= g.size().x;
                    ui.painter().galley(pos2(right, r.center().y - g.size().y / 2.0), g, dim());
                    right -= 10.0;
                }
                elided(ui.painter(), pos2(x, r.center().y), &s.name, theme::ts(14.0), col, right - x);
                if resp.clicked() {
                    go = Some(*at);
                }
                resp.context_menu(|ui| {
                    if ui.button("Listen").clicked() {
                        go = Some(*at);
                        ui.close();
                    }
                    if ui.button(if saved { "Take it off My FM" } else { "Save it to My FM" }).clicked() {
                        star = Some(s.clone());
                        ui.close();
                    }
                });
            }
        });
        if let Some(at) = go {
            // a station already playing (or that failed) is tuned in again on a click
            if (at - self.dial()).abs() < 0.01 {
                self.radio.tuned = None;
            }
            self.radio_go(ctx, at);
        }
        if let Some(s) = star {
            self.toggle_fav(&s);
        }
        if let Some((i, v)) = freq {
            let id = self.cfg.radio.favs[i].station.id.clone();
            let was = self.cfg.radio.favs[i].freq;
            // past a taken spot in the direction it is being moved
            let mut to = self.cfg.radio.free_near(v, &id);
            let mut push = RadioCfg::snap(v);
            while (to - was) * (v - was) <= 0.0 && (FM_LOW + 0.3..FM_HIGH - 0.3).contains(&push) {
                push += 0.1 * (v - was).signum();
                to = self.cfg.radio.free_near(push, &id);
            }
            let on_it = (self.cfg.radio.at - was).abs() < 0.05;
            self.cfg.radio.favs[i].freq = to;
            self.cfg.radio.sort();
            if on_it {
                self.cfg.radio.at = to;
            }
        }
    }

    /// Country and kind of music, and how the search is going.
    fn station_filters(&mut self, ui: &mut Ui) {
        let cap = |s: &str| {
            let mut c = s.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        };
        ui.horizontal(|ui| {
            let name = radio::COUNTRIES.iter().find(|c| c.0 == self.cfg.radio.country).filter(|c| !c.0.is_empty()).map_or("Country", |c| c.1);
            let m = glass_menu(ui, name, !self.cfg.radio.country.is_empty());
            egui::Popup::menu(&m).show(|ui| {
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for (code, n) in radio::COUNTRIES {
                        if ui.selectable_label(self.cfg.radio.country == *code, *n).clicked() {
                            self.cfg.radio.country = code.to_string();
                            ui.close();
                        }
                    }
                });
            });
            let genre = if self.cfg.radio.genre.is_empty() { "Genre".to_string() } else { cap(&self.cfg.radio.genre) };
            let m = glass_menu(ui, &genre, !self.cfg.radio.genre.is_empty());
            egui::Popup::menu(&m).show(|ui| {
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for g in radio::GENRES {
                        if ui.selectable_label(self.cfg.radio.genre == *g, if g.is_empty() { "All music".to_string() } else { cap(g) }).clicked() {
                            self.cfg.radio.genre = g.to_string();
                            ui.close();
                        }
                    }
                });
            });
            let r = &self.radio;
            if r.finder.busy() {
                ui.spinner();
            } else if !r.finder.error.is_empty() {
                let again = ui.add(egui::Button::new(egui::RichText::new("Offline: try again").size(theme::ts(12.5)).color(accent_bright())).frame(false)).on_hover_text(&r.finder.error);
                if again.clicked() {
                    let ctx = ui.ctx().clone();
                    self.radio_ask(&ctx);
                }
            } else if ui.available_width() > 80.0 {
                let n = r.stations.len();
                ui.label(egui::RichText::new(format!("{n} station{}", if n == 1 { "" } else { "s" })).small().color(dim()));
            }
        });
    }

    pub(super) fn radio_close(&mut self) {
        if let Some(r) = &self.radio.radio {
            r.close();
        }
    }

    /// For trying things out: VIBES_RADIO=1 opens the radio (2: My FM with some stations saved),
    /// silent unless VIBES_RADIO_LOUD is set.
    pub(super) fn dev_radio(&mut self, ctx: &egui::Context, what: &str) {
        self.user_volume(if std::env::var("VIBES_RADIO_LOUD").is_ok() { 0.3 } else { 0.0 });
        if what == "2" {
            for s in radio::built_in().iter().step_by(2) {
                self.cfg.radio.add(s);
            }
            self.cfg.radio.fm = true;
            self.cfg.radio.at = self.cfg.radio.favs[2].freq;
        }
        if self.cfg.radio.last.is_none() {
            self.cfg.radio.last = Some(if what == "2" { self.cfg.radio.favs[2].station.clone() } else { radio::built_in()[1].clone() });
        }
        self.set_radio(ctx, true);
    }
}

impl RadioUi {
    fn fetch_icon(&mut self, ctx: &egui::Context, s: &Station) {
        let (tx, rx) = std::sync::mpsc::channel();
        let (id, url, ctx) = (s.id.clone(), s.icon.clone(), ctx.clone());
        std::thread::spawn(move || {
            let img = net::get_quick(&url).ok().filter(|b| big_enough(b)).and_then(|b| thumbnail(&b));
            let _ = tx.send((id, img));
            ctx.request_repaint();
        });
        self.art_rx = Some(rx);
    }
}

/// A picture that is worth showing large, and not so large that opening it takes the computer's memory.
fn big_enough(bytes: &[u8]) -> bool {
    let size = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok());
    size.is_some_and(|(w, h)| w.min(h) >= 64 && w.max(h) <= 5000)
}

impl StationArt {
    fn new(ctx: &egui::Context, id: String, img: egui::ColorImage) -> Self {
        let soft = ctx.load_texture("station_soft", ambient_image(&img), if theme::pixel() { TextureOptions::NEAREST } else { TextureOptions::LINEAR });
        let tint = dominant_color(&img);
        let tex = if theme::pixel() { ctx.load_texture("station", theme::pixel_picture(&img), theme::BLOCKY) } else { ctx.load_texture("station", img, theme::SMOOTH) };
        Self { id, theme: theme::id(), tex, soft, tint }
    }
}

/// Rings going out from a mast, in colours made from the station's name.
fn wave_picture(id: &str) -> egui::ColorImage {
    const N: usize = 240;
    let h = id.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    let hue = (h % 360) as f32 / 360.0;
    let c = |dh: f32, s: f32, v: f32| egui::Rgba::from(egui::ecolor::Hsva::new((hue + dh).fract(), s, v, 1.0));
    let (dark, light) = (c(0.08, 0.75, 0.32), c(0.0, 0.62, 0.86));
    let px = (0..N * N)
        .map(|i| {
            let (x, y) = ((i % N) as f32 / N as f32 - 0.5, (i / N) as f32 / N as f32 - 0.56);
            let d = (x * x + y * y).sqrt();
            let base = dark * (0.35 + 0.65 * ((i / N) as f32 / N as f32)) + light * (0.35 * (1.0 - d * 1.4).max(0.0));
            // rings on either side of the mast only
            let ring = (1.0 - ((d / 0.115).fract() - 0.5).abs() * 7.0).clamp(0.0, 1.0) * if x.abs() > y.abs() * 0.9 && d > 0.1 { 1.0 } else { 0.0 } * (1.0 - d * 1.5).max(0.0);
            let mast = if d < 0.052 || (x.abs() < 0.014 + (y.max(0.0)) * 0.05 && (0.0..0.34).contains(&y)) { 1.0 } else { 0.0f32 };
            let k = ring.max(mast);
            let v = base * (1.0 - k) + egui::Rgba::from_rgb(1.0, 0.97, 0.92) * k;
            Color32::from(v).to_opaque()
        })
        .collect();
    egui::ColorImage::new([N, N], px)
}

fn cabinet(p: &egui::Painter, r: Rect, rad: f32, k: &Set) {
    p.rect_filled(r, rad, k.body[1]);
    if theme::pixel() {
        p.rect_stroke(r, 0.0, Stroke::new(2.0, k.trim), egui::StrokeKind::Inside);
        p.rect_filled(Rect::from_min_max(r.min + vec2(2.0, 2.0), pos2(r.right() - 2.0, r.top() + 5.0)), 0.0, Color32::from_white_alpha(60));
        p.rect_filled(Rect::from_min_max(pos2(r.left() + 2.0, r.bottom() - 6.0), r.max - vec2(2.0, 2.0)), 0.0, Color32::from_black_alpha(90));
        return;
    }
    theme::grad(p, r.shrink2(vec2(0.0, rad)), k.body[0], k.body[1]);
    p.rect_filled(Rect::from_min_max(r.min, pos2(r.right(), r.top() + rad + 1.0)), egui::CornerRadius { nw: rad as u8, ne: rad as u8, sw: 0, se: 0 }, k.body[0]);
    if theme::id() == theme::GLASS {
        // the grain of the wood
        let q = p.with_clip_rect(p.clip_rect().intersect(r.shrink(2.0)));
        for i in 0..(r.height() / 7.0) as i32 {
            let y = r.top() + 5.0 + i as f32 * 7.0;
            let pts = (0..=12).map(|x| {
                let t = x as f32 / 12.0;
                pos2(r.left() + r.width() * t, y + (t * 5.0 + i as f32 * 1.7).sin() * 2.6 + (t * 13.0 + i as f32 * 0.6).sin() * 0.9)
            });
            q.add(Shape::line(pts.collect(), Stroke::new(1.0, Color32::from_black_alpha(if i % 3 == 0 { 38 } else { 18 }))));
        }
    }
    if theme::aero() {
        theme::shine(p, r, rad, 0.55);
    }
    p.rect_stroke(r, rad, Stroke::new(1.0, k.trim), egui::StrokeKind::Inside);
}

/// Rows of holes in front of the loudspeaker.
fn grille(p: &egui::Painter, r: Rect, _on: f32) {
    let rad = if theme::pixel() { 0.0 } else { 8.0 };
    p.rect_filled(r, rad, Color32::from_black_alpha(if theme::aero() { 60 } else { 105 }));
    let step = if theme::pixel() { 8.0 } else { 9.0 };
    let (nx, ny) = (((r.width() - 12.0) / step) as i32, ((r.height() - 10.0) / step) as i32);
    let o = r.center() - vec2((nx - 1) as f32 * step, (ny - 1) as f32 * step) / 2.0;
    for y in 0..ny {
        for x in 0..nx {
            p.circle_filled(o + vec2(x as f32 * step, y as f32 * step), 1.8, Color32::from_black_alpha(150));
        }
    }
}

/// One line of text cut to `w`, to be placed by its size.
fn short(p: &egui::Painter, text: &str, size: f32, col: Color32, w: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), theme::font(size), col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(w.max(10.0));
    p.layout_job(job)
}

fn name_over(p: &egui::Painter, c: Pos2, name: &str, col: Color32, w: f32) {
    let g = short(p, name, 13.0, col, w);
    p.galley(c - g.size() / 2.0, g, col);
}
