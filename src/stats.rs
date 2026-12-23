//! Listening: how many times each song has been played and how long Vibes has played, what
//! that does to the discs, tapes and records (they wear), and the numbers shown in Settings.

use super::*;
use media::{CD, TAPE, VINYL};
use std::path::Path;

/// The playing song, and how much of it has been heard so far.
#[derive(Default)]
pub struct Listen {
    heard: f32,
    counted: bool,
    last_pos: Option<f32>,
    /// its album was marked as just heard (it isn't dusty any more)
    dusted: bool,
}

impl Listen {
    /// A song has started: nothing of it heard yet.
    pub fn restart(&mut self) {
        *self = Self::default();
    }
}

/// A song counts as played once half of it has been heard, or four minutes of a long one.
fn counts_after(len: f32) -> f32 {
    (len.max(1.0) * 0.5).min(240.0)
}

/// How worn a side played `plays` times looks: 0 new, towards 1 worn out. A side of ten songs
/// heard ten times through is about half way.
pub fn wear_of(plays: u32) -> f32 {
    1.0 - (-(plays as f32) / 140.0).exp()
}

/// How dusty an album left unheard for `days` looks: none for the first week, then a little,
/// more after three months, more after six, and the most after a year.
pub fn dust_of(days: f32) -> f32 {
    const STEPS: [(f32, f32); 6] = [(6.0, 0.0), (7.0, 0.25), (90.0, 0.5), (182.0, 0.75), (365.0, 1.0), (f32::MAX, 1.0)];
    let mut last = (0.0, 0.0);
    for (d, v) in STEPS {
        if days < d {
            // within the first day it settles; after that it builds slowly towards the next step
            let t = ((days - last.0) / (d - last.0)).clamp(0.0, 1.0);
            return if last.1 == 0.0 { v * t } else { last.1 + (v - last.1) * t * t };
        }
        last = (d, v);
    }
    1.0
}

/// The key a song's plays are kept under.
pub fn path_key(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The calendar date `days` days after 1 January 1970.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn date(secs: u64) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (y, m, d) = civil((secs / 86_400) as i64);
    format!("{d} {} {y}", MONTHS[(m - 1) as usize])
}

/// "3 days 4 h", "5 h 12 min", "12 min".
fn long_time(secs: f64) -> String {
    let mins = (secs / 60.0) as u64;
    let (d, h, m) = (mins / 1440, mins / 60 % 24, mins % 60);
    match (d, h) {
        (0, 0) => format!("{m} min"),
        (0, _) => format!("{h} h {m} min"),
        _ => format!("{d} days {h} h"),
    }
}

impl App {
    /// Every frame: adds what was heard to the time played, and counts the song once enough of
    /// it was heard. Skips and seeks are not counted as heard.
    pub(super) fn listen_tick(&mut self) {
        if !self.audio.has_track() || self.audio.is_paused() {
            self.listen.last_pos = None;
            return;
        }
        let Some(t) = self.queue.get(self.qi) else { return };
        let pos = self.audio.pos();
        if let Some(last) = self.listen.last_pos {
            let d = pos - last;
            if d > 0.0 && d < 2.0 {
                self.listen.heard += d;
                self.cfg.played_secs += d as f64;
                // any of a song wipes its album's dust (and takes the wrapping off a new one)
                if !self.listen.dusted {
                    self.listen.dusted = true;
                    self.cfg.heard.insert(album_key(t), now_secs());
                }
            }
        }
        self.listen.last_pos = Some(pos);
        if !self.listen.counted && self.listen.heard >= counts_after(t.secs as f32) {
            self.listen.counted = true;
            *self.cfg.plays.entry(path_key(&t.path)).or_default() += 1;
            if self.cfg.listen_since == 0 {
                self.cfg.listen_since = now_secs();
            }
        }
    }

    pub(super) fn plays_of(&self, ti: usize) -> u32 {
        self.tracks.get(ti).and_then(|t| self.cfg.plays.get(&path_key(&t.path)).copied()).unwrap_or(0)
    }

    /// Plays of some of an album's songs, given as places in its song list.
    pub(super) fn plays_on(&self, ai: usize, songs: &[usize]) -> u32 {
        let a = &self.albums[ai];
        songs.iter().filter_map(|&n| a.tracks.get(n)).map(|&ti| self.plays_of(ti)).sum()
    }

    /// How dusty an album is (0 to 1), and whether it is still in its wrapping: never heard at all.
    /// Albums heard before Vibes kept track of this count from the day it started to.
    pub(super) fn age_of(&self, ai: usize) -> (f32, bool) {
        let key = &self.albums[ai].key;
        let now = now_secs();
        let heard = self.cfg.heard.get(key).copied();
        let fresh = heard.is_none() && self.album_plays(ai) == 0;
        let since = heard.unwrap_or_else(|| if fresh { self.cfg.dust_since.max(self.lib.meta.get(ai).map_or(0, |m| m.added)) } else { self.cfg.dust_since });
        let days = now.saturating_sub(since) as f32 / 86_400.0;
        (if since == 0 { 0.0 } else { dust_of(days) }, fresh)
    }

    pub(super) fn album_plays(&self, ai: usize) -> u32 {
        self.albums[ai].tracks.iter().map(|&ti| self.plays_of(ti)).sum()
    }

    /// Settings > Stats.
    pub(super) fn stats_page(&mut self, ui: &mut Ui) {
        let heading = |ui: &mut Ui, s: &str| {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(s).size(theme::ts(15.0)).strong().color(Color32::WHITE));
            ui.add_space(2.0);
        };
        // a long value goes on in a second line, so the page never gets wider than the window
        let wide = ui.available_width() - 14.0;
        let row = |ui: &mut Ui, k: &str, v: String| {
            ui.scope(|ui| {
                ui.set_max_width(wide * 0.6);
                ui.add(egui::Label::new(egui::RichText::new(k).color(dim())).wrap());
            });
            ui.scope(|ui| {
                ui.set_max_width(wide * 0.4 - 16.0);
                ui.add(egui::Label::new(egui::RichText::new(v).color(Color32::from_gray(235))).wrap());
            });
            ui.end_row();
        };
        let n_albums = self.albums.len();
        let album_plays: Vec<u32> = (0..n_albums).map(|a| self.album_plays(a)).collect();
        let fmts: Vec<u8> = (0..n_albums).map(|a| self.fmt_of(a)).collect();
        egui::ScrollArea::vertical().id_salt("stats").auto_shrink([false, false]).show(ui, |ui| {
            heading(ui, "Listening");
            let total: u32 = self.cfg.plays.values().sum();
            let heard = self.tracks.iter().filter(|t| self.cfg.plays.get(&path_key(&t.path)).is_some_and(|&n| n > 0)).count();
            let mut by_fmt = [0u32; 3];
            for (a, &p) in album_plays.iter().enumerate() {
                by_fmt[fmts[a].min(2) as usize] += p;
            }
            egui::Grid::new("stats_listen").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                row(ui, "Time played", long_time(self.cfg.played_secs));
                row(ui, "Songs played", total.to_string());
                row(ui, "Different songs heard", format!("{heard} of {}", self.tracks.len()));
                let played_albums = album_plays.iter().filter(|&&p| p > 0).count();
                row(ui, "Albums played", format!("{played_albums} of {n_albums}"));
                if total > 0 {
                    let (f, _) = by_fmt.iter().enumerate().max_by_key(|(_, p)| **p).unwrap();
                    row(ui, "Played most on", media::FORMATS[f].to_string());
                }
                if self.cfg.listen_since > 0 {
                    row(ui, "Counting since", date(self.cfg.listen_since));
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Most played").size(theme::ts(15.0)).strong().color(Color32::WHITE));
                ui.add_space(10.0);
                for n in [5u8, 10, 15] {
                    if ui.selectable_label(self.cfg.stats_top == n, format!("Top {n}")).clicked() {
                        self.cfg.stats_top = n;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (i, k) in ["Songs", "Albums", "Artists"].iter().enumerate() {
                    if ui.selectable_label(self.cfg.stats_kind == i as u8, *k).clicked() {
                        self.cfg.stats_kind = i as u8;
                    }
                }
            });
            let top = self.cfg.stats_top.clamp(5, 15) as usize;
            // (what, who, plays, album to play)
            let mut list: Vec<(String, String, u32, Option<(usize, usize)>)> = match self.cfg.stats_kind {
                0 => self
                    .albums
                    .iter()
                    .enumerate()
                    .flat_map(|(ai, a)| a.tracks.iter().enumerate().map(move |(n, &ti)| (ai, n, ti)))
                    .filter_map(|(ai, n, ti)| {
                        let p = self.plays_of(ti);
                        let t = &self.tracks[ti];
                        (p > 0).then(|| (t.title.clone(), t.artist.clone(), p, Some((ai, n))))
                    })
                    .collect(),
                1 => (0..n_albums).filter(|&a| album_plays[a] > 0).map(|a| (self.albums[a].name.clone(), self.albums[a].artist.clone(), album_plays[a], Some((a, 0)))).collect(),
                _ => {
                    let mut by: HashMap<String, u32> = HashMap::new();
                    for (a, &p) in album_plays.iter().enumerate() {
                        if p > 0 {
                            *by.entry(self.albums[a].artist.clone()).or_default() += p;
                        }
                    }
                    by.into_iter().map(|(k, p)| (k, String::new(), p, None)).collect()
                }
            };
            list.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
            list.truncate(top);
            if list.is_empty() {
                ui.label(egui::RichText::new("Nothing played yet. A song counts once half of it has been heard.").color(dim()));
            }
            let mut play = None;
            for (i, (what, who, p, at)) in list.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), if at.is_some() { Sense::click() } else { Sense::hover() });
                if resp.hovered() && at.is_some() {
                    ui.painter().rect_filled(r, 5.0, Color32::from_white_alpha(14));
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let pp = ui.painter();
                pp.text(pos2(r.left() + 18.0, r.center().y), Align2::RIGHT_CENTER, format!("{}", i + 1), theme::font(12.5), dim());
                let pr = pp.text(pos2(r.right() - 4.0, r.center().y), Align2::RIGHT_CENTER, format!("{p}×"), theme::font(12.5), dim());
                let label = if who.is_empty() { what.clone() } else { format!("{what}  ·  {who}") };
                elided(pp, pos2(r.left() + 26.0, r.center().y), &label, theme::ts(13.5), Color32::from_gray(235), pr.left() - r.left() - 36.0);
                if resp.clicked() {
                    play = *at;
                }
            }
            if let Some((ai, n)) = play {
                self.play_album(ai, n);
            }

            heading(ui, "Library");
            let count = |f: u8| fmts.iter().filter(|&&x| x == f).count();
            let cover = |a: usize| self.cover_seen.get(&self.albums[a].key).copied();
            let art = |a: usize| self.cfg.case_art.get(&self.albums[a].key).copied().unwrap_or(0);
            let full = (0..n_albums)
                .filter(|&a| (cover(a) == Some(true) || art(a) & case_art::ART_FRONT != 0) && art(a) & case_art::ART_BACK != 0 && art(a) & case_art::ART_SPINE != 0)
                .count();
            let none = (0..n_albums).filter(|&a| cover(a) == Some(false) && art(a) == 0).count();
            let unknown = (0..n_albums).filter(|&a| cover(a).is_none() && art(a) == 0).count();
            let secs: u64 = self.tracks.iter().map(|t| t.secs as u64).sum();
            let years: Vec<u32> = (0..n_albums).filter_map(|a| self.albums[a].tracks.iter().map(|&t| self.tracks[t].year).find(|&y| y > 0)).collect();
            egui::Grid::new("stats_lib").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                row(ui, "Albums", n_albums.to_string());
                row(ui, "CD / cassette / vinyl", format!("{} / {} / {}", count(CD), count(TAPE), count(VINYL)));
                row(ui, "Songs", self.tracks.len().to_string());
                row(ui, "Length of it all", long_time(secs as f64));
                row(ui, "With full case art", format!("{full}  (cover, spine and back)"));
                let pending = if unknown > 0 { format!("  ({unknown} not looked at yet)") } else { String::new() };
                row(ui, "With no art at all", format!("{none}{pending}"));
                row(ui, "With a booklet", self.cfg.booklets.values().filter(|v| !v.is_empty()).count().to_string());
                row(ui, "Never played", album_plays.iter().filter(|&&p| p == 0).count().to_string());
                if let (Some(lo), Some(hi)) = (years.iter().min(), years.iter().max()) {
                    row(ui, "Oldest / newest", format!("{lo} / {hi}"));
                    let mut dec: HashMap<u32, usize> = HashMap::new();
                    for y in &years {
                        *dec.entry(y / 10 * 10).or_default() += 1;
                    }
                    if let Some((d, n)) = dec.into_iter().max_by_key(|(d, n)| (*n, *d)) {
                        row(ui, "Most albums from", format!("the {d}s ({n})"));
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_wear() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(date(1_700_000_000), "14 November 2023");
        // dust: none for a week, then a little, more at 3 and 6 months, the most at a year
        assert_eq!(dust_of(3.0), 0.0);
        assert!((dust_of(7.0) - 0.25).abs() < 0.01 && dust_of(30.0) < 0.3);
        assert!((dust_of(90.0) - 0.5).abs() < 0.01 && (dust_of(182.0) - 0.75).abs() < 0.01);
        assert_eq!((dust_of(365.0), dust_of(2000.0)), (1.0, 1.0));
        assert_eq!(wear_of(0), 0.0);
        assert!(wear_of(100) > 0.4 && wear_of(100) < 0.6);
        assert!(wear_of(2000) < 1.0);
        assert_eq!(counts_after(600.0), 240.0);
        assert_eq!(long_time(3.0 * 3600.0 + 125.0), "3 h 2 min");
    }
}
