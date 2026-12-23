//! Stand-ins for `win.rs` on macOS and Linux. The Windows-only touches (square resizing of the
//! mini player, no system border, the installer's running-check mutex) simply do nothing here.

use raw_window_handle::HasWindowHandle;

pub fn mark_running() {}

pub fn first_of(_name: &str) -> bool {
    true
}

pub fn let_others_come_forward() {}

pub fn step_back() {}

pub fn attach(_window: &impl HasWindowHandle) {}

pub fn hwnd() -> isize {
    0
}

pub fn set_mini(_on: bool) {}

/// The screen's free area is not asked for here: the window is kept on the main screen instead.
pub fn work_area() -> Option<[i32; 4]> {
    None
}

pub fn round_mini(_on: bool) {}
