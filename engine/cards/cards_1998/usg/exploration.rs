// Generated from the card store by `just card header`: notes go below the end marker.
//! Exploration {G}
//! Enchantment
//!
//! You may play an additional land on each of your turns.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Exploration
    .abilities(&[Ability::rule_change(&RuleChange {
        players: Players::You,
        what: Governed::ExtraLandPlays(1),
        when: When::AsUsual,
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("a second land can be played in a turn")
            .battlefield(P0, &[Card::Exploration])
            .hand(P0, &[Card::Forest, Card::Forest, Card::Forest])
            .actions(&[
                ME.plays(Card::Forest),
                ME.plays(Card::Forest),
                ME.controls(Card::Forest, 2),
                ME.has(Zone::Hand, Card::Forest, 1),
            ]),
        Scenario::new("an opponent's land plays are not increased")
            .battlefield(P0, &[Card::Exploration])
            .hand(P1, &[Card::Forest, Card::Forest])
            .actions(&[
                advance_to(2, TurnStep::PrecombatMain),
                THEM.plays(Card::Forest),
                THEM.controls(Card::Forest, 1),
            ]),
    ];
}
