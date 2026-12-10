//! A native error dialog for a failure that happens before the app has a window, such as no GPU
//! adapter. Without one, a double-clicked app vanished, because its error went to standard
//! error, which nobody sees when the app was not started from a terminal.
//!
//! `error` shows a modal alert with one OK button: `NSAlert` on macOS, `zenity` or `kdialog`
//! on Linux, and `MessageBoxW` on Windows. Elsewhere, and whenever a dialog must not be
//! shown, it prints the error to standard error instead.

/// The environment variable that stops `error` from showing a dialog, so that a test or an
/// agent's run never waits on a modal nobody can dismiss. Tests and `just smoke` set it.
pub const NO_DIALOG: &str = "VELLUM_NO_DIALOG";

/// Shows `text` in a native modal alert titled `title` and returns when the player dismisses
/// it. Prints `title: text` to standard error instead when `NO_DIALOG` is set, when this is
/// not the main thread (`AppKit` allows windows only there), or on a platform with no dialog.
pub fn error(title: &str, text: &str) {
    if std::env::var_os(NO_DIALOG).is_none() && show(title, text) {
        return;
    }
    eprintln!("{title}: {text}");
}

/// One short sentence for each error that stops the app before it has a window, and
/// `Vellum could not start.` followed by the error for any other.
pub fn friendly(error: &str) -> String {
    // The prefixes of the errors `vellum_render::surface` and `winit_host` return.
    let sentence = if error.starts_with("no window") {
        "Vellum could not open a window."
    } else if error.starts_with("no GPU adapter") {
        "Vellum found no graphics card it can draw with."
    } else if error.starts_with("no GPU device") {
        "Vellum could not start the graphics card."
    } else if error.starts_with("no surface") {
        "Vellum could not draw into its window."
    } else if error.starts_with("could not read card store") {
        // The seed folder of the installed app has no readable card store, as when the app was
        // copied only in part.
        "Vellum's installation is damaged. Reinstall Vellum."
    } else {
        return format!("Vellum could not start. {error}");
    };
    sentence.to_owned()
}

/// Shows the alert, and gives whether it was shown.
#[cfg(target_os = "macos")]
fn show(title: &str, text: &str) -> bool {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAlert, NSAlertStyle, NSApplication, NSApplicationActivationPolicy};
    use objc2_foundation::NSString;

    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    // Before a window exists, the process may not yet be a regular app with a Dock icon, and
    // then the alert opens behind whatever app the player was using.
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    #[expect(deprecated, reason = "its replacement, `activate`, needs macOS 14")]
    app.activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Critical);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(text));
    alert.addButtonWithTitle(&NSString::from_str("OK"));
    alert.runModal();
    true
}

#[cfg(target_os = "linux")]
fn show(title: &str, text: &str) -> bool {
    linux::show(title, text)
}

#[cfg(windows)]
fn show(title: &str, text: &str) -> bool {
    windows::show(title, text)
}

#[cfg(not(any(any(target_os = "macos", target_os = "linux"), windows)))]
fn show(_title: &str, _text: &str) -> bool {
    false
}

/// The Linux dialog, tried via `zenity` and then `kdialog`.
#[cfg(target_os = "linux")]
mod linux {
    use std::io::ErrorKind;
    use std::process::Command;

    /// Shows the alert via `zenity`, falling back to `kdialog` if `zenity` is unavailable.
    pub(super) fn show(title: &str, text: &str) -> bool {
        match Command::new("zenity")
            .arg("--error")
            .arg(format!("--title={title}"))
            .arg(format!("--text={text}"))
            .status()
        {
            Ok(status) => status.success(),
            Err(err) if err.kind() == ErrorKind::NotFound => Command::new("kdialog")
                .args(["--error", text, "--title", title])
                .status()
                .is_ok_and(|status| status.success()),
            Err(_) => false,
        }
    }
}

/// The Windows dialog, shown with `MessageBoxW`.
#[cfg(windows)]
mod windows {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

    /// Encodes `text` as a NUL-terminated UTF-16 string for Win32 `W` functions, dropping any
    /// embedded NULs so the dialog text is not cut short.
    pub(super) fn to_wide(text: &str) -> Vec<u16> {
        text.encode_utf16()
            .filter(|&unit| unit != 0)
            .chain(std::iter::once(0))
            .collect()
    }

    /// Shows a modal error dialog with one OK button, and gives whether Windows displayed it.
    #[expect(unsafe_code, reason = "showing a native Win32 error dialog")]
    pub(super) fn show(title: &str, text: &str) -> bool {
        let title = to_wide(title);
        let text = to_wide(text);
        // SAFETY: `title` and `text` are NUL-terminated UTF-16 slices that outlive the call,
        // and a null owner window is valid for `MessageBoxW`.
        let result = unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            )
        };
        result != 0
    }
}

#[cfg(test)]
mod tests {
    use super::friendly;

    /// One start tag of the manifest: its name, its attributes, and the text that follows it.
    struct Element {
        name: String,
        attributes: Vec<(String, String)>,
        text: String,
    }

    impl Element {
        fn attribute(&self, name: &str) -> Option<&str> {
            let found = self.attributes.iter().find(|(key, _)| key == name);
            found.map(|(_, value)| value.as_str())
        }
    }

    /// Reads every start tag of an XML document in order, skipping the prolog, end tags and
    /// comments. The manifest has no entities or CDATA, so this is enough to check it.
    fn parse(xml: &str) -> Vec<Element> {
        let mut elements: Vec<Element> = Vec::new();
        let mut rest = xml;
        while let Some(open) = rest.find('<') {
            if let Some(last) = elements.last_mut() {
                last.text.push_str(rest[..open].trim());
            }
            let close = rest[open..].find('>').expect("unterminated tag") + open;
            let tag = rest[open + 1..close].trim_end_matches('/').trim();
            rest = &rest[close + 1..];
            if tag.starts_with(['?', '/', '!']) {
                continue;
            }
            let (name, mut attrs) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
            let mut attributes = Vec::new();
            while let Some((key, after)) = attrs.split_once("=\"") {
                let (value, after) = after.split_once('"').expect("unterminated attribute");
                attributes.push((key.trim().to_owned(), value.to_owned()));
                attrs = after;
            }
            elements.push(Element {
                name: name.to_owned(),
                attributes,
                text: String::new(),
            });
        }
        elements
    }

    fn only<'a>(elements: &'a [Element], name: &str) -> &'a Element {
        let mut matching = elements.iter().filter(|element| element.name == name);
        let found = matching.next().unwrap_or_else(|| panic!("no <{name}>"));
        assert!(matching.next().is_none(), "more than one <{name}>");
        found
    }

    #[test]
    fn manifest_declares_what_the_host_needs() {
        let xml = include_str!("../app.manifest");
        let elements = parse(xml);
        let level = only(&elements, "requestedExecutionLevel");
        assert_eq!(level.attribute("level"), Some("asInvoker"));
        // Windows 10 and 11 support, so Windows does not apply compatibility shims.
        let os = only(&elements, "supportedOS");
        assert_eq!(
            os.attribute("Id"),
            Some("{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}")
        );
        assert!(elements.iter().any(|e| e.name == "compatibility"));
        let long_paths = only(&elements, "longPathAware");
        assert_eq!(long_paths.text, "true");
        assert_eq!(
            long_paths.attribute("xmlns"),
            Some("http://schemas.microsoft.com/SMI/2016/WindowsSettings")
        );
        let code_page = only(&elements, "activeCodePage");
        assert_eq!(code_page.text, "UTF-8");
        assert_eq!(
            code_page.attribute("xmlns"),
            Some("http://schemas.microsoft.com/SMI/2019/WindowsSettings")
        );
        // Common Controls 6, so the startup error dialog uses the current visual style.
        let identity = only(&elements, "assemblyIdentity");
        assert_eq!(
            identity.attribute("name"),
            Some("Microsoft.Windows.Common-Controls")
        );
        assert_eq!(identity.attribute("version"), Some("6.0.0.0"));
        assert_eq!(
            identity.attribute("publicKeyToken"),
            Some("6595b64144ccf1df")
        );
        // DPI awareness is left to winit, which sets it at run time.
        assert!(!xml.contains("dpiAware"));
    }

    #[test]
    fn each_start_error_has_its_own_sentence() {
        let cases = [
            ("no window: os error 12", "Vellum could not open a window."),
            (
                "no GPU adapter for the window: none",
                "Vellum found no graphics card it can draw with.",
            ),
            (
                "no GPU adapter: none",
                "Vellum found no graphics card it can draw with.",
            ),
            (
                "no GPU device: lost",
                "Vellum could not start the graphics card.",
            ),
            (
                "no surface for the window: invalid",
                "Vellum could not draw into its window.",
            ),
            (
                "could not read card store /x/seed/card-store.tsv: No such file (os error 2)",
                "Vellum's installation is damaged. Reinstall Vellum.",
            ),
        ];
        for (error, sentence) in cases {
            assert_eq!(friendly(error), sentence, "for {error:?}");
        }
    }

    #[test]
    fn any_other_error_follows_the_general_sentence() {
        assert_eq!(friendly("disk full"), "Vellum could not start. disk full");
    }

    #[cfg(windows)]
    #[test]
    fn wide_encoding_round_trips_non_ascii_text() {
        let original = "Dandân — café";
        let wide = super::windows::to_wide(original);
        assert_eq!(wide.last().copied(), Some(0));
        let decoded = String::from_utf16(&wide[..wide.len() - 1]).unwrap();
        assert_eq!(decoded, original);
    }
}
