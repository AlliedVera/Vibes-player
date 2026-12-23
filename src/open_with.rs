//! Songs opened from Windows Explorer ("Open with", or a double-click once Vibes is the player
//! for them) arrive as files on the command line. With Vibes already open, the new copy hands
//! them to it through a small folder and closes, so there is only ever one player.
//!
//! On a Mac, Finder doesn't put them on the command line: it sends the app an "open documents"
//! Apple Event, which `mac` catches and leaves in the same queue.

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
    #[cfg(target_os = "macos")]
    {
        let from_finder = mac::take();
        if !from_finder.is_empty() {
            return from_finder.into_iter().filter(|p| p.is_file() && library::is_audio(p)).collect();
        }
    }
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
/// Files opened from Finder ("Open With", a double-click, or dropped on the Dock icon).
#[cfg(target_os = "macos")]
pub mod mac {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{AllocAnyThread, class, define_class, msg_send, sel};
    use objc2_foundation::{NSNotificationCenter, NSString, NSURL};
    use std::path::PathBuf;
    use std::sync::Mutex;

    static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    const fn code(b: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*b)
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "VibesOpenFiles"]
        struct Handler;

        impl Handler {
            /// AppKit puts in its own handlers as it starts, so ours goes in again just before
            /// the first files can arrive.
            #[unsafe(method(willFinishLaunching:))]
            fn will_finish(&self, _note: &AnyObject) {
                install(self);
            }

            #[unsafe(method(openFiles:withReply:))]
            fn open_files(&self, event: &AnyObject, _reply: &AnyObject) {
                // SAFETY: the "open documents" event holds a list of file descriptors under its direct object
                let list: Option<Retained<AnyObject>> = unsafe { msg_send![event, paramDescriptorForKeyword: code(b"----")] };
                let Some(list) = list else { return };
                let n: isize = unsafe { msg_send![&*list, numberOfItems] };
                let mut got = OPENED.lock().unwrap_or_else(|e| e.into_inner());
                for i in 1..=n {
                    let item: Option<Retained<AnyObject>> = unsafe { msg_send![&*list, descriptorAtIndex: i] };
                    let url: Option<Retained<NSURL>> = item.and_then(|d| unsafe { msg_send![&*d, fileURLValue] });
                    if let Some(path) = url.and_then(|u| u.path()) {
                        got.push(PathBuf::from(path.to_string()));
                    }
                }
            }
        }
    );

    fn install(h: &Handler) {
        // SAFETY: the handler lives for the whole run (see `listen`) and has this method
        unsafe {
            let mgr: Retained<AnyObject> = msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
            let _: () = msg_send![&*mgr, setEventHandler: h, andSelector: sel!(openFiles:withReply:), forEventClass: code(b"aevt"), andEventID: code(b"odoc")];
        }
    }

    /// Starts catching opened files; call once, before the window opens.
    pub fn listen() {
        // SAFETY: a plain NSObject subclass with no fields
        let h: Retained<Handler> = unsafe { msg_send![Handler::alloc(), init] };
        let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
        unsafe {
            let center = NSNotificationCenter::defaultCenter();
            let _: () = msg_send![&*center, addObserver: &*h, selector: sel!(willFinishLaunching:), name: &*name, object: std::ptr::null::<AnyObject>()];
        }
        install(&h);
        // the event manager and notification centre don't keep it alive themselves
        std::mem::forget(h);
    }

    /// The files opened since the last look.
    pub fn take() -> Vec<PathBuf> {
        std::mem::take(&mut *OPENED.lock().unwrap_or_else(|e| e.into_inner()))
    }
}
