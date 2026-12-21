//! Listening to songs in the background for their tempo, key and form. The tempo comes from how
//! regularly the sound changes, the key from which notes sound most, and the form from which
//! stretches of the song sound alike: "ABABCB" for verse, chorus, verse, chorus, bridge, chorus.
//! All of it is an estimate; the results are kept in the data folder, with enough about each song
//! to know it again somewhere else, so each song is only listened to once.

use super::*;
use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Condvar, Mutex};
use std::time::Instant;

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
    /// The tempo and the key on their own, for columns: "120" and "Am".
    pub fn columns(&self) -> (String, String) {
        (format!("{:.0}", self.bpm), short_key(&self.key))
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

/// What a song is known by when its file has moved or been renamed.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq, Hash)]
struct About {
    title: String,
    size: u64,
    secs: u32,
    /// its number on a CUE sheet, when several songs share the file
    #[serde(default)]
    cue: u32,
}

impl About {
    fn of(t: &Track) -> Self {
        Self { title: t.title.clone(), size: t.size, secs: t.secs, cue: crate::cue::split(&t.path).map_or(0, |(_, n)| n) }
    }
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Saved {
    /// path -> (file's modified time, what was found)
    songs: HashMap<String, (u64, Found)>,
    /// path -> what the song is known by
    about: HashMap<String, About>,
    /// path -> modified time of songs nothing could be made of (too short, say)
    none: HashMap<String, u64>,
}

fn key(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

impl Saved {
    fn get(&self, t: &Track) -> Option<&Found> {
        let k = key(&t.path);
        // new tags change the file's time but not how it sounds: the same length will do
        let same = |m: u64| m == t.mtime || self.about.get(&k).is_some_and(|a| t.secs > 0 && a.secs == t.secs);
        self.songs.get(&k).filter(|(m, _)| same(*m)).map(|(_, f)| f)
    }

    /// Goes over the library: songs that moved get what was found under their old path. Returns
    /// the ones still to be listened to, and whether anything here changed.
    fn match_up(&mut self, tracks: &[Track]) -> (Vec<Job>, bool) {
        let known: HashMap<About, Found> = self.about.iter().filter_map(|(k, a)| Some((a.clone(), self.songs.get(k)?.1.clone()))).collect();
        let (mut todo, mut changed) = (vec![], false);
        for t in tracks {
            let (k, about) = (key(&t.path), About::of(t));
            let Some(f) = self.get(t).or_else(|| known.get(&about).filter(|_| t.secs > 0)).cloned() else {
                if self.none.get(&k) != Some(&t.mtime) {
                    todo.push(Job { path: t.path.clone(), about, suspect: false });
                }
                continue;
            };
            if self.about.get(&k) != Some(&about) || self.songs.get(&k).is_none_or(|(m, _)| *m != t.mtime) {
                self.songs.insert(k.clone(), (t.mtime, f));
                self.about.insert(k, about);
                changed = true;
            }
        }
        (todo, changed)
    }

    /// Takes in what another Vibes using the same data folder has found.
    fn merge(&mut self, other: Saved) {
        for (k, v) in other.songs {
            if !self.songs.contains_key(&k) {
                if let Some(a) = other.about.get(&k) {
                    self.about.insert(k.clone(), a.clone());
                }
                self.songs.insert(k, v);
            }
        }
        for (k, m) in other.none {
            self.none.entry(k).or_insert(m);
        }
    }

    fn read() -> Option<Saved> {
        serde_json::from_slice(&std::fs::read(file()?).ok()?).ok()
    }

    /// Writes it all out, with whatever else has got into the file since. True when it worked.
    fn write(mut self) -> bool {
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock();
        if let Some(d) = Saved::read() {
            self.merge(d);
        }
        let (Some(f), Ok(bytes)) = (file(), serde_json::to_vec(&self)) else { return false };
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        crate::data::write_safely(&f, &bytes).is_ok()
    }
}

/// A song to listen to.
#[derive(Clone)]
struct Job {
    path: PathBuf,
    about: About,
    /// Vibes ended while listening to it last time, so it may be what ended it
    suspect: bool,
}

/// The songs waiting: the ones asked for go before the rest of the library.
#[derive(Default)]
struct Queue {
    now: VecDeque<Job>,
    quiet: VecDeque<Job>,
    busy: Option<PathBuf>,
}

type Line = Arc<(Mutex<Queue>, Condvar)>;

struct Reply {
    job: Job,
    mtime: u64,
    /// Err: the file couldn't be opened this time
    found: Result<Option<Found>, ()>,
}

#[derive(Default)]
pub struct Analysis {
    saved: Saved,
    loaded: bool,
    dirty: bool,
    asked: HashSet<PathBuf>,
    line: Line,
    done: Option<Receiver<Reply>>,
    saved_at: Option<Instant>,
    /// a write in the background didn't work: try again
    unsaved: Arc<AtomicBool>,
    /// the song being listened to when Vibes last ended without closing
    suspect: Option<PathBuf>,
}

fn file() -> Option<PathBuf> {
    crate::data::data_dir().map(|d| d.join("analysis.json"))
}

/// Names the song being listened to while going through the library. It is still there at the
/// next start only if Vibes ended suddenly; a song that does it twice (a broken file) is left out.
fn marker() -> Option<PathBuf> {
    crate::data::default_dir().map(|d| d.join("listening.txt"))
}

impl Analysis {
    fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.saved = Saved::read().unwrap_or_default();
        let Some(m) = marker() else { return };
        if let Ok(s) = std::fs::read_to_string(&m) {
            let _ = std::fs::remove_file(&m);
            match s.strip_prefix("again:") {
                Some(p) => {
                    let mtime = mtime_of(Path::new(p));
                    self.saved.none.insert(p.to_string(), mtime);
                    self.dirty = true;
                }
                None => self.suspect = Some(PathBuf::from(s)),
            }
        }
    }

    pub fn get(&mut self, t: &Track) -> Option<&Found> {
        self.load();
        self.saved.get(t)
    }

    /// The same, once the results have been read in (the first scan does it).
    pub fn peek(&self, t: &Track) -> Option<&Found> {
        self.saved.get(t)
    }

    /// Asks for songs to be listened to next, unless they already were.
    pub fn ask(&mut self, ctx: &egui::Context, tracks: &[&Track]) {
        self.load();
        for t in tracks {
            if self.saved.get(t).is_some() || !self.asked.insert(t.path.clone()) {
                continue;
            }
            self.start(ctx);
            let mut q = self.line.0.lock().unwrap();
            q.quiet.retain(|j| j.path != t.path);
            if q.busy.as_ref() != Some(&t.path) {
                q.now.push_back(Job { path: t.path.clone(), about: About::of(t), suspect: false });
            }
            drop(q);
            self.line.1.notify_one();
        }
    }

    /// Goes over the library after a scan: songs that moved keep what was found, and with
    /// `listen` the rest are listened to one by one, without getting in the way.
    pub fn library(&mut self, ctx: &egui::Context, tracks: &[Track], listen: bool) {
        self.load();
        let (mut todo, changed) = self.saved.match_up(tracks);
        self.dirty |= changed;
        if !listen {
            todo.clear();
        }
        if let Some(i) = self.suspect.as_ref().and_then(|s| todo.iter().position(|j| j.path == *s)) {
            let mut j = todo.remove(i);
            j.suspect = true;
            todo.push(j);
        }
        if !todo.is_empty() {
            self.start(ctx);
        }
        let mut q = self.line.0.lock().unwrap();
        todo.retain(|j| q.busy.as_ref() != Some(&j.path) && !q.now.iter().any(|n| n.path == j.path));
        q.quiet = todo.into();
        drop(q);
        self.line.1.notify_one();
    }

    /// How many songs are still to be listened to.
    pub fn left(&self) -> usize {
        let q = self.line.0.lock().unwrap();
        q.now.len() + q.quiet.len() + q.busy.is_some() as usize
    }

    fn start(&mut self, ctx: &egui::Context) {
        if self.done.is_none() {
            self.done = Some(spawn(ctx.clone(), self.line.clone()));
        }
    }

    fn take_in(&mut self) {
        let Some(rx) = &self.done else { return };
        while let Ok(r) = rx.try_recv() {
            let k = key(&r.job.path);
            match r.found {
                Ok(Some(f)) => {
                    self.saved.none.remove(&k);
                    self.saved.songs.insert(k.clone(), (r.mtime, f));
                    self.saved.about.insert(k, r.job.about);
                }
                Ok(None) => {
                    self.saved.none.insert(k, r.mtime);
                }
                Err(()) => continue,
            }
            self.dirty = true;
        }
    }

    /// Takes in what was found, and saves it now and then: at once when there is no more to
    /// come, else every half a minute.
    pub fn poll(&mut self) {
        self.take_in();
        self.dirty |= self.unsaved.swap(false, Ordering::Relaxed);
        if !self.dirty {
            return;
        }
        let wait = if self.left() == 0 { 2 } else { 30 };
        if self.saved_at.is_some_and(|t| t.elapsed().as_secs() < wait) {
            return;
        }
        self.saved_at = Some(Instant::now());
        self.dirty = false;
        let (data, unsaved) = (self.saved.clone(), self.unsaved.clone());
        std::thread::spawn(move || {
            if !data.write() {
                unsaved.store(true, Ordering::Relaxed);
            }
        });
    }

    /// Saves everything found so far, before going on.
    pub fn save_now(&mut self) {
        self.take_in();
        if self.loaded && (self.dirty || self.saved_at.is_some()) {
            self.dirty = !self.saved.clone().write();
        }
    }

    /// Vibes is closing: stop, save, and leave no marker behind.
    pub fn close(&mut self) {
        {
            let mut q = self.line.0.lock().unwrap();
            q.now.clear();
            q.quiet.clear();
        }
        self.save_now();
        if self.done.is_some() {
            if let Some(m) = marker() {
                let _ = std::fs::remove_file(m);
            }
        }
    }
}

fn mtime_of(p: &Path) -> u64 {
    std::fs::metadata(crate::cue::real_file(p)).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

/// Waits for the next song. After one from the library it rests for `rest` first, unless a song
/// is asked for. The flag says it is one from the library.
fn next(line: &Line, rest: Duration) -> (Job, bool) {
    let until = Instant::now() + rest;
    let mut q = line.0.lock().unwrap();
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let job = match q.now.pop_front() {
            Some(j) => Some((j, false)),
            None if left.is_zero() => q.quiet.pop_front().map(|j| (j, true)),
            None => None,
        };
        if let Some((j, quiet)) = job {
            q.busy = Some(j.path.clone());
            return (j, quiet);
        }
        q = if left.is_zero() { line.1.wait(q).unwrap() } else { line.1.wait_timeout(q, left).unwrap().0 };
    }
}

fn spawn(ctx: egui::Context, line: Line) -> Receiver<Reply> {
    let (done, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        crate::win::step_back();
        let mut rest = Duration::ZERO;
        loop {
            let (job, quiet) = next(&line, rest);
            let began = Instant::now();
            let mark = marker().filter(|_| quiet);
            if let Some(m) = &mark {
                let _ = std::fs::write(m, format!("{}{}", if job.suspect { "again:" } else { "" }, job.path.display()));
            }
            let mtime = mtime_of(&job.path);
            let found = listen(&job.path);
            if let Some(m) = &mark {
                let _ = std::fs::remove_file(m);
            }
            // rest as long as it took, so going through a big library uses half a core at most
            rest = if quiet { began.elapsed().min(Duration::from_secs(10)) } else { Duration::ZERO };
            let sent = done.send(Reply { job, mtime, found });
            line.0.lock().unwrap().busy = None;
            if sent.is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
    rx
}
/// About 11 kHz is plenty to hear beats and notes, and keeps the work small.
const RATE: f32 = 11025.0;

/// Err when the file couldn't be opened; None when nothing could be made of it.
fn listen(path: &Path) -> Result<Option<Found>, ()> {
    let dec = crate::audio::open(path).map_err(|_| ())?;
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
    Ok(analyse(&mono, sr))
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

    fn song(path: &str, title: &str, size: u64, secs: u32, mtime: u64) -> Track {
        Track { path: path.into(), title: title.into(), size, secs, mtime, ..Default::default() }
    }

    #[test]
    fn a_moved_song_keeps_what_was_found() {
        let f = Found { bpm: 120.0, key: "A minor".into(), form: "AB".into() };
        // a file from before songs were known by anything but their path
        let old = r#"{"songs":{"D:\\Music\\a.mp3":[5,{"bpm":120.0,"key":"A minor","form":"AB"}]}}"#;
        let mut s: Saved = serde_json::from_str(old).unwrap();
        let (todo, changed) = s.match_up(&[song(r"D:\Music\a.mp3", "One", 1000, 200, 5)]);
        assert!(todo.is_empty() && changed);
        // moved, renamed and with another time: known by its title, size and length
        let moved = song("/Volumes/Music/01 One.mp3", "One", 1000, 200, 9);
        assert!(s.get(&moved).is_none());
        let (todo, changed) = s.match_up(std::slice::from_ref(&moved));
        assert!(todo.is_empty() && changed);
        assert_eq!(s.get(&moved), Some(&f));
        assert!(!s.match_up(std::slice::from_ref(&moved)).1);
        // new tags on the same file; another song put in its place
        assert_eq!(s.get(&song("/Volumes/Music/01 One.mp3", "Uno", 1010, 200, 12)), Some(&f));
        assert!(s.get(&song("/Volumes/Music/01 One.mp3", "Two", 2000, 90, 12)).is_none());
        // unknown songs are left to do, ones nothing could be made of are not
        s.none.insert("x.mp3".into(), 3);
        let (todo, _) = s.match_up(&[song("x.mp3", "X", 1, 2, 3), song("y.mp3", "Y", 1, 2, 3)]);
        assert_eq!(todo.len(), 1);
    }

    #[test]
    fn songs_asked_for_go_first() {
        let line = Line::default();
        let job = |p: &str| Job { path: p.into(), about: About::default(), suspect: false };
        line.0.lock().unwrap().quiet.extend([job("a"), job("b")]);
        line.0.lock().unwrap().now.push_back(job("c"));
        let order: Vec<_> = (0..3).map(|_| next(&line, Duration::ZERO)).map(|(j, q)| (j.path.to_string_lossy().into_owned(), q)).collect();
        assert_eq!(order, [("c".to_string(), false), ("a".to_string(), true), ("b".to_string(), true)]);
    }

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
