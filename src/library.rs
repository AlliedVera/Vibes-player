//! Library scanning, tag reading/writing and cover-art loading.

use eframe::egui;
use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag, TagType};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

pub const AUDIO_EXTS: &[&str] = &[
    "mp3", "mp2", "mp1", "flac", "wav", "wave", "ogg", "oga", "m4a", "m4b", "m4r", "mp4", "aac", "alac", "aif", "aiff", "aifc", "caf", "mka", "webm",
];
const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp", "bmp", "gif"];
const COVER_NAMES: &[&str] = &["cover", "folder", "front", "album", "albumart", "art"];
pub const THUMB: u32 = 360;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub track: u32,
    pub disc: u32,
    pub year: u32,
    pub secs: u32,
    pub mtime: u64,
    pub size: u64,
    /// album_artist was taken from the album's other songs, not read from this file
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub filled_aa: bool,
}

pub struct Album {
    pub key: String,
    pub name: String,
    pub artist: String,
    pub tracks: Vec<usize>,
}

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn file_sig(path: &Path) -> (u64, u64) {
    match std::fs::metadata(path) {
        Ok(m) => {
            let t = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (t, m.len())
        }
        Err(_) => (0, 0),
    }
}

/// Which tag we read first / write to. WAV and AIFF default to RIFF INFO, which cannot hold
/// pictures, so use ID3v2 there.
fn edit_type(tf: &lofty::file::TaggedFile) -> TagType {
    match tf.file_type() {
        lofty::file::FileType::Wav | lofty::file::FileType::Aiff => TagType::Id3v2,
        _ => tf.primary_tag_type(),
    }
}

/// The songs of one file that a CUE sheet splits up, with the file's own tags filling what the
/// sheet leaves out.
pub fn cue_tracks(file: &Path, sheet: &crate::cue::Sheet) -> Vec<Track> {
    let base = read_track(file);
    let total = base.secs as f64;
    let artist = if sheet.performer.is_empty() { base.album_artist.clone() } else { sheet.performer.clone() };
    sheet
        .songs
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let end = sheet.songs.get(i + 1).map(|x| x.start).unwrap_or(total);
            Track {
                path: crate::cue::song_path(file, s.n),
                title: if s.title.is_empty() { format!("Track {}", s.n) } else { s.title.clone() },
                artist: if s.performer.is_empty() { artist.clone() } else { s.performer.clone() },
                album: if sheet.title.is_empty() { base.album.clone() } else { sheet.title.clone() },
                album_artist: if artist.is_empty() { base.artist.clone() } else { artist.clone() },
                genre: if sheet.genre.is_empty() { base.genre.clone() } else { sheet.genre.clone() },
                track: s.n,
                disc: base.disc,
                year: if sheet.year > 0 { sheet.year } else { base.year },
                secs: (end - s.start).max(0.0).round() as u32,
                mtime: base.mtime,
                size: base.size,
                filled_aa: false,
            }
        })
        .collect()
}

/// Read tags + duration without touching embedded pictures (fast). A song from a CUE sheet
/// ("Discovery.flac#03") is read from its sheet.
pub fn read_track(path: &Path) -> Track {
    if let Some((file, n)) = crate::cue::split(path) {
        if let Some(t) = crate::cue::sheet_for(&file).and_then(|sh| cue_tracks(&file, &sh).into_iter().find(|t| t.track == n)) {
            return t;
        }
    }
    let (mtime, size) = file_sig(path);
    let mut t = Track {
        path: path.to_path_buf(),
        mtime,
        size,
        title: path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        ..Default::default()
    };
    let mut named = false;
    let parsed = Probe::open(path)
        .ok()
        .and_then(|p| p.options(ParseOptions::new().read_cover_art(false)).read().ok());
    if let Some(tf) = parsed {
        t.secs = tf.properties().duration().as_secs() as u32;
        let et = edit_type(&tf);
        let mut tags: Vec<&Tag> = tf.tags().iter().collect();
        tags.sort_by_key(|x| x.tag_type() != et);
        let pick = |f: &dyn Fn(&Tag) -> Option<String>| -> Option<String> {
            tags.iter().find_map(|x| f(x).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
        };
        if let Some(v) = pick(&|x| x.title().map(|s| s.to_string())) {
            t.title = v;
            named = true;
        }
        t.artist = pick(&|x| x.artist().map(|s| s.to_string())).unwrap_or_default();
        t.album = pick(&|x| x.album().map(|s| s.to_string())).unwrap_or_default();
        t.genre = pick(&|x| x.genre().map(|s| s.to_string())).unwrap_or_default();
        t.album_artist = pick(&|x| x.get_string(ItemKey::AlbumArtist).map(|s| s.to_string())).unwrap_or_default();
        t.track = tags.iter().find_map(|x| x.track()).unwrap_or(0);
        t.disc = tags.iter().find_map(|x| x.disk()).unwrap_or(0);
        t.year = tags.iter().find_map(|x| x.date()).map(|d| d.year as u32).unwrap_or(0);
    }
    // no tags: make what we can of the file's name, as "03 - Artist - Title" or "1-03 Title"
    if !named {
        let g = guess_from_name(&t.title);
        t.title = g.title;
        if t.track == 0 {
            t.track = g.track.unwrap_or(0);
        }
        if t.disc == 0 {
            t.disc = g.disc.unwrap_or(0);
        }
        if t.artist.is_empty() {
            t.artist = g.artist.unwrap_or_default();
        }
    }
    t
}

pub struct Guess {
    pub disc: Option<u32>,
    pub track: Option<u32>,
    pub artist: Option<String>,
    pub title: String,
}

/// What a file name says about a song with no tags: a disc and track number in front
/// ("1-03", "03.", "03 -"), then "Artist - Title" or just the title.
pub fn guess_from_name(stem: &str) -> Guess {
    let s = stem.replace('_', " ");
    let s = s.trim();
    let mut g = Guess { disc: None, track: None, artist: None, title: s.to_string() };
    let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
    let mut rest = s;
    if (1..=3).contains(&digits) {
        let (num, after) = s.split_at(digits);
        let n: u32 = num.parse().unwrap_or(0);
        // "1-03 Title": disc 1, track 3
        let d2 = after.strip_prefix('-').map(|a| a.chars().take_while(|c| c.is_ascii_digit()).count()).unwrap_or(0);
        let (track, after) = if (2..=3).contains(&d2) && digits == 1 {
            g.disc = Some(n);
            let a = &after[1..];
            (a[..d2].parse().unwrap_or(0), &a[d2..])
        } else {
            (n, after)
        };
        // only a number if something separates it from the title
        let sep = after.trim_start_matches([' ', '.', '-', ')']);
        if sep.len() < after.len() && !sep.is_empty() && track > 0 {
            g.track = Some(track);
            rest = sep;
        } else {
            g.disc = None;
        }
    }
    match rest.split_once(" - ") {
        Some((a, t)) if !a.trim().is_empty() && !t.trim().is_empty() => {
            g.artist = Some(a.trim().to_string());
            g.title = t.trim().to_string();
        }
        _ => g.title = rest.trim().to_string(),
    }
    g
}

/// Folders that belong to an app rather than to the music: macOS packages (Logic projects,
/// GarageBand songs, sample bundles) and the sound libraries music apps keep under Music.
fn is_app_data(p: &Path) -> bool {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    const PACKAGES: &[&str] = &[".bundle", ".logicx", ".band", ".app", ".photoslibrary", ".musiclibrary", ".tvlibrary", ".aupreset", ".component"];
    const FOLDERS: &[&str] = &["audio music apps", "apple loops", "logic", "garageband", ".trash", "$recycle.bin"];
    // and hidden folders, ".original" among them: a single-file album kept once split into songs
    PACKAGES.iter().any(|e| name.ends_with(e)) || FOLDERS.contains(&name.as_str()) || name.ends_with(".nosync") || (name.starts_with('.') && p.is_dir())
}

/// Walk all folders, reusing cached entries whose mtime+size are unchanged.
pub fn scan(folders: &[PathBuf], cache: Vec<Track>, progress: &AtomicUsize) -> Vec<Track> {
    let mut old: HashMap<PathBuf, Track> = cache.into_iter().map(|t| (t.path.clone(), t)).collect();
    let mut out = Vec::new();
    for root in folders {
        for entry in walkdir::WalkDir::new(root)
            .follow_links(true)
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !is_app_data(e.path()))
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() || !is_audio(entry.path()) {
                continue;
            }
            let path = entry.path();
            let (mtime, size) = file_sig(path);
            // one file holding a whole album, with a CUE sheet saying where each song starts
            if let Some(sheet) = crate::cue::sheet_for(path) {
                let first = crate::cue::song_path(path, sheet.songs[0].n);
                let songs = match old.remove(&first) {
                    // unchanged since last time: the rest of its songs are in the cache too
                    Some(c) if c.mtime == mtime && c.size == size => {
                        let mut v = vec![c];
                        v.extend(sheet.songs[1..].iter().filter_map(|s| old.remove(&crate::cue::song_path(path, s.n))));
                        if v.len() == sheet.songs.len() { v } else { cue_tracks(path, &sheet) }
                    }
                    _ => cue_tracks(path, &sheet),
                };
                progress.fetch_add(1, Ordering::Relaxed);
                out.extend(songs);
                continue;
            }
            let t = match old.remove(path) {
                Some(c) if c.mtime == mtime && c.size == size => c,
                _ => read_track(path),
            };
            out.push(t);
            progress.fetch_add(1, Ordering::Relaxed);
        }
    }
    out
}

/// A name that ends in a disc number ("Thriller (Disc 2)", "Wall [CD 1]", "Album - Disc 1 of 2",
/// a folder called "CD2"): the name without it, and the number. The name is empty when it was
/// only the disc.
pub fn strip_disc(name: &str) -> (String, Option<u32>) {
    let low = name.to_lowercase();
    for word in ["disc", "disk", "cd"] {
        let Some(at) = low.rfind(word) else { continue };
        // a word of its own: not "Discovery" or "ABCD1"
        if at > 0 && low[..at].chars().last().is_some_and(|c| c.is_alphanumeric()) {
            continue;
        }
        let rest = low[at + word.len()..].trim_start_matches([' ', '.', '_', '-', '#']);
        let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
        if !(1..=2).contains(&digits) {
            continue;
        }
        let n: u32 = rest[..digits].parse().unwrap_or(0);
        // then maybe "of 2" or "/2", a closing bracket, and nothing else
        let mut tail = rest[digits..].trim_start();
        for of in ["of", "/"] {
            if let Some(t) = tail.strip_prefix(of) {
                tail = t.trim_start().trim_start_matches(|c: char| c.is_ascii_digit()).trim_start();
            }
        }
        if !tail.trim_start_matches([')', ']', '}']).trim().is_empty() || n == 0 {
            continue;
        }
        let base = name[..at].trim_end().trim_end_matches(['(', '[', '{', '-', ',', '_', ':']).trim_end();
        return (base.to_string(), Some(n));
    }
    (name.to_string(), None)
}

/// The folder an untagged album is named after and grouped by: the song's own, or the one above
/// it when that is just "CD1" or "Disc 2"; and a name with the disc number taken off.
fn album_folder(t: &Track) -> (String, String) {
    let dir = t.path.parent();
    let folder = dir.and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let up = dir.and_then(|p| p.parent());
    match strip_disc(&folder) {
        (base, Some(_)) if base.is_empty() => {
            let name = up.and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            (name, up.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default())
        }
        // "Album (Disc 1)" next to "Album (Disc 2)": one album in the folder above
        (base, Some(_)) => (base.clone(), up.map(|p| p.join(&base).to_string_lossy().into_owned()).unwrap_or_default()),
        _ => (folder, dir.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()),
    }
}

/// Which disc of its album a song is on, when its tags don't say: from "(Disc 2)" at the end of
/// the album's name or from the folder it is in ("CD2", "Album (Disc 2)").
pub fn fill_disc(t: &mut Track) {
    if t.disc > 0 {
        return;
    }
    let folder = t.path.parent().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    t.disc = strip_disc(&t.album).1.or(strip_disc(&folder).1).unwrap_or(0);
}

pub fn album_name_of(t: &Track) -> String {
    if t.album.is_empty() {
        let name = album_folder(t).0;
        if name.is_empty() { "Unknown Album".into() } else { name }
    } else {
        match strip_disc(&t.album) {
            (base, Some(_)) if !base.is_empty() => base,
            _ => t.album.clone(),
        }
    }
}

pub fn album_key(t: &Track) -> String {
    let name = album_name_of(t).to_lowercase();
    if t.album.is_empty() {
        // untagged files are grouped by folder (a disc's folder counts as the one above it)
        let dir = album_folder(t).1.to_lowercase();
        format!("{name}\u{2}{dir}")
    } else if t.album_artist.is_empty() {
        name
    } else {
        format!("{name}\u{1}{}", t.album_artist.to_lowercase())
    }
}

pub fn build_albums(tracks: &[Track]) -> Vec<Album> {
    let mut map: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, t) in tracks.iter().enumerate() {
        let key = album_key(t);
        map.entry(key).or_default().push(i);
    }
    let mut albums: Vec<Album> = map
        .into_iter()
        .map(|(key, mut idx)| {
            idx.sort_by(|&a, &b| {
                let (ta, tb) = (&tracks[a], &tracks[b]);
                (ta.disc, ta.track, &ta.path).cmp(&(tb.disc, tb.track, &tb.path))
            });
            let first = &tracks[idx[0]];
            let name = album_name_of(first);
            let artist = if !first.album_artist.is_empty() {
                first.album_artist.clone()
            } else {
                let a = &first.artist;
                if idx.iter().all(|&i| tracks[i].artist.eq_ignore_ascii_case(a)) {
                    if a.is_empty() { "Unknown Artist".to_string() } else { a.clone() }
                } else {
                    "Various Artists".to_string()
                }
            };
            Album { key, name, artist, tracks: idx }
        })
        .collect();
    albums.sort_by(|a, b| {
        (a.artist.to_lowercase(), a.name.to_lowercase()).cmp(&(b.artist.to_lowercase(), b.name.to_lowercase()))
    });
    albums
}

// ---------------------------------------------------------------- cover art

fn find_folder_image(dir: &Path) -> Option<PathBuf> {
    let mut any: Option<PathBuf> = None;
    let mut named: Option<(usize, PathBuf)> = None;
    for e in std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()) {
        let p = e.path();
        let ext = p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
        if !ext.map(|e| IMAGE_EXTS.contains(&e.as_str())).unwrap_or(false) {
            continue;
        }
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        if let Some(rank) = COVER_NAMES.iter().position(|n| *n == stem) {
            if named.as_ref().map(|(r, _)| rank < *r).unwrap_or(true) {
                named = Some((rank, p));
            }
        } else if any.is_none() {
            any = Some(p);
        }
    }
    named.map(|(_, p)| p).or(any)
}

/// Songs of one album in one folder where only some have an album artist (often a song or two
/// tagged by hand): the rest take it too, so the album isn't split in two. Only here in Vibes,
/// not in the files, and only when the ones that have it agree.
pub fn fill_album_artists(tracks: &mut [Track]) {
    // worked out afresh each time: the songs that gave it may have changed
    for t in tracks.iter_mut().filter(|t| t.filled_aa) {
        t.album_artist.clear();
        t.filled_aa = false;
    }
    let mut seen: HashMap<(PathBuf, String), Option<String>> = HashMap::new();
    for t in tracks.iter() {
        if t.album.is_empty() {
            continue;
        }
        let k = (t.path.parent().map(Path::to_path_buf).unwrap_or_default(), t.album.to_lowercase());
        if t.album_artist.is_empty() {
            seen.entry(k).or_insert(None);
            continue;
        }
        match seen.get_mut(&k) {
            None | Some(None) => {
                seen.insert(k, Some(t.album_artist.clone()));
            }
            // they disagree: left as they are
            Some(Some(a)) if *a != t.album_artist => {
                seen.insert(k, Some(String::new()));
            }
            _ => {}
        }
    }
    for t in tracks.iter_mut().filter(|t| t.album_artist.is_empty() && !t.album.is_empty()) {
        let k = (t.path.parent().map(Path::to_path_buf).unwrap_or_default(), t.album.to_lowercase());
        if let Some(Some(a)) = seen.get(&k).filter(|a| a.as_ref().is_some_and(|a| !a.is_empty())) {
            t.album_artist = a.clone();
            t.filled_aa = true;
        }
    }
}

/// Raw image bytes for a track: embedded picture first, then a folder image.
pub fn cover_bytes(track: &Path) -> Option<Vec<u8>> {
    let track = &crate::cue::real_file(track);
    if let Ok(tf) = lofty::read_from_path(track) {
        for tag in tf.tags() {
            let pics = tag.pictures();
            let pic = pics
                .iter()
                .find(|p| p.pic_type() == PictureType::CoverFront)
                .or_else(|| pics.first());
            if let Some(p) = pic {
                return Some(p.data().to_vec());
            }
        }
    }
    let dir = track.parent()?;
    std::fs::read(find_folder_image(dir)?).ok()
}

/// Decode + crop to a small square thumbnail.
pub fn thumbnail(bytes: &[u8]) -> Option<egui::ColorImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = img.resize_to_fill(THUMB, THUMB, image::imageops::FilterType::Triangle);
    let mut rgba = img.to_rgba8();
    round_corners(&mut rgba, THUMB as f32 * 0.055);
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

/// Fade the alpha of the four corners so covers get softly rounded edges.
pub fn round_corners(img: &mut image::RgbaImage, r: f32) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let cx = if fx < r { r } else if fx > w - r { w - r } else { continue };
        let cy = if fy < r { r } else if fy > h - r { h - r } else { continue };
        let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
        let a = (r - d + 0.5).clamp(0.0, 1.0);
        px[3] = (px[3] as f32 * a) as u8;
    }
}

/// Plain white rounded square, used (tinted) for covers that have no artwork.
pub fn rounded_white() -> egui::ColorImage {
    let mut img = image::RgbaImage::from_pixel(THUMB, THUMB, image::Rgba([255, 255, 255, 255]));
    round_corners(&mut img, THUMB as f32 * 0.055);
    egui::ColorImage::from_rgba_unmultiplied([THUMB as usize, THUMB as usize], img.as_raw())
}

pub struct CoverRequest  {
    pub album: usize,
    pub key: String,
    pub paths: Vec<PathBuf>,
    /// load it even when the main window is showing albums far away (the playing album)
    pub always: bool,
}

pub struct CoverReply {
    pub key: String,
    pub image: Option<egui::ColorImage>,
    /// its soft backdrop and its colour, worked out here rather than on the screen's thread
    pub ambient: Option<egui::ColorImage>,
    pub tint: egui::Color32,
    /// from its front and its back picture together, when it has a back
    pub case_tint: Option<egui::Color32>,
    /// passed over because the view had moved on: nothing is known about its cover
    pub skipped: bool,
}

/// How far from `center` a cover may be and still be worth loading: as far as is on screen.
pub static COVER_REACH: AtomicUsize = AtomicUsize::new(12);

/// album key -> where it is on screen now (smaller first: top to bottom, left to right), for
/// the albums the library shows this moment. Their covers are loaded before any other.
pub type CoverRank = Arc<std::sync::Mutex<HashMap<String, f32>>>;

/// Which waiting cover to load next: one on screen, the top-left one first; else in the cover
/// flow, the one nearest the front; else the one asked for first.
fn next_cover(waiting: &[CoverRequest], rank: &HashMap<String, f32>, center: usize) -> Option<usize> {
    if waiting.is_empty() {
        return None;
    }
    let on_screen = waiting.iter().enumerate().filter_map(|(i, r)| rank.get(&r.key).map(|&k| (i, k))).min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((i, _)) = on_screen {
        return Some(i);
    }
    if center != usize::MAX {
        return waiting.iter().enumerate().min_by_key(|(_, r)| r.album.abs_diff(center)).map(|(i, _)| i);
    }
    Some(0)
}

/// Background workers that decode covers, a few side by side (music on a network share is
/// slow to read). Stale requests (far from `center`) are skipped.
pub fn spawn_cover_worker(
    ctx: egui::Context,
    center: Arc<AtomicUsize>,
    rank: CoverRank,
) -> (std::sync::mpsc::Sender<CoverRequest>, std::sync::mpsc::Receiver<CoverReply>) {
    let (req_tx, req_rx) = std::sync::mpsc::channel::<CoverRequest>();
    let (rep_tx, rep_rx) = std::sync::mpsc::channel::<CoverReply>();
    // requests wait here until a worker picks the most wanted one
    let queue = Arc::new((std::sync::Mutex::new((Vec::<CoverRequest>::new(), false)), std::sync::Condvar::new()));
    let q = queue.clone();
    std::thread::Builder::new()
        .name("covers in".into())
        .spawn(move || {
            for req in req_rx {
                let (m, cv) = &*q;
                if let Ok(mut g) = m.lock() {
                    g.0.push(req);
                }
                cv.notify_one();
            }
            // the app is closing: the workers stop
            let (m, cv) = &*q;
            if let Ok(mut g) = m.lock() {
                g.1 = true;
            }
            cv.notify_all();
        })
        .ok();
    for n in 0..3 {
        let (q, ctx, center, rank, rep_tx) = (queue.clone(), ctx.clone(), center.clone(), rank.clone(), rep_tx.clone());
        std::thread::Builder::new()
            .name(format!("covers {n}"))
            .spawn(move || loop {
                let req = {
                    let (m, cv) = &*q;
                    let Ok(mut g) = m.lock() else { return };
                    while g.0.is_empty() && !g.1 {
                        let Ok(next) = cv.wait(g) else { return };
                        g = next;
                    }
                    if g.0.is_empty() {
                        return;
                    }
                    let ranks = rank.lock().map(|r| r.clone()).unwrap_or_default();
                    let i = next_cover(&g.0, &ranks, center.load(Ordering::Relaxed)).unwrap_or(0);
                    g.0.remove(i)
                };
                let c = center.load(Ordering::Relaxed);
                if !req.always && c != usize::MAX && req.album.abs_diff(c) > COVER_REACH.load(Ordering::Relaxed) {
                    // user scrolled away; tell UI so it can re-request later
                    let _ = rep_tx.send(CoverReply { key: req.key, image: None, ambient: None, tint: egui::Color32::GRAY, case_tint: None, skipped: true });
                    ctx.request_repaint();
                    continue;
                }
                // a cover picked online (kept in the data folder) comes first
                let mut image = crate::lookup::cover_file(&req.key).and_then(|p| std::fs::read(p).ok()).and_then(|b| thumbnail(&b));
                for p in req.paths.iter().take(3) {
                    if image.is_some() {
                        break;
                    }
                    if let Some(b) = cover_bytes(p) {
                        image = thumbnail(&b);
                        if image.is_some() {
                            break;
                        }
                    }
                }
                let ambient = image.as_ref().map(crate::ambient_image);
                let tint = image.as_ref().map_or(egui::Color32::GRAY, crate::dominant_color);
                // a back picture put in by hand or found online counts as much as the front
                let back = crate::case_art::art_path(&req.key, crate::case_art::ART_BACK)
                    .filter(|p| p.is_file())
                    .and_then(|p| image::open(p).ok())
                    .map(|i| {
                        let i = i.thumbnail(160, 160).to_rgba8();
                        egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
                    });
                let case_tint = back.as_ref().map(|b| match &image {
                    Some(front) => crate::dominant_color_of(&[front, b]),
                    None => crate::dominant_color_of(&[b]),
                });
                let _ = rep_tx.send(CoverReply { key: req.key, image, ambient, tint, case_tint, skipped: false });
                ctx.request_repaint();
            })
            .ok();
    }
    (req_tx, rep_rx)
}

// ---------------------------------------------------------------- tag writing

#[derive(Clone, Debug, Default)]
pub struct TagEdit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub art: ArtAction,
}

#[derive(Clone, Debug, Default)]
pub enum ArtAction {
    #[default]
    Keep,
    Remove,
    Set { data: Vec<u8>, mime: MimeType },
}

fn set_or_remove(tag: &mut Tag, v: &Option<String>, set: impl Fn(&mut Tag, String), rm: impl Fn(&mut Tag)) {
    if let Some(s) = v {
        if s.trim().is_empty() {
            rm(tag)
        } else {
            set(tag, s.trim().to_string())
        }
    }
}

pub fn write_tags(path: &Path, e: &TagEdit) -> Result<(), String> {
    if crate::cue::split(path).is_some() {
        return Err("this song is part of one file split by a CUE sheet; change its details in the .cue file".into());
    }
    let mut tf = lofty::read_from_path(path).map_err(|x| x.to_string())?;
    let et = edit_type(&tf);
    if tf.tag(et).is_none() {
        tf.insert_tag(Tag::new(et));
    }
    {
        let tag = tf.tag_mut(et).ok_or("no writable tag for this format")?;
        set_or_remove(tag, &e.title, |t, s| t.set_title(s), |t| t.remove_title());
        set_or_remove(tag, &e.artist, |t, s| t.set_artist(s), |t| t.remove_artist());
        set_or_remove(tag, &e.album, |t, s| t.set_album(s), |t| t.remove_album());
        set_or_remove(tag, &e.genre, |t, s| t.set_genre(s), |t| t.remove_genre());
        if let Some(s) = &e.album_artist {
            if s.trim().is_empty() {
                tag.remove_key(ItemKey::AlbumArtist);
            } else {
                tag.insert_text(ItemKey::AlbumArtist, s.trim().to_string());
            }
        }
        if let Some(y) = e.year {
            if y == 0 {
                tag.remove_key(ItemKey::RecordingDate);
                tag.remove_key(ItemKey::Year);
            } else {
                tag.insert_text(ItemKey::Year, y.to_string());
                tag.insert_text(ItemKey::RecordingDate, y.to_string());
            }
        }
        if let Some(n) = e.track {
            if n == 0 { tag.remove_track() } else { tag.set_track(n) }
        }
        if let Some(n) = e.disc {
            if n == 0 { tag.remove_disk() } else { tag.set_disk(n) }
        }
        match &e.art {
            ArtAction::Keep => {}
            ArtAction::Remove => {
                while !tag.pictures().is_empty() {
                    tag.remove_picture(0);
                }
            }
            ArtAction::Set { data, mime } => {
                while !tag.pictures().is_empty() {
                    tag.remove_picture(0);
                }
                let pic = Picture::unchecked(data.clone())
                    .pic_type(PictureType::CoverFront)
                    .mime_type(mime.clone())
                    .build();
                tag.push_picture(pic);
            }
        }
    }
    tf.save_to_path(path, WriteOptions::default()).map_err(|x| x.to_string())
}

/// Normalise an image file/clipboard blob for embedding: keep small jpg/png as is,
/// otherwise shrink to <=1200px and re-encode.
pub fn prepare_art(bytes: Vec<u8>) -> Result<(Vec<u8>, MimeType), String> {
    let fmt = image::guess_format(&bytes).map_err(|e| e.to_string())?;
    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let small = img.width() <= 1200 && img.height() <= 1200;
    match fmt {
        image::ImageFormat::Jpeg if small => return Ok((bytes, MimeType::Jpeg)),
        image::ImageFormat::Png if small => return Ok((bytes, MimeType::Png)),
        _ => {}
    }
    let img = if small { img } else { img.resize(1200, 1200, image::imageops::FilterType::Lanczos3) };
    let mut out = Vec::new();
    if fmt == image::ImageFormat::Png {
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        Ok((out, MimeType::Png))
    } else {
        let rgb = img.to_rgb8();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
        rgb.write_with_encoder(enc).map_err(|e| e.to_string())?;
        Ok((out, MimeType::Jpeg))
    }
}

/// Write cover.jpg/png into a folder (used for the optional "also save to folder").
pub fn write_folder_cover(dir: &Path, data: &[u8], mime: &MimeType) -> std::io::Result<()> {
    let ext = if *mime == MimeType::Png { "png" } else { "jpg" };
    for e in ["jpg", "png"] {
        let _ = std::fs::remove_file(dir.join(format!("cover.{e}")));
    }
    std::fs::write(dir.join(format!("cover.{ext}")), data)
}



#[cfg(test)]
mod tests {
    #[test]
    fn a_partly_set_album_artist_joins_the_album() {
        use super::{fill_album_artists, Track};
        let t = |p: &str, album: &str, aa: &str| Track { path: p.into(), album: album.into(), album_artist: aa.into(), ..Default::default() };
        let mut v = vec![
            t("m/gold/01.m4a", "Gold", "The Temptations"),
            t("m/gold/02.m4a", "Gold", ""),
            t("m/gold/03.m4a", "Gold", ""),
            // another folder with an album of the same name stays apart
            t("m/abba/01.m4a", "Gold", ""),
            // album artists that disagree are left alone
            t("m/mix/01.m4a", "Mix", "A"),
            t("m/mix/02.m4a", "Mix", "B"),
            t("m/mix/03.m4a", "Mix", ""),
        ];
        fill_album_artists(&mut v);
        assert_eq!(v[1].album_artist, "The Temptations");
        assert!(v[2].filled_aa && !v[0].filled_aa);
        assert_eq!(v[3].album_artist, "");
        assert_eq!(v[6].album_artist, "");
        // the song that gave it loses it: so do the others, next time round
        v[0].album_artist.clear();
        fill_album_artists(&mut v);
        assert!(v[1].album_artist.is_empty() && !v[1].filled_aa);
    }

    use super::*;

    #[test]
    fn covers_in_sight_come_first() {
        let req = |album: usize, key: &str| CoverRequest { album, key: key.into(), paths: vec![], always: false };
        let waiting = vec![req(0, "back"), req(1, "lower right"), req(2, "top left"), req(3, "lower left")];
        let mut rank = HashMap::new();
        rank.insert("lower right".to_string(), 100_900.0);
        rank.insert("top left".to_string(), 10.0);
        rank.insert("lower left".to_string(), 100_010.0);
        assert_eq!(next_cover(&waiting, &rank, usize::MAX), Some(2));
        // nothing in sight: in the cover flow the one nearest the front, else the first asked
        assert_eq!(next_cover(&waiting, &HashMap::new(), 3), Some(3));
        assert_eq!(next_cover(&waiting, &HashMap::new(), usize::MAX), Some(0));
        assert_eq!(next_cover(&[], &rank, 0), None);
    }


    #[test]
    fn disc_numbers_in_names() {
        assert_eq!(strip_disc("Thriller (Disc 2)"), ("Thriller".into(), Some(2)));
        assert_eq!(strip_disc("The Wall [CD 1]"), ("The Wall".into(), Some(1)));
        assert_eq!(strip_disc("Album - Disc 1 of 2"), ("Album".into(), Some(1)));
        assert_eq!(strip_disc("CD2"), (String::new(), Some(2)));
        assert_eq!(strip_disc("disk_1"), (String::new(), Some(1)));
        // not a disc number
        assert_eq!(strip_disc("Discovery").1, None);
        assert_eq!(strip_disc("ABCD1").1, None);
        assert_eq!(strip_disc("Greatest Hits CD").1, None);
        assert_eq!(strip_disc("Disc 2 Live at Leeds").1, None);
    }

    /// Two discs of one album, tagged "(Disc 1)" and "(Disc 2)" or untagged in CD1 and CD2
    /// folders, make one album, not two.
    #[test]
    fn discs_make_one_album() {
        let t = |p: &str, album: &str| {
            let mut t = Track { path: PathBuf::from(p), album: album.into(), title: "x".into(), ..Default::default() };
            fill_disc(&mut t);
            t
        };
        let tagged = [t("/m/a/1.mp3", "Wall (Disc 1)"), t("/m/b/1.mp3", "Wall (Disc 2)")];
        let albums = build_albums(&tagged);
        assert_eq!((albums.len(), albums[0].name.as_str()), (1, "Wall"));
        assert_eq!((tagged[0].disc, tagged[1].disc), (1, 2));
        let folders = [t("/m/Wall/CD1/1.mp3", ""), t("/m/Wall/CD2/1.mp3", ""), t("/m/Other/1.mp3", "")];
        let albums = build_albums(&folders);
        assert_eq!(albums.len(), 2);
        assert!(albums.iter().any(|a| a.name == "Wall" && a.tracks.len() == 2));
        assert_eq!(folders[1].disc, 2);
    }

    #[test]
    fn names_of_untagged_files() {
        let g = guess_from_name("03 - Talking Heads - Once in a Lifetime");
        assert_eq!((g.track, g.artist.as_deref(), g.title.as_str()), (Some(3), Some("Talking Heads"), "Once in a Lifetime"));
        let g = guess_from_name("1-07 Heroes");
        assert_eq!((g.disc, g.track, g.title.as_str()), (Some(1), Some(7), "Heroes"));
        let g = guess_from_name("12. So_What");
        assert_eq!((g.track, g.artist, g.title.as_str()), (Some(12), None, "So What"));
        // a number that is the title, or part of it, stays
        let g = guess_from_name("1979");
        assert_eq!((g.track, g.title.as_str()), (None, "1979"));
    }

    #[test]
    fn art_and_tags_roundtrip_on_wav() {
        let dir = std::env::temp_dir().join("vibes_test");
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("t.wav");
        // minimal 1s mono wav
        let n = 8000u32;
        let mut b = Vec::new();
        b.extend(b"RIFF"); b.extend((36 + n * 2).to_le_bytes()); b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes());
        b.extend(8000u32.to_le_bytes()); b.extend(16000u32.to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
        b.extend(b"data"); b.extend((n * 2).to_le_bytes()); b.extend(vec![0u8; (n * 2) as usize]);
        std::fs::write(&f, b).unwrap();
        let img = image::RgbImage::from_pixel(64, 64, image::Rgb([200, 30, 60]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let (data, mime) = prepare_art(png).unwrap();
        let e = TagEdit {
            title: Some("Hello".into()), album: Some("Alb".into()), year: Some(1999), track: Some(3),
            art: ArtAction::Set { data, mime }, ..Default::default()
        };
        write_tags(&f, &e).unwrap();
        let t = read_track(&f);
        assert_eq!(t.title, "Hello");
        assert_eq!(t.album, "Alb");
        assert_eq!(t.year, 1999);
        assert_eq!(t.track, 3);
        assert!(thumbnail(&cover_bytes(&f).unwrap()).is_some());
    }
}