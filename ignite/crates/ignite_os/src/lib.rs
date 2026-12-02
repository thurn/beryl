//! The operating system, behind one trait per module. [`Native`] implements every trait: the
//! macOS half of each module is in `<module>/macos.rs`, the Linux half in `<module>/linux.rs` and
//! the Windows half in `<module>/windows.rs`, so they can be written apart. Code that macOS and
//! Linux share is in `<module>/unix.rs`.
//!
//! This is the only crate where `unsafe` is allowed.

pub mod clones;
pub mod files;
pub mod hostcpu;
pub mod ipc;
pub mod jobserver;
pub mod notify;
pub mod occupants;
pub mod paths;
pub mod proc;
#[cfg(target_os = "linux")]
mod procfs;
pub mod service;
pub mod system;
pub mod terminate;
pub mod usage;

/// The running operating system's implementation of every trait in this crate.
#[derive(Clone, Copy, Debug, Default)]
pub struct Native;
