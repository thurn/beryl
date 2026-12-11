//! Plays the protection crest from the player designations shown by the table.

use std::cell::Cell;

use glam::Vec2;
use kit_base::atlas::Tier;
use kit_frame::frame::{AnchorBox, Band, FrameBuilder, Vfx};
use kit_fx::effects::vfx::{StateLoop, unit_hash, write_state_loop};
use vellum_protocol::protocol::{PlayerDesignation, Side};

use super::Draws;
use crate::art::{orb, protection};

#[derive(Clone, Debug, Default)]
pub(super) struct Shields([Cell<Option<u64>>; 2]);

impl Shields {
    pub(super) fn write(&self, input: &Draws<'_>, builder: &mut FrameBuilder<'_>) {
        let units = input.table.layout().play.life.orb_scale;
        for (index, (side, since)) in [Side::YOU, Side::OPPONENT]
            .into_iter()
            .zip(&self.0)
            .enumerate()
        {
            // The phone pager draws an opponent's badge, with a ring of its own, in place of
            // their orb (`players::badge`).
            if side != Side::YOU && input.table.layout().pager.is_some() {
                continue;
            }
            let protected = input.view.is_some_and(|view| {
                view.players
                    .at(side)
                    .designations
                    .contains(&PlayerDesignation::ProtectionFromEverything)
            });
            if !protected {
                since.set(None);
                continue;
            }
            let arrived = since.get().unwrap_or(input.now);
            since.set(Some(arrived));
            if !input.shown {
                continue;
            }
            let centre = input.table.life_centre(side) + Vec2::Y * orb::face_offset(side) * units;
            let tint = input.table.data().effects.palette().multicolor;
            if builder.tier() == Tier::Baseline {
                protection::outline(builder, input.plane, centre, units, tint);
                continue;
            }
            let half = protection::half_size(units);
            let place = |half| {
                input
                    .plane
                    .layer_transform(AnchorBox { centre, half }.rect())
            };
            protection::flare(
                builder,
                place,
                half,
                tint,
                input.now.saturating_sub(arrived),
            );
            write_state_loop(
                builder,
                place(half),
                &StateLoop {
                    kind: Vfx::PlayerProtection,
                    band: Band::Layer,
                    seed: unit_hash(index, 0),
                    now: input.now,
                    aspect: half.y / half.x,
                    tint,
                    opacity: 1.0,
                    reduced_motion: builder.reduced_motion(),
                },
            );
        }
    }
}
