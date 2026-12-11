//! The first decision the viewer faces in each card spec moment, which the `client-completion`
//! check family groups its checks by (`vellum --completion-list`).

use vellum_inspect::{recordings, stress};
use vellum_protocol::ipc::{FixtureMessage, GAME_UPDATE};
use vellum_protocol::prompt::shape_name;
use vellum_protocol::protocol::Status;
use vellum_protocol::{GameUpdate, Seat};

/// Prints one JSON line for each card spec moment and seat whose recording shows the viewer a
/// decision: `name`, `seat` (0 or 1), `shape`, `purpose` and `candidates`, the first
/// decision's candidate count. A moment whose viewer never decides has no line.
///
/// # Errors
///
/// When the recordings pack cannot be built or read.
pub fn print() -> Result<(), String> {
    for (name, seat) in recordings::names()? {
        // A card spec moment is `<card>/<moment>`; fixtures and stress boards have no slash
        // in their names, and the `screen/` aliases name stories, not card moments.
        if !name.contains('/')
            || name.starts_with("screen/")
            || stress::Board::parse(&name).is_some()
        {
            continue;
        }
        let Some((shape, purpose, candidates)) = first_decision(&recordings::find(&name, seat)?)
        else {
            continue;
        };
        let seat = u8::from(seat != Seat::P0);
        println!(
            "{}",
            serde_json::json!({
                "name": name,
                "seat": seat,
                "shape": shape,
                "purpose": purpose,
                "candidates": candidates,
            })
        );
    }
    Ok(())
}

/// The shape and purpose names and candidate count of the first view in `messages` that has
/// its viewer deciding.
fn first_decision(messages: &[FixtureMessage]) -> Option<(&'static str, &'static str, usize)> {
    messages.iter().find_map(|message| {
        let FixtureMessage::Event { event, payload } = message else {
            return None;
        };
        if event != GAME_UPDATE {
            return None;
        }
        let update = serde_json::from_value::<GameUpdate>(payload.clone()).ok()?;
        let Status::Deciding { decision } = update.view.status else {
            return None;
        };
        Some((
            shape_name(decision.prompt.shape()),
            decision.prompt.purpose.name(),
            decision.candidates.len(),
        ))
    })
}
