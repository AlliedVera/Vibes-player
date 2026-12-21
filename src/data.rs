//! The data folder: settings, EQ curves, playlists and case art, kept together in one place.
//! It can live anywhere (a synced folder, a USB stick). A short note beside the default place
//! says where it went, so a newer Vibes on the same computer carries on from it; on another
//! computer it is chosen once, in Settings › Data.

use super::*;
use std::path::Path;
use std::sync::OnceLock;

/// The note that points to a chosen folder.
const NOTE: &str = "data-folder.txt";
/// The folder made inside a place the user picks, to hold it all.
const MADE: &str = "VibesData";
/// eframe's file: the settings, plus window and layout state.
const SETTINGS: &str = "app.ron";
const WARN: Color32 = Color32::from_rgb(235, 170, 90);

/// Writes a file whole or not at all: to a temporary file beside it, then swapped in, so a crash
/// or a full disk mid-write never leaves the library or a picture half written.
pub fn write_safely(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Saves a picture as PNG, whole or not at all.
pub fn save_png_safely(img: &image::RgbaImage, path: &Path) -> Result<(), String> {
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    write_safely(path, &png).map_err(|e| e.to_string())
}

struct Where {
    dir: Option<PathBuf>,
    /// a folder the user chose, rather than the default
    chosen: bool,
    /// a chosen folder that isn't there this time (an unplugged drive)
    missing: Option<PathBuf>,
}

/// What a note says, and whether that folder is there.
fn follow(note: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
    let Ok(s) = std::fs::read_to_string(note) else { return (None, None) };
    let p = PathBuf::from(s.trim());
    if p.as_os_str().is_empty() {
        (None, None)
    } else if p.is_dir() {
        (Some(p), None)
    } else {
        (None, Some(p))
    }
}

/// The folder used when none was chosen: next to a portable exe, otherwise the usual app-data place.
pub fn default_dir() -> Option<PathBuf> {
    portable_dir().or_else(|| eframe::storage_dir(&app_name()))
}

/// Worked out once, at start: changing it takes a restart.
fn place() -> &'static Where {
    static W: OnceLock<Where> = OnceLock::new();
    W.get_or_init(|| {
        let mut missing = None;
        if let Some(pd) = portable_dir() {
            match follow(&pd.join(NOTE)) {
                (Some(d), _) => return Where { dir: Some(d), chosen: true, missing: None },
                (None, m) => missing = m,
            }
            // a portable copy with data of its own keeps to it
            if pd.join(SETTINGS).exists() {
                return Where { dir: Some(pd), chosen: false, missing };
            }
        }
        if let Some(s) = eframe::storage_dir(&app_name()) {
            match follow(&s.join(NOTE)) {
                (Some(d), _) => return Where { dir: Some(d), chosen: true, missing: None },
                (None, m) => missing = missing.or(m),
            }
        }
        Where { dir: default_dir(), chosen: false, missing }
    })
}

pub fn data_dir() -> Option<PathBuf> {
    place().dir.clone()
}

fn has_data(d: &Path) -> bool {
    d.join(SETTINGS).is_file()
}

fn art_count(d: &Path) -> usize {
    std::fs::read_dir(d.join("Case Art")).map(|r| r.filter_map(|e| e.ok()).filter(|e| e.path().is_file()).count()).unwrap_or(0)
}

/// Points this computer at `target`, or back at the default when it is None.
fn set_note(target: Option<&Path>) -> Result<(), String> {
    let target = target.filter(|t| Some(*t) != default_dir().as_deref());
    let mut notes = vec![];
    if let Some(pd) = portable_dir() {
        notes.push(pd.join(NOTE));
    }
    if let Some(s) = eframe::storage_dir(&app_name()) {
        // a portable copy only leaves the note there if the installed Vibes has no data of its own
        if portable_dir().is_none() || !has_data(&s) {
            notes.push(s.join(NOTE));
        }
    }
    for n in notes {
        match target {
            Some(t) => {
                if let Some(d) = n.parent() {
                    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                }
                std::fs::write(&n, t.to_string_lossy().as_bytes()).map_err(|e| format!("{}: {e}", n.display()))?;
            }
            None => {
                let _ = std::fs::remove_file(&n);
            }
        }
    }
    Ok(())
}

/// Copies the data in use to `to`, with the settings as they are this moment. Returns the
/// number of case pictures copied.
fn copy_data(from: &Path, to: &Path, cfg: &Config) -> Result<usize, String> {
    let err = |e: &dyn std::fmt::Display| e.to_string();
    std::fs::create_dir_all(to).map_err(|e| err(&e))?;
    // keep the window and layout state from the file, but the settings from now
    let mut kv: HashMap<String, String> = std::fs::read_to_string(from.join(SETTINGS)).ok().and_then(|s| ron::from_str(&s).ok()).unwrap_or_default();
    kv.insert("cfg".into(), ron::ser::to_string(cfg).map_err(|e| err(&e))?);
    let text = ron::ser::to_string_pretty(&kv, Default::default()).map_err(|e| err(&e))?;
    write_safely(&to.join(SETTINGS), text.as_bytes()).map_err(|e| err(&e))?;
    // everything else: the list of songs found, case art, booklets, covers found online,
    // tempo and key; play counts and wear are in the settings
    copy_tree(from, to, to)?;
    Ok(art_count(to))
}

/// Copies a folder's files and folders into another, leaving out the note, half-written files,
/// the settings (written above) and the folder being copied into, should it be inside.
fn copy_tree(from: &Path, to: &Path, target: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for e in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?.filter_map(|e| e.ok()) {
        let (p, name) = (e.path(), e.file_name());
        let s = name.to_string_lossy();
        if p == target || s == NOTE || s == SETTINGS || s.ends_with(".tmp") {
            continue;
        }
        if p.is_dir() {
            copy_tree(&p, &to.join(&name), target)?;
        } else {
            std::fs::copy(&p, to.join(&name)).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    Ok(())
}

/// Starts Vibes again and closes this one, to pick up another data folder.
fn restart(ctx: &egui::Context) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).spawn();
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
}

#[derive(Default)]
pub struct DataUi {
    /// a folder picked, waiting for the user to say what to do with it
    pending: Option<PathBuf>,
    msg: String,
}

impl App {
    /// Settings › Data: where everything is kept, and moving it somewhere else.
    pub(super) fn data_folder_ui(&mut self, ui: &mut Ui) {
        let w = place();
        ui.label(egui::RichText::new("Data folder").strong());
        ui.label(egui::RichText::new("Settings, EQ curves, playlists, case art, booklets, play counts, wear, and the tempo and key of songs are all kept here. Move it somewhere safe, or to a shared folder on a server: point another Vibes at the same VibesData folder and it carries on with all of it.").small().color(dim()));
        if let Some(m) = &w.missing {
            ui.label(egui::RichText::new(format!("Couldn't find {}, so the default folder is in use.", m.display())).small().color(WARN));
        }
        if let Some(d) = &w.dir {
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(egui::RichText::new(d.to_string_lossy()).small().color(accent_bright())).truncate());
            });
            ui.horizontal_wrapped(|ui| {
                let what = if w.chosen { "chosen by you" } else { "the default" };
                ui.label(egui::RichText::new(format!("{} case pictures  ·  {what}", art_count(d))).small().color(dim()));
                if ui.small_button(if cfg!(target_os = "macos") { "Show in Finder" } else { "Open" }).clicked() {
                    backup::open_in_files(d);
                }
            });
        }
        ui.add_space(4.0);

        if let Some(target) = self.data_ui.pending.clone() {
            self.data_confirm(ui, &target);
        } else {
            ui.horizontal(|ui| {
                if glass_button(ui, "Change folder...", false).on_hover_text("Pick a place (a server folder, say): a VibesData folder is made there with everything in it. Or pick a VibesData folder to use the data in it").clicked() {
                    self.choose_data_folder();
                }
                if w.chosen && glass_button(ui, "Back to the default", false).clicked() {
                    self.data_ui.pending = default_dir();
                }
            });
        }
        if !self.data_ui.msg.is_empty() {
            ui.label(egui::RichText::new(&self.data_ui.msg).small().color(WARN));
        }
    }

    pub(super) fn choose_data_folder(&mut self) {
        let Some(d) = rfd::FileDialog::new().set_title("Choose where to keep the Vibes data, or a VibesData folder to use").pick_folder() else { return };
        // the Case Art folder inside one means the folder around it
        let d = match d.parent() {
            Some(up) if d.file_name().is_some_and(|n| n == "Case Art") && has_data(up) => up.to_path_buf(),
            _ => d,
        };
        // a plain place gets a VibesData folder of its own (or uses the one already there)
        let d = if has_data(&d) || d.file_name().is_some_and(|n| n.eq_ignore_ascii_case(MADE)) { d } else { d.join(MADE) };
        if Some(&d) == place().dir.as_ref() {
            self.data_ui.msg = "That is the folder in use already".into();
        } else {
            self.data_ui.pending = Some(d);
            self.data_ui.msg.clear();
        }
    }

    /// What to do with the folder picked: use what is in it, or copy ours there.
    fn data_confirm(&mut self, ui: &mut Ui, target: &Path) {
        let theirs = has_data(target);
        let cur = place().dir.clone();
        let mine = cur.as_deref().map(art_count).unwrap_or(0);
        let mut act = None;
        egui::Frame::new()
            .fill(Color32::from_white_alpha(8))
            .stroke(Stroke::new(1.0, accent_bright().gamma_multiply(0.45)))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("Switch to").small().color(dim()));
                ui.add(egui::Label::new(egui::RichText::new(target.to_string_lossy()).color(accent_bright())).truncate());
                ui.add_space(4.0);
                if theirs {
                    ui.label(format!("This folder already has Vibes data in it, with {} case pictures.", art_count(target)));
                } else {
                    ui.label(format!("Everything will be copied there: settings, EQ curves, playlists, play counts and wear, booklets and {mine} case pictures. The folder in use now stays as it is, as a spare copy."));
                    ui.label(egui::RichText::new("For other computers to match it up, they need to reach the music by the same path (the same drive letter, or \\\\server\\Music).").small().color(dim()));
                }
                ui.label(egui::RichText::new("Vibes starts again to switch.").small().color(dim()));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if theirs {
                        if glass_button(ui, "Use the data there", true).clicked() {
                            act = Some(false);
                        }
                        if glass_button(ui, "Replace it with mine", false).on_hover_text("Its settings and case art are overwritten with the ones in use now").clicked() {
                            act = Some(true);
                        }
                    } else if glass_button(ui, "Copy and switch", true).clicked() {
                        act = Some(true);
                    }
                    if glass_button(ui, "Cancel", false).clicked() {
                        self.data_ui.pending = None;
                    }
                });
            });
        let Some(copy) = act else { return };
        if copy {
            let Some(from) = cur else { return };
            let mut cfg = self.cfg.clone();
            cfg.last_album = self.current_album_key().unwrap_or_default();
            self.analysis.save_now();
            if let Err(e) = copy_data(&from, target, &cfg) {
                self.data_ui.msg = format!("Couldn't copy the data: {e}");
                return;
            }
        }
        match set_note(Some(target)) {
            Ok(()) => {
                self.audio.stop();
                restart(ui.ctx());
            }
            Err(e) => self.data_ui.msg = format!("Couldn't switch: {e}"),
        }
    }

    /// From an empty library: take up the data of an earlier Vibes straight away.
    pub(super) fn use_earlier_data(&mut self, ctx: &egui::Context) {
        let Some(d) = rfd::FileDialog::new().set_title("Choose the folder with your Vibes data").pick_folder() else { return };
        let d = match d.parent() {
            Some(up) if d.file_name().is_some_and(|n| n == "Case Art") => up.to_path_buf(),
            _ => d,
        };
        if !has_data(&d) {
            self.data_ui.msg = "There's no Vibes data in that folder (it would have an app.ron file and a Case Art folder)".into();
            return;
        }
        match set_note(Some(&d)) {
            Ok(()) => restart(ctx),
            Err(e) => self.data_ui.msg = format!("Couldn't switch: {e}"),
        }
    }

    pub(super) fn data_msg(&self) -> &str {
        &self.data_ui.msg
    }
}
