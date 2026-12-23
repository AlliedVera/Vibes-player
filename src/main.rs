#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analysis;
mod audio;
mod backup;
mod ipod;
mod integrity;
mod open_with;
mod mixes;
#[cfg(test)]
mod icon_art;
mod perf;
mod ipod_db;
mod booklet;
mod case_skin;
mod stats;
mod cue;
mod net;
mod pixel_font;
mod radio;
mod radio_ui;
mod theme;
mod visual;
mod lookup;
mod update;
mod case_art;
mod data;
mod ocr;
mod demo;
mod gen_art;
mod dolby;
mod eq;
mod eq_ui;
mod library;
mod look;
mod loudness;
mod media;
mod media_keys;
mod search;
mod shelf;
mod explorer;
mod split;
mod tidy;
mod tray;
mod spectrum;
#[cfg(windows)]
mod win;
#[cfg(not(windows))]
#[path = "win_other.rs"]
mod win;

use audio::Audio;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Key, Pos2, Rect, Response, Sense, Shape, Stroke, TextureHandle,
    TextureId, TextureOptions, Ui, Vec2,
};
use library::*;
use theme::dim;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

/// Used before any cover is known, for albums without art, and for error messages.
const ACCENT: Color32 = Color32::from_rgb(255, 92, 120);
/// The accent on screen right now (0xRRGGBB); follows the cover art.
static LIVE_ACCENT: AtomicU32 = AtomicU32::new(0xFF5C78);

/// Accent for filled shapes.
fn accent() -> Color32 {
    let [_, r, g, b] = LIVE_ACCENT.load(Ordering::Relaxed).to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// Accent for text and thin lines: lifted so it stays readable on the dark panels.
fn accent_bright() -> Color32 {
    let c = accent();
    let lum = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    let k = ((165.0 - lum) / (255.0 - lum)).max(0.0);
    let up = |v: u8| (v as f32 + (255.0 - v as f32) * k) as u8;
    Color32::from_rgb(up(c.r()), up(c.g()), up(c.b()))
}
/// The one border used on every box and button.
const EDGE: u8 = 52;
const BALANCE_TIP: &str = "Adjusts the volume so songs are equally loud";
/// Height kept free at the top for the macOS window buttons, which sit over our content.
const MAC_INSET: f32 = if cfg!(target_os = "macos") { 28.0 } else { 0.0 };

// ------------------------------------------------------------------ config

#[derive(Serialize, Deserialize, Clone)]
struct Source {
    path: PathBuf,
    enabled: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Config {
    folders: Vec<Source>,
    volume: f32,
    on_top: bool,
    show_list: bool,
    /// the player shows every cover in a grid instead of the cover flow
    mosaic: bool,
    /// find the tempo, key and form of every song by itself, not only the playing one
    listen_all: bool,
    repeat: u8, // 0 off, 1 all, 2 one
    /// songs in a mixed order: 0 off, 1 the whole library, 2 the album that is playing
    shuffle: u8,
    /// the song that was on when Vibes was closed, and how far it was
    resume: Option<(PathBuf, f32)>,
    last_album: String,
    view: u8,      // 0 coverflow, 1 big art, 2 mini, 3 library
    last_full: u8, // last non-mini view
    normal_size: [f32; 2],
    mini_size: [f32; 2],
    /// match the loudness of songs by moving the volume
    balance: bool,
    /// loudness to aim for, in LUFS after the volume slider
    balance_target: Option<f32>,
    eq_on: bool,
    /// library: 0 shelf, 1 spines, 2 stacks (spines lying flat)
    lib_mode: u8,
    /// library order: 0 artist, 1 album, 2 year, 3 recently added
    lib_sort: u8,
    lib_desc: bool,
    /// shelf and spines: each letter (or decade) starts a new row
    lib_rows: bool,
    /// how close the library shelves are looked at: 1 is the size that fits the window
    lib_zoom: f32,
    /// which albums the library shows: 0 all, or only those on 1 CD, 2 cassette, 3 vinyl
    lib_format: u8,
    /// all formats shown together as they come, records in bins behind the CDs (otherwise
    /// CDs, then cassettes, then records, each on shelves of their own)
    lib_mix: bool,
    /// an icon in the menu bar (macOS) or system tray (Windows)
    tray: bool,
    lib_size: [f32; 2],
    setlist_open: bool,
    playlists: Vec<shelf::Playlist>,
    playlist: usize,
    /// album key -> which case pictures are saved (case_art::ART_*)
    case_art: HashMap<String, u8>,
    /// album key -> songs found printed on its back picture
    case_spots: HashMap<String, Vec<ocr::Spot>>,
    /// albums whose case back shows the song list over its picture (otherwise the picture alone,
    /// with the songs clickable where they are printed)
    case_back_list: Vec<String>,
    /// album key -> [back, spine] styles made up by Vibes for an album with no picture of them
    /// (gen_art::BACKS, gen_art::SPINES; 0 is the plain look)
    case_gen: HashMap<String, [u8; 2]>,
    /// album key -> what it comes on (media::CD, TAPE, VINYL); missing is a CD
    case_format: HashMap<String, u8>,
    /// album key -> its booklet's pages, as files in the data folder's Booklets
    booklets: HashMap<String, Vec<String>>,
    /// song file -> how many times it was played (half of it heard)
    plays: HashMap<String, u32>,
    /// album key -> when any of it was last heard (seconds since 1970): its dust
    heard: HashMap<String, u64>,
    /// when Vibes started keeping heard: albums played before then count from it
    dust_since: u64,
    /// seconds of music heard in all
    played_secs: f64,
    /// when the first play was counted (seconds since 1970), 0 before that
    listen_since: u64,
    /// Settings > Stats: how long the most-played list is (5, 10, 15), and of what (songs, albums, artists)
    stats_top: u8,
    stats_kind: u8,
    /// albums with missing details: 0 left alone, 1 looked up and suggested, 2 filled in by itself (lookup::AUTO_MODES)
    meta_auto: u8,
    /// details found online may change song names and numbers (off: only the album's own details)
    meta_titles: bool,
    /// albums whose spine picture was checked to read the same way as the rest (or turned by hand)
    spine_upright: std::collections::HashSet<String>,
    /// album key -> looked up by itself already: 1 nothing sure found, 2 found, 3 details used
    meta_checked: HashMap<String, u8>,
    /// album key -> the MusicBrainz release suggested for it
    meta_found: HashMap<String, String>,
    /// album key -> the MusicBrainz release its details came from
    mb_release: HashMap<String, String>,
    /// look for a newer Vibes on GitHub when starting, at most once a day
    update_check: bool,
    update_last: u64,
    /// Explorer > Tidy up: the user's own folder and file name patterns (tidy::TOKENS)
    tidy_folder: String,
    tidy_file: String,
    /// how all of it looks (theme::NAMES)
    theme: u8,
    /// the colour of buttons: 0 from the cover, 1 the look's own, 2 accent_own
    accent: u8,
    accent_own: [u8; 3],
    /// 8-bit: covers in big pixels too
    pixel_covers: bool,
    /// the player and the tiny window show the visualiser
    vis: bool,
    vis_style: u8,
    /// the visualiser changes its style by itself (visual::EVERY), 0 for never
    vis_auto: u8,
    radio: radio::RadioCfg,
    eq2_default: eq::Curve,
    eq2_tracks: HashMap<String, eq::Curve>, // key = file path
    eq2_albums: HashMap<String, eq::Curve>, // key = album_key
    eq2_stations: HashMap<String, eq::Curve>, // key = the radio station's address
    // old gain-only profiles, read once and converted
    #[serde(skip_serializing)]
    eq_default: [f32; 12],
    #[serde(skip_serializing)]
    eq_tracks: HashMap<String, [f32; 12]>,
    #[serde(skip_serializing)]
    eq_albums: HashMap<String, [f32; 12]>,
}

impl Default for Config {
    fn default() -> Self {
        let mut folders = vec![];
        // Windows keeps the home folder in USERPROFILE, macOS and Linux in HOME
        if let Ok(p) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
            let m = PathBuf::from(p).join("Music");
            if m.is_dir() {
                folders.push(Source { path: m, enabled: true });
            }
        }
        Self { folders, volume: 0.8, on_top: false, show_list: true, mosaic: false, listen_all: true, repeat: 0, shuffle: 0, resume: None, last_album: String::new(), view: 0, last_full: 0, normal_size: [345.0, 525.0], mini_size: [250.0, 250.0], balance: false, balance_target: None, eq_on: true, lib_mode: 0, lib_sort: 0, lib_desc: false, lib_rows: false, lib_zoom: 1.0, lib_format: 0, lib_mix: false, tray: false, lib_size: [1180.0, 780.0], setlist_open: false, playlists: vec![], playlist: 0, case_art: HashMap::new(), case_spots: HashMap::new(), case_back_list: vec![], case_gen: HashMap::new(), case_format: HashMap::new(), booklets: HashMap::new(), plays: HashMap::new(), played_secs: 0.0, listen_since: 0, stats_top: 5, stats_kind: 0, meta_auto: 1, meta_titles: false, spine_upright: Default::default(), meta_checked: HashMap::new(), meta_found: HashMap::new(), mb_release: HashMap::new(), update_check: true, update_last: 0, eq_default: [0.0; 12], eq_tracks: HashMap::new(), eq_albums: HashMap::new(), eq2_default: eq::Curve::default(), eq2_tracks: HashMap::new(), eq2_albums: HashMap::new(), eq2_stations: HashMap::new(), tidy_folder: tidy::DEFAULT_FOLDER.into(), tidy_file: tidy::DEFAULT_FILE.into(), heard: HashMap::new(), dust_since: 0, theme: theme::GLASS, accent: 0, accent_own: [84, 156, 240], pixel_covers: true, vis: false, vis_style: 0, vis_auto: 0, radio: Default::default() }
    }
}

impl Config {
    /// Profiles saved before points could move sideways only had gains.
    fn migrate_eq(&mut self) {
        let up = |g: [f32; 12]| eq::Curve { f: eq::FREQS, g };
        if self.eq_default != [0.0; 12] {
            self.eq2_default = up(std::mem::take(&mut self.eq_default));
        }
        for (k, g) in self.eq_tracks.drain() {
            self.eq2_tracks.entry(k).or_insert(up(g));
        }
        for (k, g) in self.eq_albums.drain() {
            self.eq2_albums.entry(k).or_insert(up(g));
        }
    }
}

/// Settings folder name. VIBES_PROFILE gives a separate one, for trying things without touching the real library.
fn app_name() -> String {
    match std::env::var("VIBES_PROFILE") {
        Ok(p) if !p.is_empty() => format!("Vibes-{p}"),
        _ => "Vibes".into(),
    }
}

/// An exe with "portable" in its name keeps everything in a folder next to itself.
fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let name = exe.file_stem()?.to_string_lossy().to_lowercase();
    name.contains("portable").then(|| exe.with_file_name("Vibes-data"))
}

/// The smallest the player window goes: just the cover. The library needs room for its shelves.
const PLAYER_MIN: egui::Vec2 = vec2(150.0, 150.0);
const LIBRARY_MIN: egui::Vec2 = vec2(640.0, 480.0);

fn cache_path() -> Option<PathBuf> {
    data::data_dir().map(|d| d.join("library.json"))
}

// ------------------------------------------------------------------ editor

#[derive(Clone, Default)]
struct Field {
    text: String,
    init: String,
    mixed: bool,
}

impl Field {
    fn from_values(vals: Vec<String>) -> Self {
        let first = vals.first().cloned().unwrap_or_default();
        if vals.iter().all(|v| *v == first) {
            Field { text: first.clone(), init: first, mixed: false }
        } else {
            Field { text: String::new(), init: String::new(), mixed: true }
        }
    }
    fn dirty(&self) -> bool {
        self.text != self.init
    }
    fn edit(&self) -> Option<String> {
        self.dirty().then(|| self.text.clone())
    }
    fn num(&self) -> Option<u32> {
        self.dirty().then(|| self.text.trim().parse().unwrap_or(0))
    }
}

struct SaveDone {
    errors: Vec<String>,
    updated: Vec<Track>,
}

struct Editor {
    album_scope: bool,
    track: Track, // the focused track
    album_tracks: Vec<Track>,
    title: Field,
    artist: Field,
    album: Field,
    album_artist: Field,
    genre: Field,
    year: Field,
    track_no: Field,
    disc: Field,
    art: ArtAction,
    art_tex: Option<TextureHandle>,
    art_note: String,
    save_folder_cover: bool,
    saving: Option<Receiver<SaveDone>>,
    msg: String,
}

impl Editor {
    fn new(ctx: &egui::Context, track: Track, album_tracks: Vec<Track>, album_scope: bool) -> Self {
        let mut e = Editor {
            album_scope,
            track,
            album_tracks,
            title: Default::default(),
            artist: Default::default(),
            album: Default::default(),
            album_artist: Default::default(),
            genre: Default::default(),
            year: Default::default(),
            track_no: Default::default(),
            disc: Default::default(),
            art: ArtAction::Keep,
            art_tex: None,
            art_note: String::new(),
            save_folder_cover: false,
            saving: None,
            msg: String::new(),
        };
        e.reset_fields();
        e.load_current_art(ctx);
        e
    }

    fn targets(&self) -> Vec<&Track> {
        if self.album_scope { self.album_tracks.iter().collect() } else { vec![&self.track] }
    }

    fn reset_fields(&mut self) {
        let t = self.targets();
        let col = |f: &dyn Fn(&Track) -> String| Field::from_values(t.iter().map(|x| f(x)).collect());
        let nz = |n: u32| if n == 0 { String::new() } else { n.to_string() };
        let (title, artist, album, aa, genre, year, tn, disc) = (
            col(&|x| x.title.clone()),
            col(&|x| x.artist.clone()),
            col(&|x| x.album.clone()),
            col(&|x| x.album_artist.clone()),
            col(&|x| x.genre.clone()),
            col(&|x| nz(x.year)),
            col(&|x| nz(x.track)),
            col(&|x| nz(x.disc)),
        );
        self.title = title;
        self.artist = artist;
        self.album = album;
        self.album_artist = aa;
        self.genre = genre;
        self.year = year;
        self.track_no = tn;
        self.disc = disc;
    }

    fn load_current_art(&mut self, ctx: &egui::Context) {
        self.art = ArtAction::Keep;
        self.art_note.clear();
        let img = self
            .targets()
            .iter()
            .take(3)
            .find_map(|t| cover_bytes(&t.path))
            .and_then(|b| thumbnail(&b));
        self.art_tex = img.map(|i| ctx.load_texture("edit_art", i, TextureOptions::LINEAR));
        if self.art_tex.is_none() {
            self.art_note = "No artwork yet".into();
        }
    }

    fn set_art(&mut self, ctx: &egui::Context, raw: Vec<u8>) {
        match prepare_art(raw) {
            Ok((data, mime)) => {
                if let Some(img) = thumbnail(&data) {
                    self.art_tex = Some(ctx.load_texture("edit_art", img, TextureOptions::LINEAR));
                }
                self.art_note = format!("New artwork ready ({} KB)", data.len() / 1024);
                self.art = ArtAction::Set { data, mime };
                self.msg.clear();
            }
            Err(e) => self.msg = format!("Can't use that image: {e}"),
        }
    }
}

// ------------------------------------------------------------------ covers

enum Cover {
    Pending,
    Missing,
    Tex(TextureHandle),
}

// ------------------------------------------------------------------ app

/// The small player that opens from the menu bar or tray icon.
#[derive(Default)]
struct Popup {
    /// top-left corner on screen, in points; None while closed
    at: Option<Pos2>,
    focused: bool,
    closed_at: f64,
    seek: Option<f32>,
    /// the playing album's key and cover
    cover: Option<(String, Option<TextureHandle>)>,
    /// album whose cover was asked for on the small player's behalf
    asked: String,
}

const POP_SIZE: egui::Vec2 = egui::Vec2::new(390.0, 152.0);

struct DemoJob {
    rx: Receiver<Result<PathBuf, String>>,
    progress: Arc<AtomicUsize>,
}

struct ScanJob {
    /// the songs found, or nothing when a quiet look found no change
    rx: Receiver<Option<Vec<Track>>>,
    /// a look for new or changed files while the app runs: says nothing unless something changed
    quiet: bool,
    progress: Arc<AtomicUsize>,
}

struct App {
    cfg: Config,
    tracks: Vec<Track>,
    albums: Vec<Album>,
    view: Vec<usize>,
    search: search::Search,

    cf_pos: f32,
    cf_target: usize,
    scroll_acc: f32,
    /// when the pointer or keys were last used, to bring the playing album back after a while
    idle_since: f64,
    /// the mosaic should bring the chosen cover into view
    mosaic_reveal: bool,
    covers: HashMap<String, Cover>,
    cover_tx: Sender<CoverRequest>,
    cover_rx: Receiver<CoverReply>,
    cover_center: Arc<AtomicUsize>,
    /// where the library shows each album this moment, for the cover loader
    cover_rank: library::CoverRank,
    white: TextureHandle,
    ambient: HashMap<String, TextureHandle>,
    amb_cur: Option<String>,
    amb_prev: Option<String>,
    amb_t: f32,
    amb_want: Option<String>,
    amb_since: f64,
    follow: bool,
    eq: eq::Curve,
    eq_open: bool,
    eq_drag: Option<eq_ui::EqDrag>,
    spectrum: spectrum::Spectrum,
    mini_since: Option<f64>,
    mini_vol: bool, // volume slider of the small window is dropped down
    mini_vol_hover: bool, // the wheel changes the volume instead of the album
    /// dominant colour per album cover
    tints: HashMap<String, Color32>,
    /// album key -> the colour of the cases Vibes makes up, when it has a back picture too
    case_tints: HashMap<String, Color32>,
    /// songs this copy was started with, from Explorer, and when to look for more
    open_first: Vec<PathBuf>,
    /// the sleep timer
    sleep: Option<Sleep>,
    /// the Playlists page, when it's open
    mixes: Option<mixes::Page>,
    /// where the song was last seen playing, and where it last stopped short of its end
    heard_pos: f32,
    cut_at: Option<f32>,
    /// the mixes' covers
    mix_art: HashMap<String, TextureHandle>,
    /// started from Explorer with a song: the view to come back in next time, as this one is mini
    opened_small: Option<u8>,
    /// the window's size as it last settled, for the view it is in
    settled_size: Option<[f32; 2]>,
    open_check: f64,
    /// play button colour on screen, gliding towards the current cover's
    tint: [f32; 3],
    /// song the track list last scrolled to
    list_at: Option<PathBuf>,
    balance: loudness::Balance,
    /// tempo, key and form of songs, found in the background
    analysis: analysis::Analysis,
    /// a song started: ask for its loudness on the next frame
    balance_wanted: bool,

    audio: Audio,
    queue: Vec<Track>,
    qi: usize,
    fails: usize,
    seek_drag: Option<f32>,
    rng: u64,
    last_title: String,

    scan: Option<ScanJob>,
    show_settings: bool,
    backup: backup::Backup,
    ipod: ipod::IpodState,
    data_ui: data::DataUi,
    tray: Option<tray::Tray>,
    pop: Popup,
    /// the play and skip keys of the keyboard, and Windows' own player
    keys: Option<media_keys::Keys>,
    settings_tab: usize,
    /// the file check, and what it found
    check: integrity::FileCheck,
    editor: Option<Editor>,
    status: String,
    pending_drop_art: Option<Vec<u8>>,
    lib: shelf::Lib,
    demo: Option<DemoJob>,
    /// a folder was added while a scan was running: scan again when it ends
    rescan: bool,
    /// when the music folders were last looked through, to notice songs added since
    scanned_at: f64,
    /// when the view last changed: the window is still on its way to the new size for a moment
    switched_at: f64,
    /// how much of the playing song has been heard, to count it as played
    listen: stats::Listen,
    /// album key -> whether a cover was found for it (kept when its picture is let go)
    cover_seen: HashMap<String, bool>,
    /// album details from MusicBrainz
    lookup: lookup::Lookup,
    updater: update::Updater,
    vis: visual::Vis,
    /// the visualiser fills the screen
    vis_full: bool,
    /// when the visualiser's style was last changed: its name shows for a moment (None: now)
    vis_named: Option<f64>,
    /// when the pointer last moved over the visualiser on the whole screen
    vis_moved: f64,
    radio: radio_ui::RadioUi,
    /// the song in the queue was left off at this second last time; it carries on from there
    resume: Option<f32>,
}

/// The width of the widest of these texts, for lining up a column.
fn widest(p: &egui::Painter, font: FontId, texts: impl Iterator<Item = String>) -> f32 {
    texts.map(|t| p.layout_no_wrap(t, font.clone(), Color32::WHITE).size().x).fold(0.0, f32::max)
}

fn fmt_time(secs: f32) -> String {
    let s = secs.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut cfg: Config = cc
            .storage
            .and_then(|s| eframe::get_value(s, "cfg"))
            .unwrap_or_default();
        cfg.migrate_eq();
        // for trying things out: VIBES_THEME=0..3
        if let Some(t) = std::env::var("VIBES_THEME").ok().and_then(|s| s.parse().ok()) {
            cfg.theme = t;
        }
        cfg.theme = cfg.theme.min(theme::AERO);
        theme::apply(&cc.egui_ctx, cfg.theme);
        cc.egui_ctx.add_plugin(theme::Pixels);

        let tracks: Vec<Track> = cache_path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();

        let cover_center = Arc::new(AtomicUsize::new(usize::MAX));
        let cover_rank: library::CoverRank = Default::default();
        let (cover_tx, cover_rx) = spawn_cover_worker(cc.egui_ctx.clone(), cover_center.clone(), cover_rank.clone());
        let white = cc.egui_ctx.load_texture(
            "white",
            rounded_white(),
            TextureOptions::LINEAR,
        );

        let mut app = App {
            audio: Audio::new(cfg.volume),
            cfg,
            tracks,
            albums: vec![],
            view: vec![],
            search: Default::default(),
            cf_pos: 0.0,
            cf_target: 0,
            scroll_acc: 0.0,
            idle_since: 0.0,
            mosaic_reveal: true,
            covers: HashMap::new(),
            cover_tx,
            cover_rx,
            cover_center,
            cover_rank,
            white,
            ambient: HashMap::new(),
            amb_cur: None,
            amb_prev: None,
            amb_t: 1.0,
            amb_want: None,
            amb_since: 0.0,
            follow: false,
            eq: eq::Curve::default(),
            eq_open: false,
            eq_drag: None,
            list_at: None,
            balance: Default::default(),
            analysis: Default::default(),
            balance_wanted: false,
            spectrum: Default::default(),
            mini_since: None,
            mini_vol: false,
            mini_vol_hover: false,
            tints: HashMap::new(),
            case_tints: HashMap::new(),
            open_first: open_with::songs_in_args(),
            sleep: None,
            mixes: None,
            heard_pos: 0.0,
            cut_at: None,
            mix_art: HashMap::new(),
            opened_small: None,
            settled_size: None,
            open_check: 0.0,
            tint: [ACCENT.r() as f32, ACCENT.g() as f32, ACCENT.b() as f32],
            queue: vec![],
            qi: 0,
            fails: 0,
            seek_drag: None,
            rng: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(88172645463325252)
                | 1,
            last_title: String::new(),
            scan: None,
            show_settings: false,
            backup: backup::Backup::default(),
            ipod: ipod::IpodState::default(),
            data_ui: Default::default(),
            tray: None,
            pop: Popup::default(),
            keys: None,
            settings_tab: 0,
            check: Default::default(),
            editor: None,
            status: String::new(),
            pending_drop_art: None,
            lib: Default::default(),
            demo: None,
            rescan: false,
            scanned_at: 0.0,
            switched_at: -10.0,
            listen: Default::default(),
            cover_seen: HashMap::new(),
            lookup: Default::default(),
            updater: Default::default(),
            vis: Default::default(),
            vis_full: false,
            vis_named: None,
            vis_moved: 0.0,
            radio: Default::default(),
            resume: None,
        };
        update::tidy();
        app.new_pictures(&cc.egui_ctx);
        // closed while the visualiser filled the screen: start as a window
        if cfg!(windows) {
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        // the window is there, so smooth edges work here (see smooth_start)
        if cc.gl.as_ref().is_some_and(|gl| {
            use eframe::glow::HasContext;
            // SAFETY: only asks for a number
            unsafe { gl.get_parameter_i32(eframe::glow::SAMPLES) > 0 }
        }) {
            if let Some(f) = smooth_note() {
                let _ = std::fs::remove_file(f);
            }
        }
        // folders passed on the command line are added as sources
        for a in std::env::args().skip(1) {
            let p = PathBuf::from(a);
            if p.is_dir() && !app.cfg.folders.iter().any(|f| f.path == p) {
                app.cfg.folders.push(Source { path: p, enabled: true });
            }
        }
        app.drop_disabled_tracks();
        let want = app.cfg.last_album.clone();
        app.rebuild(Some(want));
        app.cf_pos = app.cf_target as f32;
        app.eq = app.cfg.eq2_default;
        app.apply_eq();
        win::attach(cc);
        // a copy that only takes a picture of itself leaves the keys alone
        if std::env::var("VIBES_SHOT").is_err() {
            app.keys = media_keys::Keys::new(&cc.egui_ctx, win::hwnd());
        }
        app.cfg.mini_size = [app.cfg.mini_size[0].min(app.cfg.mini_size[1]).max(120.0); 2];
        if app.cfg.view == 2 {
            win::set_mini(true);
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(vec2(120.0, 120.0)));
            // the restored size still counts the title bar, so set ours or the window grows on every start
            let [w, h] = app.cfg.mini_size;
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(w, h)));
        }
        // starting in the library: its own smallest size (switching views sets it otherwise)
        if app.cfg.view == 3 {
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(LIBRARY_MIN));
        }
        // and each view at its own size: the window may have been left small last time (a song
        // opened from Explorer starts the mini player)
        // (sent on the first frame: the window isn't there yet)
        if app.cfg.on_top {
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        }
        if app.cfg.dust_since == 0 {
            app.cfg.dust_since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        }
        // for trying things out: VIBES_MUSIC=folder is the only music folder (use with VIBES_PROFILE)
        if let Ok(m) = std::env::var("VIBES_MUSIC") {
            let m = PathBuf::from(m);
            app.cfg.folders = vec![Source { path: m.clone(), enabled: true }];
            app.tracks.retain(|t| t.path.starts_with(&m));
            app.rebuild(None);
        }
        // ready to carry on with the last song, without playing it yet
        if let Some((path, at)) = app.cfg.resume.take() {
            if let Some(t) = app.tracks.iter().find(|t| t.path == path).cloned() {
                app.queue_from(&t);
                app.resume = Some(at);
            }
        }
        app.learn_writing(&cc.egui_ctx);
        app.start_scan(&cc.egui_ctx);
        app
    }

    // ---- library -------------------------------------------------------

    fn enabled_folders(&self) -> Vec<PathBuf> {
        self.cfg.folders.iter().filter(|f| f.enabled).map(|f| f.path.clone()).collect()
    }

    fn drop_disabled_tracks(&mut self) {
        let roots = self.enabled_folders();
        self.tracks.retain(|t| roots.iter().any(|r| t.path.starts_with(r)));
    }

    fn current_album_key(&self) -> Option<String> {
        self.view.get(self.cf_target).map(|&a| self.albums[a].key.clone())
    }

    /// Rebuild albums + filtered view, trying to stay on `keep` album.
    fn rebuild(&mut self, keep: Option<String>) {
        let keep = keep.or_else(|| self.current_album_key());
        self.tracks.iter_mut().for_each(library::fill_disc);
        library::fill_album_artists(&mut self.tracks);
        self.albums = build_albums(&self.tracks);
        self.lib.dirty = true;
        self.view = (0..self.albums.len()).collect();
        self.refresh_search(); // results hold album indices
        self.cf_target = keep
            .and_then(|k| self.view.iter().position(|&a| self.albums[a].key == k))
            .unwrap_or(0)
            .min(self.view.len().saturating_sub(1));
        self.cf_pos = self.cf_pos.min(self.view.len().saturating_sub(1) as f32);
    }

    /// Songs named in Japanese, Korean, Arabic and so on need letters of their own.
    fn learn_writing(&self, ctx: &egui::Context) {
        theme::learn_writing(ctx, self.tracks.iter().flat_map(|t| [t.title.as_str(), &t.artist, &t.album]));
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        self.scan_folders(ctx, false);
    }

    /// Looks for songs added, changed or removed since the last look: when the window is come
    /// back to, and every couple of minutes. Nothing changes on screen unless something did.
    fn watch_folders(&mut self, ctx: &egui::Context) {
        const EVERY: f64 = 120.0;
        let now = ctx.input(|i| i.time);
        let back = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true))));
        let since = now - self.scanned_at;
        if (back && since > 5.0) || since > EVERY {
            self.scan_folders(ctx, true);
        }
        ctx.request_repaint_after(Duration::from_secs_f64((EVERY - since).max(1.0)));
    }

    fn scan_folders(&mut self, ctx: &egui::Context, quiet: bool) {
        if self.scan.is_some() {
            return;
        }
        self.scanned_at = ctx.input(|i| i.time);
        let folders = self.enabled_folders();
        if folders.is_empty() {
            return;
        }
        let progress = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = std::sync::mpsc::channel();
        let (p2, cache, ctx2) = (progress.clone(), self.tracks.clone(), ctx.clone());
        std::thread::Builder::new()
            .name("scan".into())
            .spawn(move || {
                let sig = |v: &[Track]| v.iter().map(|t| (t.path.clone(), t.mtime, t.size)).collect::<std::collections::HashSet<_>>();
                let before = quiet.then(|| sig(&cache));
                let t = scan(&folders, cache, &p2);
                let same = before.is_some_and(|b| b == sig(&t));
                let _ = tx.send((!same).then_some(t));
                ctx2.request_repaint();
            })
            .ok();
        self.scan = Some(ScanJob { rx, progress, quiet });
    }

    fn save_cache(&self) {
        if let Some(p) = cache_path() {
            let data = self.tracks.clone();
            std::thread::spawn(move || {
                if let Some(d) = p.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                if let Ok(b) = serde_json::to_vec(&data) {
                    let _ = data::write_safely(&p, &b);
                }
            });
        }
    }

    fn demo_dir() -> Option<PathBuf> {
        data::default_dir().map(|d| d.join("Demo Library"))
    }

    /// Write the made-up albums in the background, then add their folder.
    fn start_demo(&mut self, ctx: &egui::Context) {
        if self.demo.is_some() {
            return;
        }
        let Some(dir) = Self::demo_dir() else {
            self.status = "No place to put the demo library".into();
            return;
        };
        let progress = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = std::sync::mpsc::channel();
        let (p2, ctx2) = (progress.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = demo::generate(&dir, &p2).map(|_| dir);
            let _ = tx.send(r);
            ctx2.request_repaint();
        });
        self.demo = Some(DemoJob { rx, progress });
    }

    fn poll_demo(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.demo else { return };
        ctx.request_repaint_after(Duration::from_millis(200));
        let Ok(r) = job.rx.try_recv() else { return };
        self.demo = None;
        match r {
            Ok(dir) => {
                match self.cfg.folders.iter_mut().find(|f| f.path == dir) {
                    Some(f) => f.enabled = true,
                    None => self.cfg.folders.push(Source { path: dir, enabled: true }),
                }
                if self.scan.is_some() {
                    self.rescan = true;
                } else {
                    self.start_scan(ctx);
                }
            }
            Err(e) => self.status = format!("Demo library: {e}"),
        }
    }

    fn poll_scan(&mut self, ctx: &egui::Context) {
        let done = self.scan.as_ref().and_then(|s| s.rx.try_recv().ok());
        if let Some(t) = done {
            self.scan = None;
            let Some(t) = t else { return }; // nothing new
            // the albums are numbered afresh: keep an open case on its album, by name
            let open_key = self.lib.open.as_ref().and_then(|o| self.albums.get(o.ai)).map(|a| a.key.clone());
            self.tracks = t;
            self.rebuild(None);
            self.learn_writing(ctx);
            if let Some(k) = open_key {
                match self.albums.iter().position(|a| a.key == k) {
                    Some(ai) => {
                        if let Some(o) = self.lib.open.as_mut() {
                            o.ai = ai;
                        }
                    }
                    None => self.lib.open = None,
                }
            }
            self.lib.drag = None;
            self.save_cache();
            self.analysis.library(ctx, &self.tracks, self.cfg.listen_all);
            if std::mem::take(&mut self.rescan) {
                self.start_scan(ctx);
            }
        }
    }

    // ---- covers --------------------------------------------------------

    fn poll_covers(&mut self, ctx: &egui::Context) {
        // a few a frame: each is a picture to send to the graphics card. The rest next frame,
        // which comes at once.
        for n in 0..4 {
            let Ok(r) = self.cover_rx.try_recv() else { break };
            if n == 3 {
                ctx.request_repaint();
            }
            if r.skipped {
                // passed over while browsing by: asked for again when it is next in view
                self.covers.remove(&r.key);
                continue;
            }
            match r.image {
                Some(img) => {
                    let amb = r.ambient.unwrap_or_else(|| ambient_image(&img));
                    self.tints.insert(r.key.clone(), r.tint);
                    match r.case_tint {
                        Some(c) => self.case_tints.insert(r.key.clone(), c),
                        None => self.case_tints.remove(&r.key),
                    };
                    let soft = if theme::pixel() { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
                    self.ambient.insert(r.key.clone(), ctx.load_texture(format!("amb-{}", r.key), amb, soft));
                    let h = if theme::pixel() && self.cfg.pixel_covers {
                        ctx.load_texture(format!("cover-{}", r.key), theme::pixel_picture(&img), theme::BLOCKY)
                    } else {
                        ctx.load_texture(format!("cover-{}", r.key), img, theme::SMOOTH)
                    };
                    self.cover_seen.insert(r.key.clone(), true);
                    self.covers.insert(r.key, Cover::Tex(h));
                }
                None => {
                    self.cover_seen.insert(r.key.clone(), false);
                    self.covers.insert(r.key, Cover::Missing);
                }
            }
        }
    }

    /// Loads the covers up to `reach` places either side of the one in front.
    fn ensure_covers(&mut self, reach: usize) {
        if self.view.is_empty() {
            return;
        }
        let center = self.cf_pos.round() as i64;
        let reach = reach.max(8) as i64;
        let near: Vec<usize> = (-reach..=reach).map(|o| center + o).filter(|&v| v >= 0 && (v as usize) < self.view.len()).map(|v| v as usize).collect();
        self.ensure_covers_of(&near, self.view[self.cf_target.min(self.view.len() - 1)]);
    }

    /// Loads the covers of these places in the view (nearest `first` first) and lets go of
    /// ones far from them.
    fn ensure_covers_of(&mut self, places: &[usize], first: usize) {
        if self.view.is_empty() {
            return;
        }
        self.cover_center.store(first, Ordering::Relaxed);
        // not in the library: nothing there is in sight
        if let Ok(mut r) = self.cover_rank.lock() {
            r.clear();
        }
        library::COVER_REACH.store(places.iter().map(|&v| self.view[v].abs_diff(first)).max().unwrap_or(0).max(12), Ordering::Relaxed);
        let center = self.cf_pos.round() as i64;
        for &vi in places {
            let ai = self.view[vi];
            let key = self.albums[ai].key.clone();
            if self.covers.contains_key(&key) {
                continue;
            }
            let paths = self.albums[ai].tracks.iter().take(3).map(|&t| self.tracks[t].path.clone()).collect();
            self.covers.insert(key.clone(), Cover::Pending);
            let _ = self.cover_tx.send(CoverRequest { album: ai, key, paths, always: false });
        }
        // evict far-away textures
        if self.covers.len() > 40.max(places.len() + 30) {
            let mut keep: std::collections::HashSet<String> = (-14i64..=14)
                .filter_map(|o| {
                    let vi = center + o;
                    (vi >= 0 && (vi as usize) < self.view.len()).then(|| self.albums[self.view[vi as usize]].key.clone())
                })
                .collect();
            keep.extend(places.iter().map(|&vi| self.albums[self.view[vi]].key.clone()));
            self.covers.retain(|k, c| keep.contains(k) || matches!(c, Cover::Pending));
        }
    }

    /// Glide the play button towards the cover of the playing song (or the selected album).
    fn update_tint(&mut self, ctx: &egui::Context) {
        let playing = self.queue.get(self.qi).filter(|_| self.audio.has_track()).map(album_key);
        let c = match self.cfg.accent {
            1 => theme::own_accent(theme::id()),
            2 => Color32::from_rgb(self.cfg.accent_own[0], self.cfg.accent_own[1], self.cfg.accent_own[2]),
            _ if self.cfg.radio.on => self.station_tint(ctx),
            _ => {
                let Some(key) = playing.or_else(|| self.current_album_key()) else { return };
                match (self.tints.get(&key), self.covers.get(&key)) {
                    (Some(c), _) => *c,
                    (None, Some(Cover::Missing)) => ACCENT,
                    _ => return, // still loading
                }
            }
        };
        let goal = [c.r() as f32, c.g() as f32, c.b() as f32];
        let k = 1.0 - (-ctx.input(|i| i.stable_dt).min(0.05) * 8.0).exp();
        let mut moving = false;
        for (v, g) in self.tint.iter_mut().zip(goal) {
            if (g - *v).abs() < 1.0 {
                *v = g;
            } else {
                *v += (g - *v) * k;
                moving = true;
            }
        }
        let now = u32::from_be_bytes([0, self.tint[0] as u8, self.tint[1] as u8, self.tint[2] as u8]);
        if LIVE_ACCENT.swap(now, Ordering::Relaxed) != now {
            ctx.global_style_mut(|s| {
                s.visuals.selection.bg_fill = accent().linear_multiply(0.7);
                s.visuals.hyperlink_color = accent_bright();
            });
        }
        if moving {
            ctx.request_repaint();
        }
    }

    fn tex_for(&self, ai: usize) -> Option<TextureId> {
        match self.covers.get(&self.albums[ai].key) {
            Some(Cover::Tex(h)) => Some(h.id()),
            _ => None,
        }
    }

    // ---- playback ------------------------------------------------------

    fn rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    fn play_album(&mut self, ai: usize, start: usize) {
        let q: Vec<Track> = self.albums[ai].tracks.iter().map(|&t| self.tracks[t].clone()).collect();
        // an album picked by hand is what plays, not the mixed library
        if self.cfg.shuffle == 1 {
            self.cfg.shuffle = 0;
        }
        self.follow = false;
        self.queue = q;
        self.qi = start.min(self.queue.len().saturating_sub(1));
        if self.cfg.shuffle == 2 {
            self.mix_rest();
        }
        self.fails = 0;
        self.play_current();
    }

    /// The album as a whole, not from a song that was picked: shuffled, it starts anywhere.
    fn play_whole(&mut self, ai: usize) {
        let n = self.albums[ai].tracks.len().max(1);
        let start = if self.cfg.shuffle == 2 { (self.rand() % n as u64) as usize } else { 0 };
        self.play_album(ai, start);
    }

    fn mix(&mut self, q: &mut [Track]) {
        for i in (1..q.len()).rev() {
            let j = (self.rand() % (i as u64 + 1)) as usize;
            q.swap(i, j);
        }
    }

    /// The song at `qi` first, the others after it in a mixed order.
    fn mix_rest(&mut self) {
        let mut q = std::mem::take(&mut self.queue);
        if !q.is_empty() {
            let first = q.remove(self.qi.min(q.len() - 1));
            self.mix(&mut q);
            q.insert(0, first);
        }
        self.queue = q;
        self.qi = 0;
    }

    /// The queue as the shuffle button has it, round the song given: its album, or everything.
    fn queue_from(&mut self, t: &Track) {
        let key = album_key(t);
        let all = self.cfg.shuffle == 1;
        let q: Vec<Track> = self.albums.iter().filter(|a| all || a.key == key).flat_map(|a| a.tracks.iter().map(|&i| self.tracks[i].clone())).collect();
        match q.iter().position(|x| x.path == t.path) {
            Some(i) => (self.queue, self.qi) = (q, i),
            // no longer in the library
            None => (self.queue, self.qi) = (vec![t.clone()], 0),
        }
        if self.cfg.shuffle != 0 {
            self.mix_rest();
        }
        self.follow = all;
    }

    /// The shuffle button: off, the whole library, the album. The song that is on stays on, only
    /// what comes after it changes; with nothing on, it starts playing.
    fn set_shuffle(&mut self, mode: u8) {
        self.cfg.shuffle = mode;
        match self.queue.get(self.qi).filter(|_| self.audio.has_track() || self.resume.is_some()).cloned() {
            Some(t) => self.queue_from(&t),
            None if mode == 1 => self.shuffle_all(),
            None if mode == 2 => {
                if let Some(&ai) = self.view.get(self.cf_target) {
                    self.play_whole(ai);
                }
            }
            None => {}
        }
    }

    fn shuffle_all(&mut self) {
        let mut q: Vec<Track> = self
            .view
            .iter()
            .flat_map(|&a| self.albums[a].tracks.iter().map(|&t| self.tracks[t].clone()).collect::<Vec<_>>())
            .collect();
        self.mix(&mut q);
        self.follow = true;
        self.queue = q;
        self.qi = 0;
        self.fails = 0;
        self.play_current();
    }

    fn play_current(&mut self) {
        let Some(t) = self.queue.get(self.qi).cloned() else { return };
        self.heard_pos = 0.0;
        self.cut_at = None;
        self.resume = None;
        if self.cfg.radio.on {
            self.radio_leave();
        }
        self.load_eq_for(&t);
        self.balance_before(&t.path);
        self.balance_wanted = true;
        match self.audio.play_file(&t.path) {
            Ok(()) => {
                self.listen.restart();
                self.status.clear();
                self.fails = 0;
                if self.follow {
                    self.follow_playing();
                }
                // the song after this one is read into memory meanwhile
                let next = if self.qi + 1 < self.queue.len() { self.queue.get(self.qi + 1) } else if self.cfg.repeat == 1 { self.queue.first() } else { None };
                if let Some(n) = next {
                    let p = crate::cue::split(&n.path).map(|(f, _)| f).unwrap_or_else(|| n.path.clone());
                    audio::preload(&p);
                }
            }
            Err(e) => {
                self.status = format!("{}: {}", t.title, e);
                self.audio.stop();
                self.fails += 1;
                if self.fails < self.queue.len() && self.qi + 1 < self.queue.len() {
                    self.qi += 1;
                    self.play_current();
                }
            }
        }
    }

    fn next(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        if self.qi + 1 < self.queue.len() {
            self.qi += 1;
        } else if self.cfg.repeat == 1 {
            if self.cfg.shuffle != 0 {
                // another order for the next round, not starting with the song that just ended
                let mut q = std::mem::take(&mut self.queue);
                let last = q.last().map(|t| t.path.clone());
                self.mix(&mut q);
                let n = q.len();
                if n > 1 && q.first().map(|t| &t.path) == last.as_ref() {
                    q.swap(0, n - 1);
                }
                self.queue = q;
            }
            self.qi = 0;
        } else {
            return;
        }
        self.play_current();
    }

    fn prev(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        if self.audio.pos() > 3.0 || self.qi == 0 {
            self.audio.seek(0.0);
            return;
        }
        self.qi -= 1;
        self.play_current();
    }

    /// Starts or stops the tray icon to match the setting, and acts on its menu.
    fn tick_tray(&mut self, ctx: &egui::Context) {
        if self.cfg.tray && self.tray.is_none() {
            match tray::Tray::new(ctx) {
                Ok(t) => {
                    if std::env::var("VIBES_SHOT").is_ok() {
                        eprintln!("tray icon added");
                    }
                    self.tray = Some(t);
                }
                Err(e) => {
                    self.status = format!("Couldn't add the icon: {e}");
                    eprintln!("{}", self.status);
                    self.cfg.tray = false;
                }
            }
        } else if !self.cfg.tray && self.tray.is_some() {
            self.tray = None;
        }
        if self.tray.is_none() {
            self.pop.at = None;
            return;
        }
        let sounding = self.sounding();
        let song = match self.queue.get(self.qi) {
            _ if self.cfg.radio.on => self.shown_station().map(|s| s.name).unwrap_or_default(),
            Some(tr) if self.audio.has_track() => {
                if tr.artist.is_empty() { tr.title.clone() } else { format!("{}  –  {}", tr.title, tr.artist) }
            }
            _ => String::new(),
        };
        let Some(t) = &mut self.tray else { return };
        t.update(&song, sounding);
        let cmds = t.commands();
        self.track_pop_cover();
        for c in cmds {
            use egui::ViewportCommand as V;
            match c {
                tray::Cmd::Show => {
                    ctx.send_viewport_cmd(V::Visible(true));
                    ctx.send_viewport_cmd(V::Minimized(false));
                    ctx.send_viewport_cmd(V::Focus);
                }
                tray::Cmd::PlayPause => self.press_play(ctx),
                tray::Cmd::Next => self.press_skip(ctx, 1),
                tray::Cmd::Prev => self.press_skip(ctx, -1),
                tray::Cmd::Quit => ctx.send_viewport_cmd(V::Close),
                tray::Cmd::Popup(r) => self.toggle_popup(ctx, r),
            }
        }
    }

    /// Opens the small player under the menu bar icon (or above the tray icon), or closes it.
    fn toggle_popup(&mut self, ctx: &egui::Context, r: [f64; 4]) {
        let now = ctx.input(|i| i.time);
        // the click that took focus away already closed it
        if self.pop.at.is_some() || now - self.pop.closed_at < 0.35 {
            self.pop.at = None;
            return;
        }
        let ppp = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0).max(0.5);
        let [x, y, w, h] = r.map(|v| v as f32 / ppp);
        let screen = ctx.input(|i| i.viewport().monitor_size).unwrap_or(vec2(1440.0, 900.0));
        let mut px = (x + w / 2.0 - POP_SIZE.x / 2.0).max(8.0);
        if x < screen.x {
            px = px.min((screen.x - POP_SIZE.x - 8.0).max(8.0));
        }
        // the menu bar is at the top, the taskbar usually at the bottom
        let py = if y > screen.y / 2.0 { y - POP_SIZE.y - 10.0 } else { y + h + 6.0 };
        self.pop.at = Some(pos2(px, py));
        self.pop.focused = false;
    }

    /// Keeps a cover of the playing album for the small player, whatever the main window shows.
    fn track_pop_cover(&mut self) {
        let Some(key) = self.queue.get(self.qi).filter(|_| self.audio.has_track()).map(album_key) else { return };
        if self.pop.cover.as_ref().is_some_and(|c| c.0 == key) {
            return;
        }
        match self.covers.get(&key) {
            Some(Cover::Tex(h)) => self.pop.cover = Some((key, Some(h.clone()))),
            // "missing" can also mean skipped because the main window was elsewhere: ask once ourselves
            Some(Cover::Missing) if self.pop.asked == key => self.pop.cover = Some((key, None)),
            Some(Cover::Pending) => {}
            _ => {
                self.pop.asked = key.clone();
                if let Some(ai) = self.albums.iter().position(|a| a.key == key) {
                    let paths = self.albums[ai].tracks.iter().take(3).map(|&t| self.tracks[t].path.clone()).collect();
                    self.covers.insert(key.clone(), Cover::Pending);
                    let _ = self.cover_tx.send(CoverRequest { album: ai, key, paths, always: true });
                }
            }
        }
    }

    fn tray_popup(&mut self, ctx: &egui::Context) {
        let Some(at) = self.pop.at else { return };
        let builder = egui::ViewportBuilder::default()
            .with_title("Vibes")
            .with_position(at)
            .with_inner_size(POP_SIZE)
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_window_level(egui::WindowLevel::AlwaysOnTop)
            .with_taskbar(false);
        let mut close = false;
        ctx.show_viewport_immediate(popup_id(), builder, |ui, _| {
            let full = ui.ctx().content_rect();
            close = self.popup_ui(ui, full);
        });
        if close {
            self.pop.at = None;
            self.pop.closed_at = ctx.input(|i| i.time);
        }
    }

    /// Cover, song, seek bar and buttons. Returns true when it should close.
    fn popup_ui(&mut self, ui: &mut Ui, full: Rect) -> bool {
        let ctx = ui.ctx().clone();
        let (focused, asked, esc) = ctx.input(|i| (i.viewport().focused, i.viewport().close_requested(), i.key_pressed(Key::Escape)));
        let mut close = asked || esc;
        match focused {
            Some(true) => self.pop.focused = true,
            // clicked somewhere else
            Some(false) if self.pop.focused => close = true,
            _ => {}
        }
        let p = ui.painter().clone();
        p.rect_filled(full, 14.0, theme::dialog());
        p.rect_stroke(full, 14.0, theme::edge(), egui::StrokeKind::Inside);

        let pad = 14.0;
        let side = full.height() - 2.0 * pad;
        let cover = Rect::from_min_size(full.min + vec2(pad, pad), vec2(side, side));
        let cur = self.queue.get(self.qi).cloned().filter(|_| self.audio.has_track());
        let key = cur.as_ref().map(album_key);
        match self.pop.cover.as_ref().filter(|c| Some(&c.0) == key.as_ref()).and_then(|c| c.1.as_ref()) {
            Some(tex) => {
                egui::Image::new((tex.id(), cover.size())).corner_radius(8.0).paint_at(ui, cover);
            }
            None => {
                p.rect_filled(cover, 8.0, theme::panel());
                p.circle_stroke(cover.center(), side * 0.32, Stroke::new(2.0, Color32::from_gray(70)));
                p.circle_filled(cover.center(), side * 0.07, Color32::from_gray(70));
            }
        }
        let cr = ui.interact(cover, egui::Id::new("pop_cover"), Sense::click()).on_hover_text("Open Vibes");
        if cr.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let mut show = cr.clicked();

        let x0 = cover.right() + 14.0;
        let x1 = full.right() - pad;
        let tw = x1 - x0;
        let (title, artist, album, dur) = match &cur {
            Some(t) => (t.title.clone(), t.artist.clone(), t.album.clone(), t.secs as f32),
            None => ("Nothing playing".to_string(), "Press play to start listening".to_string(), String::new(), 0.0),
        };
        let top = full.top() + pad;
        // room on the right of the title for the "open the window" button
        let open = Rect::from_min_size(pos2(x1 - 30.0, top - 2.0), vec2(30.0, 26.0));
        // buttons sit on the cover's bottom edge, the seek bar a clear gap above them,
        // and the lines of text centred in the space that is left
        let (small, big) = (icon_size(Icon::Next, false), icon_size(Icon::Play, true));
        let cy = cover.bottom() - big.y / 2.0;
        let bar = Rect::from_center_size(pos2(x0 + tw / 2.0, cy - big.y / 2.0 - 16.0), vec2(tw, 14.0));
        let mut lines: Vec<(&str, f32, Color32, f32)> = vec![(&title, theme::ts(15.0), ui.visuals().strong_text_color(), 20.0)];
        if !artist.is_empty() {
            lines.push((&artist, theme::ts(13.0), dim(), 19.0));
        }
        if !album.is_empty() && album != title {
            lines.push((&album, theme::ts(12.0), dim().gamma_multiply(0.75), 17.0));
        }
        let total: f32 = lines.iter().map(|l| l.3).sum();
        let mut y = top + ((bar.top() - top - total) / 2.0).max(0.0);
        for (text, size, col, h) in lines {
            elided(&p, pos2(x0, y + h / 2.0), text, size, col, open.left() - x0 - 6.0);
            y += h;
        }
        if icon_button_at(ui, open, Icon::Expand, None, "pop_open").on_hover_text("Open Vibes").clicked() {
            show = true;
        }

        // seek bar
        let pos = self.audio.pos();
        let frac = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) } else { 0.0 };
        let resp = ui.interact(bar, egui::Id::new("pop_seek"), Sense::click_and_drag());
        let shown = self.pop.seek.unwrap_or(frac);
        let track = Rect::from_center_size(bar.center(), vec2(bar.width(), 4.0));
        p.rect_filled(track, 2.0, Color32::from_gray(50));
        let fill = Rect::from_min_max(track.min, pos2(track.left() + track.width() * shown, track.bottom()));
        p.rect_filled(fill, 2.0, accent_bright());
        if resp.hovered() || resp.dragged() {
            p.circle_filled(pos2(fill.right(), bar.center().y), 5.0, Color32::WHITE);
        }
        if let Some(pp) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
            self.pop.seek = Some(((pp.x - track.left()) / track.width()).clamp(0.0, 1.0));
        }
        if resp.drag_stopped() || resp.clicked() {
            if let Some(f) = self.pop.seek.take().filter(|_| dur > 0.0) {
                self.audio.seek(f * dur);
            }
        }

        // buttons, with the time on the right
        let r_prev = Rect::from_center_size(pos2(x0 + small.x / 2.0, cy), small);
        let r_play = Rect::from_center_size(pos2(r_prev.right() + 5.0 + big.x / 2.0, cy), big);
        let r_next = Rect::from_center_size(pos2(r_play.right() + 5.0 + small.x / 2.0, cy), small);
        if icon_button_at(ui, r_prev, Icon::Prev, None, "pop_prev").clicked() {
            self.prev();
        }
        let playing = self.audio.has_track() && !self.audio.is_paused();
        if icon_button_at(ui, r_play, if playing { Icon::Pause } else { Icon::Play }, Some(accent()), "pop_play").clicked() {
            self.toggle_pause();
        }
        if icon_button_at(ui, r_next, Icon::Next, None, "pop_next").clicked() {
            self.next();
        }
        if dur > 0.0 {
            let shown_pos = self.pop.seek.map(|f| f * dur).unwrap_or(pos);
            p.text(pos2(x1, cy), Align2::RIGHT_CENTER, format!("{} / {}", fmt_time(shown_pos), fmt_time(dur)), theme::font(12.0), dim());
        }

        if show {
            let root = egui::ViewportId::ROOT;
            ctx.send_viewport_cmd_to(root, egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd_to(root, egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(root, egui::ViewportCommand::Focus);
            close = true;
        }
        if playing {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        close
    }

    /// Tells the system's media controls what is playing, and does what was pressed there.
    fn tick_keys(&mut self, ctx: &egui::Context) {
        let Some(k) = &self.keys else { return };
        for p in k.presses() {
            use media_keys::Press;
            match p {
                Press::Play if !self.sounding() => self.press_play(ctx),
                Press::Pause if self.sounding() => self.press_play(ctx),
                Press::Next => self.press_skip(ctx, 1),
                Press::Prev => self.press_skip(ctx, -1),
                Press::Seek(to) if !self.cfg.radio.on && self.audio.has_track() => self.audio.seek(to),
                _ => {}
            }
        }
        let playing = self.sounding();
        let now = if self.cfg.radio.on {
            let (title, artist) = self.now_text();
            Some(media_keys::Now { title, artist, album: "Internet radio".into(), ..Default::default() })
        } else {
            self.queue.get(self.qi).filter(|_| self.audio.has_track()).map(|t| media_keys::Now {
                title: t.title.clone(),
                artist: t.artist.clone(),
                album: t.album.clone(),
                art: Some((album_key(t), t.path.clone())),
                secs: t.secs as f32,
            })
        };
        let pos = if self.cfg.radio.on { 0.0 } else { self.audio.pos() };
        if let Some(k) = &mut self.keys {
            k.show(now, playing, pos);
        }
    }

    /// The play button: for the song, or the radio when that is what is on.
    fn press_play(&mut self, ctx: &egui::Context) {
        if self.cfg.radio.on { self.radio_toggle(ctx) } else { self.toggle_pause() }
    }

    /// The buttons either side of it: the next (1) or last (-1) song, or station.
    fn press_skip(&mut self, ctx: &egui::Context, by: i32) {
        match (self.cfg.radio.on, by > 0) {
            (true, _) => self.radio_step(ctx, by),
            (_, true) => self.next(),
            _ => self.prev(),
        }
    }

    fn toggle_pause(&mut self) {
        if self.audio.has_track() {
            let p = self.audio.is_paused();
            self.audio.set_paused(!p);
        } else if !self.queue.is_empty() {
            let at = self.resume.take();
            self.play_current();
            if let Some(at) = at.filter(|_| self.audio.has_track()) {
                self.audio.seek(at);
            }
        } else if self.cfg.shuffle == 1 {
            self.shuffle_all();
        } else if let Some(&ai) = self.view.get(self.cf_target) {
            self.play_whole(ai);
        }
    }

    fn on_track_end(&mut self) {
        // the sleep timer set to the end of this song
        if matches!(self.sleep, Some(Sleep::AfterSong)) {
            self.sleep = None;
            self.audio.stop();
            if self.qi + 1 < self.queue.len() {
                self.qi += 1;
            }
            return;
        }
        match self.cfg.repeat {
            2 => self.play_current(),
            _ => {
                if self.qi + 1 < self.queue.len() || self.cfg.repeat == 1 {
                    self.next();
                } else {
                    // all played: the play button starts it over
                    self.audio.stop();
                    self.qi = 0;
                }
            }
        }
    }

    // ---- editing -------------------------------------------------------

    fn open_editor(&mut self, ctx: &egui::Context, ai: usize, track: Option<usize>, album_scope: bool) {
        let tracks: Vec<Track> = self.albums[ai].tracks.iter().map(|&t| self.tracks[t].clone()).collect();
        // no song given: take the playing one if it is on this album
        let playing = self.queue.get(self.qi).filter(|_| self.audio.has_track()).map(|t| &t.path);
        let focus = match track {
            Some(i) => self.tracks[i].clone(),
            None => tracks.iter().find(|t| Some(&t.path) == playing).unwrap_or(&tracks[0]).clone(),
        };
        self.editor = Some(Editor::new(ctx, focus, tracks, album_scope));
    }

    fn start_save(&mut self, ctx: &egui::Context) {
        let Some(ed) = self.editor.as_mut() else { return };
        let targets: Vec<Track> = ed.targets().into_iter().cloned().collect();
        let edit = TagEdit {
            title: if ed.album_scope { None } else { ed.title.edit() },
            track: if ed.album_scope { None } else { ed.track_no.num() },
            artist: ed.artist.edit(),
            album: ed.album.edit(),
            album_artist: ed.album_artist.edit(),
            genre: ed.genre.edit(),
            year: ed.year.num(),
            disc: ed.disc.num(),
            art: ed.art.clone(),
        };
        let folder_art = match (&ed.art, ed.save_folder_cover) {
            (ArtAction::Set { data, mime }, true) => Some((data.clone(), mime.clone())),
            _ => None,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx2 = ctx.clone();
        ed.saving = Some(rx);
        ed.msg = "Saving...".into();
        std::thread::spawn(move || {
            let mut errors = vec![];
            let mut updated = vec![];
            for t in &targets {
                match write_tags(&t.path, &edit) {
                    Ok(()) => updated.push(read_track(&t.path)),
                    Err(e) => errors.push(format!("{}: {e}", t.path.file_name().unwrap_or_default().to_string_lossy())),
                }
            }
            if let (Some((d, m)), Some(dir)) = (folder_art, targets.first().and_then(|t| t.path.parent())) {
                if let Err(e) = write_folder_cover(dir, &d, &m) {
                    errors.push(format!("folder cover: {e}"));
                }
            }
            let _ = tx.send(SaveDone { errors, updated });
            ctx2.request_repaint();
        });
    }

    fn poll_save(&mut self) {
        let Some(ed) = self.editor.as_mut() else { return };
        let Some(rx) = &ed.saving else { return };
        let Ok(done) = rx.try_recv() else { return };
        ed.saving = None;
        let ok = done.errors.is_empty();
        ed.msg = if ok { String::new() } else { done.errors.join("\n") };

        self.take_updated(&done.updated);
        if ok {
            self.editor = None;
        }
    }

    /// Songs whose tags were just written: the library takes them, and an album that moved to a
    /// new name as a whole takes its case art, format and the rest along.
    fn take_updated(&mut self, updated: &[Track]) {
        let mut touched: Vec<String> = vec![];
        let mut moved: Vec<(String, String)> = vec![];
        for u in updated {
            if let Some(slot) = self.tracks.iter_mut().find(|t| t.path == u.path) {
                let (old, new) = (album_key(slot), album_key(u));
                if old != new && !moved.contains(&(old.clone(), new.clone())) {
                    moved.push((old.clone(), new.clone()));
                }
                touched.push(old);
                touched.push(new);
                *slot = u.clone();
            }
            for q in self.queue.iter_mut().filter(|q| q.path == u.path) {
                *q = u.clone();
            }
        }
        for k in &touched {
            self.covers.remove(k);
            self.cover_seen.remove(k);
        }
        for (old, new) in moved {
            if !self.tracks.iter().any(|t| album_key(t) == old) {
                self.rekey_album(&old, &new);
            }
        }
        let keep = updated.first().map(album_key);
        self.rebuild(keep);
        self.save_cache();
    }

    // ---- UI pieces -----------------------------------------------------

    fn handle_keys(&mut self, ctx: &egui::Context) {
        // not while something is being typed, nor behind a dialog
        if ctx.egui_wants_keyboard_input() || ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        // Ctrl (Cmd on a Mac) and an arrow: the song before or after, or the station
        let held = ctx.input(|i| i.modifiers.command || i.modifiers.ctrl || i.modifiers.alt);
        // on a Mac the full-screen key is Ctrl + Cmd + F (F11 shows the desktop there)
        if held && cfg!(target_os = "macos") && ctx.input(full_key) && self.cfg.view != 2 {
            self.set_vis_full(ctx, !self.vis_full);
            return;
        }
        if held {
            let (l, r, find) = ctx.input(|i| (i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowRight), i.modifiers.command && i.key_pressed(Key::F)));
            if ctx.input(|i| i.modifiers.command) && l != r {
                self.press_skip(ctx, if r { 1 } else { -1 });
            }
            if find && self.cfg.view == 3 && self.lib.explorer.is_none() {
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("lib_search")));
            } else if find && self.cfg.view < 2 && !self.vis_full {
                self.show_settings = false;
                ctx.memory_mut(|m| m.request_focus(egui::Id::new(if self.cfg.radio.on { "radio_search" } else { "search_box" })));
            }
            return;
        }
        let (space, left, right, enter, up, down) = ctx.input(|i| {
            (
                i.key_pressed(Key::Space),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
            )
        });
        let lib_key = ctx.input(|i| i.key_pressed(Key::L));
        let (vis_key, radio_key, full_key, fav_key) = ctx.input(|i| (i.key_pressed(Key::V), i.key_pressed(Key::R), full_key(i), i.key_pressed(Key::F)));
        if full_key && self.cfg.view != 2 {
            self.set_vis_full(ctx, !self.vis_full);
        }
        if vis_key && self.cfg.view != 3 {
            self.toggle_vis(ctx);
        }
        if radio_key {
            self.set_radio(ctx, !self.cfg.radio.on);
        }
        if fav_key && self.cfg.radio.on {
            if let Some(s) = self.shown_station() {
                self.toggle_fav(&s);
            }
        }
        if !self.cfg.radio.on && ctx.input(|i| i.key_pressed(Key::S)) {
            self.set_shuffle((self.cfg.shuffle + 1) % 3);
        }
        if lib_key && !self.vis_full {
            let v = if self.cfg.view == 3 { self.cfg.last_full } else { 3 };
            self.set_view(ctx, v);
        }
        if space {
            self.press_play(ctx);
        }
        if up || down {
            let v = (self.audio.volume + if up { 0.05 } else { -0.05 }).clamp(0.0, 1.0);
            self.user_volume(v);
        }
        let sideways = right as i32 - left as i32;
        if self.vis_full || (self.cfg.vis && self.cfg.view != 3) {
            if sideways != 0 {
                self.vis_step(sideways);
            }
            return;
        }
        if self.cfg.view == 3 {
            return; // the library uses the arrows and Enter itself
        }
        if self.cfg.radio.on {
            if sideways != 0 {
                self.radio_step(ctx, sideways);
            }
            if enter {
                self.radio_toggle(ctx);
            }
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::M)) && self.cfg.view < 2 {
            self.cfg.mosaic = !self.cfg.mosaic;
            self.mosaic_reveal = true;
        }
        let n = self.view.len();
        if left && self.cf_target > 0 {
            self.cf_target -= 1;
            self.mosaic_reveal = true;
        }
        if right && self.cf_target + 1 < n {
            self.cf_target += 1;
            self.mosaic_reveal = true;
        }
        if enter {
            if let Some(&ai) = self.view.get(self.cf_target) {
                self.play_whole(ai);
            }
        }
    }

    /// The gear button's menu, in the player and in the library.
    pub(crate) fn gear_menu(&mut self, gear: &Response, ctx: &egui::Context) {
        egui::Popup::menu(gear).show(|ui| {
            ui.set_min_width(160.0);
            let lib = self.cfg.view == 3;
            // in the library: the album that is open, if any
            let album = if lib { self.lib.open.as_ref().map(|o| o.ai) } else { self.view.get(self.cf_target).copied() };
            if album.is_some() && ui.button("Tags & artwork...").clicked() {
                if let Some(ai) = album {
                    self.open_editor(ctx, ai, None, true);
                }
                ui.close();
            }
            if album.is_some() && ui.button("Find album details online...").clicked() {
                if let Some(ai) = album {
                    self.open_lookup(ctx, ai);
                }
                ui.close();
            }
            if ui.button("Equalizer...").clicked() {
                if lib {
                    let v = self.cfg.last_full;
                    self.set_view(ctx, v);
                }
                self.eq_open = true;
                ui.close();
            }
            if ui.button("Library explorer...").on_hover_text("The music folders and files, and tidying them up").clicked() {
                self.open_explorer(ctx);
                ui.close();
            }
            let mut bal = self.cfg.balance;
            if ui.checkbox(&mut bal, "Balance output").on_hover_text(BALANCE_TIP).changed() {
                self.set_balance(bal, ctx);
            }
            if ui.checkbox(&mut self.cfg.on_top, "Keep on top").changed() {
                let lvl = if self.cfg.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(lvl));
            }
            ui.menu_button("Look", |ui| {
                for (i, name) in theme::NAMES.iter().enumerate() {
                    if ui.selectable_label(self.cfg.theme == i as u8, *name).clicked() {
                        self.set_theme(ctx, i as u8);
                        ui.close();
                    }
                }
            });
            ui.separator();
            if ui.button("Options...").clicked() {
                self.show_settings = true;
                ui.close();
            }
        });
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            let on = self.cfg.radio.on;
            let wide = !on && ui.available_width() > 470.0;
            // the buttons, each with its gap; the search box has the rest
            let n = if wide { 9.0 } else { 6.0 };
            let w = (ui.available_width() - n * 40.0 - 6.0).clamp(60.0, 240.0);
            if on { self.radio_search(ui, w) } else { self.search_box(ui, w) }
            if icon_button(ui, Icon::List, false, self.cfg.show_list).on_hover_text(if on { "Show / hide the stations" } else { "Show / hide the songs" }).clicked() {
                self.cfg.show_list = !self.cfg.show_list;
            }
            if on {
                if icon_button(ui, Icon::Visual, false, self.cfg.vis).on_hover_text("Visualiser (V)").clicked() {
                    self.toggle_vis(&ctx);
                }
            } else {
                self.show_buttons(ui, wide);
            }
            if icon_button(ui, Icon::Library, false, false).on_hover_text("Library and playlists (L)").clicked() {
                self.set_view(&ctx, 3);
            }
            if icon_button(ui, Icon::Radio, false, on).on_hover_text(if on { "Back to your music (R)" } else { "Internet radio (R)" }).clicked() {
                self.set_radio(&ctx, !on);
            }
            // right-aligned group: gear is always the right-most button
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let gear = icon_button(ui, Icon::Gear, false, false);
                self.gear_menu(&gear, &ctx);
                if icon_button(ui, Icon::Collapse, false, false).on_hover_text("Collapse to mini player").clicked() {
                    self.set_view(&ctx, 2);
                }
                if let Some(v) = self.updater.available().map(String::from) {
                    if glass_button(ui, &format!("Update {v}"), true).on_hover_text("A newer Vibes is out: download it and restart").clicked() {
                        self.updater.install(&ctx);
                    }
                }
            });
        });
    }

    fn coverflow(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let n = self.view.len();
        let flat = self.cfg.view == 1;
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        if n == 0 {
            let msg = if self.tracks.is_empty() && self.scan.is_none() {
                "Open Settings to add music folders, or load the demo library"
            } else if self.scan.is_some() {
                "Scanning..."
            } else {
                "No music found in your folders"
            };
            painter.text(rect.center(), Align2::CENTER_CENTER, msg, theme::font(14.0), dim());
            return;
        }
        let s = if flat {
            (rect.height() * 0.92).min(rect.width() * 0.80).max(48.0)
        } else {
            (rect.height() * 0.62).min(rect.width() * 0.46).max(48.0)
        };

        // --- input
        let mut dragging = false;
        if resp.dragged() {
            dragging = true;
            self.cf_pos = (self.cf_pos - resp.drag_delta().x / (s * if flat { 1.08 } else { 0.22 })).clamp(0.0, (n - 1) as f32);
            self.cf_target = self.cf_pos.round() as usize;
        }
        if resp.drag_stopped() {
            self.cf_target = self.cf_pos.round() as usize;
        }
        if resp.hovered() {
            let d = ctx.input(|i| i.smooth_scroll_delta);
            self.scroll_acc += d.y + d.x;
            while self.scroll_acc <= -30.0 {
                self.scroll_acc += 30.0;
                if self.cf_target + 1 < n {
                    self.cf_target += 1;
                }
            }
            while self.scroll_acc >= 30.0 {
                self.scroll_acc -= 30.0;
                self.cf_target = self.cf_target.saturating_sub(1);
            }
        }
        self.cf_target = self.cf_target.min(n - 1);

        // --- animate
        if !dragging {
            let dt = ctx.input(|i| i.stable_dt).min(0.05);
            let diff = self.cf_target as f32 - self.cf_pos;
            if diff.abs() < 0.002 {
                self.cf_pos = self.cf_target as f32;
            } else {
                self.cf_pos += diff * (1.0 - (-dt * 11.0).exp());
                ctx.request_repaint();
            }
        } else {
            ctx.request_repaint();
        }
        // as many as there is room for: a wide window shows more of them
        let half = rect.width() / 2.0 / s;
        let span = if flat { half / 1.08 + 0.5 } else { (half + 0.24 - 0.56) / 0.17 + 1.0 }.clamp(2.0, 40.0);
        self.ensure_covers(span.ceil() as usize + 2);

        // --- draw far -> near
        let cy = if flat { rect.center().y } else { rect.top() + rect.height() * 0.44 };
        let lo = (self.cf_pos - span).floor().max(0.0) as usize;
        let hi = ((self.cf_pos + span).ceil() as usize).min(n - 1);
        let mut order: Vec<usize> = (lo..=hi).collect();
        let cp = self.cf_pos;
        order.sort_by(|a, b| {
            let da = (*a as f32 - cp).abs();
            let db = (*b as f32 - cp).abs();
            db.total_cmp(&da)
        });
        let mut hits: Vec<(usize, Rect)> = vec![];
        for vi in order {
            let ai = self.view[vi];
            let d = vi as f32 - self.cf_pos;
            let t = d.clamp(-1.0, 1.0);
            let (cx, w, hl, hr, shade) = if flat {
                let tt = d.abs().min(1.0);
                let h = s * (1.0 - 0.08 * tt);
                (rect.center().x + d * s * 1.08, h, h, h, (255.0 - 130.0 * tt) as u8)
            } else {
                let theta = t * 62f32.to_radians();
                let cx = rect.center().x + t * s * 0.56 + (d - t) * s * 0.17;
                let w = s * theta.cos();
                let hc = s * (1.0 - 0.14 * t.abs());
                let k = 0.13;
                let (hl, hr) = (hc * (1.0 + k * theta.sin()), hc * (1.0 - k * theta.sin()));
                (cx, w, hl, hr, (255.0 - 105.0 * t.abs()) as u8)
            };
            let (tex, solid) = match self.tex_for(ai) {
                Some(t) => (t, None),
                None => (self.white.id(), Some(placeholder_color(&self.albums[ai].key))),
            };
            draw_cover(&painter, tex, solid, cx - w / 2.0, cx + w / 2.0, cy, hl, hr, shade, !flat);
            let r = Rect::from_min_max(
                pos2(cx - w / 2.0, cy - hl.max(hr) / 2.0),
                pos2(cx + w / 2.0, cy + hl.max(hr) / 2.0),
            );
            hits.push((vi, r));
        }

        // --- click
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                if let Some((vi, _)) = hits.iter().rev().find(|(_, r)| r.contains(p)) {
                    let vi = *vi;
                    if vi == self.cf_target {
                        let ai = self.view[vi];
                        let playing_this = self.audio.has_track() && self.queue.get(self.qi).is_some_and(|t| album_key(t) == self.albums[ai].key);
                        if playing_this {
                            self.toggle_pause();
                        } else {
                            self.play_whole(ai);
                        }
                    } else {
                        self.cf_target = vi;
                    }
                }
            }
        }
        // context menu on the cover
        let mut menu_play = None;
        let mut menu_edit = None;
        resp.context_menu(|ui| {
            if let Some(&ai) = self.view.get(self.cf_target) {
                if ui.button("Play album").clicked() {
                    menu_play = Some(ai);
                    ui.close();
                }
                if ui.button("Edit album / artwork...").clicked() {
                    menu_edit = Some(ai);
                    ui.close();
                }
            }
        });
        if let Some(ai) = menu_play {
            self.play_whole(ai);
        }
        if let Some(ai) = menu_edit {
            self.open_editor(ctx, ai, None, true);
        }
    }

    /// Every album's cover in a grid, as many as fit, the rest a scroll away. A click picks an
    /// album (its songs show below), a click on the picked one plays it.
    fn mosaic(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let n = self.view.len();
        if n == 0 {
            self.coverflow(ui, ctx);
            return;
        }
        self.cf_target = self.cf_target.min(n - 1);
        let w = ui.available_width() - 10.0; // the scroll bar
        let gap = 6.0;
        let cols = ((w + gap) / (104.0 + gap)).floor().max(2.0) as usize;
        let tile = (w - gap * (cols - 1) as f32) / cols as f32;
        let rows = n.div_ceil(cols);
        let playing = self.queue.get(self.qi).filter(|_| self.audio.has_track()).map(album_key);
        let reveal = std::mem::take(&mut self.mosaic_reveal);
        let mut clicked = None;
        let mut menu: Option<(usize, bool)> = None;
        let mut seen = vec![];
        egui::ScrollArea::vertical().id_salt("mosaic").auto_shrink([false, false]).show_viewport(ui, |ui, vp| {
            ui.set_min_height(rows as f32 * (tile + gap));
            let origin = ui.min_rect().min;
            let p = ui.painter().clone();
            let first = ((vp.top() / (tile + gap)).floor().max(0.0) as usize) * cols;
            let last = ((((vp.bottom() / (tile + gap)).ceil() as usize) + 1) * cols).min(n);
            if reveal {
                let r = Rect::from_min_size(origin + vec2(0.0, (self.cf_target / cols) as f32 * (tile + gap)), vec2(w, tile));
                ui.scroll_to_rect(r, Some(egui::Align::Center));
            }
            for vi in first..last {
                seen.push(vi);
                let (row, col) = (vi / cols, vi % cols);
                let r = Rect::from_min_size(origin + vec2(col as f32 * (tile + gap), row as f32 * (tile + gap)), vec2(tile, tile));
                let ai = self.view[vi];
                let resp = ui.interact(r, ui.id().with(("tile", vi)), Sense::click());
                let lift = ctx.animate_bool_with_time(resp.id, resp.hovered(), 0.12);
                let r = r.shrink(2.0 - 2.0 * lift);
                p.rect_filled(r.translate(vec2(0.0, 3.0)), 6.0, Color32::from_black_alpha(70));
                match self.tex_for(ai) {
                    Some(t) => {
                        p.add(egui::epaint::RectShape::filled(r, 6.0, Color32::WHITE).with_texture(t, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
                    }
                    None => {
                        let a = &self.albums[ai];
                        p.rect_filled(r, 6.0, placeholder_color(&a.key));
                        p.text(r.center(), Align2::CENTER_CENTER, &a.name, theme::font(12.0), Color32::from_white_alpha(200));
                    }
                }
                let picked = vi == self.cf_target;
                if picked {
                    p.rect_stroke(r.expand(1.0), 7.0, Stroke::new(2.5, accent_bright()), egui::StrokeKind::Outside);
                } else {
                    p.rect_stroke(r, 6.0, Stroke::new(1.0, Color32::from_white_alpha(25)), egui::StrokeKind::Inside);
                }
                // the album that is playing wears a small note in its corner
                if playing.as_deref() == Some(self.albums[ai].key.as_str()) {
                    let c = r.right_bottom() - vec2(14.0, 14.0);
                    p.circle_filled(c, 10.0, Color32::from_black_alpha(170));
                    let s = 4.0;
                    p.add(Shape::convex_polygon(vec![c + vec2(-s * 0.7, -s), c + vec2(s, 0.0), c + vec2(-s * 0.7, s)], Color32::WHITE, Stroke::NONE));
                }
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    clicked = Some(vi);
                }
                resp.context_menu(|ui| {
                    if ui.button("Play album").clicked() {
                        menu = Some((ai, true));
                        ui.close();
                    }
                    if ui.button("Edit album / artwork...").clicked() {
                        menu = Some((ai, false));
                        ui.close();
                    }
                });
                let a = &self.albums[ai];
                resp.on_hover_text(format!("{}\n{}", a.name, a.artist));
            }
        });
        let first = self.view[self.cf_target];
        self.ensure_covers_of(&seen, first);
        if let Some(vi) = clicked {
            if vi == self.cf_target {
                let ai = self.view[vi];
                let playing_this = playing.as_deref() == Some(self.albums[ai].key.as_str());
                if playing_this {
                    self.toggle_pause();
                } else {
                    self.play_whole(ai);
                }
            } else {
                self.cf_target = vi;
            }
            // the cover flow is where the mosaic left off
            self.cf_pos = self.cf_target as f32;
        }
        match menu {
            Some((ai, true)) => self.play_whole(ai),
            Some((ai, false)) => self.open_editor(ctx, ai, None, true),
            None => {}
        }
    }

    /// A while after browsing away from the album that is playing, go back to it.
    fn drift_back(&mut self, ctx: &egui::Context) {
        const WAIT: f64 = 3.0;
        let now = ctx.input(|i| i.time);
        let busy = ctx.input(|i| !i.events.is_empty() || i.pointer.delta() != Vec2::ZERO || i.pointer.any_down() || i.smooth_scroll_delta != Vec2::ZERO);
        if busy {
            self.idle_since = now;
        }
        if self.cfg.view >= 2 || self.show_settings || self.editor.is_some() || self.lookup.is_open() || !self.audio.has_track() {
            return;
        }
        let Some(key) = self.queue.get(self.qi).map(album_key) else { return };
        let Some(vp) = self.view.iter().position(|&a| self.albums[a].key == key) else { return };
        if vp == self.cf_target {
            return;
        }
        let left = WAIT - (now - self.idle_since);
        if left <= 0.0 {
            self.cf_target = vp;
            self.mosaic_reveal = true;
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_secs_f64(left + 0.02));
        }
    }

    fn album_caption(&self, ui: &mut Ui) {
        let ai = if self.cfg.vis { self.vis_album() } else { self.view.get(self.cf_target).copied() };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let Some(ai) = ai else { return };
        let a = &self.albums[ai];
        let p = ui.painter();
        let line = |text: &str, size: f32, col: Color32| {
            let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), theme::font(size), col);
            job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 28.0);
            p.layout_job(job)
        };
        let (name, artist) = (line(&a.name, 15.0, Color32::WHITE), line(&a.artist, 13.0, dim()));
        if theme::aero() {
            // the hills are too bright to read on
            let w = name.size().x.max(artist.size().x) + 28.0;
            p.rect_filled(Rect::from_center_size(r.center(), vec2(w, 40.0)), 8.0, Color32::from_rgba_unmultiplied(6, 44, 86, 150));
        }
        for (g, y) in [(name, -9.0), (artist, 9.5)] {
            p.galley(r.center() + vec2(-g.size().x / 2.0, y - g.size().y / 2.0), g, Color32::WHITE);
        }
    }

    fn track_list(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let Some(&ai) = self.view.get(self.cf_target) else { return };
        let ids: Vec<usize> = self.albums[ai].tracks.clone();
        let playing_path = self
            .audio
            .has_track()
            .then(|| self.queue.get(self.qi).map(|t| t.path.clone()))
            .flatten();
        let mut play: Option<usize> = None;
        let mut edit: Option<usize> = None;
        let mut analyse = false;
        // the widest time and key, so that these stand in columns
        let time_w = widest(ui.painter(), theme::font(13.0), ids.iter().map(|&i| fmt_time(self.tracks[i].secs as f32)));
        let key_w = widest(ui.painter(), theme::font(12.0), ids.iter().filter_map(|&i| Some(self.analysis.peek(&self.tracks[i])?.columns().1)));
        // its own scroll place for each album, so a newly picked one starts at its first song
        egui::ScrollArea::vertical().id_salt(("tracks", &self.albums[ai].key)).auto_shrink([false, false]).show(ui, |ui| {
            for (n, &ti) in ids.iter().enumerate() {
                let t = &self.tracks[ti];
                let is_cur = playing_path.as_ref() == Some(&t.path);
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, 8.0, Color32::from_white_alpha(22));
                }
                if is_cur && self.list_at.as_ref() != Some(&t.path) {
                    self.list_at = Some(t.path.clone());
                    resp.scroll_to_me(Some(egui::Align::Center));
                }
                let col = if is_cur { accent_bright() } else { Color32::from_gray(215) };
                let p = ui.painter();
                let num = if t.track > 0 { t.track.to_string() } else { (n + 1).to_string() };
                p.text(pos2(rect.left() + 22.0, rect.center().y), Align2::RIGHT_CENTER, num, theme::font(13.0), dim());
                let time = fmt_time(t.secs as f32);
                let mut tr = p.text(pos2(rect.right() - 6.0, rect.center().y), Align2::RIGHT_CENTER, time, theme::font(13.0), dim());
                // tempo and key, where there is room for them
                let found = self.analysis.get(t).cloned();
                if let Some(f) = found.as_ref().filter(|_| rect.width() > 380.0) {
                    let (bpm, key) = f.columns();
                    let (key_x, y, col) = (rect.right() - 6.0 - time_w - 16.0 - key_w, rect.center().y, dim().gamma_multiply(0.85));
                    p.text(pos2(key_x, y), Align2::LEFT_CENTER, key, theme::font(12.0), col);
                    tr = p.text(pos2(key_x - 14.0, y), Align2::RIGHT_CENTER, format!("{bpm} BPM"), theme::font(12.0), col);
                }
                let x = rect.left() + 30.0;
                elided(p, pos2(x, rect.center().y), &t.title, theme::ts(14.0), col, tr.left() - 8.0 - x);
                if resp.clicked() {
                    play = Some(n);
                }
                let resp = match &found {
                    Some(f) => resp.on_hover_text(f.long()),
                    None => resp,
                };
                resp.context_menu(|ui| {
                    if ui.button("Play").clicked() {
                        play = Some(n);
                        ui.close();
                    }
                    if found.is_none() && ui.button("Find tempo, key and form").clicked() {
                        analyse = true;
                        ui.close();
                    }
                    if ui.button("Edit tags / artwork...").clicked() {
                        edit = Some(ti);
                        ui.close();
                    }
                });
            }
        });
        if let Some(n) = play {
            self.play_album(ai, n);
        }
        if let Some(ti) = edit {
            self.open_editor(ctx, ai, Some(ti), false);
        }
        if analyse {
            let paths = self.albums[ai].tracks.iter().map(|&t| self.tracks[t].path.clone()).collect();
            self.analyse(ctx, paths);
        }
    }

    fn controls(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let radio = self.cfg.radio.on;
        let cur = self.queue.get(self.qi).cloned().filter(|_| self.audio.has_track() && !radio);
        let (title, sub, dur) = match &cur {
            None if radio => {
                let (a, b) = self.now_text();
                (a, b, 0.0)
            }
            Some(t) => (t.title.clone(), t.artist.clone(), t.secs as f32),
            None if self.resume.is_some() && self.status.is_empty() && !self.queue.is_empty() => {
                let t = &self.queue[self.qi];
                (t.title.clone(), t.artist.clone(), t.secs as f32)
            }
            None => (
                if self.status.is_empty() { "Nothing playing".to_string() } else { self.status.clone() },
                String::new(),
                0.0,
            ),
        };
        // window title follows the song, handy in a taskbar
        let wt = match (&cur, sub.is_empty()) {
            (Some(_), false) => format!("{title} - {sub}"),
            (Some(_), true) => title.clone(),
            _ if radio && self.sounding() => format!("{title} - Vibes"),
            _ => "Vibes".into(),
        };
        if wt != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(wt.clone()));
            self.last_title = wt;
        }

        // fixed height, so nothing jumps when a song starts
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
        let at = |right: f32, size: egui::Vec2| Rect::from_min_size(pos2(row.right() - right - size.x, row.center().y - size.y / 2.0), size);
        let (small, big) = (icon_size(Icon::Next, false), icon_size(Icon::Play, true));
        let tint = Some(accent());
        let r_next = at(0.0, small);
        let r_play = at(small.x + 5.0, big);
        let r_prev = at(small.x + big.x + 10.0, small);
        if icon_button_at(ui, r_prev, Icon::Prev, None, "c_prev").clicked() {
            self.press_skip(ctx, -1);
        }
        let playing = self.sounding();
        if icon_button_at(ui, r_play, if playing { Icon::Pause } else { Icon::Play }, tint, "c_play").clicked() {
            self.press_play(ctx);
        }
        if icon_button_at(ui, r_next, Icon::Next, None, "c_next").clicked() {
            self.press_skip(ctx, 1);
        }
        let tw = r_prev.left() - row.left() - 10.0;
        let dy = if sub.is_empty() { 0.0 } else { 9.5 };
        elided(ui.painter(), pos2(row.left(), row.center().y - dy), &title, theme::ts(15.0), Color32::from_gray(245), tw);
        if !sub.is_empty() {
            elided(ui.painter(), pos2(row.left(), row.center().y + dy), &sub, theme::ts(13.0), dim(), tw);
        }

        if radio {
            self.radio_line(ui, ctx);
            return;
        }

        // seek bar
        let pos = self.resume.filter(|_| cur.is_none()).unwrap_or_else(|| self.audio.pos());
        let frac = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) } else { 0.0 };
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(fmt_time(pos)).small().color(dim()));
            let w = ui.available_width() - 40.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(w.max(40.0), 16.0), Sense::click_and_drag());
            let shown = self.seek_drag.unwrap_or(frac);
            let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
            let near = ctx.animate_bool_with_time(resp.id, (resp.hovered() || resp.dragged()) && dur > 0.0, 0.12);
            theme::bar(ui.painter(), track, shown, accent_bright(), 5.0 * near);
            if resp.hovered() && dur > 0.0 {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.dragged() || resp.clicked() {
                if let Some(pp) = resp.interact_pointer_pos() {
                    self.seek_drag = Some(((pp.x - track.left()) / track.width()).clamp(0.0, 1.0));
                }
            }
            if resp.drag_stopped() || resp.clicked() {
                if let Some(f) = self.seek_drag.take() {
                    if cur.is_none() && self.resume.is_some() {
                        self.resume = Some(f * dur);
                    } else if dur > 0.0 {
                        self.audio.seek(f * dur);
                    }
                }
            }
            ui.label(egui::RichText::new(fmt_time(dur)).small().color(dim()));
        });

        // shuffle / repeat / volume
        ui.horizontal(|ui| {
            let (sic, tip) = match self.cfg.shuffle {
                1 => (Icon::Shuffle, "Shuffle: the whole library (S)"),
                2 => (Icon::ShuffleAlbum, "Shuffle: this album (S)"),
                _ => (Icon::Shuffle, "Shuffle: off (S)"),
            };
            if icon_button(ui, sic, false, self.cfg.shuffle != 0).on_hover_text(tip).clicked() {
                self.set_shuffle((self.cfg.shuffle + 1) % 3);
            }
            let (ric, tip) = match self.cfg.repeat {
                1 => (Icon::Repeat, "Repeat: all"),
                2 => (Icon::RepeatOne, "Repeat: one song"),
                _ => (Icon::Repeat, "Repeat: off"),
            };
            if icon_button(ui, ric, false, self.cfg.repeat != 0).on_hover_text(tip).clicked() {
                self.cfg.repeat = (self.cfg.repeat + 1) % 3;
            }
            if glass_button(ui, "EQ", self.eq_open).on_hover_text("Equalizer").clicked() {
                self.eq_open = !self.eq_open;
                self.show_settings = false;
            }
            self.sleep_button(ui, ctx);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let w = ui.available_width().min(190.0);
                if let Some(v) = volume_bar(ui, self.audio.volume, w) {
                    self.user_volume(v);
                }
            });
        });
    }

    /// The sleep timer's button: what's left, and a menu of times.
    fn sleep_button(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let label = match self.sleep {
            None => "Sleep".to_string(),
            Some(Sleep::AfterSong) => "Sleep: song end".to_string(),
            Some(Sleep::At(t)) => format!("Sleep: {} min", ((t - now) / 60.0).ceil().max(1.0) as u32),
        };
        let b = glass_button(ui, &label, self.sleep.is_some()).on_hover_text("Sleep timer: pause the music later");
        egui::Popup::menu(&b).show(|ui| {
            ui.set_min_width(150.0);
            if ui.add(egui::Button::selectable(matches!(self.sleep, Some(Sleep::AfterSong)), "At the end of this song")).clicked() {
                self.sleep = Some(Sleep::AfterSong);
                ui.close();
            }
            for m in [15, 30, 45, 60, 90] {
                if ui.button(format!("In {m} minutes")).clicked() {
                    self.sleep = Some(Sleep::At(now + m as f64 * 60.0));
                    ui.close();
                }
            }
            if self.sleep.is_some() {
                ui.separator();
                if ui.button("Turn off").clicked() {
                    self.sleep = None;
                    ui.close();
                }
            }
        });
        if matches!(self.sleep, Some(Sleep::At(_))) {
            // the minutes left keep counting down
            ctx.request_repaint_after(Duration::from_secs(5));
        }
    }

    /// The sleep timer: the music fades over its last 20 seconds, then pauses.
    fn tick_sleep(&mut self, ctx: &egui::Context) {
        let Some(Sleep::At(t)) = self.sleep else {
            // turned off or changed while it was fading: back to full
            if self.audio.fade() < 1.0 {
                self.audio.set_fade(1.0);
            }
            return;
        };
        let left = t - ctx.input(|i| i.time);
        if left <= 0.0 {
            self.sleep = None;
            if self.cfg.radio.on {
                self.radio_leave();
            }
            if self.audio.has_track() {
                self.audio.set_paused(true);
            }
            self.audio.set_fade(1.0);
            return;
        }
        if left < 20.0 {
            self.audio.set_fade((left / 20.0) as f32);
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if self.audio.fade() < 1.0 {
            self.audio.set_fade(1.0);
        }
    }
    fn settings_page(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        const TABS: [&str; 8] = ["Folders", "Playback", "Window", "Data", "Stats", "About", "Look", "File check"];
        const ORDER: [usize; 8] = [0, 1, 6, 2, 3, 7, 4, 5];
        self.settings_tab = self.settings_tab.min(TABS.len() - 1);
        let mut changed = false;
        // a fixed-height row, so the title and the close button share a centre line
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(TABS[self.settings_tab]).size(theme::ts(18.0)).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Icon::Close, false, false).on_hover_text("Close (Esc)").clicked() {
                    self.show_settings = false;
                }
            });
        });
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                let w = if theme::pixel() { 94.0 } else { 84.0 };
                ui.set_width(w);
                for i in ORDER {
                    let t = TABS[i];
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
                    let sel = self.settings_tab == i;
                    let bg = if sel {
                        accent().linear_multiply(0.7)
                    } else if resp.hovered() {
                        Color32::from_white_alpha(22)
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, 7.0, bg);
                    ui.painter().text(
                        pos2(rect.left() + 10.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        t,
                        theme::font(13.5),
                        Color32::from_gray(235),
                    );
                    if resp.clicked() {
                        self.settings_tab = i;
                    }
                }
            });
            ui.separator();
            // the last pages scroll by themselves, some with a part that stays
            let scroll = egui::ScrollArea::new([false, self.settings_tab <= 3]).id_salt(("settings", self.settings_tab)).auto_shrink([false, false]);
            ui.vertical(|ui| scroll.show(ui, |ui| match self.settings_tab {
                0 => {
                    section(ui, "Music folders");
                    let mut remove = None;
                    for (i, f) in self.cfg.folders.iter_mut().enumerate() {
                        row(ui, |ui| {
                            if ui.checkbox(&mut f.enabled, "").changed() {
                                changed = true;
                            }
                            // the path takes the room the button leaves, starting next to the box
                            let w = (ui.available_width() - 90.0).max(40.0);
                            ui.allocate_ui_with_layout(vec2(w, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.add(egui::Label::new(egui::RichText::new(short_path(&f.path))).truncate())
                                    .on_hover_text(f.path.to_string_lossy());
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if glass_button(ui, "Remove", false).clicked() {
                                    remove = Some(i);
                                }
                            });
                        });
                    }
                    if let Some(i) = remove {
                        self.cfg.folders.remove(i);
                        changed = true;
                    }
                    if self.cfg.folders.is_empty() {
                        ui.label(egui::RichText::new("No folders yet.").color(dim()));
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if glass_button(ui, "Add folder...", false).clicked() {
                            if let Some(p) = rfd::FileDialog::new().set_title("Add a music folder").pick_folder() {
                                if !self.cfg.folders.iter().any(|f| f.path == p) {
                                    self.cfg.folders.push(Source { path: p, enabled: true });
                                    changed = true;
                                }
                            }
                        }
                        if glass_button(ui, "Rescan", false).clicked() {
                            changed = true;
                        }
                        let demo_on = Self::demo_dir().is_some_and(|d| self.cfg.folders.iter().any(|f| f.path == d && f.enabled));
                        if !demo_on && self.demo.is_none() && glass_button(ui, "Load demo library", false).on_hover_text("24 made-up albums with short tunes, for trying things out").clicked() {
                            self.start_demo(ctx);
                        }
                    });
                    ui.add_space(4.0);
                    if let Some(d) = &self.demo {
                        ui.label(format!("Making demo albums... {} / {}", d.progress.load(Ordering::Relaxed), demo::total_files()));
                    }
                    if let Some(s) = self.scan.as_ref().filter(|s| !s.quiet) {
                        ui.label(format!("Scanning... {} files", s.progress.load(Ordering::Relaxed)));
                    } else {
                        ui.label(
                            egui::RichText::new(format!("{} tracks / {} albums", self.tracks.len(), self.albums.len()))
                                .color(dim()),
                        );
                    }
                }
                1 => {
                    section(ui, "When an album ends");
                    ui.radio_value(&mut self.cfg.repeat, 0, "Stop");
                    ui.radio_value(&mut self.cfg.repeat, 1, "Repeat the album / queue");
                    ui.radio_value(&mut self.cfg.repeat, 2, "Repeat the song");
                    ui.add_space(14.0);
                    section(ui, "Volume");
                    let mut v = self.audio.volume;
                    ui.spacing_mut().slider_width = (ui.available_width() - 70.0).clamp(80.0, 260.0);
                    let sl = egui::Slider::new(&mut v, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)).custom_parser(|t| t.trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0));
                    if ui.add(sl).changed() {
                        self.user_volume(v);
                    }
                    ui.add_space(6.0);
                    let mut bal = self.cfg.balance;
                    if ui.checkbox(&mut bal, "Balance output").changed() {
                        self.set_balance(bal, ctx);
                    }
                    ui.label(egui::RichText::new(BALANCE_TIP).small().color(dim()));
                    ui.add_space(14.0);
                    ui.label(egui::RichText::new("Albums with missing details").size(theme::ts(13.0)).strong().color(dim()))
                        .on_hover_text("No tags, no year or no cover: looked up on Deezer, with back covers from MusicBrainz");
                    for (i, m) in lookup::AUTO_MODES.iter().enumerate() {
                        ui.radio_value(&mut self.cfg.meta_auto, i as u8, *m).on_hover_text(lookup::AUTO_TIPS[i]);
                    }
                    ui.checkbox(&mut self.cfg.meta_titles, "Change song names")
                        .on_hover_text("Song names and numbers are taken from the album found online too, but only for songs that are clearly the same song. Off: only the album name, artist, year and pictures are used");
                    ui.add_space(8.0);
                    let tip = "Listens to the songs one by one in the background. Off: only the one playing. Each song is done once and kept in the data folder";
                    if ui.checkbox(&mut self.cfg.listen_all, "Find the tempo and key of every song").on_hover_text(tip).changed() {
                        self.analysis.library(ctx, &self.tracks, self.cfg.listen_all);
                    }
                    let left = self.analysis.left();
                    if left > 0 {
                        ui.label(egui::RichText::new(format!("{left} {} to go", if left == 1 { "song" } else { "songs" })).small().color(dim()));
                    }
                }
                2 => {
                    section(ui, "Window");
                    if ui.checkbox(&mut self.cfg.on_top, "Keep window on top").changed() {
                        let lvl = if self.cfg.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
                        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(lvl));
                    }
                    ui.checkbox(&mut self.cfg.show_list, "Show track list");
                    if tray::AVAILABLE {
                        ui.checkbox(&mut self.cfg.tray, tray::LABEL).on_hover_text("Play, pause and skip from there, and see what's playing");
                    }
                }
                3 => self.backup_page(ui),
                4 => self.stats_page(ui),
                6 => self.look_page(ui, ctx),
                7 => self.check_page(ui, ctx),
                _ => {
                    egui::ScrollArea::vertical().id_salt("about").auto_shrink([false, false]).show(ui, |ui| {
                    ui.label(egui::RichText::new("Vibes").size(theme::ts(17.0)).strong());
                    ui.label(egui::RichText::new("A tiny music player.").color(dim()));
                    ui.add_space(8.0);
                    self.update_section(ui, ctx);
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("Keys").strong());
                    let keys = format!("Space  play / pause\nLeft / Right  browse albums, or tune the radio\nEnter  play album\n{CMD} + Left / Right  last or next song\nUp / Down  volume\n{CMD} + F  search\nS  shuffle: library, album, off\nL  library\nM  mosaic\nV  visualiser\n{FULL_KEY}  visualiser on the whole screen\nR  radio\nF  save the station");
                    ui.label(egui::RichText::new(keys).color(dim()));
                    });
                }
            }));
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.show_settings = false;
        }
        if changed {
            self.drop_disabled_tracks();
            self.rebuild(None);
            self.start_scan(ctx);
        }
    }
    /// The tags and artwork dialog: the cover on the left with its buttons under it, the details
    /// on the right, Save and Cancel at the bottom.
    fn editor_window(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.editor.take() else { return };
        let mut open = true;
        let mut do_save = false;
        let busy = ed.saving.is_some();
        let n_album = ed.album_tracks.len();
        let frame = theme::dialog_frame(20);
        let width = (ctx.content_rect().width() - 40.0).clamp(300.0, 640.0);
        let narrow = width < 520.0;
        let modal = egui::Modal::new(egui::Id::new("tag_editor")).frame(frame).backdrop_color(Color32::from_black_alpha(120)).show(ctx, |ui| {
            ui.set_width(width);
            // title, what is being edited, close
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Tags & artwork").size(theme::ts(18.0)).strong().color(Color32::WHITE));
                    let who = if ed.album_scope {
                        format!("{}  ·  {}", album_name_of(&ed.track), if ed.track.album_artist.is_empty() { &ed.track.artist } else { &ed.track.album_artist })
                    } else {
                        format!("{}  ·  {}", ed.track.title, album_name_of(&ed.track))
                    };
                    ui.label(egui::RichText::new(who).color(dim()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if icon_button(ui, Icon::Close, false, false).on_hover_text("Close (Esc)").clicked() {
                        open = false;
                    }
                });
            });
            ui.add_space(10.0);
            ui.add_enabled_ui(!busy, |ui| {
                // what the changes go to
                ui.horizontal(|ui| {
                    let mut scope = ed.album_scope;
                    if glass_button(ui, &format!("Whole album  ·  {n_album} songs"), scope).clicked() {
                        scope = true;
                    }
                    if glass_button(ui, "This song", !scope).clicked() {
                        scope = false;
                    }
                    if scope != ed.album_scope {
                        ed.album_scope = scope;
                        ed.reset_fields();
                        ed.load_current_art(ctx);
                    }
                });
                ui.add_space(14.0);
                let art_side = if narrow { 150.0 } else { 196.0 };
                let fields_w = width - art_side - 24.0;
                ui.horizontal_top(|ui| {
                    // the cover, and what can be done with it
                    ui.vertical(|ui| {
                        ui.set_width(art_side);
                        let (r, resp) = ui.allocate_exact_size(vec2(art_side, art_side), Sense::hover());
                        let p = ui.painter();
                        p.add(egui::epaint::RectShape::filled(r.translate(vec2(0.0, 6.0)).expand(2.0), 10.0, Color32::from_black_alpha(90)).with_blur_width(14.0));
                        match &ed.art_tex {
                            Some(t) => {
                                p.add(egui::epaint::RectShape::filled(r, 10.0, Color32::WHITE).with_texture(t.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
                            }
                            None => {
                                p.rect_filled(r, 10.0, Color32::from_rgb(34, 34, 44));
                                note_glyph(p, r.center() - vec2(0.0, 10.0), 22.0, Color32::from_gray(90));
                                p.text(r.center() + vec2(0.0, 30.0), Align2::CENTER_CENTER, "No artwork", theme::font(13.0), dim());
                            }
                        }
                        p.rect_stroke(r, 10.0, Stroke::new(1.0, Color32::from_white_alpha(30)), egui::StrokeKind::Inside);
                        if resp.hovered() || ctx.input(|i| !i.raw.hovered_files.is_empty()) {
                            let band = Rect::from_min_max(pos2(r.left(), r.bottom() - 30.0), r.max);
                            p.add(egui::epaint::RectShape::filled(band, egui::CornerRadius { nw: 0, ne: 0, sw: 10, se: 10 }, Color32::from_black_alpha(170)));
                            p.text(band.center(), Align2::CENTER_CENTER, "Drop a picture here", theme::font(12.5), Color32::WHITE);
                        }
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            if glass_button(ui, "Choose...", false).on_hover_text("Pick a picture file").clicked() {
                                if let Some(p) = rfd::FileDialog::new().add_filter("Images", &["jpg", "jpeg", "png", "webp", "bmp", "gif"]).pick_file() {
                                    match std::fs::read(&p) {
                                        Ok(b) => ed.set_art(ctx, b),
                                        Err(e) => ed.msg = e.to_string(),
                                    }
                                }
                            }
                            if glass_button(ui, "Paste", false).on_hover_text("Paste a picture from the clipboard").clicked() {
                                match arboard::Clipboard::new().and_then(|mut c| c.get_image()) {
                                    Ok(img) => {
                                        let mut png = Vec::new();
                                        if let Some(buf) = image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned()) {
                                            let _ = buf.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
                                            ed.set_art(ctx, png);
                                        }
                                    }
                                    Err(_) => ed.msg = "There's no picture on the clipboard".into(),
                                }
                            }
                            if ed.art_tex.is_some() && glass_button(ui, "Remove", false).on_hover_text("Take the artwork out of the files").clicked() {
                                ed.art = ArtAction::Remove;
                                ed.art_tex = None;
                                ed.art_note = "The artwork will be removed".into();
                            }
                        });
                        if !ed.art_note.is_empty() {
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(&ed.art_note).small().color(accent_bright()));
                        }
                        ui.add_space(6.0);
                        ui.checkbox(&mut ed.save_folder_cover, egui::RichText::new("Also save it as cover.jpg in the album's folder").small());
                    });
                    ui.add_space(24.0);
                    // the details
                    ui.vertical(|ui| {
                        ui.set_width(fields_w);
                        ui.spacing_mut().item_spacing.y = 10.0;
                        let album_scope = ed.album_scope;
                        if !album_scope {
                            tag_field(ui, "Title", &mut ed.title, fields_w);
                        }
                        tag_field(ui, "Artist", &mut ed.artist, fields_w);
                        tag_field(ui, "Album", &mut ed.album, fields_w);
                        tag_field(ui, "Album artist", &mut ed.album_artist, fields_w);
                        tag_field(ui, "Genre", &mut ed.genre, fields_w);
                        ui.horizontal(|ui| {
                            let n = if album_scope { 2.0 } else { 3.0 };
                            let w = (fields_w - (n - 1.0) * 10.0) / n;
                            ui.spacing_mut().item_spacing.x = 10.0;
                            tag_field(ui, "Year", &mut ed.year, w);
                            if !album_scope {
                                tag_field(ui, "Track", &mut ed.track_no, w);
                            }
                            tag_field(ui, "Disc", &mut ed.disc, w);
                        });
                    });
                });
            });
            ui.add_space(16.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if busy {
                    ui.spinner();
                }
                if !ed.msg.is_empty() {
                    ui.label(egui::RichText::new(&ed.msg).color(if busy { dim() } else { ACCENT }));
                } else {
                    let changed = [&ed.title, &ed.artist, &ed.album, &ed.album_artist, &ed.genre, &ed.year, &ed.track_no, &ed.disc].iter().filter(|f| f.dirty()).count();
                    let art = !matches!(ed.art, ArtAction::Keep);
                    let what = match (changed, art) {
                        (0, false) => String::new(),
                        (0, true) => "New artwork".into(),
                        (n, a) => format!("{n} change{}{}", if n == 1 { "" } else { "s" }, if a { " and new artwork" } else { "" }),
                    };
                    if !what.is_empty() {
                        ui.label(egui::RichText::new(what).color(dim()));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !busy && glass_button(ui, "Save", true).on_hover_text("Write the changes into the music files").clicked() {
                        do_save = true;
                    }
                    if !busy && glass_button(ui, "Cancel", false).clicked() {
                        open = false;
                    }
                });
            });
        });
        if modal.should_close() && !busy {
            open = false;
        }
        // dropped images
        if let Some(b) = self.pending_drop_art.take() {
            ed.set_art(ctx, b);
        }
        if do_save {
            self.editor = Some(ed);
            self.start_save(ctx);
        } else if open {
            self.editor = Some(ed);
        }
    }

    fn handle_drops(&mut self, ctx: &egui::Context) {
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        for f in files {
            let p = f.path().to_path_buf();
            // pages dropped on the booklet tab of the case art window
            if self.art_editor_takes_pages(std::slice::from_ref(&p)) {
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if !["jpg", "jpeg", "png", "webp", "bmp", "gif"].contains(&ext.as_str()) {
                continue;
            }
            let Ok(bytes) = std::fs::read(&p) else { continue };
            if self.art_editor_takes_drop(ctx, &bytes) {
                continue;
            }
            if self.editor.is_none() {
                // dropping an image on the main window = set art for the selected album
                if let Some(&ai) = self.view.get(self.cf_target) {
                    self.open_editor(ctx, ai, None, true);
                }
            }
            self.pending_drop_art = Some(bytes);
        }
    }
}

/// Resizes the window to inner (points) so that all of it stays on the screen it is on: it is
/// moved back in when growing would take it past an edge, and made smaller if the screen is.
fn resize_on_screen(ctx: &egui::Context, inner: Vec2) {
    use egui::ViewportCommand as C;
    let (outer, now, ppp, monitor) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect, i.pixels_per_point, i.viewport().monitor_size));
    let work = win::work_area()
        .map(|[l, t, r, b]| Rect::from_min_max(pos2(l as f32 / ppp, t as f32 / ppp), pos2(r as f32 / ppp, b as f32 / ppp)))
        .or_else(|| monitor.map(|m| Rect::from_min_size(Pos2::ZERO, m)));
    let (Some(outer), Some(now), Some(work)) = (outer, now, work) else {
        ctx.send_viewport_cmd(C::InnerSize(inner));
        return;
    };
    // the title bar and borders around the inside
    let frame = (outer.size() - now.size()).max(Vec2::ZERO);
    let size = inner.min(work.size() - frame);
    let want = size + frame;
    let x = outer.left().min(work.right() - want.x).max(work.left());
    let y = outer.top().min(work.bottom() - want.y).max(work.top());
    ctx.send_viewport_cmd(C::InnerSize(size));
    // Windows' invisible resize border puts a window at the screen's edge a few points past it
    if (x - outer.left()).abs() > 8.0 || (y - outer.top()).abs() > 8.0 {
        ctx.send_viewport_cmd(C::OuterPosition(pos2(x, y)));
    }
}

/// One detail in the tags dialog: its name above the box, marked when it has been changed.
fn tag_field(ui: &mut Ui, label: &str, f: &mut Field, w: f32) {
    ui.vertical(|ui| {
        ui.set_width(w);
        ui.spacing_mut().item_spacing.y = 4.0;
        let (text, col) = if f.dirty() { (format!("{label}  ·  changed"), accent_bright()) } else { (label.to_string(), dim()) };
        ui.label(egui::RichText::new(text).small().color(col));
        let hint = if f.mixed { "Different on each song" } else { "" };
        ui.add(egui::TextEdit::singleline(&mut f.text).hint_text(hint).desired_width(w).margin(egui::Margin::symmetric(8, 6)));
    });
}

/// A music note, for where there is no artwork.
fn note_glyph(p: &egui::Painter, c: Pos2, s: f32, col: Color32) {
    let w = (s * 0.12).max(1.5);
    p.circle_filled(c + vec2(-s * 0.35, s * 0.55), s * 0.28, col);
    p.circle_filled(c + vec2(s * 0.55, s * 0.4), s * 0.28, col);
    p.line_segment([c + vec2(-s * 0.1, s * 0.55), c + vec2(-s * 0.1, -s * 0.7)], Stroke::new(w, col));
    p.line_segment([c + vec2(s * 0.8, s * 0.4), c + vec2(s * 0.8, -s * 0.85)], Stroke::new(w, col));
    p.line_segment([c + vec2(-s * 0.1, -s * 0.7), c + vec2(s * 0.8, -s * 0.85)], Stroke::new(w * 1.6, col));
}

fn placeholder_color(key: &str) -> Color32 {
    let mut h: u32 = 2166136261;
    for b in key.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    let hue = (h % 360) as f32 / 360.0;
    egui::ecolor::Hsva::new(hue, 0.45, 0.45, 1.0).into()
}

#[allow(clippy::too_many_arguments)]
fn draw_cover(
    painter: &egui::Painter,
    tex: TextureId,
    solid: Option<Color32>,
    x_l: f32,
    x_r: f32,
    cy: f32,
    h_l: f32,
    h_r: f32,
    shade: u8,
    reflect: bool,
) {
    const N: usize = 12;
    let mut mesh = egui::Mesh::with_texture(tex);
    let mut refl = egui::Mesh::with_texture(tex);
    let base = |t: f32| -> Color32 {
        match solid {
            Some(c) => {
                let m = 0.75 + 0.25 * t;
                let s = shade as f32 / 255.0 * m;
                Color32::from_rgb((c.r() as f32 * s) as u8, (c.g() as f32 * s) as u8, (c.b() as f32 * s) as u8)
            }
            None => Color32::from_gray(shade),
        }
    };
    for k in 0..=N {
        let t = k as f32 / N as f32;
        let x = x_l + (x_r - x_l) * t;
        let h = h_l + (h_r - h_l) * t;
        let (top, bot) = (cy - h / 2.0, cy + h / 2.0);
        let col = base(t);
        let (u, v0, v1) = (t, 0.0, 1.0);
        let i = mesh.vertices.len() as u32;
        mesh.vertices.push(egui::epaint::Vertex { pos: pos2(x, top), uv: pos2(u, v0), color: col });
        mesh.vertices.push(egui::epaint::Vertex { pos: pos2(x, bot), uv: pos2(u, v1), color: col });
        if k > 0 {
            mesh.indices.extend_from_slice(&[i - 2, i - 1, i, i - 1, i + 1, i]);
        }
        // reflection
        let rh = h * 0.42;
        let a0 = 85u32;
        let g = |c: u8| (c as u32 * a0 / 255) as u8;
        let c0 = Color32::from_rgba_premultiplied(g(col.r()), g(col.g()), g(col.b()), a0 as u8);
        let (rv0, rv1) = (1.0, 0.58);
        let j = refl.vertices.len() as u32;
        refl.vertices.push(egui::epaint::Vertex { pos: pos2(x, bot + 2.0), uv: pos2(u, rv0), color: c0 });
        refl.vertices.push(egui::epaint::Vertex { pos: pos2(x, bot + 2.0 + rh), uv: pos2(u, rv1), color: Color32::TRANSPARENT });
        if k > 0 {
            refl.indices.extend_from_slice(&[j - 2, j - 1, j, j - 1, j + 1, j]);
        }
    }
    if reflect {
        painter.add(Shape::mesh(refl));
    }
    painter.add(Shape::mesh(mesh));
}

// ------------------------------------------------------------------ liquid-glass helpers

fn glass_frame(radius: u8) -> egui::Frame {
    theme::frame(radius)
}

/// One line of text, vertically centred on `left_center`, cut with "..." when it is too long.
fn elided(p: &egui::Painter, left_center: Pos2, text: &str, size: f32, col: Color32, max_w: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(10.0));
    let g = p.layout_job(job);
    p.galley(left_center - vec2(0.0, g.size().y / 2.0), g, col);
}

/// Speaker with as many waves as it is loud.
fn speaker(p: &egui::Painter, c: Pos2, v: f32, col: Color32) {
    if theme::pixel() {
        theme::dot_icon(p, c, Icon::Volume(v), col);
        return;
    }
    p.rect_filled(Rect::from_min_max(c + vec2(-6.0, -2.5), c + vec2(-2.0, 2.5)), 1.0, col);
    p.add(Shape::convex_polygon(vec![c + vec2(-3.5, -2.0), c + vec2(1.0, -6.0), c + vec2(1.0, 6.0), c + vec2(-3.5, 2.0)], col, Stroke::NONE));
    for (r, min) in [(4.0, 0.01), (7.5, 0.5)] {
        if v >= min {
            let mut arc = vec![];
            arc_pts(&mut arc, c + vec2(0.5, 0.0), r, -42.0, 42.0);
            p.add(Shape::line(arc, Stroke::new(1.5, col)));
        }
    }
}

/// Volume in a pill as tall as the buttons next to it.
fn volume_bar(ui: &mut Ui, v: f32, width: f32) -> Option<f32> {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click_and_drag());
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() || resp.dragged(), 0.14);
    let p = ui.painter();
    glass_pill(p, rect, 14.0, 0.0, None);
    let (c, col) = (pos2(rect.left() + 18.0, rect.center().y), Color32::from_gray(225));
    speaker(p, c, v, col);
    let track = Rect::from_min_max(pos2(rect.left() + 36.0, c.y - 2.0), pos2(rect.right() - 16.0, c.y + 2.0));
    theme::bar(p, track, v, col, 5.0 + t);
    let pos = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked());
    let new = pos.map(|pp| ((pp.x - track.left()) / track.width()).clamp(0.0, 1.0));
    resp.on_hover_text(format!("Volume {:.0}%", v * 100.0));
    new
}

/// When the sleep timer pauses the music.
#[derive(Clone, Copy)]
enum Sleep {
    /// at this time (egui's clock)
    At(f64),
    /// when the playing song ends
    AfterSong,
}
fn glass_pill(p: &egui::Painter, rect: Rect, radius: f32, t: f32, tint: Option<Color32>) {
    theme::pill(p, rect, radius, t, tint);
}

/// The colour that stands out most on a cover, toned so white symbols stay readable on it.
fn dominant_color(img: &egui::ColorImage) -> Color32 {
    dominant_color_of(&[img])
}

/// The colour that stands out most across several pictures (a front and a back), each counting
/// the same however big it is.
fn dominant_color_of(imgs: &[&egui::ColorImage]) -> Color32 {
    const BINS: usize = 24;
    let mut bins = [[0f32; 4]; BINS]; // weight, weighted r, g, b
    let mut n = 0f32;
    for img in imgs {
        let mut one = [[0f32; 4]; BINS];
        let mut m = 0f32;
        for c in img.pixels().iter().step_by(7).filter(|c| c.a() > 200) {
            m += 1.0;
            let h = egui::ecolor::Hsva::from(*c);
            if h.s < 0.2 || h.v < 0.12 {
                continue;
            }
            let w = h.s * h.v;
            let b = &mut one[(h.h * BINS as f32) as usize % BINS];
            for (slot, v) in b.iter_mut().zip([1.0, c.r() as f32, c.g() as f32, c.b() as f32]) {
                *slot += w * v;
            }
        }
        if m == 0.0 {
            continue;
        }
        // as if every picture had the same number of pixels
        for (all, b) in bins.iter_mut().zip(one) {
            for k in 0..4 {
                all[k] += b[k] / m;
            }
        }
        n += 1.0;
    }
    // neighbouring hues count together
    let sum = |i: usize| -> [f32; 4] {
        std::array::from_fn(|k| bins[(i + BINS - 1) % BINS][k] + bins[i][k] + bins[(i + 1) % BINS][k])
    };
    let best = (0..BINS).map(sum).max_by(|a, b| a[0].total_cmp(&b[0])).unwrap_or_default();
    if best[0] < n * 0.01 {
        return Color32::from_gray(112); // black and white cover
    }
    let avg = Color32::from_rgb((best[1] / best[0]) as u8, (best[2] / best[0]) as u8, (best[3] / best[0]) as u8);
    let mut h = egui::ecolor::Hsva::from(avg);
    h.s = h.s.clamp(0.45, 0.85);
    h.v = 0.8;
    // yellow and cyan look much brighter than blue at the same value
    let lum = |c: Color32| 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    while lum(h.into()) > 135.0 {
        h.v *= 0.94;
    }
    h.into()
}

/// The key for Ctrl / Cmd shortcuts, as this system calls it.
pub const CMD: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
/// The full-screen key, as this system has it.
/// How to zoom the shelves: Ctrl and the wheel, or on a Mac Cmd and scrolling, or a pinch.
pub const ZOOM_HOW: &str = if cfg!(target_os = "macos") { "Cmd + scroll, or pinch" } else { "Ctrl + wheel" };
pub const FULL_KEY: &str = if cfg!(target_os = "macos") { "Ctrl + Cmd + F" } else { "F11" };

/// Whether the full-screen key was pressed: F11, and on a Mac Ctrl + Cmd + F, since F11 shows the desktop there.
pub fn full_key(i: &egui::InputState) -> bool {
    i.key_pressed(Key::F11) || (cfg!(target_os = "macos") && i.modifiers.mac_cmd && i.modifiers.ctrl && i.key_pressed(Key::F))
}

/// A path with the home folder written as ~, so the part that tells folders apart fits.
fn short_path(p: &std::path::Path) -> String {
    let full = p.to_string_lossy().to_string();
    match std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from) {
        Some(h) if !h.as_os_str().is_empty() => match p.strip_prefix(&h) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
            Ok(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.to_string_lossy()),
            Err(_) => full,
        },
        _ => full,
    }
}

/// A row of fixed height whose items share a centre line (a plain row lines up with its first item's top).
fn row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), egui::Layout::left_to_right(egui::Align::Center), add).inner
}

/// A heading inside the options page.
fn section(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(theme::ts(13.0)).strong().color(dim()));
    ui.add_space(2.0);
}

fn glass_button(ui: &mut Ui, text: &str, active: bool) -> Response {
    let col = if active { Color32::WHITE } else { Color32::from_gray(225) };
    let galley = ui.painter().layout_no_wrap(text.to_string(), theme::font(14.0), col);
    let size = vec2(galley.size().x + 22.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.14);
    glass_pill(ui.painter(), rect, 14.0, t, active.then_some(accent()));
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, col);
    resp
}

/// How wide `glass_button` makes a button with this text.
fn pill_w(ui: &Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), theme::font(14.0), Color32::WHITE).size().x + 22.0
}

/// A glass button with a down arrow, for a menu that holds what doesn't fit.
fn glass_menu(ui: &mut Ui, text: &str, active: bool) -> Response {
    let r = glass_button(ui, &format!("{text}      "), active);
    let c = r.rect.right_center() + vec2(-15.0, 0.0);
    round_line(ui.painter(), vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)], 1.6, Color32::from_gray(225));
    r
}

/// 8x8 average-colour image; stretched with linear filtering it makes a soft blurred backdrop.
fn ambient_image(img: &egui::ColorImage) -> egui::ColorImage {
    const N: usize = 8;
    let [w, h] = img.size();
    let mut acc = [[0f32; 4]; N * N];
    for y in 0..h {
        for x in 0..w {
            let c = img.pixels()[y * w + x];
            if c.a() < 200 {
                continue;
            }
            let i = (y * N / h) * N + (x * N / w);
            acc[i][0] += c.r() as f32;
            acc[i][1] += c.g() as f32;
            acc[i][2] += c.b() as f32;
            acc[i][3] += 1.0;
        }
    }
    let px: Vec<Color32> = acc
        .iter()
        .map(|a| {
            if a[3] > 0.0 {
                Color32::from_rgb((a[0] / a[3]) as u8, (a[1] / a[3]) as u8, (a[2] / a[3]) as u8)
            } else {
                Color32::from_gray(30)
            }
        })
        .collect();
    egui::ColorImage::new([N, N], px)
}

// ------------------------------------------------------------------ icons

#[derive(Clone, Copy, PartialEq)]
enum Icon {
    Prev,
    Play,
    Pause,
    Next,
    Shuffle,
    ShuffleAlbum,
    Repeat,
    RepeatOne,
    Gear,
    ViewArt,
    ViewFlow,
    Mosaic,
    Collapse,
    Expand,
    Close,
    Library,
    List,
    Visual,
    Radio,
    /// filled when it is a favourite
    Star(bool),
    Volume(f32),
}

fn icon_size(icon: Icon, big: bool) -> egui::Vec2 {
    match icon {
        Icon::Gear | Icon::ViewArt | Icon::ViewFlow | Icon::Mosaic | Icon::Collapse | Icon::Expand | Icon::Close | Icon::Library | Icon::List | Icon::Visual | Icon::Radio | Icon::Star(_) => vec2(34.0, 30.0),
        Icon::Shuffle | Icon::ShuffleAlbum | Icon::Repeat | Icon::RepeatOne => vec2(42.0, 30.0),
        _ if big => vec2(50.0, 38.0),
        _ => vec2(40.0, 34.0),
    }
}

fn popup_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("vibes-tray-popup")
}

fn icon_button(ui: &mut Ui, icon: Icon, big: bool, active: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(icon_size(icon, big), Sense::click());
    paint_icon_button(ui.painter(), rect, &resp, icon, active.then_some(accent()));
    resp
}

fn icon_button_at(ui: &mut Ui, rect: Rect, icon: Icon, tint: Option<Color32>, salt: &str) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(salt), Sense::click());
    paint_icon_button(ui.painter(), rect, &resp, icon, tint);
    resp
}

fn round_line(p: &egui::Painter, pts: Vec<Pos2>, w: f32, col: Color32) {
    if let (Some(a), Some(b)) = (pts.first().copied(), pts.last().copied()) {
        p.circle_filled(a, w / 2.0, col);
        p.circle_filled(b, w / 2.0, col);
    }
    p.add(Shape::line(pts, Stroke::new(w, col)));
}

fn chevron(p: &egui::Painter, tip: Pos2, dir: f32, sz: f32, w: f32, col: Color32) {
    round_line(p, vec![tip + vec2(-dir * sz, -sz), tip, tip + vec2(-dir * sz, sz)], w, col);
}

fn arc_pts(out: &mut Vec<Pos2>, c: Pos2, r: f32, a0: f32, a1: f32) {
    const N: usize = 10;
    for i in 0..=N {
        let a = (a0 + (a1 - a0) * i as f32 / N as f32).to_radians();
        out.push(c + vec2(a.cos(), a.sin()) * r);
    }
}

fn paint_icon_button(p: &egui::Painter, rect: Rect, resp: &Response, icon: Icon, tint: Option<Color32>) {
    let t = p.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.14);
    glass_pill(p, rect.shrink(1.0), rect.height() / 2.0 - 1.0, t, tint);
    let col = if tint.is_some() { Color32::WHITE } else { Color32::from_gray(238) };
    let c = rect.center();
    if theme::pixel() {
        theme::dot_icon(p, c, icon, col);
        return;
    }
    // glyph scale: icons are drawn on a ~20px grid, then scaled to sit comfortably inside the pill
    let k = match icon {
        Icon::Play | Icon::Pause => 0.82,
        Icon::Prev | Icon::Next => 0.74,
        Icon::Shuffle | Icon::Repeat | Icon::RepeatOne => 0.8,
        Icon::ShuffleAlbum => 0.74,
        _ => 0.86,
    };
    let v = |x: f32, y: f32| vec2(x * k, y * k);
    let pt = |x: f32, y: f32| c + vec2(x * k, y * k);
    let w = 2.0 * k.max(0.8);
    let tri = |cx: f32, dir: f32, sz: f32| -> Shape {
        Shape::convex_polygon(
            vec![
                pt(cx - dir * sz * 0.5, -sz * 0.62),
                pt(cx - dir * sz * 0.5, sz * 0.62),
                pt(cx + dir * sz * 0.6, 0.0),
            ],
            col,
            Stroke::new(2.2 * k, col), // stroke on a filled polygon gives soft rounded corners
        )
    };
    match icon {
        Icon::Volume(level) => speaker(p, c - vec2(1.0, 0.0), level, col),
        Icon::Play => {
            p.add(tri(1.0, 1.0, 12.0));
        }
        Icon::Pause => {
            p.rect_filled(Rect::from_center_size(pt(-4.4, 0.0), v(4.4, 15.0)), 2.0 * k, col);
            p.rect_filled(Rect::from_center_size(pt(4.4, 0.0), v(4.4, 15.0)), 2.0 * k, col);
        }
        Icon::Next => {
            p.add(tri(-2.5, 1.0, 10.0));
            p.rect_filled(Rect::from_center_size(pt(6.5, 0.0), v(3.0, 12.0)), 1.5 * k, col);
        }
        Icon::Prev => {
            p.add(tri(2.5, -1.0, 10.0));
            p.rect_filled(Rect::from_center_size(pt(-6.5, 0.0), v(3.0, 12.0)), 1.5 * k, col);
        }
        Icon::Shuffle | Icon::ShuffleAlbum => {
            let st = Stroke::new(w, col);
            // moved over for the little record that stands for the album
            let dx = if icon == Icon::ShuffleAlbum { -8.0 } else { 0.0 };
            if dx != 0.0 {
                p.circle_stroke(pt(12.0, 0.0), 5.0 * k, Stroke::new(w * 0.9, col));
                p.circle_filled(pt(12.0, 0.0), 1.6 * k, col);
            }
            let pt = |x: f32, y: f32| pt(x + dx, y);
            let b = |pts: [Pos2; 4]| {
                p.add(egui::epaint::CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, st));
            };
            let (x0, x1, dy) = (-8.0, 6.0, 4.5);
            b([pt(x0, dy), pt(-0.5, dy), pt(0.5, -dy), pt(x1, -dy)]);
            b([pt(x0, -dy), pt(-0.5, -dy), pt(0.5, dy), pt(x1, dy)]);
            p.circle_filled(pt(x0, dy), w / 2.0, col);
            p.circle_filled(pt(x0, -dy), w / 2.0, col);
            chevron(p, pt(x1 + 3.0, -dy), 1.0, 3.4 * k, w, col);
            chevron(p, pt(x1 + 3.0, dy), 1.0, 3.4 * k, w, col);
        }
        Icon::Repeat | Icon::RepeatOne => {
            // two arrows chasing each other around a rounded loop
            for s in [-1.0f32, 1.0] {
                let (x, y, r) = (8.5, 5.0, 4.0);
                let mut pts = vec![pt(s * x, s * -0.5), pt(s * x, s * (y - r))];
                for i in 0..=8 {
                    let a = (i as f32 * 90.0 / 8.0).to_radians();
                    pts.push(pt(s * (x - r + r * a.cos()), s * (y - r + r * a.sin())));
                }
                let tip = pt(s * -6.5, s * y);
                pts.push(tip);
                round_line(p, pts, w, col);
                chevron(p, tip, -s, 3.2 * k, w, col);
            }
            if icon == Icon::RepeatOne {
                p.text(c + vec2(0.0, 0.5), Align2::CENTER_CENTER, "1", FontId::proportional(9.5 * k + 1.0), col);
            }
        }
        Icon::Gear => {
            let mut pts = vec![];
            for i in 0..8 {
                for (da, r) in [(-13.5f32, 6.5f32), (-8.0, 9.0), (8.0, 9.0), (13.5, 6.5)] {
                    let a = (i as f32 * 45.0 + da).to_radians();
                    pts.push(c + vec2(a.cos(), a.sin()) * r * k);
                }
            }
            p.add(Shape::closed_line(pts, Stroke::new(1.6, col)));
            p.circle_stroke(c, 2.9 * k, Stroke::new(1.6, col));
        }
        Icon::ViewArt => {
            p.rect_stroke(Rect::from_center_size(c, v(14.0, 14.0)), 3.5 * k, Stroke::new(w, col), egui::StrokeKind::Middle);
        }
        Icon::Mosaic => {
            for (x, y) in [(-4.0, -4.0), (4.0, -4.0), (-4.0, 4.0), (4.0, 4.0)] {
                p.rect_filled(Rect::from_center_size(pt(x, y), v(6.4, 6.4)), 1.6 * k, col);
            }
        }
        Icon::ViewFlow => {
            p.rect_filled(Rect::from_center_size(c, v(8.0, 13.0)), 2.2 * k, col);
            p.rect_filled(Rect::from_center_size(pt(-7.5, 0.0), v(3.2, 9.0)), 1.4 * k, col.gamma_multiply(0.7));
            p.rect_filled(Rect::from_center_size(pt(7.5, 0.0), v(3.2, 9.0)), 1.4 * k, col.gamma_multiply(0.7));
        }
        Icon::Collapse => {
            for s in [-1.0f32, 1.0] {
                let tip = pt(s * 1.5, s * 1.5);
                round_line(p, vec![pt(s * 7.0, s * 7.0), tip], w, col);
                round_line(p, vec![tip + v(s * 4.8, 0.0), tip, tip + v(0.0, s * 4.8)], w, col);
            }
        }
        Icon::Expand => {
            for s in [-1.0f32, 1.0] {
                let tip = pt(s * 7.0, s * 7.0);
                round_line(p, vec![pt(s * 1.5, s * 1.5), tip], w, col);
                round_line(p, vec![tip - v(s * 4.8, 0.0), tip, tip - v(0.0, s * 4.8)], w, col);
            }
        }
        Icon::Library => shelf::paint_library_icon(p, c, k, col),
        Icon::List => {
            for y in [-5.0, 0.0, 5.0] {
                p.circle_filled(pt(-7.0, y), 1.3 * k, col);
                round_line(p, vec![pt(-3.0, y), pt(7.5, y)], w * 0.9, col);
            }
        }
        Icon::Visual => {
            for (x, h) in [(-7.5, 5.0), (-3.75, 11.0), (0.0, 15.0), (3.75, 8.0), (7.5, 11.0)] {
                round_line(p, vec![pt(x, -h / 2.0), pt(x, h / 2.0)], w, col);
            }
        }
        Icon::Radio => {
            p.rect_stroke(Rect::from_center_size(pt(0.0, 2.0), v(16.0, 10.5)), 2.6 * k, Stroke::new(1.7, col), egui::StrokeKind::Middle);
            round_line(p, vec![pt(-4.5, -3.5), pt(4.5, -8.0)], 1.6, col);
            p.circle_stroke(pt(-3.6, 2.0), 2.3 * k, Stroke::new(1.6, col));
            round_line(p, vec![pt(2.2, 0.4), pt(5.2, 0.4)], 1.5, col);
            round_line(p, vec![pt(2.2, 3.8), pt(5.2, 3.8)], 1.5, col);
        }
        Icon::Star(on) => paint_star(p, c, 8.0 * k, on, col),
        Icon::Close => {
            round_line(p, vec![pt(-5.0, -5.0), pt(5.0, 5.0)], w, col);
            round_line(p, vec![pt(-5.0, 5.0), pt(5.0, -5.0)], w, col);
        }
    }
}

fn paint_star(p: &egui::Painter, c: Pos2, r: f32, on: bool, col: Color32) {
    if theme::pixel() {
        theme::dot_icon(p, c, Icon::Star(on), col);
        return;
    }
    let pts: Vec<Pos2> = (0..10)
        .map(|i| {
            let a = (i as f32 * 36.0 - 90.0).to_radians();
            c + vec2(a.cos(), a.sin()) * if i % 2 == 0 { r } else { r * 0.47 } + vec2(0.0, r * 0.06)
        })
        .collect();
    if on {
        // a fan from the middle: the outline alone isn't convex
        let mut m = egui::Mesh::default();
        m.colored_vertex(c, col);
        for (i, at) in pts.iter().enumerate() {
            m.colored_vertex(*at, col);
            m.add_triangle(0, i as u32 + 1, (i as u32 + 1) % 10 + 1);
        }
        p.add(Shape::mesh(m));
    }
    p.add(Shape::closed_line(pts, Stroke::new(1.5, col)));
}

// ------------------------------------------------------------------ view modes

impl App {
    fn set_view(&mut self, ctx: &egui::Context, v: u8) {
        use egui::ViewportCommand as C;
        let from = self.cfg.view;
        let size = ctx.input(|i| i.viewport().inner_rect).map(|r| [r.width(), r.height()]);
        // a switch straight after another: the window hasn't got to its size yet, so it isn't one to keep
        let settled = ctx.input(|i| i.time) - self.switched_at > 0.6;
        self.switched_at = ctx.input(|i| i.time);
        let size = size.filter(|_| settled);
        // each kind of view keeps its own window size
        if let Some(s) = size {
            match from {
                2 => self.cfg.mini_size = [s[0].min(s[1]); 2],
                3 => self.cfg.lib_size = s,
                _ => self.cfg.normal_size = s,
            }
        }
        if from == 2 && v != 2 {
            win::set_mini(false);
            ctx.send_viewport_cmd(C::Decorations(true));
        }
        match v {
            2 if from != 2 => {
                self.show_settings = false;
                if self.audio.has_track() {
                    self.follow_playing();
                }
                win::set_mini(true);
                ctx.send_viewport_cmd(C::Decorations(false));
                ctx.send_viewport_cmd(C::MinInnerSize(vec2(120.0, 120.0)));
                resize_on_screen(ctx, vec2(self.cfg.mini_size[0], self.cfg.mini_size[1]));
            }
            3 if from != 3 => {
                self.show_settings = false;
                self.eq_open = false;
                self.lib.find.clear();
                ctx.send_viewport_cmd(C::MinInnerSize(LIBRARY_MIN));
                resize_on_screen(ctx, vec2(self.cfg.lib_size[0], self.cfg.lib_size[1]).max(LIBRARY_MIN));
            }
            0 | 1 if from >= 2 => {
                ctx.send_viewport_cmd(C::MinInnerSize(PLAYER_MIN));
                resize_on_screen(ctx, vec2(self.cfg.normal_size[0], self.cfg.normal_size[1]));
            }
            _ => {}
        }
        self.cfg.view = v;
        self.mini_since = None;
        if v < 2 {
            self.cfg.last_full = v;
        }
    }

    /// Point the coverflow at the album of the song that is playing.
    fn follow_playing(&mut self) {
        let Some(t) = self.queue.get(self.qi) else { return };
        let key = album_key(t);
        if let Some(vp) = self.view.iter().position(|&a| self.albums[a].key == key) {
            self.cf_target = vp;
        }
    }

    fn paint_ambient(&mut self, ui: &Ui, ctx: &egui::Context) {
        let rect = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(rect, 0.0, theme::bg());
        match theme::id() {
            theme::AERO => return theme::sky(p, rect),
            theme::MIDNIGHT => return,
            _ => {}
        }
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let shade = if theme::pixel() { 150 } else { 62 };
        if self.cfg.radio.on && self.cfg.view < 2 {
            let (_, soft) = self.station_art(ctx);
            let p = ui.painter();
            p.image(soft, rect, whole, Color32::from_gray(150));
            p.rect_filled(rect, 0.0, Color32::from_black_alpha(shade));
            return;
        }
        let now = ctx.input(|i| i.time);
        let key = if self.cfg.vis && self.cfg.view < 2 { self.vis_album().map(|ai| self.albums[ai].key.clone()) } else { self.current_album_key() };
        if key != self.amb_want {
            self.amb_want = key;
            self.amb_since = now;
        }
        if self.amb_want != self.amb_cur {
            // wait until browsing settles so flicking through hundreds of albums doesn't strobe the backdrop
            let wait = if self.amb_cur.is_none() { 0.0 } else { 0.25 };
            let left = wait - (now - self.amb_since);
            if left <= 0.0 {
                self.amb_prev = self.amb_cur.take();
                self.amb_cur = self.amb_want.clone();
                self.amb_t = 0.0;
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(left));
            }
        }
        if self.amb_t < 1.0 {
            let dt = ctx.input(|i| i.stable_dt).min(0.05);
            self.amb_t = (self.amb_t + dt / 0.45).min(1.0);
            ctx.request_repaint();
        }
        let uv = whole;
        let tint = Color32::from_gray(185);
        if self.amb_t < 1.0 {
            if let Some(t) = self.amb_prev.as_ref().and_then(|k| self.ambient.get(k)) {
                p.image(t.id(), rect, uv, tint);
            }
        }
        if let Some(t) = self.amb_cur.as_ref().and_then(|k| self.ambient.get(k)) {
            p.image(t.id(), rect, uv, tint.gamma_multiply(self.amb_t));
        }
        p.rect_filled(rect, 0.0, Color32::from_black_alpha(shade));
    }

    /// The cover with its controls over it. `docked`: drawn in a player window made very small,
    /// which keeps its own title bar and size, so none of the mini window's own handling.
    fn mini_view(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.cover_view(ui, ctx, false);
    }

    fn cover_view(&mut self, ui: &mut Ui, ctx: &egui::Context, docked: bool) {
        let full = ui.max_rect();
        // remember the size once a switch to or start in mini mode has settled
        let now = ctx.input(|i| i.time);
        if !docked && self.mini_since.is_none() {
            self.mini_since = Some(now);
        }
        if !docked && self.mini_since.is_some_and(|s| now - s > 1.0) {
            let side = full.width().min(full.height());
            self.cfg.mini_size = [side, side];
            // dragging keeps it square; this catches anything else that changes the size
            if (full.width() - full.height()).abs() > 1.5 && !ctx.input(|i| i.pointer.any_down()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(side, side)));
                self.mini_since = Some(now);
            }
        }
        let resp = ui.allocate_rect(full, Sense::click_and_drag());
        // borderless window: provide our own resize handles along the edges
        let edge = ctx.pointer_hover_pos().filter(|_| !docked).and_then(|p| {
            let g = 7.0;
            let (mut l, mut r, mut t, mut b) =
                (p.x - full.left() < g, full.right() - p.x < g, p.y - full.top() < g, full.bottom() - p.y < g);
            // corners follow the rounded cover: anything along the arc grabs the corner
            let rad = (full.width().min(full.height()) * 0.055).max(14.0);
            let inner = full.shrink(rad);
            let d = p - inner.clamp(p);
            if d.x != 0.0 && d.y != 0.0 && d.length() > rad - g {
                (l, r, t, b) = (d.x < 0.0, d.x > 0.0, d.y < 0.0, d.y > 0.0);
            }
            use egui::viewport::ResizeDirection as D;
            match (l, r, t, b) {
                (true, _, true, _) => Some(D::NorthWest),
                (_, true, true, _) => Some(D::NorthEast),
                (true, _, _, true) => Some(D::SouthWest),
                (_, true, _, true) => Some(D::SouthEast),
                (true, ..) => Some(D::West),
                (_, true, ..) => Some(D::East),
                (_, _, true, _) => Some(D::North),
                (_, _, _, true) => Some(D::South),
                _ => None,
            }
        });
        if let Some(d) = edge {
            use egui::viewport::ResizeDirection as D;
            use egui::CursorIcon as C;
            ctx.set_cursor_icon(match d {
                D::North | D::South => C::ResizeVertical,
                D::East | D::West => C::ResizeHorizontal,
                D::NorthWest | D::SouthEast => C::ResizeNwSe,
                _ => C::ResizeNeSw,
            });
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
            }
        } else if resp.drag_started() && !docked {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let n = self.view.len();
        if !std::mem::take(&mut self.mini_vol_hover) && resp.hovered() {
            let d = ctx.input(|i| i.smooth_scroll_delta);
            if self.cfg.vis {
                self.vis_wheel(ctx);
            } else if self.cfg.radio.on {
                self.radio_wheel(ctx);
            } else {
                self.scroll_acc += d.y + d.x;
            }
            while self.scroll_acc <= -30.0 && !self.cfg.vis {
                self.scroll_acc += 30.0;
                if self.cf_target + 1 < n {
                    self.cf_target += 1;
                }
            }
            while self.scroll_acc >= 30.0 && !self.cfg.vis {
                self.scroll_acc -= 30.0;
                self.cf_target = self.cf_target.saturating_sub(1);
            }
        }
        if n > 0 && !self.cfg.vis && !self.cfg.radio.on {
            self.cf_target = self.cf_target.min(n - 1);
            self.cf_pos = self.cf_target as f32;
            self.ensure_covers(0);
        }
        let side = full.width().min(full.height());
        // the visualiser fills a small player window whatever its shape
        let rect = if docked && self.cfg.vis { full } else { Rect::from_center_size(full.center(), vec2(side, side)) };
        let corner = side * 0.055;
        if !docked {
            win::round_mini(self.cfg.vis && !theme::pixel());
        }
        let hovered = ctx.pointer_hover_pos().map(|p| full.contains(p)).unwrap_or(false) || ctx.dragged_id().is_some() || std::env::var("VIBES_HOVER").is_ok();
        let a = ctx.animate_bool_with_time(egui::Id::new("mini_hover"), hovered, 0.16);
        match self.view.get(self.cf_target).copied() {
            _ if self.cfg.vis => self.vis_paint(ui, ctx, rect, corner),
            _ if self.cfg.radio.on => self.radio_face(ui, ctx, rect, corner, 1.0 - a),
            Some(ai) => {
                let (tex, solid) = match self.tex_for(ai) {
                    Some(t) => (t, None),
                    None => (self.white.id(), Some(placeholder_color(&self.albums[ai].key))),
                };
                draw_cover(ui.painter(), tex, solid, rect.left(), rect.right(), rect.center().y, side, side, 255, false);
            }
            None => {
                ui.painter().rect_filled(rect, corner, theme::panel());
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Vibes", theme::font(16.0), dim());
            }
        }

        // hover overlay
        let mut act: Option<u8> = None;
        if a == 0.0 || resp.clicked() {
            self.mini_vol = false;
        }
        if a > 0.0 {
            ui.painter().rect_filled(rect, corner, Color32::from_black_alpha((125.0 * a) as u8));
            let (title, sub) = self.now_text();
            let dur = self.queue.get(self.qi).filter(|_| self.audio.has_track() && !self.cfg.radio.on).map_or(0.0, |t| t.secs as f32);
            let playing = self.sounding();
            let c = rect.center();
            ui.scope(|ui| {
                ui.set_opacity(a);
                let live = a > 0.5;
                let btn = (side * 0.2).clamp(34.0, 48.0);
                let big = btn * 1.25;
                let gap = btn * 1.05 + big * 0.5;
                let r_prev = Rect::from_center_size(c - vec2(gap, 0.0), vec2(btn, btn));
                let r_play = Rect::from_center_size(c, vec2(big, big));
                let r_next = Rect::from_center_size(c + vec2(gap, 0.0), vec2(btn, btn));
                // volume + expand + close, top right
                let bs = vec2(30.0, 26.0);
                let inset = 8.0 + corner * 0.25; // clear of the corner's resize grip
                let r_close = Rect::from_min_size(pos2(rect.right() - inset - bs.x, rect.top() + inset), bs);
                let r_exp = r_close.translate(vec2(-bs.x - 6.0, 0.0));
                let r_vol = if docked { r_close } else { r_exp.translate(vec2(-bs.x - 6.0, 0.0)) };
                let vol_w = (side - 2.0 * inset).min(200.0);
                let vol_bar = Rect::from_min_size(pos2(r_close.right() - vol_w, r_close.bottom() + 6.0), vec2(vol_w, 28.0));
                // in a very small window the slider takes the place of the playback buttons
                if !(self.mini_vol && vol_bar.bottom() > r_play.top()) {
                    if icon_button_at(ui, r_prev, Icon::Prev, None, "m_prev").clicked() && live {
                        act = Some(0);
                    }
                    let pi = if playing { Icon::Pause } else { Icon::Play };
                    if icon_button_at(ui, r_play, pi, Some(accent()), "m_play").clicked() && live {
                        act = Some(1);
                    }
                    if icon_button_at(ui, r_next, Icon::Next, None, "m_next").clicked() && live {
                        act = Some(2);
                    }
                }
                let level = self.audio.volume;
                let vr = icon_button_at(ui, r_vol, Icon::Volume(level), self.mini_vol.then_some(accent()), "m_vol");
                let mut over_vol = vr.hovered();
                if vr.on_hover_text(format!("Volume {:.0}%", level * 100.0)).clicked() && live {
                    self.mini_vol = !self.mini_vol;
                }
                if self.mini_vol {
                    over_vol |= ui.rect_contains_pointer(vol_bar);
                    ui.painter().rect_filled(vol_bar, 14.0, Color32::from_black_alpha(150));
                    let mut child = ui.new_child(egui::UiBuilder::new().id_salt("m_volbar").max_rect(vol_bar));
                    if let Some(v) = volume_bar(&mut child, level, vol_w).filter(|_| live) {
                        self.user_volume(v);
                    }
                }
                self.mini_vol_hover = over_vol;
                let wheel = if over_vol && live { ctx.input(|i| i.smooth_scroll_delta.y) } else { 0.0 };
                if wheel != 0.0 {
                    self.user_volume((self.audio.volume + wheel / 1000.0).clamp(0.0, 1.0));
                }
                // a small player window has its own title bar: make it bigger to get the rest back
                if !docked {
                    if icon_button_at(ui, r_exp, Icon::Expand, None, "m_exp").on_hover_text("Expand").clicked() && live {
                        act = Some(3);
                    }
                    if icon_button_at(ui, r_close, Icon::Close, None, "m_close").on_hover_text("Close").clicked() && live {
                        act = Some(4);
                    }
                }
                // top left: between the cover and the visualiser
                let r_vis = Rect::from_min_size(rect.min + Vec2::splat(inset), bs);
                if r_vis.right() + 6.0 < r_vol.left() && !(self.mini_vol && r_vis.intersects(vol_bar)) {
                    let tip = if !self.cfg.vis { "Visualiser (V)" } else if self.cfg.radio.on { "Back to the radio (V)" } else { "Back to the cover (V)" };
                    if icon_button_at(ui, r_vis, Icon::Visual, self.cfg.vis.then_some(accent()), "m_vis").on_hover_text(tip).clicked() && live {
                        act = Some(5);
                    }
                }
                // title + thin seek bar along the bottom
                let tx = rect.left() + 14.0;
                let tw = rect.width() - 28.0;
                let clip = Rect::from_min_size(pos2(tx, rect.bottom() - 62.0), vec2(tw, 40.0));
                let pt = ui.painter().with_clip_rect(clip);
                let title_w = if dur > 0.0 { tw - 92.0 } else { tw };
                elided(ui.painter(), pos2(tx, clip.top() + 10.0), &title, theme::ts(15.0), Color32::WHITE, title_w);
                if dur > 0.0 {
                    ui.painter().text(
                        pos2(tx + tw, clip.top() + 4.0),
                        Align2::RIGHT_TOP,
                        format!("{} / {}", fmt_time(self.audio.pos()), fmt_time(dur)),
                        theme::font(13.0),
                        Color32::from_gray(225),
                    );
                }
                pt.text(pos2(tx, clip.top() + 20.0), Align2::LEFT_TOP, &sub, theme::font(14.0), Color32::from_gray(200));
                let bar = Rect::from_min_size(pos2(tx, rect.bottom() - 16.0), vec2(tw, 12.0));
                let sresp = ui.interact(bar, ui.id().with("m_seek"), Sense::click_and_drag());
                let frac = if dur > 0.0 { (self.audio.pos() / dur).clamp(0.0, 1.0) } else { 0.0 };
                let shown = self.seek_drag.unwrap_or(frac);
                let track = Rect::from_center_size(bar.center(), vec2(bar.width(), 4.0));
                // only while a song is loaded: otherwise it is just a line across the cover
                if dur > 0.0 {
                    theme::bar(ui.painter(), track, shown, Color32::WHITE, 0.0);
                }
                if (sresp.dragged() || sresp.clicked()) && live {
                    if let Some(pp) = sresp.interact_pointer_pos() {
                        self.seek_drag = Some(((pp.x - track.left()) / track.width()).clamp(0.0, 1.0));
                    }
                }
                if (sresp.drag_stopped() || sresp.clicked()) && live {
                    if let Some(f) = self.seek_drag.take() {
                        if dur > 0.0 {
                            self.audio.seek(f * dur);
                        }
                    }
                }
            });
        }
        match act {
            Some(0) => self.press_skip(ctx, -1),
            Some(1) => self.press_play(ctx),
            Some(2) => self.press_skip(ctx, 1),
            Some(5) => self.toggle_vis(ctx),
            Some(3) => {
                let v = self.cfg.last_full;
                self.set_view(ctx, v);
            }
            Some(4) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => {}
        }
        let mut menu: Option<u8> = None;
        resp.context_menu(|ui| {
            if ui.checkbox(&mut self.cfg.vis, "Visualiser").changed() {
                self.vis_named = None;
            }
            if self.cfg.vis {
                ui.menu_button("Style", |ui| self.vis_styles(ui));
            }
            let mut on = self.cfg.radio.on;
            if ui.checkbox(&mut on, "Internet radio").changed() {
                self.set_radio(ctx, on);
            }
            ui.separator();
            if docked {
                if ui.button("Settings").clicked() {
                    self.show_settings = true;
                    ui.close();
                }
                return;
            }
            if ui.button("Expand window").clicked() {
                menu = Some(3);
                ui.close();
            }
            if ui.button("Close").clicked() {
                menu = Some(4);
                ui.close();
            }
        });
        match menu {
            Some(3) => {
                let v = self.cfg.last_full;
                self.set_view(ctx, v);
            }
            Some(4) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => {}
        }
        if a > 0.0 && a < 1.0 {
            ctx.request_repaint();
        }
    }
}

impl App {
    /// For development. VIBES_DEMO=1 loads the demo library, VIBES_VIEW=3 starts in the library,
    /// VIBES_LIB_MODE picks its view, VIBES_SETLIST=1 opens the setlist. VIBES_SHOT=file.png saves a picture of the window after
    /// VIBES_SHOT_DELAY seconds (VIBES_SHOT_OPEN=1 opens the first album first), then quits.
    fn dev_hooks(&mut self, ctx: &egui::Context) {
        perf::frame_end();
        self.ipod_dev();
        let first = !ctx.data(|d| d.get_temp::<bool>(egui::Id::new("dev_started")).unwrap_or(false));
        if first {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("dev_started"), true));
            if std::env::var("VIBES_DEMO").is_ok() {
                self.start_demo(ctx);
            }
            if let Some(v) = std::env::var("VIBES_VIEW").ok().and_then(|s| s.parse().ok()) {
                self.set_view(ctx, v);
            }
            // VIBES_WIN=w,h: the window's size (after the view, which brings back its own size)
            if let Some((w, h)) = std::env::var("VIBES_WIN").ok().and_then(|s| s.split_once(',').and_then(|(w, h)| Some((w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?)))) {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(w, h)));
            }
            if let Some(m) = std::env::var("VIBES_LIB_MODE").ok().and_then(|s| s.parse().ok()) {
                self.cfg.lib_mode = m;
            }
            // VIBES_MIXES=1 opens the Playlists page, VIBES_MIXES=name one of its mixes
            if let Ok(m) = std::env::var("VIBES_MIXES") {
                let mut page = mixes::Page::default();
                if m != "1" {
                    page.open = Some((m, false));
                }
                self.mixes = Some(page);
            }
            if let Some(v) = std::env::var("VIBES_LIB_SORT").ok().and_then(|s| s.parse().ok()) {
                self.cfg.lib_sort = v;
            }
            if std::env::var("VIBES_TRAY").is_ok() {
                self.cfg.tray = true;
            }
            // VIBES_EQ=1 opens the equaliser
            if std::env::var("VIBES_EQ").is_ok() {
                self.eq_open = true;
            }
            if std::env::var("VIBES_LIB_DESC").is_ok() {
                self.cfg.lib_desc = true;
            }
            // VIBES_LIB_FMT=0..3 shows all or one format, VIBES_LIB_MIX=1 mixes them
        if let Some(v) = std::env::var("VIBES_LIB_FMT").ok().and_then(|s| s.parse().ok()) {
            self.cfg.lib_format = v;
        }
        if let Ok(v) = std::env::var("VIBES_LIB_MIX") {
            self.cfg.lib_mix = v == "1";
        }
        if let Ok(v) = std::env::var("VIBES_LIB_ROWS") {
                self.cfg.lib_rows = v == "1";
            }
            if let Some(z) = std::env::var("VIBES_ZOOM").ok().and_then(|v| v.parse::<f32>().ok()) {
                self.cfg.lib_zoom = z;
            }
            // VIBES_MOSAIC=1: the player shows the mosaic
            if std::env::var("VIBES_MOSAIC").is_ok() {
                self.cfg.mosaic = true;
            }
            // VIBES_EQ=1: the equaliser
            self.eq_open |= std::env::var("VIBES_EQ").is_ok();
            // VIBES_META_AUTO=n: albums with missing details are left alone, suggested, or filled
            // in (lookup::AUTO_MODES); it runs even while taking a screenshot
            if let Some(n) = std::env::var("VIBES_META_AUTO").ok().and_then(|v| v.parse::<u8>().ok()) {
                self.cfg.meta_auto = n.min(2);
            }
            self.lookup_fake();
            // VIBES_UNDO_LOOKUP=1: puts the first album that had online details used back as it was
            self.check_dev(ctx);
            // VIBES_TURN=degrees: the first album's case opened and turned that far (-90 shows its
            // spine), with a spine Vibes made if it has none
            if let Some(d) = std::env::var("VIBES_TURN").ok().and_then(|v| v.parse::<f32>().ok()) {
                if let Some(k) = self.albums.first().map(|a| a.key.clone()) {
                    self.cfg.case_format.insert(k.clone(), media::CD);
                    let g = self.cfg.case_gen.entry(k).or_insert([0, 0]);
                    if g[1] == 0 {
                        g[1] = 1;
                    }
                    self.lib.dev_turn = Some(d.to_radians());
                }
            }
            if std::env::var("VIBES_UNDO_LOOKUP").is_ok() {
                if let Some(ai) = (0..self.albums.len()).find(|&ai| lookup::has_undo(&self.albums[ai].key)) {
                    self.undo_lookup(ai);
                }
            }
            // VIBES_AUTO=n: the visualiser changes by itself (visual::EVERY)
            if let Some(n) = std::env::var("VIBES_AUTO").ok().and_then(|v| v.parse().ok()) {
                self.cfg.vis_auto = n;
            }
            // VIBES_VIS=n: the visualiser in its nth style (VIBES_VIS_FULL=1 on the whole screen)
            if let Some(n) = std::env::var("VIBES_VIS").ok().and_then(|v| v.parse().ok()) {
                (self.cfg.vis, self.cfg.vis_style) = (true, n);
                if std::env::var("VIBES_VIS_FULL").is_ok() {
                    self.set_vis_full(ctx, true);
                }
            }
            if let Ok(v) = std::env::var("VIBES_RADIO") {
                let vis = self.cfg.vis;
                self.dev_radio(ctx, &v);
                self.cfg.vis = vis;
            }
            // VIBES_PLAY_AT=n: play album n (muted), then browse to the first album: the view
            // should drift back to album n
            if let Some(n) = std::env::var("VIBES_PLAY_AT").ok().and_then(|v| v.parse::<usize>().ok()) {
                if let Some(&ai) = self.view.get(n) {
                    self.user_volume(0.0);
                    if let Some(m) = std::env::var("VIBES_SHUFFLE").ok().and_then(|v| v.parse().ok()) {
                        self.cfg.shuffle = m;
                    }
                    self.play_whole(ai);
                    self.cf_target = 0;
                    self.idle_since = ctx.input(|i| i.time);
                }
            }
            // VIBES_ART_SRC=picture opens the case artwork editor on the first album with it;
            // VIBES_ART_SAVE=1 also saves all three parts with the starting selection
            // VIBES_GEN=back,spine: made-up case art styles for every album
            if let Some((b, s)) = std::env::var("VIBES_GEN").ok().and_then(|v| v.split_once(',').map(|(b, s)| (b.parse().unwrap_or(0), s.parse().unwrap_or(0)))) {
                for a in &self.albums {
                    self.cfg.case_gen.insert(a.key.clone(), [b, s]);
                }
            }
            // VIBES_FIND=words: typed in the library's search box
            if let Ok(v) = std::env::var("VIBES_FIND") {
                self.lib.find = v;
            }
            // VIBES_BOOKLET=picture|picture: pages for the booklet of the first album in the library
            if let Ok(v) = std::env::var("VIBES_BOOKLET") {
                self.lib_prepare_pub();
                if let Some(&ai) = self.lib.order.first() {
                    let _ = self.add_booklet_pages(ai, &v.split('|').map(PathBuf::from).collect::<Vec<_>>());
                }
            }
            // VIBES_FMT=0,1,2: formats given to the albums in turn (CD, cassette, vinyl)
            if let Ok(v) = std::env::var("VIBES_FMT") {
                let f: Vec<u8> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                // given along the whole library, whatever it is set to show
                let (fmt, mix) = (self.cfg.lib_format, self.cfg.lib_mix);
                (self.cfg.lib_format, self.cfg.lib_mix) = (0, true);
                self.lib_prepare_pub();
                for (i, &ai) in self.lib.order.clone().iter().enumerate() {
                    if !f.is_empty() {
                        self.set_format(ai, f[i % f.len()]);
                    }
                }
                (self.cfg.lib_format, self.cfg.lib_mix) = (fmt, mix);
            }
            // VIBES_PLAYS=n: every song played about n times, some more, some less (and an hour per 10 plays)
            if let Some(n) = std::env::var("VIBES_PLAYS").ok().and_then(|s| s.parse::<u32>().ok()) {
                for (i, t) in self.tracks.iter().enumerate() {
                    let k = n * ((i * 7) % 5) as u32 / 2;
                    self.cfg.plays.insert(stats::path_key(&t.path), k);
                }
                self.cfg.played_secs = n as f64 * 360.0;
                self.cfg.listen_since = 1_700_000_000;
            }
            // VIBES_LOOKUP=album|artist: open the album details window for the album in front,
            // searching for that instead of its own name
            if let Some((name, artist)) = std::env::var("VIBES_LOOKUP").ok().and_then(|v| v.split_once('|').map(|(a, b)| (a.to_string(), b.to_string()))) {
                if !self.albums.is_empty() {
                    let ai = self.view.get(self.cf_target).copied().unwrap_or(0);
                    self.open_lookup_as(ctx, ai, name, artist);
                    if let Some(d) = self.lookup.dialog.as_mut().filter(|_| std::env::var("VIBES_LOOKUP_PICK").is_ok()) {
                        d.want = Some("*".into());
                    }
                }
            }
            // VIBES_SETTINGS=n: open Settings on its nth page
            if let Some(n) = std::env::var("VIBES_SETTINGS").ok().and_then(|s| s.parse::<usize>().ok()) {
                self.show_settings = true;
                self.settings_tab = n;
            }
            if let Ok(src) = std::env::var("VIBES_ART_SRC") {
                self.lib_dev_art(ctx, &src, std::env::var("VIBES_ART_SAVE").is_ok());
                // VIBES_ART_PLAIN=1: that album's back shows just the picture
                if std::env::var("VIBES_ART_PLAIN").is_ok() {
                    if let Some(&ai) = self.lib.order.first() {
                        let key = self.albums[ai].key.clone();
                        self.cfg.case_back_list.retain(|k| *k != key);
                    }
                }
            }
            // VIBES_EXPORT=file.zip (VIBES_EXPORT_SONGS=1 for the songs too);
            // VIBES_IMPORT=file.zip VIBES_IMPORT_DEST=folder
            if let Ok(f) = std::env::var("VIBES_EXPORT") {
                self.dev_export(PathBuf::from(f), std::env::var("VIBES_EXPORT_SONGS").is_ok());
            }
            if let (Ok(f), Ok(d)) = (std::env::var("VIBES_IMPORT"), std::env::var("VIBES_IMPORT_DEST")) {
                self.dev_import(PathBuf::from(f), PathBuf::from(d));
            }
            // VIBES_AGES=1: albums last heard a day, a week, 3 months, 6 months and a year ago in
            // turn, and every sixth never heard (still wrapped)
            if std::env::var("VIBES_AGES").is_ok() {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                for (i, a) in self.albums.iter().enumerate() {
                    if i % 6 == 5 {
                        self.cfg.heard.remove(&a.key);
                        for &t in &a.tracks {
                            self.cfg.plays.remove(&stats::path_key(&self.tracks[t].path));
                        }
                    } else {
                        let days = [1u64, 8, 95, 190, 400][i % 6 % 5];
                        self.cfg.heard.insert(a.key.clone(), now - days * 86_400);
                    }
                }
            }
            // VIBES_EDITOR=1: the tags and artwork dialog for the album in front (2: for its first song)
            if let Ok(v) = std::env::var("VIBES_EDITOR") {
                if let Some(&ai) = self.view.get(self.cf_target) {
                    self.open_editor(ctx, ai, None, v != "2");
                }
            }
            // VIBES_EXPLORER=folder: the library explorer, on that folder
            if let Ok(at) = std::env::var("VIBES_EXPLORER") {
                self.dev_explorer(ctx, &at);
            }
            if std::env::var("VIBES_SETLIST").is_ok() {
                // open the setlist, and give an empty one a few songs to look at
                self.cfg.setlist_open = true;
                if self.cfg.playlists.iter().all(|p| p.tracks.is_empty()) {
                    let songs: Vec<PathBuf> = self.albums.iter().take(2).flat_map(|a| a.tracks.iter().map(|&t| self.tracks[t].path.clone())).collect();
                    self.cfg.playlists = vec![shelf::Playlist { name: "Friday set".into(), tracks: songs }];
                }
            }
        }
        let pop_shot = std::env::var("VIBES_TRAY_POP").is_ok();
        if pop_shot && self.tray.is_some() && self.pop.at.is_none() && self.pop.closed_at == 0.0 && !self.albums.is_empty() {
            if !self.audio.has_track() {
                self.play_album(0, 0);
                self.audio.set_volume(0.0);
            }
            self.pop.at = Some(pos2(300.0, 40.0));
        }
        // VIBES_POS=x,y puts the window there; VIBES_SWITCH=view changes to that view 2 s later
        if let Some((x, y)) = std::env::var("VIBES_POS").ok().and_then(|s| s.split_once(',').and_then(|(x, y)| Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?)))) {
            if first {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(x, y)));
            }
        }
        if let Some(v) = std::env::var("VIBES_SWITCH").ok().and_then(|s| s.parse::<u8>().ok()) {
            let done = ctx.data(|d| d.get_temp::<bool>(egui::Id::new("dev_switch")).unwrap_or(false));
            if !done && ctx.input(|i| i.time) > 2.0 {
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("dev_switch"), true));
                self.set_view(ctx, v);
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        // VIBES_TIDY=choose|preview|apply|undo|split: once the library is read (see dev_tidy)
        if let Ok(what) = std::env::var("VIBES_TIDY") {
            let done = ctx.data(|d| d.get_temp::<bool>(egui::Id::new("dev_tidy")).unwrap_or(false));
            if !done && self.scan.is_none() && !self.tracks.is_empty() {
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("dev_tidy"), true));
                self.dev_tidy(ctx, &what);
            }
        }
        let Ok(path) = std::env::var("VIBES_SHOT") else { return };
        let now = ctx.input(|i| i.time);
        if pop_shot && self.pop.at.is_some() {
            // a separate window can't be photographed: draw a copy of the small player in the main one
            let full = Rect::from_min_size(pos2(10.0, 40.0), POP_SIZE);
            egui::Area::new(egui::Id::new("dev_pop")).fixed_pos(full.min).order(egui::Order::Foreground).show(ctx, |ui| {
                self.popup_ui(ui, full);
            });
        }
        let delay: f64 = std::env::var("VIBES_SHOT_DELAY").ok().and_then(|s| s.parse().ok()).unwrap_or(4.0);
        // VIBES_SHOT_OPEN = seconds before the picture to open the first album
        let lead: Option<f64> = std::env::var("VIBES_SHOT_OPEN").ok().and_then(|s| s.parse().ok());
        if let Some(lead) = lead.filter(|l| now > delay - l && self.lib.open.is_none() && self.cfg.view == 3) {
            if let Some(&ai) = self.lib.order.first() {
                let phi0 = if self.cfg.lib_mode != 0 { std::f32::consts::FRAC_PI_2 } else { 0.0 };
                let _ = lead;
                // VIBES_SHOT_ALBUM=n opens the nth album instead
                let ai = std::env::var("VIBES_SHOT_ALBUM").ok().and_then(|s| s.parse::<usize>().ok()).and_then(|n| self.lib.order.get(n).copied()).unwrap_or(ai);
                let mut o = shelf::Open::new(ai, Rect::from_min_size(pos2(40.0, 120.0), vec2(120.0, 110.0)), phi0);
                // VIBES_MEDIA=1: take out what is inside straight away
                if std::env::var("VIBES_MEDIA").is_ok() {
                    o.media_goal = true;
                    o.spin = std::f32::consts::PI;
                    o.goal = o.spin;
                }
                self.lib.open = Some(o);
            }
        }
        // VIBES_SHOT_PHI=a: hold the open case turned to angle a (3.14 front, 0 back), a little from above
        if let (Some(a), Some(o)) = (std::env::var("VIBES_SHOT_PHI").ok().and_then(|s| s.parse::<f32>().ok()), self.lib.open.as_mut()) {
            o.spin = a;
            o.goal = a;
            o.tilt = 0.12;
        }
        // VIBES_MEDIA_AT=x: hold the taking out at x (0..1); VIBES_FLIP=a: tapes and records turned by a
        if let (Some(x), Some(o)) = (std::env::var("VIBES_MEDIA_AT").ok().and_then(|s| s.parse::<f32>().ok()), self.lib.open.as_mut()) {
            o.t = 1.0;
            o.media = x;
            o.media_goal = true;
        }
        if let (Some(a), Some(o)) = (std::env::var("VIBES_FLIP").ok().and_then(|s| s.parse::<f32>().ok()), self.lib.open.as_mut()) {
            o.flip = vec![a; 8];
            o.flip_goal = vec![a; 8];
        }
        let asked = ctx.data(|d| d.get_temp::<bool>(egui::Id::new("dev_shot")).unwrap_or(false));
        if now > delay && !asked && (!pop_shot || self.pop.at.is_some()) {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("dev_shot"), true));
            // VIBES_SAY=1: what is queued and which curve is on, in words
            if std::env::var("VIBES_SAY").is_ok() {
                eprintln!("SAY shuffle {} at {}/{} pos {:.1} resume {:?} paused {} eq {:?} for {:?}", self.cfg.shuffle, self.qi, self.queue.len(), self.audio.pos(), self.resume, self.audio.is_paused(), self.eq.g, self.radio.eq_for.as_ref().map(|s| &s.name));
                for t in self.queue.iter().take(12) {
                    eprintln!("SAY   {} - {}", t.album, t.title);
                }
            }
            let ctx2 = ctx.clone();
            let shot = move |img: Arc<egui::ColorImage>| {
                let [w, h] = img.size();
                let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                    let _ = buf.save(&path);
                }
                ctx2.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                ctx2.request_repaint();
            };
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(shot)));
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        perf::frame_start();
        self.poll_open(ctx);
        // the window's size, once it has settled after a switch, so each view starts at its own
        if ctx.input(|i| i.time) - self.switched_at > 0.6 {
            self.settled_size = ctx.input(|i| i.viewport().inner_rect).map(|r| [r.width(), r.height()]).or(self.settled_size);
        } else {
            self.settled_size = None;
        }
        self.tick_sleep(ctx);
        if ctx.cumulative_pass_nr() == 1 && self.open_first.is_empty() && std::env::var("VIBES_WIN").is_err() {
            let own = match self.cfg.view {
                3 => Some(self.cfg.lib_size),
                0 | 1 => Some(self.cfg.normal_size),
                _ => None,
            };
            if let Some([w, h]) = own.filter(|s| s[0] >= 100.0 && s[1] >= 100.0) {
                resize_on_screen(ctx, vec2(w, h));
            }
        }
        self.poll_scan(ctx);
        self.watch_folders(ctx);
        self.poll_backup(ctx);
        self.poll_ipod(ctx);
        self.tick_tray(ctx);
        self.tick_keys(ctx);
        // here, not where things are drawn: the radio also tunes while the window is minimised
        self.radio_tick(ctx);
        self.poll_demo(ctx);
        self.poll_covers(ctx);
        self.poll_save();
        // songs are listened to for their tempo, key and form in the background, the playing one first
        self.analysis.poll();
        if let Some(t) = self.queue.get(self.qi).filter(|_| self.audio.has_track()) {
            self.analysis.ask(ctx, &[t]);
        }
        if std::mem::take(&mut self.balance_wanted) {
            self.balance_request(ctx);
        }
        self.balance_tick(ctx);
        self.listen_tick();
        self.lookup_tick(ctx);
        // song names read off back covers, wherever you are in the app
        self.poll_ocr(ctx);
        self.poll_art(ctx);
        // spines turned to read the same way
        self.poll_spine_check(ctx);
        self.poll_check();
        self.update_tick(ctx);
        if self.scan.is_some() {
            ctx.request_repaint_after(Duration::from_millis(300));
        }
        if self.audio.has_track() {
            if self.audio.finished() {

                // a song that stops well before its end didn't end: a read failed (music on a
                // network share). It goes on from there, unless it stops at the same place again.
                let len = self.queue.get(self.qi).map(|t| t.secs as f32).unwrap_or(0.0);
                let at = self.heard_pos;
                let again = self.cut_at.is_some_and(|c| at < c + 2.0);
                match self.queue.get(self.qi).map(|t| t.path.clone()) {
                    Some(path) if len > 20.0 && at > 0.5 && at < len - 6.0 && !again => {
                        eprintln!("{} stopped at {at:.1} s of {len:.0}: going on from there", path.display());
                        self.cut_at = Some(at);
                        if self.audio.play_file(&path).is_ok() {
                            self.audio.seek((at - 0.3).max(0.0));
                        } else {
                            self.on_track_end();
                        }
                    }
                    _ => self.on_track_end(),
                }
            } else {
                self.heard_pos = self.audio.pos();
            }
            if !self.audio.is_paused() {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        if self.audio.radio_on() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.tray_popup(&ctx);
        self.handle_keys(&ctx);
        self.handle_drops(&ctx);


        theme::note_scale(&ctx);
        self.update_tint(&ctx);
        let vis = self.vis_full || (self.cfg.vis && self.cfg.view != 3 && !self.show_settings);
        self.audio.eq.set_tap(vis || (self.eq_open && self.cfg.view != 2 && !self.show_settings));

        if self.vis_full {
            egui::CentralPanel::default().frame(egui::Frame::new()).show_inside(ui, |ui| self.vis_full_view(ui, &ctx));
            self.dev_hooks(&ctx);
            return;
        }

        // collapsed: only the cover, no title bar
        if self.cfg.view == 2 {
            egui::CentralPanel::default().frame(egui::Frame::new()).show_inside(ui, |ui| {
                self.mini_view(ui, &ctx);
            });
            self.dev_hooks(&ctx);
            return;
        }

        self.paint_ambient(ui, &ctx);

        // macOS draws its window buttons over the top of our content; keep that strip clear
        if MAC_INSET > 0.0 {
            egui::Panel::top("mac_titlebar").exact_size(MAC_INSET).frame(egui::Frame::new()).show_separator_line(false).show_inside(ui, |_| {});
        }

        // A small player window shows less: just the cover at the smallest, then the controls, the
        // top bar, the album's name and the song list come back one by one as it grows, fading in.
        let win = ui.max_rect().size();
        let fade_in = |at: f32, v: f32| ((v - at) / 40.0).clamp(0.0, 1.0);
        let player = self.cfg.view != 3;
        let busy = self.show_settings || self.eq_open;
        if player && !busy && (win.x < 260.0 || win.y < 250.0) {
            egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin::same(6))).show_inside(ui, |ui| {
                self.cover_view(ui, &ctx, true);
            });
            self.editor_window(&ctx);
            self.lookup_window(&ctx);
            self.dev_hooks(&ctx);
            return;
        }
        self.drift_back(&ctx);
        let controls_t = if player && !busy { fade_in(250.0, win.y) } else { 1.0 };
        let top_t = if busy { 1.0 } else if win.x < 322.0 { 0.0 } else { fade_in(330.0, win.y) };
        let cap_t = fade_in(380.0, win.y);
        let list_t = fade_in(450.0, win.y);

        egui::Panel::bottom("controls")
            .frame(glass_frame(20))
            .show_separator_line(false)
            .show_inside(ui, |ui| {
                ui.set_opacity(controls_t);
                self.controls(ui, &ctx);
            });

        if self.cfg.view == 3 {
            // a size saved before there was a minimum, or set some other way: grow to it
            // (not just after switching here: the window is still on its way to the library's size)
            let settled = ctx.input(|i| i.time) - self.switched_at > 1.0;
            if settled && (win.x < LIBRARY_MIN.x - 1.0 || win.y < LIBRARY_MIN.y - 1.0) && !ctx.input(|i| i.pointer.any_down()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(win.max(LIBRARY_MIN)));
            }
            if self.eq_open && win.y < 620.0 {
                // no room for both: the shelves come back when it closes
                egui::CentralPanel::default().frame(glass_frame(16).inner_margin(egui::Margin::symmetric(10, 8))).show_inside(ui, |ui| self.eq_panel(ui, &ctx));
                self.dev_hooks(&ctx);
                return;
            }
            if self.eq_open {
                egui::Panel::bottom("lib_eq")
                    .frame(glass_frame(16).inner_margin(egui::Margin::symmetric(10, 8)))
                    .show_separator_line(false)
                    .exact_size((win.y * 0.4).clamp(190.0, 270.0))
                    .show_inside(ui, |ui| self.eq_panel(ui, &ctx));
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 6)))
                .show_inside(ui, |ui| {
                    if !self.show_settings {
                        self.library_view(ui, &ctx);
                        return;
                    }
                    // options: a column as wide as a comfortable page, in the middle of the wide window
                    let full = ui.max_rect();
                    let w = full.width().min(640.0);
                    let r = Rect::from_min_size(pos2(full.center().x - w / 2.0, full.top()), vec2(w, full.height()));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                        glass_frame(18).show(ui, |ui| {
                            ui.set_min_size(ui.available_size());
                            self.settings_page(ui, &ctx);
                        });
                    });
                });
            self.editor_window(&ctx);
            self.lookup_window(&ctx);
            self.dev_hooks(&ctx);
            return;
        }

        // the graph needs the height in a small window; the list comes back when the equaliser closes
        let room = !self.eq_open || win.y > 480.0;
        if self.cfg.show_list && !self.show_settings && room && list_t > 0.0 {
            let f = glass_frame(16).inner_margin(egui::Margin::symmetric(8, 4));
            let (name, size) = if self.cfg.radio.on { ("stations", 150.0) } else { ("tracks", 130.0) };
            egui::Panel::bottom(name)
                .frame(f)
                .show_separator_line(false)
                .resizable(true)
                .default_size(size)
                .size_range(40.0..=600.0)
                .show_inside(ui, |ui| {
                    ui.set_opacity(list_t);
                    // or it shrinks round a list that is still empty, and stays that way
                    ui.set_min_height(ui.available_height());
                    if self.cfg.radio.on { self.station_list(ui, &ctx) } else { self.track_list(ui, &ctx) }
                });
        }
        let central = if self.show_settings {
            glass_frame(18)
        } else {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 6))
        };
        egui::CentralPanel::default().frame(central).show_inside(ui, |ui| {
            if self.show_settings {
                self.settings_page(ui, &ctx);
                return;
            }
            if top_t > 0.0 {
                ui.scope(|ui| {
                    ui.set_opacity(top_t);
                    self.top_bar(ui);
                });
            }
            if self.eq_open {
                glass_frame(16)
                    .inner_margin(egui::Margin::symmetric(8, 8))
                    .outer_margin(egui::Margin::ZERO)
                    .show(ui, |ui| self.eq_panel(ui, &ctx));
                return;
            }
            // the radio has its station's name on it
            let cap_t = if self.cfg.radio.on { 0.0 } else { cap_t };
            let cap_h = if cap_t > 0.0 { 43.0 } else { 0.0 };
            let h = (ui.available_height() - cap_h).max(40.0);
            ui.allocate_ui(vec2(ui.available_width(), h), |ui| {
                if self.cfg.vis {
                    self.vis_view(ui, &ctx);
                } else if self.cfg.radio.on {
                    self.radio_view(ui, &ctx);
                } else if self.cfg.mosaic {
                    self.mosaic(ui, &ctx);
                } else {
                    self.coverflow(ui, &ctx);
                }
            });
            if cap_t > 0.0 {
                ui.scope(|ui| {
                    ui.set_opacity(cap_t);
                    self.album_caption(ui);
                });
            }
        });

        self.editor_window(&ctx);
        self.lookup_window(&ctx);
        self.dev_hooks(&ctx);
    }

    /// For trying things out: VIBES_DRAG=x0,y0,x1,y1,t presses at the first point t seconds in,
    /// drags to the second over half a second and lets go.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // VIBES_KEY=t,Delete;t,Ctrl+Z presses those keys t seconds in, VIBES_CLICK=t,x,y;t,x,y clicks there
        let due = |id: egui::Id, t: f64| {
            let now = raw.time.unwrap_or(0.0);
            if now < t + 1.0 {
                _ctx.request_repaint();
            }
            now >= t && !_ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or(id, false), true))
        };
        let mut made = vec![];
        for (i, k) in std::env::var("VIBES_KEY").unwrap_or_default().split(';').enumerate() {
            let Some((t, name)) = k.split_once(',') else { continue };
            if due(egui::Id::new(("dev_key", i)), t.parse().unwrap_or(0.0)) {
                let (name, modifiers) = name.strip_prefix("Ctrl+").map_or((name, egui::Modifiers::NONE), |n| (n, egui::Modifiers { ctrl: true, command: true, ..Default::default() }));
                if let Some(key) = egui::Key::from_name(name) {
                    made.push(egui::Event::ModifiersChanged(modifiers));
                    made.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
                }
            }
        }
        for (i, c) in std::env::var("VIBES_CLICK").unwrap_or_default().split(';').enumerate() {
            let n: Vec<f32> = c.split(',').filter_map(|s| s.trim().parse().ok()).collect();
            let &[t, x, y] = &n[..] else { continue };
            let pos = pos2(x, y);
            for (step, after) in [0.0, 0.15, 0.25].into_iter().enumerate() {
                if due(egui::Id::new(("dev_click", i, step)), t as f64 + after) {
                    made.push(if step == 0 { egui::Event::PointerMoved(pos) } else { egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: step == 1, modifiers: egui::Modifiers::NONE } });
                }
            }
        }
        // VIBES_SCROLL=t,secs,x,y: from t seconds in, scrolls down steadily for secs seconds at x,y
        let n: Vec<f32> = std::env::var("VIBES_SCROLL").unwrap_or_default().split(',').filter_map(|s| s.trim().parse().ok()).collect();
        if let (Some(time), &[t, secs, x, y]) = (raw.time, &n[..]) {
            let since = time as f32 - t;
            if (0.0..secs).contains(&since) {
                raw.events.push(egui::Event::PointerMoved(pos2(x, y)));
                raw.events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -14.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: egui::Modifiers::NONE });
            }
            if since < secs + 1.0 {
                _ctx.request_repaint();
            }
        }
        raw.events.extend(made);
        let Some(v) = std::env::var("VIBES_DRAG").ok() else { return };
        let n: Vec<f32> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
        let (Some(time), &[x0, y0, x1, y1, t]) = (raw.time, &n[..]) else { return };
        let k = ((time as f32 - t) / 0.5).clamp(0.0, 1.0);
        let at = pos2(x0 + (x1 - x0) * k, y0 + (y1 - y0) * k);
        let modifiers = egui::Modifiers::default();
        let since = time as f32 - t;
        if (-0.3..1.4).contains(&since) {
            raw.events.push(egui::Event::PointerMoved(at));
        }
        // 0 not yet, 1 pressed, 2 let go
        let id = egui::Id::new("dev_drag");
        let state = _ctx.data(|d| d.get_temp::<u8>(id).unwrap_or(0));
        if state == 0 && since >= 0.0 {
            raw.events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers });
            _ctx.data_mut(|d| d.insert_temp(id, 1u8));
        }
        // staying in one place makes it a click
        if state == 1 && since >= if (x0, y0) == (x1, y1) { 0.1 } else { 1.0 } {
            raw.events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers });
            _ctx.data_mut(|d| d.insert_temp(id, 2u8));
        }
        if since < 1.5 {
            _ctx.request_repaint();
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.cfg.last_album = self.current_album_key().unwrap_or_default();
        self.cfg.resume = self.queue.get(self.qi).and_then(|t| {
            let at = if self.audio.has_track() { Some(self.audio.pos()) } else { self.resume };
            Some((t.path.clone(), at?))
        });
        if let Some(s) = self.settled_size.filter(|s| s[0] >= 100.0 && s[1] >= 100.0) {
            match self.cfg.view {
                2 => self.cfg.mini_size = [s[0].min(s[1]); 2],
                3 => self.cfg.lib_size = s,
                _ => self.cfg.normal_size = s,
            }
        }
        // started small for a song from Explorer: next time opens as it was before
        let view = self.cfg.view;
        if let (2, Some(v)) = (view, self.opened_small) {
            self.cfg.view = v;
        }
        eframe::set_value(storage, "cfg", &self.cfg);
        self.cfg.view = view;
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.analysis.close();
        self.radio_close();
    }

    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
}

/// Whether to ask the graphics driver for smooth edges. One that can't do it stops the app before
/// its window is there, so a note is left until the first picture is drawn: found again at the
/// next start, this version goes without.
fn smooth_start() -> bool {
    let Some(f) = smooth_note() else { return false };
    if std::fs::read_to_string(&f).is_ok_and(|v| v == env!("CARGO_PKG_VERSION")) {
        return false;
    }
    let _ = f.parent().map(std::fs::create_dir_all);
    std::fs::write(&f, env!("CARGO_PKG_VERSION")).is_ok()
}

fn smooth_note() -> Option<PathBuf> {
    data::data_dir().map(|d| d.join("starting.txt"))
}

fn main() -> eframe::Result {
    // a song opened from Explorer while Vibes is open: that copy plays it
    #[cfg(target_os = "macos")]
    open_with::mac::listen();
    if open_with::hand_over(&open_with::songs_in_args()) {
        return Ok(());
    }
    let portable = portable_dir();
    if portable.is_none() {
        win::mark_running();
    }
    let viewport = egui::ViewportBuilder::default()
        .with_title("Vibes")
        .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default())
        .with_transparent(true)
        .with_inner_size([345.0, 525.0])
        .with_min_inner_size([PLAYER_MIN.x, PLAYER_MIN.y]);
    // macOS: let the backdrop run under a see-through title bar, like most Mac apps
    #[cfg(target_os = "macos")]
    let viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    let opts = eframe::NativeOptions {
        // smooth edges on everything drawn at an angle
        multisampling: if smooth_start() { 4 } else { 0 },
        // settings live in the data folder, wherever that was put
        persistence_path: data::data_dir().map(|d| d.join("app.ron")),
        viewport,
        persist_window: true,
        ..Default::default()
    };
    eframe::run_native(&app_name(), opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}


#[cfg(test)]
mod tests {
    use super::*;

    fn solid(c: Color32, side: usize) -> egui::ColorImage {
        egui::ColorImage::new([side, side], vec![c; side * side])
    }

    #[test]
    fn a_case_colour_comes_from_front_and_back() {
        let grey = solid(Color32::from_gray(120), 40);
        let blue = solid(Color32::from_rgb(30, 60, 220), 40);
        let red = solid(Color32::from_rgb(220, 40, 30), 300);
        // a grey front leaves the back's colour
        let c = dominant_color_of(&[&grey, &blue]);
        assert!(c.b() > c.r() && c.b() > c.g(), "{c:?}");
        // a front alone, as before
        let c = dominant_color_of(&[&red]);
        assert!(c.r() > c.b(), "{c:?}");
        // half red, half blue on the back, red front: red, though the back is the smaller picture
        let mut half = solid(Color32::from_rgb(220, 40, 30), 40);
        for p in half.pixels_mut().iter_mut().skip(800) {
            *p = Color32::from_rgb(30, 60, 220);
        }
        let c = dominant_color_of(&[&red, &half]);
        assert!(c.r() > c.b(), "{c:?}");
        // nothing colourful anywhere: the plain grey
        assert_eq!(dominant_color_of(&[&grey, &grey]), Color32::from_gray(112));
    }
}