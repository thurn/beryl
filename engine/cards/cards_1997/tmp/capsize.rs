// Generated from the card store by `just card header`: notes go below the end marker.
//! Capsize {1}{U}{U}
//! Instant
//!
//! Buyback {3} (You may pay an additional {3} as you cast this spell. If you do, put this card into
//! your hand as it resolves.)
//! Return target permanent to its owner's hand.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Capsize
    .abilities(&[Ability::spell()
        .target(&TargetSpec::one(TargetKind::Permanent, Filter::Any))
        .effect(&return_to_hand(target()))])
    .casting(&[CastingOption::Buyback(mana("{3}"))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CAPSIZE: &str = Card::Capsize;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new(
            "Capsize with buyback returns the permanent and goes back to its owner's hand",
        )
        .hand(P0, &[CAPSIZE])
        .battlefield(P0, &[Card::Island; 6])
        .battlefield(P1, &[Prop::Vanilla])
        .actions(&[
            Action::Cast {
                player: P0,
                card: CAPSIZE,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            },
            ME.targets(Prop::Vanilla),
            Resolve,
            THEM.controls(Prop::Vanilla, 0),
            THEM.has(Zone::Hand, Prop::Vanilla, 1),
            ME.has(Zone::Hand, CAPSIZE, 1),
            ME.has(Zone::Graveyard, CAPSIZE, 0),
        ]),
        Scenario::new("Capsize without buyback goes to the graveyard")
            .hand(P0, &[CAPSIZE])
            .battlefield(P0, &[Card::Island; 3])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(CAPSIZE),
                ME.targets(Prop::Vanilla),
                Resolve,
                THEM.has(Zone::Hand, Prop::Vanilla, 1),
                ME.has(Zone::Hand, CAPSIZE, 0),
                ME.has(Zone::Graveyard, CAPSIZE, 1),
            ]),
        Scenario::new("Capsize with buyback that is countered goes to the graveyard")
            .hand(P0, &[CAPSIZE])
            .battlefield(P0, &[Card::Island; 6])
            .battlefield(P1, &[Prop::Vanilla, Card::Island, Card::Island])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: CAPSIZE,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.targets(Prop::Vanilla),
                THEM.casts(Prop::Instant),
                ME.has(Zone::Hand, CAPSIZE, 0),
                ME.has(Zone::Graveyard, CAPSIZE, 1),
                THEM.controls(Prop::Vanilla, 1),
            ]),
    ];
}
