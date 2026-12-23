//! Pictures for the outside of a jewel case: the front booklet, the spine and the back tray card.
//! Any image can be used; a box locked to the real shape of the part picks the piece to use, so a
//! scan of a whole tray card gives both the back and the spines.

use super::*;
use image::RgbaImage;

pub const ART_FRONT: u8 = 1;
pub const ART_SPINE: u8 = 2;
pub const ART_BACK: u8 = 4;
/// the disc itself, a cassette's label, or a record's label
pub const ART_MEDIA: u8 = 8;

const PARTS: [(u8, &str); 4] = [(ART_FRONT, "Front"), (ART_SPINE, "Spine"), (ART_BACK, "Back"), (ART_MEDIA, "Disc")];

use crate::media::{TAPE, VINYL};

/// Width : height of each printed part. A CD: front booklet 120 x 120 mm, spine 6.5 x 118, tray
/// card 138 x 118, the disc round. A cassette: its J-card's front and inside 64 x 103, its
/// spine 13.6 x 103, the label on the tape 87 x 43. A record: its sleeve square, its spine a
/// few mm, its label round.
fn aspect(part: u8, fmt: u8) -> f32 {
    match (part, fmt) {
        (ART_SPINE, TAPE) => 13.6 / 103.5,
        (ART_SPINE, VINYL) => 5.0 / 305.0,
        (ART_SPINE, _) => 6.5 / 118.0,
        (ART_FRONT | ART_BACK, TAPE) => 63.7 / 103.5,
        (ART_BACK, VINYL) => 1.0,
        (ART_BACK, _) => 138.0 / 118.0,
        (ART_MEDIA, TAPE) => 87.0 / 43.0,
        _ => 1.0,
    }
}

/// Size the cut piece is saved at.
fn out_size(part: u8, fmt: u8) -> (u32, u32) {
    let a = aspect(part, fmt);
    match part {
        ART_SPINE => ((800.0 * a).round().max(12.0) as u32, 800),
        ART_BACK if fmt == crate::media::CD => (940, 804),
        _ if a >= 1.0 => (1000.min((800.0 * a) as u32), (1000.min((800.0 * a) as u32) as f32 / a) as u32),
        _ => ((800.0 * a) as u32, 800),
    }
}

fn part_name(part: u8) -> &'static str {
    match part {
        ART_SPINE => "spine",
        ART_BACK => "back",
        ART_MEDIA => "inside",
        _ => "front",
    }
}

/// What the part is called for this format.
pub(crate) fn part_label(part: u8, fmt: u8) -> &'static str {
    match (part, fmt) {
        (ART_MEDIA, TAPE) => "Tape",
        (ART_MEDIA, VINYL) => "Record",
        (ART_MEDIA, _) => "Disc",
        (ART_FRONT, _) => "Front",
        (ART_SPINE, _) => "Spine",
        _ => "Back",
    }
}

fn hint(part: u8, fmt: u8) -> &'static str {
    match (part, fmt) {
        (ART_SPINE, TAPE) => "The spine of the J-card, along the side of the case.",
        (ART_SPINE, VINYL) => "The thin edge of the sleeve, where the title is printed.",
        (ART_SPINE, _) => "The thin strip on the hinge side. A tray card has one at each end: drag the box onto one.",
        (ART_BACK, TAPE) => "The inside of the J-card, where the songs are listed. The Songs tab then shows where each is printed.",
        (ART_BACK, VINYL) => "The back of the sleeve. Once it is saved, the Songs tab shows where each song is printed.",
        (ART_BACK, _) => "The tray card behind the CD, without its folded ends. Once it is saved, the Songs tab shows where each song is printed.",
        (ART_FRONT, TAPE) => "The front of the J-card, seen through the case.",
        (ART_FRONT, VINYL) => "The front of the sleeve.",
        (ART_MEDIA, TAPE) => "The label stuck on the cassette.",
        (ART_MEDIA, VINYL) => "The label in the middle of the record: put the round of it in the box.",
        (ART_MEDIA, _) => "The printed side of the disc: put the round of it in the box.",
        _ => "The square booklet cover.",
    }
}

fn art_dir() -> Option<PathBuf> {
    crate::data::data_dir().map(|d| d.join("Case Art"))
}

/// The longest side a case picture is shown at.
const ART_MAX: u32 = 1400;

/// From the background to the screen, about case pictures.
pub enum ArtMsg {
    /// a picture read for drawing (None: it couldn't be)
    Loaded { key: String, part: u8, id: u64, img: Option<egui::ColorImage>, gone: bool },
    /// a picture was changed on disk: read it again
    Changed { key: String, part: u8 },
}

pub(crate) fn art_path(key: &str, part: u8) -> Option<PathBuf> {
    let mut h: u64 = 1469598103934665603;
    for b in key.bytes() {
        h = (h ^ b as u64).wrapping_mul(1099511628211);
    }
    art_dir().map(|d| d.join(format!("{h:016x}-{}.png", part_name(part))))
}

fn to_color_image(img: &RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

/// The largest box of `a` (width : height) that fits in `w` x `h`, centred.
static OCR_TMP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Reads the text on a picture not saved anywhere (through a file of its own for a moment).
fn read_image(img: &RgbaImage) -> Option<Vec<crate::ocr::Line>> {
    let n = OCR_TMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!("vibes-read-{}-{n}.png", std::process::id()));
    img.save(&p).ok()?;
    let r = crate::ocr::recognize(&p).ok();
    let _ = std::fs::remove_file(&p);
    r
}

/// A picture turned upside down, and the text read on it so.
fn read_turned(path: &std::path::Path) -> Option<(RgbaImage, Vec<crate::ocr::Line>)> {
    let img = image::imageops::rotate180(&image::open(path).ok()?.to_rgba8());
    let lines = read_image(&img)?;
    Some((img, lines))
}

/// Whether a spine reads the other way round from Vibes's spines: its text should run top to
/// bottom, so it reads left to right on a case lying in a pile (its top to the left). Read both
/// ways round; the way that finds the album's name, else more real words, wins. None: can't tell.
fn spine_turned(path: &std::path::Path, names: &[String]) -> Option<bool> {
    let img = image::open(path).ok()?.to_rgba8();
    // laid down as in a pile, and made big enough to read
    let flat = image::imageops::rotate270(&img);
    let scale = (64.0 / flat.height().max(1) as f32).max(1.0);
    let flat = image::imageops::resize(&flat, (flat.width() as f32 * scale) as u32, (flat.height() as f32 * scale) as u32, image::imageops::FilterType::CatmullRom);
    // a margin round it: text right at the edge is often missed
    let mut padded = RgbaImage::from_pixel(flat.width() + 40, flat.height() + 40, image::Rgba([255, 255, 255, 255]));
    image::imageops::overlay(&mut padded, &flat, 20, 20);
    let a = read_image(&padded)?;
    let b = read_image(&image::imageops::rotate180(&padded))?;
    let names: Vec<&str> = names.iter().map(|s| s.as_str()).filter(|s| !s.trim().is_empty() && *s != "Unknown Artist").collect();
    let (sa, sb) = (crate::ocr::name_score(&a, &names), crate::ocr::name_score(&b, &names));
    if std::env::var("VIBES_SHOT").is_ok() {
        eprintln!("spine {}: as is {sa:.2} {:?}, turned {sb:.2} {:?}", path.display(), a.iter().map(|l| &l.text).collect::<Vec<_>>(), b.iter().map(|l| &l.text).collect::<Vec<_>>());
    }
    if (sa - sb).abs() >= 0.3 && sa.max(sb) >= 0.6 {
        return Some(sb > sa);
    }
    let (la, lb) = (crate::ocr::word_letters(&a), crate::ocr::word_letters(&b));
    if la.abs_diff(lb) >= 4 && la.max(lb) >= 2 * la.min(lb).max(2) {
        return Some(lb > la);
    }
    None
}

/// Where a record's label is on a photo of the whole record: the middle, if the ring round it is
/// the black of the vinyl. None if the picture is the label already.
fn record_label(img: &RgbaImage) -> Option<Rect> {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let side = w.min(h);
    let c = pos2(w / 2.0, h / 2.0);
    let mut dark = 0;
    let n = 72;
    for k in 0..n {
        let a = k as f32 / n as f32 * std::f32::consts::TAU;
        // between the label and the edge of the record
        let r = side * if k % 2 == 0 { 0.30 } else { 0.40 };
        let (x, y) = ((c.x + r * a.cos()) as u32, (c.y + r * a.sin()) as u32);
        let p = img.get_pixel(x.min(img.width() - 1), y.min(img.height() - 1));
        let (mx, mn) = (p[0].max(p[1]).max(p[2]) as i32, p[0].min(p[1]).min(p[2]) as i32);
        if mx < 70 && mx - mn < 30 {
            dark += 1;
        }
    }
    // a label is about a third across a record: a little more, so none of it is lost
    (dark * 10 >= n * 7).then(|| Rect::from_center_size(c, vec2(side * 0.36, side * 0.36)))
}

fn fit(w: f32, h: f32, a: f32) -> Rect {
    let (cw, ch) = if w / h > a { (h * a, h) } else { (w, w / a) };
    Rect::from_center_size(pos2(w / 2.0, h / 2.0), vec2(cw, ch))
}

enum Grab {
    /// pointer offset from the box's top-left
    Move(egui::Vec2),
    /// the corner that stays put
    Corner(Pos2),
}

/// Which part of a song box is held.
#[derive(Clone, Copy, PartialEq, Debug)]
enum MarkPart {
    /// a corner (0 top left, clockwise): turns the box about its middle
    Corner(usize),
    /// a side (0 top, clockwise): moves that side, the other stays
    Side(usize),
    /// anywhere inside: moves the whole box
    Inside,
    /// the handle above the top: bends the box into an arc
    Bend,
}

/// A song box taken hold of, and how it was when it was.
#[derive(Clone, Copy)]
struct MarkGrab {
    spot: usize,
    part: MarkPart,
    /// where the pointer went down, and the box's middle then, on screen
    from: Pos2,
    centre: Pos2,
    angle: f32,
    bend: f32,
    rect: [f32; 4],
}

pub struct ArtEditor {
    pub ai: usize,
    key: String,
    title: String,
    part: u8,
    /// the album's format: CD, cassette or record
    fmt: u8,
    /// on the booklet tab
    booklet: bool,
    src: Option<RgbaImage>,
    src_tex: Option<TextureHandle>,
    /// selection, in source pixels
    crop: Rect,
    grab: Option<Grab>,
    msg: String,
    /// marking where the songs are printed on the saved back, instead of cutting a picture
    marking: bool,
    /// where a tab's content has to end, so the window keeps one height
    bottom: f32,
    /// the song whose box is drawn next
    mark_song: usize,
    /// where the box being drawn started, as a fraction of the picture
    mark_from: Option<Pos2>,
    /// the song box being turned, resized or moved
    mark_grab: Option<MarkGrab>,
    /// the song boxes as they were before each change, for Ctrl + Z
    mark_undo: Vec<Vec<crate::ocr::Spot>>,
    /// the part of the back picture in view when zoomed in, as fractions of it
    mark_view: Rect,
    /// the window fills the whole app
    full: bool,
}

impl ArtEditor {
    fn reset_crop(&mut self) {
        if let Some(s) = &self.src {
            self.crop = fit(s.width() as f32, s.height() as f32, aspect(self.part, self.fmt));
            // a spine is usually at one end of a tray card scan
            if self.part == ART_SPINE {
                self.crop = self.crop.translate(vec2(-self.crop.left(), 0.0));
            }
        }
    }

    fn set_source(&mut self, ctx: &egui::Context, img: RgbaImage) {
        self.src_tex = Some(ctx.load_texture("case_art_src", to_color_image(&img), TextureOptions::LINEAR));
        self.src = Some(img);
        self.msg.clear();
        self.reset_crop();
    }

    fn load_bytes(&mut self, ctx: &egui::Context, bytes: &[u8]) {
        match image::load_from_memory(bytes) {
            Ok(i) => self.set_source(ctx, i.to_rgba8()),
            Err(e) => self.msg = format!("Can't read that image: {e}"),
        }
    }

    /// Keep the box inside the picture, shrinking it if it has to.
    fn clamp(&mut self) {
        let Some(s) = &self.src else { return };
        let (w, h) = (s.width() as f32, s.height() as f32);
        let a = aspect(self.part, self.fmt);
        let mut cw = self.crop.width().max(4.0 * a.max(1.0));
        let mut ch = cw / a;
        if cw > w {
            cw = w;
            ch = cw / a;
        }
        if ch > h {
            ch = h;
            cw = ch * a;
        }
        let x = self.crop.left().clamp(0.0, w - cw);
        let y = self.crop.top().clamp(0.0, h - ch);
        self.crop = Rect::from_min_size(pos2(x, y), vec2(cw, ch));
    }
}

/// Choices in one rounded track, the chosen one lit; a dot marks the ones already done.
/// Each item: label, done, enabled. Returns the one clicked.
fn segmented(ui: &mut Ui, salt: &str, items: &[(&str, bool, bool)], sel: usize) -> Option<usize> {
    let font = theme::font(13.5);
    let p = ui.painter().clone();
    let galleys: Vec<_> = items.iter().map(|it| p.layout_no_wrap(it.0.to_string(), font.clone(), Color32::WHITE)).collect();
    let widths: Vec<f32> = galleys.iter().zip(items).map(|(g, it)| g.size().x + 32.0 + if it.1 { 12.0 } else { 0.0 }).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 6.0, 34.0), Sense::hover());
    p.rect_filled(rect, 17.0, Color32::from_black_alpha(80));
    p.rect_stroke(rect, 17.0, Stroke::new(1.0, Color32::from_white_alpha(28)), egui::StrokeKind::Inside);
    let mut x = rect.left() + 3.0;
    let mut out = None;
    for (i, (g, &(_, done, enabled))) in galleys.into_iter().zip(items).enumerate() {
        let seg = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(widths[i], rect.height() - 6.0));
        x += widths[i];
        let resp = ui.interact(seg, ui.scope_id().with((salt, i)), if enabled { Sense::click() } else { Sense::hover() });
        let lit = ui.ctx().animate_bool_with_time(resp.id, i == sel, 0.16);
        if lit > 0.0 {
            p.rect_filled(seg, 14.0, accent().gamma_multiply(lit));
        } else if resp.hovered() && enabled {
            p.rect_filled(seg, 14.0, Color32::from_white_alpha(16));
        }
        let col = if !enabled {
            Color32::from_gray(105)
        } else if i == sel {
            Color32::WHITE
        } else {
            Color32::from_gray(200)
        };
        p.galley_with_override_text_color(pos2(seg.left() + 16.0, seg.center().y - g.size().y / 2.0), g, col);
        if done {
            p.circle_filled(pos2(seg.right() - 16.0, seg.center().y), 3.5, if i == sel { Color32::WHITE } else { DONE });
        }
        if !enabled {
            resp.on_hover_text("Save a back picture first");
        } else if resp.clicked() && i != sel {
            out = Some(i);
        }
    }
    out
}

/// Green for a part that is done.
const DONE: Color32 = Color32::from_rgb(120, 205, 150);

/// A soft box to group settings in.
fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_white_alpha(7))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(22)))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(12))
}

/// A rounded rectangle drawn in dashes, for a place to drop things.
fn dashed_round_rect(p: &egui::Painter, r: Rect, radius: f32, stroke: Stroke) {
    let mut pts = vec![];
    let corners = [(r.right_top() + vec2(-radius, radius), -90.0), (r.right_bottom() + vec2(-radius, -radius), 0.0), (r.left_bottom() + vec2(radius, -radius), 90.0), (r.left_top() + vec2(radius, radius), 180.0)];
    for (c, start) in corners {
        for k in 0..=8 {
            let a = (start + k as f32 * 90.0 / 8.0f32).to_radians();
            pts.push(c + radius * vec2(a.cos(), a.sin()));
        }
    }
    pts.push(pts[0]);
    p.extend(Shape::dashed_line(&pts, stroke, 7.0, 5.0));
}

/// A little framed landscape: "a picture goes here".
fn picture_glyph(p: &egui::Painter, c: Pos2, col: Color32) {
    let r = Rect::from_center_size(c, vec2(64.0, 50.0));
    p.rect_stroke(r, 7.0, Stroke::new(2.0, col), egui::StrokeKind::Inside);
    p.circle_filled(r.left_top() + vec2(19.0, 16.0), 5.0, col);
    let hill = vec![r.left_bottom() + vec2(8.0, -8.0), r.left_bottom() + vec2(26.0, -26.0), r.left_bottom() + vec2(36.0, -16.0), r.left_bottom() + vec2(44.0, -24.0), r.right_bottom() + vec2(-8.0, -8.0)];
    p.add(Shape::line(hill, Stroke::new(2.0, col)));
}

impl App {
    /// An album now goes by `new` instead of `old` (its name or artist changed): what Vibes keeps
    /// for it moves along, pictures included. Nothing already kept under `new` is replaced.
    pub(super) fn rekey_album(&mut self, old: &str, new: &str) {
        fn take<V>(m: &mut HashMap<String, V>, old: &str, new: &str) {
            if !m.contains_key(new) {
                if let Some(v) = m.remove(old) {
                    m.insert(new.to_string(), v);
                }
            }
        }
        if !self.cfg.case_art.contains_key(new) {
            if let Some(bits) = self.cfg.case_art.remove(old) {
                for part in [ART_FRONT, ART_SPINE, ART_BACK, ART_MEDIA] {
                    if bits & part != 0 {
                        if let (Some(a), Some(b)) = (art_path(old, part), art_path(new, part)) {
                            let _ = std::fs::rename(a, b);
                        }
                        self.lib.forget_art(&(old.to_string(), part));
                    }
                }
                self.cfg.case_art.insert(new.to_string(), bits);
            }
        }
        if let (Some(a), Some(b)) = (crate::lookup::cover_file(old), crate::lookup::cover_file(new)) {
            if a.is_file() && !b.exists() {
                let _ = std::fs::rename(a, b);
            }
        }
        take(&mut self.cfg.case_spots, old, new);
        take(&mut self.cfg.case_gen, old, new);
        take(&mut self.cfg.case_format, old, new);
        take(&mut self.cfg.booklets, old, new);
        take(&mut self.cfg.eq2_albums, old, new);
        take(&mut self.cfg.mb_release, old, new);
        take(&mut self.cfg.meta_found, old, new);
        take(&mut self.cfg.meta_checked, old, new);
        crate::lookup::rekey_undo(old, new);
        take(&mut self.cfg.heard, old, new);
        if self.cfg.case_back_list.iter().any(|k| k == old) && !self.cfg.case_back_list.iter().any(|k| k == new) {
            self.cfg.case_back_list.retain(|k| k != old);
            self.cfg.case_back_list.push(new.to_string());
        }
    }

    pub(super) fn has_art(&self, ai: usize, part: u8) -> bool {
        self.cfg.case_art.get(&self.albums[ai].key).is_some_and(|m| m & part != 0)
    }

    /// The saved picture for one part of an album's case, loaded on first use.
    /// A case picture to draw. Read in the background the first time (the data folder may be on
    /// the network, and the pictures are big), so drawing never waits: None until it's ready.
    pub(super) fn case_art(&mut self, ctx: &egui::Context, ai: usize, part: u8) -> Option<TextureId> {
        if !self.has_art(ai, part) {
            return None;
        }
        let k = (self.albums[ai].key.clone(), part);
        if let Some(t) = self.lib.art_tex.get(&k) {
            return Some(t.id());
        }
        // a couple at a time, the rest when those are done
        if self.lib.art_loading.contains_key(&k) || self.lib.art_loading.len() >= 2 {
            return None;
        }
        // couldn't be read a moment ago: again in a while
        if self.lib.art_failed.get(&k).is_some_and(|t| t.elapsed().as_secs() < 30) {
            return None;
        }
        let Some(path) = art_path(&k.0, part) else { return None };
        self.lib.art_jobs += 1;
        let id = self.lib.art_jobs;
        self.lib.art_loading.insert(k.clone(), id);
        let (tx, ctx) = (self.lib.art_sender(), ctx.clone());
        std::thread::spawn(move || {
            let img = image::open(&path).ok().map(|i| {
                // no bigger than an open case is drawn
                let i = if i.width().max(i.height()) > ART_MAX { i.resize(ART_MAX, ART_MAX, image::imageops::FilterType::Triangle) } else { i };
                to_color_image(&i.to_rgba8())
            });
            // gone for good only if its folder is there and it isn't: a network drive that
            // dropped out for a moment, or a half-written file, is tried again later
            let gone = img.is_none() && path.parent().is_some_and(|d| d.is_dir()) && !path.exists();
            let _ = tx.send(ArtMsg::Loaded { key: k.0, part, id, img, gone });
            ctx.request_repaint();
        });
        None
    }

    /// Every frame: case pictures read in the background go on screen, a couple a frame, and ones
    /// changed in the background are read again.
    pub(super) fn poll_art(&mut self, ctx: &egui::Context) {
        let Some((_, rx)) = &self.lib.art_chan else { return };
        let msgs: Vec<ArtMsg> = rx.try_iter().take(2).collect();
        if !msgs.is_empty() {
            ctx.request_repaint();
        }
        for m in msgs {
            match m {
                ArtMsg::Changed { key, part } => self.lib.forget_art(&(key, part)),
                ArtMsg::Loaded { key, part, id, img, gone } => {
                    let k = (key, part);
                    // it changed again while being read: the newer load counts
                    if self.lib.art_loading.get(&k) != Some(&id) {
                        continue;
                    }
                    self.lib.art_loading.remove(&k);
                    match img {
                        Some(img) => {
                            let t = ctx.load_texture(format!("case-{part}-{}", k.0), img, theme::SMOOTH);
                            self.lib.art_failed.remove(&k);
                            self.lib.art_tex.insert(k, t);
                        }
                        None if !gone => {
                            self.lib.art_failed.insert(k, std::time::Instant::now());
                            ctx.request_repaint_after(std::time::Duration::from_secs(31));
                        }
                        // the file is gone: forget it rather than trying again
                        None => {
                            if let Some(m) = self.cfg.case_art.get_mut(&k.0) {
                                *m &= !part;
                            }
                        }
                    }
                }
            }
        }
    }

    /// A case picture at once, for the case art window, where it is worked on.
    pub(super) fn case_art_now(&mut self, ctx: &egui::Context, ai: usize, part: u8) -> Option<TextureId> {
        if !self.has_art(ai, part) {
            return None;
        }
        let key = self.albums[ai].key.clone();
        if let Some(t) = self.lib.art_tex.get(&(key.clone(), part)) {
            return Some(t.id());
        }
        let img = art_path(&key, part).and_then(|p| image::open(p).ok()).map(|i| i.to_rgba8());
        match img {
            Some(img) => {
                let t = ctx.load_texture(format!("case-{part}-{key}"), to_color_image(&img), theme::SMOOTH);
                let id = t.id();
                self.lib.art_tex.insert((key, part), t);
                Some(id)
            }
            None => {
                // the file is gone: forget it rather than trying every frame
                if let Some(m) = self.cfg.case_art.get_mut(&key) {
                    *m &= !part;
                }
                None
            }
        }
    }

    pub(super) fn open_art_editor(&mut self, _ctx: &egui::Context, ai: usize) {
        let a = &self.albums[ai];
        self.lib.art_editor = Some(ArtEditor {
            ai,
            key: a.key.clone(),
            title: a.name.clone(),
            part: ART_FRONT,
            fmt: self.fmt_of(ai),
            booklet: false,
            src: None,
            src_tex: None,
            crop: Rect::ZERO,
            grab: None,
            msg: String::new(),
            marking: false,
            bottom: 0.0,
            mark_song: 0,
            mark_from: None,
            mark_grab: None,
            mark_undo: Vec::new(),
            mark_view: Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            full: false,
        });
    }

    /// The editor opened from the back of a case: on its songs if it has a back picture.
    pub(super) fn open_art_editor_back(&mut self, ctx: &egui::Context, ai: usize) {
        self.open_art_editor(ctx, ai);
        let has = self.has_art(ai, ART_BACK);
        if let Some(ed) = self.lib.art_editor.as_mut() {
            ed.part = ART_BACK;
            ed.marking = has;
        }
    }

    /// The editor on its booklet tab.
    pub(super) fn open_art_editor_booklet(&mut self, ctx: &egui::Context, ai: usize) {
        self.open_art_editor(ctx, ai);
        if let Some(ed) = self.lib.art_editor.as_mut() {
            ed.booklet = true;
        }
    }

    /// Files dropped while the editor is on its booklet tab become pages. True if taken.
    pub(super) fn art_editor_takes_pages(&mut self, files: &[PathBuf]) -> bool {
        let Some(ed) = self.lib.art_editor.as_ref().filter(|e| e.booklet) else { return false };
        let ai = ed.ai;
        let msg = match self.add_booklet_pages(ai, files) {
            Ok(0) => "Only pictures and PDFs can be booklet pages".to_string(),
            Ok(n) => format!("Added {n} page{}", if n == 1 { "" } else { "s" }),
            Err(e) => format!("Couldn't add it: {e}"),
        };
        if let Some(ed) = self.lib.art_editor.as_mut() {
            ed.msg = msg;
        }
        true
    }

    /// The booklet: its pages, added from pictures or a PDF, and a way to read it.
    fn booklet_tab(&mut self, ui: &mut Ui, ctx: &egui::Context, ed: &mut ArtEditor) {
        ui.label(egui::RichText::new("Scanned pages or a PDF. Pages are read here like an open booklet; a PDF opens in your PDF viewer.").size(theme::ts(12.5)).color(dim()));
        ui.add_space(8.0);
        let pages = self.booklet_pages(ed.ai);
        let w = ui.available_width();
        let (zone, _) = ui.allocate_exact_size(vec2(w, (ed.bottom - ui.cursor().top() - 44.0).max(200.0)), Sense::hover());
        let dropping = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let p = ui.painter().clone();
        p.rect_filled(zone, 14.0, Color32::from_white_alpha(if dropping { 18 } else { 6 }));
        dashed_round_rect(&p, zone.shrink(0.5), 14.0, Stroke::new(1.2, if dropping { accent_bright() } else { Color32::from_white_alpha(34) }));
        if pages.is_empty() {
            picture_glyph(&p, zone.center() - vec2(0.0, 20.0), if dropping { accent_bright() } else { Color32::from_gray(120) });
            p.text(zone.center() + vec2(0.0, 30.0), Align2::CENTER_CENTER, "Drop the pages or a PDF here", theme::font(15.0), Color32::from_gray(230));
        } else {
            // the pages, small, in order; click one to read from there
            let (tw, th, gap) = (84.0, 112.0, 12.0);
            let cols = ((zone.width() - 24.0 + gap) / (tw + gap)).floor().max(1.0) as usize;
            let rows = ((zone.height() - 24.0 + gap) / (th + 20.0 + gap)).floor().max(1.0) as usize;
            for (i, path) in pages.iter().enumerate().take(cols * rows) {
                let (c, r) = (i % cols, i / cols);
                let cell = Rect::from_min_size(zone.min + vec2(12.0 + c as f32 * (tw + gap), 12.0 + r as f32 * (th + 20.0 + gap)), vec2(tw, th));
                let resp = ui.interact(cell, ui.id().with(("page", i)), Sense::click());
                match self.booklet_page(ctx, ed.ai, i) {
                    crate::booklet::Page::Loading(_) => {
                        p.rect_filled(cell, 6.0, Color32::from_white_alpha(14));
                    }
                    crate::booklet::Page::Ready(t) => {
                        let [iw, ih] = t.size();
                        let a = iw as f32 / ih as f32;
                        let fit = if a > tw / th { vec2(tw, tw / a) } else { vec2(th * a, th) };
                        let pr = Rect::from_center_size(cell.center(), fit);
                        p.image(t.id(), pr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    crate::booklet::Page::No => {
                        p.rect_filled(cell, 6.0, Color32::from_rgb(170, 50, 50));
                        let pdf = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
                        p.text(cell.center(), Align2::CENTER_CENTER, if pdf { "PDF" } else { "?" }, theme::font(20.0), Color32::WHITE);
                    }
                }
                if resp.hovered() {
                    p.rect_stroke(cell.expand(2.0), 6.0, Stroke::new(1.5, accent_bright()), egui::StrokeKind::Outside);
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                p.text(pos2(cell.center().x, cell.bottom() + 10.0), Align2::CENTER_CENTER, (i + 1).to_string(), theme::font(11.5), dim());
                if resp.clicked() {
                    self.lib.booklet = Some((ed.ai, i));
                }
            }
            if pages.len() > cols * rows {
                p.text(zone.right_bottom() - vec2(14.0, 12.0), Align2::RIGHT_BOTTOM, format!("and {} more", pages.len() - cols * rows), theme::font(12.0), dim());
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if glass_button(ui, "Add pages or a PDF...", true).clicked() {
                if let Some(files) = rfd::FileDialog::new().set_title("Booklet pages").add_filter("Pictures and PDFs", &crate::booklet::KINDS).pick_files() {
                    ed.msg = match self.add_booklet_pages(ed.ai, &files) {
                        Ok(n) => format!("Added {n} page{}", if n == 1 { "" } else { "s" }),
                        Err(e) => format!("Couldn't add it: {e}"),
                    };
                }
            }
            if !pages.is_empty() && glass_button(ui, "Read it", false).clicked() {
                self.lib.booklet = Some((ed.ai, 0));
            }
            if !pages.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let remove = egui::Button::new(egui::RichText::new("Remove booklet").size(theme::ts(12.5)).color(Color32::from_rgb(235, 140, 130))).frame(false);
                    if ui.add(remove).on_hover_text("Deletes Vibes' copy of the pages; your own files are not touched").clicked() {
                        self.remove_booklet(ed.ai);
                        ed.msg = "Booklet removed".into();
                    }
                });
            }
        });
    }

    /// An image dropped on the window while the editor is open becomes its source.
    pub(super) fn art_editor_takes_drop(&mut self, ctx: &egui::Context, bytes: &[u8]) -> bool {
        match self.lib.art_editor.as_mut() {
            Some(ed) => {
                ed.load_bytes(ctx, bytes);
                true
            }
            None => false,
        }
    }

    /// For development: see VIBES_ART_SRC in dev_hooks.
    pub(super) fn lib_dev_art(&mut self, ctx: &egui::Context, src: &str, save: bool) {
        self.lib_prepare_pub();
        let Some(&ai) = self.lib.order.first() else { return };
        self.open_art_editor(ctx, ai);
        // VIBES_ART_PART=1/2/4: start on the front, spine or back
        // (8: what is inside, 16: the booklet)
        if let (Some(ed), Some(p)) = (self.lib.art_editor.as_mut(), std::env::var("VIBES_ART_PART").ok().and_then(|v| v.parse::<u8>().ok())) {
            if p == 16 {
                ed.booklet = true;
            } else {
                ed.part = p;
            }
        }
        let Ok(bytes) = std::fs::read(src) else { return };
        let Some(mut ed) = self.lib.art_editor.take() else { return };
        ed.load_bytes(ctx, &bytes);
        if save {
            for (p, _) in PARTS {
                ed.part = p;
                ed.reset_crop();
                self.save_art(&mut ed);
            }
            ed.part = ART_SPINE;
            ed.reset_crop();
        }
        // VIBES_MARK=zoom: the Songs tab, zoomed in that much, with turned boxes on the first songs;
        // VIBES_ART_FULL=1: the window filling the app
        if let Some(z) = std::env::var("VIBES_MARK").ok().and_then(|v| v.parse::<f32>().ok()) {
            ed.part = ART_BACK;
            ed.marking = true;
            ed.src = None;
            let w = 1.0 / z.max(1.0);
            ed.mark_view = clamp_view(Rect::from_min_size(pos2(0.2, 0.2), vec2(w, w)));
            let titles: Vec<String> = self.albums[ai].tracks.iter().map(|&t| self.tracks[t].title.clone()).collect();
            let spots = titles.iter().take(3).enumerate().map(|(i, t)| crate::ocr::Spot { title: t.clone(), rect: [0.25 + i as f32 * 0.15, 0.3 + i as f32 * 0.12, 0.22, 0.05], manual: true, angle: [-30.0, 0.0, 45.0][i], bend: [0.0, 0.0, 0.3][i] }).collect();
            self.cfg.case_spots.insert(ed.key.clone(), spots);
        }
        ed.full = std::env::var("VIBES_ART_FULL").is_ok();
        self.lib.art_editor = Some(ed);
    }

    fn save_art(&mut self, ed: &mut ArtEditor) {
        let Some(src) = &ed.src else { return };
        let Some(path) = art_path(&ed.key, ed.part) else {
            ed.msg = "No place to save pictures".into();
            return;
        };
        let c = ed.crop;
        let piece = image::imageops::crop_imm(src, c.left() as u32, c.top() as u32, c.width().max(1.0) as u32, c.height().max(1.0) as u32).to_image();
        let (w, h) = out_size(ed.part, ed.fmt);
        let out = image::imageops::resize(&piece, w, h, image::imageops::FilterType::Lanczos3);
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        match crate::data::save_png_safely(&out, &path) {
            Ok(()) => {
                *self.cfg.case_art.entry(ed.key.clone()).or_default() |= ed.part;
                self.lib.forget_art(&(ed.key.clone(), ed.part));
                if ed.part == ART_BACK {
                    self.covers.remove(&ed.key);
                }
                if ed.part == ART_SPINE {
                    self.queue_spine_check(&ed.key.clone());
                }
                ed.msg = format!("{} saved", part_label(ed.part, ed.fmt));
                if ed.part == ART_BACK {
                    self.start_ocr(&ed.key);
                    ed.msg += ". Now reading the song titles on it.";
                    ed.marking = true;
                }
            }
            Err(e) => ed.msg = format!("Couldn't save: {e}"),
        }
    }

    /// A picture of one part was saved: it's drawn anew, a back's song names are read, a spine is
    /// checked for which way up it reads.
    pub(super) fn part_picture_saved(&mut self, key: &str, part: u8) {
        let key = key.to_string();
        *self.cfg.case_art.entry(key.clone()).or_default() |= part;
        self.lib.forget_art(&(key.clone(), part));
        if part == ART_BACK {
            // the colour of the cases made up for it takes the new back in
            self.covers.remove(&key);
            // its song names are read, so they can be clicked on the back; a scan the wrong way
            // up is turned over
            self.cfg.case_spots.remove(&key);
            self.lib.ocr_turn_ok.insert(key.clone());
            self.queue_ocr(&key);
        }
        if part == ART_SPINE {
            self.queue_spine_check(&key);
        }
    }
}

/// Cuts a picture of one part to its shape and saves it as the album's. Slow (a big picture is
/// decoded, shrunk and written as PNG, maybe on the network): not for the screen's thread.
pub(crate) fn make_part_picture(key: &str, fmt: u8, part: u8, bytes: &[u8], on_tray: bool) -> Result<(), String> {
    {
        let mut img = image::load_from_memory(bytes).map_err(|e| e.to_string())?.to_rgba8();
        let a = aspect(part, fmt);
        let c = if part == ART_SPINE && on_tray {
            // the end of a tray card: 6.5 of its 151 mm
            let w = (img.width() as f32 * 6.5 / 151.0).max(1.0);
            Rect::from_min_size(egui::Pos2::ZERO, vec2(w, img.height() as f32))
        } else {
            if part == ART_SPINE && img.width() > img.height() {
                img = image::imageops::rotate90(&img);
            }
            fit(img.width() as f32, img.height() as f32, a)
        };
        // a record photographed whole: only its label in the middle is wanted
        let c = if part == ART_MEDIA && fmt == VINYL { record_label(&img).unwrap_or(c) } else { c };
        let piece = image::imageops::crop_imm(&img, c.left().max(0.0) as u32, c.top().max(0.0) as u32, c.width().max(1.0) as u32, c.height().max(1.0) as u32).to_image();
        let (w, h) = out_size(part, fmt);
        let out = image::imageops::resize(&piece, w, h, image::imageops::FilterType::Triangle);
        let path = art_path(key, part).ok_or("No place to save pictures")?;
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        crate::data::save_png_safely(&out, &path)?;
        Ok(())
    }
}

impl App {

    /// Checks a spine picture reads the same way round as the rest: next, if another is checked.
    pub(super) fn queue_spine_check(&mut self, key: &str) {
        self.cfg.spine_upright.remove(key);
        if !self.lib.spine_queue.iter().any(|k| k == key) {
            self.lib.spine_queue.push(key.to_string());
        }
    }

    /// Spines checked one at a time in the background; those saved before are looked over once.
    pub(super) fn poll_spine_check(&mut self, ctx: &egui::Context) {
        if !self.lib.spines_swept && !self.albums.is_empty() {
            self.lib.spines_swept = true;
            let mut keys: Vec<String> = self.cfg.case_art.iter().filter(|(k, b)| *b & ART_SPINE != 0 && !self.cfg.spine_upright.contains(*k)).map(|(k, _)| k.clone()).collect();
            keys.sort();
            for k in keys {
                if !self.lib.spine_queue.contains(&k) {
                    self.lib.spine_queue.push(k);
                }
            }
        }
        if let Some((key, rx)) = &self.lib.spine_check {
            let res = match rx.try_recv() {
                Ok(r) => r,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200));
                    return;
                }
                Err(_) => None,
            };
            let key = key.clone();
            self.lib.spine_check = None;
            // a hand turn while it was being read wins
            if !self.cfg.spine_upright.contains(&key) {
                if res == Some(true) {
                    if let Some(path) = art_path(&key, ART_SPINE) {
                        // turned over in the background: it's read and written on the data folder
                        let (tx, k, ctx) = (self.lib.art_sender(), key.clone(), ctx.clone());
                        std::thread::spawn(move || {
                            if let Ok(img) = image::open(&path) {
                                if crate::data::save_png_safely(&image::imageops::rotate180(&img.to_rgba8()), &path).is_ok() {
                                    if std::env::var("VIBES_SHOT").is_ok() {
                                        eprintln!("spine turned over: {k}");
                                    }
                                    let _ = tx.send(ArtMsg::Changed { key: k, part: ART_SPINE });
                                    ctx.request_repaint();
                                }
                            }
                        });
                    }
                }
                self.cfg.spine_upright.insert(key);
            }
        }
        // the next, when no case art window is open (its picture may be about to change)
        if self.lib.spine_check.is_some() || self.lib.art_editor.is_some() || self.lib.spine_queue.is_empty() {
            return;
        }
        let key = self.lib.spine_queue.remove(0);
        let Some(ai) = self.albums.iter().position(|a| a.key == key) else { return };
        let Some(path) = art_path(&key, ART_SPINE).filter(|p| p.exists()) else {
            self.cfg.spine_upright.insert(key);
            return;
        };
        let a = &self.albums[ai];
        let names = vec![a.name.clone(), a.artist.clone()];
        let (tx, rx) = std::sync::mpsc::channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(spine_turned(&path, &names));
            c.request_repaint();
        });
        self.lib.spine_check = Some((key, rx));
    }

    /// Turns the saved picture of this part upside down, in place.
    fn flip_art(&mut self, ed: &mut ArtEditor) {
        let Some(path) = art_path(&ed.key, ed.part) else { return };
        match image::open(&path) {
            Ok(img) => match crate::data::save_png_safely(&image::imageops::rotate180(&img.to_rgba8()), &path) {
                Ok(()) => {
                    self.lib.forget_art(&(ed.key.clone(), ed.part));
                    if ed.part == ART_SPINE {
                        // your way round is kept
                        self.lib.spine_queue.retain(|k| *k != ed.key);
                        self.cfg.spine_upright.insert(ed.key.clone());
                    }
                    ed.msg = format!("{} turned upside down", part_label(ed.part, ed.fmt));
                }
                Err(e) => ed.msg = format!("Couldn't save: {e}"),
            },
            Err(e) => ed.msg = format!("Couldn't read the picture: {e}"),
        }
    }

    fn reset_art(&mut self, ed: &mut ArtEditor) {
        if let Some(p) = art_path(&ed.key, ed.part) {
            let _ = std::fs::remove_file(p);
        }
        if let Some(m) = self.cfg.case_art.get_mut(&ed.key) {
            *m &= !ed.part;
        }
        self.lib.forget_art(&(ed.key.clone(), ed.part));
        if ed.part == ART_BACK {
            self.covers.remove(&ed.key);
        }
        if ed.part == ART_BACK {
            self.cfg.case_spots.remove(&ed.key);
        }
        ed.msg = "Back to the default".into();
    }

    /// Reads the text on an album's saved back picture in the background, next if another is
    /// being read (a back saved by hand goes before those found online).
    pub(super) fn start_ocr(&mut self, key: &str) {
        if self.lib.ocr.as_ref().is_some_and(|(k, _)| k != key) {
            self.lib.ocr_queue.retain(|k| k != key);
            self.lib.ocr_queue.insert(0, key.to_string());
            return;
        }
        self.run_ocr(key);
    }

    /// The same for a back found online: after the others waiting.
    pub(super) fn queue_ocr(&mut self, key: &str) {
        if self.lib.ocr.is_some() {
            if !self.lib.ocr_queue.iter().any(|k| k == key) {
                self.lib.ocr_queue.push(key.to_string());
            }
            return;
        }
        self.run_ocr(key);
    }

    fn run_ocr(&mut self, key: &str) {
        let Some(path) = art_path(key, ART_BACK) else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        let turn_ok = self.lib.ocr_turn_ok.remove(key);
        let titles: Vec<String> = self.albums.iter().find(|a| a.key == key).map(|a| a.tracks.iter().map(|&t| self.tracks[t].title.clone()).collect()).unwrap_or_default();
        std::thread::spawn(move || {
            let res = crate::ocr::recognize(&path);
            let res = match res {
                // fewer than half the songs found: perhaps it was scanned upside down
                Ok(lines) if turn_ok && crate::ocr::match_titles(&titles, &lines).len() * 2 < titles.len() => {
                    let found = crate::ocr::match_titles(&titles, &lines).len();
                    match read_turned(&path) {
                        Some((img, turned)) if crate::ocr::match_titles(&titles, &turned).len() > found + 1 => {
                            let _ = crate::data::save_png_safely(&img, &path);
                            Ok(turned)
                        }
                        _ => Ok(lines),
                    }
                }
                r => r,
            };
            let _ = tx.send(res);
        });
        self.lib.ocr = Some((key.to_string(), rx));
        self.lib.ocr_msg = None;
    }

    pub(super) fn poll_ocr(&mut self, ctx: &egui::Context) {
        let Some((key, rx)) = &self.lib.ocr else { return };
        let res = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
                return;
            }
            Err(_) => Err("Text recognition stopped".into()),
        };
        let key = key.clone();
        self.lib.ocr = None;
        // it may have been turned over
        self.lib.forget_art(&(key.clone(), ART_BACK));
        // the next back waiting to be read
        while !self.lib.ocr_queue.is_empty() {
            let next = self.lib.ocr_queue.remove(0);
            if self.albums.iter().any(|a| a.key == next) {
                self.run_ocr(&next);
                break;
            }
        }
        let Some(ai) = self.albums.iter().position(|a| a.key == key) else { return };
        let titles: Vec<String> = self.albums[ai].tracks.iter().map(|&t| self.tracks[t].title.clone()).collect();
        let mut none = false;
        let msg = match res {
            Ok(lines) => {
                // boxes drawn by hand stay; the reading fills in the other songs
                let mut spots: Vec<crate::ocr::Spot> = self.cfg.case_spots.get(&key).map(|v| v.iter().filter(|s| s.manual).cloned().collect()).unwrap_or_default();
                let left: Vec<String> = titles.iter().filter(|t| !spots.iter().any(|s| s.title == **t)).cloned().collect();
                let found = crate::ocr::match_titles(&left, &lines);
                let (n, hand) = (found.len(), spots.len());
                spots.extend(found);
                self.cfg.case_spots.insert(key.clone(), spots);
                none = n + hand == 0;
                if none {
                    format!("Read {} lines of text, but none was a song title. Mark the songs by hand.", lines.len())
                } else if hand > 0 {
                    format!("Found {n} more songs on the back; {hand} are marked by hand")
                } else {
                    format!("Found {n} of {} songs on the back: click them on the case", titles.len())
                }
            }
            Err(e) => {
                none = self.cfg.case_spots.get(&key).is_none_or(|v| v.is_empty());
                format!("Couldn't read the text: {e}")
            }
        };
        // nothing to click on: go straight to marking them by hand
        if none {
            if let Some(ed) = self.lib.art_editor.as_mut().filter(|e| e.key == key && e.part == ART_BACK) {
                ed.marking = true;
            }
        }
        if std::env::var("VIBES_SHOT").is_ok() {
            eprintln!("text on the back: {msg}");
        }
        // read without the case art window open on it (a back found online): say so below
        if self.lib.art_editor.as_ref().is_none_or(|e| e.key != key) {
            self.status = format!("{}: {}", self.albums[ai].name, msg.replace(": click them on the case", ". Click them on the back of the case"));
        }
        self.lib.ocr_msg = Some((key, msg));
    }

    pub(super) fn art_editor_window(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.lib.art_editor.take() else { return };
        if ed.ai >= self.albums.len() || self.albums[ed.ai].key != ed.key {
            return; // the library changed under us
        }
        let mut close = false;
        let frame = theme::dialog_frame(18);
        let modal = egui::Modal::new(egui::Id::new("case_art_editor")).frame(frame).backdrop_color(Color32::from_black_alpha(120)).show(ctx, |ui| {
            let screen = ctx.content_rect();
            ui.set_width(if ed.full { screen.width() - 76.0 } else { 600.0f32.min(screen.width() - 76.0) });
            // the same height on every tab, so the tabs stay put
            let body_h = if ed.full { screen.height() - 80.0 } else { (screen.height() - 80.0).min(600.0) };
            ui.set_min_height(body_h);
            // measured from a fixed line, never from the room left: the window grows to fit,
            // and taking all the room left would make it grow again every frame
            ed.bottom = ui.cursor().top() + body_h - if ed.msg.is_empty() { 0.0 } else { 44.0 };
            close = self.art_header(ui, &mut ed);
            ui.add_space(12.0);

            // what the album comes on: the case, and what is inside it, follow
            // (left out when the window is full and the songs are being marked: room for the picture)
            if !(ed.full && ed.marking) {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Comes on").size(theme::ts(13.0)).color(Color32::from_gray(205)));
                let items: Vec<(&str, bool, bool)> = crate::media::FORMATS.iter().map(|f| (*f, false, true)).collect();
                if let Some(k) = segmented(ui, "art_format", &items, ed.fmt as usize) {
                    self.set_format(ed.ai, k as u8);
                    ed.fmt = k as u8;
                    ed.msg.clear();
                    ed.reset_crop();
                }
            });
            ui.add_space(8.0);
            }

            // Front, Spine, Back, the songs on the back, what is inside, and the booklet
            let saved = |p: u8| self.cfg.case_art.get(&ed.key).is_some_and(|m| m & p != 0);
            let back = saved(ART_BACK);
            let marked = self.cfg.case_spots.get(&ed.key).is_some_and(|v| !v.is_empty());
            let has_booklet = self.cfg.booklets.get(&ed.key).is_some_and(|v| !v.is_empty());
            let tabs = [
                ("Front", saved(ART_FRONT), true),
                ("Spine", saved(ART_SPINE), true),
                ("Back", back, true),
                ("Songs", marked, back),
                (part_label(ART_MEDIA, ed.fmt), saved(ART_MEDIA), true),
                ("Booklet", has_booklet, true),
            ];
            let sel = if ed.booklet {
                5
            } else if ed.marking {
                3
            } else {
                match ed.part {
                    ART_SPINE => 1,
                    ART_BACK => 2,
                    ART_MEDIA => 4,
                    _ => 0,
                }
            };
            if let Some(i) = segmented(ui, "art_tabs", &tabs, sel) {
                ed.msg.clear();
                ed.mark_from = None;
                ed.booklet = i == 5;
                ed.marking = i == 3;
                ed.part = [ART_FRONT, ART_SPINE, ART_BACK, ART_BACK, ART_MEDIA, ed.part][i];
                if i != 3 && i != 5 {
                    ed.reset_crop();
                }
            }
            ui.add_space(6.0);
            if ed.booklet {
                self.booklet_tab(ui, ctx, &mut ed);
            } else if ed.marking && back {
                self.songs_tab(ui, ctx, &mut ed);
            } else {
                ed.marking = false;
                ui.label(egui::RichText::new(hint(ed.part, ed.fmt)).size(theme::ts(12.5)).color(dim()));
                ui.add_space(8.0);
                self.picture_tab(ui, ctx, &mut ed);
            }
            if !ed.msg.is_empty() {
                ui.add_space(10.0);
                egui::Frame::new()
                    .fill(accent().gamma_multiply(0.22))
                    .stroke(Stroke::new(1.0, accent_bright().gamma_multiply(0.5)))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(12, 7))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(&ed.msg).color(Color32::WHITE));
                    });
            }
        });
        if !close && !modal.should_close() {
            self.lib.art_editor = Some(ed);
        }
    }

    /// The cover, the album, and a close button. True when closed.
    fn art_header(&mut self, ui: &mut Ui, ed: &mut ArtEditor) -> bool {
        let mut close = false;
        let (tex, solid) = self.cover_of(ed.ai);
        let artist = self.albums[ed.ai].artist.clone();
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
            match solid {
                Some(c) => {
                    ui.painter().rect_filled(r, 8.0, c);
                }
                None => {
                    egui::Image::new((tex, r.size())).corner_radius(8).paint_at(ui, r);
                }
            }
            ui.painter().rect_stroke(r, 8.0, Stroke::new(1.0, Color32::from_white_alpha(40)), egui::StrokeKind::Inside);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.label(egui::RichText::new("Case art").size(theme::ts(18.0)).strong().color(Color32::WHITE));
                let sub = if artist.is_empty() { ed.title.clone() } else { format!("{}  ·  {artist}", ed.title) };
                ui.add(egui::Label::new(egui::RichText::new(sub).size(theme::ts(13.0)).color(dim())).truncate());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if icon_button(ui, Icon::Close, false, false).on_hover_text("Close (Esc)").clicked() {
                    close = true;
                }
                let (label, tip) = if ed.full { ("Smaller", format!("Back to the usual size ({FULL_KEY})")) } else { ("Full window", format!("Fill the whole window, for a bigger picture ({FULL_KEY})")) };
                if glass_button(ui, label, ed.full).on_hover_text(tip).clicked() {
                    ed.full = !ed.full;
                }
            });
        });
        if ui.input(full_key) {
            ed.full = !ed.full;
        }
        close
    }

    fn pick_image(&mut self, ctx: &egui::Context, ed: &mut ArtEditor) {
        if let Some(p) = rfd::FileDialog::new().set_title("Choose a picture").add_filter("Images", &["jpg", "jpeg", "png", "webp", "bmp", "gif"]).pick_file() {
            match std::fs::read(&p) {
                Ok(b) => ed.load_bytes(ctx, &b),
                Err(e) => ed.msg = e.to_string(),
            }
        }
    }

    fn paste_image(&mut self, ctx: &egui::Context, ed: &mut ArtEditor) {
        match arboard::Clipboard::new().and_then(|mut c| c.get_image()) {
            Ok(img) => match RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned()) {
                Some(i) => ed.set_source(ctx, i),
                None => ed.msg = "Couldn't read the picture on the clipboard".into(),
            },
            Err(_) => ed.msg = "There's no picture on the clipboard".into(),
        }
    }

    /// Front, spine or back: a place to bring a picture in, then the box to cut the part from it.
    fn picture_tab(&mut self, ui: &mut Ui, ctx: &egui::Context, ed: &mut ArtEditor) {
        let has = self.has_art(ed.ai, ed.part);
        if ed.src.is_some() {
            ui.vertical_centered(|ui| self.cropper(ui, ed));
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Drag the box to move it, a corner to resize it, or scroll over it to zoom.").size(theme::ts(12.0)).color(dim()));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if glass_button(ui, "Another picture...", false).clicked() {
                    self.pick_image(ctx, ed);
                }
                if glass_button(ui, "Rotate", false).on_hover_text("A quarter turn clockwise").clicked() {
                    if let Some(s) = ed.src.take() {
                        ed.set_source(ctx, image::imageops::rotate90(&s));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if glass_button(ui, &format!("Use as {}", part_label(ed.part, ed.fmt).to_lowercase()), true).clicked() {
                        self.save_art(ed);
                    }
                    if glass_button(ui, "Cancel", false).clicked() {
                        ed.src = None;
                        ed.src_tex = None;
                    }
                });
            });
            return;
        }

        // nothing to cut from yet: a place to drop one, showing what is saved now
        let saved = self.case_art_now(ctx, ed.ai, ed.part);
        // a back or spine with no picture can be made up by Vibes instead
        let slot = match ed.part {
            ART_BACK => Some(0),
            ART_SPINE => Some(1),
            _ => None,
        };
        let can_make = saved.is_none() && slot.is_some();
        let style = slot.filter(|_| can_make).map_or(0, |i| self.cfg.case_gen.get(&ed.key).map_or(0, |g| g[i]));
        let made = style > 0;
        let w = ui.available_width();
        let styles_h = if can_make { 46.0 } else { 0.0 };
        let (zone, _) = ui.allocate_exact_size(vec2(w, (ed.bottom - ui.cursor().top() - 34.0 - styles_h).max(240.0)), Sense::hover());
        let dropping = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let p = ui.painter().clone();
        p.rect_filled(zone, 14.0, Color32::from_white_alpha(if dropping { 18 } else { 6 }));
        let edge = if dropping { accent_bright() } else { Color32::from_white_alpha(34) };
        dashed_round_rect(&p, zone.shrink(0.5), 14.0, Stroke::new(1.2, edge));

        // what is shown, the line and the buttons, as one block in the middle
        let (pre_h, cap) = match saved {
            Some(_) if ed.part == ART_SPINE => (30.0, 22.0),
            Some(_) => (170.0, 22.0),
            None if made && ed.part == ART_SPINE => (30.0, 22.0),
            None if made => (170.0, 22.0),
            None if ed.part == ART_MEDIA => (170.0, 22.0),
            None => (56.0, 0.0),
        };
        let top = zone.center().y - (pre_h + cap + 80.0) / 2.0;
        let shown = Rect::from_min_size(pos2(zone.center().x - 100.0, top), vec2(200.0, pre_h));
        match saved {
            Some(t) => {
                let (ow, oh) = out_size(ed.part, ed.fmt);
                if ed.part == ART_SPINE {
                    // the strip laid on its side, its top to the left, as cases lying in a pile show it
                    let r = Rect::from_center_size(shown.center(), vec2(320.0, (320.0 * ow as f32 / oh as f32).max(14.0)));
                    let mut mesh = egui::Mesh::with_texture(t);
                    let c = Color32::WHITE;
                    for (pos, uv) in [(r.left_top(), pos2(1.0, 0.0)), (r.right_top(), pos2(1.0, 1.0)), (r.right_bottom(), pos2(0.0, 1.0)), (r.left_bottom(), pos2(0.0, 0.0))] {
                        mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: c });
                    }
                    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                    p.rect_filled(r.expand(2.0).translate(vec2(0.0, 3.0)), 3.0, Color32::from_black_alpha(90));
                    p.add(Shape::mesh(mesh));
                } else {
                    let a = ow as f32 / oh as f32;
                    let r = Rect::from_center_size(shown.center(), vec2(shown.height() * a, shown.height()));
                    p.rect_filled(r.translate(vec2(0.0, 4.0)).expand(2.0), 6.0, Color32::from_black_alpha(90));
                    egui::Image::new((t, r.size())).corner_radius(4).paint_at(ui, r);
                }
                p.text(pos2(zone.center().x, shown.bottom() + 13.0), Align2::CENTER_CENTER, "This is the picture in use", theme::font(12.0), dim());
            }
            None if made => {
                let (ow, oh) = out_size(ed.part, ed.fmt);
                let a = &self.albums[ed.ai];
                if ed.part == ART_SPINE {
                    let r = Rect::from_center_size(shown.center(), vec2(320.0, (320.0 * ow as f32 / oh as f32).max(14.0)));
                    p.rect_filled(r.expand(2.0).translate(vec2(0.0, 3.0)), 3.0, Color32::from_black_alpha(90));
                    if let Some(sl) = crate::gen_art::spine_look(style, self.album_tint(ed.ai)) {
                        crate::gen_art::paint_spine(&p, r, true, &sl, &format!("{}  ·  {}", a.artist, a.name), 1.0);
                    }
                } else {
                    let r = Rect::from_center_size(shown.center(), vec2(shown.height() * ow as f32 / oh as f32, shown.height()));
                    p.rect_filled(r.translate(vec2(0.0, 4.0)).expand(2.0), 6.0, Color32::from_black_alpha(90));
                    let info = self.back_info(ed.ai);
                    crate::gen_art::paint_back_ground(&p, r, style, info.tint, info.cover);
                    crate::gen_art::paint_back(&p, r, style, &info, 1.0, 0.0);
                }
                p.text(pos2(zone.center().x, shown.bottom() + 13.0), Align2::CENTER_CENTER, "Made up by Vibes from the album's details", theme::font(12.0), dim());
            }
            None if ed.part == ART_MEDIA => {
                // what Vibes draws when there is no picture of it
                let info = self.media_info(ctx, ed.ai, 0, 0, 1);
                let c = shown.center();
                match ed.fmt {
                    TAPE => crate::media::paint_tape(&p, Rect::from_center_size(c, vec2(shown.height() * crate::media::TAPE_ASPECT, shown.height())), &info, 0.7, 0.0, 1.0),
                    VINYL => crate::media::paint_record(&p, c, shown.height() / 2.0, &info, &[0.3, 0.55, 0.8], 0.0, 1.0),
                    _ => crate::media::paint_disc(&p, c, shown.height() / 2.0, &info, 0.0, 1.0),
                }
                p.text(pos2(zone.center().x, shown.bottom() + 13.0), Align2::CENTER_CENTER, "Made up by Vibes from the album's details", theme::font(12.0), dim());
            }
            None => picture_glyph(&p, shown.center(), if dropping { accent_bright() } else { Color32::from_gray(120) }),
        }
        let line = if saved.is_some() {
            "Drop a new picture here to replace it"
        } else if made {
            "Or drop a picture here to use instead"
        } else {
            "Drop a picture here"
        };
        p.text(pos2(zone.center().x, shown.bottom() + cap + 28.0), Align2::CENTER_CENTER, line, theme::font(15.0), Color32::from_gray(230));

        // the buttons, centred under it
        let labels = ["Choose image...", "Paste image"];
        let widths: f32 = labels.iter().map(|l| p.layout_no_wrap(l.to_string(), theme::font(14.0), Color32::WHITE).size().x + 22.0).sum::<f32>() + 8.0;
        let row = Rect::from_min_size(pos2(zone.center().x - widths / 2.0, shown.bottom() + cap + 52.0), vec2(widths + 2.0, 28.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
        c.spacing_mut().item_spacing.x = 8.0;
        if glass_button(&mut c, labels[0], true).clicked() {
            self.pick_image(ctx, ed);
        }
        if glass_button(&mut c, labels[1], false).clicked() {
            self.paste_image(ctx, ed);
        }

        // or one made up by Vibes, for an album with no picture of it
        if let (true, Some(i)) = (can_make, slot) {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.set_min_height(38.0);
                let what = if ed.part == ART_BACK { "No picture? Vibes can print one, songs clickable" } else { "No picture? Vibes can print one" };
                ui.label(egui::RichText::new(what).size(theme::ts(12.5)).color(Color32::from_gray(205)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let names = if i == 0 { crate::gen_art::BACKS } else { crate::gen_art::SPINES };
                    let items: Vec<(&str, bool, bool)> = names.iter().map(|n| (*n, false, true)).collect();
                    if let Some(k) = segmented(ui, if i == 0 { "gen_back" } else { "gen_spine" }, &items, style as usize) {
                        let g = self.cfg.case_gen.entry(ed.key.clone()).or_insert([0, 0]);
                        g[i] = k as u8;
                        if *g == [0, 0] {
                            self.cfg.case_gen.remove(&ed.key);
                        }
                    }
                });
            });
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let tip = match (ed.part, ed.fmt) {
                (ART_MEDIA, _) => "A photo or scan works: Vibes keeps the round part, or the label.",
                (_, TAPE) => "A scan of the whole J-card works: cut the front, spine and inside from it.",
                (_, VINYL) => "A photo of the sleeve works: put the box around it.",
                _ => "A scan of a whole tray card works: cut the back and both spines from it.",
            };
            ui.label(egui::RichText::new(tip).size(theme::ts(12.0)).color(dim()));
            if has {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let remove = egui::Button::new(egui::RichText::new("Remove").size(theme::ts(12.5)).color(Color32::from_rgb(235, 140, 130))).frame(false);
                    if ui.add(remove).on_hover_text("Go back to the plain look for this part").clicked() {
                        self.reset_art(ed);
                    }
                    if ed.part == ART_SPINE {
                        ui.add_space(10.0);
                        let flip = egui::Button::new(egui::RichText::new("Turn upside down").size(theme::ts(12.5)).color(accent_bright())).frame(false);
                        if ui.add(flip).on_hover_text("For a spine that reads the wrong way on the case").clicked() {
                            self.flip_art(ed);
                        }
                    }
                });
            }
        });
    }

    /// The songs on the saved back: how the opened case shows them, and where each one is printed.
    fn songs_tab(&mut self, ui: &mut Ui, ctx: &egui::Context, ed: &mut ArtEditor) {
        let total = self.albums[ed.ai].tracks.len();
        let found = self.cfg.case_spots.get(&ed.key).map(|v| v.len()).unwrap_or(0);
        let busy = self.lib.ocr.as_ref().is_some_and(|(k, _)| *k == ed.key);
        let mut list = self.cfg.case_back_list.contains(&ed.key);
        ui.add_space(4.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_min_height(34.0);
                ui.label(egui::RichText::new("The opened case shows").color(Color32::from_gray(225)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(i) = segmented(ui, "back_shows", &[("The picture", false, true), ("A song list", false, true)], list as usize) {
                        list = i == 1;
                    }
                });
            });
            if !list {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    ui.label(egui::RichText::new(format!("{found} of {total}")).size(theme::ts(15.0)).strong().color(Color32::WHITE));
                    ui.label(egui::RichText::new("songs can be clicked on the picture").color(Color32::from_gray(200)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if busy {
                            ui.spinner();
                            ui.label(egui::RichText::new("Reading...").color(dim()));
                        } else if glass_button(ui, "Read the text again", false).on_hover_text("Find the song titles printed on the picture. Boxes drawn by hand stay.").clicked() {
                            self.start_ocr(&ed.key);
                        }
                    });
                });
                let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                ui.painter().rect_filled(bar, 2.0, Color32::from_white_alpha(25));
                let f = found as f32 / total.max(1) as f32;
                ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * f, bar.height())), 2.0, accent_bright());
                if let Some((_, m)) = self.lib.ocr_msg.as_ref().filter(|(k, _)| *k == ed.key && !ed.full) {
                    ui.add_space(2.0);
                    ui.label(egui::RichText::new(m).size(theme::ts(12.0)).color(dim()));
                }
            }
        });
        self.cfg.case_back_list.retain(|k| *k != ed.key);
        if list {
            self.cfg.case_back_list.push(ed.key.clone());
            ui.add_space(10.0);
            ui.label(egui::RichText::new("The song list is drawn over the picture. Choose \u{201c}The picture\u{201d} to click the songs where they are printed instead.").color(dim()));
            return;
        }
        ui.add_space(12.0);
        self.song_marker(ui, ctx, ed);
    }

    /// The saved back picture with a box for each song: pick a song, then drag where it is printed.
    /// A box is turned by dragging one of its corners, resized by the handles on its sides and
    /// moved by dragging inside it. The wheel zooms in on the picture and a right or middle drag
    /// moves it.
    fn song_marker(&mut self, ui: &mut Ui, ctx: &egui::Context, ed: &mut ArtEditor) {
        let Some(tex) = self.case_art_now(ctx, ed.ai, ART_BACK) else { return };
        let titles: Vec<String> = self.albums[ed.ai].tracks.iter().map(|&t| self.tracks[t].title.clone()).collect();
        if titles.is_empty() {
            return;
        }
        ed.mark_song = ed.mark_song.min(titles.len() - 1);
        let mut spots = self.cfg.case_spots.get(&ed.key).cloned().unwrap_or_default();
        let mut changed = false;
        // a change that Ctrl + Z can take back: the boxes as they were when this frame began
        let before = spots.clone();
        let mut step = false;
        // Delete (or Backspace) takes away the chosen song's box, Ctrl + Z the last change
        if ed.mark_grab.is_none() && ed.mark_from.is_none() && !ctx.egui_wants_keyboard_input() {
            let (del, undo) = ctx.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::Delete) || i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace), i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)));
            let chosen = &titles[ed.mark_song];
            if undo {
                if let Some(was) = ed.mark_undo.pop() {
                    spots = was;
                    changed = true;
                }
            } else if del && spots.iter().any(|s| s.title == *chosen) {
                spots.retain(|s| s.title != *chosen);
                changed = true;
                step = true;
            }
        }
        let (ow, oh) = out_size(ART_BACK, ed.fmt);
        let a = ow as f32 / oh as f32;
        // as big as the room allows, below and beside the list
        let room = vec2(ui.available_width() - 222.0, (ed.bottom - ui.cursor().top() - 44.0).max(200.0));
        let pic = if room.x / room.y > a { vec2(room.y * a, room.y) } else { vec2(room.x, room.x / a) };
        let cur_title = titles[ed.mark_song].clone();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(210.0);
                ui.label(egui::RichText::new("Pick a song, then drag a box around it on the picture").size(theme::ts(12.0)).color(dim()));
                ui.add_space(4.0);
                egui::ScrollArea::vertical().id_salt("mark_songs").max_height((pic.y - 200.0).max(100.0)).show(ui, |ui| {
                    for (i, t) in titles.iter().enumerate() {
                        let has = spots.iter().any(|s| s.title == *t);
                        let (row, resp) = ui.allocate_exact_size(vec2(200.0, 28.0), Sense::click());
                        let cur = i == ed.mark_song;
                        let p = ui.painter();
                        if cur {
                            p.rect_filled(row, 8.0, accent().gamma_multiply(0.55));
                        } else if resp.hovered() {
                            p.rect_filled(row, 8.0, Color32::from_white_alpha(14));
                        }
                        // a numbered dot, filled once the song has its box
                        let c = pos2(row.left() + 15.0, row.center().y);
                        if has {
                            p.circle_filled(c, 9.0, if cur { Color32::WHITE } else { accent_bright() });
                        } else {
                            p.circle_stroke(c, 8.5, Stroke::new(1.2, Color32::from_gray(if cur { 235 } else { 120 })));
                        }
                        let num_col = if has { Color32::from_gray(20) } else { Color32::from_gray(200) };
                        p.text(c, Align2::CENTER_CENTER, (i + 1).to_string(), theme::font(10.5), num_col);
                        let col = if cur { Color32::WHITE } else { Color32::from_gray(if has { 225 } else { 175 }) };
                        elided(p, pos2(row.left() + 32.0, row.center().y), t, theme::ts(13.5), col, row.width() - 40.0);
                        if resp.clicked() {
                            ed.mark_song = i;
                        }
                        if resp.hovered() {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                    }
                });
                ui.add_space(8.0);
                // how the chosen song's box is turned and bent, and ways to undo each
                if let Some(s) = spots.iter_mut().find(|s| s.title == cur_title) {
                    let quiet = |ui: &mut Ui, text: &str| ui.add(egui::Button::new(egui::RichText::new(text).size(theme::ts(12.0)).color(accent_bright())).frame(false)).clicked();
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("Turned {:.0}\u{b0}", s.angle)).size(theme::ts(12.0)).color(Color32::from_gray(205)));
                        if s.angle != 0.0 && quiet(ui, "Straighten") {
                            s.angle = 0.0;
                            changed = true;
                            step = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        let how = if s.bend == 0.0 { "Not curved".to_string() } else { format!("Curved {:.0}% {}", s.bend.abs() / crate::ocr::BEND_MAX * 100.0, if s.bend > 0.0 { "up" } else { "down" }) };
                        ui.label(egui::RichText::new(how).size(theme::ts(12.0)).color(Color32::from_gray(205)));
                        if s.bend != 0.0 && quiet(ui, "Flatten") {
                            s.bend = 0.0;
                            changed = true;
                            step = true;
                        }
                    });
                    ui.label(egui::RichText::new("Drag a corner to turn it (Shift: in steps of 15\u{b0}), the round handle above it to curve it, a side to resize it, the inside to move it").size(theme::ts(11.5)).color(dim()));
                    ui.add_space(6.0);
                }
                ui.horizontal(|ui| {
                    let mine = spots.iter().any(|s| s.title == cur_title);
                    if ui.add_enabled_ui(mine, |ui| glass_button(ui, "Clear box", false)).inner.on_hover_text("Delete").clicked() {
                        spots.retain(|s| s.title != cur_title);
                        changed = true;
                        step = true;
                    }
                    if ui.add_enabled_ui(!spots.is_empty(), |ui| glass_button(ui, "Clear all", false)).inner.clicked() {
                        spots.clear();
                        changed = true;
                        step = true;
                    }
                });
                ui.label(egui::RichText::new(format!("Delete takes the box away, {CMD} + Z takes back the last change")).size(theme::ts(11.0)).color(dim()));
            });
            ui.add_space(4.0);
            ui.vertical(|ui| {
                // the picture, or the zoomed-in part of it
                let (rect, resp) = ui.allocate_exact_size(pic, Sense::click_and_drag());
                let v = ed.mark_view;
                let zoomed = v.width() < 0.999;
                // where the whole picture would be on screen
                let full = Rect::from_min_size(rect.min - v.min.to_vec2() * rect.size() / v.size(), rect.size() / v.size());
                let p = ui.painter_at(if zoomed { rect } else { rect.expand(30.0) });
                p.rect_filled(rect.translate(vec2(0.0, 4.0)).expand(1.0), 8.0, Color32::from_black_alpha(90));
                p.add(egui::epaint::RectShape::filled(rect, 6.0, Color32::WHITE).with_texture(tex, v));
                let frac = |pp: Pos2| {
                    let f = (pp - full.min) / full.size();
                    pos2(f.x.clamp(0.0, 1.0), f.y.clamp(0.0, 1.0))
                };
                let pointer = ctx.pointer_hover_pos().filter(|pp| rect.expand(12.0).contains(*pp));
                let panning = ui.input(|i| i.pointer.secondary_down() || i.pointer.middle_down());

                // what a press at `pp` takes hold of: a corner (turn), a side (resize), the inside (move)
                let grab_at = |pp: Pos2, spots: &[crate::ocr::Spot]| -> Option<(usize, MarkPart)> {
                    let cur = spots.iter().position(|s| s.title == cur_title);
                    // the nearest handle of any box; the chosen song's box wins a near tie
                    let mut best: Option<(f32, usize, MarkPart)> = None;
                    for (i, s) in spots.iter().enumerate() {
                        let q = s.corners(full);
                        let mids = s.side_middles(full);
                        let bonus = if Some(i) == cur { 3.0 } else { 0.0 };
                        let mut take = |d: f32, part: MarkPart, reach: f32| {
                            let d = d - bonus;
                            if d < reach && best.is_none_or(|b| d < b.0) {
                                best = Some((d, i, part));
                            }
                        };
                        for (c, &corner) in q.iter().enumerate() {
                            take((corner - pp).length(), MarkPart::Corner(c), 10.0);
                        }
                        // a side handle only where the side is long enough to leave room to move it
                        for e in 0..4 {
                            let across = (mids[(e + 2) % 4] - mids[e]).length();
                            if across > 22.0 {
                                take((mids[e] - pp).length(), MarkPart::Side(e), 7.0);
                            }
                        }
                        if Some(i) == cur {
                            take((bend_handle(s, full) - pp).length(), MarkPart::Bend, 9.0);
                        }
                    }
                    if let Some((_, i, part)) = best {
                        return Some((i, part));
                    }
                    // inside: the chosen box, else the smallest one there
                    let inside: Vec<usize> = (0..spots.len()).filter(|&i| spots[i].contains(full, pp, Vec2::ZERO)).collect();
                    let pick = inside.iter().copied().find(|&i| Some(i) == cur).or_else(|| inside.iter().copied().min_by(|&a, &b| (spots[a].rect[2] * spots[a].rect[3]).total_cmp(&(spots[b].rect[2] * spots[b].rect[3]))));
                    pick.map(|i| (i, MarkPart::Inside))
                };
                let hover_grab = pointer.filter(|_| ed.mark_grab.is_none() && ed.mark_from.is_none()).and_then(|pp| grab_at(pp, &spots));

                for (i, s) in spots.iter().enumerate() {
                    let Some(n) = titles.iter().position(|t| *t == s.title) else { continue };
                    let q = s.corners(full);
                    let cur = n == ed.mark_song;
                    let col = if cur { accent_bright() } else { Color32::from_white_alpha(150) };
                    // filled as a strip between the top and bottom edges, as a bent box isn't convex
                    let (top, bottom) = s.edges(full, Vec2::ZERO);
                    let fill = if cur { accent().gamma_multiply(0.3) } else { Color32::from_black_alpha(40) };
                    let mut mesh = egui::Mesh::default();
                    for (a, b) in top.iter().zip(&bottom) {
                        mesh.colored_vertex(*a, fill);
                        mesh.colored_vertex(*b, fill);
                    }
                    for k in 0..top.len().saturating_sub(1) as u32 {
                        mesh.add_triangle(2 * k, 2 * k + 1, 2 * k + 2);
                        mesh.add_triangle(2 * k + 1, 2 * k + 3, 2 * k + 2);
                    }
                    p.add(mesh);
                    p.add(Shape::closed_line(s.outline(full, Vec2::ZERO), Stroke::new(if cur { 2.0 } else { 1.0 }, col)));
                    // the song number, just before the start of its box
                    let left_mid = q[0] + (q[3] - q[0]) / 2.0;
                    let back = (q[0] - q[1]).normalized();
                    let c = left_mid + back * 11.0;
                    p.circle_filled(c, 8.0, col);
                    p.text(c, Align2::CENTER_CENTER, (n + 1).to_string(), theme::font(10.0), Color32::from_gray(20));
                    // handles on the chosen box and the one under the pointer
                    if cur || hover_grab.is_some_and(|(k, _)| k == i) {
                        for (k, &c) in q.iter().enumerate() {
                            let hot = hover_grab == Some((i, MarkPart::Corner(k)));
                            p.circle_filled(c, if hot { 6.0 } else { 4.5 }, Color32::WHITE);
                            p.circle_stroke(c, if hot { 6.0 } else { 4.5 }, Stroke::new(1.2, accent()));
                        }
                        let mids = s.side_middles(full);
                        for (e, &m) in mids.iter().enumerate() {
                            let hot = hover_grab == Some((i, MarkPart::Side(e)));
                            let r = Rect::from_center_size(m, Vec2::splat(if hot { 9.0 } else { 7.0 }));
                            p.rect_filled(r, 1.5, Color32::WHITE);
                            p.rect_stroke(r, 1.5, Stroke::new(1.2, accent()), egui::StrokeKind::Middle);
                        }
                    }
                    // the curve handle, on a stalk above the chosen box
                    if cur {
                        let h = bend_handle(s, full);
                        let hot = hover_grab == Some((i, MarkPart::Bend)) || ed.mark_grab.is_some_and(|g| g.spot == i && g.part == MarkPart::Bend);
                        p.line_segment([s.side_middles(full)[0], h], Stroke::new(1.2, Color32::WHITE));
                        p.circle_filled(h, if hot { 6.5 } else { 5.0 }, accent_bright());
                        p.circle_stroke(h, if hot { 6.5 } else { 5.0 }, Stroke::new(1.5, Color32::WHITE));
                    }
                }

                // zoom with the wheel, towards the pointer
                if let Some(hp) = resp.hover_pos() {
                    let (dy, zd) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
                    let k = if zd != 1.0 { 1.0 / zd } else { (1.0 - dy * 0.0025).clamp(0.5, 2.0) };
                    if k != 1.0 {
                        let at = pos2(v.min.x + (hp.x - rect.left()) / rect.width() * v.width(), v.min.y + (hp.y - rect.top()) / rect.height() * v.height());
                        let w = (v.width() * k).clamp(1.0 / 8.0, 1.0);
                        let s = w / v.width();
                        let min = at - (at - v.min) * s;
                        ed.mark_view = clamp_view(Rect::from_min_size(min, vec2(w, w)));
                    }
                }
                // move it with a right or middle drag
                if resp.dragged() && panning && zoomed {
                    let d = resp.drag_delta() / rect.size() * v.size();
                    ed.mark_view = clamp_view(ed.mark_view.translate(-d));
                }

                // a press takes hold of a box, or starts drawing a new one
                if resp.drag_started() && !panning {
                    let pp = ctx.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
                    match pp.and_then(|pp| grab_at(pp, &spots).map(|g| (pp, g))) {
                        Some((pp, (i, part))) => {
                            if let Some(n) = titles.iter().position(|t| *t == spots[i].title) {
                                ed.mark_song = n;
                            }
                            let s = &spots[i];
                            let q = s.quad(full);
                            let centre = q[0] + (q[2] - q[0]) / 2.0;
                            ed.mark_grab = Some(MarkGrab { spot: i, part, from: pp, centre, angle: s.angle, bend: s.bend, rect: s.rect });
                            step = true;
                        }
                        None => ed.mark_from = pp.map(frac),
                    }
                }
                let now = resp.interact_pointer_pos().filter(|_| !panning);
                // turning, resizing or moving a box
                if let (Some(g), Some(pp)) = (ed.mark_grab, now) {
                    if let Some(s) = spots.get_mut(g.spot) {
                        let [x, y, w, h] = g.rect;
                        let half = vec2(w * full.width(), h * full.height()) / 2.0;
                        match g.part {
                            MarkPart::Corner(_) => {
                                let a0 = (g.from - g.centre).angle();
                                let a1 = (pp - g.centre).angle();
                                let mut ang = g.angle + (a1 - a0).to_degrees();
                                if ui.input(|i| i.modifiers.shift) {
                                    ang = (ang / 15.0).round() * 15.0;
                                }
                                s.angle = (ang + 180.0).rem_euclid(360.0) - 180.0;
                            }
                            MarkPart::Inside => {
                                let d = (pp - g.from) / full.size();
                                s.rect = [x + d.x, y + d.y, w, h];
                            }
                            MarkPart::Bend => {
                                // up, away from the box's top, bends it upwards
                                let up = egui::emath::Rot2::from_angle(g.angle.to_radians()) * vec2(0.0, -1.0);
                                let width = (half.x * 2.0).max(1.0);
                                let rise = g.bend * width + (pp - g.from).dot(up);
                                let mut bend = (rise / width).clamp(-crate::ocr::BEND_MAX, crate::ocr::BEND_MAX);
                                // a little stickiness at straight
                                if bend.abs() < 0.015 {
                                    bend = 0.0;
                                }
                                s.bend = bend;
                            }
                            MarkPart::Side(e) => {
                                // the opposite side stays where it is
                                let rot = egui::emath::Rot2::from_angle(g.angle.to_radians());
                                let local = rot.inverse() * (pp - g.centre);
                                let (mut lo, mut hi) = (-half, half);
                                match e {
                                    // the middles of the top and bottom sit higher or lower on a bent box
                                    0 => lo.y = (local.y + g.bend * half.x * 2.0).min(hi.y - 4.0),
                                    1 => hi.x = local.x.max(lo.x + 6.0),
                                    2 => hi.y = (local.y + g.bend * half.x * 2.0).max(lo.y + 4.0),
                                    _ => lo.x = local.x.min(hi.x - 6.0),
                                }
                                let centre = g.centre + rot * ((lo + hi) / 2.0);
                                let size = hi - lo;
                                let cf = (centre - full.min) / full.size();
                                let (nw, nh) = (size.x / full.width(), size.y / full.height());
                                s.rect = [cf.x - nw / 2.0, cf.y - nh / 2.0, nw, nh];
                            }
                        }
                        s.manual = true;
                        changed = true;
                    }
                    if resp.drag_stopped() || !ctx.input(|i| i.pointer.primary_down()) {
                        ed.mark_grab = None;
                    }
                    ctx.set_cursor_icon(if matches!(g.part, MarkPart::Inside) { egui::CursorIcon::Move } else { egui::CursorIcon::PointingHand });
                } else if let (Some(a), Some(b)) = (ed.mark_from, now) {
                    // drawing a new box, corner to corner
                    let box_now = Rect::from_two_pos(a, frac(b));
                    let new = crate::ocr::Spot { title: cur_title.clone(), rect: [box_now.min.x, box_now.min.y, box_now.width(), box_now.height()], manual: true, angle: 0.0, bend: 0.0 };
                    p.add(Shape::closed_line(new.quad(full).to_vec(), Stroke::new(2.0, Color32::WHITE)));
                    if resp.drag_stopped() {
                        if box_now.width() * full.width() > 6.0 && box_now.height() * full.height() > 3.0 {
                            spots.retain(|s| s.title != cur_title);
                            spots.push(new);
                            changed = true;
                            step = true;
                            // on to the next song that has no box yet
                            let n = titles.len();
                            if let Some(next) = (1..n).map(|k| (ed.mark_song + k) % n).find(|&i| !spots.iter().any(|s| s.title == titles[i])) {
                                ed.mark_song = next;
                            }
                        }
                        ed.mark_from = None;
                    }
                } else if resp.drag_stopped() {
                    ed.mark_from = None;
                    ed.mark_grab = None;
                }
                if resp.hovered() && ed.mark_grab.is_none() {
                    let icon = match hover_grab {
                        _ if panning && zoomed => egui::CursorIcon::Move,
                        Some((_, MarkPart::Inside)) => egui::CursorIcon::Move,
                        Some(_) => egui::CursorIcon::PointingHand,
                        None => egui::CursorIcon::Crosshair,
                    };
                    ctx.set_cursor_icon(icon);
                }
                // how close, and back to all of it
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let tip = if zoomed { "Scroll to zoom, right-drag to move round the picture" } else { "Scroll over the picture to zoom in on small print" };
                    ui.label(egui::RichText::new(tip).size(theme::ts(12.0)).color(dim()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if zoomed && glass_button(ui, "Whole picture", false).clicked() {
                            ed.mark_view = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                        }
                        if zoomed {
                            ui.label(egui::RichText::new(format!("{:.0}%", 100.0 / v.width())).size(theme::ts(12.0)).color(Color32::from_gray(205)));
                        }
                    });
                });
            });
        });
        if step {
            ed.mark_undo.push(before);
            if ed.mark_undo.len() > 60 {
                ed.mark_undo.remove(0);
            }
        }
        if changed {
            self.cfg.case_spots.insert(ed.key.clone(), spots);
        }
    }
    /// The source picture with the selection box over it.
    fn cropper(&mut self, ui: &mut Ui, ed: &mut ArtEditor) {
        let (Some(src), Some(tex)) = (&ed.src, &ed.src_tex) else { return };
        let (iw, ih) = (src.width() as f32, src.height() as f32);
        let k = (ui.available_width() / iw).min((ed.bottom - ui.cursor().top() - 80.0).max(300.0) / ih);
        let (rect, resp) = ui.allocate_exact_size(vec2(iw * k, ih * k), Sense::click_and_drag());
        let to_screen = |p: Pos2| rect.min + p.to_vec2() * k;
        let to_src = |p: Pos2| ((p - rect.min) / k).to_pos2();
        let p = ui.painter();
        p.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);

        // grab: a corner resizes, anywhere else moves the box
        let corners = |c: Rect| [c.left_top(), c.right_top(), c.right_bottom(), c.left_bottom()];
        if resp.drag_started() {
            if let Some(pp) = resp.interact_pointer_pos() {
                let cs = corners(ed.crop);
                let near = cs.iter().position(|&c| (to_screen(c) - pp).length() < 12.0);
                ed.grab = Some(match near {
                    Some(i) => Grab::Corner(cs[(i + 2) % 4]),
                    None if ed.crop.contains(to_src(pp)) => Grab::Move(to_src(pp) - ed.crop.min),
                    // outside the box: bring the box to the pointer
                    None => Grab::Move(ed.crop.size() / 2.0),
                });
            }
        }
        if resp.dragged() {
            if let (Some(pp), Some(g)) = (resp.interact_pointer_pos(), &ed.grab) {
                let sp = to_src(pp);
                match g {
                    Grab::Move(off) => ed.crop = Rect::from_min_size(sp - *off, ed.crop.size()),
                    Grab::Corner(anchor) => {
                        let a = aspect(ed.part, ed.fmt);
                        let d = sp - *anchor;
                        let w = d.x.abs().max(d.y.abs() * a).max(4.0);
                        let size = vec2(w, w / a);
                        let min = pos2(if d.x < 0.0 { anchor.x - size.x } else { anchor.x }, if d.y < 0.0 { anchor.y - size.y } else { anchor.y });
                        ed.crop = Rect::from_min_size(min, size);
                    }
                }
                ed.clamp();
            }
        }
        if resp.drag_stopped() {
            ed.grab = None;
        }
        if resp.hovered() {
            let dy = ui.input(|i| i.smooth_scroll_delta.y);
            if dy != 0.0 {
                let c = ed.crop.center();
                let s = (1.0 - dy * 0.003).clamp(0.5, 2.0);
                ed.crop = Rect::from_center_size(c, ed.crop.size() * s);
                ed.clamp();
            }
        }

        // shade everything outside the box
        let c = Rect::from_min_max(to_screen(ed.crop.min), to_screen(ed.crop.max));
        let shade = Color32::from_black_alpha(150);
        p.rect_filled(Rect::from_min_max(rect.min, pos2(rect.right(), c.top())), 0.0, shade);
        p.rect_filled(Rect::from_min_max(pos2(rect.left(), c.bottom()), rect.max), 0.0, shade);
        p.rect_filled(Rect::from_min_max(pos2(rect.left(), c.top()), pos2(c.left(), c.bottom())), 0.0, shade);
        p.rect_filled(Rect::from_min_max(pos2(c.right(), c.top()), pos2(rect.right(), c.bottom())), 0.0, shade);
        p.rect_stroke(c, 0.0, Stroke::new(2.0, accent_bright()), egui::StrokeKind::Outside);
        for corner in corners(c) {
            p.circle_filled(corner, 5.5, Color32::WHITE);
            p.circle_stroke(corner, 5.5, Stroke::new(1.0, Color32::from_black_alpha(120)));
        }
        let hover_corner = resp.hover_pos().is_some_and(|hp| corners(c).iter().any(|&q| (q - hp).length() < 12.0));
        if hover_corner {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
}

/// Keeps the zoomed-in view inside the picture.
fn clamp_view(v: Rect) -> Rect {
    let s = v.size().min(vec2(1.0, 1.0));
    let min = pos2(v.min.x.clamp(0.0, 1.0 - s.x), v.min.y.clamp(0.0, 1.0 - s.y));
    Rect::from_min_size(min, s)
}

/// Where a song box's curve handle is: on a short stalk above the middle of its top.
fn bend_handle(s: &crate::ocr::Spot, full: Rect) -> Pos2 {
    s.side_middles(full)[0] + egui::emath::Rot2::from_angle(s.angle.to_radians()) * vec2(0.0, -20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_record_is_cut_to_its_label() {
        // black vinyl with a red label a third across, on a white background
        let mut img = RgbaImage::from_pixel(600, 600, image::Rgba([250, 250, 250, 255]));
        for (x, y, p) in img.enumerate_pixels_mut() {
            let d = ((x as f32 - 300.0).powi(2) + (y as f32 - 300.0).powi(2)).sqrt();
            if d < 100.0 {
                *p = image::Rgba([200, 30, 30, 255]);
            } else if d < 295.0 {
                *p = image::Rgba([12, 12, 14, 255]);
            }
        }
        let r = record_label(&img).expect("seen as a whole record");
        assert!((r.width() - 216.0).abs() < 1.0 && (r.center().x - 300.0).abs() < 1.0);
        // a picture of just the label is left as it is
        let label = RgbaImage::from_pixel(400, 400, image::Rgba([200, 30, 30, 255]));
        assert!(record_label(&label).is_none());
    }
}
