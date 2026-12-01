// Generated from the card store by `just card header`: notes go below the end marker.
//! Mind Twist {X}{B}
//! Sorcery
//!
//! Target player discards X cards at random.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MindTwist
    .abilities(&[Ability::spell()
        .target(&TargetSpec::player())
        .effect(&discard_at_random(target_player(), x()))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Mind Twist for two triggers Megrim twice")
            .interaction(&[Card::Megrim])
            .battlefield(P0, &[Card::Swamp; 3])
            .battlefield(P1, &[Card::Megrim])
            .hand(P0, &[Card::MindTwist, Card::Island, Card::Island])
            .actions(&[
                ME.casts(Card::MindTwist),
                ME.x(2),
                ME.targets_player(ME),
                Resolve,
                stack(2),
                Resolve,
                Resolve,
                ME.life(16),
            ]),
        Scenario::new("Mind Twist for zero discards nothing")
            .battlefield(P0, &[Card::Swamp])
            .hand(P0, &[Card::MindTwist])
            .hand(P1, &[Card::Island])
            .actions(&[
                ME.casts(Card::MindTwist),
                ME.targets_player(THEM),
                Resolve,
                THEM.has(Zone::Hand, Card::Island, 1),
            ]),
        Scenario::new("Mind Twist discards three cards from an opponent's hand")
            .hand(P0, &[Card::MindTwist])
            .battlefield(P0, &[Card::Swamp; 4])
            .hand(P1, &[Card::Island; 5])
            .actions(&[
                ME.casts(Card::MindTwist),
                ME.x(3),
                ME.targets_player(THEM),
                Resolve,
                THEM.has(Zone::Hand, Card::Island, 2),
                THEM.has(Zone::Graveyard, Card::Island, 3),
            ]),
        Scenario::new("An opponent casts Mind Twist for three")
            .hand(P0, &[Card::Island; 5])
            .hand(P1, &[Card::MindTwist])
            .battlefield(P1, &[Card::Swamp; 4])
            .actions(&[
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(Card::MindTwist),
                THEM.x(3),
                THEM.targets_player(ME),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 2),
                ME.has(Zone::Graveyard, Card::Island, 3),
            ]),
    ];
}
