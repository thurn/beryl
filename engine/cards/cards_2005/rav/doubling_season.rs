// Generated from the card store by `just card header`: notes go below the end marker.
//! Doubling Season {4}{G}
//! Enchantment
//!
//! If an effect would create one or more tokens under your control, it creates twice that many of
//! those tokens instead.
//! If an effect would put one or more counters on a permanent you control, it puts twice that many
//! of those counters on that permanent instead.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DoublingSeason
    .abilities(&[
        Ability::replacing(&Replacement::tokens_created(
            Players::You,
            Rewrite::Multiply(2),
        )),
        Ability::replacing(&Replacement::counters_put(
            &Filter::Whose(&Players::You),
            None,
            true,
            Rewrite::Multiply(2),
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SEASON: &str = Card::DoublingSeason;
    const SCALES: &str = Card::HardenedScales;
    const EMPEROR: &str = Card::TheWanderingEmperor;
    const BEAR: &str = Prop::Vanilla;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 715.3c: the precombat lore counter is a turn-based action, not an effect.
        Scenario::new("Doubling Season does not double a Saga's precombat lore counter")
            .interaction(&[Card::TheEldestReborn])
            .at(3, P0, TurnStep::Upkeep)
            .permanents(
                P0,
                &[
                    Permanent::new(SEASON),
                    Permanent::new(Card::TheEldestReborn).counters(CounterKind::Lore, 1),
                ],
            )
            .library(P0, &[Card::Swamp; 5])
            .library(P1, &[Card::Swamp; 5])
            .actions(&[
                advance_to(3, TurnStep::PrecombatMain),
                ME.counters(Card::TheEldestReborn, CounterKind::Lore, 2),
            ]),
        // CR 616.1: the affected permanent's controller applies the replacement effect.
        Scenario::new("Doubling Season doubles minus counters from an opponent's spell")
            .interaction(&[Card::Scar])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[SEASON, Prop::GreenWhiteCreature])
            .battlefield(P1, &[Card::Swamp])
            .hand(P1, &[Card::Scar])
            .actions(&[
                THEM.casts(Card::Scar),
                THEM.tapped(Card::Swamp, 1),
                Resolve,
                ME.counters(Prop::GreenWhiteCreature, CounterKind::MinusOne, 2),
                ME.pt(Prop::GreenWhiteCreature, 1, 1),
            ]),
        // CR 109.5: you refers to the controller of the ability's source.
        Scenario::new("An opponent's Doubling Season does not double your tokens or counters")
            .interaction(&[EMPEROR])
            .battlefield(P0, &[EMPEROR, BEAR])
            .battlefield(P1, &[SEASON])
            .library(P0, &[Card::Plains; 5])
            .library(P1, &[Card::Plains; 5])
            .actions(&[
                ME.activates(EMPEROR, 1),
                ME.target_count(1),
                Resolve,
                ME.counters(BEAR, CounterKind::PlusOne, 1),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::PrecombatMain),
                ME.activates(EMPEROR, 2),
                Resolve,
                ME.controls("Samurai Token", 1),
            ]),
        // CR 616.1: equivalent replacement effects yield the same result in either order.
        Scenario::new("Doubling Season and Parallel Lives make four tokens")
            .interaction(&[Card::ParallelLives, EMPEROR])
            .battlefield(P0, &[SEASON, Card::ParallelLives, EMPEROR])
            .actions(&[
                ME.activates(EMPEROR, 2),
                Resolve,
                ME.controls("Samurai Token", 4),
            ]),
        // CR 702.87a: level up is an activated ability whose effect puts a level counter.
        Scenario::new("Doubling Season doubles a level up counter")
            .interaction(&[Card::StudentOfWarfare])
            .battlefield(P0, &[SEASON, Card::StudentOfWarfare, Card::Plains])
            .actions(&[
                ME.activates(Card::StudentOfWarfare, 0),
                ME.tapped(Card::Plains, 1),
                Resolve,
                ME.counters(Card::StudentOfWarfare, CounterKind::Level, 2),
            ]),
        // CR 603.1: landfall triggers when the sixth land enters.
        Scenario::new("Doubling Season makes two Scute Swarm copies")
            .interaction(&[Card::ScuteSwarm])
            .battlefield(
                P0,
                &[
                    SEASON,
                    Card::ScuteSwarm,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .hand(P0, &[Card::Forest])
            .actions(&[
                ME.plays(Card::Forest),
                Resolve,
                ME.controls(Card::ScuteSwarm, 3),
            ]),
        // CR 603.2: casting a noncreature spell triggers both Mentor abilities.
        Scenario::new("Doubling Season makes two Monks from Monastery Mentor")
            .interaction(&[Card::MonasteryMentor])
            .battlefield(
                P0,
                &[
                    SEASON,
                    Card::MonasteryMentor,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P0, &[Prop::UntargetedSpell])
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .actions(&[
                ME.casts(Prop::UntargetedSpell),
                ME.tapped(Card::Island, 3),
                ME.chooses(DecisionKind::TriggerOrder, Card::MonasteryMentor),
                Resolve,
                Resolve,
                Resolve,
                ME.controls("Monk Token", 2),
            ]),
        // Both replace the one counter differently, so its controller chooses the order
        // (CR 616.1): Hardened Scales first makes (1 + 1) × 2.
        Scenario::new("Hardened Scales applied before Doubling Season makes one counter four")
            .interaction(&[SCALES, EMPEROR])
            .battlefield(P0, &[SEASON, SCALES, EMPEROR, BEAR])
            .library(P0, &[Card::Plains, Card::Plains])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.activates(EMPEROR, 1),
                ME.target_count(1),
                Resolve,
                ME.picks(SCALES),
                ME.counters(BEAR, CounterKind::PlusOne, 4),
            ]),
        Scenario::new("Doubling Season applied before Hardened Scales makes one counter three")
            .interaction(&[SCALES, EMPEROR])
            .battlefield(P0, &[SEASON, SCALES, EMPEROR, BEAR])
            .library(P0, &[Card::Plains, Card::Plains])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.activates(EMPEROR, 1),
                ME.target_count(1),
                Resolve,
                ME.picks(SEASON),
                ME.counters(BEAR, CounterKind::PlusOne, 3),
            ]),
    ];
}
