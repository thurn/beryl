// Generated from the card store by `just card header`: notes go below the end marker.
//! Badgermole Cub {1}{G}
//! Creature — Badger Mole, 2/2
//!
//! When this creature enters, earthbend 1. (Target land you control becomes a 0/0 creature with
//! haste that's still a land. Put a +1/+1 counter on it. When it dies or is exiled, return it to
//! the battlefield tapped.)
//! Whenever you tap a creature for mana, add an additional {G}.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::BadgermoleCub
    .abilities(&[
        when_enters(&earthbend(target(), Amount::Fixed(1))).target(&earthbend_target()),
        Ability::mana_change(&ManaChange::Adds {
            tapped: Tapped::Your(creature()),
            added: Added::Of(ManaSet::one(ManaColor::Green)),
        }),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CUB: &str = Card::BadgermoleCub;
    const FOREST: &str = Card::Forest;
    const HEATH: &str = Card::WindsweptHeath;
    const VAULT: &str = Card::Mutavault;
    const UNMAKE: &str = Card::Unmake;
    const STIFLE: &str = Card::Stifle;
    const DAMN: &str = Card::Damn;
    const BOUNCE: &str = Card::Unsubstantiate;
    const CHORD: &str = Card::ChordOfCalling;

    const HEATH_LANDS: &[&str] = &[FOREST, Card::Swamp, HEATH];
    const MOUNTAIN_LANDS: &[&str] = &[FOREST, Card::Swamp, Card::Mountain];

    const fn ready_to_earthbend(name: &'static str, lands: &'static [&'static str]) -> Scenario {
        Scenario::new(name).battlefield(P0, lands).hand(P0, &[CUB])
    }

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new(
            "Badgermole Cub makes an earthbent Forest tap for two green mana immediately",
        )
        .battlefield(P0, &[FOREST, Card::Swamp])
        .hand(P0, &[CUB, Prop::GreenCreature])
        .library(P0, &[Card::Island; 2])
        .actions(&[
            ME.casts(CUB),
            Resolve,
            ME.targets(FOREST),
            Resolve,
            ME.creature(FOREST, true),
            ME.has_subtype(FOREST, Subtype::Forest, true),
            ME.pt(FOREST, 1, 1),
            ME.colored(Zone::Battlefield, FOREST, Colors::NONE),
            advance_to(3, TurnStep::PrecombatMain),
            ME.casts(Prop::GreenCreature),
            stack(0),
            ME.tapped(FOREST, 1),
            ME.tapped(Card::Swamp, 0),
            ME.controls(Prop::GreenCreature, 1),
        ]),
        ready_to_earthbend(
            "Earthbending an animated Mutavault sets its base power and toughness to zero",
            &[FOREST, FOREST, Card::Swamp, VAULT],
        )
        .interaction(&[VAULT])
        .actions(&[
            ME.activates(VAULT, 1),
            Resolve,
            ME.pt(VAULT, 2, 2),
            ME.casts(CUB),
            Resolve,
            ME.targets(VAULT),
            Resolve,
            ME.pt(VAULT, 1, 1),
            ME.counters(VAULT, CounterKind::PlusOne, 1),
            ME.has_subtype(VAULT, Subtype::Insect, true),
        ]),
        Scenario::new(
            "An earthbent Windswept Heath returns tapped after paying its own sacrifice cost",
        )
        .interaction(&[HEATH])
        .battlefield(P0, &[FOREST, Card::Swamp])
        .hand(P0, &[CUB, HEATH])
        .library(P0, &[Card::Plains])
        .actions(&[
            ME.plays(HEATH),
            ME.casts(CUB),
            Resolve,
            ME.targets(HEATH),
            Resolve,
            ME.activates(HEATH, 0),
            Resolve,
            ME.controls(HEATH, 1),
            ME.tapped(HEATH, 1),
            ME.creature(HEATH, false),
            Resolve,
            ME.picks_up_to(Card::Plains),
            ME.controls(Card::Plains, 1),
        ]),
        ready_to_earthbend(
            "Sacrificing Windswept Heath in response leaves earthbend without a target",
            HEATH_LANDS,
        )
        .interaction(&[HEATH])
        .library(P0, &[Card::Plains])
        .actions(&[
            ME.casts(CUB),
            Resolve,
            ME.targets(HEATH),
            ME.activates(HEATH, 0),
            Resolve,
            ME.picks_up_to(Card::Plains),
            Resolve,
            stack(0),
            ME.has(Zone::Graveyard, HEATH, 1),
            ME.controls(HEATH, 0),
            ME.creature(Card::Plains, false),
        ]),
        ready_to_earthbend(
            "An earthbent land exiled by Unmake returns tapped",
            MOUNTAIN_LANDS,
        )
        .interaction(&[UNMAKE])
        .hand(P0, &[CUB, Card::Island])
        .battlefield(P1, &[Card::Plains; 3])
        .hand(P1, &[UNMAKE])
        .actions(&[
            ME.casts(CUB),
            Resolve,
            ME.targets(Card::Mountain),
            Resolve,
            ME.passes(),
            THEM.casts(UNMAKE),
            THEM.targets(Card::Mountain),
            Resolve,
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.has(Zone::Exile, Card::Mountain, 0),
            ME.controls(Card::Mountain, 1),
            ME.tapped(Card::Mountain, 1),
            ME.creature(Card::Mountain, false),
        ]),
        // Earthbend's return is a delayed triggered ability on the stack, so Stifle can counter
        // it, and the land then stays in the graveyard.
        ready_to_earthbend(
            "Stifling earthbend's return leaves the land in the graveyard",
            MOUNTAIN_LANDS,
        )
        .interaction(&[DAMN, STIFLE])
        .battlefield(P1, &[Card::Swamp, Card::Swamp, Card::Island])
        .hand(P1, &[DAMN])
        .library(P1, &[STIFLE])
        .actions(&[
            ME.casts(CUB),
            Resolve,
            ME.targets(Card::Mountain),
            Resolve,
            ME.passes(),
            ME.done_attacking(),
            advance_to(2, TurnStep::PrecombatMain),
            THEM.casts(DAMN),
            THEM.targets(Card::Mountain),
            stack(1),
            THEM.casts(STIFLE),
            stack(0),
            ME.has(Zone::Graveyard, Card::Mountain, 1),
            ME.controls(Card::Mountain, 0),
        ]),
        ready_to_earthbend(
            "An earthbent land returned to hand stays there",
            MOUNTAIN_LANDS,
        )
        .interaction(&[BOUNCE])
        .battlefield(P1, &[Card::Island; 2])
        .hand(P1, &[BOUNCE])
        .actions(&[
            ME.casts(CUB),
            Resolve,
            ME.targets(Card::Mountain),
            Resolve,
            ME.passes(),
            THEM.casts(BOUNCE),
            THEM.targets(Card::Mountain),
            stack(0),
            ME.has(Zone::Hand, Card::Mountain, 1),
            ME.controls(Card::Mountain, 0),
        ]),
        Scenario::new("Tapping Badgermole Cub for convoke adds no mana")
            .interaction(&[CHORD])
            .battlefield(P0, &[CUB, FOREST, FOREST])
            .hand(P0, &[CHORD])
            .library(P0, &[Prop::ColorlessCreature])
            .actions(&[
                ME.casts(CHORD),
                ME.tapped(CUB, 1),
                ME.mana(ManaColor::Green, 0),
                Resolve,
                ME.picks_up_to(Prop::ColorlessCreature),
                ME.controls(Prop::ColorlessCreature, 1),
            ]),
    ];
}
