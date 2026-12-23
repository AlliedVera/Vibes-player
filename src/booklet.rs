//! An album's booklet: scanned pages (pictures) read here two at a time like an open booklet,
//! or a PDF, opened in the PDF viewer the computer already has. The files are copied into the
//! data folder, so they stay with the library.

use super::*;

pub const KINDS: [&str; 7] = ["jpg", "jpeg", "png", "webp", "bmp", "gif", "pdf"];

fn dir() -> Option<PathBuf> {
    crate::data::data_dir().map(|d| d.join("Booklets"))
}

fn is_pdf(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".pdf")
}

/// A page on its way to the screen.
#[derive(Clone)]
pub enum Page {
    /// being read on another thread, which leaves it here (None: it can't be shown)
    Loading(Arc<std::sync::OnceLock<Option<TextureHandle>>>),
    Ready(TextureHandle),
    /// a PDF, or a file that can't be read
    No,
}

/// Writes booklet pages under names this album hasn't used (`list`, its pages so far), and says
/// which were written, and what stopped the rest. Slow on the network: fine off the screen's thread.
pub(crate) fn write_pages(key: &str, list: &[String], pages: Vec<(String, Vec<u8>)>) -> (Vec<String>, Option<String>) {
    let Some(d) = dir() else { return (vec![], Some("No data folder".into())) };
    if let Err(e) = std::fs::create_dir_all(&d) {
        return (vec![], Some(e.to_string()));
    }
    let stem = format!("{:016x}", crate::gen_art::seed(key));
    let mut names: Vec<String> = vec![];
    for (ext, bytes) in pages {
        // a name not used before, even after pages were removed
        let mut k = list.len() + names.len();
        let name = loop {
            let n = format!("{stem}-{k:03}.{ext}");
            if !list.contains(&n) && !names.contains(&n) && !d.join(&n).exists() {
                break n;
            }
            k += 1;
        };
        if let Err(e) = crate::data::write_safely(&d.join(&name), &bytes) {
            return (names, Some(e.to_string()));
        }
        names.push(name);
    }
    (names, None)
}
impl App {
    pub(super) fn has_booklet(&self, ai: usize) -> bool {
        self.cfg.booklets.get(&self.albums[ai].key).is_some_and(|v| !v.is_empty())
    }


    pub(super) fn booklet_pages(&self, ai: usize) -> Vec<PathBuf> {
        let Some(d) = dir() else { return vec![] };
        self.cfg.booklets.get(&self.albums[ai].key).map(|v| v.iter().map(|f| d.join(f)).collect()).unwrap_or_default()
    }

    /// Copies pages (pictures, or PDFs) in after the ones the album already has.
    pub(super) fn add_booklet_pages(&mut self, ai: usize, files: &[PathBuf]) -> Result<usize, String> {
        let mut pages = vec![];
        for f in files {
            let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if KINDS.contains(&ext.as_str()) {
                pages.push((ext, std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()))?));
            }
        }
        self.add_booklet_bytes(ai, pages)
    }

    /// Pages as (file type, bytes), kept after the ones the album already has.
    pub(super) fn add_booklet_bytes(&mut self, ai: usize, pages: Vec<(String, Vec<u8>)>) -> Result<usize, String> {
        let key = self.albums[ai].key.clone();
        let list = self.cfg.booklets.entry(key.clone()).or_default();
        let (names, err) = write_pages(&key, list, pages);
        let added = names.len();
        list.extend(names);
        err.map_or(Ok(added), Err)
    }

    pub(super) fn remove_booklet(&mut self, ai: usize) {
        let key = self.albums[ai].key.clone();
        for p in self.booklet_pages(ai) {
            let _ = std::fs::remove_file(p);
        }
        self.cfg.booklets.remove(&key);
        self.lib.booklet_tex.retain(|(k, _), _| *k != key);
    }

    /// A page as a picture. It is read in the background when first asked for, so nothing waits.
    pub(super) fn booklet_page(&mut self, ctx: &egui::Context, ai: usize, page: usize) -> Page {
        let id = (self.albums[ai].key.clone(), page);
        match self.lib.booklet_tex.get(&id) {
            Some(Page::Loading(l)) => match l.get() {
                Some(t) => {
                    let p = t.clone().map_or(Page::No, Page::Ready);
                    self.lib.booklet_tex.insert(id, p.clone());
                    return p;
                }
                None => return Page::Loading(l.clone()),
            },
            Some(p) => return p.clone(),
            None => {}
        }
        let Some(path) = self.booklet_pages(ai).get(page).cloned() else { return Page::No };
        if is_pdf(&path.to_string_lossy()) {
            self.lib.booklet_tex.insert(id, Page::No);
            return Page::No;
        }
        // a few at a time: scans are big
        let busy = self.lib.booklet_tex.values().filter(|p| matches!(p, Page::Loading(l) if l.get().is_none())).count();
        let slot = Arc::new(std::sync::OnceLock::new());
        if busy < 3 {
            self.lib.booklet_tex.insert(id.clone(), Page::Loading(slot.clone()));
            let (ctx, out, name) = (ctx.clone(), slot.clone(), format!("booklet-{}-{page}", id.0));
            std::thread::spawn(move || {
                let tex = image::open(&path).ok().map(|i| {
                    // pages are kept no bigger than a screen needs
                    let i = if i.width().max(i.height()) > 1800 { i.resize(1800, 1800, image::imageops::FilterType::Triangle) } else { i };
                    let rgba = i.to_rgba8();
                    ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()), theme::SMOOTH)
                });
                let _ = out.set(tex);
                ctx.request_repaint();
            });
        }
        Page::Loading(slot)
    }

    /// The booklet open on the screen: two pages side by side, the cover on its own first.
    pub(super) fn booklet_window(&mut self, ctx: &egui::Context) {
        let Some((ai, mut page)) = self.lib.booklet else { return };
        if ai >= self.albums.len() {
            self.lib.booklet = None;
            return;
        }
        let pages = self.booklet_pages(ai);
        if pages.is_empty() {
            self.lib.booklet = None;
            return;
        }
        let n = pages.len();
        page = page.min(n - 1);
        // the cover alone, then the pages in pairs, as a booklet opens
        let spread: Vec<usize> = if page == 0 { vec![0] } else { let l = page - (1 - page % 2); (l..(l + 2).min(n)).collect() };
        let prev = if page == 0 { None } else if spread[0] <= 1 { Some(0) } else { Some(spread[0] - 2) };
        let next = spread.last().map(|&l| l + 1).filter(|&x| x < n);
        let mut close = false;
        let mut go: Option<usize> = None;
        let (l, r) = ctx.input(|i| (i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowRight)));
        if l {
            go = prev;
        }
        if r {
            go = next;
        }
        let screen = ctx.content_rect();
        let frame = egui::Frame::new().fill(Color32::from_rgba_unmultiplied(18, 18, 24, 250)).corner_radius(egui::CornerRadius::same(18)).inner_margin(egui::Margin::same(16));
        let title = self.albums[ai].name.clone();
        let modal = egui::Modal::new(egui::Id::new("booklet")).frame(frame).backdrop_color(Color32::from_black_alpha(170)).show(ctx, |ui| {
            let size = vec2((screen.width() - 80.0).max(300.0), (screen.height() - 80.0).max(240.0));
            ui.set_width(size.x);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("{title}  ·  booklet")).size(theme::ts(16.0)).strong().color(Color32::WHITE));
                let at = if spread.len() > 1 { format!("Pages {}-{} of {n}", spread[0] + 1, spread[1] + 1) } else { format!("Page {} of {n}", spread[0] + 1) };
                ui.label(egui::RichText::new(at).color(dim()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, false, false).on_hover_text("Close (Esc)").clicked() {
                        close = true;
                    }
                    if let Some(nx) = next {
                        if glass_button(ui, "Next  >", false).on_hover_text("Right arrow").clicked() {
                            go = Some(nx);
                        }
                    }
                    if let Some(pv) = prev {
                        if glass_button(ui, "<  Back", false).on_hover_text("Left arrow").clicked() {
                            go = Some(pv);
                        }
                    }
                });
            });
            ui.add_space(8.0);
            let (area, resp) = ui.allocate_exact_size(vec2(size.x, size.y - 50.0), Sense::click());
            let half = if spread.len() > 1 { area.width() / 2.0 } else { area.width() };
            let start = if spread.len() > 1 { area.left() } else { area.left() };
            for (k, &pg) in spread.iter().enumerate() {
                let slot = Rect::from_min_size(pos2(start + k as f32 * half, area.top()), vec2(half, area.height()));
                match self.booklet_page(ui.ctx(), ai, pg) {
                    Page::Loading(_) => {
                        ui.painter().text(slot.center(), Align2::CENTER_CENTER, "Loading...", theme::font(14.0), dim());
                    }
                    Page::Ready(t) => {
                        let [w, h] = t.size();
                        let a = w as f32 / h as f32;
                        let fit = if slot.width() / slot.height() > a { vec2(slot.height() * a, slot.height()) } else { vec2(slot.width(), slot.width() / a) };
                        // a spread meets in the middle, like the fold of a booklet
                        let x = if spread.len() == 1 { slot.center().x - fit.x / 2.0 } else if k == 0 { slot.right() - fit.x } else { slot.left() };
                        let pr = Rect::from_min_size(pos2(x, slot.center().y - fit.y / 2.0), fit);
                        ui.painter().rect_filled(pr.translate(vec2(0.0, 6.0)), 2.0, Color32::from_black_alpha(90));
                        ui.painter().image(t.id(), pr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    Page::No => {
                        let pdf = is_pdf(&pages[pg].to_string_lossy());
                        let card = Rect::from_center_size(slot.center(), vec2(260.0, 150.0));
                        ui.painter().rect_filled(card, 12.0, Color32::from_white_alpha(14));
                        let what = if pdf { "This page is a PDF" } else { "Can't show this page" };
                        ui.painter().text(card.center() - vec2(0.0, 30.0), Align2::CENTER_CENTER, what, theme::font(15.0), Color32::from_gray(225));
                        if pdf {
                            let b = Rect::from_center_size(card.center() + vec2(0.0, 18.0), vec2(220.0, 30.0));
                            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(b).layout(egui::Layout::top_down(egui::Align::Center)));
                            if glass_button(&mut c, "Open in the PDF viewer", true).clicked() {
                                crate::backup::open_in_files(&pages[pg]);
                            }
                        }
                    }
                }
            }
            // a click on the right half turns forward, on the left half back
            if resp.clicked() {
                if let Some(pp) = resp.interact_pointer_pos() {
                    go = if pp.x > area.center().x { next } else { prev };
                }
            }
        });
        if close || modal.should_close() {
            self.lib.booklet = None;
        } else {
            self.lib.booklet = Some((ai, go.unwrap_or(page)));
        }
    }
}
