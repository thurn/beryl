//! The recording a failed run leaves behind: every view and the card records the session sent
//! the client, written as a recordings pack (`vellum_inspect::pack`) of one recording named
//! `NAME`, which the `just client` tools open when `VELLUM_CLIENT_PACK` names the file.
//!
//! It holds views and no replies to the client's presses, as a bug report's recording does
//! (`vellum_session::bugs`), so the tools show each view the run reached, in order.

use std::path::{Path, PathBuf};

use app_client::Input;
use vellum_inspect::pack::{self, Recorded};
use vellum_inspect::recordings::PACK_ENV;
use vellum_protocol::ipc::{CARD_RECORDS, CHOOSE, FixtureMessage, GAME_UPDATE, SET_STOPS};
use vellum_session::Seat;

use super::{Run, seat_number};

/// The name of the one recording in a failed run's pack.
pub const NAME: &str = "autoplay";

/// The folder a run writes its recording in unless a test names another: `autoplay` in the
/// per-machine cache (`$VELLUM_CACHE`), never in the repository, which is public.
#[must_use]
pub fn default_dir() -> PathBuf {
    pack::machine_cache().join("autoplay")
}

/// What the session has sent the client so far, as a recording's messages.
#[derive(Debug)]
pub struct Messages(Vec<FixtureMessage>);

impl Default for Messages {
    /// Starts with the answers a recording's player needs before its views, as a bug report's
    /// recording does: a `choose` and a `set_stops` that answer with nothing.
    fn default() -> Self {
        Self(vec![
            FixtureMessage::response(CHOOSE, &()),
            FixtureMessage::response(SET_STOPS, &()),
        ])
    }
}

impl Messages {
    /// Keeps `input` if a recording holds it: the card records and each view.
    pub fn keep(&mut self, input: &Input) {
        match input {
            Input::Cards(records) => self
                .0
                .push(FixtureMessage::response(CARD_RECORDS, records.as_ref())),
            Input::Update(update) => self.0.push(FixtureMessage::Event {
                event: GAME_UPDATE.to_owned(),
                payload: serde_json::to_value(update.as_ref()).expect("a view serializes"),
            }),
            _ => {}
        }
    }
}

/// Writes `messages` as the recording of `run` in `dir`, and gives the file's path.
///
/// # Errors
///
/// When the file cannot be written.
pub fn write(dir: &Path, run: &Run, messages: Messages) -> Result<PathBuf, String> {
    let path = dir.join(format!(
        "autoplay-{}-{}-seat{}-{}x{}.bin",
        run.seed,
        run.start.file_part(),
        seat_number(run.seat),
        run.size.width,
        run.size.height
    ));
    pack::write(
        &path,
        vec![Recorded {
            name: NAME.to_owned(),
            seat: run.seat,
            messages: Ok(messages.0),
        }],
    )?;
    Ok(path)
}

/// The command that opens the recording at `path` of `run` with the `client` tools.
#[must_use]
pub fn open_command(path: &Path, run: &Run) -> String {
    let seat = if run.seat == Seat::P0 {
        "you"
    } else {
        "opponent"
    };
    format!(
        "{PACK_ENV}={} just client info {NAME} --seat {seat} --size {}x{}",
        path.display(),
        run.size.width,
        run.size.height
    )
}
