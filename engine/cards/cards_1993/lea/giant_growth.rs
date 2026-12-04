// Generated from the card store by `just card header`: notes go below the end marker.
//! Giant Growth {G}
//! Instant
//!
//! Target creature gets +3/+3 until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::GiantGrowth
    .abilities(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&modify(
            target(),
            &[Modification::ModifyPt(3, 3)],
            Duration::EndOfTurn,
        ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // The bonus lasts through the turn it was cast and is gone in the
        // next turn, so neither an indefinite nor a longer duration fits.
        Scenario::new("Giant Growth's bonus ends with the turn")
            .hand(P0, &[Card::GiantGrowth])
            .battlefield(P0, &[Card::Forest, Prop::Vanilla])
            .actions(&[
                ME.casts(Card::GiantGrowth),
                Resolve,
                ME.pt(Prop::Vanilla, 5, 4),
                ME.passes(),
                ME.done_attacking(),
                advance_to(1, TurnStep::End),
                ME.pt(Prop::Vanilla, 5, 4),
                advance_to(2, TurnStep::PrecombatMain),
                ME.pt(Prop::Vanilla, 2, 1),
            ]),
    ];
}
