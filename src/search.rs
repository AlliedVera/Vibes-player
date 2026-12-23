//! Search box with a dropdown of matching songs and albums.

use super::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Hit {
    /// album index, position inside that album
    Song(usize, usize),
    Album(usize),
}

#[derive(Default)]
pub struct Search {
    pub text: String,
    last: String,
    hits: Vec<Hit>,
    sel: usize,
    open: bool,
}

const MAX_SONGS: usize = 60;
const MAX_ALBUMS: usize = 6;

pub fn find(text: &str, tracks: &[Track], albums: &[Album]) -> Vec<Hit> {
    let q = text.trim().to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut songs: Vec<(u8, Hit)> = vec![];
    let mut found_albums = vec![];
    for (ai, a) in albums.iter().enumerate() {
        let head = format!("{} {}", a.name, a.artist).to_lowercase();
        if words.iter().all(|w| head.contains(w)) {
            found_albums.push(Hit::Album(ai));
        }
        for (n, &ti) in a.tracks.iter().enumerate() {
            let t = &tracks[ti];
            let title = t.title.to_lowercase();
            let rank = if title.starts_with(&q) {
                0
            } else if title.contains(&q) {
                1
            } else {
                let all = format!("{title} {} {head}", t.artist.to_lowercase());
                if !words.iter().all(|w| all.contains(w)) {
                    continue;
                }
                // at least part of the query is in the title, or only the artist / album matched
                if words.iter().any(|w| title.contains(w)) { 2 } else { 3 }
            };
            songs.push((rank, Hit::Song(ai, n)));
        }
    }
    songs.sort_by_key(|s| s.0); // stable: keeps album order inside a rank
    let title_match = songs.first().map(|s| s.0 < 3).unwrap_or(false);
    songs.truncate(MAX_SONGS);
    found_albums.truncate(MAX_ALBUMS);
    let songs = songs.into_iter().map(|s| s.1);
    if title_match {
        songs.chain(found_albums).collect()
    } else {
        found_albums.into_iter().chain(songs).collect()
    }
}

impl App {
    /// Indices into the library changed, so recompute the result list.
    pub(super) fn refresh_search(&mut self) {
        self.search.hits = find(&self.search.text, &self.tracks, &self.albums);
        self.search.sel = 0;
    }

    pub(super) fn search_box(&mut self, ui: &mut Ui, width: f32) {
        let ctx = ui.ctx().clone();
        let id = egui::Id::new("search_box");
        let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
        let focused = ctx.memory(|m| m.has_focus(id));
        let t = ctx.animate_bool_with_time(id.with("glow"), focused, 0.14);
        theme::well(ui.painter(), rect, 14.0, t);
        looking_glass(ui.painter(), pos2(rect.left() + 14.0, rect.center().y - 1.0), Color32::from_gray(180));

        // list navigation; taken before the text field sees the keys
        let (mut pick, mut moved) = (None, false);
        // egui drops focus on Esc before we run, so look at the open dropdown instead
        if self.search.open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            self.search.text.clear();
            self.search.open = false;
        }
        if focused {
            let (up, down, enter) = ctx.input_mut(|i| {
                let mut k = |key| i.consume_key(egui::Modifiers::NONE, key);
                (k(Key::ArrowUp), k(Key::ArrowDown), k(Key::Enter))
            });
            let n = self.search.hits.len();
            if down && self.search.sel + 1 < n {
                self.search.sel += 1;
                moved = true;
            }
            if up && self.search.sel > 0 {
                self.search.sel -= 1;
                moved = true;
            }
            if enter {
                pick = self.search.hits.get(self.search.sel).copied();
            }
        }

        let has_text = !self.search.text.is_empty();
        let right = if has_text { 24.0 } else { 8.0 };
        let field = Rect::from_min_max(pos2(rect.left() + 25.0, rect.top() + 4.0), pos2(rect.right() - right, rect.bottom() - 4.0));
        // a child ui, so the toolbar's own layout isn't disturbed
        let resp = ui.new_child(egui::UiBuilder::new().max_rect(field)).add(
            egui::TextEdit::singleline(&mut self.search.text)
                .id(id)
                .hint_text("Search")
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .align(egui::Align2::LEFT_CENTER)
                .desired_width(field.width()),
        );
        if has_text && clear_cross(ui, pos2(rect.right() - 14.0, rect.center().y), id.with("clear")) {
            self.search.text.clear();
        }
        if self.search.text != self.search.last {
            self.search.last = self.search.text.clone();
            self.refresh_search();
        }
        if resp.has_focus() {
            self.search.open = true;
        }
        if self.search.open && !self.search.text.trim().is_empty() {
            let (clicked, area) = self.search_dropdown(&ctx, rect, moved);
            pick = pick.or(clicked);
            let outside = ctx.input(|i| {
                i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.contains(p) && !rect.contains(p))
            });
            if outside {
                self.search.open = false;
            }
        }
        if self.search.text.trim().is_empty() && !resp.has_focus() {
            self.search.open = false;
        }
        if let Some(h) = pick {
            ctx.memory_mut(|m| m.surrender_focus(id));
            self.open_hit(h);
        }
    }

    fn open_hit(&mut self, h: Hit) {
        let (Hit::Song(ai, _) | Hit::Album(ai)) = h;
        if let Some(v) = self.view.iter().position(|&a| a == ai) {
            self.cf_target = v;
            // glide in from close by instead of flying past hundreds of covers
            self.cf_pos = self.cf_pos.clamp(v as f32 - 6.0, v as f32 + 6.0).max(0.0);
        }
        match h {
            Hit::Song(ai, n) => self.play_album(ai, n),
            Hit::Album(_) => self.eq_open = false,
        }
        self.search.text.clear();
        self.search.open = false;
    }

    fn search_dropdown(&self, ctx: &egui::Context, anchor: Rect, scroll: bool) -> (Option<Hit>, Rect) {
        let screen = ctx.content_rect();
        let w = (screen.width() - 2.0 * anchor.left().max(8.0)).min(360.0);
        let pos = pos2(anchor.left(), anchor.bottom() + 5.0);
        let max_h = (screen.bottom() - pos.y - 24.0).clamp(80.0, 380.0);
        let mut pick = None;
        let area = egui::Area::new(egui::Id::new("search_results"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                theme::dialog_frame(6)
                    .shadow(theme::shadow(false))
                    .show(ui, |ui| {
                        let iw = w - 14.0;
                        ui.set_width(iw);
                        if self.search.hits.is_empty() {
                            ui.add_space(6.0);
                            ui.vertical_centered(|ui| ui.label(egui::RichText::new("No songs or albums found").color(dim())));
                            ui.add_space(6.0);
                            return;
                        }
                        egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            let mut section = "";
                            for (i, &h) in self.search.hits.iter().enumerate() {
                                let name = if matches!(h, Hit::Song(..)) { "Songs" } else { "Albums" };
                                if name != section {
                                    section = name;
                                    let (r, _) = ui.allocate_exact_size(vec2(iw, 20.0), Sense::hover());
                                    ui.painter().text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, name, theme::font(12.0), dim());
                                }
                                if self.search_row(ui, h, i == self.search.sel, scroll, iw) {
                                    pick = Some(h);
                                }
                            }
                        });
                    });
            });
        (pick, area.response.rect)
    }

    fn search_row(&self, ui: &mut Ui, h: Hit, selected: bool, scroll: bool, w: f32) -> bool {
        let (r, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
        if selected && scroll {
            resp.scroll_to_me(None);
        }
        if !ui.is_rect_visible(r) {
            return false;
        }
        if selected || resp.hovered() {
            ui.painter().rect_filled(r, 9.0, Color32::from_white_alpha(if resp.hovered() { 34 } else { 20 }));
        }
        let (title, sub, side) = match h {
            Hit::Song(ai, n) => {
                let t = &self.tracks[self.albums[ai].tracks[n]];
                (t.title.as_str(), format!("{} - {}", t.artist, self.albums[ai].name), fmt_time(t.secs as f32))
            }
            Hit::Album(ai) => {
                let a = &self.albums[ai];
                let n = a.tracks.len();
                (a.name.as_str(), a.artist.clone(), format!("{n} song{}", if n == 1 { "" } else { "s" }))
            }
        };
        let p = ui.painter();
        let sr = p.text(pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, side, theme::font(12.5), dim());
        let tw = sr.left() - r.left() - 18.0;
        elided(p, pos2(r.left() + 8.0, r.top() + 11.5), title, theme::ts(14.0), Color32::from_gray(238), tw);
        elided(p, pos2(r.left() + 8.0, r.top() + 27.5), &sub, theme::ts(12.0), dim(), tw);
        resp.clicked()
    }
}

/// The sign for searching, drawn small.
pub fn looking_glass(p: &egui::Painter, c: Pos2, col: Color32) {
    if theme::pixel() {
        // a ring of dots and a handle
        theme::dots(p, c, "###/#.#/###", 2.0, col);
        theme::dots(p, c + vec2(5.0, 5.0), "#./.#", 2.0, col);
        return;
    }
    let st = Stroke::new(1.5, col);
    p.circle_stroke(c, 4.0, st);
    p.line_segment([c + vec2(3.0, 3.0), c + vec2(6.0, 6.0)], st);
}

/// The small cross that empties a search box.
pub fn clear_cross(ui: &mut Ui, c: Pos2, id: egui::Id) -> bool {
    let r = ui.interact(Rect::from_center_size(c, vec2(20.0, 20.0)), id, Sense::click());
    let col = if r.hovered() { Color32::WHITE } else { Color32::from_gray(170) };
    for s in [-1.0, 1.0] {
        ui.painter().line_segment([c + vec2(-3.5, -3.5 * s), c + vec2(3.5, 3.5 * s)], Stroke::new(1.5, col));
    }
    r.clicked()
}
