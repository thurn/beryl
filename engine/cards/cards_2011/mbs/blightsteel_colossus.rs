// Generated from the card store by `just card header`: notes go below the end marker.
//! Blightsteel Colossus {12}
//! Artifact Creature — Phyrexian Golem, 11/11
//!
//! Trample, infect, indestructible
//! If Blightsteel Colossus would be put into a graveyard from anywhere, reveal Blightsteel Colossus
//! and shuffle it into its owner's library instead.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::BlightsteelColossus
    .keywords(
        Keywords::INDESTRUCTIBLE
            .union(Keywords::INFECT)
            .union(Keywords::TRAMPLE),
    )
    .abilities(&[
        Ability::replacing(&Replacement::this_shuffled_instead(Zone::Graveyard)).everywhere(),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BLIGHTSTEEL: &str = Card::BlightsteelColossus;

    pub const SCENARIOS: &[Scenario] = &[
        // Infect damage to a player is poison counters and no life loss (CR 120.3b), and eleven
        // poison counters lose the game (CR 704.5c).
        Scenario::new("Unblocked Blightsteel Colossus gives eleven poison counters")
            .battlefield(P0, &[BLIGHTSTEEL])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(BLIGHTSTEEL),
                wins(ME),
            ]),
        // Trample with infect assigns lethal damage by toughness: two -1/-1 counters on the
        // 2/2 blocker and nine poison counters on the player.
        Scenario::new("A 2/2 blocker takes two counters and the player nine poison")
            .battlefield(P0, &[BLIGHTSTEEL])
            .battlefield(P1, &[Prop::GreenCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(BLIGHTSTEEL),
                THEM.chooses(DecisionKind::Blocker, Prop::GreenCreature),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(20),
                THEM.player_counters(CounterKind::Poison, 9),
                THEM.has(Zone::Graveyard, Prop::GreenCreature, 1),
            ]),
    ];
}
