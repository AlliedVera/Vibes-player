//! Tidying up the music folders: every album in a folder named after it, every song named after
//! itself, by a pattern ("{artist} - {album} ({year})" and "{title} - {artist}" unless the user
//! makes their own). The moves are planned first and shown, then made, and written down so they
//! can be undone.

use crate::library::{self, Track};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const DEFAULT_FOLDER: &str = "{artist} - {album} ({year})";
pub const DEFAULT_FILE: &str = "{title} - {artist}";
/// What can go in a pattern, and what it stands for.
pub const TOKENS: [(&str, &str); 8] = [
    ("{artist}", "the album's artist in a folder name, the song's in a file name"),
    ("{albumartist}", "the album's artist"),
    ("{album}", "the album's name"),
    ("{year}", "the year it came out"),
    ("{title}", "the song's name"),
    ("{track}", "the song's number, as 01"),
    ("{disc}", "the disc it is on"),
    ("{genre}", "the genre"),
];

/// One rename: a folder (with all that is in it) or a file.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// What happens to one album, for showing before it is done.
pub struct AlbumPlan {
    pub name: String,
    pub from_dir: PathBuf,
    pub to_dir: PathBuf,
    /// the songs renamed: old name, new name (in the new folder)
    pub files: Vec<(String, String)>,
    /// its moves, in order: a folder move comes first
    pub moves: Vec<Move>,
}

/// An album to tidy: the music folder it is under, and its songs.
pub struct AlbumIn<'a> {
    pub root: PathBuf,
    pub artist: String,
    pub name: String,
    pub tracks: Vec<&'a Track>,
}

/// Fills in a pattern's tokens. Empty ones take what was around them along: "({year})" with no
/// year leaves nothing, not "()".
pub fn fill(pattern: &str, vars: &HashMap<&str, String>) -> String {
    let mut s = pattern.to_string();
    for (tok, _) in TOKENS {
        let key = &tok[1..tok.len() - 1];
        s = s.replace(tok, vars.get(key).map(String::as_str).unwrap_or(""));
    }
    for empty in ["()", "[]", "{}"] {
        s = s.replace(empty, "");
    }
    // separators left with nothing on one side
    let mut out = s.split(" - ").map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" - ");
    while out.contains("  ") {
        out = out.replace("  ", " ");
    }
    out.trim_matches(|c: char| c == '-' || c == '_' || c.is_whitespace()).to_string()
}

/// A name every system takes: no characters Windows forbids, no dot or space at the end, not a
/// device name, not too long.
pub fn clean(name: &str) -> String {
    let mut s: String = name
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '/' | '\\' | '|' => '-',
            ':' => '-',
            '"' => '\'',
            '<' | '>' => '-',
            '?' | '*' => ' ',
            c => c,
        })
        .collect();
    while s.contains("  ") {
        s = s.replace("  ", " ");
    }
    let mut s = s.trim().trim_end_matches(['.', ' ']).to_string();
    if s.chars().count() > 120 {
        s = s.chars().take(120).collect::<String>().trim_end_matches(['.', ' ']).to_string();
    }
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        s.push('_');
    }
    if s.is_empty() { "Unknown".into() } else { s }
}

fn vars_of<'a>(a: &AlbumIn, t: Option<&Track>) -> HashMap<&'a str, String> {
    let year = a.tracks.iter().map(|t| t.year).find(|&y| y > 0).unwrap_or(0);
    let genre = a.tracks.iter().map(|t| t.genre.as_str()).find(|g| !g.is_empty()).unwrap_or("");
    let mut v = HashMap::new();
    v.insert("artist", a.artist.clone());
    v.insert("albumartist", a.artist.clone());
    v.insert("album", a.name.clone());
    v.insert("year", if year > 0 { year.to_string() } else { String::new() });
    v.insert("genre", genre.to_string());
    if let Some(t) = t {
        v.insert("artist", if t.artist.is_empty() { a.artist.clone() } else { t.artist.clone() });
        v.insert("title", t.title.clone());
        v.insert("track", if t.track > 0 { format!("{:02}", t.track) } else { String::new() });
        v.insert("disc", if t.disc > 0 { t.disc.to_string() } else { String::new() });
    }
    v
}

/// What a pattern makes of an album's first song, for showing: "Artist - Album (1999) / Song.mp3".
pub fn example(a: &AlbumIn, folder_pat: &str, file_pat: &str) -> String {
    let v = vars_of(a, None);
    let folder = folder_pat.split(['/', '\\']).map(|s| clean(&fill(s, &v))).collect::<Vec<_>>().join(" / ");
    let Some(t) = a.tracks.first() else { return folder };
    let ext = t.path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    format!("{folder} / {}.{ext}", clean(&fill(file_pat, &vars_of(a, Some(t)))))
}

/// The deepest folder holding all of `dirs`.
fn common_dir(dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut it = dirs.iter();
    let mut c = it.next()?.clone();
    for d in it {
        while !d.starts_with(&c) {
            if !c.pop() {
                return None;
            }
        }
    }
    Some(c)
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// Plans the moves for these albums. `all` is every song of the library, to tell a folder that
/// holds one album only (moved whole, its pictures and booklet with it) from one shared by
/// several (its songs are moved out one by one).
pub fn plan(albums: &[AlbumIn], all: &[Track], folder_pat: &str, file_pat: &str) -> Vec<AlbumPlan> {
    // which album each song file is in, for telling whether a folder is an album's own
    let mut owner: HashMap<PathBuf, usize> = HashMap::new();
    for (i, a) in albums.iter().enumerate() {
        for t in &a.tracks {
            owner.insert(crate::cue::real_file(&t.path), i);
        }
    }
    let mut taken: HashSet<String> = HashSet::new();
    let mut claimed_dirs: HashSet<String> = HashSet::new();
    let mut out = vec![];
    for (ai, a) in albums.iter().enumerate() {
        if a.tracks.is_empty() {
            continue;
        }
        let v = vars_of(a, None);
        let segs: Vec<String> = folder_pat.split(['/', '\\']).map(|s| clean(&fill(s, &v))).collect();
        let to_dir = segs.iter().fold(a.root.clone(), |p, s| p.join(s));
        // the real files: a CUE album's songs are all one file
        let mut files: Vec<PathBuf> = a.tracks.iter().map(|t| crate::cue::real_file(&t.path)).collect();
        files.dedup();
        let dirs: Vec<PathBuf> = files.iter().filter_map(|f| f.parent().map(Path::to_path_buf)).collect();
        let Some(from_dir) = common_dir(&dirs) else { continue };
        let others_inside = all.iter().any(|t| {
            let f = crate::cue::real_file(&t.path);
            f.starts_with(&from_dir) && owner.get(&f) != Some(&ai)
        });
        let whole = !others_inside
            && from_dir.starts_with(&a.root)
            && !same(&from_dir, &a.root)
            && !to_dir.starts_with(&from_dir)
            && !from_dir.starts_with(&to_dir)
            && !claimed_dirs.contains(&to_dir.to_string_lossy().to_lowercase())
            && (!to_dir.exists() || same(&to_dir, &from_dir));
        claimed_dirs.insert(to_dir.to_string_lossy().to_lowercase());

        let mut moves = vec![];
        let moved_dir = whole && from_dir != to_dir;
        if moved_dir {
            moves.push(Move { from: from_dir.clone(), to: to_dir.clone() });
        }
        // where a file is once its folder has moved
        let now = |f: &Path| -> PathBuf { if moved_dir { f.strip_prefix(&from_dir).map(|r| to_dir.join(r)).unwrap_or(f.to_path_buf()) } else { f.to_path_buf() } };
        let discs: HashSet<u32> = a.tracks.iter().map(|t| t.disc).collect();
        let disc_dirs = discs.len() > 1;
        let sources: HashSet<String> = files.iter().map(|f| now(f).to_string_lossy().to_lowercase()).collect();
        let mut renamed = vec![];
        let mut cue_done: HashSet<PathBuf> = HashSet::new();
        for t in &a.tracks {
            let real = crate::cue::real_file(&t.path);
            let cue = real != t.path;
            if cue && !cue_done.insert(real.clone()) {
                continue;
            }
            let ext = real.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let dir = if disc_dirs && t.disc > 0 { to_dir.join(format!("Disc {}", t.disc)) } else { to_dir.clone() };
            // a CUE album's file keeps its name: the sheet says it
            let name = if cue { real.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() } else { format!("{}.{ext}", clean(&fill(file_pat, &vars_of(a, Some(t))))) };
            let from = now(&real);
            let mut to = dir.join(&name);
            // two songs of one name, or a file already there: "Song (2)"
            let mut n = 2;
            while to != from && (taken.contains(&to.to_string_lossy().to_lowercase()) || (!same(&to, &from) && to.exists() && !sources.contains(&to.to_string_lossy().to_lowercase()))) {
                let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                to = dir.join(format!("{stem} ({n}).{ext}"));
                n += 1;
            }
            taken.insert(to.to_string_lossy().to_lowercase());
            if from != to {
                renamed.push((from.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), to.strip_prefix(&to_dir).unwrap_or(&to).to_string_lossy().to_string()));
                moves.push(Move { from: from.clone(), to: to.clone() });
            }
            // the sheet and the rip log go along with a single-file album moved on its own
            if cue && !moved_dir && from.parent() != to.parent() {
                if let Some(dir) = real.parent() {
                    let stem = real.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
                    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                        let p = e.path();
                        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                        let s = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
                        if (ext == "cue" || ext == "log") && s == stem {
                            if let (Some(n), Some(d)) = (p.file_name(), to.parent()) {
                                moves.push(Move { from: p.clone(), to: d.join(n) });
                            }
                        }
                    }
                }
            }
        }
        if !moves.is_empty() {
            out.push(AlbumPlan { name: format!("{} - {}", a.artist, a.name), from_dir, to_dir, files: renamed, moves });
        }
    }
    out
}

/// Makes the planned moves, album by album. An album whose folder could not be moved is left
/// as it was. Returns the moves made and what went wrong.
pub fn apply(plans: &[Vec<Move>]) -> (Vec<Move>, Vec<String>) {
    let mut done = vec![];
    let mut errors = vec![];
    for moves in plans {
        for (i, m) in moves.iter().enumerate() {
            if let Some(d) = m.to.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            // a different file already there: never overwrite (a change of case only is fine)
            if m.to.exists() && !same(&m.from, &m.to) {
                errors.push(format!("{} is already there", m.to.display()));
                if i == 0 && m.from.is_dir() {
                    break;
                }
                continue;
            }
            match std::fs::rename(&m.from, &m.to) {
                Ok(()) => done.push(m.clone()),
                Err(e) => {
                    errors.push(format!("{}: {e}", m.from.display()));
                    // its folder did not move: its songs are not where the rest expects them
                    if i == 0 && m.from.is_dir() {
                        break;
                    }
                }
            }
        }
    }
    // folders the songs were moved out of, left empty
    let mut dirs: Vec<PathBuf> = done.iter().filter_map(|m| m.from.parent().map(Path::to_path_buf)).collect();
    dirs.sort();
    dirs.dedup();
    for d in dirs.iter().rev() {
        remove_empty_up(d, 3);
    }
    (done, errors)
}

/// Takes away `dir` if it is empty, and the folders above it that it leaves empty, `up` at most.
pub fn remove_empty_up(dir: &Path, up: usize) {
    let mut d = dir.to_path_buf();
    for _ in 0..=up {
        if std::fs::read_dir(&d).map(|mut r| r.next().is_none()).unwrap_or(false) && std::fs::remove_dir(&d).is_ok() {
            if !d.pop() {
                return;
            }
        } else {
            return;
        }
    }
}

/// Puts back moves made by `apply`, last first.
pub fn undo(done: &[Move]) -> (Vec<Move>, Vec<String>) {
    let back: Vec<Move> = done.iter().rev().map(|m| Move { from: m.to.clone(), to: m.from.clone() }).collect();
    let mut made = vec![];
    let mut errors = vec![];
    for m in &back {
        if let Some(d) = m.to.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if m.to.exists() && !same(&m.from, &m.to) {
            errors.push(format!("{} is already there", m.to.display()));
            continue;
        }
        match std::fs::rename(&m.from, &m.to) {
            Ok(()) => made.push(m.clone()),
            Err(e) => errors.push(format!("{}: {e}", m.from.display())),
        }
    }
    let mut dirs: Vec<PathBuf> = back.iter().filter_map(|m| m.from.parent().map(Path::to_path_buf)).collect();
    dirs.sort();
    dirs.dedup();
    for d in dirs.iter().rev() {
        remove_empty_up(d, 3);
    }
    (made, errors)
}

/// Where a path is after these moves: a moved file, something inside a moved folder, or a song
/// of a moved CUE file.
pub fn moved(p: &Path, moves: &[Move]) -> PathBuf {
    let mut p = p.to_path_buf();
    for m in moves {
        if p == m.from {
            p = m.to.clone();
        } else if let Ok(rest) = p.strip_prefix(&m.from) {
            p = m.to.join(rest);
        } else if let Some((file, n)) = crate::cue::split(&p) {
            if file == m.from {
                p = crate::cue::song_path(&m.to, n);
            }
        }
    }
    p
}

/// The undo list kept in the data folder.
pub fn undo_file() -> Option<PathBuf> {
    crate::data::data_dir().map(|d| d.join("tidy-undo.json"))
}

pub fn load_undo() -> Vec<Move> {
    undo_file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_undo(moves: &[Move]) {
    if let Some(f) = undo_file() {
        if moves.is_empty() {
            let _ = std::fs::remove_file(f);
        } else if let Ok(s) = serde_json::to_vec_pretty(moves) {
            let _ = std::fs::write(f, s);
        }
    }
}

/// The albums of a library as `plan` takes them, under the music folder each is in; only those
/// with a song under `only`, when given.
pub fn albums_in<'a>(albums: &[library::Album], tracks: &'a [Track], roots: &[PathBuf], only: Option<&Path>) -> Vec<AlbumIn<'a>> {
    albums
        .iter()
        .filter_map(|a| {
            let ts: Vec<&Track> = a.tracks.iter().map(|&i| &tracks[i]).collect();
            let first = ts.first()?;
            if let Some(o) = only {
                if !ts.iter().any(|t| t.path.starts_with(o)) {
                    return None;
                }
            }
            let root = roots.iter().filter(|r| first.path.starts_with(r)).max_by_key(|r| r.as_os_str().len())?.clone();
            Some(AlbumIn { root, artist: a.artist.clone(), name: a.name.clone(), tracks: ts })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(path: &str, title: &str, artist: &str, album: &str, year: u32, track: u32, disc: u32) -> Track {
        Track { path: PathBuf::from(path), title: title.into(), artist: artist.into(), album: album.into(), year, track, disc, ..Default::default() }
    }

    #[test]
    fn fills_patterns() {
        let mut v = HashMap::new();
        v.insert("artist", "Pyramid".to_string());
        v.insert("album", "Telepath".to_string());
        v.insert("year", String::new());
        assert_eq!(fill(DEFAULT_FOLDER, &v), "Pyramid - Telepath");
        v.insert("year", "2006".into());
        assert_eq!(fill(DEFAULT_FOLDER, &v), "Pyramid - Telepath (2006)");
        v.insert("artist", String::new());
        assert_eq!(fill(DEFAULT_FOLDER, &v), "Telepath (2006)");
        assert_eq!(clean("AC/DC: Live? <1991>."), "AC-DC- Live -1991-");
        assert_eq!(clean("con"), "con_");
    }

    #[test]
    fn plans_moves() {
        let dir = std::env::temp_dir().join(format!("vibes-tidy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("Music");
        let a = root.join("old stuff").join("pyr");
        std::fs::create_dir_all(a.join("CD2")).unwrap();
        std::fs::create_dir_all(a.join("CD1")).unwrap();
        for f in ["CD1/01 sun.mp3", "CD2/01 moon.mp3", "cover.jpg"] {
            std::fs::write(a.join(f), b"x").unwrap();
        }
        let tracks = vec![
            t(&a.join("CD1/01 sun.mp3").to_string_lossy(), "Sun", "Pyramid", "Pyramid", 2005, 1, 1),
            t(&a.join("CD2/01 moon.mp3").to_string_lossy(), "Moon", "Pyramid", "Pyramid", 2005, 1, 2),
        ];
        let albums = library::build_albums(&tracks);
        assert_eq!(albums.len(), 1);
        let ins = albums_in(&albums, &tracks, &[root.clone()], None);
        let plans = plan(&ins, &tracks, DEFAULT_FOLDER, DEFAULT_FILE);
        assert_eq!(plans.len(), 1);
        let p = &plans[0];
        assert_eq!(p.to_dir, root.join("Pyramid - Pyramid (2005)"));
        // the folder moves whole, then the songs into disc folders
        assert_eq!(p.moves[0], Move { from: a.clone(), to: p.to_dir.clone() });
        assert_eq!(p.moves[1].to, p.to_dir.join("Disc 1").join("Sun - Pyramid.mp3"));
        let (done, errors) = apply(&[p.moves.clone()]);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(p.to_dir.join("cover.jpg").is_file());
        assert!(p.to_dir.join("Disc 2").join("Moon - Pyramid.mp3").is_file());
        // CD1 and CD2 were left empty and taken away, and "old stuff" with them
        assert!(!p.to_dir.join("CD1").exists());
        assert!(!root.join("old stuff").exists());
        assert_eq!(moved(&tracks[1].path, &done), p.to_dir.join("Disc 2").join("Moon - Pyramid.mp3"));
        let (_, errors) = undo(&done);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(a.join("CD2/01 moon.mp3").is_file() && a.join("cover.jpg").is_file());
        assert!(!p.to_dir.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
