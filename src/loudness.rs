//! "Balance output": measures how loud songs are and moves the volume so the next one matches.
//!
//! Loudness is measured the way broadcasters do it (ITU-R BS.1770 / LUFS), on a few excerpts
//! spread over the song, in a background thread.

use super::*;
use rodio::{Decoder, Source as _};
use std::path::Path;

/// K-weighting filter: a treble shelf followed by a low cut.
struct Weight {
    c: [[f64; 5]; 2],
    z: [[f64; 2]; 2],
}

impl Weight {
    fn new(rate: f64) -> Self {
        let (f, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
        let k = (std::f64::consts::PI * f / rate).tan();
        let vh = 10f64.powf(g / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        let shelf = [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
            2.0 * (k * k - 1.0) / a0,
            (1.0 - k / q + k * k) / a0,
        ];
        let (f, q) = (38.13547087602444, 0.5003270373238773);
        let k = (std::f64::consts::PI * f / rate).tan();
        let a0 = 1.0 + k / q + k * k;
        let cut = [1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
        Self { c: [shelf, cut], z: [[0.0; 2]; 2] }
    }

    fn run(&mut self, mut x: f64) -> f64 {
        for (c, z) in self.c.iter().zip(&mut self.z) {
            let y = c[0] * x + z[0];
            z[0] = c[1] * x - c[3] * y + z[1];
            z[1] = c[2] * x - c[4] * y;
            x = y;
        }
        x
    }
}

/// Adds the energy of 400 ms blocks (every 100 ms) of one excerpt to `blocks`.
fn excerpt(samples: impl Iterator<Item = f32>, channels: usize, rate: u32, blocks: &mut Vec<f64>) {
    let mut w: Vec<Weight> = (0..channels).map(|_| Weight::new(rate as f64)).collect();
    let step = (rate / 10).max(1) as usize * channels;
    // a mono song comes out of both speakers
    let scale = if channels == 1 { 2.0 } else { 1.0 };
    let (mut sum, mut n, mut parts) = (0.0, 0, vec![]);
    for (i, s) in samples.enumerate() {
        sum += w[i % channels].run(s as f64).powi(2);
        n += 1;
        if n == step {
            parts.push(sum * scale / (step / channels) as f64);
            (sum, n) = (0.0, 0);
        }
    }
    blocks.extend(parts.windows(4).map(|p| p.iter().sum::<f64>() / 4.0));
}

/// Average over the blocks that matter: silence and quiet passages are left out.
fn gated(blocks: &[f64]) -> Option<f32> {
    let lufs = |e: f64| -0.691 + 10.0 * e.log10();
    let mean = |min: f64| {
        let v: Vec<f64> = blocks.iter().copied().filter(|e| *e > 0.0 && lufs(*e) > min).collect();
        (!v.is_empty()).then(|| lufs(v.iter().sum::<f64>() / v.len() as f64))
    };
    mean(mean(-70.0)? - 10.0).map(|l| l as f32)
}

/// Loudness of a file in LUFS, from `parts` excerpts of 6 seconds (0 = the whole file).
fn measure(path: &Path, parts: u32) -> Option<f32> {
    let mut dec = Decoder::try_from(std::fs::File::open(path).ok()?).ok()?;
    let mut blocks = vec![];
    let secs = dec.total_duration().map(|d| d.as_secs_f32()).unwrap_or(0.0);
    if parts > 0 && secs > parts as f32 * 10.0 {
        for i in 0..parts {
            let at = secs * (i as f32 + 0.5) / parts as f32 - 3.0;
            if dec.try_seek(Duration::from_secs_f32(at)).is_err() {
                break;
            }
            let (ch, rate) = (dec.channels().get() as usize, dec.sample_rate().get());
            excerpt(dec.by_ref().take(rate as usize * ch * 6), ch, rate, &mut blocks);
        }
        if let Some(l) = gated(&blocks) {
            return Some(l);
        }
        dec = Decoder::try_from(std::fs::File::open(path).ok()?).ok()?; // can't seek: read it all
        blocks.clear();
    }
    let (ch, rate) = (dec.channels().get() as usize, dec.sample_rate().get());
    excerpt(dec, ch, rate, &mut blocks);
    gated(&blocks)
}

type Measured = (PathBuf, Option<f32>);

#[derive(Default)]
pub struct Balance {
    known: HashMap<PathBuf, Option<f32>>,
    worker: Option<(Sender<Vec<PathBuf>>, Receiver<Measured>)>,
    /// volume the slider is gliding to
    goal: Option<f32>,
    /// the playing song still has to be matched
    pending: bool,
}

/// What reaches the ears, in dB: the song's loudness turned down by the slider.
fn heard(lufs: f32, volume: f32) -> f32 {
    lufs + 20.0 * volume.max(1e-4).log10()
}

/// Slider position at which a song of `lufs` is heard at `target`. Can't go above full volume.
fn slider_for(target: f32, lufs: f32) -> f32 {
    10f32.powf((target - lufs) / 20.0).clamp(0.01, 1.0)
}

fn spawn(ctx: egui::Context) -> (Sender<Vec<PathBuf>>, Receiver<Measured>) {
    let (tx, jobs) = std::sync::mpsc::channel::<Vec<PathBuf>>();
    let (done, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(mut batch) = jobs.recv() {
            while let Ok(newer) = jobs.try_recv() {
                batch = newer; // skipped on already: only the latest songs matter
            }
            for p in batch {
                let l = measure(&p, 6);
                if done.send((p, l)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        }
    });
    (tx, rx)
}

impl App {
    fn playing_path(&self) -> Option<PathBuf> {
        self.queue.get(self.qi).filter(|_| self.audio.has_track()).map(|t| t.path.clone())
    }

    /// The user moved the volume: that is the new reference for the songs that follow.
    pub(super) fn user_volume(&mut self, v: f32) {
        self.audio.set_volume(v);
        self.cfg.volume = v;
        self.balance.goal = None;
        if v < 0.005 {
            return; // muted, keep the reference
        }
        let lufs = self.playing_path().and_then(|p| self.balance.known.get(&p).copied().flatten());
        self.cfg.balance_target = lufs.map(|l| heard(l, v));
        self.balance.pending = self.cfg.balance && lufs.is_none();
    }

    pub(super) fn set_balance(&mut self, on: bool, ctx: &egui::Context) {
        self.cfg.balance = on;
        self.cfg.balance_target = None; // start from how loud it is right now
        self.balance.goal = None;
        self.balance.pending = on;
        if on {
            self.balance_request(ctx);
        }
    }

    /// Call right before a song starts: a song that is already measured starts at the right volume.
    pub(super) fn balance_before(&mut self, path: &Path) {
        self.balance.goal = None;
        self.balance.pending = self.cfg.balance;
        if self.cfg.balance {
            if let Some(v) = self.balance_volume(path) {
                self.audio.set_volume(v);
                self.cfg.volume = v;
            }
        }
    }

    /// Volume for this song, or None when there is nothing to change (yet).
    fn balance_volume(&mut self, path: &Path) -> Option<f32> {
        let lufs = *self.balance.known.get(path)?;
        self.balance.pending = false;
        let lufs = lufs?;
        if self.audio.volume < 0.005 {
            return None;
        }
        match self.cfg.balance_target {
            Some(t) => Some(slider_for(t, lufs)),
            None => {
                self.cfg.balance_target = Some(heard(lufs, self.audio.volume));
                None
            }
        }
    }

    /// Measure the playing song and the one after it.
    pub(super) fn balance_request(&mut self, ctx: &egui::Context) {
        if !self.cfg.balance || self.queue.is_empty() {
            return;
        }
        let next = if self.qi + 1 < self.queue.len() { self.qi + 1 } else { 0 };
        let want: Vec<PathBuf> =
            [self.qi, next].iter().map(|&i| self.queue[i].path.clone()).filter(|p| !self.balance.known.contains_key(p)).collect();
        if !want.is_empty() {
            let (tx, _) = self.balance.worker.get_or_insert_with(|| spawn(ctx.clone()));
            let _ = tx.send(want);
        }
    }

    pub(super) fn balance_tick(&mut self, ctx: &egui::Context) {
        if let Some((_, rx)) = &self.balance.worker {
            while let Ok((p, l)) = rx.try_recv() {
                self.balance.known.insert(p, l);
            }
        }
        if !self.cfg.balance {
            return;
        }
        if self.balance.pending {
            if let Some(p) = self.playing_path() {
                self.balance.goal = self.balance_volume(&p);
            }
        }
        if let Some(g) = self.balance.goal {
            let v = self.audio.volume;
            let k = 1.0 - (-ctx.input(|i| i.stable_dt).min(0.05) * 12.0).exp();
            let next = if (g - v).abs() < 0.003 { g } else { v + (g - v) * k };
            if next == g {
                self.balance.goal = None;
            }
            self.audio.set_volume(next);
            self.cfg.volume = next;
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(db: f32, channels: usize, rate: u32) -> Option<f32> {
        let amp = 10f32.powf(db / 20.0);
        let it = (0..rate as usize * 5 * channels)
            .map(move |i| amp * (std::f32::consts::TAU * 997.0 * ((i / channels) % rate as usize) as f32 / rate as f32).sin());
        let mut b = vec![];
        excerpt(it, channels, rate, &mut b);
        gated(&b)
    }

    #[test]
    fn matches_the_reference_tone() {
        // BS.1770: a 997 Hz tone at -23 dBFS in both channels reads -23 LUFS
        for rate in [44100, 48000, 96000] {
            assert!((sine(-23.0, 2, rate).unwrap() + 23.0).abs() < 0.1, "{rate}");
            assert!((sine(-23.0, 1, rate).unwrap() + 23.0).abs() < 0.1, "{rate} mono");
        }
        assert_eq!(gated(&[0.0; 10]), None);
    }

    #[test]
    fn slider_lands_on_the_same_loudness() {
        let target = heard(-14.0, 0.5);
        for lufs in [-8.0, -11.0, -18.0] {
            assert!((heard(lufs, slider_for(target, lufs)) - target).abs() < 0.01);
        }
        assert_eq!(slider_for(target, -40.0), 1.0); // too quiet to match: full volume, not beyond
        // and back again without drifting
        assert!((slider_for(target, -14.0) - 0.5).abs() < 0.001);
    }

    /// Excerpts against the whole song, on real files: set VIBES_MUSIC and run with --ignored --nocapture.
    #[test]
    #[ignore]
    fn excerpts_agree_with_whole_songs() {
        let dir = std::env::var("VIBES_MUSIC").unwrap();
        let files: Vec<PathBuf> = walkdir::WalkDir::new(dir)
            .into_iter()
            .flatten()
            .map(|e| e.into_path())
            .filter(|p| p.extension().is_some_and(|e| ["mp3", "flac", "m4a", "ogg", "wav"].iter().any(|x| e.eq_ignore_ascii_case(x))))
            .collect();
        let (mut worst, mut slow, mut failed) = (0f32, Duration::ZERO, 0);
        for p in files.iter().step_by((files.len() / 25).max(1)) {
            let t = std::time::Instant::now();
            let a = measure(p, 6);
            let dt = t.elapsed();
            let Some((a, b)) = a.zip(measure(p, 0)) else {
                failed += 1;
                continue;
            };
            println!("{:>4} ms  excerpts {a:6.1}  whole {b:6.1}  {:?}", dt.as_millis(), p.extension().unwrap());
            worst = worst.max((a - b).abs());
            slow = slow.max(dt);
        }
        println!("files {} worst {worst:.1} dB, slowest {} ms, unreadable {failed}", files.len(), slow.as_millis());
    }
}
