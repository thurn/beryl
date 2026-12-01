// Generated from the card store by `just card header`: notes go below the end marker.
//! Psychic Frog {U}{B}
//! Creature — Frog, 1/2
//!
//! Whenever this creature deals combat damage to a player or planeswalker, draw a card.
//! Discard a card: Put a +1/+1 counter on this creature.
//! Exile three cards from your graveyard: This creature gains flying until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PsychicFrog
    .abilities(&[
        Ability::triggered(&Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER_OR_PLANESWALKER)
            .effect(&draw(you(), 1)),
        Ability::activated(Cost::part(&CostPart::discard(Filter::Any))).effect(&add_counters(
            this(),
            CounterKind::PlusOne,
            1,
        )),
        Ability::activated(Cost::part(&CostPart::exile(
            3,
            Zone::Graveyard,
            Filter::Any,
        )))
        .effect(&modify(
            this(),
            &[Modification::AddKeywords(Keywords::FLYING)],
            Duration::EndOfTurn,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    const FROG: &str = Card::PsychicFrog;
    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Psychic Frog exiles a card type and Tarmogoyf shrinks")
            .interaction(&[Card::Tarmogoyf])
            .battlefield(P0, &[FROG])
            .battlefield(P1, &[Card::Tarmogoyf])
            .graveyard(P0, &[Card::Island, Card::Plains, Prop::Instant])
            .graveyard(P1, &[Prop::Vanilla])
            .actions(&[
                THEM.pt(Card::Tarmogoyf, 3, 4),
                ME.activates(FROG, 2),
                THEM.pt(Card::Tarmogoyf, 1, 2),
                Resolve,
            ]),
        Scenario::new("Psychic Frog draws after dealing combat damage")
            .battlefield(P0, &[FROG])
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(FROG),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 1),
                THEM.life(19),
            ]),
        Scenario::new("Psychic Frog draws after damaging a planeswalker")
            .battlefield(P0, &[FROG])
            .battlefield(P1, &[Prop::Planeswalker])
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(FROG),
                ME.chooses(DecisionKind::AttackTarget, Prop::Planeswalker),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 1),
                THEM.has_loyalty(Prop::Planeswalker, 2),
            ]),
        Scenario::new("Psychic Frog discards to grow")
            .battlefield(P0, &[FROG])
            .hand(P0, &[Card::Island, Card::Plains])
            .actions(&[
                ME.activates(FROG, 1),
                ME.picks(Card::Island),
                Resolve,
                ME.counters(FROG, CounterKind::PlusOne, 1),
                ME.has(Zone::Graveyard, Card::Island, 1),
            ]),
        Scenario::new("Psychic Frog exiles three cards to fly")
            .battlefield(P0, &[FROG])
            .battlefield(P1, &[Prop::Vanilla])
            .graveyard(
                P0,
                &[Card::Island, Card::Plains, Prop::Instant, Prop::Sorcery],
            )
            .actions(&[
                ME.activates(FROG, 2),
                ME.picks(Prop::Instant),
                Resolve,
                ME.has_cards(Zone::Exile, 3),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(FROG),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                THEM.life(19),
            ]),
        Scenario::new("Psychic Frog loses flying at the end of the turn")
            .battlefield(P0, &[FROG])
            .battlefield(P1, &[Prop::Vanilla])
            .graveyard(P0, &[Card::Island, Card::Plains, Prop::Instant])
            .library(P0, &[Card::Island, Card::Plains, Card::Forest])
            .library(P1, &[Card::Island, Card::Plains])
            .actions(&[
                ME.activates(FROG, 2),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.done_attacking(),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(FROG),
                ME.passes(),
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                advance_to(3, TurnStep::EndOfCombat),
                THEM.life(20),
                ME.has(Zone::Graveyard, FROG, 1),
            ]),
    ];
}
