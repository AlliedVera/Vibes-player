//! Splitting a single-file album (one FLAC or WAV with a CUE sheet beside it) into a file per
//! song. The songs are written as FLAC, lossless, by the small encoder below (fixed predictors
//! and Rice codes, as the FLAC format describes them), so no outside tool is needed. The single
//! file and its sheet are kept, moved into a ".original" folder that the library leaves out.

use crate::library::{self, TagEdit, Track};
use rodio::Source;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;

/// Samples per channel in a FLAC frame.
const BLOCK: usize = 4096;
/// The folder the single file goes into once split.
pub const ORIGINAL: &str = ".original";

// ---------------------------------------------------------------- bits

struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn new() -> Self {
        Bits { out: Vec::new(), acc: 0, n: 0 }
    }
    /// The low `bits` (32 at most) of `v`.
    fn put(&mut self, v: u64, bits: u32) {
        if bits == 0 {
            return;
        }
        self.acc = (self.acc << bits) | (v & ((1u64 << bits) - 1));
        self.n += bits;
        while self.n >= 8 {
            self.n -= 8;
            self.out.push((self.acc >> self.n) as u8);
        }
        self.acc &= (1u64 << self.n) - 1;
    }
    /// `q` zeros and a one.
    fn unary(&mut self, mut q: u64) {
        while q >= 32 {
            self.put(0, 32);
            q -= 32;
        }
        self.put(1, q as u32 + 1);
    }
    fn align(&mut self) {
        if self.n > 0 {
            self.put(0, 8 - self.n);
        }
    }
}

fn crc8(d: &[u8]) -> u8 {
    let mut c = 0u8;
    for &b in d {
        c ^= b;
        for _ in 0..8 {
            c = if c & 0x80 != 0 { (c << 1) ^ 0x07 } else { c << 1 };
        }
    }
    c
}

fn crc16(d: &[u8]) -> u16 {
    let mut c = 0u16;
    for &b in d {
        c ^= (b as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x8005 } else { c << 1 };
        }
    }
    c
}

/// A frame number the way FLAC writes it: like UTF-8.
fn utf8_num(b: &mut Bits, v: u64) {
    if v < 0x80 {
        b.put(v, 8);
        return;
    }
    let mut bytes = 2;
    while v >= 1u64 << (5 * bytes + 1) {
        bytes += 1;
    }
    let lead = (0xFFu64 << (8 - bytes)) & 0xFF;
    b.put(lead | (v >> (6 * (bytes - 1))), 8);
    for i in (0..bytes - 1).rev() {
        b.put(0x80 | ((v >> (6 * i)) & 0x3F), 8);
    }
}

// ---------------------------------------------------------------- the encoder

/// What is left once a fixed predictor of `order` (0 to 4) has guessed each sample.
fn residual(x: &[i64], order: usize) -> Vec<i64> {
    (order..x.len())
        .map(|i| match order {
            0 => x[i],
            1 => x[i] - x[i - 1],
            2 => x[i] - 2 * x[i - 1] + x[i - 2],
            3 => x[i] - 3 * x[i - 1] + 3 * x[i - 2] - x[i - 3],
            _ => x[i] - 4 * x[i - 1] + 6 * x[i - 2] - 4 * x[i - 3] + x[i - 4],
        })
        .collect()
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

/// The best Rice parameter for these values, and the bits they then take.
fn rice(u: &[u64]) -> (u32, u64) {
    let n = u.len().max(1) as u64;
    let mean = u.iter().sum::<u64>() / n;
    let guess = (if mean == 0 { 0 } else { 63 - mean.leading_zeros() }).min(14);
    (guess.saturating_sub(1)..=(guess + 1).min(14))
        .map(|k| (k, u.iter().map(|&v| (v >> k) + 1 + k as u64).sum::<u64>()))
        .min_by_key(|&(_, c)| c)
        .unwrap_or((0, 0))
}

/// The lowest-cost way to split the residual into partitions, each with its own parameter.
fn partitions(u: &[u64], block: usize, order: usize) -> (u32, Vec<u32>, u64) {
    let mut best: Option<(u32, Vec<u32>, u64)> = None;
    for p in 0..=8u32 {
        let parts = 1usize << p;
        if block % parts != 0 || block / parts <= order {
            break;
        }
        let size = block / parts;
        let mut ks = vec![];
        let mut cost = 0;
        let mut at = 0;
        for i in 0..parts {
            let len = if i == 0 { size - order } else { size };
            let (k, c) = rice(&u[at..at + len]);
            ks.push(k);
            cost += c + 4;
            at += len;
        }
        if best.as_ref().is_none_or(|b| cost < b.2) {
            best = Some((p, ks, cost));
        }
    }
    best.unwrap_or((0, vec![0], 0))
}

/// The cheapest fixed predictor for these samples, by the sum of what it leaves.
fn best_order(x: &[i64]) -> (usize, u64) {
    (0..=4.min(x.len().saturating_sub(1)))
        .map(|o| (o, residual(x, o).iter().map(|v| v.unsigned_abs()).sum::<u64>()))
        .min_by_key(|&(_, s)| s)
        .unwrap_or((0, 0))
}

fn subframe(b: &mut Bits, x: &[i64], bps: u32) {
    if x.iter().all(|&v| v == x[0]) {
        b.put(0, 8); // constant
        b.put(x[0] as u64, bps);
        return;
    }
    let (order, _) = best_order(x);
    let u: Vec<u64> = residual(x, order).into_iter().map(zigzag).collect();
    let (p, ks, cost) = partitions(&u, x.len(), order);
    if order as u64 * bps as u64 + 6 + cost >= x.len() as u64 * bps as u64 {
        b.put(0b0000_0010, 8); // verbatim
        for &v in x {
            b.put(v as u64, bps);
        }
        return;
    }
    b.put((0b001000 | order as u64) << 1, 8); // fixed, of this order
    for &v in &x[..order] {
        b.put(v as u64, bps);
    }
    b.put(0, 2); // 4-bit Rice parameters
    b.put(p as u64, 4);
    let size = x.len() >> p;
    let mut at = 0;
    for (i, &k) in ks.iter().enumerate() {
        let len = if i == 0 { size - order } else { size };
        b.put(k as u64, 4);
        for &v in &u[at..at + len] {
            b.unary(v >> k);
            b.put(v, k);
        }
        at += len;
    }
}

/// A FLAC file written as the samples come.
pub struct Encoder {
    out: Vec<u8>,
    chans: Vec<Vec<i64>>,
    rate: u32,
    bps: u32,
    frames: u64,
    samples: u64,
    min_frame: u32,
    max_frame: u32,
}

impl Encoder {
    pub fn new(channels: usize, rate: u32, bps: u32) -> Self {
        Encoder { out: vec![], chans: vec![Vec::with_capacity(BLOCK); channels], rate, bps, frames: 0, samples: 0, min_frame: u32::MAX, max_frame: 0 }
    }

    /// One sample of each channel.
    pub fn push(&mut self, s: &[i64]) {
        for (c, &v) in self.chans.iter_mut().zip(s) {
            c.push(v);
        }
        if self.chans[0].len() == BLOCK {
            self.frame();
        }
    }

    fn frame(&mut self) {
        let n = self.chans[0].len();
        if n == 0 {
            return;
        }
        let bps = self.bps;
        let mut b = Bits::new();
        b.put(0xFFF8, 16); // sync, fixed block size
        let code = if n == BLOCK { 12 } else { 7 };
        b.put(code, 4);
        b.put(0, 4); // sample rate: as in the header
        // two channels: whichever of left/right, left/side, right/side or mid/side is cheapest
        let mut subs: Vec<(Vec<i64>, u32)> = vec![];
        if self.chans.len() == 2 {
            let (l, r) = (&self.chans[0], &self.chans[1]);
            let side: Vec<i64> = l.iter().zip(r).map(|(a, b)| a - b).collect();
            let mid: Vec<i64> = l.iter().zip(r).map(|(a, b)| (a + b) >> 1).collect();
            let (cl, cr, cs, cm) = (best_order(l).1, best_order(r).1, best_order(&side).1, best_order(&mid).1);
            let choices = [(cl + cr, 0b0001u64), (cl + cs, 0b1000), (cs + cr, 0b1001), (cm + cs, 0b1010)];
            let (_, ca) = choices.iter().copied().min_by_key(|&(c, _)| c).unwrap();
            b.put(ca, 4);
            subs = match ca {
                0b1000 => vec![(l.clone(), bps), (side, bps + 1)],
                0b1001 => vec![(side, bps + 1), (r.clone(), bps)],
                0b1010 => vec![(mid, bps), (side, bps + 1)],
                _ => vec![(l.clone(), bps), (r.clone(), bps)],
            };
        } else {
            b.put(self.chans.len() as u64 - 1, 4);
            for c in &self.chans {
                subs.push((c.clone(), bps));
            }
        }
        b.put(0, 3); // sample size: as in the header
        b.put(0, 1);
        utf8_num(&mut b, self.frames);
        if code == 7 {
            b.put(n as u64 - 1, 16);
        }
        let crc = crc8(&b.out);
        b.put(crc as u64, 8);
        for (x, bits) in &subs {
            subframe(&mut b, x, *bits);
        }
        b.align();
        let crc = crc16(&b.out);
        b.put(crc as u64, 16);
        let len = b.out.len() as u32;
        self.min_frame = self.min_frame.min(len);
        self.max_frame = self.max_frame.max(len);
        self.out.extend_from_slice(&b.out);
        self.frames += 1;
        self.samples += n as u64;
        for c in &mut self.chans {
            c.clear();
        }
    }

    /// The whole file.
    pub fn finish(mut self) -> Vec<u8> {
        self.frame();
        let mut h = Bits::new();
        h.out.extend_from_slice(b"fLaC");
        h.put(0x80, 8); // the last block, STREAMINFO
        h.put(34, 24);
        let bs = if self.frames > 1 { BLOCK as u64 } else { self.samples.max(16) };
        h.put(bs, 16);
        h.put(bs, 16);
        h.put(if self.max_frame > 0 { self.min_frame as u64 } else { 0 }, 24);
        h.put(self.max_frame as u64, 24);
        h.put(self.rate as u64, 20);
        h.put(self.chans.len() as u64 - 1, 3);
        h.put(self.bps as u64 - 1, 5);
        h.put(self.samples >> 32, 4);
        h.put(self.samples & 0xFFFF_FFFF, 32);
        for _ in 0..4 {
            h.put(0, 32); // no MD5
        }
        h.out.extend_from_slice(&self.out);
        h.out
    }
}

// ---------------------------------------------------------------- splitting

/// Lossless files that can be split without losing anything.
pub fn can_split(file: &Path) -> bool {
    let ext = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    ["flac", "wav", "wave", "aif", "aiff"].contains(&ext.as_str())
}

pub struct Job {
    pub file: PathBuf,
    pub done: Arc<AtomicU64>,
    pub total: u64,
    pub stop: Arc<AtomicBool>,
    /// the song paths ("Album.flac#03") and the files they are now
    pub rx: Receiver<Result<Vec<(PathBuf, PathBuf)>, String>>,
}

/// Starts splitting `file` into the songs `songs` (its CUE songs, from the library) on a thread.
pub fn start(file: PathBuf, songs: Vec<Track>, ctx: eframe::egui::Context) -> Job {
    let done = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let total = songs.iter().map(|t| t.secs as u64).sum::<u64>().max(1);
    let (tx, rx) = std::sync::mpsc::channel();
    let (d2, s2, f2) = (done.clone(), stop.clone(), file.clone());
    std::thread::Builder::new()
        .name("split".into())
        .spawn(move || {
            let r = run(&f2, songs, &d2, &s2);
            let _ = tx.send(r);
            ctx.request_repaint();
        })
        .ok();
    Job { file, done, total, stop, rx }
}

fn bit_depth(file: &Path) -> Option<u32> {
    use lofty::file::AudioFile;
    let tf = lofty::read_from_path(file).ok()?;
    tf.properties().bit_depth().map(u32::from)
}

/// A file name for a song: "03 - Title.flac".
fn song_name(t: &Track) -> String {
    crate::tidy::clean(&format!("{:02} - {}", t.track, t.title))
}

fn run(file: &Path, mut songs: Vec<Track>, done: &AtomicU64, stop: &AtomicBool) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    if !can_split(file) {
        return Err("Only lossless files (FLAC, WAV, AIFF) are split: a compressed file would lose quality when written again.".into());
    }
    let sheet = crate::cue::sheet_for(file).ok_or("its CUE sheet is gone")?;
    let dir = file.parent().ok_or("no folder")?.to_path_buf();
    songs.sort_by_key(|t| t.track);
    let bps = bit_depth(file).unwrap_or(16);
    if !(8..=24).contains(&bps) {
        return Err(format!("{bps}-bit audio can't be split"));
    }
    let src = crate::audio::open_file(file)?;
    let ch = src.channels().get() as usize;
    let rate = src.sample_rate().get();
    let scale = (1i64 << (bps - 1)) as f64;
    let (lo, hi) = (-(1i64 << (bps - 1)), (1i64 << (bps - 1)) - 1);
    // where each song starts, in samples
    let starts: Vec<(u32, u64)> = sheet.songs.iter().map(|s| (s.n, (s.start * rate as f64).round() as u64)).collect();

    let mut made: Vec<(PathBuf, PathBuf)> = vec![];
    let mut written: Vec<PathBuf> = vec![];
    let mut at: u64 = 0; // sample frame
    let mut cur: Option<(usize, Encoder)> = None;
    let mut frame = vec![0i64; ch];
    let mut k = 0;
    let mut begun = 0; // songs started so far
    let finish = |i: usize, enc: Encoder, made: &mut Vec<(PathBuf, PathBuf)>, written: &mut Vec<PathBuf>| -> Result<(), String> {
        let n = starts[i].0;
        let t = songs.iter().find(|t| t.track == n).cloned().unwrap_or_else(|| Track { title: format!("Track {n}"), track: n, ..Default::default() });
        let mut out = dir.join(format!("{}.flac", song_name(&t)));
        let mut c = 2;
        while out.exists() {
            out = dir.join(format!("{} ({c}).flac", song_name(&t)));
            c += 1;
        }
        std::fs::write(&out, enc.finish()).map_err(|e| format!("{}: {e}", out.display()))?;
        written.push(out.clone());
        let e = TagEdit {
            title: Some(t.title.clone()),
            artist: Some(t.artist.clone()),
            album: Some(t.album.clone()),
            album_artist: Some(t.album_artist.clone()),
            genre: Some(t.genre.clone()),
            year: Some(t.year),
            track: Some(n),
            disc: (t.disc > 0).then_some(t.disc),
            ..Default::default()
        };
        library::write_tags(&out, &e).map_err(|e| format!("{}: {e}", out.display()))?;
        made.push((crate::cue::song_path(file, n), out));
        Ok(())
    };
    let fail = |written: &[PathBuf], e: String| -> Result<Vec<(PathBuf, PathBuf)>, String> {
        for w in written {
            let _ = std::fs::remove_file(w);
        }
        Err(e)
    };
    for s in src {
        frame[k] = ((s as f64) * scale).round().clamp(lo as f64, hi as f64) as i64;
        k += 1;
        if k < ch {
            continue;
        }
        k = 0;
        // into the next song?
        while begun < starts.len() && starts[begun].1 <= at {
            begun += 1;
        }
        if let Some(i) = begun.checked_sub(1) {
            if cur.as_ref().map(|c| c.0) != Some(i) {
                if let Some((j, enc)) = cur.take() {
                    if let Err(e) = finish(j, enc, &mut made, &mut written) {
                        return fail(&written, e);
                    }
                }
                cur = Some((i, Encoder::new(ch, rate, bps)));
            }
            if let Some((_, enc)) = cur.as_mut() {
                enc.push(&frame);
            }
        }
        at += 1;
        if at % rate as u64 == 0 {
            done.store(at / rate as u64, Ordering::Relaxed);
            if stop.load(Ordering::Relaxed) {
                return fail(&written, "Stopped".into());
            }
        }
    }
    if let Some((j, enc)) = cur.take() {
        if let Err(e) = finish(j, enc, &mut made, &mut written) {
            return fail(&written, e);
        }
    }
    if made.len() < sheet.songs.len() {
        return fail(&written, format!("only {} of {} songs were found in the file", made.len(), sheet.songs.len()));
    }
    // the single file and its sheet and log go into .original, out of the library
    let keep = dir.join(ORIGINAL);
    std::fs::create_dir_all(&keep).map_err(|e| e.to_string())?;
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut along = vec![file.to_path_buf()];
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let p = e.path();
        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ext == "cue" || (ext == "log" && p.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase() == stem)) {
            // a sheet for this file only
            if ext == "cue" && crate::cue::sheet_for(file).is_none() {
                continue;
            }
            along.push(p);
        }
    }
    for p in along {
        if let Some(n) = p.file_name() {
            let _ = std::fs::rename(&p, keep.join(n));
        }
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up song, encoded and read back by the decoder Vibes plays with: every sample the same.
    #[test]
    fn flac_round_trip() {
        for (bps, ch) in [(16u32, 2usize), (24, 2), (16, 1)] {
            let rate = 44100;
            let n = BLOCK * 3 + 1234;
            let scale = (1i64 << (bps - 1)) as f64 * 0.6;
            let mut enc = Encoder::new(ch, rate, bps);
            let mut want = vec![];
            let mut seed = 7u64;
            for i in 0..n {
                let mut s = vec![];
                for c in 0..ch {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    let noise = ((seed >> 40) as i64 % 200) - 100;
                    let v = if i > 5000 && i < 9000 { 17 } else { ((i as f64 * (0.01 + c as f64 * 0.003)).sin() * scale) as i64 + noise };
                    s.push(v);
                }
                want.extend(s.iter().copied());
                enc.push(&s);
            }
            let bytes = enc.finish();
            let path = std::env::temp_dir().join(format!("vibes-flac-{}-{bps}-{ch}.flac", std::process::id()));
            std::fs::write(&path, &bytes).unwrap();
            let src = crate::audio::open_file(&path).expect("decodes");
            assert_eq!((src.channels().get() as usize, src.sample_rate().get()), (ch, rate));
            let back: Vec<i64> = src.map(|s| (s as f64 * (1i64 << (bps - 1)) as f64).round() as i64).collect();
            assert_eq!(back.len(), want.len(), "{bps} bit, {ch} ch");
            assert!(back == want, "{bps} bit, {ch} ch: samples differ");
            // tags can be written to it
            library::write_tags(&path, &TagEdit { title: Some("Made up".into()), track: Some(3), ..Default::default() }).unwrap();
            let t = library::read_track(&path);
            assert_eq!((t.title.as_str(), t.track), ("Made up", 3));
            assert!(bytes.len() < want.len() * bps as usize / 8, "smaller than raw: {} vs {}", bytes.len(), want.len() * bps as usize / 8);
            let _ = std::fs::remove_file(&path);
        }
    }

    #[test]
    fn frame_numbers() {
        for (v, want) in [(0u64, vec![0u8]), (0x7F, vec![0x7F]), (0x80, vec![0xC2, 0x80]), (0x800, vec![0xE0, 0xA0, 0x80])] {
            let mut b = Bits::new();
            utf8_num(&mut b, v);
            assert_eq!(b.out, want, "{v}");
        }
    }

    /// Splits a real single-file album (a copy: VIBES_SPLIT_PROBE=path to its .flac) and checks a
    /// song against the same stretch of the original, sample for sample.
    #[test]
    #[ignore]
    fn split_probe() {
        let Ok(f) = std::env::var("VIBES_SPLIT_PROBE") else { return };
        let file = PathBuf::from(f);
        let sheet = crate::cue::sheet_for(&file).expect("a sheet");
        let songs = library::cue_tracks(&file, &sheet);
        let t0 = std::time::Instant::now();
        let made = run(&file, songs, &AtomicU64::new(0), &AtomicBool::new(false)).expect("splits");
        eprintln!("split {} songs in {:?}", made.len(), t0.elapsed());
        let orig = file.parent().unwrap().join(ORIGINAL).join(file.file_name().unwrap());
        let whole: Vec<f32> = crate::audio::open_file(&orig).unwrap().collect();
        let src = crate::audio::open_file(&orig).unwrap();
        let (ch, rate) = (src.channels().get() as usize, src.sample_rate().get() as f64);
        let size: u64 = made.iter().map(|(_, p)| std::fs::metadata(p).unwrap().len()).sum();
        eprintln!("songs {} MB, the single file {} MB", size / 1_000_000, std::fs::metadata(&orig).unwrap().len() / 1_000_000);
        for (i, (_, out)) in made.iter().enumerate() {
            let a: Vec<f32> = crate::audio::open_file(out).unwrap().collect();
            let start = (sheet.songs[i].start * rate).round() as usize * ch;
            let end = sheet.songs.get(i + 1).map(|s| (s.start * rate).round() as usize * ch).unwrap_or(whole.len());
            assert_eq!(a.len(), end - start, "song {}", i + 1);
            assert!(a[..] == whole[start..end], "song {} differs", i + 1);
            let t = library::read_track(out);
            eprintln!("{}: {} - {} ({}), {}:{:02}", t.track, t.artist, t.title, t.album, t.secs / 60, t.secs % 60);
        }
    }}
