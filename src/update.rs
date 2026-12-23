//! Updates from the project's GitHub releases. The installed Vibes runs the new setup quietly,
//! which waits for this one to close, puts the new version in place and starts it again. The
//! portable exe swaps itself: it renames itself out of the way, puts the new one under its
//! name and starts that. Elsewhere (macOS, a build from source) it opens the release page.

use super::*;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};

const RELEASES: &str = "https://api.github.com/repos/AlliedVera/Vibes-player/releases?per_page=15";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A file of a release: where it is, and its SHA-256 if GitHub gives one.
#[derive(Clone)]
pub struct Asset {
    url: String,
    name: String,
    sha: Option<String>,
}

#[derive(Clone)]
pub struct Rel {
    pub version: String,
    pub page: String,
    setup: Option<Asset>,
    portable: Option<Asset>,
}

#[derive(Clone)]
pub enum State {
    Idle,
    Checking,
    UpToDate,
    Available(Rel),
    Downloading(String),
    Failed(String),
}

enum Msg {
    Checked(Result<Option<Rel>, String>),
    /// the download is done and checked: what to run
    Got(Result<PathBuf, String>),
}

pub struct Updater {
    pub state: State,
    rx: Option<Receiver<Msg>>,
    /// set when the downloaded update should be started and Vibes closed
    pub ready: Option<PathBuf>,
}

impl Default for Updater {
    fn default() -> Self {
        Updater { state: State::Idle, rx: None, ready: None }
    }
}

/// How this copy of Vibes was put on the computer.
#[derive(PartialEq, Clone, Copy)]
pub enum Kind {
    Installed,
    Portable,
    /// a build from source, or a system without a way to swap it
    Other,
}

pub fn kind() -> Kind {
    let Ok(exe) = std::env::current_exe() else { return Kind::Other };
    if !cfg!(windows) {
        return Kind::Other;
    }
    if portable_dir().is_some() {
        Kind::Portable
    } else if exe.parent().is_some_and(|d| d.join("unins000.exe").is_file()) {
        Kind::Installed
    } else {
        Kind::Other
    }
}

/// The numbers of a version anywhere in `s`: "v0.2.1" and "Vibes-0.2.1-setup.exe" give [0, 2, 1].
fn version_in(s: &str) -> Option<Vec<u32>> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let start = i;
            while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && i + 1 < b.len() && b[i + 1].is_ascii_digit())) {
                i += 1;
            }
            let parts: Vec<u32> = s[start..i].split('.').filter_map(|p| p.parse().ok()).collect();
            if parts.len() >= 2 {
                return Some(parts);
            }
        }
        i += 1;
    }
    None
}

fn newer(a: &[u32], b: &[u32]) -> bool {
    for k in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(k).copied().unwrap_or(0), b.get(k).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// The newest release, if it is newer than this Vibes.
fn check() -> Result<Option<Rel>, String> {
    let v = net::get_json(RELEASES)?;
    let mine = version_in(VERSION).unwrap_or_default();
    let mut best: Option<(Vec<u32>, Rel)> = None;
    for r in v.as_array().cloned().unwrap_or_default() {
        if r["draft"].as_bool() == Some(true) {
            continue;
        }
        let assets: Vec<Asset> = r["assets"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|a| {
                Some(Asset {
                    url: a["browser_download_url"].as_str()?.to_string(),
                    name: a["name"].as_str()?.to_string(),
                    sha: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|s| s.to_lowercase()),
                })
            })
            .collect();
        // the version of the files for this system (Vibes-0.2.0-setup.exe, Vibes-0.2.0-macOS.dmg):
        // a release can hold different versions for Windows and macOS
        let mine_os = |n: &str| {
            let n = n.to_lowercase();
            if cfg!(windows) { n.ends_with(".exe") } else if cfg!(target_os = "macos") { n.ends_with(".dmg") || n.contains("mac") } else { false }
        };
        let ver = assets.iter().filter(|a| mine_os(&a.name)).filter_map(|a| version_in(&a.name)).reduce(|x, y| if newer(&y, &x) { y } else { x });
        let Some(ver) = ver else { continue };
        let pick = |word: &str| assets.iter().find(|a| a.name.to_lowercase().contains(word) && a.name.to_lowercase().ends_with(".exe")).cloned();
        let rel = Rel {
            version: ver.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("."),
            page: r["html_url"].as_str().unwrap_or("https://github.com/AlliedVera/Vibes-player/releases").to_string(),
            setup: pick("setup"),
            portable: pick("portable"),
        };
        if best.as_ref().is_none_or(|(b, _)| newer(&ver, b)) {
            best = Some((ver, rel));
        }
    }
    Ok(best.filter(|(v, _)| newer(v, &mine)).map(|(_, r)| r))
}

/// Downloads the right file for this copy and checks it.
fn fetch(rel: &Rel, kind: Kind) -> Result<PathBuf, String> {
    let asset = match kind {
        Kind::Installed => rel.setup.clone(),
        Kind::Portable => rel.portable.clone(),
        Kind::Other => None,
    }
    .ok_or("this release has no file for this copy of Vibes")?;
    let dir = std::env::temp_dir().join("vibes-update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let to = dir.join(&asset.name);
    net::download(&asset.url, &to)?;
    let data = std::fs::read(&to).map_err(|e| e.to_string())?;
    if let Some(want) = &asset.sha {
        if net::sha256(&data) != *want {
            let _ = std::fs::remove_file(&to);
            return Err("the download didn't match the release; nothing was changed".into());
        }
    }
    // an exe starts with MZ; anything else is an error page
    if !data.starts_with(b"MZ") {
        return Err("the download wasn't a program".into());
    }
    Ok(to)
}

/// Puts the downloaded update in place and starts it. Vibes should close right after.
pub fn launch(file: &Path) -> Result<(), String> {
    match kind() {
        Kind::Installed => {
            // the setup waits for this Vibes to close, installs over it and starts it again
            std::process::Command::new(file)
                .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOCANCEL"])
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("couldn't start the setup: {e}"))
        }
        Kind::Portable => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let old = exe.with_extension("exe.old");
            let _ = std::fs::remove_file(&old);
            // a running exe can't be overwritten on Windows, but it can be renamed
            std::fs::rename(&exe, &old).map_err(|e| format!("couldn't move the old version aside: {e}"))?;
            if let Err(e) = std::fs::copy(file, &exe) {
                let _ = std::fs::rename(&old, &exe);
                return Err(format!("couldn't put the new version in place: {e}"));
            }
            let _ = std::fs::remove_file(file);
            std::process::Command::new(&exe).spawn().map(|_| ()).map_err(|e| format!("couldn't start the new version: {e}"))
        }
        Kind::Other => Err("this copy can't update itself".into()),
    }
}

/// The old portable exe left behind by an update, removed on the next start.
pub fn tidy() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
    }
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("vibes-update"));
}

impl Updater {
    pub fn busy(&self) -> bool {
        matches!(self.state, State::Checking | State::Downloading(_))
    }

    pub fn check(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        self.state = State::Checking;
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Checked(check()));
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }

    /// Downloads the update; when it is in, `ready` is set.
    pub fn install(&mut self, ctx: &egui::Context) {
        let State::Available(rel) = self.state.clone() else { return };
        let k = kind();
        if k == Kind::Other {
            backup::open_in_files(Path::new(&rel.page));
            return;
        }
        self.state = State::Downloading(rel.version.clone());
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Got(fetch(&rel, k)));
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }

    pub fn poll(&mut self) {
        let Some(m) = self.rx.as_ref().and_then(|r| r.try_recv().ok()) else { return };
        self.rx = None;
        match m {
            Msg::Checked(Ok(Some(rel))) => self.state = State::Available(rel),
            Msg::Checked(Ok(None)) => self.state = State::UpToDate,
            Msg::Checked(Err(e)) => self.state = State::Failed(format!("Couldn't check: {e}")),
            Msg::Got(Ok(p)) => self.ready = Some(p),
            Msg::Got(Err(e)) => self.state = State::Failed(format!("Couldn't update: {e}")),
        }
    }

    /// The newer version, if there is one.
    pub fn available(&self) -> Option<&str> {
        match &self.state {
            State::Available(r) => Some(&r.version),
            _ => None,
        }
    }
}

impl App {
    /// Once a day when Vibes starts (if allowed), and acting on a finished download.
    pub(super) fn update_tick(&mut self, ctx: &egui::Context) {
        self.updater.poll();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        if self.cfg.update_check && matches!(self.updater.state, State::Idle) && now.saturating_sub(self.cfg.update_last) > 20 * 3600 && std::env::var("VIBES_SHOT").is_err() {
            self.cfg.update_last = now;
            self.updater.check(ctx);
        }
        if let Some(file) = self.updater.ready.take() {
            match launch(&file) {
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.updater.state = State::Failed(e),
            }
        }
    }

    /// Settings > About: the version and updates.
    pub(super) fn update_section(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Current version").color(dim()));
            ui.label(egui::RichText::new(VERSION).size(theme::ts(15.0)).strong().color(Color32::from_gray(235)));
        });
        ui.add_space(4.0);
        let k = kind();
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!self.updater.busy(), egui::Button::new("Check for updates").min_size(egui::vec2(0.0, 26.0))).clicked() {
                self.updater.check(ctx);
            }
            match self.updater.state.clone() {
                State::Idle => {
                    ui.label(egui::RichText::new("Not checked yet").color(dim()));
                }
                State::Checking => {
                    ui.spinner();
                    ui.label(egui::RichText::new("Checking...").color(dim()));
                }
                State::UpToDate => {
                    ui.label(egui::RichText::new("This is the newest version.").color(dim()));
                }
                State::Available(r) => {
                    let label = if k == Kind::Other { format!("Vibes {} is out: open the page", r.version) } else { format!("Update to {} and restart", r.version) };
                    if ui.button(label).clicked() {
                        self.updater.install(ctx);
                    }
                }
                State::Downloading(v) => {
                    ui.spinner();
                    ui.label(egui::RichText::new(format!("Getting {v}...")).color(dim()));
                }
                State::Failed(e) => {
                    ui.label(egui::RichText::new(e).color(Color32::from_rgb(235, 170, 140)));
                }
            }
        });
        ui.checkbox(&mut self.cfg.update_check, "Check for updates when Vibes starts").on_hover_text("At most once a day, from the project's GitHub page");
        let how = match k {
            Kind::Installed => "Installed copy: the update installs over it.",
            Kind::Portable => "Portable copy: the update replaces this exe and keeps its data folder.",
            Kind::Other if cfg!(target_os = "macos") => "Updates open the release page: download the new DMG and drag Vibes into Applications again. Your settings stay.",
            Kind::Other => "This copy can't update itself (built from source); updates open the release page.",
        };
        ui.label(egui::RichText::new(how).small().color(dim()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(version_in("v0.2.1"), Some(vec![0, 2, 1]));
        assert_eq!(version_in("Vibes-0.10.0-setup.exe"), Some(vec![0, 10, 0]));
        assert_eq!(version_in("alpha"), None);
        assert!(newer(&[0, 10, 0], &[0, 9, 9]));
        assert!(!newer(&[0, 1], &[0, 1, 0]));
    }
}
