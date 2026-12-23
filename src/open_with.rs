//! Songs opened from Windows Explorer ("Open with", or a double-click once Vibes is the player
//! for them) arrive as files on the command line. With Vibes already open, the new copy hands
//! them to it through a small folder and closes, so there is only ever one player.

use crate::*;
use std::path::Path;

/// The music files given on the command line.
pub fn songs_in_args() -> Vec<PathBuf> {
    std::env::args().skip(1).map(PathBuf::from).filter(|p| p.is_file() && library::is_audio(p)).collect()
}

/// Where songs for the running copy are left: beside its settings, on this computer.
fn inbox() -> Option<PathBuf> {
    eframe::storage_dir(&app_name()).map(|d| d.join("Open"))
}

/// With another copy of Vibes running, leaves `songs` for it and says true: this copy can close.
pub fn hand_over(songs: &[PathBuf]) -> bool {
    if win::first_of(&format!("VibesOpen-{}", app_name())) || songs.is_empty() {
        return false;
    }
    let Some(dir) = inbox() else { return false };
    let _ = std::fs::create_dir_all(&dir);
    let text: String = songs.iter().map(|p| format!("{}\n", p.display())).collect();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    // whole or not at all: the running copy never reads half a list
    if data::write_safely(&dir.join(format!("{}-{nanos}.txt", std::process::id())), text.as_bytes()).is_err() {
        return false;
    }
    win::let_others_come_forward();
    true
}

/// Songs other copies left for this one, oldest first; the lists are taken away.
pub fn take_inbox() -> Vec<PathBuf> {
    let Some(dir) = inbox() else { return vec![] };
    let Ok(rd) = std::fs::read_dir(&dir) else { return vec![] };
    let mut lists: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "txt") && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
    lists.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().split_once('-').map(|(_, t)| t.to_string()).unwrap_or_default()));
    let mut out = vec![];
    for l in lists {
        if let Ok(s) = std::fs::read_to_string(&l) {
            out.extend(s.lines().filter(|x| !x.trim().is_empty()).map(PathBuf::from));
        }
        let _ = std::fs::remove_file(&l);
    }
    out
}

impl App {
    /// Plays songs opened from Explorer: one from the library plays on through its album, others
    /// play by themselves, one after another.
    pub(super) fn open_songs(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let same = |a: &Path, b: &Path| a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase();
        let tracks: Vec<Track> = paths.iter().map(|p| self.tracks.iter().find(|t| same(&t.path, p)).cloned().unwrap_or_else(|| library::read_track(p))).collect();
        let known = tracks.len() == 1 && self.tracks.iter().any(|t| same(&t.path, &tracks[0].path));
        if known {
            self.queue_from(&tracks[0]);
        } else {
            (self.queue, self.qi) = (tracks, 0);
        }
        if std::env::var("VIBES_SHOT").is_ok() {
            eprintln!("opened {:?}, playing {:?} of {}", paths, self.queue.get(self.qi).map(|t| &t.path), self.queue.len());
        }
        self.play_current();
        // come forward, from the tray or the taskbar
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Every half second: songs handed over by another copy of Vibes.
    pub(super) fn poll_open(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if now < self.open_check {
            return;
        }
        self.open_check = now + 0.5;
        ctx.request_repaint_after(Duration::from_millis(500));
        // started for a song from Explorer: in the mini player (an open Vibes stays as it is)
        if !self.open_first.is_empty() && self.cfg.view != 2 {
            self.opened_small = Some(self.cfg.view);
            self.set_view(ctx, 2);
        }
        let mut songs = std::mem::take(&mut self.open_first);
        songs.extend(take_inbox());
        self.open_songs(ctx, songs);
    }
}