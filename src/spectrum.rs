//! Live spectrum for the equaliser graph. Reads the last samples the audio thread left in the
//! tap (before the filters) and turns them into log-spaced levels.

use crate::eq::{EqShared, MAX_FREQ, MIN_FREQ, TAP_LEN};

pub const BARS: usize = 120;
const FLOOR: f32 = -100.0;

pub struct Spectrum {
    /// dB per bar, smoothed over time
    pub db: [f32; BARS],
}

impl Default for Spectrum {
    fn default() -> Self {
        Self { db: [FLOOR; BARS] }
    }
}

pub fn bar_freq(i: f32) -> f32 {
    MIN_FREQ * (MAX_FREQ / MIN_FREQ).powf(i / (BARS - 1) as f32)
}

impl Spectrum {
    /// Returns true while there is something left to animate.
    pub fn update(&mut self, shared: &EqShared, playing: bool, dt: f32) -> bool {
        let now = if playing { analyse(shared) } else { [FLOOR; BARS] };
        // rise quickly, fall slowly
        let (up, down) = (1.0 - (-dt * 30.0).exp(), 1.0 - (-dt * 7.0).exp());
        for (s, n) in self.db.iter_mut().zip(now) {
            *s += (n - *s) * if n > *s { up } else { down };
        }
        playing || self.db.iter().any(|d| *d > FLOOR + 5.0)
    }
}

fn analyse(shared: &EqShared) -> [f32; BARS] {
    let (mut re, rate) = shared.read_tap();
    let n = TAP_LEN;
    for (i, x) in re.iter_mut().enumerate() {
        *x *= 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos();
    }
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    // a full-scale sine reads 0 dB
    let power = |k: usize| (re[k] * re[k] + im[k] * im[k]) / (n as f32 / 4.0).powi(2);
    let hz = rate / n as f32;
    std::array::from_fn(|i| {
        let (lo, hi) = (bar_freq(i as f32 - 0.5) / hz, bar_freq(i as f32 + 0.5) / hz);
        if hi >= (n / 2 - 1) as f32 {
            return FLOOR;
        }
        // loudest bin in the bar, or between two bins where the bars are narrower than a bin
        let mid = (lo + hi) / 2.0;
        let k = mid as usize;
        let mut p = power(k) + (power(k + 1) - power(k)) * mid.fract();
        for k in lo.ceil() as usize..=hi as usize {
            p = p.max(power(k));
        }
        // music falls off towards the treble; tilt it so the whole range is readable
        let tilt = 3.0 * (bar_freq(i as f32) / 1000.0).log2();
        (10.0 * (p + 1e-12).log10() + tilt).max(FLOOR)
    })
}

/// In-place radix-2 FFT; length must be a power of two.
pub(crate) fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        for k in 0..half {
            let (s, c) = (-std::f32::consts::TAU * k as f32 / len as f32).sin_cos();
            for a in (k..n).step_by(len) {
                let b = a + half;
                let (xr, xi) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - xr, im[a] - xi);
                re[a] += xr;
                im[a] += xi;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_shows_up_at_its_frequency() {
        for tone in [60.0f32, 1000.0, 8000.0] {
            let shared = EqShared::new();
            shared.set_tap(true);
            for n in 0..TAP_LEN * 2 {
                shared.push_tap(0.5 * (std::f64::consts::TAU * tone as f64 * n as f64 / 44100.0).sin() as f32);
            }
            let levels = analyse(&shared);
            let top = (0..BARS).max_by(|a, b| levels[*a].total_cmp(&levels[*b])).unwrap();
            let f = bar_freq(top as f32);
            assert!((f / tone).log2().abs() < 0.12, "{tone} Hz showed up at {f}");
            let want = -6.0 + 3.0 * (tone / 1000.0).log2();
            assert!((levels[top] - want).abs() < 2.0, "{tone} Hz: {} dB, wanted {want}", levels[top]);
        }
    }
}
