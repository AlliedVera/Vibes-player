//! Choosing how Vibes looks (Settings > Look) and what the player shows: cover flow, big cover,
//! mosaic or visualiser.

use super::*;

/// What the player can show, with its icon and key.
const SHOWS: [(Icon, &str, &str); 4] = [
    (Icon::ViewFlow, "Cover flow", ""),
    (Icon::ViewArt, "Big cover", ""),
    (Icon::Mosaic, "Mosaic", "M"),
    (Icon::Visual, "Visualiser", "V"),
];

impl App {
    pub(super) fn set_theme(&mut self, ctx: &egui::Context, id: u8) {
        self.cfg.theme = id;
        theme::apply(ctx, id);
        self.new_pictures(ctx);
    }

    /// Has every cover made again, for a look that shows them differently.
    pub(super) fn new_pictures(&mut self, ctx: &egui::Context) {
        self.white = if theme::pixel() {
            ctx.load_texture("white", egui::ColorImage::new([4, 4], vec![Color32::WHITE; 16]), TextureOptions::NEAREST)
        } else {
            ctx.load_texture("white", rounded_white(), TextureOptions::LINEAR)
        };
        self.covers.clear();
        self.ambient.clear();
        ctx.request_repaint();
    }

    /// Which of `SHOWS` is on.
    fn showing(&self) -> usize {
        if self.cfg.vis { 3 } else if self.cfg.mosaic { 2 } else { self.cfg.view.min(1) as usize }
    }

    fn show(&mut self, ctx: &egui::Context, n: usize) {
        self.cfg.vis = n == 3;
        self.vis_named = None;
        if n < 3 {
            self.cfg.mosaic = n == 2;
            self.mosaic_reveal = true;
        }
        if n < 2 {
            self.set_view(ctx, n as u8);
        }
    }

    pub(super) fn toggle_vis(&mut self, ctx: &egui::Context) {
        self.cfg.vis = !self.cfg.vis;
        self.vis_named = None;
        self.eq_open = false;
        if self.vis_full && !self.cfg.vis {
            self.set_vis_full(ctx, false);
        }
    }

    /// The buttons for what the player shows; one with a menu where there is no room for four.
    pub(super) fn show_buttons(&mut self, ui: &mut Ui, wide: bool) {
        let ctx = ui.ctx().clone();
        let now = self.showing();
        if wide {
            for (i, (icon, name, key)) in SHOWS.into_iter().enumerate() {
                let tip = if key.is_empty() { name.to_string() } else { format!("{name} ({key})") };
                if icon_button(ui, icon, false, now == i).on_hover_text(tip).clicked() {
                    self.show(&ctx, i);
                }
            }
            return;
        }
        let b = icon_button(ui, SHOWS[now].0, false, now == 3).on_hover_text("What to show here");
        egui::Popup::menu(&b).show(|ui| {
            ui.set_min_width(150.0);
            for (i, (_, name, key)) in SHOWS.into_iter().enumerate() {
                let b = egui::Button::selectable(now == i, name).shortcut_text(key);
                if ui.add(b).clicked() {
                    self.show(&ctx, i);
                    ui.close();
                }
            }
        });
    }

    pub(super) fn look_page(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        egui::ScrollArea::vertical().id_salt("look").auto_shrink([false, false]).show(ui, |ui| {
            let gap = 10.0;
            // room for the line round the chosen one
            ui.add_space(4.0);
            let full = ui.available_width() - 14.0;
            let cols = if full > 470.0 { 4 } else { 2 };
            let w = (full - gap * (cols - 1) as f32) / cols as f32;
            let h = w * 0.62;
            let mut pick = None;
            let n = theme::NAMES.len();
            let rows = n.div_ceil(cols);
            let (area, _) = ui.allocate_exact_size(vec2(full, rows as f32 * (h + 30.0)), Sense::hover());
            for i in 0..n {
                let r = Rect::from_min_size(area.min + vec2(3.0, 0.0) + vec2((i % cols) as f32 * (w + gap), (i / cols) as f32 * (h + 30.0)), vec2(w, h));
                let resp = ui.interact(r.with_max_y(r.bottom() + 24.0), ui.id().with(("theme", i)), Sense::click());
                let on = self.cfg.theme == i as u8;
                theme::preview(ui.painter(), r, i as u8);
                let line = if on {
                    Stroke::new(2.5, accent_bright())
                } else {
                    Stroke::new(1.0, Color32::from_white_alpha(if resp.hovered() { 150 } else { 50 }))
                };
                ui.painter().rect_stroke(r, 8.0, line, egui::StrokeKind::Outside);
                let col = if on { accent_bright() } else { Color32::from_gray(225) };
                ui.painter().text(pos2(r.center().x, r.bottom() + 12.0), Align2::CENTER_CENTER, theme::NAMES[i], theme::font(13.5), col);
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.on_hover_text(theme::ABOUT[i]).clicked() {
                    pick = Some(i as u8);
                }
            }
            if let Some(i) = pick.filter(|i| *i != self.cfg.theme) {
                self.set_theme(ctx, i);
            }
            if theme::pixel() && ui.checkbox(&mut self.cfg.pixel_covers, "Covers in big pixels too").changed() {
                self.new_pictures(ctx);
            }

            ui.add_space(8.0);
            ui.label(egui::RichText::new("Colour of buttons").strong());
            ui.radio_value(&mut self.cfg.accent, 0, "From the cover of the album");
            ui.radio_value(&mut self.cfg.accent, 1, format!("The one that goes with {}", theme::NAMES[self.cfg.theme as usize % n]));
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.cfg.accent, 2, "My own");
                if ui.color_edit_button_srgb(&mut self.cfg.accent_own).changed() {
                    self.cfg.accent = 2;
                }
            });

            ui.add_space(8.0);
            ui.label(egui::RichText::new("Visualiser").strong());
            ui.horizontal_wrapped(|ui| {
                for (i, s) in visual::STYLES.iter().enumerate() {
                    if glass_button(ui, s, self.cfg.vis_style == i as u8).clicked() {
                        self.cfg.vis_style = i as u8;
                        self.vis_named = None;
                    }
                }
            });
            ui.checkbox(&mut self.cfg.vis, "Show it in the player and the tiny window (V)");
            ui.label(egui::RichText::new("The wheel changes the style, F11 or a double click fills the screen").small().color(dim()));

            ui.add_space(8.0);
            ui.label(egui::RichText::new("Radio").strong());
            ui.checkbox(&mut self.cfg.radio.hiss, "Static between stations");
            ui.add_space(6.0);
        });
    }
}
