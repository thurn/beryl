//! The events that control recording playback.

use vellum_protocol::GameUpdate;
use vellum_protocol::protocol::Status;

/// The event that a recording made with no engine, such as a screen's, holds to put the client
/// on a screen or open a sheet over it before its first view. Its payload is the name of the
/// screen or the sheet (`Screen::name`, `Sheet::name`).
pub const OPEN: &str = "vellum-client-open";

/// The event that a recording made with no engine, such as the testing screen's, holds to give
/// the client the names of the recordings a tools build lists (`Input::Recordings`). Its
/// payload is an array of the names.
pub const RECORDINGS: &str = "vellum-client-recordings";

/// The event that a story holds to give the client a failure (`Input::Failure`) once its
/// screen is shown. Its payload is the failure's name (`Failure::name`).
pub const FAILURE: &str = "vellum-client-failure";

/// The event that a story holds to start the client from the state a previous version of the
/// library handed over when the app updated itself while it ran (`Client::apply_handoff`). Its
/// payload is the handoff's JSON object.
pub const HANDOFF: &str = "vellum-client-handoff";

/// The event that a story holds to have a manual table refuse the other player's version
/// (`Input::VersionMismatch`) and, optionally, the updater answer the check that starts
/// (`Input::UpdateCheck`). Its payload is an object: `mismatch` is the message, and `check` is
/// `"updating"` or `"current"`, or missing.
pub const VERSION: &str = "vellum-client-version";

/// The event that a story holds to tell the client about an update of the app once its screen
/// is shown: the payload `"updating"` is `Input::Updating(true)`, and `{"updated": 412}` is
/// `Input::Updated(412)`. `{"version": 7}` is `Input::Version(7)`, the number shown alone.
pub const UPDATE: &str = "vellum-client-update";

/// A story's startup value for Colourblind indicators, as a JSON boolean.
pub const COLOURBLIND: &str = "vellum-client-colourblind";

/// A story's saved AI effort levels, as a JSON object with an optional `own` (the level the
/// player chose, `Settings::effort`) and an optional `calibrated` (the level calibration
/// measured, `Settings::calibrated_effort`), each from 5 to 100.
pub const EFFORT: &str = "vellum-client-effort";

/// Whether the session follows `update` with its next view unasked, because the game plays on
/// without the viewer, as the fixture transport's `playsOn` says.
#[must_use]
pub fn plays_on(update: &GameUpdate) -> bool {
    matches!(update.view.status, Status::Thinking | Status::Playing)
}
