//! Uploading finished games. When a game the player played ends and "Collect gameplay logs" is
//! on, its final replay file is gzipped and spooled as a [`Kind::Replay`] item, which the
//! uploader sends as `PUT /replays/<install id>/<game id>` to the intake Worker. The game id is
//! the replay file's name without its extension.
//!
//! The file is sent as the session wrote it: a replay holds the seed, both deck lists and every
//! choice, and nothing else, so nothing in it identifies the player.

use std::io::Write as _;
use std::path::Path;
use std::sync::Arc;

use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::json;

use crate::{Headers, Inner, Kind, Level, Telemetry};

/// A handle that uploads finished games' replays, which the session's game threads hold. It
/// can be cloned and used from any thread, and like [`Telemetry`]'s methods it never waits on
/// the network.
#[derive(Clone)]
pub struct Replays {
    inner: Arc<Inner>,
}

impl Telemetry {
    /// A handle for uploading finished games' replays through this telemetry's spool.
    #[must_use]
    pub fn replays(&self) -> Replays {
        Replays {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl Replays {
    /// Gzips the finished game's replay file at `path` and queues it to be sent, and says
    /// whether it was queued. Nothing is read or queued while gameplay logs are off, when the
    /// Worker has no address, or when there is no install id. A file that cannot be read is
    /// journaled, without its path, and dropped.
    pub fn upload(&self, path: &Path) -> bool {
        let inner = &*self.inner;
        if !inner.may_spool(Kind::Replay) {
            return false;
        }
        let Some(install) = crate::lock(&inner.install_id).clone() else {
            return false;
        };
        let Some(game) = path.file_stem().and_then(|stem| stem.to_str()) else {
            return false;
        };
        let game: String = inner
            .scrubber
            .scrub(game)
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let body = match std::fs::read(path).and_then(|bytes| gzip(&bytes)) {
            Ok(body) => body,
            Err(error) => {
                (inner.journal)(
                    Level::Warn,
                    "a finished game's replay could not be read, so it is not sent",
                    json!({ "error": error.kind().to_string() }),
                );
                return false;
            }
        };
        let mut headers = Headers::new();
        headers.insert("install".to_owned(), install.as_str().to_owned());
        headers.insert("game".to_owned(), game);
        inner.spool(Kind::Replay, headers, body)
    }
}

pub(crate) fn gzip(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes)?;
    encoder.finish()
}
