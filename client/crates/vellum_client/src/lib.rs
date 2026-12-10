//! The client's client: the crates that make up the native 3D app, and the app itself
//! (`vellum`, in `main.rs`). On the phones it is a library whose C functions (`ffi`) the Swift
//! and Kotlin apps call.

pub mod app;
pub mod audio;
#[cfg(feature = "tools")]
pub mod autoplay;
pub mod bugs;
pub mod calibration;
pub mod cards;
#[cfg(feature = "tools")]
pub mod crash_test;
mod data;
pub mod ffi;
pub mod field;
pub mod fixture;
pub mod frame_log;
pub mod frame_trace;
mod frame_writer;
#[cfg(feature = "tools")]
pub mod freeze_install;
mod images;
pub mod launcher;
#[cfg(all(feature = "tools", any(unix, windows)))]
pub mod live;
pub mod load;
pub mod options;
mod places;
#[cfg(feature = "tools")]
pub mod playground;
pub mod session;
pub mod settings;
pub mod sync;
pub mod tier;
mod updates;
