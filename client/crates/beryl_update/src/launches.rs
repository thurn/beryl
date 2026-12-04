//! `launches.json`, the host's log of its recent launches. The host adds an entry before it
//! loads a version and marks it once that launch has run for ten seconds or ended cleanly, so
//! an entry left unmarked is a launch that crashed soon after it started.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::atomic::write_atomic;

/// How many launches the log keeps, the newest last.
pub const KEPT: usize = 10;

/// The contents of `launches.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Launches {
    /// The recent launches, oldest first.
    #[serde(default)]
    pub launches: Vec<Launch>,
    /// Fields a newer build wrote that this one does not know, written back unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One launch of the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launch {
    /// When the launch started, in milliseconds since the Unix epoch.
    pub started_ms: u64,
    /// The commit of the version it ran, when that is known.
    pub commit: Option<String>,
    /// Whether it ran the seed version the installed app carries.
    #[serde(default)]
    pub seed: bool,
    /// Whether it ran for ten seconds or ended cleanly. A launch left `false` crashed early.
    #[serde(default)]
    pub ran: bool,
}

impl Launches {
    /// The log at `path`. A missing or unreadable log is an empty one: it only guards against
    /// crashes, and losing it costs at most three more crashed launches.
    pub fn read(path: &Path) -> Launches {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Writes this to `path` with [`write_atomic`].
    ///
    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        let text = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        write_atomic(path, &text)
    }

    /// Adds `launch` as the newest, keeping the newest [`KEPT`].
    pub fn push(&mut self, launch: Launch) {
        self.launches.push(launch);
        let over = self.launches.len().saturating_sub(KEPT);
        self.launches.drain(..over);
    }

    /// How many of the newest launches in a row crashed early.
    pub fn crashed_in_a_row(&self) -> usize {
        self.launches
            .iter()
            .rev()
            .take_while(|launch| !launch.ran)
            .count()
    }

    /// Marks the launch that started at `started_ms` as having run. Returns whether there was
    /// one to mark.
    pub fn mark_ran(&mut self, started_ms: u64) -> bool {
        let found = self
            .launches
            .iter_mut()
            .rev()
            .find(|launch| launch.started_ms == started_ms);
        match found {
            Some(launch) if !launch.ran => {
                launch.ran = true;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(started_ms: u64, ran: bool) -> Launch {
        Launch {
            started_ms,
            commit: Some("aaa".into()),
            seed: false,
            ran,
        }
    }

    #[test]
    fn writes_reads_back_and_keeps_the_newest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update").join("launches.json");
        assert_eq!(Launches::read(&path), Launches::default());
        let mut log = Launches::default();
        for started in 0..15 {
            log.push(launch(started, started % 2 == 0));
        }
        assert_eq!(log.launches.len(), KEPT);
        assert_eq!(log.launches[0].started_ms, 5);
        log.write(&path).unwrap();
        assert_eq!(Launches::read(&path), log);
        std::fs::write(&path, "{\"launches\": [").unwrap();
        assert_eq!(Launches::read(&path), Launches::default());
    }

    #[test]
    fn counts_the_newest_crashes_in_a_row() {
        let mut log = Launches::default();
        assert_eq!(log.crashed_in_a_row(), 0);
        for (started, ran) in [(1, false), (2, true), (3, false), (4, false)] {
            log.push(launch(started, ran));
        }
        assert_eq!(log.crashed_in_a_row(), 2);
        assert!(log.mark_ran(4));
        assert!(!log.mark_ran(4), "already marked");
        assert!(!log.mark_ran(99), "no such launch");
        assert_eq!(log.crashed_in_a_row(), 0);
    }
}
