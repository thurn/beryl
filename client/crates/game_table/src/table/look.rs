//! How one card is drawn in a frame (`Look`), and what changes it beside its pose (`Dress`).

use vellum_protocol::script::Subject;

use super::{Camera, PILE_SLOTS, badges::Badges};
use kit_fx::effects::EffectRun;
pub use kit_fx::effects::card::Look;
use kit_fx::effects::shake::Jostle;

/// What changes how the cards are drawn in a frame, beside their poses: the effects playing,
/// the marks shown, the pointer, a shake's jolt, and the time.
#[derive(Clone, Copy)]
pub struct Dress<'a> {
    pub effects: &'a [EffectRun],
    /// The numbers the badges on permanents are made of.
    pub badges: &'a Badges,
    /// Applies the marks on the card or ability at the frame's time.
    pub marks: &'a dyn Fn(Subject, &mut Look),
    /// Applies the pointer's changes to the card at the frame's time.
    pub pointer: &'a dyn Fn(usize, &Camera, &mut Look),
    /// How hard a shake of the table jolts the cards in the hands, if one plays.
    pub jostle: Option<Jostle>,
    pub now: u64,
    /// The name of each pile (`pile_names`), which a frame writes as the pile's element name.
    pub pile_names: &'a [String; PILE_SLOTS],
    /// The pile index (`PileShown`) keyboard focus is on while its highlight shows, if any.
    pub focused_pile: Option<usize>,
    /// The image layer chosen for the game, when the host supplies a seed.
    pub tabletop: Option<u16>,
    /// Whether both hands are out of view while a sheet covers the game.
    pub hands_hidden: bool,
}
