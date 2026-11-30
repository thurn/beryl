// Generated from the card store by `just card header`: notes go below the end marker.
//! Mystic Confluence {3}{U}{U}
//! Instant
//!
//! Choose three. You may choose the same mode more than once.
//! • Counter target spell unless its controller pays {3}.
//! • Return target creature to its owner's hand.
//! • Draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MysticConfluence
    .abilities(&[Ability::modal(&Modal {
        choose: 3,
        repeat: true,
        modes: &[
            Mode {
                effect: &unless_its_controller_pays(&counter(target()), ManaCost::generic(3)),
                targets: &[TargetSpec::spell()],
            },
            Mode {
                effect: &return_to_hand(target()),
                targets: &[TargetSpec::creature()],
            },
            Mode {
                effect: &draw(you(), 1),
                targets: &[],
            },
        ],
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Return two creatures and draw")
            .hand(P0, &[Card::MysticConfluence])
            .battlefield(P0, &[Card::Island; 5])
            .battlefield(P1, &[Prop::Vanilla, Prop::Flier])
            .library(P0, &[Card::Plains, Card::Island])
            .actions(&[
                ME.casts(Card::MysticConfluence),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 2 }),
                ME.targets(Prop::Vanilla),
                ME.targets(Prop::Flier),
                Resolve,
                THEM.has(Zone::Hand, Prop::Vanilla, 1),
                THEM.has(Zone::Hand, Prop::Flier, 1),
                ME.has(Zone::Hand, Card::Plains, 1),
            ]),
        Scenario::new("Counter a spell, return a creature and draw")
            .interaction(&[Card::LightningBolt])
            .hand(P0, &[Card::LightningBolt, Card::LightningBolt])
            .battlefield(P0, &[Card::Mountain, Card::Mountain, Prop::Vanilla])
            .hand(P1, &[Card::MysticConfluence])
            .battlefield(P1, &[Card::Island; 5])
            .library(P1, &[Card::Plains, Card::Island])
            .actions(&[
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                ME.passes(),
                THEM.casts(Card::MysticConfluence),
                THEM.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                THEM.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                THEM.answers(DecisionKind::Mode, Pick::Number { n: 2 }),
                Resolve,
                ME.has(Zone::Graveyard, Card::LightningBolt, 1),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
                THEM.has(Zone::Hand, Card::Plains, 1),
            ]),
    ];
}
