//! Reads the text printed on a picture (the back of a case) with the system's own text
//! recognition: Vision on macOS, Windows.Media.Ocr on Windows. Then finds the album's song
//! titles among the lines, so each song can be clicked where it is printed.

use eframe::egui;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// One line of text and where it is, as fractions of the picture (top-left origin).
#[derive(Debug, Clone)]
pub struct Line {
    pub text: String,
    pub rect: [f32; 4], // x, y, w, h
}

/// A song found on the picture.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Spot {
    pub title: String,
    pub rect: [f32; 4],
    /// drawn by hand in the case art editor: reading the picture again leaves it alone
    #[serde(default)]
    pub manual: bool,
    /// turned this many degrees clockwise about its middle, for titles printed at a slant or
    /// round a circle; `rect` is the box before turning
    #[serde(default)]
    pub angle: f32,
}

impl Spot {
    /// The box's corners on a picture shown at `pic`.
    pub fn quad(&self, pic: egui::Rect) -> [egui::Pos2; 4] {
        let [x, y, w, h] = self.rect;
        let c = pic.min + egui::vec2((x + w / 2.0) * pic.width(), (y + h / 2.0) * pic.height());
        let half = egui::vec2(w * pic.width(), h * pic.height()) / 2.0;
        let rot = egui::emath::Rot2::from_angle(self.angle.to_radians());
        [egui::vec2(-half.x, -half.y), egui::vec2(half.x, -half.y), egui::vec2(half.x, half.y), egui::vec2(-half.x, half.y)].map(|v| c + rot * v)
    }

    /// The box with a little room round it, as its corners.
    pub fn quad_padded(&self, pic: egui::Rect, pad: egui::Vec2) -> [egui::Pos2; 4] {
        let rot = egui::emath::Rot2::from_angle(self.angle.to_radians());
        let signs = [egui::vec2(-1.0, -1.0), egui::vec2(1.0, -1.0), egui::vec2(1.0, 1.0), egui::vec2(-1.0, 1.0)];
        let q = self.quad(pic);
        std::array::from_fn(|i| q[i] + rot * (signs[i] * pad))
    }

    /// Whether `p` is in the box, with `pad` of room round it.
    pub fn contains(&self, pic: egui::Rect, p: egui::Pos2, pad: egui::Vec2) -> bool {
        let q = self.quad(pic);
        let c = egui::pos2((q[0].x + q[2].x) / 2.0, (q[0].y + q[2].y) / 2.0);
        let local = egui::emath::Rot2::from_angle(-self.angle.to_radians()) * (p - c);
        let [_, _, w, h] = self.rect;
        local.x.abs() <= w * pic.width() / 2.0 + pad.x && local.y.abs() <= h * pic.height() / 2.0 + pad.y
    }

    /// The upright rectangle round the turned box.
    pub fn bounds(&self, pic: egui::Rect) -> egui::Rect {
        let q = self.quad(pic);
        egui::Rect::from_points(&q)
    }
}
#[cfg(target_os = "macos")]
pub fn recognize(path: &Path) -> Result<Vec<Line>, String> {
    use objc2::AnyThread;
    use objc2_foundation::{NSArray, NSDictionary, NSString, NSURL};
    use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel};

    objc2::rc::autoreleasepool(|_| {
        let p = path.to_str().ok_or("odd file name")?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(p));
        let handler = unsafe { VNImageRequestHandler::initWithURL_options(VNImageRequestHandler::alloc(), &url, &NSDictionary::new()) };
        let req = VNRecognizeTextRequest::new();
        req.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        req.setUsesLanguageCorrection(true);
        let as_req: &VNRequest = &req;
        let list = NSArray::from_slice(&[as_req]);
        handler.performRequests_error(&list).map_err(|e| e.localizedDescription().to_string())?;
        let mut out = vec![];
        if let Some(results) = req.results() {
            for obs in results.iter() {
                let Some(best) = obs.topCandidates(1).firstObject() else { continue };
                // Vision's boxes are normalised with the origin at the bottom left
                let b = unsafe { obs.boundingBox() };
                let (x, y, w, h) = (b.origin.x as f32, b.origin.y as f32, b.size.width as f32, b.size.height as f32);
                out.push(Line { text: best.string().to_string(), rect: [x, 1.0 - y - h, w, h] });
            }
        }
        Ok(out)
    })
}

#[cfg(windows)]
pub fn recognize(path: &Path) -> Result<Vec<Line>, String> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    let e = |e: windows::core::Error| e.message().to_string();

    let img = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
    let (w, h) = img.dimensions();
    let mut bgra = img.into_raw();
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let writer = DataWriter::new().map_err(e)?;
    writer.WriteBytes(&bgra).map_err(e)?;
    let buf = writer.DetachBuffer().map_err(e)?;
    let bmp = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&buf, BitmapPixelFormat::Bgra8, w as i32, h as i32, BitmapAlphaMode::Premultiplied).map_err(e)?;
    // the display language may have no text recognition pack: then use any language that has
    // one, English first
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok().or_else(|| {
        let langs: Vec<_> = OcrEngine::AvailableRecognizerLanguages().ok()?.into_iter().collect();
        let tag = |l: &windows::Globalization::Language| l.LanguageTag().map(|t| t.to_string()).unwrap_or_default();
        let best = langs.iter().find(|l| tag(l).starts_with("en")).or(langs.first())?;
        OcrEngine::TryCreateFromLanguage(best).ok()
    });
    let engine = engine.ok_or("No text recognition language is installed in Windows")?;
    let result = engine.RecognizeAsync(&bmp).map_err(e)?.get().map_err(e)?;
    let mut out = vec![];
    for line in result.Lines().map_err(e)? {
        let text = line.Text().map_err(e)?.to_string();
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for word in line.Words().map_err(e)? {
            let r = word.BoundingRect().map_err(e)?;
            x0 = x0.min(r.X);
            y0 = y0.min(r.Y);
            x1 = x1.max(r.X + r.Width);
            y1 = y1.max(r.Y + r.Height);
        }
        if x0 < x1 {
            let (fw, fh) = (w as f32, h as f32);
            out.push(Line { text, rect: [x0 / fw, y0 / fh, (x1 - x0) / fw, (y1 - y0) / fh] });
        }
    }
    Ok(out)
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn recognize(_path: &Path) -> Result<Vec<Line>, String> {
    Err("Reading text from pictures isn't available on this system".into())
}

/// Lowercase letters and digits only, words split by single spaces.
fn norm(s: &str) -> String {
    let mut out = String::new();
    for w in s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(w.chars().flat_map(|c| c.to_lowercase()));
    }
    out
}

/// A printed line without its track number in front ("1.", "01 -", "A2") or time after ("3:45").
fn clean(line: &str) -> String {
    let words: Vec<&str> = line.split_whitespace().collect();
    let is_num = |w: &str| {
        let t = w.trim_matches(|c: char| !c.is_alphanumeric());
        !t.is_empty() && t.len() <= 3 && t.chars().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase()) && t.chars().any(|c| c.is_ascii_digit())
    };
    let is_time = |w: &str| {
        let t = w.trim_matches(|c: char| !c.is_ascii_digit());
        t.contains(':') && t.split(':').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
    };
    let mut a = 0;
    let mut b = words.len();
    while a < b && (is_num(words[a]) || words[a].chars().all(|c| !c.is_alphanumeric())) {
        a += 1;
    }
    while b > a && (is_time(words[b - 1]) || words[b - 1].chars().all(|c| !c.is_alphanumeric())) {
        b -= 1;
    }
    words[a..b].join(" ")
}

fn similarity(a: &str, b: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + (ca != cb) as usize).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    1.0 - prev[b.len()] as f32 / a.len().max(b.len()) as f32
}

/// Finds each title among the lines; at most one song per line.
pub fn match_titles(titles: &[String], lines: &[Line]) -> Vec<Spot> {
    let lines_n: Vec<String> = lines.iter().map(|l| norm(&clean(&l.text))).collect();
    let mut pairs = vec![];
    for (ti, t) in titles.iter().enumerate() {
        let tn = norm(t);
        if tn.is_empty() {
            continue;
        }
        for (li, ln) in lines_n.iter().enumerate() {
            if ln.is_empty() {
                continue;
            }
            let mut s = similarity(&tn, ln);
            // "Song Title (feat. Someone)" printed on the back still counts
            if tn.len() >= 4 && (ln.starts_with(&tn) || ln.contains(&format!(" {tn}"))) {
                s = s.max(0.9);
            }
            if s >= 0.72 {
                pairs.push((s, ti, li));
            }
        }
    }
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (mut used_t, mut used_l) = (vec![false; titles.len()], vec![false; lines.len()]);
    let mut out = vec![];
    for (_, ti, li) in pairs {
        if used_t[ti] || used_l[li] {
            continue;
        }
        used_t[ti] = true;
        used_l[li] = true;
        out.push(Spot { title: titles[ti].clone(), rect: lines[li].rect, manual: false, angle: 0.0 });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(t: &str) -> Line {
        Line { text: t.into(), rect: [0.0; 4] }
    }

    #[test]
    fn finds_titles_among_numbered_lines() {
        let titles: Vec<String> = ["Seven Nation Army", "Black Math", "There's No Home for You Here"].iter().map(|s| s.to_string()).collect();
        let lines = [line("THE WHITE STRIPES"), line("1. Seven Nation Army 3:52"), line("02 - Black Math"), line("3 Theres No Home For You Here (4:28)"), line("© 2003 XL Recordings")];
        let spots = match_titles(&titles, &lines);
        assert_eq!(spots.len(), 3);
        assert!(spots.iter().all(|s| s.title != "THE WHITE STRIPES"));
    }

    #[test]
    fn small_reading_mistakes_still_match() {
        let titles = vec!["Northern Heart".to_string()];
        let spots = match_titles(&titles, &[line("4 Nortbern Heart")]);
        assert_eq!(spots.len(), 1);
    }
}

#[cfg(test)]
mod probe {
    /// `VIBES_OCR=picture cargo test ocr::probe -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn read_picture() {
        let p = std::env::var("VIBES_OCR").unwrap_or_default();
        let t = std::time::Instant::now();
        let r = super::recognize(std::path::Path::new(&p));
        println!("{:?} in {:?}", r, t.elapsed());
    }
}
