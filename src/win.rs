//! Windows-only touches for the mini player: the window stays square while it is being resized,
//! and Windows doesn't draw its own thin border around it.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

static HWND: AtomicIsize = AtomicIsize::new(0);
static MINI: AtomicBool = AtomicBool::new(false);

#[repr(C)]
struct WinRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

type SubclassProc = unsafe extern "system" fn(isize, u32, usize, isize, usize, usize) -> isize;

#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(hwnd: isize, f: SubclassProc, id: usize, data: usize) -> i32;
    fn DefSubclassProc(hwnd: isize, msg: u32, w: usize, l: isize) -> isize;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const c_void, size: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(attrs: *const c_void, owner: i32, name: *const u16) -> isize;
    fn GetLastError() -> u32;
    fn GetCurrentThread() -> isize;
    fn SetThreadPriority(thread: isize, priority: i32) -> i32;
}

/// Lets everything else on the computer go before this thread.
pub fn step_back() {
    // SAFETY: the current thread's handle is always good; -2 is THREAD_PRIORITY_LOWEST
    unsafe { SetThreadPriority(GetCurrentThread(), -2) };
}

#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: WinRect,
    work: WinRect,
    flags: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn MonitorFromWindow(hwnd: isize, flags: u32) -> isize;
    fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
}

/// The part of the screen the window is on that windows may use (all but the taskbar), in
/// pixels: left, top, right, bottom.
pub fn work_area() -> Option<[i32; 4]> {
    let hwnd = HWND.load(Ordering::Relaxed);
    if hwnd == 0 {
        return None;
    }
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    let mut info = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, monitor: WinRect { left: 0, top: 0, right: 0, bottom: 0 }, work: WinRect { left: 0, top: 0, right: 0, bottom: 0 }, flags: 0 };
    // SAFETY: the window handle is ours; info is sized as the call expects
    let ok = unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) };
    (ok != 0).then_some([info.work.left, info.work.top, info.work.right, info.work.bottom])
}
/// Named mutex the installer and uninstaller look for, so they can ask to close Vibes first.
/// Never released on purpose: Windows drops it when the process ends.
pub fn mark_running() {
    let name: Vec<u16> = "VibesMusicPlayer\0".encode_utf16().collect();
    // SAFETY: the name is null-terminated and outlives the call
    unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
}

/// True for the first copy of Vibes to ask with this name; a later one gets false while the
/// first is running. The first keeps the name until it closes.
pub fn first_of(name: &str) -> bool {
    let name: Vec<u16> = format!("{name}\0").encode_utf16().collect();
    // SAFETY: the name is null-terminated and outlives the call; the error is read straight after
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        const ERROR_ALREADY_EXISTS: u32 = 183;
        h == 0 || GetLastError() != ERROR_ALREADY_EXISTS
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn AllowSetForegroundWindow(pid: u32) -> i32;
}

/// The copy already running may bring its window to the front (this one was just started by
/// the user, so it may hand that on).
pub fn let_others_come_forward() {
    const ASFW_ANY: u32 = u32::MAX;
    // SAFETY: no pointers involved
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

const WM_SIZING: u32 = 0x0214;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;

/// Make the rectangle Windows proposes during a resize square, keeping the side opposite the
/// dragged edge in place. `edge` is the WMSZ_* value.
fn square(r: &mut WinRect, edge: usize) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let side = match edge {
        1 | 2 => w,
        3 | 6 => h,
        _ => w.max(h),
    }
    .max(120);
    if matches!(edge, 1 | 4 | 7) {
        r.left = r.right - side;
    } else {
        r.right = r.left + side;
    }
    if matches!(edge, 3 | 4 | 5) {
        r.top = r.bottom - side;
    } else {
        r.bottom = r.top + side;
    }
}

unsafe extern "system" fn hook(hwnd: isize, msg: u32, w: usize, l: isize, _id: usize, _data: usize) -> isize {
    if msg == WM_SIZING && l != 0 && MINI.load(Ordering::Relaxed) {
        // SAFETY: for WM_SIZING, lParam points to the RECT being dragged
        square(unsafe { &mut *(l as *mut WinRect) }, w);
        return 1;
    }
    // SAFETY: forwarding the message unchanged
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

pub fn attach(window: &impl HasWindowHandle) {
    if let Ok(h) = window.window_handle() {
        if let RawWindowHandle::Win32(h) = h.as_raw() {
            HWND.store(h.hwnd.get(), Ordering::Relaxed);
            // SAFETY: called on the thread that owns the window
            unsafe { SetWindowSubclass(h.hwnd.get(), hook, 1, 0) };
        }
    }
}

/// Our window, 0 before it is there.
pub fn hwnd() -> isize {
    HWND.load(Ordering::Relaxed)
}

pub fn set_mini(on: bool) {
    MINI.store(on, Ordering::Relaxed);
    let hwnd = HWND.load(Ordering::Relaxed);
    if hwnd == 0 {
        return;
    }
    // no border + square corners (the cover brings its own), or the system defaults
    let (border, corners): (u32, u32) = if on { (0xFFFF_FFFE, 1) } else { (0xFFFF_FFFF, 0) };
    for (attr, v) in [(DWMWA_BORDER_COLOR, border), (DWMWA_WINDOW_CORNER_PREFERENCE, corners)] {
        // SAFETY: both attributes take a 4-byte value; older Windows just returns an error
        unsafe { DwmSetWindowAttribute(hwnd, attr, (&raw const v).cast(), 4) };
    }
}

/// Has Windows round the tiny window's corners, for when what is in it has no rounded corners itself.
pub fn round_mini(on: bool) {
    static NOW: AtomicBool = AtomicBool::new(false);
    let hwnd = HWND.load(Ordering::Relaxed);
    if hwnd == 0 || !MINI.load(Ordering::Relaxed) {
        NOW.store(false, Ordering::Relaxed);
        return;
    }
    if NOW.swap(on, Ordering::Relaxed) != on {
        let v: u32 = if on { 2 } else { 1 };
        // SAFETY: as above
        unsafe { DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const v).cast(), 4) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizing_stays_square_and_keeps_the_opposite_side() {
        for edge in 1..=8 {
            let mut r = WinRect { left: 100, top: 100, right: 400, bottom: 350 };
            square(&mut r, edge);
            assert_eq!(r.right - r.left, r.bottom - r.top, "edge {edge}");
            if matches!(edge, 1 | 4 | 7) { assert_eq!(r.right, 400) } else { assert_eq!(r.left, 100) }
            if matches!(edge, 3 | 4 | 5) { assert_eq!(r.bottom, 350) } else { assert_eq!(r.top, 100) }
        }
    }
}
