// Generated from the card store by `just card header`: notes go below the end marker.
//! Troll of Khazad-dûm {5}{B}
//! Creature — Troll, 6/5
//!
//! This creature can't be blocked except by three or more creatures.
//! Swampcycling {1} ({1}, Discard this card: Search your library for a Swamp card, reveal it, put
//! it into your hand, then shuffle.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::TrollOfKhazadDum
    .abilities(&[
        Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::BlockedByAtLeast {
                attackers: Objects::This,
                blockers: 3,
            },
            when: When::AsUsual,
        }),
        Ability::typecycling(
            ManaCost::generic(1),
            &typecycling_search(Filter::Subtype(Subtype::Swamp)),
        ),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Palace Guard alone cannot block Troll of Khazad-dûm")
            .interaction(&[Card::PalaceGuard])
            .battlefield(P0, &[Card::TrollOfKhazadDum])
            .battlefield(P1, &[Card::PalaceGuard])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::TrollOfKhazadDum),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(14),
            ]),
        Scenario::new("Palace Guard and two creatures block Troll of Khazad-dûm")
            .interaction(&[Card::PalaceGuard])
            .battlefield(P0, &[Card::TrollOfKhazadDum])
            .battlefield(P1, &[Card::PalaceGuard, Prop::Vanilla, Prop::GreenCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::TrollOfKhazadDum),
                THEM.chooses(DecisionKind::Blocker, Card::PalaceGuard),
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                ME.chooses(DecisionKind::DamageDivision, Card::PalaceGuard),
                ME.chooses(DecisionKind::DamageDivision, Prop::Vanilla),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(20),
            ]),
        Scenario::new("Two creatures cannot block Troll of Khazad-dûm")
            .battlefield(P0, &[Card::TrollOfKhazadDum])
            .battlefield(P1, &[Prop::Vanilla, Prop::GreenCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::TrollOfKhazadDum),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(14),
            ]),
        Scenario::new("Three creatures can block Troll of Khazad-dûm")
            .battlefield(P0, &[Card::TrollOfKhazadDum])
            .battlefield(P1, &[Prop::Vanilla, Prop::GreenCreature, Prop::Flier])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::TrollOfKhazadDum),
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                THEM.chooses(DecisionKind::Blocker, Prop::GreenCreature),
                ME.chooses(DecisionKind::DamageDivision, Prop::Vanilla),
                ME.chooses(DecisionKind::DamageDivision, Prop::GreenCreature),
                ME.answers(DecisionKind::DamageDivision, Pick::Done),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(20),
            ]),
        Scenario::new("Swampcycling Troll on your turn costs one mana")
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[Card::TrollOfKhazadDum])
            .battlefield(P0, &[Card::Island])
            .library(P0, &[Card::Island, Card::Swamp])
            .actions(&[
                ME.activates(Card::TrollOfKhazadDum, 1),
                ME.tapped(Card::Island, 1),
                Resolve,
                ME.picks_up_to(Card::Swamp),
                ME.has(Zone::Hand, Card::Swamp, 1),
                ME.has(Zone::Graveyard, Card::TrollOfKhazadDum, 1),
            ]),
        Scenario::new("Swampcycling Troll on the opponent's turn")
            .at(1, P1, TurnStep::PrecombatMain)
            .hand(P0, &[Card::TrollOfKhazadDum])
            .battlefield(P0, &[Card::Island])
            .library(P0, &[Card::Island, Card::Swamp])
            .actions(&[
                ME.activates(Card::TrollOfKhazadDum, 1),
                Resolve,
                ME.picks_up_to(Card::Swamp),
                ME.has(Zone::Hand, Card::Swamp, 1),
                ME.has(Zone::Graveyard, Card::TrollOfKhazadDum, 1),
            ]),
    ];
}
