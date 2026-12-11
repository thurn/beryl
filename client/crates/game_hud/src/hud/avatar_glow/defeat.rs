//! The orb of the player who lost the game goes dark.
//!
//! In Arena, as a player loses, a red burst throws debris from their avatar, and their avatar
//! and life total are dark from then until the result covers the table, the winner's untouched
//! (`XQi0k3X_Zu0` 15:09.0 to 15:12.5 over the opponent's avatar, `UrGalw_f35w` 38:04.0 to
//! 38:07.0 over the viewer's). The burst is the `defeat` effect of the game-ending `dwell`
//! step, whose subject is the loser. Here the loser's orb darkens under it, from a little into
//! that step until it ends, and stays dark while the table shows the ended game, as when its
//! result is put aside. A draw, a stopped game and a new game's view darken neither orb.

use std::cell::Cell;

use game_play::light::{Lit, Span};
use glam::Vec2;
use kit_base::data::hud::AvatarGlow as Tuning;
use kit_base::geometry::Rect;
use kit_frame::frame::{Band, Draw, FrameBuilder};
use vellum_protocol::protocol::{OutcomeView, PlayerView, Side, Status};
use vellum_protocol::script::Subject;

use super::{Draws, faded};
use crate::art::orb;

/// The player who lost the game `view` shows, if it shows one that someone lost.
fn loser(view: &PlayerView) -> Option<Side> {
    match view.status {
        Status::Over {
            outcome: OutcomeView::Win { winner, .. },
        } if view.players.seats.len() == 2 => Some(match winner {
            Side::YOU => Side::OPPONENT,
            _ => Side::YOU,
        }),
        _ => None,
    }
}

/// When each seat's orb began to go dark (index 0 the viewer's, 1 the opponent's), in
/// nanoseconds since the client started. Drawing reads the client without changing it, so the
/// times are kept in cells.
#[derive(Clone, Debug, Default)]
pub(super) struct Darkened([Cell<Option<u64>>; 2]);

impl Darkened {
    /// How dark each seat's orb is now, from 0 to 1. `shown` is the view the table shows at
    /// rest and `latest` the newest view the client holds; `lit` holds the focus of the
    /// game-ending dwell while it plays. The orb darkens from the dwell's start, and stays dark
    /// after the dwell's focus has gone, while the steps after it play out.
    pub(super) fn levels(
        &self,
        (shown, latest): (Option<&PlayerView>, Option<&PlayerView>),
        lit: &Lit,
        now: u64,
        tuning: &Tuning,
    ) -> [f32; 2] {
        let lost = latest.and_then(loser);
        let mut levels = [0.0; 2];
        for ((side, since), level) in [Side::YOU, Side::OPPONENT]
            .into_iter()
            .zip(&self.0)
            .zip(&mut levels)
        {
            if lost != Some(side) {
                since.set(None);
                continue;
            }
            if shown.and_then(loser) == Some(side) {
                *level = 1.0;
                continue;
            }
            let focus = Span::Focus(Subject::Player { player: side });
            let began = since.get().or_else(|| {
                (lit.open().iter())
                    .find(|open| open.span == focus && open.begins.from <= now)
                    .map(|open| open.begins.from)
            });
            since.set(began);
            if let Some(began) = began {
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "an age in nanoseconds within a step of a few seconds"
                )]
                let since_ms = now.saturating_sub(began) as f32 / 1e6;
                *level =
                    ((since_ms - tuning.defeat_delay_ms) / tuning.defeat_dim_ms).clamp(0.0, 1.0);
            }
        }
        levels
    }
}

/// Covers the core and bezel of each darkened orb with the defeat tint, as dark as its level, in both
/// tiers: it is a state of the table, not an effect.
pub(super) fn write(input: &Draws<'_>, builder: &mut FrameBuilder<'_>) {
    if !input.shown {
        return;
    }
    let tuning = input.table.data().hud.avatar_glow;
    let units = input.table.layout().play.life.orb_scale;
    for (side, level) in [Side::YOU, Side::OPPONENT].into_iter().zip(input.defeated) {
        // The phone pager draws an opponent's badge, with a ring of its own, in place of
        // their orb (`players::badge`).
        if side != Side::YOU && input.table.layout().pager.is_some() {
            continue;
        }
        if level <= 0.0 {
            continue;
        }
        let face = input.table.life_centre(side) + Vec2::Y * orb::face_offset(side) * units;
        let half = (Vec2::new(orb::CORE_RX, orb::CORE_RY) + orb::BEZEL) * units;
        let rect = Rect {
            x: face.x - half.x,
            y: face.y - half.y,
            width: half.x * 2.0,
            height: half.y * 2.0,
        };
        builder.draw(
            Band::Layer,
            Draw::panel(
                input.plane.layer_transform(rect),
                faded(tuning.defeat_tint, level),
                [0; 4],
                half * 2.0,
                half.y,
                0.0,
            ),
        );
    }
}
