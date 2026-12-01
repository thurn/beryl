// Generated from the card store by `just card header`: notes go below the end marker.
//! Smuggler's Copter {2}
//! Artifact — Vehicle, 3/3
//!
//! Flying
//! Whenever this Vehicle attacks or blocks, you may draw a card. If you do, discard a card.
//! Crew 1 (Tap any number of creatures you control with total power 1 or more: This Vehicle becomes
//! an artifact creature until end of turn.)
// End of the generated card header.

use crate::prelude::*;

static LOOT: Effect = sequence(&[
    may(you(), &draw(you(), 1)),
    if_then(if_you_do(), &discard(you(), 1)),
]);

pub static CARD: CardDef = Printed::SmugglersCopter
    .keywords(Keywords::FLYING)
    .abilities(&[
        Ability::triggered(&Trigger::ATTACKS).effect(&LOOT),
        Ability::triggered(&Trigger::BLOCKS)
            .effect(&LOOT)
            .in_paragraph_before(),
        Ability::crew(1),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Smuggler's Copter crews and loots when it attacks")
            .interaction(&[Card::SoulWarden])
            .battlefield(P0, &[Card::SmugglersCopter, Card::SoulWarden])
            .hand(P0, &[Card::Mountain])
            .hand(P1, &[Card::Forest])
            .library(P0, &[Card::Plains, Card::Forest, Card::Island])
            .library(P1, &[Card::Island, Card::Island])
            .actions(&[
                ME.activates(Card::SmugglersCopter, 2),
                Resolve,
                ME.creature(Card::SmugglersCopter, true),
                ME.passes(),
                ME.attacks_with(Card::SmugglersCopter),
                Resolve,
                ME.yes(),
                ME.picks(Card::Mountain),
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.has(Zone::Graveyard, Card::Mountain, 1),
                THEM.has(Zone::Hand, Card::Forest, 1),
                advance_to(2, TurnStep::Upkeep),
                ME.creature(Card::SmugglersCopter, false),
            ]),
        Scenario::new("Smuggler's Copter crews and loots when it blocks")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::SmugglersCopter, Prop::GreenCreature])
            .battlefield(P1, &[Prop::Flier])
            .hand(P0, &[Card::Mountain])
            .hand(P1, &[Card::Forest])
            .library(P0, &[Card::Plains, Card::Forest, Card::Island])
            .library(P1, &[Card::Island, Card::Island])
            .actions(&[
                THEM.passes(),
                ME.activates(Card::SmugglersCopter, 2),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(Prop::Flier),
                ME.chooses(DecisionKind::Blocker, Card::SmugglersCopter),
                Resolve,
                ME.yes(),
                ME.picks(Card::Mountain),
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.has(Zone::Graveyard, Card::Mountain, 1),
                THEM.has(Zone::Hand, Card::Forest, 1),
            ]),
        Scenario::new("Crewing preserves the Copter's other card types")
            .interaction(&[Card::EnchantedEvening, Card::WearTear])
            .battlefield(
                P0,
                &[
                    Card::SmugglersCopter,
                    Card::EnchantedEvening,
                    Prop::GreenCreature,
                    Card::Plains,
                ],
            )
            .hand(P0, &[Card::WearTear])
            .actions(&[
                ME.activates(Card::SmugglersCopter, 2),
                Resolve,
                ME.casts_face(Card::WearTear, FaceIx::BACK),
                ME.targets(Card::SmugglersCopter),
                Resolve,
                ME.has(Zone::Graveyard, Card::SmugglersCopter, 1),
            ]),
        Scenario::new("Smuggler's Copter crewed by a creature that entered this turn")
            .interaction(&[Card::SoulWarden])
            .battlefield(P0, &[Card::SmugglersCopter, Card::Plains])
            .hand(P0, &[Card::SoulWarden])
            .actions(&[
                ME.casts(Card::SoulWarden),
                Resolve,
                ME.activates(Card::SmugglersCopter, 2),
                Resolve,
                ME.creature(Card::SmugglersCopter, true),
            ]),
        Scenario::new("Smuggler's Copter under Humility")
            .interaction(&[Card::Humility])
            .battlefield(
                P0,
                &[Card::SmugglersCopter, Card::Humility, Prop::GreenCreature],
            )
            .actions(&[
                ME.activates(Card::SmugglersCopter, 2),
                Resolve,
                ME.creature(Card::SmugglersCopter, true),
                ME.pt(Card::SmugglersCopter, 1, 1),
            ]),
    ];
}
