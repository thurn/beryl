//! Keeping the window and the saved Full Screen setting the same: a change of the setting
//! changes the window, and a key that changes the window tells the client (`Input::Device`
//! with `Fullscreen`) so that the setting follows.

use app_client::Input;
use app_client::settings::{Settings, WindowMode};
use kit_ui::input::Input as DeviceInput;
use winit::window::Window;

use super::platform::{is_fullscreen, set_fullscreen};

/// The window's mode as the saved setting names it.
pub(super) fn of_window(window: &Window) -> WindowMode {
    if is_fullscreen(window) {
        WindowMode::Fullscreen
    } else {
        WindowMode::Windowed
    }
}

/// Carries out the setting in `settings` when it differs from `applied`, the mode the window
/// was last put in. A run that does not follow the saved setting has no `applied`.
pub(super) fn follow(window: &Window, applied: &mut Option<WindowMode>, settings: &Settings) {
    let Some(applied) = applied else {
        return;
    };
    if *applied != settings.window_mode {
        set_fullscreen(window, settings.window_mode == WindowMode::Fullscreen);
        *applied = of_window(window);
    }
}

/// Toggles the window after a press of the full screen key, and returns what the client is
/// told. `applied` follows the window, so that the setting the client then saves is not
/// carried out a second time.
pub(super) fn toggled(window: &Window, applied: &mut Option<WindowMode>) -> Input {
    set_fullscreen(window, !is_fullscreen(window));
    let mode = of_window(window);
    if let Some(applied) = applied {
        *applied = mode;
    }
    Input::Device(DeviceInput::Fullscreen(mode == WindowMode::Fullscreen))
}
