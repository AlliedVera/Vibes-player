//! An iPod plugged in as a disk (an iPod Classic, or any other that iTunes looks after):
//! copying its songs into the library, and sending songs and playlists onto it.
//! The database work is in ipod_db.rs; this is finding the iPod, the copying, and the part of
//! Settings › Data that does it.

use super::*;
use crate::ipod_db::{Db, IpList, IpTrack, Kind, NewSong};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;

/// Whether an iPod is plugged in, for menus that can't see the app.
static THERE: AtomicBool = AtomicBool::new(false);

pub fn plugged_in() -> bool {
    THERE.load(Ordering::Relaxed)
}

pub fn db_path(root: &Path) -> PathBuf {
    root.join("iPod_Control").join("iTunes").join("iTunesDB")
}

/// Where iPods are mounted. VIBES_IPOD=folder stands in for one (for trying things out).
fn roots() -> Vec<PathBuf> {
    if let Ok(p) = std::env::var("VIBES_IPOD") {
        return vec![PathBuf::from(p)].into_iter().filter(|r| db_path(r).is_file()).collect();
    }
    let mut out = vec![];
    #[cfg(windows)]
    for c in b'D'..=b'Z' {
        let r = PathBuf::from(format!("{}:\\", c as char));
        if db_path(&r).is_file() {
            out.push(r);
        }
    }
    #[cfg(not(windows))]
    {
        let mut places = vec![PathBuf::from("/Volumes")];
        if let Ok(u) = std::env::var("USER") {
            places.push(PathBuf::from("/media").join(&u));
            places.push(PathBuf::from("/run/media").join(&u));
        }
        places.extend([PathBuf::from("/media"), PathBuf::from("/mnt")]);
        for d in places {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                if db_path(&e.path()).is_file() {
                    out.push(e.path());
                }
            }
        }
    }
    out
}

/// Serial numbers that may be this iPod's FireWire GUID. The right one is the one its music
/// list's checksum was made with.
fn guid_candidates(root: &Path) -> Vec<[u8; 8]> {
    let mut out = vec![];
    if let Some(g) = std::env::var("VIBES_IPOD_GUID").ok().and_then(|g| ipod_db::parse_guid(&g)) {
        out.push(g);
    }
    let dev = root.join("iPod_Control").join("Device");
    if let Ok(s) = std::fs::read_to_string(dev.join("SysInfo")) {
        out.extend(s.lines().filter_map(|l| l.trim().strip_prefix("FirewireGuid:")).filter_map(ipod_db::parse_guid));
    }
    if let Ok(s) = std::fs::read_to_string(dev.join("SysInfoExtended")) {
        if let Some(i) = s.find("<key>FireWireGUID</key>") {
            out.extend(s[i..].split("<string>").nth(1).and_then(|r| r.split('<').next()).and_then(ipod_db::parse_guid));
        }
    }
    out.extend(usb_serials());
    out
}

/// Apple USB devices this computer knows of, by serial number.
#[cfg(windows)]
fn usb_serials() -> Vec<[u8; 8]> {
    use std::os::windows::process::CommandExt;
    let query = |k: &str| {
        std::process::Command::new("reg")
            .args(["query", k])
            .creation_flags(0x0800_0000)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    let mut out = vec![];
    for dev in query(r"HKLM\SYSTEM\CurrentControlSet\Enum\USB").lines().map(str::trim) {
        if dev.to_ascii_uppercase().contains(r"\VID_05AC&PID_") {
            for sub in query(dev).lines() {
                let last = sub.trim().rsplit('\\').next().unwrap_or("");
                if last.len() == 16 {
                    out.extend(ipod_db::parse_guid(last));
                }
            }
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn usb_serials() -> Vec<[u8; 8]> {
    let Ok(o) = std::process::Command::new("ioreg").args(["-p", "IOUSB", "-l", "-w", "0"]).output() else { return vec![] };
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| l.split_once("\"USB Serial Number\" = \"").map(|(_, r)| r.trim_end_matches('"').to_string()))
        .filter(|s| s.len() == 16)
        .filter_map(|s| ipod_db::parse_guid(&s))
        .collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn usb_serials() -> Vec<[u8; 8]> {
    let mut out = vec![];
    for e in std::fs::read_dir("/sys/bus/usb/devices").into_iter().flatten().flatten() {
        let read = |f: &str| std::fs::read_to_string(e.path().join(f)).unwrap_or_default().trim().to_lowercase();
        if read("idVendor") == "05ac" {
            out.extend(ipod_db::parse_guid(&read("serial")));
        }
    }
    out
}

/// An iPod that was found, and what is on it.
pub struct Found {
    pub root: PathBuf,
    pub name: String,
    pub tracks: Vec<IpTrack>,
    pub lists: Vec<IpList>,
    pub guid: Option<[u8; 8]>,
    /// why songs can't be sent to it, if they can't
    pub no_send: Option<String>,
    stamp: Option<std::time::SystemTime>,
}

enum Look {
    Gone,
    Same,
    New(Box<Found>),
}

fn stamp(root: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(db_path(root)).and_then(|m| m.modified()).ok()
}

fn look(before: Option<(PathBuf, Option<std::time::SystemTime>)>) -> Look {
    let Some(root) = roots().into_iter().next() else { return Look::Gone };
    let st = stamp(&root);
    if before == Some((root.clone(), st)) {
        return Look::Same;
    }
    let Ok(bytes) = std::fs::read(db_path(&root)) else { return Look::Gone };
    let db = match Db::parse(&bytes) {
        Ok(db) => db,
        Err(e) => {
            let name = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "iPod".into());
            return Look::New(Box::new(Found { root, name, tracks: vec![], lists: vec![], guid: None, no_send: Some(e), stamp: st }));
        }
    };
    let scheme = bytes.get(0x30..0x32).map(|s| u16::from_le_bytes([s[0], s[1]])).unwrap_or(0);
    let (guid, no_send) = match scheme {
        0 => (None, None),
        1 => match guid_candidates(&root).into_iter().find(|g| ipod_db::signed_by(&bytes, g)) {
            Some(g) => (Some(g), None),
            None => (None, Some("Vibes can't find this iPod's serial number, which it needs to add songs. Copying songs off it works.".into())),
        },
        _ => (None, Some("Adding songs to this kind of iPod isn't possible yet. Copying songs off it works.".into())),
    };
    Look::New(Box::new(Found { name: db.name(), tracks: db.tracks(), lists: db.playlists(), root, guid, no_send, stamp: st }))
}

/// Songs are matched by name, artist and album, whatever case they are written in.
fn song_key(title: &str, artist: &str, album: &str) -> String {
    format!("{}|{}|{}", title.trim().to_lowercase(), artist.trim().to_lowercase(), album.trim().to_lowercase())
}

/// A file or folder name that works on any disk.
fn clean(s: &str) -> String {
    let mut out: String = s.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    out = out.chars().take(80).collect();
    let out = out.trim().trim_end_matches('.').trim().to_string();
    if out.is_empty() { "_".into() } else { out }
}

fn rand64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    static N: AtomicU32 = AtomicU32::new(0);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u32(N.fetch_add(1, Ordering::Relaxed));
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.finish()
}

fn now_mac() -> u32 {
    ipod_db::mac_time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))
}

fn human(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 { format!("{:.1} GB", b / 1e9) } else { format!("{:.0} MB", (b / 1e6).max(1.0)) }
}

// ---------------------------------------------------------------- copying off

/// Copies songs off the iPod into `dest`, as Artist/Album/01 Song.m4a.
fn copy_off(root: PathBuf, take: Vec<IpTrack>, dest: PathBuf, progress: Arc<AtomicUsize>) -> Result<Done, String> {
    let mut paths = HashMap::new();
    let (mut copied, mut missing) = (0, 0);
    for t in take {
        progress.fetch_add(1, Ordering::Relaxed);
        let src = t.file(&root);
        if !src.is_file() {
            missing += 1;
            continue;
        }
        let artist = [&t.album_artist, &t.artist].into_iter().find(|s| !s.trim().is_empty()).map(|s| s.as_str()).unwrap_or("Unknown artist");
        let album = if t.album.trim().is_empty() { "Unknown album" } else { &t.album };
        let title = if t.title.trim().is_empty() { "Untitled" } else { &t.title };
        let name = match (t.disc, t.track) {
            (_, 0) => title.to_string(),
            (d, n) if d > 1 => format!("{d}-{n:02} {title}"),
            (_, n) => format!("{n:02} {title}"),
        };
        let dir = dest.join(clean(artist)).join(clean(album));
        let to = dir.join(format!("{}.{}", clean(&name), t.ext()));
        if !to.exists() {
            std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make {}: {e}", dir.display()))?;
            std::fs::copy(&src, &to).map_err(|e| format!("Copying {title} stopped: {e}. {copied} songs were copied."))?;
            copied += 1;
        }
        paths.insert(t.id, to);
    }
    Ok(Done::Copied { dest, paths, copied, missing })
}

// ---------------------------------------------------------------- sending

/// What a song in the library says about itself.
#[derive(Clone)]
pub struct Tags {
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    genre: String,
    track: u32,
    disc: u32,
    year: u32,
    secs: u32,
}

enum Item {
    New(PathBuf, Tags),
    On(u32),
}

/// Bitrate, sample rate and whether an mp4 file is Apple Lossless.
fn audio_facts(path: &Path) -> (u32, u32, bool) {
    use lofty::file::AudioFile;
    let Ok(mut f) = std::fs::File::open(path) else { return (0, 44100, false) };
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if matches!(ext.as_str(), "m4a" | "m4b" | "mp4") {
        if let Ok(m) = lofty::mp4::Mp4File::read_from(&mut f, lofty::config::ParseOptions::new().read_tags(false).read_cover_art(false)) {
            let p = m.properties();
            return (p.audio_bitrate().unwrap_or(0), p.sample_rate().unwrap_or(44100), matches!(p.codec(), Some(lofty::mp4::Mp4Codec::ALAC)));
        }
        return (0, 44100, false);
    }
    match lofty::probe::Probe::open(path).ok().and_then(|p| p.options(lofty::config::ParseOptions::new().read_tags(false).read_cover_art(false)).read().ok()) {
        Some(t) => {
            let p = t.properties();
            (p.audio_bitrate().unwrap_or(0), p.sample_rate().unwrap_or(44100), false)
        }
        None => (0, 44100, false),
    }
}

/// Copies the new songs onto the iPod and adds them, and the playlist if there is one, to its
/// music list. The old list is kept in Vibes' data folder first. If anything goes wrong
/// before the new list is written, the copied files are taken off again.
fn send(root: PathBuf, guid: Option<[u8; 8]>, items: Vec<Item>, list: Option<String>, progress: Arc<AtomicUsize>) -> Result<Done, String> {
    let db_file = db_path(&root);
    let old = std::fs::read(&db_file).map_err(|e| format!("Couldn't read the iPod's music list: {e}"))?;
    let mut db = Db::parse(&old)?;
    let hashed = ipod_db::uses_hash58(&old);
    if hashed && guid.is_none_or(|g| !ipod_db::signed_by(&old, &g)) {
        return Err("Vibes can't find this iPod's serial number, which it needs to add songs.".into());
    }
    let before = db.tracks();
    let on: HashMap<String, u32> = before.iter().map(|t| (song_key(&t.title, &t.artist, &t.album), t.id)).collect();

    // the iPod's own folders for music, F00 to F49
    let music = root.join("iPod_Control").join("Music");
    let mut folders: Vec<String> = std::fs::read_dir(&music)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.len() == 3 && n.starts_with(['F', 'f']) && n[1..].chars().all(|c| c.is_ascii_digit()))
        .collect();
    if folders.is_empty() {
        std::fs::create_dir_all(music.join("F00")).map_err(|e| format!("Couldn't write to the iPod: {e}"))?;
        folders.push("F00".into());
    }
    folders.sort();

    let mut copied: Vec<PathBuf> = vec![];
    let undo = |copied: &[PathBuf]| copied.iter().for_each(|p| drop(std::fs::remove_file(p)));
    let mut songs: Vec<NewSong> = vec![];
    // the playlist in order: a new song by its place in `songs`, or a song already there
    let mut order: Vec<Result<usize, u32>> = vec![];
    for it in items {
        progress.fetch_add(1, Ordering::Relaxed);
        let (src, t) = match it {
            Item::On(id) => {
                order.push(Err(id));
                continue;
            }
            Item::New(src, t) => (src, t),
        };
        if let Some(&id) = on.get(&song_key(&t.title, &t.artist, &t.album)) {
            order.push(Err(id));
            continue;
        }
        let (bitrate, rate, lossless) = audio_facts(&src);
        let Some(kind) = Kind::of(&src, lossless) else { continue };
        let ext = src.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let folder = &folders[(rand64() % folders.len() as u64) as usize];
        let (name, to) = loop {
            let r = rand64();
            let n: String = (0..4).map(|i| (b'A' + ((r >> (i * 8)) % 26) as u8) as char).collect();
            let to = music.join(folder).join(format!("{n}.{ext}"));
            if !to.exists() {
                break (n, to);
            }
        };
        let size = match std::fs::copy(&src, &to) {
            Ok(s) => s,
            Err(e) => {
                let _ = std::fs::remove_file(&to);
                undo(&copied);
                return Err(format!("Copying {} to the iPod stopped: {e}. Nothing was changed on it.", t.title));
            }
        };
        copied.push(to);
        let title = if t.title.trim().is_empty() { src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() } else { t.title };
        order.push(Ok(songs.len()));
        songs.push(NewSong {
            title,
            artist: t.artist,
            album: t.album,
            album_artist: t.album_artist,
            genre: t.genre,
            composer: String::new(),
            track: t.track,
            disc: t.disc,
            year: t.year,
            ms: t.secs * 1000,
            size: size as u32,
            bitrate,
            sample_rate: rate,
            kind: Some(kind),
            location: format!(":iPod_Control:Music:{folder}:{name}.{ext}"),
        });
    }
    if songs.is_empty() && list.is_none() {
        return Ok(Done::Sent { n: 0, name: db.name(), list: None });
    }

    let now = now_mac();
    let ids = match db.add_songs(&songs, now, rand64) {
        Ok(ids) => ids,
        Err(e) => {
            undo(&copied);
            return Err(e);
        }
    };
    if let Some(name) = &list {
        let in_order: Vec<u32> = order.iter().map(|o| match *o {
            Ok(i) => ids[i],
            Err(id) => id,
        }).collect();
        db.add_playlist(name, &in_order, now, rand64);
    }
    let mut out = db.to_bytes();
    if let (true, Some(g)) = (hashed, guid) {
        ipod_db::sign(&mut out, &g);
    }
    // read it back before anything is replaced
    let fine = Db::parse(&out).map(|d| d.tracks().len() == before.len() + songs.len()).unwrap_or(false) && (!hashed || guid.is_some_and(|g| ipod_db::signed_by(&out, &g)));
    if !fine {
        undo(&copied);
        return Err("The new music list didn't come out right, so the iPod was left as it was.".into());
    }

    // the list as it was, kept on this computer
    if let Some(d) = crate::data::data_dir().map(|d| d.join("iPod backups")) {
        if std::fs::create_dir_all(&d).is_ok() {
            let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = std::fs::write(d.join(format!("iTunesDB {secs}")), &old);
            // the five newest are enough
            let mut kept: Vec<PathBuf> = std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("iTunesDB "))).collect();
            kept.sort();
            for p in kept.iter().rev().skip(5) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    let tmp = db_file.with_file_name("iTunesDB.vibes");
    if let Err(e) = std::fs::write(&tmp, &out).and_then(|_| std::fs::rename(&tmp, &db_file)) {
        let _ = std::fs::remove_file(&tmp);
        undo(&copied);
        return Err(format!("Couldn't write the iPod's music list: {e}. Nothing was changed on it."));
    }
    let counts = db_file.with_file_name("Play Counts");
    if let Ok(mut b) = std::fs::read(&counts) {
        if ipod_db::grow_play_counts(&mut b, before.len(), songs.len()) {
            let _ = std::fs::write(&counts, b);
        }
    }
    Ok(Done::Sent { n: songs.len(), name: db.name(), list })
}

// ---------------------------------------------------------------- the app side

enum Done {
    Copied { dest: PathBuf, paths: HashMap<u32, PathBuf>, copied: usize, missing: usize },
    Sent { n: usize, name: String, list: Option<String> },
}

struct Job {
    rx: Receiver<Result<Done, String>>,
    progress: Arc<AtomicUsize>,
    total: usize,
    what: &'static str,
    /// the iPod's playlists to make here once the songs are in
    lists: Vec<IpList>,
    have: HashMap<u32, PathBuf>,
}

/// What is about to happen, waiting for a yes.
enum Plan {
    Copy { take: Vec<IpTrack>, have: HashMap<u32, PathBuf>, bytes: u64, dest: PathBuf, lists: bool },
    Send { what: String, items: Vec<Item>, new: usize, on: usize, cant: usize, bytes: u64, list: Option<String> },
}

/// What to send.
#[derive(Clone, Copy, PartialEq)]
pub enum SendWhat {
    All,
    Playlist(usize),
    Album(usize),
}

#[derive(Default)]
pub struct IpodState {
    found: Option<Found>,
    looking: Option<Receiver<Look>>,
    looked: f64,
    job: Option<Job>,
    plan: Option<Plan>,
    pick: usize,
    msg: String,
}

impl App {
    /// Looks for an iPod now and then, and picks up finished copying.
    pub(super) fn poll_ipod(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if let Some(rx) = &self.ipod.looking {
            match rx.try_recv() {
                Ok(l) => {
                    self.ipod.looking = None;
                    match l {
                        Look::Gone => self.ipod.found = None,
                        Look::Same => {}
                        Look::New(f) => self.ipod.found = Some(*f),
                    }
                    THERE.store(self.ipod.found.is_some(), Ordering::Relaxed);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => self.ipod.looking = None,
            }
        } else if self.ipod.job.is_none() && now - self.ipod.looked > if self.show_settings { 3.0 } else { 15.0 } {
            self.ipod.looked = now;
            let before = self.ipod.found.as_ref().map(|f| (f.root.clone(), f.stamp));
            let (tx, rx) = channel();
            self.ipod.looking = Some(rx);
            let ctx2 = ctx.clone();
            let _ = std::thread::Builder::new().name("ipod".into()).spawn(move || {
                let _ = tx.send(look(before));
                ctx2.request_repaint();
            });
        }
        ctx.request_repaint_after(Duration::from_secs(if self.show_settings { 1 } else { 15 }));

        let Some(job) = &self.ipod.job else { return };
        let res = match job.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            Err(_) => Err("The copying stopped unexpectedly".into()),
        };
        let Some(job) = self.ipod.job.take() else { return };
        // look at the iPod again straight away
        self.ipod.looked = f64::NEG_INFINITY;
        self.ipod.msg = match res {
            Ok(Done::Copied { dest, paths, copied, missing }) => {
                if !self.enabled_folders().iter().any(|f| dest.starts_with(f)) && dest.exists() {
                    self.cfg.folders.push(Source { path: dest.clone(), enabled: true });
                }
                let mut made = 0;
                for l in job.lists {
                    let tracks: Vec<PathBuf> = l.ids.iter().filter_map(|id| paths.get(id).or_else(|| job.have.get(id)).cloned()).collect();
                    if tracks.is_empty() {
                        continue;
                    }
                    let mut name = l.name.clone();
                    if self.cfg.playlists.iter().any(|p| p.name == name) {
                        name = format!("{} (iPod)", l.name);
                    }
                    if let Some(p) = self.cfg.playlists.iter_mut().find(|p| p.name == name) {
                        p.tracks = tracks;
                    } else {
                        self.cfg.playlists.push(shelf::Playlist { name, tracks });
                    }
                    made += 1;
                }
                self.start_scan(ctx);
                let mut m = format!("Copied {copied} songs");
                if made > 0 {
                    m += &format!(" and {made} playlists");
                }
                if missing > 0 {
                    m += &format!(". {missing} songs were in the iPod's list but their files weren't on it");
                }
                m
            }
            Ok(Done::Sent { n: 0, name, list: None }) => format!("Nothing new to send to {name}"),
            Ok(Done::Sent { n: 0, name, list: Some(l) }) => format!("Updated the playlist {l} on {name}. Eject it before you unplug it."),
            Ok(Done::Sent { n, name, list: Some(l) }) => format!("Sent {n} songs and the playlist {l} to {name}. Eject it before you unplug it."),
            Ok(Done::Sent { n, name, .. }) => format!("Sent {n} songs to {name}. Eject it before you unplug it."),
            Err(e) => e,
        };
        if std::env::var("VIBES_SHOT").is_ok() {
            eprintln!("ipod: {}", self.ipod.msg);
        }
    }

    /// The songs on the iPod that aren't in the library yet.
    fn plan_copy(&mut self) {
        let Some(f) = &self.ipod.found else { return };
        let mine: HashMap<String, PathBuf> = self.tracks.iter().map(|t| (song_key(&t.title, &t.artist, &t.album), t.path.clone())).collect();
        let (mut take, mut have) = (vec![], HashMap::new());
        for t in &f.tracks {
            match mine.get(&song_key(&t.title, &t.artist, &t.album)) {
                Some(p) => {
                    have.insert(t.id, p.clone());
                }
                None => take.push(t.clone()),
            }
        }
        let bytes = take.iter().map(|t| t.size as u64).sum();
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
        let base = self.enabled_folders().into_iter().next().unwrap_or_else(|| home.join("Music"));
        let dest = base.join(format!("From {}", clean(&f.name)));
        self.ipod.plan = Some(Plan::Copy { take, have, bytes, dest, lists: true });
        self.ipod.msg.clear();
    }

    /// What sending would do, before it is done.
    pub(super) fn plan_send(&mut self, what: SendWhat) {
        let Some(f) = &self.ipod.found else { return };
        let on: HashMap<String, u32> = f.tracks.iter().map(|t| (song_key(&t.title, &t.artist, &t.album), t.id)).collect();
        let by_path: HashMap<&Path, usize> = self.tracks.iter().enumerate().map(|(i, t)| (t.path.as_path(), i)).collect();
        let (title, picked, list): (String, Vec<usize>, Option<String>) = match what {
            SendWhat::All => ("Your whole library".into(), (0..self.tracks.len()).collect(), None),
            SendWhat::Album(ai) => match self.albums.get(ai) {
                Some(a) => (format!("{} by {}", a.name, a.artist), a.tracks.clone(), None),
                None => return,
            },
            SendWhat::Playlist(i) => match self.cfg.playlists.get(i) {
                Some(p) => (format!("The playlist {}", p.name), p.tracks.iter().filter_map(|t| by_path.get(t.as_path()).copied()).collect(), Some(p.name.clone())),
                None => return,
            },
        };
        let (mut items, mut new, mut on_n, mut cant, mut bytes) = (vec![], 0, 0, 0, 0);
        for i in picked {
            let t = &self.tracks[i];
            if let Some(&id) = on.get(&song_key(&t.title, &t.artist, &t.album)) {
                on_n += 1;
                items.push(Item::On(id));
            } else if t.path.is_file() && Kind::of(&t.path, false).is_some() {
                new += 1;
                bytes += t.size;
                let tags = Tags { title: t.title.clone(), artist: t.artist.clone(), album: t.album.clone(), album_artist: t.album_artist.clone(), genre: t.genre.clone(), track: t.track, disc: t.disc, year: t.year, secs: t.secs };
                items.push(Item::New(t.path.clone(), tags));
            } else {
                cant += 1;
            }
        }
        self.ipod.plan = Some(Plan::Send { what: title, items, new, on: on_n, cant, bytes, list });
        self.ipod.msg.clear();
    }

    /// From an album's menu: the Data page with the album ready to send.
    pub(super) fn send_album_to_ipod(&mut self, ai: usize) {
        self.plan_send(SendWhat::Album(ai));
        self.show_settings = true;
        self.settings_tab = 3;
    }

    fn start_plan(&mut self) {
        let Some(plan) = self.ipod.plan.take() else { return };
        let Some(f) = &self.ipod.found else { return };
        let (root, guid) = (f.root.clone(), f.guid);
        let progress = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = channel();
        let pr = progress.clone();
        let job = match plan {
            Plan::Copy { take, have, dest, lists, .. } => {
                let total = take.len();
                let lists = if lists { f.lists.clone() } else { vec![] };
                std::thread::spawn(move || {
                    let _ = tx.send(copy_off(root, take, dest, pr));
                });
                Job { rx, progress, total, what: "Copying from the iPod", lists, have }
            }
            Plan::Send { items, list, .. } => {
                let total = items.len();
                std::thread::spawn(move || {
                    let _ = tx.send(send(root, guid, items, list, pr));
                });
                Job { rx, progress, total, what: "Sending to the iPod", lists: vec![], have: HashMap::new() }
            }
        };
        self.ipod.job = Some(job);
        self.ipod.msg.clear();
    }

    /// Settings › Data, the iPod part.
    pub(super) fn ipod_section(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.separator();
        ui.label(egui::RichText::new("iPod").strong());
        if let Some(job) = &self.ipod.job {
            let n = job.progress.load(Ordering::Relaxed);
            ui.label(format!("{}... {n} / {} songs", job.what, job.total));
            ui.add(egui::ProgressBar::new(n as f32 / job.total.max(1) as f32));
            ui.label(egui::RichText::new("Keep the iPod plugged in until this is done.").small().color(dim()));
            return;
        }
        let Some(f) = &self.ipod.found else {
            ui.label(egui::RichText::new("Plug in an iPod to copy its songs here, or to send songs to it.").color(dim()));
            self.ipod.plan = None;
            if !self.ipod.msg.is_empty() {
                ui.label(egui::RichText::new(&self.ipod.msg).color(accent_bright()));
            }
            return;
        };
        let lists = match f.lists.len() {
            1 => "1 playlist".to_string(),
            n => format!("{n} playlists"),
        };
        ui.label(format!("{}  ·  {} songs  ·  {lists}", f.name, f.tracks.len()));
        let no_send = f.no_send.clone();

        let mut go = false;
        let mut cancel = false;
        match &mut self.ipod.plan {
            Some(Plan::Copy { take, bytes, dest, lists, .. }) => {
                ui.add_space(4.0);
                if take.is_empty() {
                    ui.label("Every song on it is in your library already.");
                } else {
                    ui.label(format!("{} songs you don't have yet ({})", take.len(), human(*bytes)));
                    ui.label("Put them in:");
                    ui.add(egui::Label::new(egui::RichText::new(dest.to_string_lossy()).color(accent_bright())).truncate());
                    if ui.button("Choose folder...").clicked() {
                        if let Some(d) = rfd::FileDialog::new().set_title("Where should the songs go?").pick_folder() {
                            *dest = d;
                        }
                    }
                }
                let n = f.lists.len();
                if n > 0 {
                    ui.checkbox(lists, format!("Also bring its playlists ({n})"));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    go = glass_button(ui, "Copy", true).clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            }
            Some(Plan::Send { what, new, on, cant, bytes, list, .. }) => {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(what.as_str()).strong());
                ui.label(format!("{new} songs to send ({})", human(*bytes)));
                if *on > 0 {
                    ui.label(egui::RichText::new(format!("{on} are on it already")).color(dim()));
                }
                if *cant > 0 {
                    ui.label(egui::RichText::new(format!("{cant} can't play on an iPod (it plays MP3, AAC, Apple Lossless, WAV and AIFF)")).color(dim()));
                }
                if list.is_some() {
                    ui.label(egui::RichText::new("The playlist is made on the iPod too.").color(dim()));
                }
                ui.label(egui::RichText::new("If iTunes syncs this iPod later, it may take these songs off again.").small().color(dim()));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    go = glass_button(ui, "Send", true).clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            }
            None => {
                ui.add_space(4.0);
                if glass_button(ui, "Copy songs from the iPod...", false).on_hover_text("Shows what's new before anything is copied").clicked() {
                    self.plan_copy();
                }
                ui.add_space(4.0);
                match &no_send {
                    Some(why) => {
                        ui.label(egui::RichText::new(why).small().color(dim()));
                    }
                    None => {
                        let names: Vec<String> = std::iter::once("Whole library".to_string()).chain(self.cfg.playlists.iter().map(|p| format!("Playlist: {}", p.name))).collect();
                        self.ipod.pick = self.ipod.pick.min(names.len() - 1);
                        let mut send = false;
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("ipod_pick").selected_text(names[self.ipod.pick].as_str()).show_ui(ui, |ui| {
                                for (i, n) in names.iter().enumerate() {
                                    ui.selectable_value(&mut self.ipod.pick, i, n.as_str());
                                }
                            });
                            send = glass_button(ui, "Send to the iPod...", false).on_hover_text("Shows what would be sent before anything is").clicked();
                        });
                        ui.label(egui::RichText::new("Or right-click an album in the library: Send to iPod.").small().color(dim()));
                        if send {
                            let w = if self.ipod.pick == 0 { SendWhat::All } else { SendWhat::Playlist(self.ipod.pick - 1) };
                            self.plan_send(w);
                        }
                    }
                }
            }
        }
        if go {
            self.start_plan();
        }
        if cancel {
            self.ipod.plan = None;
        }
        if !self.ipod.msg.is_empty() {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(&self.ipod.msg).color(accent_bright()));
        }
    }

    /// VIBES_IPOD_DO=copy | send-album=n | send-all | send-list=n, once the iPod is found:
    /// plans it and says yes (for trying things out). With "plan:" in front it only plans.
    pub(super) fn ipod_dev(&mut self) {
        let Ok(what) = std::env::var("VIBES_IPOD_DO") else { return };
        let (only_plan, what) = match what.strip_prefix("plan:") {
            Some(w) => (true, w.to_string()),
            None => (false, what),
        };
        if self.ipod.found.is_none() || self.ipod.job.is_some() || self.ipod.plan.is_some() || !self.ipod.msg.is_empty() || self.tracks.is_empty() {
            return;
        }
        let (k, v) = what.split_once('=').unwrap_or((&what, "0"));
        let n: usize = v.parse().unwrap_or(0);
        match k {
            "copy" => {
                self.plan_copy();
                if let (Some(Plan::Copy { dest, .. }), Ok(d)) = (&mut self.ipod.plan, std::env::var("VIBES_IPOD_DEST")) {
                    *dest = PathBuf::from(d);
                }
            }
            "send-album" => {
                let ai = self.lib.order.get(n).copied().unwrap_or(n);
                self.plan_send(SendWhat::Album(ai));
            }
            "send-list" => self.plan_send(SendWhat::Playlist(n)),
            _ => self.plan_send(SendWhat::All),
        }
        if only_plan {
            self.ipod.msg = " ".into();
            return;
        }
        self.start_plan();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe_for_any_disk() {
        assert_eq!(clean("AC/DC: Live?"), "AC_DC_ Live_");
        assert_eq!(clean("  ..."), "_");
        assert_eq!(clean("Song."), "Song");
    }

    #[test]
    fn songs_match_whatever_their_case() {
        assert_eq!(song_key("Hey Jude ", "The Beatles", "1"), song_key("hey jude", "the beatles", "1"));
        assert_ne!(song_key("Hey Jude", "The Beatles", "1"), song_key("Hey Jude", "The Beatles", "Past Masters"));
    }
}
