//! Dolby Digital (AC-3) and Dolby Digital Plus (E-AC-3) in MP4 / M4A files, which symphonia
//! can't decode. That includes Dolby Atmos music: its 5.1 core is decoded (the Atmos objects
//! need Dolby's own decoder) and mixed down to stereo.

use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate, Source};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

/// Where each MP4 sample (one or more syncframes) sits in the file, and when it starts.
#[derive(Debug, Default)]
struct Index {
    offsets: Vec<u64>,
    sizes: Vec<u32>,
    starts: Vec<u64>, // in `timescale` units
    timescale: u32,
    end: u64,
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// The boxes directly inside `b`.
fn boxes(b: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = vec![];
    let mut at = 0;
    while let Some(size) = be32(b, at) {
        let Some(kind) = b.get(at + 4..at + 8) else { break };
        let (head, size) = match size {
            0 => (8, (b.len() - at) as u64),
            1 => (16, be64(b, at + 8).unwrap_or(0)),
            s => (8, s as u64),
        };
        if size < head as u64 || at as u64 + size > b.len() as u64 {
            break;
        }
        out.push((kind.try_into().unwrap_or_default(), &b[at + head..at + size as usize]));
        at += size as usize;
    }
    out
}

fn child<'a>(b: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(b).into_iter().find(|(k, _)| k == kind).map(|(_, d)| d)
}

fn path<'a>(mut b: &'a [u8], kinds: &[&[u8; 4]]) -> Option<&'a [u8]> {
    for k in kinds {
        b = child(b, k)?;
    }
    Some(b)
}

/// Read the `moov` box: it can sit before or after the audio.
fn read_moov(f: &mut File) -> Option<Vec<u8>> {
    let len = f.metadata().ok()?.len();
    let mut at = 0u64;
    while at + 8 <= len {
        let mut h = [0u8; 16];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut h[..8]).ok()?;
        let (mut size, mut head) = (be32(&h, 0)? as u64, 8u64);
        if size == 1 {
            f.read_exact(&mut h[8..]).ok()?;
            (size, head) = (be64(&h, 8)?, 16);
        } else if size == 0 {
            size = len - at;
        }
        if size < head {
            return None;
        }
        if &h[4..8] == b"moov" {
            if size > 64 << 20 {
                return None;
            }
            let mut b = vec![0; (size - head) as usize];
            f.read_exact(&mut b).ok()?;
            return Some(b);
        }
        at += size;
    }
    None
}

/// The first AC-3 / E-AC-3 track of an MP4 file.
fn index(moov: &[u8]) -> Option<Index> {
    for (kind, trak) in boxes(moov) {
        if &kind != b"trak" {
            continue;
        }
        let Some(stbl) = path(trak, &[b"mdia", b"minf", b"stbl"]) else { continue };
        let Some(stsd) = child(stbl, b"stsd") else { continue };
        if !matches!(stsd.get(12..16), Some(b"ec-3") | Some(b"ac-3")) {
            continue;
        }
        let mdhd = path(trak, &[b"mdia", b"mdhd"])?;
        let timescale = be32(mdhd, if mdhd[0] == 1 { 20 } else { 12 })?;

        let stsz = child(stbl, b"stsz")?;
        let (fixed, count) = (be32(stsz, 4)?, be32(stsz, 8)? as usize);
        let sizes: Vec<u32> = if fixed != 0 {
            vec![fixed; count]
        } else {
            (0..count).map(|i| be32(stsz, 12 + 4 * i)).collect::<Option<_>>()?
        };

        let chunks: Vec<u64> = if let Some(stco) = child(stbl, b"stco") {
            (0..be32(stco, 4)? as usize).map(|i| be32(stco, 8 + 4 * i).map(u64::from)).collect::<Option<_>>()?
        } else {
            let co64 = child(stbl, b"co64")?;
            (0..be32(co64, 4)? as usize).map(|i| be64(co64, 8 + 8 * i)).collect::<Option<_>>()?
        };

        // samples per chunk, in runs that start at a (1-based) chunk number
        let stsc = child(stbl, b"stsc")?;
        let runs: Vec<(u32, u32)> =
            (0..be32(stsc, 4)? as usize).map(|i| Some((be32(stsc, 8 + 12 * i)?, be32(stsc, 12 + 12 * i)?))).collect::<Option<_>>()?;
        let mut offsets = Vec::with_capacity(count);
        for (ci, &start) in chunks.iter().enumerate() {
            let per = runs.iter().rev().find(|r| r.0 as usize <= ci + 1).map(|r| r.1).unwrap_or(0);
            let mut off = start;
            for _ in 0..per {
                let Some(&size) = sizes.get(offsets.len()) else { break };
                offsets.push(off);
                off += size as u64;
            }
        }

        let stts = child(stbl, b"stts")?;
        let mut starts = Vec::with_capacity(count);
        let mut t = 0u64;
        for i in 0..be32(stts, 4)? as usize {
            let (n, delta) = (be32(stts, 8 + 8 * i)?, be32(stts, 12 + 8 * i)?);
            for _ in 0..n {
                starts.push(t);
                t += delta as u64;
            }
        }
        let n = offsets.len().min(sizes.len()).min(starts.len());
        if n == 0 || timescale == 0 {
            return None;
        }
        let mut sizes = sizes;
        offsets.truncate(n);
        sizes.truncate(n);
        starts.truncate(n);
        return Some(Index { offsets, sizes, starts, timescale, end: t });
    }
    None
}

/// Mix the decoded channels (WAV order: L R C LFE Ls Rs, minus what the stream lacks) into
/// interleaved stereo. The LFE is left out, as stereo downmixes usually do.
fn downmix(h: &filmcraft_ac3::Header, ch: &[Vec<f32>], out: &mut Vec<f32>) {
    const C: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let n = ch.first().map(|c| c.len()).unwrap_or(0);
    // (left gain, right gain) for each channel, in the order the decoder returns them
    let mut gains: Vec<(f32, f32)> = match h.acmod {
        0 => vec![(1.0, 0.0), (0.0, 1.0)], // two mono programs: one each side
        1 => vec![(C, C)],
        2 => vec![(1.0, 0.0), (0.0, 1.0)],
        3 => vec![(1.0, 0.0), (0.0, 1.0), (C, C)],
        4 => vec![(1.0, 0.0), (0.0, 1.0), (0.5, 0.5)],
        5 => vec![(1.0, 0.0), (0.0, 1.0), (C, C), (0.5, 0.5)],
        6 => vec![(1.0, 0.0), (0.0, 1.0), (C, 0.0), (0.0, C)],
        _ => vec![(1.0, 0.0), (0.0, 1.0), (C, C), (C, 0.0), (0.0, C)],
    };
    if h.lfeon {
        let at = if matches!(h.acmod, 3 | 5 | 7) { 3 } else { 2 }.min(gains.len());
        gains.insert(at, (0.0, 0.0));
    }
    // Scaling for the worst case (every channel at full scale together) makes these mixes about
    // 8 dB too quiet: most of the music is in L and R. Scale for the power instead, and let the
    // limiter catch the rare peak that goes over.
    let norm = 1.0 / gains.iter().map(|g| g.0 * g.0).sum::<f32>().sqrt().max(1.0);
    out.reserve(n * 2);
    for i in 0..n {
        let (mut l, mut r) = (0.0, 0.0);
        for (c, g) in ch.iter().zip(&gains) {
            let x = c.get(i).copied().unwrap_or(0.0);
            l += x * g.0;
            r += x * g.1;
        }
        out.push(limit(l * norm));
        out.push(limit(r * norm));
    }
}

/// Leaves everything below 0.9 alone and bends louder peaks smoothly under 1.0.
fn limit(x: f32) -> f32 {
    const KNEE: f32 = 0.9;
    let a = x.abs();
    if a <= KNEE { x } else { x.signum() * (KNEE + (1.0 - KNEE) * ((a - KNEE) / (1.0 - KNEE)).tanh()) }
}

pub struct DolbySource {
    file: File,
    idx: Index,
    next: usize,
    dec: filmcraft_ac3::Decoder,
    buf: Vec<f32>,
    pos: usize,
    rate: u32,
    raw: Vec<u8>,
    failed: usize,
    bad: usize,
}

impl DolbySource {
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let moov = read_moov(&mut file).ok_or("no MP4 index")?;
        let idx = index(&moov).ok_or("no Dolby audio track")?;
        let mut s = Self { file, idx, next: 0, dec: filmcraft_ac3::Decoder::new(), buf: vec![], pos: 0, rate: 48000, raw: vec![], failed: 0, bad: 0 };
        // the first frame must decode, or this file is a kind we can't play
        let first = s.decode(0)?;
        s.rate = first;
        s.next = 1;
        Ok(s)
    }

    /// Decode MP4 sample `i` into `buf` and return its sample rate.
    fn decode(&mut self, i: usize) -> Result<u32, String> {
        self.buf.clear();
        self.pos = 0;
        let size = self.idx.sizes[i] as usize;
        self.raw.resize(size, 0);
        self.file.seek(SeekFrom::Start(self.idx.offsets[i])).map_err(|e| e.to_string())?;
        self.file.read_exact(&mut self.raw).map_err(|e| e.to_string())?;
        let mut rate = 0;
        let mut at = 0;
        // one sample can hold several syncframes: the main program plus extra substreams
        while at < size {
            let h = filmcraft_ac3::parse_header(&self.raw[at..]).map_err(|e| e.to_string())?;
            let end = (at + h.frame_bytes.max(1)).min(size);
            if h.is_primary() {
                let d = self.dec.decode(&self.raw[at..end]).map_err(|e| e.to_string())?;
                downmix(&d.header, &d.channels, &mut self.buf);
                rate = d.header.sample_rate;
            }
            at = end;
        }
        if rate == 0 { Err("no main program".into()) } else { Ok(rate) }
    }

    /// Decodes every frame of a Dolby file, for the file check: (frames, how many broken, the
    /// time of the first broken one, the song's length).
    pub fn check(path: &Path) -> Result<(usize, usize, Option<f64>, f64), String> {
        let mut s = Self::open(path)?;
        let n = s.idx.offsets.len();
        let (mut bad, mut first) = (0, None);
        for i in 1..n {
            if s.decode(i).is_err() {
                bad += 1;
                first.get_or_insert(s.secs(i));
            }
        }
        Ok((n, bad, first, s.secs(n)))
    }

    fn secs(&self, i: usize) -> f64 {
        self.idx.starts.get(i).copied().unwrap_or(self.idx.end) as f64 / self.idx.timescale as f64
    }
}

impl Iterator for DolbySource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        while self.pos >= self.buf.len() {
            if self.next >= self.idx.offsets.len() {
                return None;
            }
            let i = self.next;
            self.next += 1;
            if self.decode(i).is_err() {
                // a damaged frame plays as silence of the same length; give up if they keep coming
                self.failed += 1;
                self.bad += 1;
                if self.failed > 50 {
                    return None;
                }
                let frames = ((self.secs(i + 1) - self.secs(i)) * self.rate as f64).round() as usize;
                self.buf.resize(frames.min(6144) * 2, 0.0);
            } else {
                self.failed = 0;
            }
        }
        let x = self.buf[self.pos];
        self.pos += 1;
        Some(x)
    }
}

impl Source for DolbySource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap_or(ChannelCount::MIN)
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.rate).unwrap_or(SampleRate::MIN)
    }
    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f64(self.secs(usize::MAX)))
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let t = (pos.as_secs_f64() * self.idx.timescale as f64) as u64;
        let k = self.idx.starts.partition_point(|&s| s <= t).saturating_sub(1);
        self.dec.reset();
        // decode the frame before first: each frame overlaps the previous one
        if k > 0 {
            let _ = self.decode(k - 1);
        }
        self.next = k + 1;
        if self.decode(k).is_err() {
            self.buf.clear();
            self.pos = 0;
            return Ok(());
        }
        let skip = ((pos.as_secs_f64() - self.secs(k)).max(0.0) * self.rate as f64) as usize * 2;
        self.pos = skip.min(self.buf.len());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(body);
        v
    }

    fn words(w: &[u32]) -> Vec<u8> {
        w.iter().flat_map(|x| x.to_be_bytes()).collect()
    }

    #[test]
    fn finds_every_sample_of_an_mp4_track() {
        // 5 samples in chunks of 2, 2, 1; sizes 10..14; 1536 ticks each at 48 kHz
        let mut stsd = words(&[0, 1, 36]);
        stsd.extend_from_slice(b"ec-3");
        stsd.extend_from_slice(&[0; 28]);
        let stbl = [
            bx(b"stsd", &stsd),
            bx(b"stts", &words(&[0, 1, 5, 1536])),
            bx(b"stsc", &words(&[0, 2, 1, 2, 1, 3, 1, 1])),
            bx(b"stsz", &words(&[0, 0, 5, 10, 11, 12, 13, 14])),
            bx(b"stco", &words(&[0, 3, 1000, 2000, 3000])),
        ]
        .concat();
        let mdhd = words(&[0, 0, 0, 48000, 7680, 0]);
        let mdia = [bx(b"mdhd", &mdhd), bx(b"minf", &bx(b"stbl", &stbl))].concat();
        let moov = bx(b"trak", &bx(b"mdia", &mdia));
        let idx = index(&moov).unwrap();
        assert_eq!(idx.offsets, [1000, 1010, 2000, 2012, 3000]);
        assert_eq!(idx.sizes, [10, 11, 12, 13, 14]);
        assert_eq!(idx.starts, [0, 1536, 3072, 4608, 6144]);
        assert_eq!((idx.timescale, idx.end), (48000, 7680));
    }

    #[test]
    fn downmix_keeps_the_centre_and_stays_in_range() {
        let h = filmcraft_ac3::Header {
            sample_rate: 48000,
            bitrate_kbps: 0,
            frame_bytes: 0,
            bsid: 16,
            acmod: 7,
            lfeon: true,
            blocks: 6,
            strmtyp: 0,
            substreamid: 0,
        };
        // L R C LFE Ls Rs, all at full scale
        let ch = vec![vec![1.0f32]; 6];
        let mut out = vec![];
        downmix(&h, &ch, &mut out);
        assert!(out.iter().all(|x| x.abs() <= 1.0), "{out:?}");
        assert_eq!(limit(0.5), 0.5);
        assert!(limit(-3.0) >= -1.0 && limit(-1.2) > -1.0 && limit(0.95) < 0.95 && limit(0.95) > 0.9);
        // centre alone reaches both sides equally
        let mut c = vec![vec![0.0f32]; 6];
        c[2][0] = 1.0;
        out.clear();
        downmix(&h, &c, &mut out);
        assert!(out[0] > 0.2 && (out[0] - out[1]).abs() < 1e-6, "{out:?}");
        // the LFE is left out
        let mut lfe = vec![vec![0.0f32]; 6];
        lfe[3][0] = 1.0;
        out.clear();
        downmix(&h, &lfe, &mut out);
        assert_eq!(out, [0.0, 0.0]);
    }

    /// Decodes the Dolby files under the Music folder (read-only): `cargo test --release dolby -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_files() {
        let music = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap()).join("Music");
        for e in walkdir::WalkDir::new(music).into_iter().flatten() {
            let p = e.path();
            if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("m4a") || x.eq_ignore_ascii_case("mp4")) {
                continue;
            }
            if rodio::Decoder::try_from(File::open(p).unwrap()).is_ok() {
                continue;
            }
            let t0 = std::time::Instant::now();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            match DolbySource::open(p) {
                Err(e) => println!("{name}: can't open: {e}"),
                Ok(mut s) => {
                    let dur = s.total_duration().unwrap().as_secs_f32();
                    let rate = s.rate;
                    let (mut n, mut peak, mut sq) = (0usize, 0f32, 0f64);
                    for x in s.by_ref() {
                        n += 1;
                        peak = peak.max(x.abs());
                        sq += (x * x) as f64;
                    }
                    let mut s2 = DolbySource::open(p).unwrap();
                    s2.try_seek(Duration::from_secs_f32(dur / 2.0)).unwrap();
                    let after_seek = s2.by_ref().take(rate as usize * 2).count();
                    println!(
                        "{name}: {:.1}s of {dur:.1}s decoded in {:?}, bad frames {}, peak {peak:.3}, rms {:.4}, seek ok {}",
                        n as f32 / 2.0 / rate as f32,
                        t0.elapsed(),
                        s.bad,
                        (sq / n.max(1) as f64).sqrt(),
                        after_seek == rate as usize * 2
                    );
                }
            }
        }
    }
}
