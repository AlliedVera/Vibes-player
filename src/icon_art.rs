//! The app's icon, drawn here: `cargo test make_icon -- --ignored` writes assets/icon.png and
//! assets/vibes.ico. A V whose right side is the stem of a b, on Vibes's deep teal.

/// Distance from p to the segment a-b.
fn seg(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The icon at `n` pixels square, drawn on a 256 grid.
pub fn draw(n: u32) -> image::RgbaImage {
    let s = n as f32 / 256.0;
    // thicker strokes when small, so they don't vanish
    let w = if n <= 24 { 34.0 } else if n <= 48 { 30.0 } else { 27.0 };
    let (top, bottom) = ([0x0f as f32, 0x36 as f32, 0x3c as f32], [0x07 as f32, 0x1c as f32, 0x20 as f32]);
    let (ink_top, ink_bottom) = ([0xe6 as f32, 0xff as f32, 0xf8 as f32], [0x6f as f32, 0xe0 as f32, 0xc8 as f32]);
    // the letters: V's left stroke, the shared stem, the b's bowl
    let (l0, l1) = ((52.0, 68.0), (118.0, 196.0));
    let (st0, st1) = ((138.0, 54.0), (118.0, 196.0));
    let (bc, br) = ((155.0, 160.0), 36.0);
    let mut img = image::RgbaImage::new(n, n);
    // a few samples a pixel, for smooth edges
    let k = 4;
    for y in 0..n {
        for x in 0..n {
            let (mut bg_a, mut ink_a) = (0.0f32, 0.0f32);
            for sy in 0..k {
                for sx in 0..k {
                    let p = ((x as f32 + (sx as f32 + 0.5) / k as f32) / s, (y as f32 + (sy as f32 + 0.5) / k as f32) / s);
                    // rounded square
                    let (r, m) = (58.0, 8.0);
                    let qx = (p.0 - 128.0).abs() - (128.0 - m - r);
                    let qy = (p.1 - 128.0).abs() - (128.0 - m - r);
                    let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
                    if d <= 0.0 {
                        bg_a += 1.0;
                    }
                    let ring = ((p.0 - bc.0).powi(2) + (p.1 - bc.1).powi(2)).sqrt() - br;
                    let dl = seg(p, l0, l1).min(seg(p, st0, st1)).min(ring.abs());
                    if dl <= w / 2.0 && d <= 0.0 {
                        ink_a += 1.0;
                    }
                }
            }
            let (bg_a, ink_a) = (bg_a / (k * k) as f32, ink_a / (k * k) as f32);
            let t = y as f32 / n as f32;
            let mut c = mix(top, bottom, t);
            // a soft light from the top left
            let glow = (1.0 - (((x as f32 / n as f32) - 0.25).powi(2) + (t - 0.15).powi(2)).sqrt() * 1.6).max(0.0);
            c = mix(c, [0x1d as f32, 0x5c as f32, 0x62 as f32], glow * 0.35);
            let ink = mix(ink_top, ink_bottom, ((y as f32 / s) - 50.0).max(0.0) / 150.0);
            let c = mix(c, ink, ink_a / bg_a.max(1e-3));
            img.put_pixel(x, y, image::Rgba([c[0] as u8, c[1] as u8, c[2] as u8, (bg_a * 255.0).round() as u8]));
        }
    }
    img
}

/// An .ico holding PNG pictures at these sizes.
pub fn ico(sizes: &[u32]) -> Vec<u8> {
    let pngs: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&n| {
            let mut b = vec![];
            draw(n).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
            b
        })
        .collect();
    let mut out = vec![0, 0, 1, 0];
    out.extend((sizes.len() as u16).to_le_bytes());
    let mut at = 6 + 16 * sizes.len() as u32;
    for (n, p) in sizes.iter().zip(&pngs) {
        let side = if *n >= 256 { 0 } else { *n as u8 };
        out.extend([side, side, 0, 0]);
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend((p.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        at += p.len() as u32;
    }
    for p in pngs {
        out.extend(p);
    }
    out
}

#[test]
#[ignore]
fn make_icon() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let out = std::env::var("VIBES_ICON_OUT").map(std::path::PathBuf::from).unwrap_or(dir);
    draw(256).save(out.join("icon.png")).unwrap();
    std::fs::write(out.join("vibes.ico"), ico(&[16, 20, 24, 32, 40, 48, 64, 128, 256])).unwrap();
    for n in [16, 32, 64] {
        draw(n).save(out.join(format!("icon-{n}.png"))).unwrap();
    }
}