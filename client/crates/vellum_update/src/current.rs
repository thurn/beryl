//! `current.json`, which says which version runs.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::atomic::write_atomic;

/// The public release channel.
pub const PUBLIC_CHANNEL: &str = "public";

/// The canary release channel.
pub const CANARY_CHANNEL: &str = "canary";

/// The update channel an installed copy follows: `canary` when `current` names it, and
/// `public` otherwise.
#[must_use]
pub fn followed_channel(current: Option<&Current>) -> &'static str {
    if current.is_some_and(|current| current.channel == CANARY_CHANNEL) {
        CANARY_CHANNEL
    } else {
        PUBLIC_CHANNEL
    }
}

/// The format of `current.json` this build writes. It rises only for a change an older reader
/// cannot ignore; a new field alone does not raise it, since readers keep fields they do not know.
pub const FORMAT: u32 = 1;

/// The identity of a signed manifest the updater accepted ([`Current::accepted`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accepted {
    /// The manifest's serial.
    pub serial: u64,
    /// The commit the manifest names.
    pub sha: String,
    /// The SHA-256 of the manifest's bytes, in lowercase hex, which tells this manifest from
    /// another one with the same serial.
    pub manifest: String,
}

/// The contents of `current.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Current {
    /// The file's format, [`FORMAT`] when this build wrote it.
    pub format: u32,
    /// The version that runs: the name of its folder in `update/versions/`.
    pub current: String,
    /// The version that ran before `current`, kept so that a bad update can be undone.
    pub previous: Option<String>,
    /// A version that is downloaded and waits to become `current` at the next start.
    pub pending: Option<String>,
    /// Versions that failed to run or were revoked by a signed release manifest.
    #[serde(default)]
    pub bad: Vec<String>,
    /// The manifest serial of `current`, which rises with every release.
    pub serial: u64,
    /// The release channel the version came from, such as `public`.
    pub channel: String,
    /// The newest signed manifest the updater has verified and accepted, which may name a
    /// version that is still downloading or waiting for a swap. The updater refuses any
    /// manifest whose serial is not higher, except this same manifest, so that a download can
    /// resume. It is kept across restarts and across a crash fallback, so an older release can
    /// never replace a newer one that was accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted: Option<Accepted>,
    /// Fields a newer build wrote that this one does not know, written back unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Current {
    /// A file of this build's format naming `current` from `channel` at `serial`, with no
    /// other version and no field it does not know.
    pub fn new(current: String, serial: u64, channel: String) -> Current {
        Current {
            format: FORMAT,
            current,
            previous: None,
            pending: None,
            bad: Vec::new(),
            serial,
            channel,
            accepted: None,
            extra: Map::new(),
        }
    }

    /// The highest serial this install has run or accepted: no manifest at or below it is
    /// newer.
    pub fn floor(&self) -> u64 {
        self.accepted
            .as_ref()
            .map_or(self.serial, |accepted| accepted.serial.max(self.serial))
    }

    /// The serial `commit` was accepted at, when it is the commit of [`Current::accepted`].
    /// A rollback is a manifest with a higher serial naming an older commit, so this can be
    /// higher than the serial in that commit's folder.
    pub fn accepted_serial(&self, commit: &str) -> Option<u64> {
        self.accepted
            .as_ref()
            .filter(|accepted| accepted.sha == commit)
            .map(|accepted| accepted.serial)
    }

    /// Whether `sha` is in the `bad` list, so that it is never run or downloaded again.
    pub fn is_bad(&self, sha: &str) -> bool {
        self.bad.iter().any(|bad| bad == sha)
    }

    /// Adds `sha` to the `bad` list, once.
    pub fn mark_bad(&mut self, sha: &str) {
        if !self.is_bad(sha) {
            self.bad.push(sha.to_owned());
        }
    }

    /// The `current.json` at `path`: `Ok(None)` when there is none.
    ///
    /// # Errors
    ///
    /// When the file cannot be read, is not a `Current`, or has a format newer than [`FORMAT`],
    /// which this build cannot understand.
    pub fn read(path: &Path) -> Result<Option<Current>, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        let current: Current =
            serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
        if current.format > FORMAT {
            return Err(format!(
                "{}: format {} is newer than {FORMAT}",
                path.display(),
                current.format
            ));
        }
        Ok(Some(current))
    }

    /// Writes this to `path` with [`write_atomic`], so a crash leaves the old file or this one.
    ///
    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        let text = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        write_atomic(path, &text)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::atomic::stage;

    fn sample() -> Current {
        Current {
            format: FORMAT,
            current: "aaa".into(),
            previous: Some("bbb".into()),
            pending: None,
            bad: vec!["ccc".into()],
            serial: 41,
            channel: "public".into(),
            accepted: Some(Accepted {
                serial: 42,
                sha: "ddd".into(),
                manifest: "eee".into(),
            }),
            extra: Map::new(),
        }
    }

    #[test]
    fn writes_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update").join("current.json");
        assert_eq!(Current::read(&path), Ok(None));
        sample().write(&path).unwrap();
        assert_eq!(Current::read(&path), Ok(Some(sample())));
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["current.json"], "no temporary file is left");
    }

    #[test]
    fn an_unknown_field_survives_a_rewrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("current.json");
        let mut newer = serde_json::to_value(sample()).unwrap();
        newer["rollout"] = json!({"percent": 10});
        std::fs::write(&path, newer.to_string()).unwrap();
        let mut read = Current::read(&path).unwrap().unwrap();
        read.serial = 42;
        read.write(&path).unwrap();
        let written: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(written["rollout"], json!({"percent": 10}));
        assert_eq!(written["serial"], json!(42));
    }

    #[test]
    fn a_crash_before_the_rename_leaves_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("current.json");
        sample().write(&path).unwrap();
        let mut next = sample();
        next.current = "ddd".into();
        let text = serde_json::to_vec(&next).unwrap();
        let partial = stage(&path, &text).unwrap();
        assert!(partial.is_file());
        assert_eq!(Current::read(&path), Ok(Some(sample())));
    }

    #[test]
    fn a_newer_format_or_a_broken_file_is_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("current.json");
        let mut newer = serde_json::to_value(sample()).unwrap();
        newer["format"] = json!(FORMAT + 1);
        std::fs::write(&path, newer.to_string()).unwrap();
        assert!(Current::read(&path).is_err());
        std::fs::write(&path, "{\"format\": 1, \"curr").unwrap();
        assert!(Current::read(&path).is_err());
    }

    #[test]
    fn followed_channel_defaults_to_public_unless_current_names_canary() {
        assert_eq!(followed_channel(None), PUBLIC_CHANNEL);
        assert_eq!(followed_channel(Some(&sample())), PUBLIC_CHANNEL);
        let mut canary = sample();
        canary.channel = CANARY_CHANNEL.to_owned();
        assert_eq!(followed_channel(Some(&canary)), CANARY_CHANNEL);
        canary.channel = "other".to_owned();
        assert_eq!(followed_channel(Some(&canary)), PUBLIC_CHANNEL);
    }
}
