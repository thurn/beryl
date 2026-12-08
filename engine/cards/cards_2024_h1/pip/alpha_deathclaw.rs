// Generated from the card store by `just card header`: notes go below the end marker.
//! Alpha Deathclaw {4}{B}{G}
//! Creature — Lizard Mutant, 6/6
//!
//! Menace, trample
//! When this creature enters or becomes monstrous, destroy target permanent.
//! {5}{B}{G}: Monstrosity 4. (If this creature isn't monstrous, put four +1/+1 counters on it and
//! it becomes monstrous.)
// End of the generated card header.

use crate::prelude::*;

static PERMANENT: TargetSpec = TargetSpec::permanent(Filter::Any);
static DESTROY: Effect = destroy(target());

pub static CARD: CardDef = Printed::AlphaDeathclaw
    .keywords(Keywords::MENACE.union(Keywords::TRAMPLE))
    .abilities(&[
        Ability::triggered(&Trigger::ENTERS)
            .target(&PERMANENT)
            .effect(&DESTROY),
        Ability::triggered(&Trigger::BECOMES_MONSTROUS)
            .target(&PERMANENT)
            .effect(&DESTROY)
            .in_paragraph_before(),
        Ability::activated(Cost::mana(mana("{5}{B}{G}"))).effect(&monstrosity(4)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const DEATHCLAW: &str = Card::AlphaDeathclaw;
    const FOREST: &str = Card::Forest;
    const SWAMP: &str = Card::Swamp;
    const DRESS_DOWN: &str = Card::DressDown;
    const GET_LOST: &str = Card::GetLost;

    const fn ready_for_monstrosity(name: &'static str) -> Scenario {
        Scenario::new(name).battlefield(
            P0,
            &[
                DEATHCLAW, SWAMP, FOREST, FOREST, FOREST, FOREST, FOREST, FOREST,
            ],
        )
    }

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Alpha Deathclaw destroys a land when it enters")
            .battlefield(P0, &[SWAMP, FOREST, FOREST, FOREST, FOREST, FOREST])
            .battlefield(P1, &[Card::Island])
            .hand(P0, &[DEATHCLAW])
            .actions(&[
                ME.casts(DEATHCLAW),
                Resolve,
                ME.targets(Card::Island),
                Resolve,
                THEM.has(Zone::Graveyard, Card::Island, 1),
                ME.monstrous(DEATHCLAW, false),
            ]),
        ready_for_monstrosity(
            "Alpha Deathclaw becomes monstrous and destroys a permanent only once",
        )
        .battlefield(P1, &[Prop::Artifact, Card::Island])
        .library(P0, &[FOREST])
        .actions(&[
            ME.activates(DEATHCLAW, 2),
            Resolve,
            ME.targets(Prop::Artifact),
            Resolve,
            ME.monstrous(DEATHCLAW, true),
            ME.counters(DEATHCLAW, CounterKind::PlusOne, 4),
            THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(3, TurnStep::PrecombatMain),
            ME.activates(DEATHCLAW, 2),
            Resolve,
            stack(0),
            ME.counters(DEATHCLAW, CounterKind::PlusOne, 4),
            THEM.controls(Card::Island, 1),
        ]),
        ready_for_monstrosity(
            "Destroying Alpha Deathclaw in response prevents the monstrous trigger",
        )
        .interaction(&[GET_LOST])
        .battlefield(P1, &[Card::Plains; 2])
        .hand(P1, &[GET_LOST])
        .actions(&[
            ME.activates(DEATHCLAW, 2),
            THEM.casts(GET_LOST),
            stack(0),
            ME.has(Zone::Graveyard, DEATHCLAW, 1),
            THEM.controls(Card::Plains, 2),
        ]),
        ready_for_monstrosity(
            "Alpha Deathclaw stays monstrous after Dress Down removes its abilities",
        )
        .interaction(&[DRESS_DOWN])
        .hand(P0, &[Card::Plains])
        .battlefield(P1, &[Card::Island, Card::Mountain, Prop::Artifact])
        .hand(P1, &[DRESS_DOWN])
        .actions(&[
            ME.activates(DEATHCLAW, 2),
            Resolve,
            ME.targets(Prop::Artifact),
            Resolve,
            THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            ME.passes(),
            THEM.casts(DRESS_DOWN),
            THEM.controls(DRESS_DOWN, 1),
            ME.monstrous(DEATHCLAW, true),
            ME.pt(DEATHCLAW, 10, 10),
        ]),
    ];
}
