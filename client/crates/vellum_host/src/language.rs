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

#[cfg(target_os = "linux")]
mod platform {
    pub(super) fn preferred_language() -> Option<String> {
        super::preferred_language_from_env(|name| std::env::var(name).ok())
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

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod platform {
    pub(super) fn preferred_language() -> Option<String> {
        None
    }
}

/// Converts a POSIX locale value (such as `"en_US.UTF-8"` or `"fr_CA@euro"`) into a BCP 47
/// language tag, returning `None` for empty values, `C`, and `POSIX`.
#[cfg(any(target_os = "linux", test))]
fn parse_posix_locale(locale: &str) -> Option<String> {
    let base = locale.split(['.', '@']).next().unwrap_or("");
    if base.is_empty() || base == "C" || base == "POSIX" {
        return None;
    }
    Some(base.replace('_', "-"))
}

/// Reads `LC_ALL`, `LC_MESSAGES`, and `LANG` in order via `lookup` and returns the first valid
/// BCP 47 language tag.
#[cfg(any(target_os = "linux", test))]
fn preferred_language_from_env(mut lookup: impl FnMut(&str) -> Option<String>) -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| lookup(name).as_deref().and_then(parse_posix_locale))
}

#[cfg(test)]
mod tests {
    use super::{parse_posix_locale, preferred_language_from_env};

    #[test]
    fn parses_posix_locales_into_bcp47_tags() {
        assert_eq!(parse_posix_locale("en_US.UTF-8").as_deref(), Some("en-US"));
        assert_eq!(parse_posix_locale("ja_JP.utf8").as_deref(), Some("ja-JP"));
        assert_eq!(parse_posix_locale("fr_CA@euro").as_deref(), Some("fr-CA"));
        assert_eq!(
            parse_posix_locale("sr_RS.UTF-8@latin").as_deref(),
            Some("sr-RS")
        );
        assert_eq!(parse_posix_locale("de").as_deref(), Some("de"));
    }

    #[test]
    fn ignores_empty_c_and_posix_locales() {
        assert_eq!(parse_posix_locale("C.UTF-8"), None);
        assert_eq!(parse_posix_locale("C"), None);
        assert_eq!(parse_posix_locale("POSIX"), None);
        assert_eq!(parse_posix_locale(""), None);
    }

    #[test]
    fn checks_lc_all_then_lc_messages_then_lang() {
        let pick = |vars: &[(&str, &str)]| {
            preferred_language_from_env(|name| {
                vars.iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, val)| (*val).to_owned())
            })
        };

        assert_eq!(
            pick(&[
                ("LC_ALL", "fr_CA@euro"),
                ("LC_MESSAGES", "ja_JP.utf8"),
                ("LANG", "en_US.UTF-8"),
            ])
            .as_deref(),
            Some("fr-CA")
        );
        assert_eq!(
            pick(&[
                ("LC_ALL", "C.UTF-8"),
                ("LC_MESSAGES", "ja_JP.utf8"),
                ("LANG", "en_US.UTF-8"),
            ])
            .as_deref(),
            Some("ja-JP")
        );
        assert_eq!(
            pick(&[
                ("LC_ALL", ""),
                ("LC_MESSAGES", "POSIX"),
                ("LANG", "en_US.UTF-8"),
            ])
            .as_deref(),
            Some("en-US")
        );
        assert_eq!(
            pick(&[("LC_ALL", "C"), ("LC_MESSAGES", "POSIX"), ("LANG", "")]),
            None
        );
    }
}
