//! The Windows client-area animation preference.

use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};
use windows_sys::core::BOOL;

/// Returns whether the player disabled animations, or `None` if Windows could not read the setting.
#[expect(
    unsafe_code,
    reason = "reading the Windows client-area animation setting"
)]
pub(crate) fn reduce_motion() -> Option<bool> {
    let mut animations_enabled: BOOL = 0;
    // SAFETY: SPI_GETCLIENTAREAANIMATION takes a writable BOOL pointer and uses neither uiParam
    // nor the update flags.
    let success = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            std::ptr::from_mut(&mut animations_enabled).cast(),
            0,
        )
    };
    (success != 0).then_some(animations_enabled == 0)
}
