//! The system's own media controls: the play, pause and skip keys on a keyboard or headset, and
//! the player Windows shows with its volume and on the lock screen, and on a Mac Now Playing in
//! Control Center and on the lock screen.

/// What was pressed there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Play,
    Pause,
    Next,
    Prev,
    /// to this many seconds into the song
    Seek(f32),
}

/// What to show there.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Now {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// album key and a song to take the cover from
    pub art: Option<(String, std::path::PathBuf)>,
    /// length in seconds, 0 when it has none (the radio)
    pub secs: f32,
}

/// Whether Windows' idea of the position is too far off to leave: it counts on by itself while
/// playing.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn drifted(told: f32, since: f32, playing: bool, pos: f32) -> bool {
    let there = told + if playing { since } else { 0.0 };
    (there - pos).abs() > 0.8
}

#[cfg(windows)]
mod imp {
    use super::{Now, Press, drifted};
    use eframe::egui;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Instant;
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs, SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsTimelineProperties,
    };
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
    use windows::core::{HSTRING, Result, factory};

    pub struct Keys {
        smtc: SystemMediaTransportControls,
        rx: Receiver<Press>,
        shown: Option<(Now, bool)>,
        /// the position last given, and when
        told: (f32, Instant),
        /// counts songs, so a cover that took long to read isn't put on the next one
        song: Arc<AtomicU64>,
    }

    fn span(secs: f32) -> TimeSpan {
        TimeSpan { Duration: (secs.max(0.0) as f64 * 1e7) as i64 }
    }

    /// The cover as a small picture Windows can take.
    fn cover((key, song): &(String, std::path::PathBuf)) -> Option<Vec<u8>> {
        let raw = crate::lookup::cover_file(key).and_then(|p| std::fs::read(p).ok()).or_else(|| crate::library::cover_bytes(song))?;
        let img = image::load_from_memory(&raw).ok()?.resize_to_fill(300, 300, image::imageops::FilterType::Triangle).to_rgb8();
        let mut out = std::io::Cursor::new(vec![]);
        img.write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
        Some(out.into_inner())
    }

    impl Keys {
        pub fn new(ctx: &egui::Context, hwnd: isize) -> Option<Self> {
            if hwnd == 0 {
                return None;
            }
            Self::connect(ctx, hwnd).map_err(|e| eprintln!("no media buttons: {e}")).ok()
        }

        fn connect(ctx: &egui::Context, hwnd: isize) -> Result<Self> {
            let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
            // SAFETY: the handle is our own window's, and it is open
            let smtc: SystemMediaTransportControls = unsafe { interop.GetForWindow(HWND(hwnd as *mut _))? };
            smtc.SetIsPlayEnabled(true)?;
            smtc.SetIsPauseEnabled(true)?;
            smtc.SetIsNextEnabled(true)?;
            smtc.SetIsPreviousEnabled(true)?;
            smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
            // presses arrive on a thread of Windows' own; wake the app so it acts even when hidden
            let (tx, rx) = channel();
            let (tx2, c, c2) = (tx.clone(), ctx.clone(), ctx.clone());
            smtc.ButtonPressed(&TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(move |_, e| {
                use SystemMediaTransportControlsButton as B;
                let press = match e.ok()?.Button()? {
                    B::Play => Press::Play,
                    B::Pause | B::Stop => Press::Pause,
                    B::Next => Press::Next,
                    B::Previous => Press::Prev,
                    _ => return Ok(()),
                };
                let _ = tx.send(press);
                c.request_repaint();
                Ok(())
            }))?;
            smtc.PlaybackPositionChangeRequested(&TypedEventHandler::<SystemMediaTransportControls, PlaybackPositionChangeRequestedEventArgs>::new(move |_, e| {
                let _ = tx2.send(Press::Seek(e.ok()?.RequestedPlaybackPosition()?.Duration as f32 / 1e7));
                c2.request_repaint();
                Ok(())
            }))?;
            Ok(Self { smtc, rx, shown: None, told: (0.0, Instant::now()), song: Arc::default() })
        }

        pub fn presses(&self) -> Vec<Press> {
            self.rx.try_iter().collect()
        }

        /// Keeps what Windows shows up to date. None: nothing is loaded.
        pub fn show(&mut self, now: Option<Now>, playing: bool, pos: f32) {
            let _ = self.tell(now, playing, pos);
        }

        fn tell(&mut self, now: Option<Now>, playing: bool, pos: f32) -> Result<()> {
            let Some(now) = now else {
                if self.shown.take().is_some() {
                    self.song.fetch_add(1, Ordering::Relaxed);
                    self.smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
                    let d = self.smtc.DisplayUpdater()?;
                    d.ClearAll()?;
                    d.Update()?;
                }
                return Ok(());
            };
            let (new_song, new_state) = match &self.shown {
                Some((n, p)) => (*n != now, *p != playing),
                None => (true, true),
            };
            if new_state {
                self.smtc.SetPlaybackStatus(if playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused })?;
            }
            if new_song || new_state || drifted(self.told.0, self.told.1.elapsed().as_secs_f32(), !new_state && playing, pos) {
                let t = SystemMediaTransportControlsTimelineProperties::new()?;
                t.SetStartTime(span(0.0))?;
                t.SetMinSeekTime(span(0.0))?;
                t.SetPosition(span(pos.min(now.secs)))?;
                t.SetMaxSeekTime(span(now.secs))?;
                t.SetEndTime(span(now.secs))?;
                self.smtc.UpdateTimelineProperties(&t)?;
                self.told = (pos, Instant::now());
            }
            if new_song {
                let same_cover = self.shown.as_ref().is_some_and(|(n, _)| n.art.as_ref().map(|a| &a.0) == now.art.as_ref().map(|a| &a.0));
                let n = self.song.fetch_add(1, Ordering::Relaxed) + 1;
                let d = self.smtc.DisplayUpdater()?;
                if !same_cover {
                    d.ClearAll()?;
                }
                d.SetType(MediaPlaybackType::Music)?;
                let m = d.MusicProperties()?;
                m.SetTitle(&HSTRING::from(&now.title))?;
                m.SetArtist(&HSTRING::from(&now.artist))?;
                m.SetAlbumTitle(&HSTRING::from(&now.album))?;
                d.Update()?;
                if let Some(art) = now.art.clone() {
                    let song = self.song.clone();
                    std::thread::spawn(move || {
                        let Some(jpg) = cover(&art) else { return };
                        let put = || -> Result<()> {
                            let s = InMemoryRandomAccessStream::new()?;
                            let w = DataWriter::CreateDataWriter(&s)?;
                            w.WriteBytes(&jpg)?;
                            w.StoreAsync()?.get()?;
                            w.DetachStream()?;
                            if song.load(Ordering::Relaxed) == n {
                                d.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&s)?)?;
                                d.Update()?;
                            }
                            Ok(())
                        };
                        let _ = put();
                    });
                }
            }
            self.shown = Some((now, playing));
            Ok(())
        }
    }
}

/// macOS: Now Playing, through the MediaPlayer framework.
#[cfg(target_os = "macos")]
mod imp {
    use super::{Now, Press, drifted};
    use eframe::egui;
    use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    pub struct Keys {
        mc: MediaControls,
        rx: Receiver<Press>,
        shown: Option<(Now, bool)>,
        /// the position last given, and when
        told: (f32, Instant),
        /// what the play/pause key should do
        playing: Arc<AtomicBool>,
    }

    /// The cover as a file Now Playing can read, made once per album.
    fn cover_file((key, song): &(String, std::path::PathBuf)) -> Option<String> {
        let dir = std::env::temp_dir().join("vibes-now-playing");
        let _ = std::fs::create_dir_all(&dir);
        let name = format!("{:016x}", key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)));
        let path = dir.join(name);
        if !path.is_file() {
            let raw = crate::lookup::cover_file(key).and_then(|p| std::fs::read(p).ok()).or_else(|| crate::library::cover_bytes(song))?;
            let img = image::load_from_memory(&raw).ok()?.resize_to_fill(600, 600, image::imageops::FilterType::Triangle).to_rgb8();
            img.save_with_format(&path, image::ImageFormat::Jpeg).ok()?;
        }
        Some(format!("file://{}", path.to_string_lossy()))
    }

    impl Keys {
        pub fn new(ctx: &egui::Context, _hwnd: isize) -> Option<Self> {
            let mut mc = MediaControls::new(PlatformConfig { display_name: "Vibes", dbus_name: "vibes", hwnd: None }).ok()?;
            let (tx, rx) = channel();
            let playing = Arc::new(AtomicBool::new(false));
            let (c, on) = (ctx.clone(), playing.clone());
            mc.attach(move |e| {
                let p = match e {
                    MediaControlEvent::Play => Press::Play,
                    MediaControlEvent::Pause | MediaControlEvent::Stop => Press::Pause,
                    MediaControlEvent::Toggle => {
                        if on.load(Ordering::Relaxed) { Press::Pause } else { Press::Play }
                    }
                    MediaControlEvent::Next => Press::Next,
                    MediaControlEvent::Previous => Press::Prev,
                    MediaControlEvent::SetPosition(MediaPosition(d)) => Press::Seek(d.as_secs_f32()),
                    _ => return,
                };
                let _ = tx.send(p);
                c.request_repaint();
            })
            .ok()?;
            Some(Self { mc, rx, shown: None, told: (0.0, Instant::now()), playing })
        }

        pub fn presses(&self) -> Vec<Press> {
            self.rx.try_iter().collect()
        }

        pub fn show(&mut self, now: Option<Now>, playing: bool, pos: f32) {
            self.playing.store(playing, Ordering::Relaxed);
            let Some(now) = now else {
                if self.shown.take().is_some() {
                    let _ = self.mc.set_playback(MediaPlayback::Stopped);
                }
                return;
            };
            let same_song = self.shown.as_ref().is_some_and(|(n, _)| *n == now);
            let same_state = self.shown.as_ref().is_some_and(|(_, p)| *p == playing);
            let since = self.told.1.elapsed().as_secs_f32();
            if same_song && same_state && !drifted(self.told.0, since, playing, pos) {
                return;
            }
            if !same_song {
                let cover = now.art.as_ref().and_then(cover_file);
                let _ = self.mc.set_metadata(MediaMetadata {
                    title: Some(&now.title),
                    artist: Some(&now.artist),
                    album: Some(&now.album),
                    cover_url: cover.as_deref(),
                    duration: (now.secs > 0.0).then(|| Duration::from_secs_f32(now.secs)),
                });
            }
            let progress = Some(MediaPosition(Duration::from_secs_f32(pos.max(0.0))));
            let _ = self.mc.set_playback(if playing { MediaPlayback::Playing { progress } } else { MediaPlayback::Paused { progress } });
            self.told = (pos, Instant::now());
            self.shown = Some((now, playing));
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use super::{Now, Press};
    use eframe::egui;

    pub struct Keys;

    impl Keys {
        pub fn new(_ctx: &egui::Context, _hwnd: isize) -> Option<Self> {
            None
        }
        pub fn presses(&self) -> Vec<Press> {
            vec![]
        }
        pub fn show(&mut self, _now: Option<Now>, _playing: bool, _pos: f32) {}
    }
}

pub use imp::Keys;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_position_is_told_again_only_after_a_jump() {
        assert!(!drifted(10.0, 5.0, true, 15.2));
        assert!(!drifted(10.0, 60.0, false, 10.0));
        assert!(drifted(10.0, 5.0, true, 80.0));
        assert!(drifted(10.0, 5.0, true, 0.0));
    }
}
