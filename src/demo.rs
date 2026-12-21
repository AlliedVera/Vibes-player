//! A made-up library for trying the interface: short synthesized songs with tags and generated
//! cover art, written as real files so scanning, playing and the tag editor all work on them.

use crate::library::{write_tags, ArtAction, TagEdit};
use std::f32::consts::TAU;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// (artist, album, year, genre, songs)
const ALBUMS: &[(&str, &str, u32, &str, usize)] = &[
    ("Aurora Fields", "Northern Static", 2019, "Ambient", 7),
    ("Aurora Fields", "Glass Harbour", 2022, "Ambient", 6),
    ("Basement Saints", "Low Ceilings", 2008, "Rock", 9),
    ("Basement Saints", "Fuse Box Gospel", 2012, "Rock", 8),
    ("Cobalt Avenue", "Night Bus Home", 1997, "Trip-Hop", 8),
    ("Delta Velvet", "Slow River", 1974, "Soul", 7),
    ("Echo Parlour", "Rooms We Rented", 2015, "Indie", 10),
    ("Fennec", "Sand Lines", 2021, "Electronic", 6),
    ("Golden Hour Club", "Sunday Service", 1986, "Funk", 8),
    ("Harbor Lights", "Tidal", 2003, "Folk", 9),
    ("Ivory Static", "Signal / Noise", 2010, "Electronic", 7),
    ("Juniper Moss", "Field Notes", 2018, "Folk", 8),
    ("Kite Theory", "Updraft", 2024, "Pop", 9),
    ("Lumen Drive", "City at 3 AM", 1999, "Synthwave", 8),
    ("Midnight Orchard", "Ripe", 1979, "Jazz", 6),
    ("Neon Pilgrims", "Arcade Prayers", 1984, "Synthpop", 10),
    ("Orbit Kids", "Small Planets", 2016, "Indie", 7),
    ("Paper Lanterns", "Festival of Small Lights", 2007, "Dream Pop", 8),
    ("Quiet Machines", "Idle Process", 2020, "Electronic", 6),
    ("Red Velvet Motel", "Vacancy", 1993, "Blues", 9),
    ("Saltwater Choir", "Brine", 2011, "Folk", 7),
    ("The Tangerines", "Peel", 1968, "Psychedelic", 8),
    ("Velvet Comet", "Long Tail", 2001, "Rock", 9),
    ("Wildflower Radio", "Static Bloom", 2023, "Pop", 8),
];

const WORDS_A: &[&str] = &[
    "Paper", "Silver", "Late", "Neon", "Quiet", "Broken", "Golden", "Hollow", "Velvet", "Electric", "Distant", "Northern",
    "Little", "Burning", "Open", "Slow", "Midnight", "Glass", "Crimson", "Lonely",
];
const WORDS_B: &[&str] = &[
    "Lights", "Rivers", "Summer", "Telephone", "Highway", "Gardens", "Signals", "Weather", "Avenue", "Static", "Heart",
    "Satellite", "Window", "Ocean", "Parade", "Machine", "Echoes", "Letters", "Harbour", "Dreams",
];

const RATE: u32 = 11_025;
const SECS: f32 = 6.0;

fn hash(s: &str) -> u64 {
    let mut h: u64 = 1469598103934665603;
    for b in s.bytes() {
        h = (h ^ b as u64).wrapping_mul(1099511628211);
    }
    h
}

/// How many files `generate` writes, for a progress readout.
pub fn total_files() -> usize {
    ALBUMS.iter().map(|a| a.4).sum()
}

/// Write the demo library into `dir`, skipping albums that are already there.
pub fn generate(dir: &Path, progress: &AtomicUsize) -> Result<(), String> {
    for (ai, &(artist, album, year, genre, n)) in ALBUMS.iter().enumerate() {
        let folder = dir.join(format!("{artist} - {album}").replace('/', "-"));
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let seed = hash(album);
        let cover = folder.join("cover.png");
        if !cover.exists() {
            cover_art(seed, ai).save(&cover).map_err(|e| e.to_string())?;
        }
        for i in 0..n {
            let s = seed.wrapping_add(i as u64 * 7919);
            let title = format!(
                "{} {}",
                WORDS_A[(s % WORDS_A.len() as u64) as usize],
                WORDS_B[((s / 31) % WORDS_B.len() as u64) as usize]
            );
            let path = folder.join(format!("{:02} {title}.wav", i + 1));
            if !path.exists() {
                std::fs::write(&path, wav(&song(s))).map_err(|e| e.to_string())?;
                let edit = TagEdit {
                    title: Some(title),
                    artist: Some(artist.into()),
                    album: Some(album.into()),
                    album_artist: Some(artist.into()),
                    genre: Some(genre.into()),
                    year: Some(year),
                    track: Some(i as u32 + 1),
                    disc: None,
                    art: ArtAction::Keep,
                };
                write_tags(&path, &edit)?;
            }
            progress.fetch_add(1, Ordering::Relaxed);
        }
    }
    Ok(())
}

/// A short tune: a pentatonic melody over a bass note, with soft note envelopes.
fn song(seed: u64) -> Vec<i16> {
    let mut x = seed | 1;
    let mut rnd = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    const SCALE: [i32; 5] = [0, 2, 4, 7, 9];
    let root = 52 + (rnd() % 10) as i32; // MIDI note
    let beat = [0.25f32, 0.3, 0.2, 0.35][(rnd() % 4) as usize];
    let total = (RATE as f32 * SECS) as usize;
    let mut out = vec![0f32; total];
    let freq = |m: i32| 440.0 * 2f32.powf((m - 69) as f32 / 12.0);
    // melody
    let mut t0 = 0.0;
    while t0 < SECS - 0.1 {
        let deg = (rnd() % 8) as i32;
        let m = root + 12 + SCALE[(deg % 5) as usize] + 12 * (deg / 5);
        let len = beat * if rnd() % 5 == 0 { 2.0 } else { 1.0 };
        let f = freq(m);
        let (a, b) = ((t0 * RATE as f32) as usize, (((t0 + len) * RATE as f32) as usize).min(total));
        for (k, s) in out[a..b].iter_mut().enumerate() {
            let t = k as f32 / RATE as f32;
            let env = (t * 60.0).min(1.0) * (-t * 4.0 / len).exp();
            *s += 0.28 * env * ((TAU * f * t).sin() + 0.3 * (TAU * 2.0 * f * t).sin());
        }
        t0 += len;
    }
    // bass, one note per bar
    let bar = beat * 4.0;
    let mut t0 = 0.0;
    let mut i = 0;
    while t0 < SECS {
        let m = root - 12 + [0, 5, 7, 3][i % 4];
        let f = freq(m);
        let (a, b) = ((t0 * RATE as f32) as usize, (((t0 + bar) * RATE as f32) as usize).min(total));
        for (k, s) in out[a..b].iter_mut().enumerate() {
            let t = k as f32 / RATE as f32;
            let env = (t * 40.0).min(1.0) * (-t * 1.5 / bar).exp();
            *s += 0.22 * env * (TAU * f * t).sin();
        }
        t0 += bar;
        i += 1;
    }
    // fade in / out
    let fade = (RATE as f32 * 0.4) as usize;
    for k in 0..fade {
        let g = k as f32 / fade as f32;
        out[k] *= g;
        out[total - 1 - k] *= g;
    }
    out.iter().map(|s| (s.clamp(-1.0, 1.0) * 24000.0) as i16).collect()
}

fn wav(samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
}

/// Abstract artwork: a two-colour gradient with one of a few patterns on top.
fn cover_art(seed: u64, idx: usize) -> image::RgbImage {
    const N: u32 = 500;
    let h0 = (seed % 360) as f32 / 360.0;
    let h1 = h0 + 0.08 + ((seed >> 9) % 30) as f32 / 100.0;
    let (c0, c1) = (hsv(h0, 0.65, 0.35), hsv(h1, 0.75, 0.9));
    let ink = hsv(h0 + 0.5, 0.35, 0.97);
    let style = idx % 6;
    image::RgbImage::from_fn(N, N, |x, y| {
        let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
        let mut c = mix(c0, c1, (u * 0.4 + v * 0.8) * 0.9);
        let (dx, dy) = (u - 0.5, v - 0.5);
        let r = (dx * dx + dy * dy).sqrt();
        let a = match style {
            // sun with rings
            0 => {
                let ring = ((r * 40.0).sin() * 0.5 + 0.5) * (r > 0.22) as u8 as f32 * (r < 0.42) as u8 as f32 * 0.35;
                ((0.2 - r) * 120.0).clamp(0.0, 1.0) + ring
            }
            // diagonal stripes
            1 => (((u + v) * 14.0).sin() > 0.6) as u8 as f32 * 0.55,
            // dot grid
            2 => {
                let (gx, gy) = ((u * 9.0).fract() - 0.5, (v * 9.0).fract() - 0.5);
                (((0.22 - (gx * gx + gy * gy).sqrt()) * 60.0).clamp(0.0, 1.0)) * (0.3 + v * 0.7)
            }
            // waves along the bottom
            3 => {
                let w = 0.62 + 0.05 * (u * 18.0 + (v * 6.0).floor()).sin();
                ((v - w) * 90.0).clamp(0.0, 1.0) * (((v * 30.0).sin() > 0.0) as u8 as f32 * 0.4 + 0.4)
            }
            // big diamond outline
            4 => {
                let d = dx.abs() + dy.abs();
                ((0.025 - (d - 0.3).abs()) * 120.0).clamp(0.0, 1.0) + ((0.025 - (d - 0.18).abs()) * 120.0).clamp(0.0, 0.6)
            }
            // horizon with a moon
            _ => {
                let moon = ((0.1 - ((dx - 0.15).powi(2) + (dy + 0.15).powi(2)).sqrt()) * 150.0).clamp(0.0, 1.0);
                let ground = ((v - 0.7) * 80.0).clamp(0.0, 1.0) * 0.6;
                moon + ground
            }
        };
        c = mix(c, ink, a.min(1.0));
        // a little grain so it reads as print
        let g = (((x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663)) % 97) as f32 / 97.0 - 0.5) * 0.04;
        image::Rgb(c.map(|v| ((v + g).clamp(0.0, 1.0) * 255.0) as u8))
    })
}
