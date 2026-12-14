//! 12-point equaliser: a chain of peaking biquad filters wrapped around the decoder.
//! The curve lives in atomics so the UI can change it while a song plays.
//!
//! Neighbouring filters overlap, so `design` solves for filter gains that make the combined
//! response pass through every point: what the graph shows is what you hear.

use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate, Source};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const BANDS: usize = 12;
pub const FREQS: [f32; BANDS] =
    [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 6000.0, 8000.0, 12000.0, 16000.0];
pub const MAX_DB: f32 = 12.0;
pub const MIN_FREQ: f32 = 20.0;
pub const MAX_FREQ: f32 = 20000.0;
/// Closest two points may get to each other.
pub const MIN_RATIO: f32 = 1.15;

/// Frequency and gain of every point, ordered by frequency.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Curve {
    pub f: [f32; BANDS],
    pub g: [f32; BANDS],
}

impl Default for Curve {
    fn default() -> Self {
        Self { f: FREQS, g: [0.0; BANDS] }
    }
}

/// Samples kept for the spectrum display.
pub const TAP_LEN: usize = 8192;

pub struct EqShared {
    tap: Vec<AtomicU32>,
    tap_at: AtomicU32,
    tap_rate: AtomicU32,
    tap_on: AtomicBool,
    freqs: [AtomicU32; BANDS],
    gains: [AtomicU32; BANDS],
    enabled: AtomicBool,
    version: AtomicU32,
}

impl EqShared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            tap: (0..TAP_LEN).map(|_| AtomicU32::new(0)).collect(),
            tap_at: AtomicU32::new(0),
            tap_rate: AtomicU32::new(44100),
            tap_on: AtomicBool::new(false),
            freqs: std::array::from_fn(|i| AtomicU32::new(FREQS[i].to_bits())),
            gains: std::array::from_fn(|_| AtomicU32::new(0f32.to_bits())),
            enabled: AtomicBool::new(true),
            version: AtomicU32::new(1),
        })
    }

    pub fn set(&self, c: &Curve, enabled: bool) {
        for i in 0..BANDS {
            self.freqs[i].store(c.f[i].to_bits(), Ordering::Relaxed);
            self.gains[i].store(c.g[i].to_bits(), Ordering::Relaxed);
        }
        self.enabled.store(enabled, Ordering::Relaxed);
        self.version.fetch_add(1, Ordering::Release);
    }

    /// The tap only runs while the graph is on screen.
    pub fn set_tap(&self, on: bool) {
        self.tap_on.store(on, Ordering::Relaxed);
    }

    pub fn push_tap(&self, x: f32) {
        let i = self.tap_at.load(Ordering::Relaxed);
        self.tap[i as usize % TAP_LEN].store(x.to_bits(), Ordering::Relaxed);
        self.tap_at.store(i.wrapping_add(1), Ordering::Relaxed);
    }

    /// Latest samples, oldest first, and their sample rate.
    pub fn read_tap(&self) -> (Vec<f32>, f32) {
        let at = self.tap_at.load(Ordering::Relaxed) as usize;
        let v = (0..TAP_LEN).map(|i| f32::from_bits(self.tap[(at + i) % TAP_LEN].load(Ordering::Relaxed))).collect();
        (v, self.tap_rate.load(Ordering::Relaxed) as f32)
    }

    fn get(&self) -> (Curve, bool) {
        let load = |a: &[AtomicU32; BANDS]| std::array::from_fn(|i| f32::from_bits(a[i].load(Ordering::Relaxed)));
        (Curve { f: load(&self.freqs), g: load(&self.gains) }, self.enabled.load(Ordering::Relaxed))
    }
}

#[derive(Clone, Copy, Default)]
struct Coef {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Coef {
    /// RBJ peaking-EQ biquad.
    fn peaking(freq: f64, q: f64, db: f64, rate: f64) -> Self {
        let a = 10f64.powf(db / 40.0);
        let w0 = std::f64::consts::TAU * freq / rate;
        let alpha = w0.sin() / (2.0 * q);
        let cw = w0.cos();
        let a0 = 1.0 + alpha / a;
        Coef {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cw) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cw) / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }

    fn db_at(&self, freq: f64, rate: f64) -> f64 {
        let w = std::f64::consts::TAU * freq / rate;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let mag = |x0: f64, x1: f64, x2: f64| (x0 + x1 * c1 + x2 * c2).powi(2) + (x1 * s1 + x2 * s2).powi(2);
        10.0 * (mag(self.b0, self.b1, self.b2) / mag(1.0, self.a1, self.a2)).log10()
    }
}

#[derive(Clone)]
pub struct Design {
    coefs: [Coef; BANDS],
    active: [bool; BANDS],
    rate: f64,
}

impl Design {
    /// Combined response in dB.
    pub fn db_at(&self, freq: f64) -> f64 {
        let f = freq.min(self.rate * 0.499);
        (0..BANDS).filter(|&i| self.active[i]).map(|i| self.coefs[i].db_at(f, self.rate)).sum()
    }

    fn peak_db(&self) -> f64 {
        let span = (MAX_FREQ / MIN_FREQ) as f64;
        (0..=120).map(|k| self.db_at(MIN_FREQ as f64 * span.powf(k as f64 / 120.0))).fold(0.0, f64::max)
    }
}

pub fn design(c: &Curve, rate: f64) -> Design {
    let f = c.f.map(|x| x as f64);
    // each filter is as wide as the gap to its neighbours
    let q: [f64; BANDS] = std::array::from_fn(|i| {
        let gap = |a: usize, b: usize| (f[b] / f[a]).log2().max(0.1);
        let oct = match i {
            0 => gap(0, 1),
            _ if i == BANDS - 1 => gap(i - 1, i),
            _ => (gap(i - 1, i) * gap(i, i + 1)).sqrt(),
        }
        .min(2.0);
        let r = 2f64.powf(oct);
        r.sqrt() / (r - 1.0)
    });
    let usable: [bool; BANDS] = std::array::from_fn(|i| f[i] < rate * 0.45);
    let mut d = Design { coefs: [Coef::default(); BANDS], active: [false; BANDS], rate };
    if c.g.iter().all(|g| *g == 0.0) {
        return d;
    }
    let mut g: [f64; BANDS] = std::array::from_fn(|i| if usable[i] { c.g[i] as f64 } else { 0.0 });
    for round in 0..24 {
        for i in 0..BANDS {
            d.active[i] = usable[i] && g[i].abs() > 0.02;
            d.coefs[i] = Coef::peaking(f[i].min(rate * 0.45), q[i], g[i], rate);
        }
        let err: [f64; BANDS] = std::array::from_fn(|i| if usable[i] { c.g[i] as f64 - d.db_at(f[i]) } else { 0.0 });
        if round == 23 || err.iter().all(|e| e.abs() < 0.05) {
            break;
        }
        for i in 0..BANDS {
            g[i] = (g[i] + 0.6 * err[i]).clamp(-18.0, 18.0);
        }
    }
    d
}

pub struct EqSource<S> {
    inner: S,
    shared: Arc<EqShared>,
    ver: u32,
    enabled: bool,
    design: Design,
    pre: f64,
    pre_target: f64,
    tapping: bool,
    mono: f32,
    state: Vec<[[f64; 2]; BANDS]>,
    ch: usize,
    channels: usize,
    rate: u32,
}

impl<S: Source<Item = f32>> EqSource<S> {
    pub fn new(inner: S, shared: Arc<EqShared>) -> Self {
        let (channels, rate) = (inner.channels().get() as usize, inner.sample_rate().get());
        let mut s = Self {
            inner,
            shared,
            ver: 0,
            enabled: true,
            design: design(&Curve::default(), rate as f64),
            pre: 1.0,
            pre_target: 1.0,
            tapping: false,
            mono: 0.0,
            state: vec![[[0.0; 2]; BANDS]; channels.max(1)],
            ch: 0,
            channels,
            rate,
        };
        s.recompute();
        s.pre = s.pre_target;
        s
    }

    fn recompute(&mut self) {
        self.ver = self.shared.version.load(Ordering::Acquire);
        let (c, en) = self.shared.get();
        self.enabled = en;
        self.shared.tap_rate.store(self.rate, Ordering::Relaxed);
        self.design = design(&c, self.rate as f64);
        // headroom so boosted curves rarely clip
        self.pre_target = 10f64.powf(-self.design.peak_db() * 0.7 / 20.0);
    }
}

impl<S: Source<Item = f32>> Iterator for EqSource<S> {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let x = self.inner.next()?;
        if self.ch == 0 {
            let chn = self.inner.channels().get() as usize;
            let rate = self.inner.sample_rate().get();
            let mut dirty = self.ver != self.shared.version.load(Ordering::Acquire);
            if chn != self.channels || rate != self.rate {
                self.channels = chn.max(1);
                self.rate = rate;
                self.state = vec![[[0.0; 2]; BANDS]; self.channels];
                dirty = true;
            }
            if dirty {
                self.recompute();
            }
            self.tapping = self.shared.tap_on.load(Ordering::Relaxed);
            self.mono = 0.0;
            // glide to the new level so dragging a point doesn't click
            self.pre += (self.pre_target - self.pre) * 0.002;
        }
        let ch = self.ch;
        self.ch = (self.ch + 1) % self.channels.max(1);
        if self.tapping {
            self.mono += x;
            if self.ch == 0 {
                self.shared.push_tap(self.mono / self.channels.max(1) as f32);
            }
        }
        if !self.enabled {
            return Some(x);
        }
        let mut y = x as f64 * self.pre;
        let st = &mut self.state[ch];
        for b in 0..BANDS {
            if !self.design.active[b] {
                continue;
            }
            let c = &self.design.coefs[b];
            let z = &mut st[b];
            let out = c.b0 * y + z[0];
            z[0] = c.b1 * y - c.a1 * out + z[1];
            z[1] = c.b2 * y - c.a2 * out;
            y = out;
        }
        Some(y.clamp(-1.0, 1.0) as f32)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S: Source<Item = f32>> Source for EqSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }
    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }
    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        for s in &mut self.state {
            *s = [[0.0; 2]; BANDS];
        }
        self.ch = 0;
        self.inner.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    /// Level change of a sine pushed through the real audio path, with the headroom cut undone.
    fn measured(c: &Curve, tone: f32) -> f64 {
        const RATE: u32 = 44100;
        let input: Vec<f32> =
            (0..RATE * 2).map(|n| 0.05 * (std::f64::consts::TAU * tone as f64 * n as f64 / RATE as f64).sin() as f32).collect();
        let shared = EqShared::new();
        shared.set(c, true);
        let src = SamplesBuffer::new(ChannelCount::new(1).unwrap(), SampleRate::new(RATE).unwrap(), input.clone());
        let eq = EqSource::new(src, shared);
        let pre = eq.pre;
        let out: Vec<f32> = eq.collect();
        let energy = |v: &[f32]| v[RATE as usize..].iter().map(|x| (*x as f64).powi(2)).sum::<f64>();
        10.0 * (energy(&out) / energy(&input)).log10() - 20.0 * pre.log10()
    }

    #[test]
    fn audio_hits_every_point() {
        let c = Curve { f: FREQS, g: [6.0, 5.0, 4.0, 2.0, 0.0, -3.0, -6.0, 0.0, 3.0, 4.0, 5.0, 6.0] };
        for i in 0..BANDS {
            let m = measured(&c, c.f[i]);
            assert!((m - c.g[i] as f64).abs() < 0.3, "{} Hz: wanted {} got {m}", c.f[i], c.g[i]);
        }
    }

    #[test]
    fn moving_a_point_sideways_moves_the_boost() {
        let mut c = Curve::default();
        c.g[5] = 9.0;
        assert!((measured(&c, 1000.0) - 9.0).abs() < 0.3);
        c.f[5] = 1500.0;
        assert!((measured(&c, 1500.0) - 9.0).abs() < 0.3);
        assert!(measured(&c, 900.0) < 4.0);
        assert!(measured(&c, 100.0).abs() < 0.5);
    }

    #[test]
    fn extreme_curves_stay_sane() {
        let zigzag = std::array::from_fn(|i| if i % 2 == 0 { 12.0 } else { -12.0 });
        let squeezed = std::array::from_fn(|i| 1000.0 * MIN_RATIO.powi(i as i32));
        for c in [
            Curve { f: FREQS, g: zigzag },
            Curve { f: FREQS, g: [12.0; BANDS] },
            Curve { f: squeezed, g: zigzag },
            Curve { f: squeezed, g: [12.0; BANDS] },
        ] {
            for rate in [22050.0, 44100.0, 48000.0, 96000.0] {
                let d = design(&c, rate);
                for k in 0..=400 {
                    let db = d.db_at(20.0 * 1000f64.powf(k as f64 / 400.0));
                    assert!(db.is_finite() && db.abs() < 20.0, "{c:?} @ {rate}: {db}");
                }
            }
        }
    }
}
