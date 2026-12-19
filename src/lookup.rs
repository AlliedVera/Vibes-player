//! Album details from the internet. MusicBrainz, the free music database, is searched for an
//! album; you pick which one it is (or, if Settings allow, Vibes fills in what is missing by
//! itself when it is sure), and its name, artist, year, song names and numbers are written into
//! the music files. What files can't hold is kept in Vibes's data folder: the cover picture
//! (from the Cover Art Archive), what the album comes on, and which release it was.

use super::*;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// Settings > Playback: what Vibes does by itself for albums with missing details.
pub const AUTO_MODES: [&str; 3] = ["Off", "Suggest", "Fill in by itself"];
pub const AUTO_TIPS: [&str; 3] = [
    "Only look albums up when you ask",
    "Look up albums with missing details in the background and offer what was found",
    "Look them up and fill in what is missing when the match is sure; nothing you have is changed",
];

/// One album found online.
#[derive(Clone, Default)]
pub struct Found {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: u32,
    pub country: String,
    pub formats: String,
    pub tracks: u32,
    pub score: u32,
}

#[derive(Clone)]
pub struct Song {
    pub disc: u32,
    pub track: u32,
    pub title: String,
}

/// A found album with its songs.
#[derive(Clone, Default)]
pub struct Release {
    pub found: Found,
    pub songs: Vec<Song>,
    pub discs: u32,
    /// what it comes on, if MusicBrainz says
    pub fmt: Option<u8>,
}

enum Job {
    Search { key: String, name: String, artist: String, auto: bool },
    Details { key: String, id: String, auto: bool },
}

enum ArtJob {
    Thumb(String),
    Cover(String),
}

enum Reply {
    Search { key: String, auto: bool, res: Result<Vec<Found>, String> },
    Details { key: String, auto: bool, res: Result<Release, String> },
    Thumb { id: String, img: Option<egui::ColorImage> },
    Cover { id: String, bytes: Option<Vec<u8>> },
}

/// The "which album is this?" window.
pub struct Dialog {
    key: String,
    name: String,
    artist: String,
    results: Vec<Found>,
    searching: bool,
    msg: String,
    picked: Option<String>,
    release: Option<Release>,
    loading: bool,
    use_album: bool,
    use_year: bool,
    use_titles: bool,
    use_cover: bool,
    use_format: bool,
    /// waiting for the cover to come down before applying
    cover_wait: bool,
    /// a suggestion: pick this release when the search comes back
    pub want: Option<String>,
}

/// Which of a release's details to use.
#[derive(Clone, Copy, Default)]
struct Opts {
    album: bool,
    year: bool,
    titles: bool,
    cover: bool,
    format: bool,
}

struct After {
    old_key: String,
    release_id: String,
    cover: Option<Vec<u8>>,
    fmt: Option<u8>,
}

#[derive(Default)]
pub struct Lookup {
    jobs: Option<Sender<Job>>,
    art: Option<Sender<ArtJob>>,
    rx: Option<Receiver<Reply>>,
    pub dialog: Option<Dialog>,
    /// release id -> its small cover (None: it has none)
    thumbs: HashMap<String, Option<TextureHandle>>,
    /// release id -> its full cover
    covers: HashMap<String, Vec<u8>>,
    auto_busy: bool,
    auto_next: f64,
    /// filling in by itself, waiting for the cover: (album key, release, what to use)
    auto_wait: Option<(String, Release, Opts)>,
    saving: Option<(Receiver<SaveDone>, After)>,
}

/// Where a cover found online is kept for the album with `key`.
pub fn cover_file(key: &str) -> Option<PathBuf> {
    data::data_dir().map(|d| d.join("Covers").join(format!("{:016x}.img", gen_art::seed(key))))
}

/// Lower case letters and digits only, without a leading "the": for telling whether two names
/// are the same.
fn norm(s: &str) -> String {
    let n: String = s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    n.strip_prefix("the").filter(|r| !r.is_empty()).map(String::from).unwrap_or(n)
}

fn credit(v: &serde_json::Value) -> String {
    v.as_array().map_or(String::new(), |a| a.iter().map(|c| format!("{}{}", c["name"].as_str().unwrap_or(""), c["joinphrase"].as_str().unwrap_or(""))).collect())
}

fn found_of(v: &serde_json::Value) -> Option<Found> {
    let date = v["date"].as_str().unwrap_or("");
    let media = v["media"].as_array().cloned().unwrap_or_default();
    let mut formats: Vec<String> = vec![];
    for m in &media {
        let f = m["format"].as_str().unwrap_or("?").replace("12\" ", "").replace("7\" ", "");
        if !formats.contains(&f) {
            formats.push(f);
        }
    }
    let formats = if media.len() > 1 { format!("{} × {}", media.len(), formats.join(" + ")) } else { formats.join(", ") };
    let tracks = v["track-count"].as_u64().unwrap_or_else(|| media.iter().map(|m| m["track-count"].as_u64().unwrap_or(0)).sum());
    Some(Found {
        id: v["id"].as_str()?.to_string(),
        title: v["title"].as_str().unwrap_or("").to_string(),
        artist: credit(&v["artist-credit"]),
        year: date.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0),
        country: v["country"].as_str().unwrap_or("").to_string(),
        formats,
        tracks: tracks as u32,
        score: v["score"].as_u64().unwrap_or(0) as u32,
    })
}

fn format_of(s: &str) -> Option<u8> {
    let s = s.to_lowercase();
    if s.contains("vinyl") || s.contains('"') {
        Some(media::VINYL)
    } else if s.contains("cassette") {
        Some(media::TAPE)
    } else if s.contains("cd") {
        Some(media::CD)
    } else {
        None
    }
}

fn search(name: &str, artist: &str) -> Result<Vec<Found>, String> {
    let clean = |s: &str| s.replace(['"', '\\'], " ");
    let mut q = format!("release:\"{}\"", clean(name));
    if !artist.trim().is_empty() {
        q += &format!(" AND artist:\"{}\"", clean(artist));
    }
    let v = net::get_json(&format!("https://musicbrainz.org/ws/2/release/?query={}&fmt=json&limit=15", net::enc(&q)))?;
    Ok(v["releases"].as_array().map_or(vec![], |a| a.iter().filter_map(found_of).collect()))
}

fn details(id: &str) -> Result<Release, String> {
    let v = net::get_json(&format!("https://musicbrainz.org/ws/2/release/{}?inc=recordings+artist-credits&fmt=json", net::enc(id)))?;
    let found = found_of(&v).ok_or("unexpected answer")?;
    let media = v["media"].as_array().cloned().unwrap_or_default();
    let mut songs = vec![];
    for (d, m) in media.iter().enumerate() {
        for (k, t) in m["tracks"].as_array().cloned().unwrap_or_default().iter().enumerate() {
            songs.push(Song { disc: d as u32 + 1, track: t["position"].as_u64().map_or(k as u32 + 1, |p| p as u32), title: t["title"].as_str().unwrap_or("").to_string() });
        }
    }
    let fmt = media.first().and_then(|m| m["format"].as_str()).and_then(format_of);
    Ok(Release { found, songs, discs: media.len().max(1) as u32, fmt })
}

fn cover_bytes(id: &str, size: &str) -> Option<Vec<u8>> {
    net::get(&format!("https://coverartarchive.org/release/{}/{size}", net::enc(id))).ok().filter(|b| b.len() > 100)
}

/// Which of the release's songs each of ours is: in order when there are as many, otherwise by name.
fn match_songs(ours: &[String], theirs: &[Song]) -> Vec<Option<usize>> {
    if ours.len() == theirs.len() {
        return (0..ours.len()).map(Some).collect();
    }
    let mut used = vec![false; theirs.len()];
    ours.iter()
        .map(|o| {
            let no = norm(o);
            let j = theirs.iter().enumerate().position(|(j, s)| {
                let ns = norm(&s.title);
                !used[j] && !no.is_empty() && !ns.is_empty() && (ns == no || ns.contains(&no) || no.contains(&ns))
            });
            if let Some(j) = j {
                used[j] = true;
            }
            j
        })
        .collect()
}

impl Lookup {
    /// The two helpers: one asks MusicBrainz (at most once a second, as it asks), one fetches pictures.
    fn start(&mut self, ctx: &egui::Context) {
        if self.jobs.is_some() {
            return;
        }
        let (jtx, jrx) = channel::<Job>();
        let (atx, arx) = channel::<ArtJob>();
        let (rtx, rrx) = channel::<Reply>();
        let (c1, r1) = (ctx.clone(), rtx.clone());
        std::thread::Builder::new()
            .name("musicbrainz".into())
            .spawn(move || {
                let mut last = Instant::now() - Duration::from_secs(2);
                for job in jrx {
                    let wait = Duration::from_millis(1100).saturating_sub(last.elapsed());
                    std::thread::sleep(wait);
                    last = Instant::now();
                    let reply = match job {
                        Job::Search { key, name, artist, auto } => Reply::Search { key, auto, res: search(&name, &artist) },
                        Job::Details { key, id, auto } => Reply::Details { key, auto, res: details(&id) },
                    };
                    let _ = r1.send(reply);
                    c1.request_repaint();
                }
            })
            .ok();
        let c2 = ctx.clone();
        std::thread::Builder::new()
            .name("cover art".into())
            .spawn(move || {
                for job in arx {
                    let reply = match job {
                        ArtJob::Thumb(id) => {
                            let img = cover_bytes(&id, "front-250").and_then(|b| image::load_from_memory(&b).ok()).map(|i| {
                                let i = i.resize_to_fill(120, 120, image::imageops::FilterType::Triangle).to_rgba8();
                                egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
                            });
                            Reply::Thumb { id, img }
                        }
                        ArtJob::Cover(id) => Reply::Cover { bytes: cover_bytes(&id, "front-1200").or_else(|| cover_bytes(&id, "front")), id },
                    };
                    let _ = rtx.send(reply);
                    c2.request_repaint();
                }
            })
            .ok();
        self.jobs = Some(jtx);
        self.art = Some(atx);
        self.rx = Some(rrx);
    }

    fn send(&mut self, ctx: &egui::Context, job: Job) {
        self.start(ctx);
        if let Some(t) = &self.jobs {
            let _ = t.send(job);
        }
    }

    fn send_art(&mut self, ctx: &egui::Context, job: ArtJob) {
        self.start(ctx);
        if let Some(t) = &self.art {
            let _ = t.send(job);
        }
    }

    fn want_thumb(&mut self, ctx: &egui::Context, id: &str) {
        if !self.thumbs.contains_key(id) {
            self.thumbs.insert(id.to_string(), None);
            self.send_art(ctx, ArtJob::Thumb(id.to_string()));
        }
    }
}

impl App {
    /// Albums that are missing something MusicBrainz could fill in: no tags at all, no year, or no cover.
    fn needs_details(&self, ai: usize) -> bool {
        let a = &self.albums[ai];
        let first = a.tracks.first().map(|&t| &self.tracks[t]);
        let untagged = first.is_some_and(|t| t.album.is_empty());
        let no_year = a.tracks.iter().all(|&t| self.tracks[t].year == 0);
        let no_cover = self.cover_seen.get(&a.key) == Some(&false) && !self.has_art(ai, case_art::ART_FRONT);
        untagged || no_year || no_cover
    }

    /// Opens the "which album is this?" window for an album and searches for it.
    pub(super) fn open_lookup(&mut self, ctx: &egui::Context, ai: usize) {
        let a = &self.albums[ai];
        let (name, artist) = (a.name.clone(), a.artist.clone());
        self.open_lookup_as(ctx, ai, name, artist);
    }

    /// The same, searching for `name` by `artist`.
    pub(super) fn open_lookup_as(&mut self, ctx: &egui::Context, ai: usize, name: String, artist: String) {
        let key = self.albums[ai].key.clone();
        let want = self.cfg.meta_found.get(&key).cloned();
        self.lookup.dialog = Some(Dialog {
            key: key.clone(),
            name: name.clone(),
            artist: artist.clone(),
            results: vec![],
            searching: true,
            msg: String::new(),
            picked: None,
            release: None,
            loading: false,
            use_album: true,
            use_year: true,
            use_titles: true,
            use_cover: true,
            use_format: true,
            cover_wait: false,
            want,
        });
        self.lookup.send(ctx, Job::Search { key, name, artist, auto: false });
    }

    /// The first album with a suggestion waiting, if any.
    pub(super) fn suggested_album(&self) -> Option<usize> {
        self.albums.iter().position(|a| self.cfg.meta_found.contains_key(&a.key))
    }

    /// Every frame: answers from the helpers, finished saves, and the next album to look up by itself.
    pub(super) fn lookup_tick(&mut self, ctx: &egui::Context) {
        let replies: Vec<Reply> = self.lookup.rx.as_ref().map(|r| r.try_iter().collect()).unwrap_or_default();
        for r in replies {
            self.lookup_reply(ctx, r);
        }
        if let Some((rx, _)) = &self.lookup.saving {
            if let Ok(done) = rx.try_recv() {
                let (_, after) = self.lookup.saving.take().unwrap();
                self.lookup_saved(done, after);
            }
        }
        // filling in by itself: one album every few seconds, in the background
        let now = ctx.input(|i| i.time);
        if self.cfg.meta_auto == 0 || self.lookup.auto_busy || self.lookup.saving.is_some() || now < self.lookup.auto_next || self.scan.is_some() || std::env::var("VIBES_SHOT").is_ok() {
            return;
        }
        let next = (0..self.albums.len()).find(|&ai| {
            let k = &self.albums[ai].key;
            !self.cfg.meta_checked.contains_key(k) && !self.cfg.mb_release.contains_key(k) && self.needs_details(ai)
        });
        self.lookup.auto_next = now + 3.0;
        if let Some(ai) = next {
            let a = &self.albums[ai];
            let job = Job::Search { key: a.key.clone(), name: a.name.clone(), artist: a.artist.clone(), auto: true };
            self.lookup.auto_busy = true;
            self.lookup.send(ctx, job);
        }
    }

    fn lookup_reply(&mut self, ctx: &egui::Context, r: Reply) {
        match r {
            Reply::Search { key, auto: false, res } => {
                let Some(d) = self.lookup.dialog.as_mut().filter(|d| d.key == key) else { return };
                d.searching = false;
                match res {
                    Ok(list) => {
                        d.msg = if list.is_empty() { "Nothing found. Try fewer words, or check the spelling.".into() } else { String::new() };
                        d.results = list;
                    }
                    Err(e) => d.msg = format!("Couldn't search: {e}"),
                }
                let ids: Vec<String> = d.results.iter().map(|f| f.id.clone()).collect();
                // "*" (for screenshots) picks the first
                let want = d.want.take().and_then(|w| if w == "*" { ids.first().cloned() } else { ids.contains(&w).then_some(w) });
                for id in &ids {
                    self.lookup.want_thumb(ctx, id);
                }
                if let Some(id) = want {
                    self.lookup_pick(ctx, id);
                }
            }
            Reply::Search { key, auto: true, res } => {
                let Some(ai) = self.albums.iter().position(|a| a.key == key) else {
                    self.lookup.auto_busy = false;
                    return;
                };
                let a = &self.albums[ai];
                let (name, artist, n) = (norm(&a.name), norm(&a.artist), a.tracks.len() as u32);
                // sure: the same name, the same artist and as many songs
                let sure = res.ok().and_then(|l| l.into_iter().find(|f| f.score >= 90 && norm(&f.title) == name && (artist.is_empty() || norm(&f.artist) == artist) && f.tracks == n));
                match sure {
                    Some(f) => self.lookup.send(ctx, Job::Details { key, id: f.id, auto: true }),
                    None => {
                        self.cfg.meta_checked.insert(key, 1);
                        self.lookup.auto_busy = false;
                    }
                }
            }
            Reply::Details { key, auto: false, res } => {
                let Some(d) = self.lookup.dialog.as_mut().filter(|d| d.key == key) else { return };
                d.loading = false;
                match res {
                    Ok(rel) if Some(&rel.found.id) == d.picked.as_ref() => d.release = Some(rel),
                    Ok(_) => {}
                    Err(e) => d.msg = format!("Couldn't get its songs: {e}"),
                }
            }
            Reply::Details { key, auto: true, res } => {
                self.lookup.auto_busy = false;
                let Ok(rel) = res else {
                    self.cfg.meta_checked.insert(key, 1);
                    return;
                };
                let Some(ai) = self.albums.iter().position(|a| a.key == key) else { return };
                if self.cfg.meta_auto == 1 {
                    self.cfg.meta_found.insert(key.clone(), rel.found.id.clone());
                    self.cfg.meta_checked.insert(key, 2);
                    return;
                }
                // fill in only what is missing
                let a = &self.albums[ai];
                let untagged = a.tracks.first().is_some_and(|&t| self.tracks[t].album.is_empty());
                let o = Opts {
                    album: untagged,
                    year: a.tracks.iter().all(|&t| self.tracks[t].year == 0),
                    titles: untagged,
                    cover: self.cover_seen.get(&key) == Some(&false) && !self.has_art(ai, case_art::ART_FRONT),
                    format: !self.cfg.case_format.contains_key(&key),
                };
                self.cfg.meta_checked.insert(key.clone(), 2);
                if o.cover {
                    self.lookup.auto_wait = Some((key, rel.clone(), o));
                    self.lookup.send_art(ctx, ArtJob::Cover(rel.found.id));
                } else {
                    self.apply_release(ai, &rel, o, None);
                }
            }
            Reply::Thumb { id, img } => {
                let t = img.map(|i| ctx.load_texture(format!("mb-{id}"), i, TextureOptions::LINEAR));
                self.lookup.thumbs.insert(id, t);
            }
            Reply::Cover { id, bytes } => {
                if let Some(b) = bytes {
                    self.lookup.covers.insert(id.clone(), b);
                }
                if let Some((key, rel, o)) = self.lookup.auto_wait.take_if(|(_, r, _)| r.found.id == id) {
                    if let Some(ai) = self.albums.iter().position(|a| a.key == key) {
                        let cover = self.lookup.covers.get(&id).cloned();
                        self.apply_release(ai, &rel, Opts { cover: cover.is_some(), ..o }, cover);
                    }
                }
                let ready = self.lookup.dialog.as_ref().is_some_and(|d| d.cover_wait && d.picked.as_deref() == Some(id.as_str()));
                if ready {
                    self.lookup_apply_dialog();
                }
            }
        }
    }

    fn lookup_pick(&mut self, ctx: &egui::Context, id: String) {
        let Some(d) = self.lookup.dialog.as_mut() else { return };
        if d.picked.as_ref() == Some(&id) {
            return;
        }
        d.picked = Some(id.clone());
        d.release = None;
        d.loading = true;
        let key = d.key.clone();
        self.lookup.send(ctx, Job::Details { key, id, auto: false });
    }

    /// The dialog's choices, written.
    fn lookup_apply_dialog(&mut self) {
        let Some(d) = self.lookup.dialog.as_mut() else { return };
        let Some(rel) = d.release.clone() else { return };
        d.cover_wait = false;
        let cover = if d.use_cover { self.lookup.covers.get(&rel.found.id).cloned() } else { None };
        let o = Opts { album: d.use_album, year: d.use_year, titles: d.use_titles, cover: cover.is_some(), format: d.use_format };
        let key = d.key.clone();
        d.msg = "Saving...".into();
        if let Some(ai) = self.albums.iter().position(|a| a.key == key) {
            self.apply_release(ai, &rel, o, cover);
        }
    }

    /// Writes a release's details into an album's files, in the background; the rest is kept
    /// when that is done (lookup_saved).
    fn apply_release(&mut self, ai: usize, rel: &Release, o: Opts, cover: Option<Vec<u8>>) {
        let a = &self.albums[ai];
        let ours: Vec<String> = a.tracks.iter().map(|&t| self.tracks[t].title.clone()).collect();
        let map = match_songs(&ours, &rel.songs);
        let mut jobs: Vec<(Track, TagEdit)> = vec![];
        for (k, &ti) in a.tracks.iter().enumerate() {
            let t = &self.tracks[ti];
            let mut e = TagEdit::default();
            if o.album && !rel.found.title.is_empty() {
                e.album = Some(rel.found.title.clone());
                e.album_artist = Some(rel.found.artist.clone());
                if t.artist.is_empty() || t.album.is_empty() {
                    e.artist = Some(rel.found.artist.clone());
                }
            }
            if o.year && rel.found.year > 0 {
                e.year = Some(rel.found.year);
            }
            if let (true, Some(j)) = (o.titles, map[k]) {
                let s = &rel.songs[j];
                if !s.title.is_empty() {
                    e.title = Some(s.title.clone());
                }
                e.track = Some(s.track);
                if rel.discs > 1 {
                    e.disc = Some(s.disc);
                }
            }
            let any = e.album.is_some() || e.year.is_some() || e.title.is_some() || e.track.is_some();
            if any {
                jobs.push((t.clone(), e));
            }
        }
        let after = After { old_key: a.key.clone(), release_id: rel.found.id.clone(), cover: if o.cover { cover } else { None }, fmt: if o.format { rel.fmt } else { None } };
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut errors = vec![];
            let mut updated = vec![];
            for (t, e) in &jobs {
                match write_tags(&t.path, e) {
                    Ok(()) => updated.push(read_track(&t.path)),
                    Err(err) => errors.push(format!("{}: {err}", t.path.file_name().unwrap_or_default().to_string_lossy())),
                }
            }
            let _ = tx.send(SaveDone { errors, updated });
        });
        self.lookup.saving = Some((rx, after));
    }

    /// After the files are written: the library takes the new tags, then the cover, the format
    /// and the release are kept under the album's new name.
    fn lookup_saved(&mut self, done: SaveDone, after: After) {
        let new_key = done.updated.first().map(album_key).unwrap_or(after.old_key.clone());
        if !done.updated.is_empty() {
            self.take_updated(&done.updated);
        }
        if let (Some(b), Some(path)) = (&after.cover, cover_file(&new_key)) {
            let ok = path.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&path, b).is_ok();
            if ok {
                self.covers.remove(&new_key);
                self.cover_seen.remove(&new_key);
            }
        }
        if let Some(f) = after.fmt {
            if let Some(ai) = self.albums.iter().position(|a| a.key == new_key) {
                self.set_format(ai, f);
            }
        }
        self.cfg.mb_release.insert(new_key.clone(), after.release_id);
        self.cfg.meta_found.remove(&after.old_key);
        self.cfg.meta_found.remove(&new_key);
        self.cfg.meta_checked.insert(new_key.clone(), 3);
        self.lib.dirty = true;
        match self.lookup.dialog.as_mut().filter(|d| d.key == after.old_key) {
            Some(d) if !done.errors.is_empty() => d.msg = done.errors.join("\n"),
            Some(_) => self.lookup.dialog = None,
            None if !done.errors.is_empty() => self.status = done.errors.join("; "),
            None => {}
        }
    }

    /// The "which album is this?" window, when open.
    pub(super) fn lookup_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.lookup.dialog.take() else { return };
        let Some(ai) = self.albums.iter().position(|a| a.key == d.key) else { return };
        let ours: Vec<String> = self.albums[ai].tracks.iter().map(|&t| self.tracks[t].title.clone()).collect();
        let (mut close, mut search, mut pick, mut apply) = (false, false, None, false);
        let busy = self.lookup.saving.is_some();
        let frame = egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(24, 24, 33, 248))
            .stroke(Stroke::new(1.0, Color32::from_white_alpha(EDGE)))
            .corner_radius(egui::CornerRadius::same(18))
            .inner_margin(egui::Margin::same(18))
            .shadow(egui::epaint::Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(150) });
        let width = (ctx.content_rect().width() - 60.0).clamp(360.0, 760.0);
        let height = (ctx.content_rect().height() - 120.0).clamp(240.0, 520.0);
        let thumbs = &self.lookup.thumbs;
        let modal = egui::Modal::new(egui::Id::new("album_lookup")).frame(frame).backdrop_color(Color32::from_black_alpha(120)).show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Find album details").size(18.0).strong().color(Color32::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, false, false).on_hover_text("Close (Esc)").clicked() {
                        close = true;
                    }
                });
            });
            ui.label(egui::RichText::new("Searches MusicBrainz, the free music database. Pick the album this is.").color(DIM));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Album");
                let a = ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(width * 0.34));
                ui.label("Artist");
                let b = ui.add(egui::TextEdit::singleline(&mut d.artist).desired_width(width * 0.26));
                let enter = (a.lost_focus() || b.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
                if glass_button(ui, "Search", true).clicked() || enter {
                    search = true;
                }
            });
            if d.searching {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(egui::RichText::new("Searching...").color(DIM));
                });
            }
            if !d.msg.is_empty() {
                ui.label(egui::RichText::new(&d.msg).color(Color32::from_rgb(235, 200, 150)));
            }
            ui.add_space(4.0);
            let col_w = (width - 16.0) / 2.0;
            ui.horizontal_top(|ui| {
                // what was found
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    egui::ScrollArea::vertical().id_salt("lookup_results").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                        for f in &d.results {
                            let (r, resp) = ui.allocate_exact_size(vec2(col_w - 8.0, 60.0), Sense::click());
                            let sel = d.picked.as_ref() == Some(&f.id);
                            let p = ui.painter();
                            if sel {
                                p.rect_filled(r, 8.0, accent().linear_multiply(0.45));
                            } else if resp.hovered() {
                                p.rect_filled(r, 8.0, Color32::from_white_alpha(14));
                            }
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let pic = Rect::from_min_size(r.min + vec2(6.0, 6.0), vec2(48.0, 48.0));
                            match thumbs.get(&f.id) {
                                Some(Some(t)) => {
                                    p.image(t.id(), pic, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                }
                                _ => {
                                    p.rect_filled(pic, 4.0, Color32::from_gray(45));
                                }
                            }
                            let x = pic.right() + 10.0;
                            let w = r.right() - x - 6.0;
                            elided(p, pos2(x, r.top() + 15.0), &f.title, 14.0, Color32::WHITE, w);
                            let year = if f.year > 0 { format!("  ·  {}", f.year) } else { String::new() };
                            let country = if f.country.is_empty() { String::new() } else { format!("  ·  {}", f.country) };
                            elided(p, pos2(x, r.top() + 32.0), &format!("{}{year}{country}", f.artist), 12.0, Color32::from_gray(200), w);
                            elided(p, pos2(x, r.top() + 47.0), &format!("{}  ·  {} songs", f.formats, f.tracks), 11.5, DIM, w);
                            if resp.clicked() {
                                pick = Some(f.id.clone());
                            }
                        }
                    });
                });
                ui.separator();
                // what would change
                ui.vertical(|ui| {
                    ui.set_width(col_w - 12.0);
                    let Some(rel) = d.release.clone() else {
                        let t = if d.loading { "Getting its songs..." } else { "Pick an album on the left to see what would change." };
                        ui.label(egui::RichText::new(t).color(DIM));
                        return;
                    };
                    ui.horizontal(|ui| {
                        if let Some(Some(t)) = thumbs.get(&rel.found.id) {
                            ui.add(egui::Image::new((t.id(), vec2(84.0, 84.0))).corner_radius(6));
                        }
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(&rel.found.title).size(15.0).strong().color(Color32::WHITE));
                            ui.label(egui::RichText::new(&rel.found.artist).color(Color32::from_gray(210)));
                            ui.label(egui::RichText::new(format!("{}  ·  {}", rel.found.formats, if rel.found.year > 0 { rel.found.year.to_string() } else { "no year".into() })).color(DIM));
                        });
                    });
                    ui.add_space(4.0);
                    let map = match_songs(&ours, &rel.songs);
                    let matched = map.iter().filter(|m| m.is_some()).count();
                    ui.checkbox(&mut d.use_album, "Album name and artist");
                    if rel.found.year > 0 {
                        ui.checkbox(&mut d.use_year, format!("Year: {}", rel.found.year));
                    }
                    ui.checkbox(&mut d.use_titles, format!("Song names and numbers ({matched} of {} songs matched)", ours.len()));
                    if let Some(Some(_)) = thumbs.get(&rel.found.id) {
                        ui.checkbox(&mut d.use_cover, "Cover picture");
                    }
                    if let Some(f) = rel.fmt {
                        ui.checkbox(&mut d.use_format, format!("Comes on: {}", media::FORMATS[f as usize]));
                    }
                    if d.use_titles {
                        egui::ScrollArea::vertical().id_salt("lookup_songs").max_height((height - 260.0).max(60.0)).show(ui, |ui| {
                            for (k, m) in map.iter().enumerate() {
                                let new = m.map(|j| rel.songs[j].title.as_str()).unwrap_or("(not matched, kept)");
                                let same = m.is_some_and(|j| rel.songs[j].title == ours[k]);
                                let line = if same { format!("{}. {}", k + 1, ours[k]) } else { format!("{}. {}  ->  {new}", k + 1, ours[k]) };
                                ui.label(egui::RichText::new(line).size(12.5).color(if same { DIM } else { Color32::from_gray(225) }));
                            }
                        });
                    }
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("The album, artist, year and song names go into the music files. The cover and what it comes on are kept in Vibes's data folder.").size(11.5).color(DIM));
                    ui.add_space(4.0);
                    let label = if d.cover_wait { "Getting the cover..." } else if busy { "Saving..." } else { "Use these details" };
                    if ui.add_enabled(!busy && !d.cover_wait, egui::Button::new(label)).clicked() {
                        apply = true;
                    }
                });
            });
        });
        if modal.should_close() {
            close = true;
        }
        self.lookup.dialog = if close && !busy { None } else { Some(d) };
        if search {
            if let Some(d) = self.lookup.dialog.as_mut() {
                d.searching = true;
                d.msg.clear();
                d.results.clear();
                d.picked = None;
                d.release = None;
                let job = Job::Search { key: d.key.clone(), name: d.name.clone(), artist: d.artist.clone(), auto: false };
                self.lookup.send(ctx, job);
            }
        }
        if let Some(id) = pick {
            self.lookup_pick(ctx, id);
        }
        if apply {
            let want_cover = self.lookup.dialog.as_ref().and_then(|d| d.release.as_ref().filter(|_| d.use_cover).map(|r| r.found.id.clone()));
            match want_cover.filter(|id| !self.lookup.covers.contains_key(id) && matches!(self.lookup.thumbs.get(id), Some(Some(_)))) {
                Some(id) => {
                    if let Some(d) = self.lookup.dialog.as_mut() {
                        d.cover_wait = true;
                    }
                    self.lookup.send_art(ctx, ArtJob::Cover(id));
                }
                None => self.lookup_apply_dialog(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_songs_line_up() {
        assert_eq!(norm("The Beatles"), "beatles");
        assert_eq!(norm("Beat It!"), "beatit");
        let theirs: Vec<Song> = ["Intro", "Beat It", "Thriller"].iter().map(|t| Song { disc: 1, track: 1, title: t.to_string() }).collect();
        assert_eq!(match_songs(&["a".into(), "b".into(), "c".into()], &theirs), vec![Some(0), Some(1), Some(2)]);
        assert_eq!(match_songs(&["Thriller".into(), "beat it".into()], &theirs), vec![Some(2), Some(1)]);
        assert_eq!(format_of("12\" Vinyl"), Some(media::VINYL));
        assert_eq!(format_of("Cassette"), Some(media::TAPE));
        assert_eq!(format_of("Digital Media"), None);
    }
}
