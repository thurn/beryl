//! The client's host: the window and event loop that drive the client and render its frames
//! (docs/vellum-3d.md, "Hosts"). `frames` is the loop every host runs, apart from any window;
//! `winit_host` (behind the `winit` feature, which the desktop library leaves out) uses winit
//! for macOS and Windows, `display` follows the rate and scale of the display its window is on,
//! and `windowless` draws into an offscreen
//! target on a timer, for runs with no window, `images` says where card images download from, and `headless` (behind its feature) draws the
//! frames of a recording at moments an agent asks for. `drive` (behind its feature) plays a
//! script of actions on the display's clock. The Swift and Kotlin apps use `native_surface`
//! through `vellum_client`'s C functions. `dialog` shows an error that stops the app before it has
//! a window.

mod assets;
mod cache_maintenance;
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
mod clipboard;
mod data_watch;
pub mod dialog;
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
mod display;
#[cfg(feature = "drive")]
mod drive;
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
mod events;
mod feed;
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
pub mod focus;
mod frames;
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
pub mod gamepad;
#[cfg(feature = "headless")]
mod headless;
mod images;
mod inbox;
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
mod language;
mod language_table;
#[cfg(all(feature = "winit", target_os = "macos"))]
mod macos;
#[cfg(all(feature = "winit", target_os = "macos"))]
mod macos_motion;
mod motion;
pub mod native_surface;
pub mod pad_math;
mod performance;
pub mod rate;
mod threads;
pub mod timing;
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
mod window_attributes;
mod windowless;
#[cfg(all(feature = "winit", target_os = "windows"))]
mod windows_motion;
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
mod winit_host;

pub use assets::{Assets, Scans, match_faces, match_faces_with_table, spawn_glyph_worker};
pub use data_watch::{DataWatch, WatchingData};
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
pub use display::{Display, DisplayWatch, ReadDisplay, changed};
#[cfg(feature = "drive")]
pub use drive::Drive;
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
pub use events::{Translator, modifiers_from};
pub use frames::{
    Chosen, Draw, Feed, FrameLoop, NoFeed, Opened, Opening, Shown, Sleep, Ticked, Ticks, When,
};
#[cfg(feature = "headless")]
pub use headless::{Headless, HeadlessPage};
pub use images::ImageOrigin;
pub use inbox::Inbox;
pub use language_table::{LanguageTable, language_code, open_language_table};
pub use motion::{ReadReduceMotion, SystemMotion, reduce_motion_input, send_system_motion};
pub use native_surface::{NativeSurface, Wakeup};
pub use threads::{
    Class, Handle, asset_thread, current_class, interactive_thread, registry, set_class,
    spawn_named, utility_thread,
};
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
pub use window_attributes::{MIN_HEIGHT, MIN_WIDTH, attributes};
pub use windowless::{Windowless, WindowlessOptions};
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
pub use winit_host::{Options, WindowMode, WinitHost, is_fullscreen_key};

#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
mod winit_screen;
