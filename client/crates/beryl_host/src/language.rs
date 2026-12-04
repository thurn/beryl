//! The operating system's preferred language, read by the desktop host at startup so the client
//! core never reads system state directly.

/// The system's preferred language as a BCP 47 language tag (such as `"fr-CA"` or `"ja"`), or
/// `None` when the platform has no API wired here or reports nothing.
#[must_use]
pub(crate) fn system_language() -> Option<String> {
    platform::preferred_language().filter(|tag| !tag.is_empty())
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2_foundation::NSLocale;

    pub(super) fn preferred_language() -> Option<String> {
        let languages = NSLocale::preferredLanguages();
        languages.firstObject().map(|tag| tag.to_string())
    }
}

#[cfg(windows)]
mod platform {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;

    /// `LOCALE_NAME_MAX_LENGTH` on Windows: 85 UTF-16 code units including the trailing NUL.
    const MAX_LEN: usize = 85;

    #[expect(
        unsafe_code,
        reason = "GetUserDefaultLocaleName writes into a caller-owned UTF-16 buffer"
    )]
    pub(super) fn preferred_language() -> Option<String> {
        let mut buffer = [0u16; MAX_LEN];
        #[expect(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let capacity = buffer.len() as i32;
        // SAFETY: `buffer` is writable for `capacity` `u16` elements.
        let written = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), capacity) };
        let len = usize::try_from(written).ok()?;
        // `written` includes the terminating NUL character, so 0 means error and 1 means empty.
        if len <= 1 || len > buffer.len() {
            return None;
        }
        Some(String::from_utf16_lossy(&buffer[..len - 1]))
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod platform {
    pub(super) fn preferred_language() -> Option<String> {
        None
    }
}
