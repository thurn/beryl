//! Combines all shake layers into one picture displacement.

use std::sync::Arc;

use glam::Vec2;

use super::{EffectRun, player};
use kit_base::data::effect::Primitive;
use kit_frame::frame::FrameBuilder;
use kit_ui::input::Tier;

/// Shakes the frame's picture by `offset` of the runs in `runs` at `now`, for a window of `scale`
/// physical pixels per logical point. While a `shake` run is under way it also records an
/// `EffectLook` for the match tools, whose `model` is only a translation by the offset in logical
/// points: a shake moves the picture of the table, not a thing on it, so `tree --records`
/// reports it as a box of no size at that offset.
pub fn write(runs: &[EffectRun], now: u64, scale: f32, builder: &mut FrameBuilder<'_>) {
    let (moved, first) = displacement(runs, now, scale, builder.tier());
    builder.shake(moved);
    let points = moved / scale;
    // Two runs at once move the picture once, by their sum, so one record stands for both.
    if let Some(effect) = first {
        builder.effect(
            effect,
            None,
            [
                1.0, 0.0, 0.0, points.x, 0.0, 1.0, 0.0, points.y, 0.0, 0.0, 1.0, 0.0,
            ],
            1.0,
        );
    }
}

/// The shake in physical pixels, x right and y down, and the first effect contributing to it.
fn displacement(runs: &[EffectRun], now: u64, scale: f32, tier: Tier) -> (Vec2, Option<&Arc<str>>) {
    let mut moved = Vec2::ZERO;
    let mut first = None;
    for run in runs {
        for (primitive, p) in player::layers(run, now, tier) {
            if let Primitive::Shake { x, y } = primitive {
                moved += Vec2::new(x.at(p), y.at(p)) * scale;
                first.get_or_insert(&run.definition.name);
            }
        }
    }
    (moved, first)
}

/// How far the runs shake the picture at `now`, in physical pixels.
#[must_use]
pub fn offset(runs: &[EffectRun], now: u64, scale: f32, tier: Tier) -> Vec2 {
    displacement(runs, now, scale, tier).0
}

/// How hard the cards in the hands are jolted at a frame's time while the table shakes, and
/// what their random offsets are drawn from. MTG Arena's hand holders (`BaseHandCardHolder`)
/// jolt each card of the hand to a random offset as the blow lands and slide it straight back
/// over a fifth of a second, so the jolt is whole at the shake's start and gone at its end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jostle {
    /// From 1 as the shake begins down to 0 as it ends.
    pub strength: f32,
    /// The number of the step whose shake it is, so each blow jolts the cards differently.
    seed: u32,
}

impl Jostle {
    /// The `k`th random number of the card in `slot` for this jolt, from 0 up to but not
    /// including 1.
    #[must_use]
    pub fn random(self, slot: usize, k: u32) -> f32 {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a slot is far below 2^32, and only its bits feed the hash"
        )]
        let slot = slot as u32;
        let hash = super::particles::mix(
            super::particles::mix(super::particles::mix(self.seed ^ 0x85eb_ca6b) ^ slot) ^ k,
        );
        #[expect(
            clippy::cast_precision_loss,
            reason = "24 bits, which an f32 holds exactly"
        )]
        let top = (hash >> 8) as f32;
        top / 16_777_216.0
    }
}

/// The jolt the `shake` layers of `runs` give the cards in the hands at `now`, if any plays.
/// Two shakes at once jolt the cards by the stronger one.
#[must_use]
pub fn jostle(runs: &[EffectRun], now: u64, tier: Tier) -> Option<Jostle> {
    let mut strongest: Option<Jostle> = None;
    for run in runs {
        for (primitive, p) in player::layers(run, now, tier) {
            if matches!(primitive, Primitive::Shake { .. }) {
                let strength = (1.0 - p).clamp(0.0, 1.0);
                if strongest.is_none_or(|jostle| strength > jostle.strength) {
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "a step's number is far below 2^32, and only its bits seed \
                                  the jolt"
                    )]
                    let seed = run.step as u32;
                    strongest = Some(Jostle { strength, seed });
                }
            }
        }
    }
    strongest
}
