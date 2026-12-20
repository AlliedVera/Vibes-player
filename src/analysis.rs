//! Listening to songs in the background for their tempo, key and form. The tempo comes from how
//! regularly the sound changes, the key from which notes sound most, and the form from which
//! stretches of the song sound alike: "ABABCB" for verse, chorus, verse, chorus, bridge, chorus.
//! All of it is an estimate; the results are kept, so each song is only listened to once.

use super::*;
use std::collections::HashSet;
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Found {
    pub bpm: f32,
    /// "A minor"
    pub key: String,
    /// "ABABCB"
    pub form: String,
}

impl Found {
    pub fn short(&self) -> String {
        format!("{:.0} BPM  ·  {}", self.bpm, short_key(&self.key))
    }
    pub fn long(&self) -> String {
        format!("Tempo {:.0} BPM  ·  Key {}  ·  Form {}", self.bpm, self.key, self.form)
    }
}

/// "A minor" as "Am", "C major" as "C".
fn short_key(k: &str) -> String {
    match k.split_once(' ') {
        Some((n, "minor")) => format!("{n}m"),
        Some((n, _)) => n.to_string(),
        None => k.to_string(),
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    /// path -> (file's modified time, what was found)
    songs: HashMap<String, (u64, Found)>,
}

type Reply = (PathBuf, u64, Option<Found>);

#[derive(Default)]
pub struct Analysis {
    saved: Saved,
    loaded: bool,
    dirty: bool,
    asked: HashSet<PathBuf>,
    worker: Option<(Sender<PathBuf>, Receiver<Reply>)>,
}

fn file() -> Option<PathBuf> {
    crate::data::data_dir().map(|d| d.join("analysis.json"))
}

impl Analysis {
    fn load(&mut self) {
        if !self.loaded {
            self.loaded = true;
            self.saved = file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        }
    }

    pub fn get(&mut self, t: &Track) -> Option<&Found> {
        self.load();
        self.saved.songs.get(&t.path.to_string_lossy().to_string()).filter(|(m, _)| *m == t.mtime).map(|(_, f)| f)
    }

    /// Asks for songs to be listened to, unless they already were.
    pub fn ask(&mut self, ctx: &egui::Context, tracks: &[&Track]) {
        self.load();
        for t in tracks {
            if self.get(t).is_some() || !self.asked.insert(t.path.clone()) {
                continue;
            }
            let (tx, _) = self.worker.get_or_insert_with(|| spawn(ctx.clone()));
            let _ = tx.send(t.path.clone());
        }
    }

    /// Takes in what the worker has found. True when something new came in.
    pub fn poll(&mut self) -> bool {
        let Some((_, rx)) = &self.worker else { return false };
        let mut any = false;
        while let Ok((path, mtime, found)) = rx.try_recv() {
            if let Some(f) = found {
                self.saved.songs.insert(path.to_string_lossy().to_string(), (mtime, f));
                self.dirty = true;
                any = true;
            }
        }
        if any {
            self.save();
        }
        any
    }

    fn save(&mut self) {
        if !self.dirty {
            return;
        }
        if let (Some(f), Ok(bytes)) = (file(), serde_json::to_vec(&self.saved)) {
            if crate::data::write_safely(&f, &bytes).is_ok() {
                self.dirty = false;
            }
        }
    }
}

fn spawn(ctx: egui::Context) -> (Sender<PathBuf>, Receiver<Reply>) {
    let (tx, jobs) = std::sync::mpsc::channel::<PathBuf>();
    let (done, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(p) = jobs.recv() {
            let mtime = std::fs::metadata(crate::cue::real_file(&p)).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            let found = listen(&p);
            if done.send((p, mtime, found)).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
    (tx, rx)
}

/// About 11 kHz is plenty to hear beats and notes, and keeps the work small.
const RATE: f32 = 11025.0;

fn listen(path: &Path) -> Option<Found> {
    let dec = crate::audio::open(path).ok()?;
    let (ch, rate) = (dec.channels().get() as usize, dec.sample_rate().get());
    let step = ((rate as f32 / RATE).round() as usize).max(1);
    let sr = rate as f32 / step as f32;
    // mono, cut down to about 11 kHz, at most 10 minutes
    let mut mono = Vec::with_capacity((sr * 300.0) as usize);
    let (mut acc, mut k, mut frame, mut c) = (0.0f32, 0usize, 0.0f32, 0usize);
    for s in dec.take(rate as usize * ch * 600) {
        frame += s;
        c += 1;
        if c == ch {
            acc += frame / ch as f32;
            frame = 0.0;
            c = 0;
            k += 1;
            if k == step {
                mono.push(acc / step as f32);
                acc = 0.0;
                k = 0;
            }
        }
    }
    analyse(&mono, sr)
}

/// Everything from a mono signal at `sr`.
pub fn analyse(x: &[f32], sr: f32) -> Option<Found> {
    if x.len() < (sr * 8.0) as usize {
        return None;
    }
    let bpm = tempo(x, sr)?;
    let (chroma, energy, hop_s) = chroma_frames(x, sr);
    let total: [f32; 12] = std::array::from_fn(|i| chroma.iter().map(|c| c[i]).sum());
    let key = key_of(&total);
    let form = form_of(&chroma, &energy, hop_s, bpm);
    Some(Found { bpm, key, form })
}

fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect()
}

/// Magnitudes of one frame's spectrum (the first half).
fn spectrum(x: &[f32], at: usize, win: &[f32], re: &mut Vec<f32>, im: &mut Vec<f32>) {
    let n = win.len();
    re.clear();
    re.extend((0..n).map(|i| x.get(at + i).copied().unwrap_or(0.0) * win[i]));
    im.clear();
    im.resize(n, 0.0);
    crate::spectrum::fft(re, im);
    for k in 0..n / 2 {
        re[k] = (re[k] * re[k] + im[k] * im[k]).sqrt();
    }
    re.truncate(n / 2);
}

/// Beats per minute, from how often the sound changes: the onsets of notes and drums repeat at
/// the beat. Tempos near 120 are preferred when two fit about as well (a beat at 70 or 140).
fn tempo(x: &[f32], sr: f32) -> Option<f32> {
    const N: usize = 1024;
    const HOP: usize = 128;
    let win = hann(N);
    let (mut re, mut im) = (vec![], vec![]);
    let top = ((5000.0 / sr) * N as f32) as usize;
    let mut last: Vec<f32> = vec![0.0; N / 2];
    let mut flux = vec![];
    let mut at = 0;
    while at + N <= x.len() {
        spectrum(x, at, &win, &mut re, &mut im);
        let mut f = 0.0;
        for k in 1..top.min(N / 2) {
            let v = (1.0 + 1000.0 * re[k]).ln();
            f += (v - last[k]).max(0.0);
            last[k] = v;
        }
        flux.push(f);
        at += HOP;
    }
    let hop_s = HOP as f32 / sr;
    // what stands out from the moment around it
    let w = (0.4 / hop_s) as usize;
    let mut sum = 0.0;
    let mut onset = vec![0.0; flux.len()];
    for i in 0..flux.len() {
        sum += flux[i];
        if i > w {
            sum -= flux[i - w - 1];
        }
        let mean = sum / (i.min(w) + 1) as f32;
        onset[i] = (flux[i] - mean).max(0.0);
    }
    let acf = |lag: usize| -> f32 { onset.iter().zip(&onset[lag..]).map(|(a, b)| a * b).sum::<f32>() / (onset.len() - lag) as f32 };
    let (lo, hi) = ((60.0 / 200.0 / hop_s) as usize, (60.0 / 55.0 / hop_s) as usize);
    if hi + 2 >= onset.len() {
        return None;
    }
    let scores: Vec<f32> = (0..=hi + 1).map(|l| if l >= lo.saturating_sub(1) { acf(l) } else { 0.0 }).collect();
    let mut best = (0.0, lo);
    for lag in lo..=hi {
        let bpm = 60.0 / (lag as f32 * hop_s);
        let prior = (-0.5 * ((bpm / 120.0).log2() / 0.9).powi(2)).exp();
        // a beat lines up with the one two beats on too
        let s = (scores[lag] + 0.5 * if lag * 2 <= hi + 1 { scores[lag * 2] } else { acf(lag * 2) }) * prior;
        if s > best.0 {
            best = (s, lag);
        }
    }
    if best.0 <= 0.0 {
        return None;
    }
    // between two lags, where the peak would be
    let l = best.1;
    let (a, b, c) = (scores[l - 1], scores[l], scores[l + 1]);
    let d = a - 2.0 * b + c;
    let shift = if d.abs() > 1e-12 { (0.5 * (a - c) / d).clamp(-0.5, 0.5) } else { 0.0 };
    let bpm = 60.0 / ((l as f32 + shift) * hop_s);
    Some((bpm * 2.0).round() / 2.0)
}

/// How much of each of the 12 notes sounds in each stretch of about a third of a second, and
/// how loud the stretch is. Also the length of a stretch in seconds.
fn chroma_frames(x: &[f32], sr: f32) -> (Vec<[f32; 12]>, Vec<f32>, f32) {
    const N: usize = 4096;
    const HOP: usize = 2048;
    let win = hann(N);
    let (mut re, mut im) = (vec![], vec![]);
    // which note each bin of the spectrum belongs to, from about C2 to C7
    let note: Vec<Option<usize>> = (0..N / 2)
        .map(|k| {
            let f = k as f32 * sr / N as f32;
            (65.0..2100.0).contains(&f).then(|| ((12.0 * (f / 440.0).log2()).round() as i32 + 9).rem_euclid(12) as usize)
        })
        .collect();
    let (mut out, mut energy) = (vec![], vec![]);
    let mut at = 0;
    while at + N <= x.len() {
        spectrum(x, at, &win, &mut re, &mut im);
        let mut c = [0.0f32; 12];
        let mut e = 0.0;
        for (k, m) in re.iter().enumerate() {
            e += m * m;
            if let Some(n) = note[k] {
                c[n] += m;
            }
        }
        out.push(c);
        energy.push((e + 1e-9).ln());
        at += HOP;
    }
    (out, energy, HOP as f32 / sr)
}

const NAMES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];

/// The key whose usual mix of notes (Krumhansl's profiles) best matches the song's.
fn key_of(total: &[f32; 12]) -> String {
    const MAJOR: [f32; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
    const MINOR: [f32; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
    let corr = |p: &[f32; 12], root: usize| {
        let mp = p.iter().sum::<f32>() / 12.0;
        let mt = total.iter().sum::<f32>() / 12.0;
        let (mut num, mut da, mut db) = (0.0, 0.0, 0.0);
        for i in 0..12 {
            let a = p[i] - mp;
            let b = total[(i + root) % 12] - mt;
            num += a * b;
            da += a * a;
            db += b * b;
        }
        num / (da * db).sqrt().max(1e-9)
    };
    let mut best = (f32::MIN, String::new());
    for root in 0..12 {
        for (p, mode) in [(&MAJOR, "major"), (&MINOR, "minor")] {
            let c = corr(p, root);
            if c > best.0 {
                best = (c, format!("{} {mode}", NAMES[root]));
            }
        }
    }
    best.1
}

/// Letters for the parts of the song: the song is cut where its sound changes most, and parts
/// that sound alike get the same letter.
fn form_of(chroma: &[[f32; 12]], energy: &[f32], hop_s: f32, bpm: f32) -> String {
    // blocks of about two bars
    let block_s = (8.0 * 60.0 / bpm.max(40.0)).clamp(2.5, 8.0);
    let per = ((block_s / hop_s).round() as usize).max(1);
    let feats: Vec<Vec<f32>> = chroma
        .chunks(per)
        .zip(energy.chunks(per))
        .filter(|(c, _)| c.len() * 2 >= per)
        .map(|(c, e)| {
            let mut v: Vec<f32> = (0..12).map(|i| c.iter().map(|f| f[i]).sum::<f32>()).collect();
            let norm = v.iter().map(|a| a * a).sum::<f32>().sqrt().max(1e-9);
            v.iter_mut().for_each(|a| *a /= norm);
            v.push(e.iter().sum::<f32>() / e.len() as f32 * 0.05);
            v
        })
        .collect();
    let n = feats.len();
    if n < 4 {
        return "A".into();
    }
    // compared after taking away what the whole song has in common
    let dims = feats[0].len();
    let mean: Vec<f32> = (0..dims).map(|d| feats.iter().map(|f| f[d]).sum::<f32>() / n as f32).collect();
    let feats: Vec<Vec<f32>> = feats.iter().map(|f| f.iter().zip(&mean).map(|(a, m)| a - m).collect()).collect();
    let cos = |a: &[f32], b: &[f32]| {
        let d: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        d / (a.iter().map(|x| x * x).sum::<f32>().sqrt() * b.iter().map(|x| x * x).sum::<f32>().sqrt()).max(1e-9)
    };
    // how much the song changes at each block: the past few against the next few
    let k = 3usize.min(n / 2);
    let novelty: Vec<f32> = (0..n)
        .map(|i| {
            if i < k || i + k > n {
                return 0.0;
            }
            let mut s = 0.0;
            for a in i - k..i {
                for b in i..i + k {
                    s += 1.0 - cos(&feats[a], &feats[b]);
                }
            }
            s / (k * k) as f32
        })
        .collect();
    let m = novelty.iter().sum::<f32>() / n as f32;
    let sd = (novelty.iter().map(|v| (v - m).powi(2)).sum::<f32>() / n as f32).sqrt();
    let mut cuts = vec![0];
    for i in 1..n.saturating_sub(1) {
        let peak = novelty[i] >= novelty[i - 1] && novelty[i] >= novelty[i + 1] && novelty[i] > m + 0.5 * sd;
        if peak && i - cuts.last().unwrap() >= 3 && n - i >= 2 {
            cuts.push(i);
        }
    }
    cuts.push(n);
    // each part, and the letter of the first earlier part that sounds like it
    let parts: Vec<Vec<f32>> = cuts.windows(2).map(|w| (0..dims).map(|d| feats[w[0]..w[1]].iter().map(|f| f[d]).sum::<f32>() / (w[1] - w[0]) as f32).collect()).collect();
    let mut letters: Vec<usize> = vec![];
    let mut protos: Vec<Vec<f32>> = vec![];
    for p in &parts {
        let best = protos.iter().enumerate().map(|(i, q)| (cos(p, q), i)).fold((f32::MIN, 0), |a, b| if b.0 > a.0 { b } else { a });
        if best.0 > 0.6 {
            letters.push(best.1);
        } else {
            protos.push(p.clone());
            letters.push(protos.len() - 1);
        }
    }
    letters.dedup();
    letters.iter().take(16).map(|&l| char::from(b'A' + (l % 26) as u8)).collect()
}

impl App {
    /// Listens to songs for their tempo, key and form, in the background.
    pub(super) fn analyse(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let tracks: Vec<Track> = paths.iter().filter_map(|p| self.tracks.iter().find(|t| t.path == *p).cloned()).collect();
        let refs: Vec<&Track> = tracks.iter().collect();
        self.analysis.ask(ctx, &refs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 11025.0;

    /// A chord of the given notes (semitones from A4) with a click on every beat.
    fn music(secs: f32, bpm: f32, notes: &[i32], phase: &mut f32) -> Vec<f32> {
        let n = (secs * SR) as usize;
        let beat = (60.0 / bpm * SR) as usize;
        (0..n)
            .map(|i| {
                *phase += 1.0 / SR;
                let t = *phase;
                let tone: f32 = notes.iter().map(|&s| (std::f32::consts::TAU * 220.0 * 2f32.powf(s as f32 / 12.0) * t).sin()).sum::<f32>() * 0.15;
                let since = i % beat;
                let click = if since < 300 { (1.0 - since as f32 / 300.0) * ((i * 7919) % 97) as f32 / 97.0 - 0.25 } else { 0.0 };
                tone + click * 0.8
            })
            .collect()
    }

    #[test]
    fn finds_the_tempo_and_key() {
        let mut ph = 0.0;
        // C major: C E G, around A3
        let x = music(30.0, 120.0, &[3, 7, 10], &mut ph);
        let f = analyse(&x, SR).unwrap();
        assert!((f.bpm - 120.0).abs() < 2.0, "tempo {}", f.bpm);
        assert_eq!(f.key, "C major");
        let mut ph = 0.0;
        let x = music(30.0, 96.0, &[0, 3, 7], &mut ph); // A minor
        let f = analyse(&x, SR).unwrap();
        assert!((f.bpm - 96.0).abs() < 2.0, "tempo {}", f.bpm);
        assert_eq!(f.key, "A minor");
    }

    #[test]
    fn finds_parts_that_come_back() {
        let mut ph = 0.0;
        let (a, b) = ([3, 7, 10], [-4, 0, 3]); // C major, then F major
        let mut x = music(24.0, 120.0, &a, &mut ph);
        x.extend(music(24.0, 120.0, &b, &mut ph));
        x.extend(music(24.0, 120.0, &a, &mut ph));
        let f = analyse(&x, SR).unwrap();
        assert_eq!(f.form, "ABA");
    }
}
