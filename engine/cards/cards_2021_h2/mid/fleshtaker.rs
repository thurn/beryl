// Generated from the card store by `just card header`: notes go below the end marker.
//! Fleshtaker {W}{B}
//! Creature — Human Assassin, 2/2
//!
//! Whenever you sacrifice another creature, you gain 1 life and scry 1. (Look at the top card of
//! your library. You may put that card on the bottom.)
//! {1}, Sacrifice another creature: This creature gets +2/+2 until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Fleshtaker
    .abilities(&[
        Ability::triggered(
            &const { Trigger::sacrifices(Players::You, vellum_card::Subject::Another(creature())) },
        )
        .effect(&sequence(&[gain_life(you(), 1), scry(you(), 1)])),
        Ability::activated(Cost::of(
            ManaCost::generic(1),
            &[CostPart::sacrifice_another(creature())],
        ))
        .effect(&modify(
            this(),
            &[Modification::ModifyPt(2, 2)],
            Duration::EndOfTurn,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Fleshtaker sees a creature sacrificed to pay for a spell")
            .interaction(&[Card::VillageRites])
            .battlefield(P0, &[Card::Fleshtaker, Prop::Vanilla, Card::Swamp])
            .hand(P0, &[Card::VillageRites])
            .library(P0, &[Card::Island, Card::Plains, Card::Island])
            .actions(&[
                ME.casts(Card::VillageRites),
                ME.picks(Prop::Vanilla),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                Resolve,
                ME.done_picking(),
                ME.life(21),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 1),
                ME.has(Zone::Hand, Card::Plains, 1),
            ]),
        Scenario::new("Fleshtaker sacrificed to an opponent's edict does not see itself")
            .interaction(&[Card::CruelEdict])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Fleshtaker])
            .battlefield(P1, &[Card::Swamp, Card::Swamp])
            .hand(P1, &[Card::CruelEdict])
            .actions(&[
                THEM.casts(Card::CruelEdict),
                Resolve,
                ME.has(Zone::Graveyard, Card::Fleshtaker, 1),
                stack(0),
                ME.life(20),
            ]),
    ];
}
