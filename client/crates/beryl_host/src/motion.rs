//! The operating system's reduce-motion preference, read by the desktop host at startup and on
//! system changes so the client core never reads system state directly.

use app_client::Input;
use kit_ui::input::Input as DeviceInput;

use crate::{FrameLoop, Ticks};

/// A source of the operating system's reduce-motion preference.
pub trait ReadReduceMotion {
    /// Returns `Some(true)` when the system asks for reduced motion, `Some(false)` when it does
    /// not, or `None` when the platform has no reader wired here.
    fn read_reduce_motion(&self) -> Option<bool>;
}

/// Reads the operating system's reduce-motion preference.
pub struct SystemMotion;

impl ReadReduceMotion for SystemMotion {
    fn read_reduce_motion(&self) -> Option<bool> {
        #[cfg(all(feature = "winit", target_os = "macos"))]
        {
            Some(crate::macos_motion::reduce_motion())
        }
        #[cfg(not(all(feature = "winit", target_os = "macos")))]
        {
            None
        }
    }
}

/// Keeps any OS reduce-motion change observer alive while the window is open.
#[cfg(all(feature = "winit", target_os = "macos"))]
pub(crate) type MotionObserver = Option<crate::macos_motion::MotionObserver>;
#[cfg(all(
    feature = "winit",
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
pub(crate) type MotionObserver = ();

/// Starts observing OS reduce-motion changes, forwarding updates to `proxy`.
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
pub(crate) fn observe_motion(
    proxy: &winit::event_loop::EventLoopProxy<crate::winit_host::UserEvent>,
) -> MotionObserver {
    #[cfg(target_os = "macos")]
    {
        crate::macos_motion::MotionObserver::new(proxy.clone())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = proxy;
    }
}

/// Converts a system reduce-motion flag into the device input the client expects.
#[must_use]
pub fn reduce_motion_input(reduced: bool) -> Input {
    Input::Device(DeviceInput::ReduceMotion(reduced))
}

/// Sends the operating system's reduce-motion preference to `frames` when `reader` reports one.
pub fn send_startup_motion<T: Ticks>(frames: &mut FrameLoop<T>, reader: &impl ReadReduceMotion) {
    if let Some(reduced) = reader.read_reduce_motion() {
        frames.handle(reduce_motion_input(reduced));
    }
}
