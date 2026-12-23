//! The library: albums as jewel cases on shelves, standing spine-out, or lying flat in piles.
//! Clicking a case brings it forward and flips it over to the song list on its back.
//! Albums and songs can be dragged onto the setlist panel on the right.

use super::*;
use crate::case_art::{ART_BACK, ART_FRONT, ART_SPINE};
use crate::media::{self, CD, TAPE, VINYL};
use std::collections::HashSet;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};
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
/// Kept free at the bottom of a made-up back for the open case's buttons.
const BACK_ROOM: f32 = 52.0;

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
    /// turned by hand, on top of showing the back: 0 is the back, PI the front
    pub spin: f32,
    /// where the turn settles once let go
    pub goal: f32,
    /// looking down on its top edge, by hand
    pub tilt: f32,
    /// how fast it was turning when let go, for a flick
    pub vel: f32,
    pub held: bool,
    /// the case opened and what is inside taken out: 0 shut, 1 all the way
    pub media: f32,
    pub media_goal: bool,
    /// which disc sits in the tray
    pub sel: usize,
    /// each tape or record turned over by hand: 0 is its first side, PI the second
    pub flip: Vec<f32>,
    pub flip_goal: Vec<f32>,
    /// the tape or record being turned
    pub grab: Option<usize>,
    /// how far the playing disc has spun
    pub rot: f32,
}

impl Open {
    pub fn new(ai: usize, from: Rect, phi0: f32) -> Self {
        Open { ai, from, phi0, t: 0.0, closing: false, spin: 0.0, goal: 0.0, tilt: 0.0, vel: 0.0, held: false, media: 0.0, media_goal: false, sel: 0, flip: vec![], flip_goal: vec![], grab: None, rot: 0.0 }
    }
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
    /// sort, reversed, format shown, formats mixed: what order was made for
    pub sorted_as: (u8, bool, u8, bool),
    /// what is typed in the library's search box, and what order was last made for
    pub find: String,
    found_as: String,
    pub open: Option<Open>,
    /// VIBES_TURN: a case to open, turned this far, once the shelves are laid out
    pub dev_turn: Option<f32>,
    pub drag: Option<Drag>,
    /// on-screen rect of each visible case this frame, so a closing case flies to the right spot
    slots: HashMap<usize, Rect>,
    pub(super) visible: HashSet<String>,
    /// album key -> where it is on screen this frame, so the covers in sight load first
    rank: HashMap<String, f32>,
    renaming: Option<String>,
    /// loaded case pictures, by album key and part
    pub art_tex: HashMap<(String, u8), TextureHandle>,
    /// case pictures being read in the background: which load is the latest for each
    pub art_loading: HashMap<(String, u8), u64>,
    pub art_jobs: u64,
    /// case pictures that couldn't be read just now, and when
    pub art_failed: HashMap<(String, u8), std::time::Instant>,
    pub art_chan: Option<(std::sync::mpsc::Sender<crate::case_art::ArtMsg>, std::sync::mpsc::Receiver<crate::case_art::ArtMsg>)>,
    pub art_editor: Option<crate::case_art::ArtEditor>,
    /// text recognition running on a back picture: album key and the answer to come
    pub ocr: Option<(String, std::sync::mpsc::Receiver<Result<Vec<crate::ocr::Line>, String>>)>,
    /// backs waiting for their song names to be read, the next first
    pub ocr_queue: Vec<String>,
    /// backs found online: read upside down too, in case they were scanned that way
    pub ocr_turn_ok: HashSet<String>,
    /// a spine being checked: does it read the other way round from the rest? (None: can't tell)
    pub spine_check: Option<(String, std::sync::mpsc::Receiver<Option<bool>>)>,
    pub spine_queue: Vec<String>,
    /// the spines saved before were looked over this time
    pub spines_swept: bool,
    pub ocr_msg: Option<(String, String)>,
    /// record bins: the album at the front of each, by the bin's first album
    pub bins: HashMap<usize, usize>,
    /// where the bins were last frame, so the wheel flips through them instead of scrolling
    bin_rects: Vec<Rect>,
    wheel: f32,
    /// the booklet being read: album and page
    pub booklet: Option<(usize, usize)>,
    /// booklet pages asked for so far, by album key and page
    pub booklet_tex: HashMap<(String, usize), booklet::Page>,
    /// the folders and files of the library, shown in place of the shelves when Some
    pub explorer: Option<crate::explorer::Explorer>,
}

impl Lib {
    /// A case picture changed on disk: it is read again when next drawn.
    pub fn forget_art(&mut self, k: &(String, u8)) {
        self.art_tex.remove(k);
        self.art_loading.remove(k);
    }

    /// Where background work tells the screen a case picture is ready or has changed.
    pub fn art_sender(&mut self) -> std::sync::mpsc::Sender<crate::case_art::ArtMsg> {
        self.art_chan.get_or_insert_with(std::sync::mpsc::channel).0.clone()
    }
}

/// What the right-click menu on a case asked for.
#[derive(Clone, Copy)]
pub enum MenuAct {
    Open,
    Play,
    AddToSetlist,
    Art,
    Format(u8),
    Analyse,
    Lookup,
    UndoLookup,
    SendToIpod,
}

fn album_menu(ui: &mut Ui, fmt: u8, key: &str) -> Option<MenuAct> {
    let mut act = None;
    ui.set_min_width(170.0);
    for (label, a) in [("Open case", MenuAct::Open), ("Play album", MenuAct::Play), ("Add to playlist", MenuAct::AddToSetlist)] {
        if ui.button(label).clicked() {
            act = Some(a);
            ui.close();
        }
    }
    ui.separator();
    if ui.button("Case art...").on_hover_text("Pictures of the case, the disc, tape or record, and the booklet").clicked() {
        act = Some(MenuAct::Art);
        ui.close();
    }
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Comes on").color(dim()));
        for (i, f) in media::FORMATS.iter().enumerate() {
            if ui.selectable_label(fmt == i as u8, *f).clicked() {
                act = Some(MenuAct::Format(i as u8));
                ui.close();
            }
        }
    });
    if ui.button("Find tempo, key and form").on_hover_text("Listens to each song in the background").clicked() {
        act = Some(MenuAct::Analyse);
        ui.close();
    }
    if ui.button("Find album details online...").on_hover_text("Search Deezer and MusicBrainz for its name, year, song names, cover and back").clicked() {
        act = Some(MenuAct::Lookup);
        ui.close();
    }
    if crate::lookup::has_undo(key) && ui.button("Undo online details").on_hover_text("Puts back the album's names, year, song names and numbers, and pictures as they were before details found online were used").clicked() {
        act = Some(MenuAct::UndoLookup);
        ui.close();
    }
    if crate::ipod::plugged_in() && ui.button("Send to iPod...").on_hover_text("Shows what would be sent before anything is").clicked() {
        act = Some(MenuAct::SendToIpod);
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
    /// The case or sleeve of an album in `fmt`, its front `h` tall, at its real proportions.
    fn of(c: Pos2, h: f32, phi: f32, fmt: u8, records: usize) -> Self {
        let (wm, hm, dm) = media::dims(fmt, records);
        // a sleeve is so thin it would vanish when turned: keep a few pixels of it
        let d = (h * dm / hm).max(if fmt == VINYL { 3.0 } else { 0.0 });
        CaseBox { c, w: h * wm / hm, h, d, phi, tilt: 0.0, focal: h.max(h * wm / hm) * 4.5 }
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
        if thin(&pts) {
            // seen nearly edge on: smoothing its edges would draw long spikes off its corners
            let mut mesh = egui::Mesh::default();
            for &q in &pts {
                mesh.colored_vertex(q, fill);
            }
            for i in 1..pts.len().saturating_sub(1) as u32 {
                mesh.add_triangle(0, i, i + 1);
            }
            p.add(Shape::mesh(mesh));
        } else {
            p.add(Shape::convex_polygon(pts, fill, Stroke::NONE));
        }
    }
    /// Colours blended over part of a face, one at each corner: (u0, v0), (u1, v0), (u1, v1), (u0, v1).
    fn grad(&self, p: &egui::Painter, face: Face, (u0, u1, v0, v1): Area, [c00, c10, c11, c01]: [Color32; 4]) {
        const N: usize = 8;
        let mut mesh = egui::Mesh::default();
        for k in 0..=N {
            let t = k as f32 / N as f32;
            let u = u0 + (u1 - u0) * t;
            mesh.colored_vertex(self.pt(face, u, v0), mix(c00, c10, t));
            mesh.colored_vertex(self.pt(face, u, v1), mix(c01, c11, t));
            if k > 0 {
                let i = (k * 2) as u32;
                mesh.add_triangle(i - 2, i - 1, i);
                mesh.add_triangle(i - 1, i + 1, i);
            }
        }
        p.add(Shape::mesh(mesh));
    }
    /// A line on a face, from (u0, v0) to (u1, v1).
    fn line(&self, p: &egui::Painter, face: Face, (u0, v0): (f32, f32), (u1, v1): (f32, f32), stroke: Stroke) {
        p.line_segment([self.pt(face, u0, v0), self.pt(face, u1, v1)], stroke);
    }
    fn fill(&self, p: &egui::Painter, face: Face, u0: f32, u1: f32, v0: f32, v1: f32, col: Color32) {
        self.poly(p, face, &[(u0, v0), (u1, v0), (u1, v1), (u0, v1)], col);
    }
    /// A picture on part of a face, cut into strips so perspective stays close to right.
    fn image(&self, p: &egui::Painter, face: Face, tex: TextureId, area: (f32, f32, f32, f32), col: Color32) {
        self.image_part(p, face, tex, area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), col);
    }
    /// An album cover printed on a face. Covers are kept with rounded corners for the player;
    /// printed on a booklet or sleeve they are square, so the corners are trimmed off.
    fn cover(&self, p: &egui::Painter, face: Face, tex: TextureId, area: (f32, f32, f32, f32), col: Color32) {
        self.image_part(p, face, tex, area, COVER_UV, col);
    }
    /// Part of a picture, from `t0` to `t1` across it, on part of a face.
    fn image_part(&self, p: &egui::Painter, face: Face, tex: TextureId, (u0, u1, v0, v1): (f32, f32, f32, f32), uv: Rect, col: Color32) {
        const N: usize = 10;
        let mut mesh = egui::Mesh::with_texture(tex);
        for k in 0..=N {
            let t = k as f32 / N as f32;
            let u = u0 + (u1 - u0) * t;
            let tx = uv.left() + uv.width() * t;
            let i = mesh.vertices.len() as u32;
            mesh.vertices.push(egui::epaint::Vertex { pos: self.pt(face, u, v0), uv: pos2(tx, uv.top()), color: col });
            mesh.vertices.push(egui::epaint::Vertex { pos: self.pt(face, u, v1), uv: pos2(tx, uv.bottom()), color: col });
            if k > 0 {
                mesh.indices.extend_from_slice(&[i - 2, i - 1, i, i - 1, i + 1, i]);
            }
        }
        p.add(Shape::mesh(mesh));
    }
    fn outline(&self, p: &egui::Painter, face: Face, stroke: Stroke) {
        let c = self.corners(face);
        if thin(&c) {
            // separate lines: joined ones would spike at the sharp corners
            for i in 0..4 {
                p.line_segment([c[i], c[(i + 1) % 4]], stroke);
            }
        } else {
            p.add(Shape::closed_line(c.to_vec(), stroke));
        }
    }
}

/// A shape so narrow (seen edge on) that smoothed edges or joined outlines go wrong.
fn thin(pts: &[Pos2]) -> bool {
    let per: f32 = (0..pts.len()).map(|i| (pts[(i + 1) % pts.len()] - pts[i]).length()).sum();
    area(pts).abs() * 2.0 / per.max(1.0) < 2.5
}

/// Between two colours (premultiplied, so see-through ones blend right).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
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

type Area = (f32, f32, f32, f32);

const FULL_UV: Rect = Rect { min: Pos2 { x: 0.0, y: 0.0 }, max: Pos2 { x: 1.0, y: 1.0 } };
/// Inside the rounded corners covers are kept with.
const COVER_UV: Rect = Rect { min: Pos2 { x: 0.018, y: 0.018 }, max: Pos2 { x: 0.982, y: 0.982 } };

/// Front, back and spine print of each format: a cassette's J-card sits inside clear plastic,
/// a sleeve is printed edge to edge.
fn arts(fmt: u8) -> [Area; 3] {
    match fmt {
        TAPE => [(0.045, 0.955, 0.025, 0.975), (0.045, 0.955, 0.025, 0.975), (0.1, 0.9, 0.025, 0.975)],
        VINYL => [(0.0, 1.0, 0.0, 1.0), (0.0, 1.0, 0.0, 1.0), (0.0, 1.0, 0.03, 0.97)],
        _ => [FRONT_ART, BACK_ART, SPINE_ART],
    }
}

/// Width : height of the front of an album's case.
fn aspect_of(fmt: u8) -> f32 {
    let (w, h, _) = media::dims(fmt, 1);
    w / h
}

/// What a case looks like: its pictures and colours.
struct Look {
    fmt: u8,
    records: usize,
    cover: TextureId,
    /// colour for a cover that has no picture
    solid: Option<Color32>,
    front: Option<TextureId>,
    spine: Option<TextureId>,
    back: Option<TextureId>,
    tint: Color32,
    label: String,
    /// made-up back and spine styles, for when there is no picture of them
    gen_back: u8,
    gen_spine: u8,
    /// the plastic of a jewel case
    skin: case_skin::Skin,
    /// dust settled on it from not being heard, 0 to 1 (stats::dust_of)
    dust: f32,
    /// never heard: still in its shrink-wrap
    wrap: bool,
    /// where its specks of dust and creases in the wrap fall, the same every frame
    seed: u64,
}

/// How far away and how close the library can be looked at.
const ZOOM_MIN: f32 = 0.7;
const ZOOM_MAX: f32 = 2.2;

fn rect_quad(r: Rect) -> [Pos2; 4] {
    [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
}

/// A number from 0 to 1 that is always the same for `seed` and `i`.
fn rand01(seed: u64, i: u64) -> f32 {
    let mut z = seed ^ i.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}

fn seed_of(key: &str) -> u64 {
    key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x1000_0000_01b3))
}

/// A crease in the shrink-wrap: a smooth curve through `pts` (a start, a point it bends towards,
/// an end), at its brightest along the middle and fading out to its sides and its two ends, so
/// it reads as a fold in the film rather than a drawn line.
fn soft_crease(mesh: &mut egui::Mesh, pts: [Pos2; 3], width: f32, col: Color32) {
    const N: usize = 12;
    let along = |t: f32| {
        let s = 1.0 - t;
        (pts[0].to_vec2() * s * s + pts[1].to_vec2() * 2.0 * s * t + pts[2].to_vec2() * t * t).to_pos2()
    };
    let base = mesh.vertices.len() as u32;
    for k in 0..=N {
        let t = k as f32 / N as f32;
        let c = along(t);
        let d = along((t + 0.01).min(1.0)) - along((t - 0.01).max(0.0));
        let n = vec2(-d.y, d.x).normalized();
        // thickest a little before the middle, as a fold runs out from the corner
        let w = width * (std::f32::consts::PI * t).sin().max(0.0).powf(0.7) + 0.35;
        let mid = col.gamma_multiply((std::f32::consts::PI * t).sin().max(0.0).powf(0.5));
        mesh.colored_vertex(c - n * w, Color32::TRANSPARENT);
        mesh.colored_vertex(c, mid);
        mesh.colored_vertex(c + n * w, Color32::TRANSPARENT);
    }
    for k in 0..N as u32 {
        let (a, b) = (base + k * 3, base + (k + 1) * 3);
        mesh.indices.extend([a, a + 1, b + 1, a, b + 1, b, a + 1, a + 2, b + 2, a + 1, b + 2, b + 1]);
    }
}

/// Dust and shrink-wrap over one side of a case, given by its corners as seen upright (top left,
/// top right, bottom right, bottom left). `up`: a side facing up, where dust settles thickest.
/// `glint` moves the wrap's shine as the case turns.
fn aging_quad(p: &egui::Painter, q: [Pos2; 4], dust: f32, wrap: bool, seed: u64, glint: f32, up: bool) {
    if dust <= 0.01 && !wrap {
        return;
    }
    let at = |u: f32, v: f32| {
        let top = q[0] + (q[1] - q[0]) * u;
        let bot = q[3] + (q[2] - q[3]) * u;
        top + (bot - top) * v
    };
    let area = (area(&q)).abs();
    let size = (q[1] - q[0]).length().min((q[3] - q[0]).length());
    let mut mesh = egui::Mesh::default();
    let quad = |mesh: &mut egui::Mesh, pts: [Pos2; 4], cols: [Color32; 4]| {
        let i = mesh.vertices.len() as u32;
        for (pt, c) in pts.into_iter().zip(cols) {
            mesh.colored_vertex(pt, c);
        }
        mesh.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    };
    if wrap {
        // the cellophane: a faint sheen all over, bright bands that slide as the case turns
        let (f0, f1) = (Color32::from_white_alpha(26), Color32::from_white_alpha(8));
        quad(&mut mesh, q, [f0, f1, f1, f0]);
        let cl = |u: f32| u.clamp(0.0, 1.0);
        for (a, z, slant, alpha) in [(0.06, 0.32, 0.25, 62u8), (0.4, 0.46, 0.25, 50), (0.66, 0.8, 0.32, 26)] {
            let g = glint * 1.4;
            let (c0, c1) = (Color32::from_white_alpha(alpha), Color32::from_white_alpha(alpha / 3));
            // soft at both sides: the shine fades in and out rather than starting at a line
            let f = (z - a) * 0.35;
            let (t0, t1) = (Color32::TRANSPARENT, Color32::TRANSPARENT);
            quad(&mut mesh, [at(cl(a + g), 0.0), at(cl(a + f + g), 0.0), at(cl(a + f + g - slant), 1.0), at(cl(a + g - slant), 1.0)], [t0, c0, c1, t1]);
            quad(&mut mesh, [at(cl(a + f + g), 0.0), at(cl(z - f + g), 0.0), at(cl(z - f + g - slant), 1.0), at(cl(a + f + g - slant), 1.0)], [c0, c0, c1, c1]);
            quad(&mut mesh, [at(cl(z - f + g), 0.0), at(cl(z + g), 0.0), at(cl(z + g - slant), 1.0), at(cl(z - f + g - slant), 1.0)], [c0, t0, t1, c1]);
        }
        // a brighter edge where the film is pulled tight over the top
        let rim = Color32::from_white_alpha(46);
        let t = (2.0 / size.max(1.0)).min(0.2);
        quad(&mut mesh, [at(0.0, 0.0), at(1.0, 0.0), at(1.0, t), at(0.0, t)], [rim, rim, Color32::TRANSPARENT, Color32::TRANSPARENT]);
    }
    if dust > 0.01 {
        // a grey film, thickest at the top where dust settles, then specks and a few fibres
        let col = |a: f32| Color32::from_rgba_unmultiplied(196, 188, 172, a.clamp(0.0, 255.0) as u8);
        // a matte haze that dulls the colours under it
        let top = if up { 165.0 } else { 115.0 } * dust;
        let bot = if up { 135.0 } else { 38.0 } * dust;
        quad(&mut mesh, q, [col(top), col(top), col(bot), col(bot)]);
        // soft clumps where it has gathered
        let clumps = ((dust * area / 1400.0) as u64).min(30);
        for i in 0..clumps {
            let c = at(rand01(seed, 500 + i), rand01(seed, 600 + i).powf(if up { 1.0 } else { 2.0 }));
            let r = 1.5 + rand01(seed, 700 + i) * 3.0 * dust;
            let k = col(80.0 * dust);
            let base = mesh.vertices.len() as u32;
            mesh.colored_vertex(c, k);
            for j in 0..8 {
                let a = j as f32 / 8.0 * TAU;
                mesh.colored_vertex(c + vec2(a.cos(), a.sin() * 0.8) * r, Color32::TRANSPARENT);
            }
            for j in 0..8u32 {
                mesh.indices.extend([base, base + 1 + j, base + 1 + (j + 1) % 8]);
            }
        }
        // and fine grain, most of it near the top
        let n = ((dust * area / 16.0) as u64).min(900);
        for i in 0..n {
            let u = rand01(seed, i * 3);
            let v = rand01(seed, i * 3 + 1).powf(if up { 1.0 } else { 1.8 });
            let s = 0.3 + rand01(seed, i * 3 + 2) * 0.55;
            let c = at(u, v);
            let k = col((40.0 + 70.0 * dust) * (1.0 - v * 0.5));
            quad(&mut mesh, [c + vec2(-s, -s), c + vec2(s, -s), c + vec2(s, s), c + vec2(-s, s)], [k; 4]);
        }
        p.add(Shape::mesh(mesh));
        if dust > 0.4 && size > 20.0 {
            let fibres = ((dust - 0.4) * area / 2200.0).min(14.0) as u64;
            for i in 0..fibres {
                let c = at(rand01(seed, 900 + i), rand01(seed, 950 + i).powf(1.5));
                let ang = rand01(seed, 1000 + i) * TAU;
                let len = 3.0 + rand01(seed, 1050 + i) * 6.0;
                let d = vec2(ang.cos(), ang.sin()) * len;
                let bend = vec2(-d.y, d.x) * 0.25;
                p.add(Shape::line(vec![c, c + d * 0.5 + bend, c + d], Stroke::new(0.8, col(90.0 * dust))));
            }
        }
    } else {
        p.add(Shape::mesh(mesh));
    }
    if wrap && size > 24.0 {
        // the film bunches at the corners where it was folded and sealed: small bright wedges
        // with a crease or two running in from each
        let cm = egui::Mesh::default();
        let mut cm = cm;
        for (k, (u, v)) in [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].into_iter().enumerate() {
            let du = if u > 0.5 { -1.0 } else { 1.0 };
            let dv = if v > 0.5 { -1.0 } else { 1.0 };
            let s1 = 0.05 + rand01(seed, 3000 + k as u64) * 0.06;
            let s2 = 0.05 + rand01(seed, 3010 + k as u64) * 0.06;
            let i = cm.vertices.len() as u32;
            cm.colored_vertex(at(u, v), Color32::from_white_alpha(60));
            cm.colored_vertex(at(u + du * s1, v), Color32::TRANSPARENT);
            cm.colored_vertex(at(u, v + dv * s2), Color32::TRANSPARENT);
            cm.indices.extend([i, i + 1, i + 2]);
            for j in 0..2u64 {
                let r = rand01(seed, 3100 + k as u64 * 4 + j);
                let start = at(u + du * 0.015, v + dv * 0.015);
                let end = at(u + du * (0.06 + r * 0.12), v + dv * (0.1 + (1.0 - r) * 0.12));
                let mid = start + (end - start) * 0.5 + vec2(du, -dv) * (1.0 + r * 1.5);
                // a soft fold in the film, its shadow just beside it
                soft_crease(&mut cm, [start + vec2(0.6, 0.8), mid + vec2(0.6, 0.8), end + vec2(0.6, 0.8)], 1.6, Color32::from_black_alpha(22));
                soft_crease(&mut cm, [start, mid, end], 1.4, Color32::from_white_alpha(62));
            }
        }
        p.add(Shape::mesh(cm));
        // a bright line where the light catches the film's edge
        p.add(Shape::closed_line(q.iter().map(|&x| x + (at(0.5, 0.5) - x).normalized() * 0.8).collect(), Stroke::new(1.0, Color32::from_white_alpha(38))));
    }
}

const PLASTIC: Color32 = Color32::from_rgb(26, 27, 31);

fn paint_case(p: &egui::Painter, b: &CaseBox, k: &Look, light: f32) {
    let [front_art, back_art, spine_art] = arts(k.fmt);
    let (cd, tape, vinyl) = (k.fmt == CD, k.fmt == TAPE, k.fmt == VINYL);
    let plastic = shade_col(PLASTIC, light);
    // a sleeve is card, in a dark shade of the album's colour
    let card = shade_col(gen_art::dark_paper(k.tint), light * 1.25);
    let shell = if vinyl { card } else { plastic };
    let gray = Color32::from_gray((255.0 * light).min(255.0) as u8);
    let wa = |a: f32| Color32::from_white_alpha((a * light).clamp(0.0, 255.0) as u8);
    let ba = |a: f32| Color32::from_black_alpha(a.clamp(0.0, 255.0) as u8);
    let clear = Color32::TRANSPARENT;
    let edge = Stroke::new(1.0, wa(if vinyl { 26.0 } else { 58.0 }));
    // where the light catches the plastic moves as the case turns
    let glint = b.phi.sin() * 0.4;
    let (u0, u1, v0, v1) = back_art;
    for face in [Face::Top, Face::Spine, Face::Edge, Face::Back, Face::Front] {
        if !b.visible(face) {
            continue;
        }
        let big = b.face_width(face) > 40.0;
        match face {
            Face::Front if cd => {
                // real plastic: the case under the booklet, the booklet, then the clear lid over it
                let s = k.skin;
                b.image(p, face, s.front, (0.0, 1.0, 0.0, 1.0), gray);
                match k.front {
                    Some(t) => b.image(p, face, t, front_art, gray),
                    None => {
                        let col = k.solid.map(|c| shade_col(c, light)).unwrap_or(gray);
                        b.cover(p, face, k.cover, front_art, col);
                    }
                }
                b.image(p, face, s.glass, (0.0, 1.0, 0.0, 1.0), gray);
                // a band of light that slides across the lid as the case turns
                let c = 0.55 + glint * 1.2;
                let (a, z) = ((c - 0.2).max(0.11), (c + 0.2).min(0.99));
                if z > a {
                    b.image_part(p, face, s.streak, (a, z, 0.006, 0.994), Rect::from_min_max(pos2((a - c + 0.2) / 0.4, 0.0), pos2((z - c + 0.2) / 0.4, 1.0)), gray);
                }
            }
            Face::Back if cd => {
                let s = k.skin;
                b.image(p, face, s.back, (0.0, 1.0, 0.0, 1.0), gray);
                match k.back {
                    Some(t) => b.image(p, face, t, back_art, gray),
                    None if k.gen_back > 0 => match gen_art::back_ground(k.gen_back, k.tint, k.cover) {
                        gen_art::BackGround::Fill(c) => b.fill(p, face, u0, u1, v0, v1, shade_col(c, light)),
                        gen_art::BackGround::Cover(t, c) => b.image(p, face, t, back_art, shade_col(c, light)),
                    },
                    None => b.fill(p, face, u0, u1, v0, v1, shade_col(paper_for(k.tint), light)),
                }
                b.image(p, face, s.back_glass, (0.0, 1.0, 0.0, 1.0), gray);
                let c = 0.45 - glint * 1.2;
                let (a, z) = ((c - 0.2).max(0.01), (c + 0.2).min(0.99));
                if z > a {
                    b.image_part(p, face, s.streak, (a, z, 0.006, 0.994), Rect::from_min_max(pos2((a - c + 0.2) / 0.4, 0.0), pos2((z - c + 0.2) / 0.4, 1.0)), gray);
                }
            }
            Face::Front => {
                b.fill(p, face, 0.0, 1.0, 0.0, 1.0, shell);
                if cd {
                    // the tray's hinge seen through the lid: black ribbed plastic, a pin top and bottom
                    b.fill(p, face, 0.0, 0.105, 0.0, 1.0, shade_col(Color32::from_rgb(11, 11, 13), light));
                    if big {
                        for i in 0..4 {
                            let u = 0.018 + i as f32 * 0.022;
                            b.line(p, face, (u, 0.045), (u, 0.955), Stroke::new(1.0, wa(20.0)));
                            b.line(p, face, (u + 0.007, 0.045), (u + 0.007, 0.955), Stroke::new(1.0, ba(70.0)));
                        }
                    }
                    for (a, z) in [(0.0, 0.032), (0.968, 1.0)] {
                        b.grad(p, face, (0.0, 0.105, a, z), [wa(10.0), wa(26.0), wa(26.0), wa(10.0)]);
                    }
                }
                match k.front {
                    Some(t) => b.image(p, face, t, front_art, gray),
                    None if tape => tape_card(p, b, k, front_art, light),
                    None => {
                        let col = k.solid.map(|c| shade_col(c, light)).unwrap_or(gray);
                        b.cover(p, face, k.cover, front_art, col);
                    }
                }
                if vinyl {
                    sleeve_wear(p, b, face, light, big);
                    if big {
                        // the ring a record wears into its sleeve
                        let c = b.pt(face, 0.5, 0.5);
                        let r = (b.pt(face, 0.5, 0.02) - c).length();
                        p.circle_stroke(c, r * 0.965, Stroke::new((r * 0.035).max(1.0), wa(9.0)));
                        p.circle_stroke(c, r * 0.94, Stroke::new((r * 0.012).max(1.0), ba(18.0)));
                    }
                } else {
                    // the clear lid: brighter near the top, a streak of light across it, a raised rim
                    let x0 = if cd { 0.105 } else { 0.0 };
                    b.grad(p, face, (x0, 1.0, 0.0, 0.45), [wa(20.0), wa(12.0), clear, clear]);
                    let cl = |u: f32| (u + glint).clamp(x0, 1.0);
                    b.poly(p, face, &[(cl(0.12), 0.0), (cl(0.5), 0.0), (cl(0.3), 1.0), (cl(0.02), 1.0)], wa(11.0));
                    b.poly(p, face, &[(cl(0.56), 0.0), (cl(0.62), 0.0), (cl(0.42), 1.0), (cl(0.36), 1.0)], wa(7.0));
                    if big {
                        let (a, z, t, m) = (x0 + 0.012, 0.988, 0.012, 0.988);
                        b.line(p, face, (a, t), (z, t), Stroke::new(1.0, wa(46.0)));
                        b.line(p, face, (a, t), (a, m), Stroke::new(1.0, wa(30.0)));
                        b.line(p, face, (a, m), (z, m), Stroke::new(1.0, ba(80.0)));
                        b.line(p, face, (z, t), (z, m), Stroke::new(1.0, ba(60.0)));
                    }
                    if cd && big {
                        // the two tabs that hold the booklet in
                        for (a, z) in [(0.1, 0.19), (0.81, 0.9)] {
                            b.fill(p, face, 0.958, 0.99, a, z, wa(26.0));
                            b.line(p, face, (0.958, a), (0.958, z), Stroke::new(1.0, wa(60.0)));
                        }
                    }
                    if tape && big {
                        // the lid's pivots at the bottom corners
                        for u in [0.035, 0.965] {
                            p.circle_filled(b.pt(face, u, 0.965), b.face_width(face) * 0.016, wa(40.0));
                        }
                    }
                }
                if cd {
                    b.line(p, face, (0.105, 0.0), (0.105, 1.0), Stroke::new(1.0, wa(34.0)));
                }
                b.outline(p, face, edge);
                // light from above catches the top edge
                b.line(p, face, (0.0, 0.0), (1.0, 0.0), Stroke::new(1.0, wa(if vinyl { 30.0 } else { 90.0 })));
            }
            Face::Back => {
                b.fill(p, face, 0.0, 1.0, 0.0, 1.0, shell);
                match k.back {
                    Some(t) => b.image(p, face, t, back_art, gray),
                    None if k.gen_back > 0 => match gen_art::back_ground(k.gen_back, k.tint, k.cover) {
                        gen_art::BackGround::Fill(c) => b.fill(p, face, u0, u1, v0, v1, shade_col(c, light)),
                        gen_art::BackGround::Cover(t, c) => b.image(p, face, t, back_art, shade_col(c, light)),
                    },
                    None => b.fill(p, face, u0, u1, v0, v1, shade_col(paper_for(k.tint), light)),
                }
                if vinyl {
                    sleeve_wear(p, b, face, light, big);
                } else {
                    b.grad(p, face, (0.0, 1.0, 0.0, 0.4), [wa(14.0), wa(8.0), clear, clear]);
                    let cl = |u: f32| (u - glint).clamp(0.0, 1.0);
                    b.poly(p, face, &[(cl(0.3), 0.0), (cl(0.62), 0.0), (cl(0.45), 1.0), (cl(0.2), 1.0)], wa(7.0));
                    if cd && big {
                        // where the tray card folds round to its two spines
                        for u in [u0, u1] {
                            b.line(p, face, (u, 0.0), (u, 1.0), Stroke::new(1.0, ba(90.0)));
                        }
                    }
                }
                b.outline(p, face, edge);
                b.line(p, face, (0.0, 0.0), (1.0, 0.0), Stroke::new(1.0, wa(if vinyl { 26.0 } else { 70.0 })));
            }
            Face::Spine => {
                b.fill(p, face, 0.0, 1.0, 0.0, 1.0, if vinyl { card } else { shade_col(Color32::from_rgb(16, 16, 19), light) });
                let sa = spine_art;
                match k.spine {
                    Some(t) => b.image(p, face, t, sa, gray),
                    None if k.gen_spine > 0 => {
                        let Some(sl) = gen_art::spine_look(k.gen_spine, k.tint) else { continue };
                        let (v0, v1) = (sa.2, sa.3);
                        b.fill(p, face, sa.0, sa.1, v0, v1, shade_col(sl.paper, light));
                        for &(a, z, c) in &sl.bands {
                            b.fill(p, face, sa.0, sa.1, v0 + a * (v1 - v0), v0 + z * (v1 - v0), shade_col(c, light));
                        }
                        // laid out at the spine's own size, which turning doesn't change, and
                        // printed onto it: the print turns with the case instead of being
                        // drawn again at each width
                        if b.d >= 9.0 {
                            let (t0, t1) = (v0 + sl.text.0 * (v1 - v0), v0 + sl.text.1 * (v1 - v0));
                            face_text(p, b, face, ((sa.0 + sa.1) / 2.0, (t0 + t1) / 2.0), &k.label, (b.d * 0.55).min((b.d * 0.4).max(12.0)), shade_col(sl.ink, light), (t1 - t0) * b.h);
                        }
                    }
                    None => {
                        b.fill(p, face, sa.0, sa.1, sa.2, sa.3, shade_col(k.tint, light * 0.9));
                        if b.d >= 9.0 {
                            face_text(p, b, face, ((sa.0 + sa.1) / 2.0, 0.5), &k.label, (b.d * 0.62).min((b.d * 0.4).max(12.0)), shade_col(text_on(k.tint), light), 0.9 * b.h);
                        }
                    }
                }
                if vinyl {
                    // the folds along both long edges
                    for u in [0.0, 1.0] {
                        b.line(p, face, (u, 0.0), (u, 1.0), Stroke::new(1.0, wa(30.0)));
                    }
                } else if cd {
                    b.image(p, face, k.skin.spine_glass, (0.0, 1.0, 0.0, 1.0), gray);
                    continue;
                } else {
                    // clear plastic over the print: rounded ends, a shine down its length
                    for (a, z) in [(0.0, 0.028), (0.972, 1.0)] {
                        b.fill(p, face, 0.0, 1.0, a, z, wa(18.0));
                    }
                    b.grad(p, face, (0.0, 1.0, 0.0, 1.0), [clear, wa(16.0), wa(4.0), clear]);
                }
                b.outline(p, face, edge);
            }
            Face::Edge => {
                // across it from the front (u = 0) to the back
                if vinyl {
                    // the open side of the sleeve: the paper inner sleeve, the record's edge inside
                    b.fill(p, face, 0.0, 1.0, 0.0, 1.0, shade_col(card, 0.8));
                    b.fill(p, face, 0.2, 0.8, 0.008, 0.992, shade_col(Color32::from_rgb(214, 208, 194), light * 0.8));
                    b.fill(p, face, 0.34, 0.66, 0.015, 0.985, shade_col(Color32::from_rgb(10, 10, 12), light));
                } else if cd {
                    // the clear lid with the booklet's edge in it, then the black tray with the
                    // tray card's second spine
                    b.fill(p, face, 0.0, 0.36, 0.0, 1.0, shade_col(Color32::from_rgb(40, 41, 47), light));
                    b.fill(p, face, 0.14, 0.22, 0.02, 0.98, shade_col(Color32::from_rgb(200, 198, 190), light * 0.75));
                    b.fill(p, face, 0.36, 1.0, 0.0, 1.0, shade_col(Color32::from_rgb(14, 14, 17), light));
                    match k.spine {
                        Some(t) => b.image(p, face, t, (0.92, 0.44, 0.03, 0.97), gray),
                        None => b.fill(p, face, 0.44, 0.92, 0.03, 0.97, shade_col(k.tint, light * 0.75)),
                    }
                    b.fill(p, face, 0.36, 1.0, 0.0, 1.0, wa(8.0));
                    b.line(p, face, (0.36, 0.0), (0.36, 1.0), Stroke::new(1.0, wa(46.0)));
                } else {
                    // a cassette case's clear side, the seam where the lid closes
                    b.fill(p, face, 0.0, 1.0, 0.0, 1.0, shade_col(Color32::from_rgb(24, 25, 30), light));
                    b.fill(p, face, 0.08, 0.92, 0.04, 0.96, shade_col(Color32::from_rgb(34, 34, 38), light));
                    b.line(p, face, (0.5, 0.01), (0.5, 0.99), Stroke::new(1.0, wa(40.0)));
                    // the pivot the lid turns on
                    if b.face_width(face) > 8.0 {
                        p.circle_filled(b.pt(face, 0.3, 0.965), b.face_width(face) * 0.08, wa(40.0));
                    }
                }
                if !vinyl {
                    b.grad(p, face, (0.0, 1.0, 0.0, 1.0), [wa(14.0), clear, clear, wa(4.0)]);
                }
                b.outline(p, face, edge);
            }
            Face::Top => {
                // across it from the hinge side to the opening, down it from the back to the front
                if vinyl {
                    b.fill(p, face, 0.0, 1.0, 0.0, 1.0, shade_col(card, 0.85));
                } else if cd {
                    b.fill(p, face, 0.0, 1.0, 0.0, 0.64, shade_col(Color32::from_rgb(18, 18, 21), light));
                    b.fill(p, face, 0.0, 1.0, 0.64, 1.0, shade_col(Color32::from_rgb(56, 58, 65), light));
                    b.fill(p, face, 0.11, 0.97, 0.78, 0.86, shade_col(Color32::from_rgb(200, 198, 190), light * 0.7));
                    b.fill(p, face, 0.0, 0.105, 0.0, 1.0, wa(10.0));
                } else {
                    // through the clear top, the cassette inside and the J-card's flap in front
                    b.fill(p, face, 0.0, 1.0, 0.0, 1.0, shade_col(Color32::from_rgb(52, 53, 60), light));
                    b.fill(p, face, 0.07, 0.93, 0.22, 0.72, shade_col(Color32::from_rgb(30, 30, 34), light));
                    b.fill(p, face, 0.03, 0.97, 0.84, 0.94, shade_col(k.tint, light * 0.8));
                }
                b.line(p, face, (0.0, 1.0), (1.0, 1.0), Stroke::new(1.0, wa(if vinyl { 30.0 } else { 80.0 })));
                b.outline(p, face, edge);
            }
        }
    }
    // dust settled on it, or the shrink-wrap of one never played
    for (i, face) in [Face::Top, Face::Spine, Face::Edge, Face::Back, Face::Front].into_iter().enumerate() {
        if b.visible(face) && b.face_width(face) > 1.5 {
            aging_quad(p, b.corners(face), k.dust, k.wrap, k.seed ^ i as u64, glint, face == Face::Top);
        }
    }
}

/// Card that has been handled: darker toward the edges, the edges and corners rubbed pale.
fn sleeve_wear(p: &egui::Painter, b: &CaseBox, face: Face, light: f32, big: bool) {
    let dark = Color32::from_black_alpha(46);
    let clear = Color32::TRANSPARENT;
    let e = 0.09;
    b.grad(p, face, (0.0, 1.0, 0.0, e), [dark, dark, clear, clear]);
    b.grad(p, face, (0.0, 1.0, 1.0 - e, 1.0), [clear, clear, dark, dark]);
    b.grad(p, face, (0.0, e, 0.0, 1.0), [dark, clear, clear, dark]);
    b.grad(p, face, (1.0 - e, 1.0, 0.0, 1.0), [clear, dark, dark, clear]);
    // a soft sheen across the card
    let sheen = Color32::from_white_alpha((12.0 * light) as u8);
    b.grad(p, face, (0.0, 1.0, 0.0, 1.0), [sheen, clear, clear, clear]);
    if big {
        let rub = Stroke::new(1.5, Color32::from_white_alpha((26.0 * light) as u8));
        let i = 0.006;
        for ((a, c), (z, d)) in [((i, i), (1.0 - i, i)), ((i, 1.0 - i), (1.0 - i, 1.0 - i)), ((i, i), (i, 1.0 - i)), ((1.0 - i, i), (1.0 - i, 1.0 - i))] {
            b.line(p, face, (a, c), (z, d), rub);
        }
        // the corners wear most
        for (u, v) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            let (du, dv) = (if u > 0.5 { -0.035 } else { 0.035 }, if v > 0.5 { -0.035 } else { 0.035 });
            b.poly(p, face, &[(u, v), (u + du, v), (u, v + dv)], Color32::from_white_alpha((34.0 * light) as u8));
        }
    }
}
/// The front of a cassette's J-card made up from the album: its cover across the top, the
/// title and artist under it.
fn tape_card(p: &egui::Painter, b: &CaseBox, k: &Look, (u0, u1, v0, v1): Area, light: f32) {
    let face = Face::Front;
    b.fill(p, face, u0, u1, v0, v1, shade_col(k.tint, light));
    // the cover is square: as tall as the card is wide
    let sq = (u1 - u0) * b.w / b.h;
    let col = k.solid.map(|c| shade_col(c, light)).unwrap_or(Color32::from_gray((255.0 * light).min(255.0) as u8));
    b.cover(p, face, k.cover, (u0, u1, v0, v0 + sq), col);
    let w = b.face_width(face);
    if w > 30.0 {
        let fh = (b.pt(face, 0.5, 1.0) - b.pt(face, 0.5, 0.0)).length();
        let on = shade_col(text_on(k.tint), light);
        let rest = v1 - v0 - sq;
        let (name, artist) = k.label.split_once("  ·  ").map(|(a, n)| (n.to_string(), a.to_string())).unwrap_or((k.label.clone(), String::new()));
        let at = |v: f32| b.pt(face, (u0 + u1) / 2.0, v0 + sq + rest * v);
        let fit = |size: f32, s: &str| {
            let mut job = egui::text::LayoutJob::simple_singleline(s.to_string(), FontId::proportional(size), on);
            job.wrap = egui::text::TextWrapping::truncate_at_width(w * 0.85);
            p.layout_job(job)
        };
        for (v, size, s) in [(0.36, fh * 0.055, &name), (0.7, fh * 0.04, &artist)] {
            let g = fit(size.max(5.0), s);
            p.galley(at(v) - g.size() / 2.0, g, on);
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

pub(crate) fn text_on(bg: Color32) -> Color32 {
    let lum = 0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32;
    if lum > 150.0 { Color32::from_gray(25) } else { Color32::from_gray(240) }
}

/// How wide a spine stands next to a CD `h` tall, for a case `dm` mm thick. Spines are drawn
/// wider than life so their print can be read: a CD's by half again, a cassette's (already thick)
/// by a quarter, and a record sleeve's, a few millimetres, kept at least 15 points.
fn spine_w(h: f32, fmt: u8, dm: f32) -> f32 {
    let real = h * dm / 125.0;
    match fmt {
        TAPE => real * 1.25,
        VINYL => (h * 0.16 * dm / 10.4).max(15.0),
        _ => real * 1.55,
    }
}

/// A saved spine picture at its real proportions. Spines on the shelf are wider than real ones,
/// so rather than squash the print, a column near each of its long edges is stretched out to
/// the sides: spines are nearly always one plain colour across. `flat` lays it on its side, its
/// top to the left.
fn spine_picture(p: &egui::Painter, band: Rect, tex: TextureId, col: Color32, flat: bool) {
    const PRINT: f32 = 6.5 / 118.0; // width : height of a printed spine
    let (long, across) = if flat { (band.width(), band.height()) } else { (band.height(), band.width()) };
    let print = (long * PRINT).min(across);
    let pad = (across - print) / 2.0;
    for (a0, a1, u0, u1) in [(0.0, pad, 0.06, 0.06), (pad, pad + print, 0.0, 1.0), (pad + print, across, 0.94, 0.94)] {
        if a1 - a0 < 0.25 {
            continue;
        }
        let quad = if flat {
            // the picture's left edge lies along the bottom
            let (y0, y1) = (band.bottom() - a0, band.bottom() - a1);
            [(pos2(band.left(), y0), (u0, 0.0)), (pos2(band.right(), y0), (u0, 1.0)), (pos2(band.right(), y1), (u1, 1.0)), (pos2(band.left(), y1), (u1, 0.0))]
        } else {
            let (x0, x1) = (band.left() + a0, band.left() + a1);
            [(pos2(x0, band.top()), (u0, 0.0)), (pos2(x1, band.top()), (u1, 0.0)), (pos2(x1, band.bottom()), (u1, 1.0)), (pos2(x0, band.bottom()), (u0, 1.0))]
        };
        let mut mesh = egui::Mesh::with_texture(tex);
        for (pos, (u, v)) in quad {
            mesh.vertices.push(egui::epaint::Vertex { pos, uv: pos2(u, v), color: col });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        p.add(Shape::mesh(mesh));
    }
}

/// Spine text printed onto a case's spine face: laid out once at the spine's own size (its
/// depth across, its height along, which turning the case doesn't change) and each glyph's
/// corners then put where they fall on the face, so the print leans and narrows with the case
/// rather than being drawn upright again at whatever width the face has. Reads top to bottom.
fn face_text(p: &egui::Painter, b: &CaseBox, face: Face, (um, vm): (f32, f32), text: &str, size: f32, col: Color32, max_len: f32) {
    if b.face_width(face) < 1.0 {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_len.max(10.0));
    let g = p.layout_job(job);
    let (gw, gh) = (g.size().x, g.size().y);
    let shape = egui::epaint::ClippedShape::new(Rect::EVERYTHING, Shape::galley(Pos2::ZERO, g, col));
    for prim in p.ctx().tessellate(vec![shape], p.pixels_per_point()) {
        let egui::epaint::Primitive::Mesh(mut mesh) = prim.primitive else { continue };
        for vtx in &mut mesh.vertices {
            // along the text runs down the spine; the tops of the letters face its front (+u)
            let v = vm + (vtx.pos.x - gw / 2.0) / b.h;
            let u = um - (vtx.pos.y - gh / 2.0) / b.d;
            vtx.pos = b.pt(face, u, v);
        }
        p.add(Shape::mesh(mesh));
    }
}

/// Text turned to run up a spine (reads bottom to top would be EU style; this is top to bottom, US style).
pub(crate) fn spine_text(p: &egui::Painter, center: Pos2, text: &str, size: f32, col: Color32, max_len: f32) {
    spine_text_leaning(p, center, text, size, col, max_len, 0.0);
}

/// Spine text on a spine that leans by `lean` (clockwise, radians).
fn spine_text_leaning(p: &egui::Painter, center: Pos2, text: &str, size: f32, col: Color32, max_len: f32, lean: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_len.max(10.0));
    let g = p.layout_job(job);
    let sz = g.size();
    // turned a quarter clockwise (and the lean) about its top-left corner, which is put so that
    // the text's middle lands on `center`
    let a = FRAC_PI_2 + lean;
    let (s, c) = a.sin_cos();
    let half = vec2(sz.x / 2.0 * c - sz.y / 2.0 * s, sz.x / 2.0 * s + sz.y / 2.0 * c);
    p.add(egui::epaint::TextShape::new(center - half, g, col).with_angle(a));
}

/// A rect stood up and leaning: corners of `r` turned by `a` about `pivot`.
fn lean_pts(r: Rect, pivot: Pos2, a: f32) -> [Pos2; 4] {
    let (s, c) = a.sin_cos();
    let t = |q: Pos2| {
        let d = q - pivot;
        pivot + vec2(d.x * c - d.y * s, d.x * s + d.y * c)
    };
    [t(r.left_top()), t(r.right_top()), t(r.right_bottom()), t(r.left_bottom())]
}

/// What was clicked on the back of the open case.
#[derive(Default)]
struct BackAct {
    play: Option<usize>,
    play_all: bool,
    drag: Option<usize>,
    add_album: bool,
    art: bool,
    close: bool,
    take_out: bool,
    booklet: bool,
    /// between the back's picture and its song list
    switch: bool,
}

/// What was done to what came out of the case.
#[derive(Default)]
struct SceneAct {
    /// a song to play, by its place in the album
    play: Option<usize>,
    drag: Option<usize>,
    put_back: bool,
    booklet: bool,
    /// there is no booklet: to where one is added
    add_booklet: bool,
    sel: Option<usize>,
    /// a tape or record turned by hand, and by how much
    turn: Option<(usize, f32)>,
    let_go: Option<usize>,
}

fn fill_quad(p: &egui::Painter, pts: &[Pos2; 4], col: Color32) {
    let mut v = pts.to_vec();
    if area(&v) < 0.0 {
        v.reverse();
    }
    p.add(Shape::convex_polygon(v, col, Stroke::NONE));
}

/// A picture on a quad that `f` places on screen (`u` across, `v` down), cut into strips so
/// perspective stays close to right.
fn warp(p: &egui::Painter, tex: TextureId, f: &dyn Fn(f32, f32) -> Pos2, (u0, u1, v0, v1): Area, col: Color32, uv: Rect) {
    const N: usize = 10;
    let mut mesh = egui::Mesh::with_texture(tex);
    for k in 0..=N {
        let t = k as f32 / N as f32;
        let u = u0 + (u1 - u0) * t;
        let i = mesh.vertices.len() as u32;
        let tx = uv.left() + uv.width() * t;
        mesh.vertices.push(egui::epaint::Vertex { pos: f(u, v0), uv: pos2(tx, uv.top()), color: col });
        mesh.vertices.push(egui::epaint::Vertex { pos: f(u, v1), uv: pos2(tx, uv.bottom()), color: col });
        if k > 0 {
            mesh.indices.extend_from_slice(&[i - 2, i - 1, i, i - 1, i + 1, i]);
        }
    }
    p.add(Shape::mesh(mesh));
}

/// The open case's buttons, tucked into the bottom corners of the back picture: Play, Add and
/// Case art on the left, Close on the right. A dark backing keeps them readable on any picture.
/// When the back is too narrow for them all, the album's buttons fold into one "Album" menu, and
/// on a very narrow one the case's own buttons go in it too, so only Close stays out.
fn case_back_buttons(ui: &mut Ui, insert: Rect, ai: usize, fade: f32, note: Option<&str>, take_out: &str, booklet: bool, switch: Option<&str>, act: &mut BackAct) {
    const M: f32 = 12.0; // in from the corner
    const H: f32 = 30.0;
    const GAP: f32 = 16.0;
    let p = ui.painter().clone();
    let backing = |r: Rect| Shape::rect_filled(r.expand(4.0), H / 2.0 + 4.0, Color32::from_black_alpha((130.0 * fade) as u8));

    let sp = ui.spacing().item_spacing.x;
    let row = |names: &[&str]| names.iter().map(|n| pill_w(ui, n)).sum::<f32>() + sp * names.len().saturating_sub(1) as f32;
    let mut left = vec!["Play album", "Add to playlist", "Case art..."];
    left.extend(switch);
    let mut right = vec!["Close", take_out];
    if booklet {
        right.push("Booklet");
    }
    let avail = insert.width() - 2.0 * M;
    let menu_w = pill_w(ui, "Album      ");
    // 0: every button shown, 1: the album's in a menu, 2: the case's too
    let fold = if row(&left) + GAP + row(&right) <= avail {
        0
    } else if menu_w + GAP + row(&right) <= avail {
        1
    } else {
        2
    };

    let left_r = Rect::from_min_size(pos2(insert.left() + M, insert.bottom() - M - H), vec2(avail, H));
    let behind_left = p.add(Shape::Noop);
    let mut c = ui.new_child(egui::UiBuilder::new().id_salt(("back_btns", ai)).max_rect(left_r).layout(egui::Layout::left_to_right(egui::Align::Center)));
    c.set_opacity(fade);
    if fold == 0 {
        if glass_button(&mut c, "Play album", true).clicked() {
            act.play_all = true;
        }
        if glass_button(&mut c, "Add to playlist", false).clicked() {
            act.add_album = true;
        }
        if glass_button(&mut c, "Case art...", false).on_hover_text("Front, spine and back pictures for this case, and where its songs are printed").clicked() {
            act.art = true;
        }
        if let Some(s) = switch {
            if glass_button(&mut c, s, false).on_hover_text("Switch between the back's picture and its song list, with how often each song was played").clicked() {
                act.switch = true;
            }
        }
    } else {
        let m = glass_menu(&mut c, "Album", false).on_hover_text("Play, add to the playlist, case art");
        egui::Popup::menu(&m).show(|ui| {
            ui.set_min_width(170.0);
            if ui.button("Play album").clicked() {
                act.play_all = true;
                ui.close();
            }
            if ui.button("Add to playlist").clicked() {
                act.add_album = true;
                ui.close();
            }
            if ui.button("Case art...").clicked() {
                act.art = true;
                ui.close();
            }
            if let Some(s) = switch {
                if ui.button(s).clicked() {
                    act.switch = true;
                    ui.close();
                }
            }
            if fold == 2 {
                ui.separator();
                if ui.button(take_out).clicked() {
                    act.take_out = true;
                    ui.close();
                }
                if booklet && ui.button("Booklet").clicked() {
                    act.booklet = true;
                    ui.close();
                }
            }
        });
    }
    let used = c.min_rect();
    p.set(behind_left, backing(used));
    if let Some(n) = note {
        let g = p.layout_no_wrap(n.to_string(), theme::font(12.5), Color32::from_gray(225).gamma_multiply(fade));
        let at = pos2(used.left() + 2.0, used.top() - 12.0 - g.size().y);
        p.rect_filled(Rect::from_min_size(at, g.size()).expand2(vec2(8.0, 4.0)), 8.0, Color32::from_black_alpha((150.0 * fade) as u8));
        p.galley(at, g, Color32::WHITE);
    }

    let right_r = Rect::from_min_max(pos2(insert.left() + M, insert.bottom() - M - H), pos2(insert.right() - M, insert.bottom() - M));
    let behind_right = p.add(Shape::Noop);
    let mut c = ui.new_child(egui::UiBuilder::new().id_salt(("back_close", ai)).max_rect(right_r).layout(egui::Layout::right_to_left(egui::Align::Center)));
    c.set_opacity(fade);
    if glass_button(&mut c, "Close", false).on_hover_text("Esc").clicked() {
        act.close = true;
    }
    if fold < 2 {
        if glass_button(&mut c, take_out, false).on_hover_text("Open it up and take out what's inside").clicked() {
            act.take_out = true;
        }
        if booklet && glass_button(&mut c, "Booklet", false).clicked() {
            act.booklet = true;
        }
    }
    p.set(behind_right, backing(c.min_rect()));
}

/// Whether the buttons of a case's back go under it: only when the back is too narrow even for
/// the folded "Album" menu and Close.
fn buttons_under(insert: Rect, _room: Rect) -> (bool, bool) {
    (insert.width() < 150.0, false)
}
// ------------------------------------------------------------------ shelf layout

enum Slot {
    /// the name of a format's shelves, over the first of them
    Header(String),
    Divider(String),
    Album(usize),
    /// records standing face out at the back of the shelf, one in front of another
    Bin(Vec<usize>),
}

struct Placed {
    slot: Slot,
    rect: Rect, // relative to the content origin
    /// a cassette leaning on what stands left of it (radians, anticlockwise)
    lean: f32,
}

struct Flow {
    items: Vec<Placed>,
    /// top of each shelf plank
    shelves: Vec<f32>,
    height: f32,
}

/// One thing to stand on a shelf: its size, how far it moves the next one along (a record bin
/// stands behind what comes after it), and whether it would like to lean.
struct Stand {
    slot: Slot,
    size: Vec2,
    advance: f32,
    lean: f32,
}

/// Room above the tallest thing on a shelf, for divider tabs, lifted cases, and the records
/// standing behind the one at the front of a bin.
fn shelf_head(base_h: f32, bins: bool) -> f32 {
    base_h * 0.2 + if bins { 64.0 } else { 0.0 }
}

/// Lay albums, bins and letter dividers out left to right, wrapping onto new shelves; each
/// shelf as high as the tallest thing on it.
fn flow(stands: Vec<Stand>, width: f32, base_h: f32, plank: f32, group_rows: bool) -> Flow {
    let pad = 22.0;
    let right = (width - pad).max(pad + 200.0);
    let mut rows: Vec<Vec<(Stand, f32)>> = vec![vec![]];
    let mut x = pad;
    let n = stands.len();
    let advances: Vec<f32> = stands.iter().map(|s| s.advance).collect();
    let widths: Vec<f32> = stands.iter().map(|s| s.size.x).collect();
    for (i, s) in stands.into_iter().enumerate() {
        let div = matches!(s.slot, Slot::Divider(_));
        if matches!(s.slot, Slot::Header(_)) && x > pad {
            rows.push(vec![]);
            x = pad;
        }
        // a divider never ends a shelf on its own
        let need = if div && i + 1 < n { advances[i] + widths[i + 1] } else { widths[i] };
        if x > pad && (x + need > right || (group_rows && div)) {
            rows.push(vec![]);
            x = pad;
        }
        rows.last_mut().unwrap().push((s, x));
        x += advances[i];
    }
    let mut items = vec![];
    let mut shelves = vec![];
    let mut top = 0.0;
    for row in rows.into_iter().filter(|r| !r.is_empty()) {
        let tall = row.iter().map(|(s, _)| s.size.y).fold(base_h, f32::max);
        let bins = row.iter().any(|(s, _)| matches!(s.slot, Slot::Bin(_)));
        let header = row.iter().any(|(s, _)| matches!(s.slot, Slot::Header(_)));
        let head = if header { 34.0 } else { 0.0 };
        let bottom = top + head + shelf_head(base_h, bins) + tall + 14.0;
        for (k, (s, x)) in row.into_iter().enumerate() {
            if matches!(s.slot, Slot::Header(_)) {
                items.push(Placed { slot: s.slot, rect: Rect::from_min_size(pos2(x, top + 8.0), vec2(right - x, 22.0)), lean: 0.0 });
                continue;
            }
            // nothing to lean on at the start of a shelf
            let lean = if k == 0 { 0.0 } else { s.lean };
            items.push(Placed { slot: s.slot, rect: Rect::from_min_max(pos2(x, bottom - s.size.y), pos2(x + s.size.x, bottom)), lean });
        }
        shelves.push(bottom);
        top = bottom + plank + 12.0;
    }
    Flow { items, shelves, height: top + pad }
}

/// Cases lying flat, spine out, in piles: each group's piles side by side, its name on the
/// shelf edge under them as a `Divider` whose rect is that label. A pile holds one format, and
/// is as wide as its longest case.
fn stacks(groups: Vec<(String, Vec<Vec<usize>>)>, width: f32, size: &dyn Fn(usize) -> Vec2, plank: f32) -> Flow {
    let pad = 22.0;
    let (col_gap, group_gap) = (8.0, 34.0);
    let head = 34.0; // room above the piles for a pulled-out case
    let right = width - pad;
    let pile_w = |pile: &[usize]| pile.iter().map(|&a| size(a).x).fold(0.0, f32::max);
    // share the piles out over the shelves, left to right
    let mut rows: Vec<Vec<(f32, Vec<usize>, usize)>> = vec![vec![]];
    let mut x = pad;
    for (gi, (_, piles)) in groups.iter().enumerate() {
        let total = piles.iter().map(|p| pile_w(p) + col_gap).sum::<f32>() - col_gap;
        // a group that would fit on a fresh shelf is not split across two
        if x > pad && x + total > right && total <= right - pad {
            rows.push(vec![]);
            x = pad;
        }
        for pile in piles {
            let w = pile_w(pile);
            if x > pad && x + w > right {
                rows.push(vec![]);
                x = pad;
            }
            rows.last_mut().unwrap().push((x, pile.clone(), gi));
            x += w + col_gap;
        }
        x += group_gap - col_gap;
    }
    // then stack each shelf only as high as its tallest pile
    let mut items = vec![];
    let mut shelves = vec![];
    let mut seen = HashSet::new();
    let mut top = 0.0;
    for row in rows.into_iter().filter(|r| !r.is_empty()) {
        let tallest = row.iter().map(|(_, p, _)| p.iter().map(|&a| size(a).y).sum::<f32>()).fold(0.0, f32::max);
        let floor = top + head + tallest;
        let mut spans: Vec<(usize, f32, f32)> = vec![];
        for (x, pile, gi) in &row {
            let w = pile_w(pile);
            // the first album lies on top of the pile
            let mut y = floor;
            for &ai in pile.iter().rev() {
                let s = size(ai);
                y -= s.y;
                // piles are never quite straight
                let jitter = ((ai.wrapping_mul(2654435761) >> 7) % 7) as f32 - 3.0;
                items.push(Placed { slot: Slot::Album(ai), rect: Rect::from_min_size(pos2(x + (w - s.x) / 2.0 + jitter, y), s), lean: 0.0 });
            }
            match spans.last_mut() {
                Some(sp) if sp.0 == *gi => sp.2 = x + w,
                _ => spans.push((*gi, *x, x + w)),
            }
        }
        for (gi, x0, x1) in spans {
            let label = &groups[gi].0;
            if label.is_empty() {
                continue;
            }
            let tag = if seen.insert(gi) { label.clone() } else { format!("{label} (cont.)") };
            items.push(Placed { slot: Slot::Divider(tag), rect: Rect::from_min_size(pos2(x0, floor + 3.0), vec2(x1 - x0, plank - 4.0)), lean: 0.0 });
        }
        shelves.push(floor);
        top = floor + plank + 30.0;
    }
    Flow { items, shelves, height: top + pad }
}

/// Where a format's shelves come in the library: CDs, cassettes, records.
fn format_rank(fmt: u8) -> u8 {
    match fmt {
        TAPE => 1,
        VINYL => 2,
        _ => 0,
    }
}

/// What the shelves of each format are headed with.
const FORMAT_SHELVES: [&str; 3] = ["CDs", "Cassettes", "Records"];

/// Rounding of the box the shelves sit in.
const WALL_R: f32 = 14.0;

fn paint_wall(p: &egui::Painter, r: Rect) {
    let fill = match theme::id() {
        theme::AERO => Color32::from_rgba_unmultiplied(8, 50, 96, 190),
        theme::PIXEL => Color32::from_rgb(20, 18, 38),
        theme::MIDNIGHT => Color32::from_rgb(10, 10, 11),
        _ => Color32::from_rgba_unmultiplied(20, 16, 14, 215),
    };
    p.rect_filled(r, WALL_R, fill);
    if theme::id() != theme::GLASS {
        return; // boards are for the wooden shelves
    }
    // faint vertical boards, kept clear of the rounded corners
    let mut x = r.left() + 120.0;
    let mut i = 1;
    while x < r.right() - WALL_R {
        p.line_segment([pos2(x, r.top() + 1.0), pos2(x, r.bottom() - 1.0)], Stroke::new(1.0, Color32::from_black_alpha(if i % 2 == 0 { 50 } else { 30 })));
        x += 120.0 + (i % 3) as f32 * 17.0;
        i += 1;
    }
}

fn paint_plank(p: &egui::Painter, left: f32, right: f32, top: f32, h: f32) {
    // the shadow it throws on the wall
    p.rect_filled(Rect::from_min_max(pos2(left, top + h), pos2(right, top + h + 12.0)), 0.0, Color32::from_black_alpha(55));
    // top surface, then the front edge
    // wood, glass, bricks or plain metal, as the look asks for
    let c = Color32::from_rgb;
    let [upper, face, lip, under] = match theme::id() {
        theme::AERO => [c(150, 212, 240), c(58, 146, 206), c(222, 244, 255), c(20, 84, 144)],
        theme::PIXEL => [c(124, 116, 190), c(84, 74, 150), c(170, 164, 226), c(44, 38, 88)],
        theme::MIDNIGHT => [c(44, 44, 48), c(30, 30, 33), c(66, 66, 72), c(18, 18, 20)],
        _ => [c(92, 66, 46), c(74, 52, 36), c(120, 90, 64), c(48, 33, 23)],
    };
    p.rect_filled(Rect::from_min_max(pos2(left, top - 5.0), pos2(right, top)), 0.0, upper);
    let front = Rect::from_min_max(pos2(left, top), pos2(right, top + h));
    let mut mesh = egui::Mesh::default();
    mesh.add_colored_rect(front, face);
    p.add(Shape::mesh(mesh));
    p.rect_filled(Rect::from_min_max(front.min, pos2(right, top + 2.0)), 0.0, lip);
    if theme::aero() {
        theme::shine(p, front, 0.0, 0.7);
    }
    p.rect_filled(Rect::from_min_max(pos2(left, top + h - 2.0), front.max), 0.0, under);
}

/// A card standing between the cases, with the letter on a tab that sticks up above them.
fn paint_divider(p: &egui::Painter, r: Rect, label: &str, col: Color32) {
    let galley = p.layout_no_wrap(label.to_string(), theme::font(14.0), text_on(col));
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
        let want = (self.cfg.lib_sort, self.cfg.lib_desc, self.cfg.lib_format, self.cfg.lib_mix);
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
            self.lib.sorted_as = (u8::MAX, false, 0, false);
            self.lib.open = None;
        }
        if let Some(spin) = self.lib.dev_turn.take().filter(|_| !self.albums.is_empty()) {
            let mut o = Open::new(0, Rect::from_center_size(pos2(300.0, 300.0), Vec2::splat(120.0)), 0.0);
            o.spin = spin;
            o.goal = spin;
            // held, so it stays turned rather than settling flat
            o.held = true;
            self.lib.open = Some(o);
            self.lib.drag = None;
        }
        if self.lib.sorted_as != want || self.lib.found_as != self.lib.find {
            self.lib.sorted_as = want;
            self.lib.found_as = self.lib.find.clone();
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
            if want.2 > 0 {
                // only one format
                order.retain(|&a| self.fmt_of(a) == want.2 - 1);
            } else if !want.3 {
                // CDs, then cassettes, then records, each in the order asked for
                order.sort_by_key(|&a| format_rank(self.fmt_of(a)));
            }
            let find = self.lib.find.to_lowercase();
            let words: Vec<&str> = find.split_whitespace().collect();
            if !words.is_empty() {
                order.retain(|&a| {
                    let a = &self.albums[a];
                    let mut all = format!("{} {}", a.name, a.artist);
                    for &t in &a.tracks {
                        let t = &self.tracks[t];
                        all += &format!(" {} {}", t.title, t.artist);
                    }
                    let all = all.to_lowercase();
                    words.iter().all(|w| all.contains(w))
                });
            }
            self.lib.order = order;
        }
        if self.cfg.playlists.is_empty() {
            self.cfg.playlists.push(Playlist { name: "Playlist 1".into(), tracks: vec![] });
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

    /// What stands on the shelves, in order: dividers, cases, and records gathered into bins.
    /// `spines`: standing spine out, otherwise facing out. `h` is the height of a CD here;
    /// everything is sized from it at its real proportions.
    fn stands(&self, spines: bool, h: f32, gap: f32, max_rec: f32) -> Vec<Stand> {
        const TAPE_LEAN: f32 = 0.13;
        // all together as they come, records in bins behind the CDs; or each format on shelves of its own
        let mixed = self.cfg.lib_mix && self.cfg.lib_format == 0;
        let counts = [CD, TAPE, VINYL].map(|f| self.lib.order.iter().filter(|&&a| self.fmt_of(a) == f).count());
        let several = counts.iter().filter(|&&c| c > 0).count() > 1;
        let mut out: Vec<(Stand, bool)> = vec![];
        let mut last: Option<String> = None;
        let mut last_fmt: Option<u8> = None;
        let rec_full = (h * media::height_mm(VINYL) / 125.0).min(max_rec);
        // mixed in behind spines, records stand further back and look smaller
        let rec = if mixed && spines { rec_full * 0.72 } else { rec_full };
        for &ai in &self.lib.order {
            let fmt = self.fmt_of(ai);
            if !mixed && several && last_fmt != Some(fmt) {
                let k = format_rank(fmt) as usize;
                let label = format!("{}  ·  {}", FORMAT_SHELVES[k], counts[k]);
                out.push((Stand { slot: Slot::Header(label), size: Vec2::ZERO, advance: 0.0, lean: 0.0 }, false));
                // each format's shelves go through the letters again
                last = None;
            }
            last_fmt = Some(fmt);
            let g = self.group_of(ai);
            if !g.is_empty() && last.as_ref() != Some(&g) {
                let w = if spines { 26.0 } else { 24.0 };
                out.push((Stand { slot: Slot::Divider(g.clone()), size: vec2(w, h * 1.1), advance: w + gap, lean: 0.0 }, false));
            }
            last = Some(g);
            if fmt == VINYL && (mixed || !spines) {
                // records stand in bins, flipped through with the wheel; mixed in, a bin stands
                // at the back with the next case in front of half of it
                if let Some((Stand { slot: Slot::Bin(v), .. }, _)) = out.last_mut() {
                    v.push(ai);
                } else {
                    let advance = if mixed { rec * 0.5 } else { rec + 56.0 + gap };
                    out.push((Stand { slot: Slot::Bin(vec![ai]), size: vec2(rec, rec), advance, lean: 0.0 }, false));
                }
                continue;
            }
            let (wm, hm, dm) = media::dims(fmt, self.records_of(ai));
            let th = (h * hm / 125.0).min(max_rec);
            let s = if spines {
                let w = spine_w(h, fmt, dm);
                if fmt == TAPE {
                    let width = w * TAPE_LEAN.cos() + th * TAPE_LEAN.sin();
                    Stand { slot: Slot::Album(ai), size: vec2(width, th), advance: width + gap, lean: TAPE_LEAN }
                } else {
                    Stand { slot: Slot::Album(ai), size: vec2(w, th), advance: w + gap.min(1.5), lean: 0.0 }
                }
            } else {
                let w = th * wm / hm;
                Stand { slot: Slot::Album(ai), size: vec2(w, th), advance: w + gap, lean: 0.0 }
            };
            out.push((s, fmt == TAPE));
        }
        // cassettes next to each other hold each other up: only the last of a run leans
        for i in 0..out.len() {
            if out[i].1 && out[i].0.lean > 0.0 && out.get(i + 1).is_some_and(|n| n.1) {
                let s = &mut out[i].0;
                let w = spine_w(h, TAPE, 17.0);
                s.size.x = w;
                s.advance = w + gap;
                s.lean = 0.0;
            }
        }
        out.into_iter().map(|(s, _)| s).collect()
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

    /// An album shown at `at` on screen: its cover is wanted, before those lower down or further right.
    fn request_cover(&mut self, ai: usize, at: Pos2) {
        let key = self.albums[ai].key.clone();
        // a shelf's albums count as one row even if they stand a little higher or lower
        let rank = (at.y / 40.0).floor() * 100_000.0 + at.x;
        let r = self.lib.rank.entry(key.clone()).or_insert(rank);
        *r = r.min(rank);
        self.lib.visible.insert(key);
        self.want_cover(ai);
    }

    /// Has an album's cover loaded, wherever the album is.
    pub(super) fn want_cover(&mut self, ai: usize) {
        let key = self.albums[ai].key.clone();
        if self.covers.contains_key(&key) {
            return;
        }
        let paths = self.albums[ai].tracks.iter().take(3).map(|&t| self.tracks[t].path.clone()).collect();
        self.cover_center.store(usize::MAX, Ordering::Relaxed);
        self.covers.insert(key.clone(), Cover::Pending);
        let _ = self.cover_tx.send(CoverRequest { album: ai, key, paths, always: false });
    }

    /// The colour Vibes makes up a case's spine and back in: from its front and back pictures.
    pub(super) fn case_tint(&self, ai: usize) -> Color32 {
        self.case_tints.get(&self.albums[ai].key).copied().unwrap_or_else(|| self.album_tint(ai))
    }

    pub(super) fn album_tint(&self, ai: usize) -> Color32 {
        let key = &self.albums[ai].key;
        self.tints.get(key).copied().unwrap_or_else(|| placeholder_color(key))
    }

    pub(super) fn cover_of(&self, ai: usize) -> (TextureId, Option<Color32>) {
        match self.tex_for(ai) {
            Some(t) => (t, None),
            None => (self.white.id(), Some(placeholder_color(&self.albums[ai].key))),
        }
    }

    fn look(&mut self, ctx: &egui::Context, ai: usize) -> Look {
        let (cover, solid) = self.cover_of(ai);
        let [gen_back, gen_spine] = self.cfg.case_gen.get(&self.albums[ai].key).copied().unwrap_or([0, 0]);
        let (dust, wrap) = self.age_of(ai);
        let seed = seed_of(&self.albums[ai].key);
        let a = &self.albums[ai];
        let label = format!("{}  ·  {}", a.artist, a.name);
        Look {
            fmt: self.fmt_of(ai),
            records: self.records_of(ai),
            cover,
            solid,
            front: self.case_art(ctx, ai, ART_FRONT),
            spine: self.case_art(ctx, ai, ART_SPINE),
            back: self.case_art(ctx, ai, ART_BACK),
            tint: self.case_tint(ai),
            label,
            gen_back,
            gen_spine,
            skin: case_skin::skin(ctx),
            dust,
            wrap,
            seed,
        }
    }

    fn album_menu_act(&mut self, ctx: &egui::Context, ai: usize, act: MenuAct, r: Rect, phi: f32) {
        match act {
            MenuAct::Open => self.open_case(ai, r, phi),
            MenuAct::Play => self.play_whole(ai),
            MenuAct::AddToSetlist => {
                let paths = self.album_paths(ai);
                self.setlist_insert(paths, None);
                self.cfg.setlist_open = true;
            }
            MenuAct::Art => self.open_art_editor(ctx, ai),
            MenuAct::Format(f) => self.set_format(ai, f),
            MenuAct::Analyse => {
                let paths = self.album_paths(ai);
                self.analyse(ctx, paths);
            }
            MenuAct::Lookup => self.open_lookup(ctx, ai),
            MenuAct::UndoLookup => self.undo_lookup(ai),
            MenuAct::SendToIpod => self.send_album_to_ipod(ai),
        }
    }

    fn open_case(&mut self, ai: usize, from: Rect, phi0: f32) {
        if self.lib.open.is_none() {
            self.lib.open = Some(Open::new(ai, from, phi0));
        }
    }

    /// What is being done in the background, one line each, for the spinner by the album count.
    fn busy_lines(&self) -> Vec<String> {
        let name = |k: &str| self.albums.iter().find(|a| a.key == k).map(|a| a.name.clone()).unwrap_or_default();
        let mut out = vec![];
        if self.scan.is_some() {
            out.push("Looking through your music folders for new and changed songs".to_string());
        }
        out.extend(self.lookup_busy_line());
        if let Some((k, _)) = &self.lib.ocr {
            let more = match self.lib.ocr_queue.len() {
                0 => String::new(),
                n => format!(" ({n} more waiting)"),
            };
            out.push(format!("Reading the song names on the back of {}{more}", name(k)));
        }
        if let Some((k, _)) = &self.lib.spine_check {
            let more = match self.lib.spine_queue.len() {
                0 => String::new(),
                n => format!(" ({n} more waiting)"),
            };
            out.push(format!("Checking which way up the spine of {} reads{more}", name(k)));
        }
        out.extend(self.check_busy_line());
        out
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
            self.mix(&mut q);
            first = 0;
        }
        // the playlist is what plays, in its own order or mixed by its own button
        self.cfg.shuffle = 0;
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
        self.lib.rank.clear();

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
            _ if self.mixes.is_some() => self.mixes_view(&mut child, ctx, content),
            _ if self.lib.explorer.is_some() => self.explorer_view(&mut child, ctx, content),
            2 => self.shelf_view(&mut child, ctx, content, 2),
            1 => self.shelf_view(&mut child, ctx, content, 1),
            _ => self.shelf_view(&mut child, ctx, content, 0),
        }
        ui.painter().rect_stroke(content, 14.0, theme::edge(), egui::StrokeKind::Inside);
        if self.lib.order.is_empty() && !self.lib.find.is_empty() && self.lib.explorer.is_none() && self.mixes.is_none() {
            ui.painter().text(content.center(), Align2::CENTER_CENTER, "No albums found", theme::font(16.0), dim());
        }

        if sw > 1.0 {
            let mut pu = ui.new_child(egui::UiBuilder::new().id_salt("setlist").max_rect(panel));
            pu.set_clip_rect(panel);
            self.setlist_panel(&mut pu, ctx, panel);
        }

        self.open_case_overlay(ui, ctx, content);
        self.drag_ghost(ctx, if sw > 1.0 { Some(panel) } else { None });

        self.art_editor_window(ctx);
        self.booklet_window(ctx);

        // the covers loader takes those in sight first: top to bottom, left to right
        if let Ok(mut r) = self.cover_rank.lock() {
            *r = std::mem::take(&mut self.lib.rank);
        }
        // keep at most a few hundred covers decoded
        if self.covers.len() > 260 {
            let keep = std::mem::take(&mut self.lib.visible);
            self.covers.retain(|k, c| keep.contains(k) || matches!(c, Cover::Pending));
            self.lib.visible = keep;
        }
    }

    /// The library's top bar. It stays one row: the look and what is shown are buttons that step
    /// through their choices, the sorting is one menu, and when the window is too narrow for all
    /// of them they fold into one "View" menu.
    fn library_header(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let names = ["All", "CDs", "Cassettes", "Records"];
        let exploring = self.lib.explorer.is_some();
        let look_l = format!("Look: {}", MODES[self.cfg.lib_mode.min(2) as usize]);
        let sort_l = format!("Sort: {}", SORTS[self.cfg.lib_sort as usize]);
        let show_l = format!("Show: {}", names[self.cfg.lib_format.min(3) as usize]);
        let update = self.updater.available().map(String::from);
        let found = self.albums.iter().filter(|a| self.cfg.meta_found.contains_key(&a.key)).count();
        let n = self.cfg.playlists.get(self.cfg.playlist).map(|p| p.tracks.len()).unwrap_or(0);
        let list_l = if n > 0 { format!("Playlist ({n})") } else { "Playlist".into() };

        // what each part takes
        let sp = ui.spacing().item_spacing.x;
        let w = |ui: &Ui, s: &[&str]| s.iter().map(|x| pill_w(ui, x) + sp).sum::<f32>();
        let mut right: Vec<String> = vec![list_l.clone()];
        right.extend(update.as_ref().map(|v| format!("Update {v}")));
        if found > 0 {
            right.push(format!("Found online ({found})"));
        }
        let right_w = w(ui, &right.iter().map(String::as_str).collect::<Vec<_>>());
        let title_w = ui.painter().layout_no_wrap("Library".into(), theme::font(18.0), Color32::WHITE).size().x + sp + 8.0;
        let start_w = 34.0 + sp + title_w;
        let view_w = w(ui, &[&look_l, &format!("{sort_l}      "), &show_l]) + 8.0;
        let menu_w = pill_w(ui, "View      ") + sp + 8.0;
        let explore_w = pill_w(ui, "Explorer") + pill_w(ui, "Playlists") + sp * 2.0;
        // the search box takes what is left, and at least this
        let find_w = if exploring { 0.0 } else { 130.0 };
        let room = ui.available_width() - right_w - 12.0 - find_w;
        // 0: all out, 1: look, sort and show in one menu, 2: no title either
        let fold = if start_w + view_w + explore_w <= room {
            0
        } else if start_w + menu_w + explore_w <= room {
            1
        } else {
            2
        };

        ui.horizontal(|ui| {
            if icon_button(ui, Icon::ViewFlow, false, false).on_hover_text("Back to the player (L)").clicked() {
                let v = self.cfg.last_full;
                self.set_view(ctx, v);
            }
            if fold < 2 {
                ui.label(egui::RichText::new("Library").size(theme::ts(18.0)).strong().color(Color32::WHITE));
                ui.add_space(8.0);
            }
            if fold == 0 {
                // a click steps to the next look, a right-click back
                let look = glass_button(ui, &look_l, false).on_hover_text("Shelf, spines or stacks: click for the next, right-click for the one before");
                if look.clicked() || look.secondary_clicked() {
                    // out of the explorer it goes back to the look it left
                    if !exploring {
                        let step = if look.clicked() { 1 } else { 2 };
                        self.cfg.lib_mode = (self.cfg.lib_mode.min(2) + step) % 3;
                    }
                    self.lib.open = None;
                    self.lib.explorer = None;
                    self.mixes = None;
                }
                let sort = glass_menu(ui, &sort_l, false).on_hover_text("How the albums are ordered");
                egui::Popup::menu(&sort).show(|ui| {
                    ui.set_min_width(230.0);
                    self.sort_choices(ui);
                });
                let show = glass_button(ui, &show_l, self.cfg.lib_format > 0).on_hover_text("All, CDs, cassettes or records: click for the next, right-click for the one before");
                if show.clicked() || show.secondary_clicked() {
                    let step = if show.clicked() { 1 } else { 3 };
                    self.cfg.lib_format = (self.cfg.lib_format.min(3) + step) % 4;
                    self.lib.open = None;
                    self.lib.explorer = None;
                    self.mixes = None;
                }
                ui.add_space(8.0);
            } else {
                let m = glass_menu(ui, "View", self.cfg.lib_format > 0).on_hover_text("How the albums are shown and sorted");
                egui::Popup::menu(&m).show(|ui| {
                    ui.set_min_width(230.0);
                    ui.label(egui::RichText::new("Look").small().color(dim()));
                    for (i, md) in MODES.iter().enumerate() {
                        if ui.selectable_label(!exploring && self.cfg.lib_mode == i as u8, *md).clicked() {
                            self.cfg.lib_mode = i as u8;
                            self.lib.open = None;
                            self.lib.explorer = None;
                        }
                    }
                    ui.separator();
                    self.sort_choices(ui);
                    ui.separator();
                    ui.label(egui::RichText::new("Show").small().color(dim()));
                    self.show_choices(ui);
                });
                ui.add_space(8.0);
            }
            if glass_button(ui, "Explorer", exploring).on_hover_text("The library's folders and files, and tidying them up").clicked() {
                self.mixes = None;
                self.toggle_explorer();
            }
            if glass_button(ui, "Playlists", self.mixes.is_some()).on_hover_text("Mixes made for you, and your own playlists").clicked() {
                self.toggle_mixes();
            }
            if !exploring && self.mixes.is_none() {
                let w = (ui.available_width() - right_w - 12.0).min(210.0);
                if w > 90.0 {
                    self.library_search(ui, w);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // same place as in the player: the right-most button
                let gear = icon_button(ui, Icon::Gear, false, false).on_hover_text("Options");
                self.gear_menu(&gear, ctx);
                ui.add_space(4.0);
                if let Some(v) = &update {
                    if glass_button(ui, &format!("Update {v}"), true).on_hover_text("A newer Vibes is out: download it and restart").clicked() {
                        self.updater.install(ctx);
                    }
                }
                if found > 0 && glass_button(ui, &format!("Found online ({found})"), false).on_hover_text("Details found for albums that were missing some: see them all, and use them").clicked() {
                    self.lookup.list = true;
                }
                let busy = self.busy_lines();
                if !busy.is_empty() {
                    ui.spinner().on_hover_text(busy.join("\n"));
                }
                if glass_button(ui, &list_l, self.cfg.setlist_open).on_hover_text("Show / hide the playlist").clicked() {
                    self.cfg.setlist_open = !self.cfg.setlist_open;
                }
                let shown = if self.lib.order.len() != self.albums.len() { format!("{} of {} albums", self.lib.order.len(), self.albums.len()) } else { format!("{} albums", self.albums.len()) };
                // left out when the window is too narrow for it next to the buttons
                let tw = ui.painter().layout_no_wrap(shown.clone(), egui::TextStyle::Body.resolve(ui.style()), dim()).size().x;
                if ui.available_width() > tw + 12.0 {
                    ui.label(egui::RichText::new(shown).color(dim()));
                }
            });
        });
    }

    /// Leaves only the albums on the shelves that have what is typed in their name, their artist
    /// or one of their songs.
    fn library_search(&mut self, ui: &mut Ui, width: f32) {
        let ctx = ui.ctx().clone();
        let id = egui::Id::new("lib_search");
        let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
        let focused = ctx.memory(|m| m.has_focus(id));
        let t = ctx.animate_bool_with_time(id.with("glow"), focused, 0.14);
        theme::well(ui.painter(), rect, 14.0, t);
        search::looking_glass(ui.painter(), pos2(rect.left() + 14.0, rect.center().y - 1.0), Color32::from_gray(180));
        let was = self.lib.find.clone();
        let has = !was.is_empty();
        // Esc empties it first; an open case or a dialog has it before that
        if has && self.lib.open.is_none() && ctx.memory(|m| m.top_modal_layer().is_none()) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            self.lib.find.clear();
        }
        let field = Rect::from_min_max(pos2(rect.left() + 25.0, rect.top() + 4.0), pos2(rect.right() - if has { 24.0 } else { 8.0 }, rect.bottom() - 4.0));
        ui.new_child(egui::UiBuilder::new().max_rect(field)).add(
            egui::TextEdit::singleline(&mut self.lib.find).id(id).hint_text("Search").frame(egui::Frame::NONE).margin(egui::Margin::ZERO).align(egui::Align2::LEFT_CENTER).desired_width(field.width()),
        );
        if has && search::clear_cross(ui, pos2(rect.right() - 14.0, rect.center().y), id.with("clear")) {
            self.lib.find.clear();
        }
        if self.lib.find != was {
            self.lib.open = None;
            self.lib_prepare();
        }
    }

    /// Into the folder view and back out to the shelves.
    pub(super) fn toggle_explorer(&mut self) {
        self.lib.open = None;
        self.lib.explorer = match self.lib.explorer {
            Some(_) => None,
            None => Some(crate::explorer::Explorer::new(&self.enabled_folders())),
        };
    }

    /// The sort menu: what to sort by, which way, a row per letter or decade, and how the
    /// formats share the shelves.
    fn sort_choices(&mut self, ui: &mut Ui) {
        ui.label(egui::RichText::new("Sort by").small().color(dim()));
        for (i, s) in SORTS.iter().enumerate() {
            if ui.selectable_label(self.cfg.lib_sort == i as u8, *s).clicked() {
                self.cfg.lib_sort = i as u8;
                // newest first is what people expect from "recently added"
                self.cfg.lib_desc = false;
            }
        }
        ui.separator();
        let dir = match (self.cfg.lib_sort, self.cfg.lib_desc) {
            (2, false) => "Oldest first",
            (2, true) => "Newest first",
            (3, false) => "Newest first",
            (3, true) => "Oldest first",
            (_, false) => "A to Z",
            (_, true) => "Z to A",
        };
        let other = match (self.cfg.lib_sort, self.cfg.lib_desc) {
            (2, false) | (3, true) => "Newest first",
            (2, true) | (3, false) => "Oldest first",
            (_, false) => "Z to A",
            (_, true) => "A to Z",
        };
        ui.label(egui::RichText::new("Order").small().color(dim()));
        let _ = ui.selectable_label(true, dir);
        if ui.selectable_label(false, other).clicked() {
            self.cfg.lib_desc = !self.cfg.lib_desc;
        }
        // shelf and spines can start each group on a row of its own (stacks always group)
        if self.cfg.lib_mode != 2 && self.cfg.lib_sort != 3 {
            ui.checkbox(&mut self.cfg.lib_rows, if self.cfg.lib_sort == 2 { "Row per decade" } else { "Row per letter" });
        }
        if self.cfg.lib_format == 0 {
            ui.separator();
            ui.label(egui::RichText::new("CDs, cassettes and records").small().color(dim()));
            if ui.selectable_label(!self.cfg.lib_mix, "Each on shelves of its own").clicked() {
                self.cfg.lib_mix = false;
            }
            if ui.selectable_label(self.cfg.lib_mix, "All together, records behind the CDs").clicked() {
                self.cfg.lib_mix = true;
            }
        }
    }

    fn show_choices(&mut self, ui: &mut Ui) {
        let names = ["All", "CDs", "Cassettes", "Records"];
        let counts = [CD, TAPE, VINYL].map(|f| (0..self.albums.len()).filter(|&a| self.fmt_of(a) == f).count());
        for (i, name) in names.iter().enumerate() {
            let n = if i == 0 { self.albums.len() } else { counts[i - 1] };
            if ui.selectable_label(self.cfg.lib_format == i as u8, format!("{name}   ({n})")).clicked() {
                self.cfg.lib_format = i as u8;
                self.lib.open = None;
                self.lib.explorer = None;
                ui.close();
            }
        }
    }

    // ---- shelf and spines --------------------------------------------------

    /// mode 0: cases facing out, 1: spines standing up, 2: spines in flat piles
    /// A little pill in the bottom corner of the shelves: further, how close, closer.
    fn zoom_buttons(&mut self, ui: &mut Ui, area: Rect) {
        let pill = Rect::from_min_size(pos2(area.right() - 14.0 - 12.0 - 172.0, area.bottom() - 12.0 - 32.0), vec2(172.0, 32.0));
        let p = ui.painter();
        p.rect_filled(pill, 16.0, theme::dialog());
        p.rect_stroke(pill, 16.0, theme::edge(), egui::StrokeKind::Inside);
        let z = &mut self.cfg.lib_zoom;
        let step = |z: &mut f32, up: bool| *z = (if up { *z * 1.15 } else { *z / 1.15 }).clamp(ZOOM_MIN, ZOOM_MAX);
        // a round button at each end, drawn the same way so they match, and the slider between them
        let round = |ui: &mut Ui, r: Rect, plus: bool, tip: &str| {
            let resp = ui.interact(r, ui.id().with(("zoom_btn", plus)), Sense::click()).on_hover_text(tip);
            let p = ui.painter();
            if resp.hovered() {
                p.circle_filled(r.center(), 12.0, Color32::from_white_alpha(18));
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let (c, k, st) = (r.center(), 5.5, Stroke::new(1.8, Color32::from_gray(225)));
            p.line_segment([c - vec2(k, 0.0), c + vec2(k, 0.0)], st);
            if plus {
                p.line_segment([c - vec2(0.0, k), c + vec2(0.0, k)], st);
            }
            resp.clicked()
        };
        let side = 28.0;
        let minus_r = Rect::from_center_size(pos2(pill.left() + 4.0 + side / 2.0, pill.center().y), Vec2::splat(side));
        let plus_r = Rect::from_center_size(pos2(pill.right() - 4.0 - side / 2.0, pill.center().y), Vec2::splat(side));
        if round(ui, minus_r, false, &format!("Further away ({ZOOM_HOW})")) {
            step(z, false);
        }
        if round(ui, plus_r, true, &format!("Closer ({ZOOM_HOW})")) {
            step(z, true);
        }
        let track = Rect::from_min_max(pos2(minus_r.right() + 6.0, pill.top()), pos2(plus_r.left() - 6.0, pill.bottom()));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(track).layout(egui::Layout::left_to_right(egui::Align::Center)));
        c.spacing_mut().slider_width = track.width();
        let s = c.add(egui::Slider::new(z, ZOOM_MIN..=ZOOM_MAX).logarithmic(true).show_value(false)).on_hover_text("How close the shelves are");
        if s.hovered() {
            c.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if s.double_clicked() {
            *z = 1.0;
        }
    }

    fn shelf_view(&mut self, ui: &mut Ui, ctx: &egui::Context, area: Rect, mode: u8) {
        let spines = mode != 0;
        let flat = mode == 2;
        if self.albums.is_empty() {
            self.empty_library(ui, area);
            return;
        }
        let w = area.width() - 14.0; // scroll bar
        // closer or further: Ctrl and the wheel, or the buttons in the corner
        if ctx.pointer_hover_pos().is_some_and(|pp| area.contains(pp)) && self.lib.open.is_none() {
            let z = ctx.input(|i| i.zoom_delta());
            if z != 1.0 {
                self.cfg.lib_zoom = (self.cfg.lib_zoom * z).clamp(ZOOM_MIN, ZOOM_MAX);
            }
        }
        let zoom = self.cfg.lib_zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        // the height of a CD; everything else is sized from it
        let (item_h, gap) = if spines {
            let h = ((area.height() - 60.0) / 2.2).clamp(150.0, 230.0) * zoom;
            (h.min(area.height() - 110.0).max(90.0), 3.0)
        } else {
            let h = ((w - 40.0) / 7.2 / CASE_ASPECT).clamp(92.0, 150.0) * zoom;
            let h = h.min((w - 40.0) / 1.4 / CASE_ASPECT).min(area.height() - 90.0).max(60.0);
            (h, h * 0.08)
        };
        let plank = 18.0;
        let lay = if flat {
            // a case on its back, spine out: as long as the case is tall
            let sw = ((w / 6.0).clamp(150.0, 230.0) * zoom).min(w - 60.0).max(100.0);
            let sh = (sw * DEPTH * 142.0 / 125.0 * 1.25).max(15.0);
            let room = (area.height() - 60.0) / 2.0 - 70.0;
            let sizes: HashMap<usize, Vec2> = self.lib.order.iter().map(|&ai| (ai, self.flat_size(ai, sw, sh))).collect();
            let groups = self
                .groups()
                .into_iter()
                .map(|(label, albums)| {
                    // CDs, cassettes and records each get piles of their own
                    let mut piles = vec![];
                    for fmt in [CD, TAPE, VINYL] {
                        let these: Vec<usize> = albums.iter().copied().filter(|&a| self.fmt_of(a) == fmt).collect();
                        if let Some(first) = these.first() {
                            let per = (room / sizes[first].y).floor().clamp(5.0, 30.0) as usize;
                            piles.extend(these.chunks(per).map(|c| c.to_vec()));
                        }
                    }
                    (label, piles)
                })
                .collect();
            stacks(groups, w, &|ai| sizes[&ai], plank)
        } else {
            flow(self.stands(spines, item_h, gap, area.height() - 120.0), w, item_h, plank, self.cfg.lib_rows && self.cfg.lib_sort != 3)
        };
        let item_h = if flat { 120.0 } else { item_h };
        let interactive = self.lib.open.is_none();
        let open_ai = self.lib.open.as_ref().map(|o| o.ai);
        let dragging_album = match self.lib.drag {
            Some(Drag::Album(a)) => Some(a),
            _ => None,
        };
        // over a bin of several records the wheel flips through them; over a single record it
        // scrolls the shelves like anywhere else
        let over_bin = ctx.pointer_hover_pos().is_some_and(|pp| area.contains(pp) && self.lib.bin_rects.iter().any(|r| r.contains(pp)));
        self.lib.bin_rects.clear();

        let mut clicked: Option<(usize, Rect, f32)> = None;
        let mut menu: Option<(usize, MenuAct, Rect)> = None;
        let mut drag_start: Option<usize> = None;
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("shelf_mode", mode))
            .auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource { mouse_wheel: interactive && !over_bin, ..Default::default() });
        scroll.show_viewport(ui, |ui, vp| {
            ui.set_min_height(lay.height);
            let origin = ui.min_rect().min;
            let p = ui.painter().clone();
            for &top in &lay.shelves {
                if top + 40.0 < vp.top() || top - item_h * 2.8 - 40.0 > vp.bottom() {
                    continue;
                }
                let y = origin.y + top;
                let near = (y - 5.0 - area.top()).min(area.bottom() - y - plank - 12.0);
                let inset = if near < WALL_R { WALL_R - near.max(0.0) * 0.7 } else { 0.0 };
                paint_plank(&p, area.left() + inset, area.right() - inset, y, plank);
            }
            let mut hovered_label: Option<(usize, Rect)> = None;
            // records at the back first, then everything standing in front of them
            for pass in 0..2 {
                for it in &lay.items {
                    if matches!(it.slot, Slot::Bin(_)) != (pass == 0) {
                        continue;
                    }
                    if it.rect.bottom() + 30.0 < vp.top() || it.rect.top() - 80.0 > vp.bottom() {
                        continue;
                    }
                    let r = it.rect.translate(origin.to_vec2());
                    match it.slot {
                        Slot::Header(ref label) => {
                            // the name of these shelves, on the wall above them
                            let g = p.layout_no_wrap(label.clone(), theme::font(15.0), Color32::from_rgb(236, 220, 196));
                            let y = r.center().y;
                            let end = r.left() + g.size().x;
                            p.galley(pos2(r.left(), y - g.size().y / 2.0), g, Color32::WHITE);
                            p.line_segment([pos2(end + 12.0, y), pos2(r.right(), y)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(236, 220, 196, 40)));
                        }
                        Slot::Divider(ref label) => {
                            if flat {
                                // a label tacked to the shelf edge under the pile
                                let g = p.layout_no_wrap(label.clone(), theme::font(13.0), Color32::from_gray(35));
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
                        Slot::Bin(ref list) => {
                            let first = list[0];
                            let n = list.len();
                            let cur = self.lib.bins.get(&first).copied().unwrap_or(0) % n;
                            let ai = list[cur];
                            let id = ui.id().with(("bin", first));
                            let resp = ui.interact(r, id, if interactive { Sense::click_and_drag() } else { Sense::hover() });
                            if n > 1 {
                                self.lib.bin_rects.push(r.intersect(area));
                            }
                            let hov = resp.hovered() && interactive && self.lib.drag.is_none();
                            let lift = ctx.animate_bool_with_time(id, hov, 0.12);
                            // the records behind, their tops showing over the one in front
                            for k in (1..n.min(6)).rev() {
                                let b = list[(cur + k) % n];
                                self.request_cover(b, r.min + vec2(k as f32, 0.0));
                                let br = r.translate(vec2(k as f32 * 9.0, -(k as f32) * 12.0));
                                let look_b = self.look(ctx, b);
                                p.rect_filled(br.translate(vec2(2.0, 2.0)), 2.0, Color32::from_black_alpha(70));
                                let dim = (0.78 - k as f32 * 0.08).max(0.35);
                                let (tex, col, uv) = match look_b.front {
                                    Some(t) => (t, Color32::from_gray((255.0 * dim) as u8), FULL_UV),
                                    None => (look_b.cover, shade_col(look_b.solid.unwrap_or(Color32::WHITE), dim), COVER_UV),
                                };
                                p.image(tex, br, uv, col);
                                p.rect_stroke(br, 1.0, Stroke::new(1.0, Color32::from_black_alpha(90)), egui::StrokeKind::Inside);
                            }
                            self.request_cover(ai, r.min);
                            self.lib.slots.insert(ai, r);
                            let look = self.look(ctx, ai);
                            let away = Some(ai) == open_ai || Some(ai) == dragging_album;
                            if away {
                                p.rect_stroke(r.shrink(2.0), 3.0, Stroke::new(1.0, Color32::from_white_alpha(25)), egui::StrokeKind::Inside);
                            } else {
                                let rr = r.translate(vec2(0.0, -8.0 * lift));
                                drop_shadow(&p, rr, 0.5 + 0.5 * lift);
                                let phi = ((rr.center().x - area.center().x) / (area.width() * 0.5)).clamp(-1.0, 1.0) * 0.2;
                                paint_case(&p, &CaseBox::of(rr.center(), rr.height(), phi, VINYL, look.records), &look, 0.88 + 0.12 * lift);
                            }
                            if n > 1 {
                                let g = p.layout_no_wrap(format!("{} / {n}", cur + 1), theme::font(11.5), Color32::WHITE);
                                let pill = Rect::from_min_size(pos2(r.right() - g.size().x - 22.0, r.top() + 8.0), g.size() + vec2(12.0, 6.0));
                                p.rect_filled(pill, 8.0, Color32::from_black_alpha(150));
                                p.galley(pill.min + vec2(6.0, 3.0), g, Color32::WHITE);
                            }
                            if hov && n > 1 {
                                self.lib.wheel += ctx.input(|i| i.smooth_scroll_delta.y + i.smooth_scroll_delta.x);
                                let mut c = cur;
                                while self.lib.wheel > 30.0 {
                                    c = (c + n - 1) % n;
                                    self.lib.wheel -= 30.0;
                                }
                                while self.lib.wheel < -30.0 {
                                    c = (c + 1) % n;
                                    self.lib.wheel += 30.0;
                                }
                                if c != cur {
                                    self.lib.bins.insert(first, c);
                                }
                            }
                            if resp.clicked() {
                                clicked = Some((ai, r, 0.0));
                            }
                            if resp.drag_started() {
                                drag_start = Some(ai);
                            }
                            resp.context_menu(|ui| {
                                if let Some(a) = album_menu(ui, VINYL, &self.albums[ai].key) {
                                    menu = Some((ai, a, r));
                                }
                            });
                            if hov {
                                let a = &self.albums[ai];
                                let more = if n > 1 { format!("\nScroll to flip through {n} records") } else { String::new() };
                                resp.on_hover_text(format!("{}\n{}{more}", a.name, a.artist));
                            }
                        }
                        Slot::Album(ai) => {
                            self.request_cover(ai, r.min);
                            let id = ui.id().with(("case", ai));
                            let resp = if interactive { ui.interact(r, id, Sense::click_and_drag()) } else { ui.interact(r, id, Sense::hover()) };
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
                                self.paint_spine(&p, r.translate(vec2(0.0, -16.0 * lift)), ai, &look, lift, it.lean);
                                if hov {
                                    hovered_label = Some((ai, r));
                                }
                            } else {
                                let rr = r.translate(vec2(0.0, -7.0 * lift));
                                drop_shadow(&p, rr, 0.6 + 0.5 * lift);
                                // seen from the middle of the room: cases off to the side show a little of their side
                                let phi = ((rr.center().x - area.center().x) / (area.width() * 0.5)).clamp(-1.0, 1.0) * 0.3;
                                paint_case(&p, &CaseBox::of(rr.center(), rr.height(), phi, look.fmt, look.records), &look, 0.92 + 0.08 * lift);
                                // label strip on the shelf edge
                                let lab = Rect::from_min_max(pos2(r.left(), r.bottom() + 5.0), pos2(r.right(), r.bottom() + 5.0 + plank - 2.0));
                                let a = &self.albums[ai];
                                elided(&p, pos2(lab.left() + 2.0, lab.center().y), &a.name, theme::ts(11.0), Color32::from_rgb(236, 220, 196), lab.width() - 4.0);
                            }
                            if resp.clicked() {
                                let phi = if spines { FRAC_PI_2 } else { ((r.center().x - area.center().x) / (area.width() * 0.5)).clamp(-1.0, 1.0) * 0.3 };
                                clicked = Some((ai, r, phi));
                            }
                            if resp.drag_started() {
                                drag_start = Some(ai);
                            }
                            resp.context_menu(|ui| {
                                if let Some(a) = album_menu(ui, look.fmt, &self.albums[ai].key) {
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
            }
            // spine view: a hovered case shows its front above the rack
            if let Some((ai, r)) = hovered_label {
                let look = self.look(ctx, ai);
                let h = (item_h * 0.8).min(150.0);
                let pr = Rect::from_center_size(pos2(r.center().x, r.top() - h * 0.5 - 24.0), vec2(h * aspect_of(look.fmt), h));
                // a pile is low, so its peek may need to go below it instead
                let pr = if flat && pr.top() < area.top() + 8.0 { pr.translate(vec2(0.0, r.bottom() - pr.top() + 30.0)) } else { pr };
                let pr = pr.translate(vec2((area.left() + 8.0 - pr.left()).max(0.0) + (area.right() - 22.0 - pr.right()).min(0.0), 0.0));
                let pr = pr.translate(vec2(0.0, (area.top() + 8.0 - pr.top()).max(0.0)));
                let top = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("spine_peek")));
                drop_shadow(&top, pr, 1.0);
                paint_case(&top, &CaseBox::of(pr.center(), pr.height(), 0.0, look.fmt, look.records), &look, 1.0);
                let a = &self.albums[ai];
                let cap = Rect::from_min_size(pos2(pr.left(), pr.bottom() + 4.0), vec2(pr.width().max(160.0), 36.0));
                top.rect_filled(cap, 6.0, Color32::from_black_alpha(190));
                elided(&top, pos2(cap.left() + 8.0, cap.top() + 10.0), &a.name, theme::ts(13.0), Color32::WHITE, cap.width() - 16.0);
                elided(&top, pos2(cap.left() + 8.0, cap.top() + 26.0), &a.artist, theme::ts(12.0), dim(), cap.width() - 16.0);
            }
        });

        if self.lib.open.is_none() {
            self.zoom_buttons(ui, area);
        }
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

    /// How long and how thick an album's case is lying flat, spine out, next to a CD's `sw` x `sh`.
    fn flat_size(&self, ai: usize, sw: f32, sh: f32) -> Vec2 {
        let fmt = self.fmt_of(ai);
        let (_, hm, dm) = media::dims(fmt, self.records_of(ai));
        vec2(sw * hm / 125.0, (sh * dm / 10.4).max(5.0))
    }

    fn paint_spine(&self, p: &egui::Painter, r: Rect, ai: usize, look: &Look, lift: f32, lean: f32) {
        if look.fmt == TAPE {
            self.paint_tape_spine(p, r, look, lift, lean);
            return;
        }
        if look.fmt == VINYL {
            // a record sleeve's spine: the card folded over, printed to its edges
            let light = 0.85 + 0.15 * lift;
            let card = shade_col(gen_art::dark_paper(look.tint), 1.25 * light);
            p.rect_filled(r.translate(vec2(1.5, 1.5)), 1.0, Color32::from_black_alpha(80));
            p.rect_filled(r, 1.0, card);
            if let Some(t) = look.spine {
                spine_picture(p, r.shrink2(vec2(0.5, 1.0)), t, Color32::from_gray((255.0 * light) as u8), false);
            } else {
                spine_text(p, pos2(r.center().x, r.top() + r.height() * 0.45), &look.label, (r.width() * 0.62).clamp(6.0, (r.width() * 0.38).max(11.0)), text_on(card), r.height() * 0.85);
            }
            p.line_segment([pos2(r.left() + 0.5, r.top()), pos2(r.left() + 0.5, r.bottom())], Stroke::new(1.0, Color32::from_white_alpha(40)));
            p.line_segment([pos2(r.right() - 0.5, r.top()), pos2(r.right() - 0.5, r.bottom())], Stroke::new(1.0, Color32::from_black_alpha(90)));
            aging_quad(p, rect_quad(r), look.dust, look.wrap, look.seed, 0.0, false);
            return;
        }
        p.rect_filled(r.translate(vec2(2.0, 2.0)), 2.0, Color32::from_black_alpha(80));
        p.rect_filled(r, 2.0, Color32::from_rgb(18, 18, 21));
        let band = r.shrink2(vec2(2.0, 3.0));
        let light = 0.85 + 0.15 * lift;
        if let Some(t) = look.spine {
            spine_picture(p, band, t, Color32::from_gray((255.0 * light) as u8), false);
        } else if let Some(sl) = gen_art::spine_look(look.gen_spine, look.tint) {
            gen_art::paint_spine(p, band, false, &sl, &look.label, light);
        } else {
            p.rect_filled(band, 1.5, shade_col(look.tint, light));
            let fg = text_on(look.tint);
            spine_text(p, pos2(band.center().x, band.top() + band.height() * 0.42), &look.label, (band.width() * 0.38).max(11.5), fg, band.height() * 0.78);
            let year = self.lib.meta[ai].year;
            if year > 0 {
                p.text(pos2(band.center().x, band.bottom() - 8.0), Align2::CENTER_CENTER, format!("{:02}", year % 100), theme::font(9.5), fg.gamma_multiply(0.8));
            }
        }
        // highlight down the rounded hinge
        p.line_segment([pos2(band.left() + 1.5, band.top()), pos2(band.left() + 1.5, band.bottom())], Stroke::new(1.0, Color32::from_white_alpha(60)));
        aging_quad(p, rect_quad(r), look.dust, look.wrap, look.seed, 0.0, false);
    }

    /// A cassette case standing on its end, its J-card spine out, leaning `lean` to the left
    /// onto whatever stands there.
    fn paint_tape_spine(&self, p: &egui::Painter, r: Rect, look: &Look, lift: f32, lean: f32) {
        let h = r.height();
        let w = (r.width() - h * lean.sin()) / lean.cos();
        // it rests on its bottom left corner
        let pivot = pos2(r.left() + h * lean.sin(), r.bottom());
        let body = Rect::from_min_max(pos2(pivot.x, r.bottom() - h), pos2(pivot.x + w, r.bottom()));
        let a = -lean;
        let quad = |q: Rect, col: Color32| p.add(Shape::convex_polygon(lean_pts(q, pivot, a).to_vec(), col, Stroke::NONE));
        quad(body.translate(vec2(2.0, 2.0)), Color32::from_black_alpha(80));
        let light = 0.85 + 0.15 * lift;
        quad(body, shade_col(Color32::from_rgb(30, 31, 36), light));
        let band = body.shrink2(vec2((w * 0.1).max(1.5), 3.0));
        let turn = |q: Pos2| lean_pts(Rect::from_min_max(q, q), pivot, a)[0];
        let label_at = |v0: f32, v1: f32| Rect::from_x_y_ranges(band.x_range(), band.top() + v0 * band.height()..=band.top() + v1 * band.height());
        if let Some(t) = look.spine {
            let mut mesh = egui::Mesh::with_texture(t);
            let col = Color32::from_gray((255.0 * light) as u8);
            for (pos, uv) in lean_pts(band, pivot, a).into_iter().zip([pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)]) {
                mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: col });
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3]);
            p.add(Shape::mesh(mesh));
        } else {
            let (paper, bands, ink, text) = match gen_art::spine_look(look.gen_spine, look.tint) {
                Some(sl) => (sl.paper, sl.bands, sl.ink, sl.text),
                None => (look.tint, vec![], text_on(look.tint), (0.05, 0.95)),
            };
            quad(band, shade_col(paper, light));
            for (v0, v1, c) in bands {
                quad(label_at(v0, v1), shade_col(c, light));
            }
            let t = label_at(text.0, text.1);
            spine_text_leaning(p, turn(t.center()), &look.label, (band.width() * 0.5).clamp(6.0, (band.width() * 0.38).max(11.5)), shade_col(ink, light.max(0.9)), t.height() - 6.0, a);
        }
        let edge = lean_pts(body, pivot, a);
        p.add(Shape::closed_line(edge.to_vec(), Stroke::new(1.0, Color32::from_white_alpha(40))));
        aging_quad(p, edge, look.dust, look.wrap, look.seed, 0.0, false);
    }

    /// A spine of a case lying flat: the standing spine turned a quarter, so its text runs left to right.
    fn paint_spine_flat(&self, p: &egui::Painter, r: Rect, ai: usize, look: &Look, lift: f32) {
        p.rect_filled(r.translate(vec2(0.0, 1.5)), 1.5, Color32::from_black_alpha(90));
        let light = 0.85 + 0.15 * lift;
        if look.fmt == VINYL {
            // a sleeve's spine is just its card folded over, the print right to its edges
            let card = shade_col(gen_art::dark_paper(look.tint), 1.25 * light);
            p.rect_filled(r, 0.5, card);
            if look.spine.is_none() && look.gen_spine == 0 && r.height() >= 7.0 {
                elided(p, pos2(r.left() + 8.0, r.center().y), &look.label, (r.height() * 0.8).min(11.0), text_on(card), r.width() - 16.0);
                aging_quad(p, rect_quad(r), look.dust, look.wrap, look.seed, 0.0, false);
                return;
            }
        } else {
            p.rect_filled(r, 1.5, Color32::from_rgb(18, 18, 21));
        }
        let band = if look.fmt == VINYL { r.shrink2(vec2(1.0, 0.5)) } else { r.shrink2(vec2(3.0, 1.5)) };
        if let Some(t) = look.spine {
            spine_picture(p, band, t, Color32::from_gray((255.0 * light) as u8), true);
        } else if let Some(sl) = gen_art::spine_look(look.gen_spine, look.tint) {
            gen_art::paint_spine(p, band, true, &sl, &look.label, light);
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
        aging_quad(p, rect_quad(r), look.dust, look.wrap, look.seed, 0.0, false);
    }

    fn empty_library(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter().clone();
        let msg = if self.scan.is_some() { "Scanning..." } else { "No albums yet" };
        p.text(area.center() - vec2(0.0, 30.0), Align2::CENTER_CENTER, msg, theme::font(16.0), Color32::from_gray(220));
        if self.scan.is_none() {
            let b = Rect::from_center_size(area.center() + vec2(0.0, 10.0), vec2(200.0, 30.0));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(b).layout(egui::Layout::top_down(egui::Align::Center)));
            if glass_button(&mut c, "Load the demo library", true).clicked() {
                self.start_demo(ui.ctx());
            }
            if self.demo.is_some() {
                p.text(area.center() + vec2(0.0, 44.0), Align2::CENTER_CENTER, "Making demo albums...", theme::font(13.0), dim());
            } else if self.cfg.folders.is_empty() {
                // a new copy of Vibes: carry on from an earlier one's data folder
                c.add_space(6.0);
                if glass_button(&mut c, "Use data from an earlier Vibes...", false).on_hover_text("Settings, EQ, playlists and case art, from its data folder").clicked() {
                    self.use_earlier_data(ui.ctx());
                }
                if !self.data_msg().is_empty() {
                    c.label(egui::RichText::new(self.data_msg()).small().color(dim()));
                }
            }
        }
    }

    // ---- the open case ------------------------------------------------------

    fn open_case_overlay(&mut self, ui: &mut Ui, ctx: &egui::Context, area: Rect) {
        let Some(open) = self.lib.open.as_mut() else { return };
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        // Esc closes the case art window or the booklet first, then puts back what was taken
        // out, then closes the case
        let esc = ctx.input(|i| i.key_pressed(Key::Escape)) && self.lib.art_editor.is_none() && self.lib.booklet.is_none();
        if esc {
            if open.media_goal {
                open.media_goal = false;
            } else {
                open.closing = true;
            }
        }
        // what is inside comes out once the case is in front of us, and goes back in before it closes
        let mgoal = if open.media_goal && !open.closing && open.t >= 1.0 { 1.0 } else { 0.0 };
        if open.media != mgoal {
            open.media = if mgoal > open.media { (open.media + dt / 0.9).min(1.0) } else { (open.media - dt / 0.55).max(0.0) };
            ctx.request_repaint();
        }
        if !(open.closing && open.media > 0.0) {
            open.t = if open.closing { open.t - dt / FLIP_SECS } else { open.t + dt / FLIP_SECS }.clamp(0.0, 1.0);
        }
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
        // once let go, it settles on whichever face it is nearest, the back or the front
        if !open.held {
            let k = 1.0 - (-dt * 11.0).exp();
            open.spin += (open.goal - open.spin) * k;
            open.tilt -= open.tilt * k;
            if (open.goal - open.spin).abs() < 0.003 && open.tilt < 0.003 {
                let front = ((open.goal / PI).round() as i32).rem_euclid(2) == 1;
                open.spin = if front { PI } else { 0.0 };
                open.goal = open.spin;
                open.tilt = 0.0;
            } else {
                ctx.request_repaint();
            }
        }
        let (t, from, phi0, closing, spin, tilt, held, media) = (open.t, open.from, open.phi0, open.closing, open.spin, open.tilt, open.held, open.media);

        let fmt = self.fmt_of(ai);
        let aspect = aspect_of(fmt);
        let mut h = (area.height() * 0.9).min((area.width() - 40.0) * 0.92 / aspect).max(120.0);
        // when its back is too narrow for the buttons they go under it: leave room for them
        let (under, two_rows) = buttons_under(self.back_insert(Rect::from_center_size(area.center(), vec2(h * aspect, h)), ai), area);
        let room = match (under, two_rows) {
            (false, _) => 0.0,
            (true, false) => 58.0,
            (true, true) => 98.0,
        };
        h = h.min(area.height() - room - 20.0).max(120.0);
        let to = Rect::from_center_size(area.center() - vec2(0.0, room / 2.0), vec2(h * aspect, h));
        let mv = ease(t / 0.65);
        let flip = ease((t - 0.25) / 0.75);
        // the case is as tall as the slot it came from; a spine-out one turns through its front
        let from_case = Rect::from_center_size(from.center(), vec2(from.height() * aspect, from.height()));
        let r = lerp_rect(from_case, to, mv);
        let target = if phi0 > FRAC_PI_4 { -PI } else { PI };
        // the turn it ends on, taken the short way round from where it started; a turn by hand
        // counts at once, even while it's still flying out (it can be grabbed straight away),
        // and is undone the short way as it goes back
        let end = target - TAU * ((target - phi0) / TAU).round();
        let own = if closing { (spin - TAU * (spin / TAU).round()) * flip } else { spin };
        let phi = phi0 + (end - phi0) * flip + own;
        // how squarely the back faces us: its songs and buttons only show then
        let off = spin.rem_euclid(TAU).min(TAU - spin.rem_euclid(TAU));
        let square = ((1.0 - off / 0.3).clamp(0.0, 1.0) * (1.0 - tilt / 0.06).clamp(0.0, 1.0)) * if held { 0.0 } else { 1.0 };
        let at_front = !held && (spin - PI).abs() < 0.3;

        let p = ui.painter().with_clip_rect(area);
        p.rect_filled(area, 14.0, Color32::from_black_alpha((170.0 * ease(t)) as u8));
        let backdrop = ui.interact(area, ui.id().with("case_backdrop"), Sense::click());
        let off_case = ui.ctx().pointer_interact_pos().map(|pp| !r.contains(pp)).unwrap_or(true);
        if backdrop.clicked() && !closing && (off_case || media > 0.0) {
            if let Some(o) = self.lib.open.as_mut() {
                // a click beside it puts back what was taken out, then closes the case
                if o.media_goal {
                    o.media_goal = false;
                } else {
                    o.closing = true;
                }
            }
        }
        if media > 0.0 {
            self.media_scene(ui, ctx, area, r, ai, media);
            return;
        }

        drop_shadow(&p, r, ease(t) * 1.4);
        let look = self.look(ctx, ai);
        let mut b = CaseBox::of(r.center(), r.height(), phi, fmt, look.records);
        b.tilt = tilt;
        // a little light off the side as it turns away from us
        paint_case(&p, &b, &look, 1.0 - 0.12 * (off / PI));
        // drag it round to look at its sides and front; right-click for the menu
        let case_resp = ui.interact(r, ui.id().with("open_case"), Sense::click_and_drag());
        // the songs on the back are for playing, not for turning the case
        let songs = if at_front { None } else { self.song_area(r, ai) };
        if !closing {
            if let Some(o) = self.lib.open.as_mut() {
                if case_resp.drag_started() {
                    let from = ctx.input(|i| i.pointer.press_origin());
                    if !from.is_some_and(|pp| songs.is_some_and(|s| s.contains(pp))) {
                        o.held = true;
                        o.vel = 0.0;
                    }
                }
                if case_resp.dragged() && o.held {
                    let d = case_resp.drag_delta();
                    let turn = d.x / r.width() * PI;
                    o.spin += turn;
                    o.tilt = (o.tilt + d.y / r.height() * 0.8).clamp(0.0, 0.45);
                    o.vel = o.vel * 0.6 + 0.4 * turn / dt.max(0.004);
                    ctx.request_repaint();
                }
                if case_resp.drag_stopped() || (o.held && !ctx.input(|i| i.pointer.any_down()) && std::env::var("VIBES_TURN").is_err()) {
                    o.held = false;
                    // a flick carries it on to the next face
                    o.goal = ((o.spin + o.vel.clamp(-12.0, 12.0) * 0.12) / PI).round() * PI;
                }
                // a click on the left of its front opens it, on the right turns it back over
                if case_resp.clicked() && at_front && t >= 1.0 {
                    let left = ctx.pointer_interact_pos().is_some_and(|pp| pp.x < r.center().x);
                    if left || fmt == VINYL {
                        o.media_goal = true;
                    } else {
                        o.goal = o.spin + PI;
                    }
                }
            }
            if at_front && case_resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                let tip = match fmt {
                    VINYL => "Click to take the record out, or drag to turn it round",
                    TAPE => "Click the left half to open it and take the tape out, the right half to turn it over",
                    _ => "Click the left half to open it, the right half to turn it over",
                };
                case_resp.clone().on_hover_text(tip);
            }
        }
        let mut act = None;
        case_resp.context_menu(|ui| act = album_menu(ui, fmt, &self.albums[ai].key));
        if let Some(a) = act {
            self.album_menu_act(ctx, ai, a, r, 0.0);
        }
        if (t >= 0.92 && !closing || (closing && t > 0.85)) && square > 0.0 {
            let fade = ((t - 0.85) / 0.15).clamp(0.0, 1.0) * square;
            self.case_back_contents(ui, ctx, r, ai, fade);
        }
    }

    /// The printed back of the case. With a back picture, the picture itself, its songs clickable
    /// where they are printed; otherwise (or if the album asks for it) a song list. The buttons
    /// sit in its bottom corners.
    fn case_back_contents(&mut self, ui: &mut Ui, ctx: &egui::Context, r: Rect, ai: usize, fade: f32) {
        let insert = self.back_insert(r, ai);
        let key = self.albums[ai].key.clone();
        let list = self.cfg.case_back_list.contains(&key);
        let picture = self.has_art(ai, ART_BACK) && !list;
        let mut act = BackAct::default();
        let can_made = !self.has_art(ai, ART_BACK) && self.gen_back(ai) > 0;
        let made = can_made && !list;
        let switch = if picture || made {
            Some("Song list")
        } else if self.has_art(ai, ART_BACK) || can_made {
            Some("Back picture")
        } else {
            None
        };
        if picture {
            self.case_back_spots(ui, ctx, insert, ai, &mut act);
        } else if made {
            self.case_back_made(ui, ctx, insert, ai, fade, &mut act);
        } else {
            self.case_back_list(ui, ctx, insert, ai, fade, &mut act);
        }
        let none = picture && self.cfg.case_spots.get(&key).is_none_or(|v| v.is_empty());
        let note = none.then_some("No songs are marked on this picture yet. Mark them in Case art.");
        // on a narrow back the buttons go under the case, in two rows if the window is narrow too
        let (under, two_rows) = buttons_under(insert, ui.clip_rect());
        let host = if under {
            let w = (ui.clip_rect().width() - 16.0).min(640.0);
            let hh = if two_rows { 2.0 * 30.0 + 10.0 + 24.0 } else { 54.0 };
            let x = r.center().x.clamp(ui.clip_rect().left() + w / 2.0 + 8.0, (ui.clip_rect().right() - w / 2.0 - 8.0).max(ui.clip_rect().left() + w / 2.0 + 8.0));
            Rect::from_min_size(pos2(x - w / 2.0, r.bottom() + 4.0), vec2(w, hh))
        } else {
            insert
        };
        let take_out = match self.fmt_of(ai) {
            TAPE => "Take the tape out",
            VINYL => "Take the record out",
            _ => "Open it",
        };
        let booklet = self.has_booklet(ai);
        case_back_buttons(ui, host, ai, fade, note, take_out, booklet, switch, &mut act);
        if act.switch {
            if list {
                self.cfg.case_back_list.retain(|k| *k != key);
            } else {
                self.cfg.case_back_list.push(key.clone());
            }
        }
        if act.take_out {
            if let Some(o) = self.lib.open.as_mut() {
                o.media_goal = true;
                // it comes back showing its front
                o.spin = PI;
                o.goal = PI;
            }
        }
        if act.booklet {
            self.lib.booklet = Some((ai, 0));
        }

        if act.play_all {
            self.play_whole(ai);
        }
        if let Some(n) = act.play {
            self.play_album(ai, n);
        }
        if let Some(ti) = act.drag {
            self.lib.drag = Some(Drag::Track(ti));
            self.cfg.setlist_open = true;
        }
        if act.art {
            self.open_art_editor_back(ctx, ai);
        }
        if act.add_album {
            let paths = self.album_paths(ai);
            self.setlist_insert(paths, None);
            self.cfg.setlist_open = true;
        }
        if act.close {
            if let Some(o) = self.lib.open.as_mut() {
                o.closing = true;
            }
        }
    }

    /// The song list printed on the back, over a dark panel when there is a picture behind it.
    fn case_back_list(&mut self, ui: &mut Ui, ctx: &egui::Context, insert: Rect, ai: usize, fade: f32, act: &mut BackAct) {
        let inner = insert.shrink2(vec2(30.0, 18.0));
        if self.has_art(ai, ART_BACK) || self.gen_back(ai) > 0 {
            ui.painter().rect_filled(inner.expand(10.0), 12.0, Color32::from_black_alpha((165.0 * fade) as u8));
        }
        let a = &self.albums[ai];
        let meta = self.lib.meta[ai];
        let ids = a.tracks.clone();
        let (name, artist) = (a.name.clone(), a.artist.clone());
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("case_back", ai)).max_rect(inner));
        child.set_opacity(fade);
        let playing = self.audio.has_track().then(|| self.queue.get(self.qi).map(|t| t.path.clone())).flatten();
        child.vertical(|ui| {
            ui.label(egui::RichText::new(&name).size(theme::ts(22.0)).strong().color(Color32::WHITE));
            let mut sub = artist.clone();
            if meta.year > 0 {
                sub += &format!("  ·  {}", meta.year);
            }
            sub += &format!("  ·  {} songs  ·  {}", ids.len(), fmt_time(meta.secs as f32));
            sub += &format!("  ·  played {}×", self.album_plays(ai));
            ui.label(egui::RichText::new(sub).size(theme::ts(13.0)).color(Color32::from_gray(190)));
            ui.add_space(6.0);
            // leave the bottom free for the buttons in the corners
            let list_h = (ui.available_height() - 44.0).max(0.0);
            let time_w = widest(ui.painter(), theme::font(13.0), ids.iter().map(|&i| fmt_time(self.tracks[i].secs as f32)));
            let key_w = widest(ui.painter(), theme::font(12.5), ids.iter().filter_map(|&i| Some(self.analysis.peek(&self.tracks[i])?.columns().1)));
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
                    pp.text(pos2(row.left() + 24.0, row.center().y), Align2::RIGHT_CENTER, num.to_string(), theme::font(13.0), Color32::from_gray(150));
                    let tr = pp.text(pos2(row.right() - 6.0, row.center().y), Align2::RIGHT_CENTER, fmt_time(t.secs as f32), theme::font(13.0), Color32::from_gray(150));
                    // how often it was played, in a column of its own left of the time
                    let plays = self.plays_of(ti);
                    let x = row.right() - 6.0 - time_w - 14.0;
                    let shade = if plays > 0 { 150 } else { 95 };
                    pp.text(pos2(x, row.center().y), Align2::RIGHT_CENTER, format!("{plays}×"), theme::font(12.5), Color32::from_gray(shade));
                    let mut tr = Rect::from_min_max(pos2(x - 40.0, tr.top()), tr.max);
                    let x = row.left() + 34.0;
                    // tempo and key in columns left of that; just the numbers when it is narrow
                    if let Some((bpm, key)) = self.analysis.peek(t).map(|f| f.columns()).filter(|_| row.width() > 290.0) {
                        let wide = row.width() > 400.0;
                        let key_x = row.right() - if wide { 98.0 } else { 82.0 };
                        let bpm_x = key_x - if wide { 38.0 } else { 32.0 };
                        let bpm = if wide { format!("{bpm} BPM") } else { bpm };
                        pp.text(pos2(key_x - key_w, row.center().y), Align2::LEFT_CENTER, key, theme::font(12.5), accent_bright());
                        let b = pp.text(pos2(bpm_x, row.center().y), Align2::RIGHT_CENTER, bpm, theme::font(12.5), Color32::from_gray(150));
                        tr.min.x = b.left().min(bpm_x - 22.0);
                    }
                    if is_cur {
                        pp.circle_filled(pos2(row.left() + 6.0, row.center().y), 3.0, accent_bright());
                    }
                    elided(pp, pos2(x, row.center().y), &t.title, theme::ts(14.5), col, tr.left() - 10.0 - x);
                    if resp.clicked() {
                        act.play = Some(n);
                    }
                    if resp.drag_started() {
                        act.drag = Some(ti);
                    }
                    resp.on_hover_text(format!("Click to play, drag onto the playlist{}", self.found_line(ti)));
                }
            });
        });
    }

    /// A second line for a song's tip: its tempo, key and form, once they are known.
    fn found_line(&self, ti: usize) -> String {
        self.analysis.peek(&self.tracks[ti]).map_or(String::new(), |f| format!("\n{}", f.long()))
    }

    /// Where the songs are on the back of an open case at `r`: around all the marked songs on a
    /// picture, or the song list.
    /// Where the printed back is on an open case at `r`, turned to show it.
    fn back_insert(&self, r: Rect, ai: usize) -> Rect {
        let fmt = self.fmt_of(ai);
        let b = CaseBox::of(r.center(), r.height(), PI, fmt, self.records_of(ai));
        let (u0, u1, v0, v1) = arts(fmt)[1];
        Rect::from_two_pos(b.pt(Face::Back, u0, v0), b.pt(Face::Back, u1, v1))
    }

    fn song_area(&self, r: Rect, ai: usize) -> Option<Rect> {
        let insert = self.back_insert(r, ai);
        let key = &self.albums[ai].key;
        if !self.has_art(ai, ART_BACK) && self.gen_back(ai) > 0 && !self.cfg.case_back_list.contains(key) {
            let n = self.albums[ai].tracks.len();
            return gen_art::song_cells(insert, self.gen_back(ai), n, BACK_ROOM).into_iter().reduce(|a, b| a.union(b)).map(|a| a.expand2(vec2(6.0, 3.0)));
        }
        if !self.has_art(ai, ART_BACK) || self.cfg.case_back_list.contains(key) {
            return Some(insert.shrink2(vec2(30.0, 18.0)));
        }
        let spots = self.cfg.case_spots.get(key)?;
        spots
            .iter()
            .map(|s| s.bounds(insert))
            .reduce(|a, b| a.union(b))
            .map(|a| a.expand2(vec2(14.0, 8.0)))
    }

    fn gen_back(&self, ai: usize) -> u8 {
        self.cfg.case_gen.get(&self.albums[ai].key).map_or(0, |g| g[0])
    }

    pub(super) fn back_info(&self, ai: usize) -> gen_art::BackInfo {
        let a = &self.albums[ai];
        let songs = a.tracks.iter().enumerate().map(|(n, &ti)| {
            let t = &self.tracks[ti];
            (if t.track > 0 { t.track } else { n as u32 + 1 }, t.title.clone(), t.secs as f32, self.analysis.peek(t).map(|f| f.columns()))
        });
        gen_art::BackInfo {
            name: a.name.clone(),
            artist: a.artist.clone(),
            year: self.lib.meta.get(ai).map_or(0, |m| m.year as u32),
            songs: songs.collect(),
            tint: self.album_tint(ai),
            cover: self.cover_of(ai).0,
            seed: gen_art::seed(&a.key),
        }
    }

    /// A back made up by Vibes: printed here, so every song is clickable where it is printed,
    /// with nothing drawn over it.
    fn case_back_made(&mut self, ui: &mut Ui, ctx: &egui::Context, insert: Rect, ai: usize, fade: f32, act: &mut BackAct) {
        let info = self.back_info(ai);
        let cells = gen_art::paint_back(ui.painter(), insert, self.gen_back(ai), &info, fade, BACK_ROOM);
        let ids = self.albums[ai].tracks.clone();
        for (n, cell) in cells.into_iter().enumerate() {
            let resp = ui.interact(cell, ui.id().with(("made_song", ai, n)), Sense::click_and_drag());
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                act.play = Some(n);
            }
            if resp.drag_started() {
                act.drag = ids.get(n).copied();
            }
            resp.on_hover_text(format!("Play {}  ·  drag onto the playlist{}", info.songs[n].1, ids.get(n).map_or(String::new(), |&ti| self.found_line(ti))));
        }
    }

    /// The back as its picture: the songs read off it, or marked by hand, are clicked where they
    /// are printed.
    fn case_back_spots(&mut self, ui: &mut Ui, ctx: &egui::Context, insert: Rect, ai: usize, act: &mut BackAct) {
        let key = self.albums[ai].key.clone();
        let spots = self.cfg.case_spots.get(&key).cloned().unwrap_or_default();
        let ids = self.albums[ai].tracks.clone();
        let p = ui.painter().clone();
        let pad = vec2(6.0, 3.0);
        // boxes may be turned and overlap: only the one under the pointer (where it was pressed,
        // while held) takes part, the smallest if several do
        let at = ctx.input(|i| if i.pointer.any_down() { i.pointer.press_origin() } else { i.pointer.hover_pos() });
        let under = at.and_then(|pp| {
            spots
                .iter()
                .enumerate()
                .filter(|(_, s)| s.contains(insert, pp, pad))
                .min_by(|a, b| (a.1.rect[2] * a.1.rect[3]).total_cmp(&(b.1.rect[2] * b.1.rect[3])))
                .map(|(i, _)| i)
        });
        for (i, s) in spots.iter().enumerate() {
            if std::env::var("VIBES_SHOW_SPOTS").is_ok() {
                p.add(Shape::closed_line(s.outline(insert, pad), Stroke::new(2.0, Color32::YELLOW)));
            }
            if under != Some(i) {
                continue;
            }
            let Some(n) = ids.iter().position(|&ti| self.tracks[ti].title == s.title) else { continue };
            let ti = ids[n];
            let sr = s.bounds(insert).expand2(pad);
            let resp = ui.interact(sr, ui.id().with(("spot", ai, i)), Sense::click_and_drag());
            // nothing is drawn over the song: it should feel like clicking the printed title itself
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                act.play = Some(n);
            }
            if resp.drag_started() {
                act.drag = Some(ti);
            }
            resp.on_hover_text(format!("Play {}  ·  drag onto the playlist{}", s.title, self.found_line(ti)));
        }
    }
    // ---- what is inside -----------------------------------------------------

    /// What is playing, if it is on this album: which disc, tape or record, which side, and how
    /// far into the side (0..1).
    fn playing_on(&self, ai: usize, items: &[media::Item]) -> Option<(usize, usize, f32)> {
        let path = &self.queue.get(self.qi).filter(|_| self.audio.has_track())?.path;
        let a = &self.albums[ai];
        let n = a.tracks.iter().position(|&ti| self.tracks[ti].path == *path)?;
        let secs = |x: usize| self.tracks[a.tracks[x]].secs as f32;
        for (i, it) in items.iter().enumerate() {
            for (s, side) in it.sides.iter().enumerate() {
                if let Some(k) = side.iter().position(|&x| x == n) {
                    let total = side.iter().map(|&x| secs(x)).sum::<f32>().max(1.0);
                    let before: f32 = side[..k].iter().map(|&x| secs(x)).sum();
                    return Some((i, s, ((before + self.audio.pos()) / total).clamp(0.0, 1.0)));
                }
            }
        }
        None
    }

    /// The case opened and what is inside taken out: a CD in its tray under the lifted lid, a
    /// cassette out of its case, records out of their sleeve. `r` is where the shut case was.
    fn media_scene(&mut self, ui: &mut Ui, ctx: &egui::Context, area: Rect, r: Rect, ai: usize, m: f32) {
        let fmt = self.fmt_of(ai);
        let items = self.media_items(ai);
        let n = items.len();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let playing = self.playing_on(ai, &items);
        let spinning = playing.is_some() && !self.audio.is_paused();
        let Some(o) = self.lib.open.as_mut() else { return };
        o.flip.resize(n, 0.0);
        o.flip_goal.resize(n, 0.0);
        o.sel = o.sel.min(n.saturating_sub(1));
        if spinning {
            // a record turns at 33 1/3, a CD faster, the hubs of a tape slower
            o.rot += dt * match fmt {
                VINYL => 3.49,
                TAPE => 2.2,
                _ => 5.0,
            };
            ctx.request_repaint();
        }
        // a tape or record let go turns the rest of the way over
        for i in 0..n {
            if o.grab != Some(i) {
                let d = o.flip_goal[i] - o.flip[i];
                if d.abs() > 0.002 {
                    o.flip[i] += d * (1.0 - (-dt * 12.0).exp());
                    ctx.request_repaint();
                } else {
                    o.flip[i] = o.flip_goal[i];
                }
            }
        }
        let (rot, sel, flips) = (o.rot, o.sel, o.flip.clone());
        let p = ui.painter().with_clip_rect(area);
        let look = self.look(ctx, ai);
        let mut act = SceneAct::default();
        let ready = m >= 1.0;
        match fmt {
            TAPE => self.tape_scene(ui, ctx, &p, area, r, ai, m, &items, &look, rot, sel, &flips, playing, ready, &mut act),
            VINYL => self.record_scene(ui, ctx, &p, area, r, ai, m, &items, &look, rot, sel, &flips, playing, ready, &mut act),
            _ => self.disc_scene(ui, ctx, &p, area, r, ai, m, &items, &look, rot, sel, &flips, playing, ready, &mut act),
        }

        // which disc, tape or records, and the way back
        let fade = ((m - 0.6) / 0.4).clamp(0.0, 1.0);
        if n > 1 {
            let labels: Vec<String> = match fmt {
                VINYL if n > 2 => (0..n.div_ceil(2)).map(|k| format!("Records {}-{}", k * 2 + 1, (k * 2 + 2).min(n))).collect(),
                VINYL => vec![],
                TAPE => (0..n).map(|k| format!("Tape {}", k + 1)).collect(),
                _ => (0..n).map(|k| format!("CD {}", k + 1)).collect(),
            };
            if !labels.is_empty() {
                let on = if fmt == VINYL { sel / 2 } else { sel };
                let row = Rect::from_center_size(pos2(area.center().x, area.top() + 24.0), vec2(area.width() - 40.0, 30.0));
                let mut c = ui.new_child(egui::UiBuilder::new().id_salt(("media_pick", ai)).max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
                c.set_opacity(fade);
                let widths: f32 = labels.iter().map(|l| c.painter().layout_no_wrap(l.clone(), theme::font(14.0), Color32::WHITE).size().x + 30.0).sum();
                c.add_space(((row.width() - widths) / 2.0).max(0.0));
                for (k, l) in labels.iter().enumerate() {
                    if glass_button(&mut c, l, k == on).clicked() {
                        act.sel = Some(if fmt == VINYL { k * 2 } else { k });
                    }
                }
            }
        }
        let row = Rect::from_center_size(pos2(area.center().x, area.bottom() - 28.0), vec2(area.width() - 40.0, 32.0));
        let mut c = ui.new_child(egui::UiBuilder::new().id_salt(("media_btns", ai)).max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
        c.set_opacity(fade);
        let booklet = self.has_booklet(ai);
        let back = match fmt {
            TAPE => "Put the tape back",
            VINYL => "Put it back in the sleeve",
            _ => "Close the case",
        };
        let w = c.painter().layout_no_wrap(back.to_string(), theme::font(14.0), Color32::WHITE).size().x + 30.0 + if booklet { 100.0 } else { 0.0 };
        c.add_space(((row.width() - w) / 2.0).max(0.0));
        if glass_button(&mut c, back, false).on_hover_text("Esc").clicked() {
            act.put_back = true;
        }
        if booklet && glass_button(&mut c, "Booklet", false).clicked() {
            act.booklet = true;
        }

        if let Some(nn) = act.play {
            self.play_album(ai, nn);
        }
        if let Some(ti) = act.drag {
            self.lib.drag = Some(Drag::Track(ti));
            self.cfg.setlist_open = true;
        }
        if act.booklet {
            self.lib.booklet = Some((ai, 0));
        }
        if act.add_booklet {
            self.open_art_editor_booklet(ctx, ai);
        }
        let Some(o) = self.lib.open.as_mut() else { return };
        if act.put_back {
            o.media_goal = false;
        }
        if let Some(s) = act.sel {
            o.sel = s;
        }
        if let Some((i, d)) = act.turn {
            o.grab = Some(i);
            if let Some(f) = o.flip.get_mut(i) {
                *f += d;
            }
        }
        if let Some(i) = act.let_go {
            o.grab = None;
            if let (Some(f), Some(g)) = (o.flip.get(i).copied(), o.flip_goal.get_mut(i)) {
                *g = (f / PI).round() * PI;
            }
        }
    }

    /// A CD case lying open: the disc in the tray on the right, the lid swung over to the left
    /// on its hinge, the back of the booklet showing inside it.
    #[allow(clippy::too_many_arguments)]
    fn disc_scene(&mut self, ui: &mut Ui, ctx: &egui::Context, p: &egui::Painter, area: Rect, r: Rect, ai: usize, m: f32, items: &[media::Item], look: &Look, rot: f32, sel: usize, flips: &[f32], playing: Option<(usize, usize, f32)>, ready: bool, act: &mut SceneAct) {
        let me = ease(m);
        let n = items.len();
        // asked for as the lid starts to move, so it is there when the inside shows
        let first = if self.has_booklet(ai) { Some(self.booklet_page(ctx, ai, 0)) } else { None };
        // it moves over and shrinks to leave room for the lid
        let s = 1.0 + (((area.width() - 60.0) / (2.0 * r.width())).min((area.height() - 130.0) / r.height()).min(1.0) - 1.0) * me;
        let (cw, ch) = (r.width() * s, r.height() * s);
        let case = Rect::from_center_size(pos2(area.center().x + me * cw * 0.5, r.center().y + me * (area.top() + 50.0 + ch / 2.0 - r.center().y)), vec2(cw, ch));
        let b = CaseBox::of(case.center(), ch, 0.0, CD, 1);
        drop_shadow(p, case, 1.2);
        // the tray, the disc in its well
        p.rect_filled(case, 2.0, Color32::from_rgb(22, 22, 26));
        media::vgrad(p, case, Color32::from_white_alpha(10), Color32::TRANSPARENT);
        let hinge = Rect::from_min_max(case.min, pos2(case.left() + cw * 0.105, case.bottom()));
        p.rect_filled(hinge, 2.0, Color32::from_rgb(14, 14, 17));
        for i in 0..4 {
            let x = hinge.left() + hinge.width() * (0.18 + i as f32 * 0.21);
            p.line_segment([pos2(x, hinge.top() + 8.0), pos2(x, hinge.bottom() - 8.0)], Stroke::new(1.0, Color32::from_white_alpha(16)));
        }
        // the tray's raised floor, the well the disc sits in, the notches to lift it out by
        let floor = Rect::from_min_max(pos2(hinge.right() + cw * 0.012, case.top() + ch * 0.015), pos2(case.right() - cw * 0.012, case.bottom() - ch * 0.015));
        p.rect_stroke(floor, 3.0, Stroke::new(1.0, Color32::from_white_alpha(14)), egui::StrokeKind::Inside);
        let dc = pos2(case.left() + cw * 0.563, case.center().y);
        let dr = ch * 0.47;
        let inside = p.with_clip_rect(floor.intersect(p.clip_rect()));
        for sx in [-1.0, 1.0] {
            inside.circle_filled(dc + vec2(sx * dr * 1.0, 0.0), dr * 0.1, Color32::from_rgb(10, 10, 12));
        }
        p.circle_filled(dc, dr * 1.03, Color32::from_rgb(12, 12, 15));
        p.circle_stroke(dc, dr * 1.03, Stroke::new(1.0, Color32::from_white_alpha(18)));
        let info = self.media_info(ctx, ai, sel, 0, n);
        let spin = if playing.is_some_and(|(i, _, _)| i == sel) { rot } else { 0.0 };
        // drag it sideways to turn it over and see the side that is read, scratches and all
        let flip = flips.get(sel).copied().unwrap_or(0.0);
        let (sq, under) = media::turned(flip);
        media::bent(p, media::turn_squash(dc, dc, 0.0, sq, 1.0), |p| {
            if under {
                media::paint_disc_under(p, dc, dr, &info, spin);
            } else {
                media::paint_disc(p, dc, dr, &info, spin, 1.0);
            }
        });
        if flip.abs() < 0.01 {
            // the hub's teeth, gripping the disc through its hole
            p.circle_filled(dc, dr * 0.068, Color32::from_rgb(36, 36, 40));
            for i in 0..8 {
                let a = i as f32 * TAU / 8.0 + spin;
                p.circle_filled(dc + vec2(a.cos(), a.sin()) * dr * 0.05, (dr * 0.011).max(1.0), Color32::from_gray(80));
            }
            p.circle_filled(dc, dr * 0.025, Color32::from_rgb(22, 22, 25));
        }
        p.rect_stroke(case, 2.0, Stroke::new(1.0, Color32::from_white_alpha(50)), egui::StrokeKind::Inside);
        if ready {
            let resp = ui.interact(Rect::from_center_size(dc, vec2(dr * 2.0, dr * 2.0)), ui.id().with(("disc", ai)), Sense::click_and_drag());
            self.turn_by_hand(ctx, &resp, sel, dr * 2.0, act);
            let on = resp.hover_pos().is_some_and(|pp| (pp - dc).length() < dr);
            if on {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                let what = if n > 1 { format!("Play CD {}  ·  drag sideways to turn it over", sel + 1) } else { "Play the album  ·  drag sideways to turn it over".into() };
                resp.clone().on_hover_text(what);
            }
            if resp.clicked() && on {
                act.play = items.get(sel).and_then(|it| it.sides[0].first().copied());
            }
        }

        // the lid, swung open on its hinge to the left
        let a = me * PI * 0.985;
        let (hw, hh, hd) = (b.w / 2.0, b.h / 2.0, b.d / 2.0);
        let lid = |u: f32, v: f32| b.project([-hw + u * b.w * a.cos(), -hh + v * b.h, -hd - u * b.w * a.sin()]);
        let corners = [lid(0.0, 0.0), lid(1.0, 0.0), lid(1.0, 1.0), lid(0.0, 1.0)];
        fill_quad(p, &corners, PLASTIC);
        if a < FRAC_PI_2 {
            // its outside: the cover under the plastic
            let (tex, col, uv) = match look.front {
                Some(t) => (t, Color32::WHITE, FULL_UV),
                None => (look.cover, look.solid.unwrap_or(Color32::WHITE), COVER_UV),
            };
            warp(p, tex, &lid, FRONT_ART, col, uv);
            fill_quad(p, &[lid(0.0, 0.0), lid(0.105, 0.0), lid(0.105, 1.0), lid(0.0, 1.0)], Color32::from_rgb(12, 12, 14));
        } else {
            // its inside: the first page of the booklet, held by the tabs
            let (u0, u1, v0, v1) = FRONT_ART;
            let paper = gen_art::dark_paper(look.tint);
            fill_quad(p, &[lid(u0, v0), lid(u1, v0), lid(u1, v1), lid(u0, v1)], shade_col(paper, 1.4));
            if let Some(booklet::Page::Ready(t)) = &first {
                // the lid is seen from inside, so left and right change places
                let [iw, ih] = t.size();
                let (pw, ph) = ((u1 - u0) * b.w, (v1 - v0) * b.h);
                let wide = (iw as f32 / ih as f32) / (pw / ph);
                let (at, uv) = if (0.85..1.18).contains(&wide) {
                    // about square: fills the lid, a sliver trimmed off
                    let (x, y) = ((1.0 - 1.0 / wide).max(0.0) / 2.0, (1.0 - wide).max(0.0) / 2.0);
                    ((u0, u1, v0, v1), Rect { min: pos2(1.0 - x, y), max: pos2(x, 1.0 - y) })
                } else {
                    let (x, y) = ((1.0 - wide).max(0.0) / 2.0 * (u1 - u0), (1.0 - 1.0 / wide).max(0.0) / 2.0 * (v1 - v0));
                    ((u0 + x, u1 - x, v0 + y, v1 - y), Rect { min: pos2(1.0, 0.0), max: pos2(0.0, 1.0) })
                };
                warp(p, t.id(), &lid, at, Color32::from_gray(238), uv);
            }
            for v in [0.145, 0.855] {
                fill_quad(p, &[lid(0.94, v - 0.045), lid(0.99, v - 0.045), lid(0.99, v + 0.045), lid(0.94, v + 0.045)], Color32::from_rgba_unmultiplied(70, 72, 80, 200));
            }
            fill_quad(p, &[lid(0.0, 0.0), lid(0.105, 0.0), lid(0.105, 1.0), lid(0.0, 1.0)], Color32::from_rgb(18, 18, 21));
            // the clear plastic catches the light
            fill_quad(p, &[lid(0.2, 0.0), lid(0.5, 0.0), lid(0.32, 1.0), lid(0.12, 1.0)], Color32::from_white_alpha(8));
            if me > 0.9 {
                let txt = match &first {
                    Some(booklet::Page::No) => "Booklet: click to read",
                    Some(_) => "",
                    None => "Add a booklet",
                };
                if !txt.is_empty() {
                    p.text(lid(0.55, 0.5), Align2::CENTER_CENTER, txt, FontId::proportional((ch * 0.04).clamp(11.0, 16.0)), text_on(shade_col(paper, 1.4)).gamma_multiply(0.8));
                }
                if ready {
                    let resp = ui.interact(Rect::from_points(&corners), ui.id().with(("lid", ai)), Sense::click());
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        act.booklet = first.is_some();
                        act.add_booklet = first.is_none();
                    }
                    resp.on_hover_text(if first.is_some() { "Read the booklet" } else { "Add scanned pages or a PDF" });
                }
            }
        }
        p.add(Shape::closed_line(corners.to_vec(), Stroke::new(1.0, Color32::from_white_alpha(60))));
    }

    /// A cassette out of its case, big enough to read, the songs of the side facing up under it.
    /// Drag it sideways to turn it over.
    #[allow(clippy::too_many_arguments)]
    fn tape_scene(&mut self, ui: &mut Ui, ctx: &egui::Context, p: &egui::Painter, area: Rect, r: Rect, ai: usize, m: f32, items: &[media::Item], look: &Look, rot: f32, sel: usize, flips: &[f32], playing: Option<(usize, usize, f32)>, ready: bool, act: &mut SceneAct) {
        // first the case opens like a book, then it moves over to the left while the tape is
        // lifted out of it and turned the right way up
        let open = ease(m / 0.32);
        let mv = ease((m - 0.22) / 0.5);
        let out = ease((m - 0.3) / 0.7);
        let small = r.size() * 0.62;
        // where the tape ends up: right of the case and its open lid
        let case_right = area.left() + 30.0 + small.x * 2.0;
        let (left, right) = (case_right + 40.0, area.right() - 40.0);
        let tw = (right - left).min((area.height() - 250.0) * media::TAPE_ASPECT).min(640.0).max(160.0);
        let fin = Rect::from_min_size(pos2((left + right - tw) / 2.0, area.top() + 70.0), vec2(tw, tw / media::TAPE_ASPECT));
        let aside = Rect::from_min_size(pos2(area.left() + 30.0 + small.x, fin.center().y - small.y / 2.0), small);
        let case = lerp_rect(r, aside, mv);
        let b = CaseBox::of(case.center(), case.height(), 0.0, TAPE, 1);

        // the inside of the case: a clear tray with the two posts the reels sit on
        drop_shadow(p, case, 1.0);
        p.rect_filled(case, 3.0, Color32::from_rgb(30, 31, 36));
        media::vgrad(p, case, Color32::from_white_alpha(14), Color32::TRANSPARENT);
        p.rect_stroke(case.shrink(case.width() * 0.035), 2.5, Stroke::new(1.0, Color32::from_white_alpha(18)), egui::StrokeKind::Inside);
        // in the case the tape lies on its side, its open edge toward the hinge
        let snug = case.height() * 100.0 / 109.0 * 0.96;
        let home = case.center() + vec2(case.width() * 0.03, 0.0);
        for v in [-0.13, 0.13] {
            let c = home + vec2(0.0, v * snug);
            p.circle_filled(c, case.width() * 0.05, Color32::from_rgb(48, 48, 54));
            p.circle_stroke(c, case.width() * 0.05, Stroke::new(1.0, Color32::from_white_alpha(34)));
        }

        // the lid, on its hinge down the left side
        let a = open * PI * 0.97;
        let (hw, hh, hd) = (b.w / 2.0, b.h / 2.0, b.d / 2.0);
        let lid = |u: f32, v: f32| b.project([-hw + u * b.w * a.cos(), -hh + v * b.h, -hd - u * b.w * a.sin()]);
        let corners = [lid(0.0, 0.0), lid(1.0, 0.0), lid(1.0, 1.0), lid(0.0, 1.0)];
        let paint_lid = |p: &egui::Painter| {
            fill_quad(p, &corners, Color32::from_rgb(34, 35, 40));
            let (u0, u1, v0, v1) = arts(TAPE)[0];
            if a < FRAC_PI_2 {
                let (tex, col, uv) = match look.front {
                    Some(t) => (t, Color32::WHITE, FULL_UV),
                    None => (look.cover, look.solid.unwrap_or(Color32::WHITE), COVER_UV),
                };
                warp(p, tex, &lid, arts(TAPE)[0], col, uv);
            } else {
                // the inside of the J-card, folded round into the lid
                fill_quad(p, &[lid(u0, v0), lid(u1, v0), lid(u1, v1), lid(u0, v1)], shade_col(gen_art::dark_paper(look.tint), 1.4));
            }
            fill_quad(p, &[lid(0.15, 0.0), lid(0.5, 0.0), lid(0.3, 1.0), lid(0.0, 1.0)], Color32::from_white_alpha(9));
            p.add(Shape::closed_line(corners.to_vec(), Stroke::new(1.0, Color32::from_white_alpha(50))));
        };
        // while the lid is still over the tape it hides it
        if a >= FRAC_PI_2 {
            paint_lid(p);
        }

        // the tape: drawn upright at its final place, then moved, turned and squashed to where it is now
        let flip = flips.get(sel).copied().unwrap_or(0.0);
        let (sq, second) = media::turned(flip);
        let side = (second as usize).min(items[sel].sides.len().saturating_sub(1));
        let info = self.media_info(ctx, ai, sel, side, items.len());
        let here = playing.filter(|(i, s, _)| *i == sel && *s == side);
        let wind = here.map_or(1.0, |(_, _, f)| 1.0 - f);
        let scale = (snug + (tw - snug) * out) / tw;
        let at = home + (fin.center() - home) * out;
        // lifted: a little bigger in the middle of the way out
        let lift = 1.0 + 0.06 * (out * PI).sin();
        let turn = FRAC_PI_2 * (1.0 - out);
        let bend = media::turn_squash(fin.center(), at, turn, scale * lift * sq, scale * lift);
        let spin = if here.is_some() { rot } else { 0.0 };
        media::bent(p, bend, |p| media::paint_tape(p, fin, &info, wind, spin, 1.0));
        if a < FRAC_PI_2 {
            paint_lid(p);
        }

        if ready {
            let resp = ui.interact(fin, ui.id().with(("tape", ai, sel)), Sense::click_and_drag());
            self.turn_by_hand(ctx, &resp, sel, fin.width(), act);
            if resp.clicked() {
                act.play = items[sel].sides[side].first().copied();
            }
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                resp.on_hover_text(format!("Click to play {}  ·  drag sideways to turn it over", media::side_name(TAPE, sel, side)));
            }
            let list = Rect::from_min_max(pos2(fin.left(), fin.bottom() + 20.0), pos2(fin.right(), area.bottom() - 60.0));
            self.side_songs(ui, ctx, list, ai, &items[sel].sides[side], here.is_some(), act);
        }
    }
    /// Records out of their sleeve: one comes out of its open side, two come out either side of
    /// a sleeve that holds a record in each half. Drag one sideways to turn it over.
    #[allow(clippy::too_many_arguments)]
    fn record_scene(&mut self, ui: &mut Ui, ctx: &egui::Context, p: &egui::Painter, area: Rect, r: Rect, ai: usize, m: f32, items: &[media::Item], look: &Look, rot: f32, sel: usize, flips: &[f32], playing: Option<(usize, usize, f32)>, ready: bool, act: &mut SceneAct) {
        let n = items.len();
        let first = sel / 2 * 2;
        let shown: Vec<usize> = (first..(first + 2).min(n)).collect();
        let k = shown.len();
        let me = ease(m);
        let size = (area.height() * 0.56).min((area.width() - 80.0) / if k == 1 { 1.9 } else { 2.6 });
        let s = r.width() + (size - r.width()) * me;
        let cy = r.center().y + (area.top() + 60.0 + size / 2.0 - r.center().y) * me;
        let cx = if k == 1 { area.center().x - me * 0.4 * size } else { area.center().x };
        let sleeve = Rect::from_center_size(pos2(cx, cy), vec2(s, s));
        let rr = s * 0.48;
        let mut lists = vec![];
        for (j, &i) in shown.iter().enumerate() {
            let dir = if k == 1 || j == 1 { 1.0 } else { -1.0 };
            let c = sleeve.center() + vec2(dir * me * 0.68 * s, 0.0);
            let flip = flips.get(i).copied().unwrap_or(0.0);
            let (sq, second) = media::turned(flip);
            let side = (second as usize).min(items[i].sides.len().saturating_sub(1));
            let songs = &items[i].sides[side];
            // gaps between the songs, as shares of the side
            let secs: Vec<f32> = songs.iter().map(|&x| self.tracks[self.albums[ai].tracks[x]].secs.max(1) as f32).collect();
            let total: f32 = secs.iter().sum();
            let mut acc = 0.0;
            let ends: Vec<f32> = secs.iter().take(secs.len().saturating_sub(1)).map(|s| {
                acc += s;
                acc / total
            }).collect();
            let info = self.media_info(ctx, ai, i, side, n);
            let here = playing.filter(|(pi, ps, _)| *pi == i && *ps == side);
            // turning it over: seen edge on half way, then its other side
            let spin = if here.is_some() { rot } else { 0.0 };
            media::bent(p, media::turn_squash(c, c, 0.0, sq, 1.0), |p| media::paint_record(p, c, rr, &info, &ends, spin, 1.0));
            if ready {
                let hit = Rect::from_center_size(c, vec2(rr * 2.0, rr * 2.0));
                let resp = ui.interact(hit, ui.id().with(("record", ai, i)), Sense::click_and_drag());
                self.turn_by_hand(ctx, &resp, i, rr * 2.0, act);
                if resp.clicked() {
                    act.play = songs.first().copied();
                }
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    resp.on_hover_text(format!("Play {}  ·  drag sideways to turn it over", media::side_name(VINYL, i, side)));
                }
                let x0 = if k == 1 { c.x - rr * 0.6 } else { c.x - rr };
                lists.push((Rect::from_min_max(pos2(x0, sleeve.bottom() + 18.0), pos2(c.x + rr, area.bottom() - 60.0)), i, side, here.is_some()));
            }
        }
        drop_shadow(p, sleeve, 1.0);
        paint_case(p, &CaseBox::of(sleeve.center(), s, 0.0, VINYL, n), look, 1.0);
        for (rect, i, side, now) in lists {
            let songs = items[i].sides[side].clone();
            self.side_songs(ui, ctx, rect, ai, &songs, now, act);
        }
    }

    /// Turning a tape or record over by dragging it sideways.
    fn turn_by_hand(&self, ctx: &egui::Context, resp: &Response, i: usize, width: f32, act: &mut SceneAct) {
        if resp.dragged() {
            act.turn = Some((i, resp.drag_delta().x / width.max(1.0) * PI));
            ctx.request_repaint();
        }
        if resp.drag_stopped() {
            act.let_go = Some(i);
        }
    }

    /// The songs of one side, clickable and draggable onto the setlist, in two columns when long.
    fn side_songs(&mut self, ui: &mut Ui, ctx: &egui::Context, rect: Rect, ai: usize, songs: &[usize], now: bool, act: &mut SceneAct) {
        if rect.height() >= 22.0 && songs.is_empty() {
            ui.painter().text(pos2(rect.center().x, rect.top() + 12.0), Align2::CENTER_CENTER, "Nothing on this side", theme::font(13.0), dim());
        }
        if rect.height() < 22.0 || songs.is_empty() {
            return;
        }
        const ROW: f32 = 22.0;
        let fit = (rect.height() / ROW).floor().max(1.0) as usize;
        let cols = if songs.len() > fit && rect.width() > 420.0 { 2 } else { 1 };
        let col_w = rect.width() / cols as f32;
        let playing = self.queue.get(self.qi).filter(|_| self.audio.has_track()).map(|t| t.path.clone());
        let p = ui.painter().clone();
        for (k, &nn) in songs.iter().enumerate() {
            let (c, row) = (k / fit, k % fit);
            if c >= cols {
                break;
            }
            let cell = Rect::from_min_size(pos2(rect.left() + c as f32 * col_w, rect.top() + row as f32 * ROW), vec2(col_w - 8.0, ROW));
            let ti = self.albums[ai].tracks[nn];
            let t = &self.tracks[ti];
            let resp = ui.interact(cell, ui.id().with(("side_song", ai, nn)), Sense::click_and_drag());
            if resp.hovered() {
                p.rect_filled(cell, 6.0, Color32::from_white_alpha(20));
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let cur = now && playing.as_ref() == Some(&t.path);
            let col = if cur { accent_bright() } else { Color32::from_gray(225) };
            let num = if t.track > 0 { t.track } else { nn as u32 + 1 };
            p.text(pos2(cell.left() + 22.0, cell.center().y), Align2::RIGHT_CENTER, num.to_string(), theme::font(12.5), dim());
            let tr = p.text(pos2(cell.right() - 4.0, cell.center().y), Align2::RIGHT_CENTER, fmt_time(t.secs as f32), theme::font(12.5), dim());
            elided(&p, pos2(cell.left() + 30.0, cell.center().y), &t.title, theme::ts(13.5), col, tr.left() - 8.0 - cell.left() - 30.0);
            if resp.clicked() {
                act.play = Some(nn);
            }
            if resp.drag_started() {
                act.drag = Some(ti);
            }
        }
    }

    // ---- setlist ------------------------------------------------------------

    fn setlist_panel(&mut self, ui: &mut Ui, ctx: &egui::Context, panel: Rect) {
        let p = ui.painter().clone();
        let over = self.lib.drag.is_some() && ctx.pointer_hover_pos().map(|pp| panel.contains(pp)).unwrap_or(false);
        let glow = ctx.animate_bool_with_time(egui::Id::new("setlist_glow"), over, 0.12);
        p.rect_filled(panel, 16.0, if theme::id() == theme::GLASS { Color32::from_rgba_unmultiplied(22, 22, 32, 225) } else { theme::frame(16).fill });
        let edge = if glow > 0.0 { Stroke::new(1.0 + glow, accent_bright().gamma_multiply(0.4 + 0.6 * glow)) } else { theme::edge() };
        p.rect_stroke(panel, 16.0, edge, egui::StrokeKind::Inside);

        let inner = panel.shrink2(vec2(12.0, 10.0));
        let mut body = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        let ui = &mut body;

        // lists made before setlists were called playlists
        for pl in &mut self.cfg.playlists {
            if let Some(n) = pl.name.strip_prefix("Setlist ").filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
                pl.name = format!("Playlist {n}");
            }
        }

        // which playlist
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
                let full = self.cfg.playlists[self.cfg.playlist].name.clone();
                // shortened to leave room for the buttons beside it
                let sp = ui.spacing().item_spacing.x;
                let room = inner.width() - pill_w(ui, "+") - pill_w(ui, "...") - pill_w(ui, "  ") - 4.0 * sp;
                let mut cur = full.clone();
                let mut keep = full.chars().count();
                while pill_w(ui, &format!("{cur}      ")) > room && keep > 1 {
                    keep -= 1;
                    cur = format!("{}…", full.chars().take(keep).collect::<String>().trim_end());
                }
                let pick = glass_button(ui, &format!("{cur}      "), false).on_hover_text(format!("{full}: switch playlist"));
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
                // fold the panel away, for room to work on the cases
                let hide = glass_button(ui, "  ", false).on_hover_text("Hide the playlist");
                let c = hide.rect.center();
                round_line(ui.painter(), vec![c + vec2(-2.5, -5.0), c + vec2(2.5, 0.0), c + vec2(-2.5, 5.0)], 1.7, Color32::from_gray(220));
                if hide.clicked() {
                    self.cfg.setlist_open = false;
                }
                let more = glass_button(ui, "...", false);
                egui::Popup::menu(&more).show(|ui| {
                    ui.set_min_width(140.0);
                    if ui.button("New playlist").clicked() {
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
                    if ui.button("Delete playlist").clicked() {
                        delete = true;
                        ui.close();
                    }
                });
                if glass_button(ui, "+", false).on_hover_text("New playlist").clicked() {
                    new_list = true;
                }
            });
        });
        if new_list {
            let name = format!("Playlist {}", self.cfg.playlists.len() + 1);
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
                self.cfg.playlists.push(Playlist { name: "Playlist 1".into(), tracks: vec![] });
            }
            self.cfg.playlist = self.cfg.playlist.min(self.cfg.playlists.len() - 1);
        }

        let list = self.cfg.playlists[self.cfg.playlist].tracks.clone();
        let total: u32 = list.iter().filter_map(|p| self.lib.path_ix.get(p)).map(|&i| self.tracks[i].secs).sum();
        ui.label(egui::RichText::new(format!("{} songs  ·  {}", list.len(), fmt_time(total as f32))).size(theme::ts(12.5)).color(dim()));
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
                ui.painter().text(r.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, "Drag albums or songs here", theme::font(14.0), Color32::from_gray(200));
                ui.painter().text(r.center() + vec2(0.0, 12.0), Align2::CENTER_CENTER, "or open a case and add it", theme::font(12.0), dim());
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
                elided(pp, pos2(x, r.top() + 13.0), &title, theme::ts(13.5), col, right - x);
                elided(pp, pos2(x, r.top() + 29.0), &sub, theme::ts(12.0), dim(), right - x);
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
                    pp.text(pos2(r.right() - 6.0, r.center().y), Align2::RIGHT_CENTER, fmt_time(secs as f32), theme::font(12.0), dim());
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
        if glass_button(&mut fu, "Play playlist", !list.is_empty()).clicked() {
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
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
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
                p.text(badge.center(), Align2::CENTER_CENTER, format!("+{n}"), theme::font(12.0), Color32::WHITE);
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
        let g = p.layout_no_wrap(text.to_string(), theme::font(13.5), Color32::WHITE);
        let w = (g.size().x + 30.0).min(260.0);
        let r = Rect::from_min_size(at + vec2(10.0, 6.0), vec2(w, 30.0));
        p.rect_filled(r.translate(vec2(0.0, 3.0)), 15.0, Color32::from_black_alpha(90));
        p.rect_filled(r, 15.0, accent().gamma_multiply(0.95));
        elided(p, pos2(r.left() + 15.0, r.center().y), text, theme::ts(13.5), Color32::WHITE, w - 26.0);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_face_stays_on_the_case() {
        for fmt in [CD, TAPE, VINYL] {
            let mut b = CaseBox::of(pos2(600.0, 360.0), 500.0, -0.69, fmt, 1);
            b.tilt = 0.12;
            let c = b.corners(Face::Top);
            println!("{fmt}: visible {} {:?}", b.visible(Face::Top), c);
            for q in c {
                assert!((q.x - 600.0).abs() < 400.0 && (q.y - 360.0).abs() < 400.0, "{q:?}");
            }
        }
    }
}
