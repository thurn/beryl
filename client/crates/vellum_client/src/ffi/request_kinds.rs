//! The numbers of `VellumRequest.kind`, its haptic strengths and the cursor shapes, as the
//! header gives them.

pub const VELLUM_REQUEST_BEGIN_TEXT_ENTRY: u32 = 0;
pub const VELLUM_REQUEST_END_TEXT_ENTRY: u32 = 1;
pub const VELLUM_REQUEST_SHARE: u32 = 2;
pub const VELLUM_REQUEST_HAPTIC: u32 = 3;
pub const VELLUM_REQUEST_OPEN_URL: u32 = 4;
pub const VELLUM_REQUEST_QUIT: u32 = 6;
pub const VELLUM_REQUEST_COPY: u32 = 7;
pub const VELLUM_REQUEST_PASTE: u32 = 8;
pub const VELLUM_REQUEST_SWAP: u32 = 9;
pub const VELLUM_REQUEST_RELOAD: u32 = 10;
/// Added in minor 7, and sent only to a host whose `host_interface` is at least `2 << 16 | 7`:
/// set the pointer's shape to the `VELLUM_CURSOR_` value in `haptic`.
pub const VELLUM_REQUEST_SET_CURSOR: u32 = 11;
/// Added in minor 7: bounce the dock icon or flash the taskbar button once while the window is
/// not focused.
pub const VELLUM_REQUEST_ATTENTION: u32 = 12;
/// Added in minor 7: set the window's title to `text`.
pub const VELLUM_REQUEST_SET_TITLE: u32 = 13;

pub const VELLUM_HAPTIC_LIGHT: u32 = 0;
pub const VELLUM_HAPTIC_MEDIUM: u32 = 1;

/// Added in minor 7: the pointer shapes of `VELLUM_REQUEST_SET_CURSOR`.
pub const VELLUM_CURSOR_DEFAULT: u32 = 0;
/// A hand.
pub const VELLUM_CURSOR_POINTER: u32 = 1;
pub const VELLUM_CURSOR_TEXT: u32 = 2;
pub const VELLUM_CURSOR_GRAB: u32 = 3;
pub const VELLUM_CURSOR_GRABBING: u32 = 4;
pub const VELLUM_CURSOR_NOT_ALLOWED: u32 = 5;
pub const VELLUM_CURSOR_HIDDEN: u32 = 6;
