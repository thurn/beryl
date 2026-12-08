// Generated from the card store by `just card header`: notes go below the end marker.
//! Collector Ouphe {1}{G}
//! Creature — Ouphe, 2/2
//!
//! Activated abilities of artifacts can't be activated.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::CollectorOuphe
    .abilities(&[Ability::rule_change(&RuleChange {
        players: Players::EachPlayer,
        what: Governed::ActivateAbilities {
            sources: AbilitySources::Matching(Filter::Types(Types::ARTIFACT)),
            mana_abilities: true,
        },
        when: When::Never,
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const OUPHE: &str = Card::CollectorOuphe;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Neither Mana Crypt nor Treasure can pay for a spell")
            .interaction(&[Card::ManaCrypt, Card::RagavanNimblePilferer])
            .battlefield(P0, &[OUPHE, Card::ManaCrypt, Card::RagavanNimblePilferer])
            .hand(P0, &[Card::Forest, Prop::Equipment])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::RagavanNimblePilferer),
                ME.done_attacking(),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                ME.controls("Treasure Token", 1),
                advance_to(1, TurnStep::PostcombatMain),
                ME.deciding(DecisionKind::Priority, 2),
                ME.tapped(Card::ManaCrypt, 0),
                ME.controls("Treasure Token", 1),
            ]),
        Scenario::new("An opponent's artifact mana ability is also locked")
            .interaction(&[Card::ManaCrypt])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[OUPHE])
            .battlefield(P1, &[Card::ManaCrypt])
            .hand(P1, &[Card::Forest, Prop::Equipment])
            .actions(&[THEM.deciding(DecisionKind::Priority, 2)]),
        Scenario::new("An artifact can't sacrifice the Ouphe to activate its ability")
            .interaction(&[Card::PhyrexianAltar])
            .battlefield(P0, &[OUPHE, Card::PhyrexianAltar])
            .hand(P0, &[Card::Forest, Prop::Equipment])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 2),
                ME.controls(OUPHE, 1),
            ]),
        Scenario::new("Mana from a Forest still pays for a spell")
            .battlefield(P0, &[OUPHE, Card::Forest])
            .hand(P0, &[Prop::Equipment])
            .actions(&[
                ME.casts(Prop::Equipment),
                ME.tapped(Card::Forest, 1),
                Resolve,
                ME.controls(Prop::Equipment, 1),
            ]),
        Scenario::new("Trinisphere still sets the minimum spell cost")
            .interaction(&[Card::Trinisphere])
            .battlefield(
                P0,
                &[
                    OUPHE,
                    Card::Trinisphere,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .hand(P0, &[Prop::Equipment])
            .actions(&[
                ME.casts(Prop::Equipment),
                ME.tapped(Card::Forest, 3),
                Resolve,
                ME.controls(Prop::Equipment, 1),
            ]),
        Scenario::new("Chalice of the Void still triggers and counters a spell")
            .interaction(&[Card::ChaliceOfTheVoid])
            .battlefield(P0, &[OUPHE, Card::Forest])
            .permanents(
                P0,
                &[Permanent::new(Card::ChaliceOfTheVoid).counters(CounterKind::Charge, 1)],
            )
            .hand(P0, &[Prop::Equipment])
            .actions(&[
                ME.casts(Prop::Equipment),
                stack(2),
                Resolve,
                ME.has(Zone::Graveyard, Prop::Equipment, 1),
            ]),
    ];
}
