//! Export and import: one .zip with the settings and case art, and the songs too if wanted.
//! Paths inside the settings are rewritten on import, so setlists, EQ and case art follow the
//! songs to wherever they are unpacked.

use super::*;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{Receiver, channel};

const MANIFEST: &str = "vibes-backup.json";

#[derive(Serialize, Deserialize, Clone)]
pub struct Manifest {
    app: String,
    version: u32,
    created: u64,
    /// the music folders the songs came from; songs/<i>/... came from roots[i]
    roots: Vec<String>,
    songs: usize,
    song_bytes: u64,
    config: serde_json::Value,
}

enum Done {
    Exported(PathBuf),
    Imported { cfg: Box<Config>, new_folders: Vec<PathBuf>, replace: bool, art: usize, songs: usize },
}

struct Job {
    rx: Receiver<Result<Done, String>>,
    progress: Arc<AtomicUsize>,
    total: usize,
    what: &'static str,
}

/// An archive the user picked, waiting for them to say where it goes.
struct Pending {
    file: PathBuf,
    manifest: Manifest,
    art: usize,
    dest: PathBuf,
    replace: bool,
}

#[derive(Default)]
pub struct Backup {
    with_songs: bool,
    /// size of all songs, worked out once when the page is first shown
    song_bytes: Option<u64>,
    job: Option<Job>,
    pending: Option<Pending>,
    msg: String,
}

pub fn data_dir() -> Option<PathBuf> {
    portable_dir().or_else(|| eframe::storage_dir(&app_name()))
}

fn art_dir() -> Option<PathBuf> {
    data_dir().map(|d| d.join("Case Art"))
}

fn human(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else {
        format!("{:.0} KB", (b / 1e3).max(1.0))
    }
}

fn open_in_files(p: &Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(p).spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(p).spawn();
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
}

/// Case art is stored under a hash of the album key; the same hash as case_art.rs uses.
fn art_stem(key: &str) -> String {
    let mut h: u64 = 1469598103934665603;
    for b in key.bytes() {
        h = (h ^ b as u64).wrapping_mul(1099511628211);
    }
    format!("{h:016x}")
}

/// Rewrites every string in the settings that starts with an old folder, keys included.
/// Album keys hold folder paths in lower case, so both spellings are rewritten.
fn remap(v: &mut serde_json::Value, map: &[(String, String)]) {
    let fix = |s: &str| -> Option<String> {
        for (old, new) in map {
            for (o, n) in [(old.clone(), new.clone()), (old.to_lowercase(), new.to_lowercase())] {
                if let Some(rest) = s.strip_prefix(&o) {
                    if rest.is_empty() || rest.starts_with(['/', '\\']) {
                        let rest = rest.replace(['/', '\\'], std::path::MAIN_SEPARATOR_STR);
                        return Some(format!("{n}{rest}"));
                    }
                }
                // a path in the middle of a key (album keys are "name\u{2}folder")
                if let Some(i) = s.find(&o) {
                    if i > 0 && s[..i].ends_with('\u{2}') {
                        let rest = s[i + o.len()..].replace(['/', '\\'], std::path::MAIN_SEPARATOR_STR);
                        return Some(format!("{}{n}{rest}", &s[..i]));
                    }
                }
            }
        }
        None
    };
    match v {
        serde_json::Value::String(s) => {
            if let Some(n) = fix(s) {
                *s = n;
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| remap(x, map)),
        serde_json::Value::Object(o) => {
            let old = std::mem::take(o);
            for (k, mut x) in old {
                remap(&mut x, map);
                o.insert(fix(&k).unwrap_or(k), x);
            }
        }
        _ => {}
    }
}

fn zip_err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn export(file: PathBuf, manifest: Manifest, art: Vec<PathBuf>, songs: Vec<(PathBuf, String)>, progress: Arc<AtomicUsize>) -> Result<Done, String> {
    let tmp = file.with_extension("part");
    let out = std::fs::File::create(&tmp).map_err(zip_err)?;
    let mut z = zip::ZipWriter::new(std::io::BufWriter::new(out));
    let packed = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
    // pictures and music are compressed already
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
    z.start_file(MANIFEST, packed).map_err(zip_err)?;
    z.write_all(serde_json::to_string_pretty(&manifest).map_err(zip_err)?.as_bytes()).map_err(zip_err)?;
    let mut add = |z: &mut zip::ZipWriter<_>, name: String, path: &Path| -> Result<(), String> {
        let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        z.start_file(name, stored).map_err(zip_err)?;
        std::io::copy(&mut f, z).map_err(zip_err)?;
        progress.fetch_add(1, Ordering::Relaxed);
        Ok(())
    };
    for p in &art {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        add(&mut z, format!("case-art/{name}"), p)?;
    }
    for (p, name) in &songs {
        add(&mut z, name.clone(), p)?;
    }
    z.finish().map_err(zip_err)?.flush().map_err(zip_err)?;
    std::fs::rename(&tmp, &file).map_err(zip_err)?;
    Ok(Done::Exported(file))
}

fn read_manifest(file: &Path) -> Result<(Manifest, usize), String> {
    let f = std::fs::File::open(file).map_err(zip_err)?;
    let mut z = zip::ZipArchive::new(f).map_err(|_| "That isn't a Vibes backup (not a zip file)".to_string())?;
    let art = z.file_names().filter_map(|n| n.ok()).filter(|n| n.starts_with("case-art/") && !n.ends_with('/')).count();
    let mut s = String::new();
    z.by_name(MANIFEST).map_err(|_| "That zip isn't a Vibes backup".to_string())?.read_to_string(&mut s).map_err(zip_err)?;
    let m: Manifest = serde_json::from_str(&s).map_err(|e| format!("The backup's settings can't be read: {e}"))?;
    Ok((m, art))
}

/// A folder name not used yet in `dest`.
fn free_name(dest: &Path, want: &str, taken: &mut Vec<String>) -> String {
    let mut name = want.to_string();
    let mut n = 2;
    let _ = dest;
    while taken.contains(&name) {
        name = format!("{want} {n}");
        n += 1;
    }
    taken.push(name.clone());
    name
}

fn import(p: Pending, progress: Arc<AtomicUsize>) -> Result<Done, String> {
    let f = std::fs::File::open(&p.file).map_err(zip_err)?;
    let mut z = zip::ZipArchive::new(f).map_err(zip_err)?;
    let m = p.manifest;

    // where each original music folder goes now
    let mut taken = vec![];
    let new_roots: Vec<PathBuf> = m
        .roots
        .iter()
        .map(|r| {
            let base = r.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or("Music");
            p.dest.join(free_name(&p.dest, base, &mut taken))
        })
        .collect();
    let map: Vec<(String, String)> = if m.songs > 0 { m.roots.iter().cloned().zip(new_roots.iter().map(|r| r.to_string_lossy().to_string())).collect() } else { vec![] };

    let mut cfg_v = m.config.clone();
    let old_cfg: Config = serde_json::from_value(m.config.clone()).unwrap_or_default();
    remap(&mut cfg_v, &map);
    let cfg: Config = serde_json::from_value(cfg_v).map_err(|e| format!("The backup's settings can't be read: {e}"))?;

    // case art files are named after their album key, which may have moved with the songs
    let mut rename: HashMap<String, String> = HashMap::new();
    for k in old_cfg.case_art.keys() {
        let mut v = serde_json::Value::String(k.clone());
        remap(&mut v, &map);
        if let serde_json::Value::String(nk) = v {
            rename.insert(art_stem(k), art_stem(&nk));
        }
    }
    let art_out = art_dir().ok_or("No place to keep case art")?;
    std::fs::create_dir_all(&art_out).map_err(zip_err)?;

    let (mut art, mut songs) = (0, 0);
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(zip_err)?;
        if e.is_dir() {
            continue;
        }
        let Some(name) = e.enclosed_name() else { continue };
        let parts: Vec<String> = name.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
        let target = match parts.first().map(|s| s.as_str()) {
            Some("case-art") if parts.len() == 2 => {
                let file = &parts[1];
                let (stem, rest) = file.split_once('-').unwrap_or((file, ""));
                let stem = rename.get(stem).cloned().unwrap_or(stem.to_string());
                art += 1;
                art_out.join(format!("{stem}-{rest}"))
            }
            Some("songs") if parts.len() > 2 => {
                let Some(root) = parts[1].parse::<usize>().ok().and_then(|i| new_roots.get(i)) else { continue };
                songs += 1;
                parts[2..].iter().fold(root.clone(), |acc, s| acc.join(s))
            }
            _ => continue,
        };
        if let Some(d) = target.parent() {
            std::fs::create_dir_all(d).map_err(zip_err)?;
        }
        let mut out = std::fs::File::create(&target).map_err(|e| format!("{}: {e}", target.display()))?;
        std::io::copy(&mut e, &mut out).map_err(zip_err)?;
        progress.fetch_add(1, Ordering::Relaxed);
    }
    let new_folders = if songs > 0 { new_roots.into_iter().filter(|r| r.exists()).collect() } else { vec![] };
    Ok(Done::Imported { cfg: Box::new(cfg), new_folders, replace: p.replace, art, songs })
}

impl App {
    fn start_export(&mut self, file: PathBuf) {
        let with_songs = self.backup.with_songs;
        let mut cfg = serde_json::to_value(&self.cfg).unwrap_or_default();
        let roots: Vec<PathBuf> = self.cfg.folders.iter().filter(|f| f.enabled).map(|f| f.path.clone()).collect();
        let mut songs = vec![];
        let mut bytes = 0;
        if with_songs {
            for t in &self.tracks {
                // the deepest folder a song is in, in case folders are nested
                let Some((i, root)) = roots.iter().enumerate().filter(|(_, r)| t.path.starts_with(r)).max_by_key(|(_, r)| r.as_os_str().len()) else { continue };
                let rel = t.path.strip_prefix(root).unwrap_or(&t.path);
                let rel: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
                songs.push((t.path.clone(), format!("songs/{i}/{}", rel.join("/"))));
                bytes += t.size;
            }
        }
        // window sizes and the current view belong to this computer; the rest travels
        if let serde_json::Value::Object(o) = &mut cfg {
            o.remove("normal_size");
            o.remove("mini_size");
            o.remove("lib_size");
            o.remove("view");
            o.remove("last_full");
        }
        let manifest = Manifest {
            app: "Vibes".into(),
            version: 1,
            created: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
            roots: roots.iter().map(|r| r.to_string_lossy().to_string()).collect(),
            songs: songs.len(),
            song_bytes: bytes,
            config: cfg,
        };
        let art: Vec<PathBuf> = art_dir().and_then(|d| std::fs::read_dir(d).ok()).map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file()).collect()).unwrap_or_default();
        let progress = Arc::new(AtomicUsize::new(0));
        let total = art.len() + songs.len();
        let (tx, rx) = channel();
        let pr = progress.clone();
        std::thread::spawn(move || {
            let _ = tx.send(export(file, manifest, art, songs, pr));
        });
        self.backup.job = Some(Job { rx, progress, total, what: "Packing" });
        self.backup.msg.clear();
    }

    pub(super) fn dev_export(&mut self, file: PathBuf, songs: bool) {
        self.backup.with_songs = songs;
        self.start_export(file);
    }

    pub(super) fn dev_import(&mut self, file: PathBuf, dest: PathBuf) {
        match read_manifest(&file) {
            Ok((manifest, art)) => {
                self.backup.pending = Some(Pending { file, manifest, art, dest, replace: true });
                self.start_import();
            }
            Err(e) => eprintln!("import: {e}"),
        }
    }

    fn pick_import(&mut self) {
        let Some(file) = rfd::FileDialog::new().set_title("Import a Vibes backup").add_filter("Vibes backup", &["zip"]).pick_file() else { return };
        match read_manifest(&file) {
            Ok((manifest, art)) => {
                let music = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default().join("Music");
                let dest = music.join("Vibes import");
                self.backup.pending = Some(Pending { file, manifest, art, dest, replace: true });
                self.backup.msg.clear();
            }
            Err(e) => self.backup.msg = e,
        }
    }

    fn start_import(&mut self) {
        let Some(p) = self.backup.pending.take() else { return };
        let progress = Arc::new(AtomicUsize::new(0));
        let total = p.art + p.manifest.songs;
        let (tx, rx) = channel();
        let pr = progress.clone();
        std::thread::spawn(move || {
            let _ = tx.send(import(p, pr));
        });
        self.backup.job = Some(Job { rx, progress, total, what: "Unpacking" });
        self.backup.msg.clear();
    }

    pub(super) fn poll_backup(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.backup.job else { return };
        let res = match job.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            Err(_) => Err("The backup stopped unexpectedly".into()),
        };
        self.backup.job = None;
        let res = res;
        self.backup.msg = match res {
            Ok(Done::Exported(f)) => format!("Saved {}", f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
            Ok(Done::Imported { cfg, new_folders, replace, art, songs }) => {
                let mine = std::mem::take(&mut self.cfg.folders);
                let (normal, mini, lib) = (self.cfg.normal_size, self.cfg.mini_size, self.cfg.lib_size);
                let (view, last_full) = (self.cfg.view, self.cfg.last_full);
                if replace {
                    self.cfg = *cfg;
                    // window sizes stay as they are on this computer
                    (self.cfg.normal_size, self.cfg.mini_size, self.cfg.lib_size) = (normal, mini, lib);
                    (self.cfg.view, self.cfg.last_full) = (view, last_full);
                    // the backup's own folders only if they exist here
                    let theirs = std::mem::take(&mut self.cfg.folders);
                    self.cfg.folders = mine;
                    for f in theirs.into_iter().filter(|f| f.path.exists()) {
                        if !self.cfg.folders.iter().any(|m| m.path == f.path) {
                            self.cfg.folders.push(f);
                        }
                    }
                } else {
                    self.cfg.folders = mine;
                    let c = *cfg;
                    for (k, v) in c.case_art {
                        *self.cfg.case_art.entry(k).or_default() |= v;
                    }
                    self.cfg.case_spots.extend(c.case_spots);
                    for k in c.case_back_plain {
                        if !self.cfg.case_back_plain.contains(&k) {
                            self.cfg.case_back_plain.push(k);
                        }
                    }
                    for p in c.playlists {
                        if !self.cfg.playlists.iter().any(|m| m.name == p.name) {
                            self.cfg.playlists.push(p);
                        }
                    }
                }
                for f in new_folders {
                    if !self.cfg.folders.iter().any(|m| m.path == f) {
                        self.cfg.folders.push(Source { path: f, enabled: true });
                    }
                }
                self.lib.art_tex.clear();
                self.lib.dirty = true;
                self.rebuild(None);
                self.start_scan(ctx);
                let mut parts = vec![];
                if replace {
                    parts.push("settings".to_string());
                }
                parts.push(format!("{art} case pictures"));
                if songs > 0 {
                    parts.push(format!("{songs} songs"));
                }
                format!("Imported {}", parts.join(", "))
            }
            Err(e) => e,
        };
        if std::env::var("VIBES_SHOT").is_ok() {
            eprintln!("backup: {}", self.backup.msg);
        }
    }

    /// Settings › Data.
    pub(super) fn backup_page(&mut self, ui: &mut Ui) {
        if self.backup.song_bytes.is_none() {
            self.backup.song_bytes = Some(self.tracks.iter().map(|t| t.size).sum());
        }
        if let Some(d) = data_dir() {
            section(ui, "Where it's kept");
            let pics = art_dir().and_then(|d| std::fs::read_dir(d).ok()).map(|r| r.count()).unwrap_or(0);
            let art = if pics == 1 { "1 case picture".to_string() } else { format!("{pics} case pictures") };
            ui.label(egui::RichText::new(format!("Settings, setlists and {art} are kept together in one folder:")).color(DIM));
            ui.add(egui::Label::new(egui::RichText::new(short_path(&d)).size(12.5).color(Color32::from_gray(200))).truncate()).on_hover_text(d.to_string_lossy());
            row(ui, |ui| {
                if glass_button(ui, if cfg!(target_os = "macos") { "Show in Finder" } else { "Open folder" }, false).clicked() {
                    open_in_files(&d);
                }
            });
        }
        ui.add_space(14.0);

        if let Some(job) = &self.backup.job {
            let n = job.progress.load(Ordering::Relaxed);
            ui.label(format!("{}... {n} / {} files", job.what, job.total));
            ui.add(egui::ProgressBar::new(n as f32 / job.total.max(1) as f32));
            return;
        }

        if let Some(p) = &mut self.backup.pending {
            let m = &p.manifest;
            section(ui, "Import");
            ui.label(egui::RichText::new(p.file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).color(DIM));
            let mut what = format!("Settings and {} case pictures", p.art);
            if m.songs > 0 {
                what += &format!(", {} songs ({})", m.songs, human(m.song_bytes));
            }
            ui.label(what);
            if m.songs > 0 {
                ui.add_space(4.0);
                ui.label("Put the songs in:");
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(egui::RichText::new(p.dest.to_string_lossy()).color(accent_bright())).truncate());
                });
                if glass_button(ui, "Choose folder...", false).clicked() {
                    if let Some(d) = rfd::FileDialog::new().set_title("Where should the songs go?").pick_folder() {
                        p.dest = d;
                    }
                }
            }
            ui.add_space(4.0);
            ui.checkbox(&mut p.replace, "Use the backup's settings").on_hover_text("EQ, setlists and views. Off: only add its setlists and case art to yours.");
            ui.add_space(4.0);
            let mut go = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                go = glass_button(ui, "Import", true).clicked();
                cancel = glass_button(ui, "Cancel", false).clicked();
            });
            if go {
                self.start_import();
            }
            if cancel {
                self.backup.pending = None;
            }
            return;
        }

        section(ui, "Export");
        ui.radio_value(&mut self.backup.with_songs, false, "Settings and case art");
        let all = format!("Everything, with the songs ({})", human(self.backup.song_bytes.unwrap_or(0)));
        ui.radio_value(&mut self.backup.with_songs, true, all);
        ui.add_space(4.0);
        if glass_button(ui, "Export...", false).clicked() {
            let name = if self.backup.with_songs { "Vibes backup with songs.zip" } else { "Vibes backup.zip" };
            if let Some(f) = rfd::FileDialog::new().set_title("Save the backup").set_file_name(name).add_filter("Zip", &["zip"]).save_file() {
                self.start_export(f);
            }
        }
        ui.add_space(14.0);
        section(ui, "Import");
        if glass_button(ui, "Import...", false).on_hover_text("Asks where to put the songs before anything is changed").clicked() {
            self.pick_import();
        }
        if !self.backup.msg.is_empty() {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(&self.backup.msg).color(accent_bright()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remap_moves_paths_and_album_keys() {
        let mut v = serde_json::json!({
            "folders": [{"path": "/Users/a/Music", "enabled": true}],
            "playlists": [{"name": "x", "tracks": ["/Users/a/Music/Band/01.mp3"]}],
            "case_art": {"untitled\u{2}/users/a/music/band": 5, "tagged album": 1},
        });
        remap(&mut v, &[("/Users/a/Music".into(), "/Volumes/new/Music".into())]);
        assert_eq!(v["folders"][0]["path"], "/Volumes/new/Music");
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(v["playlists"][0]["tracks"][0], format!("/Volumes/new/Music{sep}Band{sep}01.mp3"));
        assert!(v["case_art"].get(format!("untitled\u{2}/volumes/new/music{sep}band")).is_some());
        assert!(v["case_art"].get("tagged album").is_some());
    }

    #[test]
    fn other_folders_with_the_same_start_are_left_alone() {
        let mut v = serde_json::json!(["/Users/a/Music2/x.mp3"]);
        remap(&mut v, &[("/Users/a/Music".into(), "/new".into())]);
        assert_eq!(v[0], "/Users/a/Music2/x.mp3");
    }
}
