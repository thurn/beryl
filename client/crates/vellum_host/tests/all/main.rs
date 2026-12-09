//! The integration tests of `vellum_host`, as one binary: each file under `tests/` used
//! to be a binary of its own, and every one of them linked the crate and its dependencies again
//! after each edit.

#[path = "../../../../test_data.rs"]
mod test_data;
#[path = "../../../../test_scans.rs"]
mod test_scans;

mod data_watch;
#[cfg(target_os = "macos")]
mod dialog;
mod display;
mod events;
mod faces;
mod fonts;
mod frames;
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
mod gamepad;
mod icons;
mod localized_faces;
mod motion;
mod native_surface;
mod pacing;
mod pad_math;
mod paints;
mod render_scale;
mod threads;
mod tier;
#[cfg(all(feature = "winit", not(any(target_os = "ios", target_os = "android"))))]
mod window_attributes;

mod asset_cards;
