//! Album details from the internet. MusicBrainz, the free music database, is searched for an
//! album; you pick which one it is (or, if Settings allow, Vibes fills in what is missing by
//! itself when it is sure), and its name, artist, year, song names and numbers are written into
//! the music files. What files can't hold is kept in Vibes's data folder: the front and back
//! pictures and booklet pages (from the Cover Art Archive), what the album comes on, and which
//! release it was.

use super::*;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// Settings > Playback: what Vibes does by itself for albums with missing details.
pub const AUTO_MODES: [&str; 3] = ["Off", "Suggest", "Fill in by itself"];
pub const AUTO_TIPS: [&str; 3] = [
    "Only look albums up when you ask",
    "Look up albums with missing details in the background and offer what was found",
    "Look them up and fill in what is missing when the match is sure, back covers, spines and discs included; nothing you have is changed",
];

/// meta_checked: what happened when an album was looked up by itself.
/// Nothing sure found, by the rules before 0.2.9: tried once more.
const CHECK_OLD_UNSURE: u8 = 1;
const CHECK_FOUND: u8 = 2;
/// details used from the album window
const CHECK_USED: u8 = 3;
const CHECK_UNSURE: u8 = 4;
/// filled in by itself, back cover looked for
const CHECK_FILLED: u8 = 6;
/// a suggestion turned down
const CHECK_NO: u8 = 7;

/// Booklet pages taken at most.
const MAX_PAGES: usize = 40;

/// One album found online.
#[derive(Clone, Default)]
pub struct Found {
    pub id: String,
    /// its release group: every edition of the same album
    pub group: String,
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
    /// the year the album first came out, in any edition
    pub first_year: u32,
    /// the Cover Art Archive has its front, its back
    pub front: bool,
    pub back: bool,
    /// Deezer's big cover picture (empty for a MusicBrainz release)
    pub cover_url: String,
    /// the barcode, to find the same edition on MusicBrainz
    pub upc: String,
    /// for a Deezer album: the same edition on MusicBrainz, for its back cover and booklet
    pub mb: String,
    /// MusicBrainz was asked about it already
    pub asked_mb: bool,
}

/// An album found on Deezer (else it is a MusicBrainz release).
fn is_dz(id: &str) -> bool {
    id.starts_with("dz:")
}

/// A small cover for a found album.
fn thumb_url(id: &str) -> String {
    match id.strip_prefix("dz:") {
        Some(n) => format!("https://api.deezer.com/album/{}/image?size=medium", net::enc(n)),
        None => format!("https://coverartarchive.org/release/{}/front-250", net::enc(id)),
    }
}

impl Release {
    /// Its release on MusicBrainz, whose pictures the Cover Art Archive keeps.
    fn caa(&self) -> &str {
        if is_dz(&self.found.id) { &self.mb } else { &self.found.id }
    }

    /// A Deezer album with what MusicBrainz knows of the same edition: its back cover, and the
    /// year the album first came out.
    fn with_mb(mut self, mb: Option<Release>) -> Release {
        self.asked_mb = true;
        if let Some(m) = mb {
            self.first_year = [m.first_year, m.found.year, self.found.year].into_iter().filter(|&y| y > 0).min().unwrap_or(0);
            self.mb = m.found.id;
            self.found.group = m.found.group;
            self.back = m.back;
            if self.fmt.is_none() {
                self.fmt = m.fmt;
            }
        }
        self
    }

    /// The year to write: when the album first came out, else this edition's.
    fn year(&self) -> u32 {
        if self.first_year > 0 { self.first_year } else { self.found.year }
    }
}

/// Who asked for a release's details.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Dialog,
    Suggest,
    Fill,
}

enum Job {
    /// `mb`: on MusicBrainz (Deezer had nothing)
    Search { key: String, seq: u32, name: String, artist: String, auto: bool, mb: bool },
    Details { key: String, id: String, mode: Mode },
    /// the MusicBrainz edition of a Deezer album: by its barcode, else by name and number of songs
    Extras { key: String, id: String, upc: String, name: String, artist: String, tracks: u32, mode: Mode },
}

/// Pictures to fetch for a release.
#[derive(Clone)]
struct PicsWant {
    id: String,
    /// Deezer's cover, if it is a Deezer album
    front_url: String,
    /// its MusicBrainz release, for the Cover Art Archive
    caa: String,
    group: String,
    front: bool,
    back: bool,
    booklet: bool,
    spine: bool,
    /// the disc, tape or record label
    media: bool,
}

/// Pictures fetched for a release.
#[derive(Clone, Default)]
struct Pics {
    front: Option<Vec<u8>>,
    back: Option<Vec<u8>>,
    /// the spine, and whether it is the end of a tray card scanned whole
    spine: Option<(Vec<u8>, bool)>,
    media: Option<Vec<u8>>,
    /// (file type, bytes) of each page, in order
    booklet: Vec<(String, Vec<u8>)>,
}

enum Reply {
    Search { key: String, seq: u32, auto: bool, res: Result<Vec<Found>, String> },
    Details { key: String, mode: Mode, res: Result<Release, String> },
    Extras { key: String, id: String, mode: Mode, mb: Option<Release> },
    /// handed on to MusicBrainz: its answer comes later
    Nothing,
    Thumb { id: String, img: Option<egui::ColorImage> },
    /// how many booklet pages the Cover Art Archive has for a release, and which other parts
    Index { id: String, pages: u32, parts: u8 },
    Pics { id: String, pics: Pics },
}

/// The "which album is this?" window.
pub struct Dialog {
    key: String,
    name: String,
    artist: String,
    /// the search being waited for; answers to older ones are dropped
    seq: u32,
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
    use_back: bool,
    use_booklet: bool,
    use_spine: bool,
    use_media: bool,
    use_format: bool,
    /// waiting for the pictures to come down before applying
    pics_wait: bool,
    /// MusicBrainz is being asked for the back cover and booklet
    extras_wait: bool,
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
    back: bool,
    booklet: bool,
    spine: bool,
    media: bool,
    format: bool,
}

struct After {
    old_key: String,
    release_id: String,
    cover: Option<Vec<u8>>,
    back: Option<Vec<u8>>,
    spine: Option<(Vec<u8>, bool)>,
    media: Option<Vec<u8>>,
    booklet: Vec<(String, Vec<u8>)>,
    fmt: Option<u8>,
    /// what meta_checked says afterwards
    checked: u8,
    /// the songs written, as they were
    old: Vec<OldSong>,
}

/// A song's details before online ones were used.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct OldSong {
    path: PathBuf,
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    year: u32,
    track: u32,
    disc: u32,
}

impl OldSong {
    fn of(t: &Track) -> Self {
        Self { path: t.path.clone(), title: t.title.clone(), artist: t.artist.clone(), album: t.album.clone(), album_artist: t.album_artist.clone(), year: t.year, track: t.track, disc: t.disc }
    }
}

/// How to put an album back as it was before online details were used.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Undo {
    songs: Vec<OldSong>,
    /// None: left alone; Some: changed, with a copy of what was there before
    cover: Option<Was<PathBuf>>,
    back: Option<Was<PathBuf>>,
    spine: Option<Was<PathBuf>>,
    media: Option<Was<PathBuf>>,
    /// booklet pages added
    pages: Vec<String>,
    /// what it came on before, if that was changed
    fmt: Option<Was<u8>>,
}

/// What something was before it was changed (None: nothing). A struct of its own, as a bare
/// Option inside an Option would read back as "not changed".
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Was<T> {
    was: Option<T>,
}

impl Undo {
    /// Two lookups in a row: undoing goes back to before the first.
    fn merge(mut self, later: Undo) -> Undo {
        for s in later.songs {
            if !self.songs.iter().any(|o| o.path == s.path) {
                self.songs.push(s);
            }
        }
        self.cover = self.cover.or(later.cover);
        self.back = self.back.or(later.back);
        self.spine = self.spine.or(later.spine);
        self.media = self.media.or(later.media);
        self.pages.extend(later.pages);
        self.fmt = self.fmt.or(later.fmt);
        self
    }
}

/// album key -> how to undo its online details; kept in the data folder.
static UNDO: std::sync::Mutex<Option<HashMap<String, Undo>>> = std::sync::Mutex::new(None);

fn undo_dir() -> Option<PathBuf> {
    data::data_dir().map(|d| d.join("Lookup undo"))
}

fn with_undo<R>(f: impl FnOnce(&mut HashMap<String, Undo>) -> R, save: bool) -> R {
    let mut g = UNDO.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(|| undo_dir().and_then(|d| std::fs::read(d.join("undo.json")).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    let r = f(m);
    if save {
        if let (Some(d), Ok(b)) = (undo_dir(), serde_json::to_vec(m)) {
            let _ = std::fs::create_dir_all(&d);
            let _ = data::write_safely(&d.join("undo.json"), &b);
        }
    }
    r
}

/// The album with `key` can be put back as it was before online details.
pub fn has_undo(key: &str) -> bool {
    with_undo(|m| m.contains_key(key), false)
}

/// The album now goes by another key.
pub fn rekey_undo(old: &str, new: &str) {
    if has_undo(old) && !has_undo(new) {
        with_undo(
            |m| {
                if let Some(u) = m.remove(old) {
                    m.insert(new.to_string(), u);
                }
            },
            true,
        );
    }
}

/// A copy of a picture about to be replaced, kept for undoing; None if there was none.
fn keep_copy(path: &std::path::Path, what: &str) -> Option<PathBuf> {
    if !path.is_file() {
        return None;
    }
    let d = undo_dir()?;
    std::fs::create_dir_all(&d).ok()?;
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let to = d.join(format!("{secs:x}-{what}"));
    std::fs::copy(path, &to).ok().map(|_| to)
}

#[derive(Default)]
pub struct Lookup {
    jobs: Option<Sender<Job>>,
    thumb_jobs: Option<Sender<String>>,
    tx: Option<Sender<Reply>>,
    rx: Option<Receiver<Reply>>,
    pub dialog: Option<Dialog>,
    /// the "Found online" list is open
    pub list: bool,
    /// release id -> its small cover (None: it has none, or not yet)
    thumbs: HashMap<String, Option<TextureHandle>>,
    /// release id -> booklet pages the Cover Art Archive has
    pages: HashMap<String, u32>,
    /// release id -> which of the spine and the disc the Cover Art Archive has
    parts: HashMap<String, u8>,
    /// a lookup by itself is on its way
    auto_busy: bool,
    auto_next: f64,
    /// filling in by itself, waiting for the pictures: (album key, release, what to use)
    auto_wait: Option<(String, Release, Opts)>,
    /// the album filling in by itself last started on
    auto_key: String,
    /// filling in by itself, waiting for MusicBrainz's back cover and first year: (album key, release)
    auto_extras: Option<(String, Release)>,
    /// albums to fill in from their suggestion, asked for in the "Found online" list
    queue: VecDeque<String>,
    /// albums filled in by itself since Vibes started
    pub filled: u32,
    /// MusicBrainz couldn't be reached: wait a while before the next lookup by itself
    backoff: bool,
    saving: Option<(Receiver<SaveDone>, After)>,
    /// putting an album back: the songs being written, and the rest to do after
    reverting: Option<(Receiver<SaveDone>, Undo, String)>,
    /// pictures found online being saved in the background, and the album last sent
    pics: Option<(Sender<PicDone>, Receiver<PicDone>)>,
    pics_busy: usize,
    pics_key: String,
}

/// Pictures found online, saved in the background: what got saved.
struct PicDone {
    key: String,
    cover: bool,
    parts: Vec<u8>,
    pages: Vec<String>,
    errors: Vec<String>,
}

impl Lookup {
    /// A window of its own is open (keys are for it, not the player).
    pub fn is_open(&self) -> bool {
        self.dialog.is_some() || self.list
    }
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

/// A name without what is in brackets at its end: "Abbey Road (Remastered)" is "Abbey Road".
fn base_title(s: &str) -> &str {
    let mut t = s.trim();
    loop {
        let Some(close) = t.chars().last().filter(|c| matches!(c, ')' | ']')) else { return t };
        let open = if close == ')' { '(' } else { '[' };
        match t.rfind(open) {
            Some(i) if i > 0 => t = t[..i].trim_end_matches([' ', '-', ':']).trim(),
            _ => return t,
        }
    }
}

/// The album and artist in a folder name like "Fleetwood Mac - Rumours (1977)" or
/// "Pyramid - 2005 - Pyramid [CBR.320]"; None if it isn't one.
fn split_folder(s: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = s.split(" - ").map(str::trim).filter(|p| !(p.len() == 4 && p.chars().all(|c| c.is_ascii_digit()))).collect();
    if parts.len() < 2 {
        return None;
    }
    let album = base_title(parts[1..].join(" - ").as_str()).to_string();
    (!album.is_empty() && !parts[0].is_empty()).then(|| (album, parts[0].to_string()))
}

fn same_title(a: &str, b: &str) -> bool {
    let (na, nb) = (norm(a), norm(b));
    !na.is_empty() && (na == nb || norm(base_title(a)) == norm(base_title(b)))
}

/// The same artist, or one is the other with more names: "Bob Marley" and "Bob Marley & The Wailers".
fn same_artist(ours: &str, theirs: &str) -> bool {
    let (a, b) = (norm(ours), norm(theirs));
    let various = |s: &str| s == "variousartists" || s == "various";
    if a == b || (various(&a) && various(&b)) {
        return true;
    }
    let (short, long) = if a.len() < b.len() { (&a, &b) } else { (&b, &a) };
    short.len() >= 4 && long.starts_with(short.as_str())
}

/// The search result that is surely this album, if one is: the same name and artist, and (when
/// the album has no artist) as many songs. One with as many songs as ours is preferred.
fn pick_sure(list: &[Found], name: &str, artist: &str, songs: u32) -> Option<Found> {
    let ok: Vec<&Found> = list
        .iter()
        .filter(|f| f.score >= 85 && same_title(name, &f.title))
        .filter(|f| if artist.trim().is_empty() { f.tracks == songs } else { same_artist(artist, &f.artist) })
        .collect();
    ok.iter().find(|f| f.tracks == songs).or(ok.first()).map(|f| (*f).clone())
}

fn credit(v: &serde_json::Value) -> String {
    v.as_array().map_or(String::new(), |a| a.iter().map(|c| format!("{}{}", c["name"].as_str().unwrap_or(""), c["joinphrase"].as_str().unwrap_or(""))).collect())
}

fn year_of(s: &str) -> u32 {
    s.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0)
}

fn found_of(v: &serde_json::Value) -> Option<Found> {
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
        group: v["release-group"]["id"].as_str().unwrap_or("").to_string(),
        title: v["title"].as_str().unwrap_or("").to_string(),
        artist: credit(&v["artist-credit"]),
        year: year_of(v["date"].as_str().unwrap_or("")),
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

const MB: &str = "https://musicbrainz.org/ws/2/release/";

/// Searches for an album: by the exact names first, then without what is in brackets, then by
/// their words in any order. `get` asks MusicBrainz, keeping to its pace.
fn search(name: &str, artist: &str, get: &mut dyn FnMut(&str) -> Result<serde_json::Value, String>) -> Result<Vec<Found>, String> {
    let quoted = |s: &str| format!("\"{}\"", s.replace(['"', '\\'], " "));
    let words = |s: &str| {
        let w: String = s.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
        format!("({})", w.split_whitespace().collect::<Vec<_>>().join(" "))
    };
    let base = base_title(name);
    let mut tries: Vec<(String, String)> = vec![(quoted(name), quoted(artist))];
    if base != name.trim() && !base.is_empty() {
        tries.push((quoted(base), quoted(artist)));
    }
    if words(base) != "()" {
        tries.push((words(base), if artist.trim().is_empty() { String::new() } else { words(artist) }));
    }
    let mut last = Ok(vec![]);
    for (n, a) in tries {
        let mut q = format!("release:{n}");
        if !artist.trim().is_empty() && a != "()" {
            q += &format!(" AND artist:{a}");
        }
        let v = get(&format!("{MB}?query={}&fmt=json&limit=25", net::enc(&q)));
        last = v.map(|v| v["releases"].as_array().map_or(vec![], |a| a.iter().filter_map(found_of).collect()));
        if last.as_ref().is_ok_and(|l: &Vec<Found>| !l.is_empty()) {
            break;
        }
    }
    last
}

fn details(id: &str, get: &mut dyn FnMut(&str) -> Result<serde_json::Value, String>) -> Result<Release, String> {
    let v = get(&format!("{MB}{}?inc=recordings+artist-credits+release-groups&fmt=json", net::enc(id)))?;
    let found = found_of(&v).ok_or("unexpected answer")?;
    let media = v["media"].as_array().cloned().unwrap_or_default();
    let mut songs = vec![];
    for (d, m) in media.iter().enumerate() {
        for (k, t) in m["tracks"].as_array().cloned().unwrap_or_default().iter().enumerate() {
            songs.push(Song { disc: d as u32 + 1, track: t["position"].as_u64().map_or(k as u32 + 1, |p| p as u32), title: t["title"].as_str().unwrap_or("").to_string() });
        }
    }
    let fmt = media.first().and_then(|m| m["format"].as_str()).and_then(format_of);
    let caa = &v["cover-art-archive"];
    Ok(Release {
        found,
        songs,
        discs: media.len().max(1) as u32,
        fmt,
        first_year: year_of(v["release-group"]["first-release-date"].as_str().unwrap_or("")),
        // unknown counts as there: asking costs little
        front: caa["front"].as_bool().unwrap_or(true),
        back: caa["back"].as_bool().unwrap_or(false),
        cover_url: String::new(),
        upc: v["barcode"].as_str().unwrap_or("").to_string(),
        mb: String::new(),
        asked_mb: true,
    })
}

/// A picture from the Cover Art Archive: `path` is like "release/<id>/front-1200".
fn caa(path: &str) -> Option<Vec<u8>> {
    net::get_pic(&format!("https://coverartarchive.org/{path}")).ok().filter(|b| b.len() > 100)
}

/// The Cover Art Archive's list of a release's pictures: (types, address of a large copy).
fn caa_index(id: &str) -> Vec<(Vec<String>, String)> {
    let Ok(body) = net::get_pic(&format!("https://coverartarchive.org/release/{}", net::enc(id))) else { return vec![] };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&body) else { return vec![] };
    v["images"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|i| {
                    let types = i["types"].as_array().map(|t| t.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                    let th = &i["thumbnails"];
                    let url = th["1200"].as_str().or(th["large"].as_str()).or(i["image"].as_str())?;
                    Some((types, url.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn booklet_urls(index: &[(Vec<String>, String)]) -> Vec<String> {
    index.iter().filter(|(t, _)| t.iter().any(|x| x == "Booklet")).map(|(_, u)| u.clone()).take(MAX_PAGES).collect()
}

fn has(t: &[String], what: &str) -> bool {
    t.iter().any(|x| x == what)
}

/// The spine: a picture of it alone, else a tray card scanned with its ends (true).
fn spine_url(index: &[(Vec<String>, String)]) -> Option<(String, bool)> {
    let alone = index.iter().find(|(t, _)| has(t, "Spine") && !has(t, "Back") && !has(t, "Front"));
    let tray = || index.iter().find(|(t, _)| has(t, "Spine") && has(t, "Back"));
    alone.map(|(_, u)| (u.clone(), false)).or_else(|| tray().map(|(_, u)| (u.clone(), true)))
}

/// The disc, tape or record label.
fn media_url(index: &[(Vec<String>, String)]) -> Option<String> {
    index.iter().find(|(t, _)| has(t, "Medium")).map(|(_, u)| u.clone())
}

/// Which of the spine and the disc the Cover Art Archive has.
fn parts_of(index: &[(Vec<String>, String)]) -> u8 {
    let mut p = 0;
    if spine_url(index).is_some() {
        p |= case_art::ART_SPINE;
    }
    if media_url(index).is_some() {
        p |= case_art::ART_MEDIA;
    }
    p
}

const DZ: &str = "https://api.deezer.com/";

/// A Deezer answer; Deezer says what went wrong inside an answer of its own.
fn dz_get(url: &str) -> Result<serde_json::Value, String> {
    let v = net::get_json_fast(url)?;
    match v.get("error") {
        Some(e) => Err(e["message"].as_str().unwrap_or("Deezer said no").to_string()),
        None => Ok(v),
    }
}

/// A song or album name without "(2004 Remaster)", " - Remastered 2011" and the like.
fn clean_name(s: &str) -> String {
    let words = ["remaster", "mono version", "stereo version"];
    let mut t = s.trim().to_string();
    loop {
        let lower = t.to_lowercase();
        let cut = if lower.ends_with(')') || lower.ends_with(']') {
            let open = if lower.ends_with(')') { '(' } else { '[' };
            lower.rfind(open).filter(|&i| i > 0 && words.iter().any(|w| lower[i..].contains(w)))
        } else {
            lower.rfind(" - ").filter(|&i| words.iter().any(|w| lower[i..].contains(w)))
        };
        match cut {
            Some(i) => t = t[..i].trim_end().to_string(),
            None => return t,
        }
    }
}

fn found_of_dz(v: &serde_json::Value, name: &str, artist: &str) -> Option<Found> {
    let title = v["title"].as_str().unwrap_or("").to_string();
    let who = v["artist"]["name"].as_str().unwrap_or("").to_string();
    let kind = match v["record_type"].as_str().unwrap_or("") {
        "compile" => "Compilation",
        "ep" => "EP",
        "single" => "Single",
        _ => "Album",
    };
    let score = match (same_title(name, &title), artist.trim().is_empty() || same_artist(artist, &who)) {
        (true, true) => 100,
        (true, false) => 70,
        _ => 50,
    };
    Some(Found { id: format!("dz:{}", v["id"].as_u64()?), title, artist: who, tracks: v["nb_tracks"].as_u64().unwrap_or(0) as u32, formats: kind.into(), score, ..Default::default() })
}

/// Searches Deezer: artist and album first, then the album alone, then all the words.
fn dz_search(name: &str, artist: &str) -> Result<Vec<Found>, String> {
    let q = |s: &str| s.replace('"', " ");
    let base = base_title(name);
    let mut tries = vec![];
    if !artist.trim().is_empty() {
        tries.push(format!("artist:\"{}\" album:\"{}\"", q(artist), q(name)));
        if base != name.trim() {
            tries.push(format!("artist:\"{}\" album:\"{}\"", q(artist), q(base)));
        }
    }
    tries.push(format!("{} {}", q(base), q(artist)).trim().to_string());
    let mut last = Ok(vec![]);
    for t in tries {
        last = dz_get(&format!("{DZ}search/album?q={}&limit=25", net::enc(&t))).map(|v| v["data"].as_array().map_or(vec![], |a| a.iter().filter_map(|x| found_of_dz(x, name, artist)).collect::<Vec<_>>()));
        if last.as_ref().is_ok_and(|l: &Vec<Found>| !l.is_empty()) {
            break;
        }
    }
    // the surest first, otherwise as Deezer ranks them
    last.map(|mut l| {
        l.sort_by_key(|f| std::cmp::Reverse(f.score));
        l
    })
}

/// A Deezer album with its songs.
fn dz_details(id: &str) -> Result<Release, String> {
    let n = net::enc(id.trim_start_matches("dz:"));
    let a = dz_get(&format!("{DZ}album/{n}"))?;
    let t = dz_get(&format!("{DZ}album/{n}/tracks?limit=500"))?;
    let songs: Vec<Song> = t["data"]
        .as_array()
        .map(|l| {
            l.iter()
                .enumerate()
                .map(|(k, s)| Song { disc: s["disk_number"].as_u64().unwrap_or(1) as u32, track: s["track_position"].as_u64().map_or(k as u32 + 1, |p| p as u32), title: clean_name(s["title"].as_str().unwrap_or("")) })
                .collect()
        })
        .unwrap_or_default();
    let discs = songs.iter().map(|s| s.disc).max().unwrap_or(1).max(1);
    let mut found = found_of_dz(&a, "", "").ok_or("unexpected answer")?;
    found.title = clean_name(&found.title);
    found.year = year_of(a["release_date"].as_str().unwrap_or(""));
    found.tracks = (songs.len() as u32).max(found.tracks);
    let cover_url = a["cover_xl"].as_str().or(a["cover_big"].as_str()).unwrap_or("").to_string();
    Ok(Release { found, songs, discs, fmt: None, first_year: 0, front: !cover_url.is_empty(), back: false, cover_url, upc: a["upc"].as_str().unwrap_or("").to_string(), mb: String::new(), asked_mb: false })
}

/// The MusicBrainz edition of a Deezer album: the one with its barcode, else one of the same
/// name with as many songs.
fn mb_extras(upc: &str, name: &str, artist: &str, tracks: u32, get: &mut dyn FnMut(&str) -> Result<serde_json::Value, String>) -> Option<Release> {
    let digits: String = upc.chars().filter(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        // a barcode can be written with or without a leading 0
        let short = digits.trim_start_matches('0');
        let q = format!("barcode:{short} OR barcode:0{short} OR barcode:00{short}");
        if let Ok(v) = get(&format!("{MB}?query={}&fmt=json&limit=5", net::enc(&q))) {
            if let Some(f) = v["releases"].as_array().and_then(|a| a.iter().filter_map(found_of).next()) {
                return details(&f.id, get).ok();
            }
        }
    }
    let list = search(name, artist, get).ok()?;
    let f = pick_sure(&list, name, artist, tracks).filter(|f| f.tracks == tracks)?;
    details(&f.id, get).ok()
}

fn fetch_pics(w: &PicsWant) -> Pics {
    let id = net::enc(&w.caa);
    let has_caa = !w.caa.is_empty();
    let index = if has_caa && (w.booklet || w.spine || w.media) { caa_index(&w.caa) } else { vec![] };
    let urls = if w.booklet { booklet_urls(&index) } else { vec![] };
    let spine_at = if w.spine { spine_url(&index) } else { None };
    let media_at = if w.media { media_url(&index) } else { None };
    std::thread::scope(|s| {
        let front = s.spawn(|| {
            if !w.front {
                return None;
            }
            // Deezer's big cover first: it answers at once
            let dz = (!w.front_url.is_empty()).then(|| net::get_pic(&w.front_url).ok().filter(|b| b.len() > 100)).flatten();
            dz.or_else(|| has_caa.then(|| caa(&format!("release/{id}/front-1200")).or_else(|| caa(&format!("release/{id}/front")))).flatten()).or_else(|| {
                // no front for this edition: the album's usual one
                (!w.group.is_empty()).then(|| caa(&format!("release-group/{}/front-1200", net::enc(&w.group)))).flatten()
            })
        });
        let back = s.spawn(|| if w.back && has_caa { caa(&format!("release/{id}/back-1200")).or_else(|| caa(&format!("release/{id}/back"))) } else { None });
        let booklet = if !urls.is_empty() {
            let got: Vec<_> = urls.iter().map(|u| s.spawn(move || net::get_pic(u).ok().filter(|b| b.len() > 100))).collect();
            urls.iter()
                .zip(got)
                .filter_map(|(u, h)| {
                    let b = h.join().ok().flatten()?;
                    let ext = if u.to_ascii_lowercase().ends_with(".png") { "png" } else { "jpg" };
                    Some((ext.to_string(), b))
                })
                .collect()
        } else {
            vec![]
        };
        let spine = s.spawn(|| spine_at.as_ref().and_then(|(u, tray)| net::get_pic(u).ok().filter(|b| b.len() > 100).map(|b| (b, *tray))));
        let media = s.spawn(|| media_at.as_ref().and_then(|u| net::get_pic(u).ok().filter(|b| b.len() > 100)));
        Pics { front: front.join().ok().flatten(), back: back.join().ok().flatten(), spine: spine.join().ok().flatten(), media: media.join().ok().flatten(), booklet }
    })
}

/// A song name for comparing: without a leading number ("01 Intro"), what is in brackets at
/// its end, and anything but letters and digits.
fn song_norm(s: &str) -> String {
    let t = s.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, ' ' | '.' | '-' | '_'));
    let mut t = base_title(if t.is_empty() { s } else { t });
    // "Song - 2011 Remaster", "Song - Live", "Song - Single Version"
    if let Some(i) = t.rfind(" - ") {
        let end = t[i..].to_lowercase();
        if ["remaster", "version", "mix", "edit", "live", "mono", "stereo", "demo", "take"].iter().any(|w| end.contains(w)) {
            t = &t[..i];
        }
    }
    norm(t)
}

/// How many letters must change to turn `a` into `b`.
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + (ca != cb) as usize).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

/// Whether two names are the same song: equal, one inside the other, or a spelling apart
/// ("Smoke Stack Lightning" and "Smokestack Lightning", "Familiy" and "Family").
fn same_song(a: &str, b: &str) -> bool {
    let (a, b) = (song_norm(a), song_norm(b));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a == b || edits(&a, &b) * 5 <= a.len().max(b.len())
}

/// A song with no real name: nothing, "Track 3", "Audio Track 03", "Unknown".
fn nameless(s: &str) -> bool {
    let n: String = s.to_lowercase().chars().filter(|c| c.is_alphabetic()).collect();
    n.is_empty() || ["track", "audiotrack", "unknown", "untitled", "piste", "titel"].contains(&n.as_str())
}

/// Which of the release's songs each of ours is: only the same song by name. A song of ours
/// without a real name takes the one at its place, if the two have as many songs.
fn match_songs(ours: &[String], theirs: &[Song]) -> Vec<Option<usize>> {
    let mut used = vec![false; theirs.len()];
    let mut map: Vec<Option<usize>> = vec![None; ours.len()];
    // the same name first, then a spelling apart
    for loose in [false, true] {
        for (k, o) in ours.iter().enumerate() {
            if map[k].is_some() || nameless(o) {
                continue;
            }
            let j = theirs.iter().enumerate().position(|(j, s)| !used[j] && if loose { same_song(o, &s.title) } else { !song_norm(o).is_empty() && song_norm(o) == song_norm(&s.title) });
            if let Some(j) = j {
                used[j] = true;
                map[k] = Some(j);
            }
        }
    }
    if ours.len() == theirs.len() {
        for (k, o) in ours.iter().enumerate() {
            if map[k].is_none() && nameless(o) && !used[k] {
                used[k] = true;
                map[k] = Some(k);
            }
        }
    }
    map
}

impl Lookup {
    /// The helpers: one asks MusicBrainz (at most once a second, as it asks), a few fetch the
    /// small covers side by side. Bigger pictures each get a helper of their own (pics).
    fn start(&mut self, ctx: &egui::Context) {
        if self.jobs.is_some() {
            return;
        }
        let (jtx, jrx) = channel::<Job>();
        let (ttx, trx) = channel::<String>();
        let (rtx, rrx) = channel::<Reply>();
        let (c1, r1) = (ctx.clone(), rtx.clone());
        std::thread::Builder::new()
            .name("musicbrainz".into())
            .spawn(move || {
                let mut last = Instant::now() - Duration::from_secs(2);
                let mut get = |url: &str| {
                    std::thread::sleep(Duration::from_millis(1050).saturating_sub(last.elapsed()));
                    let r = net::get_json_mb(url);
                    last = Instant::now();
                    r
                };
                for job in jrx {
                    let reply = match job {
                        Job::Search { key, seq, name, artist, auto, .. } => Reply::Search { key, seq, auto, res: search(&name, &artist, &mut get) },
                        Job::Details { key, id, mode } => Reply::Details { key, mode, res: details(&id, &mut get) },
                        Job::Extras { key, id, upc, name, artist, tracks, mode } => Reply::Extras { key, id, mode, mb: mb_extras(&upc, &name, &artist, tracks, &mut get) },
                    };
                    let _ = r1.send(reply);
                    c1.request_repaint();
                }
            })
            .ok();
        let trx = Arc::new(std::sync::Mutex::new(trx));
        for n in 0..6 {
            let (c, r, q) = (ctx.clone(), rtx.clone(), trx.clone());
            std::thread::Builder::new()
                .name(format!("cover art {n}"))
                .spawn(move || {
                    loop {
                        let Ok(id) = q.lock().map_err(|_| ()).and_then(|q| q.recv().map_err(|_| ())) else { return };
                        let img = net::get_pic(&thumb_url(&id)).ok().filter(|b| b.len() > 100).and_then(|b| image::load_from_memory(&b).ok()).map(|i| {
                            let i = i.resize_to_fill(120, 120, image::imageops::FilterType::Triangle).to_rgba8();
                            egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
                        });
                        let _ = r.send(Reply::Thumb { id, img });
                        c.request_repaint();
                    }
                })
                .ok();
        }
        self.jobs = Some(jtx);
        self.thumb_jobs = Some(ttx);
        self.tx = Some(rtx);
        self.rx = Some(rrx);
    }

    /// Deezer answers at once, so its jobs each get a helper of their own; MusicBrainz is asked
    /// one thing at a time, at its pace.
    fn send(&mut self, ctx: &egui::Context, job: Job) {
        self.start(ctx);
        match job {
            Job::Search { key, seq, name, artist, auto, mb: false } => {
                let mb = self.jobs.clone();
                self.spawn(ctx, move || match dz_search(&name, &artist) {
                    // nothing on Deezer: MusicBrainz may have it
                    Ok(l) if !l.is_empty() => Reply::Search { key, seq, auto, res: Ok(l) },
                    // nothing on Deezer, or Deezer can't be reached: MusicBrainz may have it
                    res => match mb {
                        Some(t) => {
                            let _ = t.send(Job::Search { key, seq, name, artist, auto, mb: true });
                            Reply::Nothing
                        }
                        None => Reply::Search { key, seq, auto, res },
                    },
                });
            }
            Job::Details { key, id, mode } if is_dz(&id) => self.spawn(ctx, move || Reply::Details { key, mode, res: dz_details(&id) }),
            job => {
                if let Some(t) = &self.jobs {
                    let _ = t.send(job);
                }
            }
        }
    }

    /// Something for the Cover Art Archive, on a helper of its own.
    fn spawn(&mut self, ctx: &egui::Context, f: impl FnOnce() -> Reply + Send + 'static) {
        self.start(ctx);
        let (Some(tx), c) = (self.tx.clone(), ctx.clone()) else { return };
        std::thread::spawn(move || {
            let _ = tx.send(f());
            c.request_repaint();
        });
    }

    fn pics(&mut self, ctx: &egui::Context, w: PicsWant) {
        self.spawn(ctx, move || Reply::Pics { id: w.id.clone(), pics: fetch_pics(&w) });
    }

    fn want_thumb(&mut self, ctx: &egui::Context, id: &str) {
        if !self.thumbs.contains_key(id) {
            self.start(ctx);
            self.thumbs.insert(id.to_string(), None);
            if let Some(t) = &self.thumb_jobs {
                let _ = t.send(id.to_string());
            }
        }
    }

    fn want_pages(&mut self, ctx: &egui::Context, id: &str) {
        if !self.pages.contains_key(id) {
            self.pages.insert(id.to_string(), 0);
            let id = id.to_string();
            self.spawn(ctx, move || {
                let index = caa_index(&id);
                Reply::Index { pages: booklet_urls(&index).len() as u32, parts: parts_of(&index), id }
            });
        }
    }
}

impl App {
    fn no_cover(&self, ai: usize) -> bool {
        self.cover_seen.get(&self.albums[ai].key) == Some(&false) && !self.has_art(ai, case_art::ART_FRONT)
    }

    /// Albums that are missing something MusicBrainz could fill in: no tags at all, no year, or
    /// no cover; when filling in by itself, no back cover either.
    fn needs_details(&self, ai: usize) -> bool {
        let a = &self.albums[ai];
        let first = a.tracks.first().map(|&t| &self.tracks[t]);
        let untagged = first.is_some_and(|t| t.album.is_empty());
        let no_year = a.tracks.iter().all(|&t| self.tracks[t].year == 0);
        let no_back = self.cfg.meta_auto == 2 && !self.has_art(ai, case_art::ART_BACK);
        untagged || no_year || self.no_cover(ai) || no_back
    }

    /// What to search for: the album's name and artist, or for files without tags, what their
    /// folder's name says.
    fn query_names(&self, ai: usize) -> (String, String) {
        let a = &self.albums[ai];
        let untagged = a.tracks.first().is_some_and(|&t| self.tracks[t].album.is_empty());
        // an untagged album is shown by an "Unknown Artist", which is no name to search for
        let no_artist = a.artist.trim().is_empty() || (untagged && a.artist == "Unknown Artist");
        match split_folder(&a.name) {
            Some(n) if untagged && no_artist => n,
            _ if no_artist => (a.name.clone(), String::new()),
            _ => (a.name.clone(), a.artist.clone()),
        }
    }

    /// What filling in by itself is doing, in words, for the spinner's tip.
    pub(super) fn lookup_busy_line(&self) -> Option<String> {
        if !self.lookup_working() {
            return None;
        }
        let name = |k: &str| self.albums.iter().find(|a| a.key == k).map(|a| format!("{} by {}", a.name, a.artist));
        let l = &self.lookup;
        let now = if let Some((k, _)) = &l.auto_extras {
            name(k).map(|n| format!("asking MusicBrainz for the back cover of {n}"))
        } else if let Some((k, _, _)) = &l.auto_wait {
            name(k).map(|n| format!("getting the pictures for {n}"))
        } else if let Some((_, a)) = &l.saving {
            name(&a.old_key).map(|n| format!("saving the details of {n}"))
        } else if l.pics_busy > 0 {
            name(&l.pics_key).map(|n| format!("saving the pictures of {n}"))
        } else if l.auto_busy {
            name(&l.auto_key).map(|n| format!("looking up {n}"))
        } else {
            None
        };
        let done = match l.filled {
            0 => String::new(),
            n => format!(" ({n} album{} done so far)", if n == 1 { "" } else { "s" }),
        };
        Some(match now {
            Some(n) => format!("Filling in missing album details{done}: {n}"),
            None => format!("Filling in missing album details found online{done}"),
        })
    }

    /// Opens the "which album is this?" window for an album and searches for it.
    pub(super) fn open_lookup(&mut self, ctx: &egui::Context, ai: usize) {
        let (name, artist) = self.query_names(ai);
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
            seq: 1,
            results: vec![],
            searching: true,
            msg: String::new(),
            picked: None,
            release: None,
            loading: false,
            use_album: true,
            use_year: true,
            use_titles: self.cfg.meta_titles,
            use_cover: true,
            use_back: true,
            use_booklet: true,
            use_format: true,
            pics_wait: false,
            extras_wait: false,
            use_spine: true,
            use_media: true,
            want,
        });
        self.lookup.send(ctx, Job::Search { key, seq: 1, name, artist, auto: false, mb: false });
    }

    /// Albums with a suggestion waiting.
    fn suggested(&self) -> Vec<usize> {
        (0..self.albums.len()).filter(|&ai| self.cfg.meta_found.contains_key(&self.albums[ai].key)).collect()
    }

    /// Filling in by itself is busy right now.
    pub(super) fn lookup_working(&self) -> bool {
        self.lookup.auto_busy || self.lookup.auto_wait.is_some() || self.lookup.auto_extras.is_some() || (self.lookup.saving.is_some() && self.lookup.dialog.is_none()) || self.lookup.pics_busy > 0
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
                self.lookup_saved(ctx, done, after);
            }
        }
        let pics: Vec<PicDone> = self.lookup.pics.as_ref().map(|(_, r)| r.try_iter().collect()).unwrap_or_default();
        for d in pics {
            self.lookup.pics_busy = self.lookup.pics_busy.saturating_sub(1);
            self.pics_saved(d);
        }
        if self.lookup.pics_busy > 0 {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if let Some((rx, _, _)) = &self.lookup.reverting {
            match rx.try_recv() {
                Ok(done) => {
                    let (_, undo, name) = self.lookup.reverting.take().unwrap();
                    self.lookup_reverted(done, undo, name);
                }
                Err(_) => ctx.request_repaint_after(Duration::from_millis(200)),
            }
        }
        // by itself: one album at a time, in the background, never while the album window is open
        let now = ctx.input(|i| i.time);
        if std::mem::take(&mut self.lookup.backoff) {
            self.lookup.auto_next = now + 60.0;
        }
        let l = &self.lookup;
        // the window only redraws when something happens: the work in progress wakes it
        if l.saving.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if l.auto_busy || l.auto_wait.is_some() || l.auto_extras.is_some() || l.saving.is_some() || l.reverting.is_some() {
            // the helpers wake it when they answer
            return;
        }
        let wanted = self.cfg.meta_auto > 0 || !l.queue.is_empty();

        if l.dialog.is_some() || now < l.auto_next || self.scan.is_some() || self.lib.ocr.is_some() || (std::env::var("VIBES_SHOT").is_ok() && std::env::var("VIBES_META_AUTO").is_err()) {
            if wanted {
                ctx.request_repaint_after(Duration::from_secs_f64((l.auto_next - now).clamp(0.5, 60.0)));
            }
            return;
        }
        self.lookup.auto_next = now + 0.3;
        // asked for in the "Found online" list
        while let Some(key) = self.lookup.queue.pop_front() {
            if let Some(id) = self.cfg.meta_found.get(&key).cloned() {
                self.lookup.auto_busy = true;
                self.lookup.auto_key = key.clone();
                self.lookup.send(ctx, Job::Details { key, id, mode: Mode::Fill });
                return;
            }
        }
        let fill = self.cfg.meta_auto == 2;
        if self.cfg.meta_auto == 0 {
            return;
        }
        // filling in by itself: what was only suggested before is used now
        if fill {
            if let Some(ai) = self.suggested().first().copied() {
                let key = self.albums[ai].key.clone();
                let id = self.cfg.meta_found[&key].clone();
                self.lookup.auto_busy = true;
                self.lookup.auto_key = key.clone();
                self.lookup.send(ctx, Job::Details { key, id, mode: Mode::Fill });
                return;
            }
        }
        // not looked up yet, or nothing was sure by the old, stricter rules
        let next = (0..self.albums.len()).find(|&ai| {
            let k = &self.albums[ai].key;
            matches!(self.cfg.meta_checked.get(k), None | Some(&CHECK_OLD_UNSURE)) && !self.cfg.mb_release.contains_key(k) && self.needs_details(ai)
        });
        if let Some(ai) = next {
            let (name, artist) = self.query_names(ai);
            let job = Job::Search { key: self.albums[ai].key.clone(), seq: 0, name, artist, auto: true, mb: false };
            self.lookup.auto_busy = true;
            self.lookup.auto_key = self.albums[ai].key.clone();
            self.lookup.send(ctx, job);
            return;
        }
        // filling in by itself: albums matched before, for what they still miss (a back cover)
        if fill {
            let next = (0..self.albums.len()).find(|&ai| {
                let k = &self.albums[ai].key;
                self.cfg.mb_release.contains_key(k) && self.cfg.meta_checked.get(k) != Some(&CHECK_FILLED) && self.needs_details(ai)
            });
            if let Some(ai) = next {
                let key = self.albums[ai].key.clone();
                let id = self.cfg.mb_release[&key].clone();
                self.lookup.auto_busy = true;
                self.lookup.auto_key = key.clone();
                self.lookup.send(ctx, Job::Details { key, id, mode: Mode::Fill });
                return;
            }
        }
        // nothing to do now: look again in a while (new albums, a change of setting)
        self.lookup.auto_next = now + 20.0;
        if wanted {
            ctx.request_repaint_after(Duration::from_secs(20));
        }
    }

    fn lookup_reply(&mut self, ctx: &egui::Context, r: Reply) {
        match r {
            Reply::Search { key, seq, auto: false, res } => {
                let Some(d) = self.lookup.dialog.as_mut().filter(|d| d.key == key && d.seq == seq) else { return };
                d.searching = false;
                match res {
                    Ok(list) => {
                        d.msg = if list.is_empty() { "Nothing found. Try fewer words, or check the spelling.".into() } else { String::new() };
                        d.results = list;
                    }
                    Err(e) => d.msg = format!("Couldn't search: {e}"),
                }
                let ids: Vec<String> = d.results.iter().map(|f| f.id.clone()).collect();
                // the suggestion, else the one that is surely it, else the best: its details come
                // at once ("*", for screenshots, picks the first)
                let want = d.want.take().and_then(|w| if w == "*" { ids.first().cloned() } else { ids.contains(&w).then_some(w) });
                let n = self.albums.iter().find(|a| a.key == key).map_or(0, |a| a.tracks.len() as u32);
                let best = want.or_else(|| pick_sure(&d.results, &d.name, &d.artist, n).map(|f| f.id)).or_else(|| ids.first().cloned());
                for id in &ids {
                    self.lookup.want_thumb(ctx, id);
                }
                if let Some(id) = best {
                    self.lookup_pick(ctx, id);
                }
            }
            Reply::Search { key, auto: true, res, .. } => {
                let Some(ai) = self.albums.iter().position(|a| a.key == key) else {
                    self.lookup.auto_busy = false;
                    return;
                };
                let (name, artist) = self.query_names(ai);
                let songs = self.albums[ai].tracks.len() as u32;
                let list = match res {
                    Ok(l) => l,
                    Err(e) => {
                        if std::env::var("VIBES_LOOKUP_LOG").is_ok() {
                            eprintln!("search failed: {e}");
                        }
                        // not an answer about this album: try it again later
                    self.lookup.auto_busy = false;
                        self.lookup.backoff = true;
                        return;
                    }
                };
                if std::env::var("VIBES_LOOKUP_LOG").is_ok() {
                    eprintln!("searched {name:?} by {artist:?} ({songs} songs): {:?}", list.iter().take(5).map(|f| format!("{} / {} / {} songs / {}", f.title, f.artist, f.tracks, f.score)).collect::<Vec<_>>());
                }
                match pick_sure(&list, &name, &artist, songs) {
                    Some(f) => {
                        let mode = if self.cfg.meta_auto == 2 { Mode::Fill } else { Mode::Suggest };
                        self.lookup.send(ctx, Job::Details { key, id: f.id, mode });
                    }
                    None => {
                        self.cfg.meta_checked.insert(key, CHECK_UNSURE);
                        self.lookup.auto_busy = false;
                    }
                }
            }
            Reply::Details { key, mode: Mode::Dialog, res } => {
                let ai = self.albums.iter().position(|a| a.key == key);
                let (has_back, has_booklet) = ai.map_or((false, false), |ai| (self.has_art(ai, case_art::ART_BACK), self.has_booklet(ai)));
                let (has_spine, has_media) = ai.map_or((false, false), |ai| (self.has_art(ai, case_art::ART_SPINE), self.has_art(ai, case_art::ART_MEDIA)));
                let Some(d) = self.lookup.dialog.as_mut().filter(|d| d.key == key) else { return };
                match res {
                    Ok(rel) if Some(&rel.found.id) == d.picked.as_ref() => {
                        d.loading = false;
                        // what you made yourself is kept unless you ask
                        d.use_back = !has_back;
                        d.use_booklet = !has_booklet;
                        d.use_spine = !has_spine;
                        d.use_media = !has_media;
                        // a Deezer album: its back cover and booklet are looked for on MusicBrainz meanwhile
                        let extras = (is_dz(&rel.found.id) && !rel.asked_mb).then(|| Job::Extras { key: key.clone(), id: rel.found.id.clone(), upc: rel.upc.clone(), name: d.name.clone(), artist: d.artist.clone(), tracks: rel.found.tracks, mode: Mode::Dialog });
                        d.extras_wait = extras.is_some();
                        d.release = Some(rel);
                        if let Some(job) = extras {
                            self.lookup.send(ctx, job);
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        d.loading = false;
                        d.msg = format!("Couldn't get its songs: {e}");
                    }
                }
            }
            Reply::Details { key, mode, res } => {
                self.lookup.auto_busy = false;
                let rel = match res {
                    Ok(r) => r,
                    // the album is gone from MusicBrainz or Deezer
                    Err(e) if e.contains("404") || e.to_lowercase().contains("no data") => {
                        self.cfg.meta_found.remove(&key);
                        let c = if self.cfg.mb_release.contains_key(&key) { CHECK_FILLED } else { CHECK_UNSURE };
                        self.cfg.meta_checked.insert(key, c);
                        return;
                    }
                    Err(e) => {
                        if std::env::var("VIBES_LOOKUP_LOG").is_ok() {
                            eprintln!("details failed: {e}");
                        }
                        // most likely no connection: the album is tried again later
                        self.lookup.backoff = true;
                        self.lookup.queue.retain(|k| *k != key);
                        return;
                    }
                };
                let Some(ai) = self.albums.iter().position(|a| a.key == key) else { return };
                if mode == Mode::Suggest {
                    self.cfg.meta_found.insert(key.clone(), rel.found.id.clone());
                    self.cfg.meta_checked.insert(key, CHECK_FOUND);
                    return;
                }
                // a Deezer album: MusicBrainz is asked (in the background, it is slow) for its back
                // cover and first year, when those are missing
                let a = &self.albums[ai];
                let exact = rel.found.tracks as usize == a.tracks.len();
                let no_year = a.tracks.iter().all(|&t| self.tracks[t].year == 0);
                if is_dz(&rel.found.id) && !rel.asked_mb && (no_year || (exact && !self.has_art(ai, case_art::ART_BACK))) {
                    let (name, artist) = self.query_names(ai);
                    let job = Job::Extras { key: key.clone(), id: rel.found.id.clone(), upc: rel.upc.clone(), name, artist, tracks: rel.found.tracks, mode: Mode::Fill };
                    self.lookup.auto_extras = Some((key, rel));
                    self.lookup.send(ctx, job);
                    return;
                }
                self.fill_release(ctx, ai, rel);
            }
            Reply::Extras { key, id, mode: Mode::Fill, mb } => {
                let Some((k, rel)) = self.lookup.auto_extras.take_if(|(k, r)| *k == key && r.found.id == id) else { return };
                if let Some(ai) = self.albums.iter().position(|a| a.key == k) {
                    self.fill_release(ctx, ai, rel.with_mb(mb));
                }
            }
            Reply::Extras { key, id, mb, .. } => {
                let caa = {
                    let Some(d) = self.lookup.dialog.as_mut().filter(|d| d.key == key) else { return };
                    let Some(rel) = d.release.take_if(|r| r.found.id == id) else { return };
                    d.extras_wait = false;
                    let rel = rel.with_mb(mb);
                    let caa = rel.caa().to_string();
                    d.release = Some(rel);
                    caa
                };
                if !caa.is_empty() {
                    self.lookup.want_pages(ctx, &caa);
                }
            }
            Reply::Nothing => {}
            Reply::Thumb { id, img } => {
                let t = img.map(|i| ctx.load_texture(format!("mb-{id}"), i, TextureOptions::LINEAR));
                self.lookup.thumbs.insert(id, t);
            }
            Reply::Index { id, pages, parts } => {
                self.lookup.pages.insert(id.clone(), pages);
                self.lookup.parts.insert(id, parts);
            }
            Reply::Pics { id, pics } => {
                if let Some((key, rel, o)) = self.lookup.auto_wait.take_if(|(_, r, _)| r.found.id == id) {
                    match self.albums.iter().position(|a| a.key == key) {
                        Some(ai) => {
                            let o = Opts { cover: pics.front.is_some(), back: pics.back.is_some(), spine: pics.spine.is_some(), media: pics.media.is_some(), ..o };
                            self.apply_release(ai, &rel, o, pics, CHECK_FILLED);
                        }
                        None => {
                            self.cfg.meta_checked.insert(key, CHECK_FILLED);
                        }
                    }
                } else if self.lookup.dialog.as_ref().is_some_and(|d| d.pics_wait && d.picked.as_deref() == Some(id.as_str())) {
                    self.lookup_apply_dialog(pics);
                }
            }
        }
    }

    /// Fills in what an album is missing from a release found for it by itself; song names only
    /// from an edition with as many songs.
    fn fill_release(&mut self, ctx: &egui::Context, ai: usize, rel: Release) {
        let key = self.albums[ai].key.clone();
        {
                let a = &self.albums[ai];
                let exact = rel.found.tracks as usize == a.tracks.len();
                let untagged = a.tracks.first().is_some_and(|&t| self.tracks[t].album.is_empty());
                let o = Opts {
                    album: untagged,
                    year: a.tracks.iter().all(|&t| self.tracks[t].year == 0),
                    titles: untagged && exact && self.cfg.meta_titles,
                    cover: rel.front && self.no_cover(ai),
                    // a back from another edition would list other songs
                    back: rel.back && exact && !self.has_art(ai, case_art::ART_BACK),
                    booklet: false,
                    // whether it has these is only known once asked; from the same edition only
                    spine: exact && !rel.caa().is_empty() && !self.has_art(ai, case_art::ART_SPINE),
                    media: exact && !rel.caa().is_empty() && !self.has_art(ai, case_art::ART_MEDIA),
                    format: !self.cfg.case_format.contains_key(&key),
                };
                if o.cover || o.back || o.spine || o.media {
                    let w = PicsWant { id: rel.found.id.clone(), front_url: rel.cover_url.clone(), caa: rel.caa().to_string(), group: rel.found.group.clone(), front: o.cover, back: o.back, booklet: false, spine: o.spine, media: o.media };
                    self.lookup.auto_wait = Some((key, rel, o));
                    self.lookup.pics(ctx, w);
                } else {
                    self.apply_release(ai, &rel, o, Pics::default(), CHECK_FILLED);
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
        d.extras_wait = false;
        if !is_dz(&id) {
            self.lookup.want_pages(ctx, &id);
        }
        self.lookup.send(ctx, Job::Details { key, id, mode: Mode::Dialog });
    }

    /// The dialog's choices, written.
    fn lookup_apply_dialog(&mut self, pics: Pics) {
        let Some(d) = self.lookup.dialog.as_mut() else { return };
        let Some(rel) = d.release.clone() else { return };
        d.pics_wait = false;
        let o = Opts {
            album: d.use_album,
            year: d.use_year,
            titles: d.use_titles,
            cover: d.use_cover && pics.front.is_some(),
            back: d.use_back && pics.back.is_some(),
            booklet: d.use_booklet && !pics.booklet.is_empty(),
            spine: d.use_spine && pics.spine.is_some(),
            media: d.use_media && pics.media.is_some(),
            format: d.use_format,
        };
        let key = d.key.clone();
        d.msg = "Saving...".into();
        if let Some(ai) = self.albums.iter().position(|a| a.key == key) {
            self.apply_release(ai, &rel, o, pics, CHECK_USED);
        }
    }

    /// Writes a release's details into an album's files, in the background; the rest is kept
    /// when that is done (lookup_saved).
    fn apply_release(&mut self, ai: usize, rel: &Release, o: Opts, pics: Pics, checked: u8) {
        let a = &self.albums[ai];
        let ours: Vec<String> = a.tracks.iter().map(|&t| self.tracks[t].title.clone()).collect();
        let map = match_songs(&ours, &rel.songs);
        let year = rel.year();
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
            if o.year && year > 0 {
                e.year = Some(year);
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
        let after = After {
            old_key: a.key.clone(),
            release_id: rel.found.id.clone(),
            cover: pics.front.filter(|_| o.cover),
            back: pics.back.filter(|_| o.back),
            spine: pics.spine.filter(|_| o.spine),
            media: pics.media.filter(|_| o.media),
            booklet: if o.booklet { pics.booklet } else { vec![] },
            fmt: if o.format { rel.fmt } else { None },
            checked,
            old: jobs.iter().map(|(t, _)| OldSong::of(t)).collect(),
        };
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

    /// After the files are written: the library takes the new tags, then the pictures, the format
    /// and the release are kept under the album's new name.
    fn lookup_saved(&mut self, ctx: &egui::Context, done: SaveDone, after: After) {
        let new_key = done.updated.first().map(album_key).unwrap_or(after.old_key.clone());
        if !done.updated.is_empty() {
            self.take_updated(&done.updated);
        }
        let errors = done.errors;
        let mut undo = Undo { songs: after.old.clone(), ..Default::default() };
        let ai = self.albums.iter().position(|a| a.key == new_key);
        if let (Some(f), Some(ai)) = (after.fmt, ai) {
            undo.fmt = Some(Was { was: self.cfg.case_format.get(&new_key).copied() });
            self.set_format(ai, f);
        }
        // the pictures are cut, written as PNG and copied for undo in the background: big
        // pictures on a data folder on the network would make the screen stutter
        let (fmt, had) = match ai {
            Some(ai) => (self.fmt_of(ai), [case_art::ART_BACK, case_art::ART_SPINE, case_art::ART_MEDIA].map(|p| self.has_art(ai, p))),
            None => (0, [false; 3]),
        };
        let (cover, back, spine, media, booklet) = match ai {
            Some(_) => (after.cover.clone(), after.back.clone(), after.spine.clone(), after.media.clone(), after.booklet.clone()),
            None => (after.cover.clone(), None, None, None, vec![]),
        };
        let pages_now = self.cfg.booklets.get(&new_key).cloned().unwrap_or_default();
        let (old_key, key) = (after.old_key.clone(), new_key.clone());
        let tx = self.lookup.pics.get_or_insert_with(channel).0.clone();
        self.lookup.pics_busy += 1;
        self.lookup.pics_key = new_key.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let mut d = PicDone { key: key.clone(), cover: false, parts: vec![], pages: vec![], errors: vec![] };
            if let (Some(b), Some(path)) = (&cover, cover_file(&key)) {
                undo.cover = Some(Was { was: keep_copy(&path, "cover.img") });
                d.cover = path.parent().is_some_and(|p| std::fs::create_dir_all(p).is_ok()) && std::fs::write(&path, b).is_ok();
            }
            let parts = [(case_art::ART_BACK, back.map(|b| (b, false)), had[0], "back.png", "Back cover"), (case_art::ART_SPINE, spine, had[1], "spine.png", "Spine"), (case_art::ART_MEDIA, media.map(|b| (b, false)), had[2], "media.png", "Disc")];
            for (part, pic, had, copy, label) in parts {
                let Some((b, tray)) = pic else { continue };
                let was = Some(Was { was: case_art::art_path(&key, part).filter(|_| had).and_then(|p| keep_copy(&p, copy)) });
                match part {
                    case_art::ART_BACK => undo.back = was,
                    case_art::ART_SPINE => undo.spine = was,
                    _ => undo.media = was,
                }
                match case_art::make_part_picture(&key, fmt, part, &b, tray) {
                    Ok(()) => d.parts.push(part),
                    Err(e) => d.errors.push(format!("{label}: {e}")),
                }
            }
            if !booklet.is_empty() {
                let (names, err) = crate::booklet::write_pages(&key, &pages_now, booklet);
                undo.pages = names.clone();
                d.pages = names;
                if let Some(e) = err {
                    d.errors.push(format!("Booklet: {e}"));
                }
            }
            if !undo.songs.is_empty() || undo.cover.is_some() || undo.back.is_some() || undo.spine.is_some() || undo.media.is_some() || !undo.pages.is_empty() || undo.fmt.is_some() {
                let nk = key.clone();
                with_undo(
                    move |m| {
                        let before = m.remove(&old_key).or_else(|| m.remove(&nk));
                        m.insert(nk, match before {
                            Some(b) => b.merge(undo),
                            None => undo,
                        });
                    },
                    true,
                );
            }
            let _ = tx.send(d);
            ctx2.request_repaint();
        });
        self.cfg.mb_release.insert(new_key.clone(), after.release_id);
        self.cfg.meta_found.remove(&after.old_key);
        self.cfg.meta_found.remove(&new_key);
        self.cfg.meta_checked.insert(new_key.clone(), after.checked);
        if after.checked == CHECK_FILLED {
            self.lookup.filled += 1;
        }
        self.lib.dirty = true;
        match self.lookup.dialog.as_mut().filter(|d| d.key == after.old_key) {
            Some(d) if !errors.is_empty() => d.msg = errors.join("\n"),
            Some(_) => self.lookup.dialog = None,
            None if !errors.is_empty() => self.status = errors.join("; "),
            None => {}
        }
    }

    /// The pictures found online are saved: they go on the case, a back's names are read.
    fn pics_saved(&mut self, d: PicDone) {
        if d.cover {
            self.covers.remove(&d.key);
            self.cover_seen.remove(&d.key);
        }
        for p in d.parts {
            self.part_picture_saved(&d.key, p);
        }
        if !d.pages.is_empty() {
            self.cfg.booklets.entry(d.key.clone()).or_default().extend(d.pages);
        }
        self.lib.dirty = true;
        if !d.errors.is_empty() {
            self.status = d.errors.join("; ");
        }
    }
    /// For trying undo without the internet: VIBES_FAKE_RELEASE=picture uses made-up details
    /// (that picture as front and back) for the first album.
    pub(super) fn lookup_fake(&mut self) {
        let Ok(pic) = std::env::var("VIBES_FAKE_RELEASE") else { return };
        let Some(a) = self.albums.first() else { return };
        let songs: Vec<Song> = a.tracks.iter().enumerate().map(|(i, &t)| Song { disc: 1, track: i as u32 + 1, title: self.tracks[t].title.to_uppercase() }).collect();
        let found = Found { id: "fake".into(), title: "Made Up Album".into(), artist: "Made Up Artist".into(), year: 1977, tracks: songs.len() as u32, ..Default::default() };
        let fmt = if std::env::var("VIBES_FAKE_FMT").is_ok_and(|v| v == "cd") { media::CD } else { media::VINYL };
        let rel = Release { found, songs, discs: 1, fmt: Some(fmt), first_year: 1977, front: true, back: true, asked_mb: true, ..Default::default() };
        let bytes = std::fs::read(pic).ok();
        let pics = Pics { front: bytes.clone(), back: bytes.clone(), spine: bytes.clone().map(|b| (b, true)), media: bytes, ..Default::default() };
        let o = Opts { album: true, year: true, titles: true, cover: true, back: true, spine: true, media: true, format: true, ..Default::default() };
        self.apply_release(0, &rel, o, pics, CHECK_USED);
    }

    /// Puts an album back as it was before online details were used: its songs' details in the
    /// files first (in the background), then its pictures (lookup_reverted). It isn't filled in
    /// by itself again.
    pub(super) fn undo_lookup(&mut self, ai: usize) {
        if self.lookup.reverting.is_some() || self.lookup.saving.is_some() || self.lookup.pics_busy > 0 {
            self.status = "Wait a moment: album details are being saved".into();
            return;
        }
        let key = self.albums[ai].key.clone();
        let Some(undo) = with_undo(|m| m.remove(&key), true) else { return };
        let name = self.albums[ai].name.clone();
        let songs = undo.songs.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut errors = vec![];
            let mut updated = vec![];
            for s in &songs {
                if !s.path.is_file() {
                    continue;
                }
                let e = TagEdit {
                    title: Some(s.title.clone()),
                    artist: Some(s.artist.clone()),
                    album: Some(s.album.clone()),
                    album_artist: Some(s.album_artist.clone()),
                    year: Some(s.year),
                    track: Some(s.track),
                    disc: Some(s.disc),
                    ..Default::default()
                };
                match write_tags(&s.path, &e) {
                    Ok(()) => updated.push(read_track(&s.path)),
                    Err(err) => errors.push(format!("{}: {err}", s.path.file_name().unwrap_or_default().to_string_lossy())),
                }
            }
            let _ = tx.send(SaveDone { errors, updated });
        });
        self.status = format!("Putting {name} back as it was...");
        self.lookup.reverting = Some((rx, undo, key));
    }

    fn lookup_reverted(&mut self, done: SaveDone, undo: Undo, old_key: String) {
        let key = done.updated.first().map(album_key).unwrap_or(old_key.clone());
        if !done.updated.is_empty() {
            self.take_updated(&done.updated);
        }
        // the pictures may still be under either name: the one used is taken away from both,
        // and what was there before copied back under the album's name now
        let keys = [old_key.clone(), key.clone()];
        let put_back = |copy: &Option<PathBuf>, path: &dyn Fn(&str) -> Option<PathBuf>| {
            for k in &keys {
                if let Some(p) = path(k) {
                    let _ = std::fs::remove_file(p);
                }
            }
            if let (Some(c), Some(to)) = (copy, path(&key)) {
                if std::fs::copy(c, &to).is_ok() {
                    let _ = std::fs::remove_file(c);
                }
            }
        };
        if let Some(c) = &undo.cover {
            put_back(&c.was, &|k| cover_file(k));
            for k in &keys {
                self.covers.remove(k);
                self.cover_seen.remove(k);
            }
        }
        if let Some(c) = &undo.back {
            put_back(&c.was, &|k| case_art::art_path(k, case_art::ART_BACK));
            for k in &keys {
                self.lib.forget_art(&(k.clone(), case_art::ART_BACK));
                if let Some(m) = self.cfg.case_art.get_mut(k) {
                    *m &= !case_art::ART_BACK;
                }
                self.cfg.case_spots.remove(k);
            }
            if c.was.is_some() {
                *self.cfg.case_art.entry(key.clone()).or_default() |= case_art::ART_BACK;
                self.queue_ocr(&key);
            }
        }
        for (c, part) in [(&undo.spine, case_art::ART_SPINE), (&undo.media, case_art::ART_MEDIA)] {
            let Some(c) = c else { continue };
            put_back(&c.was, &|k| case_art::art_path(k, part));
            for k in &keys {
                self.lib.forget_art(&(k.clone(), part));
                if let Some(m) = self.cfg.case_art.get_mut(k) {
                    *m &= !part;
                }
            }
            if c.was.is_some() {
                *self.cfg.case_art.entry(key.clone()).or_default() |= part;
            }
        }
        if !undo.pages.is_empty() {
            for k in &keys {
                if let Some(list) = self.cfg.booklets.get_mut(k) {
                    list.retain(|p| !undo.pages.contains(p));
                    if list.is_empty() {
                        self.cfg.booklets.remove(k);
                    }
                }
            }
            if let Some(d) = data::data_dir() {
                for p in &undo.pages {
                    let _ = std::fs::remove_file(d.join("Booklets").join(p));
                }
            }
            self.lib.booklet_tex.retain(|(k, _), _| !keys.contains(k));
        }
        if let Some(f) = undo.fmt {
            self.cfg.case_format.remove(&old_key);
            match f.was {
                Some(f) => self.cfg.case_format.insert(key.clone(), f),
                None => self.cfg.case_format.remove(&key),
            };
        }
        for k in [&key, &old_key] {
            self.cfg.mb_release.remove(k);
            self.cfg.meta_found.remove(k);
            self.cfg.meta_checked.insert(k.clone(), CHECK_NO);
        }
        self.lib.dirty = true;
        let name = self.albums.iter().find(|a| a.key == key).map_or(String::new(), |a| a.name.clone());
        self.status = if done.errors.is_empty() { format!("{name} is back as it was before the online details") } else { format!("Couldn't put all of it back: {}", done.errors.join("; ")) };
    }

    /// The "which album is this?" window, or the list of what was found online, when open.
    pub(super) fn lookup_window(&mut self, ctx: &egui::Context) {
        if self.lookup.dialog.is_none() {
            if self.lookup.list {
                self.found_list(ctx);
            }
            return;
        }
        let Some(mut d) = self.lookup.dialog.take() else { return };
        let Some(ai) = self.albums.iter().position(|a| a.key == d.key) else { return };
        let ours: Vec<String> = self.albums[ai].tracks.iter().map(|&t| self.tracks[t].title.clone()).collect();
        let (has_back, has_booklet) = (self.has_art(ai, case_art::ART_BACK), self.has_booklet(ai));
        let (has_spine, has_media) = (self.has_art(ai, case_art::ART_SPINE), self.has_art(ai, case_art::ART_MEDIA));
        let own_fmt = self.fmt_of(ai);
        let (mut close, mut search, mut pick, mut apply) = (false, false, None, false);
        let busy = self.lookup.saving.is_some();
        let frame = theme::dialog_frame(18);
        let width = (ctx.content_rect().width() - 60.0).clamp(360.0, 760.0);
        let height = (ctx.content_rect().height() - 120.0).clamp(240.0, 520.0);
        let thumbs = &self.lookup.thumbs;
        let pages = &self.lookup.pages;
        let parts = &self.lookup.parts;
        let modal = egui::Modal::new(egui::Id::new("album_lookup")).frame(frame).backdrop_color(Color32::from_black_alpha(120)).show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Find album details").size(theme::ts(18.0)).strong().color(Color32::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, false, false).on_hover_text("Close (Esc)").clicked() {
                        close = true;
                    }
                });
            });
            ui.label(egui::RichText::new("Searches Deezer's music catalogue; back covers and booklets come from MusicBrainz. The best match is picked; pick another if it isn't the one.").color(dim()));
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
                    ui.label(egui::RichText::new("Searching...").color(dim()));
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
                            elided(p, pos2(x, r.top() + 15.0), &f.title, theme::ts(14.0), Color32::WHITE, w);
                            let year = if f.year > 0 { format!("  ·  {}", f.year) } else { String::new() };
                            let country = if f.country.is_empty() { String::new() } else { format!("  ·  {}", f.country) };
                            elided(p, pos2(x, r.top() + 32.0), &format!("{}{year}{country}", f.artist), theme::ts(12.0), Color32::from_gray(200), w);
                            elided(p, pos2(x, r.top() + 47.0), &format!("{}  ·  {} songs", f.formats, f.tracks), theme::ts(11.5), dim(), w);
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
                        ui.horizontal(|ui| {
                            if d.loading {
                                ui.spinner();
                            }
                            ui.label(egui::RichText::new(t).color(dim()));
                        });
                        return;
                    };
                    ui.horizontal(|ui| {
                        if let Some(Some(t)) = thumbs.get(&rel.found.id) {
                            ui.add(egui::Image::new((t.id(), vec2(84.0, 84.0))).corner_radius(6));
                        }
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(&rel.found.title).size(theme::ts(15.0)).strong().color(Color32::WHITE));
                            ui.label(egui::RichText::new(&rel.found.artist).color(Color32::from_gray(210)));
                            ui.label(egui::RichText::new(format!("{}  ·  {}", rel.found.formats, if rel.found.year > 0 { rel.found.year.to_string() } else { "no year".into() })).color(dim()));
                        });
                    });
                    ui.add_space(4.0);
                    let map = match_songs(&ours, &rel.songs);
                    let matched = map.iter().filter(|m| m.is_some()).count();
                    ui.checkbox(&mut d.use_album, "Album name and artist");
                    if rel.year() > 0 {
                        let label = if rel.first_year > 0 && rel.found.year > 0 && rel.first_year != rel.found.year {
                            format!("Year: {} (first out; this edition {})", rel.first_year, rel.found.year)
                        } else {
                            format!("Year: {}", rel.year())
                        };
                        ui.checkbox(&mut d.use_year, label);
                    }
                    ui.checkbox(&mut d.use_titles, format!("Change song names and numbers ({matched} of {} are the same songs)", ours.len())).on_hover_text("Remembered for next time. Songs that aren't clearly the same song are never renamed");
                    if rel.front {
                        ui.checkbox(&mut d.use_cover, "Front cover");
                    }
                    if rel.back {
                        ui.checkbox(&mut d.use_back, if has_back { "Back cover (instead of yours)" } else { "Back cover" });
                    }
                    if d.extras_wait {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(egui::RichText::new("Looking for its back cover, spine, disc and booklet on MusicBrainz...").color(dim())).on_hover_text("MusicBrainz can be slow. The details above can be used already");
                        });
                    }
                    let found = parts.get(rel.caa()).copied().unwrap_or(0);
                    // a record's label, a disc's print: as it will come on
                    let fmt_now = rel.fmt.filter(|_| d.use_format).unwrap_or(own_fmt);
                    if found & case_art::ART_SPINE != 0 {
                        ui.checkbox(&mut d.use_spine, if has_spine { "Spine (instead of yours)" } else { "Spine" });
                    }
                    if found & case_art::ART_MEDIA != 0 {
                        let what = case_art::part_label(case_art::ART_MEDIA, fmt_now);
                        ui.checkbox(&mut d.use_media, if has_media { format!("{what} (instead of yours)") } else { what.to_string() });
                    }
                    let n = pages.get(rel.caa()).copied().unwrap_or(0);
                    if n > 0 {
                        let s = if n == 1 { "" } else { "s" };
                        ui.checkbox(&mut d.use_booklet, if has_booklet { format!("Booklet: {n} page{s} (after yours)") } else { format!("Booklet: {n} page{s}") });
                    }
                    if let Some(f) = rel.fmt {
                        ui.checkbox(&mut d.use_format, format!("Comes on: {}", media::FORMATS[f as usize]));
                    }
                    if d.use_titles {
                        egui::ScrollArea::vertical().id_salt("lookup_songs").max_height((height - 300.0).max(60.0)).show(ui, |ui| {
                            for (k, m) in map.iter().enumerate() {
                                let new = m.map(|j| rel.songs[j].title.as_str()).unwrap_or("(not matched, kept)");
                                let same = m.is_some_and(|j| rel.songs[j].title == ours[k]);
                                let line = if same { format!("{}. {}", k + 1, ours[k]) } else { format!("{}. {}  ->  {new}", k + 1, ours[k]) };
                                ui.label(egui::RichText::new(line).size(theme::ts(12.5)).color(if same { dim() } else { Color32::from_gray(225) }));
                            }
                        });
                    }
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("The album, artist, year and song names go into the music files. The pictures and what it comes on are kept in Vibes's data folder.").size(theme::ts(11.5)).color(dim()));
                    ui.add_space(4.0);
                    let label = if d.pics_wait { "Getting the pictures..." } else if busy { "Saving..." } else { "Use these details" };
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!busy && !d.pics_wait, egui::Button::new(label)).clicked() {
                            apply = true;
                        }
                        if d.pics_wait || busy {
                            ui.spinner();
                        }
                    });
                });
            });
        });
        if modal.should_close() {
            close = true;
        }
        let pages_n = d.release.as_ref().and_then(|r| self.lookup.pages.get(r.caa())).copied().unwrap_or(0);
        let parts_n = d.release.as_ref().and_then(|r| self.lookup.parts.get(r.caa())).copied().unwrap_or(0);
        // the song names choice is kept for next time, and for filling in by itself
        if d.release.is_some() {
            self.cfg.meta_titles = d.use_titles;
        }
        self.lookup.dialog = if close && !busy { None } else { Some(d) };
        if search {
            if let Some(d) = self.lookup.dialog.as_mut() {
                d.seq += 1;
                d.searching = true;
                d.msg.clear();
                d.results.clear();
                d.picked = None;
                d.release = None;
                d.loading = false;
                let job = Job::Search { key: d.key.clone(), seq: d.seq, name: d.name.clone(), artist: d.artist.clone(), auto: false, mb: false };
                self.lookup.send(ctx, job);
            }
        }
        if let Some(id) = pick {
            self.lookup_pick(ctx, id);
        }
        if apply {
            let want = self.lookup.dialog.as_ref().and_then(|d| {
                let r = d.release.as_ref()?;
                let w = PicsWant { id: r.found.id.clone(), front_url: r.cover_url.clone(), caa: r.caa().to_string(), group: r.found.group.clone(), front: d.use_cover && r.front, back: d.use_back && r.back, booklet: d.use_booklet && pages_n > 0, spine: d.use_spine && parts_n & case_art::ART_SPINE != 0, media: d.use_media && parts_n & case_art::ART_MEDIA != 0 };
                Some(w)
            });
            match want {
                Some(w) if w.front || w.back || w.booklet || w.spine || w.media => {
                    if let Some(d) = self.lookup.dialog.as_mut() {
                        d.pics_wait = true;
                    }
                    self.lookup.pics(ctx, w);
                }
                _ => self.lookup_apply_dialog(Pics::default()),
            }
        }
    }

    /// Every album something was found for, to use, look at or turn down, one by one or all at once.
    fn found_list(&mut self, ctx: &egui::Context) {
        let list = self.suggested();
        if list.is_empty() {
            self.lookup.list = false;
            return;
        }
        for &ai in &list {
            let id = self.cfg.meta_found[&self.albums[ai].key].clone();
            self.lookup.want_thumb(ctx, &id);
        }
        let (mut close, mut look, mut use_all, mut no_all) = (false, None, false, false);
        let mut act: Vec<(usize, bool)> = vec![];
        let width = (ctx.content_rect().width() - 60.0).clamp(360.0, 620.0);
        let height = (ctx.content_rect().height() - 200.0).clamp(160.0, 560.0);
        let modal = egui::Modal::new(egui::Id::new("found_online")).frame(theme::dialog_frame(18)).backdrop_color(Color32::from_black_alpha(120)).show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("Found online ({})", list.len())).size(theme::ts(18.0)).strong().color(Color32::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, false, false).on_hover_text("Close (Esc)").clicked() {
                        close = true;
                    }
                });
            });
            ui.label(egui::RichText::new("Details found online for albums that were missing some. Use fills in only what is missing; Look at it shows everything that would change.").color(dim()));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if glass_button(ui, "Use all", true).on_hover_text("Fill in what is missing for every album here").clicked() {
                    use_all = true;
                }
                if glass_button(ui, "Turn all down", false).on_hover_text("Forget these suggestions; the albums stay as they are").clicked() {
                    no_all = true;
                }
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("found_rows").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                for &ai in &list {
                    let a = &self.albums[ai];
                    let queued = self.lookup.queue.contains(&a.key) || self.lookup.auto_wait.as_ref().is_some_and(|(k, _, _)| *k == a.key) || self.lookup.auto_extras.as_ref().is_some_and(|(k, _)| *k == a.key);
                    let id = &self.cfg.meta_found[&a.key];
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                        match self.lookup.thumbs.get(id) {
                            Some(Some(t)) => {
                                ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                            }
                            _ => {
                                ui.painter().rect_filled(r, 4.0, Color32::from_gray(45));
                            }
                        }
                        let text_w = (ui.available_width() - 220.0).max(80.0);
                        ui.vertical(|ui| {
                            ui.set_width(text_w);
                            let name = if a.name.is_empty() { "(no album name)" } else { a.name.as_str() };
                            ui.add(egui::Label::new(egui::RichText::new(name).color(Color32::WHITE)).truncate());
                            ui.add(egui::Label::new(egui::RichText::new(&a.artist).color(dim()).size(theme::ts(12.0))).truncate());
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if queued {
                                ui.label(egui::RichText::new("Filling in...").color(dim()));
                                ui.spinner();
                                return;
                            }
                            if glass_button(ui, "No", false).on_hover_text("Not this one: forget the suggestion").clicked() {
                                act.push((ai, false));
                            }
                            if glass_button(ui, "Look at it", false).clicked() {
                                look = Some(ai);
                            }
                            if glass_button(ui, "Use", true).on_hover_text("Fill in what is missing").clicked() {
                                act.push((ai, true));
                            }
                        });
                    });
                    ui.add_space(2.0);
                }
            });
        });
        if modal.should_close() || close {
            self.lookup.list = false;
        }
        if use_all {
            act = list.iter().map(|&ai| (ai, true)).collect();
        }
        if no_all {
            act = list.iter().map(|&ai| (ai, false)).collect();
        }
        for (ai, yes) in act {
            let key = self.albums[ai].key.clone();
            if yes {
                if !self.lookup.queue.contains(&key) {
                    self.lookup.queue.push_back(key);
                }
            } else {
                self.cfg.meta_found.remove(&key);
                self.cfg.meta_checked.insert(key, CHECK_NO);
            }
        }
        if let Some(ai) = look {
            // the list comes back when the album window closes
            self.open_lookup(ctx, ai);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(title: &str, artist: &str, tracks: u32, score: u32) -> Found {
        Found { id: format!("{title}/{tracks}"), title: title.into(), artist: artist.into(), tracks, score, ..Default::default() }
    }

    #[test]
    fn names_and_songs_line_up() {
        assert_eq!(norm("The Beatles"), "beatles");
        assert_eq!(norm("Beat It!"), "beatit");
        let theirs: Vec<Song> = ["Intro", "Beat It", "Thriller"].iter().map(|t| Song { disc: 1, track: 1, title: t.to_string() }).collect();
        // songs without names take their places; named ones never do
        assert_eq!(match_songs(&["Track 1".into(), "".into(), "Audio Track 03".into()], &theirs), vec![Some(0), Some(1), Some(2)]);
        assert_eq!(match_songs(&["a song".into(), "b song".into(), "c song".into()], &theirs), vec![None, None, None]);
        assert_eq!(match_songs(&["Thriller".into(), "beat it".into()], &theirs), vec![Some(2), Some(1)]);
    }

    #[test]
    fn songs_are_not_moved_along() {
        // Aerosmith's Unplugged against an edition without the intro: nothing may slide up
        let ours: Vec<String> = ["Intro", "Hangman Jury", "Monkey on my Back", "Love me Two Times", "Smoke Stack Lightning", "Milkcow Blues", "Walkin' the Dog"].iter().map(|s| s.to_string()).collect();
        let theirs: Vec<Song> = ["Hangman Jury", "Monkey on My Back", "Love Me Two Times", "Smokestack Lightning", "Milk Cow Blues", "Walkin' the Dog", "Train Kept a Rollin'"]
            .iter()
            .enumerate()
            .map(|(i, t)| Song { disc: 1, track: i as u32 + 1, title: t.to_string() })
            .collect();
        assert_eq!(match_songs(&ours, &theirs), vec![None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)]);
        assert!(same_song("12  Walkin' the Dog", "Walkin' the Dog"));
        assert!(same_song("We are Familiy", "We Are Family"));
        assert!(same_song("I Am The Ressurection", "I Am the Resurrection"));
        assert!(same_song("Jumping Jack Flash", "Jumpin’ Jack Flash"));
        assert!(same_song("Five Years (2012 Remaster)", "Five Years"));
        assert!(!same_song("Waterfall", "Elephant Stone"));
        assert!(!same_song("Intro", "Outro"));
        assert!(!same_song("Dreams", "Dream On"));
        assert!(!same_song("Dream", "Dream On"));
        assert!(same_song("Starman - 2012 Remaster", "Starman"));
        assert_eq!(format_of("12\" Vinyl"), Some(media::VINYL));
        assert_eq!(format_of("Cassette"), Some(media::TAPE));
        assert_eq!(format_of("Digital Media"), None);
    }

    #[test]
    fn bracketed_endings_and_artists() {
        assert_eq!(base_title("Abbey Road (Remastered)"), "Abbey Road");
        assert_eq!(base_title("Rumours [Deluxe] (2013 Remaster)"), "Rumours");
        assert_eq!(base_title("(What's the Story) Morning Glory?"), "(What's the Story) Morning Glory?");
        assert_eq!(base_title("Help!"), "Help!");
        assert!(same_title("Abbey Road (Remastered)", "Abbey Road"));
        assert_eq!(split_folder("Fleetwood Mac - Rumours (1977)"), Some(("Rumours".into(), "Fleetwood Mac".into())));
        assert_eq!(split_folder("Pyramid - 2005 - Pyramid [CBR.320]"), Some(("Pyramid".into(), "Pyramid".into())));
        assert_eq!(split_folder("Rumours"), None);
        let v = |t: &[&str], u: &str| (t.iter().map(|s| s.to_string()).collect::<Vec<_>>(), u.to_string());
        let tray = [v(&["Front"], "f"), v(&["Back", "Spine"], "bs"), v(&["Medium"], "m1"), v(&["Medium"], "m2"), v(&["Booklet"], "b1")];
        assert_eq!(spine_url(&tray), Some(("bs".to_string(), true)));
        assert_eq!(media_url(&tray), Some("m1".to_string()));
        assert_eq!(parts_of(&tray), case_art::ART_SPINE | case_art::ART_MEDIA);
        assert_eq!(booklet_urls(&tray), vec!["b1".to_string()]);
        let alone = [v(&["Back", "Spine"], "bs"), v(&["Spine"], "s")];
        assert_eq!(spine_url(&alone), Some(("s".to_string(), false)));
        assert_eq!(parts_of(&[v(&["Front"], "f")]), 0);
        assert_eq!(clean_name("Dreams (2004 Remaster)"), "Dreams");
        assert_eq!(clean_name("Starman - 2012 Remaster"), "Starman");
        assert_eq!(clean_name("Rumours (Super Deluxe)"), "Rumours (Super Deluxe)");
        assert_eq!(clean_name("Help! (Remastered 2009) [Mono Version]"), "Help!");
        assert_eq!(thumb_url("dz:6237061"), "https://api.deezer.com/album/6237061/image?size=medium");
        assert!(!same_title("Abbey Road", "Let It Be"));
        assert!(same_artist("Bob Marley", "Bob Marley & The Wailers"));
        assert!(same_artist("The Who", "Who"));
        assert!(!same_artist("ABBA", "ABC"));
        assert!(!same_artist("Air", "Airbourne"), "short names must be equal");
    }

    #[test]
    fn sure_matches() {
        let list = vec![f("Rumours", "Fleetwood Mac", 12, 100), f("Rumours", "Fleetwood Mac", 11, 100), f("Tusk", "Fleetwood Mac", 20, 95)];
        // as many songs wins, even if not first
        assert_eq!(pick_sure(&list, "Rumours", "Fleetwood Mac", 11).unwrap().tracks, 11);
        // another number of songs is still the album (for the year and cover)
        assert_eq!(pick_sure(&list, "Rumours (Deluxe)", "Fleetwood Mac", 30).unwrap().tracks, 12);
        assert!(pick_sure(&list, "Rumours", "Someone Else", 11).is_none());
        // without an artist, only with as many songs
        assert!(pick_sure(&list, "Rumours", "", 30).is_none());
        assert!(pick_sure(&list, "Rumours", "", 12).is_some());
        assert!(pick_sure(&[f("Rumours", "Fleetwood Mac", 11, 60)], "Rumours", "Fleetwood Mac", 11).is_none(), "low scores aren't sure");
    }

    #[test]
    fn searches_get_looser() {
        let mut asked = vec![];
        let mut get = |url: &str| {
            asked.push(url.to_string());
            Ok(serde_json::json!({ "releases": [] }))
        };
        let r = search("Abbey Road (Remastered)", "The Beatles", &mut get).unwrap();
        assert!(r.is_empty());
        assert_eq!(asked.len(), 3);
        assert!(asked[1].contains("%22Abbey%20Road%22"), "{}", asked[1]);
        assert!(asked[2].contains("%28Abbey%20Road%29"), "{}", asked[2]);
        let mut n = 0;
        let mut get = |_: &str| {
            n += 1;
            Ok(serde_json::json!({ "releases": [{ "id": "x", "title": "Help!", "score": 100, "release-group": { "id": "g" } }] }))
        };
        let r = search("Help!", "The Beatles", &mut get).unwrap();
        assert_eq!((r.len(), r[0].group.as_str(), n), (1, "g", 1), "stops at the first answer");
    }
}
