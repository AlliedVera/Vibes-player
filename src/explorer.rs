//! The library explorer: the music folders as they are on disk, with the songs Vibes found in
//! them. From here the folders are tidied up (each album in a folder named after it, each song
//! named after itself), and an album kept as one file with a CUE sheet is split into songs.

use super::*;
use crate::tidy;
use std::collections::HashSet;
use std::path::Path;

pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub dir: bool,
    pub size: u64,
}

pub struct Explorer {
    roots: Vec<PathBuf>,
    open: HashSet<PathBuf>,
    sel: Option<PathBuf>,
    list: HashMap<PathBuf, Vec<Entry>>,
    tidy: Option<TidyUi>,
    split: Option<crate::split::Job>,
    /// a single-file album waiting for a yes before it is split
    ask_split: Option<PathBuf>,
    msg: String,
    /// moves that can be undone, read from the data folder
    undo_n: usize,
}

struct TidyUi {
    /// 0 default or custom, 1 the custom patterns, 2 what will happen
    step: u8,
    custom: bool,
    folder: String,
    file: String,
    /// just the albums in this folder, or all of them
    only: Option<PathBuf>,
    here: Option<PathBuf>,
    plans: Vec<tidy::AlbumPlan>,
}

impl Explorer {
    pub fn new(roots: &[PathBuf]) -> Self {
        let mut ex = Explorer { roots: roots.to_vec(), open: HashSet::new(), sel: None, list: HashMap::new(), tidy: None, split: None, ask_split: None, msg: String::new(), undo_n: tidy::load_undo().len() };
        if let Some(r) = roots.first() {
            ex.open.insert(r.clone());
            ex.sel = Some(r.clone());
        }
        ex
    }

    /// What is in a folder: folders first, then files, by name. Read once and kept.
    fn listing(&mut self, p: &Path) -> &Vec<Entry> {
        self.list.entry(p.to_path_buf()).or_insert_with(|| {
            let mut v: Vec<Entry> = std::fs::read_dir(p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| {
                    let path = e.path();
                    let md = e.metadata().ok();
                    Entry { name: e.file_name().to_string_lossy().into_owned(), dir: path.is_dir(), size: md.map(|m| m.len()).unwrap_or(0), path }
                })
                .collect();
            v.sort_by(|a, b| (!a.dir, a.name.to_lowercase()).cmp(&(!b.dir, b.name.to_lowercase())));
            v
        })
    }

    /// The tree's rows as it is opened now: depth, folder, name.
    fn rows(&mut self) -> Vec<(usize, PathBuf, String)> {
        let mut out = vec![];
        let mut stack: Vec<(usize, PathBuf, String)> = self.roots.iter().rev().map(|r| (0, r.clone(), r.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| r.to_string_lossy().into_owned()))).collect();
        while let Some((d, p, name)) = stack.pop() {
            if self.open.contains(&p) {
                let kids: Vec<(PathBuf, String)> = self.listing(&p).iter().filter(|e| e.dir).map(|e| (e.path.clone(), e.name.clone())).collect();
                for (kp, kn) in kids.into_iter().rev() {
                    stack.push((d + 1, kp, kn));
                }
            }
            out.push((d, p, name));
        }
        out
    }

    fn select(&mut self, p: &Path) {
        self.sel = Some(p.to_path_buf());
        // open the folders down to it
        let mut up = p.to_path_buf();
        while up.pop() {
            if self.roots.iter().any(|r| up.starts_with(r)) {
                self.open.insert(up.clone());
            }
        }
    }
}

fn human(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{bytes} B")
    }
}

/// Opens a folder in Explorer, Finder or the like.
fn reveal(p: &Path) {
    #[cfg(windows)]
    let cmd = "explorer";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(not(any(windows, target_os = "macos")))]
    let cmd = "xdg-open";
    let _ = std::process::Command::new(cmd).arg(p).spawn();
}

/// A small folder drawn at `r`: a tab and a body.
fn folder_icon(p: &egui::Painter, c: Pos2, col: Color32) {
    let body = Rect::from_center_size(c + vec2(0.0, 1.5), vec2(14.0, 9.5));
    p.rect_filled(Rect::from_min_size(body.min + vec2(0.0, -2.5), vec2(6.0, 3.0)), 1.0, col);
    p.rect_filled(body, 1.5, col);
}

fn note_icon(p: &egui::Painter, c: Pos2, col: Color32) {
    p.circle_filled(c + vec2(-2.5, 3.5), 2.6, col);
    p.line_segment([c + vec2(-0.2, 3.5), c + vec2(-0.2, -5.0)], Stroke::new(1.5, col));
    p.line_segment([c + vec2(-0.2, -5.0), c + vec2(4.0, -3.0)], Stroke::new(1.5, col));
}

impl App {
    /// Into the explorer from anywhere: the library view, with the folders shown.
    pub(super) fn open_explorer(&mut self, ctx: &egui::Context) {
        if self.cfg.view != 3 {
            self.set_view(ctx, 3);
        }
        if self.lib.explorer.is_none() {
            self.toggle_explorer();
        }
    }

    pub(super) fn explorer_view(&mut self, ui: &mut Ui, ctx: &egui::Context, area: Rect) {
        let Some(mut ex) = self.lib.explorer.take() else { return };
        self.poll_split(ctx, &mut ex);
        ui.painter().rect_filled(area, 14.0, Color32::from_rgb(19, 19, 25));
        let inner = area.shrink(12.0);
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("explorer").max_rect(inner));
        ui.set_clip_rect(inner);

        // which songs Vibes knows, and which files are whole albums with a sheet
        let mut cue_songs: HashMap<PathBuf, usize> = HashMap::new();
        for t in &self.tracks {
            if let Some((f, _)) = crate::cue::split(&t.path) {
                *cue_songs.entry(f).or_default() += 1;
            }
        }

        let mut undo = false;
        ui.horizontal(|ui| {
            if glass_button(ui, "Tidy up...", false).on_hover_text("Rename and move the music folders and songs to one pattern").clicked() {
                ex.tidy = Some(TidyUi { step: 0, custom: false, folder: self.cfg.tidy_folder.clone(), file: self.cfg.tidy_file.clone(), only: None, here: ex.sel.clone().filter(|s| !ex.roots.contains(s)), plans: vec![] });
            }
            if ex.undo_n > 0 && glass_button(ui, "Undo tidy-up", false).on_hover_text(format!("Put the {} files and folders moved last time back where they were", ex.undo_n)).clicked() {
                undo = true;
            }
            if glass_button(ui, "Refresh", false).on_hover_text("Read the folders again").clicked() {
                ex.list.clear();
            }
            if let Some(job) = &ex.split {
                let done = job.done.load(Ordering::Relaxed).min(job.total);
                let name = job.file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                ui.add(egui::ProgressBar::new(done as f32 / job.total as f32).desired_width(160.0).text(format!("Splitting {name}")));
                if glass_button(ui, "Stop", false).clicked() {
                    job.stop.store(true, Ordering::Relaxed);
                }
                ctx.request_repaint_after(Duration::from_millis(200));
            } else if !ex.msg.is_empty() {
                ui.label(egui::RichText::new(&ex.msg).color(DIM));
            }
        });
        ui.add_space(8.0);

        let rest = ui.available_rect_before_wrap();
        let tree_w = (rest.width() * 0.34).clamp(200.0, 380.0);
        let tree_r = Rect::from_min_size(rest.min, vec2(tree_w, rest.height()));
        let files_r = Rect::from_min_max(pos2(tree_r.right() + 12.0, rest.top()), rest.max);
        ui.painter().line_segment([pos2(tree_r.right() + 6.0, rest.top()), pos2(tree_r.right() + 6.0, rest.bottom())], Stroke::new(1.0, Color32::from_white_alpha(18)));

        // ---- the folders
        let rows = ex.rows();
        let mut tu = ui.new_child(egui::UiBuilder::new().id_salt("ex_tree").max_rect(tree_r));
        tu.set_clip_rect(tree_r);
        egui::ScrollArea::vertical().id_salt("ex_tree_scroll").auto_shrink([false, false]).show(&mut tu, |ui| {
            for (d, p, name) in &rows {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                let sel = ex.sel.as_ref() == Some(p);
                let open = ex.open.contains(p);
                if sel {
                    ui.painter().rect_filled(r, 6.0, accent().gamma_multiply(0.35));
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 6.0, Color32::from_white_alpha(10));
                }
                let x = r.left() + 6.0 + *d as f32 * 16.0;
                let arrow = Rect::from_center_size(pos2(x + 6.0, r.center().y), vec2(16.0, 20.0));
                let c = arrow.center();
                let pts = if open { vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.5), c + vec2(4.0, -2.0)] } else { vec![c + vec2(-2.0, -4.0), c + vec2(2.5, 0.0), c + vec2(-2.0, 4.0)] };
                round_line(ui.painter(), pts, 1.5, Color32::from_gray(170));
                let hidden = name.starts_with('.');
                folder_icon(ui.painter(), pos2(x + 22.0, r.center().y), if hidden { Color32::from_gray(90) } else { Color32::from_rgb(214, 178, 98) });
                let col = if hidden { DIM } else { Color32::from_gray(230) };
                let tx = x + 34.0;
                let font = FontId::proportional(13.5);
                let g = ui.painter().layout_no_wrap(name.clone(), font, col);
                ui.painter().with_clip_rect(r.intersect(Rect::everything_right_of(tx - 1.0))).galley(pos2(tx, r.center().y - g.size().y / 2.0), g, col);
                let on_arrow = resp.interact_pointer_pos().is_some_and(|pp| pp.x < arrow.right());
                if resp.clicked() {
                    if on_arrow {
                        if open { ex.open.remove(p) } else { ex.open.insert(p.clone()) };
                    } else {
                        ex.sel = Some(p.clone());
                    }
                }
                if resp.double_clicked() && !on_arrow {
                    if open { ex.open.remove(p) } else { ex.open.insert(p.clone()) };
                }
                resp.on_hover_text(p.to_string_lossy());
            }
        });

        // ---- what is in the folder picked
        let mut fu = ui.new_child(egui::UiBuilder::new().id_salt("ex_files").max_rect(files_r));
        fu.set_clip_rect(files_r);
        let mut play: Option<PathBuf> = None;
        let mut go: Option<PathBuf> = None;
        if let Some(dir) = ex.sel.clone() {
            let title = dir.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| dir.to_string_lossy().into_owned());
            fu.horizontal(|ui| {
                ui.label(egui::RichText::new(&title).size(17.0).strong().color(Color32::WHITE));
            });
            fu.label(egui::RichText::new(dir.to_string_lossy()).small().color(DIM));
            let entries: Vec<(PathBuf, String, bool, u64)> = ex.listing(&dir).iter().map(|e| (e.path.clone(), e.name.clone(), e.dir, e.size)).collect();
            let singles: Vec<PathBuf> = entries.iter().filter(|e| cue_songs.contains_key(&e.0)).map(|e| e.0.clone()).collect();
            fu.horizontal(|ui| {
                if glass_button(ui, "Open folder", false).on_hover_text("Show it in the system's file manager").clicked() {
                    reveal(&dir);
                }
                if !ex.roots.contains(&dir) && glass_button(ui, "Tidy up this folder...", false).clicked() {
                    ex.tidy = Some(TidyUi { step: 0, custom: false, folder: self.cfg.tidy_folder.clone(), file: self.cfg.tidy_file.clone(), only: Some(dir.clone()), here: Some(dir.clone()), plans: vec![] });
                }
                for f in &singles {
                    let n = cue_songs[f];
                    let can = crate::split::can_split(f);
                    let b = ui.add_enabled(can && ex.split.is_none(), egui::Button::new(format!("Split into {n} songs")));
                    let b = if can { b.on_hover_text("Write each song of this one-file album to a file of its own (FLAC, lossless)") } else { b.on_disabled_hover_text("Only lossless files (FLAC, WAV, AIFF) can be split without losing quality") };
                    if b.clicked() {
                        ex.ask_split = Some(f.clone());
                    }
                }
            });
            fu.add_space(6.0);
            let row_h = 26.0;
            egui::ScrollArea::vertical().id_salt(("ex_files_scroll", &dir)).auto_shrink([false, false]).show_rows(&mut fu, row_h, entries.len().max(1), |ui, range| {
                if entries.is_empty() {
                    ui.label(egui::RichText::new("This folder is empty.").color(DIM));
                    return;
                }
                for (path, name, is_dir, size) in &entries[range] {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 6.0, Color32::from_white_alpha(10));
                    }
                    let audio = is_audio(path);
                    let known = self.lib.path_ix.get(path).copied();
                    let cue_n = cue_songs.get(path).copied();
                    let ic = pos2(r.left() + 14.0, r.center().y);
                    if *is_dir {
                        folder_icon(ui.painter(), ic, Color32::from_rgb(214, 178, 98));
                    } else if audio {
                        note_icon(ui.painter(), ic, if known.is_some() || cue_n.is_some() { accent_bright() } else { DIM });
                    }
                    let size_t = if *is_dir { String::new() } else { human(*size) };
                    let sg = ui.painter().layout_no_wrap(size_t, FontId::proportional(12.5), DIM);
                    let right = r.right() - 8.0 - sg.size().x;
                    ui.painter().galley(pos2(right, r.center().y - sg.size().y / 2.0), sg, DIM);
                    // the file's name, then what Vibes knows of it
                    let info = if let Some(n) = cue_n {
                        format!("album in one file: {n} songs (CUE sheet)")
                    } else if let Some(i) = known {
                        let t = &self.tracks[i];
                        let artist = if t.artist.is_empty() { String::new() } else { format!("{}  ·  ", t.artist) };
                        format!("{artist}{}  ·  {}:{:02}", t.title, t.secs / 60, t.secs % 60)
                    } else if audio {
                        "not in the library".into()
                    } else {
                        String::new()
                    };
                    let room = right - r.left() - 40.0;
                    let ng = ui.painter().layout_no_wrap(name.clone(), FontId::proportional(13.5), Color32::from_gray(232));
                    let name_w = ng.size().x.min(if info.is_empty() { room } else { room * 0.62 });
                    let clip = ui.painter().with_clip_rect(Rect::from_min_max(pos2(r.left() + 30.0, r.top()), pos2(r.left() + 30.0 + name_w, r.bottom())));
                    clip.galley(pos2(r.left() + 30.0, r.center().y - ng.size().y / 2.0), ng, Color32::from_gray(232));
                    if !info.is_empty() {
                        let ix = r.left() + 30.0 + name_w + 14.0;
                        let ig = ui.painter().layout_no_wrap(info, FontId::proportional(12.5), DIM);
                        ui.painter().with_clip_rect(Rect::from_min_max(pos2(ix, r.top()), pos2(right - 10.0, r.bottom()))).galley(pos2(ix, r.center().y - ig.size().y / 2.0), ig, DIM);
                    }
                    if resp.double_clicked() {
                        if *is_dir {
                            go = Some(path.clone());
                        } else if known.is_some() || cue_n.is_some() {
                            play = Some(path.clone());
                        }
                    }
                    let tip = if *is_dir { "Double-click to open" } else if known.is_some() || cue_n.is_some() { "Double-click to play" } else { "" };
                    if !tip.is_empty() {
                        resp.on_hover_text(tip);
                    }
                }
            });
        }
        if let Some(p) = go {
            ex.select(&p);
        }
        if let Some(p) = play {
            // a whole-album file plays from its first song
            let ti = self.lib.path_ix.get(&p).copied().or_else(|| self.tracks.iter().position(|t| crate::cue::real_file(&t.path) == p && t.path != p));
            if let Some(ti) = ti {
                if let Some(ai) = self.albums.iter().position(|a| a.tracks.contains(&ti)) {
                    let start = self.albums[ai].tracks.iter().position(|&x| x == ti).unwrap_or(0);
                    self.play_album(ai, start);
                }
            }
        }

        if undo {
            self.undo_tidy(ctx, &mut ex);
        }
        self.split_ask(ctx, &mut ex);
        self.tidy_window(ctx, &mut ex);
        // the header may have closed the explorer while it was out
        self.lib.explorer = Some(ex);
    }

    fn split_ask(&mut self, ctx: &egui::Context, ex: &mut Explorer) {
        let Some(file) = ex.ask_split.clone() else { return };
        let songs: Vec<Track> = self.tracks.iter().filter(|t| t.path != file && crate::cue::real_file(&t.path) == file).cloned().collect();
        let name = file.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let (mut yes, mut no) = (false, false);
        let modal = egui::Modal::new(egui::Id::new("split_ask")).frame(dialog_frame()).backdrop_color(Color32::from_black_alpha(120)).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(egui::RichText::new(format!("Split {name}?")).size(18.0).strong().color(Color32::WHITE));
            ui.add_space(6.0);
            ui.label(format!("Each of its {} songs is written to a file of its own next to it, as FLAC: lossless, with its name, number and album filled in.", songs.len()));
            ui.add_space(4.0);
            ui.label(egui::RichText::new(format!("The single file, its .cue sheet and rip log are kept, moved into a folder called \"{}\" beside the songs. The library leaves that folder out; delete it once you are happy with the songs.", crate::split::ORIGINAL)).color(DIM));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if glass_button(ui, "Split it", true).clicked() {
                    yes = true;
                }
                if glass_button(ui, "Cancel", false).clicked() {
                    no = true;
                }
            });
        });
        if no || modal.should_close() {
            ex.ask_split = None;
        }
        if yes {
            ex.ask_split = None;
            // the file can't be moved while it plays
            if self.queue.get(self.qi).is_some_and(|t| crate::cue::real_file(&t.path) == file) {
                self.audio.stop();
            }
            ex.msg.clear();
            ex.split = Some(crate::split::start(file, songs, ctx.clone()));
        }
    }

    fn poll_split(&mut self, ctx: &egui::Context, ex: &mut Explorer) {
        let Some(job) = &ex.split else { return };
        let Ok(r) = job.rx.try_recv() else { return };
        let name = job.file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        ex.split = None;
        ex.list.clear();
        match r {
            Ok(made) => {
                ex.msg = format!("{name} is split into {} songs", made.len());
                let moves: Vec<tidy::Move> = made.into_iter().map(|(from, to)| tidy::Move { from, to }).collect();
                self.after_moves(ctx, &moves);
            }
            Err(e) => ex.msg = format!("{name} wasn't split: {e}"),
        }
    }

    /// Songs moved or renamed on disk: the library, playlists, play counts, EQ and case art
    /// follow them.
    pub(super) fn after_moves(&mut self, ctx: &egui::Context, moves: &[tidy::Move]) {
        if moves.is_empty() {
            return;
        }
        let to = |p: &Path| tidy::moved(p, moves);
        let mut rekeys: Vec<(String, String)> = vec![];
        for t in self.tracks.iter_mut() {
            let np = to(&t.path);
            if np != t.path {
                let old = album_key(t);
                t.path = np;
                let new = album_key(t);
                if old != new && !rekeys.contains(&(old.clone(), new.clone())) {
                    rekeys.push((old, new));
                }
            }
        }
        for q in self.queue.iter_mut() {
            q.path = to(&q.path);
        }
        if let Some(p) = &self.list_at {
            self.list_at = Some(to(p));
        }
        let plays = std::mem::take(&mut self.cfg.plays);
        for (k, v) in plays {
            *self.cfg.plays.entry(to(Path::new(&k)).to_string_lossy().into_owned()).or_default() += v;
        }
        let eqs = std::mem::take(&mut self.cfg.eq2_tracks);
        self.cfg.eq2_tracks = eqs.into_iter().map(|(k, v)| (to(Path::new(&k)).to_string_lossy().into_owned(), v)).collect();
        for pl in self.cfg.playlists.iter_mut() {
            for p in pl.tracks.iter_mut() {
                *p = to(p);
            }
        }
        for (old, new) in rekeys {
            if !self.tracks.iter().any(|t| album_key(t) == old) {
                self.rekey_album(&old, &new);
            }
        }
        self.rebuild(None);
        self.save_cache();
        self.start_scan(ctx);
    }

    fn undo_tidy(&mut self, ctx: &egui::Context, ex: &mut Explorer) {
        let done = tidy::load_undo();
        self.stop_if_moving(&done.iter().map(|m| m.to.clone()).collect::<Vec<_>>());
        let (made, errors) = tidy::undo(&done);
        self.after_moves(ctx, &made);
        // what couldn't be put back stays on the list
        let left: Vec<tidy::Move> = done.iter().filter(|m| !made.iter().any(|b| b.from == m.to)).cloned().collect();
        tidy::save_undo(&left);
        ex.undo_n = left.len();
        ex.list.clear();
        ex.msg = if errors.is_empty() { format!("Put back {} files and folders", made.len()) } else { format!("Put back {}; {} couldn't be: {}", made.len(), errors.len(), errors[0]) };
    }

    /// The song playing is stopped if its file (or the folder it is in) is about to move.
    fn stop_if_moving(&mut self, from: &[PathBuf]) {
        if let Some(t) = self.queue.get(self.qi) {
            let f = crate::cue::real_file(&t.path);
            if from.iter().any(|m| f.starts_with(m)) {
                self.audio.stop();
            }
        }
    }

    fn tidy_window(&mut self, ctx: &egui::Context, ex: &mut Explorer) {
        let Some(mut td) = ex.tidy.take() else { return };
        let roots = ex.roots.clone();
        let (mut close, mut go) = (false, false);
        let width = (ctx.content_rect().width() - 60.0).clamp(360.0, 720.0);
        let height = (ctx.content_rect().height() - 220.0).clamp(160.0, 460.0);
        let modal = egui::Modal::new(egui::Id::new("tidy_up")).frame(dialog_frame()).backdrop_color(Color32::from_black_alpha(120)).show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Tidy up the music folders").size(18.0).strong().color(Color32::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, false, false).on_hover_text("Close (Esc)").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(4.0);
            match td.step {
                0 => {
                    ui.label(egui::RichText::new("Every album gets a folder of its own named after it, and every song is named after itself. You see each change before anything is moved, and it can be undone.").color(DIM));
                    ui.add_space(8.0);
                    if let Some(h) = td.here.clone() {
                        let hn = h.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                        ui.horizontal(|ui| {
                            ui.label("Albums:");
                            ui.radio_value(&mut td.only, None, "the whole library");
                            ui.radio_value(&mut td.only, Some(h.clone()), format!("only in {hn}"));
                        });
                        ui.add_space(6.0);
                    }
                    let big = |ui: &mut Ui, title: &str, sub: &str| -> bool {
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::click());
                        let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.14);
                        glass_pill(ui.painter(), r, 14.0, t, None);
                        ui.painter().text(r.left_top() + vec2(18.0, 14.0), egui::Align2::LEFT_TOP, title, FontId::proportional(15.5), Color32::WHITE);
                        ui.painter().text(r.left_top() + vec2(18.0, 36.0), egui::Align2::LEFT_TOP, sub, FontId::proportional(12.5), DIM);
                        resp.clicked()
                    };
                    if big(ui, "Default structure", "Folders:  Artist - Album (Year)      Songs:  Title - Artist") {
                        td.custom = false;
                        td.step = 2;
                        td.plans = self.tidy_plan(&roots, td.only.as_deref(), tidy::DEFAULT_FOLDER, tidy::DEFAULT_FILE);
                    }
                    ui.add_space(6.0);
                    if big(ui, "Custom", "Your own pattern for the folders and the songs' names") {
                        td.custom = true;
                        td.step = 1;
                    }
                }
                1 => {
                    ui.label(egui::RichText::new("Write how folders and songs are named. A / in the folder pattern makes a folder inside a folder, as {artist}/{album}.").color(DIM));
                    ui.add_space(8.0);
                    egui::Grid::new("tidy_pats").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                        ui.label("Folders");
                        ui.add(egui::TextEdit::singleline(&mut td.folder).desired_width(width - 120.0));
                        ui.end_row();
                        ui.label("Songs");
                        ui.add(egui::TextEdit::singleline(&mut td.file).desired_width(width - 120.0));
                        ui.end_row();
                    });
                    ui.add_space(6.0);
                    for (tok, what) in tidy::TOKENS {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(tok).monospace().color(accent_bright()));
                            ui.label(egui::RichText::new(what).small().color(DIM));
                        });
                    }
                    // what it makes of the first album
                    if let Some(a) = self.albums.first() {
                        let ins = tidy::AlbumIn { root: PathBuf::new(), artist: a.artist.clone(), name: a.name.clone(), tracks: a.tracks.iter().map(|&i| &self.tracks[i]).collect() };
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new("For example").small().color(DIM));
                        ui.label(egui::RichText::new(tidy::example(&ins, &td.folder, &td.file)).color(Color32::WHITE));
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if glass_button(ui, "Back", false).clicked() {
                            td.step = 0;
                        }
                        if glass_button(ui, "Defaults", false).on_hover_text("Artist - Album (Year), and Title - Artist").clicked() {
                            td.folder = tidy::DEFAULT_FOLDER.into();
                            td.file = tidy::DEFAULT_FILE.into();
                        }
                        let ok = td.folder.contains('{') && td.file.contains("{title}");
                        if ui.add_enabled(ok, egui::Button::new("Show the changes")).on_disabled_hover_text("The song pattern needs {title} in it").clicked() {
                            self.cfg.tidy_folder = td.folder.clone();
                            self.cfg.tidy_file = td.file.clone();
                            td.plans = self.tidy_plan(&roots, td.only.as_deref(), &td.folder, &td.file);
                            td.step = 2;
                        }
                    });
                }
                _ => {
                    let files: usize = td.plans.iter().map(|p| p.files.len()).sum();
                    let folders = td.plans.iter().filter(|p| p.from_dir != p.to_dir).count();
                    if td.plans.is_empty() {
                        ui.label("Everything is named this way already: nothing to move.");
                    } else {
                        ui.label(format!("{} albums change: {folders} folders are renamed or made, {files} songs renamed.", td.plans.len()));
                        ui.label(egui::RichText::new("Pictures, booklets and other files in an album's own folder move with it. Play counts, playlists and case art follow the songs.").small().color(DIM));
                    }
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                        for p in &td.plans {
                            let root = roots.iter().filter(|r| p.to_dir.starts_with(r)).max_by_key(|r| r.as_os_str().len());
                            let rel = |d: &Path| root.and_then(|r| d.strip_prefix(r).ok()).map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|| d.to_string_lossy().into_owned());
                            ui.label(egui::RichText::new(&p.name).strong().color(Color32::WHITE));
                            if p.from_dir != p.to_dir {
                                ui.label(egui::RichText::new(format!("    {}   ->   {}", rel(&p.from_dir), rel(&p.to_dir))).small().color(accent_bright()));
                            }
                            for (a, b) in p.files.iter().take(8) {
                                ui.label(egui::RichText::new(format!("    {a}   ->   {b}")).small().color(Color32::from_gray(200)));
                            }
                            if p.files.len() > 8 {
                                ui.label(egui::RichText::new(format!("    and {} more", p.files.len() - 8)).small().color(DIM));
                            }
                            ui.add_space(4.0);
                        }
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if glass_button(ui, "Back", false).clicked() {
                            td.step = if td.custom { 1 } else { 0 };
                        }
                        if !td.plans.is_empty() && glass_button(ui, "Tidy up", true).on_hover_text("Move and rename them now").clicked() {
                            go = true;
                        }
                        if glass_button(ui, "Cancel", false).clicked() {
                            close = true;
                        }
                    });
                }
            }
        });
        if go {
            self.tidy_go(ctx, ex, &td.plans);
            close = true;
        }
        if !close && !modal.should_close() {
            ex.tidy = Some(td);
        }
    }

    /// Makes the moves planned, and keeps them for undoing.
    fn tidy_go(&mut self, ctx: &egui::Context, ex: &mut Explorer, plans: &[tidy::AlbumPlan]) {
        let moves: Vec<Vec<tidy::Move>> = plans.iter().map(|p| p.moves.clone()).collect();
        self.stop_if_moving(&moves.iter().flatten().map(|m| m.from.clone()).collect::<Vec<_>>());
        let (done, errors) = tidy::apply(&moves);
        tidy::save_undo(&done);
        ex.undo_n = done.len();
        ex.list.clear();
        if let Some(s) = ex.sel.clone() {
            // the folder picked may have moved
            let now = tidy::moved(&s, &done);
            ex.sel = Some(if now.exists() { now } else { ex.roots.iter().find(|r| s.starts_with(r)).cloned().unwrap_or(s) });
        }
        self.after_moves(ctx, &done);
        ex.msg = if errors.is_empty() { format!("Tidied up: {} files and folders moved", done.len()) } else { format!("Moved {}; {} couldn't be: {}", done.len(), errors.len(), errors[0]) };
    }

    /// For trying it out: VIBES_TIDY=choose, preview (the default patterns' changes shown),
    /// apply (made at once), undo, or split (asks to split the first single-file album).
    pub(super) fn dev_tidy(&mut self, ctx: &egui::Context, what: &str) {
        let Some(mut ex) = self.lib.explorer.take() else { return };
        let roots = ex.roots.clone();
        match what {
            "undo" => self.undo_tidy(ctx, &mut ex),
            "split" => ex.ask_split = self.tracks.iter().find_map(|t| crate::cue::split(&t.path).map(|(f, _)| f)),
            _ => {
                let plans = self.tidy_plan(&roots, None, tidy::DEFAULT_FOLDER, tidy::DEFAULT_FILE);
                if what == "apply" {
                    self.tidy_go(ctx, &mut ex, &plans);
                } else {
                    ex.tidy = Some(TidyUi { step: if what == "choose" { 0 } else { 2 }, custom: false, folder: tidy::DEFAULT_FOLDER.into(), file: tidy::DEFAULT_FILE.into(), only: None, here: ex.sel.clone(), plans });
                }
            }
        }
        self.lib.explorer = Some(ex);
    }

    /// For trying it out: VIBES_EXPLORER=folder opens the explorer on it.
    pub(super) fn dev_explorer(&mut self, ctx: &egui::Context, at: &str) {
        self.open_explorer(ctx);
        if let Some(ex) = self.lib.explorer.as_mut() {
            let p = PathBuf::from(at);
            if p.is_dir() {
                ex.select(&p);
            }
        }
    }

    fn tidy_plan(&self, roots: &[PathBuf], only: Option<&Path>, folder: &str, file: &str) -> Vec<tidy::AlbumPlan> {
        let ins = tidy::albums_in(&self.albums, &self.tracks, roots, only);
        tidy::plan(&ins, &self.tracks, folder, file)
    }
}

/// The frame the explorer's dialogs sit in, like the other dialogs'.
fn dialog_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(24, 24, 33, 248))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(EDGE)))
        .corner_radius(egui::CornerRadius::same(18))
        .inner_margin(egui::Margin::same(18))
        .shadow(egui::epaint::Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(150) })
}
