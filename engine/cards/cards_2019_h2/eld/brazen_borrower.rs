// Generated from the card store by `just card header`: notes go below the end marker.
//! Brazen Borrower {1}{U}{U}
//! Creature — Faerie Rogue, 3/1
//!
//! Flash
//! Flying
//! This creature can block only creatures with flying.
//!
//! Petty Theft {1}{U}
//! Instant — Adventure
//!
//! Return target nonland permanent an opponent controls to its owner's hand.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = card_with_shape(
    Card::BrazenBorrower,
    PrintedShape::BrazenBorrower,
    &[
        Printed::BrazenBorrower
            .keywords(Keywords::FLASH.union(Keywords::FLYING))
            .abilities(&[Ability::rule_change(&RuleChange {
                players: Players::You,
                what: Governed::BlocksOnly {
                    blockers: Objects::This,
                    attackers: &Filter::Keywords(Keywords::FLYING),
                },
                when: When::AsUsual,
            })]),
        Printed::PettyTheft.abilities(&[Ability::spell()
            .target(&TargetSpec::permanent(Filter::All(&[
                nonland(),
                Filter::Whose(&Players::EachOpponent),
            ])))
            .effect(&return_to_hand(target()))]),
    ],
);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Petty Theft and Brazen Borrower from exile")
            .hand(P0, &[Card::BrazenBorrower])
            .battlefield(P0, &[Card::Island; 5])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts_face(Card::BrazenBorrower, FaceIx::BACK),
                Resolve,
                THEM.has(Zone::Hand, Prop::Vanilla, 1),
                ME.has(Zone::Exile, Card::BrazenBorrower, 1),
                ME.casts(Card::BrazenBorrower),
                Resolve,
                ME.controls(Card::BrazenBorrower, 1),
            ]),
        Scenario::new("Brazen Borrower cannot block a creature without flying")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::BrazenBorrower, Prop::Vanilla])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(Prop::Vanilla),
                ME.deciding(DecisionKind::Blocker, 2),
                ME.chooses(DecisionKind::Blocker, Prop::Vanilla),
                advance_to(2, TurnStep::EndOfCombat),
                ME.life(20),
            ]),
    ];
}
