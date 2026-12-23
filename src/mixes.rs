//! The Playlists page: mixes Vibes makes from the library and from what is played (a supermix,
//! feel good, late night jazz and so on, new every day) beside the playlists you made, each with a
//! made-up cover with its name on it.

use super::*;
use crate::shelf::Playlist;
use std::collections::HashSet;
use std::path::Path;

/// The most songs in a made-up mix.
const MIX_LEN: usize = 50;
/// The fewest a mix needs to be shown.
const MIX_MIN: usize = 8;

/// One card on the page.
pub struct Mix {
    pub name: String,
    pub about: String,
    /// indexes into the library's songs
    pub songs: Vec<usize>,
    /// one of your own playlists: its place in the list
    pub own: Option<usize>,
    /// its cover's two colours and its pattern
    pub cols: [Color32; 2],
    pub style: u8,
}

#[derive(Default)]
pub struct Page {
    pub mixes: Vec<Mix>,
    /// the mix opened, by its name and whether it's your own
    pub open: Option<(String, bool)>,
    /// what the mixes were made from, so they're made again when it changes
    made_from: u64,
    /// each song's album
    album_of: Vec<Option<usize>>,
}

/// What a click on the page asks for, done once it's drawn.
enum Act {
    Open(String, bool),
    Back,
    Play(Vec<usize>, usize, bool),
    Edit(usize),
    Save(String, Vec<usize>),
    New,
}

/// What a mix's song is known to sound like.
#[derive(Clone, Copy)]
pub struct Sound {
    pub bpm: f32,
    pub minor: bool,
}

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

fn hsv(h: f32, s: f32, v: f32) -> Color32 {
    egui::ecolor::Hsva::new(h.rem_euclid(1.0), s, v, 1.0).into()
}

/// A cover's colours: from its name, or the ones a mix is known by.
fn colours(name: &str) -> ([Color32; 2], u8) {
    let h = hash(name);
    let hue = match name {
        "Supermix" => 0.83,
        "On Repeat" => 0.95,
        "Feel Good" => 0.10,
        "Late Night Jazz" | "Late Night" => 0.66,
        "Chill" => 0.47,
        "Energy Boost" => 0.01,
        "Forgotten Favourites" => 0.08,
        "Fresh in Your Library" => 0.30,
        "Never Played" => 0.58,
        _ => (h % 1000) as f32 / 1000.0,
    };
    let style = match name {
        "Supermix" => 0,
        "Late Night Jazz" | "Late Night" => 1,
        "Energy Boost" => 2,
        "Chill" => 3,
        _ => (h >> 20) as u8 % 4,
    };
    ([hsv(hue, 0.6, 0.8), hsv(hue + 0.09, 0.8, 0.26)], style)
}

/// Is a song's genre one of these (any part of it)?
fn genre_in(t: &Track, words: &[&str]) -> bool {
    let g = t.genre.to_lowercase();
    !g.is_empty() && words.iter().any(|w| g.contains(w))
}

/// Up to `n` of these, mixed, with no artist taking more than a fair share.
fn pick(mut cands: Vec<usize>, tracks: &[Track], n: usize, rng: &mut Rng) -> Vec<usize> {
    if n == 0 {
        return vec![];
    }
    rng.shuffle(&mut cands);
    let most = (n / 8).max(3);
    let mut per: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    let mut left = Vec::new();
    for i in cands {
        let a = tracks[i].artist.to_lowercase();
        let c = per.entry(a).or_default();
        if *c < most {
            *c += 1;
            out.push(i);
        } else {
            left.push(i);
        }
        if out.len() >= n {
            return out;
        }
    }
    // not enough artists: the rest after all
    out.extend(left.into_iter().take(n - out.len()));
    out
}

/// The mixes made from the library: what was played, how songs sound, their genres and years.
/// `day` changes what's picked each day.
pub fn build(tracks: &[Track], plays: &dyn Fn(&Track) -> u32, sound: &dyn Fn(&Track) -> Option<Sound>, heard: &dyn Fn(&Track) -> Option<u64>, day: u64, now: u64) -> Vec<Mix> {
    let mut out = Vec::new();
    let all: Vec<usize> = (0..tracks.len()).collect();
    let add = |name: &str, about: String, songs: Vec<usize>, out: &mut Vec<Mix>| {
        if songs.len() >= MIX_MIN {
            let (cols, style) = colours(name);
            out.push(Mix { name: name.into(), about, songs, own: None, cols, style });
        }
    };
    let rng = |name: &str| Rng::new(day ^ hash(name));
    let p: Vec<u32> = tracks.iter().map(plays).collect();
    let s: Vec<Option<Sound>> = tracks.iter().map(sound).collect();

    // Supermix: the songs played most, with others by the same artists
    let mut played: Vec<usize> = all.iter().copied().filter(|&i| p[i] > 0).collect();
    played.sort_by_key(|&i| std::cmp::Reverse(p[i]));
    {
        let mut r = rng("Supermix");
        let songs = if played.len() >= 5 {
            let top: Vec<usize> = played.iter().copied().take(80).collect();
            let artists: HashSet<String> = top.iter().map(|&i| tracks[i].artist.to_lowercase()).collect();
            let mut songs = pick(top.clone(), tracks, 30, &mut r);
            let more: Vec<usize> = all.iter().copied().filter(|i| !top.contains(i) && artists.contains(&tracks[*i].artist.to_lowercase())).collect();
            songs.extend(pick(more, tracks, MIX_LEN - songs.len(), &mut r));
            // and a few from anywhere, to find something new
            let n = MIX_LEN.saturating_sub(songs.len());
            let rest: Vec<usize> = all.iter().copied().filter(|i| !songs.contains(i)).collect();
            songs.extend(pick(rest, tracks, n, &mut r));
            r.shuffle(&mut songs);
            songs
        } else {
            pick(all.clone(), tracks, MIX_LEN, &mut r)
        };
        let about = if played.len() >= 5 { "Your favourites and more like them, all in one".to_string() } else { "A bit of everything. It learns from what you play".to_string() };
        add("Supermix", about, songs, &mut out);
    }
    // On Repeat: the most played, most first
    if played.len() >= MIX_MIN {
        add("On Repeat", "The songs you play the most".into(), played.iter().copied().take(30).collect(), &mut out);
    }
    // Feel Good: upbeat genres, or a lively tempo in a major key
    {
        const FEEL: &[&str] = &["pop", "funk", "soul", "disco", "dance", "motown", "reggae", "r&b", "rnb", "ska", "gospel", "swing", "house", "afro", "latin", "salsa"];
        let c: Vec<usize> = all.iter().copied().filter(|&i| genre_in(&tracks[i], FEEL) || s[i].is_some_and(|x| (100.0..=135.0).contains(&x.bpm) && !x.minor)).collect();
        add("Feel Good", "Upbeat songs to lift your mood".into(), pick(c, tracks, MIX_LEN, &mut rng("Feel Good")), &mut out);
    }
    // Late Night Jazz: slow jazz; with too little jazz, slow late night music
    {
        const JAZZ: &[&str] = &["jazz", "bossa", "bebop", "swing", "big band"];
        let slow = |i: usize| s[i].is_none_or(|x| x.bpm < 118.0);
        let c: Vec<usize> = all.iter().copied().filter(|&i| genre_in(&tracks[i], JAZZ) && slow(i)).collect();
        if c.len() >= MIX_MIN {
            add("Late Night Jazz", "Smooth, slow jazz for after dark".into(), pick(c, tracks, MIX_LEN, &mut rng("Late Night Jazz")), &mut out);
        } else {
            const NIGHT: &[&str] = &["jazz", "blues", "soul", "r&b", "lounge", "trip", "quiet storm", "downtempo"];
            let c: Vec<usize> = all.iter().copied().filter(|&i| (genre_in(&tracks[i], NIGHT) && slow(i)) || s[i].is_some_and(|x| x.bpm < 95.0 && x.minor)).collect();
            add("Late Night", "Slow and low, for after dark".into(), pick(c, tracks, MIX_LEN, &mut rng("Late Night")), &mut out);
        }
    }
    // Chill: calm genres or a slow tempo
    {
        const CHILL: &[&str] = &["ambient", "chill", "acoustic", "folk", "lounge", "downtempo", "lo-fi", "lofi", "new age", "singer", "easy listening", "trip"];
        let c: Vec<usize> = all.iter().copied().filter(|&i| genre_in(&tracks[i], CHILL) || s[i].is_some_and(|x| x.bpm < 90.0)).collect();
        add("Chill", "Easy listening to unwind".into(), pick(c, tracks, MIX_LEN, &mut rng("Chill")), &mut out);
    }
    // Energy Boost: loud genres at a quick tempo
    {
        const LOUD: &[&str] = &["rock", "metal", "punk", "dance", "electro", "edm", "techno", "drum", "hip hop", "hip-hop", "rap", "hard", "grunge", "trance"];
        let c: Vec<usize> = all.iter().copied().filter(|&i| (genre_in(&tracks[i], LOUD) && s[i].is_none_or(|x| x.bpm >= 112.0)) || s[i].is_some_and(|x| x.bpm >= 128.0)).collect();
        add("Energy Boost", "High tempo songs to get you going".into(), pick(c, tracks, MIX_LEN, &mut rng("Energy Boost")), &mut out);
    }
    // Forgotten Favourites: played a lot once, not heard in two months
    {
        let c: Vec<usize> = all.iter().copied().filter(|&i| p[i] >= 2 && heard(&tracks[i]).is_some_and(|h| now.saturating_sub(h) > 60 * 86_400)).collect();
        add("Forgotten Favourites", "Songs you loved and haven't heard in a while".into(), pick(c, tracks, MIX_LEN, &mut rng("Forgotten Favourites")), &mut out);
    }
    // Fresh in Your Library: the newest files
    {
        let mut c = all.clone();
        c.sort_by_key(|&i| std::cmp::Reverse(tracks[i].mtime));
        c.truncate(MIX_LEN);
        add("Fresh in Your Library", "What you added most recently".into(), c, &mut out);
    }
    // Never Played
    {
        let c: Vec<usize> = all.iter().copied().filter(|&i| p[i] == 0).collect();
        if c.len() < tracks.len() {
            add("Never Played", "Songs in your library you've never played".into(), pick(c, tracks, MIX_LEN, &mut rng("Never Played")), &mut out);
        }
    }
    // a mix for each of the decades and genres there's most of
    let mut decades: HashMap<u32, Vec<usize>> = HashMap::new();
    for &i in &all {
        if tracks[i].year >= 1900 {
            decades.entry(tracks[i].year / 10 * 10).or_default().push(i);
        }
    }
    let mut decades: Vec<(u32, Vec<usize>)> = decades.into_iter().filter(|d| d.1.len() >= 15).collect();
    decades.sort_by_key(|d| std::cmp::Reverse(d.1.len()));
    let mut decades: Vec<(u32, Vec<usize>)> = decades.into_iter().take(4).collect();
    decades.sort_by_key(|d| d.0);
    for (d, c) in decades {
        let name = if d < 2000 { format!("{}s Mix", d % 100) } else { format!("{d}s Mix") };
        let about = format!("Your music from the {}s", d);
        let songs = pick(c, tracks, MIX_LEN, &mut rng(&name));
        add(&name, about, songs, &mut out);
    }
    let mut genres: HashMap<String, (String, Vec<usize>)> = HashMap::new();
    for &i in &all {
        let g = tracks[i].genre.trim();
        if g.is_empty() || g.len() > 24 || g.chars().all(|c| c.is_ascii_digit() || c == '(' || c == ')') {
            continue;
        }
        genres.entry(g.to_lowercase()).or_insert_with(|| (g.to_string(), vec![])).1.push(i);
    }
    let mut genres: Vec<(String, Vec<usize>)> = genres.into_values().filter(|g| g.1.len() >= 15).collect();
    genres.sort_by_key(|g| std::cmp::Reverse(g.1.len()));
    for (g, c) in genres.into_iter().take(4) {
        let name = format!("{g} Mix");
        let songs = pick(c, tracks, MIX_LEN, &mut rng(&name));
        add(&name, format!("The best of your {g}"), songs, &mut out);
    }
    out
}

/// Your playlists as cards: their songs that are still in the library.
pub fn own(lists: &[Playlist], tracks: &[Track]) -> Vec<Mix> {
    let at: HashMap<&Path, usize> = tracks.iter().enumerate().map(|(i, t)| (t.path.as_path(), i)).collect();
    lists
        .iter()
        .enumerate()
        .map(|(n, l)| {
            let songs: Vec<usize> = l.tracks.iter().filter_map(|p| at.get(p.as_path()).copied()).collect();
            let (cols, style) = colours(&l.name);
            let about = match songs.len() {
                0 => "Your playlist · no songs yet".to_string(),
                1 => "Your playlist · 1 song".to_string(),
                k => format!("Your playlist · {k} songs"),
            };
            Mix { name: l.name.clone(), about, songs, own: Some(n), cols, style }
        })
        .collect()
}

/// A mix's cover, without its name (that's written on as it's shown, to stay sharp): a gradient
/// with a pattern of its own.
pub fn cover_image(cols: [Color32; 2], style: u8, seed: u64, n: usize) -> egui::ColorImage {
    let [a, b] = cols.map(|c| [c.r() as f32, c.g() as f32, c.b() as f32]);
    let mut r = Rng::new(seed);
    let mut f = || (r.next() % 1000) as f32 / 1000.0;
    // three soft lights
    let glows: Vec<(f32, f32, f32)> = (0..3).map(|_| (f(), f() * 0.7, 0.25 + f() * 0.35)).collect();
    let (cx, cy) = (0.2 + f() * 0.6, 0.15 + f() * 0.4);
    let mut px_all = vec![Color32::BLACK; n * n];
    for y in 0..n {
        for x in 0..n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            let t = ((u * 0.45 + v * 0.75) / 1.2).clamp(0.0, 1.0);
            let mut c = [0.0; 3];
            for k in 0..3 {
                c[k] = a[k] + (b[k] - a[k]) * t;
            }
            let mut light: f32 = 0.0;
            match style {
                // soft lights
                0 => {
                    for &(gx, gy, gr) in &glows {
                        let d = ((u - gx).powi(2) + (v - gy).powi(2)).sqrt() / gr;
                        light += (1.0 - d).max(0.0).powi(2) * 0.55;
                    }
                }
                // rings, like a record's grooves
                1 => {
                    let d = ((u - cx).powi(2) + (v - cy).powi(2)).sqrt();
                    light = ((d * 60.0).sin() * 0.5 + 0.5).powi(6) * 0.22 * (1.0 - d).max(0.0) + (1.0 - d * 2.2).max(0.0).powi(2) * 0.45;
                }
                // bands across
                2 => {
                    let w = u * 1.3 - v + (v * 9.0).sin() * 0.04;
                    light = ((w * 7.0).fract() - 0.5).abs() * 0.5 + (1.0 - v) * 0.15;
                }
                // waves
                _ => {
                    for k in 0..4 {
                        let yy = 0.25 + k as f32 * 0.14 + (u * 6.0 + k as f32).sin() * 0.05;
                        light += (1.0 - ((v - yy).abs() / 0.03)).max(0.0) * 0.35;
                    }
                    light += (1.0 - ((u - 0.8).powi(2) + (v - 0.1).powi(2)).sqrt() * 2.5).max(0.0) * 0.4;
                }
            }
            // darker at the foot, where the name goes
            let foot = ((v - 0.45) / 0.55).max(0.0).powf(1.6) * 0.62;
            let px: [u8; 3] = std::array::from_fn(|k| ((c[k] + (255.0 - c[k]) * light.min(1.0)) * (1.0 - foot)).clamp(0.0, 255.0) as u8);
            px_all[y * n + x] = Color32::from_rgb(px[0], px[1], px[2]);
        }
    }
    egui::ColorImage::new([n, n], px_all)
}

fn day_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) / 86_400
}

impl App {
    pub(super) fn toggle_mixes(&mut self) {
        self.lib.open = None;
        self.lib.explorer = None;
        self.mixes = match self.mixes {
            Some(_) => None,
            None => Some(Page::default()),
        };
    }

    /// The mixes again if the library, the playlists or the day changed.
    fn mixes_up_to_date(&mut self) {
        let day = day_now();
        let mut h = hash(&format!("{} {} {}", self.tracks.len(), day, self.cfg.plays.len()));
        for l in &self.cfg.playlists {
            h = h.rotate_left(7) ^ hash(&l.name) ^ l.tracks.len() as u64;
        }
        let Some(page) = self.mixes.as_mut() else { return };
        if page.made_from == h && !page.mixes.is_empty() {
            return;
        }
        page.made_from = h;
        let keys: HashMap<&str, usize> = self.albums.iter().enumerate().map(|(i, a)| (a.key.as_str(), i)).collect();
        page.album_of = self.tracks.iter().map(|t| keys.get(album_key(t).as_str()).copied()).collect();
        let plays = |t: &Track| self.cfg.plays.get(&stats::path_key(&t.path)).copied().unwrap_or(0);
        let sound = |t: &Track| self.analysis.peek(t).map(|f| Sound { bpm: f.bpm, minor: f.key.ends_with("minor") });
        let heard = |t: &Track| self.cfg.heard.get(&album_key(t)).copied();
        let now = day * 86_400;
        let mut list = own(&self.cfg.playlists, &self.tracks);
        list.extend(build(&self.tracks, &plays, &sound, &heard, day, now));
        page.mixes = list;
    }

    fn play_mix(&mut self, songs: &[usize], from: usize, shuffle: bool) {
        let mut q: Vec<Track> = songs.iter().filter_map(|&i| self.tracks.get(i).cloned()).collect();
        if q.is_empty() {
            return;
        }
        if shuffle {
            self.mix(&mut q);
            self.qi = 0;
        } else {
            self.qi = from.min(q.len() - 1);
        }
        self.queue = q;
        self.follow = false;
        self.fails = 0;
        self.play_current();
    }

    /// A mix's cover with its name written on: made the first time it's needed, one a frame.
    fn mix_cover(&mut self, ui: &Ui, m: &Mix, r: Rect, made: &mut bool) {
        let p = ui.painter();
        let key = format!("{}|{}", m.name, m.style);
        if !self.mix_art.contains_key(&key) && !*made {
            *made = true;
            let img = cover_image(m.cols, m.style, hash(&m.name), 256);
            let tex = ui.ctx().load_texture(format!("mix:{key}"), img, TextureOptions::LINEAR);
            self.mix_art.insert(key.clone(), tex);
            ui.ctx().request_repaint();
        }
        let round = (r.width() * 0.05).clamp(4.0, 12.0);
        match self.mix_art.get(&key) {
            Some(t) => {
                egui::Image::new((t.id(), r.size())).corner_radius(round).paint_at(ui, r);
            }
            None => {
                p.rect_filled(r, round, m.cols[1]);
            }
        }
        // its name, big, at the foot
        let size = (r.width() * 0.13).clamp(11.0, 34.0);
        let pad = r.width() * 0.08;
        let g = p.layout(m.name.clone(), theme::font(size), Color32::WHITE, r.width() - pad * 2.0);
        let at = pos2(r.left() + pad, r.bottom() - pad - g.size().y);
        let shade = p.layout(m.name.clone(), theme::font(size), Color32::from_black_alpha(110), r.width() - pad * 2.0);
        p.galley(at + vec2(0.0, size * 0.06), shade, Color32::from_black_alpha(110));
        p.galley(at, g, Color32::WHITE);
        // what kind it is, small, at the top
        let tag = if m.own.is_some() { "PLAYLIST" } else { "MIX" };
        p.text(r.left_top() + vec2(pad, pad * 0.9), Align2::LEFT_TOP, tag, theme::font((size * 0.42).max(9.0)), Color32::from_white_alpha(200));
    }

    /// The page: the mixes and your playlists as cards, or one opened.
    pub(super) fn mixes_view(&mut self, ui: &mut Ui, ctx: &egui::Context, area: Rect) {
        self.mixes_up_to_date();
        ui.painter().rect_filled(area, 14.0, Color32::from_black_alpha(140));
        let Some(page) = self.mixes.take() else { return };
        let mut act = None;
        if ctx.input(|i| i.key_pressed(Key::Escape)) && page.open.is_some() {
            act = Some(Act::Back);
        }
        let inner = area.shrink2(vec2(20.0, 14.0));
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("mixes").max_rect(inner));
        let open = page.open.as_ref().and_then(|(n, o)| page.mixes.iter().find(|m| &m.name == n && m.own.is_some() == *o));
        match open {
            Some(m) => self.mix_page(&mut ui, ctx, &page, m, &mut act),
            None => self.mix_cards(&mut ui, &page, &mut act),
        }
        let mut page = page;
        match act {
            Some(Act::Open(n, o)) => page.open = Some((n, o)),
            Some(Act::Back) => page.open = None,
            Some(Act::Play(songs, from, shuffle)) => self.play_mix(&songs, from, shuffle),
            Some(Act::Edit(i)) => {
                self.cfg.playlist = i.min(self.cfg.playlists.len().saturating_sub(1));
                self.cfg.setlist_open = true;
                self.mixes = None;
                return;
            }
            Some(Act::Save(name, songs)) => {
                let mut name = name;
                let mut n = 2;
                while self.cfg.playlists.iter().any(|p| p.name == name) {
                    name = format!("{} {n}", name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end());
                    n += 1;
                }
                let tracks = songs.iter().filter_map(|&i| self.tracks.get(i).map(|t| t.path.clone())).collect();
                self.cfg.playlists.push(Playlist { name: name.clone(), tracks });
                page.open = Some((name, true));
            }
            Some(Act::New) => {
                let mut k = self.cfg.playlists.len() + 1;
                while self.cfg.playlists.iter().any(|p| p.name == format!("Playlist {k}")) {
                    k += 1;
                }
                self.cfg.playlists.push(Playlist { name: format!("Playlist {k}"), tracks: vec![] });
                self.cfg.playlist = self.cfg.playlists.len() - 1;
                self.cfg.setlist_open = true;
                self.mixes = None;
                return;
            }
            None => {}
        }
        self.mixes = Some(page);
    }

    fn mix_cards(&mut self, ui: &mut Ui, page: &Page, act: &mut Option<Act>) {
        let mut made = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let w = ui.available_width();
            let gap = 18.0;
            let cols = ((w + gap) / (180.0 + gap)).floor().max(2.0);
            let cw = ((w - gap * (cols - 1.0)) / cols).floor();
            let section = |ui: &mut Ui, title: &str, sub: &str| {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(title).size(theme::ts(22.0)).strong().color(Color32::WHITE));
                ui.label(egui::RichText::new(sub).color(dim()));
                ui.add_space(10.0);
            };
            let mut grid = |ui: &mut Ui, this: &mut Self, list: Vec<&Mix>, act: &mut Option<Act>| {
                for row in list.chunks(cols as usize) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for m in row {
                            let (rect, resp) = ui.allocate_exact_size(vec2(cw, cw + 64.0), Sense::click());
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let hov = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
                            let cover = Rect::from_min_size(rect.min, vec2(cw, cw)).translate(vec2(0.0, -3.0 * hov));
                            this.mix_cover(ui, m, cover, &mut made);
                            // a play button on it when the pointer is over it
                            let play_r = Rect::from_center_size(cover.right_bottom() - vec2(30.0, 30.0), vec2(40.0, 40.0));
                            let on_play = resp.hovered() && ui.ctx().pointer_hover_pos().is_some_and(|p| play_r.contains(p));
                            if hov > 0.0 && !m.songs.is_empty() {
                                let p = ui.painter();
                                p.circle_filled(play_r.center(), 20.0, Color32::from_black_alpha((if on_play { 220.0 } else { 160.0 } * hov) as u8));
                                let c = play_r.center();
                                let tri = vec![c + vec2(-5.0, -8.0), c + vec2(9.0, 0.0), c + vec2(-5.0, 8.0)];
                                p.add(Shape::convex_polygon(tri, Color32::from_white_alpha((255.0 * hov) as u8), Stroke::NONE));
                            }
                            let p = ui.painter();
                            let name = p.layout_no_wrap(m.name.clone(), theme::font(14.0), Color32::WHITE);
                            p.with_clip_rect(rect).galley(pos2(rect.left(), cover.bottom() + 8.0 + 3.0 * hov), name, Color32::WHITE);
                            let about = p.layout(m.about.clone(), theme::font(12.0), dim(), cw);
                            p.with_clip_rect(rect).galley(pos2(rect.left(), cover.bottom() + 27.0 + 3.0 * hov), about, dim());
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.clicked() {
                                *act = Some(if on_play && !m.songs.is_empty() { Act::Play(m.songs.clone(), 0, false) } else { Act::Open(m.name.clone(), m.own.is_some()) });
                            }
                        }
                    });
                    ui.add_space(gap);
                }
            };
            section(ui, "Made for you", "Mixed from your library and what you play, new every day");
            grid(ui, self, page.mixes.iter().filter(|m| m.own.is_none()).collect(), act);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| section(ui, "Your playlists", "The ones you made"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if glass_button(ui, "New playlist", false).on_hover_text("Make a playlist, then drag songs and albums onto it").clicked() {
                        *act = Some(Act::New);
                    }
                });
            });
            let mine: Vec<&Mix> = page.mixes.iter().filter(|m| m.own.is_some()).collect();
            if mine.is_empty() {
                ui.label(egui::RichText::new("None yet. Make one with New playlist, or save a mix as one.").color(dim()));
            }
            grid(ui, self, mine, act);
        });
    }

    fn mix_page(&mut self, ui: &mut Ui, ctx: &egui::Context, page: &Page, m: &Mix, act: &mut Option<Act>) {
        let mut made = false;
        if glass_button(ui, "‹  All playlists", false).clicked() {
            *act = Some(Act::Back);
        }
        ui.add_space(10.0);
        let side = (ui.available_width() * 0.3).clamp(140.0, 230.0);
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
            self.mix_cover(ui, m, r, &mut made);
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.add_space(side * 0.18);
                ui.label(egui::RichText::new(&m.name).size(theme::ts(28.0)).strong().color(Color32::WHITE));
                ui.label(egui::RichText::new(&m.about).color(dim()));
                let secs: u32 = m.songs.iter().map(|&i| self.tracks[i].secs).sum();
                let len = if secs >= 3600 { format!("{} hr {} min", secs / 3600, secs % 3600 / 60) } else { format!("{} min", (secs + 59) / 60) };
                let n = m.songs.len();
                ui.label(egui::RichText::new(format!("{n} song{} · {len}", if n == 1 { "" } else { "s" })).color(dim()));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if !m.songs.is_empty() {
                        if glass_button(ui, "Play", true).clicked() {
                            *act = Some(Act::Play(m.songs.clone(), 0, false));
                        }
                        if glass_button(ui, "Shuffle", false).clicked() {
                            *act = Some(Act::Play(m.songs.clone(), 0, true));
                        }
                    }
                    match m.own {
                        Some(i) => {
                            if glass_button(ui, "Edit", false).on_hover_text("Open it beside the shelves, to add, move and take out songs").clicked() {
                                *act = Some(Act::Edit(i));
                            }
                        }
                        None => {
                            if glass_button(ui, "Save as playlist", false).on_hover_text("Keep today's songs as a playlist of your own").clicked() {
                                *act = Some(Act::Save(m.name.clone(), m.songs.clone()));
                            }
                        }
                    }
                });
            });
        });
        ui.add_space(14.0);
        let playing = self.audio.has_track().then(|| self.queue.get(self.qi).map(|t| t.path.clone())).flatten();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (n, &ti) in m.songs.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let t = self.tracks[ti].clone();
                let on = playing.as_ref() == Some(&t.path);
                let p = ui.painter();
                if resp.hovered() || on {
                    p.rect_filled(r, 8.0, Color32::from_white_alpha(if on { 22 } else { 12 }));
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                // its album's cover, small
                let c = Rect::from_min_size(r.left_top() + vec2(8.0, 5.0), vec2(36.0, 36.0));
                let ai = page.album_of.get(ti).copied().flatten();
                let tex = ai.and_then(|ai| {
                    self.lib.visible.insert(self.albums[ai].key.clone());
                    self.want_cover(ai);
                    self.tex_for(ai)
                });
                let p = ui.painter();
                match tex {
                    Some(id) => {
                        egui::Image::new((id, c.size())).corner_radius(4.0).paint_at(ui, c);
                    }
                    None => {
                        p.rect_filled(c, 4.0, Color32::from_white_alpha(16));
                        p.text(c.center(), Align2::CENTER_CENTER, format!("{}", n + 1), theme::font(12.0), dim());
                    }
                }
                let col = if on { accent() } else { Color32::WHITE };
                let right = r.right() - 60.0;
                let clip = p.with_clip_rect(Rect::from_min_max(r.min, pos2(right - 8.0, r.bottom())));
                clip.text(pos2(c.right() + 12.0, r.top() + 7.0), Align2::LEFT_TOP, &t.title, theme::font(14.0), col);
                let by = if t.album.is_empty() { t.artist.clone() } else { format!("{} · {}", t.artist, t.album) };
                clip.text(pos2(c.right() + 12.0, r.top() + 26.0), Align2::LEFT_TOP, by, theme::font(12.0), dim());
                p.text(pos2(r.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, format!("{}:{:02}", t.secs / 60, t.secs % 60), theme::font(12.0), dim());
                if resp.clicked() {
                    *act = Some(Act::Play(m.songs.clone(), n, false));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(i: usize, genre: &str, year: u32) -> Track {
        Track {
            path: PathBuf::from(format!("C:/m/{i}.mp3")),
            title: format!("Song {i}"),
            artist: format!("Artist {}", i % 7),
            album: format!("Album {}", i % 5),
            album_artist: String::new(),
            genre: genre.into(),
            track: 1,
            disc: 1,
            year,
            secs: 200,
            mtime: i as u64,
            size: 1,
            filled_aa: false,
        }
    }

    #[test]
    fn mixes_are_made_from_the_library() {
        let mut tracks = vec![];
        for i in 0..40 {
            tracks.push(song(i, "Jazz", 1965));
        }
        for i in 40..90 {
            tracks.push(song(i, "Funk", 1978));
        }
        let plays = |t: &Track| if t.mtime < 20 { 5 } else { 0 };
        let none = |_: &Track| None;
        let heard = |_: &Track| None;
        let m = build(&tracks, &plays, &none, &heard, 100, 100 * 86_400);
        let names: Vec<&str> = m.iter().map(|m| m.name.as_str()).collect();
        for want in ["Supermix", "On Repeat", "Feel Good", "Late Night Jazz", "Fresh in Your Library", "Never Played", "60s Mix", "70s Mix", "Jazz Mix", "Funk Mix"] {
            assert!(names.contains(&want), "{want} missing from {names:?}");
        }
        let jazz = m.iter().find(|m| m.name == "Late Night Jazz").unwrap();
        assert!(jazz.songs.iter().all(|&i| tracks[i].genre == "Jazz"));
        let feel = m.iter().find(|m| m.name == "Feel Good").unwrap();
        assert!(feel.songs.iter().all(|&i| tracks[i].genre == "Funk"));
        // no song twice in a mix
        for x in &m {
            let set: HashSet<usize> = x.songs.iter().copied().collect();
            assert_eq!(set.len(), x.songs.len(), "{}", x.name);
            assert!(x.songs.len() <= MIX_LEN);
        }
        // the same day picks the same songs
        let again = build(&tracks, &plays, &none, &heard, 100, 100 * 86_400);
        assert_eq!(m[0].songs, again[0].songs);
    }

    #[test]
    fn own_playlists_keep_the_songs_still_there() {
        let tracks = vec![song(1, "", 0), song(2, "", 0)];
        let lists = vec![Playlist { name: "Mine".into(), tracks: vec![PathBuf::from("C:/m/2.mp3"), PathBuf::from("C:/gone.mp3")] }];
        let m = own(&lists, &tracks);
        assert_eq!(m[0].songs, vec![1]);
        assert_eq!(m[0].own, Some(0));
    }
}
