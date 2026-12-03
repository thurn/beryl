//! What the app does with failures: it writes a refused command to the journal, and hands the
//! client the failures found before it existed, such as settings that could not be read.

use app_client::settings::Settings;
use app_client::{Client, Failure, Input};
use beryl_protocol::SessionError;
use beryl_session::journal;

/// Writes the error of a command the session refused to the journal. The client shows no
/// notice for it: a refusal is usually a stale click, which the next view corrects.
pub(super) fn refused(error: &SessionError) {
    journal::info(
        "client",
        "the session refused a command",
        serde_json::json!({ "error": error }),
    );
}

/// Hands the client the player's saved settings, and the notice for any failure found while
/// reading them.
pub(super) fn hand_over(client: &mut Client, settings: Option<Settings>, failure: Option<Failure>) {
    if let Some(settings) = settings {
        client.handle(Input::Settings(settings));
    }
    if let Some(failure) = failure {
        client.handle(Input::Failure(failure));
    }
}
