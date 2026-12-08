// Generated from the card store by `just card header`: notes go below the end marker.
//! Forth Eorlingas! {X}{R}{W}
//! Sorcery
//!
//! Create X 2/2 red Human Knight creature tokens with trample and haste.
//! Whenever one or more creatures you control deal combat damage to one or more players this turn,
//! you become the monarch.
// End of the generated card header.

use crate::prelude::*;
/// The red Human Knight printing linked to this spell in the card store.
pub static HUMAN_KNIGHT: CardDef = Token::HumanKnightToken
    .keywords(Keywords::TRAMPLE.union(Keywords::HASTE))
    .card();

pub static CARD: CardDef = Printed::ForthEorlingas
    .abilities(&[
        Ability::spell().effect(&sequence(&[
            Effect::CreateTokens {
                player: you(),
                token: &HUMAN_KNIGHT,
                count: Amount::X,
            },
            grant_trigger(1),
        ])),
        Ability::triggered(
            &Trigger::combat_damage_batch(Filter::All(&[creature(), yours()]), Players::EachPlayer)
                .until(Duration::EndOfTurn),
        )
        .effect(&become_monarch(you())),
    ])
    .card()
    .creating(&[&HUMAN_KNIGHT, &crate::designations::THE_MONARCH]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::HUMAN_KNIGHT_TOKEN as KNIGHT;

    const FORTH: &str = Card::ForthEorlingas;

    const fn setup() -> Scenario {
        Scenario::setup()
            .hand(P0, &[FORTH])
            .library(P0, &[Card::Plains; 4])
            .library(P1, &[Card::Island; 4])
    }

    pub const SCENARIOS: &[Scenario] = &[
        setup()
            .titled("Two hasty Knights trigger once and the monarch draws at end step")
            .battlefield(
                P0,
                &[Card::Mountain, Card::Plains, Card::Plains, Card::Plains],
            )
            .actions(&[
                ME.casts(FORTH),
                ME.x(2),
                Resolve,
                ME.controls(KNIGHT, 2),
                ME.token_pt(KNIGHT, 2, 2),
                ME.colored(Zone::Battlefield, KNIGHT, Colors::RED),
                ME.has_subtype(KNIGHT, Subtype::Human, true),
                ME.has_subtype(KNIGHT, Subtype::Knight, true),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(KNIGHT),
                ME.attacks_with(KNIGHT),
                advance_to(1, TurnStep::CombatDamage),
                THEM.life(16),
                stack(1),
                Resolve,
                advance_to(1, TurnStep::End),
                stack(1),
                Resolve,
                ME.has_cards(Zone::Hand, 1),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(KNIGHT),
                ME.done_attacking(),
                advance_to(3, TurnStep::CombatDamage),
                THEM.life(14),
                stack(0),
            ]),
        setup()
            .titled("X zero lets Thundertrap Trainer make you the monarch")
            .interaction(&[Card::ThundertrapTrainer])
            .battlefield(
                P0,
                &[Card::Mountain, Card::Plains, Card::ThundertrapTrainer],
            )
            .actions(&[
                ME.casts(FORTH),
                Resolve,
                ME.controls(KNIGHT, 0),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::ThundertrapTrainer),
                advance_to(1, TurnStep::CombatDamage),
                THEM.life(19),
                stack(1),
                Resolve,
                advance_to(1, TurnStep::End),
                Resolve,
                ME.has_cards(Zone::Hand, 1),
            ]),
        setup()
            .titled("A blocked Knight triggers when its trample damage reaches a player")
            .battlefield(P0, &[Card::Mountain, Card::Plains, Card::Plains])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(FORTH),
                ME.x(1),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(KNIGHT),
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                advance_to(1, TurnStep::CombatDamage),
                THEM.life(19),
                stack(1),
                Resolve,
            ]),
        setup()
            .titled("A Knight stolen with Control Magic takes the monarch for its controller")
            .interaction(&[Card::ControlMagic])
            .hand(P1, &[Card::ControlMagic])
            .battlefield(
                P0,
                &[Card::Mountain, Card::Plains, Card::Plains, Prop::Vanilla],
            )
            .battlefield(P1, &[Card::Island; 4])
            .actions(&[
                ME.casts(FORTH),
                ME.x(1),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                ME.done_attacking(),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                advance_to(1, TurnStep::End),
                Resolve,
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(Card::ControlMagic),
                THEM.targets(KNIGHT),
                Resolve,
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(KNIGHT),
                advance_to(2, TurnStep::CombatDamage),
                stack(1),
                Resolve,
                advance_to(2, TurnStep::End),
                Resolve,
                THEM.has_cards(Zone::Hand, 2),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                advance_to(3, TurnStep::CombatDamage),
                stack(1),
                Resolve,
                advance_to(3, TurnStep::End),
                Resolve,
                ME.has_cards(Zone::Hand, 3),
            ]),
        setup()
            .titled("A double striker triggers in both combat damage steps")
            .battlefield(P0, &[Card::Mountain, Card::Plains, Card::FencingAce])
            .actions(&[
                ME.casts(FORTH),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::FencingAce),
                advance_to(1, TurnStep::FirstStrikeDamage),
                THEM.life(19),
                stack(1),
                Resolve,
                advance_to(1, TurnStep::CombatDamage),
                THEM.life(18),
                stack(1),
                Resolve,
            ]),
    ];
}
