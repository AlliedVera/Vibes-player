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

/// Read tags + duration without touching embedded pictures (fast).
pub fn read_track(path: &Path) -> Track {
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
    PACKAGES.iter().any(|e| name.ends_with(e)) || FOLDERS.contains(&name.as_str()) || name.ends_with(".nosync")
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

pub fn album_name_of(t: &Track) -> String {
    if t.album.is_empty() {
        t.path
            .parent()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Unknown Album".into())
    } else {
        t.album.clone()
    }
}

pub fn album_key(t: &Track) -> String {
    let name = album_name_of(t).to_lowercase();
    if t.album.is_empty() {
        // untagged files are grouped by folder
        let dir = t.path.parent().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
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
            let name = if first.album.is_empty() {
                first
                    .path
                    .parent()
                    .and_then(|p| p.file_name())
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Unknown Album".into())
            } else {
                first.album.clone()
            };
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

/// Raw image bytes for a track: embedded picture first, then a folder image.
pub fn cover_bytes(track: &Path) -> Option<Vec<u8>> {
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
}

pub struct CoverReply {
    pub key: String,
    pub image: Option<egui::ColorImage>,
}

/// Background worker that decodes covers. Stale requests (far from `center`) are skipped.
pub fn spawn_cover_worker(
    ctx: egui::Context,
    center: Arc<AtomicUsize>,
) -> (std::sync::mpsc::Sender<CoverRequest>, std::sync::mpsc::Receiver<CoverReply>) {
    let (req_tx, req_rx) = std::sync::mpsc::channel::<CoverRequest>();
    let (rep_tx, rep_rx) = std::sync::mpsc::channel::<CoverReply>();
    std::thread::Builder::new()
        .name("covers".into())
        .spawn(move || {
            while let Ok(req) = req_rx.recv() {
                let c = center.load(Ordering::Relaxed);
                if c != usize::MAX && req.album.abs_diff(c) > 12 {
                    // user scrolled away; tell UI so it can re-request later
                    let _ = rep_tx.send(CoverReply { key: req.key, image: None });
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
                let _ = rep_tx.send(CoverReply { key: req.key, image });
                ctx.request_repaint();
            }
        })
        .ok();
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
    use super::*;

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