//! How the desktop host carries out the client's requests: the input method over a text field,
//! the clipboard, and showing a file or opening a link with the system's programs.

use kit_ui::input::Input as DeviceInput;
use std::path::Path;
use std::process::Command;

use app_client::Input;
use app_client::command::Request;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::window::Window;

use crate::clipboard::Clipboard;

/// Carries out one of the client's requests, and returns the input that answers it, if any. A
/// desktop has no haptics, and its text fields are edited in place, so text entry only turns
/// the input method on over the field.
pub(super) fn carry_out(
    window: &Window,
    clipboard: &mut Clipboard,
    request: Request,
) -> Option<Input> {
    match request {
        Request::BeginTextEntry { rect, .. } => {
            window.set_ime_allowed(true);
            window.set_ime_cursor_area(
                LogicalPosition::new(rect.x, rect.y),
                LogicalSize::new(rect.width, rect.height),
            );
        }
        Request::EndTextEntry => window.set_ime_allowed(false),
        Request::Copy(text) => clipboard.copy(text),
        Request::Paste => {
            return clipboard
                .paste()
                .map(|text| Input::Device(DeviceInput::Paste(text)));
        }
        Request::Share { path } => reveal(&path),
        Request::OpenUrl(url) => open_url(url),
        // A desktop has no haptics. The app's feed saves the settings, plays the sound,
        // replays a recording, takes the bug report's picture, saves the report, exports the
        // reports and ends the run on a quit, as it sees each request first (`Feed::request`).
        Request::Haptic(_)
        | Request::ExportBugs
        | Request::FreezeFrame
        | Request::SaveBug { .. }
        | Request::SaveSettings(_)
        | Request::Music(_)
        | Request::Audio { .. }
        | Request::Replay { .. }
        // The developer host leaves the pointer's shape and the dock icon alone.
        | Request::SetCursor(_)
        | Request::Attention
        // This binary is the whole app, with no library to swap or start again.
        | Request::SwapLibrary(_)
        | Request::Reload
        | Request::Quit => {}
    }
    None
}

/// Shows the file at `path` in the system's file browser, on a thread of its own so that the
/// frame thread never waits for it.
fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    let command = ("open", vec!["-R".into(), path.as_os_str().to_owned()]);
    #[cfg(not(target_os = "macos"))]
    let command = (
        "explorer",
        vec![{
            let mut argument = std::ffi::OsString::from("/select,");
            argument.push(path.as_os_str());
            argument
        }],
    );
    spawn(command.0, command.1);
}

/// Opens `url` in the default browser, on a thread of its own.
fn open_url(url: String) {
    #[cfg(target_os = "macos")]
    spawn("open", vec![url.into()]);
    #[cfg(not(target_os = "macos"))]
    spawn(
        "cmd",
        vec!["/C".into(), "start".into(), "".into(), url.into()],
    );
}

fn spawn(program: &'static str, arguments: Vec<std::ffi::OsString>) {
    std::thread::spawn(move || {
        if let Err(error) = Command::new(program).args(&arguments).status() {
            eprintln!("{program} failed: {error}");
        }
    });
}
