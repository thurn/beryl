// Generated from the card store by `just card header`: notes go below the end marker.
//! Fatal Push {B}
//! Instant
//!
//! Destroy target creature if it has mana value 2 or less.
//! Revolt — Destroy that creature if it has mana value 4 or less instead if a permanent left the
//! battlefield under your control this turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::FatalPush
    .abilities(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&if_else(
            Condition::PermanentLeftBattlefield(Players::You),
            &if_then(
                Condition::Is(target(), Filter::ManaValueAtMost(4)),
                &destroy(target()),
            ),
            &if_then(
                Condition::Is(target(), Filter::ManaValueAtMost(2)),
                &destroy(target()),
            ),
        ))
        .revolt()])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GOBLIN: &str = "Goblin Shaman Token";
    const PUSH: &str = Card::FatalPush;

    const fn removal(name: &'static str) -> Scenario {
        Scenario::new(name)
            .hand(P0, &[PUSH])
            .battlefield(P0, &[Card::Swamp])
    }

    pub const SCENARIOS: &[Scenario] = &[
        removal("Sacrificing Misty Rainforest enables Fatal Push revolt")
            .interaction(&[Card::MistyRainforest, Card::SowingMycospawn])
            .battlefield(P0, &[Card::Swamp, Card::MistyRainforest])
            .battlefield(P1, &[Card::SowingMycospawn])
            .library(P0, &[Card::Island])
            .actions(&[
                ME.activates(Card::MistyRainforest, 0),
                Resolve,
                ME.picks_up_to(Card::Island),
                ME.casts(PUSH),
                Resolve,
                THEM.has(Zone::Graveyard, Card::SowingMycospawn, 1),
            ]),
        removal("Sacrificing Verdant Catacombs enables Fatal Push revolt")
            .interaction(&[Card::VerdantCatacombs, Card::SowingMycospawn])
            .battlefield(P0, &[Card::Swamp, Card::VerdantCatacombs])
            .battlefield(P1, &[Card::SowingMycospawn])
            .library(P0, &[Card::Swamp])
            .actions(&[
                ME.activates(Card::VerdantCatacombs, 0),
                Resolve,
                ME.picks_up_to(Card::Swamp),
                ME.casts(PUSH),
                Resolve,
                THEM.has(Zone::Graveyard, Card::SowingMycospawn, 1),
            ]),
        removal("Sacrificing Wasteland enables Fatal Push revolt")
            .interaction(&[Card::Wasteland, Card::UndergroundSea, Card::SowingMycospawn])
            .battlefield(P0, &[Card::Swamp, Card::Wasteland])
            .battlefield(P1, &[Card::UndergroundSea, Card::SowingMycospawn])
            .actions(&[
                ME.activates(Card::Wasteland, 1),
                ME.targets(Card::UndergroundSea),
                Resolve,
                ME.casts(PUSH),
                Resolve,
                THEM.has(Zone::Graveyard, Card::SowingMycospawn, 1),
            ]),
        removal("Fatal Push destroys a creature with mana value two without revolt")
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(PUSH),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        removal("Fatal Push leaves a creature with mana value three without revolt")
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                ME.casts(PUSH),
                Resolve,
                THEM.controls(Prop::Flier, 1),
                ME.has(Zone::Graveyard, PUSH, 1),
            ]),
        removal("Sacrificing a fetchland lets Fatal Push destroy a creature with mana value four")
            .interaction(&[Card::PollutedDelta, Card::SowingMycospawn])
            .battlefield(P0, &[Card::Swamp, Card::PollutedDelta])
            .battlefield(P1, &[Card::SowingMycospawn])
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                ME.activates(Card::PollutedDelta, 0),
                Resolve,
                ME.picks_up_to(Card::Island),
                ME.casts(PUSH),
                Resolve,
                THEM.has(Zone::Graveyard, Card::SowingMycospawn, 1),
            ]),
        removal("A bounced token enables revolt while Fatal Push is on the stack")
            .interaction(&[Card::Unsummon, Card::FableOfTheMirrorBreaker])
            .battlefield(
                P0,
                &[
                    Card::Swamp,
                    Card::Island,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .hand(P0, &[PUSH, Card::Unsummon, Card::FableOfTheMirrorBreaker])
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                ME.casts(Card::FableOfTheMirrorBreaker),
                Resolve,
                Resolve,
                ME.casts(PUSH),
                ME.targets(Prop::Flier),
                ME.casts(Card::Unsummon),
                ME.targets(GOBLIN),
                Resolve,
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
            ]),
        removal("Fatal Push can target a creature with mana value five despite revolt")
            .interaction(&[Card::PollutedDelta, Card::KalonianHydra])
            .battlefield(P0, &[Card::Swamp, Card::PollutedDelta])
            .permanents(
                P1,
                &[Permanent::new(Card::KalonianHydra).counters(CounterKind::PlusOne, 4)],
            )
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                ME.activates(Card::PollutedDelta, 0),
                Resolve,
                ME.picks_up_to(Card::Island),
                ME.casts(PUSH),
                Resolve,
                THEM.controls(Card::KalonianHydra, 1),
                ME.has(Zone::Graveyard, PUSH, 1),
            ]),
        removal("A regeneration shield saves a creature from Fatal Push with revolt")
            .interaction(&[Card::PollutedDelta])
            .hand(P0, &[PUSH, Prop::Regeneration])
            .battlefield(
                P0,
                &[Card::Swamp, Card::Plains, Card::PollutedDelta, Prop::Flier],
            )
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                ME.activates(Card::PollutedDelta, 0),
                Resolve,
                ME.picks_up_to(Card::Island),
                ME.casts(Prop::Regeneration),
                Resolve,
                ME.casts(PUSH),
                Resolve,
                ME.controls(Prop::Flier, 1),
                ME.tapped(Prop::Flier, 1),
            ]),
        removal("Fatal Push treats X as zero for a creature on the battlefield")
            .interaction(&[Card::EndlessOne])
            .hand(P1, &[Card::EndlessOne])
            .battlefield(P1, &[Card::Island; 5])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::EndlessOne),
                THEM.x(5),
                Resolve,
                THEM.counters(Card::EndlessOne, CounterKind::PlusOne, 5),
                THEM.passes(),
                ME.casts(PUSH),
                THEM.has(Zone::Graveyard, Card::EndlessOne, 1),
            ]),
    ];
}
