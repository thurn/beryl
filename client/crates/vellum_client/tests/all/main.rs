//! The integration tests of `vellum_client`, as one binary: each file under `tests/` used
//! to be a binary of its own, and every one of them linked the crate and its dependencies again
//! after each edit.

#[path = "../../../../test_data.rs"]
mod test_data;

mod app;
mod audio;
mod autoplay;
mod bugs;
mod close;
mod complete;
mod delegate;
mod drive;
mod ffi;
mod ffi_computer;
mod fixture;
mod folders;
mod frame_log;
mod freeze_install;
mod game_stopped;
mod host_parity;
mod journal;
mod key_parity;
mod lifecycle_game;
mod live;
mod mana_in_response;
mod mobile_settings;
#[cfg(any(target_os = "macos", all(windows, target_arch = "x86_64")))]
mod native_crash;
mod nav_game;
mod offline_services;
mod playground;
mod session;
mod settings;
#[cfg(any(all(target_os = "macos", target_arch = "aarch64"), windows))]
mod surface_window;
mod swap;
mod swap_mismatch;
mod sweep;
mod sync;
mod telemetry;
mod telemetry_timing;
mod update_notice;
mod write_failures;
