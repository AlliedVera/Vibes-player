//! An icon in the macOS menu bar (next to VPN and Dropbox) or the Windows notification area,
//! A left click opens a small player (cover and controls, drawn by the app), a right click a menu.

#[cfg(any(target_os = "macos", windows))]
mod imp {
    use eframe::egui;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

    #[derive(Clone, Copy, PartialEq, Debug)]
    pub enum Cmd {
        Show,
        PlayPause,
        Next,
        Prev,
        Quit,
        /// Left click: open or close the small player. The icon's place on screen in physical pixels: x, y, w, h.
        Popup([f64; 4]),
    }

    pub struct Tray {
        icon: TrayIcon,
        now: MenuItem,
        play: MenuItem,
        ids: Vec<(tray_icon::menu::MenuId, Cmd)>,
        rx: Receiver<Cmd>,
        shown: (String, bool),
    }

    /// A small disc: black on clear, so macOS can colour it for light and dark menu bars.
    #[cfg(target_os = "macos")]
    fn icon() -> Icon {
        let n = 44u32;
        let mut px = vec![0u8; (n * n * 4) as usize];
        let c = (n as f32 - 1.0) / 2.0;
        for y in 0..n {
            for x in 0..n {
                let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
                // outer edge, the hole, and a ring of shine between them
                let cover = |r: f32| (r - d + 0.5).clamp(0.0, 1.0);
                let a = cover(20.5) * (1.0 - cover(5.0)) * (1.0 - 0.7 * cover(13.0) * (1.0 - cover(11.0)));
                let i = ((y * n + x) * 4) as usize;
                px[i + 3] = (a * 255.0) as u8;
            }
        }
        Icon::from_rgba(px, n, n).expect("tray icon")
    }

    /// The app's own icon, in colour, as Windows shows it.
    #[cfg(windows)]
    fn icon() -> Icon {
        let img = image::load_from_memory(include_bytes!("../assets/icon.png")).map(|i| i.resize(32, 32, image::imageops::FilterType::Lanczos3).to_rgba8());
        match img {
            Ok(i) => Icon::from_rgba(i.into_raw(), 32, 32).expect("tray icon"),
            Err(_) => Icon::from_rgba(vec![255; 32 * 32 * 4], 32, 32).expect("tray icon"),
        }
    }

    impl Tray {
        pub fn new(ctx: &egui::Context) -> Result<Self, String> {
            let menu = Menu::new();
            let now = MenuItem::new("Nothing playing", false, None);
            let show = MenuItem::new("Show Vibes", true, None);
            let play = MenuItem::new("Play", true, None);
            let next = MenuItem::new("Next", true, None);
            let prev = MenuItem::new("Previous", true, None);
            let quit = MenuItem::new("Quit Vibes", true, None);
            let e = |e: tray_icon::menu::Error| e.to_string();
            menu.append(&now).map_err(e)?;
            menu.append(&PredefinedMenuItem::separator()).map_err(e)?;
            menu.append(&play).map_err(e)?;
            menu.append(&next).map_err(e)?;
            menu.append(&prev).map_err(e)?;
            menu.append(&PredefinedMenuItem::separator()).map_err(e)?;
            menu.append(&show).map_err(e)?;
            menu.append(&quit).map_err(e)?;
            let ids = vec![(show.id().clone(), Cmd::Show), (play.id().clone(), Cmd::PlayPause), (next.id().clone(), Cmd::Next), (prev.id().clone(), Cmd::Prev), (quit.id().clone(), Cmd::Quit)];

            let builder = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("Vibes").with_icon(icon());
            #[cfg(target_os = "macos")]
            let builder = builder.with_icon_as_template(true);
            // a left click opens the small player, the right click the menu
            let builder = builder.with_menu_on_left_click(false);
            let icon = builder.build().map_err(|e| e.to_string())?;

            // menu clicks arrive on their own; wake the app so it acts even when hidden
            let (tx, rx): (Sender<Cmd>, Receiver<Cmd>) = channel();
            let map = ids.clone();
            let (t2, c2) = (tx.clone(), ctx.clone());
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |ev: MenuEvent| {
                if let Some((_, c)) = map.iter().find(|(id, _)| *id == ev.id) {
                    let _ = t2.send(*c);
                    c2.request_repaint();
                }
            })));
            let c3 = ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
                if let TrayIconEvent::Click { button: tray_icon::MouseButton::Left, button_state: tray_icon::MouseButtonState::Up, rect, .. } = ev {
                    let r = [rect.position.x, rect.position.y, rect.size.width as f64, rect.size.height as f64];
                    let _ = tx.send(Cmd::Popup(r));
                    c3.request_repaint();
                }
            }));
            Ok(Self { icon, now, play, ids, rx, shown: (String::new(), false) })
        }

        pub fn commands(&self) -> Vec<Cmd> {
            let _ = &self.ids;
            self.rx.try_iter().collect()
        }

        /// Keeps the menu's song line and Play/Pause up to date.
        pub fn update(&mut self, song: &str, playing: bool) {
            if self.shown.0 != song {
                // a menu is as wide as its longest line: keep the song short
                let short = if song.chars().count() > 46 { format!("{}…", song.chars().take(45).collect::<String>().trim_end()) } else { song.to_string() };
                self.now.set_text(if song.is_empty() { "Nothing playing" } else { &short });
                let tip = if song.is_empty() { "Vibes".to_string() } else { format!("Vibes: {song}") };
                let _ = self.icon.set_tooltip(Some(tip));
                self.shown.0 = song.to_string();
            }
            if self.shown.1 != playing {
                self.play.set_text(if playing { "Pause" } else { "Play" });
                self.shown.1 = playing;
            }
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            MenuEvent::set_event_handler(None);
            TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod imp {
    use eframe::egui;

    #[derive(Clone, Copy, PartialEq, Debug)]
    pub enum Cmd {
        Show,
        PlayPause,
        Next,
        Prev,
        Quit,
        Popup([f64; 4]),
    }

    pub struct Tray;

    impl Tray {
        pub fn new(_ctx: &egui::Context) -> Result<Self, String> {
            Err("not available on this system".into())
        }
        pub fn commands(&self) -> Vec<Cmd> {
            vec![]
        }
        pub fn update(&mut self, _song: &str, _playing: bool) {}
    }
}

pub use imp::{Cmd, Tray};

/// What the setting is called here.
pub const LABEL: &str = if cfg!(target_os = "macos") { "Show in the menu bar" } else { "Show in the system tray" };
pub const AVAILABLE: bool = cfg!(any(target_os = "macos", windows));
