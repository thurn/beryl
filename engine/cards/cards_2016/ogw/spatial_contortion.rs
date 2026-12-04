// Generated from the card store by `just card header`: notes go below the end marker.
//! Spatial Contortion {1}{C}
//! Instant
//!
//! ({C} represents colorless mana.)
//! Target creature gets +3/-3 until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SpatialContortion
    .abilities(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&modify(
            target(),
            &[Modification::ModifyPt(3, -3)],
            Duration::EndOfTurn,
        ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    /// Ancient Tomb taps for {C}{C}, which pays for the spell. Emrakul, a 15/15 and the only
    /// creature, is the target, shows both the +3 and the -3, and is back to its size when the
    /// next turn starts.
    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("Spatial Contortion gives +3/-3 until end of turn")
                .interaction(&[Card::AncientTomb, Card::EmrakulTheAeonsTorn])
                .battlefield(P0, &[Card::AncientTomb])
                .hand(P0, &[Card::SpatialContortion])
                .battlefield(P1, &[Card::EmrakulTheAeonsTorn])
                .actions(&[
                    ME.casts(Card::SpatialContortion),
                    Resolve,
                    THEM.pt(Card::EmrakulTheAeonsTorn, 18, 12),
                    advance_to(2, TurnStep::PrecombatMain),
                    THEM.pt(Card::EmrakulTheAeonsTorn, 15, 15),
                ]),
        ];
}
