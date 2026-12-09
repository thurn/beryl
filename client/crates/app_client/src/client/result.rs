//! The flare and emblem behind the game's result.

use super::Show;
use super::features;
use kit_frame::frame::FrameBuilder;

/// Writes the flare and emblem behind the game's result, when the table shows a game that has
/// ended and its result is not put aside.
pub(super) fn write(
    show: &Show,
    features: &features::Features,
    now: u64,
    plane: &kit_base::geometry::plane::ScreenPlane,
    builder: &mut FrameBuilder<'_>,
) {
    use kit_base::data::profiles::SlotName;
    use vellum_protocol::protocol::Status;
    let profile = show.table().profile();
    // The result screen waits for the game-ending script, including the loser's dwell. Its
    // flare must wait with it, so that it neither covers the burst nor finishes before the title.
    let outcome =
        show.shown()
            .filter(|_| show.settled())
            .and_then(|update| match &update.view.status {
                Status::Over { outcome } => Some(outcome),
                _ => None,
            });
    let Some(area) = profile.slot(SlotName::Result).map(|slot| slot.rect) else {
        return;
    };
    features.result_fx.write(
        &game_hud::screens::game_over::fx::Draws {
            plane,
            area,
            tuning: show.table().data().hud.result_banner,
            window_width: profile.window().size.width,
            outcome,
            shown: !features.result_aside(),
            now,
        },
        builder,
    );
}
