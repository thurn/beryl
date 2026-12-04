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
        // Each Exploration adds a land play: one usual play and two more.
        Scenario::new("two Explorations allow three land plays")
            .battlefield(P0, &[Card::Exploration, Card::Exploration])
            .hand(P0, &[Card::Forest; 4])
            .actions(&[
                ME.plays(Card::Forest),
                ME.plays(Card::Forest),
                ME.plays(Card::Forest),
                ME.controls(Card::Forest, 3),
                ME.has(Zone::Hand, Card::Forest, 1),
            ]),
        // Life from the Loam returns three lands, and the plays that two Explorations and
        // the usual one allow put all of them onto the battlefield the same turn.
        Scenario::new("two Explorations play the lands Life from the Loam returned")
            .interaction(&[Card::LifeFromTheLoam])
            .battlefield(
                P0,
                &[
                    Card::Exploration,
                    Card::Exploration,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .hand(P0, &[Card::LifeFromTheLoam])
            .graveyard(P0, &[Card::Island, Card::Island, Card::Plains])
            .actions(&[
                ME.casts(Card::LifeFromTheLoam),
                Resolve,
                ME.answers(DecisionKind::TargetCount, Pick::Number { n: 3 }),
                ME.targets(Card::Island),
                ME.targets(Card::Island),
                ME.plays(Card::Island),
                ME.plays(Card::Island),
                ME.plays(Card::Plains),
                ME.controls(Card::Island, 2),
                ME.controls(Card::Plains, 1),
            ]),
    ];
}
