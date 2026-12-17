//! Pictures for the outside of a jewel case: the front booklet, the spine and the back tray card.
//! Any image can be used; a box locked to the real shape of the part picks the piece to use, so a
//! scan of a whole tray card gives both the back and the spines.

use super::*;
use image::RgbaImage;

pub const ART_FRONT: u8 = 1;
pub const ART_SPINE: u8 = 2;
pub const ART_BACK: u8 = 4;

const PARTS: [(u8, &str); 3] = [(ART_FRONT, "Front"), (ART_SPINE, "Spine"), (ART_BACK, "Back")];

/// Width : height of each printed part (front booklet 120 x 120 mm, spine 6.5 x 118, tray card 138 x 118).
fn aspect(part: u8) -> f32 {
    match part {
        ART_SPINE => 6.5 / 118.0,
        ART_BACK => 138.0 / 118.0,
        _ => 1.0,
    }
}

/// Size the cut piece is saved at.
fn out_size(part: u8) -> (u32, u32) {
    match part {
        ART_SPINE => (44, 800),
        ART_BACK => (940, 804),
        _ => (800, 800),
    }
}

fn part_name(part: u8) -> &'static str {
    match part {
        ART_SPINE => "spine",
        ART_BACK => "back",
        _ => "front",
    }
}

fn hint(part: u8) -> &'static str {
    match part {
        ART_SPINE => "The thin strip on the hinge side. A tray card has one at each end: drag the box onto one.",
        ART_BACK => "The tray card behind the songs, without its folded ends.",
        _ => "The square booklet cover.",
    }
}

fn art_dir() -> Option<PathBuf> {
    portable_dir().or_else(|| eframe::storage_dir(&app_name())).map(|d| d.join("Case Art"))
}

fn art_path(key: &str, part: u8) -> Option<PathBuf> {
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

pub struct ArtEditor {
    pub ai: usize,
    key: String,
    title: String,
    part: u8,
    src: Option<RgbaImage>,
    src_tex: Option<TextureHandle>,
    /// selection, in source pixels
    crop: Rect,
    grab: Option<Grab>,
    msg: String,
}

impl ArtEditor {
    fn reset_crop(&mut self) {
        if let Some(s) = &self.src {
            self.crop = fit(s.width() as f32, s.height() as f32, aspect(self.part));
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
        let a = aspect(self.part);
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

impl App {
    pub(super) fn has_art(&self, ai: usize, part: u8) -> bool {
        self.cfg.case_art.get(&self.albums[ai].key).is_some_and(|m| m & part != 0)
    }

    /// The saved picture for one part of an album's case, loaded on first use.
    pub(super) fn case_art(&mut self, ctx: &egui::Context, ai: usize, part: u8) -> Option<TextureId> {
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
                let t = ctx.load_texture(format!("case-{part}-{key}"), to_color_image(&img), TextureOptions::LINEAR);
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
            src: None,
            src_tex: None,
            crop: Rect::ZERO,
            grab: None,
            msg: String::new(),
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
        let (w, h) = out_size(ed.part);
        let out = image::imageops::resize(&piece, w, h, image::imageops::FilterType::Lanczos3);
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        match out.save(&path) {
            Ok(()) => {
                *self.cfg.case_art.entry(ed.key.clone()).or_default() |= ed.part;
                self.lib.art_tex.remove(&(ed.key.clone(), ed.part));
                ed.msg = format!("{} saved", PARTS.iter().find(|p| p.0 == ed.part).map(|p| p.1).unwrap_or(""));
                if ed.part == ART_BACK {
                    self.start_ocr(&ed.key);
                    ed.msg += ". Reading the song titles on it...";
                }
            }
            Err(e) => ed.msg = format!("Couldn't save: {e}"),
        }
    }

    fn reset_art(&mut self, ed: &mut ArtEditor) {
        if let Some(p) = art_path(&ed.key, ed.part) {
            let _ = std::fs::remove_file(p);
        }
        if let Some(m) = self.cfg.case_art.get_mut(&ed.key) {
            *m &= !ed.part;
        }
        self.lib.art_tex.remove(&(ed.key.clone(), ed.part));
        if ed.part == ART_BACK {
            self.cfg.case_spots.remove(&ed.key);
        }
        ed.msg = "Back to the default".into();
    }

    /// Reads the text on an album's saved back picture in the background.
    pub(super) fn start_ocr(&mut self, key: &str) {
        let Some(path) = art_path(key, ART_BACK) else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::ocr::recognize(&path));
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
        let Some(ai) = self.albums.iter().position(|a| a.key == key) else { return };
        let titles: Vec<String> = self.albums[ai].tracks.iter().map(|&t| self.tracks[t].title.clone()).collect();
        let msg = match res {
            Ok(lines) => {
                let spots = crate::ocr::match_titles(&titles, &lines);
                let n = spots.len();
                self.cfg.case_spots.insert(key.clone(), spots);
                if n == 0 {
                    format!("Read {} lines of text, but none matched a song title", lines.len())
                } else {
                    format!("Found {n} of {} songs on the back: click them on the case", titles.len())
                }
            }
            Err(e) => format!("Couldn't read the text: {e}"),
        };
        if std::env::var("VIBES_SHOT").is_ok() {
            eprintln!("text on the back: {msg}");
        }
        self.lib.ocr_msg = Some((key, msg));
    }

    pub(super) fn art_editor_window(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.lib.art_editor.take() else { return };
        if ed.ai >= self.albums.len() || self.albums[ed.ai].key != ed.key {
            return; // the library changed under us
        }
        let mut open = true;
        let mut save = false;
        let mut reset = false;
        let has = self.has_art(ed.ai, ed.part);
        egui::Window::new(format!("Case artwork: {}", ed.title))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(600.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (p, label) in PARTS {
                        let set = self.cfg.case_art.get(&ed.key).is_some_and(|m| m & p != 0);
                        let text = if set { format!("{label} (saved)") } else { label.to_string() };
                        if glass_button(ui, &text, ed.part == p).clicked() && ed.part != p {
                            ed.part = p;
                            ed.reset_crop();
                            ed.msg.clear();
                        }
                    }
                });
                ui.label(egui::RichText::new(hint(ed.part)).color(DIM));
                if ed.part == ART_BACK && has {
                    ui.add_space(4.0);
                    let mut plain = self.cfg.case_back_plain.contains(&ed.key);
                    ui.horizontal(|ui| {
                        ui.label("The opened case shows");
                        if glass_button(ui, "Song list over picture", !plain).clicked() {
                            plain = false;
                        }
                        if glass_button(ui, "Just the picture", plain).on_hover_text("Click the songs printed on it to play them").clicked() {
                            plain = true;
                        }
                    });
                    self.cfg.case_back_plain.retain(|k| *k != ed.key);
                    if plain {
                        self.cfg.case_back_plain.push(ed.key.clone());
                    }
                    ui.horizontal(|ui| {
                        let busy = self.lib.ocr.as_ref().is_some_and(|(k, _)| *k == ed.key);
                        let found = self.cfg.case_spots.get(&ed.key).map(|v| v.len()).unwrap_or(0);
                        let text = if busy {
                            "Reading the song titles...".to_string()
                        } else if let Some((_, m)) = self.lib.ocr_msg.as_ref().filter(|(k, _)| *k == ed.key) {
                            m.clone()
                        } else {
                            format!("{found} songs found on the picture")
                        };
                        ui.label(egui::RichText::new(text).color(accent_bright()));
                        if !busy && ui.small_button("Read again").clicked() {
                            self.start_ocr(&ed.key);
                        }
                    });
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("Choose image...").clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Images", &["jpg", "jpeg", "png", "webp", "bmp", "gif"]).pick_file() {
                            match std::fs::read(&p) {
                                Ok(b) => ed.load_bytes(ctx, &b),
                                Err(e) => ed.msg = e.to_string(),
                            }
                        }
                    }
                    if ui.button("Paste image").clicked() {
                        match arboard::Clipboard::new().and_then(|mut c| c.get_image()) {
                            Ok(img) => match RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned()) {
                                Some(i) => ed.set_source(ctx, i),
                                None => ed.msg = "Couldn't read the clipboard image".into(),
                            },
                            Err(_) => ed.msg = "No image on the clipboard".into(),
                        }
                    }
                    if ed.src.is_some() && ui.button("Rotate 90°").clicked() {
                        if let Some(s) = ed.src.take() {
                            ed.set_source(ctx, image::imageops::rotate90(&s));
                        }
                    }
                    if has && ui.button("Use default").on_hover_text("Remove the saved picture for this part").clicked() {
                        reset = true;
                    }
                });
                ui.add_space(6.0);
                if ed.src.is_some() {
                    self.cropper(ui, &mut ed);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let label = format!("Use as {}", part_name(ed.part));
                        if glass_button(ui, &label, true).clicked() {
                            save = true;
                        }
                        ui.label(egui::RichText::new("Drag the box to move it, a corner to resize, or scroll over it").small().color(DIM));
                    });
                } else {
                    let (r, _) = ui.allocate_exact_size(vec2(560.0, 220.0), Sense::hover());
                    ui.painter().rect_stroke(r, 10.0, Stroke::new(1.0, Color32::from_white_alpha(50)), egui::StrokeKind::Inside);
                    ui.painter().text(r.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, "Choose, paste or drop a picture", FontId::proportional(15.0), Color32::from_gray(220));
                    ui.painter().text(r.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, "A scan with the back and spines together works: cut each part from it", FontId::proportional(12.0), DIM);
                }
                if !ed.msg.is_empty() {
                    ui.label(egui::RichText::new(&ed.msg).color(accent_bright()));
                }
            });
        if save {
            self.save_art(&mut ed);
        }
        if reset {
            self.reset_art(&mut ed);
        }
        if open && !ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.lib.art_editor = Some(ed);
        }
    }

    /// The source picture with the selection box over it.
    fn cropper(&mut self, ui: &mut Ui, ed: &mut ArtEditor) {
        let (Some(src), Some(tex)) = (&ed.src, &ed.src_tex) else { return };
        let (iw, ih) = (src.width() as f32, src.height() as f32);
        let k = (560.0 / iw).min(380.0 / ih);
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
                        let a = aspect(ed.part);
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
            ui.ctx().set_cursor_icon(if ed.grab.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        }
    }
}
