//! Versions of the app on disk, shared by the host, which loads a version, and the library,
//! which downloads the next one. Both may be different builds, so this crate depends on no other
//! Vellum crate and keeps fields of `current.json` that it does not know.
//!
//! Everything lives in `update/` under the per-user data folder ([`installed_base`] on macOS and Windows):
//!
//! ```text
//! update/
//!   current.json     which version runs (`Current`)
//!   current.lock     serializes changes to current.json across the host and library
//!   launches.json    the host's recent launches, to notice a version that crashes (`Launches`)
//!   versions/<sha>/  one folder per version: manifest.json, manifest.sig and the files it lists
//!   store/<sha256>   downloaded files by content hash; version folders link or copy from here
//!   staging/         downloads in progress, named <sha256>.part (<sha256>.zst.part for a
//!                    file's compressed copy)
//! ```
//!
//! [`manifest`] parses and verifies the signed manifest that describes a version.
//! [`select`] chooses between the version `current.json` names and the seed version the
//! installed app carries, and [`cleanup`] deletes versions and stored files nothing needs.
//! With the `updater` feature, which only the library enables, [`updater`] polls for a new
//! version and downloads it through [`fetch`].

pub mod assemble;
pub mod atomic;
pub mod cleanup;
#[cfg(feature = "updater")]
mod compressed;
mod confined;
pub mod current;
#[cfg(feature = "updater")]
mod download;
#[cfg(feature = "updater")]
pub mod fetch;
#[cfg(feature = "updater")]
pub mod host_replace;
pub mod key;
pub mod launches;
pub mod manifest;
#[cfg(feature = "updater")]
mod patch;
pub mod paths;
pub mod select;
#[cfg(feature = "updater")]
pub mod updater;
pub mod verify;

pub use crate::assemble::{assemble, link_or_copy};
pub use crate::atomic::write_atomic;
pub use crate::cleanup::{Cleanup, cleanup};
pub use crate::current::{
    Accepted, CANARY_CHANNEL, Current, FORMAT, PUBLIC_CHANNEL, followed_channel,
};
pub use crate::key::{Keys, PublicKey, RELEASE_PUBLIC_KEYS};
pub use crate::launches::{Launch, Launches};
pub use crate::manifest::{MANIFEST_FORMAT, Manifest, Refusal};
pub use crate::paths::{Layout, installed_base, is_name};
pub use crate::select::{Choice, Reason, Seed, Version, select};
#[cfg(feature = "updater")]
pub use crate::updater::{
    Config, GroupOptions, ReadyFile, ReadyGroup, Report, Severity, Signals, UPDATE_HOST, Updater,
};
pub use crate::verify::{
    VerifiedVersion, VerifyError, platform, verify_installed_manifest, verify_installed_version,
};
