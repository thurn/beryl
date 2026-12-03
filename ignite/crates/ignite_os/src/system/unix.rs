//! The parts of [`super`] that macOS and Linux share.

/// The local time's offset from UTC now, in minutes east of UTC, or 0 when the system cannot
/// say.
pub fn local_offset_minutes() -> i32 {
    // SAFETY: `time` with a null pointer only returns the time. `localtime_r` writes into the
    // `tm` it is given, which lives on this stack frame, and reads only `now`.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&raw const now, &raw mut local).is_null() {
            return 0;
        }
        (local.tm_gmtoff / 60) as i32
    }
}
