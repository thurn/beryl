// Generated from the card store by `just card header`: notes go below the end marker.
//! The One Ring {4}
//! Legendary Artifact
//!
//! Indestructible
//! When The One Ring enters, if you cast it, you gain protection from everything until your next
//! turn.
//! At the beginning of your upkeep, you lose 1 life for each burden counter on The One Ring.
//! {T}: Put a burden counter on The One Ring, then draw a card for each burden counter on The One
//! Ring.
// End of the generated card header.

use crate::prelude::*;

const BURDENS: Amount = Amount::Counters(Objects::This, CounterKind::Burden);

pub static CARD: CardDef = Printed::TheOneRing
    .keywords(Keywords::INDESTRUCTIBLE)
    .abilities(&[
        when_enters(&change_rule(
            &RuleChange {
                players: Players::You,
                what: Governed::Player(PlayerRules::PROTECTION_FROM_EVERYTHING),
                when: When::AsUsual,
            },
            Duration::UntilYourNextTurn,
        ))
        .only_if(&Condition::Cast(Objects::This)),
        Ability::triggered(&Trigger::step(TurnStep::Upkeep, Players::You)).effect(
            &Effect::LoseLife {
                player: Players::You,
                amount: BURDENS,
            },
        ),
        Ability::activated(Cost::TAP).effect(&sequence(&[
            add_counters(this(), CounterKind::Burden, 1),
            Effect::Draw {
                player: Players::You,
                count: BURDENS,
            },
        ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    const RING: &str = Card::TheOneRing;
    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("The One Ring is cast, tapped twice, and costs life")
            .hand(P0, &[RING])
            .battlefield(P0, &[Card::Island; 4])
            .library(P0, &[Card::Island; 8])
            .library(P1, &[Card::Island; 8])
            .actions(&[
                ME.casts(RING),
                Resolve,
                Resolve,
                ME.activates(RING, 2),
                Resolve,
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.life(19),
                advance_to(3, TurnStep::PrecombatMain),
                ME.activates(RING, 2),
                Resolve,
                advance_to(5, TurnStep::Upkeep),
                Resolve,
                ME.life(17),
            ]),
        Scenario::new("The Ring protects only its caster and still allows life loss")
            .interaction(&[Card::LightningBolt, Card::NightsWhisper])
            .hand(
                P0,
                &[
                    RING,
                    Card::LightningBolt,
                    Card::NightsWhisper,
                    Prop::Equipment,
                ],
            )
            .battlefield(
                P0,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Mountain,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .library(P0, &[Card::Island; 8])
            .actions(&[
                ME.casts(RING),
                Resolve,
                Resolve,
                ME.casts(Card::NightsWhisper),
                Resolve,
                ME.life(18),
                ME.casts(Card::LightningBolt),
                Resolve,
                THEM.life(17),
                ME.casts(Prop::Equipment),
                Resolve,
                stack(0),
            ]),
        Scenario::new("The One Ring copied by Clever Impersonator grants no protection")
            .interaction(&[Card::CleverImpersonator, Card::LightningBolt])
            .battlefield(P0, &[RING, Card::Mountain])
            .hand(P0, &[Card::LightningBolt])
            .battlefield(P1, &[Card::Island; 4])
            .hand(P1, &[Card::CleverImpersonator])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::CleverImpersonator),
                Resolve,
                THEM.picks_up_to(RING),
                THEM.controls(RING, 1),
                THEM.passes(),
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
            ]),
        Scenario::new("The One Ring prevents Lightning Bolt targeting and combat damage")
            .interaction(&[Card::LightningBolt])
            .hand(P0, &[RING])
            .battlefield(P0, &[Card::Island; 4])
            .battlefield(P1, &[Card::Mountain, Prop::Vanilla])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                ME.casts(RING),
                Resolve,
                Resolve,
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(Card::LightningBolt),
                THEM.deciding(DecisionKind::Target, 2),
                THEM.targets_player(THEM),
                Resolve,
                THEM.life(17),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                ME.passes(),
                THEM.attacks_with(Prop::Vanilla),
                advance_to(2, TurnStep::EndOfCombat),
                ME.life(20),
            ]),
        Scenario::new("Stifle counters The One Ring's upkeep trigger and Vampire Hexmage removes its burden counters")
            .interaction(&[Card::Stifle, Card::VampireHexmage])
            .at(1, P0, TurnStep::PostcombatMain)
            .battlefield(P0, &[RING, Card::VampireHexmage, Card::Island])
            .hand(P0, &[Card::Stifle])
            .library(P0, &[Card::Island; 4])
            .library(P1, &[Card::Island; 4])
            .actions(&[
                ME.activates(RING, 2),
                Resolve,
                ME.counters(RING, CounterKind::Burden, 1),
                advance_to(3, TurnStep::Upkeep),
                ME.casts(Card::Stifle),
                Resolve,
                ME.life(20),
                advance_to(3, TurnStep::PrecombatMain),
                ME.activates(Card::VampireHexmage, 0),
                ME.targets(RING),
                Resolve,
                ME.counters(RING, CounterKind::Burden, 0),
            ]),
    ];
}
