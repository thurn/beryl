//! Public build artifacts on the hub: large files that hold nothing secret, such as prebuilt
//! test oracles, which a machine uploads with a write token and anyone can download from the
//! hub's public listener without one.
//!
//! - `PUT /artifacts/<name>` stores the request body as the artifact `name`, replacing one of
//!   the same name. It needs a machine's write token and answers only on the private listener.
//! - `GET /artifacts/<name>` answers the artifact's bytes, on the private and public listeners.
//! - `GET /artifacts` answers an [`ArtifactList`], on the private listener.
//!
//! A name is `<kind>-<key>.<extension>`, such as `oracles-3f9a2c.tar.zst`: the kind is lowercase
//! letters, digits and hyphens, the key letters and digits, and the extension `tar.zst` or
//! `tar.gz`. The hub keeps the newest [`KEEP_PER_KIND`] artifacts of each kind, and refuses an
//! upload that would take the total past `[hub] artifact_budget_gb`.

use serde::{Deserialize, Serialize};

use crate::protocol::attachments::size_text;
use crate::time::Timestamp;

/// How many artifacts of one kind the hub keeps, the newest first.
pub const KEEP_PER_KIND: usize = 3;

/// The budget when `[hub] artifact_budget_gb` is unset, in GiB.
pub const DEFAULT_BUDGET_GB: u64 = 10;

/// `[hub] artifact_budget_gb` in bytes.
pub fn budget_bytes(gb: Option<u64>) -> u64 {
    gb.unwrap_or(DEFAULT_BUDGET_GB)
        .saturating_mul(1024 * 1024 * 1024)
}

/// The extensions an artifact may have, each with the media type it is served as.
const EXTENSIONS: &[(&str, &str)] = &[
    (".tar.zst", "application/zstd"),
    (".tar.gz", "application/gzip"),
];

/// The kind of the artifact `name`, such as `oracles` for `oracles-3f9a2c.tar.zst`, or `None`
/// when `name` is not a valid artifact name.
pub fn artifact_kind(name: &str) -> Option<&str> {
    let stem = EXTENSIONS
        .iter()
        .find_map(|(extension, _)| name.strip_suffix(extension))?;
    let (kind, key) = stem.rsplit_once('-')?;
    let kind_ok = !kind.is_empty()
        && kind
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let key_ok = !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric());
    (kind_ok && key_ok).then_some(kind)
}

/// The media type the artifact `name` is served as.
pub fn media_type(name: &str) -> &'static str {
    EXTENSIONS
        .iter()
        .find(|(extension, _)| name.ends_with(extension))
        .map_or("application/octet-stream", |(_, media_type)| media_type)
}

/// One stored artifact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    pub name: String,
    pub bytes: u64,
    /// When it was last uploaded.
    pub modified: Timestamp,
}

/// The reply to `GET /artifacts`: every stored artifact by name and the storage limits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactList {
    pub artifacts: Vec<Artifact>,
    pub budget_bytes: u64,
    /// Free space for a temporary upload on the artifact volume, when the hub can measure it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_bytes: Option<u64>,
    /// `[hub] artifact_keep`: how many artifacts of a kind the hub keeps. An upload of a kind
    /// named here replaces the oldest ones past `keep - 1`, so the client leaves them out of
    /// the room it checks for.
    #[serde(default)]
    pub keep: std::collections::BTreeMap<String, u32>,
}

/// A temporary upload must fit beside all the artifacts already on the filesystem.
pub fn filesystem_full(required: u64, available: u64) -> String {
    format!(
        "artifact filesystem is full: the temporary upload needs at least {} and the filesystem has {} available",
        size_text(required),
        size_text(available)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_kind_key_and_extension() {
        assert_eq!(artifact_kind("oracles-3f9A2c.tar.zst"), Some("oracles"));
        assert_eq!(
            artifact_kind("forge-oracle-ab12.tar.gz"),
            Some("forge-oracle")
        );
        for bad in [
            "oracles.tar.zst",
            "-ab.tar.zst",
            "oracles-.tar.zst",
            "Oracles-ab.tar.zst",
            "oracles-a_b.tar.zst",
            "oracles-ab.zip",
            "../oracles-ab.tar.zst",
            "oracles-ab.tar.zst/x",
        ] {
            assert_eq!(artifact_kind(bad), None, "{bad}");
        }
        assert_eq!(media_type("oracles-ab.tar.gz"), "application/gzip");
    }
}
