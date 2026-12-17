//! Stand-ins for `win.rs` on macOS and Linux. The Windows-only touches (square resizing of the
//! mini player, no system border, the installer's running-check mutex) simply do nothing here.

use raw_window_handle::HasWindowHandle;

pub fn mark_running() {}

pub fn attach(_window: &impl HasWindowHandle) {}

pub fn set_mini(_on: bool) {}
