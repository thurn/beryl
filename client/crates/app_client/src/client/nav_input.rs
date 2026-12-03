//! Navigation actions and controller events (`Input::Nav` and `Input::Pad`). The client keeps
//! the last one it was handed, so that a test can see an event a host or the driver gave
//! reached it. Nothing acts on them yet: the bindings will map controller buttons to navigation
//! actions, and focus movement will act on those.

use kit_ui::input::Input as DeviceInput;

use super::Client;

impl Client {
    /// Takes a navigation action or a controller event.
    pub(super) fn nav_input(&mut self, event: DeviceInput) {
        debug_assert!(matches!(event, DeviceInput::Nav(_) | DeviceInput::Pad(_)));
        self.features.navigation.carried = Some(event);
    }

    /// The last navigation action or controller event the client was handed, if any.
    #[must_use]
    pub fn last_nav_input(&self) -> Option<&DeviceInput> {
        self.features.navigation.carried.as_ref()
    }
}
