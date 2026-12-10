// Generated from the card store by `just card header`: notes go below the end marker.
//! Reality Smasher {4}{C}
//! Creature — Eldrazi, 5/5
//!
//! ({C} represents colorless mana.)
//! Trample, haste
//! Whenever this creature becomes the target of a spell an opponent controls, counter that spell
//! unless its controller discards a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::RealitySmasher
    .keywords(Keywords::TRAMPLE.union(Keywords::HASTE))
    .abilities(&[Ability::triggered(
        &Trigger::BECOMES_TARGET_OF_SPELL.whose(Players::EachOpponent),
    )
    .effect(&unless(
        &counter(Objects::TriggeredOn),
        controller_of(Objects::TriggeredOn),
        Cost::part(&CostPart::discard(Filter::Any)),
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SMASHER: &str = Card::RealitySmasher;

    const fn facing(name: &'static str, lands: &'static [&'static str]) -> Scenario {
        Scenario::new(name)
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[SMASHER])
            .battlefield(P1, lands)
    }

    pub const SCENARIOS: &[Scenario] = &[
        facing(
            "Discarding to Reality Smasher lets the instant resolve",
            &[Card::Island; 3],
        )
        .hand(P1, &[Prop::Removal, Card::Plains, Card::Swamp])
        .actions(&[
            THEM.casts(Prop::Removal),
            stack(2),
            Resolve,
            THEM.yes(),
            THEM.picks(Card::Swamp),
            THEM.has(Zone::Graveyard, Card::Swamp, 1),
            stack(1),
            Resolve,
            ME.has(Zone::Hand, SMASHER, 1),
        ]),
        facing(
            "Declining to discard to Reality Smasher counters the sorcery",
            &[Card::Plains],
        )
        .hand(P1, &[Prop::Sorcery, Card::Island])
        .actions(&[
            THEM.casts(Prop::Sorcery),
            stack(2),
            Resolve,
            THEM.no(),
            stack(0),
            THEM.has(Zone::Graveyard, Prop::Sorcery, 1),
            THEM.has(Zone::Hand, Card::Island, 1),
            ME.controls(SMASHER, 1),
            ME.life(20),
        ]),
        facing(
            "Reality Smasher counters an Aura when its caster has no cards to discard",
            &[Card::Island; 4],
        )
        .interaction(&[Card::ControlMagic])
        .hand(P1, &[Card::ControlMagic])
        .actions(&[
            THEM.casts(Card::ControlMagic),
            stack(2),
            Resolve,
            stack(0),
            THEM.has(Zone::Graveyard, Card::ControlMagic, 1),
            ME.controls(SMASHER, 1),
        ]),
        // In hand, the card shows the reduced cost {2}{C} over its printed {4}{C}.
        Scenario::new("Eye of Ugin makes Reality Smasher cost {2}{C}")
            .interaction(&[Card::EyeOfUgin])
            .battlefield(
                P0,
                &[Card::EyeOfUgin, Card::Wastes, Card::Wastes, Card::Wastes],
            )
            .hand(P0, &[SMASHER])
            .actions(&[
                ME.casts(SMASHER),
                ME.tapped(Card::Wastes, 3),
                Resolve,
                ME.controls(SMASHER, 1),
            ]),
        Scenario::new("Reality Smasher allows its controller's targeting spell")
            .interaction(&[Card::GiantGrowth])
            .battlefield(P0, &[SMASHER, Card::Forest])
            .hand(P0, &[Card::GiantGrowth])
            .actions(&[
                ME.casts(Card::GiantGrowth),
                stack(1),
                Resolve,
                ME.pt(SMASHER, 8, 8),
            ]),
        facing(
            "Reality Smasher allows an opponent's activated ability",
            &[Prop::Planeswalker],
        )
        .actions(&[
            THEM.activates(Prop::Planeswalker, 2),
            stack(1),
            Resolve,
            ME.has(Zone::Hand, SMASHER, 1),
        ]),
        facing(
            "An opposing spell targeting another creature leaves Reality Smasher idle",
            &[Card::Island; 3],
        )
        .battlefield(P0, &[SMASHER, Prop::Vanilla])
        .hand(P1, &[Prop::Removal, Card::Swamp])
        .actions(&[
            THEM.casts(Prop::Removal),
            THEM.targets(Prop::Vanilla),
            stack(1),
            Resolve,
            ME.has(Zone::Hand, Prop::Vanilla, 1),
        ]),
    ];
}
