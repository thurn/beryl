//! What the app does with failures: it writes a refused command to the journal, and hands the
//! client the failures found before it existed, such as settings that could not be read.

use app_client::settings::Settings;
use app_client::{Client, Failure, Input};
use vellum_protocol::SessionError;
use vellum_session::journal;

/// Writes the error of a command the session refused to the journal. The client shows a notice
/// only for a refused start (`Reply::Started`), which no view follows: any other refusal is
/// usually a stale click, which the next view corrects.
pub(super) fn refused(error: &SessionError) {
    journal::info(
        "client",
        "the session refused a command",
        serde_json::json!({ "error": error }),
    );
}

/// Writes the GPU device's first fault to the journal. The renderer draws nothing after it: the
/// desktop app closes, and a phone app stays open without drawing.
pub(super) fn gpu_fault(fault: &vellum_render::GpuFault) {
    let kind = match fault.kind {
        vellum_render::FaultKind::Lost => "lost",
        vellum_render::FaultKind::Error => "error",
    };
    journal::error(
        "render",
        "the GPU device failed",
        serde_json::json!({ "kind": kind, "message": fault.message }),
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
