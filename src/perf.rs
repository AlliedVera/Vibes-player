//! VIBES_FRAME_LOG=1: how long each frame takes on the screen's own thread, and the time
//! between frames, written to stderr, to find what makes the app stutter.

use std::cell::Cell;
use std::time::Instant;

thread_local! {
    static START: Cell<Option<Instant>> = const { Cell::new(None) };
    static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
    static ON: Cell<Option<bool>> = const { Cell::new(None) };
}

fn on() -> bool {
    ON.with(|o| {
        let v = o.get().unwrap_or_else(|| std::env::var("VIBES_FRAME_LOG").is_ok());
        o.set(Some(v));
        v
    })
}

pub fn frame_start() {
    if on() {
        START.with(|s| s.set(Some(Instant::now())));
    }
}

pub fn frame_end() {
    if !on() {
        return;
    }
    let now = Instant::now();
    let work = START.with(|s| s.get()).map(|s| now.duration_since(s).as_secs_f64() * 1000.0).unwrap_or(0.0);
    let gap = LAST.with(|l| l.replace(Some(now))).map(|l| now.duration_since(l).as_secs_f64() * 1000.0).unwrap_or(0.0);
    eprintln!("frame {work:.2} {gap:.2}");
}