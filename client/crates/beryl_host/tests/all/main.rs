//! The integration tests of `beryl_host`, as one binary: each file under `tests/` used
//! to be a binary of its own, and every one of them linked the crate and its dependencies again
//! after each edit.

#[path = "../../../../test_data.rs"]
mod test_data;
#[path = "../../../../test_scans.rs"]
mod test_scans;

mod data_watch;
#[cfg(target_os = "macos")]
mod dialog;
mod events;
mod faces;
mod frames;
mod icons;
mod native_surface;
mod pacing;
mod pad_math;
mod paints;
mod threads;
mod tier;

mod asset_cards;
