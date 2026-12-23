//! The file check: every song is decoded from start to end, without sound, to find files that
//! are damaged: ones that stop or skip part way, crackle with broken pieces, or were cut short
//! when copied. Nothing is changed; what was found is kept, so only new or changed files are
//! checked next time.

use crate::{data, theme, App};
use eframe::egui::{self, Color32, Ui};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// How a file came out.
pub const FINE: u8 = 0;
/// a broken piece or two: may click once, perhaps nothing you'd hear
pub const DOUBTFUL: u8 = 1;
pub const DAMAGED: u8 = 2;

/// Helpers reading files side by side (a network share is slow to answer, not to send).
const WORKERS: usize = 3;

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
pub struct Checked {
    /// the file as it was when checked: a changed file is checked again
    pub mtime: u64,
    pub size: u64,
    pub state: u8,
    /// what is wrong, in words
    pub problems: Vec<String>,
}

struct Run {
    rx: Receiver<(PathBuf, Checked)>,
    stop: Arc<AtomicBool>,
    total: usize,
    done: usize,
    started: Instant,
    unsaved: usize,
}

#[derive(Default)]
pub struct FileCheck {
    /// path -> what the check found
    results: HashMap<PathBuf, Checked>,
    loaded: bool,
    run: Option<Run>,
    /// the albums opened in the list
    open: std::collections::HashSet<String>,
}

fn store() -> Option<PathBuf> {
    data::data_dir().map(|d| d.join("File check.json"))
}

fn mmss(s: f64) -> String {
    let s = s.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Decodes a whole file and says what is wrong with it.
pub fn check_file(path: &Path) -> (u8, Vec<String>) {
    let damaged = |m: String| (DAMAGED, vec![m]);
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) => return damaged(format!("Can't be opened: {e}")),
    };
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = match symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()) {
        Ok(p) => p,
        Err(Error::IoError(_)) => return damaged("Can't be read: the file is cut short or broken".into()),
        Err(_) => return damaged("Not readable as music: the file is broken, or not the kind of file its name says".into()),
    };
    let mut format = probed.format;
    let Some(track) = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL) else {
        // Dolby Digital (Plus), which Vibes decodes itself
        return check_dolby(path).unwrap_or_else(|| damaged("No sound Vibes can play in it".into()));
    };
    let (tid, params) = (track.id, track.codec_params.clone());
    let rate = params.sample_rate.unwrap_or(44_100).max(1) as f64;
    let expected = params.n_frames.map(|n| n as f64 / rate);
    let mut decoder = match symphonia::default::get_codecs().make(&params, &DecoderOptions { verify: true }) {
        Ok(d) => d,
        Err(e) => return damaged(format!("Can't be decoded: {e}")),
    };
    let (mut frames, mut err_at) = (0u64, Vec::<f64>::new());
    let mut stopped = None::<String>;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(Error::ResetRequired) => break,
            Err(e) => {
                stopped = Some(e.to_string());
                break;
            }
        };
        if packet.track_id() != tid {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => frames += buf.frames() as u64,
            Err(Error::DecodeError(e)) => {
                err_at.push(frames as f64 / rate);
                if std::env::var("VIBES_CHECK_LOG").is_ok() {
                    eprintln!("  broken at {:.2}s (packet at {}): {e}", frames as f64 / rate, packet.ts);
                }
            }
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => {
                stopped = Some(e.to_string());
                break;
            }
        }
    }
    let played = frames as f64 / rate;
    let mut state = FINE;
    let mut problems = vec![];
    if frames == 0 {
        return damaged("No sound could be played from it".into());
    }
    if stopped.is_some() {
        // the decoder's own words ("coupling channel element") say nothing to you: a song that
        // breaks off is the same to hear, whatever broke
        state = DAMAGED;
        let of = expected.map(|w| format!(" of {}", mmss(w))).unwrap_or_default();
        problems.push(format!("Stops at {}{of}: the file is broken there", mmss(played)));
    }
    if let (Some(want), None) = (expected, &stopped) {
        // cut short when copied, or a piece of it lost
        if want - played > (want * 0.01).max(2.0) {
            state = DAMAGED;
            problems.push(format!("Plays {} of the {} it should", mmss(played), mmss(want)));
        }
    }
    // a few frames lost right at the start or end are what cutting a song out of a longer
    // recording leaves (an mp3's frames lean on the one before): a moment of silence at most,
    // not damage. What counts is what breaks inside the song.
    let inside: Vec<f64> = err_at.iter().copied().filter(|&t| t >= 2.0 && t <= played - 2.0).collect();
    let edge = err_at.len() - inside.len();
    let (errors, first_err) = (inside.len() as u32, inside.first().copied());
    if edge > 120 {
        state = state.max(DOUBTFUL);
        problems.push(format!("{edge} broken pieces at its very start or end: a second or two may be missing there"));
    }
    if errors > 0 {
        let at = mmss(first_err.unwrap_or(0.0));
        if errors >= 3 {
            state = DAMAGED;
            problems.push(format!("{errors} broken pieces, the first at {at}: it will skip or crackle there"));
        } else {
            state = state.max(DOUBTFUL);
            problems.push(format!("{} broken piece{} at {at}: may click there", errors, if errors == 1 { "" } else { "s" }));
        }
    }
    // a FLAC file knows what its sound should add up to
    if decoder.finalize().verify_ok == Some(false) {
        state = DAMAGED;
        problems.push("Its sound doesn't match the checksum stored in the file: it has changed since it was made".into());
    }
    (state, problems)
}

/// A Dolby file, decoded frame by frame with Vibes's own decoder. None if it isn't one.
fn check_dolby(path: &Path) -> Option<(u8, Vec<String>)> {
    let (frames, bad, first, _) = crate::dolby::DolbySource::check(path).ok()?;
    let at = mmss(first.unwrap_or(0.0));
    Some(match bad {
        0 => (FINE, vec![]),
        b if b >= 3 || b * 20 >= frames => (DAMAGED, vec![format!("{b} broken pieces, the first at {at}: it will skip or go quiet there")]),
        b => (DOUBTFUL, vec![format!("{b} broken piece{} at {at}: may click there", if b == 1 { "" } else { "s" })]),
    })
}

impl FileCheck {
    fn load(&mut self) {
        if !self.loaded {
            self.loaded = true;
            self.results = store().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        }
    }

    /// Written in the background: the data folder may be on the network.
    fn save(&self) {
        let Some(p) = store() else { return };
        let results = self.results.clone();
        static LATEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let me = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
        std::thread::spawn(move || {
            // one at a time, and a newer list waiting makes this one needless
            static ONE: Mutex<()> = Mutex::new(());
            let _one = ONE.lock();
            if LATEST.load(Ordering::SeqCst) != me {
                return;
            }
            if let Ok(b) = serde_json::to_vec(&results) {
                if let Some(d) = p.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let _ = data::write_safely(&p, &b);
            }
        });
    }

}

impl App {
    /// Songs not checked yet, or changed since; with `all`, every song.
    fn to_check(&self, all: bool) -> Vec<(PathBuf, u64, u64)> {
        let r = &self.check.results;
        self.tracks
            .iter()
            .filter(|t| all || r.get(&t.path).is_none_or(|c| c.mtime != t.mtime || c.size != t.size))
            .map(|t| (t.path.clone(), t.mtime, t.size))
            .collect()
    }

    fn start_check(&mut self, ctx: &egui::Context, files: Vec<(PathBuf, u64, u64)>) {
        if self.check.run.is_some() || files.is_empty() {
            return;
        }
        let total = files.len();
        let queue = Arc::new(Mutex::new(files.into_iter().rev().collect::<Vec<_>>()));
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        for n in 0..WORKERS {
            let (q, s, tx, c) = (queue.clone(), stop.clone(), tx.clone(), ctx.clone());
            let _ = std::thread::Builder::new().name(format!("file check {n}")).spawn(move || {
                while !s.load(Ordering::Relaxed) {
                    let Some((path, mtime, size)) = q.lock().ok().and_then(|mut q| q.pop()) else { break };
                    let (state, problems) = check_file(&path);
                    if tx.send((path, Checked { mtime, size, state, problems })).is_err() {
                        break;
                    }
                    c.request_repaint();
                }
            });
        }
        self.check.run = Some(Run { rx, stop, total, done: 0, started: Instant::now(), unsaved: 0 });
    }

    /// Takes in what the helpers found; called every frame, wherever you are.
    pub(super) fn poll_check(&mut self) {
        let Some(run) = self.check.run.as_mut() else { return };
        let mut finished = false;
        loop {
            match run.rx.try_recv() {
                Ok((path, c)) => {
                    run.done += 1;
                    run.unsaved += 1;
                    self.check.results.insert(path, c);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }
        let save = finished || run.unsaved >= 50;
        if save {
            run.unsaved = 0;
        }
        if finished {
            let (done, total) = (run.done, run.total);
            self.check.run = None;
            let bad = self.check_albums().iter().filter(|(_, n, _)| *n > 0).count();
            self.status = match (done < total, bad) {
                (true, _) => format!("File check stopped after {done} of {total} songs"),
                (false, 0) => format!("File check done: all {total} songs played through fine"),
                (false, n) => format!("File check done: {n} album{} with damaged songs (Settings, File check)", if n == 1 { "" } else { "s" }),
            };
        }
        if save {
            self.check.save();
        }
    }

    /// The file check's progress in words, while it runs.
    pub(super) fn check_busy_line(&self) -> Option<String> {
        let r = self.check.run.as_ref()?;
        Some(format!("Checking files for damage: {} of {} songs (Settings, File check)", r.done, r.total))
    }

    /// Albums with problems: (album, songs damaged, songs doubtful), the worst first.
    fn check_albums(&self) -> Vec<(usize, usize, usize)> {
        let mut out: Vec<(usize, usize, usize)> = self
            .albums
            .iter()
            .enumerate()
            .filter_map(|(ai, a)| {
                let state = |ti: &usize| self.check.results.get(&self.tracks[*ti].path).map_or(FINE, |c| c.state);
                let bad = a.tracks.iter().filter(|t| state(t) == DAMAGED).count();
                let maybe = a.tracks.iter().filter(|t| state(t) == DOUBTFUL).count();
                (bad + maybe > 0).then_some((ai, bad, maybe))
            })
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then_with(|| self.albums[a.0].name.to_lowercase().cmp(&self.albums[b.0].name.to_lowercase())));
        out
    }

    /// VIBES_FILE_CHECK=1: starts the check (with its results opened), for trying it out.
    pub(super) fn check_dev(&mut self, ctx: &egui::Context) {
        if std::env::var("VIBES_FILE_CHECK").is_ok() {
            self.check.load();
            let files = self.to_check(true);
            self.start_check(ctx, files);
            self.check.open = self.albums.iter().map(|a| a.key.clone()).collect();
        }
    }

    pub(super) fn check_page(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.check.load();
        let dim = Color32::from_gray(160);
        ui.label(egui::RichText::new("Plays every song from start to end, without sound, to find damaged files: songs that stop or skip part way, crackle, or were cut short when copied. Nothing is changed.").color(dim));
        ui.add_space(8.0);
        let total = self.tracks.len();
        let checked = self.tracks.iter().filter(|t| self.check.results.get(&t.path).is_some_and(|c| c.mtime == t.mtime && c.size == t.size)).count();
        if let Some(run) = &self.check.run {
            let (done, all) = (run.done, run.total);
            let frac = done as f32 / all.max(1) as f32;
            let left = if done >= 5 {
                let per = run.started.elapsed().as_secs_f64() / done as f64;
                let mins = (per * (all - done) as f64 / 60.0).ceil() as u64;
                if mins >= 90 { format!(", about {} hours left", (mins + 30) / 60) } else { format!(", about {mins} min left") }
            } else {
                String::new()
            };
            ui.add(egui::ProgressBar::new(frac).text(format!("{done} of {all} songs{left}")));
            ui.add_space(4.0);
            if ui.button("Stop").on_hover_text("What was checked so far is kept: Check carries on from there").clicked() {
                run.stop.store(true, Ordering::Relaxed);
            }
            ui.label(egui::RichText::new("It carries on while you use Vibes, and songs play as usual.").size(theme::ts(12.0)).color(dim));
        } else {
            let new = total - checked;
            ui.horizontal(|ui| {
                let label = if checked == 0 { format!("Check all {total} songs") } else if new > 0 { format!("Check {new} new or changed songs") } else { "All songs are checked".into() };
                if ui.add_enabled(new > 0, egui::Button::new(label)).clicked() {
                    let files = self.to_check(false);
                    self.start_check(ctx, files);
                }
                if checked > 0 && ui.button("Check everything again").clicked() {
                    let files = self.to_check(true);
                    self.start_check(ctx, files);
                }
            });
            if checked == 0 {
                ui.label(egui::RichText::new("On a network folder this takes a while: it reads every file whole.").size(theme::ts(12.0)).color(dim));
            }
        }
        ui.add_space(10.0);
        let albums = self.check_albums();
        if checked > 0 {
            let bad: usize = albums.iter().map(|a| a.1).sum();
            let maybe: usize = albums.iter().map(|a| a.2).sum();
            let line = match (bad, maybe) {
                (0, 0) => format!("{checked} songs checked: all play through fine."),
                _ => format!("{checked} songs checked: {bad} damaged, {maybe} with a small fault, in {} album{}.", albums.len(), if albums.len() == 1 { "" } else { "s" }),
            };
            ui.label(egui::RichText::new(line).strong());
            if !albums.is_empty() {
                ui.label(egui::RichText::new("Replace these with good copies (from the CD, or a backup made before they broke), then check again.").size(theme::ts(12.0)).color(dim));
            }
            ui.add_space(6.0);
        }
        let mut reveal = None;
        let mut recheck = None;
        egui::ScrollArea::vertical().id_salt("file_check_list").auto_shrink([false, false]).show(ui, |ui| {
            for &(ai, bad, maybe) in &albums {
                let a = &self.albums[ai];
                let open = self.check.open.contains(&a.key);
                let (col, what) = if bad > 0 { (Color32::from_rgb(235, 110, 100), format!("{bad} damaged")) } else { (Color32::from_rgb(225, 190, 100), format!("{maybe} with a small fault")) };
                let more = if bad > 0 && maybe > 0 { format!(", {maybe} with a small fault") } else { String::new() };
                let head = ui.horizontal(|ui| {
                    // a small arrow, drawn: the font has none
                    let (ar, _) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::hover());
                    let c = ar.center();
                    let pts = if open { vec![c + egui::vec2(-4.0, -2.0), c + egui::vec2(4.0, -2.0), c + egui::vec2(0.0, 3.0)] } else { vec![c + egui::vec2(-2.0, -4.0), c + egui::vec2(3.0, 0.0), c + egui::vec2(-2.0, 4.0)] };
                    ui.painter().add(egui::Shape::convex_polygon(pts, Color32::from_gray(200), egui::Stroke::NONE));
                    let r = ui.add(egui::Label::new(egui::RichText::new(&a.name).strong()).sense(egui::Sense::click()));
                    ui.label(egui::RichText::new(format!("{}  ·  {what}{more} of {} songs", a.artist, a.tracks.len())).color(col));
                    r
                });
                if head.inner.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    if open {
                        self.check.open.remove(&a.key);
                    } else {
                        self.check.open.insert(a.key.clone());
                    }
                }
                if open {
                    ui.indent(("fc", ai), |ui| {
                        for &ti in &a.tracks {
                            let t = &self.tracks[ti];
                            let Some(c) = self.check.results.get(&t.path).filter(|c| c.state != FINE) else { continue };
                            let col = if c.state == DAMAGED { Color32::from_rgb(235, 110, 100) } else { Color32::from_rgb(225, 190, 100) };
                            let name = if t.title.is_empty() { t.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default() } else { t.title.clone() };
                            let num = if t.track > 0 { format!("{:02}  ", t.track) } else { String::new() };
                            ui.label(egui::RichText::new(format!("{num}{name}")).color(Color32::from_gray(230)));
                            for p in &c.problems {
                                ui.label(egui::RichText::new(format!("      {p}")).size(theme::ts(12.0)).color(col));
                            }
                        }
                        ui.horizontal(|ui| {
                            if ui.small_button("Show the files").on_hover_text("Opens the album's folder").clicked() {
                                reveal = a.tracks.first().and_then(|&t| self.tracks[t].path.parent().map(|p| p.to_path_buf()));
                            }
                            if self.check.run.is_none() && ui.small_button("Check again").on_hover_text("After replacing its files").clicked() {
                                recheck = Some(ai);
                            }
                        });
                        ui.add_space(6.0);
                    });
                }
            }
        });
        if let Some(p) = reveal {
            crate::explorer::reveal(&p);
        }
        if let Some(ai) = recheck {
            let files = self.albums[ai].tracks.iter().map(|&t| (self.tracks[t].path.clone(), self.tracks[t].mtime, self.tracks[t].size)).collect();
            self.start_check(ctx, files);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WAV of `secs` of a tone.
    fn wav(path: &Path, secs: u32) {
        let rate = 8000u32;
        let n = rate * secs;
        let mut b = vec![];
        b.extend(b"RIFF");
        b.extend((36 + 2 * n).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(rate.to_le_bytes());
        b.extend((rate * 2).to_le_bytes());
        b.extend(2u16.to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend((2 * n).to_le_bytes());
        for i in 0..n {
            b.extend((((i as f32 * 0.05).sin() * 8000.0) as i16).to_le_bytes());
        }
        std::fs::write(path, b).unwrap();
    }

    /// VIBES_CHECK_DIR=folder: what the check says of each file in it.
    #[test]
    #[ignore]
    fn check_a_folder() {
        let Ok(dir) = std::env::var("VIBES_CHECK_DIR") else { return };
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
        files.sort();
        for f in files {
            let t = Instant::now();
            let (state, problems) = check_file(&f);
            println!("{} -> {state} {problems:?} ({:.1}s)", f.file_name().unwrap().to_string_lossy(), t.elapsed().as_secs_f32());
        }
    }

    /// VIBES_CHECK_LIST=file of paths, VIBES_CHECK_OUT=file: the check of each, as lines of
    /// state, path and problems, three files at a time.
    #[test]
    #[ignore]
    fn check_a_list() {
        let (Ok(list), Ok(out)) = (std::env::var("VIBES_CHECK_LIST"), std::env::var("VIBES_CHECK_OUT")) else { return };
        let paths: Vec<PathBuf> = std::fs::read_to_string(list).unwrap().lines().map(|l| PathBuf::from(l.trim_start_matches('\u{feff}').trim())).filter(|p| !p.as_os_str().is_empty()).collect();
        let q = Mutex::new(paths);
        let out = Mutex::new(std::fs::File::create(out).unwrap());
        std::thread::scope(|s| {
            for _ in 0..WORKERS {
                s.spawn(|| loop {
                    let Some(p) = q.lock().unwrap().pop() else { break };
                    let (state, problems) = check_file(&p);
                    use std::io::Write;
                    let _ = writeln!(out.lock().unwrap(), "{state}\t{}\t{}", p.display(), problems.join(" | "));
                });
            }
        });
    }

    #[test]
    fn finds_files_cut_short() {
        let dir = std::env::temp_dir().join(format!("vibes-check-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.wav");
        wav(&good, 10);
        assert_eq!(check_file(&good).0, FINE, "{:?}", check_file(&good).1);
        // the same file with its last half lost, as a copy that broke off
        let cut = dir.join("cut.wav");
        let bytes = std::fs::read(&good).unwrap();
        std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
        let (state, problems) = check_file(&cut);
        assert_eq!(state, DAMAGED, "{problems:?}");
        assert!(problems[0].starts_with("Plays 0:05 of the 0:10"), "{problems:?}");
        // not music at all
        let junk = dir.join("junk.mp3");
        std::fs::write(&junk, vec![0u8; 5000]).unwrap();
        assert_eq!(check_file(&junk).0, DAMAGED);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
