//! The looks Vibes can wear: Glass (its own), Midnight, 8-bit and Aero. The rest of the app draws
//! through the helpers here (panels, pills, bars, text sizes), so a look reaches every window.
//!
//! 8-bit goes one step further: after everything is drawn, `Pixels` squares off whatever is still
//! round, so no corner is missed.

use super::*;
use egui::epaint::{CircleShape, CornerRadius, RectShape, Shadow};
use std::sync::atomic::AtomicU8;
use std::sync::OnceLock;

pub const GLASS: u8 = 0;
pub const MIDNIGHT: u8 = 1;
pub const PIXEL: u8 = 2;
pub const AERO: u8 = 3;

pub const NAMES: [&str; 4] = ["Glass", "Midnight", "8-bit", "Aero"];
pub const ABOUT: [&str; 4] = ["See-through panels over the colours of the cover", "Plain and black, for dark rooms", "Square corners, chunky pixels and pixel covers", "Glossy glass, blue sky and green hills, like it's 2007"];

static ID: AtomicU8 = AtomicU8::new(GLASS);
/// Pixels per point, for text that has to land on whole pixels.
static PPP: AtomicU32 = AtomicU32::new(0x3F80_0000);
/// A soft shine from top to bottom, laid over Aero's buttons and panels.
/// Which writing beyond Latin, Greek and Cyrillic has turned up in names (bits: see `SCRIPTS`).
static WRITING: AtomicU8 = AtomicU8::new(0);
static GLOSS: OnceLock<TextureHandle> = OnceLock::new();

pub fn id() -> u8 {
    ID.load(Ordering::Relaxed)
}

pub fn pixel() -> bool {
    id() == PIXEL
}

pub fn aero() -> bool {
    id() == AERO
}

pub fn note_scale(ctx: &egui::Context) {
    PPP.store(ctx.pixels_per_point().to_bits(), Ordering::Relaxed);
}

/// A text size as this look shows it. The pixel letters only stay sharp when each of their pixels
/// is a whole number of screen pixels, so there sizes step.
pub fn ts(size: f32) -> f32 {
    if !pixel() {
        return size;
    }
    let ppp = f32::from_bits(PPP.load(Ordering::Relaxed)).max(0.5);
    let dot = (size * ppp / pixel_font::EM_PIXELS + 0.35).floor().max((2.0 * ppp).floor().max(1.0));
    dot * pixel_font::EM_PIXELS / ppp
}

pub fn font(size: f32) -> FontId {
    FontId::proportional(ts(size))
}

/// Quieter text.
pub fn dim() -> Color32 {
    match id() {
        AERO => Color32::from_rgb(190, 219, 240),
        PIXEL => Color32::from_rgb(158, 160, 196),
        MIDNIGHT => Color32::from_rgb(138, 138, 146),
        _ => Color32::from_rgb(150, 150, 162),
    }
}

pub fn bg() -> Color32 {
    match id() {
        AERO => Color32::from_rgb(12, 74, 134),
        PIXEL => Color32::from_rgb(16, 14, 30),
        MIDNIGHT => Color32::BLACK,
        _ => Color32::from_rgb(14, 14, 18),
    }
}

/// Behind something solid, such as an empty cover.
pub fn panel() -> Color32 {
    match id() {
        AERO => Color32::from_rgb(14, 62, 112),
        PIXEL => Color32::from_rgb(28, 26, 50),
        _ => Color32::from_rgb(22, 22, 28),
    }
}

/// Fill of dialogs and drop-downs.
pub fn dialog() -> Color32 {
    match id() {
        AERO => Color32::from_rgba_unmultiplied(12, 58, 108, 240),
        PIXEL => Color32::from_rgb(24, 22, 46),
        MIDNIGHT => Color32::from_rgba_unmultiplied(15, 15, 17, 252),
        _ => Color32::from_rgba_unmultiplied(24, 24, 33, 248),
    }
}

/// The colour the buttons take when they don't follow the cover.
pub fn own_accent(id: u8) -> Color32 {
    match id {
        AERO => Color32::from_rgb(28, 142, 226),
        PIXEL => Color32::from_rgb(228, 59, 104),
        MIDNIGHT => Color32::from_rgb(92, 96, 110),
        _ => ACCENT,
    }
}

/// The line round boxes and buttons.
pub fn edge() -> Stroke {
    match id() {
        AERO => Stroke::new(1.0, Color32::from_white_alpha(120)),
        PIXEL => Stroke::new(2.0, Color32::from_rgb(196, 198, 232)),
        MIDNIGHT => Stroke::new(1.0, Color32::from_white_alpha(24)),
        _ => Stroke::new(1.0, Color32::from_white_alpha(EDGE)),
    }
}

/// How round the panels are here, for a given radius in Glass.
fn radius(r: u8) -> u8 {
    match id() {
        PIXEL => 0,
        AERO => (r as f32 * 0.6) as u8,
        _ => r,
    }
}

pub fn frame(r: u8) -> egui::Frame {
    let fill = match id() {
        AERO => Color32::from_rgba_unmultiplied(8, 56, 106, 176),
        PIXEL => Color32::from_rgb(24, 22, 46),
        MIDNIGHT => Color32::from_rgb(13, 13, 15),
        _ => Color32::from_rgba_unmultiplied(26, 26, 38, 118),
    };
    egui::Frame::new().fill(fill).stroke(edge()).corner_radius(CornerRadius::same(radius(r))).inner_margin(egui::Margin::symmetric(12, 6)).outer_margin(egui::Margin::symmetric(8, 5))
}

pub fn dialog_frame(margin: i8) -> egui::Frame {
    egui::Frame::new().fill(dialog()).stroke(edge()).corner_radius(CornerRadius::same(radius(18))).inner_margin(egui::Margin::same(margin)).shadow(shadow(true))
}

pub fn shadow(big: bool) -> Shadow {
    match id() {
        PIXEL => Shadow { offset: [6, 6], blur: 0, spread: 0, color: Color32::from_black_alpha(170) },
        _ if big => Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(150) },
        _ => Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(110) },
    }
}

/// Kinds of writing and the system fonts that have them.
const SCRIPTS: [(&[std::ops::RangeInclusive<char>], &[&str]); 3] = [
    (&['\u{2e80}'..='\u{a4cf}', '\u{f900}'..='\u{faff}', '\u{ff00}'..='\u{ffef}'], &["C:/Windows/Fonts/msyh.ttc", "C:/Windows/Fonts/YuGothM.ttc", "C:/Windows/Fonts/msgothic.ttc", "/System/Library/Fonts/Supplemental/Arial Unicode.ttf"]),
    (&['\u{1100}'..='\u{11ff}', '\u{ac00}'..='\u{d7af}'], &["C:/Windows/Fonts/malgun.ttf", "/System/Library/Fonts/Supplemental/Arial Unicode.ttf"]),
    (&['\u{0530}'..='\u{0dff}', '\u{0e00}'..='\u{0eff}', '\u{10a0}'..='\u{10ff}'], &["C:/Windows/Fonts/tahoma.ttf", "/System/Library/Fonts/Supplemental/Arial Unicode.ttf"]),
];

/// Looks through names for writing that needs another font, and has it loaded.
pub fn learn_writing<'a>(ctx: &egui::Context, names: impl Iterator<Item = &'a str>) {
    let mut need = 0u8;
    for c in names.flat_map(|n| n.chars()).filter(|c| *c >= '\u{0530}') {
        for (i, (ranges, _)) in SCRIPTS.iter().enumerate() {
            if ranges.iter().any(|r| r.contains(&c)) {
                need |= 1 << i;
            }
        }
    }
    if need & !WRITING.fetch_or(need, Ordering::Relaxed) != 0 {
        apply(ctx, id());
    }
}

/// A look's colours and letters, given to egui.
pub fn apply(ctx: &egui::Context, which: u8) {
    ID.store(which.min(AERO), Ordering::Relaxed);
    note_scale(ctx);
    let _ = GLOSS.get_or_init(|| ctx.load_texture("gloss", gloss_image(), TextureOptions::LINEAR));

    let mut fonts = egui::FontDefinitions::default();
    let mut lead = |name: &str, data: egui::FontData| {
        fonts.font_data.insert(name.into(), data.into());
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, name.into());
    };
    match id() {
        PIXEL => {
            let t = egui::FontTweak { hinting: Some(false), subpixel_binning: Some(false), ..Default::default() };
            lead("pixel", egui::FontData::from_owned(pixel_font::ttf()).tweak(t));
        }
        // the letters Windows 7 was written in, where there are any
        AERO => {
            if let Ok(b) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
                // it sits a little low in its line otherwise
                lead("segoe", egui::FontData::from_owned(b).tweak(egui::FontTweak { scale: 0.94, y_offset_factor: -0.05, ..Default::default() }));
            }
        }
        _ => {}
    }
    // writing the built-in letters don't have, from the system's own fonts, once it is needed
    let need = WRITING.load(Ordering::Relaxed);
    for (i, (_, files)) in SCRIPTS.iter().enumerate().filter(|(i, _)| need & (1 << i) != 0) {
        if let Some(b) = files.iter().find_map(|f| std::fs::read(f).ok()) {
            let name = format!("script{i}");
            fonts.font_data.insert(name.clone(), egui::FontData::from_owned(b).into());
            fonts.families.entry(egui::FontFamily::Proportional).or_default().push(name);
        }
    }
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    let w = Color32::from_white_alpha;
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = dialog();
    v.window_corner_radius = CornerRadius::same(radius(16));
    v.menu_corner_radius = CornerRadius::same(radius(12));
    v.window_stroke = edge();
    v.window_shadow = shadow(true);
    v.popup_shadow = shadow(false);
    v.extreme_bg_color = Color32::from_black_alpha(90);
    v.widgets.noninteractive.bg_fill = panel();
    let [rest, hover, press, line] = match id() {
        PIXEL => [20, 70, 100, 120],
        AERO => [44, 84, 110, 110],
        MIDNIGHT => [16, 34, 50, 22],
        _ => [24, 46, 64, 40],
    };
    v.widgets.inactive.weak_bg_fill = w(rest);
    v.widgets.hovered.weak_bg_fill = w(hover);
    v.widgets.active.weak_bg_fill = w(press);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, w(line));
    if id() == AERO {
        v.widgets.noninteractive.fg_stroke.color = Color32::from_gray(238);
        v.widgets.inactive.fg_stroke.color = Color32::WHITE;
        v.widgets.noninteractive.bg_stroke.color = w(60);
    }
    let round = CornerRadius::same(radius(12));
    for s in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        s.corner_radius = round;
        if pixel() {
            s.expansion = 0.0;
        }
    }
    v.selection.bg_fill = accent().linear_multiply(0.7);
    v.hyperlink_color = accent_bright();
    // always dark: otherwise a computer in light mode gets egui's light windows and menus
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        use egui::TextStyle::*;
        for (style, size) in [(Body, 14.0), (Button, 14.0), (Small, 12.0), (Heading, 17.0)] {
            s.text_styles.insert(style, font(size));
        }
        s.spacing.item_spacing = vec2(6.0, 5.0);
        s.spacing.button_padding = vec2(6.0, 2.0);
    });
}

// ------------------------------------------------------------------ painting

fn gloss_image() -> egui::ColorImage {
    const H: usize = 64;
    let px = (0..H)
        .map(|y| {
            let t = y as f32 / (H - 1) as f32;
            // bright over the top half, a clean break in the middle, a glow coming back at the bottom
            let a = if t < 0.5 { 0.62 - 0.62 * t } else { 0.30 * ((t - 0.5) / 0.5).powi(2) };
            Color32::from_white_alpha((a * 255.0) as u8)
        })
        .collect();
    egui::ColorImage::new([1, H], px)
}

/// The shine over a glossy thing; `strength` 0 to 1.
pub fn shine(p: &egui::Painter, rect: Rect, radius: impl Into<CornerRadius>, strength: f32) {
    if let Some(t) = GLOSS.get() {
        p.add(RectShape::filled(rect, radius, Color32::WHITE.gamma_multiply(strength)).with_texture(t.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
    }
}

/// The body of every button: `t` is how far the pointer has lit it up, `tint` its colour when it
/// is on or stands out.
pub fn pill(p: &egui::Painter, rect: Rect, radius: f32, t: f32, tint: Option<Color32>) {
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    let a = accent_bright();
    let toward = |a: Color32| {
        let mix = |v: u8| lerp(255.0, v as f32) as u8;
        [mix(a.r()), mix(a.g()), mix(a.b())]
    };
    match id() {
        AERO => {
            let c = tint.unwrap_or(Color32::from_rgb(26, 104, 176));
            let up = |v: u8| (v as f32 + (255.0 - v as f32) * 0.22 * t) as u8;
            let alpha = if tint.is_some() { 250 } else { lerp(150.0, 225.0) as u8 };
            p.rect_filled(rect.translate(vec2(0.0, 1.5)), radius, Color32::from_black_alpha(60));
            p.rect_filled(rect, radius, Color32::from_rgba_unmultiplied(up(c.r()), up(c.g()), up(c.b()), alpha));
            shine(p, rect.shrink(1.0), (radius - 1.0).max(0.0), lerp(0.82, 1.0));
            p.rect_stroke(rect, radius, Stroke::new(1.0, Color32::from_white_alpha(lerp(120.0, 200.0) as u8)), egui::StrokeKind::Inside);
        }
        PIXEL => {
            let c = tint.unwrap_or_else(|| shelf::mix(Color32::from_rgb(48, 46, 84), a, t * 0.55));
            let c = if tint.is_some() { shelf::mix(c, Color32::WHITE, t * 0.2) } else { c };
            let r = rect.shrink(1.0);
            p.rect_filled(r, 0.0, c);
            // lit from the top left, as buttons were drawn then
            let (hi, lo) = (Color32::from_white_alpha(110), Color32::from_black_alpha(130));
            for (area, col) in [
                (Rect::from_min_max(r.min, pos2(r.right(), r.top() + 2.0)), hi),
                (Rect::from_min_max(pos2(r.left(), r.top() + 2.0), pos2(r.left() + 2.0, r.bottom())), hi),
                (Rect::from_min_max(pos2(r.left() + 2.0, r.bottom() - 2.0), r.max), lo),
                (Rect::from_min_max(pos2(r.right() - 2.0, r.top() + 2.0), pos2(r.right(), r.bottom() - 2.0)), lo),
            ] {
                p.rect_filled(area, 0.0, col);
            }
        }
        MIDNIGHT => {
            let fill = match tint {
                Some(c) => Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), lerp(200.0, 255.0) as u8),
                None => Color32::from_white_alpha(lerp(15.0, 42.0) as u8),
            };
            p.rect_filled(rect, radius, fill);
        }
        _ => {
            let fill = match tint {
                Some(c) => Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), lerp(175.0, 235.0) as u8),
                // plain glass picks up the cover colour on hover
                None => {
                    let [r, g, b] = toward(a);
                    Color32::from_rgba_unmultiplied(r, g, b, lerp(24.0, 100.0) as u8)
                }
            };
            p.rect_filled(rect, radius, fill);
            p.rect_stroke(rect, radius, edge(), egui::StrokeKind::Inside);
            // the light catching its upper edge
            let k = radius.min(rect.width() / 2.0);
            p.line_segment([pos2(rect.left() + k, rect.top() + 0.5), pos2(rect.right() - k, rect.top() + 0.5)], Stroke::new(1.0, Color32::from_white_alpha(38)));
        }
    }
}

/// A place to type in, or a well something sits in.
pub fn well(p: &egui::Painter, rect: Rect, radius: f32, lit: f32) {
    let (fill, line) = match id() {
        AERO => (Color32::from_rgba_unmultiplied(4, 34, 70, 150), Color32::from_white_alpha((110.0 + 90.0 * lit) as u8)),
        PIXEL => (Color32::from_rgb(10, 9, 22), if lit > 0.5 { accent_bright() } else { Color32::from_rgb(110, 110, 150) }),
        MIDNIGHT => (Color32::from_white_alpha(12), Color32::from_white_alpha((14.0 + 80.0 * lit) as u8)),
        _ => (Color32::from_black_alpha(80), Color32::from_white_alpha((EDGE as f32 + 70.0 * lit) as u8)),
    };
    p.rect_filled(rect, radius, fill);
    p.rect_stroke(rect, radius, Stroke::new(if pixel() { 2.0 } else { 1.0 }, line), egui::StrokeKind::Inside);
}

/// A bar filled up to `t` (0 to 1), with a knob where `knob` says how big; for the volume and the
/// place in a song.
pub fn bar(p: &egui::Painter, track: Rect, t: f32, col: Color32, knob: f32) {
    let x = track.left() + track.width() * t.clamp(0.0, 1.0);
    let at = |h: f32| Rect::from_min_max(pos2(track.left(), track.center().y - h / 2.0), pos2(x, track.center().y + h / 2.0));
    match id() {
        PIXEL => {
            // a row of blocks, like an energy bar
            let (w, gap) = (4.0, 2.0);
            let n = ((track.width() + gap) / (w + gap)).floor().max(1.0) as usize;
            let on = (t * n as f32).round() as usize;
            for i in 0..n {
                let c = if i < on { col } else { Color32::from_white_alpha(34) };
                p.rect_filled(Rect::from_min_size(pos2(track.left() + i as f32 * (w + gap), track.center().y - 3.0), vec2(w, 6.0)), 0.0, c);
            }
            if knob > 0.0 {
                p.rect_filled(Rect::from_center_size(pos2(x, track.center().y), vec2(6.0, 14.0)), 0.0, Color32::WHITE);
            }
        }
        AERO => {
            let whole = Rect::from_center_size(track.center(), vec2(track.width(), 6.0));
            p.rect_filled(whole, 3.0, Color32::from_black_alpha(90));
            p.rect_stroke(whole, 3.0, Stroke::new(1.0, Color32::from_white_alpha(60)), egui::StrokeKind::Outside);
            p.rect_filled(at(6.0), 3.0, col);
            shine(p, at(6.0), 3.0, 0.9);
            if knob > 0.0 {
                let c = pos2(x, track.center().y);
                p.circle_filled(c + vec2(0.0, 1.0), knob + 2.0, Color32::from_black_alpha(80));
                p.circle_filled(c, knob + 1.5, Color32::from_rgb(214, 236, 250));
                p.circle_filled(c, knob - 1.0, accent());
                p.circle_filled(c - vec2(0.0, knob * 0.35), knob * 0.5, Color32::from_white_alpha(120));
            }
        }
        _ => {
            p.rect_filled(track, 2.0, Color32::from_white_alpha(40));
            p.rect_filled(at(track.height()), 2.0, col);
            if knob > 0.0 {
                p.circle_filled(pos2(x, track.center().y), knob, Color32::WHITE);
            }
        }
    }
}

/// Four colours, one per corner, spread smoothly over a rectangle.
pub fn grad(p: &egui::Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut m = egui::Mesh::default();
    for (at, c) in [(r.left_top(), top), (r.right_top(), top), (r.right_bottom(), bottom), (r.left_bottom(), bottom)] {
        m.colored_vertex(at, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

/// A glassy bubble.
pub fn bubble(p: &egui::Painter, c: Pos2, r: f32, a: f32) {
    let w = |v: f32| Color32::from_white_alpha((v * a) as u8);
    p.circle(c, r, w(26.0), Stroke::new((r * 0.05).max(1.0), w(120.0)));
    p.circle_filled(c - vec2(r * 0.35, r * 0.4), r * 0.2, w(190.0));
    p.circle_filled(c + vec2(r * 0.4, r * 0.45), r * 0.1, w(110.0));
}

/// Aero's desktop: sky, sunlight, bubbles and a green hill.
pub fn sky(p: &egui::Painter, rect: Rect) {
    let c = |r, g, b| Color32::from_rgb(r, g, b);
    let y = |t: f32| rect.top() + rect.height() * t;
    let band = |a: f32, b: f32| Rect::from_min_max(pos2(rect.left(), y(a)), pos2(rect.right(), y(b)));
    grad(p, band(0.0, 0.45), c(8, 62, 128), c(20, 122, 196));
    grad(p, band(0.45, 1.0), c(20, 122, 196), c(92, 190, 224));
    // light falling in from the upper left
    let o = rect.left_top() + vec2(rect.width() * 0.12, -rect.height() * 0.15);
    let far = rect.size().length();
    for (a, w) in [(18f32, 9f32), (36.0, 6.0), (54.0, 11.0), (74.0, 7.0)] {
        let dir = |d: f32| o + vec2(d.to_radians().cos(), d.to_radians().sin()) * far;
        let mut m = egui::Mesh::default();
        m.colored_vertex(o, Color32::from_white_alpha(46));
        m.colored_vertex(dir(a), Color32::TRANSPARENT);
        m.colored_vertex(dir(a + w), Color32::TRANSPARENT);
        m.add_triangle(0, 1, 2);
        p.add(Shape::mesh(m));
    }
    // two hills, the nearer one brighter
    for (base, amp, shift, top, bottom) in [(0.80, 0.045, 0.6, c(44, 142, 96), c(22, 92, 66)), (0.88, 0.05, 2.7, c(112, 190, 52), c(34, 112, 40))] {
        let mut m = egui::Mesh::default();
        const N: u32 = 28;
        for i in 0..=N {
            let t = i as f32 / N as f32;
            let x = rect.left() + rect.width() * t;
            m.colored_vertex(pos2(x, y(base - amp * (t * 3.6 + shift).sin())), top);
            m.colored_vertex(pos2(x, rect.bottom()), bottom);
            if i > 0 {
                let k = i * 2;
                m.add_triangle(k - 2, k - 1, k);
                m.add_triangle(k - 1, k + 1, k);
            }
        }
        p.add(Shape::mesh(m));
    }
    let unit = rect.width().min(rect.height());
    for (x, yy, r) in [(0.08, 0.30, 0.050), (0.93, 0.18, 0.075), (0.86, 0.42, 0.028), (0.16, 0.62, 0.030), (0.95, 0.66, 0.045), (0.05, 0.80, 0.020), (0.60, 0.07, 0.022)] {
        bubble(p, pos2(rect.left() + rect.width() * x, y(yy)), unit * r, 1.0);
    }
}

/// For pictures drawn smaller than they are and at an angle: without this they glitter.
/// Past their edges they go on mirrored, which the kaleidoscope uses.
pub const SMOOTH: TextureOptions = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), wrap_mode: egui::TextureWrapMode::MirroredRepeat, ..TextureOptions::LINEAR };

/// The same for covers in big pixels.
pub const BLOCKY: TextureOptions = TextureOptions { wrap_mode: egui::TextureWrapMode::MirroredRepeat, ..TextureOptions::NEAREST };

/// A picture as an old console would show it: big dots in few colours.
pub fn pixel_picture(img: &egui::ColorImage) -> egui::ColorImage {
    const N: usize = 88;
    // ordered dither, so skies and skin don't turn into flat patches
    const BAYER: [[f32; 4]; 4] = [[0.0, 8.0, 2.0, 10.0], [12.0, 4.0, 14.0, 6.0], [3.0, 11.0, 1.0, 9.0], [15.0, 7.0, 13.0, 5.0]];
    const STEPS: f32 = 9.0;
    let [w, h] = img.size();
    if w < N || h < N {
        return img.clone();
    }
    let mut px = Vec::with_capacity(N * N);
    for y in 0..N {
        for x in 0..N {
            let (mut sum, mut n) = ([0f32; 3], 0f32);
            for sy in (y * h / N)..((y + 1) * h / N) {
                for sx in (x * w / N)..((x + 1) * w / N) {
                    let c = img.pixels()[sy * w + sx];
                    if c.a() > 200 {
                        for (s, v) in sum.iter_mut().zip([c.r(), c.g(), c.b()]) {
                            *s += v as f32;
                        }
                        n += 1.0;
                    }
                }
            }
            if n == 0.0 {
                // a corner that was rounded off: its neighbour towards the middle, later
                px.push(Color32::TRANSPARENT);
                continue;
            }
            let d = (BAYER[y % 4][x % 4] + 0.5) / 16.0 - 0.5;
            let q = |v: f32| (((v / n / 255.0 * STEPS + d * 0.7).round() / STEPS).clamp(0.0, 1.0) * 255.0) as u8;
            px.push(Color32::from_rgb(q(sum[0]), q(sum[1]), q(sum[2])));
        }
    }
    for y in 0..N {
        for x in 0..N {
            if px[y * N + x].a() == 0 {
                let (ix, iy) = (x.clamp(6, N - 7), y.clamp(6, N - 7));
                px[y * N + x] = px[iy * N + ix];
            }
        }
    }
    egui::ColorImage::new([N, N], px)
}

/// A little player in one of the looks, for choosing between them.
pub fn preview(p: &egui::Painter, r: Rect, which: u8) {
    // the helpers draw in the look that is on: this one, for as long as it takes
    let was = ID.swap(which, Ordering::Relaxed);
    let q = p.with_clip_rect(p.clip_rect().intersect(r));
    let own = own_accent(which);
    match which {
        AERO => sky(&q, r),
        GLASS => grad(&q, r, Color32::from_rgb(112, 48, 74), Color32::from_rgb(26, 34, 66)),
        _ => {
            q.rect_filled(r, 0.0, bg());
        }
    }
    let u = r.height() / 10.0;
    let cover = Rect::from_center_size(r.center() - vec2(0.0, u * 1.9), Vec2::splat(u * 4.6));
    for (dx, k) in [(-4.4, 0.72), (4.4, 0.72), (0.0, 1.0)] {
        let c = Rect::from_center_size(cover.center() + vec2(dx * u, 0.0), cover.size() * k);
        let round = if which == PIXEL { 0.0 } else { 3.0 };
        q.rect_filled(c, round, shelf::mix(own, Color32::WHITE, if k < 1.0 { 0.1 } else { 0.3 }).gamma_multiply(if k < 1.0 { 0.6 } else { 1.0 }).to_opaque());
        q.rect_filled(Rect::from_center_size(c.center(), c.size() * 0.4), round, Color32::from_white_alpha(120));
    }
    let f = frame(16);
    let foot = Rect::from_min_max(pos2(r.left() + u * 0.5, r.bottom() - u * 3.1), r.max - Vec2::splat(u * 0.5));
    q.rect_filled(foot, if which == PIXEL { 0.0 } else { u * 0.7 }, f.fill);
    q.rect_stroke(foot, if which == PIXEL { 0.0 } else { u * 0.7 }, edge(), egui::StrokeKind::Inside);
    bar(&q, Rect::from_min_max(pos2(foot.left() + u, foot.center().y - 1.5), pos2(foot.right() - u * 4.2, foot.center().y + 1.5)), 0.6, shelf::mix(own, Color32::WHITE, 0.3), 0.0);
    let b = Rect::from_center_size(pos2(foot.right() - u * 2.2, foot.center().y), vec2(u * 2.9, u * 1.9));
    pill(&q, b, if which == PIXEL { 0.0 } else { u * 0.95 }, 0.0, Some(own));
    let c = b.center();
    q.add(Shape::convex_polygon(vec![c + vec2(-u * 0.35, -u * 0.5), c + vec2(u * 0.5, 0.0), c + vec2(-u * 0.35, u * 0.5)], Color32::WHITE, Stroke::NONE));
    ID.store(was, Ordering::Relaxed);
}

// ------------------------------------------------------------------ 8-bit

/// Squares off everything round, once a frame's shapes are all there. Only at work in 8-bit.
pub struct Pixels;

impl egui::Plugin for Pixels {
    fn debug_name(&self) -> &'static str {
        "pixels"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        if pixel() {
            output.shapes.iter_mut().for_each(|s| square_off(&mut s.shape));
        }
    }
}

fn square_off(s: &mut Shape) {
    match s {
        Shape::Vec(v) => v.iter_mut().for_each(square_off),
        Shape::Rect(r) => {
            r.corner_radius = CornerRadius::ZERO;
            r.blur_width = 0.0;
        }
        Shape::Circle(c) => *s = blocky(c),
        _ => {}
    }
}

/// A circle as a stack of rows a couple of points high.
fn blocky(c: &CircleShape) -> Shape {
    let d = if c.radius < 14.0 { 2.0 } else { 3.0 };
    let square = |x: f32, y: f32, w: f32, h: f32, col: Color32| Shape::rect_filled(Rect::from_min_size(pos2(x, y), vec2(w, h)), 0.0, col);
    let mut out = vec![];
    let rows = (c.radius / d).ceil().max(1.0) as i32;
    let half = |row: i32| {
        let y = (row as f32 + 0.5) * d;
        ((c.radius * c.radius - y * y).max(0.0).sqrt() / d).round() * d
    };
    if c.fill != Color32::TRANSPARENT {
        if c.radius <= 2.0 {
            out.push(square(c.center.x - c.radius, c.center.y - c.radius, c.radius * 2.0, c.radius * 2.0, c.fill));
        } else {
            for row in -rows..rows {
                let w = half(row);
                if w > 0.0 {
                    out.push(square(c.center.x - w, c.center.y + row as f32 * d, w * 2.0, d, c.fill));
                }
            }
        }
    }
    if c.stroke.width > 0.0 && c.stroke.color != Color32::TRANSPARENT {
        // each row reaches in to where the row beyond it ends, so the ring has no gaps
        for row in -rows..rows {
            let w = half(row);
            if w <= 0.0 {
                continue;
            }
            let beyond = if row < 0 { half(row - 1) } else { half(row + 1) };
            let run = (w - beyond.min(w)).max(d);
            let y = c.center.y + row as f32 * d;
            if run >= w {
                out.push(square(c.center.x - w, y, w * 2.0, d, c.stroke.color));
            } else {
                out.push(square(c.center.x - w, y, run, d, c.stroke.color));
                out.push(square(c.center.x + w - run, y, run, d, c.stroke.color));
            }
        }
    }
    Shape::Vec(out)
}

/// Draws rows of # and . centred on `c`, each dot `d` points.
pub fn dots(p: &egui::Painter, c: Pos2, rows: &str, d: f32, col: Color32) {
    let lines: Vec<&str> = rows.split('/').collect();
    let (w, h) = (lines[0].len() as f32 * d, lines.len() as f32 * d);
    let o = pos2((c.x - w / 2.0).round(), (c.y - h / 2.0).round());
    for (y, l) in lines.iter().enumerate() {
        let b = l.as_bytes();
        let mut x = 0;
        while x < b.len() {
            let start = x;
            while x < b.len() && b[x] == b'#' {
                x += 1;
            }
            if x > start {
                p.rect_filled(Rect::from_min_size(o + vec2(start as f32 * d, y as f32 * d), vec2((x - start) as f32 * d, d)), 0.0, col);
            }
            x += 1;
        }
    }
}

/// The icons as they were drawn on eight dots.
pub fn dot_icon(p: &egui::Painter, c: Pos2, icon: Icon, col: Color32) {
    let rows = match icon {
        Icon::Play => "##....../####..../######../########/######../####..../##......",
        Icon::Pause => "##..##/##..##/##..##/##..##/##..##/##..##/##..##",
        Icon::Next => "#....#/##...#/###..#/####.#/###..#/##...#/#....#",
        Icon::Prev => "#....#/#...##/#..###/#.####/#..###/#...##/#....#",
        Icon::Shuffle => "......#../##...###./..#.#.#../...#...../..#.#.#../##...###./......#..",
        Icon::ShuffleAlbum => "......#........./##...###....###./..#.#.#....#...#/...#.......#.#.#/..#.#.#....#...#/##...###....###./......#.........",
        Icon::Repeat => "..#....../.#######./..#.....#/........./#.....#../.#######./......#..",
        Icon::RepeatOne => "..#....../.#######./..#.#...#/....#..../#...#.#../.#######./......#..",
        Icon::Gear => "...#.../.#.#.#./..###../###.###/..###../.#.#.#./...#...",
        Icon::ViewArt => "########/#......#/#......#/#......#/#......#/#......#/#......#/########",
        Icon::ViewFlow => "..####../..####../#.####.#/#.####.#/#.####.#/#.####.#/..####../..####..",
        Icon::Mosaic => "###.###/###.###/###.###/......./###.###/###.###/###.###",
        Icon::Collapse => "#.....#/.#.#.#./..###../.#####./..###../.#.#.#./#.....#",
        Icon::Expand => "###..###/##....##/#......#/......../......../#......#/##....##/###..###",
        Icon::Close => "#.....#/.#...#./..#.#../...#.../..#.#../.#...#./#.....#",
        Icon::Library => "##.##.../##.##.#./##.##.##/##.##.##/##.##.##/##.##.##/##.##.##",
        Icon::Radio => "......#./....##../..##..../########/#.##...#/#.##.#.#/#......#/########",
        Icon::Visual => "...#..../...#..#./.#.#..#./.#.#.##./.#.####./######.#/########",
        Icon::Star(true) => "....#..../....#..../...###.../#########/.#######./..#####../..##.##../.##...##.",
        Icon::Star(false) => "....#..../...#.#.../...#.#.../####.####/.#.....#./..#.#.#../..##.##../.#.....#.",
        Icon::List => "#.######/......../#.######/......../#.######/......../#.######",
        Icon::Volume(v) if v < 0.01 => "...#....../..##....../####.#..#./####..##../####..##../..##.#..#./...#......",
        Icon::Volume(v) if v < 0.5 => "...#..../..##..../####.#../####..#./####.#../..##..../...#....",
        Icon::Volume(_) => "...#...#./..##....#/####.#..#/####..#.#/####.#..#/..##....#/...#...#.",
    };
    dots(p, c, rows, 2.0, col);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_text_lands_on_whole_pixels() {
        let was = id();
        ID.store(PIXEL, Ordering::Relaxed);
        for ppp in [1.0f32, 1.25, 1.5, 2.0] {
            PPP.store(ppp.to_bits(), Ordering::Relaxed);
            for s in [9.5, 11.0, 12.5, 14.0, 18.0, 22.0] {
                let dot = ts(s) * ppp / pixel_font::EM_PIXELS;
                assert!((dot - dot.round()).abs() < 1e-3 && dot >= 1.0, "{s} at {ppp}: {dot}");
            }
        }
        ID.store(was, Ordering::Relaxed);
    }

    #[test]
    fn a_pixel_circle_has_no_round_parts() {
        let mut s = Shape::circle_filled(pos2(50.0, 50.0), 20.0, Color32::RED);
        square_off(&mut s);
        let Shape::Vec(v) = &s else { panic!() };
        assert!(v.len() > 8);
        let b = s.visual_bounding_rect();
        assert!((b.width() - 40.0).abs() <= 4.0 && (b.height() - 40.0).abs() <= 4.0, "{b:?}");
    }
}
