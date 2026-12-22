//! The music database of an iPod that iTunes looks after (iPod_Control/iTunes/iTunesDB):
//! reading its songs and playlists, adding songs and playlists the way iTunes would, and the
//! checksum ("hash58") newer iPods (Classic, Nano 3G/4G) check before they show anything.
//!
//! The file is a tree of chunks, each starting with a four-letter tag and its sizes. Only the
//! parts that change are rebuilt; everything else is written back byte for byte.
//!
//! The hash58 tables and method follow libgpod's itdb_hash58.c (Copyright (C) 2007 Christophe
//! Fergeau, based on the proof-of-concept code by wtbw; BSD-style licence), and the chunk
//! layouts follow libgpod's notes on the iTunesDB format.

use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- bytes

fn u16_at(b: &[u8], o: usize) -> u16 {
    b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).unwrap_or(0)
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0)
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    b.get(o..o + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap_or([0; 8]))).unwrap_or(0)
}
fn put16(b: &mut [u8], o: usize, v: u16) {
    if let Some(s) = b.get_mut(o..o + 2) {
        s.copy_from_slice(&v.to_le_bytes());
    }
}
fn put32(b: &mut [u8], o: usize, v: u32) {
    if let Some(s) = b.get_mut(o..o + 4) {
        s.copy_from_slice(&v.to_le_bytes());
    }
}
fn put64(b: &mut [u8], o: usize, v: u64) {
    if let Some(s) = b.get_mut(o..o + 8) {
        s.copy_from_slice(&v.to_le_bytes());
    }
}

// ---------------------------------------------------------------- chunks

#[derive(Clone, Debug)]
pub struct Chunk {
    /// the chunk's own header, tag first
    pub head: Vec<u8>,
    pub body: Body,
}

#[derive(Clone, Debug)]
pub enum Body {
    /// bytes after the header, kept as they are
    Raw(Vec<u8>),
    Kids(Vec<Chunk>),
}

/// Chunks whose insides are more chunks, after a header that gives their whole length.
const CONTAINERS: [&[u8; 4]; 7] = [b"mhbd", b"mhsd", b"mhit", b"mhyp", b"mhip", b"mhia", b"mhii"];

/// Lists ("mhlt", "mhlp", "mhla", "mhli") give a count of what follows instead of a length.
fn is_list(tag: &[u8]) -> bool {
    tag.starts_with(b"mhl")
}

fn parse(b: &[u8], o: usize, end: usize) -> Option<(Chunk, usize)> {
    if o + 12 > end || !b[o..].starts_with(b"mh") {
        return None;
    }
    let tag = &b[o..o + 4];
    let hl = u32_at(b, o + 4) as usize;
    if hl < 12 || o + hl > end {
        return None;
    }
    let head = b[o..o + hl].to_vec();
    if is_list(tag) {
        let n = u32_at(b, o + 8);
        let mut p = o + hl;
        let mut kids = Vec::with_capacity(n.min(100_000) as usize);
        for _ in 0..n {
            let (c, q) = parse(b, p, end)?;
            kids.push(c);
            p = q;
        }
        return Some((Chunk { head, body: Body::Kids(kids) }, p));
    }
    let tl = u32_at(b, o + 8) as usize;
    if tl < hl || o + tl > end {
        return None;
    }
    if CONTAINERS.iter().any(|t| t.as_slice() == tag) {
        let mut p = o + hl;
        let mut kids = vec![];
        let whole = loop {
            if p == o + tl {
                break true;
            }
            match parse(b, p, o + tl) {
                Some((c, q)) => {
                    kids.push(c);
                    p = q;
                }
                None => break false,
            }
        };
        if whole {
            return Some((Chunk { head, body: Body::Kids(kids) }, o + tl));
        }
    }
    Some((Chunk { head, body: Body::Raw(b[o + hl..o + tl].to_vec()) }, o + tl))
}

impl Chunk {
    fn new(tag: &[u8; 4], head_len: usize) -> Chunk {
        let mut head = vec![0; head_len];
        head[..4].copy_from_slice(tag);
        put32(&mut head, 4, head_len as u32);
        Chunk { head, body: Body::Kids(vec![]) }
    }
    pub fn is(&self, tag: &[u8; 4]) -> bool {
        self.head.starts_with(tag)
    }
    /// The number at `o` in the header.
    fn h32(&self, o: usize) -> u32 {
        u32_at(&self.head, o)
    }
    pub fn kids(&self) -> &[Chunk] {
        match &self.body {
            Body::Kids(k) => k,
            Body::Raw(_) => &[],
        }
    }
    fn kids_mut(&mut self) -> &mut Vec<Chunk> {
        if let Body::Raw(r) = &self.body {
            // only happens to a container that is empty
            debug_assert!(r.is_empty());
            self.body = Body::Kids(vec![]);
        }
        match &mut self.body {
            Body::Kids(k) => k,
            Body::Raw(_) => unreachable!(),
        }
    }
    /// What kind of mhod this is.
    fn mhod_type(&self) -> u32 {
        if self.is(b"mhod") { self.h32(12) } else { 0 }
    }
    fn write(&self, out: &mut Vec<u8>) {
        let start = out.len();
        out.extend_from_slice(&self.head);
        match &self.body {
            Body::Raw(r) => out.extend_from_slice(r),
            Body::Kids(k) => k.iter().for_each(|c| c.write(out)),
        }
        if is_list(&self.head[..4]) {
            let n = self.kids().len() as u32;
            put32(out, start + 8, n);
        } else {
            let n = (out.len() - start) as u32;
            put32(out, start + 8, n);
        }
    }
}

// ---------------------------------------------------------------- strings

/// The text of a string mhod: its type and the words.
fn mhod_text(c: &Chunk) -> Option<(u32, String)> {
    let ty = c.mhod_type();
    let text_type = matches!(ty, 1..=14 | 18..=31 | 200..=202 | 300) && ty != 15 && ty != 16;
    let Body::Raw(b) = &c.body else { return None };
    if !text_type || b.len() < 16 {
        return None;
    }
    let (enc, len) = (u32_at(b, 0), u32_at(b, 4) as usize);
    let s = b.get(16..16 + len)?;
    let text = if enc == 2 {
        String::from_utf8_lossy(s).into_owned()
    } else {
        let w: Vec<u16> = s.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
        String::from_utf16_lossy(&w)
    };
    Some((ty, text))
}

/// A string mhod the way iTunes writes them: UTF-16.
fn text_mhod(ty: u32, s: &str) -> Chunk {
    let w: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut c = Chunk::new(b"mhod", 24);
    put32(&mut c.head, 12, ty);
    let mut b = Vec::with_capacity(16 + w.len());
    b.extend(1u32.to_le_bytes());
    b.extend((w.len() as u32).to_le_bytes());
    b.extend(1u32.to_le_bytes());
    b.extend(0u32.to_le_bytes());
    b.extend(w);
    c.body = Body::Raw(b);
    c
}

/// The mhod under each playlist entry: where in the playlist it is.
fn position_mhod(pos: u32) -> Chunk {
    let mut c = Chunk::new(b"mhod", 24);
    put32(&mut c.head, 12, 100);
    let mut b = vec![0; 20];
    put32(&mut b, 0, pos);
    c.body = Body::Raw(b);
    c
}

// ---------------------------------------------------------------- reading

/// A song as the iPod knows it.
#[derive(Clone, Debug, Default)]
pub struct IpTrack {
    pub id: u32,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub composer: String,
    pub track: u32,
    pub disc: u32,
    pub year: u32,
    pub ms: u32,
    pub size: u32,
    pub plays: u32,
    /// 0 to 100, 20 a star
    pub rating: u8,
    /// where the file is, as the iPod writes it: ":iPod_Control:Music:F07:WVVL.m4a"
    pub location: String,
}

impl IpTrack {
    /// The file on the iPod mounted at `root`.
    pub fn file(&self, root: &Path) -> PathBuf {
        self.location.split(':').filter(|s| !s.is_empty()).fold(root.to_path_buf(), |p, s| p.join(s))
    }
    pub fn ext(&self) -> String {
        self.location.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
    }
}

/// A playlist made on the iPod or in iTunes.
#[derive(Clone, Debug)]
pub struct IpList {
    pub name: String,
    pub ids: Vec<u32>,
}

pub struct Db {
    root: Chunk,
}

/// Seconds from 1904, the Mac's start of time, which the iPod counts in.
pub fn mac_time(unix: u64) -> u32 {
    (unix + 2_082_844_800) as u32
}

impl Db {
    pub fn parse(b: &[u8]) -> Result<Db, String> {
        if !b.starts_with(b"mhbd") {
            return Err("This iPod's music list isn't one Vibes can read".into());
        }
        match parse(b, 0, b.len()) {
            Some((root, end)) if end == b.len() && matches!(root.body, Body::Kids(_)) => Ok(Db { root }),
            _ => Err("This iPod's music list looks damaged".into()),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 << 20);
        self.root.write(&mut out);
        out
    }

    /// The list inside the section of this type: 1 songs, 2 playlists, 3 playlists with
    /// podcasts, 4 albums, 5 smart playlists.
    fn list(&self, ty: u32) -> Option<&Chunk> {
        self.root.kids().iter().find(|s| s.is(b"mhsd") && s.h32(12) == ty)?.kids().first()
    }
    fn list_mut(&mut self, ty: u32) -> Option<&mut Chunk> {
        self.root.kids_mut().iter_mut().find(|s| s.is(b"mhsd") && s.h32(12) == ty)?.kids_mut().first_mut()
    }

    fn mhits(&self) -> &[Chunk] {
        self.list(1).map(|l| l.kids()).unwrap_or(&[])
    }

    pub fn tracks(&self) -> Vec<IpTrack> {
        self.mhits().iter().map(read_mhit).collect()
    }

    /// Playlists the person made (not the whole-library one, nor smart ones).
    pub fn playlists(&self) -> Vec<IpList> {
        let Some(l) = self.list(2) else { return vec![] };
        l.kids()
            .iter()
            .filter(|p| p.is(b"mhyp") && p.head.get(20) == Some(&0))
            .filter(|p| !p.kids().iter().any(|m| m.mhod_type() == 50))
            .map(|p| IpList {
                name: p.kids().iter().filter_map(mhod_text).find(|(t, _)| *t == 1).map(|(_, s)| s).unwrap_or_default(),
                ids: p.kids().iter().filter(|m| m.is(b"mhip")).map(|m| m.h32(24)).collect(),
            })
            .filter(|p| !p.ids.is_empty())
            .collect()
    }

    /// The iPod's name, which is what its whole-library playlist is called.
    pub fn name(&self) -> String {
        self.list(2)
            .and_then(|l| l.kids().iter().find(|p| p.head.get(20) == Some(&1)))
            .and_then(|p| p.kids().iter().filter_map(mhod_text).find(|(t, _)| *t == 1))
            .map(|(_, s)| s)
            .unwrap_or_else(|| "iPod".into())
    }

    /// The next free number for songs, albums and playlist entries, which iTunes counts
    /// up from one place.
    fn next_id(&self) -> u32 {
        let mut m = 0;
        for c in self.mhits() {
            m = m.max(c.h32(16));
        }
        if let Some(l) = self.list(4) {
            for c in l.kids() {
                m = m.max(c.h32(16));
            }
        }
        for ty in [2, 3, 5] {
            for p in self.list(ty).map(|l| l.kids()).unwrap_or(&[]) {
                for e in p.kids().iter().filter(|e| e.is(b"mhip")) {
                    m = m.max(e.h32(20)).max(e.h32(24));
                }
            }
        }
        m + 1
    }
}

fn read_mhit(c: &Chunk) -> IpTrack {
    let h = &c.head;
    let mut t = IpTrack {
        id: u32_at(h, 0x10),
        rating: h.get(0x1F).copied().unwrap_or(0),
        size: u32_at(h, 0x24),
        ms: u32_at(h, 0x28),
        track: u32_at(h, 0x2C),
        year: u32_at(h, 0x34),
        plays: u32_at(h, 0x50),
        disc: u32_at(h, 0x5C),
        ..Default::default()
    };
    for (ty, s) in c.kids().iter().filter_map(mhod_text) {
        match ty {
            1 => t.title = s,
            2 => t.location = s,
            3 => t.album = s,
            4 => t.artist = s,
            5 => t.genre = s,
            12 => t.composer = s,
            22 => t.album_artist = s,
            _ => {}
        }
    }
    t
}

// ---------------------------------------------------------------- adding

/// Kinds of file the iPod plays.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Mp3,
    Aac,
    Alac,
    Wav,
    Aiff,
}

impl Kind {
    /// Mp4 files can be AAC or Apple Lossless; `lossless` says which.
    pub fn of(path: &Path, lossless: bool) -> Option<Kind> {
        let e = path.extension()?.to_string_lossy().to_ascii_lowercase();
        Some(match e.as_str() {
            "mp3" => Kind::Mp3,
            "m4a" | "m4b" | "mp4" if lossless => Kind::Alac,
            "m4a" | "m4b" | "mp4" => Kind::Aac,
            "wav" => Kind::Wav,
            "aif" | "aiff" => Kind::Aiff,
            _ => return None,
        })
    }
    /// The four letters iTunes puts in the song's entry, and the two type bytes after them.
    fn marker(self) -> (u32, u8, u8) {
        let m = |s: &[u8; 4]| u32::from_be_bytes(*s);
        match self {
            Kind::Mp3 => (m(b"MP3 "), 0, 1),
            Kind::Aac => (m(b"M4A "), 1, 0),
            Kind::Alac => (m(b"M4A "), 0, 0),
            Kind::Wav => (m(b"WAV "), 0, 0),
            Kind::Aiff => (m(b"AIFF"), 0, 0),
        }
    }
    fn description(self) -> &'static str {
        match self {
            Kind::Mp3 => "MPEG audio file",
            Kind::Aac => "AAC audio file",
            Kind::Alac => "Apple Lossless audio file",
            Kind::Wav => "WAV audio file",
            Kind::Aiff => "AIFF audio file",
        }
    }
}

/// A song to put on the iPod, its file already copied to `location`.
#[derive(Clone, Debug, Default)]
pub struct NewSong {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub composer: String,
    pub track: u32,
    pub disc: u32,
    pub year: u32,
    pub ms: u32,
    pub size: u32,
    pub bitrate: u32,
    pub sample_rate: u32,
    pub kind: Option<Kind>,
    pub location: String,
}

/// Sorting the whole library for the iPod's menus: by song, artist, album, genre and composer.
const SORTS: [u32; 5] = [0x03, 0x05, 0x04, 0x07, 0x12];

impl Db {
    /// Adds the songs at the end of the list, to the whole-library playlist and to the album
    /// list, and sorts the menus again. Gives back their numbers, in order.
    pub fn add_songs(&mut self, songs: &[NewSong], now: u32, mut rnd: impl FnMut() -> u64) -> Result<Vec<u32>, String> {
        if self.list(1).is_none() {
            return Err("This iPod's music list has no songs part".into());
        }
        let mut id = self.next_id();
        let extra = self.root.h32(0x24) as u64 | (u32_at(&self.root.head, 0x28) as u64) << 32;
        let mut ids = vec![];
        for s in songs {
            let kind = s.kind.unwrap_or(Kind::Mp3);
            let (marker, t1, t2) = kind.marker();
            // the layout of an entry this iPod already has, the same kind if there is one
            let like = self.mhits().iter().find(|m| m.h32(0x18) == marker).or_else(|| self.mhits().first());
            let hl = like.map(|m| m.head.len()).unwrap_or(0x248).max(0x248);
            let mut h = vec![0u8; hl];
            if let Some(l) = like {
                // fields iTunes added after the ones known, and one it sets by kind of file
                for o in (0x1F8..hl).chain(0x90..0x92) {
                    h[o] = l.head.get(o).copied().unwrap_or(0);
                }
            }
            h[..4].copy_from_slice(b"mhit");
            put32(&mut h, 4, hl as u32);
            let dbid = rnd();
            let song_id = id;
            id += 1;
            put32(&mut h, 0x10, song_id);
            put32(&mut h, 0x14, 1);
            put32(&mut h, 0x18, marker);
            h[0x1C] = t1;
            h[0x1D] = t2;
            put32(&mut h, 0x20, now);
            put32(&mut h, 0x24, s.size);
            put32(&mut h, 0x28, s.ms);
            put32(&mut h, 0x2C, s.track);
            put32(&mut h, 0x34, s.year);
            put32(&mut h, 0x38, s.bitrate);
            put32(&mut h, 0x3C, s.sample_rate << 16);
            put32(&mut h, 0x5C, s.disc);
            put32(&mut h, 0x68, now);
            put64(&mut h, 0x70, dbid);
            put16(&mut h, 0x7E, 0xFFFF);
            h[0x88..0x8C].copy_from_slice(&(s.sample_rate as f32).to_le_bytes());
            // no artwork
            h[0xA4] = 2;
            put64(&mut h, 0xBC, s.sample_rate as u64 * s.ms as u64 / 1000);
            put32(&mut h, 0xD0, 1);
            put32(&mut h, 0x120, self.album_id(s, &mut id, dbid, &mut rnd));
            put64(&mut h, 0x124, extra);
            put32(&mut h, 0x12C, s.size);
            put64(&mut h, 0x134, 0x8080_8080_8080);
            put32(&mut h, 0x168, 1);

            let mut kids = vec![text_mhod(1, &s.title)];
            let mut add = |ty: u32, v: &str| {
                if !v.is_empty() {
                    kids.push(text_mhod(ty, v));
                }
            };
            add(4, &s.artist);
            add(22, &s.album_artist);
            add(3, &s.album);
            add(5, &s.genre);
            add(12, &s.composer);
            add(6, kind.description());
            add(2, &s.location);
            put32(&mut h, 0x0C, kids.len() as u32);
            let mhit = Chunk { head: h, body: Body::Kids(kids) };
            self.list_mut(1).map(|l| l.kids_mut().push(mhit));

            // into the whole-library playlist, in both places it is kept
            for ty in [2, 3] {
                let Some(master) = self.list_mut(ty).and_then(|l| l.kids_mut().iter_mut().find(|p| p.head.get(20) == Some(&1))) else { continue };
                let n = master.kids().iter().filter(|e| e.is(b"mhip")).count() as u32;
                master.kids_mut().push(entry(id, song_id, dbid, now, n));
                put32(&mut master.head, 16, n + 1);
                id += 1;
            }
            ids.push(song_id);
        }
        self.sort_menus();
        Ok(ids)
    }

    /// The album the song belongs to, made if it isn't there yet.
    fn album_id(&mut self, s: &NewSong, id: &mut u32, dbid: u64, rnd: &mut impl FnMut() -> u64) -> u32 {
        let artist = if s.album_artist.is_empty() { &s.artist } else { &s.album_artist };
        let Some(l) = self.list_mut(4) else { return 0 };
        for a in l.kids() {
            let mut name = None;
            let mut by = None;
            for (t, v) in a.kids().iter().filter_map(mhod_text) {
                match t {
                    200 => name = Some(v),
                    201 => by = Some(v),
                    _ => {}
                }
            }
            if name.unwrap_or_default().to_lowercase() == s.album.to_lowercase() && by.unwrap_or_default().to_lowercase() == artist.to_lowercase() {
                return a.h32(16);
            }
        }
        let mut c = Chunk::new(b"mhia", 88);
        let aid = *id;
        *id += 1;
        put32(&mut c.head, 16, aid);
        put64(&mut c.head, 20, rnd());
        put32(&mut c.head, 28, 2);
        put64(&mut c.head, 32, dbid);
        let mut kids = vec![];
        if !s.album.is_empty() {
            kids.push(text_mhod(200, &s.album));
        }
        kids.push(text_mhod(201, artist));
        kids.push(text_mhod(202, artist));
        put32(&mut c.head, 12, kids.len() as u32);
        c.body = Body::Kids(kids);
        l.kids_mut().push(c);
        aid
    }

    /// A playlist with these songs, in this order, in both places playlists are kept.
    pub fn add_playlist(&mut self, name: &str, songs: &[u32], now: u32, mut rnd: impl FnMut() -> u64) {
        let dbids: std::collections::HashMap<u32, u64> = self.mhits().iter().map(|m| (m.h32(16), u64_at(&m.head, 0x70))).collect();
        let mut id = self.next_id();
        let pid = rnd();
        // one sent before under the same name is replaced
        for ty in [2, 3] {
            if let Some(l) = self.list_mut(ty) {
                l.kids_mut().retain(|p| !(p.head.get(20) == Some(&0) && !p.kids().iter().any(|m| matches!(m.mhod_type(), 50 | 51)) && p.kids().iter().filter_map(mhod_text).any(|(t, s)| t == 1 && s == name)));
            }
        }
        for ty in [2, 3] {
            let Some(l) = self.list(ty) else { continue };
            // the look of a playlist this iPod already has, or else of its whole-library one
            let normal = |p: &&Chunk| p.head.get(20) == Some(&0) && !p.kids().iter().any(|m| matches!(m.mhod_type(), 50 | 51));
            let Some(like) = l.kids().iter().find(normal).or_else(|| l.kids().iter().find(|p| p.head.get(20) == Some(&1))) else { continue };
            let mut head = like.head.clone();
            head[20] = 0;
            put32(&mut head, 24, now);
            put64(&mut head, 28, pid);
            let mut kids = vec![text_mhod(1, name)];
            kids.extend(like.kids().iter().filter(|m| m.is(b"mhod") && !matches!(m.mhod_type(), 1 | 52 | 53)).cloned());
            put32(&mut head, 12, kids.len() as u32);
            for (i, &s) in songs.iter().enumerate() {
                kids.push(entry(id, s, dbids.get(&s).copied().unwrap_or(0), now, i as u32));
                id += 1;
            }
            put32(&mut head, 16, songs.len() as u32);
            let p = Chunk { head, body: Body::Kids(kids) };
            if let Some(l) = self.list_mut(ty) {
                l.kids_mut().push(p);
            }
        }
    }

    /// The iPod's Songs, Artists, Albums, Genres and Composers menus read the whole-library
    /// playlist through these sorted lists, so they are made again after songs come or go.
    fn sort_menus(&mut self) {
        let keys: Vec<Keys> = self.mhits().iter().map(Keys::of).collect();
        let mut made = vec![];
        for &st in &SORTS {
            let mut order: Vec<u32> = (0..keys.len() as u32).collect();
            order.sort_by(|&a, &b| keys[a as usize].cmp(&keys[b as usize], st));
            made.push(index_mhod(st, &order));
            made.push(jump_mhod(st, &order, &keys));
        }
        for ty in [2, 3] {
            let Some(master) = self.list_mut(ty).and_then(|l| l.kids_mut().iter_mut().find(|p| p.head.get(20) == Some(&1))) else { continue };
            let kids = master.kids_mut();
            let entries: Vec<Chunk> = kids.iter().filter(|c| c.is(b"mhip")).cloned().collect();
            kids.retain(|c| c.is(b"mhod") && !matches!(c.mhod_type(), 52 | 53));
            if !keys.is_empty() {
                kids.extend(made.iter().cloned());
            }
            let n = kids.len() as u32;
            kids.extend(entries);
            put32(&mut master.head, 12, n);
        }
    }
}

/// One song in a playlist.
fn entry(id: u32, song: u32, dbid: u64, now: u32, pos: u32) -> Chunk {
    let mut c = Chunk::new(b"mhip", 76);
    put32(&mut c.head, 12, 1);
    put32(&mut c.head, 20, id);
    put32(&mut c.head, 24, song);
    put32(&mut c.head, 28, now);
    put64(&mut c.head, 44, dbid);
    c.body = Body::Kids(vec![position_mhod(pos)]);
    c
}

/// What songs are sorted by.
struct Keys {
    title: String,
    artist: String,
    album: String,
    genre: String,
    composer: String,
    disc: u32,
    track: u32,
}

/// A letter without its accent, in lower case.
fn fold(c: char) -> char {
    match c {
        'à'..='å' | 'À'..='Å' => 'a',
        'ç' | 'Ç' => 'c',
        'è'..='ë' | 'È'..='Ë' => 'e',
        'ì'..='ï' | 'Ì'..='Ï' => 'i',
        'ñ' | 'Ñ' => 'n',
        'ò'..='ö' | 'ø' | 'Ò'..='Ö' | 'Ø' => 'o',
        'ù'..='ü' | 'Ù'..='Ü' => 'u',
        'ý' | 'ÿ' | 'Ý' => 'y',
        'ß' => 's',
        c => c.to_lowercase().next().unwrap_or(c),
    }
}

/// What a name is sorted by, the way iTunes does it: from its first letter or digit, without
/// a leading "The", "A" or "An" (except on artists and chosen sort names), accents left off.
/// Names starting A to Z come first, then everything else (digits, other writing), then no
/// name at all, which is what the first character says.
fn key(s: &str) -> String {
    sort_key(s, true)
}

fn sort_key(s: &str, articles: bool) -> String {
    let skip = |s: &str| s.trim_start_matches(|c: char| !c.is_alphanumeric()).to_string();
    let mut k: String = skip(s).chars().map(fold).collect();
    if k.is_empty() {
        return "2".into();
    }
    for a in ["the ", "a ", "an "].iter().filter(|_| articles) {
        if let Some(rest) = k.strip_prefix(a) {
            if rest.chars().any(char::is_alphanumeric) {
                k = skip(rest);
            }
            break;
        }
    }
    let first = if k.starts_with(|c: char| c.is_ascii_lowercase()) { '0' } else { '1' };
    format!("{first}{k}")
}

impl Keys {
    /// A song's own sort names, where iTunes gave it some, else its names.
    fn of(m: &Chunk) -> Keys {
        let mut f: std::collections::HashMap<u32, String> = m.kids().iter().filter_map(mhod_text).collect();
        // iTunes leaves "The" on artists that have no sort name of their own
        let mut pick = |sort: u32, plain: u32| match f.remove(&sort).filter(|s| !s.is_empty()) {
            Some(s) => sort_key(&s, false),
            None => sort_key(f.get(&plain).map(String::as_str).unwrap_or(""), plain != 4),
        };
        let (title, artist, album, composer) = (pick(27, 1), pick(23, 4), pick(28, 3), pick(30, 12));
        Keys { title, artist, album, composer, genre: key(f.get(&5).map(String::as_str).unwrap_or("")), disc: u32_at(&m.head, 0x5C), track: u32_at(&m.head, 0x2C) }
    }
    fn field(&self, st: u32) -> &str {
        match st {
            0x03 => &self.title,
            0x04 => &self.album,
            0x05 => &self.artist,
            0x07 => &self.genre,
            _ => &self.composer,
        }
    }
    fn cmp(&self, o: &Keys, st: u32) -> std::cmp::Ordering {
        let within = || self.album.cmp(&o.album).then(self.disc.cmp(&o.disc)).then(self.track.cmp(&o.track)).then(self.title.cmp(&o.title));
        match st {
            0x03 => self.title.cmp(&o.title),
            0x04 => within(),
            0x05 => self.artist.cmp(&o.artist).then_with(within),
            0x07 => self.genre.cmp(&o.genre).then(self.artist.cmp(&o.artist)).then_with(within),
            _ => self.composer.cmp(&o.composer).then_with(within),
        }
    }
}

/// The letter a sort key is filed under in the iPod's jump list: A to Z, and '0' for
/// everything else.
fn letter(k: &str) -> u16 {
    let mut c = k.chars();
    match (c.next(), c.next()) {
        (Some('0'), Some(l)) => l.to_ascii_uppercase() as u16,
        (Some('2'), _) => 0,
        _ => b'0' as u16,
    }
}

fn index_mhod(st: u32, order: &[u32]) -> Chunk {
    let mut c = Chunk::new(b"mhod", 24);
    put32(&mut c.head, 12, 52);
    let mut b = vec![0u8; 48];
    put32(&mut b, 0, st);
    put32(&mut b, 4, order.len() as u32);
    for &i in order {
        b.extend(i.to_le_bytes());
    }
    c.body = Body::Raw(b);
    c
}

fn jump_mhod(st: u32, order: &[u32], keys: &[Keys]) -> Chunk {
    let mut groups: Vec<(u16, u32, u32)> = vec![];
    for (pos, &i) in order.iter().enumerate() {
        let l = letter(keys[i as usize].field(st));
        match groups.last_mut() {
            Some(g) if g.0 == l => g.2 += 1,
            _ => groups.push((l, pos as u32, 1)),
        }
    }
    let mut c = Chunk::new(b"mhod", 24);
    put32(&mut c.head, 12, 53);
    let mut b = vec![0u8; 16];
    put32(&mut b, 0, st);
    put32(&mut b, 4, groups.len() as u32);
    for (l, start, n) in groups {
        b.extend((l as u32).to_le_bytes());
        b.extend(start.to_le_bytes());
        b.extend(n.to_le_bytes());
    }
    c.body = Body::Raw(b);
    c
}

// ---------------------------------------------------------------- play counts

/// The iPod counts plays in a file of its own ("Play Counts"), one entry per song in the
/// order of the music list, until iTunes collects them. Entries for the new songs are added
/// at its end so the counts already there stay with their songs.
pub fn grow_play_counts(b: &mut Vec<u8>, songs_before: usize, added: usize) -> bool {
    if !b.starts_with(b"mhdp") {
        return false;
    }
    let (hl, el, n) = (u32_at(b, 4) as usize, u32_at(b, 8) as usize, u32_at(b, 12) as usize);
    if n != songs_before || b.len() != hl + el * n || el == 0 {
        return false;
    }
    b.resize(b.len() + el * added, 0);
    put32(b, 12, (n + added) as u32);
    true
}

// ---------------------------------------------------------------- checksum

/// SHA-1, enough for the iPod's checksum.
pub fn sha1(parts: &[&[u8]]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let total: usize = parts.iter().map(|p| p.len()).sum();
    let mut block = [0u8; 64];
    let mut fill = 0;
    let run = |block: &[u8; 64], h: &mut [u32; 5]| {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = *h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    };
    let feed = |data: &[u8], block: &mut [u8; 64], fill: &mut usize, h: &mut [u32; 5]| {
        for &byte in data {
            block[*fill] = byte;
            *fill += 1;
            if *fill == 64 {
                run(block, h);
                *fill = 0;
            }
        }
    };
    for p in parts {
        feed(p, &mut block, &mut fill, &mut h);
    }
    let mut tail = vec![0x80u8];
    let pad = (55usize.wrapping_sub(total % 64)) % 64;
    tail.extend(std::iter::repeat_n(0, pad));
    tail.extend(((total as u64) * 8).to_be_bytes());
    feed(&tail, &mut block, &mut fill, &mut h);
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

const TABLE1: [u8; 256] = [
    0x63, 0x7C, 0x77, 0x7B, 0xF2, 0x6B, 0x6F, 0xC5, 0x30, 0x01, 0x67, 0x2B, 0xFE, 0xD7, 0xAB, 0x76, 0xCA, 0x82, 0xC9, 0x7D, 0xFA, 0x59, 0x47, 0xF0, 0xAD, 0xD4, 0xA2, 0xAF, 0x9C, 0xA4, 0x72, 0xC0, 0xB7, 0xFD, 0x93, 0x26, 0x36, 0x3F, 0xF7, 0xCC, 0x34, 0xA5, 0xE5, 0xF1, 0x71, 0xD8, 0x31, 0x15, 0x04, 0xC7, 0x23, 0xC3, 0x18, 0x96, 0x05, 0x9A, 0x07, 0x12, 0x80, 0xE2, 0xEB, 0x27, 0xB2, 0x75, 0x09, 0x83, 0x2C, 0x1A, 0x1B, 0x6E, 0x5A, 0xA0, 0x52, 0x3B, 0xD6, 0xB3, 0x29, 0xE3, 0x2F, 0x84, 0x53, 0xD1, 0x00, 0xED, 0x20, 0xFC, 0xB1, 0x5B, 0x6A, 0xCB, 0xBE, 0x39, 0x4A, 0x4C, 0x58, 0xCF, 0xD0, 0xEF, 0xAA, 0xFB, 0x43, 0x4D, 0x33, 0x85, 0x45, 0xF9, 0x02, 0x7F, 0x50, 0x3C, 0x9F, 0xA8, 0x51, 0xA3, 0x40, 0x8F, 0x92, 0x9D, 0x38, 0xF5, 0xBC, 0xB6, 0xDA, 0x21, 0x10, 0xFF, 0xF3, 0xD2, 0xCD, 0x0C, 0x13, 0xEC, 0x5F, 0x97, 0x44, 0x17, 0xC4, 0xA7, 0x7E, 0x3D, 0x64, 0x5D, 0x19, 0x73, 0x60, 0x81, 0x4F, 0xDC, 0x22, 0x2A, 0x90, 0x88, 0x46, 0xEE, 0xB8, 0x14, 0xDE, 0x5E, 0x0B, 0xDB, 0xE0, 0x32, 0x3A, 0x0A, 0x49, 0x06, 0x24, 0x5C, 0xC2, 0xD3, 0xAC, 0x62, 0x91, 0x95, 0xE4, 0x79, 0xE7, 0xC8, 0x37, 0x6D, 0x8D, 0xD5, 0x4E, 0xA9, 0x6C, 0x56, 0xF4, 0xEA, 0x65, 0x7A, 0xAE, 0x08, 0xBA, 0x78, 0x25, 0x2E, 0x1C, 0xA6, 0xB4, 0xC6, 0xE8, 0xDD, 0x74, 0x1F, 0x4B, 0xBD, 0x8B, 0x8A, 0x70, 0x3E, 0xB5, 0x66, 0x48, 0x03, 0xF6, 0x0E, 0x61, 0x35, 0x57, 0xB9, 0x86, 0xC1, 0x1D, 0x9E, 0xE1, 0xF8, 0x98, 0x11, 0x69, 0xD9, 0x8E, 0x94, 0x9B, 0x1E, 0x87, 0xE9, 0xCE, 0x55, 0x28, 0xDF, 0x8C, 0xA1, 0x89, 0x0D, 0xBF, 0xE6, 0x42, 0x68, 0x41, 0x99, 0x2D, 0x0F, 0xB0, 0x54, 0xBB, 0x16,
];

/// TABLE1 undone: TABLE2[TABLE1[x]] == x.
fn table2() -> [u8; 256] {
    let mut t = [0u8; 256];
    for (i, &v) in TABLE1.iter().enumerate() {
        t[v as usize] = i as u8;
    }
    t
}

const FIXED: [u8; 18] = [0x67, 0x23, 0xFE, 0x30, 0x45, 0x33, 0xF8, 0x90, 0x99, 0x21, 0x07, 0xC1, 0xD0, 0x12, 0xB2, 0xA1, 0x07, 0x81];

fn hash58_key(guid: &[u8; 8]) -> [u8; 20] {
    fn gcd(mut a: u32, mut b: u32) -> u32 {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    }
    let t2 = table2();
    let mut y = [0u8; 16];
    for i in 0..4 {
        let (a, b) = (guid[2 * i] as u32, guid[2 * i + 1] as u32);
        let c = if a == 0 || b == 0 { 1 } else { a * b / gcd(a, b) };
        let (hi, lo) = (((c >> 8) & 0xFF) as usize, (c & 0xFF) as usize);
        y[4 * i..4 * i + 4].copy_from_slice(&[TABLE1[hi], t2[hi], TABLE1[lo], t2[lo]]);
    }
    sha1(&[&FIXED, &y])
}

/// Whether this music list carries the hash58 checksum.
pub fn uses_hash58(db: &[u8]) -> bool {
    u16_at(db, 0x30) == 1
}

/// The checksum of a whole music list for the iPod with this FireWire GUID.
pub fn hash58(db: &[u8], guid: &[u8; 8]) -> [u8; 20] {
    let mut b = db.to_vec();
    for r in [0x18..0x20, 0x32..0x46, 0x58..0x6C] {
        b[r].fill(0);
    }
    let mut k = [0u8; 64];
    k[..20].copy_from_slice(&hash58_key(guid));
    let ipad: Vec<u8> = k.iter().map(|x| x ^ 0x36).collect();
    let opad: Vec<u8> = k.iter().map(|x| x ^ 0x5C).collect();
    let inner = sha1(&[&ipad, &b]);
    sha1(&[&opad, &inner])
}

/// Writes the checksum into the music list.
pub fn sign(db: &mut [u8], guid: &[u8; 8]) {
    let h = hash58(db, guid);
    db[0x58..0x6C].copy_from_slice(&h);
}

/// Whether the checksum in the music list is the one for this GUID: how the right GUID is
/// told from others this computer has seen.
pub fn signed_by(db: &[u8], guid: &[u8; 8]) -> bool {
    db.len() > 0x6C && db[0x58..0x6C].iter().any(|&b| b != 0) && hash58(db, guid) == db[0x58..0x6C]
}

/// "000A2700139FE5CE" or "0x000A..." as the 8 bytes it stands for.
pub fn parse_guid(s: &str) -> Option<[u8; 8]> {
    let s = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    if s.len() < 16 || !s.is_char_boundary(16) {
        return None;
    }
    let mut g = [0u8; 8];
    for (i, b) in g.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn sha1_matches_known_answers() {
        assert_eq!(hex(&sha1(&[b"abc"])), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(&sha1(&[b""])), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        let long = vec![b'a'; 1000];
        assert_eq!(hex(&sha1(&[&long[..300], &long[300..]])), hex(&sha1(&[&long])));
        assert_eq!(hex(&sha1(&[b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"])), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    }

    #[test]
    fn table2_undoes_table1() {
        let t2 = table2();
        assert_eq!(t2[0x63], 0x00);
        assert_eq!(t2[0x7C], 0x01);
        assert_eq!(&t2[..4], &[0x52, 0x09, 0x6A, 0xD5]);
    }

    #[test]
    fn guids_are_read_with_or_without_0x() {
        assert_eq!(parse_guid("0x000A2700139FE5CE"), Some([0x00, 0x0A, 0x27, 0x00, 0x13, 0x9F, 0xE5, 0xCE]));
        assert_eq!(parse_guid("000a2700139fe5ce"), parse_guid("000A2700139FE5CE"));
        assert_eq!(parse_guid("12"), None);
    }

    #[test]
    fn names_sort_the_way_itunes_sorts_them() {
        let mut names = ["The Who", "Zappa", "Élan", "a-ha", "1999", "ヨルシカ", "\"Heroes\"", "An", "abba"];
        names.sort_by_key(|n| key(n));
        assert_eq!(names, ["a-ha", "abba", "An", "Élan", "\"Heroes\"", "The Who", "Zappa", "1999", "ヨルシカ"]);
        assert_eq!(letter(&key("Élan")), b'E' as u16);
        assert_eq!(letter(&key("The Who")), b'W' as u16);
        assert_eq!(letter(&key("1999")), b'0' as u16);
        assert_eq!(letter(&key("ヨルシカ")), b'0' as u16);
        assert_eq!(letter(&key("")), 0);
        assert!(key("") > key("ヨルシカ"));
        assert_eq!(sort_key("The Who", false), "0the who");
    }

    #[test]
    fn play_counts_grow_only_when_they_fit() {
        let mut b = b"mhdp".to_vec();
        b.extend(16u32.to_le_bytes());
        b.extend(4u32.to_le_bytes());
        b.extend(2u32.to_le_bytes());
        b.extend([1, 0, 0, 0, 2, 0, 0, 0]);
        let mut c = b.clone();
        assert!(grow_play_counts(&mut c, 2, 3));
        assert_eq!(c.len(), 16 + 4 * 5);
        assert_eq!(u32_at(&c, 12), 5);
        assert_eq!(&c[16..24], &[1, 0, 0, 0, 2, 0, 0, 0]);
        assert!(!grow_play_counts(&mut b, 7, 3));
    }

    /// A small library made from nothing: tracks, albums and the two playlist lists with a
    /// whole-library playlist, the way an iPod has them.
    fn tiny_db() -> Vec<u8> {
        let mut root = Chunk::new(b"mhbd", 0xF4);
        put32(&mut root.head, 0x10, 0x73);
        put16(&mut root.head, 0x30, 1);
        let section = |ty: u32, list: Chunk| {
            let mut s = Chunk::new(b"mhsd", 96);
            put32(&mut s.head, 12, ty);
            s.body = Body::Kids(vec![list]);
            s
        };
        let master = || {
            let mut p = Chunk::new(b"mhyp", 184);
            p.head[20] = 1;
            p.body = Body::Kids(vec![text_mhod(1, "Test iPod")]);
            put32(&mut p.head, 12, 1);
            p
        };
        let mut plists = Chunk::new(b"mhlp", 92);
        plists.body = Body::Kids(vec![master()]);
        root.body = Body::Kids(vec![section(4, Chunk::new(b"mhla", 92)), section(1, Chunk::new(b"mhlt", 92)), section(3, plists.clone()), section(2, plists)]);
        put32(&mut root.head, 0x14, 4);
        let mut out = vec![];
        root.write(&mut out);
        out
    }

    fn song(title: &str, artist: &str, album: &str, n: u32) -> NewSong {
        NewSong { title: title.into(), artist: artist.into(), album: album.into(), track: n, ms: 180_000, size: 4_000_000, bitrate: 256, sample_rate: 44100, kind: Some(Kind::Aac), location: format!(":iPod_Control:Music:F00:S{n:03}.m4a"), ..Default::default() }
    }

    #[test]
    fn songs_added_are_read_back_with_their_albums_and_menus() {
        let mut db = Db::parse(&tiny_db()).unwrap();
        let mut r = 0u64;
        let rnd = || {
            r += 0x1234_5678_9ABC;
            r
        };
        let ids = db.add_songs(&[song("Bravo", "The Zebras", "Stripes", 2), song("Alpha", "Apples", "Fruit", 1), song("Charlie", "The Zebras", "Stripes", 1)], 3_900_000_000, rnd).unwrap();
        assert_eq!(ids.len(), 3);
        let bytes = db.to_bytes();
        let db = Db::parse(&bytes).unwrap();
        // written and read back the same
        assert_eq!(db.to_bytes(), bytes);
        let t = db.tracks();
        assert_eq!(t.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Bravo", "Alpha", "Charlie"]);
        assert_eq!(t.iter().map(|t| t.id).collect::<Vec<_>>(), ids);
        assert_eq!(t[0].file(Path::new("X")), Path::new("X").join("iPod_Control").join("Music").join("F00").join("S002.m4a"));
        assert_eq!(db.name(), "Test iPod");
        // two albums, the Zebras' one shared
        let albums = db.list(4).unwrap().kids();
        assert_eq!(albums.len(), 2);
        let aid = |i: usize| db.mhits()[i].h32(0x120);
        assert_eq!(aid(0), aid(2));
        assert_ne!(aid(0), aid(1));
        // every number used once
        let mut all: Vec<u32> = ids.clone();
        all.extend(albums.iter().map(|a| a.h32(16)));
        for ty in [2, 3] {
            let master = &db.list(ty).unwrap().kids()[0];
            let entries: Vec<&Chunk> = master.kids().iter().filter(|e| e.is(b"mhip")).collect();
            assert_eq!(entries.iter().map(|e| e.h32(24)).collect::<Vec<_>>(), ids);
            assert_eq!(master.h32(16), 3);
            all.extend(entries.iter().map(|e| e.h32(20)));
            // title + five index and jump lists
            assert_eq!(master.h32(12), 11);
            let idx = |st: u32| -> Vec<u32> {
                let m = master.kids().iter().find(|m| m.mhod_type() == 52 && matches!(&m.body, Body::Raw(b) if u32_at(b, 0) == st)).unwrap();
                let Body::Raw(b) = &m.body else { unreachable!() };
                assert_eq!(u32_at(b, 4), 3);
                (0..3).map(|i| u32_at(b, 48 + 4 * i)).collect()
            };
            // by song: Alpha, Bravo, Charlie; by artist: Apples, then The Zebras by track
            assert_eq!(idx(0x03), [1, 0, 2]);
            assert_eq!(idx(0x05), [1, 2, 0]);
        }
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n);
    }

    #[test]
    fn playlists_added_hold_their_songs_in_order() {
        let mut db = Db::parse(&tiny_db()).unwrap();
        let mut r = 7u64;
        let mut rnd = || {
            r = r.wrapping_mul(6364136223846793005).wrapping_add(1);
            r
        };
        let ids = db.add_songs(&[song("One", "X", "Y", 1), song("Two", "X", "Y", 2)], 1, &mut rnd).unwrap();
        db.add_playlist("Road trip", &[ids[1], ids[0]], 1, &mut rnd);
        let db = Db::parse(&db.to_bytes()).unwrap();
        let p = db.playlists();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].name, "Road trip");
        assert_eq!(p[0].ids, [ids[1], ids[0]]);
        // sent again, it takes the place of the first
        let mut db = db;
        db.add_playlist("Road trip", &[ids[0]], 2, &mut rnd);
        let db = Db::parse(&db.to_bytes()).unwrap();
        assert_eq!(db.playlists().len(), 1);
        assert_eq!(db.playlists()[0].ids, [ids[0]]);
        assert_eq!(db.list(3).unwrap().kids().len(), 2);
    }

    #[test]
    fn checksum_changes_with_the_music_list_and_is_recognised() {
        let mut b = tiny_db();
        let g = parse_guid("000A2700139FE5CE").unwrap();
        sign(&mut b, &g);
        assert!(signed_by(&b, &g));
        assert!(!signed_by(&b, &parse_guid("000A2700139FE5CF").unwrap()));
        // the id fields don't count, the rest does
        let mut c = b.clone();
        c[0x18] ^= 1;
        assert!(signed_by(&c, &g));
        c[0x100] ^= 1;
        assert!(!signed_by(&c, &g));
    }

    /// Against a real iPod's music list: VIBES_IPOD_DB=path and VIBES_IPOD_GUID=hex.
    #[test]
    #[ignore]
    fn a_real_music_list() {
        let (Ok(p), Ok(g)) = (std::env::var("VIBES_IPOD_DB"), std::env::var("VIBES_IPOD_GUID")) else { return };
        let b = std::fs::read(p).unwrap();
        let g = parse_guid(&g).unwrap();
        assert!(signed_by(&b, &g), "checksum");
        let mut db = Db::parse(&b).unwrap();
        assert!(db.to_bytes() == b, "read and written back the same");
        let before = db.tracks();
        println!("{} songs, {} playlists, named {}", before.len(), db.playlists().len(), db.name());
        let ids = db.add_songs(&[song("Vibes test", "Vibes", "Vibes test album", 1)], 3_900_000_000, || 42).unwrap();
        let mut out = db.to_bytes();
        sign(&mut out, &g);
        let again = Db::parse(&out).unwrap();
        let after = again.tracks();
        assert_eq!(after.len(), before.len() + 1);
        assert_eq!(after.last().unwrap().id, ids[0]);
        for (a, b) in before.iter().zip(&after) {
            assert_eq!((a.id, &a.title, &a.location), (b.id, &b.title, &b.location));
        }
        assert!(signed_by(&out, &g));
        if let Ok(o) = std::env::var("VIBES_IPOD_OUT") {
            std::fs::write(o, &out).unwrap();
        }
    }
}
