//! What the library asks of the platform (`beryl_client_next_request`), and how the host carries
//! it out: the input method over a text field, the clipboard, showing a file, opening a web
//! link and quitting. Ported from the developer host's `carry_out`
//! (`beryl_host/src/winit_host/request.rs`) and clipboard (`beryl_host/src/clipboard.rs`).

use std::ffi::CStr;
use std::path::{Path, PathBuf};

use winit::dpi::{LogicalPosition, LogicalSize};
use winit::window::Window;

use crate::ffi::{
    BERYL_REQUEST_BEGIN_TEXT_ENTRY, BERYL_REQUEST_COPY, BERYL_REQUEST_END_TEXT_ENTRY,
    BERYL_REQUEST_HAPTIC, BERYL_REQUEST_OPEN_URL, BERYL_REQUEST_PASTE, BERYL_REQUEST_QUIT,
    BERYL_REQUEST_RELOAD, BERYL_REQUEST_SHARE, BERYL_REQUEST_SWAP, BerylRequest,
};

/// A request, with its text copied out of the library's memory.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// A field is edited at this rectangle, in points.
    BeginTextEntry {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
    EndTextEntry,
    /// Show this file in the system's file browser.
    Share(PathBuf),
    Haptic,
    OpenUrl(String),
    Quit,
    Copy(String),
    Paste,
    /// Swap to the version built from this commit.
    Swap(String),
    Reload,
}

impl Request {
    /// The request `raw` describes, or `None` for a kind this host does not know or a request
    /// that lacks the text it needs.
    ///
    /// # Safety
    ///
    /// `raw.text` is NULL or a NUL-terminated string that lives for the call, as
    /// `beryl_client_next_request` gives it.
    #[expect(unsafe_code, reason = "reading the library's string")]
    pub unsafe fn from_c(raw: &BerylRequest) -> Option<Request> {
        let text = || {
            (!raw.text.is_null()).then(|| {
                // SAFETY: the caller's promise about `text`.
                let text = unsafe { CStr::from_ptr(raw.text) };
                text.to_string_lossy().into_owned()
            })
        };
        Some(match raw.kind {
            BERYL_REQUEST_BEGIN_TEXT_ENTRY => Request::BeginTextEntry {
                x: raw.x,
                y: raw.y,
                width: raw.width,
                height: raw.height,
            },
            BERYL_REQUEST_END_TEXT_ENTRY => Request::EndTextEntry,
            BERYL_REQUEST_SHARE => Request::Share(PathBuf::from(text()?)),
            BERYL_REQUEST_HAPTIC => Request::Haptic,
            BERYL_REQUEST_OPEN_URL => Request::OpenUrl(text()?),
            BERYL_REQUEST_QUIT => Request::Quit,
            BERYL_REQUEST_COPY => Request::Copy(text()?),
            BERYL_REQUEST_PASTE => Request::Paste,
            BERYL_REQUEST_SWAP => Request::Swap(text()?),
            BERYL_REQUEST_RELOAD => Request::Reload,
            _ => return None,
        })
    }
}

/// What the host must do after a request, beyond carrying it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Answer with `beryl_client_paste`.
    Paste(String),
    /// End the app.
    Quit,
    /// Swap to the version built from this commit, once the requests are drained.
    Swap(String),
    /// Start the running version again, once the requests are drained.
    Reload,
}

/// Carries out `request`. `window` is `None` in offscreen mode, where text entry has no input
/// method to turn on. A desktop has no haptics, and its text fields are edited in place, so
/// text entry only turns the input method on over the field.
pub fn carry_out(window: Option<&Window>, clipboard: &mut Clipboard, request: Request) -> Outcome {
    match request {
        Request::BeginTextEntry {
            x,
            y,
            width,
            height,
        } => {
            if let Some(window) = window {
                window.set_ime_allowed(true);
                window.set_ime_cursor_area(
                    LogicalPosition::new(x, y),
                    LogicalSize::new(width, height),
                );
            }
        }
        Request::EndTextEntry => {
            if let Some(window) = window {
                window.set_ime_allowed(false);
            }
        }
        Request::Copy(text) => clipboard.copy(text),
        Request::Paste => return clipboard.paste().map_or(Outcome::Done, Outcome::Paste),
        Request::Share(path) => reveal(&path),
        Request::OpenUrl(url) => {
            if is_web_url(&url) {
                open_url(&url);
            } else {
                eprintln!("not opened, since it is not a web link: {url}");
            }
        }
        Request::Quit => return Outcome::Quit,
        Request::Swap(commit) => return Outcome::Swap(commit),
        Request::Reload => return Outcome::Reload,
        Request::Haptic => {}
    }
    Outcome::Done
}

/// Whether `url` is an `http` or `https` link, the only kind the host opens: anything else
/// could start a program.
pub fn is_web_url(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    web && !rest.is_empty() && !url.chars().any(char::is_control)
}

/// Shows the file at `path` in the system's file browser, on a thread of its own so that no
/// frame waits for it.
fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    spawn("open", vec!["-R".into(), path.as_os_str().to_owned()]);
    #[cfg(windows)]
    spawn(
        "explorer",
        vec![{
            let mut argument = std::ffi::OsString::from("/select,");
            argument.push(path.as_os_str());
            argument
        }],
    );
    // xdg-open has no way to select a file, so it opens the folder the file is in.
    #[cfg(target_os = "linux")]
    spawn(
        "xdg-open",
        vec![
            path.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(path)
                .as_os_str()
                .to_owned(),
        ],
    );
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    eprintln!("cannot show {}", path.display());
}

/// Opens the web link `url` in the default browser.
fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    spawn("open", vec![url.into()]);
    #[cfg(windows)]
    crate::windows::open_url(url);
    // The URL is one argument of xdg-open, never read by a shell.
    #[cfg(target_os = "linux")]
    spawn("xdg-open", vec![url.into()]);
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    eprintln!("cannot open {url}");
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
fn spawn(program: &'static str, arguments: Vec<std::ffi::OsString>) {
    std::thread::spawn(move || {
        // Only a failure to start the program is reported: explorer exits with 1 even when it
        // shows the file.
        if let Err(error) = std::process::Command::new(program)
            .args(&arguments)
            .status()
        {
            eprintln!("{program} failed: {error}");
        }
    });
}

/// The system clipboard, opened at its first use.
#[derive(Default)]
pub struct Clipboard {
    opened: Option<arboard::Clipboard>,
}

impl Clipboard {
    /// Puts `text` on the clipboard. A clipboard that cannot be opened or written leaves it as
    /// it was, and says so on standard error.
    pub fn copy(&mut self, text: String) {
        if let Some(clipboard) = self.open()
            && let Err(error) = clipboard.set_text(text)
        {
            eprintln!("the clipboard could not be written: {error}");
        }
    }

    /// The clipboard's text, or `None` when it holds none or cannot be read.
    pub fn paste(&mut self) -> Option<String> {
        self.open()?.get_text().ok()
    }

    fn open(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.opened.is_none() {
            match arboard::Clipboard::new() {
                Ok(clipboard) => self.opened = Some(clipboard),
                Err(error) => eprintln!("the clipboard could not be opened: {error}"),
            }
        }
        self.opened.as_mut()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[expect(unsafe_code, reason = "reads a test-owned C string")]
    fn every_request_kind_in_the_header_has_a_desktop_handler() {
        let header = include_str!("../../beryl_client/include/beryl_client.h");
        let mut count = 0;
        for line in header.lines().map(str::trim) {
            let Some((name, value)) = line.split_once(" = ") else {
                continue;
            };
            if !name.starts_with("BERYL_REQUEST_") {
                continue;
            }
            count += 1;
            let kind = value.trim_end_matches(',').parse().unwrap();
            let raw = BerylRequest {
                kind,
                text: c"example".as_ptr(),
                ..BerylRequest::default()
            };
            // SAFETY: the string literal is NUL-terminated and lives for the process.
            assert!(
                unsafe { Request::from_c(&raw) }.is_some(),
                "{name} has no desktop handler"
            );
        }
        assert!(
            count >= 10,
            "the header's request declarations must be read"
        );
    }

    use std::ffi::CString;

    use super::*;

    const HEADER: &str = include_str!("../../beryl_client/include/beryl_client.h");

    #[test]
    #[expect(unsafe_code, reason = "reading a request as the library gives it")]
    fn every_request_kind_of_the_header_is_understood() {
        let kinds: Vec<u32> = HEADER
            .lines()
            .filter_map(|line| line.trim().strip_prefix("BERYL_REQUEST_"))
            .filter_map(|line| line.split('=').nth(1))
            .map(|value| value.trim().trim_end_matches(',').parse().unwrap())
            .collect();
        assert_eq!(kinds.len(), 10, "the header's request kinds are found");
        let text = CString::new("https://example.com").unwrap();
        for kind in kinds {
            let raw = BerylRequest {
                kind,
                text: text.as_ptr(),
                ..BerylRequest::default()
            };
            // SAFETY: the text lives for the call.
            assert!(unsafe { Request::from_c(&raw) }.is_some(), "kind {kind}");
        }
        let unknown = BerylRequest {
            kind: 99,
            ..BerylRequest::default()
        };
        // SAFETY: the text is NULL.
        assert_eq!(unsafe { Request::from_c(&unknown) }, None);
        let copy_without_text = BerylRequest {
            kind: BERYL_REQUEST_COPY,
            ..BerylRequest::default()
        };
        // SAFETY: as above.
        assert_eq!(unsafe { Request::from_c(&copy_without_text) }, None);
    }

    #[test]
    fn only_web_links_are_opened() {
        assert!(is_web_url("https://example.com/a?b"));
        assert!(is_web_url("HTTP://example.com"));
        assert!(!is_web_url("file:///etc/passwd"));
        assert!(!is_web_url("javascript://x"));
        assert!(!is_web_url("https://"));
        assert!(!is_web_url("https://example.com/\n"));
        assert!(!is_web_url("example.com"));
    }

    #[test]
    fn quit_and_swaps_go_back_to_the_host_and_others_are_done() {
        let mut clipboard = Clipboard::default();
        assert_eq!(
            carry_out(None, &mut clipboard, Request::Quit),
            Outcome::Quit
        );
        assert_eq!(
            carry_out(None, &mut clipboard, Request::Swap("abc".into())),
            Outcome::Swap("abc".into())
        );
        assert_eq!(
            carry_out(None, &mut clipboard, Request::Reload),
            Outcome::Reload
        );
        for request in [Request::Haptic, Request::EndTextEntry] {
            assert_eq!(carry_out(None, &mut clipboard, request), Outcome::Done);
        }
    }
}
