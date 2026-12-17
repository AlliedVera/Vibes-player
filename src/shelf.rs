//! The library: albums as jewel cases on shelves, standing spine-out, or lying flat in piles.
//! Clicking a case brings it forward and flips it over to the song list on its back.
//! Albums and songs can be dragged onto the setlist panel on the right.

use super::*;
use crate::case_art::{ART_BACK, ART_FRONT, ART_SPINE};
use std::collections::HashSet;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
use std::path::Path;

pub const MODES: [&str; 3] = ["Shelf", "Spines", "Stacks"];
pub const SORTS: [&str; 4] = ["Artist", "Album", "Year", "Recently added"];

/// Jewel case width : height (142 x 125 mm).
const CASE_ASPECT: f32 = 142.0 / 125.0;
/// Thickness, as a share of the width (10.4 mm).
const DEPTH: f32 = 10.4 / 142.0;
/// Seconds for the case to come forward and turn over.
const FLIP_SECS: f32 = 0.7;
const SETLIST_W: f32 = 300.0;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Playlist {
    pub name: String,
    pub tracks: Vec<PathBuf>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Drag {
    Album(usize),
    /// index into `tracks`
    Track(usize),
    /// index inside the open setlist
    SetItem(usize),
}

pub struct Open {
    pub ai: usize,
    /// where the case flies from (and back to)
    pub from: Rect,
    /// starting turn: 0 for a case facing out, -90 degrees for one standing spine-out
    pub phi0: f32,
    pub t: f32,
    pub closing: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Meta {
    pub year: u32,
    pub added: u64,
    pub secs: u32,
}

#[derive(Default)]
pub struct Lib {
    pub dirty: bool,
    pub order: Vec<usize>,
    pub meta: Vec<Meta>,
    pub path_ix: HashMap<PathBuf, usize>,
    sorted_as: (u8, bool),
    pub open: Option<Open>,
    pub drag: Option<Drag>,
    /// on-screen rect of each visible case this frame, so a closing case flies to the right spot
    slots: HashMap<usize, Rect>,
    visible: HashSet<String>,
    renaming: Option<String>,
    /// loaded case pictures, by album key and part
    pub art_tex: HashMap<(String, u8), TextureHandle>,
    pub art_editor: Option<crate::case_art::ArtEditor>,
    /// text recognition running on a back picture: album key and the answer to come
    pub ocr: Option<(String, std::sync::mpsc::Receiver<Result<Vec<crate::ocr::Line>, String>>)>,
    pub ocr_msg: Option<(String, String)>,
}

/// What the right-click menu on a case asked for.
#[derive(Clone, Copy)]
pub enum MenuAct {
    Open,
    Play,
    AddToSetlist,
    Art,
}

fn album_menu(ui: &mut Ui) -> Option<MenuAct> {
    let mut act = None;
    ui.set_min_width(170.0);
    for (label, a) in [("Open case", MenuAct::Open), ("Play album", MenuAct::Play), ("Add to setlist", MenuAct::AddToSetlist)] {
        if ui.button(label).clicked() {
            act = Some(a);
            ui.close();
        }
    }
    ui.separator();
    if ui.button("Case artwork...").on_hover_text("Front, spine and back pictures, cut from any image").clicked() {
        act = Some(MenuAct::Art);
        ui.close();
    }
    act
}

// ------------------------------------------------------------------ geometry

/// Which side of the jewel case.
#[derive(Clone, Copy, PartialEq)]
enum Face {
    Front,
    Back,
    /// the hinge side, where the spine of the insert shows through
    Spine,
    /// the opening side, opposite the hinge
    Edge,
    Top,
}

/// A jewel case as a real box: 142 x 125 x 10.4 mm, turned about its vertical axis and drawn in
/// perspective. Faces that point away are not drawn, so turning it shows its thickness.
#[derive(Clone, Copy)]
struct CaseBox {
    c: Pos2,
    w: f32,
    h: f32,
    d: f32,
    /// turn: 0 shows the front, PI the back, PI/2 the spine
    phi: f32,
    /// how far we look down on it (0 = straight on)
    tilt: f32,
    focal: f32,
}

impl CaseBox {
    /// A case whose front, seen straight on, fills a rect of height `h` centred on `c`.
    fn new(c: Pos2, h: f32, phi: f32) -> Self {
        let w = h * CASE_ASPECT;
        CaseBox { c, w, h, d: w * DEPTH, phi, tilt: 0.0, focal: h * 4.5 }
    }
    /// Point on a face: `u` across it and `v` down it, as seen when that face is turned to us.
    fn local(&self, face: Face, u: f32, v: f32) -> [f32; 3] {
        let (hw, hh, hd) = (self.w / 2.0, self.h / 2.0, self.d / 2.0);
        let y = -hh + v * self.h;
        match face {
            Face::Front => [-hw + u * self.w, y, -hd],
            Face::Back => [hw - u * self.w, y, hd],
            Face::Spine => [-hw, y, hd - u * self.d],
            Face::Edge => [hw, y, -hd + u * self.d],
            Face::Top => [-hw + u * self.w, -hh, hd - v * self.d],
        }
    }
    fn project(&self, [x, y, z]: [f32; 3]) -> Pos2 {
        let (s, c) = self.phi.sin_cos();
        let xr = x * c - z * s;
        let zr = z * c + x * s;
        let k = self.focal / (self.focal + zr);
        pos2(self.c.x + xr * k, self.c.y + (y - zr * self.tilt) * k)
    }
    fn pt(&self, face: Face, u: f32, v: f32) -> Pos2 {
        self.project(self.local(face, u, v))
    }
    fn corners(&self, face: Face) -> [Pos2; 4] {
        [self.pt(face, 0.0, 0.0), self.pt(face, 1.0, 0.0), self.pt(face, 1.0, 1.0), self.pt(face, 0.0, 1.0)]
    }
    /// Faces are wound clockwise on screen when they look at us.
    fn visible(&self, face: Face) -> bool {
        area(&self.corners(face)) > 0.5
    }
    /// Width on screen of a face, measured across its middle.
    fn face_width(&self, face: Face) -> f32 {
        (self.pt(face, 1.0, 0.5) - self.pt(face, 0.0, 0.5)).length()
    }
    fn poly(&self, p: &egui::Painter, face: Face, uv: &[(f32, f32)], fill: Color32) {
        let mut pts: Vec<Pos2> = uv.iter().map(|&(u, v)| self.pt(face, u, v)).collect();
        if area(&pts) < 0.0 {
            pts.reverse();
        }
        p.add(Shape::convex_polygon(pts, fill, Stroke::NONE));
    }
    fn fill(&self, p: &egui::Painter, face: Face, u0: f32, u1: f32, v0: f32, v1: f32, col: Color32) {
        self.poly(p, face, &[(u0, v0), (u1, v0), (u1, v1), (u0, v1)], col);
    }
    /// A picture on part of a face, cut into strips so perspective stays close to right.
    fn image(&self, p: &egui::Painter, face: Face, tex: TextureId, (u0, u1, v0, v1): (f32, f32, f32, f32), col: Color32) {
        const N: usize = 10;
        let mut mesh = egui::Mesh::with_texture(tex);
        for k in 0..=N {
            let t = k as f32 / N as f32;
            let u = u0 + (u1 - u0) * t;
            let i = mesh.vertices.len() as u32;
            mesh.vertices.push(egui::epaint::Vertex { pos: self.pt(face, u, v0), uv: pos2(t, 0.0), color: col });
            mesh.vertices.push(egui::epaint::Vertex { pos: self.pt(face, u, v1), uv: pos2(t, 1.0), color: col });
            if k > 0 {
                mesh.indices.extend_from_slice(&[i - 2, i - 1, i, i - 1, i + 1, i]);
            }
        }
        p.add(Shape::mesh(mesh));
    }
    fn outline(&self, p: &egui::Painter, face: Face, stroke: Stroke) {
        p.add(Shape::closed_line(self.corners(face).to_vec(), stroke));
    }
}

/// Signed area, positive when clockwise on screen.
fn area(pts: &[Pos2]) -> f32 {
    (0..pts.len())
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f32>()
        / 2.0
}

fn shade_col(c: Color32, k: f32) -> Color32 {
    let f = |v: u8| (v as f32 * k).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::from_min_max(a.min + (b.min - a.min) * t, a.max + (b.max - a.max) * t)
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the printed parts sit on each face (u0, u1, v0, v1), from real jewel case sizes:
/// a 120 mm booklet behind the front, a 138 x 118 mm tray card behind the back, and the card's
/// 6.5 mm folded ends showing through the hinge side.
const FRONT_ART: (f32, f32, f32, f32) = (0.127, 0.972, 0.02, 0.98);
const BACK_ART: (f32, f32, f32, f32) = (0.014, 0.986, 0.028, 0.972);
const SPINE_ART: (f32, f32, f32, f32) = (0.19, 0.81, 0.028, 0.972);

/// What a case looks like: its pictures and colours.
struct Look {
    cover: TextureId,
    /// colour for a cover that has no picture
    solid: Option<Color32>,
    front: Option<TextureId>,
    spine: Option<TextureId>,
    back: Option<TextureId>,
    tint: Color32,
    label: String,
}

const PLASTIC: Color32 = Color32::from_rgb(26, 27, 31);

fn paint_case(p: &egui::Painter, b: &CaseBox, k: &Look, light: f32) {
    let plastic = shade_col(PLASTIC, light);
    let gray = Color32::from_gray((255.0 * light).min(255.0) as u8);
    let edge = Stroke::new(1.0, Color32::from_white_alpha((60.0 * light) as u8));
    for face in [Face::Top, Face::Spine, Face::Edge, Face::Back, Face::Front] {
        if !b.visible(face) {
            continue;
        }
        match face {
            Face::Front => {
                b.fill(p, face, 0.0, 1.0, 0.0, 1.0, plastic);
                b.fill(p, face, 0.0, 0.105, 0.0, 1.0, shade_col(Color32::from_rgb(12, 12, 14), light));
                match k.front {
                    Some(t) => b.image(p, face, t, FRONT_ART, gray),
                    None => {
                        let col = k.solid.map(|c| shade_col(c, light)).unwrap_or(gray);
                        b.image(p, face, k.cover, FRONT_ART, col);
                    }
                }
                if b.face_width(face) > 30.0 {
                    for u in [0.025, 0.05, 0.075] {
                        p.line_segment([b.pt(face, u, 0.04), b.pt(face, u, 0.96)], Stroke::new(1.0, Color32::from_white_alpha((22.0 * light) as u8)));
                    }
                }
                b.poly(p, face, &[(0.11, 0.0), (0.56, 0.0), (0.32, 1.0), (0.11, 1.0)], Color32::from_white_alpha((13.0 * light) as u8));
                p.line_segment([b.pt(face, 0.11, 0.0), b.pt(face, 0.11, 1.0)], Stroke::new(1.0, Color32::from_white_alpha(30)));
                b.outline(p, face, edge);
            }
            Face::Back => {
                b.fill(p, face, 0.0, 1.0, 0.0, 1.0, plastic);
                match k.back {
                    Some(t) => b.image(p, face, t, BACK_ART, gray),
                    None => b.fill(p, face, BACK_ART.0, BACK_ART.1, BACK_ART.2, BACK_ART.3, shade_col(paper_for(k.tint), light)),
                }
                b.poly(p, face, &[(0.3, 0.0), (0.7, 0.0), (0.5, 1.0), (0.2, 1.0)], Color32::from_white_alpha((9.0 * light) as u8));
                b.outline(p, face, edge);
            }
            Face::Spine => {
                b.fill(p, face, 0.0, 1.0, 0.0, 1.0, shade_col(Color32::from_rgb(16, 16, 19), light));
                match k.spine {
                    Some(t) => b.image(p, face, t, SPINE_ART, gray),
                    None => {
                        b.fill(p, face, SPINE_ART.0, SPINE_ART.1, SPINE_ART.2, SPINE_ART.3, shade_col(k.tint, light * 0.9));
                        let w = b.face_width(face);
                        if w >= 9.0 {
                            let len = (b.pt(face, 0.5, 0.95) - b.pt(face, 0.5, 0.05)).length();
                            spine_text(p, b.pt(face, 0.5, 0.5), &k.label, (w * 0.62).min(12.0), shade_col(text_on(k.tint), light), len);
                        }
                    }
                }
                b.outline(p, face, edge);
            }
            Face::Edge => {
                b.fill(p, face, 0.0, 1.0, 0.0, 1.0, shade_col(Color32::from_rgb(20, 21, 25), light));
                // the seam between lid and tray
                p.line_segment([b.pt(face, 0.35, 0.01), b.pt(face, 0.35, 0.99)], Stroke::new(1.0, Color32::from_white_alpha((40.0 * light) as u8)));
                b.outline(p, face, edge);
            }
            Face::Top => {
                b.fill(p, face, 0.0, 1.0, 0.0, 1.0, shade_col(Color32::from_rgb(48, 49, 55), light));
                b.outline(p, face, edge);
            }
        }
    }
}

fn drop_shadow(p: &egui::Painter, r: Rect, strength: f32) {
    for (grow, a) in [(10.0, 10.0), (6.0, 18.0), (3.0, 30.0)] {
        let s = r.translate(vec2(0.0, grow * 0.6)).expand(grow);
        p.rect_filled(s, grow + 3.0, Color32::from_black_alpha((a * strength) as u8));
    }
}

/// Dark insert colour that goes with the cover.
fn paper_for(tint: Color32) -> Color32 {
    let h = egui::ecolor::HsvaGamma::from(tint);
    egui::ecolor::HsvaGamma { h: h.h, s: (h.s * 0.7).min(0.55), v: 0.22, a: 1.0 }.into()
}

fn text_on(bg: Color32) -> Color32 {
    let lum = 0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32;
    if lum > 150.0 { Color32::from_gray(25) } else { Color32::from_gray(240) }
}

/// Text turned to run up a spine (reads bottom to top would be EU style; this is top to bottom, US style).
fn spine_text(p: &egui::Painter, center: Pos2, text: &str, size: f32, col: Color32, max_len: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_len.max(10.0));
    let g = p.layout_job(job);
    let sz = g.size();
    // rotated a quarter turn clockwise about its top-left corner
    let pos = center + vec2(sz.y / 2.0, -sz.x / 2.0);
    p.add(egui::epaint::TextShape::new(pos, g, col).with_angle(FRAC_PI_2));
}

// ------------------------------------------------------------------ shelf layout

enum Slot {
    Divider(String),
    Album(usize),
}

struct Placed {
    slot: Slot,
    rect: Rect, // relative to the content origin
}

struct Flow {
    items: Vec<Placed>,
    /// top of each shelf plank
    shelves: Vec<f32>,
    height: f32,
}

/// Lay albums and letter dividers out left to right, wrapping onto new shelves.
fn flow(slots: Vec<Slot>, width: f32, item_w: f32, item_h: f32, div_w: f32, gap: f32, plank: f32, group_rows: bool) -> Flow {
    let pad = 22.0;
    let head = item_h * 0.2; // room for divider tabs and lifted cases
    let row_h = head + item_h + plank + 26.0;
    let w_of = |s: &Slot| if matches!(s, Slot::Divider(_)) { div_w } else { item_w };
    let mut items = vec![];
    let (mut x, mut row) = (pad, 0usize);
    let right = (width - pad).max(pad + item_w + div_w + gap);
    for (i, s) in slots.iter().enumerate() {
        let w = w_of(s);
        // a divider never ends a shelf on its own
        let need = if matches!(s, Slot::Divider(_)) { w + gap + slots.get(i + 1).map(w_of).unwrap_or(0.0) } else { w };
        let new_group = group_rows && matches!(s, Slot::Divider(_));
        if x > pad && (x + need > right || new_group) {
            x = pad;
            row += 1;
        }
        let bottom = row as f32 * row_h + head + item_h + 14.0;
        let h = if matches!(s, Slot::Divider(_)) { item_h * 1.1 } else { item_h };
        items.push(Placed { slot: Slot::Album(0), rect: Rect::from_min_max(pos2(x, bottom - h), pos2(x + w, bottom)) });
        x += w + gap;
    }
    for (p, s) in items.iter_mut().zip(slots) {
        p.slot = s;
    }
    let rows = if items.is_empty() { 0 } else { row + 1 };
    let shelves = (0..rows).map(|r| r as f32 * row_h + head + item_h + 14.0).collect();
    Flow { items, shelves, height: rows as f32 * row_h + pad }
}

/// Cases lying flat, spine out, in one pile per group. A group too big for one pile
/// becomes several piles side by side. The group's name goes on the shelf edge under it,
/// as a `Divider` whose rect is that label.
fn stacks(groups: Vec<(String, Vec<usize>)>, width: f32, spine_w: f32, spine_h: f32, per_pile: usize, plank: f32) -> Flow {
    let pad = 22.0;
    let (col_gap, group_gap) = (8.0, 34.0);
    let head = 22.0; // room above the piles for a pulled-out case
    let right = width - pad;
    // first share the groups out over the shelves, left to right
    let mut rows: Vec<Vec<(f32, String, Vec<usize>)>> = vec![vec![]];
    let mut x = pad;
    let col_w = spine_w + col_gap;
    let fits = |x: f32| (((right - x + col_gap) / col_w).floor() as usize).max(0);
    for (label, albums) in groups {
        let cols = albums.len().div_ceil(per_pile).max(1);
        // a group that would fit on a fresh shelf is not split across two
        if x > pad && fits(x) < cols.min(fits(pad)) {
            rows.push(vec![]);
            x = pad;
        }
        // a group too big for one shelf carries on on the next; its label goes on each part
        let mut rest = &albums[..];
        let mut first = true;
        while !rest.is_empty() || first {
            if fits(x) == 0 {
                rows.push(vec![]);
                x = pad;
            }
            let n = (fits(x).max(1) * per_pile).min(rest.len());
            let (part, more) = rest.split_at(n);
            let cols = part.len().div_ceil(per_pile).max(1);
            let tag = if first || label.is_empty() { label.clone() } else { format!("{label} (cont.)") };
            rows.last_mut().unwrap().push((x, tag, part.to_vec()));
            x += cols as f32 * col_w - col_gap + group_gap;
            rest = more;
            first = false;
            if !rest.is_empty() {
                rows.push(vec![]);
                x = pad;
            }
        }
    }
    // spread each full shelf's groups across its width, so the space left over isn't all on the right;
    // the last shelf keeps the spacing of the one above it, so its piles line up with them
    let rows: Vec<_> = rows.into_iter().filter(|r| !r.is_empty()).collect();
    let n_rows = rows.len();
    let mut spread = 0.0;
    let rows: Vec<_> = rows
        .into_iter()
        .enumerate()
        .map(|(ri, row)| {
            let end = row.iter().map(|(x, _, a)| x + a.len().div_ceil(per_pile).max(1) as f32 * col_w - col_gap).fold(pad, f32::max);
            let n = row.len();
            if n > 1 {
                let room = (right - end) / (n - 1) as f32;
                spread = if ri + 1 < n_rows { room } else { spread.min(room) };
            }
            let k = if n > 1 { spread.max(0.0) } else { 0.0 };
            row.into_iter().enumerate().map(|(i, (x, l, a))| (x + i as f32 * k, l, a)).collect::<Vec<_>>()
        })
        .collect();
    // then stack each shelf only as high as its tallest pile
    let mut items = vec![];
    let mut shelves = vec![];
    let mut top = 0.0;
    for row in rows {
        let tallest = row.iter().map(|(_, _, a)| a.len().min(per_pile)).max().unwrap_or(1);
        let floor = top + head + tallest as f32 * spine_h;
        for (x, label, albums) in row {
            let cols = albums.len().div_ceil(per_pile).max(1);
            let gw = cols as f32 * spine_w + (cols - 1) as f32 * col_gap;
            for (i, ai) in albums.iter().enumerate() {
                let (c, k) = (i / per_pile, i % per_pile);
                // the first album lies on top of the pile; a short last pile still rests on the shelf
                let in_col = (albums.len() - c * per_pile).min(per_pile);
                let y = floor - (in_col - k) as f32 * spine_h;
                // piles are never quite straight
                let jitter = ((ai.wrapping_mul(2654435761) >> 7) % 7) as f32 - 3.0;
                let cx = x + c as f32 * (spine_w + col_gap) + jitter;
                items.push(Placed { slot: Slot::Album(*ai), rect: Rect::from_min_size(pos2(cx, y), vec2(spine_w, spine_h)) });
            }
            if !label.is_empty() {
                items.push(Placed { slot: Slot::Divider(label), rect: Rect::from_min_size(pos2(x, floor + 3.0), vec2(gw, plank - 4.0)) });
            }
        }
        shelves.push(floor);
        top = floor + plank + 18.0;
    }
    Flow { items, shelves, height: top + pad }
}

fn paint_wall(p: &egui::Painter, r: Rect) {
    p.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(20, 16, 14, 215));
    // faint vertical boards
    let mut x = r.left();
    let mut i = 0;
    while x < r.right() {
        p.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], Stroke::new(1.0, Color32::from_black_alpha(if i % 2 == 0 { 50 } else { 30 })));
        x += 120.0 + (i % 3) as f32 * 17.0;
        i += 1;
    }
}

fn paint_plank(p: &egui::Painter, left: f32, right: f32, top: f32, h: f32) {
    // the shadow it throws on the wall
    p.rect_filled(Rect::from_min_max(pos2(left, top + h), pos2(right, top + h + 12.0)), 0.0, Color32::from_black_alpha(55));
    // top surface, then the front edge
    p.rect_filled(Rect::from_min_max(pos2(left, top - 5.0), pos2(right, top)), 0.0, Color32::from_rgb(92, 66, 46));
    let front = Rect::from_min_max(pos2(left, top), pos2(right, top + h));
    let mut mesh = egui::Mesh::default();
    mesh.add_colored_rect(front, Color32::from_rgb(74, 52, 36));
    p.add(Shape::mesh(mesh));
    p.rect_filled(Rect::from_min_max(front.min, pos2(right, top + 2.0)), 0.0, Color32::from_rgb(120, 90, 64));
    p.rect_filled(Rect::from_min_max(pos2(left, top + h - 2.0), front.max), 0.0, Color32::from_rgb(48, 33, 23));
}

/// A card standing between the cases, with the letter on a tab that sticks up above them.
fn paint_divider(p: &egui::Painter, r: Rect, label: &str, col: Color32) {
    let galley = p.layout_no_wrap(label.to_string(), FontId::proportional(14.0), text_on(col));
    let tw = (galley.size().x + 12.0).max(r.width());
    let tab = Rect::from_min_size(pos2(r.center().x - tw / 2.0, r.top() - 18.0), vec2(tw, 22.0));
    let card = Rect::from_min_max(pos2(r.center().x - 4.0, r.top()), pos2(r.center().x + 4.0, r.bottom()));
    p.rect_filled(card, 1.5, shade_col(col, 0.7));
    p.rect_filled(tab.translate(vec2(0.0, 2.0)), 6.0, Color32::from_black_alpha(70));
    p.rect_filled(tab, 6.0, col);
    p.galley(tab.center() - galley.size() / 2.0, galley, text_on(col));
}

// ------------------------------------------------------------------ app side

impl App {
    pub(super) fn lib_prepare_pub(&mut self) {
        self.lib_prepare();
    }

    fn lib_prepare(&mut self) {
        let want = (self.cfg.lib_sort, self.cfg.lib_desc);
        if self.lib.dirty || self.lib.meta.len() != self.albums.len() {
            self.lib.dirty = false;
            self.lib.meta = self
                .albums
                .iter()
                .map(|a| Meta {
                    year: a.tracks.iter().map(|&t| self.tracks[t].year).find(|&y| y > 0).unwrap_or(0),
                    added: a.tracks.iter().map(|&t| self.tracks[t].mtime).max().unwrap_or(0),
                    secs: a.tracks.iter().map(|&t| self.tracks[t].secs).sum(),
                })
                .collect();
            self.lib.path_ix = self.tracks.iter().enumerate().map(|(i, t)| (t.path.clone(), i)).collect();
            self.lib.sorted_as = (u8::MAX, false);
            self.lib.open = None;
            self.lib.drag = None;
        }
        if self.lib.sorted_as != want {
            self.lib.sorted_as = want;
            let strip = |s: &str| {
                let l = s.to_lowercase();
                l.strip_prefix("the ").map(str::to_string).unwrap_or(l)
            };
            let mut order: Vec<usize> = (0..self.albums.len()).collect();
            let (al, m) = (&self.albums, &self.lib.meta);
            match want.0 {
                1 => order.sort_by_cached_key(|&a| (al[a].name.to_lowercase(), strip(&al[a].artist))),
                2 => order.sort_by_cached_key(|&a| (m[a].year == 0, m[a].year, strip(&al[a].artist), al[a].name.to_lowercase())),
                3 => order.sort_by_key(|&a| std::cmp::Reverse(m[a].added)),
                _ => order.sort_by_cached_key(|&a| (strip(&al[a].artist), m[a].year, al[a].name.to_lowercase())),
            }
            if want.1 {
                order.reverse();
            }
            self.lib.order = order;
        }
        if self.cfg.playlists.is_empty() {
            self.cfg.playlists.push(Playlist { name: "Setlist 1".into(), tracks: vec![] });
        }
        self.cfg.playlist = self.cfg.playlist.min(self.cfg.playlists.len() - 1);
    }

    /// Divider label for an album under the current sort.
    fn group_of(&self, ai: usize) -> String {
        let first = |s: &str| {
            let l = s.trim();
            let l = l.strip_prefix("The ").or_else(|| l.strip_prefix("the ")).unwrap_or(l);
            match l.chars().next() {
                Some(c) if c.is_alphabetic() => c.to_uppercase().to_string(),
                _ => "#".into(),
            }
        };
        match self.cfg.lib_sort {
            1 => first(&self.albums[ai].name),
            2 => match self.lib.meta[ai].year {
                0 => "?".into(),
                y => format!("{}s", y / 10 * 10),
            },
            3 => String::new(),
            _ => first(&self.albums[ai].artist),
        }
    }

    fn slots(&self) -> Vec<Slot> {
        let mut out = vec![];
        let mut last: Option<String> = None;
        for &ai in &self.lib.order {
            let g = self.group_of(ai);
            if !g.is_empty() && last.as_ref() != Some(&g) {
                out.push(Slot::Divider(g.clone()));
            }
            last = Some(g);
            out.push(Slot::Album(ai));
        }
        out
    }

    fn groups(&self) -> Vec<(String, Vec<usize>)> {
        let mut out: Vec<(String, Vec<usize>)> = vec![];
        for &ai in &self.lib.order {
            let g = self.group_of(ai);
            match out.last_mut() {
                Some((last, list)) if *last == g => list.push(ai),
                _ => out.push((g, vec![ai])),
            }
        }
        // "recently added" has no groups: pile them up in tens
        if out.len() == 1 && out[0].0.is_empty() {
            let all = out.pop().unwrap().1;
            out = all.chunks(10).map(|c| (String::new(), c.to_vec())).collect();
        }
        out
    }

    fn request_cover(&mut self, ai: usize) {
        let key = self.albums[ai].key.clone();
        self.lib.visible.insert(key.clone());
        if self.covers.contains_key(&key) {
            return;
        }
        let paths = self.albums[ai].tracks.iter().take(3).map(|&t| self.tracks[t].path.clone()).collect();
        self.covers.insert(key.clone(), Cover::Pending);
        let _ = self.cover_tx.send(CoverRequest { album: ai, key, paths, always: false });
    }

    fn album_tint(&self, ai: usize) -> Color32 {
        let key = &self.albums[ai].key;
        self.tints.get(key).copied().unwrap_or_else(|| placeholder_color(key))
    }

    fn cover_of(&self, ai: usize) -> (TextureId, Option<Color32>) {
        match self.tex_for(ai) {
            Some(t) => (t, None),
            None => (self.white.id(), Some(placeholder_color(&self.albums[ai].key))),
        }
    }

    fn look(&mut self, ctx: &egui::Context, ai: usize) -> Look {
        let (cover, solid) = self.cover_of(ai);
        let a = &self.albums[ai];
        let label = format!("{}  ·  {}", a.artist, a.name);
        Look {
            cover,
            solid,
            front: self.case_art(ctx, ai, ART_FRONT),
            spine: self.case_art(ctx, ai, ART_SPINE),
            back: self.case_art(ctx, ai, ART_BACK),
            tint: self.album_tint(ai),
            label,
        }
    }

    fn album_menu_act(&mut self, ctx: &egui::Context, ai: usize, act: MenuAct, r: Rect, phi: f32) {
        match act {
            MenuAct::Open => self.open_case(ai, r, phi),
            MenuAct::Play => self.play_album(ai, 0),
            MenuAct::AddToSetlist => {
                let paths = self.album_paths(ai);
                self.setlist_insert(paths, None);
                self.cfg.setlist_open = true;
            }
            MenuAct::Art => self.open_art_editor(ctx, ai),
        }
    }

    fn open_case(&mut self, ai: usize, from: Rect, phi0: f32) {
        if self.lib.open.is_none() {
            self.lib.open = Some(Open { ai, from, phi0, t: 0.0, closing: false });
        }
    }

    // ---- setlists ---------------------------------------------------------

    fn setlist(&mut self) -> &mut Playlist {
        let i = self.cfg.playlist;
        &mut self.cfg.playlists[i]
    }

    fn setlist_insert(&mut self, paths: Vec<PathBuf>, at: Option<usize>) {
        let list = &mut self.setlist().tracks;
        let at = at.unwrap_or(list.len()).min(list.len());
        list.splice(at..at, paths);
    }

    fn album_paths(&self, ai: usize) -> Vec<PathBuf> {
        self.albums[ai].tracks.iter().map(|&t| self.tracks[t].path.clone()).collect()
    }

    fn play_setlist(&mut self, start: usize, shuffle: bool) {
        let list = self.cfg.playlists[self.cfg.playlist].tracks.clone();
        let known: Vec<usize> = list.iter().filter_map(|p| self.lib.path_ix.get(p).copied()).collect();
        let skipped = list[..start.min(list.len())].iter().filter(|p| !self.lib.path_ix.contains_key(*p)).count();
        let mut q: Vec<Track> = known.iter().map(|&i| self.tracks[i].clone()).collect();
        if q.is_empty() {
            return;
        }
        let mut first = start.saturating_sub(skipped).min(q.len() - 1);
        if shuffle {
            for i in (1..q.len()).rev() {
                let j = (self.rand() % (i as u64 + 1)) as usize;
                q.swap(i, j);
            }
            first = 0;
        }
        self.follow = true;
        self.queue = q;
        self.qi = first;
        self.fails = 0;
        self.play_current();
    }

    // ---- the view ---------------------------------------------------------

    pub(super) fn library_view(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.lib_prepare();
        self.cover_center.store(usize::MAX, Ordering::Relaxed);
        self.lib.slots.clear();
        self.lib.visible.clear();

        self.library_header(ui, ctx);
        ui.add_space(4.0);
        let body = ui.available_rect_before_wrap();
        ui.allocate_rect(body, Sense::hover());

        let open_t = ctx.animate_bool_with_time(egui::Id::new("setlist_open"), self.cfg.setlist_open, 0.22);
        let sw = (SETLIST_W.min(body.width() * 0.42)) * ease(open_t);
        let content = Rect::from_min_max(body.min, pos2(body.right() - sw - if sw > 0.0 { 8.0 } else { 0.0 }, body.bottom()));
        let panel = Rect::from_min_max(pos2(content.right() + 8.0, body.top()), body.max);

        // the wall and shelves sit in a rounded box
        let clip = ui.painter().with_clip_rect(content);
        paint_wall(&clip, content);
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt("lib_content").max_rect(content));
        child.set_clip_rect(content);
        match self.cfg.lib_mode {
            2 => self.shelf_view(&mut child, ctx, content, 2),
            1 => self.shelf_view(&mut child, ctx, content, 1),
            _ => self.shelf_view(&mut child, ctx, content, 0),
        }
        ui.painter().rect_stroke(content, 14.0, Stroke::new(1.0, Color32::from_white_alpha(EDGE)), egui::StrokeKind::Inside);

        if sw > 1.0 {
            let mut pu = ui.new_child(egui::UiBuilder::new().id_salt("setlist").max_rect(panel));
            pu.set_clip_rect(panel);
            self.setlist_panel(&mut pu, ctx, panel);
        }

        self.open_case_overlay(ui, ctx, content);
        self.drag_ghost(ctx, if sw > 1.0 { Some(panel) } else { None });

        self.poll_ocr(ctx);
        self.art_editor_window(ctx);

        // keep at most a few hundred covers decoded
        if self.covers.len() > 260 {
            let keep = std::mem::take(&mut self.lib.visible);
            self.covers.retain(|k, c| keep.contains(k) || matches!(c, Cover::Pending));
            self.lib.visible = keep;
        }
    }

    fn library_header(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            if icon_button(ui, Icon::ViewFlow, false, false).on_hover_text("Back to the player (L)").clicked() {
                let v = self.cfg.last_full;
                self.set_view(ctx, v);
            }
            ui.label(egui::RichText::new("Library").size(18.0).strong().color(Color32::WHITE));
            ui.add_space(8.0);
            for (i, m) in MODES.iter().enumerate() {
                if glass_button(ui, m, self.cfg.lib_mode == i as u8).clicked() {
                    self.cfg.lib_mode = i as u8;
                    self.lib.open = None;
                }
            }
            ui.add_space(8.0);
            let sort = glass_button(ui, &format!("Sort: {}", SORTS[self.cfg.lib_sort as usize]), false);
            egui::Popup::menu(&sort).show(|ui| {
                ui.set_min_width(150.0);
                for (i, s) in SORTS.iter().enumerate() {
                    if ui.selectable_label(self.cfg.lib_sort == i as u8, *s).clicked() {
                        self.cfg.lib_sort = i as u8;
                        // newest first is what people expect from "recently added"
                        self.cfg.lib_desc = false;
                        ui.close();
                    }
                }
            });
            let dir = match (self.cfg.lib_sort, self.cfg.lib_desc) {
                (2, false) => "Oldest first",
                (2, true) => "Newest first",
                (3, false) => "Newest first",
                (3, true) => "Oldest first",
                (_, false) => "A to Z",
                (_, true) => "Z to A",
            };
            if glass_button(ui, dir, false).on_hover_text("Reverse the order").clicked() {
                self.cfg.lib_desc = !self.cfg.lib_desc;
            }
            // shelf and spines can start each group on a row of its own (stacks always group)
            if self.cfg.lib_mode != 2 && self.cfg.lib_sort != 3 {
                let what = if self.cfg.lib_sort == 2 { "Row per decade" } else { "Row per letter" };
                if glass_button(ui, what, self.cfg.lib_rows).on_hover_text("Start each group on a new row").clicked() {
                    self.cfg.lib_rows = !self.cfg.lib_rows;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // same place as in the player: the right-most button
                let gear = icon_button(ui, Icon::Gear, false, false).on_hover_text("Options");
                self.gear_menu(&gear, ctx);
                ui.add_space(4.0);
                let n = self.cfg.playlists.get(self.cfg.playlist).map(|p| p.tracks.len()).unwrap_or(0);
                let label = if n > 0 { format!("Setlist ({n})") } else { "Setlist".into() };
                if glass_button(ui, &label, self.cfg.setlist_open).on_hover_text("Show / hide the setlist").clicked() {
                    self.cfg.setlist_open = !self.cfg.setlist_open;
                }
                ui.label(egui::RichText::new(format!("{} albums", self.albums.len())).color(DIM));
            });
        });
    }

    // ---- shelf and spines --------------------------------------------------

    /// mode 0: cases facing out, 1: spines standing up, 2: spines in flat piles
    fn shelf_view(&mut self, ui: &mut Ui, ctx: &egui::Context, area: Rect, mode: u8) {
        let spines = mode != 0;
        let flat = mode == 2;
        if self.albums.is_empty() {
            self.empty_library(ui, area);
            return;
        }
        let w = area.width() - 14.0; // scroll bar
        let (item_w, item_h, gap) = if spines {
            let h = ((area.height() - 60.0) / 2.2).clamp(150.0, 230.0);
            (h * 0.16, h, 3.0)
        } else {
            let h = ((w - 40.0) / 7.2 / CASE_ASPECT).clamp(92.0, 150.0);
            (h * CASE_ASPECT, h, h * 0.08)
        };
        let div_w = if spines { 26.0 } else { 24.0 };
        let plank = 18.0;
        let lay = if flat {
            // a case on its back, spine out: as long as the case is tall
            let sw = (w / 6.0).clamp(150.0, 230.0);
            let sh = (sw * DEPTH * 142.0 / 125.0 * 1.25).max(15.0);
            let per = (((area.height() - 60.0) / 2.0 - 70.0) / sh).floor().clamp(5.0, 14.0) as usize;
            stacks(self.groups(), w, sw, sh, per, plank)
        } else {
            flow(self.slots(), w, item_w, item_h, div_w, gap, plank, self.cfg.lib_rows && self.cfg.lib_sort != 3)
        };
        let item_h = if flat { 120.0 } else { item_h };
        let interactive = self.lib.open.is_none();
        let open_ai = self.lib.open.as_ref().map(|o| o.ai);
        let dragging_album = match self.lib.drag {
            Some(Drag::Album(a)) => Some(a),
            _ => None,
        };

        let mut clicked: Option<(usize, Rect, f32)> = None;
        let mut menu: Option<(usize, MenuAct, Rect)> = None;
        let mut drag_start: Option<usize> = None;
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("shelf_mode", mode))
            .auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource { mouse_wheel: interactive, ..Default::default() });
        scroll.show_viewport(ui, |ui, vp| {
            ui.set_min_height(lay.height);
            let origin = ui.min_rect().min;
            let p = ui.painter().clone();
            for &top in &lay.shelves {
                if top + 40.0 < vp.top() || top - item_h - 40.0 > vp.bottom() {
                    continue;
                }
                paint_plank(&p, area.left(), area.right(), origin.y + top, plank);
            }
            let mut hovered_label: Option<(usize, Rect)> = None;
            for it in &lay.items {
                if it.rect.bottom() + 30.0 < vp.top() || it.rect.top() - 30.0 > vp.bottom() {
                    continue;
                }
                let r = it.rect.translate(origin.to_vec2());
                match it.slot {
                    Slot::Divider(ref label) => {
                        if flat {
                            // a label tacked to the shelf edge under the pile
                            let g = p.layout_no_wrap(label.clone(), FontId::proportional(13.0), Color32::from_gray(35));
                            let tag = Rect::from_min_size(pos2(r.left(), r.top()), vec2(g.size().x + 14.0, r.height()));
                            p.rect_filled(tag, 3.0, Color32::from_rgb(214, 200, 172));
                            p.galley(tag.center() - g.size() / 2.0, g, Color32::from_gray(35));
                        } else if spines {
                            let tab = Rect::from_min_max(r.min - vec2(0.0, 2.0), r.max);
                            p.rect_filled(tab, 3.0, Color32::from_rgb(210, 196, 170));
                            spine_text(&p, tab.center(), label, 14.0, Color32::from_gray(40), tab.height() - 8.0);
                        } else {
                            paint_divider(&p, r, label, Color32::from_rgb(214, 200, 172));
                        }
                    }
                    Slot::Album(ai) => {
                        self.request_cover(ai);
                        let id = ui.id().with(("case", ai));
                        let resp = if interactive {
                            ui.interact(r, id, Sense::click_and_drag())
                        } else {
                            ui.interact(r, id, Sense::hover())
                        };
                        let away = Some(ai) == open_ai || Some(ai) == dragging_album;
                        let look = self.look(ctx, ai);
                        let hov = resp.hovered() && interactive && self.lib.drag.is_none();
                        let lift = ctx.animate_bool_with_time(id, hov, 0.12);
                        self.lib.slots.insert(ai, r);
                        if away {
                            // the gap where the case was taken from
                            p.rect_stroke(r.shrink(2.0), 3.0, Stroke::new(1.0, Color32::from_white_alpha(25)), egui::StrokeKind::Inside);
                        } else if flat {
                            // pulled a little out of the pile
                            self.paint_spine_flat(&p, r.translate(vec2(-10.0 * lift, 0.0)), ai, &look, lift);
                            if hov {
                                hovered_label = Some((ai, r));
                            }
                        } else if spines {
                            self.paint_spine(&p, r.translate(vec2(0.0, -16.0 * lift)), ai, &look, lift);
                            if hov {
                                hovered_label = Some((ai, r));
                            }
                        } else {
                            let rr = r.translate(vec2(0.0, -7.0 * lift));
                            drop_shadow(&p, rr, 0.6 + 0.5 * lift);
                            // seen from the middle of the room: cases off to the side show a little of their side
                            let phi = ((rr.center().x - area.center().x) / (area.width() * 0.5)).clamp(-1.0, 1.0) * 0.3;
                            paint_case(&p, &CaseBox::new(rr.center(), rr.height(), phi), &look, 0.92 + 0.08 * lift);
                            // label strip on the shelf edge
                            let lab = Rect::from_min_max(pos2(r.left(), r.bottom() + 5.0), pos2(r.right(), r.bottom() + 5.0 + plank - 2.0));
                            let a = &self.albums[ai];
                            elided(&p, pos2(lab.left() + 2.0, lab.center().y), &a.name, 11.0, Color32::from_rgb(236, 220, 196), lab.width() - 4.0);
                        }
                        if resp.clicked() {
                            let phi = if spines { FRAC_PI_2 } else { ((r.center().x - area.center().x) / (area.width() * 0.5)).clamp(-1.0, 1.0) * 0.3 };
                            clicked = Some((ai, r, phi));
                        }
                        if resp.drag_started() {
                            drag_start = Some(ai);
                        }
                        resp.context_menu(|ui| {
                            if let Some(a) = album_menu(ui) {
                                menu = Some((ai, a, r));
                            }
                        });
                        if hov && !spines {
                            let a = &self.albums[ai];
                            let year = self.lib.meta[ai].year;
                            let y = if year > 0 { format!(" ({year})") } else { String::new() };
                            resp.on_hover_text(format!("{}\n{}{y}", a.name, a.artist));
                        }
                    }
                }
            }
            // spine view: a hovered case shows its cover above the rack
            if let Some((ai, r)) = hovered_label {
                let h = (item_h * 0.8).min(150.0);
                let pr = Rect::from_center_size(pos2(r.center().x, r.top() - h * 0.5 - 24.0), vec2(h * CASE_ASPECT, h));
                // a pile is low, so its peek may need to go below it instead
                let pr = if flat && pr.top() < area.top() + 8.0 { pr.translate(vec2(0.0, r.bottom() - pr.top() + 30.0)) } else { pr };
                let pr = pr.translate(vec2((area.left() + 8.0 - pr.left()).max(0.0) + (area.right() - 22.0 - pr.right()).min(0.0), 0.0));
                let pr = pr.translate(vec2(0.0, (area.top() + 8.0 - pr.top()).max(0.0)));
                let top = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("spine_peek")));
                drop_shadow(&top, pr, 1.0);
                let look = self.look(ctx, ai);
                paint_case(&top, &CaseBox::new(pr.center(), pr.height(), 0.0), &look, 1.0);
                let a = &self.albums[ai];
                let cap = Rect::from_min_size(pos2(pr.left(), pr.bottom() + 4.0), vec2(pr.width().max(160.0), 36.0));
                top.rect_filled(cap, 6.0, Color32::from_black_alpha(190));
                elided(&top, pos2(cap.left() + 8.0, cap.top() + 10.0), &a.name, 13.0, Color32::WHITE, cap.width() - 16.0);
                elided(&top, pos2(cap.left() + 8.0, cap.top() + 26.0), &a.artist, 12.0, DIM, cap.width() - 16.0);
            }
        });

        if let Some((ai, r, phi)) = clicked {
            self.open_case(ai, r, phi);
        }
        if let Some((ai, act, r)) = menu {
            self.album_menu_act(ctx, ai, act, r, if spines { FRAC_PI_2 } else { 0.0 });
        }
        if let Some(ai) = drag_start {
            self.lib.drag = Some(Drag::Album(ai));
            self.cfg.setlist_open = true;
        }
    }

    fn paint_spine(&self, p: &egui::Painter, r: Rect, ai: usize, look: &Look, lift: f32) {
        p.rect_filled(r.translate(vec2(2.0, 2.0)), 2.0, Color32::from_black_alpha(80));
        p.rect_filled(r, 2.0, Color32::from_rgb(18, 18, 21));
        let band = r.shrink2(vec2(2.0, 3.0));
        let light = 0.85 + 0.15 * lift;
        if let Some(t) = look.spine {
            let g = Color32::from_gray((255.0 * light) as u8);
            p.image(t, band, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), g);
        } else {
            p.rect_filled(band, 1.5, shade_col(look.tint, light));
            let fg = text_on(look.tint);
            spine_text(p, pos2(band.center().x, band.top() + band.height() * 0.42), &look.label, 11.5, fg, band.height() * 0.78);
            let year = self.lib.meta[ai].year;
            if year > 0 {
                p.text(pos2(band.center().x, band.bottom() - 8.0), Align2::CENTER_CENTER, format!("{:02}", year % 100), FontId::proportional(9.5), fg.gamma_multiply(0.8));
            }
        }
        // highlight down the rounded hinge
        p.line_segment([pos2(band.left() + 1.5, band.top()), pos2(band.left() + 1.5, band.bottom())], Stroke::new(1.0, Color32::from_white_alpha(60)));
    }

    /// A spine of a case lying flat: the standing spine turned a quarter, so its text runs left to right.
    fn paint_spine_flat(&self, p: &egui::Painter, r: Rect, ai: usize, look: &Look, lift: f32) {
        p.rect_filled(r.translate(vec2(0.0, 1.5)), 1.5, Color32::from_black_alpha(90));
        p.rect_filled(r, 1.5, Color32::from_rgb(18, 18, 21));
        let band = r.shrink2(vec2(3.0, 1.5));
        let light = 0.85 + 0.15 * lift;
        if let Some(t) = look.spine {
            // the picture is upright: its top goes to the left, its left edge to the bottom
            let g = Color32::from_gray((255.0 * light) as u8);
            let mut mesh = egui::Mesh::with_texture(t);
            for (pt, uv) in [(band.left_top(), (1.0, 0.0)), (band.right_top(), (1.0, 1.0)), (band.right_bottom(), (0.0, 1.0)), (band.left_bottom(), (0.0, 0.0))] {
                mesh.vertices.push(egui::epaint::Vertex { pos: pt, uv: pos2(uv.0, uv.1), color: g });
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3]);
            p.add(Shape::mesh(mesh));
        } else {
            p.rect_filled(band, 1.0, shade_col(look.tint, light));
            let fg = text_on(look.tint);
            let year = self.lib.meta[ai].year;
            let yw = if year > 0 { 22.0 } else { 0.0 };
            let size = (band.height() * 0.72).clamp(8.0, 12.0);
            elided(p, pos2(band.left() + 6.0, band.center().y), &look.label, size, fg, band.width() - 12.0 - yw);
            if year > 0 {
                p.text(pos2(band.right() - 5.0, band.center().y), Align2::RIGHT_CENTER, format!("{:02}", year % 100), FontId::proportional(size * 0.85), fg.gamma_multiply(0.8));
            }
        }
        // the light catches the top edge
        p.line_segment([pos2(band.left(), band.top() + 0.5), pos2(band.right(), band.top() + 0.5)], Stroke::new(1.0, Color32::from_white_alpha(55)));
    }

    fn empty_library(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter().clone();
        let msg = if self.scan.is_some() { "Scanning..." } else { "No albums yet" };
        p.text(area.center() - vec2(0.0, 30.0), Align2::CENTER_CENTER, msg, FontId::proportional(16.0), Color32::from_gray(220));
        if self.scan.is_none() {
            let b = Rect::from_center_size(area.center() + vec2(0.0, 10.0), vec2(200.0, 30.0));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(b).layout(egui::Layout::top_down(egui::Align::Center)));
            if glass_button(&mut c, "Load the demo library", true).clicked() {
                self.start_demo(ui.ctx());
            }
            if self.demo.is_some() {
                p.text(area.center() + vec2(0.0, 44.0), Align2::CENTER_CENTER, "Making demo albums...", FontId::proportional(13.0), DIM);
            }
        }
    }

    // ---- the open case ------------------------------------------------------

    fn open_case_overlay(&mut self, ui: &mut Ui, ctx: &egui::Context, area: Rect) {
        let Some(open) = self.lib.open.as_mut() else { return };
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        if esc {
            open.closing = true;
        }
        open.t = if open.closing { open.t - dt / FLIP_SECS } else { open.t + dt / FLIP_SECS }.clamp(0.0, 1.0);
        if open.closing && open.t <= 0.0 {
            self.lib.open = None;
            return;
        }
        if open.t > 0.0 && open.t < 1.0 {
            ctx.request_repaint();
        }
        let ai = open.ai;
        if let Some(r) = self.lib.slots.get(&ai) {
            open.from = *r;
        }
        let (t, from, phi0, closing) = (open.t, open.from, open.phi0, open.closing);

        let h = (area.height() * 0.9).min((area.width() - 40.0) * 0.92 / CASE_ASPECT).max(120.0);
        let to = Rect::from_center_size(area.center(), vec2(h * CASE_ASPECT, h));
        let mv = ease(t / 0.65);
        let flip = ease((t - 0.25) / 0.75);
        // the case is as tall as the slot it came from; a spine-out one turns through its front
        let from_case = Rect::from_center_size(from.center(), vec2(from.height() * CASE_ASPECT, from.height()));
        let r = lerp_rect(from_case, to, mv);
        let target = if phi0 > FRAC_PI_4 { -PI } else { PI };
        let phi = phi0 + (target - phi0) * flip;

        let p = ui.painter().with_clip_rect(area);
        p.rect_filled(area, 14.0, Color32::from_black_alpha((170.0 * ease(t)) as u8));
        let backdrop = ui.interact(area, ui.id().with("case_backdrop"), Sense::click());
        if backdrop.clicked() && !closing && ui.ctx().pointer_interact_pos().map(|pp| !r.contains(pp)).unwrap_or(true) {
            if let Some(o) = self.lib.open.as_mut() {
                o.closing = true;
            }
        }

        drop_shadow(&p, r, ease(t) * 1.4);
        let look = self.look(ctx, ai);
        paint_case(&p, &CaseBox::new(r.center(), r.height(), phi), &look, 1.0);
        // right-click on the case
        let case_resp = ui.interact(r, ui.id().with("open_case"), Sense::click());
        let mut act = None;
        case_resp.context_menu(|ui| act = album_menu(ui));
        if let Some(a) = act {
            self.album_menu_act(ctx, ai, a, r, 0.0);
        }
        if t >= 0.92 && !closing || (closing && t > 0.85) {
            let fade = ((t - 0.85) / 0.15).clamp(0.0, 1.0);
            self.case_back_contents(ui, ctx, r, ai, fade);
        }
    }

    /// The printed back of the case: song list, spines and buttons.
    fn case_back_contents(&mut self, ui: &mut Ui, ctx: &egui::Context, r: Rect, ai: usize, fade: f32) {
        let b = CaseBox::new(r.center(), r.height(), PI);
        let insert = Rect::from_two_pos(b.pt(Face::Back, BACK_ART.0, BACK_ART.2), b.pt(Face::Back, BACK_ART.1, BACK_ART.3));
        let inner = insert.shrink2(vec2(30.0, 18.0));
        if self.has_art(ai, ART_BACK) && self.cfg.case_back_plain.contains(&self.albums[ai].key) {
            self.case_back_picture(ui, ctx, r, insert, ai, fade);
            return;
        }
        // printed artwork on the back: a dark panel keeps the song list readable over it
        if self.has_art(ai, ART_BACK) {
            ui.painter().rect_filled(inner.expand(10.0), 12.0, Color32::from_black_alpha((165.0 * fade) as u8));
        }
        let a = &self.albums[ai];

        let meta = self.lib.meta[ai];
        let ids = a.tracks.clone();
        let (name, artist) = (a.name.clone(), a.artist.clone());
        // a short list sits in the middle of the insert rather than leaving its bottom empty:
        // the block's height from the last frame says how far down to start
        let hid = egui::Id::new(("case_back_h", ai));
        let off = ctx.data(|d| d.get_temp::<f32>(hid)).map(|h| ((inner.height() - h) / 2.0).max(0.0)).unwrap_or(0.0);
        let area = Rect::from_min_max(inner.min + vec2(0.0, off), inner.max);
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("case_back", ai)).max_rect(area));
        child.set_opacity(fade);
        let playing = self.audio.has_track().then(|| self.queue.get(self.qi).map(|t| t.path.clone())).flatten();
        let mut play: Option<usize> = None;
        let mut drag: Option<usize> = None;
        let mut add_album = false;
        let mut art = false;
        let mut close = false;
        let block = child.vertical(|ui| {
            ui.label(egui::RichText::new(&name).size(22.0).strong().color(Color32::WHITE));
            let mut sub = artist.clone();
            if meta.year > 0 {
                sub += &format!("  ·  {}", meta.year);
            }
            sub += &format!("  ·  {} songs  ·  {}", ids.len(), fmt_time(meta.secs as f32));
            ui.label(egui::RichText::new(sub).size(13.0).color(Color32::from_gray(190)));
            ui.add_space(6.0);
            let list_h = ui.available_height() - 44.0;
            egui::ScrollArea::vertical().id_salt(("back_list", ai)).max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
                for (n, &ti) in ids.iter().enumerate() {
                    let t = &self.tracks[ti];
                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::click_and_drag());
                    let is_cur = playing.as_ref() == Some(&t.path);
                    if resp.hovered() {
                        ui.painter().rect_filled(row, 6.0, Color32::from_white_alpha(22));
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let pp = ui.painter();
                    let col = if is_cur { accent_bright() } else { Color32::from_gray(232) };
                    let num = if t.track > 0 { t.track } else { n as u32 + 1 };
                    pp.text(pos2(row.left() + 24.0, row.center().y), Align2::RIGHT_CENTER, num.to_string(), FontId::proportional(13.0), Color32::from_gray(150));
                    let tr = pp.text(pos2(row.right() - 6.0, row.center().y), Align2::RIGHT_CENTER, fmt_time(t.secs as f32), FontId::proportional(13.0), Color32::from_gray(150));
                    let x = row.left() + 34.0;
                    if is_cur {
                        pp.circle_filled(pos2(row.left() + 6.0, row.center().y), 3.0, accent_bright());
                    }
                    elided(pp, pos2(x, row.center().y), &t.title, 14.5, col, tr.left() - 10.0 - x);
                    if resp.clicked() {
                        play = Some(n);
                    }
                    if resp.drag_started() {
                        drag = Some(ti);
                    }
                    resp.on_hover_text("Click to play, drag onto the setlist");
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if glass_button(ui, "Play album", true).clicked() {
                    play = Some(0);
                }
                if glass_button(ui, "Add to setlist", false).clicked() {
                    add_album = true;
                }
                if glass_button(ui, "Case art...", false).on_hover_text("Front, spine and back pictures for this case").clicked() {
                    art = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if glass_button(ui, "Close", false).on_hover_text("Esc").clicked() {
                        close = true;
                    }
                });
            });
        });
        let h = block.response.rect.height();
        if (h - ctx.data(|d| d.get_temp::<f32>(hid)).unwrap_or(-1.0)).abs() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(hid, h));
            ctx.request_repaint();
        }
        if let Some(n) = play {
            self.play_album(ai, n);
        }
        if let Some(ti) = drag {
            self.lib.drag = Some(Drag::Track(ti));
            self.cfg.setlist_open = true;
        }
        if art {
            self.open_art_editor(ctx, ai);
        }
        if add_album {
            let paths = self.album_paths(ai);
            self.setlist_insert(paths, None);
            self.cfg.setlist_open = true;
        }
        if close {
            if let Some(o) = self.lib.open.as_mut() {
                o.closing = true;
            }
        }
    }

    /// The back as just its picture: the songs read off it can be clicked where they are printed.
    fn case_back_picture(&mut self, ui: &mut Ui, ctx: &egui::Context, r: Rect, insert: Rect, ai: usize, fade: f32) {
        let key = self.albums[ai].key.clone();
        let spots = self.cfg.case_spots.get(&key).cloned().unwrap_or_default();
        let ids = self.albums[ai].tracks.clone();
        let playing = self.audio.has_track().then(|| self.queue.get(self.qi).map(|t| t.path.clone())).flatten();
        let p = ui.painter().clone();
        let mut play: Option<usize> = None;
        let mut drag: Option<usize> = None;
        for (i, s) in spots.iter().enumerate() {
            let Some(n) = ids.iter().position(|&ti| self.tracks[ti].title == s.title) else { continue };
            let ti = ids[n];
            let [x, y, w, h] = s.rect;
            let sr = Rect::from_min_size(insert.min + vec2(x * insert.width(), y * insert.height()), vec2(w * insert.width(), h * insert.height())).expand2(vec2(6.0, 3.0));
            let resp = ui.interact(sr, ui.id().with(("spot", ai, i)), Sense::click_and_drag());
            let is_cur = playing.as_ref() == Some(&self.tracks[ti].path);
            if std::env::var("VIBES_SHOW_SPOTS").is_ok() {
                p.rect_stroke(sr, 5.0, Stroke::new(2.0, Color32::YELLOW), egui::StrokeKind::Outside);
            }
            if is_cur {
                p.rect_stroke(sr, 5.0, Stroke::new(1.5, accent_bright().gamma_multiply(fade)), egui::StrokeKind::Outside);
            }
            if resp.hovered() {
                p.rect_filled(sr, 5.0, accent().gamma_multiply(0.28 * fade));
                p.rect_stroke(sr, 5.0, Stroke::new(1.5, Color32::WHITE.gamma_multiply(0.8 * fade)), egui::StrokeKind::Outside);
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                play = Some(n);
            }
            if resp.drag_started() {
                drag = Some(ti);
            }
            resp.on_hover_text(format!("Play {}  ·  drag onto the setlist", s.title));
        }
        // the buttons sit on a strip along the bottom edge of the case
        let bar = Rect::from_center_size(pos2(r.center().x, r.bottom() - 4.0), vec2(r.width().min(560.0), 40.0));
        p.rect_filled(bar, 20.0, Color32::from_black_alpha((190.0 * fade) as u8));
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("back_bar", ai)).max_rect(bar.shrink2(vec2(10.0, 5.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        child.set_opacity(fade);
        let (mut add_album, mut art, mut close) = (false, false, false);
        if glass_button(&mut child, "Play album", true).clicked() {
            play = Some(0);
        }
        if glass_button(&mut child, "Add to setlist", false).clicked() {
            add_album = true;
        }
        if glass_button(&mut child, "Case art...", false).clicked() {
            art = true;
        }
        if spots.is_empty() {
            child.label(egui::RichText::new("No song titles found on this picture").small().color(DIM));
        }
        child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if glass_button(ui, "Close", false).on_hover_text("Esc").clicked() {
                close = true;
            }
        });
        if let Some(n) = play {
            self.play_album(ai, n);
        }
        if let Some(ti) = drag {
            self.lib.drag = Some(Drag::Track(ti));
            self.cfg.setlist_open = true;
        }
        if art {
            self.open_art_editor(ctx, ai);
        }
        if add_album {
            let paths = self.album_paths(ai);
            self.setlist_insert(paths, None);
            self.cfg.setlist_open = true;
        }
        if close {
            if let Some(o) = self.lib.open.as_mut() {
                o.closing = true;
            }
        }
    }

    // ---- setlist ------------------------------------------------------------

    fn setlist_panel(&mut self, ui: &mut Ui, ctx: &egui::Context, panel: Rect) {
        let p = ui.painter().clone();
        let over = self.lib.drag.is_some() && ctx.pointer_hover_pos().map(|pp| panel.contains(pp)).unwrap_or(false);
        let glow = ctx.animate_bool_with_time(egui::Id::new("setlist_glow"), over, 0.12);
        p.rect_filled(panel, 16.0, Color32::from_rgba_unmultiplied(22, 22, 32, 225));
        let edge = if glow > 0.0 { Stroke::new(1.0 + glow, accent_bright().gamma_multiply(0.4 + 0.6 * glow)) } else { Stroke::new(1.0, Color32::from_white_alpha(EDGE)) };
        p.rect_stroke(panel, 16.0, edge, egui::StrokeKind::Inside);

        let inner = panel.shrink2(vec2(12.0, 10.0));
        let mut body = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        let ui = &mut body;

        // which setlist
        let mut new_list = false;
        let mut delete = false;
        let mut clear = false;
        ui.horizontal(|ui| {
            if let Some(name) = self.lib.renaming.as_mut() {
                let r = ui.add(egui::TextEdit::singleline(name).desired_width(inner.width() - 70.0));
                r.request_focus();
                if r.lost_focus() || ui.input(|i| i.key_pressed(Key::Enter)) {
                    let n = std::mem::take(name);
                    if !n.trim().is_empty() {
                        self.setlist().name = n.trim().to_string();
                    }
                    self.lib.renaming = None;
                }
            } else {
                let cur = self.cfg.playlists[self.cfg.playlist].name.clone();
                let pick = glass_button(ui, &format!("{cur}      "), false).on_hover_text("Switch setlist");
                let c = pick.rect.right_center() + vec2(-16.0, 0.0);
                round_line(ui.painter(), vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)], 1.6, Color32::from_gray(220));
                egui::Popup::menu(&pick).show(|ui| {
                    ui.set_min_width(160.0);
                    for i in 0..self.cfg.playlists.len() {
                        let n = format!("{}  ({})", self.cfg.playlists[i].name, self.cfg.playlists[i].tracks.len());
                        if ui.selectable_label(self.cfg.playlist == i, n).clicked() {
                            self.cfg.playlist = i;
                            ui.close();
                        }
                    }
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let more = glass_button(ui, "...", false);
                egui::Popup::menu(&more).show(|ui| {
                    ui.set_min_width(140.0);
                    if ui.button("New setlist").clicked() {
                        new_list = true;
                        ui.close();
                    }
                    if ui.button("Rename...").clicked() {
                        self.lib.renaming = Some(self.cfg.playlists[self.cfg.playlist].name.clone());
                        ui.close();
                    }
                    if ui.button("Clear").clicked() {
                        clear = true;
                        ui.close();
                    }
                    if ui.button("Delete setlist").clicked() {
                        delete = true;
                        ui.close();
                    }
                });
                if glass_button(ui, "+", false).on_hover_text("New setlist").clicked() {
                    new_list = true;
                }
            });
        });
        if new_list {
            let name = format!("Setlist {}", self.cfg.playlists.len() + 1);
            self.cfg.playlists.push(Playlist { name: name.clone(), tracks: vec![] });
            self.cfg.playlist = self.cfg.playlists.len() - 1;
            self.lib.renaming = Some(name);
        }
        if clear {
            self.setlist().tracks.clear();
        }
        if delete {
            self.cfg.playlists.remove(self.cfg.playlist);
            if self.cfg.playlists.is_empty() {
                self.cfg.playlists.push(Playlist { name: "Setlist 1".into(), tracks: vec![] });
            }
            self.cfg.playlist = self.cfg.playlist.min(self.cfg.playlists.len() - 1);
        }

        let list = self.cfg.playlists[self.cfg.playlist].tracks.clone();
        let total: u32 = list.iter().filter_map(|p| self.lib.path_ix.get(p)).map(|&i| self.tracks[i].secs).sum();
        ui.label(egui::RichText::new(format!("{} songs  ·  {}", list.len(), fmt_time(total as f32))).size(12.5).color(DIM));
        ui.add_space(2.0);

        // the list itself
        let list_rect = Rect::from_min_max(ui.cursor().min, pos2(inner.right(), inner.bottom() - 40.0));
        let row_h = 40.0;
        let playing = self.audio.has_track().then(|| self.queue.get(self.qi).map(|t| t.path.clone())).flatten();
        let mut remove: Option<usize> = None;
        let mut play: Option<usize> = None;
        let mut drag: Option<usize> = None;
        let pointer = ctx.pointer_hover_pos();
        let mut insert_at: Option<usize> = None;
        let mut lu = ui.new_child(egui::UiBuilder::new().id_salt("setlist_rows").max_rect(list_rect));
        lu.set_clip_rect(list_rect.intersect(panel));
        let mut row_rects: Vec<Rect> = vec![];
        egui::ScrollArea::vertical().id_salt("setlist_scroll").auto_shrink([false, false]).show(&mut lu, |ui| {
            if list.is_empty() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
                let r = r.shrink(4.0);
                let st = Stroke::new(1.2, Color32::from_white_alpha(if over { 140 } else { 50 }));
                let mut x = r.left();
                while x < r.right() {
                    let x2 = (x + 8.0).min(r.right());
                    ui.painter().line_segment([pos2(x, r.top()), pos2(x2, r.top())], st);
                    ui.painter().line_segment([pos2(x, r.bottom()), pos2(x2, r.bottom())], st);
                    x += 14.0;
                }
                let mut y = r.top();
                while y < r.bottom() {
                    let y2 = (y + 8.0).min(r.bottom());
                    ui.painter().line_segment([pos2(r.left(), y), pos2(r.left(), y2)], st);
                    ui.painter().line_segment([pos2(r.right(), y), pos2(r.right(), y2)], st);
                    y += 14.0;
                }
                ui.painter().text(r.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, "Drag albums or songs here", FontId::proportional(14.0), Color32::from_gray(200));
                ui.painter().text(r.center() + vec2(0.0, 12.0), Align2::CENTER_CENTER, "or open a case and add it", FontId::proportional(12.0), DIM);
                return;
            }
            for (i, path) in list.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click_and_drag());
                row_rects.push(r);
                let pp = ui.painter();
                let known = self.lib.path_ix.get(path).copied();
                let is_cur = playing.as_ref() == Some(path);
                let dragged_me = self.lib.drag == Some(Drag::SetItem(i));
                if dragged_me {
                    pp.rect_filled(r.shrink(1.0), 8.0, Color32::from_white_alpha(10));
                    continue;
                }
                if resp.hovered() && self.lib.drag.is_none() {
                    pp.rect_filled(r, 8.0, Color32::from_white_alpha(20));
                }
                let art = Rect::from_min_size(pos2(r.left() + 4.0, r.top() + 4.0), vec2(row_h - 8.0, row_h - 8.0));
                let (title, sub, secs) = match known {
                    Some(ti) => {
                        let t = &self.tracks[ti];
                        let key = album_key(t);
                        match self.covers.get(&key) {
                            Some(Cover::Tex(h)) => {
                                pp.image(h.id(), art, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                            }
                            _ => {
                                pp.rect_filled(art, 4.0, placeholder_color(&key));
                            }
                        }
                        self.lib.visible.insert(key);
                        (t.title.clone(), t.artist.clone(), t.secs)
                    }
                    None => {
                        pp.rect_filled(art, 4.0, Color32::from_gray(40));
                        (path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), "Missing file".into(), 0)
                    }
                };
                let x = art.right() + 8.0;
                let hov = resp.hovered() && self.lib.drag.is_none();
                let right = if hov { r.right() - 30.0 } else { r.right() - 44.0 };
                let col = if is_cur { accent_bright() } else if known.is_some() { Color32::from_gray(238) } else { Color32::from_gray(120) };
                elided(pp, pos2(x, r.top() + 13.0), &title, 13.5, col, right - x);
                elided(pp, pos2(x, r.top() + 29.0), &sub, 12.0, DIM, right - x);
                if hov {
                    let xr = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(22.0, 22.0));
                    let xresp = ui.interact(xr, ui.id().with(("rm", i)), Sense::click());
                    let c = if xresp.hovered() { Color32::WHITE } else { Color32::from_gray(160) };
                    round_line(pp, vec![xr.center() + vec2(-4.0, -4.0), xr.center() + vec2(4.0, 4.0)], 1.6, c);
                    round_line(pp, vec![xr.center() + vec2(-4.0, 4.0), xr.center() + vec2(4.0, -4.0)], 1.6, c);
                    if xresp.clicked() {
                        remove = Some(i);
                    }
                } else if secs > 0 {
                    pp.text(pos2(r.right() - 6.0, r.center().y), Align2::RIGHT_CENTER, fmt_time(secs as f32), FontId::proportional(12.0), DIM);
                }
                if resp.double_clicked() {
                    play = Some(i);
                }
                if resp.drag_started() {
                    drag = Some(i);
                }
            }
        });

        // where a drop would land
        if over {
            if let Some(pp) = pointer {
                let i = row_rects.iter().position(|r| pp.y < r.center().y).unwrap_or(row_rects.len());
                insert_at = Some(i);
                let y = match (row_rects.get(i), row_rects.last()) {
                    (Some(r), _) => r.top(),
                    (None, Some(r)) => r.bottom(),
                    _ => list_rect.top() + 4.0,
                };
                if !row_rects.is_empty() {
                    let line = Rect::from_min_max(pos2(list_rect.left() + 2.0, y - 1.5), pos2(list_rect.right() - 2.0, y + 1.5));
                    ui.painter().with_clip_rect(list_rect).rect_filled(line, 2.0, accent_bright());
                }
            }
        }

        // footer
        let foot = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 32.0), inner.max);
        let mut fu = ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if glass_button(&mut fu, "Play setlist", !list.is_empty()).clicked() {
            play = Some(0);
        }
        if glass_button(&mut fu, "Shuffle", false).clicked() && !list.is_empty() {
            self.play_setlist(0, true);
        }

        if let Some(i) = remove {
            self.setlist().tracks.remove(i);
        } else if let Some(i) = play {
            self.play_setlist(i, false);
        }
        if let Some(i) = drag {
            self.lib.drag = Some(Drag::SetItem(i));
        }

        // drops
        let released = ctx.input(|i| i.pointer.any_released());
        if released {
            if let Some(d) = self.lib.drag.take() {
                if over {
                    match d {
                        Drag::Album(ai) => {
                            let paths = self.album_paths(ai);
                            self.setlist_insert(paths, insert_at);
                        }
                        Drag::Track(ti) => {
                            let path = self.tracks[ti].path.clone();
                            self.setlist_insert(vec![path], insert_at);
                        }
                        Drag::SetItem(from) => {
                            let list = &mut self.setlist().tracks;
                            if from < list.len() {
                                let item = list.remove(from);
                                let to = insert_at.unwrap_or(list.len() + 1);
                                let to = if to > from { to - 1 } else { to }.min(list.len());
                                list.insert(to, item);
                            }
                        }
                    }
                } else if let Drag::SetItem(from) = d {
                    // dragged out of the panel: take it off the list
                    let list = &mut self.setlist().tracks;
                    if from < list.len() {
                        list.remove(from);
                    }
                }
            }
        }
    }

    /// What is being dragged follows the pointer, above everything else.
    fn drag_ghost(&mut self, ctx: &egui::Context, panel: Option<Rect>) {
        let Some(d) = self.lib.drag else { return };
        if !ctx.input(|i| i.pointer.any_down()) && !ctx.input(|i| i.pointer.any_released()) {
            // released somewhere the panel didn't see (it may be hidden)
            self.lib.drag = None;
            return;
        }
        let Some(pp) = ctx.pointer_hover_pos() else { return };
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        ctx.request_repaint();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("lib_drag")));
        let over = panel.map(|r| r.contains(pp)).unwrap_or(false);
        match d {
            Drag::Album(ai) => {
                let h = if over { 64.0 } else { 96.0 };
                let r = Rect::from_center_size(pp + vec2(h * 0.25, h * 0.2), vec2(h * CASE_ASPECT, h));
                drop_shadow(&p, r, 1.2);
                let look = self.look(ctx, ai);
                paint_case(&p, &CaseBox::new(r.center(), r.height(), -0.35), &look, 1.0);
                let n = self.albums[ai].tracks.len();
                let badge = Rect::from_center_size(r.right_top() + vec2(-4.0, 4.0), vec2(30.0, 20.0));
                p.rect_filled(badge, 10.0, accent());
                p.text(badge.center(), Align2::CENTER_CENTER, format!("+{n}"), FontId::proportional(12.0), Color32::WHITE);
            }
            Drag::Track(ti) => {
                let t = &self.tracks[ti];
                self.ghost_pill(&p, pp, &t.title);
            }
            Drag::SetItem(i) => {
                let list = &self.cfg.playlists[self.cfg.playlist].tracks;
                let title = list
                    .get(i)
                    .map(|path| self.lib.path_ix.get(path).map(|&ti| self.tracks[ti].title.clone()).unwrap_or_else(|| path_title(path)))
                    .unwrap_or_default();
                let title = if over { title } else { format!("Remove  {title}") };
                self.ghost_pill(&p, pp, &title);
            }
        }
    }

    fn ghost_pill(&self, p: &egui::Painter, at: Pos2, text: &str) {
        let g = p.layout_no_wrap(text.to_string(), FontId::proportional(13.5), Color32::WHITE);
        let w = (g.size().x + 30.0).min(260.0);
        let r = Rect::from_min_size(at + vec2(10.0, 6.0), vec2(w, 30.0));
        p.rect_filled(r.translate(vec2(0.0, 3.0)), 15.0, Color32::from_black_alpha(90));
        p.rect_filled(r, 15.0, accent().gamma_multiply(0.95));
        elided(p, pos2(r.left() + 15.0, r.center().y), text, 13.5, Color32::WHITE, w - 26.0);
    }
}

fn path_title(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Little bookshelf for the button that opens the library.
pub fn paint_library_icon(p: &egui::Painter, c: Pos2, k: f32, col: Color32) {
    let w = 2.0 * k.max(0.8);
    for (x, h) in [(-6.5f32, 13.0f32), (-2.5, 11.0), (1.5, 13.0)] {
        p.rect_stroke(Rect::from_min_max(c + vec2(x * k, (7.0 - h) * k), c + vec2((x + 3.0) * k, 7.0 * k)), 1.0, Stroke::new(w * 0.7, col), egui::StrokeKind::Middle);
    }
    // the leaning one
    p.add(Shape::line(vec![c + vec2(5.0 * k, 7.0 * k), c + vec2(8.5 * k, -4.5 * k)], Stroke::new(w * 1.2, col)));
    p.line_segment([c + vec2(-9.0 * k, 7.6 * k), c + vec2(9.5 * k, 7.6 * k)], Stroke::new(w * 0.8, col));
}
