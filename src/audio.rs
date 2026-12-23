//! Thin wrapper over rodio: one output device, one player at a time.

use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Name of the system's current output device.
fn default_device_name() -> Option<String> {
    let d = rodio::cpal::default_host().default_output_device()?;
    d.description().ok().map(|x| x.name().to_string())
}

/// Opens the default output. rodio asks for 50 ms buffers, which some devices refuse
/// (AirPods take at most 960 frames), so ask for what the device says it can do.
fn open_sink(broken: Arc<AtomicBool>) -> Result<MixerDeviceSink, String> {
    let on_error = move |_e: rodio::cpal::Error| broken.store(true, Ordering::Relaxed);
    if let Some(dev) = rodio::cpal::default_host().default_output_device() {
        if let Ok(cfg) = dev.default_output_config() {
            let want = cfg.sample_rate() / 50; // 20 ms
            let size = match cfg.buffer_size() {
                rodio::cpal::SupportedBufferSize::Range { min, max } => rodio::cpal::BufferSize::Fixed(want.clamp(*min, *max)),
                rodio::cpal::SupportedBufferSize::Unknown => rodio::cpal::BufferSize::Default,
            };
            for size in [size, rodio::cpal::BufferSize::Default] {
                if let Ok(b) = DeviceSinkBuilder::from_device(dev.clone()) {
                    if let Ok(s) = b.with_buffer_size(size).with_error_callback(on_error.clone()).open_stream() {
                        return Ok(s);
                    }
                }
            }
        }
    }
    DeviceSinkBuilder::open_default_sink().map_err(|e| format!("audio device: {e}"))
}

/// A song file read ahead into memory by a thread of its own, so the sound never waits on a
/// slow or busy disk (music on a network share): what isn't read in yet is read from the file
/// directly, as before.
struct ReadAhead {
    file: std::fs::File,
    pos: u64,
    len: u64,
    got: Arc<std::sync::Mutex<Vec<u8>>>,
}

/// The next song, read into memory while this one plays: (its file, what's read so far).
type Preloaded = (std::path::PathBuf, Arc<std::sync::Mutex<Vec<u8>>>);
static PRELOAD: std::sync::Mutex<Option<Preloaded>> = std::sync::Mutex::new(None);

/// Reads a whole file into `got` (held weakly: it stops once no one wants it), trying again when
/// a network share drops out for a moment.
fn fill(mut f: std::fs::File, got: std::sync::Weak<std::sync::Mutex<Vec<u8>>>) {
    use std::io::Read;
    let mut chunk = vec![0u8; 512 * 1024];
    let mut tries = 0;
    loop {
        let n = match f.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => n,
            Err(_) if tries < 40 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(250));
                if got.upgrade().is_none() {
                    return;
                }
                continue;
            }
            Err(_) => return,
        };
        tries = 0;
        let Some(got) = got.upgrade() else { return };
        let Ok(mut g) = got.lock() else { return };
        g.extend_from_slice(&chunk[..n]);
    }
}

/// Reads the song that plays next into memory, a few seconds after this one started (so the two
/// don't share the network), to start it at once and never wait on the disk while it plays.
pub fn preload(path: &Path) {
    let Ok(mut slot) = PRELOAD.lock() else { return };
    if slot.as_ref().is_some_and(|(p, _)| p == path) {
        return;
    }
    // a whole disc in one file (a CUE sheet's) is too big to hold twice
    let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(u64::MAX);
    if len > 400 << 20 {
        *slot = None;
        return;
    }
    let got = Arc::new(std::sync::Mutex::new(Vec::with_capacity(len as usize)));
    let weak = Arc::downgrade(&got);
    *slot = Some((path.to_path_buf(), got));
    let path = path.to_path_buf();
    std::thread::Builder::new()
        .name("preload".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(4));
            if weak.upgrade().is_none() {
                return;
            }
            if let Ok(f) = std::fs::File::open(&path) {
                fill(f, weak);
            }
        })
        .ok();
}

impl ReadAhead {
    fn open(path: &Path) -> std::io::Result<Self> {
        let file = std::fs::File::open(path)?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        // read in already, or being read: carry on with that
        let pre = PRELOAD.lock().ok().and_then(|mut s| s.take_if(|(p, _)| p == path)).map(|(_, g)| g);
        if let Some(got) = pre {
            return Ok(Self { file, pos: 0, len, got });
        }
        let got = Arc::new(std::sync::Mutex::new(Vec::with_capacity(len as usize)));
        if let Ok(f) = std::fs::File::open(path) {
            let got = Arc::downgrade(&got);
            std::thread::Builder::new()
                .name("read ahead".into())
                .spawn(move || fill(f, got))
                .ok();
        }
        Ok(Self { file, pos: 0, len, got })
    }
}

impl std::io::Read for ReadAhead {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        // for trying things out: VIBES_CUT=bytes makes the file seem to end there, once
        static CUT: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
        static CUT_DONE: AtomicBool = AtomicBool::new(false);
        if let Some(c) = *CUT.get_or_init(|| std::env::var("VIBES_CUT").ok().and_then(|v| v.parse().ok())) {
            if self.pos >= c && !CUT_DONE.swap(true, Ordering::Relaxed) {
                eprintln!("cut at byte {}", self.pos);
                return Err(std::io::Error::other("cut for trying out"));
            }
        }
        if let Ok(g) = self.got.lock() {
            let at = self.pos as usize;
            if at < g.len() {
                let n = out.len().min(g.len() - at);
                out[..n].copy_from_slice(&g[at..at + n]);
                self.pos += n as u64;
                return Ok(n);
            }
        }
        // not read in yet: from the file, trying again if the share drops out for a moment (an
        // error here ends the song early)
        use std::io::Seek;
        let mut tries = 0;
        loop {
            let r = self.file.seek(std::io::SeekFrom::Start(self.pos)).and_then(|_| self.file.read(out));
            match r {
                Ok(n) => {
                    self.pos += n as u64;
                    return Ok(n);
                }
                Err(_) if tries < 8 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(60));
                }
                Err(e) => return Err(e),
            }
        }
    }
}

impl std::io::Seek for ReadAhead {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        let p = match to {
            std::io::SeekFrom::Start(p) => p as i64,
            std::io::SeekFrom::End(d) => self.len as i64 + d,
            std::io::SeekFrom::Current(d) => self.pos as i64 + d,
        };
        if p < 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "before the start"));
        }
        self.pos = p as u64;
        Ok(self.pos)
    }
}

fn decode(path: &Path) -> Result<Decoder<std::io::BufReader<ReadAhead>>, String> {
    let file = ReadAhead::open(path).map_err(|e| e.to_string())?;
    let len = file.len;
    let mut b = Decoder::builder().with_data(std::io::BufReader::new(file)).with_byte_len(len).with_seekable(true);
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        b = b.with_hint(&ext.to_ascii_lowercase());
    }
    b.build().map_err(|e| format!("can't decode: {e}"))
}

/// On a Mac, have Core Audio turn a file into a temporary WAV. Kept for the session,
/// so playing it again (or seeking) is instant.
#[cfg(target_os = "macos")]
fn system_decode(path: &Path) -> Option<std::path::PathBuf> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    std::fs::metadata(path).ok()?.modified().ok().hash(&mut h);
    let dir = std::env::temp_dir().join("vibes-decoded");
    let out = dir.join(format!("{:016x}.wav", h.finish()));
    if out.exists() {
        return Some(out);
    }
    std::fs::create_dir_all(&dir).ok()?;
    let tmp = out.with_extension("part.wav");
    let ok = std::process::Command::new("/usr/bin/afconvert")
        .args(["-f", "WAVE", "-d", "LEI16"])
        .arg(path)
        .arg(&tmp)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    (ok && std::fs::rename(&tmp, &out).is_ok()).then_some(out)
}

#[cfg(not(target_os = "macos"))]
fn system_decode(_path: &Path) -> Option<std::path::PathBuf> {
    None
}

pub type AnySource = Box<dyn Source<Item = f32> + Send>;

/// One song out of a longer file (a CUE sheet's): starts at `start`, stops at `end`, and its
/// times count from its own start, so the player's position and seeking work as for any song.
struct Window {
    inner: AnySource,
    start: Duration,
    /// samples left to play (all channels), None: to the end of the file
    left: Option<u64>,
    len: Option<Duration>,
}

impl Window {
    fn new(mut inner: AnySource, start: f64, end: Option<f64>) -> Result<Self, String> {
        let start = Duration::from_secs_f64(start.max(0.0));
        if !start.is_zero() {
            inner.try_seek(start).map_err(|e| format!("can't find the song in the file: {e}"))?;
        }
        let len = end.map(|e| Duration::from_secs_f64((e - start.as_secs_f64()).max(0.0)));
        let mut w = Self { inner, start, left: None, len };
        w.count_from(Duration::ZERO);
        Ok(w)
    }

    fn count_from(&mut self, at: Duration) {
        let per_sec = self.inner.sample_rate().get() as f64 * self.inner.channels().get() as f64;
        self.left = self.len.map(|l| (l.saturating_sub(at).as_secs_f64() * per_sec) as u64);
    }
}

impl Iterator for Window {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if let Some(l) = &mut self.left {
            if *l == 0 {
                return None;
            }
            *l -= 1;
        }
        self.inner.next()
    }
}

impl Source for Window {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.inner.channels()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.len.or_else(|| self.inner.total_duration().map(|d| d.saturating_sub(self.start)))
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        let pos = self.len.map_or(pos, |l| pos.min(l));
        self.inner.try_seek(self.start + pos)?;
        self.count_from(pos);
        Ok(())
    }
}

/// A decoder for any file Vibes plays: symphonia first, then our own for Dolby audio, then (on a
/// Mac) the system's. A song from a CUE sheet ("Discovery.flac#03") is its stretch of the file.
pub fn open(path: &Path) -> Result<AnySource, String> {
    if let Some((file, n)) = crate::cue::split(path) {
        let whole = open_file(&file)?;
        let (start, end) = crate::cue::window(&file, n).ok_or("its CUE sheet is gone or changed")?;
        return Ok(Box::new(Window::new(whole, start, end)?));
    }
    open_file(path)
}

pub fn open_file(path: &Path) -> Result<AnySource, String> {
    let e = match decode(path) {
        Ok(d) => return Ok(Box::new(d)),
        Err(e) => e,
    };
    if let Ok(d) = crate::dolby::DolbySource::open(path) {
        return Ok(Box::new(d));
    }
    match system_decode(path) {
        Some(wav) => Ok(Box::new(decode(&wav).map_err(|_| e)?)),
        None => Err(e),
    }
}

pub struct Audio {
    sink: Option<MixerDeviceSink>,
    /// the device the sink is on, so a switch to headphones is noticed
    device: Option<String>,
    /// set by the output stream when it fails (a device went away)
    broken: Arc<AtomicBool>,
    player: Option<Player>,
    /// the internet radio, on instead of a song
    radio: Option<Player>,
    pub volume: f32,
    /// the sleep timer's fade: 1 is full volume
    fade: f32,
    pub eq: std::sync::Arc<crate::eq::EqShared>,
}

impl Audio {
    pub fn new(volume: f32) -> Self {
        Self { sink: None, device: None, broken: Arc::new(AtomicBool::new(false)), player: None, radio: None, volume, fade: 1.0, eq: crate::eq::EqShared::new() }
    }

    pub fn play_file(&mut self, path: &Path) -> Result<(), String> {
        // stop the old track first so its file handle is released
        self.stop();
        self.stop_radio();
        self.ready_sink()?;
        let dec = open(path)?;
        let p = Player::connect_new(self.sink.as_ref().unwrap().mixer());
        p.set_volume(self.volume * self.fade);
        p.append(crate::eq::EqSource::new(dec, self.eq.clone()));
        self.player = Some(p);
        Ok(())
    }

    /// Plays the radio's sound; a paused song stays where it is.
    pub fn play_radio(&mut self, sound: impl Source<Item = f32> + Send + 'static) -> Result<(), String> {
        self.stop_radio();
        // the paused song hangs on the open output, so that is only replaced when it is dead
        if self.player.is_none() || self.broken.load(Ordering::Relaxed) {
            self.stop();
            self.ready_sink()?;
        }
        let p = Player::connect_new(self.sink.as_ref().ok_or("no speakers")?.mixer());
        p.set_volume(self.volume * self.fade);
        p.append(crate::eq::EqSource::new(sound, self.eq.clone()));
        self.radio = Some(p);
        Ok(())
    }

    pub fn stop_radio(&mut self) {
        if let Some(p) = self.radio.take() {
            p.stop();
        }
    }

    pub fn radio_on(&self) -> bool {
        self.radio.is_some()
    }

    fn ready_sink(&mut self) -> Result<(), String> {
        // a new default output (headphones plugged in) or a dead stream: start over on the current one
        let now = default_device_name();
        if self.broken.swap(false, Ordering::Relaxed) || now != self.device {
            self.sink = None;
        }
        if self.sink.is_none() {
            let mut s = open_sink(self.broken.clone())?;
            s.log_on_drop(false);
            self.sink = Some(s);
            self.device = now;
        }
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(p) = self.player.take() {
            p.stop();
        }
    }

    pub fn has_track(&self) -> bool {
        self.player.is_some()
    }

    pub fn is_paused(&self) -> bool {
        self.player.as_ref().map(|p| p.is_paused()).unwrap_or(true)
    }

    pub fn set_paused(&self, paused: bool) {
        if let Some(p) = &self.player {
            if paused { p.pause() } else { p.play() }
        }
    }

    pub fn finished(&self) -> bool {
        self.player.as_ref().map(|p| p.empty()).unwrap_or(false)
    }

    pub fn pos(&self) -> f32 {
        self.player.as_ref().map(|p| p.get_pos().as_secs_f32()).unwrap_or(0.0)
    }

    pub fn seek(&self, secs: f32) {
        if let Some(p) = &self.player {
            let _ = p.try_seek(Duration::from_secs_f32(secs.max(0.0)));
        }
    }

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v;
        for p in [&self.player, &self.radio].into_iter().flatten() {
            p.set_volume(v * self.fade);
        }
    }

    pub fn fade(&self) -> f32 {
        self.fade
    }

    /// Turns the sound down by this much (1: not at all), leaving the volume setting alone.
    pub fn set_fade(&mut self, f: f32) {
        self.fade = f.clamp(0.0, 1.0);
        self.set_volume(self.volume);
    }
}

#[cfg(test)]
mod probe {
    use super::*;

    #[test]
    fn a_preloaded_song_opens_from_memory() {
        use std::io::{Read, Seek};
        let dir = std::env::temp_dir().join(format!("vibes-preload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("next.mp3");
        let data: Vec<u8> = (0..1_500_000u32).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        preload(&path);
        std::thread::sleep(Duration::from_millis(5000));
        let mut r = ReadAhead::open(&path).unwrap();
        assert_eq!(r.got.lock().unwrap().len(), data.len(), "it was read in already");
        assert!(PRELOAD.lock().unwrap().is_none(), "and taken");
        let mut back = vec![];
        r.read_to_end(&mut back).unwrap();
        assert_eq!(back, data);
        r.seek(std::io::SeekFrom::Start(1000)).unwrap();
        let mut b = [0u8; 4];
        r.read_exact(&mut b).unwrap();
        assert_eq!(&b[..], &data[1000..1004]);
        drop(r);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_ahead_gives_the_file_as_it_is() {
        use std::io::{Read, Seek, SeekFrom};
        let p = std::env::temp_dir().join(format!("vibes-readahead-{}.bin", std::process::id()));
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        std::fs::write(&p, &data).unwrap();
        let mut r = super::ReadAhead::open(&p).unwrap();
        // straight away (mostly from the file), then jumping about while it is read in
        for &(at, n) in &[(0u64, 1000usize), (2_999_000, 1000), (1_234_567, 70_000), (10, 5), (2_000_000, 600_000)] {
            r.seek(SeekFrom::Start(at)).unwrap();
            let mut got = vec![0u8; n];
            r.read_exact(&mut got).unwrap();
            assert_eq!(got, &data[at as usize..at as usize + n]);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        r.seek(SeekFrom::Start(0)).unwrap();
        let mut all = vec![];
        r.read_to_end(&mut all).unwrap();
        assert!(all == data);
        assert_eq!(r.seek(SeekFrom::End(-10)).unwrap(), data.len() as u64 - 10);
        drop(r);
        let _ = std::fs::remove_file(&p);
    }

    /// VIBES_DECODE=file;file: decodes them the way they are played, silently, and says how long.
    #[test]
    #[ignore]
    fn decode_silently() {
        use rodio::Source;
        for f in std::env::var("VIBES_DECODE").unwrap_or_default().split(';').filter(|f| !f.is_empty()) {
            let t = std::time::Instant::now();
            let mut s = super::open(std::path::Path::new(f)).unwrap();
            let opened = t.elapsed().as_secs_f64() * 1000.0;
            let (rate, ch) = (s.sample_rate().get() as f64, s.channels().get() as f64);
            let total = s.total_duration();
            s.try_seek(std::time::Duration::from_secs(60)).unwrap();
            let n = s.count();
            println!("decoded {f}: opened in {opened:.0} ms, {:.1} s after the 1:00 mark of {total:?}, all in {:.0} ms", n as f64 / rate / ch, t.elapsed().as_secs_f64() * 1000.0);
        }
    }

    #[test]
    #[ignore]
    /// `VIBES_PROBE=file1:file2 cargo test probe -- --ignored --nocapture`
    fn probe() {
        let files = std::env::var("VIBES_PROBE").unwrap_or_default();
        let mut a = super::Audio::new(0.05);
        for f in files.split(':').filter(|f| !f.is_empty()) {
            let r = a.play_file(std::path::Path::new(f));
            std::thread::sleep(std::time::Duration::from_millis(1200));
            println!("{f}\n  -> {r:?}  pos {:.2}s  empty {}", a.pos(), a.finished());
        }
    }
    /// `VIBES_CUE_PROBE=path/to/album.flac#03 cargo test cue_probe -- --ignored --nocapture`:
    /// opens one song of a CUE sheet without playing it, and counts its samples.
    #[test]
    #[ignore]
    fn cue_probe() {
        use rodio::Source;
        let p = std::env::var("VIBES_CUE_PROBE").unwrap_or_default();
        let mut s = super::open(std::path::Path::new(&p)).expect("opens");
        let per = s.sample_rate().get() as f64 * s.channels().get() as f64;
        println!("length {:?}", s.total_duration());
        let n = s.by_ref().count();
        println!("played {:.2}s", n as f64 / per);
        s.try_seek(std::time::Duration::from_secs(200)).expect("seeks");
        println!("after seeking to 200s, {:.2}s left", s.count() as f64 / per);
    }
}
