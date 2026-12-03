//! Versions of the app on disk, shared by the host, which loads a version, and the library,
//! which downloads the next one. Both may be different builds, so this crate depends on no other
//! Beryl crate and keeps fields of `current.json` that it does not know.
//!
//! Everything lives in `update/` under the per-user data folder ([`installed_base`] on macOS and Windows):
//!
//! ```text
//! update/
//!   current.json     which version runs (`Current`)
//!   versions/<sha>/  one folder per version: manifest.json, manifest.sig and the files it lists
//!   store/<sha256>   downloaded files by content hash; version folders link or copy from here
//!   staging/         downloads in progress, named <sha256>.part
//! ```
//!
//! [`manifest`] parses and verifies the signed manifest that describes a version.
//! [`select`] chooses between the version `current.json` names and the seed version the
//! installed app carries, and [`cleanup`] deletes versions and stored files nothing needs.

pub mod assemble;
pub mod atomic;
pub mod cleanup;
pub mod current;
pub mod key;
pub mod manifest;
pub mod paths;
pub mod select;

pub use crate::assemble::{assemble, link_or_copy};
pub use crate::atomic::write_atomic;
pub use crate::cleanup::{Cleanup, cleanup};
pub use crate::current::{Current, FORMAT};
pub use crate::key::{Keys, PublicKey, RELEASE_PUBLIC_KEY};
pub use crate::manifest::{MANIFEST_FORMAT, Manifest, Refusal};
pub use crate::paths::{Layout, installed_base, is_name};
pub use crate::select::{Choice, Reason, Seed, Version, select};
