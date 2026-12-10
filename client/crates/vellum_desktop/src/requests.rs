//! What the library asks of the platform (`vellum_client_next_request`), and how the host carries
//! it out: the input method over a text field, the clipboard, showing a file, opening a web
//! link and quitting. Ported from the developer host's `carry_out`
//! (`vellum_host/src/winit_host/request.rs`) and clipboard (`vellum_host/src/clipboard.rs`).

use std::ffi::CStr;
use std::path::{Path, PathBuf};

use winit::dpi::{LogicalPosition, LogicalSize};
use winit::window::{CursorIcon, UserAttentionType, Window};

use crate::ffi::{
    VELLUM_CURSOR_DEFAULT, VELLUM_CURSOR_GRAB, VELLUM_CURSOR_GRABBING, VELLUM_CURSOR_HIDDEN,
    VELLUM_CURSOR_NOT_ALLOWED, VELLUM_CURSOR_POINTER, VELLUM_CURSOR_TEXT, VELLUM_REQUEST_ATTENTION,
    VELLUM_REQUEST_BEGIN_TEXT_ENTRY, VELLUM_REQUEST_COPY, VELLUM_REQUEST_END_TEXT_ENTRY,
    VELLUM_REQUEST_HAPTIC, VELLUM_REQUEST_OPEN_URL, VELLUM_REQUEST_PASTE, VELLUM_REQUEST_QUIT,
    VELLUM_REQUEST_RELOAD, VELLUM_REQUEST_SET_CURSOR, VELLUM_REQUEST_SET_TITLE,
    VELLUM_REQUEST_SHARE, VELLUM_REQUEST_SWAP, VellumRequest,
};

/// The pointer's shape on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    /// The system's icon for this shape.
    Icon(CursorIcon),
    /// No pointer is drawn.
    Hidden,
}

impl Cursor {
    /// The shape a `VELLUM_CURSOR_` value names, or `None` for a value this host does not know.
    fn from_c(value: u32) -> Option<Cursor> {
        Some(match value {
            VELLUM_CURSOR_DEFAULT => Cursor::Icon(CursorIcon::Default),
            VELLUM_CURSOR_POINTER => Cursor::Icon(CursorIcon::Pointer),
            VELLUM_CURSOR_TEXT => Cursor::Icon(CursorIcon::Text),
            VELLUM_CURSOR_GRAB => Cursor::Icon(CursorIcon::Grab),
            VELLUM_CURSOR_GRABBING => Cursor::Icon(CursorIcon::Grabbing),
            VELLUM_CURSOR_NOT_ALLOWED => Cursor::Icon(CursorIcon::NotAllowed),
            VELLUM_CURSOR_HIDDEN => Cursor::Hidden,
            _ => return None,
        })
    }
}

/// The window calls `carry_out` makes. `Window` implements it, and the tests record the calls
/// with a fake.
pub trait WindowControl {
    fn set_ime_allowed(&self, allowed: bool);
    fn set_ime_cursor_area(&self, position: LogicalPosition<f32>, size: LogicalSize<f32>);
    fn set_cursor(&self, icon: CursorIcon);
    fn set_cursor_visible(&self, visible: bool);
    fn has_focus(&self) -> bool;
    fn request_user_attention(&self, kind: Option<UserAttentionType>);
    fn set_title(&self, title: &str);
}

impl WindowControl for Window {
    fn set_ime_allowed(&self, allowed: bool) {
        Window::set_ime_allowed(self, allowed);
    }
    fn set_ime_cursor_area(&self, position: LogicalPosition<f32>, size: LogicalSize<f32>) {
        Window::set_ime_cursor_area(self, position, size);
    }
    fn set_cursor(&self, icon: CursorIcon) {
        Window::set_cursor(self, icon);
    }
    fn set_cursor_visible(&self, visible: bool) {
        Window::set_cursor_visible(self, visible);
    }
    fn has_focus(&self) -> bool {
        Window::has_focus(self)
    }
    fn request_user_attention(&self, kind: Option<UserAttentionType>) {
        Window::request_user_attention(self, kind);
    }
    fn set_title(&self, title: &str) {
        Window::set_title(self, title);
    }
}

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
    /// Draw the pointer in this shape.
    SetCursor(Cursor),
    /// Bounce the dock icon or flash the taskbar button, while the window is not focused.
    Attention,
    SetTitle(String),
}

impl Request {
    /// The request `raw` describes, or `None` for a kind this host does not know or a request
    /// that lacks the text it needs.
    ///
    /// # Safety
    ///
    /// `raw.text` is NULL or a NUL-terminated string that lives for the call, as
    /// `vellum_client_next_request` gives it.
    #[expect(unsafe_code, reason = "reading the library's string")]
    pub unsafe fn from_c(raw: &VellumRequest) -> Option<Request> {
        let text = || {
            (!raw.text.is_null()).then(|| {
                // SAFETY: the caller's promise about `text`.
                let text = unsafe { CStr::from_ptr(raw.text) };
                text.to_string_lossy().into_owned()
            })
        };
        Some(match raw.kind {
            VELLUM_REQUEST_BEGIN_TEXT_ENTRY => Request::BeginTextEntry {
                x: raw.x,
                y: raw.y,
                width: raw.width,
                height: raw.height,
            },
            VELLUM_REQUEST_END_TEXT_ENTRY => Request::EndTextEntry,
            VELLUM_REQUEST_SHARE => Request::Share(PathBuf::from(text()?)),
            VELLUM_REQUEST_HAPTIC => Request::Haptic,
            VELLUM_REQUEST_OPEN_URL => Request::OpenUrl(text()?),
            VELLUM_REQUEST_QUIT => Request::Quit,
            VELLUM_REQUEST_COPY => Request::Copy(text()?),
            VELLUM_REQUEST_PASTE => Request::Paste,
            VELLUM_REQUEST_SWAP => Request::Swap(text()?),
            VELLUM_REQUEST_RELOAD => Request::Reload,
            VELLUM_REQUEST_SET_CURSOR => Request::SetCursor(Cursor::from_c(raw.haptic)?),
            VELLUM_REQUEST_ATTENTION => Request::Attention,
            VELLUM_REQUEST_SET_TITLE => Request::SetTitle(text()?),
            _ => return None,
        })
    }
}

/// What the host must do after a request, beyond carrying it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Answer with `vellum_client_paste`.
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
pub fn carry_out(
    window: Option<&dyn WindowControl>,
    clipboard: &mut Clipboard,
    request: Request,
) -> Outcome {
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
        Request::SetCursor(cursor) => {
            if let Some(window) = window {
                match cursor {
                    Cursor::Icon(icon) => {
                        window.set_cursor_visible(true);
                        window.set_cursor(icon);
                    }
                    Cursor::Hidden => window.set_cursor_visible(false),
                }
            }
        }
        // A focused player is already looking at the window, so only an unfocused window is
        // asked to get attention.
        Request::Attention => {
            if let Some(window) = window
                && !window.has_focus()
            {
                window.request_user_attention(Some(UserAttentionType::Informational));
            }
        }
        Request::SetTitle(title) => {
            if let Some(window) = window {
                window.set_title(&title);
            }
        }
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
    use std::ffi::CString;

    use super::*;

    const HEADER: &str = include_str!("../../vellum_client/include/vellum_client.h");

    /// The request kinds in the header that this host does not carry out.
    const NOT_YET_CARRIED_OUT: [&str; 0] = [];

    /// A window that records what `carry_out` asks of it.
    #[derive(Default)]
    struct FakeWindow {
        focused: bool,
        calls: std::cell::RefCell<Vec<String>>,
    }

    impl WindowControl for FakeWindow {
        fn set_ime_allowed(&self, allowed: bool) {
            self.calls.borrow_mut().push(format!("ime {allowed}"));
        }
        fn set_ime_cursor_area(&self, _: LogicalPosition<f32>, _: LogicalSize<f32>) {}
        fn set_cursor(&self, icon: CursorIcon) {
            self.calls.borrow_mut().push(format!("cursor {icon:?}"));
        }
        fn set_cursor_visible(&self, visible: bool) {
            self.calls.borrow_mut().push(format!("visible {visible}"));
        }
        fn has_focus(&self) -> bool {
            self.focused
        }
        fn request_user_attention(&self, kind: Option<UserAttentionType>) {
            self.calls.borrow_mut().push(format!("attention {kind:?}"));
        }
        fn set_title(&self, title: &str) {
            self.calls.borrow_mut().push(format!("title {title}"));
        }
    }

    /// Decodes `raw` and carries it out on `window`.
    #[expect(unsafe_code, reason = "reading a request as the library gives it")]
    fn run(window: &FakeWindow, raw: &VellumRequest) {
        // SAFETY: the text is NULL or lives for the call.
        let request = unsafe { Request::from_c(raw) }.expect("a known request");
        carry_out(Some(window), &mut Clipboard::default(), request);
    }

    #[test]
    #[expect(unsafe_code, reason = "reading a request as the library gives it")]
    fn cursor_attention_and_title_requests_are_carried_out() {
        let window = FakeWindow::default();
        for (value, icon) in [
            (VELLUM_CURSOR_DEFAULT, CursorIcon::Default),
            (VELLUM_CURSOR_POINTER, CursorIcon::Pointer),
            (VELLUM_CURSOR_TEXT, CursorIcon::Text),
            (VELLUM_CURSOR_GRAB, CursorIcon::Grab),
            (VELLUM_CURSOR_GRABBING, CursorIcon::Grabbing),
            (VELLUM_CURSOR_NOT_ALLOWED, CursorIcon::NotAllowed),
        ] {
            window.calls.borrow_mut().clear();
            let raw = VellumRequest {
                kind: VELLUM_REQUEST_SET_CURSOR,
                haptic: value,
                ..VellumRequest::default()
            };
            run(&window, &raw);
            assert_eq!(
                *window.calls.borrow(),
                ["visible true".to_string(), format!("cursor {icon:?}")]
            );
        }
        window.calls.borrow_mut().clear();
        let hidden = VellumRequest {
            kind: VELLUM_REQUEST_SET_CURSOR,
            haptic: VELLUM_CURSOR_HIDDEN,
            ..VellumRequest::default()
        };
        run(&window, &hidden);
        assert_eq!(*window.calls.borrow(), ["visible false"]);

        // An unfocused window is asked for attention, a focused one is not.
        window.calls.borrow_mut().clear();
        let attention = VellumRequest {
            kind: VELLUM_REQUEST_ATTENTION,
            ..VellumRequest::default()
        };
        run(&window, &attention);
        assert_eq!(
            *window.calls.borrow(),
            ["attention Some(Informational)".to_string()]
        );
        let focused = FakeWindow {
            focused: true,
            ..FakeWindow::default()
        };
        run(&focused, &attention);
        assert!(focused.calls.borrow().is_empty());

        window.calls.borrow_mut().clear();
        let text = CString::new("Vellum - game").unwrap();
        let title = VellumRequest {
            kind: VELLUM_REQUEST_SET_TITLE,
            text: text.as_ptr(),
            ..VellumRequest::default()
        };
        run(&window, &title);
        assert_eq!(*window.calls.borrow(), ["title Vellum - game"]);

        // A cursor value this host does not know is dropped.
        let unknown = VellumRequest {
            kind: VELLUM_REQUEST_SET_CURSOR,
            haptic: 99,
            ..VellumRequest::default()
        };
        // SAFETY: the text is NULL.
        assert_eq!(unsafe { Request::from_c(&unknown) }, None);
    }

    #[test]
    #[expect(unsafe_code, reason = "reading a request as the library gives it")]
    fn every_request_kind_in_the_header_has_a_handler() {
        let kinds: Vec<_> = HEADER
            .lines()
            .filter_map(|line| line.trim().strip_prefix("VELLUM_REQUEST_"))
            .map(|line| line.split_once('=').unwrap())
            .collect();
        assert!(kinds.len() >= 10, "the header's request kinds are found");
        let text = CString::new("https://example.com").unwrap();
        for (name, value) in kinds {
            let raw = VellumRequest {
                kind: value.trim().trim_end_matches(',').parse().unwrap(),
                text: text.as_ptr(),
                ..VellumRequest::default()
            };
            // SAFETY: the text lives for the call. `carry_out` exhaustively matches the
            // decoded request, so successful decoding guarantees a handler.
            let decoded = unsafe { Request::from_c(&raw) };
            let name = name.trim_end();
            if NOT_YET_CARRIED_OUT.contains(&name) {
                assert!(
                    decoded.is_none(),
                    "VELLUM_REQUEST_{name} has a handler now: remove it from NOT_YET_CARRIED_OUT",
                );
            } else {
                assert!(
                    decoded.is_some(),
                    "VELLUM_REQUEST_{name} has no desktop handler"
                );
            }
        }
        let unknown = VellumRequest {
            kind: 99,
            ..VellumRequest::default()
        };
        // SAFETY: the text is NULL.
        assert_eq!(unsafe { Request::from_c(&unknown) }, None);
        let copy_without_text = VellumRequest {
            kind: VELLUM_REQUEST_COPY,
            ..VellumRequest::default()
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
