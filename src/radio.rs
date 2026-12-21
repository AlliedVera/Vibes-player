//! Internet radio: the stations (radio-browser.info, a free directory kept by its listeners), and
//! playing them. A stream comes in through curl like everything else Vibes gets from the
//! internet, is decoded on a thread of its own and handed to the speakers from a buffer, so a
//! slow connection never holds up the sound of anything else.

use super::*;
use rodio::source::UniformSourceIterator;
use rodio::{ChannelCount, Decoder, SampleRate};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::mpsc::channel;
use std::sync::Mutex;

pub const FM_LOW: f32 = 87.5;
pub const FM_HIGH: f32 = 108.0;
/// Room between two saved stations on the frequency dial.
const FM_APART: f32 = 0.4;

const RATE: u32 = 48_000;
/// Heard before a station starts: enough to ride out small hiccups.
const LEAD: usize = RATE as usize * 2 * 6 / 5;
/// Most kept waiting.
const FULL: usize = RATE as usize * 2 * 12;

// ------------------------------------------------------------------ stations

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Station {
    /// the directory's name for it; the address for the ones that come with Vibes
    pub id: String,
    pub name: String,
    pub url: String,
    pub tags: String,
    pub country: String,
    pub codec: String,
    pub bitrate: u32,
    pub icon: String,
}

impl Station {
    /// "Jazz · France · MP3 128k", leaving out what isn't known.
    pub fn about(&self) -> String {
        let tag = self.tags.split(',').map(str::trim).find(|t| !t.is_empty()).map(|t| {
            let mut c = t.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        });
        let kind = match (self.codec.is_empty(), self.bitrate) {
            (true, _) => None,
            (_, 0) => Some(self.codec.clone()),
            (_, b) => Some(format!("{} {b}k", self.codec)),
        };
        [tag, Some(short_country(&self.country)).filter(|c| !c.is_empty()), kind].into_iter().flatten().collect::<Vec<_>>().join("  ·  ")
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Fav {
    pub station: Station,
    /// where it sits on the frequency dial, in MHz
    pub freq: f32,
}

/// What is remembered about the radio.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct RadioCfg {
    /// the player shows the radio instead of the albums
    pub on: bool,
    /// the dial holds the saved stations at their frequencies, otherwise every station found
    pub fm: bool,
    pub favs: Vec<Fav>,
    pub last: Option<Station>,
    /// where the frequency dial was left
    pub at: f32,
    pub country: String,
    pub genre: String,
    /// static between the stations while turning the dial
    pub hiss: bool,
}

impl Default for RadioCfg {
    fn default() -> Self {
        Self { on: false, fm: false, favs: vec![], last: None, at: 98.0, country: String::new(), genre: String::new(), hiss: true }
    }
}

impl RadioCfg {
    pub fn fav(&self, id: &str) -> Option<usize> {
        self.favs.iter().position(|f| f.station.id == id)
    }

    /// Frequencies go in steps of 0.1 MHz.
    pub fn snap(f: f32) -> f32 {
        ((f * 10.0).round() / 10.0).clamp(FM_LOW, FM_HIGH)
    }

    /// The free spot nearest to `want`, leaving out the station with `id` itself.
    pub fn free_near(&self, want: f32, id: &str) -> f32 {
        let taken: Vec<f32> = self.favs.iter().filter(|f| f.station.id != id).map(|f| f.freq).collect();
        let free = |f: f32| taken.iter().all(|t| (t - f).abs() > FM_APART - 0.05);
        let want = Self::snap(want);
        let steps = ((FM_HIGH - FM_LOW) * 10.0) as i32;
        // when the band is so full that nothing is free, sharing a spot is better than losing the station
        (0..=steps)
            .flat_map(|k| [want + k as f32 * 0.1, want - k as f32 * 0.1])
            .filter(|f| (FM_LOW + 0.2..=FM_HIGH - 0.2).contains(f))
            .map(Self::snap)
            .find(|f| free(*f))
            .unwrap_or(want)
    }

    /// Saves a station, on a frequency of its own that is always the same first guess for it.
    pub fn add(&mut self, s: &Station) -> f32 {
        if let Some(i) = self.fav(&s.id) {
            return self.favs[i].freq;
        }
        let h = s.id.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
        let freq = self.free_near(88.5 + (h % 186) as f32 / 10.0, &s.id);
        self.favs.push(Fav { station: s.clone(), freq });
        self.sort();
        freq
    }

    pub fn sort(&mut self) {
        self.favs.sort_by(|a, b| a.freq.total_cmp(&b.freq));
    }

    /// The saved station the dial is on: the nearest within reach.
    pub fn at_freq(&self, f: f32, reach: f32) -> Option<usize> {
        self.favs.iter().enumerate().map(|(i, s)| (i, (s.freq - f).abs())).filter(|(_, d)| *d <= reach).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    }
}

/// Stations that are always there, for when the directory can't be reached.
pub fn built_in() -> Vec<Station> {
    [
        ("Radio Paradise", "https://stream.radioparadise.com/mp3-128", "eclectic", "The United States Of America", "MP3", 128),
        ("SomaFM Groove Salad", "https://ice1.somafm.com/groovesalad-128-mp3", "ambient", "The United States Of America", "MP3", 128),
        ("SomaFM Drone Zone", "https://ice1.somafm.com/dronezone-128-mp3", "ambient", "The United States Of America", "MP3", 128),
        ("SomaFM Underground 80s", "https://ice1.somafm.com/u80s-128-mp3", "80s", "The United States Of America", "MP3", 128),
        ("SomaFM Left Coast 70s", "https://ice1.somafm.com/seventies-128-mp3", "70s", "The United States Of America", "MP3", 128),
        ("SomaFM Indie Pop Rocks", "https://ice1.somafm.com/indiepop-128-mp3", "indie", "The United States Of America", "MP3", 128),
        ("SomaFM Secret Agent", "https://ice1.somafm.com/secretagent-128-mp3", "lounge", "The United States Of America", "MP3", 128),
        ("SomaFM Beat Blender", "https://ice1.somafm.com/beatblender-128-mp3", "house", "The United States Of America", "MP3", 128),
        ("SomaFM DEF CON Radio", "https://ice1.somafm.com/defcon-128-mp3", "electronic", "The United States Of America", "MP3", 128),
        ("SomaFM Boot Liquor", "https://ice1.somafm.com/bootliquor-128-mp3", "country", "The United States Of America", "MP3", 128),
        ("KEXP 90.3", "https://kexp.streamguys1.com/kexp160.aac", "alternative", "The United States Of America", "AAC", 160),
        ("WFMU", "https://stream0.wfmu.org/freeform-128k", "freeform", "The United States Of America", "MP3", 128),
        ("FIP", "https://icecast.radiofrance.fr/fip-midfi.mp3", "eclectic", "France", "MP3", 128),
        ("France Musique", "https://icecast.radiofrance.fr/francemusique-midfi.mp3", "classical", "France", "MP3", 128),
        ("Radio Swiss Jazz", "https://stream.srg-ssr.ch/m/rsj/mp3_128", "jazz", "Switzerland", "MP3", 128),
        ("Radio Swiss Classic", "https://stream.srg-ssr.ch/m/rsc_de/mp3_128", "classical", "Switzerland", "MP3", 128),
        ("Radio Swiss Pop", "https://stream.srg-ssr.ch/m/rsp/mp3_128", "pop", "Switzerland", "MP3", 128),
        ("Classic FM", "https://media-ice.musicradio.com/ClassicFMMP3", "classical", "The United Kingdom", "MP3", 128),
        ("Nightride FM", "https://stream.nightride.fm/nightride.mp3", "synthwave", "", "MP3", 320),
        ("Nightwave Plaza", "https://radio.plaza.one/mp3", "vaporwave", "", "MP3", 128),
        ("dublab", "https://dublab.out.airtime.pro/dublab_a", "eclectic", "The United States Of America", "MP3", 192),
    ]
    .map(|(name, url, tags, country, codec, bitrate)| Station { id: url.into(), name: name.into(), url: url.into(), tags: tags.into(), country: country.into(), codec: codec.into(), bitrate, icon: String::new() })
    .into()
}

/// The directory gives countries their full official names; the usual one says enough.
fn short_country(name: &str) -> String {
    let n = name.strip_prefix("The ").unwrap_or(name);
    for (long, usual) in [("United States", "USA"), ("United Kingdom", "UK"), ("Russian", "Russia"), ("Netherlands", "Netherlands"), ("Islamic Republic Of Iran", "Iran"), ("Bolivarian", "Venezuela")] {
        if n.starts_with(long) {
            return usual.into();
        }
    }
    n.into()
}

/// Country codes the directory knows, with the names shown.
pub const COUNTRIES: &[(&str, &str)] = &[
    ("", "All countries"), ("AR", "Argentina"), ("AU", "Australia"), ("AT", "Austria"), ("BE", "Belgium"), ("BR", "Brazil"), ("BG", "Bulgaria"), ("CA", "Canada"), ("CL", "Chile"),
    ("CN", "China"), ("CO", "Colombia"), ("HR", "Croatia"), ("CZ", "Czechia"), ("DK", "Denmark"), ("EE", "Estonia"), ("FI", "Finland"), ("FR", "France"), ("DE", "Germany"), ("GR", "Greece"),
    ("HU", "Hungary"), ("IS", "Iceland"), ("IN", "India"), ("ID", "Indonesia"), ("IE", "Ireland"), ("IL", "Israel"), ("IT", "Italy"), ("JP", "Japan"), ("LV", "Latvia"), ("LT", "Lithuania"),
    ("MX", "Mexico"), ("NL", "Netherlands"), ("NZ", "New Zealand"), ("NO", "Norway"), ("PH", "Philippines"), ("PL", "Poland"), ("PT", "Portugal"), ("RO", "Romania"), ("RS", "Serbia"),
    ("SK", "Slovakia"), ("SI", "Slovenia"), ("ZA", "South Africa"), ("KR", "South Korea"), ("ES", "Spain"), ("SE", "Sweden"), ("CH", "Switzerland"), ("TR", "Turkey"), ("UA", "Ukraine"),
    ("GB", "United Kingdom"), ("US", "United States"),
];

pub const GENRES: &[&str] = &[
    "", "60s", "70s", "80s", "90s", "alternative", "ambient", "blues", "chillout", "christmas", "classic rock", "classical", "country", "dance", "disco", "drum and bass", "electronic", "folk", "funk", "hip hop",
    "house", "indie", "jazz", "latin", "lofi", "lounge", "metal", "news", "oldies", "pop", "punk", "reggae", "rock", "soul", "soundtrack", "synthwave", "talk", "techno", "trance",
];

/// Text from outside as one plain line of a sane length.
fn tidy_text(s: &str, max: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') { ' ' } else { c }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

fn web_address(s: &str) -> bool {
    let l = s.trim().to_ascii_lowercase();
    (l.starts_with("http://") || l.starts_with("https://")) && l.len() < 2000 && !s.contains(char::is_whitespace)
}

/// The directory's answer as stations Vibes can play, each only once.
pub fn read_list(body: &[u8]) -> Result<Vec<Station>, String> {
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|e| format!("unexpected answer: {e}"))?;
    let list = v.as_array().ok_or("unexpected answer")?;
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for s in list {
        let text = |k: &str, max| tidy_text(s[k].as_str().unwrap_or(""), max);
        let codec = text("codec", 12).to_uppercase();
        // what the decoder knows; streams in pieces (HLS) are something else altogether
        if !matches!(codec.as_str(), "MP3" | "AAC" | "AAC+") || s["hls"].as_i64().unwrap_or(0) != 0 {
            continue;
        }
        let url = ["url_resolved", "url"].iter().filter_map(|k| s[*k].as_str()).map(str::trim).find(|u| web_address(u)).unwrap_or("").to_string();
        let name = text("name", 80);
        if url.is_empty() || name.is_empty() || !seen.insert(url.clone()) || !seen.insert(name.to_lowercase()) {
            continue;
        }
        let icon = s["favicon"].as_str().filter(|u| web_address(u)).unwrap_or("").trim().to_string();
        out.push(Station { id: text("stationuuid", 64), name, url, tags: text("tags", 120), country: text("country", 60), codec, bitrate: s["bitrate"].as_u64().unwrap_or(0).min(9999) as u32, icon });
    }
    Ok(out)
}

/// The best known stations that fit, most listened to first.
fn look_up(text: &str, country: &str, genre: &str) -> Result<Vec<Station>, String> {
    let mut q = String::from("/json/stations/search?limit=250&hidebroken=true&order=clickcount&reverse=true");
    for (k, v) in [("name", text.trim()), ("countrycode", country), ("tag", genre)] {
        if !v.is_empty() {
            q.push_str(&format!("&{k}={}", net::enc(v)));
        }
    }
    let mut last = String::from("no answer");
    for host in ["de1", "fi1", "de2", "all"] {
        match net::get_quick(&format!("https://{host}.api.radio-browser.info{q}")) {
            Ok(b) => return read_list(&b),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Asks the directory on a thread of its own, one question at a time.
#[derive(Default)]
pub struct Finder {
    job: Option<Receiver<Result<Vec<Station>, String>>>,
    pub error: String,
}

impl Finder {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn ask(&mut self, ctx: &egui::Context, text: &str, country: &str, genre: &str) {
        let (tx, rx) = channel();
        let (text, country, genre, ctx) = (text.to_string(), country.to_string(), genre.to_string(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(look_up(&text, &country, &genre));
            ctx.request_repaint();
        });
        // an earlier question's answer has nowhere to go any more
        self.job = Some(rx);
        self.error.clear();
    }

    pub fn poll(&mut self) -> Option<Vec<Station>> {
        let r = self.job.as_ref()?.try_recv().ok()?;
        self.job = None;
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                self.error = e;
                None
            }
        }
    }
}

// ------------------------------------------------------------------ playing

#[derive(Clone, PartialEq, Debug, Default)]
pub enum Status {
    #[default]
    Off,
    Connecting,
    Buffering,
    Playing,
    Failed(String),
}

/// What the decoding thread, the speakers and the screen share.
pub struct Link {
    /// sound ready to be heard, stereo at RATE
    ready: Mutex<VecDeque<f32>>,
    /// goes up with every tuning, so an old station's thread knows to stop
    turn: AtomicU64,
    /// loudness of the static wanted now
    hiss: AtomicU32,
    /// a station is being listened to (otherwise only static, or nothing)
    open: AtomicBool,
    status: Mutex<Status>,
    /// the song the station says it is playing
    title: Mutex<String>,
    ctx: egui::Context,
}

impl Link {
    fn set(&self, turn: u64, s: Status) {
        // the turn is looked at while the status is held, so a late word from the station
        // before can't land on the new one
        let mut st = self.status.lock().unwrap();
        if self.turn.load(Ordering::SeqCst) == turn && *st != s {
            *st = s;
            self.ctx.request_repaint();
        }
    }
}

/// The radio as the speakers see it: never ends and never waits.
struct Speaker {
    link: Arc<Link>,
    /// taken from the link in small batches
    have: VecDeque<f32>,
    /// waiting until enough has come in
    filling: bool,
    turn: u64,
    /// how much of the station is heard, gliding
    level: f32,
    hiss: f32,
    seed: u32,
    low: f32,
    other: f32,
    left: bool,
}

impl Iterator for Speaker {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.have.is_empty() {
            let turn = self.link.turn.load(Ordering::Relaxed);
            if turn != self.turn {
                (self.turn, self.filling, self.level) = (turn, true, 0.0);
            }
            // if the other side has it right now, a moment later is fine
            if let Ok(mut q) = self.link.ready.try_lock() {
                if self.filling && q.len() >= LEAD {
                    self.filling = false;
                    self.link.set(turn, Status::Playing);
                }
                if !self.filling {
                    let n = q.len().min(960);
                    self.have.extend(q.drain(..n));
                    if n == 0 {
                        self.filling = true;
                        self.level = 0.0;
                        if self.link.open.load(Ordering::Relaxed) {
                            self.link.set(turn, Status::Buffering);
                        }
                    }
                }
            }
            if self.have.is_empty() {
                self.have.extend(std::iter::repeat_n(0.0, 480));
            }
        }
        let x = self.have.pop_front().unwrap_or(0.0);
        self.left = !self.left;
        if self.left {
            let want = f32::from_bits(self.link.hiss.load(Ordering::Relaxed));
            self.hiss += (want - self.hiss) * 0.0006;
            self.level += (if self.filling { 0.0 } else { 1.0 } - self.level) * 0.0004;
            // static: white noise with its top rounded off, and a crackle now and then
            self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let white = (self.seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
            self.low += (white - self.low) * 0.35;
            let crackle = if self.seed >> 18 == 7 { 1.6 * white } else { 0.0 };
            self.other = (self.low + crackle) * self.hiss;
        }
        Some((x * self.level + self.other).clamp(-1.0, 1.0))
    }
}

impl rodio::Source for Speaker {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

pub struct Radio {
    link: Arc<Link>,
    /// the running curl, ended when the dial moves on
    child: Arc<Mutex<Option<Child>>>,
}

impl Radio {
    pub fn new(ctx: &egui::Context) -> Self {
        let link = Link {
            ready: Default::default(),
            turn: AtomicU64::new(0),
            hiss: AtomicU32::new(0),
            open: AtomicBool::new(false),
            status: Default::default(),
            title: Default::default(),
            ctx: ctx.clone(),
        };
        Self { link: Arc::new(link), child: Default::default() }
    }

    /// The sound to give to the speakers.
    pub fn sound(&self) -> impl rodio::Source<Item = f32> + Send + 'static {
        Speaker { link: self.link.clone(), have: VecDeque::new(), filling: true, turn: 0, level: 0.0, hiss: 0.0, seed: 0x2545_F491, low: 0.0, other: 0.0, left: false }
    }

    pub fn status(&self) -> Status {
        self.link.status.lock().unwrap().clone()
    }

    pub fn title(&self) -> String {
        self.link.title.lock().unwrap().clone()
    }

    pub fn set_hiss(&self, v: f32) {
        self.link.hiss.store(v.to_bits(), Ordering::Relaxed);
    }

    /// Lets go of the station; what was still to be heard is dropped.
    pub fn close(&self) -> u64 {
        let turn = {
            let mut st = self.link.status.lock().unwrap();
            *st = Status::Off;
            self.link.turn.fetch_add(1, Ordering::SeqCst) + 1
        };
        self.link.open.store(false, Ordering::Relaxed);
        self.link.ready.lock().unwrap().clear();
        self.link.title.lock().unwrap().clear();
        end(&self.child);
        turn
    }

    pub fn tune(&self, s: &Station) {
        let turn = self.close();
        self.link.open.store(true, Ordering::Relaxed);
        self.link.set(turn, Status::Connecting);
        let (link, child, url, codec) = (self.link.clone(), self.child.clone(), s.url.clone(), s.codec.clone());
        std::thread::Builder::new()
            .name("radio".into())
            .spawn(move || {
                let on = || link.turn.load(Ordering::SeqCst) == turn;
                let mut tries = 0;
                while on() {
                    let heard = std::time::Instant::now();
                    let e = match listen(&link, &child, &url, &codec, turn) {
                        Ok(()) => "The station went off the air".to_string(),
                        Err(e) => e,
                    };
                    // it was fine for a while: a hiccup, not a dead station
                    tries = if heard.elapsed().as_secs() > 60 { 1 } else { tries + 1 };
                    if tries >= 4 || !on() {
                        link.set(turn, Status::Failed(e));
                        return;
                    }
                    link.set(turn, Status::Connecting);
                    for _ in 0..tries * 5 {
                        std::thread::sleep(Duration::from_millis(100));
                        if !on() {
                            return;
                        }
                    }
                }
            })
            .ok();
    }
}

impl Drop for Radio {
    fn drop(&mut self) {
        self.close();
    }
}

fn end(child: &Mutex<Option<Child>>) {
    if let Some(mut c) = child.lock().unwrap().take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// Plays one connection until it ends.
fn listen(link: &Arc<Link>, child: &Arc<Mutex<Option<Child>>>, url: &str, codec: &str, turn: u64) -> Result<(), String> {
    let mut c = net::stream(url);
    let mut started = c.stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null()).spawn().map_err(|e| format!("couldn't start curl: {e}"))?;
    let (out, err) = (started.stdout.take(), started.stderr.take());
    {
        let mut slot = child.lock().unwrap();
        // tuned on while this was starting
        if link.turn.load(Ordering::SeqCst) != turn {
            let _ = started.kill();
            let _ = started.wait();
            return Ok(());
        }
        *slot = Some(started);
    }
    let mut out = BufReader::with_capacity(16 * 1024, out.ok_or("no answer")?);
    let head = match read_head(&mut out) {
        Some(h) => h,
        None => {
            let mut e = String::new();
            let _ = err.map(|x| x.take(2000).read_to_string(&mut e));
            return Err(plain_error(&e));
        }
    };
    let kind = head.get("content-type").map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    if kind.starts_with("text/") || kind.contains("mpegurl") || kind.contains("scpls") {
        return Err("This station sends something Vibes can't play".into());
    }
    link.set(turn, Status::Buffering);
    let every = head.get("icy-metaint").and_then(|v| v.trim().parse::<usize>().ok()).filter(|n| *n > 0);
    let input = Icy { from: out, every, left: every.unwrap_or(0), link: link.clone(), turn, at: 0 };
    let aac = if kind.is_empty() || kind.contains("octet") { codec.starts_with("AAC") } else { kind.contains("aac") || kind.contains("mp4a") };
    let input = Adts { from: input, on: aac, at: 0, left: 0 };
    let dec = Decoder::builder()
        .with_data(input)
        .with_hint(if aac { "aac" } else if kind.contains("ogg") { "ogg" } else { "mp3" })
        .with_seekable(false)
        .with_gapless(false)
        .build()
        .map_err(|_| "This station sends something Vibes can't play".to_string())?;
    let two = ChannelCount::new(2).unwrap();
    let mut sound = UniformSourceIterator::new(dec, two, SampleRate::new(RATE).unwrap());
    let mut batch = Vec::with_capacity(4096);
    loop {
        batch.clear();
        batch.extend(sound.by_ref().take(4096));
        loop {
            {
                let mut q = link.ready.lock().unwrap();
                // checked while holding the queue: after a new tuning has emptied it, nothing old goes in
                if link.turn.load(Ordering::SeqCst) != turn {
                    return Ok(());
                }
                if q.len() < FULL {
                    q.extend(&batch);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        if batch.len() < 4096 {
            return Ok(());
        }
    }
}

/// curl's words for what went wrong, in ones that help.
fn plain_error(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("resolve") {
        "Can't find the station. Is the internet connected?".into()
    } else if l.contains("timed out") || l.contains("timeout") {
        "The station doesn't answer".into()
    } else if l.contains("returned error") {
        "The station isn't on the air right now".into()
    } else {
        "Couldn't connect to the station".into()
    }
}

/// The answer's headers, past any redirects. Nothing if the stream ends or makes no sense.
fn read_head(r: &mut impl BufRead) -> Option<HashMap<String, String>> {
    let mut head = HashMap::new();
    let mut again = false;
    for _ in 0..400 {
        let mut line = vec![];
        if r.by_ref().take(8192).read_until(b'\n', &mut line).ok()? == 0 {
            return None;
        }
        let line = String::from_utf8_lossy(&line).trim().to_string();
        if line.starts_with("HTTP/") || line.starts_with("ICY ") {
            head.clear();
            let code: u32 = line.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(200);
            again = !(200..300).contains(&code);
        } else if line.is_empty() {
            if !again {
                return Some(head);
            }
        } else if let Some((k, v)) = line.split_once(':') {
            head.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    None
}

/// The sound out of a stream that has song titles slipped in every so many bytes.
struct Icy<R> {
    from: R,
    every: Option<usize>,
    left: usize,
    link: Arc<Link>,
    turn: u64,
    at: u64,
}

impl<R: Read> Read for Icy<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.link.turn.load(Ordering::SeqCst) != self.turn {
            return Ok(0);
        }
        let mut want = buf.len();
        if let Some(every) = self.every {
            if self.left == 0 {
                let mut n = [0u8];
                self.from.read_exact(&mut n)?;
                let mut meta = vec![0u8; n[0] as usize * 16];
                self.from.read_exact(&mut meta)?;
                self.left = every;
                if let Some(t) = song_title(&meta) {
                    let mut now = self.link.title.lock().unwrap();
                    if self.link.turn.load(Ordering::SeqCst) == self.turn && *now != t {
                        *now = t;
                        self.link.ctx.request_repaint();
                    }
                }
            }
            want = want.min(self.left);
        }
        let n = self.from.read(&mut buf[..want])?;
        self.left = self.left.saturating_sub(n);
        self.at += n as u64;
        Ok(n)
    }
}

impl<R> Seek for Icy<R> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        // only "where are we": what has gone by on the radio is gone
        match to {
            SeekFrom::Current(0) => Ok(self.at),
            SeekFrom::Start(n) if n == self.at => Ok(self.at),
            _ => Err(std::io::ErrorKind::Unsupported.into()),
        }
    }
}

/// Many stations mark their AAC as MPEG-2, which is the same sound under another number; the
/// decoder only looks for the MPEG-4 mark. This changes that one bit at the start of each frame.
struct Adts<R> {
    from: R,
    on: bool,
    /// which byte of a frame's start comes next
    at: u8,
    /// how much of the frame is left (its length, while the start is being read)
    left: usize,
}

impl<R: Read> Read for Adts<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.from.read(buf)?;
        if !self.on {
            return Ok(n);
        }
        let mut i = 0;
        while i < n {
            let b = buf[i];
            match self.at {
                0 => self.at = (b == 0xff) as u8,
                1 if b & 0xf6 == 0xf0 => {
                    buf[i] = b & !8;
                    self.at = 2;
                }
                1 => self.at = (b == 0xff) as u8,
                2 => self.at = 3,
                3 => (self.left, self.at) = ((b as usize & 3) << 11, 4),
                4 => (self.left, self.at) = (self.left | (b as usize) << 3, 5),
                5 => {
                    self.left |= b as usize >> 5;
                    // a frame can't be shorter than its start: that was no frame
                    (self.left, self.at) = if self.left > 7 { (self.left - 6, 6) } else { (0, 0) };
                }
                _ => {
                    let skip = self.left.min(n - i);
                    self.left -= skip;
                    if self.left == 0 {
                        self.at = 0;
                    }
                    i += skip;
                    continue;
                }
            }
            i += 1;
        }
        Ok(n)
    }
}

impl<R: Seek> Seek for Adts<R> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.from.seek(to)
    }
}

/// "StreamTitle='Artist - Song';" as its title; empty when the station says nothing.
pub fn song_title(meta: &[u8]) -> Option<String> {
    let end = meta.iter().position(|b| *b == 0).unwrap_or(meta.len());
    let text = match std::str::from_utf8(&meta[..end]) {
        Ok(s) => s.to_string(),
        // older stations write in Latin-1
        Err(_) => meta[..end].iter().map(|b| *b as char).collect(),
    };
    let t = text.split_once("StreamTitle='")?.1;
    let t = t.find("';").map_or(t.trim_end_matches(['\'', ';']), |i| &t[..i]);
    let t = tidy_text(t, 200);
    Some(if t.chars().any(char::is_alphanumeric) { t } else { String::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(turn: u64) -> Arc<Link> {
        let r = Radio::new(&egui::Context::default());
        r.link.turn.store(turn, Ordering::SeqCst);
        let l = r.link.clone();
        std::mem::forget(r);
        l
    }

    #[test]
    fn titles_are_taken_out_of_the_sound() {
        let mut data = b"abcde".to_vec();
        let mut m = b"StreamTitle='Daft Punk - Around the World';StreamUrl='';".to_vec();
        m.resize(64, 0);
        data.push(4);
        data.extend(&m);
        data.extend(b"fghij");
        data.push(0);
        data.extend(b"kl");
        let l = link(1);
        let mut out: Vec<u8> = vec![];
        let mut icy = Icy { from: &data[..], every: Some(5), left: 5, link: l.clone(), turn: 1, at: 0 };
        let mut b = [0u8; 3];
        while let Ok(n @ 1..) = icy.read(&mut b) {
            out.extend(&b[..n]);
        }
        assert_eq!(out, b"abcdefghijkl");
        assert_eq!(*l.title.lock().unwrap(), "Daft Punk - Around the World");
        assert_eq!(song_title(b"StreamTitle='It's a 'test'';\0\0"), Some("It's a 'test'".into()));
        assert_eq!(song_title(b"StreamTitle=' - ';"), Some(String::new()));
        assert_eq!(song_title(b"StreamTitle='Bj\xF6rk';"), Some("Bj\u{f6}rk".into()));
    }

    #[test]
    fn older_aac_is_marked_anew() {
        // two frames of 10 bytes with something that looks like a start inside the first
        let frame = [0xff, 0xf9, 0x50, 0x80, 0x01, 0x5f, 0xfc, 0xff, 0xf9, 7];
        let data = [frame, frame].concat();
        for step in [1, 3, 20] {
            let mut a = Adts { from: &data[..], on: true, at: 0, left: 0 };
            let (mut out, mut b): (Vec<u8>, _) = (vec![], [0u8; 20]);
            while let Ok(n @ 1..) = a.read(&mut b[..step]) {
                out.extend(&b[..n]);
            }
            let mut want = data.clone();
            (want[1], want[11]) = (0xf1, 0xf1);
            assert_eq!(out, want, "{step} at a time");
        }
    }

    #[test]
    fn headers_are_read_past_redirects() {
        let mut r = &b"HTTP/1.1 302 Found\r\nLocation: x\r\nicy-metaint: 1\r\n\r\nHTTP/1.0 200 OK\r\nContent-Type: audio/mpeg\r\nicy-metaint:16000\r\n\r\nDATA"[..];
        let h = read_head(&mut r).unwrap();
        assert_eq!(h["icy-metaint"], "16000");
        assert_eq!(h["content-type"], "audio/mpeg");
        assert_eq!(r, b"DATA");
        assert!(read_head(&mut &b""[..]).is_none());
    }

    #[test]
    fn only_playable_stations_are_kept() {
        let body = br#"[
            {"stationuuid":"1","name":" Jazz\nFM ","url_resolved":"https://a/x","codec":"MP3","bitrate":128,"hls":0,"tags":"jazz,blues","country":"France"},
            {"stationuuid":"2","name":"Copy","url_resolved":"https://a/x","codec":"MP3","hls":0},
            {"stationuuid":"3","name":"Pieces","url_resolved":"https://a/y","codec":"AAC","hls":1},
            {"stationuuid":"4","name":"Odd","url_resolved":"file:///c:/x","url":"-o evil","codec":"MP3","hls":0},
            {"stationuuid":"5","name":"Flac","url_resolved":"https://a/z","codec":"FLAC","hls":0}]"#;
        let l = read_list(body).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].name, "Jazz FM");
        assert_eq!(l[0].about(), "Jazz  ·  France  ·  MP3 128k");
        assert!(read_list(b"{}").is_err());
    }

    #[test]
    fn saved_stations_get_a_frequency_each() {
        let mut c = RadioCfg::default();
        for s in built_in() {
            c.add(&s);
        }
        let again = c.favs[3].station.clone();
        let n = c.favs.len();
        assert_eq!(c.add(&again), c.favs[3].freq);
        assert_eq!(c.favs.len(), n);
        for w in c.favs.windows(2) {
            assert!(w[1].freq - w[0].freq > 0.3, "{} and {}", w[0].freq, w[1].freq);
        }
        assert!(c.favs.iter().all(|f| (FM_LOW..=FM_HIGH).contains(&f.freq)));
        assert_eq!(c.at_freq(c.favs[2].freq + 0.05, 0.15), Some(2));
    }

    #[test]
    fn static_plays_with_no_station() {
        let r = Radio::new(&egui::Context::default());
        let mut s = r.sound();
        assert!(s.by_ref().take(4000).all(|x| x == 0.0));
        r.set_hiss(0.2);
        let loud = s.by_ref().take(40_000).fold(0f32, |m, x| m.max(x.abs()));
        assert!(loud > 0.02 && loud <= 1.0, "{loud}");
    }

    /// Listens to real stations: `cargo test real_stations -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_stations() {
        let found = look_up("", "", "").expect("the directory answers");
        println!("{} stations from the directory", found.len());
        let mut all: Vec<Station> = built_in();
        all.extend(found.into_iter().take(19));
        let jobs: Vec<_> = all
            .into_iter()
            .map(|s| {
                std::thread::spawn(move || {
                    let r = Radio::new(&egui::Context::default());
                    let mut sound = r.sound();
                    r.tune(&s);
                    let t = std::time::Instant::now();
                    let (mut loud, mut first) = (0f32, None);
                    while t.elapsed().as_secs() < 14 {
                        // about as fast as the speakers take it
                        for x in sound.by_ref().take(9600) {
                            loud = loud.max(x.abs());
                        }
                        if first.is_none() && r.status() == Status::Playing {
                            first = Some(t.elapsed().as_secs_f32());
                        }
                        if matches!(r.status(), Status::Failed(_)) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    println!("{:<34} {:<9} starts after {:?} s, peak {loud:.2}, {:?}, \"{}\"", s.name.chars().take(34).collect::<String>(), s.codec, first, r.status(), r.title());
                    first.is_some()
                })
            })
            .collect();
        let ok = jobs.into_iter().filter_map(|j| j.join().ok()).filter(|x| *x).count();
        println!("{ok} play");
        assert!(ok >= 25);
    }
}
