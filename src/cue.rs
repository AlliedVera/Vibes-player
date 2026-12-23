//! CUE sheets: a whole album ripped as one file (Discovery.flac) with a .cue beside it that says
//! where each song starts. Each song becomes a track of its own, at a made-up path: the file's
//! own path with "#03" after it. Everything that opens a file asks `real_file` first, and the
//! player plays only that stretch of the file (`window`).

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub n: u32,
    pub title: String,
    pub performer: String,
    /// where it starts in the file, in seconds
    pub start: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub title: String,
    pub performer: String,
    pub genre: String,
    pub year: u32,
    /// the songs in the file this sheet was read for
    pub songs: Vec<Song>,
}

/// "#03" after a file's name: song 3 of the file.
pub fn split(p: &Path) -> Option<(PathBuf, u32)> {
    let s = p.to_str()?;
    let (file, n) = s.rsplit_once('#')?;
    if n.is_empty() || n.len() > 3 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let file = PathBuf::from(file);
    crate::library::is_audio(&file).then(|| (file, n.parse().unwrap_or(0)))
}

/// The file on disk behind a track's path.
pub fn real_file(p: &Path) -> PathBuf {
    split(p).map(|(f, _)| f).unwrap_or_else(|| p.to_path_buf())
}

pub fn song_path(file: &Path, n: u32) -> PathBuf {
    let mut s = file.as_os_str().to_owned();
    s.push(format!("#{n:02}"));
    PathBuf::from(s)
}

/// The text of a sheet: UTF-8 (with or without a BOM), or else the old Windows code page.
fn text_of(bytes: &[u8]) -> String {
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

/// A quoted or bare value: TITLE "Need Her Love" or TITLE Wishing.
fn value(rest: &str) -> String {
    let r = rest.trim();
    match r.strip_prefix('"') {
        Some(q) => q.split('"').next().unwrap_or("").to_string(),
        None => r.to_string(),
    }
}

/// mm:ss:ff, with 75 frames a second.
fn time(s: &str) -> Option<f64> {
    let mut it = s.trim().split(':').map(|x| x.parse::<f64>().ok());
    let (m, sec, f) = (it.next()??, it.next()??, it.next()??);
    Some(m * 60.0 + sec + f / 75.0)
}

/// Reads a sheet, keeping the songs that are in `file_name` (any file when None). The FILE line's
/// name is matched without its extension too: rips are often converted after the sheet was made.
pub fn parse(text: &str, file_name: Option<&str>) -> Sheet {
    let mut sh = Sheet::default();
    let stem = |n: &str| Path::new(n).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let want = file_name.map(|f| (f.to_lowercase(), stem(f)));
    let mut in_file = want.is_none();
    let mut cur: Option<Song> = None;
    for line in text.lines() {
        let l = line.trim();
        let (word, rest) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
        match word.to_ascii_uppercase().as_str() {
            "FILE" => {
                if let Some(s) = cur.take().filter(|s| s.start >= 0.0) {
                    sh.songs.push(s);
                }
                // FILE "name.flac" WAVE: the name is quoted, or the line minus its last word
                let name = if rest.trim_start().starts_with('"') { value(rest) } else { rest.trim().rsplit_once(' ').map(|(a, _)| a).unwrap_or(rest).to_string() };
                in_file = match &want {
                    None => true,
                    Some((full, st)) => name.to_lowercase() == *full || stem(&name) == *st,
                };
            }
            "TRACK" => {
                if let Some(s) = cur.take().filter(|s| s.start >= 0.0) {
                    sh.songs.push(s);
                }
                if in_file && rest.to_ascii_uppercase().contains("AUDIO") {
                    let n = rest.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(sh.songs.len() as u32 + 1);
                    cur = Some(Song { n, start: -1.0, ..Default::default() });
                }
            }
            "TITLE" => match cur.as_mut() {
                Some(s) => s.title = value(rest),
                None => sh.title = value(rest),
            },
            "PERFORMER" => match cur.as_mut() {
                Some(s) => s.performer = value(rest),
                None => sh.performer = value(rest),
            },
            "INDEX" => {
                if let Some(s) = cur.as_mut() {
                    let mut it = rest.split_whitespace();
                    // INDEX 01 is where the song starts; the pause before it (INDEX 00) ends the one before
                    if let (Some("01" | "1"), Some(t)) = (it.next(), it.next().and_then(time)) {
                        s.start = t;
                    }
                }
            }
            "REM" => {
                let (k, v) = rest.trim().split_once(char::is_whitespace).unwrap_or((rest.trim(), ""));
                match k.to_ascii_uppercase().as_str() {
                    "GENRE" => sh.genre = value(v),
                    "DATE" => sh.year = value(v).get(..4).and_then(|y| y.parse().ok()).unwrap_or(0),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if let Some(s) = cur.take().filter(|s| s.start >= 0.0) {
        sh.songs.push(s);
    }
    sh.songs.sort_by(|a, b| a.start.total_cmp(&b.start));
    sh
}

/// The sheet beside an audio file that splits it into songs, if there is one with two or more.
pub fn sheet_for(file: &Path) -> Option<Sheet> {
    let dir = file.parent()?;
    let name = file.file_name()?.to_string_lossy().into_owned();
    let mut cues: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cue")))
        .collect();
    // the one named like the file first
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_lowercase());
    cues.sort_by_key(|c| c.file_stem().map(|s| s.to_string_lossy().to_lowercase()) != stem);
    cues.into_iter().find_map(|c| {
        let text = text_of(&std::fs::read(&c).ok()?);
        let sh = parse(&text, Some(&name));
        (sh.songs.len() >= 2).then_some(sh)
    })
}

/// Where song `n` of a file starts and ends, in seconds (no end: the end of the file).
pub fn window(file: &Path, n: u32) -> Option<(f64, Option<f64>)> {
    let sh = sheet_for(file)?;
    let i = sh.songs.iter().position(|s| s.n == n)?;
    Some((sh.songs[i].start, sh.songs.get(i + 1).map(|s| s.start)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "REM GENRE \"art rock\"\r\nREM DATE 1979\r\nPERFORMER \"Electric Light Orchestra\"\r\nTITLE \"Discovery\"\r\nFILE \"ELO - Discovery.flac\" WAVE\r\n  TRACK 01 AUDIO\r\n    TITLE \"Shine a Little Love\"\r\n    INDEX 01 00:00:00\r\n  TRACK 02 AUDIO\r\n    TITLE \"Confusion\"\r\n    PERFORMER \"ELO\"\r\n    INDEX 01 04:44:67\r\n  TRACK 03 AUDIO\r\n    TITLE \"Last Train to London\"\r\n    INDEX 00 18:01:27\r\n    INDEX 01 18:04:12\r\n";

    #[test]
    fn reads_a_sheet() {
        let sh = parse(SHEET, Some("ELO - Discovery.flac"));
        assert_eq!((sh.title.as_str(), sh.performer.as_str(), sh.genre.as_str(), sh.year), ("Discovery", "Electric Light Orchestra", "art rock", 1979));
        assert_eq!(sh.songs.len(), 3);
        assert_eq!(sh.songs[1].title, "Confusion");
        assert_eq!(sh.songs[1].performer, "ELO");
        assert!((sh.songs[1].start - (284.0 + 67.0 / 75.0)).abs() < 1e-9);
        assert!((sh.songs[2].start - (1084.0 + 12.0 / 75.0)).abs() < 1e-9);
        // a converted rip still matches its sheet; another file doesn't
        assert_eq!(parse(SHEET, Some("ELO - Discovery.wav")).songs.len(), 3);
        assert!(parse(SHEET, Some("Time.flac")).songs.is_empty());
    }

    #[test]
    fn song_paths() {
        let f = Path::new("/m/ELO/Discovery.flac");
        let p = song_path(f, 3);
        assert_eq!(p, PathBuf::from("/m/ELO/Discovery.flac#03"));
        assert_eq!(split(&p), Some((f.to_path_buf(), 3)));
        assert_eq!(real_file(&p), f);
        assert_eq!(split(Path::new("/m/Take #1.flac")), None);
        assert_eq!(split(Path::new("/m/a.flac")), None);
    }
}
